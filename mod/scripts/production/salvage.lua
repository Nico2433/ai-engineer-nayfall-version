-- Keep-busy's recycle step carried out (milestones' `recycle` intent; reach.recycle_for): one recycler fed by
-- hand in batches, like the hand furnace, on one pole and one power source (Fulgora: a lightning rod, which
-- keeps it running about 6% of the time at 180 kW, only at night: enough for these few items; with one
-- accumulator 22%, a second rod hardly adds), an accumulator beside them once one can be crafted, and for a
-- small lab technology the accumulator first and a lab on the same pole. What's missing
-- is got on the way: hand-recycled scrap, hand-mined ruins, hand smelting, hand crafting.
-- The site is rec.auto.salvage[surface] (the pole's tile); it's found again from the engineer's own recycler.
--
-- Module state: `SCRAP`, built once per load from prototypes only, in name order (as reach's tables).
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local copies = require("scripts.core.copy")
local locate = require("scripts.core.where")
local layout = require("scripts.core.layout")
local rings = require("scripts.core.rings")
local reach = require("scripts.knowledge.reach")
local M = {}

M.BATCH = 50      -- hand-recycled at a time
M.FEED = 10       -- put into the recycler at a time, at most
M.HAND_UNITS = 10 -- lab technologies of at most this many units are fed by hand; bigger ones are asked for

-- Offsets from the site's tile (the pole's), each the building's center: the recycler (2x4, its output
-- north at (1.65, -2.3)) east of the pole, the power source west of it, accumulator south, lab north-west.
-- A recycle goal's chest goes under the pole.
local AT = {pole = {0.5, 0.5}, machine = {2, 0}, power = {-0.5, 0.5}, accumulator = {-1, 2}, lab = {-0.5, -2.5}, chest = {0.5, 1.5}}

