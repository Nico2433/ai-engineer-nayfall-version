-- Hanging a block from a standing bus, from the request to the last tap (docs/plans/bus-blocks.md, sections 4 and 8). One
-- engineer each, everything in the save: read the bus, what its lines have left (bus_budget), the block (block_plan,
-- block_shape), a site (block_site), ghosts the engineer builds by hand (the job `ghosts`; robots take what they can), then
-- the taps. A step a tick.
--
-- The taps go in last and all in one tick: every line the block takes is tapped, or none is. So no death, save or failure can
-- leave a line half done. What each step undoes to is written to the block first, and run back when one of them fails.
local util = require("scripts.core.util")
local where = require("scripts.core.where")
local sorted = require("scripts.core.sorted")
local frame = require("scripts.core.frame")
local geometry = require("scripts.core.geometry")
local bus_read = require("scripts.production.bus_read")
local bus_find = require("scripts.production.bus_find")
local bus_taps = require("scripts.production.bus_taps")
local bus_budget = require("scripts.production.bus_budget")
local block_plan = require("scripts.production.block_plan")
local block_shape = require("scripts.production.block_shape")
local block_site = require("scripts.production.block_site")
local goals = require("scripts.production.goals")
local gui = require("scripts.ui.gui")
local tasks = require("scripts.job.tasks")
local rates = require("scripts.production.block_rates")
local jobs = require("scripts.job.jobs")
local build_site = require("scripts.job.build_site")

local M = {}

local GHOSTS_AT_ONCE = 15
local TRIES = 5 -- jobs started again for what one left unbuilt
local RETRY = 600 -- ticks between them
local PARTS_RETRY, PARTS_WAIT = 120, 36000 -- ticks between two looks for the taps' parts, and without one more of them
local CHEST_SLOTS = 10
local SETTLE, WINDOW = 3600, 7200 -- ticks before the tapped block is measured, and over which
local LOOK = 600 -- ticks between two looks at what reaches it
local BACKED_UP = 3 -- items on a lane of a branch's last tile (it holds 4) that say more arrives than is taken
local GOOD = 0.9 -- of the planned rate, measured, that isn't called short
local WINDOWS = 3 -- windows measured before a slow block with every bus item arriving is told as it is
local POWER_FAR = 40 -- tiles to the nearest pole that a run is laid from
-- A block that stands in for hand-fed machines is looked at every WATCH ticks. Under DRY of its measured rate for
-- WATCHED_FOR it gives the item back; at GOOD of it again for as long, it takes over again.
local WATCH, WATCHED_FOR, DRY = 7200, 36000, 0.5

local function store()
  storage.blocks = storage.blocks or {next = 1, list = {}}
  return storage.blocks
end

local function over(b) return b.phase == "done" or b.phase == "blocked" end

local function goal_of(b) return b.goal_id and goals.get(b.engineer, b.goal_id) end

local function doing(b, text)
  local goal = goal_of(b)
  if goal and goal.hung then goal.hung.doing = text end
end

