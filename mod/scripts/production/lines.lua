-- Production lines that run by themselves, for goals whose one recipe smelts something mined from a resource
-- (stone into bricks, ore into plates). Each unit is a burner drill on the resource dropping straight into
-- the furnace in front of it, and an inserter taking the product out into a chest: nobody carries the
-- ingredient. Fuel is topped up by the engineer's maintenance (a furnace holds plenty) until belts can bring
-- it. Units sit side by side along a row of the resource, as many as the goal's rate needs up to DIRECT_MAX;
-- a rate needing more is a belt line (sized here, laid out and built by belt_line.lua).
--
-- The block it makes is shaped like a cell column's (cells, machines, recipes), so goals.cells_of, the
-- output measure and refueling see its furnaces; `direct` holds its drills, inserters and chests.
local techs = require("scripts.knowledge.tech")
local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local smelter = require("scripts.core.smelter")
local geometry = require("scripts.core.geometry")
local layout = require("scripts.core.layout")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local enemies = require("scripts.core.enemies")
local block_facts = require("scripts.production.block_facts")
local goal_kinds = require("scripts.production.goal_kinds")
local kits = require("scripts.production.goal_kit")

local M = {}

local SEARCH = 200 -- tiles from home searched for room on the resource
local TILES, SHARE = 600, 100 -- of them tried as the row's corner, nearest home first, and how many a call

local function obtainable(force, item)
  return handcraft.enabled_for(force, item) ~= nil
end

-- The direction (0-3) an inserter `name` faces to drop toward (vx, vy) (east is (1, 0), south (0, 1)).
local inserter_toward = layout.inserter_toward

