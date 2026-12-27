-- Guards, the record: one a place and a force (storage.guard), never one an engineer, and which places are named: where something of
-- ours was lost or bitten, where the cloud nears a nest, what was damaged. combat/guards.lua, its engine, decides what is done about a
-- place; this only keeps, here so that jobs, the crew and the readings can read it.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local built = require("scripts.core.built")
local arms = require("scripts.knowledge.arms")
local parts = require("scripts.knowledge.parts")
local sorted = require("scripts.core.sorted")
local job_chain = require("scripts.core.job_chain")
local raids = require("scripts.knowledge.raids")
local M = {}

local A_TURRETS_WORTH = 5 -- what the nests send changing by this changes the raid by a turret's worth (9, over 1.75)
local CELL = 32        -- a place is a cell of the map, as the hunt's (combat/sally)
local MERGE = 20       -- ...and what is this near one of the next cell is that one
M.COVER = 15           -- the turrets this near a place's middle are its own
local EARLIER = 3      -- ...and those this near a middle it had before, of which it keeps so many
M.NEAR_HOME = 250      -- nothing farther than this from every engineer's home is noted
M.URGENT = 30 * 60     -- a loss holds the mod's lesser rounds back this long (job/jobs_break)
M.MEMORY = 60 * 3600   -- what stood at a place is put back within this long
local MOST = 96        -- places a surface and force; the one longest quiet goes first
local READ_KEPT = 10 * 3600 -- what an engineer read of the nests toward a place counts this long
local REPAIRS_MOST = 80
local RINGS_MOST = 8
local SPEND_TICKS = 10 * 3600
local CLAIM = 2 * 60 * 60 -- ticks a claim lasts past its last look with no job of it in the chain (crafting in between)

local function all()
  storage.guard = storage.guard or {}
  return storage.guard
end
-- What defends and so is never what is defended: turrets of every kind and owner, and the walls, gates and mines a ring or a hand puts
-- round them. The cloud's spot is measured from nothing of these (auto/pollution): the guard's own turret was the building nearest the
-- nest, so each reading put the spot 10 tiles past the last one put up, all the way to the nest, and walls would walk the same way.
M.DEFENCES = {"ammo-turret", "electric-turret", "fluid-turret", "artillery-turret", "turret", "wall", "gate", "land-mine"}
-- What an earlier middle isn't kept for: turrets, and what only passes by or runs out to them. (A wall counts here: one bitten is a
-- front, and no guard puts walls up.)
local NOT_KEPT = {["ammo-turret"] = true, ["electric-turret"] = true, ["fluid-turret"] = true, ["artillery-turret"] = true,
  turret = true, ["land-mine"] = true, ["electric-pole"] = true, character = true, car = true, ["spider-vehicle"] = true,
  ["construction-robot"] = true, ["logistic-robot"] = true, ["combat-robot"] = true, ["entity-ghost"] = true}

