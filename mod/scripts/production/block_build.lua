-- Hanging a block from a standing bus, from the request to the last tap (docs/plans/bus-blocks.md, sections 4 and 8). One engineer
-- each, everything in the save: read the bus, what its lines have left (bus_budget), the block (block_plan, block_shape), a site
-- (block_site), ghosts the engineer builds by hand (the job `ghosts`; robots take what they can), then the taps. A step a tick.
--
-- The taps go in last, in one tick or in groups that each leave every line whole (block_taps.lua). So no death, save or failure
-- leaves a line cut. What each step undoes to is written to the block first, and run back when the laying breaks off.
local words = require("scripts.words.init")
local supply = require("scripts.job.supply")
local util = require("scripts.core.util")
local where = require("scripts.core.where")
local sorted = require("scripts.core.sorted")
local block_watch = require("scripts.production.block_watch")
local gone = require("scripts.core.gone")
local frame = require("scripts.core.frame")
local geometry = require("scripts.core.geometry")
local bus_read = require("scripts.production.bus_read")
local bus_find = require("scripts.production.bus_find")
local bus_budget = require("scripts.production.bus_budget")
local bus_feed = require("scripts.production.bus_feed")
local block_plan = require("scripts.production.block_plan")
local block_advice = require("scripts.production.block_advice")
local block_shape = require("scripts.production.block_shape")
local parts = require("scripts.knowledge.parts")
local standing = parts.on_spot
local block_site = require("scripts.production.block_site")
local claims = require("scripts.production.claims")
local goals = require("scripts.production.goals")
local can_have = require("scripts.knowledge.reach")
local poles = require("scripts.knowledge.poles")
local gui = require("scripts.ui.gui")
local rates = require("scripts.production.block_rates")
local block_parts = require("scripts.production.block_parts")
local block_taps = require("scripts.production.block_taps")
local block_words = require("scripts.production.block_words")
local power = require("scripts.production.block_power")
local jobs = require("scripts.job.jobs")

local M = {}
local item_of = block_parts.item_of

local GHOSTS_AT_ONCE = 15
local SETTLE, WINDOW = 3600, 7200 -- ticks before the tapped block is measured, and over which
local LOOK = 600 -- ticks between two looks at what reaches it
local GOOD = block_watch.GOOD
local WINDOWS = 3 -- windows measured before a slow block with every bus item arriving is told as it is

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

