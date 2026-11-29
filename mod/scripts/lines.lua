-- Production lines that run by themselves, for goals whose one recipe smelts something mined from a resource
-- (stone into bricks, ore into plates). Each unit is a burner drill on the resource dropping straight into
-- the furnace in front of it, and an inserter taking the product out into a chest: nobody carries the
-- ingredient. Fuel is topped up by the engineer's maintenance (a furnace holds plenty) until belts can bring
-- it. Units sit side by side along a row of the resource; there are as many as the goal's rate needs.
--
-- The block it makes is shaped like a cell column's (cells, machines, recipes), so goals.cells_of, the
-- output measure and refueling see its furnaces; `direct` holds its drills, inserters and chests.
local util = require("scripts.util")
local plan = require("scripts.plan")
local sources = require("scripts.sources")
local M = {}

local MAX_UNITS = 8
local SEARCH = 200 -- tiles from home searched for room on the resource

local function obtainable(force, item)
  local r = force.recipes[item]
  return r ~= nil and r.enabled
end

-- The direction (0-3) an inserter `name` faces to drop toward (vx, vy) (east is (1, 0), south (0, 1)).
local function inserter_toward(name, vx, vy)
  local drop = prototypes.entity[name].inserter_drop_position
  local x, y = drop.x or drop[1], drop.y or drop[2]
  for d = 0, 3 do
    if x * vx + y * vy > 0.5 then return d end
    x, y = -y, x
  end
  return 0
end

