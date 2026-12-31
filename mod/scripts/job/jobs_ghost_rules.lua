-- Job part, ghost rules: which ghosts the build job may take, their items, footprint, refusals.
local geometry = require("scripts.core.geometry")
local supply = require("scripts.job.supply")
local handcraft = require("scripts.core.handcraft")
local core_proto = require("scripts.core.proto")
local build_site = require("scripts.job.build_site")
local access = require("scripts.core.access")
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local ground = require("scripts.job.ground")
local site = require("scripts.knowledge.site")
local jobs_walking = require("scripts.job.jobs_walking")
local crafts = require("scripts.crew.crafts")
local by_build_order = require("scripts.job.jobs_policy").by_build_order
local jobs_machines = require("scripts.job.jobs_machines")
local making, takeable = jobs_machines.making, jobs_machines.takeable
local containers = require("scripts.core.containers")
local feeders = require("scripts.core.feeders")
local check_safe, check_spot = jobs_walking.check_safe, jobs_walking.check_spot
local how_near = require("scripts.knowledge.calm")
local enemies = require("scripts.core.enemies")
local gui = require("scripts.ui.gui")

local P = {}

---------------------------------------------------------------------------
-- Ghosts (the build_ghosts tool): planned buildings and tiles of the engineer's force, from a pasted
-- blueprint or a planner mod, built like a player would: the item that places each one is got (held,
-- crafted, the engineer's own chests, gathered: autopilot's get_items through M.get_items, set by
-- tools.lua), then the ghost is revived, which keeps its direction, quality and settings (recipe, filters).
-- Only ghosts placed by the owner, a player who may talk to this engineer, or no player (last_user nil: a
-- script's or planner's ghost, or one whose player was removed from the save); never in a tower's planting
-- area or a goal's area: those are reported (what would freeze without heat is built, and said at the end). Each ghost is checked when
-- its turn comes (at most GHOST_CHECKS a tick), so a big blueprint never stalls a tick.

local GHOST_TYPES = {"entity-ghost", "tile-ghost"}

local GHOST_WAIT = 2 * 60 * 60     -- waiting this long for an item with nothing to do about it: skip its ghosts

local GHOST_TICKS = 5 * 60 * 60    -- one ghost taking longer than this (getting its item, walking): its item skipped

local GHOST_MAKING = 3 * 60 * 60   -- one job getting an item (a mine, a steps trip) running longer: its item skipped

local GHOST_JOB_TICKS = 30 * 60 * 60 -- the whole job: past this it ends with what's done (the rest left)

local GHOST_TRIES = 12             -- jobs to get an item without building any ghost of it: skipped

local GHOST_RETRY = 60             -- waiting (smelting, drills): look again this many ticks later

local GHOST_CHECKS = 20            -- ghosts checked (and skipped) at most a tick

local function ghost_foot(ghost)
  local p = ghost.position
  if ghost.type == "entity-ghost" then
    return site.footprint(ghost.ghost_prototype, p, util.direction_index(ghost.direction) or 0)
  end
  return geometry.box_around(p, 0.45)
end

-- The goal reservation the ghost is in (goals.reservation), read live, or nil.
function M.ghost_reserved(rec, ghost, own)
  return ground.reserved(rec, ghost_foot(ghost), own)
end

