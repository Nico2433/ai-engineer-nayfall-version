-- An owner's standing order to make a new vehicle when theirs is destroyed (memory.lua's order with `replace`):
-- while the engineer is free it gets one (held, crafted or gathered), places it, and fills it with fuel, ammo and
-- equipment from what it carries. What it can't get is said once and the order stays pending.
local containers = require("scripts.core.containers")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local jobs = require("scripts.job.jobs")
local claims = require("scripts.production.claims")
local geometry = require("scripts.core.geometry")
local memory = require("scripts.crew.memory")
local defense = require("scripts.combat.defense")
local to_hand = require("scripts.auto.autopilot_acquire").to_hand
local how_near = require("scripts.knowledge.calm")
local M = {}


-- The item to build: the same vehicle's; `best`, the toughest of its kind that can be had (held, in stock, or one the
-- engineer can hand-craft), the lost one's first among equals.
local function item_for(rec, order)
  local proto = prototypes.entity[order.pending.name]
  local items = proto and proto.items_to_place_this
  local item = items and items[1] and items[1].name
  if order.replace ~= "best" then return item end
  local stock = to_hand(rec)
  local best, health = nil, 0
  local function consider(name)
    local result = prototypes.item[name].place_result
    if result and result.type == order.pending.type and result.get_max_health() > health
      and (rec.entity.get_item_count(name) > 0 or stock(name, false, 1) > 0 or handcraft.recipe_for(rec.entity, name)) then
      best, health = name, result.get_max_health()
    end
  end
  if item then consider(item) end
  for _, name in ipairs(sorted.keys(prototypes.item)) do consider(name) end
  return best or item
end

local LOOK = 90 -- ticks between two turns of `tick` (events_ticks)

local function fill(rec, v)
  local e = rec.entity
  defense.vehicle_fuel(e, v)
  defense.fill_vehicle(rec, v, {})
  if v.grid then defense.h.grid_fill(v.grid, e.get_main_inventory(), true) end
end

-- Whether a placed vehicle is what the order waits for: on the surface the old one was lost on, and the same one, or for `best` one no
-- weaker than what it would build. (Whatever else the engineer places comes by here too, and a car is of a tank's type.)
local function asked_for(rec, order, entity)
  local lost = order.pending
  if lost.type ~= entity.type or (lost.surface and lost.surface ~= entity.surface.name) then return false end
  if order.replace ~= "best" then return entity.name == lost.name end
  local item = item_for(rec, order)
  return item ~= nil and entity.prototype.get_max_health() >= prototypes.item[item].place_result.get_max_health()
end

-- A building of the engineer's was placed (jobs' on_placed): the vehicle a pending order asked for.
function M.placed(rec, entity)
  if not (entity.valid and containers.is_vehicle(entity.type)) then return end
  local order = memory.replacing(rec)
  if not order or not asked_for(rec, order, entity) then return end
  fill(rec, entity)
  memory.replaced(rec, order, entity)
end

-- Whether enemies are about: no errand of a standing order starts then (autopilot_keep's asks this too).
local function unsafe(rec)
  local e = rec.entity
  -- (Not the engine's find_nearest_enemy: under a one-way cease-fire it sees no one while they attack, tested.)
  return how_near.at(e, "replace")
end

M.unsafe = unsafe

local function step(rec)
  local order = memory.replacing(rec)
  if not order then return end
  local e = rec.entity
  if order.pending.surface and order.pending.surface ~= e.surface.name then return end -- (made where it was lost)
  -- (Tried again a minute after a failure.)
  if game.tick < (order.pending.retry or 0) or not jobs.may_break(rec, "replace") then return end
  -- (Looked at again at its next turn, and what comes after it goes on meanwhile.)
  if unsafe(rec) then order.pending.retry = game.tick + LOOK return end
  local item = item_for(rec, order)
  if not item then
    order.pending.retry = game.tick + 3600
    return memory.missing(rec, order, {code = "nothing_places", name = order.pending.name})
  end
  local action, why
  if e.get_item_count(item) > 0 then
    local proto = prototypes.item[item].place_result
    -- (Off planned ground: round the engineer, then further out each way.)
    local claimed = claims.claimed_in(rec, geometry.box_around(e.position, 48))
    local spot = util.room_near(e.surface, proto.name, e.position,
      {{0, 0}, {12, 0}, {0, 12}, {-12, 0}, {0, -12}, {24, 24}, {-24, 24}, {24, -24}, {-24, -24}},
      function(p) return not claimed(proto, p) end)
    if not spot then
      order.pending.retry = game.tick + 3600
      return memory.missing(rec, order, {code = "no_spot_near_me", name = proto.name})
    end
    action = {kind = "place", args = {item = item, x = spot.x, y = spot.y}}
  else
    local ok, a, w = pcall(jobs.get_items, rec, {{item, 1}}, "replacing " .. item)
    if not ok then
      util.unexpected("replacing " .. item, a)
      a, w = nil, util.words(a)
    end
    action, why = a, w
  end
  if action then
    order.pending.retry = game.tick + 600
    -- (The order's own job, not a step of the build order: it runs with keep-busy off, and autopilot's M.finished hands its end
    -- to M.finished here. What was last told stays, so the same reason isn't said at every try.)
    local whose = {replace = true, origin = "PLAYER", what = action.describe}
    local ok, err = pcall(jobs.start, rec, action.kind, action.args, whose)
    if not ok then util.unexpected("job " .. action.kind, err) end
    if not ok then
      order.pending.retry = game.tick + 3600
      memory.missing(rec, order, type(err) == "table" and err.message or tostring(err))
    elseif action.describe then
      rec.job.describe = action.describe
    end
  elseif why then
    order.pending.retry = game.tick + 3600
    memory.missing(rec, order, why)
  else
    order.pending.retry = game.tick + LOOK
  end
end

-- The order's own job ended (autopilot's M.finished): one that failed is told by the order, and tried again in a minute.
function M.finished(rec, ok, result)
  local order = not ok and memory.replacing(rec)
  if not order then return end
  order.pending.retry = game.tick + 3600
  memory.missing(rec, order, tostring(result))
end

function M.tick()
  util.each_engineer("the vehicle replacement", function(rec)
    if rec.entity and rec.entity.valid and rec.memory then step(rec) end
  end)
end

return M
