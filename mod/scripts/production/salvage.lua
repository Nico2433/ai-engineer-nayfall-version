-- Keep-busy's recycle step carried out (milestones' `recycle` intent; reach.recycle_for): one recycler fed by
-- hand in batches, like the hand furnace, on one pole and one power source (Fulgora: a lightning rod, which
-- keeps it running about 6% of the time at 180 kW, only at night: enough for these few items; with one
-- accumulator 22%, a second rod hardly adds), an accumulator beside them once one can be crafted, and for a
-- small lab technology the accumulator first and a lab on the same pole. What's missing
-- is got on the way: hand-recycled scrap, hand-mined ruins, hand smelting, hand crafting.
-- The site is rec.auto.salvage[surface] (the pole's tile); it's found again from the engineer's own recycler.
--
-- Module state: `SCRAP`, built once per load from prototypes only, in name order (as reach's tables).
local research_own = require("scripts.production.research_own")
local labs = require("scripts.core.labs")
local techs = require("scripts.knowledge.tech")
local util = require("scripts.core.util")
local ledger = require("scripts.production.parts")
local smelter = require("scripts.core.smelter")
local crafts = require("scripts.job.crafts")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local poles = require("scripts.knowledge.poles")
local copies = require("scripts.core.copy")
local locate = require("scripts.core.where")
local reach = require("scripts.knowledge.reach")
local by_type = require("scripts.core.built")
local goal_kinds = require("scripts.production.goal_kinds")
local goal_parts = require("scripts.production.parts")
local M = {}

M.BATCH = 50      -- hand-recycled at a time
M.FEED = 10       -- put into the recycler at a time, at most
M.HAND_UNITS = require("scripts.auto.milestones").HAND_UNITS -- (units: bigger lab technologies are asked for)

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
    if handcraft.can(e, r) then return r end
  end
end

-- What it takes to hold `n` more of `item`, added to `todo` (the first of each kind is done first):
-- salvage (hand-recycle scrap), mine, leaf (only a recycler gives it), smelt, crafts (in order), stuck.
local function walk(c, item, n, depth)
  local e, todo = c.rec.entity, c.todo
  handcraft.expand(e, {{item, n}}, {avail = todo.avail, crafts = todo.crafts, at = depth, leaf = function(name, short, at)
    if at > 6 then todo.stuck = todo.stuck or name; return true end
    local scrap = scrap_recipe(e, name)
    if scrap then todo.salvage = todo.salvage or scrap; return true end
    if c.h.minable_near(c.rec, name) then todo.mine = todo.mine or {name, short}; return true end
    local route = reach.recycle_for(c.ctx, name)
    if route and route.item == name then todo.leaf = todo.leaf or {item = name, n = short, route = route}; return true end
    local recipe = handcraft.named(e, name)
    if handcraft.can(e, recipe) and handcraft.sure(recipe, name) > 0 then return false end
    local smelt = c.h.smelt_recipe(c.rec, name, 0, true)
    if smelt then
      walk(c, c.h.fuel_item(e), 2, at + 1)
      walk(c, smelt.ingredients[1].name, smelt.ingredients[1].amount * short, at + 1)
      -- (The furnace hand smelting uses, autopilot's: the engineer's own stone furnace wherever that one crafts it.)
      local furnace = c.h.hand_machine(c.rec, smelt.prototype)
      if furnace and e.surface.count_entities_filtered{name = furnace, force = e.force, position = c.h.search_center(c.rec), radius = 64, limit = 1} == 0 then
        walk(c, prototypes.entity[furnace].items_to_place_this[1].name, 1, at + 1)
      end
      todo.smelt = todo.smelt or {name, short}
      return true
    end
    todo.stuck = todo.stuck or name
    return true
  end})
end

local function new_todo(c) c.todo = {avail = {}, crafts = {}} return c.todo end

-- The next move for `todo` short of its recycler leaf: an action, or why it waits; false when there's
-- nothing left to get (only the leaf, if any); nil, nil when it can't be got.
local function get(c)
  local rec, h, todo = c.rec, c.h, c.todo
  local e = rec.entity
  if todo.stuck then return nil end
  if crafts.busy(rec) and (todo.salvage or #todo.crafts > 0) then return nil, "hand-crafting for the recycler" end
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

-- `avoid` (claims) without the box of the site that is being looked at again: its own ground is no one else's.
local function others(avoid, own_box)
  if not own_box then return avoid end
  local out = {}
  for _, a in ipairs(avoid) do
    if not (a.left_top.x == own_box.left_top.x and a.left_top.y == own_box.left_top.y
        and a.right_bottom.x == own_box.right_bottom.x and a.right_bottom.y == own_box.right_bottom.y) then
      out[#out + 1] = a
    end
  end
  return out
end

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
  local of = prototypes.entity[name]
  for unit, entity in pairs(of and by_type.of(rec, of.type) or {}) do
    if entity.valid and entity.name == name and (not id or unit < id)
        and not in_cell(entity) then
      best, id = entity, unit
    end
  end
  -- (Else one the owner or the engineer's own hand placed near home that isn't in its records: used as it stands, never built over.)
  if not best then
    local home = locate.home(rec)
    for _, entity in ipairs(rec.entity.surface.find_entities_filtered{name = name, force = rec.entity.force, position = home, radius = 64}) do
      if not in_cell(entity) and (not id or entity.unit_number < id) and util.may_work(rec, entity) then
        best, id = entity, entity.unit_number
      end
    end
  end
  return best
end

-- Who counts the place jobs that didn't get a site up: the goal being decided, else keep-busy's own state `s`.
local function holder(rec, s)
  local goal = rec.deciding_goal
  return goal and goal.recycle or s
end

-- `step` with the pole for these plans: one tile (both have just that for it), supplying at least what they were drawn
-- for, and by what is held.
local function with_pole(rec, step)
  local chosen = poles.choose(poles.usable(rec.entity, rec), "cover", {w = 1, h = 1, max_w = 1, max_h = 1, min_supply = 2.5})
  if not chosen then return step end
  local out = copies.shallow(step)
  out.pole = chosen.cover.item
  return out
end

-- Why `parts` ({entity}, `at(part)`: its offsets in the plan) can't all stand: two of them take the same tiles.
local function clash(parts, at)
  local boxes = {}
  for _, p in ipairs(parts) do
    local proto = prototypes.entity[p.entity]
    local x, y = at(p)
    local box = geometry.box(x - proto.tile_width / 2, y - proto.tile_height / 2, x + proto.tile_width / 2, y + proto.tile_height / 2)
    for _, other in ipairs(boxes) do
      -- (A margin: a 2-wide building on a tile's centre only reaches half into the next.)
      if geometry.overlaps(box, other.box, 0.1) then return "the " .. p.entity .. " and the " .. other.entity .. " don't fit side by side in this plan" end
    end
    boxes[#boxes + 1] = {box = box, entity = p.entity}
  end
end

-- Whether the tile at `p` is on none of `avoid`: only then does something standing there stand for a site of one's own.
local function unclaimed(avoid, p)
  local tile = geometry.box(p.x - 0.4, p.y - 0.4, p.x + 0.4, p.y + 0.4)
  for _, a in ipairs(avoid) do
    if geometry.overlaps(a, tile) then return false end
  end
  return true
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
  local before = s.salvage[e.surface.name]
  local avoid = others(h.keep_out(rec), before and before.box)
  local standing = own(rec, parts.machine.entity)
  if standing and unclaimed(avoid, standing.position) then
    local t = {x = standing.position.x - AT.machine[1], y = standing.position.y - AT.machine[2]}
    s.salvage[e.surface.name] = t
    return t
  end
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
  if old and (goal_parts.stands_at(e.surface, e.force, parts.pole.entity, at(old, "pole"), nil, 0.3) and unclaimed(avoid, at(old, "pole")) or fits(old)) then return old end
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
  step = with_pole(rec, step)
  local parts = {pole = part(step.pole), machine = part(step.machine), power = part(step.power),
    accumulator = part(step.accumulator), lab = part(lab or "lab"), chest = part(step.chest)}
  if not (parts.pole and parts.machine and parts.power) then return nil, nil, "there's no pole, recycler or power source to set up", "NO_PLACEMENT" end
  local planned = {}
  for _, key in ipairs({"pole", "power", "machine", "chest", "accumulator", "lab"}) do
    if parts[key] and (key ~= "lab" or lab) then planned[#planned + 1] = {key = key, entity = parts[key].entity} end
  end
  local why_not = clash(planned, function(p) return AT[p.key][1], AT[p.key][2] end)
  if why_not then return nil, nil, why_not, "NO_PLACEMENT" end
  local tile, looking = find_site(c, parts)
  if looking then return nil, nil, "planning the recycler's site" end
  if not tile then return nil, nil, "no room near home for the recycler, its pole and its power", "NO_PLACEMENT" end
  -- (The site's ground, held from here on for every other search: production/claims.lua.)
  tile.box, tile.parts = geometry.box(tile.x - 2, tile.y - 4, tile.x + 3, tile.y + 4), {}
  for _, key in ipairs({"pole", "power", "machine", "chest", "accumulator", "lab"}) do
    local p = parts[key]
    if p then
      local q = at(tile, key)
      tile.parts[#tile.parts + 1] = {x = q.x, y = q.y, name = p.entity}
    end
  end
  -- (An unlock step of keep-busy's has no goal to say the site is in use: claims.lua asks how lately it looked.)
  if not rec.deciding_goal then tile.used = game.tick end
  local function gone(key) return rec.deciding_goal ~= nil and goal_parts.removed_at(rec.deciding_goal, at(tile, key)) end
  -- (Pole, power source and accumulator: any near the recycler stands for them, a hand-placed one is used, not built over.)
  local near = {power = true, accumulator = true}
  local function standing(key)
    if goal_parts.stands_at(e.surface, e.force, parts[key].entity, at(tile, key), nil, 0.3) then return true end
    -- (A pole stands for the site's when it supplies the recycler.)
    if key == "pole" then
      local body = geometry.footprint(prototypes.entity[parts.machine.entity], at(tile, "machine"), 0, 0)
      return poles.supplier(e.surface, e.force, body) ~= nil
    end
    if near[key] then
      return e.surface.count_entities_filtered{position = at(tile, "machine"), radius = 5, force = e.force,
        type = prototypes.entity[parts[key].entity].type, limit = 1} > 0
    end
    return false
  end
  local places, todo = {}, new_todo(c)
  for _, key in ipairs({"pole", "power", "machine", "chest", "lab"}) do
    if parts[key] and (key ~= "lab" or lab) and not gone(key) and not standing(key) then
      walk(c, parts[key].item, 1, 0)
      places[#places + 1] = {parts[key].item, {position = at(tile, key)}}
    end
  end
  -- (An accumulator only once it takes nothing more to get: three times the running time.)
  local acc = parts.accumulator
  if acc and #places == 0 and not gone("accumulator") and not standing("accumulator") and (e.get_item_count(acc.item) > 0 or handcraft.count(e, acc.item) > 0) then
    walk(c, acc.item, 1, 0)
    places[#places + 1] = {acc.item, {position = at(tile, "accumulator")}}
  end
  local s = h.state(rec)
  local counter = holder(rec, s)
  if #places == 0 then counter.site_tries = nil return tile end
  if todo.leaf then return nil, nil, "a part of the recycler's site needs " .. todo.leaf.item .. ", which only a recycler gives here", "NO_MATERIAL" end
  if (counter.site_tries or 0) >= M.TRIES then return nil, nil, "the recycler's site couldn't be placed after " .. M.TRIES .. " tries", "NO_PLACEMENT" end
  local action, why = get(c)
  if action ~= false then return nil, action, why end
  local a, waiting, steps = h.place_all(rec, c.w, places, {}, "recycler")
  if not steps then return nil, a, waiting end
  if #steps == 0 then return tile end
  return nil, {kind = "steps", describe = "setting up the recycler near home", args = {steps = steps}, spot = tile, tries = true}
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
  local r = goal_parts.stands_at(e.surface, e.force, prototypes.item[step.machine].place_result.name, at(tile, "machine"), nil, 0.3)
  if not r or r.force ~= e.force then return nil end
  local out = r.get_output_inventory()
  local busy = smelter.holding(r)
  if leaf.goal then
    -- (A goal's: where its chest stands, for it to count what's collected.)
    leaf.goal.at, leaf.goal.site = at(tile, "chest"), tile
  end
  if not out.is_empty() and (not busy or r.status == defines.entity_status.full_output or out.get_item_count(leaf.item) >= leaf.n) then
    -- (A goal's products go on into its chest, in that order: route() would sort the visits by distance.)
    local chest = leaf.goal and goal_parts.stands_at(e.surface, e.force, prototypes.item[step.chest].place_result.name, at(tile, "chest"), nil, 0.3)
    local n = out.get_item_count(leaf.item)
    if chest and n > 0 then
      return {kind = "steps", args = {steps = {h.take(r).step, h.insert(chest, leaf.item, n).step}}, describe = "collecting " .. leaf.item .. " into the goal's chest"}
    end
    return h.route(rec, {h.take(r)}, "emptying the recycler")
  end
  if busy then
    local stuck = smelter.stalled(r)
    if stuck then return nil, "waiting: the " .. step.machine .. " holds a craft and " .. stuck end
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

local shared = {walk = walk, scrap_recipe = scrap_recipe, scrap = function() return SCRAP end, new_todo = new_todo, get = get, WALK = WALK,
  walk_cursor = walk_cursor, recycle = recycle, others = others, unclaimed = unclaimed, holder = holder, with_pole = with_pole, clash = clash}
-- The sorting cell (salvage_sort.lua), handed what it shares with the single recycler.
require("scripts.production.salvage_sort").init(M, shared)
local sort_step = shared.sort_step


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
    -- (The machines and the sorter are items, the science one a recipe already.)
    local r = name == R.sci.recipe and e.force.recipes[name] or handcraft.item_recipe(e.force, name)
    local tech = r and not r.enabled and techs.opening(e.force, r.name)
    if tech then list[#list + 1] = tech end
  end
  if #list == 0 then return false end
  local tech = techs.first(list[1])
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
    if not R.at then R.chest = goals.cell_kit(e.force, false, c.ctx, nil, function(n) return e.get_item_count(n) > 0 end, true).chest end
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
    local recipe = handcraft.enabled_for(e.force, item)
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
  if crafts.busy(rec) then return nil, "hand-crafting for the lab" end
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
  research_own.queue(rec, e.force.technologies[tech.name])
  if e.force.current_research and e.force.current_research.name ~= tech.name then return nil, "waiting: " .. e.force.current_research.name .. " is being researched" end
  local left = math.ceil(tech.research_unit_count * (1 - (e.force.current_research and e.force.research_progress or 0)))
  local steps, list = {}, {}
  for _, i in ipairs(tech.research_unit_ingredients) do
    local short = labs.packs(e.force, left, i.amount, labs.drain(lab.prototype)) - lab.get_item_count(i.name)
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

-- (Kept in the ledger from when it has its place: something of it stands there.)
goal_kinds.add("recycle", {
  unsupplied = true, tells_fed = true, keeps_output = true, measures_itself = true,
  holds = function(goal) return goal.recycle.at end,
  -- (The hand-fed recycler and the goal's chest.)
  decide = function(rec, w, goal, h, _, goals)
    goals.evaluate(rec, goal)
    if goal.status ~= "ACTIVE" then return nil end
    local action, why = M.goal_step(rec, w, goal, h, goals)
    if action then action.info = {goal_id = goal.id, origin = goal.origin, label = "recycling", tries = action.tries} end
    return action, why
  end,
  measure = function(rec, goal, goals)
    -- What its chest holds (never less than it held before: someone taking from it doesn't undo the collecting).
    local R = goal.recycle
    local surface = game.surfaces[goal.surface]
    local chest = R.at and surface and surface.valid and goal_parts.stands_at(surface, nil, prototypes.item[R.chest].place_result.name, R.at, nil, 0.3)
    if chest then
      R.reach = R.reach or {total = R.collected, last = R.collected}
      R.collected = goals.arrived(R.reach, chest.get_item_count(goal.item))
    end
    local build, verify = goal.tasks[1], goal.tasks[2]
    build.status = R.at and "COMPLETE" or "AVAILABLE"
    verify.measured = R.collected
    verify.status = R.collected >= R.count and "COMPLETE" or (R.at and "VERIFYING" or "BLOCKED")
    if goal.status == "ACTIVE" and verify.status == "COMPLETE" and R.sort then
      local minutes = math.max((game.tick - (R.t0 or goal.created)) / 3600, 1 / 60)
      goals.finish(rec, goal, "COMPLETE", goal.item .. ": " .. R.collected .. (R.sci and " made from scrap-sorted copper plates and gears into a " or " sorted out of scrap into a ") ..
        R.chest .. " in " .. string.format("%.1f", minutes) .. " game minutes (" .. string.format("%.2f", R.collected / minutes) .. "/min while it ran, " ..
        (R.gears or 0) .. " gears " .. (R.sci and "in the buffer" or "sorted into their chest too") .. "); " .. (R.drilled and ("a scrap drill on the cell's own lightning filled its input chest (" .. (R.hand_fed or 0) .. " scrap carried by hand), and the cell's ")
        or "the engineer brought the scrap by hand, the cell's ") ..
        (R.sci and "recyclers, assembler " or "recyclers ") .. "and filtered inserters did the rest, powered by lightning, which runs the machines only part of the day")
    elseif goal.status == "ACTIVE" and verify.status == "COMPLETE" then
      goals.finish(rec, goal, "COMPLETE", goal.item .. ": " .. R.collected .. " collected by hand-fed recycling into a " .. R.chest ..
        " (the engineer fed " .. R.from .. " into its " .. R.machine .. " and carried the products; not an automated line, no rate measured)")
    end
  end,
  view = function(goal, d)
    -- Collected by hand, counted: never a measured rate.
    local R = goal.recycle
    local sorts = (R.sci and ("copper plates that an assembler makes " .. goal.item .. " from") or (goal.item .. " chests"))
    d.fed = R.sort and (R.drilled
        and ("by a sorting cell: a scrap drill drops into the input chest, recyclers and filtered inserters sort it into gears and " .. sorts ..
          "; nothing is carried by hand (the engineer only empties the overflow chests), all of it on lightning power")
        or ("by a sorting cell: the engineer brings scrap by hand into its chest, recyclers and filtered inserters sort it into gears and " .. sorts ..
          "; the scrap is not an automated feed" .. (R.drill_wait and (" (" .. R.drill_wait .. ")") or
            (R.expect_drill and "" or " (no scrap drill: electric-mining-drill isn't available here yet, or no scrap patch is near; a cell built after it is, on a patch's edge, gets one)"))))
      or ("by hand-fed recycling (the engineer feeds " .. R.from .. " into its " .. R.machine .. " and carries the " .. goal.item ..
      " to a " .. R.chest .. "); not an automated line")
    d.gears = R.sort and (R.gears or 0) or nil
    d.collected, d.target_count = R.collected, R.count
  end,
  task = function(t)
    if t.kind == "VERIFY" then return "collect " .. t.target .. " into the chest by hand-fed recycling" .. (t.measured and (", " .. t.measured .. " so far") or "") end
    local done = t.status == "COMPLETE" and ", done" or ""
    if t.executor == "recycle" then return "set up a " .. tostring(t.machine) .. " with its power and a chest, fed by hand" .. done end
    return "set up a sorting cell (two " .. tostring(t.machine) .. "s, filtered inserters, chests, lightning power" .. (t.sci and ", an assembler" or "") .. ")" .. done
  end,
})

return M