-- Why the engineer isn't to build at `ghost`, or nil. A chunk with nothing near it is judged once (`job.safe`); else each ghost
-- at its own place, and a refusal holds for REASK: enemies come and go. An order is told once of a risky way (`job.warning`).
local REASK = 60 * 60
local NEAR_FOR = 600
-- Seconds it is at a cell of 8 tiles with the items in the pack: it builds a ghost a tick, the rest is the steps between them (played on
-- foot: 8 ghosts 38 ticks, 16 of 2 tiles 59, 64 walls 117).
local STOP, A_GHOST = 1, 1 / 64
local function unsafe_spot(rec, job, ghost)
  local e, p = rec.entity, ghost.position
  local chunk = geometry.chunk_key(p)
  local middle = {x = math.floor(p.x / 32) * 32 + 16, y = math.floor(p.y / 32) * 32 + 16}
  local seen_chunk = job.safe[chunk]
  -- (Nobody near is looked at again as time goes: a job may last half an hour.)
  if type(seen_chunk) ~= "table" or game.tick >= seen_chunk.till then
    seen_chunk = {clear = how_near.foe(e.surface, e.force, middle, "ghosts") == nil, till = game.tick + NEAR_FOR}
    job.safe[chunk] = seen_chunk
  end
  if seen_chunk.clear then return nil end
  -- (Asked by cell, at its middle: under 6 tiles from any ghost of it, less than the margin a worm's reach is given.)
  local cell = {x = math.floor(p.x / 8) * 8 + 4, y = math.floor(p.y / 8) * 8 + 4}
  job.spots = job.spots or {}
  local key = geometry.tile_key(cell)
  local seen = job.spots[key]
  if seen and game.tick < seen.till then return seen.why end
  local stay = STOP + A_GHOST * e.surface.count_entities_filtered{area = {{cell.x - 4, cell.y - 4}, {cell.x + 4, cell.y + 4}}, type = "entity-ghost"}
  local ok, warning = pcall(function()
    -- (In and out again: whoever builds leaves.)
    if job.set_out then return select(2, check_safe(rec, cell, nil, stay, true)) end
    check_spot(rec, cell, stay, true)
  end)
  local why
  if ok then job.warning = job.warning or warning
  elseif type(warning) == "table" and warning.expected then why = {code = "ghost_unsafe", foe = warning.walk and warning.walk.foe or "enemies"}
  else
    util.unexpected("whether a ghost's place is safe", warning)
    why = {code = "ghost_unjudged"}
  end
  job.spots[key] = {why = why, till = game.tick + REASK}
  return why
end
-- Why a ghost can't be built whatever the engineer holds, or nil: whose it is, its item, and what GROUND says of its ground. Not
-- whether it is dangerous there: unsafe_spot, asked after this.
local function ghost_refusal(rec, job, ghost, grounded)
  if not access.ghost_allowed(rec, ghost) then return "placed by a player who can't use this engineer" end
  if not core_proto.ghost_item(ghost) then return "no item places it" end
  -- (In the tick it is built, put_down has just asked GROUND.)
  if grounded then return nil end
  local entity = ghost.type == "entity-ghost"
  return ground.said(ground.at(rec, {name = entity and ghost.ghost_name or nil, position = ghost.position,
    direction = entity and util.direction_index(ghost.direction) or 0, own = job.goal, box = not entity and ghost_foot(ghost) or nil}, "ghosts"))
end

-- What the take and "can't be had" go by (jobs.to_hand) for making `want` ({{item, n}, ...}): of(name, material, more), how many
-- of `name` are to be had, so what a chest keeps isn't there, and a chest too far off for so few isn't stock. Each is asked for in
-- the amount the whole of `want` takes of it from the pack (`held`), not one branch's: an expansion keeps the first answer for all
-- of them. `more`: how many are lacked besides (a smelt's ore, which is no part of the bill).
local function had(rec, to_hand, want, held)
  local avail, total, memo = {}, {}, {}
  for name, n in pairs(held or {}) do avail[name] = n end -- (a copy: no order in it)
  local x = handcraft.expand(rec.entity, want, {depth = 9, avail = avail})
  for _, name in ipairs(sorted.keys(x.raw)) do total[name] = math.ceil(x.raw[name]) end
  for _, mid in ipairs(x.mid) do total[mid[1]] = (total[mid[1]] or 0) + mid[2] end
  for _, w in ipairs(want) do total[w[1]] = math.max(total[w[1]] or 0, w[2]) end
  return function(name, material, more)
    local need = total[name]
    if more then need = math.max(need or 0, more) end
    local key = name .. (material and ":m:" or ":") .. (need or "")
    memo[key] = memo[key] or to_hand(name, material, need)
    return memo[key]
  end
end

-- What planning the making of `bill` ({[item] = n}) counts as stocked (`stocked`'s shape, for jobs_making). All not in the bill is
-- what it is made of.
local function makings(rec, by, bill)
  local want, taken = {}, {}
  for _, name in ipairs(sorted.keys(bill)) do want[#want + 1] = {name, bill[name]} end
  local of = had(rec, (M.to_hand(rec, by)), want)
  return function(name, used, lacked)
    if used then taken[name] = (taken[name] or 0) + used return end
    return of(name, not bill[name], lacked and lacked + (taken[name] or 0)) - (taken[name] or 0)
  end
end

-- How many of each item an expansion left free for a smelt (what jobs.to_hand's can_gather takes): the pack's rest (`avail`), and the chests'
-- less what it took of them (`used`). With `n`: a smelt takes so many, and the bill's next has the rest.
local function free(rec, to_hand, avail, used)
  local gone = {}
  return function(name, n, want)
    if n then gone[name] = (gone[name] or 0) + n return end
    local off = (used[name] or 0) + (gone[name] or 0)
    return (avail[name] or rec.entity.get_item_count(name)) + to_hand(name, true, want and want + off) - off
  end
end

-- What `want` ({{item, n}, ...}) takes past the pack (`avail`) and what `there(name)` says is to be had, of raw things nothing here gives:
-- {{name, n}, ...}.
local function ungiven(rec, want, avail, there, can_gather)
  local x = handcraft.expand(rec.entity, want, {depth = 9, avail = avail, stock = function(name, used)
    if used then return end
    return there(name)
  end})
  local left, out = free(rec, there, avail, x.used), {}
  for _, name in ipairs(sorted.keys(x.raw)) do
    local n = math.ceil(x.raw[name])
    if not can_gather(name, n, left) then out[#out + 1] = {name, n} end
  end
  return out
end

-- What making `n` more of `item` lacks that neither the pack, the chests it takes from (jobs.to_hand) nor this surface has,
-- in words. Nil when nothing.
local function lacking(rec, item, n, back, unreached, by)
  local to_hand, can_gather = M.to_hand(rec, by)
  local avail, short = {[item] = 0}, {}
  for name, k in pairs(back or {}) do avail[name] = avail[name] or rec.entity.get_item_count(name) + k end
  local of = had(rec, to_hand, {{item, n}}, avail)
  for _, x in ipairs(ungiven(rec, {{item, n}}, avail, function(name, _, more) return unreached and name == item and 0 or of(name, name ~= item, more) end,
    function(name, ...) return not (unreached and name == item) and can_gather(name, ...) end)) do
    short[#short + 1] = x[1] == item and "" or (x[2] .. " more " .. x[1])
  end
  if #short > 0 then return table.concat(short, ", ") end
end

-- The raw things a whole bill ({[item] = n}) takes that neither the pack, those chests nor this surface gives, in one go
-- ("12 wood, coal"): for saying it before a build starts. Nil when nothing. `more(name)`: how many are on their way besides,
-- counted at every level (goals.can_have: what the engineer's machines hold or are making).
function M.bill_lacks(rec, bill, more)
  local want, short = {}, {}
  local to_hand, can_gather = M.to_hand(rec)
  for _, name in ipairs(sorted.keys(bill)) do want[#want + 1] = {name, bill[name]} end
  local of = had(rec, to_hand, want)
  local function there(name, _, lacked) return of(name, not bill[name], lacked) + (more and more(name) or 0) end
  for _, x in ipairs(ungiven(rec, want, {}, there, can_gather)) do short[#short + 1] = x[2] .. " " .. x[1] end
  if #short > 0 then return table.concat(short, ", ") end
end

-- `n` of `item` (normal quality) can't be had here: why (an import names who can bring it), else nil.
local function ghost_unobtainable(rec, item, n, unreached, by)
  local note = M.import_note and M.import_note(rec, item, n)
  if note then return note end
  -- (Nothing is judged before the force's production has been looked at: it reads as empty until then.)
  if not supply.look_over(rec) then return nil end
  local short = lacking(rec, item, n, nil, unreached, by)
  if not short then return nil end
  if not by_build_order(rec) and crafts.give_way(rec, function(back) return not lacking(rec, item, n, back, unreached, by) end) then return nil end
  return "no " .. item .. " to be had here (not makeable or found near home" .. (short ~= "" and ("; " .. short .. " needed") or "") .. ")"
end

P.makings = makings
P.GHOST_CHECKS = GHOST_CHECKS
P.GHOST_JOB_TICKS = GHOST_JOB_TICKS
P.GHOST_MAKING = GHOST_MAKING
P.GHOST_RETRY = GHOST_RETRY
P.GHOST_TICKS = GHOST_TICKS
P.GHOST_TRIES = GHOST_TRIES
P.GHOST_TYPES = GHOST_TYPES
P.GHOST_WAIT = GHOST_WAIT
P.ghost_foot = ghost_foot
P.ghost_refusal = ghost_refusal
P.unsafe_spot = unsafe_spot
P.ghost_unobtainable = ghost_unobtainable

-- Which of `things` (ghosts, or things marked for deconstruction) construction robots can do without the engineer: each must lie in the
-- construction range of a logistic network of the force (or of the engineer's own personal roboport) that has construction robots at
-- all (busy ones too: they are on their way to the marks and ghosts already), and for a ghost no robot was sent to yet the network (a
-- personal roboport: its owner's inventory) must hold the item, counted over all the ghosts left to it, by item and quality. A damaged building
-- (not marked) needs a repair tool in the network. A thing may also be a place with no ghost yet: {type = "spot", valid = true,
-- position, item, per, quality}. Returns {[index] = the network that does it (true when only the robot on its way says so)} for
-- those, how many, the items lacking (sorted) of the ghosts in range that aren't held, and {[index] = the network that lacks it}. `all`: it stops at the first they can't do.
-- A personal roboport (a mobile cell) works only while it holds a usable part of its energy: what its owner's roboport equipment
-- holds plus what the grid's batteries can feed it, at least this fraction of the equipment's capacity. Below it the engineer builds by hand.
local PERSONAL_USABLE = 0.5
local function cell_usable(cell)
  local grid = cell.owner.grid
  if not grid then return false end
  local have, size = grid.available_in_batteries, 0
  for _, eq in ipairs(grid.equipment) do
    if eq.type == "roboport-equipment" then have, size = have + eq.energy, size + eq.max_energy end
  end
  return size > 0 and have >= size * PERSONAL_USABLE
end

local tools
local function repair_tools()
  if not tools then
    tools = {}
    for name in pairs(prototypes.get_item_filtered{{filter = "type", type = "repair-tool"}}) do tools[#tools + 1] = name end
    table.sort(tools)
  end
  return tools
end

function M.robots_share(rec, things, all)
  local e = rec.entity
  local mine = e.valid and e.type == "character" and e.logistic_network or nil
  -- (Per call: a network's cells if it is a personal one, whether a cell is charged, and what is left of each item.)
  local mobile, usable, stock = {}, {}, {}
  local share, n, lacking, lacks = {}, 0, {}, {}
  local function source(net, position)
    if net.all_construction_robots == 0 then return nil end
    local id = net.network_id
    if mobile[id] == nil then
      local first = net.cells[1]
      mobile[id] = first and first.mobile and net.cells or false
    end
    -- (A roboport network found by the construction area covers it: nothing more to ask.)
    if not mobile[id] then return net end
    for _, cell in ipairs(mobile[id]) do
      if cell.is_in_construction_range(position) then
        local owner = cell.owner
        local key = owner.unit_number or owner.name
        if usable[key] == nil then usable[key] = cell_usable(cell) end
        if usable[key] then return net, owner end
      end
    end
  end
  for i, g in ipairs(things) do
    if all and n < i - 1 then break end
    if g.valid then
      local item, per, quality, mend
      local spot = g.type == "spot"
      if g.type == "entity-ghost" or g.type == "tile-ghost" then
        item, per = core_proto.ghost_item(g)
        quality = g.quality.name
      elseif spot then
        item, per, quality = g.item, g.per, g.quality
      elseif g.health and g.health < g.max_health and not g.to_be_deconstructed() then
        mend = true
      end
      local short, by = false, nil
      local function take(net, owner)
        if not net then return false end
        if mend then
          for _, name in ipairs(repair_tools()) do
            if (owner or net).get_item_count(name) > 0 then by = net return true end
          end
          return false
        end
        by = net
        if not item then return true end
        local key = net.network_id .. "/" .. item .. "/" .. quality
        local left = stock[key]
        if not left then
          local wanted = {name = item, quality = quality}
          if owner then left = owner.get_item_count(wanted) else left = net.get_item_count(wanted) end
        end
        if left < per then
          stock[key], short = left, net
          return false
        end
        stock[key] = left - per
        return true
      end
      -- (The networks whose CONSTRUCTION area holds it, in the game's order: wider than the logistic area find_logistic_network_by_position uses.)
      -- (A robot is on its way to it: theirs. Its item is out of the network's count already.)
      local done
      if mend then done = not g.is_registered_for_repair()
      else done = item ~= nil and not spot and not g.is_registered_for_construction() end
      for _, net in ipairs(e.surface.find_logistic_networks_by_construction_area(g.position, e.force)) do
        if done then break end
        done = take(source(net, g.position))
      end
      if not done and mine then done = take(source(mine, g.position)) end
      if done then share[i], n = by or true, n + 1 elseif short then lacking[item], lacks[i] = true, short end
    end
  end
  return share, n, sorted.keys(lacking), lacks
end

-- Whether a machine of the base is making `item` (or has some ready) that an arm puts into a chest network `net` takes from: a mall. MOST chests are
-- looked at. `look`: a table of the caller's for one round of questions, ghost by ghost: the arms are looked for once a network, an item asked once.
local MOST = 200
local function arms_into(net)
  local arms, looked = {}, 0
  for _, list in ipairs({net.providers, net.storages}) do
    for _, chest in ipairs(list) do
      looked = looked + 1
      if looked > MOST then return arms end
      for _, arm in ipairs(chest.unit_number and (feeders.giving(chest, chest.force)) or {}) do arms[#arms + 1] = arm end
    end
  end
  return arms
end
local function gives(arms, item)
  for _, arm in ipairs(arms) do
    local from, held = arm.pickup_target, arm.held_stack
    if held.valid_for_read and held.name == item then return true end
    if from and (making(from, item) or not containers.is_chest(from.type) and takeable(from, item) > 0) then return true end
  end
  return false
end
function M.network_makes(net, item, look)
  local of = look[net.network_id] or {arms = arms_into(net), items = {}}
  look[net.network_id] = of
  if of.items[item] == nil then of.items[item] = gives(of.arms, item) end
  return of.items[item]
end

-- What was destroyed or damaged and is left to the base's robots. Patience, not trust: with no sign of it (no robot sent, no robot of
-- that network built anything, no health gained) for PATIENCE, or left at all for LONGEST, the engineer does it by hand after all.
local PATIENCE, LONGEST = 3 * 3600, 5 * 3600
local KEPT = 60 -- ticks an answer is kept: a wall of hundreds is not asked about part by part and decision by decision
local UNDER = 40 -- tiles round a turret or a wall where an enemy means it goes back by hand at once
local DEFENCE = {["ammo-turret"] = true, ["electric-turret"] = true, ["fluid-turret"] = true, ["artillery-turret"] = true, wall = true, gate = true}

-- (`seen`, of one call: a wall of hundreds is looked round once per CELL, not once per piece.)
local CELL = 16
local function under_attack(rec, type, surface, position, seen)
  if not DEFENCE[type] then return false end
  local cx, cy = math.floor(position.x / CELL), math.floor(position.y / CELL)
  local key = cx .. "," .. cy
  if seen[key] == nil then
    seen[key] = enemies.any_near(surface, rec.entity.force, {x = (cx + 0.5) * CELL, y = (cy + 0.5) * CELL}, UNDER + CELL * 0.75)
  end
  return seen[key]
end

M.under_attack = under_attack

-- Whether the base or the engineer has construction robots at all here: asked before any part is, so that a world without them pays
-- nothing for the look.
local function any_robots(rec, surface)
  local e = rec.entity
  local mine = e.type == "character" and e.surface == surface and e.logistic_network
  if mine and mine.all_construction_robots > 0 then return true end
  for _, net in ipairs(e.force.logistic_networks[surface.name] or {}) do
    if net.all_construction_robots > 0 then return true end
  end
  return false
end

-- Whether a network with construction robots reaches `position`: asked before anything else of a lost part.
local function in_range(rec, surface, position)
  for _, net in ipairs(surface.find_logistic_networks_by_construction_area(position, rec.entity.force)) do
    if net.all_construction_robots > 0 then return true end
  end
  local mine = rec.entity.type == "character" and rec.entity.logistic_network
  if mine and mine.all_construction_robots > 0 then
    for _, cell in ipairs(mine.cells) do
      if cell.is_in_construction_range(position) then return true end
    end
  end
  return false
end

-- A robot of `net` built something: its network is at work (events_build).
function M.network_worked(net)
  if not net then return end
  local progress = storage.robot_progress or {}
  storage.robot_progress = progress
  -- (A network's id changes when a roboport is added or lost: what says nothing any more is dropped.)
  for id, tick in pairs(progress) do
    if game.tick - tick > PATIENCE then progress[id] = nil end
  end
  progress[net.network_id] = game.tick
end

-- Whether to leave `key` of `state` ({since, gave_up}) to `net` still; `sign`: it moves right now.
local function patient(state, key, net, sign)
  local t = state.since[key] or {first = game.tick, last = game.tick}
  state.since[key] = t
  if sign then t.last = game.tick end
  local built = net ~= true and (storage.robot_progress or {})[net.network_id]
  if game.tick - math.max(t.last, built or t.last) <= PATIENCE and game.tick - t.first <= LONGEST then return true end
  state.gave_up[key] = true
  return false
end

local function said(rec, before, state)
  local n = table_size(state.left)
  if before == 0 and n > 0 then
    gui.note(rec.id, "The base's construction robots are putting back " .. n .. (n == 1 and " thing" or " things") .. "; I leave " ..
      (n == 1 and "it" or "those") .. " to them.")
  end
end

-- What becomes of `holder.robots` (keep-busy's works or a goal, knowledge/parts.lua) for `lost` (parts.lost), worked out without
-- changing anything: the new record and the spots that need a ghost ({key, part, spot}), which its `left` hasn't yet. nil: there is
-- none to keep. While the record there is young it is that one, with no spots.
local function work_out(rec, holder, lost)
  if #lost == 0 then return nil end
  local old = holder.robots
  if old and game.tick < old.at + KEPT and old.n == #lost then return old end
  local surface, force = game.surfaces[holder.surface], rec.entity.force
  if not (surface and surface == rec.entity.surface and any_robots(rec, surface)) then return nil end
  local state = {at = game.tick, n = #lost, left = {}, since = {}, gave_up = {}}
  local things, asked, seen, spots = {}, {}, {}, {}
  for _, x in ipairs(lost) do
    local key, part = x[1], x[2]
    if old then
      local t = old.since[key]
      state.since[key], state.gave_up[key] = t and {first = t.first, last = t.last}, old.gave_up[key]
    end
    local position = {x = part.x, y = part.y}
    local items = prototypes.entity[part.name].items_to_place_this
    if items and not state.gave_up[key] and in_range(rec, surface, position)
        and not under_attack(rec, part.type, surface, position, seen) then
      local ghost = surface.find_entities_filtered{ghost_name = part.name, position = position, force = force}[1]
        or {type = "spot", valid = true, position = position, item = items[1].name, per = items[1].count or 1,
          quality = part.quality or "normal"}
      things[#things + 1], asked[#asked + 1] = ghost, {key, part}
    end
  end
  local share = M.robots_share(rec, things)
  for i, x in ipairs(asked) do
    local key, part, g = x[1], x[2], things[i]
    local spot = g.type == "spot"
    -- (Whether it can be built there is asked last, of those a network would take.)
    if share[i] and (not spot or util.can_build(surface, force, part.name, g.position, (part.dir or 0) / 4)) and patient(state, key, share[i], not spot and not g.is_registered_for_construction()) then
      if spot then spots[#spots + 1] = {key, part, g} else state.left[key] = true end
    end
  end
  return state, spots
end

-- Which of `lost` the robots put back if they are left to them: {[key] = true}. Asks: changes nothing, tells nobody.
function M.robots_would(rec, holder, lost)
  local state, spots = work_out(rec, holder, lost)
  if not state then return {} end
  for _, x in ipairs(spots or {}) do state.left[x[1]] = true end
  return state.left
end

-- The same, and leaves them: a ghost where the game left none (or it ran out), as a player would, since when is noted in
-- `holder.robots`, said once.
function M.robots_leave(rec, holder, lost)
  local old = holder.robots
  local state, spots = work_out(rec, holder, lost)
  if not state then holder.robots = nil return {} end
  if not spots then return state.left end
  local surface, force = game.surfaces[holder.surface], rec.entity.force
  for _, x in ipairs(spots) do
    local key, part, g = x[1], x[2], x[3]
    local ghost = build_site.ghost(surface, {name = part.name, quality = g.quality, force = force, position = g.position,
      direction = part.dir or 0, type = part.belt_type, raise_built = true})
    if ghost and part.recipe then core_proto.set_recipe(ghost, part.recipe) end
    state.left[key] = ghost and true or nil
  end
  holder.robots = state
  said(rec, old and table_size(old.left) or 0, state)
  return state.left
end

-- Of the damaged buildings `entities`, those the robots mend: {[unit_number] = true}.
function M.robots_mend(rec, entities)
  local d = rec.defense
  if #entities == 0 then
    if d then d.robots = nil end
    return {}
  end
  if not any_robots(rec, rec.entity.surface) then d.robots = nil return {} end
  local old = d.robots
  local state = {left = {}, since = {}, gave_up = {}, health = {}}
  local things, seen = {}, {}
  for _, ent in ipairs(entities) do
    local unit = ent.unit_number
    if old then state.since[unit], state.gave_up[unit] = old.since[unit], old.gave_up[unit] end
    if ent.valid and not state.gave_up[unit] and ent.surface == rec.entity.surface
        and not under_attack(rec, ent.type, ent.surface, ent.position, seen) then
      things[#things + 1] = ent
    end
  end
  local share = M.robots_share(rec, things)
  for i, ent in ipairs(things) do
    local unit = ent.unit_number
    state.health[unit] = ent.health
    local gained = old and old.health[unit] and ent.health > old.health[unit]
    if share[i] and patient(state, unit, share[i], gained or not ent.is_registered_for_repair()) then state.left[unit] = true end
  end
  d.robots = state
  said(rec, old and table_size(old.left) or 0, state)
  return state.left
end

-- Whether construction robots can do all of `things` without the engineer.
function M.robots_cover(rec, things)
  local _, n = M.robots_share(rec, things, true)
  return n > 0 and n == #things
end

return P
