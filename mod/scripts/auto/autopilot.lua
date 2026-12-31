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
local words = require("scripts.words.init")
local classes = require("scripts.words.classes")
local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local gone = require("scripts.core.gone")
local where = require("scripts.core.where")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.crew.crafts")
local stopped = require("scripts.crew.stopped")
local engineer = require("scripts.crew.engineer")
require("scripts.crew.triggers")
require("scripts.ui.gui")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local fluid_line = require("scripts.production.fluid_line")
local pollution = require("scripts.auto.pollution")
local machine_off = require("scripts.production.machine_off")
require("scripts.production.bus")
local M = {}
M.sources = require("scripts.knowledge.sources") -- (on M: this file is at Lua's limit of 200 locals)
M.reach = require("scripts.knowledge.reach")
M.site = require("scripts.knowledge.site")
M.built = require("scripts.core.built")
M.milestones = require("scripts.knowledge.milestones")
M.unlock = require("scripts.production.unlock")
M.parts = require("scripts.knowledge.parts")
M.salvage = require("scripts.production.salvage")
M.base = require("scripts.job.base_supply")
local P_core = require("scripts.auto.autopilot_core")
local failed = require("scripts.auto.autopilot_failed")
local again = require("scripts.auto.autopilot_again")
local DRILL = P_core.DRILL
local FURNACE = P_core.FURNACE
local id = P_core.id
local key = P_core.key
local MAX_FAILS = P_core.MAX_FAILS
local note = P_core.note
local state = P_core.state
local tell = P_core.tell
M.AI_QUIET_TICKS = jobs.AI_QUIET_TICKS
M.MAX_FAILS = P_core.MAX_FAILS
M.UPKEEP_HOLD = 18000 -- ticks: the most the goals are given before upkeep again
require("scripts.production.stash")
M.memory = require("scripts.crew.memory")
local P_survey = require("scripts.auto.autopilot_survey")
local adopt = P_survey.adopt
local survey = P_survey.survey
local P_actions = require("scripts.auto.autopilot_actions")
P_actions.init(M)
local P_upkeep = require("scripts.auto.autopilot_upkeep")
P_upkeep.init(M)
M.feeder_fuel = P_upkeep.feeder_fuel
M.report_stuck_drills = P_upkeep.report_stuck_drills
local P_acquire = require("scripts.auto.autopilot_acquire")
P_acquire.init(M)
local P_from_base = require("scripts.auto.autopilot_from_base")
P_from_base.init(M)
M.from_base = P_from_base.from_base
M.get_items = P_acquire.get_items
M.looking = P_acquire.looking
M.lines_given_up = P_acquire.lines_given_up
M.lines_make = P_acquire.lines_make
M.outlet_productive = P_acquire.outlet_productive
M.outlets = P_acquire.outlets
M.producing = P_acquire.producing
M.to_hand = P_acquire.to_hand
M.can_gather = P_acquire.can_gather
M.apart = P_acquire.apart
local P_build = require("scripts.auto.autopilot_build")
local build = P_build.build
local P_steam = require("scripts.auto.autopilot_steam")
local defense = require("scripts.combat.defense")
P_steam.init(M)
M.belt_drill_spot = P_steam.belt_drill_spot
M.shore = P_steam.shore
local P_claims = require("scripts.auto.autopilot_claims")
P_claims.init(M)
M.footprint_clash = P_claims.footprint_clash
M.place_box = P_claims.place_box
M.plan_changed = P_claims.plan_changed
local P_science = require("scripts.auto.autopilot_science")
P_science.init(M)
local P_coal = require("scripts.auto.autopilot_coal")
P_coal.init(M)
M.COAL_STALE = P_coal.COAL_STALE
local P_build_order = require("scripts.auto.autopilot_build_order")
local progress = P_build_order.progress
P_build_order.init(M)
M.next_goal = P_build_order.next_goal
M.coal_first = P_build_order.coal_first
M.pairs_back = P_build_order.pairs_back
M.pair_for = P_build_order.pair_for
M.put_back = P_build.put_back
local P_electric = require("scripts.auto.autopilot_electric")
P_electric.init(M)
local P_ore_lines = require("scripts.auto.autopilot_ore_lines")
P_ore_lines.init(M)
M.GROW_ROWS = P_ore_lines.GROW_ROWS
M.belt_route = P_ore_lines.belt_route
M.belt_world = P_ore_lines.belt_world
M.lines_plan = P_ore_lines.lines_plan
M.smelter_layout = P_ore_lines.smelter_layout
M.survey = P_ore_lines.survey
M.lines_step = P_ore_lines.lines_step
M.lines_clash = P_ore_lines.lines_clash
M.leaving = P_ore_lines.leaving
M.smelting_sample = P_ore_lines.smelting_sample
M.grow_smelting = P_ore_lines.grow_smelting
M.ore_lines = P_ore_lines.ore_lines -- (for test:lines-race)
local P_defend = require("scripts.auto.autopilot_defend")
local turrets_first = P_defend.turrets_first
P_defend.init(M)
M.attacked = P_defend.attacked
M.guard_first = P_defend.guard_first
M.planned_tiles = P_defend.planned_tiles
M.rebuild = require("scripts.auto.autopilot_rebuild")
local P_helpers = require("scripts.auto.autopilot_helpers")
P_helpers.init(M)
M.H = P_helpers.H
local P_sources = require("scripts.auto.autopilot_sources")
P_sources.init(M)
M.FUEL_DRILL_BURNERS = P_sources.FUEL_DRILL_BURNERS
M.FUEL_DRILL_TRIES = P_sources.FUEL_DRILL_TRIES
M.RECURRING = P_sources.RECURRING
M.SEED_HOLD = P_sources.SEED_HOLD
M.SEED_LIMIT = P_sources.SEED_LIMIT
M.from_drills = P_sources.from_drills
M.fuel_drill = P_sources.fuel_drill
M.line_fuel_drill = P_sources.line_fuel_drill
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
M.FUEL_START = P_hand.FUEL_START
M.burner_lab = P_hand.burner_lab
M.free_for = P_hand.free_for
M.fuel_sitting = P_hand.fuel_sitting
M.hand_machine = P_hand.hand_machine
M.hand_made = P_hand.hand_made
M.hand_made_static = P_hand.hand_made_static
M.hand_smelt = P_hand.hand_smelt
M.hand_spot = P_hand.hand_spot
M.is_hand_machine = P_hand.is_hand_machine
M.machine_fuel = P_hand.machine_fuel
M.machine_list = P_hand.machine_list
M.burner_machines = P_hand.burner_machines
M.makes = P_hand.makes
M.nested = P_hand.nested
M.obtain = P_hand.obtain
M.reclaimable = P_hand.reclaimable
M.running_machine = P_hand.running_machine
M.smelt_recipe = P_hand.smelt_recipe
M.smelting = P_hand.smelting
local P_decide = require("scripts.auto.autopilot_decide")
local decide = P_decide.decide
P_decide.init(M)
M.ORDER_KINDS = P_decide.ORDER_KINDS
M.SURVEY_UNITS = P_decide.SURVEY_UNITS
M.cut_for_fuel = P_decide.cut_for_fuel
M.fuel_order = P_decide.fuel_order
M.resumed = P_decide.resumed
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
M.is_scale = P_routes.is_scale
M.machines_working = P_routes.machines_working
M.player_goal_for = P_routes.player_goal_for
M.progress_of = P_routes.progress_of
M.to_pursue, M.pursue = P_routes.to_pursue, P_routes.pursue
M.PURSUE, M.STALL_TICKS, M.STALL_GAP = P_routes.PURSUE, P_routes.STALL_TICKS, P_routes.STALL_GAP
M.reconcile_science = P_routes.reconcile_science
M.route = P_routes.route
M.settle = P_routes.settle

M.LINES_UNITS = util.SEARCH_UNITS -- of the tick's planning budget (util.take) an ore-line planning step takes

-- With nothing to do for the same reason again, it looks less often (waits double up to IDLE_MAX ticks); a change (util.stir, a goal
-- added or changed, a job, craft or message) wakes it at once, a building put up or gone on its surface BUILT_WAIT ticks after its last
-- look (robots laying a blueprint change something every tick). Never while a search runs over its decisions.
M.IDLE_MIN, M.IDLE_MAX, M.BUILT_WAIT = 30, 300, 120

function M.idle_stamp(rec)
  local surface = rec.entity.surface.name
  return (storage.stir or 0) .. "|" .. surface .. "|" .. goals.layout_rev(surface) .. (rec.entity.vehicle and "|seated" or "")
end

local function searching(rec, why)
  if classes.is(why, "searching") then return true end
  for _, x in ipairs(storage.outpost_turn and storage.outpost_turn.q or {}) do
    local mine = tostring(x[1]):match("^(%d+):(.*)$")
    if mine and tonumber(mine) == rec.id and x[1] ~= rec.id .. ":lines" then return true end
  end
  for _, goal in ipairs(goals.here(rec)) do
    if goal.status == "ACTIVE" and (goal.column_search or goal.fluid_search) then return true end
    if goals.running(goal) and fluid_line.sweeping(goal.block) then return true end
  end
  return false
end

function M.back_off(rec, why)
  local s = state(rec)
  if searching(rec, why) then s.idle = nil return end
  local kind = classes.kind(why)
  local was = s.idle
  local wait = was and was.kind == kind and math.min(was.wait * 2, M.IDLE_MAX) or M.IDLE_MIN
  s.idle = {kind = kind, wait = wait, till = game.tick + wait, stamp = M.idle_stamp(rec), looked = game.tick, built = util.built_rev(rec.entity.force, rec.entity.surface)}
end

-- Whether the wait goes on: nothing it should look at changed.
local function waits(rec, idle)
  if game.tick >= idle.till or idle.stamp ~= M.idle_stamp(rec) then return false end
  return game.tick < (idle.looked or 0) + M.BUILT_WAIT or idle.built == util.built_rev(rec.entity.force, rec.entity.surface)
end

-- Where it lives on this planet, from its first decision or its first order's getting of parts on: its first building here (the ones it left
-- elsewhere say nothing of it), else where it stands.
function M.live_here(rec)
  local s = state(rec)
  if s.home then return end
  local first = M.built.first(rec)
  s.home = first and first.position or rec.entity.position