local function blocked(b, why)
  b.phase, b.from, b.why = "blocked", b.phase, why
  b.search, b.recipes, b.budget, b.shape, b.siting = nil, nil, nil, nil, nil
  local goal, rec = goal_of(b), storage.engineers[b.engineer]
  -- (Keep-busy's own with nothing placed: not kept as a blocked goal.)
  if b.auto and not b.todo and goal and rec and M.refused then
    b.phase = "cancelled"
    M.refused(rec, goal, why)
    return
  end
  if goal and rec then
    local code, text = why:match("^([A-Z_]+): (.*)$")
    goals.block(rec, goal, code or "EXECUTOR_ERROR", text or why)
  end
end

-- `args`: {item, x, y (the mark; nil: the bus near home is looked for first), rate (items a second, or nil), pole, chest, belt (entity names, each with a default),
-- room ({item = items a second}: what the caller says the lines have, instead of the budget's answer; no tool passes it),
-- goal_id (its goal, block_goal.lua), auto (keep-busy's: any bus near home that will do, and no question to anyone)}.
-- Returns the block's id.
function M.start(rec, args)
  local all = store()
  local id = all.next
  all.next = id + 1
  all.list[id] = {id = id, engineer = rec.id, goal = args.item, goal_id = args.goal_id, mark = args.x and {x = args.x, y = args.y}, rate = args.rate, room = args.room,
    names = {pole = args.pole or "small-electric-pole", chest = args.chest or "wooden-chest", belt = args.belt},
    auto = args.auto, asked_belt = args.belt, force = rec.entity.force.name,
    phase = args.x and "read" or "find", started = game.tick, tries = 0}
  return id
end

function M.get(id) return store().list[id] end

-- A cancelled goal's block: its ghosts go and its taps are taken out, the lines whole again. What stands, stays.
function M.cancel(goal)
  local b = goal.hung and store().list[goal.hung.block]
  if not b or b.phase == "cancelled" then return end
  b.phase, b.tries, b.tried = "cancel", 0, nil
  b.search, b.recipes, b.budget, b.shape, b.siting = nil, nil, nil, nil, nil
  local rec = storage.engineers[b.engineer]
  if rec and b.goal_id and M.released then M.released(rec, b.goal_id) end
end

-- The place somebody pointed at for a goal's block, or nil (none named: the bus was looked for).
function M.pointed(goal)
  local b = goal.hung and store().list[goal.hung.block]
  return b and not b.near and b.mark or nil
end

-- Keep-busy's block the owner then asked for is the owner's.
function M.owned(goal)
  local b = goal.hung and store().list[goal.hung.block]
  if b then b.auto = nil end
end

-- A block of `force`'s under way (planned or being built, not yet measured): the tick it last got somewhere, else nil.
function M.building(force)
  local latest
  for _, id in ipairs(sorted.keys(store().list)) do
    local b = store().list[id]
    if b.force == force and not over(b) and b.phase ~= "cancel" and b.phase ~= "cancelled" and b.phase ~= "measure" then
      local moved = b.moved or b.started
      if not latest or moved > latest then latest = moved end
    end
  end
  return latest
end

-- A blocked goal asked to go on: from where it stopped when something stands, else from the start.
function M.resume(goal)
  local b = goal.hung and store().list[goal.hung.block]
  if not b then return false end
  local from = b.from
  b.tries, b.tried, b.why, b.job_error, b.resited, b.short = 0, nil, nil, nil, nil, nil
  if from == "taps" or from == "measure" then b.phase = from
  elseif b.todo then b.phase, b.made, b.ghosts = "ghosts", 0, {}
  else b.phase = b.mark and "read" or "find" end
  return true
end

-- What our blocks not yet tapped will take off the lines.
local function promised(self)
  local out = {}
  for _, id in ipairs(sorted.keys(store().list)) do
    local b = store().list[id]
    if b ~= self and b.takes and not over(b) and b.phase ~= "cancel" and b.phase ~= "cancelled" and b.phase ~= "measure" then
      for item, rate in pairs(b.takes) do out[item] = (out[item] or 0) + rate end
    end
  end
  return out
end

-- The taps of our other blocks on the lines of `b`'s bus: {{block, x (its splitter, in b's bus), y}}, furthest up first.
local function our_taps(b)
  local out = {}
  for _, id in ipairs(sorted.keys(store().list)) do
    local o = store().list[id]
    if o ~= b and o.site and o.site.taps and o.phase ~= "cancel" and o.phase ~= "cancelled"
        and o.bus.surface == b.bus.surface and o.bus.dir == b.bus.dir then
      for _, branch in ipairs(o.site.taps.branches) do
        local i, j = bus_read.tile_of(b.bus, bus_read.center(o.bus, branch.splitter, branch.y))
        for _, l in ipairs(b.bus.lines) do
          if l.y == j then out[#out + 1] = {block = o, x = i, y = j} end
        end
      end
    end
  end
  table.sort(out, function(a, c)
    if a.x ~= c.x then return a.x < c.x end
    if a.y ~= c.y then return a.y < c.y end
    return a.block.id < c.block.id
  end)
  return out
end

local function site_search(b)
  local first = our_taps(b)[1]
  return block_site.start(b.bus, b.block, b.names, b.mark, first and first.x)
end

local phases = {}

local function spot(p) return "(" .. math.floor(p.x) .. "," .. math.floor(p.y) .. ")" end

-- Keep-busy's next bus to try. False when there is none left.
function M.next_bus(b)
  local f = b.others and table.remove(b.others, 1)
  if not f then return false end
  b.mark, b.near = {x = f.x, y = f.y}, "the main bus by " .. spot(f)
  b.bus, b.recipes, b.names.belt = nil, nil, b.asked_belt
  b.phase = "read"
  local goal = goal_of(b)
  if goal then goal.trace[#goal.trace + 1] = "trying " .. b.near end
  doing(b, "reading " .. b.near)
  return true
end

-- No place was named: the only main bus near home, or which of them it is to be.
function phases.find(b, rec)
  local e = rec.entity
  b.search = b.search or bus_find.start(e.surface, e.force, where.home(rec))
  local found = bus_find.step(b.search)
  if not found then return end
  b.search = nil
  if not found[1] then return M.no_shape(b, rec, "no main bus within " .. bus_find.RADIUS .. " tiles of home") end
  -- (Keep-busy asks nobody: nearest first, the first that does.)
  if b.auto then
    b.others = found
    return M.next_bus(b)
  end
  if found[2] then
    local each = {}
    for _, f in ipairs(found) do each[#each + 1] = "one by " .. spot(f) .. " carrying " .. table.concat(f.items, ", ") end
    return blocked(b, "WHICH_BUS: there are " .. #found .. " main buses near home: " .. table.concat(each, "; ") ..
      ". Ping the one to use, or give its x, y, and ask again")
  end
  b.mark, b.near = {x = found[1].x, y = found[1].y}, "the only main bus near home, by " .. spot(found[1])
  local goal = goal_of(b)
  if goal then goal.trace[#goal.trace + 1] = "hung from " .. b.near end
  b.phase = "read"
  doing(b, "reading " .. b.near)
end

function phases.read(b, rec)
  local e = rec.entity
  local bus, why = bus_read.read(e.surface, e.force, b.mark)
  if not bus then return blocked(b, "NO_BUS: " .. tostring(why)) end
  b.bus = bus
  bus.surface = e.surface.index
  if not b.names.belt then
    -- (The slowest of the lines' belts: what the owner builds with.)
    local slowest
    for _, l in ipairs(bus.lines) do
      if not slowest or l.speed < slowest.speed then slowest = l end
    end
    b.names.belt = slowest.belt
  end
  local carried = {}
  for _, l in ipairs(bus.lines) do
    for _, name in pairs(l.lanes) do carried[name] = true end
  end
  if carried[b.goal] then return M.no_shape(b, rec, b.goal .. " is already a line of the bus") end
  b.recipes = block_plan.search(b.goal, carried, e.force, e.surface, b.mark)
  b.phase = "recipes"
  doing(b, "choosing the recipes")
end

-- " The line at y=69.5 has nothing on it now: ..." for each of the bus's lines that stood empty when it was read.
local function empty_text(bus)
  local out = ""
  for _, l in ipairs(bus.lines) do
    if l.state == "empty" then
      local p = bus_read.center(bus, l.from, l.y)
      out = out .. " The line at " .. (bus.dir % 2 == 1 and "y=" .. p.y or "x=" .. p.x) ..
        " has nothing on it now: if that is where it should come, it isn't arriving."
    end
  end
  return out
end

-- Before anything is measured: whether a block can make it at all.
function phases.recipes(b, rec)
  local found, why, missing = block_plan.step(b.recipes)
  if found == nil then return end
  b.recipes = nil
  if not found then return M.no_shape(b, rec, why .. ". " .. bus_read.describe(b.bus) .. "." .. (missing and empty_text(b.bus) or ""), missing) end
  local e = rec.entity
  b.found = found
  b.budget = bus_budget.start(e.surface, e.force, b.bus, promised(b))
  b.phase = "budget"
  doing(b, "watching what the lines carry and what takes from them, for a game minute")
end

function phases.budget(b)
  if not bus_budget.step(b.budget) then return end
  b.left, b.totals, b.budget = b.room or b.budget.left, b.budget.total, nil
  b.phase = "plan"
end

function phases.plan(b, rec)
  local e = rec.entity
  local pole = prototypes.entity[b.names.pole]
  local spec, why = block_plan.spec{item = b.goal, bus = b.left, force = e.force, surface = e.surface, center = b.mark,
    belt = b.names.belt, rate = b.rate, found = b.found,
    pole = {name = pole.name, w = pole.tile_width, h = pole.tile_height, supply = pole.get_supply_area_distance("normal"),
      wire = pole.get_max_wire_distance("normal")}}
  if not spec then return M.no_shape(b, rec, why) end
  b.shape = block_shape.start(spec)
  b.phase = "shape"
end

-- No block makes this: the goal's usual column instead (block_goal sets M.column), else it is said. `missing`: only for
-- want of items the bus doesn't carry. A bus somebody pointed at isn't traded for machines fed by hand: the goal waits.
function M.no_shape(b, rec, why, missing)
  if missing and not b.auto and not b.near then
    return blocked(b, "NOT_ON_BUS: " .. why .. " Nothing was built: get it onto the bus and resume this goal (or ask again), or point at another bus.")
  end
  if b.auto then
    if not M.next_bus(b) then blocked(b, why) end
    return
  end
  local goal = goal_of(b)
  if not (goal and M.column) then return blocked(b, why) end
  b.phase, b.why = "cancelled", why
  b.search, b.recipes, b.budget, b.shape, b.siting = nil, nil, nil, nil, nil
  -- (A bus found near home doesn't say where the column goes.)
  M.column(rec, goal, why, not b.near and b.mark or nil)
end

-- "iron-plate: at least 2.1/s to spare on a line (7.5 made, 5.4 taken)", for what the block takes.
local function lines_text(b)
  local out = {}
  for _, item in ipairs(sorted.keys(b.left)) do
    local t = b.totals[item]
    out[#out + 1] = string.format(t.full > 0 and "%s has at least %.2f/s left on a line (%.2f made, %.2f taken over the last minute)"
      or "%s has %.2f/s left on a line, which isn't full (%.2f made, %.2f taken over the last minute)", item, b.left[item], t.made, t.taken)
  end
  return table.concat(out, ", ")
end

local function cure(b, item)
  local t = b.totals[item]
  return t and t.smelted and ("one more " .. item .. " smelter block fills it") or ("more machines making " .. item .. " fill it")
end

-- A line short of an item: what it gives, what the block needs, and what to add.
local function short_text(b, item, gives, needs)
  return string.format("%s gives %.1f/s to spare, the block needs %s", item, gives, needs and string.format("%.1f/s", needs) or "more")
end

-- What would happen with everything at full speed, when that is more than is made: one sentence. Told, not obeyed.
local function warning(b)
  local short, cures = {}, {}
  for _, item in ipairs(sorted.keys(b.takes)) do
    local t = b.totals[item]
    local asked = t and (t.asked + b.takes[item])
    if asked and asked > t.made + 0.01 then
      short[#short + 1] = string.format("%.1f/s of %s where %s%.1f/s is made", asked, item, t.full > 0 and "at least " or "", t.made)
      cures[#cures + 1] = t.smelted and ("another " .. item .. " smelter block") or ("more machines making " .. item)
    end
  end
  if not short[1] then return nil end
  -- (The block's size fits what the lines had to spare: what follows is only the worst case.)
  return "The block is sized to what the lines had to spare over the last minute. Only in the worst case, every machine of yours " ..
    "and this block at full speed at once, would they ask for " .. table.concat(short, " and ") .. " and run short; " ..
    table.concat(cures, " and ") .. " covers that"
end

function phases.shape(b, rec)
  local search = b.shape
  if not block_shape.step(search) then return end
  if not search.block then
    if search.why:find("lines leave", 1, true) then
      local item = search.short.limit
      local needs = b.rate and select(2, rates.counts(search.spec.plan, b.rate))[item]
      return blocked(b, "RATE_LIMIT: " .. search.why .. ". " .. short_text(b, item, b.left[item] or 0, needs) .. "; " ..
        cure(b, item) .. ". " .. lines_text(b))
    end
    return M.no_shape(b, rec, search.why)
  end
  b.block = search.block
  local _, takes = rates.counts(search.spec.plan, b.block.rate)
  b.product_recipe = search.spec.plan.steps[b.goal].recipe
  b.machines = 0
  for _, element in ipairs(b.block.entities) do
    if element.kind == "machine" then b.machines = b.machines + 1 end
  end
  b.takes = {}
  for _, branch in ipairs(b.block.branches) do b.takes[branch.item] = takes[branch.item] end
  b.shape = nil
  b.warning = warning(b)
  local goal = goal_of(b)
  if goal and goal.hung then
    goal.rate = b.block.rate * 60
    for _, t in ipairs(goal.tasks) do t.rate = goal.rate end
    goal.hung.warning = b.warning
    if b.warning then goal.trace[#goal.trace + 1] = b.warning end
  end
  doing(b, "looking for room beside the bus")
  b.siting = site_search(b)
  b.phase = "site"
end

-- The item that places `name`.
local function item_of(name)
  local place = prototypes.entity[name].items_to_place_this
  return place and place[1] and place[1].name or name
end

local SOURCES = {"generator", "burner-generator", "solar-panel", "electric-energy-interface", "fusion-generator",
  "lightning-attractor"}

-- Poles from the nearest one with a power source on its network to the block's, when none of the block's is within wire
-- reach of such a one: {position}, or nil and why.
local function power(b, rec)
  local e, at = rec.entity, b.site
  local reach = prototypes.entity[b.names.pole].get_max_wire_distance("normal")
  local ours = {}
  for _, element in ipairs(b.block.entities) do
    if element.kind == "pole" then ours[#ours + 1] = block_site.place_of(at, element) end
  end
  local area = {left_top = {x = ours[1].x, y = ours[1].y}, right_bottom = {x = ours[1].x, y = ours[1].y}}
  for _, p in ipairs(ours) do
    area.left_top = {x = math.min(area.left_top.x, p.x - POWER_FAR), y = math.min(area.left_top.y, p.y - POWER_FAR)}
    area.right_bottom = {x = math.max(area.right_bottom.x, p.x + POWER_FAR), y = math.max(area.right_bottom.y, p.y + POWER_FAR)}
  end
  local powered = {}
  for _, source in ipairs(e.surface.find_entities_filtered{type = SOURCES}) do
    local network = source.electric_network_id
    if network then powered[network] = true end
  end
  local from, to, best
  for _, pole in ipairs(e.surface.find_entities_filtered{type = "electric-pole", force = e.force, area = area}) do
    if powered[pole.electric_network_id or 0] then
      local wire = math.min(reach, pole.prototype.get_max_wire_distance(pole.quality))
      for _, p in ipairs(ours) do
        local d = util.distance(pole.position, p)
        if d <= wire then return {} end
        if not best or d < best then from, to, best = pole.position, p, d end
      end
    end
  end
  if not from then return nil, "NO_POWER: no powered electric pole within " .. POWER_FAR .. " tiles of the block's ground" end
  -- (The run stays off the block's own ground: nothing of it stands there yet.)
  local ground = frame.box(at.m, at.o, 0, 1, b.block.w, b.block.h + 1)
  local function ours_ground(p)
    return p.x > ground.left_top.x and p.x < ground.right_bottom.x and p.y > ground.left_top.y and p.y < ground.right_bottom.y
  end
  local run = {}
  local last = from
  while util.distance(last, to) > reach - 0.5 do
    local spot, left
    local span = math.ceil(reach)
    local cx, cy = math.floor(last.x), math.floor(last.y)
    for dy = -span, span do
      for dx = -span, span do
        local p = {x = cx + dx + 0.5, y = cy + dy + 0.5}
        local d = util.distance(p, to)
        if util.distance(last, p) <= reach - 0.5 and (not left or d < left) and not ours_ground(p) and util.can_build(e.surface, e.force, b.names.pole, p, 0) then
          spot, left = p, d
        end
      end
    end
    if not spot or left >= util.distance(last, to) or #run > 20 then
      return nil, "NO_POWER: no way for poles from " .. geometry.short_text(from) .. " to the block"
    end
    run[#run + 1] = spot
    last = spot
  end
  return run
end

function phases.site(b, rec)
  -- (What follows a found site, the look for power above all, gets a tick of its own.)
  if not b.siting.done then
    block_site.step(b.siting, rec)
    return
  end
  if not b.siting.site then return blocked(b, b.siting.refusal) end
  b.site, b.siting = b.siting.site, nil
  local run, why = power(b, rec)
  if not run then return blocked(b, why) end
  local accepted = goal_of(b)
  if b.auto and not b.told and accepted and M.accepted then
    b.told = true
    M.accepted(rec, accepted, b.near or "the bus")
  end
  -- What is to be built, and what it takes.
  local todo, bill = {}, {}
  local function add(name, position, dir, recipe)
    todo[#todo + 1] = {name = name, position = position, dir = dir, recipe = recipe}
    local item = item_of(name)
    bill[item] = (bill[item] or 0) + 1
  end
  for _, p in ipairs(run) do add(b.names.pole, p, 0) end
  -- (Poles, then machines, then the rest.)
  for _, kind in ipairs({"pole", "machine", "belt", "inserter", "chest"}) do
    for _, element in ipairs(b.block.entities) do
      if element.kind == kind and not block_site.tapped(b.block, element) then
        local p, dir = block_site.place_of(b.site, element)
        add(block_site.entity_name(element, b.names), p, dir, element.step and element.step.recipe)
      end
    end
  end
  for name, n in pairs(b.site.taps.items) do bill[item_of(name)] = (bill[item_of(name)] or 0) + n end
  -- The ground is the goal's from here: others' searches keep off it.
  local goal = goal_of(b)
  if goal and goal.hung then
    local at = b.site
    local boxes = {frame.box(at.m, at.o, 0, 1, b.block.w, b.block.h + 1)}
    for _, s in ipairs(at.taps.steps) do boxes[#boxes + 1] = geometry.box_around(s.position, 0.5) end
    goal.hung.boxes = boxes
    goals.touch(goal, rec.id)
  end
  local craft = {}
  for item, n in pairs(bill) do
    local short = n - rec.entity.get_item_count(item)
    if short > 0 then craft[item] = short end
  end
  b.todo, b.bill, b.to_craft, b.ghosts, b.made = todo, bill, craft, {}, 0
  b.phase = "ghosts"
  doing(b, "building it by hand")
end

function phases.ghosts(b, rec)
  local e = rec.entity
  for i = b.made + 1, math.min(#b.todo, b.made + GHOSTS_AT_ONCE) do
    local t = b.todo[i]
    if not e.surface.find_entity(t.name, t.position) and not util.can_build(e.surface, e.force, t.name, t.position, t.dir) then
      -- (Someone built there since the site was chosen: ours go, and another place is looked for, once.)
      for _, g in ipairs(b.ghosts) do
        if g.valid then g.destroy{raise_destroy = true} end
      end
      if b.resited then return blocked(b, "NO_ROOM: something was built on the block's ground at " .. geometry.short_text(t.position)) end
      b.resited, b.todo, b.ghosts = true, nil, nil
      local goal = goal_of(b)
      if goal and goal.hung then goal.hung.boxes = {}; goals.touch(goal, rec.id) end
      b.siting = site_search(b)
      b.phase = "site"
      return
    end
    local ghost = not e.surface.find_entity(t.name, t.position) and e.surface.create_entity{name = "entity-ghost", inner_name = t.name, force = e.force, position = t.position,
      direction = t.dir * 4, raise_built = true}
    if ghost == nil then
      for _, g in ipairs(b.ghosts) do
        if g.valid then g.destroy{raise_destroy = true} end
      end
      return blocked(b, "the game placed no " .. t.name .. " at " .. geometry.short_text(t.position))
    end
    if ghost then
      if t.recipe then ghost.set_recipe(t.recipe) end
      b.ghosts[#b.ghosts + 1] = ghost
    end
  end
  b.made = b.made + GHOSTS_AT_ONCE
  if b.made >= #b.todo then b.phase = "build" end
end

-- An order of the owner's or the AI's, running or queued, or an order waiting for its drills: the block waits. Autopilot's
-- own jobs give way, as they do to a queued task.
local function ordered(rec)
  if rec.starter or rec.held_order or (rec.job and not rec.job.auto) then return true end
  local q = tasks.list(rec.id)
  if q.paused then return false end
  for _, t in ipairs(q.tasks or {}) do
    if t.status == "queued" then return true end
  end
  return false
end

local function start_job(b, rec, kind, args)
  local ok, err = pcall(jobs.start, rec, kind, args)
  if not ok then util.unexpected("job " .. kind, err) end
  if ok then
    rec.job.block = b.id
  elseif type(err) == "table" and err.expected then
    b.job_error = err.message
  else
    error(err, 0)
  end
end

function phases.build(b, rec)
  if ordered(rec) then return end -- ours, or an order that came in between: the ghosts wait
  local left = {}
  for _, g in ipairs(b.ghosts) do
    if g.valid then left[#left + 1] = g end
  end
  if left[1] then
    -- (Tries are of a job that built nothing.)
    if b.left_at and #left < b.left_at then b.tries = 0 end
    if b.tried and game.tick - b.tried < RETRY then return end
    if b.tries >= TRIES then
      local count, parts = {}, {}
      for _, g in ipairs(left) do count[g.ghost_name] = (count[g.ghost_name] or 0) + 1 end
      for _, name in ipairs(sorted.keys(count)) do parts[#parts + 1] = count[name] .. " " .. name end
      return blocked(b, #left .. " of the block's ghosts aren't built after " .. TRIES .. " tries: " .. table.concat(parts, ", ") ..
        " still to place" .. (b.job_error and (" (" .. b.job_error .. ")") or "") ..
        ". What stands stays. Bring them (to a chest you give me) and resume this goal: it goes on from there")
    end
    b.tries, b.tried, b.left_at = b.tries + 1, game.tick, #left
    local at = left[1].position
    return start_job(b, rec, "ghosts", {x = at.x, y = at.y, radius = 64, only = left, blueprint = {name = b.goal, ghosts = #left}})
  end
  -- Every ghost is gone: built, or taken away.
  local surface = rec.entity.surface
  for _, t in ipairs(b.todo) do
    local built = surface.find_entity(t.name, t.position)
    if not built then return blocked(b, "the " .. t.name .. " at " .. geometry.short_text(t.position) .. " isn't there: its ghost was taken away") end
    if built.type == "container" then built.get_inventory(defines.inventory.chest).set_bar(CHEST_SLOTS + 1) end
    if t.recipe then built.set_recipe(t.recipe) end
  end
  b.ghosts, b.tries, b.tried, b.job_error = nil, 0, nil, nil
  b.phase = "taps"
end

-- One step of a tap plan, done by the engineer. True when what it asked for stands (or is gone).
local function apply(rec, s)
  local e = rec.entity
  local surface = e.surface
  if s.op == "remove" then
    local there = surface.find_entity(s.name, s.position)
    return there ~= nil and e.mine_entity(there, true)
  end
  local spec = {name = s.name, position = s.position, direction = s.dir * 4, type = s.type}
  if s.op == "place" then return build_site.place(rec, spec, {item = item_of(s.name)}) ~= nil end
  local old = surface.find_entity(s.old.name, s.old.position or s.position)
  if not old then return false end
  -- (A splitter doesn't give its two tiles to a belt by fast replace: taken out, the belt laid.)
  if old.type == "splitter" then
    if not e.mine_entity(old, true) then return false end
    return build_site.place(rec, spec, {item = item_of(s.name)}) ~= nil
  end
  local placed = build_site.place(rec, spec, {item = item_of(s.name), fast_replace = true})
  if placed and s.priority then placed.splitter_output_priority = s.priority end
  return placed ~= nil
end

-- All the taps, now. Nil, or why they aren't there (and the lines are as they were).
local function tap(b, rec, plan)
  b.undo = {}
  local why
  for _, s in ipairs(plan.steps) do
    b.undo[#b.undo + 1] = bus_taps.inverse(s)
    if not apply(rec, s) then
      why = "the " .. s.name .. " at " .. geometry.short_text(s.position) .. " couldn't be " .. s.op .. "d"
      table.remove(b.undo)
      break
    end
  end
  if not why then
    local surface = rec.entity.surface
    for _, s in ipairs(plan.steps) do
      if s.type == "input" then
        local under = surface.find_entity(s.name, s.position)
        if not (under and under.underground_belt_neighbour) then why = "a dive at " .. geometry.short_text(s.position) .. " didn't join" end
      end
    end
  end
  if why then
    for i = #b.undo, 1, -1 do apply(rec, b.undo[i]) end
  end
  if why then b.undo = nil end
  return why
end

-- What the taps are made of, got as a ghost's part is: held, crafted, from the given chests or the base. True while some is missing.
local function parts(b, rec, plan)
  local need, missing, short = {}, {}, 0
  for _, name in ipairs(sorted.keys(plan.items)) do
    local item, n = item_of(name), plan.items[name]
    need[#need + 1] = {item, n}
    local lack = n - rec.entity.get_item_count(item)
    if lack > 0 then missing[#missing + 1], short = lack .. " more " .. item, short + lack end
  end
  if short == 0 then
    b.waiting, b.short, b.short_since, b.tried = nil, nil, nil, nil
    return false
  end
  local lack = table.concat(missing, ", ")
  b.waiting = "the taps need " .. lack
  if not b.short or short < b.short then b.short, b.short_since = short, game.tick end
  if b.tried and game.tick - b.tried < PARTS_RETRY then return true end
  b.tried = game.tick
  if game.tick - b.short_since > PARTS_WAIT then
    blocked(b, "NO_MATERIAL: the block stands, its taps into the bus need " .. lack .. " and I can't get them" ..
      (b.job_error and (" (" .. b.job_error .. ")") or "") .. ". Bring them (to a chest you give me) and resume this goal: it goes on from there")
    return true
  end
  doing(b, "getting the parts to connect it to the bus: " .. lack)
  local ok, action, why = pcall(jobs.get_items, rec, need, "connecting the block")
  if not ok then
    util.unexpected("block " .. b.goal .. ": the taps' parts", action)
    action, why = nil, type(action) == "table" and action.message or tostring(action)
  end
  b.job_error = why
  if action then start_job(b, rec, action.kind, action.args) end
  return true
end

function phases.taps(b, rec)
  if ordered(rec) then return end
  local e = rec.entity
  -- Planned again against the ground as it is now.
  local site = b.site
  local plan, why = bus_taps.plan(b.bus, {lines = site.lines, at = site.at, side = site.side == 1 and "right" or "left", depth = 1},
    bus_read.world(e.surface, e.force, b.bus))
  if not plan then return blocked(b, "the block stands, the taps don't go in: " .. why) end
  if parts(b, rec, plan) then return end
  -- (The items first: one waiting for them doesn't walk to and fro, using up its tries.)
  local x, y, n = 0, 0, 0
  for _, s in ipairs(b.site.taps.steps) do x, y, n = x + s.position.x, y + s.position.y, n + 1 end
  local middle = {x = x / n, y = y / n}
  local far = 0
  for _, s in ipairs(b.site.taps.steps) do far = math.max(far, util.distance(e.position, s.position)) end
  if far > e.build_distance then
    b.tries = b.tries + 1
    if b.tries > TRIES then return blocked(b, "the taps at " .. geometry.short_text(middle) .. " can't be reached" .. (b.job_error and (": " .. b.job_error) or "")) end
    return start_job(b, rec, "walk", {x = middle.x, y = middle.y})
  end
  why = tap(b, rec, plan)
  if why then return blocked(b, "the block stands, the taps don't go in: " .. why) end
  b.phase, b.waiting, b.finished = goal_of(b) and "measure" or "done", nil, game.tick
  doing(b, "measuring what it gives")
end

-- The block's machines: what of its product they have made and what they have used of each bus item (b.takes); and, by item,
-- whether its branches into the block stand unfilled now. A full one means the item arrives and something else holds the
-- block; what the machines use can't say that, since a block that stops for one item stops using the others.
local function look(b, rec)
  local made, used, dry, full = 0, {}, {}, {}
  for _, t in ipairs(b.todo) do
    local r = t.recipe and prototypes.recipe[t.recipe]
    local m = r and rec.entity.surface.find_entity(t.name, t.position)
    if m then
      if t.recipe == b.product_recipe then
        for _, p in ipairs(r.products) do
          if p.name == b.goal then made = made + m.products_finished * (p.amount or 1) end
        end
      end
      for _, i in ipairs(r.ingredients) do
        if b.takes[i.name] then
          used[i.name] = (used[i.name] or 0) + m.products_finished / (1 + m.productivity_bonus) * i.amount
        end
      end
    end
  end
  for _, branch in ipairs(b.site.taps.branches) do
    local belt = rec.entity.surface.find_entities_filtered{type = {"transport-belt", "underground-belt"}, position = branch.at}[1]
    for lane, item in ipairs({branch.lanes.left, branch.lanes.right}) do
      if belt and belt.get_transport_line(lane).get_item_count() >= BACKED_UP then full[item] = true else dry[item] = true end
    end
  end
  for item in pairs(full) do dry[item] = nil end
  return made, used, dry
end

-- Our earlier blocks further up lines this one taps (it takes from them first) that ran full: {{block, x, y, made}}.
local function above(b)
  local out, mine, seen = {}, {}, {}
  for _, branch in ipairs(b.site.taps.branches) do mine[branch.y] = branch.splitter end
  for _, tap in ipairs(our_taps(b)) do
    local o = tap.block
    local rec = storage.engineers[o.engineer]
    local goal = goal_of(o)
    if o.phase == "done" and not seen[o.id] and mine[tap.y] and tap.x < mine[tap.y] and goal and goal.hung and not goal.hung.short
        and rec and rec.entity and rec.entity.valid and rec.entity.surface.index == o.bus.surface then
      seen[o.id] = true
      out[#out + 1] = {block = o.id, x = tap.x, y = tap.y, made = (look(o, rec))}
    end
  end
  return out
end

-- What this block's taking did to them over `secs`: a sentence for each that now runs short, or "".
local function starved_above(b, sample, secs)
  local text = ""
  for _, o in ipairs(sample) do
    local other = store().list[o.block]
    local rec = other and storage.engineers[other.engineer]
    if rec and rec.entity and rec.entity.valid and other.phase == "done" then
      local per_s = (look(other, rec) - o.made) / secs
      if per_s < GOOD * other.block.rate then
        local p = bus_read.center(b.bus, o.x, o.y)
        text = text .. string.format(". The %s block tapped further up the line at (%d,%d) now makes %.2f/s of %.2f/s: this one takes from the line first",
          other.goal, math.floor(p.x), math.floor(p.y), per_s, other.block.rate)
      end
    end
  end
  return text
end

-- Two game minutes of the tapped block (more while it is still filling): the goal is done either way, with what it gives and, short, what to add. It takes
-- what the lines leave, so it picks up by itself when they carry more.
function phases.measure(b, rec)
  if game.tick < b.finished + SETTLE then return end
  local goal = goal_of(b)
  if not goal then b.phase = "done" return end
  local s = b.sample
  if not s then
    local made, used = look(b, rec)
    b.sample = {tick = game.tick, made = made, used = used, dry = {}, looks = 0, next = game.tick + LOOK, above = above(b)}
    return
  end
  local over_window = game.tick - s.tick >= WINDOW
  if not over_window and game.tick < s.next then return end
  local made, used, dry = look(b, rec)
  for item in pairs(dry) do s.dry[item] = (s.dry[item] or 0) + 1 end
  s.looks = s.looks + 1
  s.next = game.tick + LOOK
  if not over_window then return end
  local secs = (game.tick - s.tick) / 60
  local per_s = (made - s.made) / secs
  b.sample = nil
  goal.tasks[#goal.tasks].measured = per_s * 60
  local text = string.format("%s: %d machines hung from %s, measured %.2f/s of %.2f/s planned", b.goal, b.machines,
    b.near or "the bus", per_s, b.block.rate)
  if per_s < GOOD * b.block.rate then
    -- (An item is short when its branch mostly stands unfilled and the block gets less of it than it needs.)
    local worst, gives, least
    for _, item in ipairs(sorted.keys(s.dry)) do
      local got = ((used[item] or 0) - (s.used[item] or 0)) / secs
      local share = got / b.takes[item]
      if s.dry[item] > s.looks / 2 and share < 0.95 and (not least or share < least) then worst, gives, least = item, got, share end
    end
    b.windows = (b.windows or 0) + 1
    if not worst and b.windows < WINDOWS then return end -- still filling: measured again
    if worst then
      b.short = short_text(b, worst, gives, b.takes[worst]) .. string.format(": it runs at %.2f/s; ", per_s) .. cure(b, worst)
    else
      b.short = "none of its bus items ran short: look at its power and machines"
    end
    text = text .. ". " .. b.short
  elseif b.warning then
    text = text .. ". " .. b.warning
  end
  text = text .. starved_above(b, s.above, secs)
  if goal.hung then goal.hung.short = b.short end
  for _, t in ipairs(goal.tasks) do t.status = "COMPLETE" end
  b.phase = "done"
  goals.finish(rec, goal, "COMPLETE", text)
  if not b.short and M.measured and M.measured(rec, goal) > 0 then
    b.watch = {measured = per_s, next = game.tick + WATCH}
  end
end

-- Whether the block's product has nowhere to go.
local function chest_full(b, surface)
  for _, t in ipairs(b.todo) do
    local chest = t.name == b.names.chest and surface.find_entity(t.name, t.position)
    if chest then return not chest.get_inventory(defines.inventory.chest).can_insert{name = b.goal, count = 1} end
  end
  return false
end

-- One look at a done block that stands in for hand-fed machines: what it made since the last one.
local function watch(b)
  local w = b.watch
  w.next = game.tick + WATCH
  local rec, goal = storage.engineers[b.engineer], goal_of(b)
  if not (goal and goal.status == "COMPLETE" and rec and rec.entity and rec.entity.valid
      and rec.entity.surface.index == b.bus.surface) then
    w.tick, w.low, w.ok = nil, nil, nil
    return
  end
  local made, _, dry = look(b, rec)
  local last, before = w.tick, w.made
  w.tick, w.made = game.tick, made
  if not last then return end
  local per_s = (made - before) * 60 / (game.tick - last)
  local full = chest_full(b, rec.entity.surface)
  -- (Between the two thresholds neither clock runs.)
  w.low = not full and per_s < DRY * w.measured and (w.low or last) or nil
  w.ok = (full or per_s >= GOOD * w.measured) and (w.ok or last) or nil
  if not w.given and w.low and game.tick - w.low >= WATCHED_FOR then
    w.given = true
    M.released(rec, goal.id)
    local short = sorted.keys(dry)
    local why = short[1] and ("the bus no longer brings it enough " .. table.concat(short, " and ")) or "its machines stand still (power?)"
    goal.hung.short = why
    if w.told ~= why then
      w.told = why
      gui.note(rec.id, string.format("The %s block on the bus gives %.2f/s of %.2f/s: %s. I feed my own machines again.",
        b.goal, per_s, w.measured, why))
    end
  elseif w.given and w.ok and game.tick - w.ok >= WATCHED_FOR then
    w.given, goal.hung.short = nil, nil
    M.measured(rec, goal)
  end
end

function phases.cancel(b, rec)
  local undo = b.undo
  for _, g in ipairs(b.ghosts or {}) do
    if g.valid then g.destroy{raise_destroy = true} end
  end
  b.ghosts = nil
  -- (The building job, not the walk back to the taps.)
  if rec.job and rec.job.block == b.id and rec.job.kind == "ghosts" then jobs.cancel(rec) end
  if not undo then b.phase = "cancelled" return end
  if ordered(rec) then return end
  local e = rec.entity
  local far, x, y = 0, 0, 0
  for _, s in ipairs(undo) do
    far = math.max(far, util.distance(e.position, s.position))
    x, y = x + s.position.x, y + s.position.y
  end
  if far > e.build_distance then
    local middle = {x = x / #undo, y = y / #undo}
    b.tries = b.tries + 1
    if b.tries > TRIES then b.phase, b.why = "cancelled", "the taps couldn't be reached to take them out" return end
    return start_job(b, rec, "walk", {x = middle.x, y = middle.y})
  end
  local left = 0
  for i = #undo, 1, -1 do
    if not apply(rec, undo[i]) then left = left + 1 end
  end
  b.undo, b.phase = nil, "cancelled"
  if left > 0 then b.why = left .. " of the taps' steps couldn't be taken back: look at the lines at the taps" end
  gui.note(rec.id, b.goal .. ": the taps are out" .. (b.why and (", but " .. b.why) or ", the lines are whole again"))
end

-- A step of every block that is under way. Its engineer dead or away: it waits.
function M.tick()
  local all = storage.blocks
  if not all then return end
  -- (One watched block a look.)
  if game.tick % 60 == 0 and M.released and M.measured then
    for _, id in ipairs(sorted.keys(all.list)) do
      local b = all.list[id]
      if b.phase == "done" and b.watch and game.tick >= b.watch.next then
        local ok, err = pcall(watch, b)
        if not ok then
          b.watch = nil
          util.unexpected("watching the " .. b.goal .. " block", err)
        end
        break
      end
    end
  end
  for _, id in ipairs(sorted.keys(all.list)) do
    local b = all.list[id]
    if not over(b) and b.phase ~= "cancelled" then
      local rec = storage.engineers[b.engineer]
      local goal = goal_of(b)
      -- (A goal paused, stopped or gone: nothing of it moves; a cancelled one only takes its taps out.)
      local runs = not b.goal_id or b.phase == "cancel" or (goal and (goal.status == "ACTIVE" or goal.status == "COMPLETE"))
      if runs and rec and rec.entity and rec.entity.valid and rec.entity.surface.name == (goal and goal.surface or rec.entity.surface.name) then
        -- (An error here would stop everybody's game: the block is blocked and the log says it.)
        local ok, err = pcall(phases[b.phase], b, rec)
        if not ok then
          util.unexpected("block " .. b.goal .. ", " .. b.phase, err)
          blocked(b, "EXECUTOR_ERROR: " .. (type(err) == "table" and tostring(err.message) or tostring(err)))
        end
        -- (Progress: another step, or a ghost fewer.)
        local left = 0
        for _, g in ipairs(b.phase == "build" and b.ghosts or {}) do
          if g.valid then left = left + 1 end
        end
        local at = b.phase .. ":" .. left .. ":" .. (b.made or "")
        if at ~= b.at then b.at, b.moved = at, game.tick end
      end
    end
  end
end

return M
