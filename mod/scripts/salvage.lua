-- Keep-busy's recycle step carried out (milestones' `recycle` intent; reach.recycle_for): one recycler fed by
-- hand in batches, like the hand furnace, on one pole and one power source (Fulgora: a lightning rod, which
-- keeps it running about 6% of the time at 180 kW, only at night: enough for these few items; with one
-- accumulator 22%, a second rod hardly adds), an accumulator beside them once one can be crafted, and for a
-- small lab technology the accumulator first and a lab on the same pole. What's missing
-- is got on the way: hand-recycled scrap, hand-mined ruins, hand smelting, hand crafting.
-- The site is rec.auto.salvage[surface] (the pole's tile); it's found again from the engineer's own recycler.
--
-- Module state: `SCRAP`, built once per load from prototypes only, in name order (as reach's tables).
local util = require("scripts.util")
local reach = require("scripts.reach")
local site = require("scripts.site")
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
    local names = {}
    for name in pairs(prototypes.recipe) do names[#names + 1] = name end
    table.sort(names)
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
  for unit, entity in pairs(rec.built or {}) do
    if entity.valid and entity.name == name and entity.surface == rec.entity.surface and (not id or unit < id) then best, id = entity, unit end
  end
  return best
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
      if a.left_top.x < area.right_bottom.x and area.left_top.x < a.right_bottom.x
          and a.left_top.y < area.right_bottom.y and area.left_top.y < a.right_bottom.y then return false end
    end
    if e.surface.count_entities_filtered{area = area, type = "resource", limit = 1} > 0 then return false end
    for _, key in ipairs({"pole", "machine", "power", "accumulator", "lab", "chest"}) do
      local p = parts[key]
      if p then
        local q = at(t, key)
        if not (util.can_build(e.surface, e.force, p.entity, q, 0) 
            and (not site.needs_heat(e.surface, prototypes.entity[p.entity]) or site.warm(e.surface, p.entity, q, 0))) then return false end
      end
    end
    return true
  end
  local old = s.salvage[e.surface.name]
  if old and (e.surface.count_entities_filtered{name = parts.pole.entity, position = at(old, "pole"), radius = 0.3} > 0 or fits(old)) then return old end
  -- (No room found: not looked for again at once, it checks every spot near home.)
  if game.tick < (s.salvage_none or 0) then return nil end
  local home = h.search_center(rec)
  for _, o in ipairs(h.offsets()) do
    local t = {x = math.floor(home.x) + o[1], y = math.floor(home.y) + o[2]}
    if fits(t) then s.salvage[e.surface.name] = t; return t end
  end
  s.salvage_none = game.tick + 3600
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
-- once it all stands; else nil, the action, why; all nil when it can't be built here.
local function build(c, step, lab)
  local rec, h = c.rec, c.h
  local e = rec.entity
  local parts = {pole = part(step.pole), machine = part(step.machine), power = part(step.power),
    accumulator = part(step.accumulator), lab = part(lab or "lab"), chest = part(step.chest)}
  if not (parts.pole and parts.machine and parts.power) then return nil end
  local tile = find_site(c, parts)
  if not tile then return nil end
  local function standing(key) return e.surface.count_entities_filtered{name = parts[key].entity, position = at(tile, key), radius = 0.3} > 0 end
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
  if todo.leaf or (s.salvage_tries or 0) >= M.TRIES then return nil end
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
  local tile, action, why = build(c, step)
  if not tile then return answer(action, why) end
  local r = e.surface.find_entities_filtered{name = prototypes.item[step.machine].place_result.name, position = at(tile, "machine"), radius = 0.3}[1]
  if not r or (rec.built or {})[r.unit_number] ~= r then return nil end
  local out, input = r.get_output_inventory(), r.get_inventory(defines.inventory.crafter_input)
  local busy = not input.is_empty() or r.is_crafting()
  if leaf.goal then
    -- (A goal's: where its chest stands, for it to count what's collected.)
    leaf.goal.at, leaf.goal.site = at(tile, "chest"), tile
  end
  if not out.is_empty() and (not busy or out.get_item_count(leaf.item) >= leaf.n) then
    -- (A goal's products go on into its chest, in that order: route() would sort the visits by distance.)
    local chest = leaf.goal and e.surface.find_entities_filtered{name = prototypes.item[step.chest].place_result.name, position = at(tile, "chest"), radius = 0.3}[1]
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

-- A recycle goal's next job (cells' decide_goal): the recycler site with the goal's chest built, the recycler
-- fed by hand, its products carried into the chest. The goal's chest count is what goals.evaluate reads.
-- `goals` is passed in (goals.lua requires this file). Returns an action, or nil and what it waits for.
function M.goal_step(rec, w, goal, h, goals)
  local R, e = goal.recycle, rec.entity
  local c = {rec = rec, w = w, h = h, ctx = reach.context(e.force, e.surface, h.search_center(rec), {fluids = true})}
  local route = reach.recycle_for(c.ctx, goal.item)
  if not (route and route.item == goal.item) or route.blocker then
    goals.block(rec, goal, "NEEDS_RECYCLER", goal.item .. " no longer comes out of a recycler I can run here" .. (route and route.blocker and (": " .. route.blocker) or ""))
    return nil
  end
  local step = {}
  for k, v in pairs(route) do step[k] = v end
  step.chest = R.chest
  return recycle(c, {item = goal.item, n = math.max(R.count - R.collected, 1), route = step, goal = R})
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
  local tile, action, why = build(c, step)
  if not tile then return answer(action, why) end
  if step.accumulator and e.surface.count_entities_filtered{type = "accumulator", position = at(tile, "accumulator"), radius = 0.3} == 0 then
    local a, waiting, held = hold(c, {{step.accumulator, 1}})
    if a or waiting then return a, waiting end
    if held then
      tile, action, why = build(c, step)
      if not tile then return answer(action, why) end
    end
  end
  if e.surface.count_entities_filtered{type = "lab", position = at(tile, "lab"), radius = 0.3} == 0 then
    local a, waiting, held = hold(c, {{"lab", 1}})
    if not held then return a, waiting end
    tile, action, why = build(c, step, "lab")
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