end

local function run(eid, rec, keep_busy)
  local s = state(rec)
  s.route = M.route(rec)
  local vanilla = s.route == "vanilla"
  -- Pollution is watched while the engineer is busy too (pausing a drill is a switch, not a job). (Nauvis's
  -- only: it runs with keep-busy alone, never for the owner's goals.)
  if keep_busy then
    if P_core.on_nauvis(rec) then
      pollution.manage(rec, where.home(rec), function(text) tell(rec, text) end)
      turrets_first(rec)
      M.rebuild.news(rec)
    end
    -- (The engineer reveals the map around it as it goes: chart.lua, whatever keep-busy does.)
    if vanilla then M.smelting_sample(rec) end
  end
  local ai = (storage.ai_turn or {})[eid]
  if rec.job or rec.crafting or (ai and game.tick - ai < M.AI_QUIET_TICKS) then s.idle = nil end
  if rec.job and not rec.job.auto then return M.fuel_order(rec, s) end
  if rec.job and rec.job.kind == "mine" then return M.cut_for_fuel(rec, s) end
  if game.tick < (s.pause_until or 0) or not jobs.may_break(rec, "keep_busy") then return end
  local idle = s.idle
  if idle and not rec.starter and waits(rec, idle) then return end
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
  M.live_here(rec)
  -- (Asked again now that the base is known: the first answer had nothing to look at.)
  s.route = M.route(rec)
  vanilla = s.route == "vanilla"
  -- (The turrets' upkeep takes turns with keep-busy's own jobs: job/jobs_break.)
  if keep_busy and jobs.upkeep_turn(rec, defense.try_upkeep) then return end
  local w = survey(rec)
  s.stands = {surface = rec.entity.surface.name, force = rec.entity.force.name, count = w.count} -- (for the other engineers: build_order's shared)
  s.progress = vanilla and progress(rec, w) or nil
  -- (Who `mine` decides for, within this call only: never kept past it.)
  local action, why = util.during(M, "deciding", rec, decide, rec, w, keep_busy)
  if not action then
    local said = why and words.say(why)
    if said and not classes.counts(why) then note(rec, said) end
    s.status = said
    M.back_off(rec, why)
    return
  end
  -- (An order that waits for its drills is a player's words: that gets it out.)
  if not jobs.may_break(rec, "leave_seat") then
    s.status = "staying in the vehicle I sit in; to do once I'm out: " .. action.describe
    M.back_off(rec, s.status)
    return
  end
  s.idle = nil
  s.status = action.describe
  note(rec, action.describe)
  -- (Mining searches around home, where planning looked for sources: sources.REACH of the same center.)
  if action.kind == "mine" and not action.args.home then action.args.home = util.pos(M.search_center(rec)) end
  local info = action.info or {goal = action.goal and id(action.goal), label = action.goal and action.goal.label, spot = action.spot, fix = action.fix,
    partial = action.partial, upgrade = action.upgrade, grow_power = action.grow_power, mine = action.mine, turrets = action.turrets,
    guard_turrets = action.guard_turrets, tries = action.tries, guard = action.guard}
  if action.starter_order then info.starter_order = true end
  info.what, info.essential, info.for_goal = action.describe, action.essential, action.for_goal
  local ok, err = pcall(jobs.start, rec, action.kind, action.args, info)
  if not ok then util.unexpected("job " .. action.kind, err) end
  if not ok then M.finished(rec, {auto = info, describe = action.describe, no = util.walk_no(err)}, false, type(err) == "table" and err.message or tostring(err)) end
end

-- jobs calls this when a build order job ends (it doesn't wake the AI).
function M.finished(rec, job, ok, result)
  local s, info = state(rec), job.auto
  s.idle = nil
  -- (A recycler's site or sorting cell gets so many jobs that ran to their end: one cut off never gets here.)
  if info.tries then
    local goal = info.goal_id and goals.get(rec.id, info.goal_id)
    local holder = goal and goal.recycle or s
    -- (Not `tries`: keep-busy's state has its failed jobs under that name, autopilot_core's tally.)
    holder.site_tries = (holder.site_tries or 0) + 1
  end
  -- (After an upkeep trip the goals get as long as it took before the next: refuelling never takes the whole day.)
  if info.upkeep then s.upkeep_after = game.tick + math.min(M.UPKEEP_HOLD, game.tick - info.upkeep) end
  if info.order_supply then return end
  -- (The engineer was taken to another surface in the middle of it: nothing failed, and the order it held up ends too.)
  if job.moved then
    if info.held_order then jobs.take_back(rec) end
    return
  end
  if info.replace then
    local order = not ok and M.memory.replacing(rec)
    if order then
      order.pending.retry = game.tick + 3600
      M.memory.missing(rec, order, tostring(result))
    end
    return
  end
  -- (A job that put the same part down too often, knowledge/churn.lua, comes here as failed. A goal's is blocked for it, the ore
  -- lines rest and are planned anew, another step of keep-busy's is given up.)
  if job.churned and not ok then
    local goal = info.goal_id and goals.get(rec.id, info.goal_id)
    s.status = job.describe .. " failed: " .. tostring(result)
    if goal then return goals.block(rec, goal, "LAYOUT_CONFLICT", {code = "resume_to_retry", because = s.status, goal = goal.id}) end
    if info.fix == "ore_lines" then return P_ore_lines.rest(rec, result) end
    if info.fix or info.goal then s.fails[info.fix or info.goal] = MAX_FAILS - 1 end
  end
  local code = not ok and job.no and job.no.code
  -- (A goal's jobs too, each by what it does: the goal's own count starts over with any of its jobs that goes through.)
  -- (Refused or turned back for danger: what roams is no failure, the spot rests (calm.rest). What stands (`no.by`) fails the build
  -- order's own step like any reason, and is counted and told; a goal's has its own way with it, failed.left.)
  local danger = code == "danger" and (info.goal_id ~= nil or not job.no.by)
  local known = danger or info.works and M.rebuild.finished(rec, job, ok, result)
  if not info.goal and not known and code ~= "growing" then
    P_core.tally(rec, info.what or job.describe, ok, result, info.upkeep or info.held_order or info.essential)
  end
  P_core.tally_stops(rec, job)
  -- A refueling trip during an order: the order carries on (unless the owner stopped it meanwhile).
  if info.held_order then
    local held = jobs.take_back(rec)
    if held then M.resumed(s, held, job, ok) end
    return
  end
  if danger then
    s.status = job.describe .. ": left for now, " .. tostring(result)
    -- (A goal's is that goal's alone, the others go on; a step of the build order's own holds all of it a while.)
    local goal = info.goal_id and goals.get(rec.id, info.goal_id)
    if goal then failed.left(goals, rec, s.fails, goal, job, tostring(result))
    elseif info.goal or info.fix then s.pause_until = game.tick + 600 end
    return
  end
  -- A step that hung (jobs.lua's STEP_TICKS) is worth saying every time: it's the only sign of where.
  if code == "hung" then tell(rec, "Stopped a job that seemed stuck: " .. tostring(result)) end
  -- Only plants still growing were near (jobs' mine): not a failure, so nothing counts toward giving up.
  -- Mining that name waits till they're grown (`mine` says so instead of starting a job); everything else
  -- (refueling, the build order, other goals) goes on meanwhile. Said once per wait.
  if code == "growing" then
    local key = job.arg or job.item or job.describe
    s.grow_wait = s.grow_wait or {}
    local was = s.grow_wait[key]
    if not (was and game.tick < was.till) then note(rec, "Waiting: " .. tostring(result) .. ".") end
    s.grow_wait[key] = {till = game.tick + (job.no.secs + 1) * 60, what = job.no.plant}
    s.status = job.describe .. ": waiting, " .. tostring(result)
    return
  end
  -- Another force's gun over the spot or the way: a goal being built waits for it to be gone, a finished one leaves that
  -- machine out and stays finished, anything else is left a while at once.
  local guns = code == "gun" and job.no
  if guns then
    local goal = info.goal_id and goals.get(rec.id, info.goal_id)
    if goal and goals.stood(goal) then
      goal.parts_checked = game.tick
      return
    elseif goal then
      goals.block_on_guns(rec, goal, guns)
      return
    elseif not info.goal_id then
      for _ = 2, MAX_FAILS do P_core.tally(rec, info.what or job.describe, ok, result, info.upkeep or info.held_order or info.essential) end
    end
  end
  if info.goal_id then
    local key = "goal:" .. info.goal_id
    local goal = goals.get(rec.id, info.goal_id)
    -- (A trip that stopped at a placing counts on that part, autopilot_failed; any other on the goal.)
    local over, n
    if goal then over, n = failed.trip(goal, job, ok) end
    if ok then
      s.streak, s.fails[key] = 0, nil
      if goal then goal.left_since = nil end
      if info.label ~= "feeding" and not info.partial then tell(rec, "Built the " .. info.label .. ".") end
      return
    end
    local reason = tostring(result)
    s.status = job.describe .. " failed: " .. reason
    if over == nil then
      s.fails[key] = (s.fails[key] or 0) + 1
      over, n = s.fails[key] >= MAX_FAILS, MAX_FAILS
    end
    if goal and over and goals.stood(goal) then
      -- (Filling in a finished goal's missing parts: it still works, so it isn't blocked, only left till the
      -- next check.)
      s.fails[key], goal.parts_checked = nil, game.tick
      -- (Something destroyed that can't be had yet: said, and asked for again every minute, by one try each.)
      if goal.lost then s.fails[key], goal.lost_why = MAX_FAILS - 1, reason end
      -- (A fluid line puts its parts back at once, not at the 10-minute check: it waits that long too.)
      if goal.fluid then goal.fluid_retry = {at = game.tick + 36000, why = reason} end
      failed.over(goal, goal.lost)
    elseif goal and over then
      s.fails[key] = nil
      goals.block(rec, goal, "EXECUTOR_ERROR", {code = "job_failed", what = job.describe, n = n, last = reason})
      failed.over(goal)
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
    if info.turrets then tell(rec, info.turrets == 1 and "Put back a turret where biters destroyed one." or "Put up two turrets where biters attacked.") end
    if info.guard_turrets then tell(rec, "Put up two turrets on the side pollution is spreading toward a nest.") end
    return
  end
  local reason = tostring(result)
  s.status = job.describe .. " failed: " .. reason
  if info.spot then s.skip[info.spot.x .. "," .. info.spot.y] = true end
  if info.fix then
    s.fails[info.fix] = (s.fails[info.fix] or 0) + 1
    if s.fails[info.fix] == MAX_FAILS then P_core.tell_once(rec, info.fix, "Giving up on " .. job.describe .. " after " .. MAX_FAILS .. " failed tries: " .. reason) end
  end
  if info.goal then
    s.fails[info.goal] = (s.fails[info.goal] or 0) + 1
    if s.fails[info.goal] >= MAX_FAILS then
      s.skipped[info.goal] = true
      P_core.tell_once(rec, info.goal, "Skipping the " .. info.label .. " after " .. MAX_FAILS .. " failed tries: " .. reason)
    end
  end
  -- Failures in a row wait longer each time (up to a minute), so something impossible doesn't spin.
  s.streak = (s.streak or 0) + 1
  s.pause_until = game.tick + math.min(60 * 2 ^ s.streak, 3600)
end
jobs.on_auto_finished = M.finished

-- After a change of mods: of what it remembers of a base (per planet), the parts that name something gone: found, planned or counted anew.
function M.forget_missing()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local states = {rec.auto}
    for _, state in pairs(rec.auto_by_surface or {}) do states[#states + 1] = state end
    for _, state in ipairs(states) do
      gone.drop_naming(state)
      gone.drop_keys(state.hand_mined)
    end
    rec.starved, rec.fuel_cycle, rec.farm_tried, rec.farm_why, rec.seed_tried, rec.supply_tried = nil, nil, nil, nil, nil, nil
  end
end

-- Goals tell the owner when they're done or blocked; the owner's own goals also wake the AI to report.
goals.on_change = function(rec, goal, text)
  tell(rec, text:sub(1, 1):upper() .. text:sub(2) .. ".")
  goals.news(rec.id, goal, text, goal.status == "COMPLETE")
end

-- A surface was deleted or cleared: each engineer says once which of its goals end with it (the goals end them right after).
function M.forget_surface(_, name)
  for _, id in ipairs(util.engineer_order()) do
    local items = {}
    for _, goal in ipairs(goals.list(id)) do
      if goal.surface == name and goal.status ~= "CANCELLED" then items[#items + 1] = goal.item .. " (" .. goal.id .. ")" end
    end
    if #items > 0 then
      tell(storage.engineers[id], name .. " isn't there any more, with everything on it. My goals there ended: " .. table.concat(items, ", ") .. ".")
    end
  end
end

goals.on_unblocked = function(rec, goal)
  tell(rec, "The " .. goal.item .. " goal (" .. goal.id .. ") isn't blocked any more: it can be planned now, and goes ahead.")
end

-- A goal's site search under way (goal.planning, cells_plan) goes on between the engineer's decisions.
local function step_site(rec, goal)
  local ok, done, why, stuck, code = pcall(cells.plan_site, rec, goal, M.H)
  if not ok then
    goal.planning = nil
    util.unexpected("goal " .. goal.item, done)
    goals.block(rec, goal, "EXECUTOR_ERROR", type(done) == "table" and tostring(done.message) or tostring(done))
  elseif stuck then
    goal.block = nil goals.touch(goal, rec.id)
    goals.block(rec, goal, code or "NO_PLACEMENT", why)
  end
  -- (Found or given up: the engineer looks at once.)
  if not goal.planning then state(rec).idle = nil end
end

-- Every tick but the decision's own: the searches under way get their shares of the tick's budget (util.turn: one a
-- tick), whether the engineer is busy or not. A dead one's wait until it's back: they need where it stands.
function M.step_searches()
  util.each_engineer("the searches", function(rec, eid)
    local e = rec.entity
    if e and e.valid and not where.aboard(rec) then
      local keep_busy = (storage.keep_busy or {})[eid] == true
      for _, goal in ipairs(goals.list(eid)) do
        if goal.planning and goal.status == "ACTIVE" and goal.surface == e.surface.name and (keep_busy or goal.origin ~= "AUTONOMOUS") then
          step_site(rec, goal)
        end
      end
      local plan = goals.plan_wanted(rec)
      if plan and util.turn(eid .. ":plan", nil, util.budget_left() >= util.SEARCH_UNITS) then
        util.take(util.SEARCH_UNITS)
        goals.plan_step(rec, plan)
      end
      local s = keep_busy and rec.auto
      if s and s.route == "vanilla" then
        local work = s.lines_work
        if work and not work.done and util.turn(eid .. ":lines", nil, util.budget_left() >= M.LINES_UNITS) then
          util.take(M.LINES_UNITS)
          M.lines_step(rec)
        end
        if s.base_done and not (s.opened or s.plant or s.pump_spots)
            and util.turn(eid .. ":shore", nil, util.budget_left() >= M.LINES_UNITS) then
          util.take(M.LINES_UNITS)
          local ok, err = pcall(M.shore, rec)
          if not ok then util.unexpected("the shore search", err) end
        end
      end
    end
  end, util.decision_order())
end

-- The machines whose hold is over start again (production/machine_off.lua decides which), and their player hears of it.
local function machines_on()
  machine_off.review(function(rec, n, because)
    tell(rec, "Restarted " .. n .. " drill" .. (n == 1 and "" or "s") .. " paused for pollution: " .. because .. ".")
  end)
end

function M.tick()
  machines_on()
  -- (In the order of the decision turns, so the engineer served last is looked at last: util.decision_turn.)
  util.each_engineer("the build order", function(rec, eid)
    local keep_busy = (storage.keep_busy or {})[eid] == true
    -- (A coal belt's search left behind: autopilot_coal.)
    local work = rec.auto and rec.auto.coal_work
    if work and game.tick - work.tick >= M.COAL_STALE then rec.auto.coal_work = nil end
    local order = rec.job and M.ORDER_KINDS[rec.job.kind] and not rec.job.auto
    if rec.entity and rec.entity.valid then goals.replan_tick(rec, M.H.gathers) end
    if keep_busy and rec.auto then again.again(rec.auto, MAX_FAILS, M.FUEL_DRILL_TRIES) end
    if rec.entity and rec.entity.valid and game.tick >= (rec.auto and rec.auto.ammo_at or 0) then
      local s = state(rec)
      s.ammo_at, s.ammo_waits = game.tick + 300, P_upkeep.ammo_waits(rec)
    end
    if not where.aboard(rec) and (keep_busy or rec.starter or order or rec.held_order or goals.any_player_goal(rec) or goals.hurt(rec)[1]) and rec.entity and rec.entity.valid
        and not M.looking(rec) then
      local ok, err = pcall(run, eid, rec, keep_busy)
      if not ok then
        local s = state(rec)
        s.status = "error: " .. util.words(err)
        s.pause_until = game.tick + 600
        util.unexpected("the build order", err)
      end
    end
  end, util.decision_order())
end

-- Keep-busy turned on or off: start over on skipped goals, and stop a build order job when it's off (but
-- not one for the owner's goals, which run either way). Keep-busy's own goals pause while it's off.
function M.reset(rec, on)
  local s = state(rec)
  s.tries, s.aside = nil, nil
  s.fails, s.skip, s.skipped, s.pause_until, s.complete, s.streak, s.status = {}, {}, {}, nil, nil, 0, nil
  s.again, s.said, s.again_at, s.again_check = nil, nil, nil, nil
  s.idle = nil
  goals.keep_busy_changed(rec, on)
  if on then goals.retry_blocked(rec) end
  if on and s.works then M.parts.restore(s.works) end
  if not on then jobs.drop_where(rec, function(job) return job.auto ~= nil and job.auto.origin ~= "PLAYER" end) end
  if not on then machines_on() end -- (at once, not at the next pass)
  -- (Off Nauvis the next milestone is chosen afresh, what was given up on and asked for tried again: an
  -- explicit retry.)
  M.milestones.forget(rec.id, true)
end

-- Keep-busy of engineer `id` on or off (the chat's window and its line are bridge_chat.switch_busy's).
function M.switch(id, on)
  storage.keep_busy = storage.keep_busy or {}
  storage.keep_busy[id] = on or nil
  local rec = engineer.rec(id) -- (dead too: what a stop held is let go by switching on)
  if rec then
    if on then stopped.let_go(rec); crafts.resume(rec) end
    M.reset(rec, on)
  end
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
  if rec.entity and rec.entity.valid and pollution.hold(rec, where.home(rec)) then return true end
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
  local per_ore = rates.burner_watts(drill) * ((resource and resource.mineable_properties.mining_time) or 1) / drill.mining_speed
  local fuel = {drill = math.min(math.ceil(count * per_ore / coal) + 1, 50), furnace = 0}
  if kind == "pair" then
    local furnace = prototypes.entity[FURNACE]
    local per_plate = rates.burner_watts(furnace) * 3.2 / furnace.get_crafting_speed()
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
  local function give_up(reason)
    -- (No drills: the next source, or what to ask for: supply says, as before they were ordered.)
    local lacks, other = {}, true
    for _, o in ipairs(st.ores) do
      if o.item then
        local how, ask = M.base.before_drills(rec, o.item, o.need)
        other = other and (how == "fetch" or how == "wait")
        local there = how ~= "ask" and jobs.not_taken(rec, o.item, o.need)
        lacks[#lacks + 1] = "it is missing " .. o.need .. " more " .. o.item .. (ask and how == "ask" and (": " .. ask) or there and (" (" .. there .. ")") or "")
        -- (A drill was asked for: that there is no spot is said of it, not of the ore.)
        if reason.code == "no_free_spot" and reason.ore == o.ore then reason.for_drill = true end
      else
        other = false
      end
    end
    rec.starter = nil
    if other then
      M.start_order(rec, st)
      return nil, {code = "order_started", order = st.order.kind}
    end
    local why = words.say(reason)
    if #lacks > 0 then why = words.say({code = "drills_lack", lacks = lacks, last = why}) end
    tell(rec, "Couldn't build the drills for your " .. st.order.kind .. ": " .. why .. ".")
    M.order_failed(rec, st, #lacks > 0 and why or words.say({code = "drills_first", last = why}))
    return nil, why
  end
  for _, goal in ipairs(wanted) do
    -- (An electric coal drill into a chest is the coal mine's to the survey: never counted, one after another went up until no room was left.)
    local n = (w.count[key(goal)] or 0) + (goal.kind == "chest" and goal.ore == "coal" and w.mine_drills or 0)
    local met = n >= goal.target or (goal.ore == "coal" and goal.kind == "loop" and w.count.coal_belt ~= nil)
    if not met then
      if s.skipped[id(goal)] then return give_up({code = "failed_too_often", what = goal.label}) end
      local action, why, stuck = build(rec, w, goal)
      if stuck then return give_up(why) end
      if action then
        action.starter_order = true
        action.describe = "for your " .. st.order.kind .. ": " .. action.describe
      end
      return action, why and ("for your " .. st.order.kind .. ": " .. words.say(why)) or nil
    end
  end
  rec.starter = nil
  tell(rec, "The drills for your order are up. Starting the " .. st.order.kind .. " of " .. tostring(st.order.args.count) ..
    " " .. tostring(st.order.args.item) .. ".")
  M.start_order(rec, st)
  return nil, {code = "order_started_built", order = st.order.kind}
end

-- The order the drills were built for, started again (drills_ready: it collects from them or ends). A queued
-- task's order keeps its task (st.task): the task finishes with this order's own result (tasks.lua).
function M.start_order(rec, st)
  -- (A task's order starts again only while its task is still running: cancelled, stopped or cleared meanwhile,
  -- it's left alone.)
  if st.task and jobs.task_running and not jobs.task_running(rec, st.task) then return end
  st.order.args.drills_ready = true -- (so it collects from them instead of asking for more)
  local ok, err = util.as(rec, st.asker, jobs.start, rec, st.order.kind, st.order.args)
  if not ok then util.unexpected("job " .. st.order.kind, err) end
  if ok and st.task and rec.job then jobs.give_task(rec, st.task) end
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
