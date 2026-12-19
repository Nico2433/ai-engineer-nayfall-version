-- An owner's standing order to make a new vehicle when theirs is destroyed (memory.lua's order with `replace`):
-- while the engineer is free it gets one (held, crafted or gathered), places it, and fills it with fuel, ammo and
-- equipment from what it carries. What it can't get is said once and the order stays pending.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local jobs = require("scripts.job.jobs")
local memory = require("scripts.crew.memory")
local defense = require("scripts.combat.defense")
local M = {}

local FUELS = {"nuclear-fuel", "rocket-fuel", "solid-fuel", "coal", "wood"}
local FUEL_FILL, ENEMY_NEAR = 20, 40

-- The item to build: the same vehicle's; `best`, the toughest of its kind held or craftable.
local function item_for(rec, order)
  local proto = prototypes.entity[order.pending.name]
  local items = proto and proto.items_to_place_this
  local item = items and items[1] and items[1].name
  if order.replace ~= "best" then return item end
  local best, health = item, proto and proto.get_max_health() or 0
  local recipes = rec.entity.force.recipes
  local names = {}
  for name in pairs(prototypes.item) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do
    local result = prototypes.item[name].place_result
    if result and result.type == order.pending.type and result.get_max_health() > health
      and (rec.entity.get_item_count(name) > 0 or (recipes[name] and recipes[name].enabled)) then
      best, health = name, result.get_max_health()
    end
  end
  return best
end

local function fill(rec, v)
  local e = rec.entity
  local fuel = v.get_fuel_inventory()
  if fuel then
    for _, name in ipairs(FUELS) do
      if fuel.is_empty() and prototypes.item[name] and e.get_item_count(name) > 0 and fuel.can_insert{name = name, count = 1} then
        util.move_items(e.get_main_inventory(), fuel, name, nil, FUEL_FILL)
      end
    end
  end
  defense.fill_vehicle(rec, v, {})
  if v.grid then defense.h.grid_fill(v.grid, e.get_main_inventory(), true) end
end

-- A building of the engineer's was placed (jobs' on_placed): the vehicle a pending order asked for.
function M.placed(rec, entity)
  if not (entity.valid and (entity.type == "car" or entity.type == "spider-vehicle")) then return end
  local order = memory.replacing(rec)
  if not order or order.pending.type ~= entity.type then return end
  fill(rec, entity)
  memory.replaced(rec, order, entity)
end

-- Whether it has more urgent things on: a job, crafting, an order being supplied, the model mid-turn, or enemies.
local function busy(rec)
  local e = rec.entity
  if rec.job or rec.starter or rec.held_order or e.crafting_queue_size > 0 then return true end
  if game.tick - ((storage.ai_turn or {})[rec.id] or -1000) < 180 then return true end
  -- (Not the engine's find_nearest_enemy: under a one-way cease-fire it sees no one while they attack, tested.)
  return #enemies.near(e.surface, e.force, e.position, ENEMY_NEAR) > 0
end

local function step(rec)
  local order = memory.replacing(rec)
  if not order then return end
  local e = rec.entity
  -- (Tried again a minute after a failure.)
  if busy(rec) or game.tick < (order.pending.retry or 0) then return end
  local item = item_for(rec, order)
  if not item then return memory.missing(rec, order, "nothing places " .. order.pending.name) end
  local action, why
  if e.get_item_count(item) > 0 then
    local proto = prototypes.item[item].place_result
    local spot = e.surface.find_non_colliding_position(proto.name, e.position, 40, 1)
    if not spot then return memory.missing(rec, order, "no free spot for the " .. proto.name .. " near me") end
    action = {kind = "place", args = {item = item, x = spot.x, y = spot.y}}
  else
    local ok, a, w = pcall(jobs.get_items, rec, {{item, 1}}, "replacing " .. item)
    if not ok then a, w = nil, type(a) == "table" and a.message or tostring(a) end
    action, why = a, w
  end
  if action then
    memory.missing(rec, order, nil)
    order.pending.retry = game.tick + 600
    local ok, err = pcall(jobs.start, rec, action.kind, action.args, {fix = "replace_vehicle", label = item})
    if not ok then
      order.pending.retry = game.tick + 3600
      memory.missing(rec, order, type(err) == "table" and err.message or tostring(err))
    elseif action.describe then
      rec.job.describe = action.describe
    end
  elseif why then
    order.pending.retry = game.tick + 3600
    memory.missing(rec, order, why)
  end
end

function M.tick()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if rec.entity and rec.entity.valid and rec.memory and step(rec) then return end
  end
end

return M
