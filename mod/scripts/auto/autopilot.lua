-- Keep-busy's build order: the starting base, the way the owner plays it, run by the mod itself with no
-- AI turns. An iron drill and furnace, a coal loop, a copper drill and
-- furnace, a stone drill into a chest (so nothing needs hand-mining after that), then growth to 10 iron
-- and 2 copper pairs with the coal loop grown into a ring of four, then steam power by the water, a lab on
-- a pole, and red science (a gear assembler feeding a science assembler, plates from chests) for
-- automation, logistics and electric mining drills, then coal to the boiler by belt from two electric
-- drills, running straight along the boilers. All along it keeps every machine
-- fueled and its plates collected, gathers and crafts what each step needs, and collects wood for poles
-- while it waits. After that come goals planned from the game's recipes (goals.lua, cells.lua).
--
-- It yields to the AI: it only acts while the engineer has no other job and the AI isn't in a turn, so
-- the owner's requests come first. Every decision looks at the world again, so a step cut short is picked
-- up again.
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local triggers = require("scripts.job.triggers")
local gui = require("scripts.ui.gui")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local pollution = require("scripts.auto.pollution")
local bus = require("scripts.production.bus")
local M = {}
M.sources = require("scripts.knowledge.sources") -- (on M: this file is at Lua's limit of 200 locals)
M.reach = require("scripts.knowledge.reach")
M.site = require("scripts.production.site")
M.milestones = require("scripts.auto.milestones")
M.unlock = require("scripts.auto.unlock")
M.salvage = require("scripts.production.salvage")
M.base = require("scripts.production.base_supply")

local P_core = require("scripts.auto.autopilot_core")
local DRILL = P_core.DRILL
local CHEST = P_core.CHEST
local FURNACE = P_core.FURNACE
local POLE = P_core.POLE
local SOUTH = P_core.SOUTH
local MAX_FAILS = P_core.MAX_FAILS
local id = P_core.id
local key = P_core.key
local state = P_core.state
local note = P_core.note
local tell = P_core.tell
M.AI_QUIET_TICKS = P_core.AI_QUIET_TICKS
M.MAX_FAILS = P_core.MAX_FAILS
M.OTHER_FILL = P_core.OTHER_FILL

local stash = require("scripts.auto.stash")
M.memory = require("scripts.crew.memory")

local P_steps = require("scripts.auto.autopilot_steps")
local EDRILL = P_steps.EDRILL


---------------------------------------------------------------------------
-- What's built

local P_survey = require("scripts.auto.autopilot_survey")
local adopt = P_survey.adopt
local survey = P_survey.survey

---------------------------------------------------------------------------
local P_actions = require("scripts.auto.autopilot_actions")
P_actions.init(M)
---------------------------------------------------------------------------
local P_upkeep = require("scripts.auto.autopilot_upkeep")
P_upkeep.init(M)
M.feeder_fuel = P_upkeep.feeder_fuel
M.report_stuck_drills = P_upkeep.report_stuck_drills
---------------------------------------------------------------------------
---------------------------------------------------------------------------
local P_acquire = require("scripts.auto.autopilot_acquire")
P_acquire.init(M)
M.from_base = P_acquire.from_base
M.get_items = P_acquire.get_items
M.lines_given_up = P_acquire.lines_given_up
M.lines_make = P_acquire.lines_make
M.outlet_productive = P_acquire.outlet_productive
M.outlets = P_acquire.outlets
M.producing = P_acquire.producing
---------------------------------------------------------------------------
local P_build = require("scripts.auto.autopilot_build")
local build = P_build.build
---------------------------------------------------------------------------
-- Steam power, the lab and research

local P_place = require("scripts.auto.autopilot_place")
local place_all = P_place.place_all

local P_steam = require("scripts.auto.autopilot_steam")
P_steam.init(M)
M.belt_drill_spot = P_steam.belt_drill_spot

local P_claims = require("scripts.auto.autopilot_claims")
P_claims.init(M)
M.claims = P_claims.claims
M.footprint_clash = P_claims.footprint_clash
M.place_box = P_claims.place_box
M.plan_changed = P_claims.plan_changed
M.planned_all = P_claims.planned_all

local P_science = require("scripts.auto.autopilot_science")
P_science.init(M)

---------------------------------------------------------------------------
-- Coal by belt: two electric drills on the coal, a belt from them to the boiler and an inserter into it,
-- with poles along the belt. The belt ends beside the boiler on the side away from the engine, a tile out
-- (belt, inserter, boiler in a line), and in the fuel lane it runs straight along the line more boilers go
-- in, so each later boiler gets an inserter off it.

local P_coal = require("scripts.auto.autopilot_coal")
P_coal.init(M)

local P_build_order = require("scripts.auto.autopilot_build_order")
P_build_order.init(M)
local progress = P_build_order.progress
M.next_goal = P_build_order.next_goal

---------------------------------------------------------------------------
-- Electric drills: once they're researched and there's power, each burner drill and furnace pair on iron
-- or copper is replaced by an electric drill feeding a stone furnace, with a pole on the power network:
-- the new pair is built first and the old one picked up after, so the base never has fewer pairs (and
-- the growth goals don't build burner ones again). Electric drills need no coal, so most refueling ends.

local P_electric = require("scripts.auto.autopilot_electric")
P_electric.init(M)
local epair_spot = P_electric.epair_spot
local power_load = P_electric.power_load
local MAX_LOAD = P_electric.MAX_LOAD

---------------------------------------------------------------------------
-- Ore lines: once electric drills are researched, iron and copper come from electric drills in the ore
-- fields, a gap between them for poles, putting ore on a belt out of the field (never two ores on one belt),
-- to a smelting area: a row of stone furnaces per ore, inserters putting that ore in from its belt and
-- coal from a coal belt between the two rows (fed by a coal drill of its own), long-handed inserters taking
-- the plates out across the ore belt onto a plate belt, which ends in a chest. Built while the burner pairs
-- keep making plates; they're picked up once the lines run. The smelting area goes on the side with the
-- fewest obstacles, away from nests. Four iron drills, two copper, one coal (the stone drill is upgrade's).

local P_ore_lines = require("scripts.auto.autopilot_ore_lines")
P_ore_lines.init(M)
local ore_lines = P_ore_lines.ore_lines
M.GROW_ROWS = P_ore_lines.GROW_ROWS
M.belt_route = P_ore_lines.belt_route
M.belt_world = P_ore_lines.belt_world
M.lines_plan = P_ore_lines.lines_plan
M.smelter_layout = P_ore_lines.smelter_layout
M.survey = P_ore_lines.survey
M.ore_lines = ore_lines -- (for test:lines-race)
-- chest for stone) next to the goal's others, on a pole line from the network.
P_build.build_electric = function(rec, w, goal)
  local s, e = state(rec), rec.entity
  local load = power_load(e, s.home or e.position)
  if not load then return nil, "electric drills: waiting for power" end
  if load > MAX_LOAD then return nil, "electric drills: waiting for spare power (engines at " .. math.floor(load * 100) .. "%)" end
  local anchor = w.first[key(goal)]
  if not anchor then
    local bases = util.enemy_bases(e.surface, s.home, 256 + util.NEST_CLEARANCE)
    anchor = jobs.nearest(e.surface, {goal.ore}, s.home, nil, 256, bases)
    if not anchor then return nil, "there's no " .. goal.ore .. " within 256 tiles that's safe from enemy nests", true end
  end
  local plan = epair_spot(rec, w, {drill = anchor, ore = goal.ore, kind = goal.kind})
  if not plan then return nil, "there's no room for an electric drill on " .. goal.ore .. " near the others", true end
  local places = {}
  for _, p in ipairs(plan.line) do places[#places + 1] = {POLE, {position = p}} end
  places[#places + 1] = {POLE, {position = plan.pole}}
  places[#places + 1] = {EDRILL, {position = plan.drill, direction = SOUTH}}
  if plan.chest then places[#places + 1] = {CHEST, {position = plan.chest}}
  else places[#places + 1] = {FURNACE, {position = plan.furnace}} end
  local action, waiting, steps = place_all(rec, w, places, plan.furnace and {{"coal", 5}} or nil, goal.label)
  if not steps then return action, waiting end
  if plan.furnace then steps[#steps + 1] = {action = "insert", item = "coal", count = 5, x = plan.furnace.x, y = plan.furnace.y} end
  return {kind = "steps", args = {steps = steps}, describe = "building an electric " .. goal.label, goal = goal, spot = plan.drill}
end

---------------------------------------------------------------------------
-- More power: the plant grows into the room planned for it (power.plant). First a second engine on the
-- first boiler (a boiler makes steam for two), then rows further back, each a boiler (piped on from the
-- one before) and two engines, with a row of poles in the gap between rows powering the engines on both
-- sides. The new boilers are fueled by hand like the rest.

local P_footprint = require("scripts.auto.autopilot_footprint")
M.clear_way = P_footprint.clear_way


---------------------------------------------------------------------------
-- Every boiler on the coal belt: rows built before the belt get their inserter (boiler_feed), and the belt
-- gets an electric drill per boiler it feeds (a boiler burns about 0.45 coal a second at full load, an
-- electric drill mines 0.5), each beside the belt where it runs over coal, facing it, with a pole.


---------------------------------------------------------------------------
-- The coal mine: electric drills on the coal, each filling a chest, on a pole line from the network. The
-- engineer carries coal from the chests to the boilers (get_coal takes from them first). Built when the
-- coal belt can't reach the boiler, and for the boilers the belt doesn't feed: two drills per boiler.


---------------------------------------------------------------------------
-- Defense: where biters destroy something of ours near the base (or kill the engineer), two gun turrets
-- go up, and every turret of ours is kept loaded. Before that, while pollution spreads toward a nest
-- (pollution.lua), turrets go up on that side and ammo is kept on hand.

local P_defend = require("scripts.auto.autopilot_defend")
P_defend.init(M)
local turrets_first = P_defend.turrets_first
M.attacked = P_defend.attacked
M.planned_tiles = P_defend.planned_tiles

---------------------------------------------------------------------------
-- A radar once one can be made: in the middle of the base, by the power pole nearest the middle (outside
-- the power plant's growth and the goals' columns), so the map around the base keeps being revealed.


---------------------------------------------------------------------------
-- Scouting: with no nest known and the pollution cloud nearing the edge of the revealed map, walk to that
-- edge (the engineer reveals the map around it as it goes, `run`), so the cloud can grow once there's
-- nothing there, or the nest that is gets watched.


local P_helpers = require("scripts.auto.autopilot_helpers")
P_helpers.init(M)
M.H = P_helpers.H

---------------------------------------------------------------------------
local P_sources = require("scripts.auto.autopilot_sources")
P_sources.init(M)
M.FUEL_DRILL_BURNERS = P_sources.FUEL_DRILL_BURNERS
M.FUEL_DRILL_TRIES = P_sources.FUEL_DRILL_TRIES
M.RECURRING = P_sources.RECURRING
M.SEED_HOLD = P_sources.SEED_HOLD
M.SEED_LIMIT = P_sources.SEED_LIMIT
M.from_chests = P_sources.from_chests
M.from_drills = P_sources.from_drills
M.fuel_drill = P_sources.fuel_drill
M.fuel_resource = P_sources.fuel_resource
M.fuel_source = P_sources.fuel_source
M.minable_near = P_sources.minable_near
M.mine_near = P_sources.mine_near
M.obtainable = P_sources.obtainable
M.ore_patch_near = P_sources.ore_patch_near
M.recurring_outlet = P_sources.recurring_outlet
M.search_center = P_sources.search_center
M.seed_pending = P_sources.seed_pending
M.vanilla_here = P_sources.vanilla_here

local P_hand = require("scripts.auto.autopilot_hand")
P_hand.init(M)
M.FUEL_RESERVE = P_hand.FUEL_RESERVE
M.FUEL_START = P_hand.FUEL_START
M.burner_lab = P_hand.burner_lab
M.free_for = P_hand.free_for
M.fuel_sitting = P_hand.fuel_sitting
M.hand_furnace_spot = P_hand.hand_furnace_spot
M.hand_machine = P_hand.hand_machine
M.hand_made = P_hand.hand_made
M.hand_made_static = P_hand.hand_made_static
M.hand_smelt = P_hand.hand_smelt
M.hand_spot = P_hand.hand_spot
M.is_hand_machine = P_hand.is_hand_machine
M.machine_fuel = P_hand.machine_fuel
M.machine_list = P_hand.machine_list
M.makes = P_hand.makes
M.nested = P_hand.nested
M.obtain = P_hand.obtain
M.reclaimable = P_hand.reclaimable
M.running_machine = P_hand.running_machine
M.smelt_recipe = P_hand.smelt_recipe
M.smelting = P_hand.smelting
M.starter_takes = P_hand.starter_takes

local P_decide = require("scripts.auto.autopilot_decide")
P_decide.init(M)
local decide = P_decide.decide
M.ORDER_KINDS = P_decide.ORDER_KINDS
M.SURVEY_UNITS = P_decide.SURVEY_UNITS
M.cut_for_fuel = P_decide.cut_for_fuel
M.fuel_order = P_decide.fuel_order
local P_routes = require("scripts.auto.autopilot_routes")
P_routes.init(M)
M.GENERAL_RATE = P_routes.GENERAL_RATE
M.SCALE_BACKOFF = P_routes.SCALE_BACKOFF
M.SCALE_MAX = P_routes.SCALE_MAX
M.STICKY = P_routes.STICKY
M.WORKING_TYPES = P_routes.WORKING_TYPES
M.autonomous_rate = P_routes.autonomous_rate
M.autonomous_total = P_routes.autonomous_total
M.carry_out = P_routes.carry_out
M.general = P_routes.general
M.goal_making = P_routes.goal_making
M.held = P_routes.held
M.is_scale = P_routes.is_scale
M.machines_working = P_routes.machines_working
M.player_goal_for = P_routes.player_goal_for
M.progress_of = P_routes.progress_of
M.reconcile_science = P_routes.reconcile_science
M.route = P_routes.route
M.settle = P_routes.settle

M.LINES_UNITS = 16 -- of the tick's planning budget (util.take) an ore-line planning step takes
local function run(eid, rec, keep_busy)
  local s = state(rec)
  s.route = M.route(rec)
  local vanilla = s.route == "vanilla"
  -- Pollution is watched while the engineer is busy too (pausing a drill is a switch, not a job). (The
  -- vanilla route's only: it runs with keep-busy alone, never for the owner's goals.)
  if keep_busy then
    if vanilla then
      pollution.manage(rec, s.home or rec.entity.position, function(text) tell(rec, text) end)
      turrets_first(rec)
    end
    -- (The engineer reveals the map around it as it goes: chart.lua, whatever keep-busy does.)
    if vanilla then
      -- (An ore-line planning step takes its turn and a share of the tick's planning budget, with the fluid-line and
      -- outpost searches: any number of engineers planning cost one slice a tick.)
      local work = s.lines_work
      if work and not work.done and util.turn(eid .. ":lines", nil, util.budget_left() >= M.LINES_UNITS) then
        util.take(M.LINES_UNITS)
        M.lines_step(rec)
      end
      M.smelting_sample(rec)
    end
  end
  if rec.job and not rec.job.auto then return M.fuel_order(rec, s) end
  if rec.job and rec.job.kind == "mine" then return M.cut_for_fuel(rec, s) end
  if rec.job or rec.crafting or game.tick < (s.pause_until or 0) then return end
  local ai = (storage.ai_turn or {})[eid]
  if ai and game.tick - ai < M.AI_QUIET_TICKS then return end
  -- One engineer decides a tick (survey, planning, searches): the others ask again 30 ticks on, in turn.
  if not util.decision_turn(eid) then return end
  local st = rec.starter
  if st and (st.direct or st.supplied) then
    if st.task and jobs.task_running and not jobs.task_running(rec, st.task) then
      rec.starter = nil
    elseif st.supplied and rec.entity.get_item_count(st.order.args.item) >= st.order.args.count then
      rec.starter = nil
      M.start_order(rec, st)
      return
    elseif st.direct then
      jobs.start(rec, "order_supply", {}, {order_supply = true, origin = "PLAYER"})
      return
    else
      st.supplied = nil
    end
  end
  if not rec.adopted then adopt(rec) end
  if not s.home then
    local _, first = next(rec.built or {})
    s.home = first and first.valid and first.position or rec.entity.position
  end
  local w = survey(rec)
  s.progress = vanilla and progress(rec, w) or nil
  -- (Who `mine` decides for, within this call only: never kept past it.)
  M.deciding = rec
  local action, why = decide(rec, w, keep_busy)
  M.deciding = nil
  if not action then
    if why and not why:find("%d") then note(rec, why) end
    s.status = why
    return
  end
  s.status = action.describe
  note(rec, action.describe)
  -- (Mining searches around home, where planning looked for sources: sources.REACH of the same center.)
  if action.kind == "mine" and not action.args.home then action.args.home = util.pos(M.search_center(rec)) end
  local info = action.info or {goal = action.goal and id(action.goal), label = action.goal and action.goal.label, spot = action.spot, fix = action.fix,
    partial = action.partial, upgrade = action.upgrade, grow_power = action.grow_power, mine = action.mine, turrets = action.turrets,
    guard_turrets = action.guard_turrets}
  if action.starter_order then info.starter_order = true end
  local ok, err = pcall(jobs.start, rec, action.kind, action.args, info)
  if not ok then M.finished(rec, {auto = info, describe = action.describe}, false, type(err) == "table" and err.message or tostring(err)) end
end

-- jobs calls this when a build order job ends (it doesn't wake the AI).
function M.finished(rec, job, ok, result)
  local s, info = state(rec), job.auto
  if info.order_supply then return end
  -- A refueling trip during an order: the order carries on (unless the owner stopped it meanwhile).
  if info.held_order then
    local held = rec.held_order
    rec.held_order = nil
    if held and not rec.job then jobs.resume(rec, held) end
    return
  end
  -- A step that hung (jobs.lua's STEP_TICKS) is worth saying every time: it's the only sign of where.
  if not ok and tostring(result):find("it took over", 1, true) then tell(rec, "Stopped a job that seemed stuck: " .. tostring(result)) end
  -- Only plants still growing were near (jobs' mine): not a failure, so nothing counts toward giving up.
  -- Mining that name waits till they're grown (`mine` says so instead of starting a job); everything else
  -- (refueling, the build order, other goals) goes on meanwhile. Said once per wait.
  local grow = not ok and tostring(result):match("still growing, ready in (%d+) s")
  if grow then
    local key = job.arg or job.item or job.describe
    s.grow_wait = s.grow_wait or {}
    local was = s.grow_wait[key]
    if not (was and game.tick < was.till) then note(rec, "Waiting: " .. tostring(result) .. ".") end
    s.grow_wait[key] = {till = game.tick + (tonumber(grow) + 1) * 60, what = tostring(result):match("^(.-) near home") or "plants"}
    s.status = job.describe .. ": waiting, " .. tostring(result)
    return
  end
  if info.goal_id then
    local key = "goal:" .. info.goal_id
    if ok then
      s.streak, s.fails[key] = 0, nil
      if info.label ~= "feeding" and not info.partial then tell(rec, "Built the " .. info.label .. ".") end
      return
    end
    local reason = tostring(result)
    s.status = job.describe .. " failed: " .. reason
    s.fails[key] = (s.fails[key] or 0) + 1
    local goal = goals.get(rec.id, info.goal_id)
    if goal and s.fails[key] >= MAX_FAILS and goal.status == "COMPLETE" then
      -- (Filling in a finished goal's missing parts: it still works, so it isn't blocked, only left till the
      -- next check.)
      s.fails[key], goal.parts_checked = nil, game.tick
      -- (A fluid line puts its parts back at once, not at the 10-minute check: it waits that long too.)
      if goal.fluid then goal.fluid_retry = {at = game.tick + 36000, why = reason} end
    elseif goal and s.fails[key] >= MAX_FAILS then
      s.fails[key] = nil
      goals.block(rec, goal, "EXECUTOR_ERROR", job.describe .. " failed " .. MAX_FAILS .. " times: " .. reason)
    end
    s.streak = (s.streak or 0) + 1
    s.pause_until = game.tick + math.min(60 * 2 ^ s.streak, 3600)
    return
  end
  if ok then
    s.streak = 0
    if info.goal then
      s.fails[info.goal] = nil
      if not info.partial then tell(rec, "Built a " .. info.label .. ".") end
    end
    if info.fix then s.fails[info.fix] = nil end
    if info.upgrade then tell(rec, "Replaced a burner drill on " .. info.upgrade .. " with an electric drill.") end
    if info.grow_power then tell(rec, "Added steam engines to the power plant.") end
    if info.mine and not info.partial then tell(rec, "Built an electric coal drill filling a chest for the boilers.") end
    if info.turrets then tell(rec, "Put up two gun turrets where biters attacked.") end
    if info.guard_turrets then tell(rec, "Put up two gun turrets on the side pollution is spreading toward a nest.") end
    return
  end
  local reason = tostring(result)
  s.status = job.describe .. " failed: " .. reason
  if info.spot then s.skip[info.spot.x .. "," .. info.spot.y] = true end
  if info.fix then
    s.fails[info.fix] = (s.fails[info.fix] or 0) + 1
    if s.fails[info.fix] == MAX_FAILS then tell(rec, "Giving up on " .. job.describe .. " after " .. MAX_FAILS .. " failed tries: " .. reason) end
  end
  if info.goal then
    s.fails[info.goal] = (s.fails[info.goal] or 0) + 1
    if s.fails[info.goal] >= MAX_FAILS then
      s.skipped[info.goal] = true
      tell(rec, "Skipping the " .. info.label .. " after " .. MAX_FAILS .. " failed tries: " .. reason)
    end
  end
  -- Failures in a row wait longer each time (up to a minute), so something impossible doesn't spin.
  s.streak = (s.streak or 0) + 1
  s.pause_until = game.tick + math.min(60 * 2 ^ s.streak, 3600)
end
jobs.on_auto_finished = M.finished

-- Goals tell the owner when they're done or blocked; the owner's own goals also wake the AI to report.
goals.on_change = function(rec, goal, text)
  tell(rec, text:sub(1, 1):upper() .. text:sub(2) .. ".")
  if goal.origin == "PLAYER" then
    util.emit(rec.id, goal.status == "COMPLETE" and "goal_done" or "goal_blocked", {goal = goal.id, item = goal.item, result = text,
      ask_owner = goal.status ~= "COMPLETE" and goal.ask_owner or nil})
  end
end

goals.on_unblocked = function(rec, goal)
  tell(rec, "The " .. goal.item .. " goal (" .. goal.id .. ") isn't blocked any more: it can be planned now, and goes ahead.")
end

function M.tick()
  -- (In the order of the decision turns, so the engineer served last is looked at last: util.decision_turn.)
  for _, eid in ipairs(util.decision_order()) do
    local rec = storage.engineers[eid]
    local keep_busy = (storage.keep_busy or {})[eid] == true
    local order = rec.job and M.ORDER_KINDS[rec.job.kind] and not rec.job.auto
    if rec.entity and rec.entity.valid then goals.replan_tick(rec) end
    if (keep_busy or rec.starter or order or rec.held_order or goals.any_player_goal(rec)) and rec.entity and rec.entity.valid then
      local ok, err = pcall(run, eid, rec, keep_busy)
      if not ok then
        local s = state(rec)
        s.status = "error: " .. (type(err) == "table" and tostring(err.message) or tostring(err))
        s.pause_until = game.tick + 600
        log("AI Engineer build order: " .. s.status)
      end
    end
  end
end

-- Keep-busy turned on or off: start over on skipped goals, and stop a build order job when it's off (but
-- not one for the owner's goals, which run either way). Keep-busy's own goals pause while it's off.
function M.reset(rec, on)
  local s = state(rec)
  s.fails, s.skip, s.skipped, s.pause_until, s.complete, s.streak, s.status = {}, {}, {}, nil, nil, 0, nil
  goals.keep_busy_changed(rec, on)
  if on then goals.retry_blocked(rec) end
  if not on and rec.job and rec.job.auto and rec.job.auto.origin ~= "PLAYER" then jobs.cancel(rec) end
  -- Nothing restarts drills paused for pollution while it's off.
  if not on then pollution.release(rec, function(text) tell(rec, text) end) end
  -- (Off Nauvis the next milestone is chosen afresh, what was given up on and asked for tried again: an
  -- explicit retry.)
  M.milestones.forget(rec.id, true)
end

-- For the app's poll: whether the build order or a goal still has work to do (so the AI isn't woken to pick some).
function M.active(eid, rec)
  if not rec then return false end
  if rec.starter or rec.held_order then return true end
  local keep_busy = (storage.keep_busy or {})[eid] == true
  if rec.entity and rec.entity.valid and goals.has_work(rec, keep_busy) then return true end
  if not keep_busy then return false end
  -- Off Nauvis: working or waiting (explained) is keep-busy's own work; needing the owner or having nothing
  -- left isn't (the AI was woken once for it by an event, M.settle).
  local st = M.keep_busy_state(eid, rec)
  if st then return st == "working" or st == "waiting" end
  -- Holding back for pollution is work too: the AI isn't woken to build more.
  if rec.entity and rec.entity.valid and pollution.limited(rec, (rec.auto and rec.auto.home) or rec.entity.position) then return true end
  return not (rec.auto and rec.auto.complete) or rec.auto.researching_more == true
end

-- Keep-busy's state off Nauvis for poll (working, waiting, needs_owner, nothing_left) and why; nil on the
-- vanilla route, with keep-busy off, or before its first decision on this surface.
function M.keep_busy_state(eid, rec)
  if not (rec and rec.entity and rec.entity.valid and (storage.keep_busy or {})[eid]) then return nil end
  if (rec.auto or {}).route ~= "general" then return nil end
  local r = M.milestones.record_of(eid, rec.entity.surface)
  if not (r and r.state) then return nil end
  return r.state, r.reason
end

-- For observe: what the build order is doing.
function M.describe(eid, rec)
  if not (storage.keep_busy or {})[eid] then return nil end
  local s = rec.auto or {}
  local room = s.plant and s.plant.room and power.growth_area(s.plant)
  -- (Off Nauvis: the milestone record of this surface, never the vanilla preview.)
  local general = s.route == "general" and rec.entity and rec.entity.valid
  local progress = s.progress
  if general then progress = M.milestones.lines(M.milestones.record_of(eid, rec.entity.surface), game.tick) end
  return {who = "the game's own build order does all of this by itself, not you: report it as it is here, never guess",
    doing = s.status or "starting", last = s.news, base_progress = progress,
    keep_clear = room and {power_plant_room = {util.pos(room.left_top), util.pos(room.right_bottom)}}}
end

-- Coal that runs a burner drill (and its furnace, for a pair) through `count` ore, with one spare each:
-- a burner drill takes 600 kJ an ore (150 kW, 0.25 ore/s), a stone furnace 288 kJ a plate; coal is 4 MJ.
local function order_fuel(ore, kind, count, fuel_item)
  local drill, coal = prototypes.entity[DRILL], prototypes.item[fuel_item].fuel_value
  local resource = prototypes.entity[ore]
  local per_ore = drill.energy_usage * 60 * ((resource and resource.mineable_properties.mining_time) or 1) / drill.mining_speed
  local fuel = {drill = math.min(math.ceil(count * per_ore / coal) + 1, 50), furnace = 0}
  if kind == "pair" then
    local furnace = prototypes.entity[FURNACE]
    local per_plate = furnace.energy_usage * 60 * 3.2 / furnace.get_crafting_speed()
    fuel.furnace = math.min(math.ceil(count * per_plate / coal) + 1, 50)
  end
  return fuel
end

-- An order (give or insert) that needs more than is mined by hand, with nothing in the base making it
-- (jobs.wait_for_drills sets rec.starter): just what the order needs, keep-busy on or off, the quickest
-- way. A small order gets one drill and furnace (plates) or drill and chest (ore, coal, stone) per ore,
-- fueled with hand-mined coal for the whole order: no coal loop, which costs two more drills' iron. A
-- big order (o.target drills) is keep-busy's early base: the iron drill and furnace first when iron is
-- wanted (the other drills are made of iron), the coal loop (fuel for them all), then the rest. Then the
-- order starts as an ordinary job, so its end wakes the AI.
function M.starter(rec, w)
  local st, s = rec.starter, state(rec)
  local big = false
  for _, o in ipairs(st.ores) do big = big or (o.target or 1) > 1 end
  -- The fuel jobs.from_patch checked for this drill (the order only came here with one): a coal loop only
  -- where that's coal; elsewhere the drills are fueled by hand.
  local burn = jobs.starter_fuel(rec) or goals.fuel_item(rec.entity.surface, rec.entity.force)
  local wanted = {}
  -- A big order wants a few drills (o.target): the first goes up before the coal loop, the rest after.
  local later = {}
  for _, o in ipairs(st.ores) do
    local label = o.ore:gsub("%-ore$", "") .. " drill and " .. (o.kind == "pair" and "furnace" or "chest")
    local first = {kind = o.kind, ore = o.ore, target = 1, label = label, burn = burn}
    if not big or burn ~= "coal" then first.fuel = order_fuel(o.ore, o.kind, o.count or jobs.HAND_MAX, burn) end
    if o.ore == "iron-ore" and o.kind == "pair" then wanted[1] = first else later[#later + 1] = first end
    if (o.target or 1) > 1 then later[#later + 1] = {kind = o.kind, ore = o.ore, target = o.target, label = label, burn = burn} end
  end
  if big and burn == "coal" then wanted[#wanted + 1] = {kind = "loop", ore = "coal", target = 2, label = "coal loop"} end
  for _, goal in ipairs(later) do wanted[#wanted + 1] = goal end
  local function give_up(why)
    rec.starter = nil
    tell(rec, "Couldn't build the drills for your " .. st.order.kind .. ": " .. why .. ".")
    M.order_failed(rec, st, "couldn't build the drills it needs first: " .. why)
    return nil, why
  end
  for _, goal in ipairs(wanted) do
    local met = (w.count[key(goal)] or 0) >= goal.target or (goal.ore == "coal" and goal.kind == "loop" and w.count.coal_belt ~= nil)
    if not met then
      if s.skipped[id(goal)] then return give_up("the " .. goal.label .. " failed too often") end
      local action, why, stuck = build(rec, w, goal)
      if stuck then return give_up(why) end
      if action then
        action.starter_order = true
        action.describe = "for your " .. st.order.kind .. ": " .. action.describe
      end
      return action, why and ("for your " .. st.order.kind .. ": " .. why) or nil
    end
  end
  rec.starter = nil
  tell(rec, "The drills for your order are up. Starting the " .. st.order.kind .. " of " .. tostring(st.order.args.count) ..
    " " .. tostring(st.order.args.item) .. ".")
  M.start_order(rec, st)
  return nil, "started the " .. st.order.kind .. " it was building for"
end

-- The order the drills were built for, started again (drills_ready: it collects from them or ends). A queued
-- task's order keeps its task (st.task): the task finishes with this order's own result (tasks.lua).
function M.start_order(rec, st)
  -- (A task's order starts again only while its task is still running: cancelled, stopped or cleared meanwhile,
  -- it's left alone.)
  if st.task and jobs.task_running and not jobs.task_running(rec, st.task) then return end
  st.order.args.drills_ready = true -- (so it collects from them instead of asking for more)
  local ok, err = pcall(jobs.start, rec, st.order.kind, st.order.args)
  if ok and st.task and rec.job then rec.job.task = st.task end
  if not ok then M.order_failed(rec, st, type(err) == "table" and err.message or tostring(err)) end
end

-- An order waiting for its drills failed: its task fails (pausing the queue), else the AI is told.
function M.order_failed(rec, st, reason)
  if st.task and jobs.on_task_finished then
    jobs.on_task_finished(rec, {task = st.task}, false, reason)
  else
    util.emit(rec.id, "job_failed", {job = st.order.kind .. " " .. tostring(st.order.args.item), reason = reason})
  end
end

-- For the app's poll: the build order's log lines after `after` (the app prints them in its terminal).
function M.log(rec, after)
  local s = rec and rec.auto
  if not (s and s.log) then return nil end
  local out = {}
  for _, line in ipairs(s.log) do
    if line.n > after then out[#out + 1] = line end
  end
  return #out > 0 and out or nil
end

return M
