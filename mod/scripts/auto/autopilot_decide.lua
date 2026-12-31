-- What keep-busy does with a free engineer: goal_work and autonomous (goals' next job, science kept going), decide (the order of everything), and the held order's refuelling trip (cut_for_fuel, fuel_order).

local classes = require("scripts.words.classes")
local locate = require("scripts.core.where")
local research_own = require("scripts.production.research_own")
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local claims = require("scripts.production.claims")
local jobs = require("scripts.job.jobs")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local pollution = require("scripts.auto.pollution")
local bus = require("scripts.production.bus")
local ap_core = require("scripts.auto.autopilot_core")
local id = ap_core.id
local stash = require("scripts.production.stash")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_upkeep = require("scripts.auto.autopilot_upkeep")
local keep_fed = require("scripts.auto.autopilot_keep")
local ap_build = require("scripts.auto.autopilot_build")
local ap_place = require("scripts.auto.autopilot_place")
local ap_steam = require("scripts.auto.autopilot_steam")
local ap_science = require("scripts.auto.autopilot_science")
local ap_build_order = require("scripts.auto.autopilot_build_order")
local ap_electric = require("scripts.auto.autopilot_electric")
local ap_ore_lines = require("scripts.auto.autopilot_ore_lines")
local ap_defend = require("scripts.auto.autopilot_defend")
local ap_helpers = require("scripts.auto.autopilot_helpers")
local feed = require("scripts.job.feed")
local MAX_FAILS = ap_core.MAX_FAILS
local REFUEL = feed.levels("furnace").refuel
local WOOD_RESERVE = ap_core.WOOD_RESERVE
local state = ap_core.state
local note = ap_core.note
local tell = ap_core.tell
local open = ap_core.open
local survey = ap_survey.survey
local mine = ap_actions.mine
local maintenance = ap_upkeep.maintenance
local build = ap_build.build
local repair = ap_build.repair
local unlocked = ap_place.unlocked
local more_power = ap_steam.more_power
local upgrade = ap_steam.upgrade
local feed_boilers = ap_steam.feed_boilers
local coal_mine = ap_steam.coal_mine
local more_science = ap_science.more_science
local next_goal = ap_build_order.next_goal
local later_steps = ap_build_order.later_steps
local gears = ap_build_order.gears
local power_load = ap_electric.power_load
local ore_lines = ap_ore_lines.ore_lines
local defend = ap_defend.defend
local turret_ammo = ap_defend.turret_ammo
local gun_ammo = ap_defend.gun_ammo
local radar = ap_defend.radar
local scout = ap_defend.scout
local rebuild = require("scripts.auto.autopilot_rebuild").rebuild
local block_goal = require("scripts.production.block_goal")
local parts = require("scripts.knowledge.parts")
local H = ap_helpers.H
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- Science packs keep-busy automates by itself once the build order is done, per minute.
local AUTO_RATE = 10

-- Ticks between looks for a technology while there is none to research.
local PICK_EVERY = 600

-- Whether `goal` stood whole once, so that what is missing of it now is waited for. Not whether anything of it stands: one half
-- built whose parts can't be had is blocked with its bill, for the player to bring it, and finished where it is. (A farm has no
-- such mark, and its tower plants as soon as it stands: there it is whether anything does.)
local function stood_once(goal)
  return (goal.block and goal.block.placed) or (goal.outpost and (goal.outpost.drills_built or 0) > 0) or (goal.farm and parts.stands(goal))
end

