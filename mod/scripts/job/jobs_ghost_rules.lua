-- Job part, ghost rules: which ghosts the build job may take, their items, footprint, refusals.
local base_ready = require("scripts.job.jobs_own_stock").base_ready
local handcraft = require("scripts.core.handcraft")
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local goals = require("scripts.production.goals")
local site = require("scripts.production.site")
local jobs_walking = require("scripts.job.jobs_walking")
local crafts = require("scripts.job.crafts")
local by_build_order = require("scripts.job.jobs_policy").by_build_order
local check_safe = jobs_walking.check_safe

local P = {}

---------------------------------------------------------------------------
-- Ghosts (the build_ghosts tool): planned buildings and tiles of the engineer's force, from a pasted
-- blueprint or a planner mod, built like a player would: the item that places each one is got (held,
-- crafted, the engineer's own chests, gathered: autopilot's get_items through M.get_items, set by
-- tools.lua), then the ghost is revived, which keeps its direction, quality and settings (recipe, filters).
-- Only ghosts placed by the owner, a player who may talk to this engineer, or no player (last_user nil: a
-- script's or planner's ghost, or one whose player was removed from the save); never in a tower's planting
-- area, a goal's area, or where it would freeze without heat: those are reported. Each ghost is checked when
-- its turn comes (at most GHOST_CHECKS a tick), so a big blueprint never stalls a tick.

local GHOST_TYPES = {"entity-ghost", "tile-ghost"}

local GHOST_WAIT = 2 * 60 * 60     -- waiting this long for an item with nothing to do about it: skip its ghosts

local GHOST_TICKS = 5 * 60 * 60    -- one ghost taking longer than this (getting its item, walking): its item skipped

local GHOST_MAKING = 3 * 60 * 60   -- one job getting an item (a mine, a steps trip) running longer: its item skipped

local GHOST_JOB_TICKS = 30 * 60 * 60 -- the whole job: past this it ends with what's done (the rest left)

local GHOST_TRIES = 12             -- jobs to get an item without building any ghost of it: skipped

local GHOST_RETRY = 60             -- waiting (smelting, drills): look again this many ticks later

local GHOST_CHECKS = 20            -- ghosts checked (and skipped) at most a tick

-- Whether the engineer may build `ghost` for its owner: last_user nil (a script or planner mod's ghost, or
-- a player no longer in the save), the owner, or a player allowed to talk to this engineer (access.may_talk).
function M.ghost_allowed(rec, ghost, by_player)
  local user = ghost.last_user
  if not user then return true end
  if not by_player then return util.may_use(rec, user) end
  local index = user.index
  if by_player[index] == nil then by_player[index] = not not util.may_use(rec, user) end
  return by_player[index]
end

-- The item (name, count) that places a ghost, or nil.
function M.ghost_item(ghost)
  local place = ghost.ghost_prototype.items_to_place_this
  local first = place and place[1]
  return first and first.name, first and (first.count or 1)
end

local function ghost_foot(ghost)
  local p = ghost.position
  if ghost.type == "entity-ghost" then
    return site.footprint(ghost.ghost_prototype, p, util.direction_index(ghost.direction) or 0)
  end
  return {left_top = {x = p.x - 0.45, y = p.y - 0.45}, right_bottom = {x = p.x + 0.45, y = p.y + 0.45}}
end

-- The goal reservation the ghost is in (goals.reservation), read live, or nil.
function M.ghost_reserved(rec, ghost, own)
  return goals.reservation(rec, rec.entity.surface.name, ghost_foot(ghost), own)
end

-- Why a ghost can't be built here whatever the engineer holds (owner's intent and the planet), else nil.
-- `job.safe`: check_safe per chunk: true, or why not.
local function ghost_refusal(rec, job, ghost)
  if not M.ghost_allowed(rec, ghost) then return "placed by a player who can't use this engineer" end
  local e, p = rec.entity, ghost.position
  if not M.ghost_item(ghost) then return "no item places it" end
  local reserved = M.ghost_reserved(rec, ghost, job.goal)
  if reserved then return reserved.why end
  if ghost.type == "entity-ghost" then
    local proto, dir = ghost.ghost_prototype, util.direction_index(ghost.direction) or 0
    if site.tower_refusal(e.surface, e.force, proto.name, p, dir) then return "in an agricultural tower's planting area" end
    if not site.stays_warm(e.surface, proto.name, p, dir) then
      return "it would freeze there: no heat source reaches it"
    end
  end
  local chunk = math.floor(p.x / 32) .. "," .. math.floor(p.y / 32)
  if job.safe[chunk] == nil then
    local ok, err = pcall(check_safe, rec, {x = math.floor(p.x / 32) * 32 + 16, y = math.floor(p.y / 32) * 32 + 16})
    if not ok then util.unexpected("whether a ghost's place is safe", err) end
    job.safe[chunk] = ok or (type(err) == "table" and err.expected and "too dangerous there (enemies)" or "I couldn't tell whether it is safe there")
  end
  if job.safe[chunk] ~= true then return job.safe[chunk] or "too dangerous there (enemies)" end
end

-- How many of each item an expansion left free for a smelt (jobs.can_gather): the pack's rest (`avail`), and the chests'
-- less what it took of them (`used`).
local function free(rec, to_hand, avail, used)
  return function(name)
    return (avail[name] or rec.entity.get_item_count(name)) + to_hand(name) - (used[name] or 0)
  end
end