-- `code`: the goal's blocker code, if it has one of its own (b.why keeps both, as it is shown).
local function blocked(b, text, code)
  -- (What a refusal of keep-busy's is known by, however its figures change: block_goal.refused.)
  local kind = code or type(text) == "table" and text.code or "other"
  text = words.say(text) -- (a reason or its sentence: kept and shown as words)
  local why = code and (code .. ": " .. text) or text
  b.phase, b.from, b.why = "blocked", b.phase, why
  b.search, b.recipes, b.budget, b.shape, b.siting, b.advice = nil, nil, nil, nil, nil, nil
  local goal, rec = goal_of(b), storage.engineers[b.engineer]
  -- (Keep-busy's own with nothing placed: not kept as a blocked goal.)
  if b.auto and not b.todo and goal and rec and M.refused then
    b.phase = "cancelled"
    M.refused(rec, goal, why, code, kind)
    return
  end
  if goal and rec then
    goals.block(rec, goal, code or "EXECUTOR_ERROR", text)
  end
end

-- What goals.part_tier and goals.cell_kit are told for a block, which is built by hand out of what `rec` holds, takes from
-- its chests and makes from what is around: the build job's own test of that (jobs.bill_lacks).
local function had(rec, force)
  local e = rec and rec.entity
  if not (e and e.valid) then return nil end
  return can_have.context(force, e.surface, e.position),
    function(name) return not jobs.bill_lacks(rec, {[name] = 1}) end
end

-- The pole and chest of a block nobody named them for: the goals' (goals.cell_kit).
local function kit_of(rec, force)
  local ctx, has = had(rec, force)
  return goals.cell_kit(force, true, ctx, nil, has, has)
end

-- `args`: {item, x, y (the mark; nil: the bus near home is looked for first), on (where the bus beside the mark is read), bus (that one, just read), rate (items a second, or nil), pole, chest, belt (entity names, each with a default),
-- room ({item = items a second}: what the caller says the lines have, instead of the budget's answer; no tool passes it),
-- goal_id (its goal, block_goal.lua), auto (keep-busy's: any bus near home that will do, and no question to anyone)}.
-- Returns the block's id.
function M.start(rec, args)
  local kit = kit_of(rec, rec.entity.force)
  local all = store()
  local id = all.next
  all.next = id + 1
  all.list[id] = {id = id, engineer = rec.id, goal = args.item, recipe = args.recipe, side = args.side, goal_id = args.goal_id, mark = args.x and {x = args.x, y = args.y}, on = args.on, read = args.bus, rate = args.rate, room = args.room,
    names = {pole = args.pole or kit.pole, chest = args.chest or kit.chest, belt = args.belt},
    auto = args.auto, asked_belt = args.belt, force = rec.entity.force.name,
    phase = args.x and "read" or "find", started = game.tick, tries = 0}
  return id
end

function M.get(id) return store().list[id] end

-- The block's ghosts still unbuilt, the ones put back for destroyed parts too: gone at once, which needs no engineer (robots
-- would build them).
local function drop_ghosts(b)
  block_parts.scrap(b, b.ghosts)
  block_parts.scrap(b, b.mend and b.mend.ghosts)
  b.ghosts, b.mend, b.theirs = nil, nil, nil
end

-- A cancelled goal's block: its ghosts go, and its engineer takes its taps out, the lines whole again. What stands, stays.
function M.cancel(goal)
  local b = goal.hung and store().list[goal.hung.block]
  if not b or b.phase == "cancelled" then return end
  block_parts.keep_holes(b, goal)
  drop_ghosts(b)
  b.phase, b.tries, b.tried = "cancel", 0, nil
  b.search, b.recipes, b.budget, b.shape, b.siting, b.advice = nil, nil, nil, nil, nil, nil
  local rec = storage.engineers[b.engineer]
  if rec and b.goal_id and M.released then M.released(rec, b.goal_id) end
end

local function drop(id)
  drop_ghosts(store().list[id])
  store().list[id] = nil
end

local function drop_where(fn)
  local list = store().list
  for _, id in ipairs(sorted.keys(list)) do
    if fn(list[id]) then drop(id) end
  end
end

-- What belongs to an engineer or a surface goes with it (core/kept.lua): its blocks, their ghosts not yet built, and so their
-- share of the bus.
function M.forget_engineer(rec)
  drop_where(function(b) return b.engineer == rec.id end)
end

function M.forget_surface(index, name)
  drop_where(function(b)
    local goal = goal_of(b)
    return (b.bus and b.bus.surface == index) or (goal and goal.surface == name) or false
  end)
end

-- The first thing `b` names that the game no longer has, or nil.
local function gone_in(b)
  if gone.is(b.goal) then return b.goal end
  -- (What the lines carry matters only to a block still being planned.)
  local planned = b.phase ~= "done"
  for _, t in ipairs({b.takes or {}, planned and b.left or {}, planned and b.totals or {}}) do
    for _, item in ipairs(sorted.keys(t)) do
      if gone.is(item) then return item end
    end
  end
  for _, l in ipairs(planned and b.bus and b.bus.lines or {}) do
    for _, item in pairs(l.lanes) do
      if gone.is(item) then return item end
    end
  end
  return gone.named(b)
end

-- After a change of mods: a block naming something gone keeps nothing of its plan. Where its goal goes on, the block waits
-- blocked, and resumed it is planned anew from where it was pointed; else it goes. (After goals.forget_missing.)
function M.forget_missing()
  local list = store().list
  for _, id in ipairs(sorted.keys(list)) do
    local b = list[id]
    local name = gone_in(b)
    if name then
      local goal, rec = goal_of(b), storage.engineers[b.engineer]
      local goes_on = goal and rec and goal.hung and goal.hung.block == id and goal.status ~= "CANCELLED" and not goal.gone
      drop(id)
      if goes_on then
        local belt = b.asked_belt and prototypes.entity[b.asked_belt] and b.asked_belt or nil
        local kit = kit_of(rec, game.forces[b.force])
        list[id] = {id = id, engineer = b.engineer, goal = b.goal, side = b.side, goal_id = b.goal_id, mark = b.mark, on = b.on, rate = b.rate or (b.lowered and b.lowered.asked), force = b.force,
          names = {pole = kit.pole, chest = kit.chest, belt = belt}, asked_belt = belt,
          phase = "blocked", started = game.tick, tries = 0}
        if goal.status ~= "BLOCKED" then
          goals.block(rec, goal, "NOT_MADE", {code = "gone_resume", name = name})
        end
      end
    end
  end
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
  b.tries, b.tried, b.told_way, b.why, b.job_error, b.resited, b.short, b.lacks, b.getting = 0, nil, nil, nil, nil, nil, nil, nil, nil
  b.rounds = nil
  if from == "taps" or from == "measure" then b.phase = from
  elseif b.todo then b.phase, b.made, b.ghosts = "ghosts", 0, {}
  else b.phase = b.mark and "read" or "find" end
  return true
end

-- Whether `o`'s bus is `b`'s: the same force, surface and direction, a line of it running where one of b's does.
local function same_bus(b, o)
  local a, c = b.bus, o.bus
  if not c or o.force ~= b.force or c.surface ~= a.surface or c.dir ~= a.dir then return false end
  for _, l in ipairs(c.lines) do
    local from, y = bus_read.tile_of(a, bus_read.center(c, l.from, l.y))
    local to = bus_read.tile_of(a, bus_read.center(c, l.to, l.y))
    for _, m in ipairs(a.lines) do
      if m.y == y and from <= m.to and to >= m.from then return true end
    end
  end
  return false
end

-- What our blocks not yet tapped will take off the lines of `self`'s bus.
local function promised(self)
  local out = {}
  for _, id in ipairs(sorted.keys(store().list)) do
    local b = store().list[id]
    if b ~= self and b.takes and same_bus(self, b) and not over(b) and b.phase ~= "cancel" and b.phase ~= "cancelled" and b.phase ~= "measure" then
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
    if o ~= b and o.site and o.site.taps and o.phase ~= "cancel" and o.phase ~= "cancelled" and same_bus(b, o) then
      for _, branch in ipairs(o.site.taps.branches) do
        if branch.splitter then
          local i, j = bus_read.tile_of(b.bus, bus_read.center(o.bus, branch.splitter, branch.y))
          for _, l in ipairs(b.bus.lines) do
            if l.y == j then out[#out + 1] = {block = o, x = i, y = j} end
          end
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
  return block_site.start(b.bus, b.block, b.names, b.mark, first and first.x, b.side)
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

block_parts.init({blocked = blocked, doing = doing, goal_of = goal_of})
block_taps.init({blocked = blocked, doing = doing, goal_of = goal_of})
phases.build, phases.taps, phases.cancel = block_parts.build, block_taps.taps, block_taps.cancel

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
    for _, f in ipairs(found) do each[#each + 1] = {x = math.floor(f.x), y = math.floor(f.y), items = f.items} end
    return blocked(b, {code = "which_main_bus", buses = each}, "WHICH_BUS")
  end
  b.mark, b.near = {x = found[1].x, y = found[1].y}, "the only main bus near home, by " .. spot(found[1])
  local goal = goal_of(b)
  if goal then goal.trace[#goal.trace + 1] = "hung from " .. b.near end
  b.phase = "read"
  doing(b, "reading " .. b.near)
end

function phases.read(b, rec)
  local e = rec.entity
  local bus, why = b.read, nil
  b.read = nil
  if not bus then bus, why = bus_read.read(e.surface, e.force, b.on or b.mark) end
  if not bus then return blocked(b, words.say(why), "NO_BUS") end
  b.bus = bus
  bus.surface = e.surface.index
  -- (Before the game minute the budget takes: a side this bus doesn't have is refused at once.)
  local wrong = b.side and select(2, block_site.side_of(bus, b.side))
  if wrong then return blocked(b, wrong, "WRONG_SIDE") end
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
  b.recipes = block_plan.search(b.goal, carried, e.force, e.surface, b.mark, b.recipe)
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
  if not found then
    if block_advice.wanted(b, why) then b.refusal, b.advice, b.phase = why, block_advice.start(why.made), "advice" return end
    return M.no_shape(b, rec, words.say(why) .. ". " .. bus_read.describe(b.bus) .. "." ..
      (missing and (bus_read.further_text(b.bus, why) .. empty_text(b.bus)) or ""), missing)
  end
  local e = rec.entity
  b.found = found
  b.budget = bus_budget.start(e.surface, e.force, b.bus, promised(b))
  b.phase = "budget"
  doing(b, "watching what the lines carry and what takes from them, for a game minute")
end

-- No block makes it for the parts beside it: which of them, on the bus, would do, and then the refusal.
function phases.advice(b, rec)
  local good = block_advice.step(b.advice, b, rec)
  if not good then return end
  local why = b.refusal
  why.tried, why.none, why.made = true, not good[1] or nil, good[1] and good or why.made
  b.advice, b.refusal = nil, nil
  M.no_shape(b, rec, words.say(why) .. ". " .. bus_read.describe(b.bus) .. ".")
end

function phases.budget(b, rec)
  -- (Saved in mid-search by an earlier build of this version, which kept it otherwise: watched anew.)
  if not (b.budget.feed or b.budget.unknown) then
    b.budget = bus_budget.start(rec.entity.surface, rec.entity.force, b.bus, promised(b))
    return
  end
  if not bus_budget.step(b.budget) then return end
  b.left, b.totals, b.budget = b.room or b.budget.left, b.budget.total, nil
  b.phase = "plan"
end

function phases.plan(b, rec)
  local e = rec.entity
  local pole = prototypes.entity[b.names.pole]
  -- (The force's production reads as empty until it has been looked at.)
  if not supply.look_over(rec) then return end
  local ctx, has = had(rec, e.force)
  local tier = goals.part_tier(e.force, ctx, has, has)
  local found
  found, b.tier_note = block_plan.had(b.found, e.force, e.surface, tier)
  local spec, why = block_plan.spec{item = b.goal, bus = b.left, force = e.force, surface = e.surface, center = b.mark,
    belt = b.names.belt, rate = b.rate, upto = b.lowered and b.lowered.asked, found = found, can = function(name) return tier(name) == 0 end,
    pole = poles.facts(pole, "normal")}
  if not spec then return M.no_shape(b, rec, why) end
  b.shape = block_shape.start(spec)
  b.phase = "shape"
end

-- No block makes this: the goal's usual column instead (block_goal sets M.column), else it is said. `missing`: only for
-- want of items the bus doesn't carry. A bus somebody pointed at isn't traded for machines fed by hand: the goal waits. With the mark
-- beside it (`b.on`) they may have meant the ground: the usual way there. Where that is blocked too, the bus's reason is the answer.
function M.no_shape(b, rec, why, missing)
  local reason = why
  why = words.say(why) -- (from here on only said, but to `blocked`)
  local pointed = not b.auto and not b.near
  if pointed and missing and not b.on then return blocked(b, {code = "bus_not_carried", because = why}, "NOT_ON_BUS") end
  if b.auto then
    if not M.next_bus(b) then blocked(b, reason) end
    return
  end
  local goal = goal_of(b)
  if not (goal and M.column) then return blocked(b, reason) end
  -- (A bus found near home doesn't say where the column goes.)
  local done, codes = M.column(rec, goal, why, pointed and b.mark or nil, pointed)
  if not done then
    if missing then return blocked(b, {code = "bus_not_carried", because = why}, "NOT_ON_BUS") end
    return blocked(b, {code = "no_way_either", because = why, codes = codes}, "NO_SHAPE")
  end
  b.phase, b.why = "cancelled", why
  b.search, b.recipes, b.budget, b.shape, b.siting, b.advice = nil, nil, nil, nil, nil, nil
end

M.cure = block_words.cure -- (test bus)

function phases.shape(b, rec)
  local search = b.shape
  if not block_shape.step(search) then return end
  if not search.block then
    if search.short and search.short.lines then
      local item = search.short.limit
      local needs = b.rate and select(2, rates.counts(search.spec.plan, b.rate))[item]
      -- (Less than asked but something: planned again for what the lines give, and said.)
      if b.rate and (b.left[item] or 0) > 0 then
        b.lowered = {asked = b.rate, item = item, gives = b.left[item]}
        b.rate, b.shape, b.phase = nil, nil, "plan"
        return
      end
      local dead = bus_feed.dead_text(rec.entity.surface, b.bus, b.totals, select(2, rates.counts(search.spec.plan, 1)))
      return blocked(b, (dead or words.say(search.why) .. "; " .. block_words.too_little(item, b.left[item] or 0, needs) .. "; " ..
        block_words.cure(b, item) .. "; " .. block_words.lines(b)), "RATE_LIMIT")
    end
    -- (Refused as asked by the block's own size or check: planned again for what does fit, and said.)
    if b.rate then
      local many = search.short and search.short.limit == "machines"
      b.lowered = {asked = b.rate, why = many and {code = "too_many_for_block"} or search.why}
      b.rate, b.shape, b.phase = nil, nil, "plan"
      return
    end
    if block_advice.wanted(b, search.why) then b.refusal, b.advice, b.phase = search.why, block_advice.start(search.why.made), "advice" return end
    return M.no_shape(b, rec, search.why)
  end
  b.block = search.block
  local low, less = b.lowered, nil
  if low and b.block.rate < low.asked - 1e-6 then
    -- (What a smaller count was taken for comes first: the lines may have allowed more than the block itself holds.)
    local own = b.block.instead_of and b.block.instead_of.why or low.why
    -- (A check's figure is a bigger block's, not the one built.)
    if own and own.code == "held_to" then own = {code = "bigger_block", because = own} end
    own = own and words.say(own)
    if own then
      less = string.format("one block beside this bus makes %.2f/s of the %.2f/s of %s asked at most (%s): built for that",
        b.block.rate, low.asked, b.goal, own)
    else
      less = string.format("%s has at most %.1f/s to spare on a line (%s), enough for %.2f of the %.2f/s of %s asked: built for that",
        low.item, low.gives, block_words.CEILING, b.block.rate, low.asked, b.goal)
    end
  elseif b.block.part then
    less = block_words.part(b, b.block.part)
  end
  local _, takes = rates.counts(search.spec.plan, b.block.rate)
  b.product_recipe = search.spec.plan.steps[b.goal].recipe
  b.step_recipes = {} for _, step in pairs(search.spec.plan.steps) do b.step_recipes[step.recipe] = true end -- (a set)
  b.machines = 0
  for _, element in ipairs(b.block.entities) do
    if element.kind == "machine" then b.machines = b.machines + 1 end
  end
  b.takes = {} for _, branch in ipairs(b.block.branches) do b.takes[branch.item] = takes[branch.item] end
  b.shape = nil
  local said = {}
  for _, text in ipairs({less or false, b.tier_note or false, block_words.warning(b) or false}) do if text then said[#said + 1] = text end end
  -- (A part that is a whole sentence already has its full stop: the joining gives the one between two.)
  for i = 1, #said - 1 do said[i] = (said[i]:gsub("%.$", "")) end
  b.warning = said[1] and table.concat(said, ". ") or nil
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

function phases.site(b, rec)
  -- (What follows a found site, the look for power above all, gets ticks of its own.)
  if b.siting then
    if not b.siting.done then
      block_site.step(b.siting, rec)
      return
    end
    if not (b.siting.site or b.siting.code) then b.siting = site_search(b) return end -- (refused under an older mod, its code in the words: searched again)
    if not b.siting.site then return blocked(b, b.siting.refusal, b.siting.code) end
    b.site, b.siting, b.run = b.siting.site, nil, nil
    local sited = goal_of(b)
    if sited and sited.hung then sited.hung.stands = bus_read.side_name(b.bus, b.site.side) end
  end
  local run, why, looking, code = power(b, rec)
  if looking then return end
  if not run then return blocked(b, why, code) end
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
  for _, p in ipairs(run) do add(p.name, p.position, 0) end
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
    for _, p in ipairs(run) do boxes[#boxes + 1] = geometry.box_around(p.position, prototypes.entity[p.name].tile_width / 2) end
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
  -- (What nothing here gives is said now, all at once, not when the building stops for it.)
  local lack = jobs.bill_lacks(rec, bill)
  if lack then
    gui.note(rec.id, b.goal .. " block: nothing here gives me " .. lack .. ". Bring it to a chest you give me; I build what I can meanwhile")
  end
  doing(b, "building it by hand" .. (lack and (" (nothing here gives me " .. lack .. ")") or ""))
end

function phases.ghosts(b, rec)
  local e = rec.entity
  for i = b.made + 1, math.min(#b.todo, b.made + GHOSTS_AT_ONCE) do
    local t = b.todo[i]
    local goal = goal_of(b)
    -- (What a player took out stays out.)
    local out = goal and parts.removed_at(goal, t.position)
    local there = out or standing(e.surface, e.force, t.name, t.position, t.dir)
    if not there and (not util.can_build(e.surface, e.force, t.name, t.position, t.dir) or claims.ghost_in_way(e.surface, t.name, t.position, t.dir)) then
      -- (Someone built there since the site was chosen: ours go, and another place is looked for, once.)
      block_parts.scrap(b, b.ghosts)
      if b.resited then return blocked(b, {code = "block_built_over", at = t.position}, "NO_ROOM") end
      b.resited, b.todo, b.ghosts = true, nil, nil
      if goal and goal.hung then goal.hung.boxes = {}; goals.touch(goal, rec.id) end
      b.siting = site_search(b)
      b.phase = "site"
      return
    end
    local ghost = not there and e.surface.create_entity{name = "entity-ghost", inner_name = t.name, force = e.force, position = t.position,
      direction = t.dir * 4, tags = {aie_block = b.id}, raise_built = true}
    if ghost == nil then
      block_parts.scrap(b, b.ghosts)
      return blocked(b, {code = "block_not_placed", name = t.name, at = t.position})
    end
    if ghost then
      if t.recipe then ghost.set_recipe(t.recipe) end
      block_parts.cut(b, ghost)
      b.ghosts[#b.ghosts + 1] = ghost
      b.ghost_t = b.ghost_t or {}
      b.ghost_t[#b.ghosts] = i -- (which of b.todo it is: bound once it stands)
    end
  end
  b.made = b.made + GHOSTS_AT_ONCE
  if b.made >= #b.todo then b.phase = "build" end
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
      out[#out + 1] = {block = o.id, x = tap.x, y = tap.y, made = (block_watch.look(o, rec))}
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
      local per_s = (block_watch.look(other, rec) - o.made) / secs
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
    local made, used = block_watch.look(b, rec)
    b.sample = {tick = game.tick, made = made, used = used, dry = {}, at = {}, looks = 0, next = game.tick + LOOK, above = above(b)}
    return
  end
  local over_window = game.tick - s.tick >= WINDOW
  if not over_window and game.tick < s.next then return end
  local made, used, dry = block_watch.look(b, rec)
  s.at = s.at or {} -- (a measure under way from an earlier build of this version)
  for item, at in pairs(dry) do s.dry[item], s.at[item] = (s.dry[item] or 0) + 1, at end
  s.looks = s.looks + 1
  s.next = game.tick + LOOK
  if not over_window then return end
  local secs = (game.tick - s.tick) / 60
  local per_s = (made - s.made) / secs
  b.sample = nil
  -- (With its chest full the machines stand: what they made says nothing of them, and no rate is kept from it.)
  local full = per_s < GOOD * b.block.rate and block_watch.chest_full(b, rec.entity)
  local text
  if full then
    per_s = b.block.rate
    text = string.format("%s: %d machines hung from %s; its chest is full, so they make only what is taken from it (%.2f/s planned)",
      b.goal, b.machines, b.near or "the bus", per_s)
  else
    goal.tasks[#goal.tasks].measured, goal.tasks[#goal.tasks].over = per_s * 60, game.tick - s.tick
    text = string.format("%s: %d machines hung from %s, measured %.2f/s of %.2f/s planned", b.goal, b.machines,
      b.near or "the bus", per_s, b.block.rate)
  end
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
      b.short = block_words.gave_less(rec.entity.surface, worst, s.at[worst], gives, b.takes[worst]) ..
        string.format(": it runs at %.2f/s; ", per_s) .. block_words.cure(b, worst)
    else
      b.short = "none of its bus items ran short: look at its power and machines"
    end
    text = text .. ". " .. b.short
  elseif b.warning then
    text = text .. ". " .. b.warning
  end
  text = text .. starved_above(b, s.above, secs)
  if b.side then text = text .. ". It stands " .. b.side .. " of the bus" end
  if goal.hung then goal.hung.short = b.short end
  for _, t in ipairs(goal.tasks) do t.status = "COMPLETE" end
  b.phase = "done"
  goals.finish(rec, goal, "COMPLETE", text)
  block_watch.start(b, per_s, not b.short and M.measured ~= nil and M.measured(rec, goal) > 0)
end

-- A step of every block that is under way. Its engineer dead or away: it waits.
function M.tick()
  local all = storage.blocks
  if not all then return end
  -- (One watched block a look.)
  if game.tick % 60 == 0 and M.released and M.measured then
    for _, id in ipairs(sorted.keys(all.list)) do
      local b = all.list[id]
      if b.phase == "done" and (b.watch == nil or b.watch and game.tick >= b.watch.next) then
        local ok, err = pcall(block_watch.watch, b, goal_of, M.released, M.measured)
        if not ok then
          b.watch = false
          util.unexpected("watching the " .. tostring(b.goal) .. " block", err)
        end
        break
      end
    end
  end
  for _, id in ipairs(sorted.keys(all.list)) do
    local b = all.list[id]
    if (b.phase == "done" or b.phase == "measure") and b.todo and game.tick % 60 == 0 then
      local rec, goal = storage.engineers[b.engineer], goal_of(b)
      if goal and goals.running(goal) and rec and rec.entity
          and rec.entity.valid and rec.entity.surface.name == goal.surface then
        local ok, err = pcall(function()
          if b.tap_parts then block_parts.taps_news(b, rec, goal) end
          if goal.lost or block_parts.due(goal) then block_parts.mend(b, rec, goal) end
        end)
        if not ok then
          goal.lost = nil
          util.unexpected("building the " .. b.goal .. " block's parts again", err)
        end
      end
    end
    -- (How a job of the block's ended, read once: why it failed, or nil; or it was cut off, which isn't a try.)
    local worker = storage.engineers[b.engineer]
    local last = worker and worker.last_end
    if last and last.block == b.id and b.heard ~= last.tick then
      b.heard = last.tick
      if last.cut then b.tries, b.tried = math.max(b.tries - 1, 0), nil elseif last.churned and not over(b) then blocked(b, last.why, "LAYOUT_CONFLICT") else b.job_error = last.why end
    end
    if not over(b) and b.phase ~= "cancelled" then
      local rec = storage.engineers[b.engineer]
      local goal = goal_of(b)
      -- (A goal paused, stopped or gone: nothing of it moves; a cancelled one only takes its taps out.)
      local runs = not b.goal_id or b.phase == "cancel" or (goal and goals.running(goal))
      if runs and rec and rec.entity and rec.entity.valid and rec.entity.surface.name == (goal and goal.surface or rec.entity.surface.name) then
        -- (An error here would stop everybody's game: the block is blocked and the log says it.)
        local ok, err = pcall(phases[b.phase], b, rec)
        if not ok then
          util.unexpected("block " .. b.goal .. ", " .. b.phase, err)
          blocked(b, type(err) == "table" and tostring(err.message) or tostring(err), "EXECUTOR_ERROR")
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