-- The next job for goals from `origin`, or nil and what the first of them waits for.
local function goal_work(rec, w, origin, keep_busy)
  local why
  cells.watch_piped(rec, keep_busy, H)
  local list = goals.hurt(rec, keep_busy)
  for _, goal in ipairs(goals.runnable(rec, keep_busy)) do list[#list + 1] = goal end
  for i, goal in ipairs(list) do
    local held = goal.waiting and game.tick < (goal.waiting.till or 0) and goal.waiting.text
    if goal.origin == origin and held then
      why = why or held
    elseif goal.origin == origin then
      -- (An error in one goal is that goal's: it is blocked, looked at again later, and those behind get their turn.)
      local ok, action, waiting = pcall(cells.decide, rec, w, goal, H)
      if not ok then
        util.unexpected("goal " .. goal.item, action)
        goals.block(rec, goal, "EXECUTOR_ERROR", type(action) == "table" and tostring(action.message) or tostring(action))
        action = nil
      end
      -- (Its machines have stood a while without giving its rate: what is short, once.)
      if goal.slow_says then
        tell(rec, goal.slow_says .. (goal.origin == "PLAYER" and "." or ". I stay on it and go on with the next."))
        goal.slow_says = nil
      end
      -- (The parts of something it waits for that can't be got: blocked with that bill, not waited for for ever. Only before
      -- anything stands: planning a built one again is another matter, its wait stays a wait.)
      local unmade = not action and rec.unmade
      -- (With a plan, what is asked is what still has to go up of it, as when it is taken up again: goals.take_again.)
      local bill = unmade and unmade.tick == game.tick and unmade.bill and (goals.parts_left(rec, goal) or unmade.bill)
      if bill and goal.status == "ACTIVE" and not stood_once(goal)
          and waiting and classes.mentions(waiting, unmade.text)
          and not goals.can_have(rec, bill, H.gathers, M.search_center(rec)) then
        goals.block_bill(rec, goal, waiting, bill)
      end
      -- (A job that keeps failing is set aside, see tally: the goals behind this one get their turn, and it says why.)
      if action and not open(rec, action) then
        waiting = {code = "keeps_failing", what = action.describe, last = ap_core.why_aside(rec, action)}
        goals.note_waiting(rec, goal, nil, waiting)
        action = nil
      end
      -- (What stood once and is put back isn't growth.)
      local held = action and origin == "AUTONOMOUS" and goal.status == "ACTIVE" and not goals.stood(goal) and pollution.held(rec, action)
      if held then
        waiting, action = held, nil
        goals.note_waiting(rec, goal, nil, waiting)
      end
      if action then
        action.for_goal = goal.id -- (cancelling or pausing the goal ends the job too)
        rec.goal_turn, goal.turn_at = goal.id, game.tick
        -- (Those behind aren't asked this time: one with nothing built yet, and nothing to say, says what it waits behind.)
        for j = i + 1, #list do
          local other = list[j]
          if other.origin == origin and other.status == "ACTIVE" and not other.block and not other.waiting then
            goals.note_waiting(rec, other, nil, "its turn: the " .. goal.item .. " goal (" .. goal.id .. ") comes first")
          end
        end
        return action
      end
      why = why or waiting
    end
  end
  return nil, why
end

-- After the build order: keep-busy picks the next science pack to automate (nothing while one is under way, or what pollutes is held
-- back: `hold`, why).
local function autonomous(rec, w, hold)
  local s = state(rec)
  if hold then
    local action, why = goal_work(rec, w, "AUTONOMOUS", true)
    return action, why or {code = "holding_back", because = hold}
  end
  local on_bus = bus.geometry(s.ore_plan) ~= nil and unlocked(rec.entity.force, bus.ITEMS)
  -- Hand-fed machines don't scale: past the first, goals wait for the bus while it's still to come (ore
  -- lines planned or still being retried, for half an hour at most).
  local wait = not on_bus and (s.fails.ore_lines or 0) < MAX_FAILS and (s.lines_failures or 0) < 6
  local item, for_bus, again = goals.next_autonomous(rec, on_bus, wait)
  if again then tell(rec, "Trying the " .. again.item .. " machines again (" .. again.retries .. " of 3).") end
  if for_bus then
    local action, why = goal_work(rec, w, "AUTONOMOUS", true)
    return action, why or "waiting for the main bus before automating more (machines fed by hand don't keep up)"
  end
  if item then
    local ok, goal
    local function planning()
      local action, why = goal_work(rec, w, "AUTONOMOUS", true)
      return action, why or ("planning " .. item)
    end
    if item == "mall" then
      if not goals.planned(rec, item) then return planning() end
      ok, goal = pcall(goals.add_mall, rec, "AUTONOMOUS")
    else
      local hung = block_goal.by_itself.auto(rec, item, AUTO_RATE, ap_core.STALL_TICKS)
      if hung == "wait" then return goal_work(rec, w, "AUTONOMOUS", true) end
      if not hung and not goals.planned(rec, item, AUTO_RATE) then return planning() end
      ok, goal = true, hung
      if not hung then ok, goal = pcall(goals.add, rec, item, AUTO_RATE, "AUTONOMOUS") end
    end
    if not ok then
      util.unexpected("goal " .. item, goal)
      goals.pass_over(rec, item)
    end
    if ok and goal.status == "ACTIVE" then tell(rec, "Next: automating " .. item .. " (" .. util.rate_text(AUTO_RATE) .. ").")
    elseif ok then tell(rec, "Can't automate " .. item .. " yet: " .. tostring(goal.reason) .. ".") end
  end
  return goal_work(rec, w, "AUTONOMOUS", true)
end

-- The ore lines, after the rest of the red science and its labs: once the lines are planned none are added, and the one lab of the opening
-- was all there was for good (whichever came first: the plan is searched for while the engineer works). Its plates are waited for
-- SCIENCE_FIRST ticks at most.
local SCIENCE_FIRST = 10 * 3600
function P.lines(rec, w, limited)
  local s = state(rec)
  if not limited and not s.ore_plan and game.tick < (s.science_till or math.huge) then
    local action, why = more_science(rec, w)
    if why then s.science_till = s.science_till or game.tick + SCIENCE_FIRST end
    if open(rec, action) or why then return action, why end
  end
  return ore_lines(rec, w, limited)
end

-- The pairs that make the plates everything else is rebuilt with (M.pairs_back), before that.
local function pairs_back(rec, w, down)
  local goal = M.pairs_back(rec, w, down)
  return goal and ap_build.put_back(rec, w, goal)
end
-- What was destroyed is put back; while that waits for plates that the ore lines no longer make, pairs make them.
local function put_back(rec, w)
  local action, waiting = rebuild(rec, w)
  return action or waiting and pairs_back(rec, w, true)
end

-- The next job, or nil and what it's waiting for. With keep-busy off it only works on the owner's goals.
-- The next thing to do and, with none, what is waited for. `held`: upkeep just made a trip, so the goals go first.
local function choose(rec, w, keep_busy, held)
  local s, e = state(rec), rec.entity
  -- (Defense, scouting, the build order's repairs and storage chests are Nauvis's, on either route; maintenance
  -- runs everywhere.)
  local nauvis = keep_busy and ap_core.on_nauvis(rec)
  if keep_busy then block_goal.by_itself.offer(rec, ap_core.STALL_TICKS) end
  if nauvis then gun_ammo(rec, w, true) end
  local function essential(a)
    if a then a.essential = true end
    return open(rec, a)
  end
  local action = essential(keep_fed.action(rec)) or essential(M.line_fuel_drill(rec, w))
  local loop = not action and nauvis and M.coal_first(rec, w)
  if loop then action = open(rec, (build(rec, w, loop))) end
  if not action and not held then
    action = open(rec, maintenance(rec, w))
    if action then action.info = action.info or {upkeep = game.tick} end
  end
  action = action or (nauvis and (open(rec, turret_ammo(rec, w)) or open(rec, defend(rec, w)) or essential(pairs_back(rec, w)) or essential(put_back(rec, w)) or open(rec, gun_ammo(rec, w)) or open(rec, scout(rec)) or open(rec, repair(rec, w))) or nil)
  if action then return action end
  -- A nearly full inventory can't take what jobs pick up or craft: what isn't needed goes into storage,
  -- kept out of the room planned for other things.
  if nauvis then
    local avoid = claims.keep_out(rec)
    -- (And cancelled goals' ground: their buildings stay.)
    for _, box in ipairs(goals.areas_on(rec.entity.surface.name, true)) do avoid[#avoid + 1] = box end
    action = open(rec, stash.decide(rec, w, H, avoid))
    if action then return action end
  end
  -- With the bus up, what was built before it (fed by hand) moves onto it, before anything new: on either route, as new
  -- goals go beside it on both (the bus stands on Nauvis, where the opening built it).
  if ap_core.on_nauvis(rec) and bus.geometry(s.ore_plan) ~= nil and unlocked(e.force, bus.ITEMS) then
    action = open(rec, cells.move_to_bus(rec, w, H, keep_busy))
    if action then return action end
  end
  -- The owner's goals come first; while they wait for something, the build order carries on.
  local why_player
  action, why_player = goal_work(rec, w, "PLAYER", keep_busy)
  if action then return action end
  -- An order of the owner's waiting for drills (more than is hand-mined): its early base comes next.
  if rec.starter then
    local why_starter
    action, why_starter = M.starter(rec, w)
    action = open(rec, action)
    if action or why_starter then return action, why_starter end
  end
  research_own.sweep(rec)
  if not keep_busy then return nil, why_player end
  -- Packs that exist don't wait for anything else, on either route: the labs of the research under way get them first.
  local current = e.force.current_research
  if current and cells.labs_starved(rec, w, current, H) then
    action = open(rec, (cells.in_lab(rec, w, current, H, nil, true)))
    if action then return action end
  end
  local vanilla = s.route == "vanilla"
  local goal = vanilla and next_goal(rec, w) or nil
  -- (Before it, pollution holds nothing back. Growth that only waits for the first turrets is still the opening.)
  s.opened = s.opened or (not goal and #w.labs > 0 and not M.guard_first(rec, w))
  -- Off Nauvis, keep-busy's general route: never the vanilla steps below.
  if not vanilla then return M.general(rec, w) end
  -- While what pollutes is held back: no new drills, boilers or machines (the owner's goals still run).
  local limited = pollution.hold(rec, locate.home(rec))
  local why, stuck, done
  if goal then
    action, why, stuck = build(rec, w, goal)
    action = open(rec, action)
    if stuck then
      s.skipped[id(goal)] = true
      ap_core.tell_once(rec, id(goal), "Skipping the " .. goal.label .. ": " .. words.say(why) .. ".")
    end
  end
  -- Once the coal belt runs, a drill waiting (for power, say) doesn't hold up the rest, which may be what
  -- it's waiting for.
  if not goal or (not action and w.count.coal_belt) then
    action, why, done = later_steps(rec, w)
    action = open(rec, action)
    if done then
      -- Said once per keep-busy session (a rebuilt drill makes the base "done" again).
      if not s.done_told then
        s.done_told = true
        tell(rec, "The starting base is up (through the coal belt to the power plant). Now working through the tech tree.")
      end
      s.complete = true
      -- Still at work (for M.active) unless it gets to the end below with nothing left to do.
      s.researching_more = true
      -- Fuel for the boilers, then more power: everything after this runs on it.
      local feed_action, feed_why = feed_boilers(rec, w, limited)
      if open(rec, feed_action) then return feed_action end
      local mine_action = not limited and not feed_why and coal_mine(rec, w)
      if open(rec, mine_action) then return mine_action end
      local load = power_load(e, locate.home(rec))
      local power_action = load and more_power(rec, w, load, limited)
      if open(rec, power_action) then return power_action end
      -- Burner drills out of the ore fields early: ore lines for iron and copper, electric ones pollute less
      -- and need no coal (the swap goes on while new machines are held back; new lines don't).
      local lines_action, lines_why = P.lines(rec, w, limited)
      if open(rec, lines_action) then return lines_action end
      local upgrade_action, upgrade_why = upgrade(rec, w)
      if open(rec, upgrade_action) then return upgrade_action end
      -- More plates as they're wanted: the smelting columns longer, the fields with them.
      local grow_action, grow_why = M.grow_smelting(rec, w, limited)
      if open(rec, grow_action) then return grow_action end
      upgrade_why = upgrade_why or grow_why
      local radar_action = radar(rec, w)
      if open(rec, radar_action) then return radar_action end
      local science_action = not limited and more_science(rec, w)
      if open(rec, science_action) then return science_action end
      local next_action, next_why = autonomous(rec, w, limited)
      if open(rec, next_action) then return next_action end
      -- Meanwhile the lab works through the tech tree with the science the base makes.
      local research_action, research_why = cells.keep_researching(rec, w, H)
      if open(rec, research_action) then return research_action end
      gears(rec)
      s.researching_more = research_why ~= nil
      return nil, lines_why or upgrade_why or next_why or research_why or why_player or {code = "nothing_left_to_do"}
    end
  end
  s.complete = false
  -- Waiting: craft gears and collect wood for poles meanwhile (once the base is up).
  if not action and s.base_done then
    gears(rec, why)
    if e.get_item_count("wood") < WOOD_RESERVE then return open(rec, mine("wood", 10, "collecting wood for poles")), why end
  end
  return action, why
end

-- Upkeep is held back after a trip so the goals get their turn; with nothing for them or anything else to do, it goes on.
local function decide(rec, w, keep_busy)
  local held = game.tick < (state(rec).upkeep_after or 0)
  local action, why = choose(rec, w, keep_busy, held)
  if not action and held then action = open(rec, maintenance(rec, w)) end
  -- The labs never stand without a technology once the base is up, whatever the engineer is on: it takes no trip. (The last thing `choose`
  -- comes to, it wasn't reached for half an hour while the machines always wanted something. After it: a goal that needs one asked first.)
  -- Up: the build order is done with, or its own technologies are researched (before that it picks them, in its order). Not only the
  -- first: a step it takes up anew, waiting for plates, left the labs idle ten minutes.
  local s = state(rec)
  if keep_busy and (s.complete or ap_build_order.researched(rec.entity.force)) and s.route == "vanilla" and not rec.entity.force.current_research and game.tick >= (s.pick_at or 0) then
    s.pick_at = game.tick + PICK_EVERY
    cells.pick_research(rec, w, H)
  end
  return action, why
end

-- The owner's give or insert can wait many minutes on its drills and furnaces (400 plates for 100
-- magazines take 3 burner pairs about 9), longer than their coal lasts. Every few seconds, when something
-- the engineer built is about to run out, the order is set aside (rec.held_order) for a refueling trip,
-- and picked up again when the trip ends (M.finished), keep-busy on or off. (On M: this file is at Lua's
-- limit of 200 locals.)
-- Ticks: the least a resumed order gets before the next look at the fuel, the most, and what a cut mining trip gets.
local ASIDE_MIN, ASIDE_MAX, CUT_GAP = 600, 18000, 900
P.SURVEY_UNITS = 24 -- of the tick's planning budget a survey for a held order's refuelling takes (all of it: one a tick)
P.ORDER_KINDS = {give = true, insert = true}
-- A hand-mining trip of the build order's own lasts minutes (50 coal: two), and refueling is only decided between jobs: a
-- line's drills ran dry one after another meanwhile, the engineer holding coal. The trip ends when a machine is about to go
-- out and it holds enough to fill one; the next decision refuels first, then goes on mining.
function P.cut_for_fuel(rec, s)
  local e = rec.entity
  -- (Never a trip an order of the owner's waits on: cut, it would be dropped: held_order, starter.)
  if rec.held_order or rec.starter then return end
  -- Only the trip that gathers the world's fuel itself: a goal's own mining (a vault for the research it unlocks) isn't cut.
  -- (A burnable item first: goals.fuel_item settles and remembers the world's fuel, which waits for what the world's own goals set up.)
  local mined = rec.job.item and prototypes.item[rec.job.item]
  if not (mined and (mined.fuel_value or 0) > 0) then return end
  local fuel_item = goals.fuel_item(e.surface, e.force)
  if rec.job.item ~= fuel_item then return end
  if game.tick < math.max(s.order_check or 0, s.cut_after or 0) or e.get_item_count(fuel_item) < REFUEL then return end
  if not util.turn(rec.id .. ":fuel", nil, util.budget_left() >= M.SURVEY_UNITS) then return end
  util.take(M.SURVEY_UNITS)
  s.order_check = game.tick + 300
  local action = open(rec, maintenance(rec, survey(rec), true))
  if action and action.describe == "refueling machines" then
    -- (The trip it starts again gets a while: cut every few seconds, a walk to the fuel never arrived.)
    s.cut_after = game.tick + CUT_GAP
    jobs.cancel(rec)
  end
end

-- Whether an order waits on machines or drills: it makes what it lacks in them, or collects it from them. Not one that only
-- carries what is held (`insert all` above all: a trip would fill the pack it is emptying).
local function waits(rec, job)
  if job.all or not (job.making or job.collect) then return false end
  return job.count ~= nil and rec.entity.get_item_count(job.item) < job.count - (job.done or 0)
end

function P.fuel_order(rec, s)
  local job = rec.job
  -- (Not while it's taking from the base, job/obtain: short trips, around where it stands.)
  if not M.ORDER_KINDS[job.kind] or job.obtain or job.direct or rec.crafting or game.tick < (s.order_check or 0)
      or not waits(rec, job) then return end
  -- (A survey of the whole base: one a tick across all engineers, under the shared budget; one that isn't served asks again.)
  if not util.turn(rec.id .. ":fuel", nil, util.budget_left() >= M.SURVEY_UNITS) then return end
  util.take(M.SURVEY_UNITS)
  s.order_check = game.tick + 300
  local action = open(rec, maintenance(rec, survey(rec), true))
  if not action then return end
  jobs.hold_order(rec)
  if action.kind == "mine" and not action.args.home then action.args.home = util.pos(M.search_center(rec)) end
  local what = action.describe
  action.describe = what .. " for your " .. job.kind
  note(rec, action.describe)
  -- (origin: kept when keep-busy is turned off, like the owner's goals' jobs.)
  local info = {held_order = true, origin = "PLAYER", since = game.tick, what = what}
  local ok, err = pcall(jobs.start, rec, action.kind, action.args, info)
  if not ok then util.unexpected("job " .. action.kind, err) end
  if not ok then jobs.take_back(rec) end
end

-- The order is picked up again after a trip (M.finished). The next look is counted from now, not from when the trip was decided (a
-- longer trip had used the wait up, so the order was set aside again before it got anywhere), and grows with how long the trip took and
-- how often this order has been set aside, up to ASIDE_MAX: a walk of any length is finished, and machines still get fuel (a burner
-- drill filled by a trip runs for minutes). Coal just mined for them is taken to them at once.
function P.resumed(s, held, trip, ok)
  if trip.kind == "mine" and ok then s.order_check = game.tick; return end
  held.set_aside = (held.set_aside or 0) + 1
  local took = game.tick - (trip.auto.since or game.tick)
  s.order_check = game.tick + math.min(ASIDE_MAX, math.max(ASIDE_MIN, 2 * took) * held.set_aside)
end

-- The route keep-busy takes where the engineer is: the vanilla build
-- order on Nauvis only, the general route (milestones.lua) everywhere else, a vanilla-like custom surface
-- too. run decides it once per call into s.route, which deciding and reporting both read.

function P.init(facade) M = facade end
P.goal_work = goal_work
P.decide = decide
return P
