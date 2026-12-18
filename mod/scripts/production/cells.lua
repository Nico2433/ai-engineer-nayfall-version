-- Works on goals (goals.lua): their research, power, and machines. Each machine is a "cell": an assembler
-- set to its recipe with a pole, in one column per goal beside the power network, so it grows by adding
-- cells at its open end. Beside the main bus (bus.lua) a feeder belt brings plates to the assemblers, and
-- neighboring cells pass parts by inserter; the engineer carries the rest by hand. The goal's last cell has
-- an inserter into a chest, where its product collects. It's simple, works for any
-- recipe without fluids, and the output is real machine output, which is what a goal is checked against.
--
-- Keep-busy's helpers (gathering, crafting, routes, steam power, the lab) come from autopilot.lua as `h`.
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local plan = require("scripts.knowledge.plan")
local power = require("scripts.knowledge.power")
local bus = require("scripts.production.bus")
local frame = require("scripts.core.frame")
local lines = require("scripts.production.lines")
local belt_line = require("scripts.production.belt_line")
local reach = require("scripts.knowledge.reach")
local site = require("scripts.production.site")
local compat = require("scripts.compat.loader")
local farm = require("scripts.production.farm")
local salvage = require("scripts.production.salvage")
local outpost = require("scripts.production.outpost")
local fluid_line = require("scripts.production.fluid_line")
local unlock = require("scripts.auto.unlock")
local M = {}