-- What making `n` more of `item` lacks that neither the pack, the chests it takes from (jobs.to_hand) nor this surface has,
-- in words. `ctx.counted`: `n` is already past what those chests hold of the item itself. Nil when nothing.
local function lacking(rec, item, n, ctx, back)
  local to_hand, can_gather = M.to_hand(rec)
  local avail = {[item] = 0}
  for name, k in pairs(back or {}) do avail[name] = avail[name] or rec.entity.get_item_count(name) + k end
  local x = handcraft.expand(rec.entity, {{item, n}}, {depth = 9, avail = avail, stock = function(name, used)
    if used then return end
    return (ctx.counted and name == item) and 0 or to_hand(name)
  end})
  local left = free(rec, to_hand, avail, x.used)
  local short = {}
  for _, name in ipairs(sorted.keys(x.raw)) do
    if not can_gather(name, math.ceil(x.raw[name]), left) then short[#short + 1] = name == item and "" or (math.ceil(x.raw[name]) .. " more " .. name) end
  end
  if #short > 0 then return table.concat(short, ", ") end
end

-- The raw things a whole bill ({[item] = n}) takes that neither the pack, those chests nor this surface gives, in one go
-- ("12 wood, coal"): for saying it before a build starts. Nil when nothing. `more(name)`: how many are on their way besides,
-- counted at every level (goals.can_have: what the engineer's machines hold or are making).
function M.bill_lacks(rec, bill, more)
  local e, want = rec.entity, {}
  local to_hand, can_gather = M.to_hand(rec)
  if more then
    local there = to_hand
    to_hand = function(name) return there(name) + more(name) end
  end
  for _, name in ipairs(sorted.keys(bill)) do want[#want + 1] = {name, bill[name]} end
  local avail = {}
  local x = handcraft.expand(e, want, {depth = 9, avail = avail, stock = function(name, used)
    if used then return end
    return to_hand(name)
  end})
  local left = free(rec, to_hand, avail, x.used)
  local short = {}
  for _, name in ipairs(sorted.keys(x.raw)) do
    if not can_gather(name, math.ceil(x.raw[name]), left) then short[#short + 1] = math.ceil(x.raw[name]) .. " " .. name end
  end
  if #short > 0 then return table.concat(short, ", ") end
end

-- `n` of `item` (normal quality) can't be had here: why (an import names who can bring it), else nil.
local function ghost_unobtainable(rec, item, n, ctx)
  local note = M.import_note and M.import_note(rec, item, n)
  if note then return note end
  -- (Nothing is judged before the force's production has been looked at: it reads as empty until then.)
  ctx.since = ctx.since or game.tick
  if not base_ready(rec, ctx.since) then return nil end
  local short = lacking(rec, item, n, ctx)
  if not short then return nil end
  if not by_build_order(rec) and crafts.give_way(rec, function(back) return not lacking(rec, item, n, ctx, back) end) then return nil end
  return "no " .. item .. " to be had here (not makeable or found near home" .. (short ~= "" and ("; " .. short .. " needed") or "") .. ")"
end

P.GHOST_CHECKS = GHOST_CHECKS
P.GHOST_JOB_TICKS = GHOST_JOB_TICKS
P.GHOST_MAKING = GHOST_MAKING
P.GHOST_RETRY = GHOST_RETRY
P.GHOST_TICKS = GHOST_TICKS
P.GHOST_TRIES = GHOST_TRIES
P.GHOST_TYPES = GHOST_TYPES
P.GHOST_WAIT = GHOST_WAIT
P.ghost_refusal = ghost_refusal
P.ghost_unobtainable = ghost_unobtainable

-- Which of `things` (ghosts, or things marked for deconstruction) construction robots can do without the engineer: each must lie in the
-- construction range of a logistic network of the force (or of the engineer's own personal roboport) that has construction robots at
-- all (busy ones too: they are on their way to the marks and ghosts already), and for a ghost no robot was sent to yet the network (a
-- personal roboport: its owner's inventory) must hold the item, counted over all the ghosts left to it, by item and quality. Returns {[index] = true} for
-- those, how many, and the items lacking (sorted) of the ghosts in range that aren't held. `all`: it stops at the first they can't do.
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

function M.robots_share(rec, things, all)
  local e = rec.entity
  local mine = e.valid and e.type == "character" and e.logistic_network or nil
  -- (Per call: a network's cells if it is a personal one, whether a cell is charged, and what is left of each item.)
  local mobile, usable, stock = {}, {}, {}
  local share, n, lacking = {}, 0, {}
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
      local item, per, quality
      if g.type == "entity-ghost" or g.type == "tile-ghost" then
        item, per = M.ghost_item(g)
        quality = g.quality.name
      end
      local short = false
      local function take(net, owner)
        if not net then return false end
        if not item then return true end
        local key = net.network_id .. "/" .. item .. "/" .. quality
        local left = stock[key]
        if not left then
          local wanted = {name = item, quality = quality}
          if owner then left = owner.get_item_count(wanted) else left = net.get_item_count(wanted) end
        end
        if left < per then
          stock[key], short = left, true
          return false
        end
        stock[key] = left - per
        return true
      end
      -- (The networks whose CONSTRUCTION area holds it, in the game's order: wider than the logistic area find_logistic_network_by_position uses.)
      -- (A robot is on its way to it: theirs. Its item is out of the network's count already.)
      local done = item ~= nil and not g.is_registered_for_construction()
      for _, net in ipairs(e.surface.find_logistic_networks_by_construction_area(g.position, e.force)) do
        if done then break end
        done = take(source(net, g.position))
      end
      if not done and mine then done = take(source(mine, g.position)) end
      if done then share[i], n = true, n + 1 elseif short then lacking[item] = true end
    end
  end
  return share, n, sorted.keys(lacking)
end

-- Whether construction robots can do all of `things` without the engineer.
function M.robots_cover(rec, things)
  local _, n = M.robots_share(rec, things, true)
  return n > 0 and n == #things
end

return P
