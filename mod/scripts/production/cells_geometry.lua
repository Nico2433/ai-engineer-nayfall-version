-- Column geometry: where a cell's machines, inserters and poles go (column, settle, arrange, the growth room).
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local handcraft = require("scripts.core.handcraft")
local smelter = require("scripts.core.smelter")
local geometry = require("scripts.core.geometry")
local poles = require("scripts.knowledge.poles")
local goals = require("scripts.production.goals")
local sorted = require("scripts.core.sorted")
local frame = require("scripts.core.frame")
local layout = require("scripts.core.layout")
local reach = require("scripts.knowledge.reach")
local piped = require("scripts.production.piped_column")
local kits = require("scripts.production.goal_kit")

local P = {}

function P.init(M, shared)
  local POLE, INSERTER, CHEST, LONG = "small-electric-pole", "inserter", "wooden-chest", "long-handed-inserter"

  -- The parts of a goal's column (goals.cell_kit): its own when it has a kit (burner goals use this world's
  -- burner inserter and no poles), else the vanilla ones above.
  local function kit(b) return kits.of(b) end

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

  local growth = {now = GROWTH_CELLS} -- (find_column's last try for a cold site reserves none)

  local LAB_LOW, PACK_BATCH = 5, 10


  local box = geometry.box

  local overlaps = geometry.overlaps

  -- (`pole`: the one the line is laid with, the goal kit's where it places those; by default the small pole.)
  local function wire_reach(pole) return poles.wire_of(pole or POLE) end

  -- The powered network's poles nearest `near` (knowledge/poles.lua), with what counts as its power here.
  local function network_poles(e, near) return poles.network(e, near) end

  -- The direction (0-3) whose inserter drops toward (vx, vy): east is (1, 0), south (0, 1).
  local function inserter_toward(vx, vy) return layout.inserter_toward(INSERTER, vx, vy) end

  -- A column can face any way (frame.lua: b.m; nil grows south with its outputs east, as the comments
  -- here say): the point (dx, dy) from p in its terms, and the inserter direction dropping toward (vx, vy).
  local function off(b, p, dx, dy) return frame.at(b.m, p, dx, dy) end

  local function toward(b, vx, vy) return inserter_toward(frame.vec(b.m, vx, vy)) end

  -- Prototype facts arrange asks hundreds of times over (reading a recipe's ingredients makes a new table each time).
  local recipe_known, machine_known = {}, {}
  -- {made = its main product's name, uses = {ingredient = true}}, or nil.
  local function recipe_facts(name)
    local f = recipe_known[name]
    if f ~= nil then return f or nil end
    local r = prototypes.recipe[name]
    f = false
    if r then
      f = {made = handcraft.product(r), uses = {}}
      for _, i in ipairs(r.ingredients) do f.uses[i.name] = true end
    end
    recipe_known[name] = f
    return f or nil
  end
  -- {w, h = half its size in tiles, assembles = takes only what its recipe uses}.
  local function machine_facts(name)
    local f = machine_known[name]
    if not f then
      local proto = prototypes.entity[name]
      f = {w = (proto and proto.tile_width or 3) / 2, h = (proto and proto.tile_height or 3) / 2,
        assembles = not proto or (proto.type == "assembling-machine" and not smelter.is(proto))}
      machine_known[name] = f
    end
    return f
  end

  -- Whether point p is on cell i's machine (a 2x2 furnace covers only part of its cell).
  local function on_machine(b, i, p)
    local at = goals.machine_pos(b, i)
    local f = machine_facts(b.machines and b.machines[i] or "assembling-machine-1")
    return math.abs(p.x - at.x) < f.w and math.abs(p.y - at.y) < f.h
  end

  -- Inserters in the gap between neighboring cells where one makes what the other uses (cable into
  -- circuits, gears into inserters, bricks into walls), so those go across by themselves and not by hand.
  local function links(b)
    local out = {}
    for i = 1, #b.recipes - 1 do
      local a, z = recipe_facts(b.recipes[i]), recipe_facts(b.recipes[i + 1])
      local at = off(b, b.cells[i], 0, CELL_STEP / 2)
      local above, below = off(b, at, 0, -1), off(b, at, 0, 1)
      local made_a, made_z = a and a.made, z and z.made
      -- (Between two piped machines the gap holds their pipe.)
      if b.machines and piped.fluid(b.machines[i]) and (piped.fluid(b.machines[i + 1]) or b.supply and b.supply.cell == i + 1) then
        made_a, made_z = nil, nil
      end
      if made_a and z and z.uses[made_a] and on_machine(b, i, above) and on_machine(b, i + 1, below) then
        out[#out + 1] = {position = at, direction = toward(b, 0, 1), from = i, to = i + 1, item = made_a}
      elseif made_z and a and a.uses[made_z] and on_machine(b, i + 1, below) and on_machine(b, i, above) then
        out[#out + 1] = {position = at, direction = toward(b, 0, -1), from = i + 1, to = i, item = made_z}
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
    local area = frame.box(m, o, -(left or 2.5), -(top or 2.5), 4.5, CELL_STEP * (n - 1 + growth.now) + 3.5)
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
      local f = recipe_facts(name)
      local p = f and f.made
      if p then
        out[p] = out[p] or {}
        table.insert(out[p], i)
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
        local r = recipe_facts(name)
        local machine = b.machines and b.machines[j]
        -- (on_machine: an even-sized machine covers one row above its middle, where this inserter takes from it.)
        if j > producers[1] and r and r.uses[item] and not linked[j .. ":" .. item]
            and (not machine or machine_facts(machine).assembles) and on_machine(b, j, off(b, b.cells[j], 1, -1)) then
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

  -- Whether the parts belt itself can be built here now: its recipe enabled and what it takes obtainable on this surface (Lignumis lists the transport
  -- belt but has no iron to make it). Kept for the tick: it is asked for every candidate place of a column.
  local belt_cache = {}

  local function belt_makeable(force, surface, center, strict)
    local key = force.index .. ":" .. surface.index .. (strict and ("s" .. (center and (center.x .. "," .. center.y) or "")) or "") -- (no key of the save)
    local c = belt_cache[key]
    if c and c.tick == game.tick then return c.value end
    -- (Strict, for a burner kit (Lignumis): the belt must also be makeable from what the surface gives. An electric kit has the base's plates and
    -- the force's production behind it, ore near home or not: its recipe being enabled is enough.)
    local value = handcraft.enabled_for(force, "transport-belt") ~= nil
    if value and strict then value = reach.makeable(reach.context(force, surface, center or force.get_spawn_position(surface)), "transport-belt") or false end
    belt_cache[key] = {tick = game.tick, value = value}
    return value
  end

  -- What arrange asks of a cell, one table for all with its recipe and machine. `here`: the items the column makes, numbered by name.
  local function cell_kind(recipe, machine, output, here)
    local r, b = recipe_facts(recipe), {cells = {{x = 0, y = 0}}, machines = {machine}}
    local function on(x, y) return on_machine(b, 1, {x = x, y = y}) end
    local belt = (not machine or machine_facts(machine).assembles) and on(1, -1) -- (as parts_for)
    local kind = {made = r and here[r.made], uses = {}, takes = {}, list = {}, output = output, top = on(0, -1), bottom = on(0, 1), west = on(-1, 0),
      piped = piped.fluid(machine), down = {}, up = {}}
    for item in pairs(r and r.uses or {}) do
      local x = here[item]
      if x then
        kind.uses[x] = true
        if belt then kind.takes[x], kind.list[#kind.list + 1] = true, x end
      end
    end
    return kind
  end

  -- What the cells of kind `a` pass to those of kind `z` below them (a.down), or get from them (z.up): links, by kind.
  local function link_kinds(a, z)
    if not (a.bottom and z.top) or a.piped and z.piped then return end
    if a.made and z.uses[a.made] then a.down[z] = a.made elseif z.made and a.uses[z.made] then z.up[a] = z.made end
  end

  -- The order of a column's cells (indices into `recipes`) in which the most of their needs from other cells come by inserter: links,
  -- and the parts belt as settle would build it (`long`, `west_ok`, `belt_ok`: its own). Swaps of two cells while one brings more.
  -- A swap changes the links of six cells at most, so the most it can give is known at once, and the whole column is read only
  -- where that is more than it has. ARRANGE_WORK is counted, never timed (every peer stops at the same swap): past it a big
  -- column keeps the best order so far, and one of more than ARRANGE_CELLS the one it came in.
  local ARRANGE_WORK, ARRANGE_TRY, ARRANGE_CELLS = 200000, 15, 1000
  -- (The last column arranged, by all that decides its order: the search for its place asks the same again at every decision.)
  local last_asked, last_order

  local function arrange(recipes, machines, long, west_ok, product, belt_ok)
    local n, order, asked = #recipes, {}, {tostring(long), tostring(west_ok), tostring(belt_ok)}
    local function output(name) return name == product or type(product) == "table" and product[name] or false end
    for i = 1, n do order[i] = i end
    if n < 3 or n > ARRANGE_CELLS then return order end
    for i, name in ipairs(recipes) do asked[i + 3] = name .. "|" .. tostring(machines[i]) .. "|" .. tostring(output(name)) end
    asked = table.concat(asked, ",")
    if asked == last_asked then return last_order end
    local items = sorted.keys(makers(recipes))
    local here, by, kinds, at = {}, {}, {}, {}
    for x, item in ipairs(items) do here[item] = x end
    for i, name in ipairs(recipes) do
      local of, machine = by[name] or {}, machines[i] or false
      by[name] = of
      if not of[machine] then
        of[machine] = cell_kind(name, machines[i], output(name), here)
        kinds[#kinds + 1] = of[machine]
      end
      at[i] = of[machine]
    end
    for _, a in ipairs(kinds) do
      for _, z in ipairs(kinds) do link_kinds(a, z) end
    end
    -- What the links bring cell p, from above and from below.
    local function fed(p)
      local cell, a, b = at[p], at[p - 1], at[p + 1]
      a, b = a and a.down[cell], b and b.up[cell]
      return a, b ~= a and b or nil
    end
    -- The links, and by item the cells that would take it off a belt and have it by no link (`was`: before the swap tried).
    local m, links_now, waiting, was, reading = #items, 0, {}, {}, n
    for x = 1, m do waiting[x] = 0 end
    local function count(from, to, by_one)
      for p = math.max(from, 1), math.min(to, n) do
        local a, b = fed(p)
        if a then
          links_now = links_now + by_one
          if at[p].takes[a] then waiting[a] = waiting[a] - by_one end
        end
        if b then
          links_now = links_now + by_one
          if at[p].takes[b] then waiting[b] = waiting[b] - by_one end
        end
      end
    end
    local belt = belt_ok ~= false and (long or west_ok)
    -- The cells the parts belt brings its item (parts_for's choice), none where settle would drop the belt for an output.
    local function served()
      if not belt then return 0 end
      local first, last, cells, best = {}, {}, {}, nil
      for p = 1, n do
        local kind, a, b = at[p], fed(p)
        local list, made = kind.list, kind.made
        for k = 1, #list do
          local x = list[k]
          if first[x] and x ~= a and x ~= b then cells[x], last[x] = (cells[x] or 0) + 1, p end
        end
        if made and not first[made] then first[made] = p end
      end
      for x = 1, m do
        if cells[x] and (not best or cells[x] > cells[best]) then best = x end
      end
      if not best then return 0 end
      for p = first[best] + 1, long and 0 or last[best] - 1 do
        if at[p].output and not at[p].west then return 0 end
      end
      return cells[best]
    end
    for p = 1, n do
      for _, x in ipairs(at[p].list) do waiting[x], reading = waiting[x] + 1, reading + 1 end
    end
    count(1, n, 1)
    local best, work, improved, rounds = links_now + served(), ARRANGE_WORK, true, 0
    while improved and rounds < 10 do
      improved, rounds = false, rounds + 1
      for i = 1, n - 1 do
        for j = i + 1, n do
          local a, z = at[i], at[j]
          -- (Two alike: nothing would change.)
          if a ~= z then
            if work <= 0 then goto done end
            work = work - ARRANGE_TRY - m
            local links_were, most = links_now, 0
            for x = 1, m do was[x] = waiting[x] end
            count(i - 1, i + 1, -1) count(math.max(j - 1, i + 2), j + 1, -1)
            at[i], at[j] = z, a
            count(i - 1, i + 1, 1) count(math.max(j - 1, i + 2), j + 1, 1)
            for x = 1, belt and m or 0 do if waiting[x] > most then most = waiting[x] end end
            local now = links_now + most
            if now > best then now, work = links_now + served(), work - reading end
            if now > best then best, improved, order[i], order[j] = now, true, order[j], order[i]
            else at[i], at[j], links_now, waiting, was = a, z, links_were, was, waiting end
          end
        end
      end
    end
    ::done::
    last_asked, last_order = asked, order
    return order
  end

  -- Settles a column's parts belt and outputs: an output where the parts belt runs past (or that goes up to
  -- the bus's labs, `rise`) uses a long-handed inserter reaching over it, into a chest 4 tiles out (or onto the
  -- riser belt there). Without long-handed inserters a column off the bus (`west_ok`) takes such outputs out on its
  -- west side instead (an inserter 2 tiles west of the machine's center into a chest at 3, `out.west`, with a pole
  -- beside it, the area 1 tile wider), so one producer feeds many consumers over the parts belt with the burner kit's
  -- plain inserters too; else such a column gets no parts belt.
  -- (The span is in tiles down the column from its first cell, `along`; older saves' are map y.)
  local function settle(c, rise, can_long, west_ok, belt_ok)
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
    if c.west_out and c.parts then
      c.area = frame.box(c.m, c.o, -3.5, -(c.top or 2.5), 4.5, CELL_STEP * (c.n - 1 + growth.now) + 3.5)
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

  -- Whatever else is in an area, these don't stop building: geometry's list, but no resource (a column stands on none, asked first) and
  -- no item on the ground; a player's corpse too.
  local PASSABLE = {["character-corpse"] = true}
  for _, t in ipairs(geometry.PASSABLE) do
    if t ~= "resource" and t ~= "item-entity" then PASSABLE[t] = true end
  end

  local function clear(e, area, keep_out)
    for _, k in ipairs(keep_out) do if overlaps(area, k) then return false end end
    local surface = e.surface
    if surface.count_entities_filtered{area = area, type = "resource", limit = 1} > 0 then return false end
    for _, entity in ipairs(surface.find_entities_filtered{area = area}) do
      if not PASSABLE[entity.type] then return false end
    end
    -- (Water, and ground that refuses machines with nothing on it: Aquilo's ice, the "meltable" layer of Space Age.)
    local layers = prototypes.collision_layer.meltable and {"water_tile", "meltable"} or "water_tile"
    local ok, bad = pcall(surface.count_tiles_filtered, {area = area, collision_mask = layers})
    if ok and bad > 0 then return false end
    return true
  end

  -- The steps that take `entities` down: inserters first, so they don't grab anything meanwhile, and a chest emptied before
  -- it's picked up.
  local function take_down(entities)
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
    return steps
  end
  shared.take_down = take_down

  shared.CELL_STEP = CELL_STEP
  shared.CHEST = CHEST
  shared.FEED_CRAFTS = FEED_CRAFTS
  shared.FIRST_CRAFTS = FIRST_CRAFTS
  shared.GROWTH_CELLS = GROWTH_CELLS
  shared.INSERTER = INSERTER
  shared.LAB_LOW = LAB_LOW
  shared.LONG = LONG
  shared.LOW_CRAFTS = LOW_CRAFTS
  shared.PACK_BATCH = PACK_BATCH
  shared.PASSABLE = PASSABLE
  shared.POLE = POLE
  shared.STARVED = STARVED
  shared.arrange = arrange
  shared.belt_makeable = belt_makeable
  shared.box = box
  shared.clear = clear
  shared.column = column
  shared.growth = growth
  shared.inserter_toward = inserter_toward
  shared.kit = kit
  shared.links = links
  shared.network_poles = network_poles
  shared.off = off
  shared.overlaps = overlaps
  shared.parts_places = parts_places
  shared.settle = settle
  shared.toward = toward
  shared.wire_reach = wire_reach
end

return P
