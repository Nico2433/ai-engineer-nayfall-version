-- What the prototypes and a force's research say, as plain tables for the pure planners (block_rates.lua and the check).
-- The one owner of an inserter's rate and of what a belt's lane carries. No names: by type and prototype field.
local containers = require("scripts.core.containers")
local rates = require("scripts.core.rates")
local poles = require("scripts.knowledge.poles")
local sorted = require("scripts.core.sorted")
local proto = require("scripts.core.proto")
local handcraft = require("scripts.core.handcraft")

local M = {}

-- Items a second one lane of a belt of `speed` (tiles a tick) carries, unstacked: four items a tile.
function M.lane_rate(speed) return speed * 60 * 4 end

-- Items an inserter holds a swing: 1, the prototype's own bonus, and the force's research bonus of its class when the
-- prototype takes it; cut by `override` (a standing one's inserter_stack_size_override, 0 for none).
function M.hand(proto, force, override)
  local hand = 1 + proto.inserter_stack_size_bonus
  if proto.uses_inserter_stack_size_bonus then
    hand = hand + (proto.bulk and force.bulk_inserter_capacity_bonus or force.inserter_stack_size_bonus)
  end
  if override and override > 0 then hand = math.min(hand, override) end
  return math.max(1, math.floor(hand))
end

-- Items an inserter puts on one spot of a belt.
function M.belt_stack(proto, force)
  return math.max(1, math.min(proto.inserter_max_belt_stack_size or 1, 1 + force.belt_stack_size_bonus))
end

-- Items a second between two chests. The game moves an arm in whole ticks: a half turn (rotation_speed is revolutions a tick)
-- takes ceil(0.5 / rotation_speed) ticks, a round trip twice that. The extension isn't counted. Nil when it doesn't turn.
function M.inserter_rate(name, force, override)
  local proto = prototypes.entity[name]
  -- (The normal quality's: the engineer builds normal parts.)
  local speed = proto.get_inserter_rotation_speed("normal")
  if not (speed and speed > 0) then return nil end
  return M.hand(proto, force, override) * 60 / (2 * rates.whole(0.5 / speed))
end

local function item_of(proto) return proto.items_to_place_this and proto.items_to_place_this[1] and proto.items_to_place_this[1].name end

-- {name, item, reach (tiles to its pickup), hand, stack (on a belt), rate (chest to chest), bulk, power (what it draws idle)}
function M.inserter(name, force, override)
  local proto = prototypes.entity[name]
  local pick = proto.inserter_pickup_position
  return {name = name, item = item_of(proto), reach = math.floor(math.max(math.abs(pick[1] or pick.x), math.abs(pick[2] or pick.y)) + 0.5),
    hand = M.hand(proto, force, override), stack = M.belt_stack(proto, force), rate = M.inserter_rate(name, force, override),
    bulk = proto.bulk, power = proto.electric_energy_source_prototype and proto.electric_energy_source_prototype.drain or 0}
end

-- What one `item` takes in raw materials with the force's recipes, whatever machine makes each: hand-crafting's walk, ten at
-- once so that a recipe giving two doesn't round one up.
function M.price(force, item)
  local raw = handcraft.expand({force = force}, {{item, 10}}, {fresh = true, any = true}).raw
  local total = 0
  for _, n in pairs(raw) do total = total + n end -- (a sum: no order in it)
  return total / 10
end

-- The electric inserters `can(item name)` allows, each with its price, the cheapest first, then slowest, then by name.
function M.inserters(force, can)
  local out = {}
  local found = prototypes.get_entity_filtered{{filter = "type", type = "inserter"}}
  for _, name in ipairs(sorted.keys(found)) do
    local proto = found[name]
    local item = item_of(proto)
    if item and not proto.hidden and proto.electric_energy_source_prototype and can(item) then
      local fact = M.inserter(name, force)
      if fact.rate then
        fact.price = M.price(force, item)
        out[#out + 1] = fact
      end
    end
  end
  table.sort(out, function(a, b)
    if a.price ~= b.price then return a.price < b.price end
    if a.rate ~= b.rate then return a.rate < b.rate end
    return a.name < b.name
  end)
  return out
end

-- A crafting machine as planned: normal quality, no modules or beacons.
function M.machine(name)
  local proto = prototypes.entity[name]
  return {name = name, item = item_of(proto), w = proto.tile_width, h = proto.tile_height,
    speed = proto.get_crafting_speed("normal"),
    ingredients = proto.ingredient_count}
end

-- A recipe as `force` has it: {name, energy, ins = {{name, amount, fluid}}, outs = {...}}. An amount that varies is its average.
function M.recipe(name, force)
  local r = force.recipes[name]
  local function list(xs)
    local out = {}
    for _, x in ipairs(xs) do
      out[#out + 1] = {name = x.name, amount = proto.average(x), fluid = x.type == "fluid" or nil}
    end
    return out
  end
  return {name = name, energy = r.energy, ins = list(r.ingredients), outs = list(r.products)}
end

-- One step of a block_rates plan: `item` made by recipe `name` in `machine` (a prototype name).
function M.step(item, name, machine, force)
  local r, m = M.recipe(name, force), M.machine(machine)
  local yield = rates.yield(force.recipes[name], item, rates.bonus(force, name, prototypes.entity[machine]))
  return {recipe = name, machine = machine, yield = yield, per_s = m.speed / r.energy, ins = r.ins}
end

-- The step a standing machine `e` makes `item` with (`recipe`, a LuaRecipe): its own speed and productivity, modules and
-- beacons in.
function M.standing_step(e, item, recipe)
  local step = M.step(item, recipe.name, e.name, e.force)
  step.yield = rates.yield(recipe, item, rates.standing_bonus(e, recipe))
  step.per_s = e.crafting_speed / recipe.energy
  return step
end

-- The step a machine of `proto` would make `item` with where `e` stands, `step` being e's standing_step (`recipe`, a
-- LuaRecipe): e's modules and beacons stay on it, unless it has fewer module slots than e has filled. Second: whether
-- modules of e's are counted.
function M.step_as(step, e, proto, item, recipe)
  local modules = e.get_module_inventory()
  local held = modules and #modules - modules.count_empty_stacks() or 0
  local out = {}
  for k, v in pairs(step) do out[k] = v end
  local speed = proto.get_crafting_speed("normal")
  out.machine = proto.name
  -- (The productivity is the new machine's own, with what e's modules add where they move over.)
  local bonus = rates.bonus(e.force, recipe.name, proto)
  if held > proto.module_inventory_size then
    out.per_s, out.yield = speed / recipe.energy, rates.yield(recipe, item, bonus)
    return out, false
  end
  bonus = math.min(bonus + e.productivity_bonus - rates.own_productivity(e.prototype), recipe.prototype.maximum_productivity)
  out.yield = rates.yield(recipe, item, bonus)
  out.per_s = speed * e.crafting_speed / e.prototype.get_crafting_speed(e.quality) / recipe.energy
  return out, held > 0
end

-- A standing entity as block_check.lua reads one, x and y counted from the tile `o`. Nil: nothing of a block's.
function M.entity(e, o)
  local box, proto = e.prototype.tile_width, e.prototype
  local x = math.floor(e.position.x - proto.tile_width / 2 + 0.5) - o.x
  local y = math.floor(e.position.y - proto.tile_height / 2 + 0.5) - o.y
  local out = {x = x, y = y, dir = e.direction / 4}
  if e.type == "assembling-machine" or e.type == "furnace" then
    local recipe = e.get_recipe()
    if not recipe then return nil end
    local item = handcraft.product(recipe.prototype) or recipe.products[1].name
    out.kind, out.w, out.h, out.item = "machine", box, proto.tile_height, item
    out.step = M.standing_step(e, item, recipe)
  elseif e.type == "inserter" then
    out.kind, out.fact = "inserter", M.inserter(e.name, e.force, e.inserter_stack_size_override)
  elseif e.type == "transport-belt" or e.type == "underground-belt" then
    out.kind, out.lane = "belt", M.lane_rate(proto.belt_speed)
    if e.type == "underground-belt" then out.type, out.reach = e.belt_to_ground_type, proto.max_underground_distance end
  elseif e.type == "loader" or e.type == "loader-1x1" then
    local box = e.bounding_box
    out.kind, out.input = "loader", e.loader_type == "input"
    out.x, out.y = math.floor(box.left_top.x) - o.x, math.floor(box.left_top.y) - o.y
    out.w, out.h = math.ceil(box.right_bottom.x) - math.floor(box.left_top.x), math.ceil(box.right_bottom.y) - math.floor(box.left_top.y)
    -- (Each of its lanes moves what a belt lane of its speed does.)
    out.fact = {name = e.name, rate = M.lane_rate(proto.belt_speed), hand = 1}
  elseif e.type == "splitter" then
    out.kind = "splitter"
    -- (Two tiles across its flow: x,y the first of them.)
    local east = e.direction % 8 == 4
    out.x = math.floor(e.position.x - (east and 0.5 or 1) + 0.5) - o.x
    out.y = math.floor(e.position.y - (east and 1 or 0.5) + 0.5) - o.y
  elseif containers.is_chest(e.type) then
    out.kind = "chest"
  elseif e.type == "electric-pole" then
    out.kind, out.w, out.h = "pole", box, proto.tile_height
    local pole = poles.facts(proto, "normal")
    out.supply, out.wire = pole.supply, pole.wire
  else return nil end
  return out
end

return M