-- A burner drill the force can build that mines `category`, 2x2 like the layout expects (vanilla's first).
local function burner_drill(ctx, force, category)
  local best, fits
  for _, d in ipairs(reach.drills(category)) do
    local name, e = d.item, prototypes.entity[d.entity]
    if e.burner_prototype and e.tile_width == 2 and e.tile_height == 2 then
      fits = true
      if obtainable(force, name) and reach.surface_ok(e, ctx.surface) and reach.makeable(ctx, name) then
        if not best or name == "burner-mining-drill" or (best ~= "burner-mining-drill" and name < best) then best = name end
      end
    end
  end
  -- (Second answer: whether a burner drill of the right size mines this kind of deposit at all, or one exists that
  -- can't be made here yet: two different things to tell the owner.)
  return best, fits
end

-- How many drills and furnaces `target` products a second takes (pure).
-- `spec`: mining_speed, mining_time, per_mine (expected ore a mine), productivity, amount (ore a craft), made
-- (products a craft), energy (the recipe's seconds), crafting_speed.
function M.size(spec, target)
  local crafts = target / spec.made
  local ore = crafts * spec.amount
  local per_drill = spec.mining_speed / spec.mining_time * spec.per_mine * (1 + (spec.productivity or 0))
  -- (A hair under a whole number is that number: 60/min of plates is exactly 4 burner drills.)
  local drills = rates.count(ore / per_drill)
  local furnaces = rates.count(crafts * spec.energy / spec.crafting_speed)
  return {crafts = crafts, ore = ore, per_drill = per_drill, drills = drills, furnaces = furnaces}
end

-- Burner pairs a line without a belt has at most; a rate needing more is a belt line (belt_line.lua).
M.DIRECT_MAX = 2
-- Drills in a belt line's one compact row at most: a rate needing more is declined, saying so.
local BELT_MAX = 16

-- Items a second one lane of belt `proto` carries.
local function lane_rate(proto) return block_facts.lane_rate(proto.belt_speed or 0) end

-- The belt for a belt line: a transport belt whose recipe works here and that the engineer can make now
-- (enabled, reach.makeable), the slowest whose lane carries `need` items a second, then by name. Nil and why
-- when none can be made here yet (naming the research that unlocks one; a third value "NO_BELT") or none carries `need`.
local function pick_belt(force, ctx, need, held)
  local list, locked = {}, {}
  for name, e in pairs(prototypes.get_entity_filtered({{filter = "type", type = "transport-belt"}})) do
    local item = e.items_to_place_this and e.items_to_place_this[1]
    local r = item and (handcraft.enabled_for(force, item.name) or force.recipes[item.name])
    if r and not r.hidden and not e.hidden and reach.surface_ok(e, ctx.surface) then
      if r.enabled and (reach.makeable(ctx, item.name) or (held and held(item.name))) then
        list[#list + 1] = {entity = name, item = item.name, lane = lane_rate(e)}
      elseif not r.enabled then
        locked[item.name] = true
      end
    end
  end
  table.sort(list, function(a, b)
    if a.lane ~= b.lane then return a.lane < b.lane end
    return a.entity < b.entity
  end)
  local best = 0
  for _, c in ipairs(list) do
    if c.lane >= need then return c end
    best = math.max(best, c.lane)
  end
  if #list > 0 then
    return nil, string.format("%.2f items/s don't fit one lane of the fastest belt here (%.2f/s): a belt of its own for the ore " ..
      "and the fuel isn't built yet; ask for less", need, best), nil, best
  end
  -- (The research unlocking one, by name: the same answer every time.)
  local names = {}
  for recipe in pairs(locked) do -- (the order doesn't matter: techs.best picks by its own)
    for _, name in ipairs(util.unlockers(recipe)) do names[#names + 1] = name end
  end
  local tech = techs.best(force, names)
  return nil, "a belt line needs a transport belt, and none can be made here yet" ..
    (tech and ("; research " .. techs.text(tech) .. ", then ask again") or ""), "NO_BELT"
end

M.pick_belt = pick_belt

local max_use = rates.burner_watts

-- Joules a burner inserter uses for one item moved: its full use over one swing out and back (one turn).
local function per_swing(proto)
  if not (proto and proto.burner_prototype) then return 0 end
  local ok, rot = pcall(function() return proto.get_inserter_rotation_speed() end)
  if not (ok and rot) then ok, rot = pcall(function() return proto.inserter_rotation_speed end) end
  rot = ok and rot and rot > 0 and rot or 0.013
  return max_use(proto) / (rot * 60)
end

-- Fuel items a minute a burner `proto` takes at full use (0: it burns none, or `fuel` isn't a fuel).
function M.burn_rate(proto, fuel)
  local f = prototypes.item[fuel]
  local value = f and f.fuel_value or 0
  return value > 0 and proto.burner_prototype and max_use(proto) * 60 / value or 0
end

-- Fuel a minute a planned or built `line` takes from the engineer (none where its own fuel drills bring it).
function M.burn(line, fuel)
  if line.fuel_drill then return 0 end
  return line.fuel_min or line.units * (M.burn_rate(prototypes.entity[line.drill], fuel) + M.burn_rate(prototypes.entity[line.furnace], fuel))
end

-- The fuel a line of `size` burns a second on `fuel`: drills and furnaces at full use, every burner inserter
-- (furnace feeds, output arms, the fuel chest's) by the items it moves (ore in, products out, fuel onto the belt
-- and into the furnaces), one item a swing. `belt`: what of it goes on the belt (all but the drills').
local function fuel_use(size, drill, furnace, ins, fuel)
  local f = fuel and prototypes.item[fuel]
  local value = f and f.fuel_value or 0
  if value <= 0 then return 0, 0 end
  local drills = drill.burner_prototype and size.drills * max_use(drill) or 0
  local furnaces = furnace.burner_prototype and size.furnaces * max_use(furnace) or 0
  local swing = per_swing(ins)
  local belt_fuel = furnaces / value
  local inserters = swing * (size.ore + size.crafts * size.made + 2 * belt_fuel)
  return (drills + furnaces + inserters) / value, (furnaces + inserters) / value
end

-- Fuel a minute the engineer can keep a line in by hand: FUEL_SHARE of what it mines of `fuel` a minute by hand
-- (the character's mining speed with the force's bonus, over the fuel resource's mining time, times what a mine
-- gives), the rest of its time going to walking and the line's other upkeep. Calibrated on Nauvis (hand-mining
-- coal is 30/min): a 60 plates/min line (fuel_use 20.4 coal/min) was kept up, its drained fuel chest refilled in
-- 4-7 game minutes; a 120/min one (39.4) wasn't, its refill took ~56. So 3/4: 22.5 coal/min, 60/min the most.
-- Nil when the fuel isn't mined from a resource (no budget is known: no line by belt).
local FUEL_SHARE = 3 / 4
local function fuel_budget(force, fuel)
  local res = fuel and plan.resource_for(fuel)
  local char = prototypes.entity.character
  if not (res and char) then return nil end
  local props = res.mineable_properties
  -- (sources.yield: amounts with probability and 2.1's independent_probability.)
  local per_mine = sources.yield(res.name, fuel)
  local speed = (char.mining_speed or 0.5) * (1 + (force.manual_mining_speed_modifier or 0))
  return FUEL_SHARE * speed / (props.mining_time or 1) * per_mine * 60
end

-- (The same for any mined thing a minute: what the engineer can keep a goal in by hand, goals_supply.lua.)
M.hand_budget = fuel_budget

-- Fuel drills for a line burning `fuel_min` of `fuel` a minute: burner drills on a patch of the fuel's resource
-- near home, as many as cover the line's fuel and their own with FUEL_MARGIN to spare. Nil when the fuel isn't
-- mined from a patch near home, it can't go on a belt to burners (sources.feeds_drills) or no burner drill here mines it.
local FUEL_MARGIN = 1.25
local function fuel_drills(force, ctx, fuel, fuel_min)
  local res = fuel and plan.resource_for(fuel)
  if not res or res.mineable_properties.required_fluid or not reach.present(ctx, res.name) or not sources.feeds_drills(res.name, fuel) then return nil end
  local name = burner_drill(ctx, force, res.resource_category)
  if not name then return nil end
  local proto = prototypes.entity[name]
  local gross = rates.drill(proto, res, fuel, force.mining_drill_productivity_bonus) * 60
  local f = prototypes.item[fuel]
  local own = max_use(proto) * 60 / f.fuel_value
  if gross <= own then return nil end
  local n = math.max(1, math.ceil(fuel_min * FUEL_MARGIN / (gross - own) - 1e-9))
  return {drill = name, resource = res.name, count = n, gross = n * gross, own = n * own}
end

-- A belt line for `entry` at `rate` per minute (sized by M.size, its lanes and fuel budgeted), or nil and why.
-- One belt whose drill side lane carries the ore and the other the fuel. The fuel comes from a chest at the belt's
-- head the engineer fills while the line burns no more than the engineer can mine by hand (fuel_budget); past
-- that, from the line's own fuel drills on a patch near the belt's head (belt_line.lua's feeder), whose output
-- the engineer also refuels the line's burners from (no hand mining), else it's declined with the limit named.
-- Dedicated belts are declined with the reason.
local function belt_plan(force, ctx, line, spec, rate, fuel, inserter)
  local size = M.size(spec, rate / 60)
  size.made = spec.made
  local per_drill_min = size.per_drill / spec.amount * spec.made * 60
  if size.drills > BELT_MAX then
    return nil, util.rate_text(rate) .. " of " .. line.product .. " takes " .. size.drills .. " " .. line.drill .. "s and a belt line's one row holds " ..
      BELT_MAX .. ": ask for at most " .. util.rate_text_down(BELT_MAX * per_drill_min) .. " (split fields aren't built yet)"
  end
  local drill, furnace = prototypes.entity[line.drill], prototypes.entity[line.furnace]
  local item = inserter and prototypes.item[inserter]
  local ins = item and item.place_result
  local total, on_belt = fuel_use(size, drill, furnace, ins, fuel)
  local fuel_min = total * 60
  local fd, over
  if fuel_min > 0 then
    local budget = fuel_budget(force, fuel)
    if not budget then
      return nil, "a belt line burns " .. util.per_s(fuel_min) .. " " .. fuel .. "/s, and " .. fuel ..
        " isn't mined from a patch here, so neither the engineer by hand nor fuel drills can keep it in"
    end
    if fuel_min > budget then
      -- The fastest rate whose line stays within the budget (a direct line always does).
      local most = 0
      for r = math.floor(rate) - 1, 1, -1 do
        local s = M.size(spec, r / 60)
        s.made = spec.made
        if math.max(s.drills, s.furnaces) <= M.DIRECT_MAX or fuel_use(s, drill, furnace, ins, fuel) * 60 <= budget then most = r; break end
      end
      over = string.format("%s of %s burns %s %s/s in its drills, furnaces and inserters, more than the %s/s " ..
        "the engineer can keep in by hand: ask for at most %s", util.rate_text(rate), line.product, util.per_s(fuel_min), fuel, util.per_s(budget), util.rate_text_down(most))
      -- Past the budget: fuel drills, when the fuel is mined from a patch near home. (The engineer then refuels the
      -- line's burners from their output, mining none by hand: nothing is left over the budget.)
      fd = fuel_drills(force, ctx, fuel, fuel_min)
      if not fd then return nil, over .. " (and there's no " .. fuel .. " patch near home for fuel drills)" end
    end
  end
  -- (With fuel drills, the fuel lane carries all they mine.)
  local belt, why = pick_belt(force, ctx, math.max(size.ore, fd and fd.gross / 60 or on_belt))
  if not belt then return nil, why end
  line.mode = "belt"
  line.drills, line.furnaces, line.units = size.drills, size.furnaces, size.furnaces
  line.belt, line.belt_item, line.lane = belt.entity, belt.item, belt.lane
  line.ore_s, line.fuel_s = size.ore, on_belt
  line.fuel = on_belt > 0 and fuel or nil
  line.fuel_min = fuel_min > 0 and math.floor((fuel_min + (fd and fd.own or 0)) * 10 + 0.5) / 10 or nil
  line.unit_rate = math.min(per_drill_min, plan.crafting_speed(furnace) / spec.energy * spec.made * 60)
  if fd then
    line.fuel_drills, line.fuel_drill, line.fuel_resource = fd.count, fd.drill, fd.resource
    line.fuel_mined = math.floor(fd.gross * 10 + 0.5) / 10
    -- (Kept for when no patch is near enough the line's head: belt_line.place blocks the goal with it.)
    line.over_budget = over
    line.fuel_by = "its own " .. fuel .. " drills (" .. fd.count .. " " .. fd.drill .. "s mining " .. util.per_s(line.fuel_mined) .. " " .. fuel ..
      "/s onto the fuel lane), " .. util.per_s(line.fuel_min) .. " " .. fuel .. "/s in all"
  else
    line.fuel_by = line.fuel and ("a chest at the belt's head the engineer keeps filled with " .. fuel ..
      ", " .. util.per_s(line.fuel_min) .. " " .. fuel .. "/s in all") or nil
  end
  return line
end

-- A line for plan entry `entry` (the goal's one recipe) at `rate` per minute, or nil and why not when it
-- doesn't fit this shape (more than one recipe or ingredient, an assembler, not from a resource) or there's
-- no burner drill the force can really make for it yet. Up to DIRECT_MAX units it's drills dropping straight
-- into furnaces; more is a belt line (`mode` "belt"), with `fuel` (the furnaces' fuel here) and `inserter`
-- (the kit's) for its fuel lane. Lines planned before belt lines have no `mode` and stay direct.
function M.plan(force, surface, center, entry, rate, fuel, inserter)
  local recipe = prototypes.recipe[entry.recipe]
  local furnace = entry.machine and prototypes.entity[entry.machine]
  if not (recipe and furnace and smelter.is(furnace) and furnace.tile_width == 2 and #recipe.ingredients == 1) then return nil end
  local ingredient = recipe.ingredients[1]
  local resource = plan.resource_for(ingredient.name)
  -- (A burner drill has no fluid input: an ore that needs a fluid, like uranium, isn't a line's.)
  if not resource or resource.mineable_properties.required_fluid then return nil end
  local ctx = reach.context(force, surface, center)
  -- (The resource prototype exists in every game: Gleba's iron ore comes off stromatolites, Fulgora's stone
  -- off rocks, with no patch to put drills on.)
  if not reach.present(ctx, resource.name) then
    -- (A plant gives it here: its route is a farm goal, which ends at its harvest chest.)
    local hint = reach.plant_hint(ctx, ingredient.name)
    return nil, "a line that runs by itself needs a " .. resource.name .. " patch near home, and there's none" ..
      (hint and ("; " .. ingredient.name .. " comes from a plant here: a goal for " .. hint.seed .. " farms it, and a farm ends at its harvest chest (not connected to furnaces)") or "")
  end
  local drill, fits = burner_drill(ctx, force, resource.resource_category)
  if not drill then
    return nil, fits and ("a line that runs by itself needs a burner drill for " .. resource.name .. ", and none can be made here yet")
      or ("no available burner drill can mine the " .. resource.name .. " patch here (a drill that fits one needs its own kind of deposit)")
  end
  -- What one unit makes a minute: the drill's ore, limited by what the furnace can smelt.
  local props = resource.mineable_properties
  local per_mine = sources.yield(resource.name, ingredient.name)
  if per_mine <= 0 then per_mine = 1 end
  local made = rates.yield(recipe, entry.item, rates.bonus(force, recipe.name, furnace))
  local spec = {mining_speed = prototypes.entity[drill].mining_speed or 0.25, mining_time = props.mining_time or 1,
    per_mine = per_mine, productivity = force.mining_drill_productivity_bonus or 0, amount = ingredient.amount, made = made,
    energy = recipe.energy, crafting_speed = plan.crafting_speed(furnace)}
  -- (One per-drill rate, M.size's, for both the direct/belt cutoff and the belt line's size.)
  local size = M.size(spec, rate / 60)
  local from_ore = size.per_drill / ingredient.amount * made * 60
  local by_furnace = spec.crafting_speed / recipe.energy * made * 60
  local units = math.max(size.drills, size.furnaces)
  local line = {resource = resource.name, drill = drill, furnace = furnace.name, recipe = recipe.name, units = units,
    unit_rate = math.min(from_ore, by_furnace)}
  if units <= M.DIRECT_MAX then return line end
  line.product, line.ingredient = entry.item, ingredient.name
  return belt_plan(force, ctx, line, spec, rate, fuel, inserter)
end

local box = geometry.box
local overlaps = geometry.overlaps

-- The unit positions with their drills' top-left tile at (x, y) and the next units 2 tiles east each.
local function unit_layout(line, kit, x, y)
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
    if surface.count_entities_filtered{area = box(d.x - 1, d.y - 1, d.x + 1, d.y + 1), name = line.resource, limit = 4} < 4 then return false end
    if not (util.can_build(surface, force, line.drill, d, 2) and util.can_build(surface, force, line.furnace, u.furnace, 0)
        and util.can_build(surface, force, kit.inserter, u.inserter, dir) and util.can_build(surface, force, kit.chest, u.chest, 0)) then
      return false
    end
  end
  return true
end

-- The tiles of `line`'s resource tried, nearest home first, and how many there are.
local function corners(e, line, home, avoid)
  -- (Wider until there are as many as are tried: rich patches have tens of thousands, not to be read and sorted for these.)
  local tiles, total
  for _, radius in ipairs({25, 50, 100, SEARCH}) do
    tiles = sources.tiles(e.surface, line.resource, {position = home, radius = radius})
    if #tiles == 0 and radius == SEARCH then return nil end
    tiles = enemies.off_nests(tiles, avoid)
    total = #tiles
    if #tiles >= TILES and radius < SEARCH then
      total = sources.count_tiles(e.surface, line.resource, {position = home, radius = SEARCH})
      break
    end
  end
  table.sort(tiles, function(a, b)
    local p, q = util.distance(a, home), util.distance(b, home)
    if p ~= q then return p < q end
    if a.x ~= b.x then return a.x < b.x end
    return a.y < b.y
  end)
  local out, seen = {}, {}
  for i = 1, math.min(#tiles, TILES) do
    local x, y = math.floor(tiles[i].x), math.floor(tiles[i].y)
    local k = x .. "," .. y
    if not seen[k] then
      seen[k] = true
      out[#out + 1] = {x = x, y = y}
    end
  end
  return out, total
end

-- The block for a goal with a `line` (goals.add), at the nearest place on the resource with room, or nil and why; nil alone while it
-- is still looking, SHARE corners a call (`goal.line_search`).
function M.place(rec, goal, home, avoid)
  local e, line, kit = rec.entity, goal.line, kits.of(goal)
  local S = goal.line_search
  if not S then
    local list, total = corners(e, line, home, avoid)
    if not list then return nil, "there's no " .. line.resource .. " within " .. SEARCH .. " tiles" end
    S = {list = list, total = total, i = 1}
    goal.line_search = S
  end
  local last = math.min(#S.list, S.i + SHARE - 1)
  for i = S.i, last do
    local x, y = S.list[i].x, S.list[i].y
    local units, area = unit_layout(line, kit, x, y)
    if fits(e, line, kit, units, area, avoid) then
      local b = {cells = {}, machines = {}, recipes = {}, outputs = {}, area = area, kit = kit,
        direct = {units = units, drill = line.drill, dir = inserter_toward(kit.inserter, 0, 1)}}
      for j, u in ipairs(units) do
        -- (goals.machine_pos puts a 2x2 machine half a tile from its cell, so the cell is the furnace minus that.)
        b.cells[j] = {x = u.furnace.x - 0.5, y = u.furnace.y - 0.5}
        b.machines[j], b.recipes[j] = line.furnace, line.recipe
      end
      goal.line_search = nil
      return b
    end
  end
  if last < #S.list then S.i = last + 1 return nil end
  goal.line_search = nil
  return nil, "there's no room for " .. line.units .. " " .. line.drill .. "s in a row on the " .. line.resource .. " near home" ..
    layout.bounded(TILES, S.total, line.resource, "goal resume with x, y on a free part of the patch")
end

-- What the line's block is made of, in the order it goes up: drills, furnaces, then the inserters and chests.
function M.places(b)
  local out = {}
  local d = b.direct
  local item_for = layout.item_for
  for _, u in ipairs(d.units) do out[#out + 1] = {item_for(d.drill), {position = u.drill, direction = 2}} end
  for i, u in ipairs(d.units) do out[#out + 1] = {item_for(b.machines[i]), {position = u.furnace, recipe = smelter.placed_with(b.machines[i], b.recipes[i])}} end
  for _, u in ipairs(d.units) do out[#out + 1] = {kits.of(b).chest, {position = u.chest}} end
  for _, u in ipairs(d.units) do out[#out + 1] = {kits.of(b).inserter, {position = u.inserter, direction = d.dir}} end
  return out
end

goal_kinds.add("line", {unsupplied = true, tells_fed = true, resource = function(goal) return goal.line.resource end})

return M
