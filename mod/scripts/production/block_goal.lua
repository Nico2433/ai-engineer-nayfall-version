-- `goal add` hung from a standing bus (docs/plans/bus-blocks.md, section 8): whether it is, and its goal in the ledger.
-- block_build.lua drives it; the goal is where pause, stop, cancel and resume reach it and where it reports. With no place
-- named it is the only main bus near home (bus_find.lua). With no bus under the mark or beside it (bus_at), or a goal no block's
-- shape can make, the goal is the usual column.
-- Keep-busy hangs its own too (M.auto, M.offer; "keep-busy hangs its own goals" in the plan): it never asks, a refusal is
-- its usual way, and what it fed by hand stops being fed once the block gives the rate.
local words = require("scripts.words.init")
local handcraft = require("scripts.core.handcraft")
local util = require("scripts.core.util")
local where = require("scripts.core.where")
local sorted = require("scripts.core.sorted")
local marks = require("scripts.crew.marks")
local goals = require("scripts.production.goals")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local bus_read = require("scripts.production.bus_read")
local bus_find = require("scripts.production.bus_find")
local block_build = require("scripts.production.block_build")
local block_site = require("scripts.production.block_site")
local block_parts = require("scripts.production.block_parts")
local base_supply = require("scripts.job.base_supply")
local milestones = require("scripts.knowledge.milestones")
local news = require("scripts.crew.news")

local M = {}