local POLE, INSERTER, CHEST, LONG = "small-electric-pole", "inserter", "wooden-chest", "long-handed-inserter"
-- The parts of a goal's column (goals.cell_kit): its own when it has a kit (burner goals use this world's
-- burner inserter and no poles), else the vanilla ones above.
local function kit(b) return (b and b.kit) or goals.VANILLA_KIT end
local CELL_STEP = 4 -- tiles between cells in a column
-- An assembler is topped up to FEED crafts' worth of each ingredient once it's below LOW crafts' worth.
local FEED_CRAFTS, LOW_CRAFTS = 30, 10
-- Until the goal's machines have made their first product, materials are gathered FIRST_CRAFTS crafts'
-- worth at a time (not a full trip), so the first machine-made output comes early.
local FIRST_CRAFTS = 3
-- How long (ticks) a machine fed by inserter from other cells waits short of an input before the engineer
-- brings one craft's worth from stock.
local STARVED = 1800
-- Free cell slots kept past a column's end, so it can grow there.
local GROWTH_CELLS = 2
local growth_now = GROWTH_CELLS -- (find_column's last try for a cold site reserves none)
local LAB_LOW, PACK_BATCH = 5, 10
local MAX_STEPS = 20
-- Stacks of each item the mall's chests hold.
local MALL_STACKS = 2

local function wire_reach()
  local p = prototypes.entity[POLE]
  local ok, v = pcall(function() return p.get_max_wire_distance() end)
  return (ok and v) or p.max_wire_distance or 7.5
end

local function box(l, t, r, b) return {left_top = {x = l, y = t}, right_bottom = {x = r, y = b}} end
local function overlaps(a, b)
  return a.left_top.x < b.right_bottom.x and b.left_top.x < a.right_bottom.x and a.left_top.y < b.right_bottom.y
    and b.left_top.y < a.right_bottom.y
end

-- Poles on a network that has a power source, near `near`.
local function network_poles(e, near)
  local nets = {}
  for _, source in ipairs(goals.power_sources(e.surface, e.force, near)) do
    local id = source.electric_network_id
    if id then nets[id] = true end
  end
  local out = {}
  for _, pole in ipairs(e.surface.find_entities_filtered{type = "electric-pole", force = e.force, position = near, radius = 200}) do
    if pole.electric_network_id and nets[pole.electric_network_id] then out[#out + 1] = pole end
  end
  table.sort(out, function(a, b)
    local da, db = util.distance(a.position, near), util.distance(b.position, near)
    if da ~= db then return da < db end
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    if a.position.y ~= b.position.y then return a.position.y < b.position.y end
    return (a.unit_number or 0) < (b.unit_number or 0)
  end)
  return out
end

-- The direction (0-3) whose inserter drops toward (vx, vy): east is (1, 0), south (0, 1).
local function inserter_toward(vx, vy)
  local drop = prototypes.entity[INSERTER].inserter_drop_position
  local x, y = drop.x or drop[1], drop.y or drop[2]
  for d = 0, 3 do
    if x * vx + y * vy > 0.5 then return d end
    x, y = -y, x
  end
  return 0
end
-- A column can face any way (frame.lua: b.m; nil grows south with its outputs east, as the comments
-- here say): the point (dx, dy) from p in its terms, and the inserter direction dropping toward (vx, vy).
local function off(b, p, dx, dy) return frame.at(b.m, p, dx, dy) end
local function toward(b, vx, vy) return inserter_toward(frame.vec(b.m, vx, vy)) end

local function recipe_uses(recipe, item)
  for _, i in ipairs(recipe.ingredients) do if i.name == item then return true end end
  return false
end

-- Whether point p is on cell i's machine (a 2x2 furnace covers only part of its cell).
local function on_machine(b, i, p)
  local at = goals.machine_pos(b, i)
  local proto = prototypes.entity[b.machines and b.machines[i] or "assembling-machine-1"]
  local w, h = (proto and proto.tile_width or 3) / 2, (proto and proto.tile_height or 3) / 2
  return math.abs(p.x - at.x) < w and math.abs(p.y - at.y) < h
end

-- Inserters in the gap between neighboring cells where one makes what the other uses (cable into
-- circuits, gears into inserters, bricks into walls), so those go across by themselves and not by hand.
local function links(b)
  local out = {}
  for i = 1, #b.recipes - 1 do
    local a, z = prototypes.recipe[b.recipes[i]], prototypes.recipe[b.recipes[i + 1]]
    local at = off(b, b.cells[i], 0, CELL_STEP / 2)
    local above, below = off(b, at, 0, -1), off(b, at, 0, 1)
    local made_a, made_z = a and a.main_product, z and z.main_product
    if made_a and z and recipe_uses(z, made_a.name) and on_machine(b, i, above) and on_machine(b, i + 1, below) then
      out[#out + 1] = {position = at, direction = toward(b, 0, 1), to = i + 1, item = made_a.name}
    elseif made_z and a and recipe_uses(a, made_z.name) and on_machine(b, i + 1, below) and on_machine(b, i, above) then
      out[#out + 1] = {position = at, direction = toward(b, 0, -1), to = i, item = made_z.name}
    end
  end
  return out
end

-- A column of cells with its top machine at o, one per recipe in `recipes` (made in `machines`), facing
-- as m says: positions of machines and poles, an inserter and chest beside each cell making `product` (a
-- recipe, or a set of them for the mall), and the area it takes (with growth room; `left` and `top` tiles
-- of it before the machines' centers, 2.5 by default).
local function column(o, recipes, product, machines, m, left, top)
  local n = #recipes
  local cells, poles, outputs = {}, {}, {}
  for i = 1, n do
    local y = CELL_STEP * (i - 1)
    cells[i] = frame.at(m, o, 0, y)
    poles[i] = frame.at(m, o, 2, y + 2)
    if recipes[i] == product or (type(product) == "table" and product[recipes[i]]) then
      outputs[#outputs + 1] = {inserter = frame.at(m, o, 2, y), chest = frame.at(m, o, 3, y), cell = i}
    end
  end
  local area = frame.box(m, o, -(left or 2.5), -(top or 2.5), 4.5, CELL_STEP * (n - 1 + growth_now) + 3.5)
  return {cells = cells, poles = poles, outputs = outputs, recipes = recipes, machines = machines, area = area, growth = "south", m = m,
    o = o, top = top, n = n}
end

---------------------------------------------------------------------------
-- Parts that aren't passed between neighbors go down a parts belt on the column's east side (3 tiles
-- east of the machines' centers, flowing south and ending at the last cell that takes from it): an
-- inserter from each cell making the item onto it (in the cell's bottom row) and one from it into each
-- cell using it (in the top row, powered by the pole above). One item per belt: a belt that ends holds one
-- kind of item without jamming, filling up until its makers stop. Assemblers take only what they use.

-- Which cells make each item.
local function makers(recipes)
  local out = {}
  for i, name in ipairs(recipes) do
    local r = prototypes.recipe[name]
    local p = r and r.main_product
    if p then
      out[p.name] = out[p.name] or {}
      table.insert(out[p.name], i)
    end
  end
  return out
end

-- The item for a column's parts belt (the one the most cells get from it), with the cells making it above
-- the last that uses it and the cells taking it; and what the links pass ("cell:item" -> true).
local function parts_for(b)
  local linked = {}
  for _, l in ipairs(links(b)) do linked[l.to .. ":" .. l.item] = true end
  local best
  for item, producers in pairs(makers(b.recipes)) do
    local consumers = {}
    for j, name in ipairs(b.recipes) do
      local r = prototypes.recipe[name]
      local proto = b.machines and b.machines[j] and prototypes.entity[b.machines[j]]
      if j > producers[1] and r and recipe_uses(r, item) and not linked[j .. ":" .. item]
          and (not proto or proto.type == "assembling-machine") then
        consumers[#consumers + 1] = j
      end
    end
    if #consumers > 0 and (not best or #consumers > #best.consumers or (#consumers == #best.consumers and item < best.item)) then
      local above = {}
      for _, i in ipairs(producers) do
        if i < consumers[#consumers] then above[#above + 1] = i end
      end
      best = {item = item, producers = above, consumers = consumers}
    end
  end
  return best, linked
end

-- How many of the cells' needs from other cells come by inserter (links, the parts belt).
local function covered(b)
  -- (A settled column (settle) counts the parts belt it kept, with the links settle found: the belt is scored only where it can be built,
  -- and parts_for is not run again.)
  local p, linked
  if b.settled then p, linked = b.parts, b.linked else p, linked = parts_for(b) end
  local n = p and #p.consumers or 0
  for _ in pairs(linked) do n = n + 1 end
  return n
end

-- The order of a column's cells (indices into `recipes`) that covers the most: swaps of two cells while
-- one covers more.
-- Whether the parts belt itself can be built here now: its recipe enabled and what it takes obtainable on this surface (Lignumis lists the transport
-- belt but has no iron to make it). Kept for the tick: it is asked for every candidate place of a column.
local belt_cache = {}
local function belt_makeable(force, surface, center, strict)
  local key = force.index .. ":" .. surface.index .. (strict and "s" or "")
  local c = belt_cache[key]
  if c and c.tick == game.tick then return c.value end
  local r = force.recipes["transport-belt"]
  -- (Strict, for a burner kit (Lignumis): the belt must also be makeable from what the surface gives. An electric kit has the base's plates and
  -- the force's production behind it, ore near home or not: its recipe being enabled is enough.)
  local value = r ~= nil and r.enabled == true
  if value and strict then value = reach.makeable(reach.context(force, surface, center or force.get_spawn_position(surface)), "transport-belt") or false end
  belt_cache[key] = {tick = game.tick, value = value}
  return value
end
local settle -- (below)
local function arrange(recipes, machines, long, west_ok, product, belt_ok)
  local order = {}
  for i = 1, #recipes do order[i] = i end
  local function score()
    local rs, ms = {}, {}
    for k, i in ipairs(order) do rs[k], ms[k] = recipes[i], machines[i] end
    -- (Settled as it will be built: the parts belt is scored only if long inserters or west outputs make it possible.)
    -- (With the goal's own product(s), so the trial column has the outputs settle decides about.)
    local c = column({x = 0.5, y = 0.5}, rs, product, ms)
    settle(c, false, long, west_ok, belt_ok)
    return covered(c)
  end
  local best, improved, rounds = score(), #order > 2, 0
  while improved and rounds < 10 do
    improved, rounds = false, rounds + 1
    for i = 1, #order - 1 do
      for j = i + 1, #order do
        order[i], order[j] = order[j], order[i]
        local s = score()
        if s > best then best, improved = s, true
        else order[i], order[j] = order[j], order[i] end
      end
    end
  end
  return order
end

-- Settles a column's parts belt and outputs: an output where the parts belt runs past (or that goes up to
-- the bus's labs, `rise`) uses a long-handed inserter reaching over it, into a chest 4 tiles out (or onto the
-- riser belt there). Without long-handed inserters a column off the bus (`west_ok`) takes such outputs out on its
-- west side instead (an inserter 2 tiles west of the machine's center into a chest at 3, `out.west`, with a pole
-- beside it, the area 1 tile wider), so one producer feeds many consumers over the parts belt with the burner kit's
-- plain inserters too; else such a column gets no parts belt.
-- (The span is in tiles down the column from its first cell, `along`; older saves' are map y.)
settle = function(c, rise, can_long, west_ok, belt_ok)
  c.parts, c.linked = parts_for(c)
  -- (No parts belt at all where the belt itself can't be made here, with long inserters or without.)
  if belt_ok == false then c.parts = nil end
  -- (No parts belt where it can't be built, or where outputs can't cross it: a burner kit without belts or long inserters.)
  if not can_long and not west_ok then c.parts = nil end
  local span
  if c.parts then
    span = {top = CELL_STEP * (c.parts.producers[1] - 1) + 1, bottom = CELL_STEP * (c.parts.consumers[#c.parts.consumers] - 1) - 1,
      along = true}
  end
  for _, out in ipairs(c.outputs) do
    local y = CELL_STEP * (out.cell - 1)
    local cell = c.cells[out.cell]
    out.long, out.west, out.inserter, out.chest = nil, nil, off(c, cell, 2, 0), off(c, cell, 3, 0)
    if rise or (span and y >= span.top and y <= span.bottom) then
      if not can_long then
        -- (West only where the machine reaches that side: a 2x2 furnace's output stays on the east.)
        if west_ok and not rise and on_machine(c, out.cell, off(c, cell, -1, 0)) then
          out.west, out.inserter, out.chest = true, off(c, cell, -2, 0), off(c, cell, -3, 0)
          c.west_out = true
        else
          c.parts, span = nil, nil
        end
      else
        out.long = true
        out.chest = not rise and off(c, cell, 4, 0) or nil
      end
    end
  end
  c.span = span
  c.settled = true
  if c.west_out and c.parts then
    c.area = frame.box(c.m, c.o, -3.5, -(c.top or 2.5), 4.5, CELL_STEP * (c.n - 1 + growth_now) + 3.5)
  elseif c.west_out then
    -- (The parts belt was dropped after all: outputs back on the east side.)
    for _, out in ipairs(c.outputs) do
      if out.west then
        local cell = c.cells[out.cell]
        out.west, out.inserter, out.chest = nil, off(c, cell, 2, 0), off(c, cell, 3, 0)
      end
    end
    c.west_out = nil
  end
end

-- The parts belt's places: the belt, and the inserters onto it and off it.
local function parts_places(b)
  local p, span = b.parts, b.span
  if not (p and span) then return {} end
  local out = {}
  local first = b.cells[1]
  local top, bottom = span.top, span.bottom
  if not span.along then top, bottom = top - first.y, bottom - first.y end
  for t = top, bottom do out[#out + 1] = {"transport-belt", {position = off(b, first, 3, t), direction = frame.dir(b.m, 2)}} end
  local inserter = kit(b).inserter
  for _, i in ipairs(p.producers) do
    out[#out + 1] = {inserter, {position = off(b, b.cells[i], 2, 1), direction = toward(b, 1, 0)}}
  end
  for _, j in ipairs(p.consumers) do
    out[#out + 1] = {inserter, {position = off(b, b.cells[j], 2, -1), direction = toward(b, -1, 0)}}
  end
  return out
end

-- Whatever else is in an area, these don't stop building (trees and rocks are chopped when placing).
local PASSABLE = {tree = true, ["simple-entity"] = true, character = true, corpse = true, ["character-corpse"] = true,
  fire = true, ["item-entity"] = false}

local function clear(e, area, keep_out)
  for _, k in ipairs(keep_out) do if overlaps(area, k) then return false end end
  local surface = e.surface
  if surface.count_entities_filtered{area = area, type = "resource"} > 0 then return false end
  for _, entity in ipairs(surface.find_entities_filtered{area = area}) do
    if not PASSABLE[entity.type] then return false end
  end
  local ok, water = pcall(surface.count_tiles_filtered, {area = area, collision_mask = "water_tile"})
  if ok and water > 0 then return false end
  return true
end

-- Areas a new column must stay out of: the power plant's room and other goals' columns (with their growth
-- room), and the bus's area unless `without_bus` (columns on the bus go there).
local TOWER_REACH = 256

-- What the other engineers on `rec`'s surface have reserved but not built: their power plant's room and what keep-busy
-- planned (`planned(state, without_bus)`: autopilot's planned_areas: science unit, ore plan, bus), in engineer id order.
-- Planning, publishing and parking storage of every engineer keep out of all of it.
-- A claim belongs to the surface it was made on and stays while the plan does: a dead engineer's plan (no body: the surface
-- it died on) still reserves, and `without_bus` (this engineer's own column going on its own bus) never takes away another
-- engineer's bus.
function M.sibling_areas(rec, without_bus, planned)
  local out, name = {}, rec.entity.surface.name
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    local os = other ~= rec and other.auto
    -- (Each plan carries the surface it was made on; one from an older save has the body's, or the one it died on.)
    local where = other.entity and other.entity.valid and other.entity.surface.name or other.died_on
    if os then
      local plant = os.plant
      if plant and plant.room and (plant.surface or where) == name then out[#out + 1] = power.growth_area(plant) end
      for _, box in ipairs(planned and planned(os, false, name, where) or {}) do out[#out + 1] = box end
    end
  end
  return out
end

local function keep_out(rec, s, h, without_bus, near)
  local out = {}
  if s.plant and s.plant.room then out[#out + 1] = power.growth_area(s.plant) end
  -- (Goals' columns and lines, and farms' planting areas.)
  -- (Every owner's, on this surface: their goals' buildings are in the way whoever asked for them. With `near` (a box): only
  -- those that reach it, from the chunk index.)
  for _, box in ipairs(near and goals.areas_near(rec.entity.surface.name, near) or goals.areas_on(rec.entity.surface.name)) do out[#out + 1] = box end
  -- (Keep-busy's planned science units and smelting area.)
  for _, box in ipairs(h and h.planned_areas and h.planned_areas(s, without_bus) or {}) do out[#out + 1] = box end
  -- (And every other engineer's on this surface: their power plant's room and planned areas are in the way as much as ours.)
  for _, box in ipairs(M.sibling_areas(rec, without_bus, h and h.planned_areas)) do out[#out + 1] = box end
  -- (Agricultural towers' planting areas, any force's: a building there stops the tower planting.)
  local e = rec.entity
  if near then
    -- (Towers round the area only: a tower's planting area reaches a few tiles past it.)
    local cx, cy = (near.left_top.x + near.right_bottom.x) / 2, (near.left_top.y + near.right_bottom.y) / 2
    local reach = math.max(near.right_bottom.x - near.left_top.x, near.right_bottom.y - near.left_top.y) / 2 * 1.5 + 24
    for _, box in ipairs(site.tower_areas(e.surface, {x = cx, y = cy}, reach)) do out[#out + 1] = box end
  else
    for _, box in ipairs(site.tower_areas(e.surface, s.home or e.position, TOWER_REACH)) do out[#out + 1] = box end
  end
  return out
end
M.keep_out = keep_out
-- The lanes of other goals' underground pipes (fluid_line.step keeps new pairs off them).
M.fluid_lanes = function(surface, near) return goals.lanes_on(surface, nil, near) end
M.fluid_claims = function(surface, near) return goals.fluid_claims(surface, nil, near) end
-- A number that moves when any goal's reserved layout on the surface does (a row's final check starts again when it moves).
M.layout_rev = function(surface) return goals.layout_rev(surface) end
M.layout_ready = function(surface, clock) return goals.layout_ready(surface, false, clock) end

-- Poles from `from` (a powered pole) to `to`, each in wire reach of the last and placeable, outside the
-- keep-out areas; nil if there's no such line.
local function segment(e, from, to, wire, avoid)
  local d = util.distance(from, to)
  if d <= wire then return {} end
  local n = math.ceil(d / (wire - 0.5)) - 1
  local line, last = {}, from
  for i = 1, n do
    local tx, ty = from.x + (to.x - from.x) * i / (n + 1), from.y + (to.y - from.y) * i / (n + 1)
    local best
    for dx = -1, 1 do
      for dy = -1, 1 do
        local p = {x = math.floor(tx) + dx + 0.5, y = math.floor(ty) + dy + 0.5}
        -- (The tile against each keep-out box, by numbers: no box made per test, a long list is looked through for every tile tried.)
        local inside = false
        local x0, y0, x1, y1 = p.x - 0.5, p.y - 0.5, p.x + 0.5, p.y + 0.5
        for _, k in ipairs(avoid) do
          if x0 < k.right_bottom.x and k.left_top.x < x1 and y0 < k.right_bottom.y and k.left_top.y < y1 then inside = true break end
        end
        if not inside and util.distance(p, last) <= wire and util.can_build(e.surface, e.force, POLE, p, 0) then
          if not best or util.distance(p, {x = tx, y = ty}) < util.distance(best, {x = tx, y = ty}) then best = p end
        end
      end
    end
    if not best then return nil end
    line[#line + 1] = best
    last = best
  end
  if util.distance(last, to) > wire then return nil end
  return line
end

-- The same, run straight along the map's axes: one straight line, or two meeting at a corner pole (an
-- L), and only a slanted line when neither fits.
local function pole_line(e, from, to, wire, avoid)
  if math.abs(from.x - to.x) < 1 or math.abs(from.y - to.y) < 1 or util.distance(from, to) <= wire then
    return segment(e, from, to, wire, avoid)
  end
  for _, corner in ipairs({{x = to.x, y = from.y}, {x = from.x, y = to.y}}) do
    local c = {x = math.floor(corner.x) + 0.5, y = math.floor(corner.y) + 0.5}
    local inside = false
    for _, k in ipairs(avoid) do if overlaps(box(c.x - 0.5, c.y - 0.5, c.x + 0.5, c.y + 0.5), k) then inside = true end end
    if not inside and util.can_build(e.surface, e.force, POLE, c, 0) then
      local a = segment(e, from, c, wire, avoid)
      local b = a and segment(e, c, to, wire, avoid)
      if b then
        a[#a + 1] = c
        for _, p in ipairs(b) do a[#a + 1] = p end
        return a
      end
    end
  end
  return segment(e, from, to, wire, avoid)
end

M.network_poles, M.pole_line, M.wire_reach = network_poles, pole_line, wire_reach

-- The powered network's poles nearest `near` (at most `keep`), as network_poles finds them but a slice a call, its state a
-- plain table `holder[field]` (kept in the caller's goal, so a save goes on from it): the
-- networks of the power sources first, then the 400x400 round `near` in 16 squares, one a call, the nearest kept (nearest
-- first, ties by x, y, unit number). The positions, or false while it goes on. (No filter finds "poles of a powered network":
-- each pole's network is asked, so the area is read in parts.)
function M.anchors_step(rec, holder, field, near, keep)
  local e = rec.entity
  local N = holder[field]
  if not N then
    holder[field] = {nets = {}, si = 0, i = 0, best = {}}
    return false
  end
  if N.si < 16 then
    -- (The power sources, like goals.power_sources but in 16 squares of 128 round `near`, one a call.)
    local cx, cy = N.si % 4, math.floor(N.si / 4)
    N.si = N.si + 1
    local x0, y0 = near.x - 256 + cx * 128, near.y - 256 + cy * 128
    for _, source in ipairs(e.surface.find_entities_filtered{area = {{x0, y0}, {x0 + 128, y0 + 128}}, force = e.force,
        type = {"generator", "solar-panel", "electric-energy-interface", "burner-generator"}}) do
      local id = source.electric_network_id
      if id then N.nets[id] = true end
    end
    return false
  end
  if N.i >= 16 then
    local from = {}
    for i, b in ipairs(N.best) do from[i] = {x = b.x, y = b.y} end
    holder[field] = nil
    return from
  end
  local cx, cy = N.i % 4, math.floor(N.i / 4)
  N.i = N.i + 1
  local x0, y0 = near.x - 200 + cx * 100, near.y - 200 + cy * 100
  for _, pole in ipairs(e.surface.find_entities_filtered{type = "electric-pole", force = e.force, area = {{x0, y0}, {x0 + 100, y0 + 100}}}) do
    local id = pole.electric_network_id
    if id and N.nets[id] then
      local p = pole.position
      local d = util.distance(p, near)
      local un = pole.unit_number or 0
      local dup = false
      for _, b in ipairs(N.best) do if b.un == un then dup = true end end
      if d <= 200 and not dup then
        local at = #N.best + 1
        for i, b in ipairs(N.best) do
          if d < b.d or (d == b.d and (p.x < b.x or (p.x == b.x and (p.y < b.y or (p.y == b.y and un < b.un))))) then at = i; break end
        end
        if at <= keep then
          table.insert(N.best, at, {d = d, x = p.x, y = p.y, un = un})
          if #N.best > keep then table.remove(N.best) end
        end
      end
    end
  end
  return false
end


local function present(surface, name, p)
  return surface.find_entities_filtered{name = name, position = p, radius = 0.6}[1]
end

local function key(p) return math.floor(p.x) .. "," .. math.floor(p.y) end

-- A column on the main bus (bus.lua), in the first free slot where it and its bus parts fit: a feeder belt
-- runs down its west side with an inserter from it into each assembler, so plates come by belt. Nil when
-- there's no bus yet (no ore lines, or no splitters researched) or no slot fits.
local function can_long(force)
  local r = force.recipes[LONG]
  return r ~= nil and r.enabled
end
-- Whether the goal's own kit can build the long inserter a parts belt needs (a burner kit's own long one, else the vanilla one) now: a column is
-- scored and laid out only with what its kit can really put up.
local function can_long_kit(force, goal_kit)
  local name = (goal_kit or goals.VANILLA_KIT).long
  local r = name and force.recipes[name]
  return r ~= nil and r.enabled == true
end

-- The science belt's lane for a column making `product` in slot k: science packs the labs use go up to
-- the labs on the bus, one kind per lane. The south lane first; the north lane's way round is in the
-- third lab's place for slot 0. Nil when it isn't a pack, or no lane is free.
local LAB_PACKS = {["automation-science-pack"] = true, ["logistic-science-pack"] = true, ["military-science-pack"] = true}
local function science_lane(s, product, k, force)
  local r = type(product) == "string" and prototypes.recipe[product]
  local pack = r and r.main_product and r.main_product.name
  local lab = force.recipes["lab"]
  if not (pack and LAB_PACKS[pack] and can_long(force) and lab and lab.enabled) then return nil end
  local used = {}
  for p, lane in pairs(s.science_lanes or {}) do
    if p == pack then return nil end
    used[lane] = true
  end
  if not used.south then return "south", pack end
  if not used.north and k >= 1 then return "north", pack end
end

local function on_bus(rec, s, recipes, product, machines, h)
  local e = rec.entity
  local surface, force = e.surface, e.force
  local g = bus.geometry(s.ore_plan)
  if not g then return nil end
  for _, item in ipairs(bus.ITEMS) do
    local r = force.recipes[item]
    if not (r and r.enabled) then return nil end
  end
  local avoid = keep_out(rec, s, h, true)
  local base, old = bus.base(g)
  -- Where the plate belts used to end (an inserter and chest): cleared before the bus is built.
  local skip = {}
  for _, o in ipairs(old) do skip[key(o.inserter)], skip[key(o.chest)] = true, true end
  s.bus_slots = s.bus_slots or {}
  local taken = {}
  for k in pairs(s.bus_slots) do taken[tonumber(k)] = true end
  local wire = wire_reach() - 0.5
  -- A science column tries every slot with its way up to the labs first, then without (packs into a
  -- chest): a slot without a lane (slot 0 once the south lane is taken) would leave it never reaching the
  -- labs, and the build order's red science never retired.
  for pass = 1, 2 do
  for k = 0, bus.SLOTS - 1 do
    local science, pack = science_lane(s, product, k, force)
    local lanes = pass == 1 and {science} or {false}
    for _, lane in ipairs(not taken[k] and lanes or {}) do
      local A = bus.feeder_x(g, k)
      local o = bus.tile(g, A + 3, 10)
      local c = column(o, recipes, product, machines, g.m, 4.5, 1.5)
      settle(c, lane ~= false, can_long(force))
      local places = bus.slot(g, k, taken, 10 + CELL_STEP * (#recipes - 1) + 1)
      for _, pl in ipairs(base) do places[#places + 1] = pl end
      for _, pl in ipairs(bus.power(g, k)) do places[#places + 1] = pl end
      if lane and #c.outputs > 0 then
        -- Up to the labs: a riser from the bottom product cell, and the labs with the science belt.
        local riser, x = bus.riser(g, k, lane, 10 + CELL_STEP * (c.outputs[#c.outputs].cell - 1))
        for _, pl in ipairs(riser) do places[#places + 1] = pl end
        local head = math.max(s.science_head or 0, x + 1)
        for _, pl in ipairs(bus.labs(g, head)) do places[#places + 1] = pl end
        c.science = {lane = lane, pack = pack, head = head}
      end
      local fits = clear(e, c.area, avoid)
      local tiles = {c.area}
      for _, pl in ipairs(fits and places or {}) do
        local name, p = prototypes.item[pl[1]].place_result.name, pl[2].position
        if not (skip[key(p)] or present(surface, name, p) or util.can_build(surface, force, name, p, pl[2].direction or 0)) then
          fits = false
          break
        end
        -- (Its whole footprint: a lab's, not just its middle tile, or a pole line can run through its edge.)
        local proto = prototypes.entity[name]
        -- (The longer side both ways: a splitter turns with the frame.)
        local half = math.max(proto.tile_width or 1, proto.tile_height or 1) / 2
        tiles[#tiles + 1] = box(p.x - half, p.y - half, p.x + half, p.y + half)
      end
      if fits then
        c.feeds, c.west = {}, {}
        for i, cell in ipairs(c.cells) do
          local proto = machines[i] and prototypes.entity[machines[i]]
          if proto and proto.type == "assembling-machine" and proto.tile_width == 3 then
            c.feeds[#c.feeds + 1] = {position = off(c, cell, -2, 0), direction = toward(c, 1, 0)}
          end
          c.west[i] = off(c, cell, -2, 2)
        end
        -- Pole lines to the taps' poles and the column, from the network or a pole planned before.
        for _, a in ipairs(avoid) do tiles[#tiles + 1] = a end
        local known = {}
        for _, p in ipairs(network_poles(e, o)) do known[#known + 1] = p.position end
        local targets = {}
        for _, pl in ipairs(places) do
          if pl[1] == POLE and not present(surface, POLE, pl[2].position) then targets[#targets + 1] = pl[2].position end
        end
        targets[#targets + 1] = c.west[1]
        for _, b in ipairs(bus.corridor(g)) do tiles[#tiles + 1] = b end
        c.line = {}
        -- The target nearest a pole first, so later ones can start from it.
        while fits and #targets > 0 do
          local from, to, at, d
          for t, target in ipairs(targets) do
            for _, p in ipairs(known) do
              local pd = util.distance(p, target)
              if not d or pd < d then from, to, at, d = p, target, t, pd end
            end
          end
          table.remove(targets, at or 1)
          local line = from and pole_line(e, from, to, wire, tiles)
          if not line then
            fits = false
            break
          end
          for _, p in ipairs(line) do
            c.line[#c.line + 1] = p
            known[#known + 1] = p
          end
          known[#known + 1] = to
        end
        if fits then
          c.bus = {slot = k, places = places}
          return c
        end
      end
    end
  end
  end
end

local block_places -- (defined further down)

-- Whether `name` at p works there: it doesn't freeze, or a heat source or a compat pack warms it.
local function stays_warm(surface, name, p, dir)
  return not site.needs_heat(surface, prototypes.entity[name]) or site.warm(surface, name, p, dir or 0)
    or compat.heats(surface, name, p)
end
M.stays_warm = stays_warm -- (autopilot's hand-fed machines)

-- Where a first pole could go beside a generator no pole reaches yet: free tiles just outside its box (within a small pole's supply
-- area of it, which then joins the generator to the network), outside the keep-out areas, as {position, new = true} in place of the
-- poles of a network (the nearest to `near` first, a few per generator).
local function generator_poles(e, near, avoid)
  local out = {}
  for _, g in ipairs(goals.power_sources(e.surface, e.force, near)) do
    local b = g.bounding_box
    local found = {}
    for pass = 1, 2 do
      for gap = 0.5, 1.5 do
        local x0, y0, x1, y1 = b.left_top.x - gap, b.left_top.y - gap, b.right_bottom.x + gap, b.right_bottom.y + gap
        for x = math.floor(x0) + 0.5, x1, 1 do
          for y = math.floor(y0) + 0.5, y1, 1 do
            local ring = x < b.left_top.x or x > b.right_bottom.x or y < b.left_top.y or y > b.right_bottom.y
            if ring then
              local p = {x = x, y = y}
              local free = util.can_build(e.surface, e.force, POLE, p, 0)
              for _, k in ipairs(pass == 1 and avoid or {}) do
                if x - 0.5 < k.right_bottom.x and k.left_top.x < x + 0.5 and y - 0.5 < k.right_bottom.y and k.left_top.y < y + 0.5 then free = false end
              end
              if free then found[#found + 1] = {position = p, new = true} end
            end
          end
        end
      end
      if #found > 0 then break end
    end
    table.sort(found, function(a, b2)
      local da, db = util.distance(a.position, near), util.distance(b2.position, near)
      if da ~= db then return da < db end
      if a.position.x ~= b2.position.x then return a.position.x < b2.position.x end
      return a.position.y < b2.position.y
    end)
    for i = 1, math.min(#found, 4) do out[#out + 1] = found[i] end
  end
  return out
end

-- A cold site's search for a column (find_column) looks at thousands of spots, turned every way: COLUMN_WORK units of it a decision (a spot 1,
-- its warmth and room 4, each way it can be turned 10), resumed at the next from goal.column_search. All in one tick hung the game.
local COLUMN_WORK = 1500

-- Where a goal's column goes: on the main bus when there is one, else as near home as possible with its
-- first pole in wire reach of a powered pole, else further out with a line of poles to it.
local function find_column(rec, s, recipes, product, machines, h, cells_kit, goal)
  local e = rec.entity
  local n = #recipes
  -- Burner cells (no poles) need no network: as near home as a clear area allows.
  if cells_kit and not cells_kit.pole then
    local home = s.home or e.position
    local avoid = keep_out(rec, s, h)
    -- Where machines freeze (Obsidiax), the column goes where every part of it stays warm: also searched
    -- around the nearest liquid of each kind (lava shores) and heat source, turned or mirrored to follow them.
    local cold = false
    for _, name in ipairs(machines) do cold = cold or site.needs_heat(e.surface, prototypes.entity[name]) end
    local anchors, frames = {home}, {false}
    if cold then
      local near = power.nearest_fluids(e.surface, home, 256)
      local labels = {}
      for label in pairs(near) do labels[#labels + 1] = label end
      table.sort(labels)
      for _, label in ipairs(labels) do anchors[#anchors + 1] = near[label].position end
      local heat = site.nearest_heat(e.surface, home, 64)
      if heat then anchors[#anchors + 1] = heat.position end
      for dir = 0, 3 do
        frames[#frames + 1] = frame.make(dir, false)
        frames[#frames + 1] = frame.make(dir, true)
      end
    end
    local belt_ok = belt_makeable(e.force, e.surface, home, true)
    -- (More anchors where it's cold: sampled tiles of each liquid kind round home, not only the nearest tile, whose shore may be too short
    -- or too blocked for a 7-wide column.)
    local near_lava
    if cold then
      for _, label in ipairs(power.labels()) do
        local samples = power.shore_samples(e.surface, home, label, 96, 12)
        for _, p in ipairs(samples) do anchors[#anchors + 1] = p end
        if label == "lava" and samples[1] then near_lava = util.distance(home, samples[1]) end
      end
    end
    -- The first try keeps the two growth cells clear; a cold site that has none for it takes the column without that room.
    local want = table.concat(recipes, ",")
    local S = goal.column_search
    if not (S and S.recipes == want) then S = {recipes = want, pass = 1, a = 1, d = 1, seen = {}} end
    local work, offs = COLUMN_WORK, h.offsets()
    local first = prototypes.entity[machines[1]]
    for pass = S.pass, cold and 2 or 1 do
      growth_now = pass == 1 and GROWTH_CELLS or 0
      for ai = S.a, #anchors do
        local hx, hy = math.floor(anchors[ai].x), math.floor(anchors[ai].y)
        for di = S.d, #offs do
          if work <= 0 then
            growth_now = GROWTH_CELLS
            S.pass, S.a, S.d = pass, ai, di
            goal.column_search = S
            return nil, "looking for a clear spot for the " .. goal.item .. " machines" .. (cold and " that stays warm" or ""), true
          end
          local d = offs[di]
          local o = d[1] % 2 == 0 and d[2] % 2 == 0 and {x = hx + d[1] + 0.5, y = hy + d[2] + 0.5}
          local k = o and (o.x .. "," .. o.y)
          if o and not S.seen[k] then
            S.seen[k] = true
            work = work - 1
            -- (The first machine stands on the origin whichever way the column turns: its warmth and room rule most spots out.)
            local ok = true
            if cold then
              work = work - 4
              ok = stays_warm(e.surface, machines[1], o) and clear(e, site.footprint(first, o, 0), avoid)
            end
            for _, m in ipairs(ok and frames or {}) do
              work = work - 10
              local c = column(o, recipes, product, machines, m or nil)
              settle(c, false, cells_kit.long ~= nil, belt_ok, belt_ok)
              c.kit = cells_kit
              if clear(e, c.area, avoid) then
                local fits = true
                for _, pl in ipairs(cold and block_places(c, {}) or {}) do
                  if not stays_warm(e.surface, prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction) then
                    fits = false
                    break
                  end
                end
                if fits then
                  growth_now = GROWTH_CELLS
                  goal.column_search = nil
                  c.line = {}
                  return c
                end
              end
            end
          end
        end
        S.d = 1
      end
      S.a, S.seen = 1, {}
    end
    growth_now = GROWTH_CELLS
    goal.column_search = nil
    return nil, "there's no clear 7x" .. (CELL_STEP * (n + GROWTH_CELLS)) .. " area near home" ..
      (cold and (" that stays warm (machines freeze here away from heat; " ..
        (near_lava and ("the nearest lava is " .. math.floor(near_lava) .. " tiles from home") or "no lava within 96 tiles of home") ..
        ", and no 7x" .. (CELL_STEP * n) .. " stretch of its shore or of a heat source is clear and warm in any of the 8 turns; " ..
        "clear the rock plants and buildings along that shore, or heat a clear spot near home:" .. site.heat_help(e.surface, home) .. ")") or "")
  end
  local c = on_bus(rec, s, recipes, product, machines, h)
  if c then return c end
  local home = s.home or e.position
  local poles = network_poles(e, home)
  local wire = wire_reach() - 0.5
  local avoid = keep_out(rec, s, h)
  -- A generator with no pole yet (a plant just built by the goal's power task): the line starts with a pole of its own beside it.
  local virtual = #poles == 0
  if virtual then poles = generator_poles(e, home, avoid) end
  if #poles == 0 then return nil, "there's no powered pole to connect to" end
  -- First right by a pole (any of the 25 nearest home), then up to 20 tiles from one of the 5 nearest,
  -- every third tile (each try searches an area, so this is kept to about a thousand).
  for pass, reach in ipairs({wire, 40}) do
    for i = 1, math.min(#poles, pass == 1 and 25 or 5) do
      local anchor = poles[i].position
      local ax, ay = math.floor(anchor.x), math.floor(anchor.y)
      for _, off in ipairs(h.offsets()) do
        local o = {x = ax + off[1] + 0.5, y = ay + off[2] + 0.5}
        local try = (pass == 1 or (off[1] % 3 == 0 and off[2] % 3 == 0)) and util.distance({x = o.x + 2, y = o.y + 2}, anchor) <= reach
        local c = try and column(o, recipes, product, machines)
        if c then
          local belt_ok = belt_makeable(e.force, e.surface, s.home or e.position, cells_kit and not cells_kit.pole)
          settle(c, false, can_long_kit(e.force, cells_kit), belt_ok, belt_ok)
        end
        if c and clear(e, c.area, avoid) then
          local line = pole_line(e, anchor, c.poles[1], wire, {c.area, table.unpack(avoid)})
          if line then
            if virtual then table.insert(line, 1, anchor) end
            c.line = line
            return c
          end
        end
      end
    end
  end
  return nil, "there's no clear 7x" .. (CELL_STEP * (n + GROWTH_CELLS)) .. " area near the power network"
end

-- The goal's cells, upstream first, from its BUILD tasks.
local function cell_tasks(goal)
  local out = {}
  for _, t in ipairs(goal.tasks) do
    if t.kind == "BUILD" then
      for _ = 1, t.count or 1 do out[#out + 1] = t end
    end
  end
  return out
end

-- Everything in a goal's column ({item, {position, direction, recipe}}), in the order it goes up.
function block_places(b, list)
  local places = {}
  local K = kit(b)
  if K.pole then
    for _, p in ipairs(b.line or {}) do places[#places + 1] = {K.pole, {position = p}} end
  end
  for _, pl in ipairs(b.bus and b.bus.places or {}) do places[#places + 1] = pl end
  if K.pole then
    for _, p in ipairs(b.west or {}) do places[#places + 1] = {K.pole, {position = p}} end
  end
  for i, recipe in ipairs(b.recipes) do
    if K.pole then places[#places + 1] = {K.pole, {position = b.poles[i]}} end
    -- The machine each task was planned with (the best unlocked assembler or furnace). A furnace takes no
    -- recipe: it smelts whatever it's fed.
    local machine = b.machines and b.machines[i] or (list[i] and list[i].machine)
    local proto = machine and prototypes.entity[machine]
    local item = proto and proto.items_to_place_this and proto.items_to_place_this[1]
    local furnace = proto and proto.type == "furnace"
    places[#places + 1] = {item and item.name or "assembling-machine-1",
      {position = goals.machine_pos(b, i), recipe = not furnace and recipe or nil}}
  end
  -- Inserters into machines only once the machines (with their recipes) are there: one placed before would
  -- pick up whatever passes and hold it, waiting for a machine that doesn't take it.
  for _, f in ipairs(b.feeds or {}) do places[#places + 1] = {K.inserter, f} end
  for _, out in ipairs(b.outputs) do
    places[#places + 1] = {out.long and (K.long or LONG) or K.inserter, {position = out.inserter, direction = toward(b, out.west and -1 or 1, 0)}}
    if out.chest then places[#places + 1] = {K.chest, {position = out.chest}} end
    -- (A west output's electric inserter is out of the east pole's reach: a pole beside it.)
    if out.west and K.pole then places[#places + 1] = {K.pole, {position = off(b, b.cells[out.cell], -2, 1)}} end
  end
  for _, link in ipairs(links(b)) do places[#places + 1] = {K.inserter, link} end
  for _, pl in ipairs(parts_places(b)) do places[#places + 1] = pl end
  return places
end

-- Places the goal's column (what's missing of it).
-- A goal with a line (lines.lua): drills feeding furnaces by themselves, placed on the resource.
-- A belt line (goal.line.mode "belt", belt_line.lua): drills onto one belt, furnaces taking ore and fuel off it,
-- the fuel from a chest at the belt's head.
local function build_line(rec, w, goal, h)
  local s, e = h.state(rec), rec.entity
  local L = goal.line
  local belt = L.mode == "belt"
  if not goal.block then
    local b, code, why
    -- (A belt line's site is searched for over several calls, a bounded share each: belt_line.step.)
    if belt then b, code, why = belt_line.step(rec, goal, s.home or e.position, keep_out(rec, s, h))
    else b, why = lines.place(rec, goal, s.home or e.position, keep_out(rec, s, h)) end
    if not b and belt and not code then return nil, "planning the " .. goal.item .. " belt line" end
    if not b then return nil, why, true, code end
    goal.block = b goals.touch(goal, rec.id)
    if belt then
      local fuel_from = L.fuel_drills and (" from " .. L.fuel_drills .. " drills on the " .. L.fuel_resource .. " beside its head")
        or " from a chest at its head that I keep filled"
      h.tell(rec, "Building the " .. goal.item .. " belt line on the " .. L.resource .. (b.belt.fitted and " (fitted to the patch's shape)" or "") ..
        ": " .. L.drills .. " " .. L.drill .. "s onto a " ..
        L.belt .. ", " .. L.furnaces .. " " .. L.furnace .. "s taking the ore" .. (L.fuel and (" and " .. L.fuel .. " off it, the " .. L.fuel ..
        fuel_from) or " off it") .. ".")
    else
      h.tell(rec, "Building the " .. goal.item .. " line on the " .. L.resource .. ": " .. L.units ..
        " drill" .. (L.units > 1 and "s" or "") .. " feeding furnaces by themselves.")
    end
  end
  -- Fuel for the burner inserters still to place, gathered with the parts: they're primed as they go up.
  local extra
  local b = goal.block
  local name = kit(b).inserter
  local ins = prototypes.entity[name]
  local f = ins and ins.burner_prototype and goals.fuel_item(e.surface, e.force)
  local places = belt and belt_line.places(goal) or lines.places(b)
  if f and prototypes.item[f] then
    local missing = 0
    for _, pl in ipairs(places) do
      if pl[1] == name and not present(e.surface, name, pl[2].position) then missing = missing + 1 end
    end
    if missing > 0 then extra = {{f, missing * util.PRIME_FUEL}} end
  end
  local action, waiting, steps = h.place_all(rec, w, places, extra, goal.item .. " line")
  if not steps then return action, waiting end
  if #steps == 0 then
    goal.block.placed = true
    return nil
  end
  local partial = #steps > MAX_STEPS
  while #steps > MAX_STEPS do table.remove(steps) end
  return {kind = "steps", describe = "building the " .. goal.item .. " line", args = {steps = steps},
    info = {label = goal.item .. " line", partial = partial}}
end

-- A placed belt line's fuel chest, refilled by watermarks (ACTIVE or COMPLETE): once under BELT_FUEL_LOW it's
-- filled to BELT_FUEL_HIGH (at most a stack) with the line's fuel, gathered like any other (`goal.fuel_refill`
-- until it's there). It's never collected from or cleaned. An action, or nil and what it waits for; an empty
-- chest is the goal's problem (`goal.belt_problem`) until fuel is in it again.
local BELT_FUEL_LOW, BELT_FUEL_HIGH = 10, 50
local function keep_belt(rec, w, goal, h)
  local b, L = goal.block, goal.line
  -- (A line with fuel drills has no chest: its feeder brings the fuel.)
  if not (b and b.placed and b.belt and L.fuel and b.belt.fuel_chest) then return nil end
  local chest = belt_line.fuel_chest(rec, goal)
  -- (Gone: the finished line's parts check puts it back; said meanwhile.)
  if not chest then
    goal.belt_problem = "NO_FUEL_CHEST: the fuel chest at the " .. goal.item .. " line's head is gone; it's put back with the line's missing parts"
    return nil
  end
  local fuel = L.fuel
  local have = chest.get_item_count(fuel)
  local high = math.min(BELT_FUEL_HIGH, prototypes.item[fuel].stack_size)
  if have >= high or (have >= BELT_FUEL_LOW and not goal.fuel_refill) then
    goal.fuel_refill, goal.belt_problem = nil, nil
    return nil
  end
  goal.fuel_refill = true
  goal.belt_problem = have == 0 and ("NO_FUEL: the fuel chest at the " .. goal.item .. " line's head is empty; bringing " .. fuel) or nil
  local e = rec.entity
  local want = high - have
  if e.get_item_count(fuel) < want then
    local action, waiting, busy = h.get_items(rec, w, {{fuel, want}}, goal.item .. " line's fuel")
    if busy then return action, waiting end
  end
  local held = e.get_item_count(fuel)
  if held == 0 then return nil, "gathering " .. fuel .. " for the " .. goal.item .. " line's fuel chest" end
  return {kind = "steps", describe = "filling the " .. goal.item .. " line's fuel chest",
    args = {steps = {{action = "insert", item = fuel, count = math.min(want, held), x = chest.position.x, y = chest.position.y}}}}
end

-- A building of ours at p (diagnose's lookups: by force, never someone else's at that spot).
local function own(e, name, p)
  return e.surface.find_entities_filtered{name = name, position = p, radius = 0.6, force = e.force}[1]
end

-- How a fluid line's burner machine `proto` gets its fuel, in this order: one obtainable here (goals.burner_fuel:
-- made or gathered, `made`), one the engineer holds that burns in it, else (only for the owner's goals, the line
-- being their request as a farm is) one a starter chest near `home` holds, `chests` sorted by position. The chest
-- search (64 tiles round home) runs only when the rest gives nothing and at most every FLUID_CHEST_CHECK ticks
-- (`F.chest_at`). Nil when nothing fuels it now.
local FLUID_CHEST_CHECK = 600
local function fluid_fuel(e, goal, proto, home)
  local burner = proto.burner_prototype
  if not burner then return nil, false, {} end
  local surface = e.surface
  local fuel = goals.burner_fuel(proto, surface, e.force, home)
  if fuel then return fuel, true, {} end
  for _, f in ipairs(reach.fuels()) do
    if reach.burns(burner, f.name) and e.get_item_count(f.name) > 0 then return f.name, false, {} end
  end
  local F = goal.block.fluid
  if goal.origin ~= "PLAYER" or game.tick < (F.chest_at or 0) then return nil, false, {} end
  local chests = surface.find_entities_filtered{position = home, radius = goals.STARTER_RADIUS, type = {"container", "logistic-container"}, force = "neutral"}
  table.sort(chests, function(a, c)
    if a.position.x ~= c.position.x then return a.position.x < c.position.x end
    return a.position.y < c.position.y
  end)
  for _, f in ipairs(reach.fuels()) do
    if reach.burns(burner, f.name) then
      for _, c in ipairs(chests) do
        if c.get_item_count(f.name) > 0 then return f.name, false, chests end
      end
    end
  end
  F.chest_at = game.tick + FLUID_CHEST_CHECK
  return nil, false, {}
end

-- Take steps from `chests` for up to `want` of `item`, and how many.
local function chest_takes(chests, item, want)
  local takes, got = {}, 0
  for _, c in ipairs(chests) do
    local n = math.min(c.get_item_count(item), want - got)
    if n > 0 then
      takes[#takes + 1] = {action = "take", item = item, count = n, x = c.position.x, y = c.position.y}
      got = got + n
    end
  end
  return takes, got
end

-- A goal with a fluid line (fluid_line.lua): a pump on a shore near home piped to its one machine, an inserter
-- and chest for the output. Laid out once (kept in goal.block), built with the usual place steps, the machine
-- primed with its fuel. Fourth result: the code when it can't be laid out (NO_FLUID_SITE, NO_PIPE_ROUTE,
-- NO_POWER_LINE).
-- A fluid line's burner machine is topped up to FLUID_FUEL once its fuel slot is empty: small batches, so a farm's
-- tower burning the same fuel from the same starter chest (Obsidiax's cubes) gets its share too while there is any.
local FLUID_FUEL = 3
local function build_fluid(rec, w, goal, h)
  local s, e = h.state(rec), rec.entity
  local home = s.home or e.position
  if not goal.block then
    -- (Stepped: a share of the search a tick, one goal at a time across owners; the claims are read when it starts and
    -- again as the layout is published, and the block is kept in the same tick.)
    local b, code, why = fluid_line.step(rec, goal, home, function(near) return keep_out(rec, s, h, nil, near) end, M)
    if code then return nil, why, true, code end
    if not b then return nil, "planning the " .. goal.item .. " fluid line" end
    goal.block = b goals.touch(goal, rec.id)
    local F = b.fluid
    h.tell(rec, "Building the " .. goal.item .. " fluid line: " .. (F.pump.entity:find("^[aeiou]") and "an " or "a ") .. F.pump.entity .. " on the " .. F.fluid .. " at " ..
      serpent.line(util.pos(F.pump.position)) .. ", " .. #F.pipes .. " pipe" .. (#F.pipes == 1 and "" or "s") .. " to " .. (F.machine.entity:find("^[aeiou]") and "an " or "a ") ..
      F.machine.entity .. " making " .. goal.item .. ", its output into a chest" ..
      (b.row and #b.row > 0 and (", and " .. #b.row .. " more machine" .. (#b.row == 1 and "" or "s") .. " with their own outputs on the same header") or "") .. ".")
  end
  local b = goal.block
  local F = b.fluid
  -- The machine's fuel (a burner: Obsidiax's ice foundry burns obsidian cubes), gathered with the parts when the
  -- machine goes up now, and put in after it.
  home = F.home or home
  local proto = prototypes.entity[F.machine.entity]
  local standing = own(e, F.machine.entity, F.machine.position)
  local extra, fuel
  if proto.burner_prototype and not standing then
    local made, chests
    fuel, made, chests = fluid_fuel(e, goal, proto, home)
    if fuel and e.get_item_count(fuel) < FLUID_FUEL then
      if made then extra = {{fuel, FLUID_FUEL}}
      else
        local takes = chest_takes(chests, fuel, FLUID_FUEL - e.get_item_count(fuel))
        if #takes > 0 then
          return {kind = "steps", describe = "taking " .. fuel .. " for the " .. F.machine.entity .. " from the starter chest",
            args = {steps = takes}, info = {label = goal.item .. " fluid line"}}
        end
      end
    end
  end
  local action, waiting, steps = h.place_all(rec, w, fluid_line.places(b, e.surface, e.force, goal, rec), extra, goal.item .. " fluid line")
  if not steps then return action, waiting end
  -- (Right after the machine goes up, so a batch cut short still fuels it.)
  for i, st in ipairs(fuel and e.get_item_count(fuel) > 0 and steps or {}) do
    if st.action == "place" and st.item == F.machine.item then
      table.insert(steps, i + 1, {action = "insert", item = fuel, count = math.min(FLUID_FUEL, e.get_item_count(fuel)),
        x = F.machine.position.x, y = F.machine.position.y})
      break
    end
  end
  if #steps == 0 then
    local ok, why = fluid_line.built(rec, goal)
    -- (nil: the sweep it asks for goes on a slice a tick; the line is checked once it's done.)
    if ok == nil then return nil, "checking the " .. goal.item .. " fluid line" end
    if not ok then return nil, "the " .. goal.item .. " fluid line: " .. why end
    b.placed = true
    return nil
  end
  local partial = #steps > MAX_STEPS
  while #steps > MAX_STEPS do table.remove(steps) end
  return {kind = "steps", describe = "building the " .. goal.item .. " fluid line", args = {steps = steps},
    info = {label = goal.item .. " fluid line", partial = partial}}
end

-- Keeping a placed fluid line going, from the goal's diagnosis (goals.evaluate's `fluid_diag`, fluid_line.diagnose):
--  * a missing part (destroyed: MISSING_PART) is put back at its saved spot, never anything else or anyone else's,
--    whatever else is the matter (a full chest too); said once per break. A rebuild that failed MAX_FAILS times
--    waits 10 game minutes (`goal.fluid_retry`, set by autopilot's job handling), said once;
--  * a part the owner mined (OWNER_REMOVED) isn't put back: said once, the line is down until it's back;
--  * the machine refuelled to FLUID_FUEL once its fuel slot is empty (fluid_fuel's order); the burner inserter fed
--    from what's held; while the inserter is out, the machine's output carried into the chest by hand.
-- A full chest, a crafting machine or a starved one never starts a rebuild: only a missing part does. An action, or
-- nil and what's wrong.
-- A fluid line whose recipe takes items besides its fluid (concrete: iron ore and stone bricks): each input chest is
-- stocked from what proves its supply, an output chest of the owner's own other goals (goals.suppliers, scoped to the owner;
-- never the goal's own), else what the base supplies (get_items), when it holds under FLUID_LOW crafts' worth, up to FLUID_FILL
-- crafts' (or two stacks). What is held goes in first; what is taken never exceeds what the chest can still take (a chest full of
-- another item is INPUT_BLOCKED, said by diagnose, and left alone). The chosen suppliers are kept on the goal (`F.supply`: a
-- goal and the chests' unit numbers, found again only when one is gone or after SUPPLY_RECHECK ticks, and only when the
-- tick's budget affords the search), and every take and insert step carries the unit number it was planned for: the transfer
-- checks it again when it runs. Adds the steps to `steps`; or an action/why when the engineer has to gather first.
local FLUID_LOW, FLUID_FILL = 10, 40
local SUPPLY_RECHECK, SUPPLY_RETRY, SUPPLY_SEARCH = 3600, 600, 8
-- The supplier chests for `item` kept on the goal: {{goal, units}}, searched (goals.suppliers over the owner's goals, then
-- each chest by position on this force's side) only when none is kept or one has gone, within the tick's budget.
local function supply_for(rec, goal, item)
  -- (A row's machines share what is kept: the suppliers are the line's, one search for all of them.)
  local e, F = rec.entity, (goal.slot_of or goal).block.fluid
  F.supply = F.supply or {}
  local kept = F.supply[item]
  -- (A kept chest: by position, and only the one with the unit number it was chosen with.)
  local function resolve(ref)
    local c = e.surface.find_entities_filtered{type = "container", position = ref.pos, radius = 0.6, force = e.force}[1]
    return c and c.unit_number == ref.unit and c or nil
  end
  local function chests_of(list)
    local out, gone = {}, false
    for _, sup in ipairs(list) do
      for _, ref in ipairs(sup.refs) do
        local c = resolve(ref)
        if c then out[#out + 1] = c else gone = true end
      end
    end
    return out, gone
  end
  if kept then
    local out, gone = chests_of(kept.list)
    if not gone and (#kept.list > 0 or game.tick < kept.retry) and game.tick - kept.at < SUPPLY_RECHECK then return out end
    if #kept.list == 0 and game.tick < kept.retry then return out end
  end
  -- (A search: the owner's goals, a chest looked for each, paid from the budget; with none left, what is kept stands.)
  if not util.afford(SUPPLY_SEARCH) then return kept and (chests_of(kept.list)) or {} end
  local list = {}
  for _, sup in ipairs(goals.suppliers(e.surface.name, rec.id)[item] or {}) do
    if not (sup.goal == goal.id and sup.engineer == rec.id) then
      local refs = {}
      for _, cp in ipairs(sup.chests) do
        local c = e.surface.find_entities_filtered{type = "container", position = cp, radius = 0.6, force = e.force}[1]
        if c and c.unit_number then refs[#refs + 1] = {unit = c.unit_number, pos = {x = c.position.x, y = c.position.y}} end
      end
      if #refs > 0 then list[#list + 1] = {goal = sup.goal, refs = refs} end
    end
  end
  F.supply[item] = {at = game.tick, retry = game.tick + SUPPLY_RETRY, list = list}
  return (chests_of(list))
end

local function feed_fluid_inputs(rec, w, goal, h, steps)
  local b, e = goal.block, rec.entity
  local F = b.fluid
  if not F.inputs then return nil end
  for _, inp in ipairs(F.inputs) do
    local chest = inp.item and own(e, prototypes.item[b.kit.chest].place_result.name, inp.chest)
    if chest then
      local amount = inp.amount or 1
      local inv = chest.get_inventory(defines.inventory.chest)
      local have = chest.get_item_count(inp.item)
      -- (A chest that can't take the item at all, full of something else: not fed; diagnose says INPUT_BLOCKED.)
      local room = inv.get_insertable_count(inp.item)
      if have < amount * FLUID_LOW and room > 0 then
        local want = math.min(amount * FLUID_FILL, prototypes.item[inp.item].stack_size * 2) - have
        want = math.min(want, room)
        local held = e.get_item_count(inp.item)
        local got = 0
        if held < want then
          for _, c in ipairs(supply_for(rec, goal, inp.item)) do
            if got + held < want then
              local takes, n = chest_takes({c}, inp.item, want - held - got)
              for _, st in ipairs(takes) do st.expect_unit = c.unit_number; steps[#steps + 1] = st end
              got = got + n
            end
          end
          if got == 0 and goals.SUPPLIED[inp.item] then
            local action, waiting, busy = h.get_items(rec, w, {{inp.item, want}}, goal.item .. " fluid line")
            if busy then return action, waiting end
            held = e.get_item_count(inp.item)
          end
        end
        local put = math.min(want, held + got)
        if put > 0 then
          steps[#steps + 1] = {action = "insert", item = inp.item, count = put, x = chest.position.x, y = chest.position.y, expect_unit = chest.unit_number}
        end
      end
    end
  end
  return nil
end

local FLUID_COLLECT = 5
local function keep_fluid(rec, w, goal, h)
  local b = goal.block
  if not (b and b.placed and b.fluid) then return nil end
  local s, e = h.state(rec), rec.entity
  local F = b.fluid
  -- (Where the line was planned from: the starter chests are looked for there, wherever the engineer is.)
  local home = F.home or s.home or e.position
  local d = goal.fluid_diag or {}
  local code, text, structural = d.code, d.text, d.structural
  -- (Said once per break: the key is the code, so a count going down as parts come back isn't said again.)
  local function say(extra)
    local key = tostring(code) .. (extra and ":retry" or "")
    if F.told ~= key then
      F.told = key
      h.tell(rec, "The " .. goal.item .. " fluid line: " .. text .. (extra or (code == "MISSING_PART" and "; putting it back." or ".")))
    end
  end
  -- The upkeep of the line's machines (fuel, inserters' fuel, output carried by hand, input chests): all of them, or all but
  -- slot `skip`, whose fault is being dealt with. An action, or what it waits for; nothing when there's nothing to do.
  local function upkeep(skip)
    local steps = {}
    -- Each machine of the row in turn (a line of one: just the first): its fuel, its inserters' fuel, its output carried by hand
    -- while the inserter is out, its input chests stocked. `sg` is the goal as that slot sees it (fluid_line.slots).
    local function keep_slot(sg)
      local goal, b = sg, sg.block
      local F = b.fluid
      local first = #steps
      local m = fluid_line.machine(rec, goal)
      local fi = m and m.prototype.burner_prototype and m.get_fuel_inventory()
      if fi and fi.is_empty() then
        local fuel, made, chests = fluid_fuel(e, goal, m.prototype, home)
        if fuel then
          local held = e.get_item_count(fuel)
          if made and held == 0 then
            local action, waiting, busy = h.get_items(rec, w, {{fuel, FLUID_FUEL}}, goal.item .. " fluid line")
            if busy then return action, waiting end
          end
          local takes, got = chest_takes(chests, fuel, math.max(0, FLUID_FUEL - held))
          for _, st in ipairs(takes) do steps[#steps + 1] = st end
          if held + got > 0 then
            steps[#steps + 1] = {action = "insert", item = fuel, count = math.min(FLUID_FUEL, held + got), x = m.position.x, y = m.position.y}
          end
        end
      end
      -- A burner inserter with an empty fuel slot is given fuel: the world's first, else any fuel held that burns in it. The output
      -- inserter, and each input inserter the same way.
      local function refuel(ins)
        local ifuel = ins and ins.prototype.burner_prototype and ins.get_fuel_inventory()
        if not (ifuel and ifuel.is_empty()) then return false end
        local burner = ins.prototype.burner_prototype
        local pick
        local world = goals.fuel_item(e.surface, e.force)
        if reach.burns(burner, world) and e.get_item_count(world) > 0 then pick = world end
        for _, f in ipairs(pick and {} or reach.fuels()) do
          if not pick and reach.burns(burner, f.name) and e.get_item_count(f.name) > 0 then pick = f.name end
        end
        if pick then
          steps[#steps + 1] = {action = "insert", item = pick, count = math.min(util.PRIME_FUEL, e.get_item_count(pick)),
            x = ins.position.x, y = ins.position.y, expect_unit = ins.unit_number}
          return true
        end
        return false
      end
      local ins = own(e, prototypes.item[F.inserter.item].place_result.name, F.inserter.position)
      local ifuel = ins and ins.prototype.burner_prototype and ins.get_fuel_inventory()
      local out_of_fuel = ifuel and ifuel.is_empty() and ins.status == defines.entity_status.no_fuel
      if refuel(ins) then out_of_fuel = false end
      for _, inp in ipairs(F.inputs or {}) do
        refuel(own(e, prototypes.item[inp.inserter.item].place_result.name, inp.inserter.position))
      end
      -- (The inserter out of fuel: what the machine made goes into the chest by hand, if the chest takes it.)
      local chest = own(e, prototypes.item[b.kit.chest].place_result.name, F.chest)
      local out = m and m.get_output_inventory()
      local made_n = prototypes.item[goal.item] and out and out.get_item_count(goal.item) or 0 -- (a fluid goal's product isn't an item)
      if out_of_fuel and chest and made_n >= FLUID_COLLECT and prototypes.item[goal.item] and chest.get_inventory(defines.inventory.chest).can_insert({name = goal.item, count = made_n}) then
        steps[#steps + 1] = {action = "take", item = goal.item, count = made_n, x = m.position.x, y = m.position.y}
        steps[#steps + 1] = {action = "insert", item = goal.item, count = made_n, x = chest.position.x, y = chest.position.y}
      end
      -- The input chests of a recipe taking items besides its fluid are kept stocked (feed_fluid_inputs).
      if not out_of_fuel or #steps == first then
        local action, waiting = feed_fluid_inputs(rec, w, goal, h, steps)
        if action or waiting then return action, waiting end
      end
      return nil
    end
    for k, sg in ipairs(fluid_line.slots(goal)) do
      -- (Not the machine the fault is in: the healthy ones are kept going while it is mended.)
      if k ~= skip then
        local action, waiting = keep_slot(sg)
        if action or waiting then return action, waiting end
      end
    end
    if #steps > 0 then
      return {kind = "steps", describe = "keeping the " .. goal.item .. " fluid line going", args = {steps = steps},
        info = {label = goal.item .. " fluid line"}}
    end
    return nil
  end
  -- A fault in one machine of a row leaves the others' upkeep going (a line of one: nothing else to keep).
  local function others()
    if not ((b.row and #b.row > 0) or #fluid_line.slots(goal) > 1) then return nil end
    return upkeep(d.slot)
  end
  if code == "MISSING_PART" then
    -- (The last break, kept: the goal's status says it while it's open, this after it's mended.)
    F.last_break = {text = text, tick = game.tick}
    local retry = goal.fluid_retry
    if retry and game.tick < retry.at then
      say("; putting it back failed " .. 3 .. " times (" .. tostring(retry.why) .. "), trying again in " ..
        math.ceil((retry.at - game.tick) / 3600) .. " minutes.")
      local oa, ow = others()
      if oa or ow then return oa, ow end
      return nil, text .. "; trying again later"
    end
    goal.fluid_retry = nil
    -- (The verdict may be a stale one: a part a player removed since is OWNER_REMOVED, one put back since is nothing. The
    -- line is looked at in full now, and each missing part is checked on its own as the places are made.)
    local c2, t2, st2, pending, slot2 = fluid_line.diagnose(rec, goal, "fresh")
    if pending then
      local oa, ow = others()
      if oa or ow then return oa, ow end
      return nil, "checking the " .. goal.item .. " fluid line before putting a part back"
    end
    goal.fluid_diag = {code = c2, text = t2, structural = st2, slot = slot2, tick = game.tick}
    code, text = c2, t2
    if c2 ~= "MISSING_PART" then
      if c2 and st2 then say() elseif not c2 then F.told = nil end
      local oa, ow = others()
      if oa or ow then return oa, ow end
      return nil, c2 and t2 or nil
    end
    say()
    local action, why = build_fluid(rec, w, goal, h)
    if action then return action end
    local oa, ow = others()
    if oa or ow then return oa, ow end
    return nil, why or text
  end
  if structural then
    say()
    local oa, ow = others()
    if oa or ow then return oa, ow end
    return nil, text
  end
  F.told = nil
  local action, waiting = upkeep(nil)
  if action or waiting then return action, waiting end
  return nil, code and text or nil
end

-- A column with no place for all its machines (Obsidiax: warm ground is a strip along the lava) is built with fewer: one machine less
-- each time the search comes up empty, the one whose loss costs the least rate (the first such in task order), down to one a recipe.
-- The goal's rate is then what the machines left make, at most what was asked; goal.full keeps what was asked (rate, each task's count
-- and rate). False when there is none to drop: everything is put back as asked, and the goal blocks.
local function shrink_column(goal)
  local full = goal.full
  if not full then
    full = {rate = goal.rate, tasks = {}}
    for i, t in ipairs(goal.tasks) do full.tasks[i] = {count = t.count, rate = t.rate} end
  end
  -- What `count` machines of task i give, as a share of the rate the plan asks of it.
  local function share(i, count)
    local t, asked = goal.tasks[i], full.tasks[i].rate
    local r, proto = prototypes.recipe[t.target], prototypes.entity[t.machine]
    if not (r and proto and asked and asked > 0) then return 1 end
    return count * plan.crafting_speed(proto) * 60 / r.energy * plan.makes(r, t.item) / asked
  end
  local drop, best
  for i, t in ipairs(goal.tasks) do
    if t.kind == "BUILD" and (t.count or 1) > 1 then
      local left = share(i, t.count - 1)
      if not best or left > best + 1e-9 then drop, best = i, left end
    end
  end
  if not drop then
    goal.rate, goal.full, goal.capped = full.rate, nil, nil
    for i, t in ipairs(goal.tasks) do t.count, t.rate = full.tasks[i].count, full.tasks[i].rate end
    return false
  end
  goal.full = full
  goal.tasks[drop].count = goal.tasks[drop].count - 1
  local factor = 1
  for i, t in ipairs(goal.tasks) do
    if t.kind == "BUILD" then factor = math.min(factor, share(i, t.count or 1)) end
  end
  goal.rate = full.rate * factor
  for i, t in ipairs(goal.tasks) do
    if full.tasks[i].rate then t.rate = math.floor(full.tasks[i].rate * factor * 10 + 0.5) / 10 end
  end
  return true
end

-- What a column built with fewer machines than asked says (goal status, rate_capped).
local function capped_note(goal, c, surface)
  local built, asked = 0, 0
  for i, t in ipairs(goal.tasks) do
    if t.kind == "BUILD" then built, asked = built + (t.count or 1), asked + (goal.full.tasks[i].count or 1) end
  end
  local lava
  for _, name in ipairs(c.machines) do
    if site.needs_heat(surface, prototypes.entity[name]) then lava = true end
  end
  local at = "(" .. math.floor(c.o.x) .. ", " .. math.floor(c.o.y) .. ")"
  return "RATE_LIMIT: only " .. built .. " of " .. asked .. " machines fit " .. (lava and "where it stays warm, at " or "in a clear area, at ") .. at ..
    "; running at " .. util.rate_text(goal.rate) .. " of the asked " .. util.rate_text(goal.full.rate)
end

local function build(rec, w, goal, h)
  if goal.line then return build_line(rec, w, goal, h) end
  if goal.fluid then return build_fluid(rec, w, goal, h) end
  local s, e = h.state(rec), rec.entity
  local list = cell_tasks(goal)
  if not goal.block then
    local recipes, machines = {}, {}
    for i, t in ipairs(list) do recipes[i], machines[i] = t.target, t.machine end
    -- Cells in the order that passes the most between them by inserter.
    -- (A parts belt counts with or without long inserters: off the bus, outputs go out on the west side without them, see settle.)
    local product = goal.recipe
    if goal.products then
      product = {}
      for _, r in ipairs(goal.products) do product[r] = true end
    end
    local burner_kit = goal.kit ~= nil and not goal.kit.pole
    local order = arrange(recipes, machines, can_long_kit(e.force, goal.kit), not bus.geometry(s.ore_plan) and belt_makeable(e.force, e.surface, s.home or e.position, burner_kit), product,
      belt_makeable(e.force, e.surface, s.home or e.position, burner_kit))
    local rs, ms = {}, {}
    for k, i in ipairs(order) do rs[k], ms[k] = recipes[i], machines[i] end
    local c, why, searching = find_column(rec, s, rs, product, ms, h, goal.kit, goal)
    if not c then
      if not searching and why:find("there's no clear", 1, true) and shrink_column(goal) then
        goals.touch(goal, rec.id)
        return nil, "no room for all the " .. goal.item .. " machines; looking for room for fewer"
      end
      return nil, why, not searching
    end
    if goal.full then
      goal.capped = capped_note(goal, c, e.surface)
      goal.asked_per_second = nil
      goal.trace[#goal.trace + 1] = goal.capped
      h.tell(rec, "The " .. goal.item .. " goal: " .. goal.capped .. ".")
    end
    c.kit = goal.kit
    goal.block = c goals.touch(goal, rec.id)
    if c.science then
      s.science_lanes = s.science_lanes or {}
      s.science_lanes[c.science.pack] = c.science.lane
      s.science_head = c.science.head
    end
    if c.bus then
      -- The slot stays taken (its splitters stay in the bus), and the taps are where plates are collected.
      s.bus_slots[tostring(c.bus.slot)] = goal.id
      local _, _, taps = bus.base(bus.geometry(s.ore_plan))
      for _, t in ipairs(taps) do s.ore_plan.parts[key(t)] = CHEST end
      h.tell(rec, "Building the " .. goal.item .. " machines beside the main bus: plates come to them by belt.")
    end
  end
  local b = goal.block
  local surface = e.surface
  -- (Columns planned before plan.machine_for passed over furnaces that need furnaces' products to build: a
  -- steel furnace not built yet becomes the furnace that can be, once.)
  if not b.furnaces_checked then
    b.furnaces_checked = true
    local best = plan.machine_for(plan.context(e.force, surface), "smelting")
    for i, name in ipairs(b.machines or {}) do
      local proto = prototypes.entity[name]
      if best and proto and proto.type == "furnace" and name ~= best.proto.name
          and not surface.find_entities_filtered{name = name, position = goals.machine_pos(b, i), radius = 0.6}[1] then
        b.machines[i] = best.proto.name
      end
    end
  end
  local action, waiting, steps = h.place_all(rec, w, block_places(b, list), nil, "machines for " .. goal.item)
  if b.bus then
    -- The inserter and chest where the plate belts used to end come out (the chest emptied first), but
    -- only once everything is gathered: until the bus's taps are there, they're where plates come from.
    local g = bus.geometry(s.ore_plan)
    local _, old = bus.base(g)
    local room, back, need = {}, {}, {}
    for _, o in ipairs(old) do
      local inserter, chest = present(surface, INSERTER, o.inserter), present(surface, CHEST, o.chest)
      if inserter then room[#room + 1] = {action = "pick_up", x = o.inserter.x, y = o.inserter.y} end
      if chest then
        if not chest.get_inventory(defines.inventory.chest).is_empty() then room[#room + 1] = {action = "take", x = o.chest.x, y = o.chest.y} end
        room[#room + 1] = {action = "pick_up", x = o.chest.x, y = o.chest.y}
      end
      -- (Taken away too early, and the bus's belt not there yet: put back, or no plates come out at all.
      -- The chest first: an inserter with nothing to drop into drops onto the ground.)
      if not steps and not present(surface, "transport-belt", o.inserter) then
        if not chest then
          back[#back + 1] = {action = "place", item = CHEST, x = o.chest.x, y = o.chest.y, exact = true}
          need[CHEST] = (need[CHEST] or 0) + 1
        end
        if not inserter then
          back[#back + 1] = {action = "place", item = INSERTER, x = o.inserter.x, y = o.inserter.y, direction = bus.toward(g, 1, 0)}
          need[INSERTER] = (need[INSERTER] or 0) + 1
        end
      end
    end
    if #back > 0 then
      local list = {}
      for _, item in ipairs({CHEST, INSERTER}) do if need[item] then list[#list + 1] = {item, need[item]} end end
      local get, get_why, busy = h.get_items(rec, w, list, "plate chests")
      if busy then return get, get_why end
      return {kind = "steps", describe = "putting the plate chests back at the smelting area's end until the bus is built",
        args = {steps = back}, info = {label = "main bus for " .. goal.item, partial = true}}
    end
    if steps and #room > 0 then
      return {kind = "steps", describe = "making room for the main bus at the smelting area's end", args = {steps = room},
        info = {label = "main bus for " .. goal.item}}
    end
  end
  if not steps then
    -- Waiting for plates to build with: the other goals' machines aren't fed plates meanwhile, or they'd
    -- take them as fast as they're smelted and this would never be built.
    if not action and waiting and waiting:find("to smelt", 1, true) then s.saving_plates = {goal = goal.id, till = game.tick + 1200} end
    return action, waiting
  end
  if s.saving_plates and s.saving_plates.goal == goal.id then s.saving_plates = nil end
  if #steps == 0 then
    -- All placed: an electric cell without power means the column isn't on the network.
    for i in ipairs(b.cells) do
      local m = e.surface.find_entities_filtered{type = {"assembling-machine", "furnace"}, position = goals.machine_pos(b, i), radius = 0.6}[1]
      if m and not goals.hooked_up(m) then return nil, "the machines for " .. goal.item .. " have no power", true end
    end
    b.placed = true
    -- The mall keeps only a couple of stacks of each thing: its machines stop there instead of using up plates.
    for _, out in ipairs(goal.products and b.outputs or {}) do
      local chest = out.chest and present(e.surface, kit(b).chest, out.chest)
      if chest then chest.get_inventory(defines.inventory.chest).set_bar(MALL_STACKS + 1) end
    end
    return nil
  end
  local partial = #steps > MAX_STEPS
  while #steps > MAX_STEPS do table.remove(steps) end
  return {kind = "steps", describe = "building machines for " .. goal.item, args = {steps = steps},
    info = {label = "machines for " .. goal.item, partial = partial}}
end

local function input_inventory(m)
  return m.get_inventory(defines.inventory.crafter_input)
end

local function input_count(m, item)
  local inv = input_inventory(m)
  return inv and inv.get_item_count(item) or 0
end

local function output_count(m, item)
  local inv = m.get_output_inventory()
  return inv and inv.get_item_count(item) or 0
end

-- Keeps the goal's cells fed: what one cell makes is taken from it and put into the next, and plates,
-- coal, stone and wood come from the base (gathered like everything else keep-busy needs). Burner
-- furnaces are fueled by maintenance, like the base's.
local function feed(rec, w, goal, h)
  local e = rec.entity
  local b = goal.block
  -- A line's drills feed its furnaces (by belt too), a fluid line's pump its machine: nothing to carry.
  if not b or b.direct or b.fluid or b.belt then return nil end
  local machines, makes = {}, {}
  -- (Whether the goal's own product has come out of any of its machines yet: goal.item, or one of the
  -- mall's product recipes.)
  local made_any, finals = false, {}
  for _, r in ipairs(goal.products or {}) do finals[r] = true end
  for i in ipairs(b.cells) do
    local m = e.surface.find_entities_filtered{type = {"assembling-machine", "furnace"}, position = goals.machine_pos(b, i),
      radius = 0.6, force = e.force}[1]
    local r = m and (m.type == "furnace" and prototypes.recipe[b.recipes[i]] or (m.get_recipe() and m.get_recipe().prototype))
    if r then
      machines[#machines + 1] = {entity = m, recipe = r, cell = i}
      local product = r.main_product
      if product then makes[product.name] = makes[product.name] or {}; table.insert(makes[product.name], m) end
      if m.products_finished > 0 and not made_any then
        made_any = finals[r.name] or false
        for _, p in ipairs(r.products) do
          if p.name == goal.item then made_any = true end
        end
      end
    end
  end
  -- What each machine is short of. An input slot holds one stack (10 coal a grenade is 5 crafts a stack),
  -- so a machine is filled to that at most, and topped up once it's half empty.
  local short, order, need, first = {}, {}, {}, {}
  -- (Items some machine needs that aren't only parts belt starters: those may be gathered.)
  local gatherable = {}
  -- What comes by inserter from the cell next to it: not carried by hand while that inserter is there.
  local linked, belted = {}, {}
  for _, link in ipairs(links(b)) do
    if present(e.surface, kit(b).inserter, link.position) then linked[link.to .. ":" .. link.item] = true end
  end
  -- (And what comes down the parts belt, once the inserter off it is there.)
  for _, j in ipairs(b.parts and b.span and b.parts.consumers or {}) do
    local c = b.cells[j]
    if present(e.surface, kit(b).inserter, off(b, c, 2, -1)) then
      linked[j .. ":" .. b.parts.item] = true
      belted[j .. ":" .. b.parts.item] = true
    end
  end
  -- (No plates while another goal saves them up to build with: see build.)
  local saving = h.state(rec).saving_plates
  saving = saving and saving.goal ~= goal.id and game.tick < saving.till
  -- Since when each machine has stood short of an ingredient without finishing a craft (math.huge while it
  -- isn't): {tick, finished}, kept only for the machines seen now (a busy one caught between crafts has
  -- finished more since).
  local was, starved = goal.starved or {}, {}
  local function starved_since(m)
    if m.status ~= defines.entity_status.item_ingredient_shortage or m.is_crafting() then return math.huge end
    local s = was[m.unit_number]
    if type(s) ~= "table" or s.finished ~= m.products_finished then s = {tick = game.tick, finished = m.products_finished} end
    starved[m.unit_number] = s
    return s.tick
  end
  -- (Machines given an input from stock, and their other hand-fed inputs to top up on the same trip.)
  local stocked, topup = {}, {}
  -- What the goal's cells use of `item` for FEED_CRAFTS crafts each, and whether the engineer carries that much already: then a cell making it
  -- (a brick furnace) isn't refilled with its raw input (stone is not mined for bricks held), and the cells using it are given it by hand.
  local ample_cache = {}
  local function ample(item)
    if ample_cache[item] == nil then
      local need_here = 0
      for _, c2 in ipairs(machines) do
        for _, i in ipairs(c2.recipe.ingredients) do
          if i.name == item then need_here = need_here + i.amount * FEED_CRAFTS end
        end
      end
      ample_cache[item] = need_here > 0 and e.get_item_count(item) >= need_here
    end
    return ample_cache[item]
  end
  for _, c in ipairs(machines) do
    local m = c.entity
    local st, since = m.status, starved_since(m)
    local product = c.recipe.products and c.recipe.products[1] and c.recipe.products[1].name
    local stocked_up = product and m.type == "furnace" and ample(product)
    for _, i in ipairs(c.recipe.ingredients) do
      -- On the bus, plates come to assemblers by belt.
      local by_belt = (b.bus and m.type == "assembling-machine" and bus.PLATES[i.name]) or linked[c.cell .. ":" .. i.name]
        or (saving and bus.PLATES[i.name])
      local have = input_count(m, i.name)
      local full = math.min(i.amount * FEED_CRAFTS,
        prototypes.item[i.name].stack_size * (m.type == "furnace" and #input_inventory(m) or 1))
      -- (Not topped up while it can't use it: its output full, or stopped for something else with this
      -- input still enough for two crafts.)
      local idle = st == defines.entity_status.full_output or (have >= i.amount * 2 and st ~= defines.entity_status.working
        and st ~= defines.entity_status.low_power) or stocked_up
      if not idle and not by_belt and have < full then
        topup[#topup + 1] = {machine = m, item = i.name, want = full - have}
      end
      if idle then
        -- (nothing to bring)
      elseif not by_belt and have < math.min(i.amount * LOW_CRAFTS, full / 2) then
        local want = full - have
        if want > 0 then
          short[#short + 1] = {machine = m, item = i.name, want = want}
          if not need[i.name] then need[i.name] = 0; order[#order + 1] = i.name end
          need[i.name] = need[i.name] + want
          first[i.name] = (first[i.name] or 0) + math.min(want, i.amount * FIRST_CRAFTS)
          gatherable[i.name] = true
        end
      elseif linked[c.cell .. ":" .. i.name] and not m.is_crafting() and have < i.amount
        and (belted[c.cell .. ":" .. i.name] and m.products_finished == 0 or since <= game.tick - STARVED or ample(i.name)) then
        -- A machine fed by inserter from other cells that hasn't made anything yet (off the parts belt: the
        -- parts can all be taken upstream), or has waited a while for this input: one craft's worth from
        -- what the engineer has, this goal's machines made or a chest holds (not an owner's goal's output),
        -- never gathered; then the inserter's.
        local want = i.amount - have
        short[#short + 1] = {machine = m, item = i.name, want = want}
        if not need[i.name] then need[i.name] = 0; order[#order + 1] = i.name end
        need[i.name] = need[i.name] + want
        stocked[m.unit_number] = true
      end
    end
  end
  goal.starved = starved
  if #short == 0 then return nil end
  -- The output chests of the owner's other goals (not the mall's): never emptied for an input from stock.
  local owners
  local function owners_output(chest)
    if not owners then
      owners = {}
      for _, g in ipairs(goals.list(rec.id)) do
        local gb = g.block
        if g ~= goal and g.origin == "PLAYER" and g.item ~= "mall" and gb and gb.kit then
          local spots = {gb.fluid and gb.fluid.chest}
          for _, u in ipairs(gb.direct and gb.direct.units or {}) do spots[#spots + 1] = u.chest end
          for _, o in ipairs(gb.outputs or {}) do if o.chest then spots[#spots + 1] = o.chest end end
          for _, p in pairs(spots) do
            local found = present(e.surface, kit(gb).chest, p)
            if found and found.unit_number then owners[found.unit_number] = true end
          end
        end
      end
    end
    -- (A belt line's fuel chest, whatever goal it's for: the line's only.)
    return owners[chest.unit_number] or goals.fuel_chest(chest)
  end
  -- Take what other cells made first.
  local takes, available, gather, stopped = {}, {}, {}, {}
  for _, item in ipairs(order) do
    available[item] = e.get_item_count(item)
    -- (Only for one craft from stock: no owner's goal's output, and no more of a machine's than that.)
    local from_stock = not gatherable[item]
    if makes[item] then
      for _, m in ipairs(makes[item]) do
        local n = output_count(m, item)
        -- (A machine with its output full makes no more until it's taken: whatever is there is worth taking.)
        if n > 0 and m.status == defines.entity_status.full_output then stopped[item] = true end
        if n > 0 and available[item] < need[item] then
          if from_stock then
            n = math.min(n, need[item] - available[item])
            takes[#takes + 1] = h.take(m, item, n)
          else
            takes[#takes + 1] = h.take(m, nil, nil)
          end
          available[item] = available[item] + n
        end
      end
      -- Its maker here may pass all it makes on by inserter: then another goal's chest of it (the circuits
      -- goal's, for the mall's inserters).
      for _, chest in ipairs(available[item] < need[item] and M.holding(rec, item) or {}) do
        if available[item] < need[item] and not (from_stock and owners_output(chest)) then
          local n = math.min(chest.get_item_count(item), need[item] - available[item])
          takes[#takes + 1] = h.take(chest, item, n)
          available[item] = available[item] + n
        end
      end
    elseif available[item] < need[item] and gatherable[item] then
      gather[#gather + 1] = {item, need[item]}
    end
  end
  local inserts, brought, short_of = {}, {}, {}
  for _, sh in ipairs(short) do
    short_of[sh.machine.unit_number .. ":" .. sh.item] = true
    local n = math.min(sh.want, available[sh.item])
    -- Worth a trip: a fair share of what it wants, or all that's left.
    if n > 0 and (n >= math.min(sh.want, 5) or not makes[sh.item] or stopped[sh.item]) then
      inserts[#inserts + 1] = h.insert(sh.machine, sh.item, n)
      available[sh.item] = available[sh.item] - n
      if stocked[sh.machine.unit_number] then brought[sh.machine.unit_number] = true end
    end
  end
  -- (A machine given an input from stock gets its other hand-fed inputs topped up on the same trip, from
  -- what the engineer has left.)
  for _, t in ipairs(topup) do
    if brought[t.machine.unit_number] and not short_of[t.machine.unit_number .. ":" .. t.item] then
      available[t.item] = available[t.item] or e.get_item_count(t.item)
      local k = math.min(t.want, available[t.item])
      if k > 0 then
        inserts[#inserts + 1] = h.insert(t.machine, t.item, k)
        available[t.item] = available[t.item] - k
      end
    end
  end
  if #inserts == 0 then
    -- (Only inputs from stock, and none to hand: the inserters bring them.)
    if next(gatherable) == nil then
      return nil, "waiting for " .. table.concat(order, ", ") .. " for the " .. goal.item .. " machines"
    end
    -- Nothing on hand to bring: gather the base's materials, or wait for the cells upstream.
    if #gather > 0 then
      -- A trip's worth at a time: gathering waits until all of it is ready in the furnaces. Before the
      -- goal's machines have made anything, only a few crafts' worth, so the first output comes early.
      for _, x in ipairs(gather) do x[2] = math.min(x[2], made_any and 50 or first[x[1]] or 50) end
      local action, waiting, busy = h.get_items(rec, w, gather, goal.item .. " machines")
      if busy then return action, waiting end
    end
    return nil, "waiting for " .. table.concat(order, ", ") .. " for the " .. goal.item .. " machines"
  end
  local job = h.route(rec, takes, "feeding the " .. goal.item .. " machines")
  local rest = h.route(rec, inserts, "")
  for _, step in ipairs(rest.args.steps) do
    if #job.args.steps < MAX_STEPS then job.args.steps[#job.args.steps + 1] = step end
  end
  return job
end

-- The engineer's chests holding `item` (science packs collect in goals' chests).
function M.holding(rec, item)
  local out = {}
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and entity.type == "container" and entity.surface == rec.entity.surface and entity.get_item_count(item) > 0 then out[#out + 1] = entity end
  end
  return out
end

-- The goal's next research: the first unresearched technology on its list whose prerequisites are done (and not in `skip`).
local function next_research(goal, force, skip)
  for _, t in ipairs(goal.tasks) do
    if t.kind == "RESEARCH" and t.status ~= "COMPLETE" then
      local tech = force.technologies[t.target]
      if tech and not tech.researched and not (skip and skip[tech.name]) then
        local ready = true
        for _, pre in pairs(tech.prerequisites) do if not pre.researched then ready = false end end
        if ready then return tech end
      end
    end
  end
end

-- Whether lab prototype `proto` takes every pack technology `tech` needs.
local lab_takes = util.lab_takes

-- A lab of the engineer's that takes `tech`'s packs (any, without `tech`): a powered one first, then a
-- burner one (Lignumis's wood lab).
local function lab_for(w, tech)
  for _, list in ipairs({w.labs, w.burner_labs or {}}) do
    for _, lab in ipairs(list) do
      if lab_takes(lab.prototype, tech) then return lab end
    end
  end
end

-- A lab to build for `tech`: the vanilla lab on steam power when its recipe is enabled and it takes the
-- packs (as before), else the first burner lab by name that does, whose recipe is enabled, that works here
-- and that something obtainable fuels (near home, no poles). Nil, why and true when there's none.
local function new_lab(rec, w, tech, h, at, pole)
  local e = rec.entity
  local force, surface = e.force, e.surface
  local function enabled(proto)
    local item = proto.items_to_place_this and proto.items_to_place_this[1]
    local r = item and force.recipes[item.name]
    return r ~= nil and r.enabled
  end
  local vanilla = prototypes.entity["lab"]
  if vanilla and lab_takes(vanilla, tech) and enabled(vanilla) then
    -- (`at`: the spot a chain asks for, one gap from its last lab, with the pole that powers the link between them.)
    if at then h.state(rec).lab_spot = {poles = pole and {pole} or {}, lab = at} end
    return h.powered_lab(rec, w)
  end
  local names, why = {}, {}
  for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do
    local proto = prototypes.entity[name]
    if lab_takes(proto, tech) then
      if not enabled(proto) then why[#why + 1] = name .. "'s recipe is locked"
      elseif not reach.surface_ok(proto, surface) then why[#why + 1] = name .. " doesn't work here"
      elseif not reach.burner(proto) then
        if name ~= "lab" then why[#why + 1] = name .. " needs power (only the lab gets poles)" end
      -- (Around the same center M.burner_lab asks about, so what's chosen here gets built there.)
      elseif not reach.fuel_for(proto, surface, force, h.search_center(rec)) then why[#why + 1] = name .. " has no fuel here"
      else
        if at then h.state(rec).burner_lab = {x = at.x, y = at.y, name = name} end
        return h.burner_lab(rec, w, name)
      end
    end
  end
  local packs = {}
  for _, i in ipairs(tech.research_unit_ingredients) do packs[#packs + 1] = i.name end
  return nil, "no lab the engineer can build takes " .. table.concat(packs, ", ") ..
    (#why > 0 and (" (" .. table.concat(why, "; ") .. ")") or ""), true
end

-- The lab the engineer fills by hand, and the packs that come to it by belt: the bus's first lab once it's
-- up with a science belt, else the first lab that takes `tech`'s packs (red science comes to it from the
-- build order's assembler).
local function hand_lab(rec, w, h, tech)
  local s = h.state(rec)
  local g = bus.geometry(s.ore_plan)
  if g and s.science_lanes then
    local lab = rec.entity.surface.find_entities_filtered{name = "lab", position = bus.lab_positions(g)[1], radius = 0.6}[1]
    if lab and lab.is_connected_to_electric_network() and lab_takes(lab.prototype, tech) then return lab, s.science_lanes end
  end
  return lab_for(w, tech), nil
end

-- Whether a pack reaches the lab hand_lab chose without the engineer.
local function by_itself(w, belted, pack)
  if belted then return belted[pack] ~= nil end
  return pack == "automation-science-pack" and w.count.science ~= nil
end

local function research(rec, w, goal, h)
  local e = rec.entity
  local force = e.force
  local tech = next_research(goal, force)
  if not tech then return nil end
  -- Research by doing (mine, craft, build): the executor keep-busy uses too (unlock.lua).
  local skip, first_why, first_code = {}, nil, nil
  while tech and tech.prototype.research_trigger do
    local action, why, code = unlock.advance(rec, w, tech, h)
    if not code then return action, why end
    -- (It can't be done now: another that's ready may be what gives its recipe, Obsidiax's welcome after
    -- electronics. With none left the goal is blocked with the first one's code: UNSUPPORTED, NOT_FOUND,
    -- NO_RECIPE, NO_INGREDIENT, NO_SITE.)
    first_why, first_code, skip[tech.name] = first_why or why, first_code or code, true
    tech = next_research(goal, force, skip)
  end
  if not tech then
    goals.block(rec, goal, first_code, first_why)
    return nil, first_why
  end
  local action, why, stuck = M.in_lab(rec, w, tech, h, "for " .. goal.item)
  if stuck then goals.block(rec, goal, why:find("^no lab") and "NO_LAB" or "NO_PLACEMENT", why) end
  return action, why
end

-- The labs of the engineer's that take `tech`'s packs (powered ones, then burner ones).
function M.lab_group(w, tech)
  local out = {}
  for _, list in ipairs({w.labs or {}, w.burner_labs or {}}) do
    for _, lab in ipairs(list) do
      if lab.valid and lab_takes(lab.prototype, tech) then out[#out + 1] = lab end
    end
  end
  return out
end

-- A lab prototype's research speed (a method in 2.x).
function M.proto_speed(proto)
  if not proto then return nil end
  local ok, v = pcall(function() return proto.get_researching_speed() end)
  return ok and v or nil
end

-- Research speed of the lab that would do `tech` here: the engineer's own, else the vanilla lab or the first
-- lab prototype (by name) that takes it, else 1; times the force's lab speed bonus.
function M.lab_speed(rec, w, tech)
  local proto = (M.lab_group(w, tech)[1] or {}).prototype
  if not proto then
    local vanilla = prototypes.entity["lab"]
    if vanilla and lab_takes(vanilla, tech) then proto = vanilla
    else
      local names = {}
      for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do names[#names + 1] = name end
      table.sort(names)
      for _, name in ipairs(names) do
        if lab_takes(prototypes.entity[name], tech) then proto = prototypes.entity[name]; break end
      end
    end
  end
  return (M.proto_speed(proto) or 1)
    * (1 + (rec.entity.force.laboratory_speed_modifier or 0))
end

-- The summed research speed of the labs at work on `tech` (each lab's own speed, with the force's bonus): one hypothetical lab's when none stands yet.
function M.group_speed(rec, w, tech)
  local labs = M.lab_group(w, tech)
  if #labs == 0 then return M.lab_speed(rec, w, tech) end
  local bonus, speed = 1 + (rec.entity.force.laboratory_speed_modifier or 0), 0
  for _, lab in ipairs(labs) do speed = speed + (M.proto_speed(lab.prototype) or 1) * bonus end
  return speed
end

-- The packs per minute of `pack` the labs use researching `tech`: their summed speed over the unit time, times the pack's amount per unit.
-- At least 1. This sizes keep-busy's own science goals (an owner's goal keeps its own rate).
function M.science_rate(rec, w, tech, pack)
  local unit = (tech.research_unit_energy or 0) / 60
  local amount
  for _, i in ipairs(tech.research_unit_ingredients or {}) do
    if i.name == pack then amount = i.amount end
  end
  if not amount or unit <= 0 then return nil end
  return math.max(1, math.ceil(60 * M.group_speed(rec, w, tech) / unit * amount - 1e-9))
end

-- Labs one gap (one tile) apart in a row or a column pass packs on by an inserter in the gap (inserters take packs out of a lab into the
-- next). Neighbours in a fixed order: east, south, west, north, 4 tiles from a lab's center.
local NEIGHBOURS = {{1, 0}, {0, 1}, {-1, 0}, {0, -1}}

-- The labs of the group as chains from `head` (breadth first): `order` (head first) and each `edge` {from, to, mid, v, perp, inserter, blocked}:
-- the inserter in the gap when there is one (`blocked`: something else stands there), and `tails`: the labs an inserter from another lab of the
-- chain feeds (they get their packs by it). The labs are indexed by tile once, so finding a neighbour is four lookups, not a pass over the labs.
function M.lab_chain(w, tech, head)
  -- (One entry per force, replaced whenever it is made again, kept a second: decisions come every few ticks and the chain only changes when
  -- something is built or destroyed. A hit costs no scan of the group.)
  storage.lab_chains = storage.lab_chains or {}
  local cached = storage.lab_chains[head.force.index]
  if cached and cached.head == head.unit_number and cached.tech == tech.name and game.tick - cached.tick < 60 then
    -- (Only while every lab of it still stands: a destroyed one rebuilds the chain.)
    local fresh = head.valid
    for _, lab in ipairs(cached.chain.order) do if not lab.valid then fresh = false; break end end
    for _, edge in ipairs(fresh and cached.chain.edges or {}) do
      if edge.inserter and not edge.inserter.valid then fresh = false; break end
    end
    if fresh then return cached.chain end
  end
  local group = M.lab_group(w, tech)
  local by_tile = {}
  for _, lab in ipairs(group) do
    if lab.surface == head.surface then by_tile[math.floor(lab.position.x * 2 + 0.5) .. "," .. math.floor(lab.position.y * 2 + 0.5)] = lab end
  end
  local order, seen, edges, tails = {head}, {[head.unit_number] = true}, {}, {}
  local i = 1
  while order[i] and #order < 16 do
    local from = order[i]
    for _, v in ipairs(NEIGHBOURS) do
      local x, y = from.position.x + 4 * v[1], from.position.y + 4 * v[2]
      local to = by_tile[math.floor(x * 2 + 0.5) .. "," .. math.floor(y * 2 + 0.5)]
      if to and not seen[to.unit_number] then
        seen[to.unit_number] = true
        order[#order + 1] = to
        local mid = {x = (from.position.x + to.position.x) / 2, y = (from.position.y + to.position.y) / 2}
        local ins, blocked
        for _, found in ipairs(from.surface.find_entities_filtered{position = mid, radius = 0.45}) do
          if found.type == "inserter" then ins = found
          elseif found.type ~= "electric-pole" and found.type ~= "character" and not PASSABLE[found.type] then blocked = true end
        end
        edges[#edges + 1] = {from = from, to = to, mid = mid, v = v, perp = {v[2] ~= 0 and 1 or 0, v[1] ~= 0 and 1 or 0}, inserter = ins, blocked = blocked}
        if ins and ins.pickup_target == from and ins.drop_target == to then tails[to.unit_number] = true end
      end
    end
    i = i + 1
  end
  local chain = {order = order, edges = edges, tails = tails}
  storage.lab_chains[head.force.index] = {tick = game.tick, head = head.unit_number, tech = tech.name, chain = chain}
  return chain
end

-- The missing inserter between two labs that stand one gap apart (head to tail, so packs go on from the head the packs are put into), a pole
-- beside it on a powered lab's side when no pole reaches it, a burner inserter primed with fuel: a steps job. Nil when every link that can be
-- built is up. A link that can't be built (the gap is blocked, the inserter or its pole can't be placed, no inserter is makeable) is left out:
-- its tail lab is not a tail, so it is filled by hand like any lab without a link.
function M.link_labs(rec, w, tech, h, head, chain)
  chain = chain or M.lab_chain(w, tech, head)
  local e = rec.entity
  for _, edge in ipairs(chain.edges) do
    if not edge.inserter and not edge.blocked then
      local powered = edge.from.is_connected_to_electric_network() and edge.to.is_connected_to_electric_network()
      local K = goals.cell_kit(e.force, powered)
      local mid = edge.mid
      local dir = inserter_toward(edge.v[1], edge.v[2])
      local pole_at
      if powered and K and K.pole then
        local near = e.surface.find_entities_filtered{type = "electric-pole", area = {{mid.x - 2.5, mid.y - 2.5}, {mid.x + 2.5, mid.y + 2.5}}}
        if #near == 0 then pole_at = {x = mid.x + edge.perp[1], y = mid.y + edge.perp[2]} end
      end
      if K and K.inserter and util.can_build(e.surface, e.force, K.inserter, mid, dir)
          and (not pole_at or util.can_build(e.surface, e.force, K.pole, pole_at, defines.direction.north)) then
        local places = {{K.inserter, {position = mid, direction = dir}}}
        if pole_at then table.insert(places, 1, {K.pole, {position = pole_at}}) end
        local fuel = not powered and goals.fuel_item(e.surface, e.force) or nil
        local action, waiting, steps = h.place_all(rec, w, places, fuel and {{fuel, util.PRIME_FUEL}} or nil, "lab link")
        if not steps then return action, waiting end
        if #steps > 0 then
          if fuel then steps[#steps + 1] = {action = "insert", item = fuel, count = util.PRIME_FUEL, x = mid.x, y = mid.y} end
          return {kind = "steps", describe = "linking two labs with an inserter, head to tail", args = {steps = steps}}
        end
      else
        edge.blocked = true
      end
    end
  end
end

-- Where one more lab continues the chain: one gap past its last lab (a free spot in the direction the chain runs, else any side), and the
-- pole beside the link between them for powered labs. Nil when no side is free. A spot is taken only when the lab fits there and the link's
-- gap is clear for its inserter (and pole).
function M.chain_spot(rec, w, tech, head)
  local chain = M.lab_chain(w, tech, head)
  local tail = chain.order[#chain.order]
  local last = chain.edges[#chain.edges]
  local dirs = {}
  if last then dirs[1] = last.v end
  for _, v in ipairs(NEIGHBOURS) do dirs[#dirs + 1] = v end
  local surface, force = tail.surface, tail.force
  local powered = tail.is_connected_to_electric_network()
  for _, v in ipairs(dirs) do
    local at = {x = tail.position.x + 4 * v[1], y = tail.position.y + 4 * v[2]}
    local mid = {x = tail.position.x + 2 * v[1], y = tail.position.y + 2 * v[2]}
    local perp = {v[2] ~= 0 and 1 or 0, v[1] ~= 0 and 1 or 0}
    local K = goals.cell_kit(force, powered)
    local pole_at = powered and K and K.pole and {x = mid.x + perp[1], y = mid.y + perp[2]} or nil
    if K and K.inserter and util.can_build(surface, force, tail.name, at, defines.direction.north)
        and util.can_build(surface, force, K.inserter, mid, inserter_toward(v[1], v[2]))
        and (not pole_at or util.can_build(surface, force, K.pole, pole_at, defines.direction.north)) then
      return at, pole_at
    end
  end
end

-- The labs of the engineer's that take `tech`'s packs and stand (powered or not, fueled or not): what the cap on a group counts, apart from the
-- ones that work (M.lab_group).
function M.placed_labs(rec, tech)
  local n = 0
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and entity.type == "lab" and entity.surface == rec.entity.surface and lab_takes(entity.prototype, tech) then n = n + 1 end
  end
  return n
end

local LAB_MAX, GROW_STOCK, GROW_WAIT = 4, 20, 3600
-- One more lab (keep-busy's research): when the packs pile up in the chests (the goal makes more than the labs take, 20 of each per
-- lab there is), the group has fewer than four labs and the last one is not newer than a minute. The next lab's spot is chosen anew.
function M.grow_lab(rec, w, tech, h)
  local n = #M.lab_group(w, tech)
  local s = h.state(rec)
  -- (The cap counts every lab placed that takes the packs, working or not: a lab still waiting for power or fuel is not room for another.)
  if n == 0 or M.placed_labs(rec, tech) >= LAB_MAX or game.tick - (s.lab_grown or -GROW_WAIT) < GROW_WAIT then return nil end
  for _, i in ipairs(tech.research_unit_ingredients) do
    local stock = rec.entity.get_item_count(i.name)
    for _, chest in ipairs(M.holding(rec, i.name)) do stock = stock + chest.get_item_count(i.name) end
    if stock < GROW_STOCK * n then return nil end
  end
  -- (Labs standing one gap apart without an inserter are linked before another lab is built.)
  local head = hand_lab(rec, w, h, tech)
  local linked = head and M.link_labs(rec, w, tech, h, head)
  if linked then return linked end
  local at, pole
  if head then at, pole = M.chain_spot(rec, w, tech, head) end
  s.lab_spot, s.burner_lab = nil, nil
  local action, why, stuck = new_lab(rec, w, tech, h, at, pole)
  if action then s.lab_grown = game.tick end
  return action
end

-- Researches `tech` in a lab that takes every pack it needs (one of the engineer's, else a new one), filled
-- with packs from goals' chests or by hand. Never reorders the force's research: `tech` is added only when
-- nothing is being researched. Returns a job, or nil and what it waits for (and true when no lab can be had).
function M.in_lab(rec, w, tech, h, label)
  local e = rec.entity
  local force = e.force
  local lab, belted = hand_lab(rec, w, h, tech)
  if not lab then
    -- (A lab that takes these packs: the powered lab, or a burner one like Lignumis's wood lab.)
    return new_lab(rec, w, tech, h)
  end
  if not force.current_research then force.add_research(tech) end
  -- Another technology under way (the owner's, or an earlier goal's) is never reordered, so this one waits its turn: and the lab is
  -- filled for the one under way, which nothing else feeds (the goals that wait on a tech are the only ones working a lab here).
  local current = force.current_research
  if current and current.name ~= tech.name then
    local waiting = "waiting: " .. current.name .. " is being researched"
    tech = current
    lab, belted = hand_lab(rec, w, h, tech)
    if not lab then return nil, waiting end
    label = "(" .. current.name .. " first)"
  end
  -- Labs one gap apart are chained by an inserter in the gap (head to tail): packs are put into the head only (the rest of the group, by hand
  -- below, are the labs no inserter feeds).
  local chain = {tails = {}}
  if not belted then
    chain = M.lab_chain(w, tech, lab)
    local linked = M.link_labs(rec, w, tech, h, lab, chain)
    if linked then return linked end
  end
  -- Keep-busy's own research grows its lab group when the packs pile up.
  if label == "(keep-busy)" then
    local grown = M.grow_lab(rec, w, tech, h)
    if grown then return grown end
  end
  local progress = "researching " .. tech.name .. (label and (" " .. label) or "")
  -- Red science comes from the build order's science assembler, when there is one; other packs from the
  -- chests other goals fill, else by hand. Every lab of the group is filled.
  local labs = {lab}
  for _, other in ipairs(M.lab_group(w, tech)) do
    if other ~= lab then labs[#labs + 1] = other end
  end
  local takes, todo, list, listed, have = {}, {}, {}, {}, {}
  local function stock(name)
    if have[name] == nil then
      local n = e.get_item_count(name)
      if n < PACK_BATCH then
        for _, chest in ipairs(M.holding(rec, name)) do
          local m = math.min(chest.get_item_count(name), 50)
          takes[#takes + 1] = h.take(chest, name, m)
          n = n + m
        end
      end
      have[name] = n
    end
    return have[name]
  end
  for _, each in ipairs(labs) do
    for _, i in ipairs(chain.tails[each.unit_number] and {} or tech.research_unit_ingredients) do
      local in_lab = each.get_inventory(defines.inventory.lab_input).get_item_count(i.name)
      if not by_itself(w, belted, i.name) and in_lab < LAB_LOW then
        local n = stock(i.name)
        if n > 0 then
          local give = math.min(n, 50)
          have[i.name] = n - give
          todo[#todo + 1] = h.insert(each, i.name, give)
        elseif not listed[i.name] then
          listed[i.name] = true
          list[#list + 1] = {i.name, PACK_BATCH}
        end
      end
    end
  end
  if #todo > 0 then
    local job = h.route(rec, takes, "filling the lab with science")
    for _, step in ipairs(h.route(rec, todo, "").args.steps) do job.args.steps[#job.args.steps + 1] = step end
    return job
  end
  if w.count.science then
    local action, waiting = h.feed_science(rec, w)
    if action then return action, waiting end
  end
  if #list > 0 then
    local action, waiting, busy = h.get_items(rec, w, list, "science packs for " .. tech.name)
    if busy then return action, waiting end
  end
  return nil, progress
end

---------------------------------------------------------------------------
-- Keep researching: the tech tree in order, with the science the base makes by itself.

-- Science packs in tier order: research goes tier by tier, cheapest first within one.
local TIER = {["automation-science-pack"] = 1, ["logistic-science-pack"] = 2, ["military-science-pack"] = 3,
  ["chemical-science-pack"] = 4, ["production-science-pack"] = 5, ["utility-science-pack"] = 6, ["space-science-pack"] = 7}

-- Recipes the engineer's assemblers make.
local function made_by_machines(rec)
  local out = {}
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and entity.type == "assembling-machine" then
      local r = entity.get_recipe()
      if r then out[r.name] = true end
    end
  end
  return out
end

-- The next technology to research: ready (prerequisites done, researched in labs, not an endless one) and
-- paid for only with packs the base's machines make. Lowest tier first, then cheapest, then by name.
local function next_tech(force, made)
  local best, best_key
  for name, tech in pairs(force.technologies) do
    local p = tech.prototype
    if tech.enabled and not tech.researched and not p.research_trigger and not (p.max_level and p.max_level > 1000) then
      local ok = true
      for _, pre in pairs(tech.prerequisites) do if not pre.researched then ok = false; break end end
      local tier = 0
      for _, i in ipairs(ok and tech.research_unit_ingredients or {}) do
        if not made[i.name] then ok = false; break end
        tier = math.max(tier, TIER[i.name] or 99)
      end
      if ok then
        local cost = tech.research_unit_count * tech.research_unit_energy
        if not best_key or tier < best_key[1] or (tier == best_key[1] and (cost < best_key[2] or (cost == best_key[2] and name < best_key[3]))) then
          best, best_key = tech, {tier, cost, name}
        end
      end
    end
  end
  return best
end


-- Keeps the lab researching the next technology the base's science can pay for, and keeps it stocked
-- (red science comes by inserter from the build order's science assembler, other packs from the chests
-- the goals fill). Returns a job, or nil and what it's doing; nil, nil when there's nothing to research.
function M.keep_researching(rec, w, h)
  local e = rec.entity
  local force = e.force
  local lab, belted = hand_lab(rec, w, h, force.current_research)
  if not lab then return nil end
  local tech = force.current_research
  if not tech then
    tech = next_tech(force, made_by_machines(rec))
    if not tech then return nil end
    force.add_research(tech)
    h.tell(rec, "Researching " .. tech.name .. ".")
  end
  local takes, inserts = {}, {}
  local inv = lab.get_inventory(defines.inventory.lab_input)
  for _, i in ipairs(tech.research_unit_ingredients) do
    if not by_itself(w, belted, i.name) and inv.get_item_count(i.name) < LAB_LOW then
      local have = e.get_item_count(i.name)
      if have < PACK_BATCH then
        for _, chest in ipairs(M.holding(rec, i.name)) do
          local n = math.min(chest.get_item_count(i.name), 50)
          takes[#takes + 1] = h.take(chest, i.name, n)
          have = have + n
        end
      end
      if have > 0 then inserts[#inserts + 1] = h.insert(lab, i.name, math.min(have, 50)) end
    end
  end
  if #inserts > 0 then
    local job = h.route(rec, takes, "filling the lab with science for " .. tech.name)
    for _, step in ipairs(h.route(rec, inserts, "").args.steps) do job.args.steps[#job.args.steps + 1] = step end
    return job
  end
  if w.count.science then
    local action, waiting = h.feed_science(rec, w)
    if action then return action, waiting end
  end
  return nil, "researching " .. tech.name .. " (" .. math.floor(force.research_progress * 100) .. "%)"
end

-- Machines fed by hand (built before the bus) move onto the main bus: each goal column that isn't on it,
-- one at a time (picked up, then built again there), and with keep-busy, once the bus's red science reaches
-- its labs, the build order's red science units and their labs. Nil when there's nothing to move, or (but
-- for the red science) while a goal is being built.
function M.move_to_bus(rec, w, h, keep_busy)
  local s, e = h.state(rec), rec.entity
  local surface = e.surface
  local runnable = goals.runnable(rec, keep_busy)
  local red, building
  for _, goal in ipairs(runnable) do
    building = building or goal.status == "ACTIVE"
    if goal.item == "automation-science-pack" and goal.block and goal.block.bus then red = goal end
  end
  -- Inserters come out first (so they don't grab anything meanwhile), a chest emptied before it's picked up.
  local function pick(entities, describe, fix)
    local steps = {}
    for pass = 1, 2 do
      for _, ent in ipairs(entities) do
        if (ent.type == "inserter") == (pass == 1) then
          local p = ent.position
          if ent.type == "container" and not ent.get_inventory(defines.inventory.chest).is_empty() then
            steps[#steps + 1] = {action = "take", x = p.x, y = p.y}
          end
          steps[#steps + 1] = {action = "pick_up", x = p.x, y = p.y}
        end
      end
    end
    return {kind = "steps", describe = describe, args = {steps = steps}, info = {label = describe, partial = true, fix = fix}}
  end
  -- The old red science: its packs don't reach the bus's labs, and its plates come by hand. (Only once the
  -- bus's red science reaches labs by belt, or research would stop; but while another goal is being built
  -- too, since that can take a long time and the old one keeps the engineer fetching plates for it.)
  local belted = s.science_lanes and s.science_lanes["automation-science-pack"]
  if keep_busy and red and red.status == "COMPLETE" and belted and #w.science > 0 and (s.fails["move:science"] or 0) < 3 then
    s.skipped.science, s.skipped.science_gears, s.skipped.more_science = true, true, true
    local set, entities = {}, {}
    local function add(ent)
      if ent and ent.valid and ent.unit_number and not set[ent.unit_number] and (rec.built or {})[ent.unit_number] then
        set[ent.unit_number] = true
        entities[#entities + 1] = ent
      end
    end
    for _, unit in ipairs(w.science) do
      add(unit.asm); add(unit.gear); add(unit.chest); add(unit.gear_chest)
    end
    for _, inserter in ipairs(w.inserters) do
      local from, to = inserter.pickup_target, inserter.drop_target
      if (from and from.unit_number and set[from.unit_number]) or (to and to.unit_number and set[to.unit_number]) then
        add(inserter)
        if to and to.type == "lab" then add(to) end
      end
    end
    return pick(entities, "picking up the old red science by the first lab: red science comes from the main bus now", "move:science")
  end
  if building or table_size(s.bus_slots or {}) >= bus.SLOTS then return nil end
  for _, goal in ipairs(runnable) do
    local fix = "move:" .. goal.id
    -- (Moved once at most: one the bus has no room for is built off it again, and stays there.)
    s.moved = s.moved or {}
    -- (Not a fluid line: it stands by its shore; nor a belt line, which feeds itself on its resource.)
    if goal.status == "COMPLETE" and goal.block and not goal.block.bus and not goal.fluid and not goal.block.belt and not s.moved[goal.id] and (s.fails[fix] or 0) < 3 then
      local entities = {}
      for _, pl in ipairs(block_places(goal.block, cell_tasks(goal))) do
        if pl[1] ~= POLE then
          local ent = present(surface, prototypes.item[pl[1]].place_result.name, pl[2].position)
          if ent and (rec.built or {})[ent.unit_number] then entities[#entities + 1] = ent end
        end
      end
      if #entities > 0 then
        return pick(entities, "picking up the " .. goal.item .. " machines, to build them again on the main bus", fix)
      end
      -- All picked up: the goal is built again from scratch, where the bus finds it room.
      s.moved[goal.id] = true
      goal.block, goal.parts_checked, goal.evaluated = nil, nil, nil
      goal.status, goal.reason, goal.samples = "ACTIVE", nil, {}
      for _, t in ipairs(goal.tasks) do
        if t.kind == "VERIFY" then t.status, t.measured = "BLOCKED", nil end
      end
      h.tell(rec, "Moving the " .. goal.item .. " machines to the main bus: plates come to them by belt there instead of by hand.")
      return nil
    end
  end
end

-- Anything but the goal's products in the engineer's own output chests of the goal (also what the owner put
-- there), taken out (kept in the inventory, e.g. as fuel): with burner leech on (Lignumis), a burner
-- inserter can take fuel out of its furnace and drop some into the chest. Checked every 10 seconds; not
-- while the inventory has no free slot (a take that can't fit would only fail).
local STRAY_CHECK = 600
local function stray_takes(rec, goal, h)
  local b = goal.block
  if not (b and b.placed) or game.tick < (goal.strays_at or 0) then return nil end
  goal.strays_at = game.tick + STRAY_CHECK
  if rec.entity.get_main_inventory().count_empty_stacks() == 0 then return nil end
  local allowed = {[goal.item] = true}
  for _, r in ipairs(b.recipes or {}) do
    local proto = prototypes.recipe[r]
    for _, p in ipairs(proto and proto.products or {}) do allowed[p.name] = true end
  end
  local spots = {}
  for _, u in ipairs(b.direct and b.direct.units or {}) do spots[#spots + 1] = u.chest end
  for _, o in ipairs(b.outputs or {}) do if o.chest then spots[#spots + 1] = o.chest end end
  local takes = {}
  for _, p in ipairs(spots) do
    local chest = present(rec.entity.surface, kit(b).chest, p)
    if chest and chest.unit_number and (rec.built or {})[chest.unit_number] == chest then
      for _, it in ipairs(chest.get_inventory(defines.inventory.chest).get_contents()) do
        if not allowed[it.name] then takes[#takes + 1] = h.take(chest, it.name, it.count) end
      end
    end
  end
  if #takes == 0 then return nil end
  return h.route(rec, takes, "taking what isn't " .. goal.item .. " out of its chests")
end

-- The next job for a goal, or nil and what it's waiting for.
local function decide_goal(rec, w, goal, h)
  -- (A farm: farm.lua.)
  if goal.farm then return farm.decide(rec, w, goal, h, M) end
  -- (A mining outpost: outpost.lua.)
  if goal.outpost then return outpost.decide(rec, w, goal, h, M) end
  -- (A recycle goal: salvage.lua's hand-fed recycler and the goal's chest.)
  if goal.recycle then
    goals.evaluate(rec, goal)
    if goal.status ~= "ACTIVE" then return nil end
    local action, why = salvage.goal_step(rec, w, goal, h, goals)
    if action then action.info = {goal_id = goal.id, origin = goal.origin, label = "recycling"} end
    return action, why
  end
  goals.evaluate(rec, goal)
  if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return nil end
  local building_why
  if goal.status == "ACTIVE" then
    for _, t in ipairs(goal.tasks) do
      -- (Only when a machine is electric: goals planned before that rule have the task anyway.)
      if t.kind == "POWER" and t.status ~= "COMPLETE" and goals.needs_power(goal) then
        local action, why, stuck, locked = h.steam(rec, w)
        if stuck then goals.block(rec, goal, "INSUFFICIENT_POWER", why) end
        -- (Steam still locked: the goal's research by doing, which needs no power, is what unlocks it.)
        local tech = locked and next_research(goal, rec.entity.force)
        if tech and tech.prototype.research_trigger then return research(rec, w, goal, h) end
        return action, why
      end
    end
    local action, why = research(rec, w, goal, h)
    if action or why then return action, why end
    -- Building goes on past the machines (BUILD's measure) to everything around them: the inserters
    -- into them go up last.
    local building = not (goal.block and goal.block.placed)
    -- (A placed fluid line's parts are put back by keep_fluid, which leaves the owner's removals alone.)
    local kept = goal.fluid and goal.block and goal.block.placed
    for _, t in ipairs(goal.tasks) do
      if t.kind == "BUILD" and t.status ~= "COMPLETE" and not kept then building = true end
    end
    if building then
      local stuck, code
      action, why, stuck, code = build(rec, w, goal, h)
      if stuck then
        goal.block = nil goals.touch(goal, rec.id)
        goals.block(rec, goal, code or "NO_PLACEMENT", why)
        return nil, why
      end
      if action then
        -- (A job gathering for the machines has no info of its own.)
        action.info = action.info or {label = "feeding"}
        action.info.goal_id, action.info.origin = goal.id, goal.origin
        return action
      end
      building_why = why
    end
  end
  -- A fluid line is kept going (refuelled, a part put back, its output carried while the inserter is out).
  if goal.fluid then
    local keep, why = keep_fluid(rec, w, goal, h)
    if keep then
      keep.info = keep.info or {label = goal.item .. " fluid line"}
      keep.info.goal_id, keep.info.origin = goal.id, goal.origin
      return keep
    end
    building_why = building_why or why
  end
  -- A belt line's fuel chest is kept filled.
  if goal.line and goal.line.mode == "belt" then
    local keep, why = keep_belt(rec, w, goal, h)
    if keep then
      -- (Feeding: its end isn't "Built the … line.")
      keep.info = {label = "feeding"}
      keep.info.goal_id, keep.info.origin = goal.id, goal.origin
      return keep
    end
    building_why = building_why or why
  end
  -- A finished column gets what's missing from it (a part destroyed, or one added since it was built,
  -- like the inserters between cells), but nothing is torn down if that can't be done.
  -- Checked every 10 minutes (it looks at every part).
  if goal.status == "COMPLETE" and goal.block and not goal.fluid and game.tick - (goal.parts_checked or -36000) >= 36000 then
    local fill, waiting = build(rec, w, goal, h)
    if fill then
      fill.info = fill.info or {label = "feeding"}
      fill.info.goal_id, fill.info.origin = goal.id, goal.origin
      return fill
    end
    -- Still gathering the parts: try again next time; otherwise done (or can't be done) for now.
    if not waiting then goal.parts_checked = game.tick end
  end
  local strays = stray_takes(rec, goal, h)
  if strays then
    strays.info = {goal_id = goal.id, origin = goal.origin, label = "feeding"}
    return strays
  end
  local action, why = feed(rec, w, goal, h)
  if action then
    action.info = {goal_id = goal.id, origin = goal.origin, label = "feeding"}
    return action
  end
  return nil, building_why or why or (goal.status == "ACTIVE" and ("checking the " .. goal.item .. " output") or nil)
end

-- The goal's next job, or nil and what it waits for; what it waits for is kept on the goal (goals.note_waiting) so its status says it.
function M.decide(rec, w, goal, h)
  rec.deciding_goal = goal
  local ok, action, why = pcall(decide_goal, rec, w, goal, h)
  rec.deciding_goal = nil
  if not ok then error(action, 0) end
  -- (Nothing to do, and a machine of the engineer's short of a fuel nothing gives it now: that is what the goal waits for.)
  -- (Short of a plant's product the wild plants no longer give: a farm goal for it, once; the goal waits for its harvest.)
  if goal.status == "ACTIVE" and goal.watch then goals.watch_wild(rec, goal) end
  local st = rec.starved
  if not action and goal.status == "ACTIVE" and goal.kind == "automate" and st and game.tick - st.tick < 600 then
    local fg, no_farm = goals.ensure_farm(rec, st.item, st.rate, goal.origin)
    if fg then
      goal.farm_fed = goal.farm_fed or {}
      goal.farm_fed[st.item] = fg.id
      why = "the farm " .. fg.id .. " is growing " .. st.item .. " (its tower plants and harvests; the engineer carries the harvest)"
    elseif no_farm and why then
      why = why .. " (no farm can be added yet: " .. tostring(no_farm):sub(1, 200) .. ")"
    end
  end
  -- (Waiting while the cubes that start the foundry (and fuel the farm's tower) can't come from anywhere: said with the cycle, which blocks it in time.)
  local fc = rec.fuel_cycle
  if not action and goal.status == "ACTIVE" and why and fc and game.tick - fc.tick < 3600 and not why:find("(cycle)", 1, true) then
    why = why .. "; " .. fc.text
  end
  local fw = rec.fuel_wait
  if not action and goal.status == "ACTIVE" and fw and game.tick - fw.tick < 1200 then why = fw.text end
  goals.note_waiting(rec, goal, action, why)
  return action, why
end

return M