-- item -> the recipes that give it by hand-recycling something (Fulgora's scrap-recycling), by name.
local SCRAP
local function scrap_recipe(e, item)
  if not SCRAP then
    SCRAP = {}
    local names = sorted.keys(prototypes.recipe)
    for _, name in ipairs(names) do
      local r = prototypes.recipe[name]
      if not r.hidden and util.crafted_by(r, {recycling = true}) and #r.ingredients == 1 then
        for _, p in ipairs(r.products) do
          if p.type == "item" and p.name ~= r.ingredients[1].name then
            SCRAP[p.name] = SCRAP[p.name] or {}
            table.insert(SCRAP[p.name], name)
          end
        end
      end
    end
  end
  for _, name in ipairs(SCRAP[item] or {}) do
    local r = e.force.recipes[name]
    if r and r.enabled and util.crafted_by(r, e.prototype.crafting_categories or {}) then return r end
  end
end

local function makes(recipe, item)
  for _, p in ipairs(recipe.products) do
    if p.name == item then return p.amount or p.amount_min or 1 end
  end
  return 1
end

-- What it takes to hold `n` more of `item`, added to `todo` (the first of each kind is done first):
-- salvage (hand-recycle scrap), mine, leaf (only a recycler gives it), smelt, crafts (in order), stuck.
local function walk(c, item, n, depth)
  local e, todo = c.rec.entity, c.todo
  local have = todo.avail[item] or e.get_item_count(item)
  local use = math.min(have, n)
  todo.avail[item], n = have - use, n - use
  if n <= 0 then return end
  if depth > 6 then todo.stuck = todo.stuck or item; return end
  local scrap = scrap_recipe(e, item)
  if scrap then todo.salvage = todo.salvage or scrap; return end
  if c.h.minable_near(c.rec, item) then todo.mine = todo.mine or {item, n}; return end
  local route = reach.recycle_for(c.ctx, item)
  if route and route.item == item then todo.leaf = todo.leaf or {item = item, n = n, route = route}; return end
  local recipe = e.force.recipes[item]
  if recipe and recipe.enabled and util.crafted_by(recipe, e.prototype.crafting_categories or {}) then
    local times = math.ceil(n / makes(recipe, item))
    for _, i in ipairs(recipe.ingredients) do walk(c, i.name, i.amount * times, depth + 1) end
    todo.avail[item] = (todo.avail[item] or 0) + times * makes(recipe, item) - n
    todo.crafts[#todo.crafts + 1] = {recipe.name, times}
    return
  end
  local smelt = c.h.smelt_recipe(c.rec, item, 0, true)
  if smelt then
    walk(c, c.h.fuel_item(e), 2, depth + 1)
    walk(c, smelt.ingredients[1].name, smelt.ingredients[1].amount * n, depth + 1)
    if e.surface.count_entities_filtered{name = "stone-furnace", force = e.force, position = c.h.search_center(c.rec), radius = 64, limit = 1} == 0 then
      walk(c, "stone-furnace", 1, depth + 1)
    end
    todo.smelt = todo.smelt or {item, n}
    return
  end
  todo.stuck = todo.stuck or item
end

local function new_todo(c) c.todo = {avail = {}, crafts = {}} return c.todo end

-- The next move for `todo` short of its recycler leaf: an action, or why it waits; false when there's
-- nothing left to get (only the leaf, if any); nil, nil when it can't be got.
local function get(c)
  local rec, h, todo = c.rec, c.h, c.todo
  local e = rec.entity
  if todo.stuck then return nil end
  if e.crafting_queue_size > 0 and (todo.salvage or #todo.crafts > 0) then return nil, "hand-crafting for the recycler" end
  if todo.salvage then
    local from = todo.salvage.ingredients[1].name
    local short = M.BATCH - e.get_item_count(from)
    if short > 0 then return h.mine_near(rec, from, short) end
    h.craft(rec, todo.salvage.name, M.BATCH)
    return nil, "hand-recycling " .. from
  end
  if todo.mine then return h.mine_near(rec, todo.mine[1], todo.mine[2]) end
  if todo.smelt then
    local action, why = h.get_items(rec, c.w, {{todo.smelt[1], e.get_item_count(todo.smelt[1]) + todo.smelt[2]}}, "recycler")
    if action or why then return action, why end
    return nil, "getting " .. todo.smelt[1]
  end
  if todo.leaf then return false end
  if #todo.crafts > 0 then
    for _, x in ipairs(todo.crafts) do h.craft(rec, x[1], x[2]) end
    return nil, "hand-crafting for the recycler"
  end
  return false
end

local function at(tile, key) return {x = tile.x + AT[key][1], y = tile.y + AT[key][2]} end

-- The engineer's own building of `name` on this surface (the lowest unit number: the same on every peer).
local function own(rec, name)
  local best, id
  -- (Not the sorting cell's own recyclers: this is the hand-fed site's, found again from its recycler.)
  local cell = rec.auto and rec.auto.sort and rec.auto.sort[rec.entity.surface.name]
  -- (Exactly its two recyclers' spots, CELL.r1 and CELL.r2: a hand-fed site's one standing nearby is its own.)
  local function in_cell(entity)
    if not cell then return false end
    for _, r in ipairs({{0, 0}, {-3, -1}}) do
      if math.abs(entity.position.x - (cell.x + r[1])) < 0.6 and math.abs(entity.position.y - (cell.y + r[2])) < 0.6 then return true end
    end
    return false
  end
  for unit, entity in pairs(rec.built or {}) do
    if entity.valid and entity.name == name and entity.surface == rec.entity.surface and (not id or unit < id)
        and not in_cell(entity) then
      best, id = entity, unit
    end
  end
  -- (Else one the owner or the engineer's own hand placed near home that isn't in its records: used as it stands, never built over.)
  if not best then
    local home = locate.home(rec)
    for _, entity in ipairs(rec.entity.surface.find_entities_filtered{name = name, force = rec.entity.force, position = home, radius = 64}) do
      if not in_cell(entity) and (not id or entity.unit_number < id) then
        best, id = entity, entity.unit_number
      end
    end
  end
  return best
end

-- What one turn of a site search spends: a spot asked about 1, one tried (its parts' room) 8.
local WALK = 160

-- A search's cursor in s[key], begun again for another surface or after an hour's pause: {surface, home, i}. Nil while it isn't this
-- search's turn (util.turn, with every other) or the tick has no budget for it.
local function walk_cursor(c, s, key)
  local rec = c.rec
  local e = rec.entity
  if not util.turn(rec.id .. ":salvage", nil, util.budget_left() >= util.SEARCH_UNITS) then return nil end
  util.take(util.SEARCH_UNITS)
  local W = s[key]
  if not W or W.surface ~= e.surface.name or game.tick - W.tick > 3600 then
    W = {surface = e.surface.name, home = util.pos(c.h.search_center(rec)), i = 1}
    s[key] = W
  end
  W.tick = game.tick
  return W
end

-- The site's tile: around the engineer's own recycler, else the one chosen before while it still fits, else
-- the nearest spot to home where pole, recycler, power source (and lab and accumulator) all fit, off
-- resources and planned areas.
local function find_site(c, parts)
  local rec, h = c.rec, c.h
  local e, s = rec.entity, h.state(rec)
  s.salvage = s.salvage or {}
  local standing = own(rec, parts.machine.entity)
  if standing then
    local t = {x = standing.position.x - AT.machine[1], y = standing.position.y - AT.machine[2]}
    s.salvage[e.surface.name] = t
    return t
  end
  local avoid = h.keep_out(rec)
  local function fits(t)
    if s.skip[t.x .. "," .. t.y] then return false end
    local area = {left_top = {x = t.x - 2, y = t.y - 4}, right_bottom = {x = t.x + 3, y = t.y + 4}}
    for _, a in ipairs(avoid) do
      if geometry.overlaps(a, area) then return false end
    end
    if e.surface.count_entities_filtered{area = area, type = "resource", limit = 1} > 0 then return false end
    for _, key in ipairs({"pole", "machine", "power", "accumulator", "lab", "chest"}) do
      local p = parts[key]
      if p then
        local q = at(t, key)
        if not util.can_build(e.surface, e.force, p.entity, q, 0) then return false end
      end
    end
    return true
  end
  local old = s.salvage[e.surface.name]
  if old and (util.standing(e.surface, e.force, parts.pole.entity, at(old, "pole"), 0.3) or fits(old)) then return old end
  -- (No room found: not looked for again at once, it checks every spot near home.)
  if game.tick < (s.salvage_none or 0) then return nil end
  local W = walk_cursor(c, s, "salvage_walk")
  if not W then return nil, true end
  local offs, work = h.offsets(), WALK
  while W.i <= #offs do
    if work <= 0 then return nil, true end
    local o = offs[W.i]
    local t = {x = math.floor(W.home.x) + o[1], y = math.floor(W.home.y) + o[2]}
    W.i, work = W.i + 1, work - 8
    if fits(t) then s.salvage[e.surface.name], s.salvage_walk = t, nil; return t end
  end
  s.salvage_walk, s.salvage_none = nil, game.tick + 3600
end

-- Whether the engineer has its own `item` (the recycler) standing here.
function M.standing(rec, item)
  local proto = item and prototypes.item[item]
  return proto ~= nil and proto.place_result ~= nil and own(rec, proto.place_result.name) ~= nil
end

local function part(item)
  local proto = item and prototypes.item[item]
  return proto and proto.place_result and {item = item, entity = proto.place_result.name} or nil
end

M.TRIES = 6 -- place jobs for one site before the owner is asked instead

-- Builds what's missing of the site (`lab` too when named), getting the parts first. Returns the site's tile
-- once it all stands; else nil, the action, why. When it can't be built here: nil, nil, why, the code a goal is blocked with.
local function build(c, step, lab)
  local rec, h = c.rec, c.h
  local e = rec.entity
  local parts = {pole = part(step.pole), machine = part(step.machine), power = part(step.power),
    accumulator = part(step.accumulator), lab = part(lab or "lab"), chest = part(step.chest)}
  if not (parts.pole and parts.machine and parts.power) then return nil, nil, "there's no pole, recycler or power source to set up", "NO_PLACEMENT" end
  local tile, looking = find_site(c, parts)
  if looking then return nil, nil, "planning the recycler's site" end
  if not tile then return nil, nil, "no room near home for the recycler, its pole and its power", "NO_PLACEMENT" end
  -- (Pole, power source and accumulator: any near the recycler stands for them, a hand-placed one is used, not built over.)
  local near = {pole = "electric-pole", power = false, accumulator = "accumulator"}
  local function standing(key)
    if util.standing(e.surface, e.force, parts[key].entity, at(tile, key), 0.3) then return true end
    if near[key] ~= nil then
      local filter = {position = at(tile, "machine"), radius = 5, force = e.force, limit = 1}
      if near[key] then filter.type = near[key] else filter.name = parts[key].entity end
      return e.surface.count_entities_filtered(filter) > 0
    end
    return false
  end
  local places, todo = {}, new_todo(c)
  for _, key in ipairs({"pole", "power", "machine", "chest", "lab"}) do
    if parts[key] and (key ~= "lab" or lab) and not standing(key) then
      walk(c, parts[key].item, 1, 0)
      places[#places + 1] = {parts[key].item, {position = at(tile, key)}}
    end
  end
  -- (An accumulator only once it takes nothing more to get: three times the running time.)
  local acc = parts.accumulator
  if acc and #places == 0 and not standing("accumulator") and (e.get_item_count(acc.item) > 0 or e.get_craftable_count(acc.item) > 0) then
    walk(c, acc.item, 1, 0)
    places[#places + 1] = {acc.item, {position = at(tile, "accumulator")}}
  end
  local s = h.state(rec)
  if #places == 0 then s.salvage_tries = nil return tile end
  if todo.leaf then return nil, nil, "a part of the recycler's site needs " .. todo.leaf.item .. ", which only a recycler gives here", "NO_MATERIAL" end
  if (s.salvage_tries or 0) >= M.TRIES then return nil, nil, "the recycler's site couldn't be placed after " .. M.TRIES .. " tries", "NO_PLACEMENT" end
  local action, why = get(c)
  if action ~= false then return nil, action, why end
  local a, waiting, steps = h.place_all(rec, c.w, places, {}, "recycler")
  if not steps then return nil, a, waiting end
  s.salvage_tries = (s.salvage_tries or 0) + 1
  return nil, {kind = "steps", describe = "setting up the recycler near home", args = {steps = steps}, spot = tile}
end

-- What build or get answered, as advance's answer.
local function answer(action, why)
  if action then return action end
  return nil, why
end

-- Runs the recycler for `leaf` ({item, n, route}).
local function recycle(c, leaf)
  local rec, h = c.rec, c.h
  local e = rec.entity
  local step = leaf.route
  local tile, action, why, code = build(c, step)
  if code then return nil, why, code end
  if not tile then return answer(action, why) end
  local r = util.standing(e.surface, e.force, prototypes.item[step.machine].place_result.name, at(tile, "machine"), 0.3)
  if not r or r.force ~= e.force then return nil end
  local out, input = r.get_output_inventory(), r.get_inventory(defines.inventory.crafter_input)
  local busy = not input.is_empty() or r.is_crafting()
  if leaf.goal then
    -- (A goal's: where its chest stands, for it to count what's collected.)
    leaf.goal.at, leaf.goal.site = at(tile, "chest"), tile
  end
  if not out.is_empty() and (not busy or out.get_item_count(leaf.item) >= leaf.n) then
    -- (A goal's products go on into its chest, in that order: route() would sort the visits by distance.)
    local chest = leaf.goal and util.standing(e.surface, e.force, prototypes.item[step.chest].place_result.name, at(tile, "chest"), 0.3)
    local n = out.get_item_count(leaf.item)
    if chest and n > 0 then
      return {kind = "steps", args = {steps = {h.take(r).step, h.insert(chest, leaf.item, n).step}}, describe = "collecting " .. leaf.item .. " into the goal's chest"}
    end
    return h.route(rec, {h.take(r)}, "emptying the recycler")
  end
  if busy then
    return nil, r.energy > 0 and ("recycling " .. step.from .. " for " .. leaf.item)
      or ("waiting for the " .. step.power .. " to power the " .. step.machine)
  end
  local count = math.min(math.ceil(leaf.n / math.max(step.yield, 0.001)), M.FEED)
  new_todo(c)
  walk(c, step.from, count, 0)
  if c.todo.leaf then return nil, "waiting: " .. step.from .. " itself only comes out of a recycler" end
  action, why = get(c)
  if action ~= false then return answer(action, why) end
  return h.route(rec, {h.insert(r, step.from, math.min(count, e.get_item_count(step.from)))}, "feeding " .. step.from .. " to the recycler")
end

-- Everything in `list` ({item, count}) held: nil, nil, true; else the next move toward it.
local function hold(c, list)
  new_todo(c)
  for _, i in ipairs(list) do walk(c, i[1], i[2], 0) end
  local action, why = get(c)
  if action ~= false then return action, why end
  if c.todo.leaf then return recycle(c, c.todo.leaf) end
  return nil, nil, true
end

---------------------------------------------------------------------------
-- The sorting cell: a recycle goal for copper plates (`R.sort`) builds this instead of the single hand-fed
-- recycler. Scrap is put into a chest by hand (mined by hand: no outpost chest is wired in yet); an inserter
-- feeds recycler 1, whose products land in a buffer chest (a recycler drops what it makes into the entity in
-- front of it). Filtered inserters (the plain `inserter` has filter slots) sort the buffer: gears into their chest,
-- low-density structure straight into recycler 2, everything else into an overflow chest, so nothing waits in
-- the buffer for good. Recycler 2 drops into its own buffer: copper plates (the wanted product) go into a chest,
-- the rest (steel, plastic) into a second overflow chest. Two poles, a lightning rod and, once they can be had,
-- up to two accumulators power it. No filtered chest: chests have no slot filters in this game.
--
-- Offsets from the cell's origin (recycler 1's center, on whole tiles): {dx, dy[, toward x, toward y]} (an
-- inserter drops toward its vector).
local CELL = {
  r1 = {0, 0}, r2 = {-3, -1},
  pole1 = {-1.5, 0.5}, pole2 = {-2.5, -4.5}, power = {-1.5, 1.5}, acc1 = {-3, 3}, acc2 = {-5, 3},
  s = {-0.5, 3.5}, b = {-0.5, -2.5}, g = {-0.5, -4.5}, o = {1.5, -2.5}, b2 = {-3.5, -3.5}, c2 = {-3.5, -5.5}, o2 = {-5.5, -3.5},
  i_s = {-0.5, 2.5, 0, -1}, i_g = {-0.5, -3.5, 0, -1}, i_o = {0.5, -2.5, 1, 0}, i_l = {-1.5, -2.5, -1, 0},
  i_c = {-3.5, -4.5, 0, -1}, i_o2 = {-4.5, -3.5, -1, 0},
  -- (A red science goal: an assembler where the gear chest was, the gears dropped into it straight from the buffer, the
  -- copper plates fed from their chest, the packs into a chest of their own.)
  -- (A scrap drill south of the input chest, dropping into it, on its own pole: the cell stands at a scrap patch's edge.)
  drill = {-0.5, 5.5}, pole3 = {1.5, 4.5},
  a = {-0.5, -5.5}, p = {-0.5, -8.5}, i_a = {-2.5, -5.5, 1, 0}, i_p = {-0.5, -7.5, 0, -1},
}
local CELL_CHESTS = {"s", "b", "g", "o", "b2", "c2", "o2"}
local CELL_INSERTERS = {"i_s", "i_g", "i_o", "i_l", "i_c", "i_o2"}
local GEAR = "iron-gear-wheel"
-- The chance one scrap gives each item (scrap-recycling's shared probabilities, 2.1.25 data: space-age/prototypes/recipe.lua;
-- scripts can't read them off the recipe).
local SCRAP_CHANCE = {["low-density-structure"] = 0.01}
M.UPTIME = {[0] = 0.06, [1] = 0.22, [2] = 0.34} -- share of the day a recycler runs off one rod and 0, 1, 2 accumulators (measured)
M.MAX_ACC = 2
M.SCRAP_LOW = 30  -- scrap left in the input chest below which more is brought
M.SCRAP_BATCH = 100

local function cell_pos(o, key) return {x = o.x + CELL[key][1], y = o.y + CELL[key][2]} end

-- The direction (0-3) whose inserter drops toward (vx, vy), as cells.lua's.
local toward = layout.inserter_toward

-- Whether `route` (a recycle_for step) is one the sorting cell serves: copper plates off low-density structure.
function M.sort_route(route, loose)
  return route ~= nil and route.item == "copper-plate" and route.from == "low-density-structure" and (loose or not route.blocker)
end

-- How many accumulators the cell can have: those held, craftable or standing near it, at most MAX_ACC.
local function accumulators(e)
  local acc = e.force.recipes.accumulator
  local n = e.get_item_count("accumulator")
  if acc and acc.enabled then n = n + e.get_craftable_count("accumulator") end
  return math.min(M.MAX_ACC, n)
end
M.accumulators = accumulators

-- The electric drill the input chest can have, from prototypes: {item, entity, dir (turned toward the chest), speed}, or nil
-- (no electric 3x3 drill mining scrap whose drop point lands in the chest's tile when standing south of it).
local DRILL
local function scrap_drill()
  if DRILL ~= nil then return DRILL or nil end
  DRILL = false
  local res = prototypes.entity["scrap"]
  if not res then return nil end
  for _, d in ipairs(reach.drills(res.resource_category)) do
    local p = prototypes.entity[d.entity]
    local v = p and p.vector_to_place_result
    if p and v and p.tile_width == 3 and p.tile_height == 3 and p.electric_energy_source_prototype and not p.burner_prototype
        and (p.mining_speed or 0) > 0 and (p.resource_categories or {})[res.resource_category] then
      local vx, vy = v.x or v[1], v.y or v[2]
      -- (Turned until the drop point is north of it, toward the chest.)
      local dir
      local x, y = vx, vy
      for k = 0, 3 do
        if x * 0 + y * -1 > 0.5 then dir = k break end
        x, y = -y, x
      end
      local dropx, dropy = CELL.drill[1] + x, CELL.drill[2] + y
      if dir and math.abs(dropx - CELL.s[1]) < 0.5 and math.floor(dropy) == math.floor(CELL.s[2]) then
        DRILL = {item = d.item, entity = d.entity, dir = dir, speed = p.mining_speed}
        break
      end
    end
  end
  return DRILL or nil
end

-- Whether the force has that drill now (held or its recipe enabled).
local function drill_now(e)
  local d = scrap_drill()
  if not d then return nil end
  local r = e.force.recipes[d.item]
  return (e.get_item_count(d.item) > 0 or (r and r.enabled)) and d or nil
end
M.drill_now = drill_now

-- Whether a scrap patch is near enough home for a cell on its edge (the drill's chest on it).
local SCRAP_RADII = {12, 24, 36, 48, 64, 80, 96, 112, 128, 150} -- (the nearest scrap patch is looked for out to the last)
-- The origins tried around the patch's nearest tile, ring by ring.
local AROUND = {}
for dist = 0, 14 do
  for dx = -dist, dist do
    for dy = -dist, dist do
      if math.max(math.abs(dx), math.abs(dy)) == dist then AROUND[#AROUND + 1] = {dx, dy} end
    end
  end
end

-- Whether the drill south of origin `o` stands on scrap and nothing else: its mining area holds scrap tiles, all of them scrap.
local function drill_site(surface, o)
  local area = {{o.x - 0.5 - 2.49, o.y + 5.5 - 2.49}, {o.x - 0.5 + 2.49, o.y + 5.5 + 2.49}}
  local n = 0
  for _, r in ipairs(surface.find_entities_filtered{type = "resource", area = area}) do
    if r.name ~= "scrap" then return false end
    n = n + 1
  end
  return n >= 12
end

-- The most copper plates a minute the cell can give off one lightning rod with `acc` accumulators. The recycler alone
-- (the scrap carried by hand): its scrap a minute at full power, times the share of the day it runs (UPTIME, measured), the
-- chance a scrap is low-density structure, and the plates a structure gives. With `drilled` the scrap drill is on the same
-- lightning: the energy that share of the day gives (UPTIME of the recycler's power) is spent per scrap on the recycler and
-- on the drill, so it sets how many scrap there are. nil when that can't be worked out.
function M.sort_limit(e, route, acc, drilled)
  scrap_recipe(e, route.from) -- (builds SCRAP; the recipe needn't be enabled yet to read its time)
  local name = SCRAP and SCRAP[route.from] and SCRAP[route.from][1]
  local recipe = name and prototypes.recipe[name]
  local proto = prototypes.entity[route.machine]
  if not (recipe and proto) then return nil end
  local chance = SCRAP_CHANCE[route.from]
  if not chance then return nil end
  local per_minute = 60 * proto.get_crafting_speed() / recipe.energy
  acc = math.min(acc, M.MAX_ACC)
  local bare = per_minute * M.UPTIME[acc] * chance * route.yield
  local d = drilled and scrap_drill()
  if not d then return bare, acc end
  -- (energy_usage is joules a tick: a recycler 180 kW, a drill 90 kW.)
  local watts = proto.energy_usage * 60
  local per_scrap_recycler = watts * recipe.energy / proto.get_crafting_speed()
  local dp = prototypes.entity[d.entity]
  local ore = prototypes.entity["scrap"].mineable_properties
  local per_scrap_drill = dp.energy_usage * 60 / (d.speed / (ore.mining_time or 1))
  local scrap_s = M.UPTIME[acc] * watts / (per_scrap_recycler + per_scrap_drill)
  return scrap_s * 60 * chance * route.yield, acc, bare
end

local function find_cell(c, parts)
  local rec, h = c.rec, c.h
  local e, s = rec.entity, h.state(rec)
  s.sort = s.sort or {}
  local function standing(o, key, entity) return util.standing(e.surface, e.force, entity, cell_pos(o, key), 0.3) ~= nil end
  local avoid = h.keep_out(rec)
  local function fits(o, opts)
    if s.skip[o.x .. "," .. o.y] then return false end
    local area = {left_top = {x = o.x - 7, y = o.y - 7}, right_bottom = {x = o.x + 3, y = o.y + 5}}
    for _, a in ipairs(avoid) do
      if geometry.overlaps(a, area) then return false end
    end
    -- (The caller of a patch site checked the resources itself: the drill's ground south of the chest has scrap.)
    if not (opts and opts.patch) and e.surface.count_entities_filtered{area = area, type = "resource", limit = 1} > 0 then return false end
    for _, p in ipairs(parts) do
      local q = cell_pos(o, p.key)
      if not util.can_build(e.surface, e.force, p.entity, q, 0) then return false end
    end
    return true
  end
  local old = s.sort[e.surface.name]
  if old and (standing(old, "r1", parts[4].entity) or standing(old, "pole1", parts[1].entity) or fits(old, {patch = old.patch})) then return old end
  if game.tick < (s.sort_none or 0) then return nil end
  local W = walk_cursor(c, s, "sort_walk")
  if not W then return nil, true end
  local home, work = W.home, WALK
  local function found(o)
    s.sort[e.surface.name], s.sort_walk = o, nil
    return o
  end
  -- On the nearest scrap patch (the first spot from its nearest tile with scrap under the drill south of the input chest, which
  -- the drill then fills) when a drill can stand there: the input chest is then drill-fed.
  local drill = scrap_drill()
  -- (Only once a drill can really be had: before that the cell stays near home, where a fresh start builds and feeds it fastest.)
  if drill and drill_now(e) and not s.sort_no_patch then
    if not W.best then
      local best = rings.step(e.surface, "scrap", home, SCRAP_RADII, W)
      if best == false then return nil, true end
      W.best = best
    end
    if W.best then
      local extra = {{key = "drill", entity = drill.entity}, {key = "pole3", entity = parts[1].entity}}
      while W.i <= #AROUND do
        if work <= 0 then return nil, true end
        local o = {x = W.best.x + AROUND[W.i][1], y = W.best.y + AROUND[W.i][2]}
        W.i, work = W.i + 1, work - 1
        -- (Scrap under the drill first, cheap; the rest of the cell may stand on the ore, which buildings may cover.)
        if drill_site(e.surface, o) then
          work = work - 8
          local ok = fits(o, {patch = true})
          for _, p in ipairs(ok and extra or {}) do
            local q = cell_pos(o, p.key)
            ok = ok and util.can_build(e.surface, e.force, p.entity, q, p.key == "drill" and drill.dir * 4 or 0)
          end
          if ok then o.patch = true; return found(o) end
        end
      end
      W.i = 1
    end
    s.sort_no_patch = true
  end
  local offs = h.offsets()
  while W.i <= #offs do
    if work <= 0 then return nil, true end
    local o = {x = math.floor(home.x) + offs[W.i][1], y = math.floor(home.y) + offs[W.i][2]}
    W.i, work = W.i + 1, work - 8
    if fits(o) then return found(o) end
  end
  s.sort_walk, s.sort_none = nil, game.tick + 3600
end

-- The cell's parts in the order they're placed ({key, item, entity, dir}); the accumulators are apart.
local function cell_parts(R, step)
  local out = {}
  local function add(key, item, dir)
    out[#out + 1] = {key = key, item = item, entity = prototypes.item[item].place_result.name, dir = dir or 0}
  end
  add("pole1", step.pole) add("pole2", step.pole) add("power", step.power)
  add("r1", step.machine) add("r2", step.machine)
  for _, k in ipairs(CELL_CHESTS) do
    if not (R.sci and k == "g") then add(k, R.chest) end
  end
  for _, k in ipairs(CELL_INSERTERS) do add(k, R.sort.inserter, toward(R.sort.inserter, CELL[k][3], CELL[k][4])) end
  if R.sci then
    out[#out + 1] = {key = "a", item = R.sci.machine, entity = prototypes.item[R.sci.machine].place_result.name, dir = 0, recipe = R.sci.recipe}
    add("p", R.chest)
    for _, k in ipairs({"i_a", "i_p"}) do add(k, R.sort.inserter, toward(R.sort.inserter, CELL[k][3], CELL[k][4])) end
  end
  return out
end

local function entity_at(e, o, key, entity, radius)
  return util.standing(e.surface, e.force, entity, cell_pos(o, key), radius or 0.3)
end

-- Builds what's missing of the cell, getting the parts first. Returns its origin once it all stands (the
-- accumulators as they come); else nil, the action, why; nil, nil, why when it can't be built here.
local function cell_build(c, R, step)
  local rec, h = c.rec, c.h
  local e = rec.entity
  local parts = cell_parts(R, step)
  local o, looking = find_cell(c, parts)
  if looking then return nil, nil, "planning the sorting cell" end
  if not o then return nil, nil, "no room near home for the sorting cell", "NO_PLACEMENT" end
  local places, counts, order = {}, {}, {}
  local function need(key, item, entity, dir, recipe)
    if not entity_at(e, o, key, entity) then
      if not counts[item] then counts[item] = 0; order[#order + 1] = item end
      counts[item] = counts[item] + 1
      places[#places + 1] = {item, {position = cell_pos(o, key), direction = dir, recipe = recipe}}
    end
  end
  for _, p in ipairs(parts) do need(p.key, p.item, p.entity, p.dir, p.recipe) end
  -- (Accumulators only once nothing else is missing and they take nothing more to get.)
  local acc = step.accumulator
  if acc and #places == 0 then
    local entity = prototypes.item[acc].place_result.name
    local free = e.get_item_count(acc) + e.get_craftable_count(acc)
    for _, key in ipairs({"acc1", "acc2"}) do
      if free > 0 and not entity_at(e, o, key, entity) then
        free = free - 1
        need(key, acc, entity, 0)
      end
    end
  end
  -- (The scrap drill on its pole, once the cell stands and the drill takes nothing only a recycler gives: held, craftable or made
  -- from what is mined, smelted or hand-crafted. The chest it fills is then fed by it, not by the engineer.)
  local drill = o.patch and drill_now(e)
  if drill and #places == 0 and not entity_at(e, o, "drill", drill.entity) then
    local probe = new_todo(c)
    walk(c, drill.item, 1, 0)
    walk(c, step.pole, 1, 0)
    if not (probe.leaf or probe.stuck) then
      need("pole3", step.pole, prototypes.item[step.pole].place_result.name, 0)
      need("drill", drill.item, drill.entity, drill.dir)
    else
      R.drill_wait = "the scrap drill needs " .. (probe.leaf and probe.leaf.item or probe.stuck) .. ", which only a recycler gives here (or nothing does): scrap stays hand-carried until the engineer holds the drill"
    end
  end
  local standing_drill = scrap_drill()
  R.drilled = (o.patch and standing_drill and entity_at(e, o, "drill", standing_drill.entity) ~= nil) or nil
  if R.drilled then R.drill_wait = nil end
  local s = h.state(rec)
  if #places == 0 then s.sort_tries = nil return o end
  local todo = new_todo(c)
  for _, item in ipairs(order) do walk(c, item, counts[item], 0) end
  if todo.leaf then return nil, recycle(c, todo.leaf) end
  if (s.sort_tries or 0) >= M.TRIES then return nil, nil, "the sorting cell couldn't be placed after " .. M.TRIES .. " tries", "NO_PLACEMENT" end
  local action, why = get(c)
  if action == nil and why == nil and todo.stuck then why = "waiting: can't get " .. todo.stuck .. " for the sorting cell" end
  if action ~= false then return nil, action, why end
  local a, waiting, steps = h.place_all(rec, c.w, places, {}, "recycler")
  if not steps then return nil, a, waiting end
  s.sort_tries = (s.sort_tries or 0) + 1
  return nil, {kind = "steps", describe = "setting up the sorting cell near home", args = {steps = steps}, spot = o}
end

-- The inserters' filters (whitelist: the one product; blacklist: what has a place of its own), set when they differ.
local function cell_filters(e, o, R, item, step)
  local inserter = prototypes.item[R.sort.inserter].place_result.name
  local want = {i_g = {"whitelist", GEAR}, i_l = {"whitelist", step.from}, i_o = {"blacklist", GEAR, step.from},
    i_c = {"whitelist", item}, i_o2 = {"blacklist", item}}
  for key, w in pairs(want) do
    local ins = entity_at(e, o, key, inserter)
    if ins then
      local ok = ins.use_filters and ins.inserter_filter_mode == w[1]
      for i = 2, #w do ok = ok and ins.get_filter(i - 1) == w[i] end
      if not ok then
        ins.use_filters = true
        ins.inserter_filter_mode = w[1]
        for i = 2, #w do ins.set_filter(i - 1, w[i]) end
      end
    end
  end
end

-- What the cell holds now: scrap waiting, gears and copper plates in their chests.
local function cell_counts(e, o, R, item, chest)
  local function count(key, name)
    local x = entity_at(e, o, key, chest)
    return x and x.get_item_count(name) or 0
  end
  if R.sci then return count("s", "scrap"), count("b", GEAR), count("p", item) end
  return count("s", "scrap"), count("g", GEAR), count("c2", item)
end

-- Overflow chests nearly full are emptied into the engineer's inventory (a full one would stop the recycler).
local function cell_tend(c, o, chest, R)
  local rec, h = c.rec, c.h
  local e = rec.entity
  local takes
  -- (With an assembler the buffer holds the gears it doesn't use.)
  for _, key in ipairs(R.sci and {"o", "o2", "b"} or {"o", "o2"}) do
    local x = entity_at(e, o, key, chest)
    local inv = x and x.get_inventory(defines.inventory.chest)
    if inv and inv.count_empty_stacks() <= 2 then
      takes = takes or {}
      for _, it in ipairs(inv.get_contents()) do
        local room = e.get_main_inventory().get_insertable_count(it.name)
        if room > 0 then takes[#takes + 1] = h.take(x, it.name, math.min(it.count, room)) end
      end
      if #takes == 0 then return nil, "the sorting cell's overflow chest is full and I can't carry more" end
    end
  end
  if takes then return h.route(rec, takes, "emptying the sorting cell's overflow chest") end
end

local function sort_step(c, goal, step)
  local R, rec, h = goal.recycle, c.rec, c.h
  local e = rec.entity
  local o, action, why, code = cell_build(c, R, step)
  if not o then return action, why, code end
  local chest = prototypes.item[R.chest].place_result.name
  -- (The filters' product is the copper plate, the goal's item or, for packs, what the packs are made of.)
  cell_filters(e, o, R, step.item, step)
  R.at, R.site = cell_pos(o, R.sci and "p" or "c2"), o
  local scrap, gears, plates = cell_counts(e, o, R, goal.item, chest)
  R.gears = math.max(R.gears or 0, gears)
  action, why = cell_tend(c, o, chest, R)
  if action or why then return action, why end
  if R.drilled then
    -- (The drill fills the chest by itself, on the same lightning: nothing is carried; it waits for power at night's end.)
    R.t0 = R.t0 or game.tick
    return nil, "sorting: " .. scrap .. " scrap in the chest (a drill mines it, no hand-carrying), " .. gears .. " gears and " .. plates .. " " .. goal.item ..
      (R.sci and " made so far" or " so far")
  end
  if scrap < M.SCRAP_LOW then
    local carried = e.get_item_count("scrap")
    local from = entity_at(e, o, "s", chest)
    if carried >= M.SCRAP_LOW then
      R.t0 = R.t0 or game.tick
      R.hand_fed = (R.hand_fed or 0) + carried
      return h.route(rec, {h.insert(from, "scrap", carried)}, "feeding scrap to the sorting cell")
    end
    if not h.minable_near(rec, "scrap") then return nil, "waiting: no scrap within reach to feed the sorting cell" end
    return h.mine_near(rec, "scrap", M.SCRAP_BATCH - carried)
  end
  return nil, "sorting: " .. scrap .. " scrap waiting, " .. gears .. " gears and " .. plates .. " " .. goal.item .. (R.sci and " made so far" or " so far")
end

-- The technology unlocking `recipe` (the first by name that isn't researched yet), or nil.
local function unlocking_tech(force, recipe)
  for _, name in ipairs(util.unlockers(recipe)) do
    local tech = force.technologies[name]
    if not tech.researched then return tech end
  end
end

-- `tech`, or the first unresearched technology below it that can be done now (its prerequisites researched).
local function ready_tech(tech, depth)
  if depth > 8 then return tech end
  local names = sorted.keys(tech.prerequisites)
  for _, name in ipairs(names) do
    local pre = tech.prerequisites[name]
    if not pre.researched then return ready_tech(pre, depth + 1) end
  end
  return tech
end

-- A red science goal's prerequisites: while the recipes its cell needs (the recycler, the plain inserter, the pack, the
-- assembler) aren't unlocked, the goal runs keep-busy's own recycle steps for the technologies that unlock them
-- (mine the vault for `recycling`, recycle processing units into the circuits that trigger `electronics`, the lab, the
-- hand-fed lab for `automation`): the same hand-fed recycler site. Returns the next action, or nil and what it waits for;
-- false when nothing is missing (the cell is next).
local function prerequisite(c, goal, goals)
  local R, rec, h = goal.recycle, c.rec, c.h
  local e = rec.entity
  local list = {}
  for _, name in ipairs({"recycler", R.sort.inserter, R.sci.recipe, R.sci.machine}) do
    local r = e.force.recipes[name]
    local tech = r and not r.enabled and unlocking_tech(e.force, name)
    if tech then list[#list + 1] = tech end
  end
  if #list == 0 then return false end
  local tech = ready_tech(list[1], 0)
  local label = "(" .. goal.id .. ", needs " .. tech.name .. ") "
  local trigger = tech.prototype.research_trigger
  local a, why
  local item = trigger and trigger.type == "craft-item" and (type(trigger.item) == "table" and trigger.item.name or trigger.item)
  local route = item and reach.recycle_for(c.ctx, item)
  local function by_executor()
    -- (A trigger the executor does: mine the vault, craft what hand-recycled scrap, mining and crafting give.)
    local code
    a, why, code = h.unlock_advance(rec, c.w, tech, h)
    if code and not a then goals.block(rec, goal, "NEEDS_RECYCLER", "I can't do " .. tech.name .. " by myself here: " .. tostring(why)) end
  end
  if trigger and trigger.type ~= "craft-item" then
    by_executor()
  else
    -- (What only a recycler gives, a craft whose ingredients do, or a lab technology: the hand-fed recycler site's steps.)
    local unit = tech.research_unit_ingredients[1]
    local want = item or (unit and unit.name)
    local step = route or (want and reach.recycle_for(c.ctx, want))
    local cant, code
    a, why, cant, code = M.advance(rec, c.w, {tech = tech.name, recycle = step or {}}, h, h.unlock_advance)
    if code and not trigger then
      goals.block(rec, goal, code, "I can't do " .. tech.name .. " by myself here: " .. cant)
    elseif not a and not why then
      if trigger then by_executor() else
        goals.block(rec, goal, "NEEDS_RECYCLER", "I can't do " .. tech.name .. " by myself here (" .. tostring(want) .. " needs a recycler step I can't run)")
      end
    end
    if not a and not why and goal.status ~= "ACTIVE" then return nil end
  end
  if not a and goal.status ~= "ACTIVE" then return nil end
  if a then a.describe = label .. tostring(a.describe or "working") return a end
  return nil, label .. tostring(why or "waiting")
end

-- A recycle goal's next job (cells' decide_goal): the recycler site with the goal's chest built, the recycler
-- fed by hand, its products carried into the chest. The goal's chest count is what goals.evaluate reads.
-- `goals` is passed in (goals.lua requires this file). Returns an action, or nil and what it waits for.
function M.goal_step(rec, w, goal, h, goals)
  local R, e = goal.recycle, rec.entity
  local c = {rec = rec, w = w, h = h, ctx = reach.context(e.force, e.surface, h.search_center(rec), {fluids = true})}
  if R.sci then
    local a, why = prerequisite(c, goal, goals)
    if a ~= false then return a, why end
  end
  -- (A red science goal's recycler item is the copper plate its packs are made of.)
  local want = R.sci and "copper-plate" or goal.item
  local route = reach.recycle_for(c.ctx, want)
  if not (route and route.item == want) or route.blocker then
    goals.block(rec, goal, "NEEDS_RECYCLER", want .. " no longer comes out of a recycler I can run here" .. (route and route.blocker and (": " .. route.blocker) or ""))
    return nil
  end
  local step = copies.shallow(route)
  step.chest = R.chest
  if R.sort then
    local acc = e.force.recipes.accumulator
    if acc and acc.enabled then step.accumulator = "accumulator" end
    -- (The chest was chosen when the goal was added, maybe before what it takes was researched: chosen again until the cell stands.)
    if not R.at then R.chest = goals.cell_kit(e.force, false, c.ctx).chest end
    step.chest = R.chest
  end
  local action, why, code
  if R.sort then action, why, code = sort_step(c, goal, step)
  else action, why, code = recycle(c, {item = goal.item, n = math.max(R.count - R.collected, 1), route = step, goal = R}) end
  -- (A site that can't be built is not waited for.)
  if code and not action then goals.block(rec, goal, code, why) end
  return action, why
end

-- The next job toward `intent` (a recycle intent), or nil and what it waits for; nil, nil when the engineer
-- can't do it here (the owner is asked: milestones.recycle_step). `h`: autopilot's helpers; `unlock`:
-- unlock.advance for the trigger's own craft.
function M.advance(rec, w, intent, h, unlock)
  local e = rec.entity
  local tech = e.force.technologies[intent.tech]
  if not tech or tech.researched or intent.recycle.blocker then return nil end
  local c = {rec = rec, w = w, h = h, ctx = reach.context(e.force, e.surface, h.search_center(rec), {fluids = true})}
  local trigger = tech.prototype.research_trigger
  if trigger then
    if trigger.type ~= "craft-item" then return nil end
    local item = type(trigger.item) == "table" and trigger.item.name or trigger.item
    local count = trigger.count or 1
    -- (The item itself only a recycler gives: its production there is what the game counts.)
    local route = reach.recycle_for(c.ctx, item)
    if route and route.item == item then return recycle(c, {item = item, n = count, route = route}) end
    local recipe = e.force.recipes[item]
    if not (recipe and recipe.enabled) then return nil end
    local list = {}
    for _, i in ipairs(recipe.ingredients) do list[#list + 1] = {i.name, i.amount * count} end
    local action, why, held = hold(c, list)
    if not held then return action, why end
    local a, waiting, code = unlock(rec, w, tech, h)
    if code then return nil end
    return a, waiting
  end
  -- A small lab technology: its packs made by hand and put into a lab on the recycler's pole.
  if tech.research_unit_count > M.HAND_UNITS then return nil end
  if e.crafting_queue_size > 0 then return nil, "hand-crafting for the lab" end
  -- (A copy: the intent is in storage. A lab runs for minutes, so the accumulator is got first.)
  local step = {}
  for k, v in pairs(intent.recycle) do step[k] = v end
  local acc = e.force.recipes.accumulator
  if acc and acc.enabled then step.accumulator = "accumulator" end
  local tile, action, why, code = build(c, step)
  if code then return nil, nil, why, code end
  if not tile then return answer(action, why) end
  if step.accumulator and e.surface.count_entities_filtered{type = "accumulator", position = at(tile, "accumulator"), radius = 0.3, limit = 1} == 0 then
    local a, waiting, held = hold(c, {{step.accumulator, 1}})
    if a or waiting then return a, waiting end
    if held then
      tile, action, why, code = build(c, step)
      if code then return nil, nil, why, code end
      if not tile then return answer(action, why) end
    end
  end
  if e.surface.count_entities_filtered{type = "lab", position = at(tile, "lab"), radius = 0.3, limit = 1} == 0 then
    local a, waiting, held = hold(c, {{"lab", 1}})
    if not held then return a, waiting end
    tile, action, why, code = build(c, step, "lab")
    if code then return nil, nil, why, code end
    if not tile then return answer(action, why) end
  end
  local lab = e.surface.find_entities_filtered{type = "lab", position = at(tile, "lab"), radius = 0.3}[1]
  if not lab or (rec.built or {})[lab.unit_number] ~= lab then return nil end
  if not e.force.current_research then e.force.add_research(tech.name) end
  if e.force.current_research and e.force.current_research.name ~= tech.name then return nil, "waiting: " .. e.force.current_research.name .. " is being researched" end
  local left = math.ceil(tech.research_unit_count * (1 - (e.force.current_research and e.force.research_progress or 0)))
  local steps, list = {}, {}
  for _, i in ipairs(tech.research_unit_ingredients) do
    local short = left * i.amount - lab.get_item_count(i.name)
    if short > 0 and e.get_item_count(i.name) >= short then steps[#steps + 1] = h.insert(lab, i.name, short)
    elseif short > 0 then list[#list + 1] = {i.name, short} end
  end
  if #list > 0 then
    local a, waiting, held = hold(c, list)
    if not held then return a, waiting end
  end
  if #steps > 0 then return h.route(rec, steps, "putting science into the lab") end
  return nil, lab.energy > 0 and ("researching " .. tech.name) or ("waiting for the " .. intent.recycle.power .. " to power the lab")
end

return M