goal_kinds.add("hung", {
  unsupplied = true, tells_fed = true, not_again = true,
  -- (Its ground and its taps' tiles.)
  boxes = function(goal, out)
    for _, box in ipairs(goal.hung.boxes or {}) do out[#out + 1] = box end
  end,
  -- (Its output chest is a source.)
  reserves = function(goal, area)
    for _, box in ipairs(goal.hung.boxes or {}) do area(box, true) end
  end,
  holds = function() return true end,
  outputs = function(goal, add)
    local b = block_build.get(goal.hung.block)
    for _, t in ipairs(b and b.names and b.todo or {}) do
      if t.name == b.names.chest then add(t.position) end
    end
  end,
  -- (Built once it is measured: taps and all.)
  going_up = function(goal)
    local b = block_build.get(goal.hung.block)
    return b ~= nil and b.phase ~= "measure" and b.phase ~= "done"
  end,
  -- (A block that waits for a part goes on when it comes: block_parts.lacking.)
  again = function(rec, goal)
    local b = block_build.get(goal.hung.block)
    return b ~= nil and b.lacks ~= nil and block_parts.arrived(b, rec) and block_build.resume(goal)
  end,
  resume = function(goal) return block_build.resume(goal) end,
  -- (block_build.lua does its work and measures it.)
  decide = function(_, _, goal) return nil, goal.status == "ACTIVE" and goal.hung.doing or nil end,
  measure = function() end,
  view = function(goal, d)
    d.fed = "from the bus's lines, by a block of machines hung beside it"
    d.now = goal.status == "ACTIVE" and goal.hung.doing or nil
    d.warning, d.problem = goal.hung.warning, goal.hung.short and words.say(goal.hung.short)
    d.side = goal.hung.stands and ("the block stands " .. goal.hung.stands .. " of the bus") or
      goal.hung.side and ("asked for " .. goal.hung.side .. " of the bus")
  end,
  task = function(t)
    if t.kind == "BUILD" then return "hang a block making " .. t.item .. " from the bus" .. (t.rate > 0 and (" (" .. util.rate_text(t.rate) .. ")") or "") end
  end,
})

local NEAR = 8 -- tiles from a bus's outer lines that still mean that bus
local BESIDE = 32 -- and for a mark on the ground beside it, where the block should go ("on that side of the bus")
local RATE_AGAIN = 15 * 3600 -- ticks before keep-busy asks again after the lines had too little to spare
local OFFER_EVERY = 600 -- ticks between two looks for something of keep-busy's to hang

-- Whether `p` is within `tiles` (NEAR) of the bus.
local function by(bus, p, tiles)
  local i, j = bus_read.tile_of(bus, p)
  tiles = tiles or NEAR
  return j >= bus.lines[1].y - tiles and j <= bus.lines[#bus.lines].y + tiles and
    i >= bus.extent.from - tiles and i <= bus.extent.to + tiles
end

-- The bus a mark at `p` means: the one it is on, else the one it is beside, with the place on that one where it is read.
local function bus_at(e, p)
  local bus = bus_read.read(e.surface, e.force, p)
  if bus and by(bus, p) then return bus end
  return bus_find.beside(e.surface, e.force, p, BESIDE)
end

local function pinged(rec, bus, tiles)
  for _, p in ipairs(marks.recalled(rec)) do
    if p.surface == rec.entity.surface.name and by(bus, p, tiles) then return true end
  end
  return false
end

-- Whether a goal for `item` stands, hung or not.
local function has_goal(rec, item)
  for _, g in ipairs(goals.here(rec)) do
    if g.item == item and g.status ~= "CANCELLED" then return true end
  end
end

local function same_goal(rec, item)
  for _, g in ipairs(goals.here(rec)) do
    if g.hung and g.item == item and g.status ~= "CANCELLED" then return g end
  end
end

local function create(rec, item, at, rate, origin, recipe, side, on, bus)
  local e = rec.entity
  local goal = goals.add_custom(rec, {kind = "automate", item = item, rate = rate or 0, origin = origin,
    surface = e.surface.name, force = e.force.name, key = "hung:" .. item .. ":" .. e.surface.name, status = "ACTIVE",
    trace = {at and "hung from the bus at (" .. math.floor(at.x) .. "," .. math.floor(at.y) .. ")" or "no place named"},
    created = game.tick, hung = {boxes = {}, doing = at and "reading the bus" or "looking for a main bus near home", looking = not at or nil, recipe = recipe, side = side},
    tasks = {{kind = "BUILD", target = item, item = item, executor = "hung", rate = rate or 0},
      {kind = "VERIFY", target = item, rate = rate or 0}}})
  goal.hung.block = block_build.start(rec, {item = item, x = at and at.x, y = at and at.y, on = on, bus = bus, rate = rate and rate / 60,
    goal_id = goal.id, auto = origin == "AUTONOMOUS" or nil, recipe = recipe, side = side})
  return goal
end

-- A goal of keep-busy's whose machines the engineer feeds by hand.
local function hand_fed(g)
  return g.origin == "AUTONOMOUS" and goals.takes_supply(g) and not (g.block and g.block.bus)
end

-- Whether what stands for `item` here rules a block of keep-busy's out: any goal but its own hand-fed ones (one cancelled
-- counts only when somebody cancelled it).
local function standing(rec, item)
  for _, g in ipairs(goals.here(rec)) do
    if g.item == item then
      if g.status == "CANCELLED" then
        if g.owner_cancelled then return true end
      elseif not hand_fed(g) or g.status == "BLOCKED" and goals.holds(g) then return true end
    end
  end
  return false
end

local function refusal_key(rec, item) return rec.entity.force.name .. "|" .. rec.entity.surface.name .. "|" .. item end

-- What a refusal was decided on: the research, and the belts near home (a bus that changed has other ones). `seen`: one
-- look's table, so that the belts are counted once in it.
local function decided_on(rec, seen)
  local e = rec.entity
  seen.belts = seen.belts or bus_find.belt_count(e.surface, e.force, where.home(rec))
  return milestones.research_rev(e.force) .. "|" .. seen.belts
end

-- Keep-busy wants `item` at `rate` a minute. A goal hung from a bus near home; nil: its usual way; "wait": another block is
-- being built, and this one could be hung after it. `stall`: ticks without progress after which the usual way goes on.
local function auto(rec, item, rate, stall, seen)
  local e = rec.entity
  if not (prototypes.item[item] and base_supply.may_tap()) or standing(rec, item) then return nil end
  local recipe = handcraft.enabled_for(e.force, item)
  if not recipe then return nil end
  for _, i in ipairs(recipe.ingredients) do
    if i.type == "fluid" then return nil end
  end
  local refused = (storage.bus_refused or {})[refusal_key(rec, item)]
  if refused and not (refused.till and game.tick >= refused.till) and refused.on == decided_on(rec, seen) then return nil end
  if not bus_find.possible(e.surface, e.force, where.home(rec)) then return nil end
  local busy = block_build.building(e.force.name)
  if busy then
    if game.tick - busy >= stall then return nil end
    return "wait"
  end
  return create(rec, item, nil, rate, "AUTONOMOUS")
end

-- (Keep-busy goes on whatever happens here: an error is logged and the item made the usual way.)
function M.auto(rec, item, rate, stall, seen)
  local ok, got = pcall(auto, rec, item, rate, stall, seen or {})
  if ok then return got end
  util.unexpected("bus goal " .. item, got)
  return nil
end

-- Whether a bus may stand near home for a goal that is an item's, fed by hand.
function M.bus_near(rec, goal)
  local e = rec.entity
  return goal.kind == "automate" and prototypes.item[goal.item] ~= nil and base_supply.may_tap()
    and bus_find.possible(e.surface, e.force, where.home(rec))
end

-- What keep-busy feeds by hand and a bus could give: one hung beside it, at most. Its goals are already under way or done,
-- so none of the places that add goals comes by them again.
function M.offer(rec, stall)
  if game.tick - (rec.bus_offered or -OFFER_EVERY) < OFFER_EVERY then return end
  rec.bus_offered = game.tick
  local seen = {}
  for _, g in ipairs(goals.here(rec)) do
    if hand_fed(g) and not g.tag and goals.running(g) then
      local got = M.auto(rec, g.item, g.rate, stall, seen)
      if got == "wait" then return end
      if got then return got end
    end
  end
end

-- A block of keep-busy's refused before anything was placed: its goal goes, and the usual way takes the item.
function M.refused(rec, goal, why, code, kind)
  storage.bus_refused = storage.bus_refused or {}
  local key = refusal_key(rec, goal.item)
  local last = storage.bus_refused[key] or {}
  -- (`said`: a record from before 0.3.0, told by its sentence: taken as told, whatever is refused now.)
  local told = last.said or last.kind == kind
  storage.bus_refused[key] = {on = decided_on(rec, {}), kind = kind,
    till = code == "RATE_LIMIT" and game.tick + RATE_AGAIN or nil}
  goals.cancel(rec.id, goal)
  goal.reason = words.say({code = "not_hung", because = why})
  -- (Asked again and answered the same: not said again.)
  if not told then news.tell(rec, goal.item .. " isn't hung from the bus (" .. why .. "): made the usual way.") end
end

-- A block of keep-busy's has its place.
function M.accepted(rec, goal, from)
  news.tell(rec, "Hanging a block for " .. goal.item .. " from " .. from .. ".")
end

-- A block at its rate: keep-busy stops feeding its own hand-fed machines for the item. They stay where they are. How many
-- goals it stands in for now.
function M.measured(rec, hung)
  local n = 0
  for _, g in ipairs(goals.list(rec.id)) do
    -- (One paused with keep-busy off too: it mustn't start again when it's turned on. A blocked one too, the dry bus may
    -- have starved it: planned again later, it would be fed beside the block.)
    if g ~= hung and hand_fed(g) and g.item == hung.item and g.surface == hung.surface and not g.superseded
        and (goals.running(g) or g.status == "BLOCKED" or (g.status == "PAUSED" and g.paused_from)) then
      goals.stand_in(rec.id, g, hung.id, "the block on the bus makes it now")
      n = n + 1
    end
  end
  return n
end

-- The block no longer gives it (cancelled, or run dry): what it stood in for is fed again, once keep-busy is on.
function M.released(rec, goal_id)
  local busy = (storage.keep_busy or {})[rec.id]
  for _, g in ipairs(goals.list(rec.id)) do
    if g.superseded == goal_id and g.status == "PAUSED" then
      goals.stand_down(rec.id, g, busy)
    end
  end
end

-- Whether `at` names the place `before` (what somebody pointed at first).
local function same_place(at, before)
  return before ~= nil and math.abs(at.x - before.x) < 1 and math.abs(at.y - before.y) < 1
end

-- A goal for `item` hung from the bus at `at` (a position, or nil: the asker's last ping, else the bus near home, looked
-- for over some ticks), at `rate` a minute (or nil), by `recipe` (or nil: the planner's choice), on the bus's `side` (compass,
-- or nil: the ping's, else where there is room).
-- Returns the goal and whether it was there already; nil for the usual column, with why when a place was named.
function M.try(rec, item, at, rate, recipe, side)
  local e = rec.entity
  -- (One that doesn't exist: the usual way says which do.)
  if recipe and not (prototypes.recipe[recipe] and not prototypes.recipe[recipe].hidden) then return nil end
  local there = same_goal(rec, item)
  local function ping()
    for _, p in ipairs(marks.recalled(rec)) do
      if p.surface == e.surface.name then return {x = p.x, y = p.y} end
    end
  end
  -- (A side the bus at hand doesn't have is refused at once, before anything standing is touched; a bus found later is
  -- checked when it is read.)
  if side then
    local p = at or ping() or there and block_build.pointed(there)
    local bus = p and bus_at(e, p)
    if bus then
      local ok, wrong = block_site.side_of(bus, side)
      if not ok then util.fail("WRONG_SIDE: " .. words.say(wrong)) end
    end
  end
  local before
  if there then
    if there.status == "PAUSED" then goals.take_up(rec.id, there) end -- (a blocked one paused comes back blocked, below)
    local b = block_build.get(there.hung.block)
    -- (What was asked before, or any step's of the block once it is planned.)
    local other = recipe and recipe ~= there.hung.recipe and not (b and b.step_recipes and b.step_recipes[recipe])
        and recipe ~= (b and b.product_recipe or not there.hung.recipe and item)
    local elsewhere = side and side ~= (there.hung.side or there.hung.stands)
    -- (A blocked one with something of it standing goes on with it, unless another place or recipe is named.)
    if there.status ~= "BLOCKED" or not (other or elsewhere) and (not at or same_place(at, block_build.pointed(there))) and goals.go_on(rec, there) then
      if other then
        util.fail("Goal " .. there.id .. " already hangs a block for " .. item .. ": cancel it, then add again with this recipe")
      end
      if elsewhere then
        util.fail("Goal " .. there.id .. " already hangs a block for " .. item .. ": cancel it, then add again with side " .. side)
      end
      -- (Keep-busy's own, asked for: the owner's from here.)
      there.origin = "PLAYER"
      block_build.owned(there)
      return there, true
    end
    before = block_build.pointed(there)
    recipe, side = recipe or there.hung.recipe, side or there.hung.side
    block_build.cancel(there) -- (first: it reads which parts a player took, which cancel forgets)
    goals.cancel(rec.id, there)
    there.owner_cancelled = nil
  end
  at = at or ping()
  -- (Asked again with no place and no ping left: where it was pointed before.)
  at = at or before
  if not prototypes.item[item] then return nil end
  local bus, on
  if at then
    bus, on = bus_at(e, at)
    if not bus then
      return nil, nil, {code = "no_bus_near", tiles = BESIDE, x = math.floor(at.x), y = math.floor(at.y)}
    end
    if not base_supply.may_tap() and not pinged(rec, bus, on and BESIDE) then
      util.fail("Tapping that bus takes the base's production, which the map setting ai-engineer-use-force-production has off. " ..
        "Your owner can ping the bus and ask again, or turn the setting on.")
    end
  else
    -- (Nobody pointed at a bus: none is tapped with the base's production off, and a standing goal isn't asked twice.)
    if has_goal(rec, item) or not base_supply.may_tap() then return nil end
    if not bus_find.possible(e.surface, e.force, where.home(rec)) then
      return nil, nil, {code = "no_main_bus", tiles = bus_find.RADIUS}
    end
  end
  return create(rec, item, at, rate, "PLAYER", recipe, side, on, bus), false
end

-- No block's shape makes it after all: the same goal, id and all, becomes the usual column, told why. `or_not`: only when that way
-- is open; else false and the codes of what blocks it, and the goal is as it was.
function M.column(rec, goal, why, at, or_not)
  local list = goals.list(rec.id)
  local id, created, hung, recipe = goal.id, goal.created, goal.hung, goal.hung and goal.hung.recipe
  if goal.hung and goal.hung.side then why = words.say({code = "side_means_nothing", because = why, side = goal.hung.side}) end
  goals.cancel(rec.id, goal)
  goal.hung = nil
  local ok, new, stood = pcall(goals.add, rec, goal.item, goal.rate > 0 and goal.rate or nil, "PLAYER", recipe)
  if not ok then util.unexpected("goal " .. goal.item, new) end
  if not ok and not (type(new) == "table" and new.expected) then error(new, 0) end
  local function drop()
    for i = #list, 1, -1 do
      if list[i] == new then table.remove(list, i) end
    end
  end
  if or_not and (not ok or new.status == "BLOCKED") then
    local codes = {}
    for _, b in ipairs(ok and new.blockers or {}) do codes[b.code or "NO_SHAPE"] = true end
    if ok and not stood then drop() goals.cancel(rec.id, new) end
    goal.hung = hung
    goals.take_up(rec.id, goal)
    return false, sorted.keys(codes)
  end
  if not ok then
    goals.blocked(goal, {{code = "NO_SHAPE", text = why}})
    return true
  end
  -- (A goal that stood makes it already: that one stays as it is, and this one stays cancelled, naming it.)
  if stood then
    goal.reason = words.say({code = "not_hung", because = why, made_by = new.id})
    goals.touch(goal, rec.id)
    local already = goal.item .. " isn't hung from the bus (" .. why .. "): goal " .. new.id .. " makes it already"
    news.tell(rec, already .. ".")
    goals.news(rec.id, goal, "NOT_HUNG: " .. already .. ".", false, "goal_note")
    return true
  end
  drop()
  local status = new.status
  goals.cancel(rec.id, new)
  for k in pairs(goal) do goal[k] = nil end
  for k, v in pairs(new) do goal[k] = v end
  goal.id, goal.created, goal.status, goal.site = id, created, status, at
  goal.trace[#goal.trace + 1] = "not hung from the bus: " .. why
  goal.not_hung = why -- (goals.describe says it for as long as the goal stands)
  goals.touch(goal, rec.id)
  -- (on_change reports to the app too, as goal_blocked for anything not COMPLETE: for one that goes on, only the line.)
  local said = goal.item .. " isn't hung from the bus (" .. why .. "): built the usual way"
  if goal.status == "ACTIVE" then
    news.tell(rec, said:sub(1, 1):upper() .. said:sub(2) .. ".")
    goals.news(rec.id, goal, "NOT_HUNG: no bus block for it (" .. why .. "). It is built the usual way instead, not from the bus, and goes on: goal status " ..
      goal.id .. " says how it is fed.", false, "goal_note")
  elseif goals.on_change then goals.on_change(rec, goal, said) end
  return true
end

-- What keep-busy asks (`auto`, `offer`) when it chooses for itself.
-- Off for now: on a copy of the owner's base it made less with it (docs/plans/bus-blocks.md, "Keep-busy hangs its own goals").
local BY_ITSELF = false
M.by_itself = BY_ITSELF and M or {auto = function() end, offer = function() end}

block_build.column, block_build.refused, block_build.measured, block_build.released, block_build.accepted =
  M.column, M.refused, M.measured, M.released, M.accepted

return M
