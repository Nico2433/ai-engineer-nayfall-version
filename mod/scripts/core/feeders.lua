-- Which inserters and loaders take from, or put into, a building, a chest or a patch of tiles: the one owner. An inserter by
-- where it picks up and drops, against the tiles covered (`pickup_target` and `drop_target` are only set once it has run); a
-- loader by the container it holds. How far round to look is read from the inserter prototypes.
local core_proto = require("scripts.core.proto")

local M = {}

-- (An inserter a mod lets players move the ends of is looked for this far; one that throws further by itself, by its name,
-- up to FAR_REACH.)
M.MAX_REACH, M.FAR_REACH = 6, 32

local LOADER_TYPES = {"loader", "loader-1x1"}

-- How far inserters reach (pickup or drop, tiles), from prototypes only: the same on every peer, worked out
-- once per load (the stated exception to "no state outside storage", like reach.lua's tables). `near`: the
-- box all of them are looked for in; `far` and `names`: the few that reach past MAX_REACH.
local REACH
local function reach()
  if REACH then return REACH end
  local near, far, names = 0, 0, {}
  for name, p in pairs(prototypes.get_entity_filtered{{filter = "type", type = "inserter"}}) do
    local pick, drop = p.inserter_pickup_position, p.inserter_drop_position
    local most = 0
    for _, v in ipairs({pick or {}, drop or {}}) do
      most = math.max(most, math.abs(v.x or v[1] or 0), math.abs(v.y or v[2] or 0))
    end
    most = math.ceil(most + 0.5)
    if p.allow_custom_vectors or not (pick and drop) then most = math.max(most, M.MAX_REACH) end
    if most > M.MAX_REACH then
      far, names[#names + 1] = math.max(far, math.min(most, M.FAR_REACH)), name
    else
      near = math.max(near, most)
    end
  end
  REACH = {near = near, far = far, names = names}
  return REACH
end

-- The inserters (`force`'s, or anyone's) that may pick up from or drop onto the tiles x0, y0 .. x1, y1; their
-- real ends are still to be read from each (`on`). And the units the search cost.
function M.around(surface, x0, y0, x1, y1, force)
  local r = reach()
  local function within(d, names)
    return surface.find_entities_filtered{area = {{x0 - d, y0 - d}, {x1 + 1 + d, y1 + 1 + d}}, type = "inserter", name = names, force = force}
  end
  local list = within(r.near)
  if #r.names == 0 then return list, 1 end
  for _, ins in ipairs(within(r.far, r.names)) do list[#list + 1] = ins end
  return list, 2
end

-- The farthest (tiles) from where an inserter picks up to where it drops.
function M.span()
  local r = reach()
  return 2 * math.max(r.near, r.far)
end

-- The tiles an entity covers, as integer bounds (inclusive).
function M.tiles(entity)
  local b = entity.bounding_box
  return math.floor(b.left_top.x), math.floor(b.left_top.y), math.ceil(b.right_bottom.x) - 1, math.ceil(b.right_bottom.y) - 1
end

-- Whether an inserter or a loader empties machine `m` (a furnace, an assembling machine): what it makes is already being delivered.
function M.emptied(m)
  if m.type ~= "furnace" and m.type ~= "assembling-machine" then return false end
  local arms, loaders = M.taking(m)
  return arms[1] ~= nil or loaders[1] ~= nil
end

-- Whether point `p` is on the tiles x0, y0 .. x1, y1.
function M.on(p, x0, y0, x1, y1)
  local x, y = math.floor(p.x), math.floor(p.y)
  return x >= x0 and x <= x1 and y >= y0 and y <= y1
end

-- The loaders that hold `entity`, filling it ("input") or emptying it ("output"); `force`'s only, when one is given.
function M.loaders(entity, force)
  local x0, y0, x1, y1 = M.tiles(entity)
  local out = {}
  -- (A loader stands against what it holds: its own box, two tiles long, reaches this look.)
  for _, loader in ipairs(entity.surface.find_entities_filtered{area = {{x0 - 1, y0 - 1}, {x1 + 2, y1 + 2}}, type = LOADER_TYPES, force = force}) do
    if loader.loader_container == entity then out[#out + 1] = loader end
  end
  return out
end

-- What inserter `arm` drops into, or onto. (By where it drops: drop_target isn't set until the inserter has run.)
function M.into(arm)
  if arm.drop_target then return {arm.drop_target} end
  local out = {}
  for _, to in ipairs(arm.surface.find_entities_filtered{position = arm.drop_position, force = arm.force}) do
    if to ~= arm and to.type ~= "character" then out[#out + 1] = to end
  end
  return out
end

local function ends(entity, force, position, loader_type)
  local surface = entity.surface
  local x0, y0, x1, y1 = M.tiles(entity)
  local arms, loaders = {}, {}
  for _, ins in ipairs((M.around(surface, x0, y0, x1, y1, force))) do
    if ins ~= entity and M.on(ins[position], x0, y0, x1, y1) then arms[#arms + 1] = ins end
  end
  for _, loader in ipairs(M.loaders(entity, force)) do
    if loader.loader_type == loader_type then loaders[#loaders + 1] = loader end
  end
  return arms, loaders
end

-- The inserters and the loaders (two lists) taking out of `entity`; `force`'s only, when one is given.
function M.taking(entity, force) return ends(entity, force, "pickup_position", "output") end

-- The inserters and the loaders putting into `entity`. (Arms put nothing into a cargo landing pad: what comes there comes
-- from platforms.)
function M.giving(entity, force)
  if entity.type == "cargo-landing-pad" then return {}, {} end
  return ends(entity, force, "drop_position", "input")
end

-- Whether furnace (or recycler) `machine`, which picks its recipe by what comes, has one its force may use that takes `item`.
local function smelts(machine, item)
  for recipe_name, r in pairs(prototypes.get_recipe_filtered{{filter = "has-ingredient-item", elem_filters = {{filter = "name", name = item}}}}) do
    local mine = machine.force.recipes[recipe_name]
    if mine and mine.enabled and core_proto.crafted_by(r, machine.prototype.crafting_categories) then return true end
  end
  return false
end

-- Whether crafting machine `machine` can ever take the item in `stack` as it stands: its recipe's ingredients, its fuel, a module.
-- A furnace takes what any of its recipes does, though it now works on another: that waits its turn.
local function takes(machine, stack)
  local recipe = machine.get_recipe()
  for _, i in ipairs(recipe and recipe.ingredients or {}) do if i.name == stack.name then return true end end
  local burner = machine.prototype.burner_prototype
  if burner and core_proto.burns(stack.prototype, burner.fuel_categories) then return true end
  if stack.type == "module" and machine.get_module_inventory() then return true end
  return machine.type == "furnace" and smelts(machine, stack.name)
end

-- The arms feeding `machine` that hold what it doesn't take: such an arm holds it for ever (it took whatever came while there was
-- no machine to drop into). Nil while an assembling machine has no recipe to judge by.
function M.stuck(machine)
  if machine.type == "assembling-machine" and not machine.get_recipe() then return nil end
  local out = {}
  for _, arm in ipairs((M.giving(machine, machine.force))) do
    local held = arm.type == "inserter" and arm.held_stack
    if held and held.valid_for_read and not takes(machine, held) then out[#out + 1] = arm end
  end
  return out
end

return M