-- Whether the force can really make `item` now: something near home drops it that the engineer can
-- mine by hand (an ore patch of its categories, trees, rocks, fish, plants: Lignumis's gold ore comes from
-- stromatolites) or a drill it can make mines, or something it can make spoils into it, or an enabled
-- recipe makes it from such things, in a category the engineer or a machine it can make crafts. (A recipe
-- can be enabled and still out of reach: a deep-mining patch needs a deep miner.)
local MAX_DEPTH = 6
-- (Within sources.REACH of the engineer's home, the radius and center its mine jobs search from.)
local function present(ctx, name)
  return sources.present(ctx.surface, "entity:" .. name, {name}, ctx.center)
end

local function makeable(ctx, item, depth)
  local memo = ctx.memo
  if memo[item] ~= nil then return memo[item] end
  if depth > MAX_DEPTH then return false end
  memo[item] = false -- (a cycle counts as no)
  local hand_craft = prototypes.entity.character and prototypes.entity.character.crafting_categories or {}
  local ok = sources.hand_near(ctx.surface, item, ctx.center)
  for _, s in ipairs(ok and {} or sources.of(item)) do
    if s.resource and not s.hand and present(ctx, s.name) then
      local category = prototypes.entity[s.name].resource_category
      for name, it in pairs(prototypes.item) do
        local e = it.place_result
        if e and e.type == "mining-drill" and e.resource_categories and e.resource_categories[category] and name ~= item
            and obtainable(ctx.force, name) and makeable(ctx, name, depth + 1) then ok = true; break end
      end
      if ok then break end
    end
  end
  if not ok then
    for _, from in ipairs(sources.spoils_into(item)) do
      if makeable(ctx, from, depth + 1) then ok = true; break end
    end
  end
  if not ok then
    for _, recipe in ipairs(ctx.plan.index[item] or {}) do
      local r = ctx.force.recipes[recipe.name]
      if r and r.enabled then
        local categories = util.categories(recipe)
        local function crafts(set)
          if set then for _, c in ipairs(categories) do if set[c] then return true end end end
          return false
        end
        local craftable = crafts(hand_craft)
        if not craftable then
          for name, it in pairs(prototypes.item) do
            local e = it.place_result
            if e and crafts(e.crafting_categories) and name ~= item and obtainable(ctx.force, name)
                and makeable(ctx, name, depth + 1) then craftable = true; break end
          end
        end
        if craftable then
          local all = true
          for _, i in ipairs(recipe.ingredients) do
            if i.type ~= "item" or not makeable(ctx, i.name, depth + 1) then all = false; break end
          end
          if all then ok = true; break end
        end
      end
    end
  end
  memo[item] = ok
  return ok
end

-- A burner drill the force can build that mines `category`, 2x2 like the layout expects (vanilla's first).
local function burner_drill(ctx, force, category)
  local best
  for name, item in pairs(prototypes.item) do
    local e = item.place_result
    if e and e.type == "mining-drill" and e.burner_prototype and e.resource_categories and e.resource_categories[category]
        and e.tile_width == 2 and e.tile_height == 2 and obtainable(force, name) and makeable(ctx, name, 0) then
      if not best or name == "burner-mining-drill" or (best ~= "burner-mining-drill" and name < best) then best = name end
    end
  end
  return best
end

-- A line for plan entry `entry` (the goal's one recipe) at `rate` per minute, or nil and why not when it
-- doesn't fit this shape (more than one recipe or ingredient, an assembler, not from a resource) or there's
-- no burner drill the force can really make for it yet.
function M.plan(force, surface, center, entry, rate)
  local recipe = prototypes.recipe[entry.recipe]
  local furnace = entry.machine and prototypes.entity[entry.machine]
  if not (recipe and furnace and furnace.type == "furnace" and furnace.tile_width == 2 and #recipe.ingredients == 1) then return nil end
  local ingredient = recipe.ingredients[1]
  local resource = plan.resource_for(ingredient.name)
  if not resource then return nil end
  local ctx = {force = force, surface = surface, center = center, plan = plan.context(force), memo = {}}
  local drill = burner_drill(ctx, force, resource.resource_category)
  if not drill then
    return nil, "a line that runs by itself needs a burner drill for " .. resource.name .. ", and none can be made here yet"
  end
  -- What one unit makes a minute: the drill's ore, limited by what the furnace can smelt.
  local props = resource.mineable_properties
  local per_mine = 1
  for _, p in ipairs(props.products or {}) do
    if p.name == ingredient.name then per_mine = (p.amount or ((p.amount_min or 1) + (p.amount_max or 1)) / 2) * (p.probability or 1) end
  end
  local mined = (prototypes.entity[drill].mining_speed or 0.25) / (props.mining_time or 1) * per_mine * 60
  local made = plan.makes(recipe, entry.item)
  local from_ore = mined / ingredient.amount * made
  local by_furnace = plan.crafting_speed(furnace) / recipe.energy * made * 60
  local unit = math.min(from_ore, by_furnace)
  local units = math.max(1, math.min(MAX_UNITS, math.ceil(rate / math.max(unit, 0.01))))
  return {resource = resource.name, drill = drill, furnace = furnace.name, recipe = recipe.name, units = units, unit_rate = unit}
end

local function box(l, t, r, b) return {left_top = {x = l, y = t}, right_bottom = {x = r, y = b}} end
local function overlaps(a, b)
  return a.left_top.x < b.right_bottom.x and b.left_top.x < a.right_bottom.x and a.left_top.y < b.right_bottom.y
    and b.left_top.y < a.right_bottom.y
end

-- The unit positions with their drills' top-left tile at (x, y) and the next units 2 tiles east each.
local function layout(line, kit, x, y)
  local units = {}
  for i = 0, line.units - 1 do
    local ux = x + 2 * i
    units[#units + 1] = {
      drill = {x = ux + 1, y = y + 1},
      furnace = {x = ux + 1, y = y + 3},
      inserter = {x = ux + 0.5, y = y + 4.5},
      chest = {x = ux + 0.5, y = y + 5.5},
    }
  end
  return units, box(x - 0.5, y - 0.5, x + 2 * line.units + 0.5, y + 6.5)
end

-- Finds room: every drill fully on the resource (it mines the 2x2 under it), and everything placeable.
local function fits(e, line, kit, units, area, avoid)
  for _, a in ipairs(avoid) do if overlaps(area, a) then return false end end
  local surface, force = e.surface, e.force
  local dir = inserter_toward(kit.inserter, 0, 1)
  for _, u in ipairs(units) do
    local d = u.drill
    if surface.count_entities_filtered{area = box(d.x - 1, d.y - 1, d.x + 1, d.y + 1), name = line.resource} < 4 then return false end
    if not (util.can_build(surface, force, line.drill, d, 2) and util.can_build(surface, force, line.furnace, u.furnace, 0)
        and util.can_build(surface, force, kit.inserter, u.inserter, dir) and util.can_build(surface, force, kit.chest, u.chest, 0)) then
      return false
    end
  end
  return true
end

-- The block for a goal with a `line` (goals.add), at the nearest place on the resource with room, or nil and why.
function M.place(rec, goal, home, avoid)
  local e, line, kit = rec.entity, goal.line, goal.kit
  local tiles = e.surface.find_entities_filtered{name = line.resource, position = home, radius = SEARCH}
  if #tiles == 0 then return nil, "there's no " .. line.resource .. " within " .. SEARCH .. " tiles" end
  table.sort(tiles, function(a, b) return util.distance(a.position, home) < util.distance(b.position, home) end)
  local tried = {}
  for i = 1, math.min(#tiles, 600) do
    local p = tiles[i].position
    local x, y = math.floor(p.x), math.floor(p.y)
    local k = x .. "," .. y
    if not tried[k] then
      tried[k] = true
      local units, area = layout(line, kit, x, y)
      if fits(e, line, kit, units, area, avoid) then
        local b = {cells = {}, machines = {}, recipes = {}, outputs = {}, area = area, kit = kit,
          direct = {units = units, drill = line.drill, dir = inserter_toward(kit.inserter, 0, 1)}}
        for j, u in ipairs(units) do
          -- (goals.machine_pos puts a 2x2 machine half a tile from its cell, so the cell is the furnace minus that.)
          b.cells[j] = {x = u.furnace.x - 0.5, y = u.furnace.y - 0.5}
          b.machines[j], b.recipes[j] = line.furnace, line.recipe
        end
        return b
      end
    end
  end
  return nil, "there's no room for " .. line.units .. " " .. line.drill .. "s in a row on the " .. line.resource .. " near home"
end

-- What the line's block is made of, in the order it goes up: drills, furnaces, then the inserters and chests.
function M.places(b)
  local out = {}
  local d = b.direct
  local function item_for(entity)
    local proto = prototypes.entity[entity]
    local item = proto and proto.items_to_place_this and proto.items_to_place_this[1]
    return item and item.name or entity
  end
  for _, u in ipairs(d.units) do out[#out + 1] = {item_for(d.drill), {position = u.drill, direction = 2}} end
  for i, u in ipairs(d.units) do out[#out + 1] = {item_for(b.machines[i]), {position = u.furnace}} end
  for _, u in ipairs(d.units) do out[#out + 1] = {b.kit.chest, {position = u.chest}} end
  for _, u in ipairs(d.units) do out[#out + 1] = {b.kit.inserter, {position = u.inserter, direction = d.dir}} end
  return out
end

return M