-- (Every key of the table: a place's by its cell, the rings' and the spending's by their names.)
local function key_of(surface, force, what) return surface .. ":" .. force .. ":" .. what end
local function cell_of(surface, force, cx, cy) return key_of(surface, force, cx .. ":" .. cy) end

-- The place at `pos`: its cell's, else one of the next cells' within MERGE; nil when none.
function M.at(surface, force, pos)
  local t = storage.guard
  if not t then return nil end
  local cx, cy = math.floor(pos.x / CELL), math.floor(pos.y / CELL)
  local own = t[cell_of(surface, force, cx, cy)]
  if own then return own end
  local best, best_d
  for dx = -1, 1 do
    for dy = -1, 1 do
      local p = t[cell_of(surface, force, cx + dx, cy + dy)]
      local d = p and util.distance(p.position, pos)
      if d and d <= MERGE and (not best_d or d < best_d) then best, best_d = p, d end
    end
  end
  return best
end

local function within(spots, at)
  for _, spot in ipairs(spots or {}) do
    if util.distance(spot, at) <= M.COVER then return true end
  end
  return false
end

-- Whether what stands at `at` counts for `p`: within COVER of its middle, or of an earlier one it kept.
function M.covers(p, at) return util.distance(p.position, at) <= M.COVER or within(p.also, at) end

-- Whether anything but turrets and what passes by stands within COVER of `at`: a middle turrets alone stand round (one an older build
-- walked out toward a nest) isn't kept, and they count for nothing.
function M.kept(surface, force, at)
  for _, x in ipairs(game.surfaces[surface].find_entities_filtered{position = at, radius = M.COVER, force = game.forces[force]}) do
    if not NOT_KEPT[x.type] then return true end
  end
  return false
end

-- `p`'s middle goes to `to`. Where that leaves turrets of the old one behind, the old one is kept and they count on (M.kept): without
-- it as many again would go up.
local function move(p, to)
  if to.x == p.position.x and to.y == p.position.y then return end
  local there = game.surfaces[p.surface].find_entities_filtered{position = p.position, radius = M.COVER, force = game.forces[p.force],
    type = arms.DEFENDER_TYPES}
  for _, t in ipairs(there) do
    if util.distance(to, t.position) > M.COVER and not within(p.also, t.position) then
      if not M.kept(p.surface, p.force, p.position) then break end
      p.also = p.also or {}
      p.also[#p.also + 1] = p.position
      if #p.also > EARLIER then table.remove(p.also, 1) end
      break
    end
  end
  p.position, p.stand = to, nil
end

-- Which place a turret at `at` ({x, y}) holds, as a function of `at`: one something was lost at lately or the cloud is at, that it
-- can fire on; else nil. The record is read once: each turret then asks only the places of its own square (there are bases with a
-- thousand).
function M.holder(surface, force)
  local squares = {}
  for _, p in ipairs(M.list(surface, force)) do
    if p.cloud or (p.lost_at and game.tick - p.lost_at < M.MEMORY) then
      local spots = {p.position}
      for _, was in ipairs(p.also or {}) do spots[#spots + 1] = was end
      for _, spot in ipairs(spots) do
        for cx = math.floor((spot.x - M.COVER) / CELL), math.floor((spot.x + M.COVER) / CELL) do
          squares[cx] = squares[cx] or {}
          for cy = math.floor((spot.y - M.COVER) / CELL), math.floor((spot.y + M.COVER) / CELL) do
            squares[cx][cy] = squares[cx][cy] or {}
            table.insert(squares[cx][cy], p)
          end
        end
      end
    end
  end
  return function(at)
    local column = squares[math.floor(at.x / CELL)]
    for _, p in ipairs(column and column[math.floor(at.y / CELL)] or {}) do
      if M.covers(p, at) then return p end
    end
  end
end

-- Every place of a surface and force, by key.
function M.list(surface, force)
  local out = {}
  local prefix = key_of(surface, force, "")
  for key, p in pairs(storage.guard or {}) do
    if p.position and key:sub(1, #prefix) == prefix then out[#out + 1] = p end
  end
  table.sort(out, function(a, b) return a.key < b.key end)
  return out
end

function M.drop(p) all()[p.key] = nil end

local function make(surface, force, pos)
  local p = M.at(surface, force, pos)
  if p then return p end
  local list = M.list(surface, force)
  if #list >= MOST then
    local quiet
    for _, q in ipairs(list) do
      if not (q.down or q.repairs or q.taken) and (not quiet or (q.seen or 0) < (quiet.seen or 0)) then quiet = q end
    end
    M.drop(quiet or list[1])
  end
  local key = cell_of(surface, force, math.floor(pos.x / CELL), math.floor(pos.y / CELL))
  p = {key = key, surface = surface, force = force, position = {x = pos.x, y = pos.y}, seen = game.tick, due = true}
  all()[key] = p
  return p
end

-- Whether some engineer of this force on this surface lives within NEAR_HOME of `pos`.
local function somebody_near(entity)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e = rec.entity
    if e and e.valid and e.force == entity.force and e.surface == entity.surface and util.distance(entity.position, locate.home(rec)) < M.NEAR_HOME then
      return true
    end
  end
  return false
end

-- The group that gathered toward `pos` most lately, if one did: where it gathered is at its nests.
local function nest_for(surface, pos)
  local list = (storage.guard_gathered or {})[surface]
  for i = #(list or {}), 1, -1 do
    if util.distance(list[i].to, pos) <= 80 then return list[i].from end
  end
end

-- A group of the enemy's gathered, at its nests, with somewhere to go.
function M.gathered(group)
  if not (group and group.valid) then return end
  local command = group.command
  local to = command and (command.destination or (command.target and command.target.valid and command.target.position))
  if not to then return end
  local surface = group.surface.index
  storage.guard_gathered = storage.guard_gathered or {}
  local list = storage.guard_gathered[surface] or {}
  storage.guard_gathered[surface] = list
  list[#list + 1] = {to = {x = to.x, y = to.y}, from = util.pos(group.position), tick = game.tick}
  if #list > 8 then table.remove(list, 1) end
end

-- The engineer whose own `entity` is (it built it, or was given it), by id; nil: nobody's.
function M.owner_of(entity)
  for _, id in ipairs(util.engineer_order()) do
    if (storage.engineers[id].built or {})[entity.unit_number] then return id end
  end
end

-- A turret a clear put down (combat/guards.placed) is the clear's: bitten or lost, no guard answers it, and it is none of what stood.
local function cleared(entity) return (storage.clear_turrets or {})[entity.unit_number] ~= nil end

function M.clears(entity)
  storage.clear_turrets = storage.clear_turrets or {}
  for unit, t in pairs(storage.clear_turrets) do
    if not t.valid then storage.clear_turrets[unit] = nil end
  end
  storage.clear_turrets[entity.unit_number] = entity
end

-- Something of ours was destroyed (by `cause`). A turret: as many as stood there are to stand again, and it is what the robots put
-- back; its enemy is counted once for each time it took one that had been put back since (`p.put`).
function M.lost(entity, cause)
  if not (entity and entity.valid and entity.force and somebody_near(entity)) then return end
  if cleared(entity) then return end
  local surface, force, at = entity.surface, entity.force, {x = entity.position.x, y = entity.position.y}
  local p = make(surface.index, force.index, at)
  p.lost_at, p.seen, p.due, p.urgent_until, p.named = game.tick, game.tick, true, game.tick + M.URGENT, "loss"
  p.taken, p.taken_told = nil, nil
  p.nest = nest_for(surface.index, at) or p.nest
  -- (Turrets go where the loss is: one the place's own wouldn't cover moves its middle there.)
  if util.distance(p.position, at) > M.COVER then move(p, at) end
  p.stand = nil
  if entity.type ~= "ammo-turret" then return end
  local stood = 1
  for _, t in ipairs(arms.defenders(surface, force, at, M.COVER)) do
    if t ~= entity and not cleared(t) then stood = stood + 1 end
  end
  if stood > (p.stood or 0) then
    p.stood = stood
    move(p, at)
  end
  local unit = cause and cause.valid and cause.unit_number
  if unit then
    p.slain = p.slain or {}
    local x = p.slain[unit] or {n = 0, enemy = cause}
    if x.n == 0 or (p.put or 0) > x.tick then x.n = x.n + 1 end
    x.tick, x.turret, x.beside = game.tick, entity.name, stood - 1
    p.slain[unit] = x
  end
  local key = parts.tile_key(entity.position)
  p.down = p.down or {surface = surface.name, parts = {}}
  p.down.parts[key] = {name = entity.name, type = entity.type, x = at.x, y = at.y, dir = entity.direction, quality = entity.quality.name,
    mine = M.owner_of(entity)}
  local robots = p.down.robots
  if robots then robots.since[key], robots.gave_up[key] = nil, nil end
end

-- Something of ours was bitten by `cause` with `attackers` enemies round it: the raid counted there is the attackers' group, else those.
function M.bitten(entity, cause, attackers)
  if not (entity and entity.valid and entity.force and somebody_near(entity)) or cleared(entity) then return end
  local surface, force = entity.surface.index, entity.force.index
  local p = make(surface, force, entity.position)
  p.seen, p.due, p.named = game.tick, true, p.named == "loss" and "loss" or "bite"
  p.taken, p.taken_told = nil, nil
  if p.counted and game.tick - p.counted < 60 then return end
  p.counted = game.tick
  -- (Whose it is: not every kind of thing has an owner to ask for.)
  local ok, user = pcall(function() return entity.last_user end)
  p.user = ok and user and user.index or p.user
  p.nest = nest_for(surface, entity.position) or p.nest
  local n, kinds = attackers or 0, nil
  local members, theirs = raids.group(cause)
  if members and members >= n then n, kinds = members, theirs end
  if not kinds and cause and cause.valid and prototypes.entity[cause.name] then kinds = {[cause.name] = n} end
  if n > (p.raid and p.raid.n or 0) then p.raid = {n = n, kinds = kinds, tick = game.tick} end
end

-- Something of ours was damaged (bitten, or run into by a vehicle of ours): on the place's list until it is mended or gone.
function M.damaged(entity)
  local unit = entity.valid and entity.unit_number
  if not unit then return end
  local p = M.at(entity.surface.index, entity.force.index, entity.position)
  if not p then
    if not somebody_near(entity) then return end
    p = make(entity.surface.index, entity.force.index, entity.position)
  end
  p.repairs = p.repairs or {}
  if not p.repairs[unit] then
    p.repairs_n = p.repairs_n or 0
    if p.repairs_n >= REPAIRS_MOST then return end
    p.repairs[unit], p.repairs_n = entity, p.repairs_n + 1
  end
  p.seen = game.tick
end

-- What is mended or gone is struck off `p`'s list.
local function strike(p)
  local n = 0
  for unit, ent in pairs(p.repairs or {}) do
    if ent.valid and ent.health < ent.max_health then n = n + 1 else p.repairs[unit] = nil end
  end
  p.repairs_n = n
  if n == 0 then p.repairs, p.repairs_n, p.mender = nil, nil, nil end
end

local function reaches(rec, p)
  local e = rec.entity
  return e and e.valid and p.surface == e.surface.index and p.force == e.force.index and util.distance(p.position, locate.home(rec)) < M.NEAR_HOME
end

-- Whether another engineer than `rec` has `claim` ({id, tick}) on a place: it claimed or looked a moment ago, or a job of its chain
-- answers `is`.
function M.held(rec, claim, is)
  if not claim or claim.id == rec.id then return false end
  local other = storage.engineers[claim.id]
  if not (other and other.entity and other.entity.valid) then return false end
  return game.tick - claim.tick < CLAIM or (is ~= nil and job_chain.find(other, is) ~= nil)
end

-- The damaged buildings within `rec`'s reach, by unit number, in order. `others` too: also those another engineer is mending (an order).
function M.broken(rec, others)
  local out = {}
  local e = rec.entity
  if not (e and e.valid) then return out end
  for _, p in ipairs(M.list(e.surface.index, e.force.index)) do
    if p.repairs then
      strike(p)
      if p.repairs and reaches(rec, p) and (others or not M.held(rec, p.mender)) then
        for _, unit in ipairs(sorted.keys(p.repairs)) do out[#out + 1] = p.repairs[unit] end
      end
    end
  end
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end

-- `rec` sets out to mend `list`: the places of those are its.
function M.mend(rec, list)
  for _, ent in ipairs(list) do
    local p = ent.valid and M.at(rec.entity.surface.index, rec.entity.force.index, ent.position)
    if p then p.mender = {id = rec.id, tick = game.tick} end
  end
end

-- `list` isn't taken up again until it is hit again (a player stopped the repair).
function M.forget_damage(rec, list)
  local e = rec.entity
  if not (e and e.valid) then return end
  for _, ent in ipairs(list) do
    if ent.valid then
      for _, p in ipairs(M.list(e.surface.index, e.force.index)) do
        if p.repairs then p.repairs[ent.unit_number] = nil strike(p) end
      end
    end
  end
end

-- Whether `unit` is on a list within reach of `rec` and still damaged.
function M.damaged_unit(rec, unit)
  local e = rec.entity
  if not (e and e.valid) then return false end
  for _, p in ipairs(M.list(e.surface.index, e.force.index)) do
    local ent = p.repairs and p.repairs[unit]
    if ent and ent.valid then return ent.health < ent.max_health end
  end
  return false
end

-- What was destroyed within reach of `rec`, place by place: what the robots may put back (jobs_ghost_rules counts it).
function M.downs(rec)
  local out = {}
  local e = rec.entity
  if not (e and e.valid) then return out end
  for _, p in ipairs(M.list(e.surface.index, e.force.index)) do
    if p.down then out[#out + 1] = p.down end
  end
  return out
end

-- A construction robot built `entity`: a destroyed turret of an engineer's put back is its own again.
function M.robot_built(entity)
  if not (entity and entity.valid and entity.type == "ammo-turret") then return end
  local key = parts.tile_key(entity.position)
  for _, p in ipairs(M.list(entity.surface.index, entity.force.index)) do
    local part = p.down and p.down.parts[key]
    if part and part.name == entity.name then
      part.unit, p.put = entity.unit_number, game.tick
      local rec = part.mine and storage.engineers[part.mine]
      if rec then built.add(rec, entity) end
    end
  end
end

-- A player removed `ghost`: a destroyed turret of theirs isn't wanted there any more.
function M.ghost_taken(ghost)
  if not (ghost and ghost.valid and ghost.type == "entity-ghost" and ghost.ghost_type == "ammo-turret") then return end
  local key = parts.tile_key(ghost.position)
  for _, p in ipairs(M.list(ghost.surface.index, ghost.force.index)) do
    local part = p.down and p.down.parts[key]
    if part and part.name == ghost.ghost_name then
      p.down.parts[key], p.stood = nil, (p.stood or 1) - 1
      if p.stood <= 0 then p.stood, p.down = nil, nil end
    end
  end
end

-- The turret `entity` was taken out on purpose (`by`: the player whose hand or mark it is, or true: somebody's order): it isn't put
-- back, and no more go up there until something there is bitten or lost again.
function M.taken(entity, by)
  if not (by and entity and entity.valid and entity.type == "ammo-turret") then return end
  local surface, force, pos = entity.surface.index, entity.force.index, entity.position
  local near = M.at(surface, force, pos)
  -- (Not M.list: it sorts, and a planner marks turrets by the hundred.)
  for _, p in pairs(storage.guard or {}) do
    if p.position and p.surface == surface and p.force == force and (p == near or M.covers(p, pos)) then
      p.taken, p.due, p.stood, p.down, p.stand = game.tick, true, nil, nil, nil
    end
  end
end

-- A ring of turrets ordered round `center` (fortify): inside it the guard builds nothing.
function M.ring(rec, center, reach, turrets)
  local surface, force = rec.entity.surface.index, rec.entity.force.index
  local key = key_of(surface, force, "rings")
  local list = all()[key] or {}
  all()[key] = list
  for i = #list, 1, -1 do
    if util.distance(list[i], center) <= reach then table.remove(list, i) end
  end
  list[#list + 1] = {x = center.x, y = center.y, reach = reach, turrets = turrets, by = rec.id, tick = game.tick}
  if #list > RINGS_MOST then table.remove(list, 1) end
  for _, p in ipairs(M.list(surface, force)) do
    if util.distance(p.position, center) <= reach then p.due, p.by, p.stand = true, nil, nil end
  end
end

-- The ring `p` stands in, or nil.
function M.ring_of(p)
  local list = (storage.guard or {})[key_of(p.surface, p.force, "rings")]
  for i = #(list or {}), 1, -1 do
    if util.distance(list[i], p.position) <= list[i].reach then return list[i], i end
  end
end
function M.ring_gone(p, i) table.remove(all()[key_of(p.surface, p.force, "rings")], i) end

-- A reading of the cloud by engineer `by`: the spots toward the nests (`spots`: {x, y, near}, the nearest nest's first) are places, those
-- it named before and no longer does are not. A place whose nests (`threats`) changed since it was looked at is due.
function M.cloud(surface, force, by, spots, threats)
  local named = {}
  for i, spot in ipairs(spots) do
    local p = make(surface, force, spot)
    named[p] = true
    if not (p.cloud and p.cloud.by == by) then p.due = true end
    p.cloud = {by = by, near = spot.near, order = i}
    p.seen = game.tick
    if not (p.lost_at or p.raid or p.repairs) then
      move(p, {x = spot.x, y = spot.y})
      p.named = "cloud"
    end
  end
  for _, p in ipairs(M.list(surface, force)) do
    if p.cloud and p.cloud.by == by and not named[p] then
      p.cloud = nil
      if not (p.lost_at or p.raid or p.repairs or p.taken) then M.drop(p) end
    end
    local n, unit, nest, d = raids.nests(threats, p.position)
    p.from = p.from or {}
    p.from[by] = {n = n, unit = unit, nest = nest and {x = nest.x, y = nest.y}, d = d, tick = game.tick}
    if p.nests_seen then
      local most, kind = M.nests(p)
      if kind ~= p.kind_seen or math.abs(most - p.nests_seen) >= A_TURRETS_WORTH then p.due = true end
    end
  end
end

-- The nests that send raids at `p`, as raids.nests answers: of what each engineer read of them lately (`p.from`) and of `threats`,
-- the reading that has the most.
function M.nests(p, threats)
  local n, unit, nest, d = raids.nests(threats, p.position)
  for _, by in ipairs(sorted.keys(p.from or {})) do
    local x = p.from[by]
    if x.n > n and game.tick - x.tick < READ_KEPT then n, unit, nest, d = x.n, x.unit, x.nest, x.d end
  end
  return n, unit, nest, d
end

-- The places the cloud names, the nearest nest's first: {x, y, near}.
function M.spots(surface, force)
  local list = {}
  for _, p in ipairs(M.list(surface, force)) do
    if p.cloud then list[#list + 1] = p end
  end
  table.sort(list, function(a, b)
    if a.cloud.order ~= b.cloud.order then return a.cloud.order < b.cloud.order end
    return a.key < b.key
  end)
  local out = {}
  for i, p in ipairs(list) do out[i] = {x = p.position.x, y = p.position.y, near = p.cloud.near, place = p} end
  return out
end

-- Whether a loss `rec` could see to is fresh: what job/jobs_break holds the lesser rounds back for. Only while keep-busy, whose look
-- sends for the turrets, is on and will look.
function M.due(rec)
  if not (storage.keep_busy or {})[rec.id] or game.tick < ((rec.auto or {}).pause_until or 0) then return false end
  for _, p in pairs(storage.guard or {}) do
    if (p.urgent_until or 0) > game.tick and reaches(rec, p) and not (p.by and p.by ~= rec.id) then return true end
  end
  return false
end

-- Whether a building was lost within reach of `rec` lately enough to be put back.
function M.any_lost(rec)
  local e = rec.entity
  if not (e and e.valid) then return false end
  for _, p in ipairs(M.list(e.surface.index, e.force.index)) do
    if p.lost_at and game.tick - p.lost_at < M.MEMORY and reaches(rec, p) then return true end
  end
  return false
end

-- The iron plates put into pairs after the first, in the last ten minutes, and when the last were.
function M.spent(surface, force)
  local total, last = 0, nil
  for _, x in ipairs((storage.guard or {})[key_of(surface, force, "spent")] or {}) do
    if game.tick - x.tick < SPEND_TICKS then total, last = total + x.plates, x.tick end
  end
  return total, last
end
function M.spend(surface, force, plates)
  local key = key_of(surface, force, "spent")
  local list = all()[key] or {}
  all()[key] = list
  while list[1] and game.tick - list[1].tick >= SPEND_TICKS do table.remove(list, 1) end
  list[#list + 1] = {tick = game.tick, plates = plates}
end

-- The place that stood `turret` up or fills it (the guard's turret): its own, within COVER, and looked at; else nil.
function M.of_guard(turret)
  local p = M.at(turret.surface.index, turret.force.index, turret.position)
  if p and p.each and M.covers(p, turret.position) then return p end
end

-- The magazines a turret is filled to, and under how many it counts as low: what the raid at its place calls for, ten at least and never
-- more than `most`; a turret at no place keeps `most` and `low`.
function M.fill(turret, most, low)
  local p = M.of_guard(turret)
  if not p then return most, low end
  local fill = math.min(p.each, most)
  return fill, math.min(low, math.ceil(fill / 2))
end

-- The word of `rec`'s upkeep on the turrets it has to load: `dry`, no magazines for them are to be had or made (false: there are).
-- Kept on the places whose ammo turrets stand empty; combat/guards answers from it (M.covered).
function M.dry(rec, low, dry)
  for _, l in ipairs(low) do
    local t = l.t
    if l.n == 0 and t.type == "ammo-turret" then
      local p = M.at(t.surface.index, t.force.index, t.position)
      local ring = p and M.ring_of(p)
      if p and (M.covers(p, t.position) or (ring and util.distance(ring, t.position) <= ring.reach)) then
        p.dry, p.dry_by = dry and game.tick or nil, rec.id
      end
    end
  end
end

-- An older save's per-engineer lists (`auto.attacks`, `defense.repairs`, of every planet) become places. Once; then they are gone.
function M.take_in(rec)
  local force = rec.entity and rec.entity.valid and rec.entity.force
  if not force then
    local player = locate.player_of(rec.owner or 0) -- (this runs as a save loads: a raise here and it doesn't open)
    force = player and player.force or game.forces.player
  end
  local here = rec.entity and rec.entity.valid and rec.entity.surface.name or rec.died_on
  local autos = {}
  if rec.auto then autos[#autos + 1] = {rec.auto_at or here, rec.auto} end
  for _, name in ipairs(sorted.keys(rec.auto_by_surface or {})) do autos[#autos + 1] = {name, rec.auto_by_surface[name]} end
  for _, x in ipairs(autos) do
    local surface, state = game.surfaces[x[1] or ""], x[2]
    for _, a in ipairs(surface and state.attacks or {}) do
      local p = make(surface.index, force.index, a.position)
      p.lost_at, p.named, p.stood, p.down = a.tick, "loss", a.want, a.down
    end
    state.attacks, state.no_turret_room = nil, nil
  end
  local wars = {rec.defense}
  for _, name in ipairs(sorted.keys(rec.defense_by_surface or {})) do wars[#wars + 1] = rec.defense_by_surface[name] end
  for _, d in ipairs(wars) do
    for _, unit in ipairs(sorted.keys(d.repairs or {})) do
      local ent = d.repairs[unit]
      if ent.valid then
        local p = make(ent.surface.index, ent.force.index, ent.position)
        p.repairs = p.repairs or {}
        p.repairs[unit], p.repairs_n = ent, (p.repairs_n or 0) + 1
      end
    end
    d.repairs, d.repairs_n = nil, nil
  end
  -- (A ring ordered before this: still not to be built into. Once: this runs again at each change of the game's mods, and the
  -- order is kept for the status.)
  local ring = rec.defense and rec.defense.fortify
  if ring and ring.reach and not ring.recorded and rec.entity and rec.entity.valid then
    M.ring(rec, ring, ring.reach, ring.turrets)
    rec.defense.fortify.recorded = true
  end
end

return M
