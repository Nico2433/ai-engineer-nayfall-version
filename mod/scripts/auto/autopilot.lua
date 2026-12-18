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
local H = P_helpers.H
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
local goal_work = P_decide.goal_work
local decide = P_decide.decide
M.ORDER_KINDS = P_decide.ORDER_KINDS
M.SURVEY_UNITS = P_decide.SURVEY_UNITS
M.cut_for_fuel = P_decide.cut_for_fuel
M.fuel_order = P_decide.fuel_order
function M.route(rec)
  local planet = rec.entity.surface.planet
  return planet and planet.name == "nauvis" and "vanilla" or "general"
end

-- Keep-busy's own goals off Nauvis start at this rate (per minute).
M.GENERAL_RATE = 5

-- A goal of the owner's ledger on this surface making `item` (not cancelled): the active or complete one
-- first, the owner's before keep-busy's.
function M.goal_making(rec, item)
  local best, best_rank
  local surface = rec.entity.surface.name
  for _, g in ipairs(goals.list(rec.id)) do
    -- (Scale goals (reconcile_science) are extras: never the goal that makes the pack.)
    if g.item == item and g.surface == surface and g.status ~= "CANCELLED" and not M.is_scale(g) then
      local rank = ((g.status == "ACTIVE" or g.status == "COMPLETE") and 0 or 2) + (g.origin == "PLAYER" and 0 or 1)
      if not best_rank or rank < best_rank then best, best_rank = g, rank end
    end
  end
  return best
end

-- What keep-busy's own science goal for `pack` makes per minute for `labs` labs researching `tech`: the labs' use (cells.science_rate),
-- GENERAL_RATE for what isn't a pack of the technology.
function M.autonomous_rate(rec, w, tech, pack)
  return tech and cells.science_rate(rec, w, tech, pack) or M.GENERAL_RATE
end

-- The rate per minute of the goals keep-busy added for `item` on this surface (not cancelled or blocked).
function M.autonomous_total(rec, item, without_scale)
  local total, surface = 0, rec.entity.surface.name
  for _, g in ipairs(goals.list(rec.id)) do
    if g.item == item and g.surface == surface and g.origin ~= "PLAYER" and g.status ~= "CANCELLED" and g.status ~= "BLOCKED"
        and not (without_scale and M.is_scale(g)) then total = total + g.rate end
  end
  return total
end

-- Whether the owner has a goal of their own for `item` here (not cancelled): keep-busy never sizes or adds anything for that item.
function M.player_goal_for(rec, item)
  local surface = rec.entity.surface.name
  for _, g in ipairs(goals.list(rec.id)) do
    if g.item == item and g.surface == surface and g.origin == "PLAYER" and g.status ~= "CANCELLED" then return true end
  end
  return false
end

-- Keep the packs keep-busy's own goals make equal to what the labs at work on `tech` use (their summed speeds): called while a pack goal runs
-- and the lab research is the target. The first goal was sized for the labs there were; when the labs use more, one more goal of the difference
-- is added under its own tag (an autonomous one: never the owner's, whatever rate key it would have), tried once per size wanted.
M.SCALE_BACKOFF = 3600
M.SCALE_MAX = 8 -- scale goals per pack, cancelled ones counted
function M.is_scale(g) return g.tag and g.tag:find("^scale") ~= nil end
function M.reconcile_science(rec, w, tech)
  if not tech then return end
  local s, surface = state(rec), rec.entity.surface.name
  -- (`science_sized`: per surface and pack, what was last asked and when; old marks may lack fields.)
  if type(s.science_sized) ~= "table" then s.science_sized = {} end
  for _, i in ipairs(tech.research_unit_ingredients or {}) do
    local pack = i.name
    local base = M.goal_making(rec, pack)
    if base and base.origin ~= "PLAYER" and (base.status == "ACTIVE" or base.status == "COMPLETE") and not M.player_goal_for(rec, pack) then
      -- The scale goals for the pack here: one the owner paused or cancelled (ours are marked `replaced` when we replace them) is final.
      local scales, pending, final, n = {}, nil, false, 0
      for _, g in ipairs(goals.list(rec.id)) do
        if M.is_scale(g) and g.item == pack and g.surface == surface then
          n = n + 1
          if g.status == "PAUSED" or (g.status == "CANCELLED" and not g.replaced) then final = true end
          if g.status ~= "CANCELLED" then
            scales[#scales + 1] = g
            -- (Nothing placed yet, or blocked: it can still be replaced without abandoning a built column.)
            -- (Only one with nothing placed: a built goal that later blocked is left to the autonomous goals' own retry, never cancelled here.)
            if not g.block and (g.status == "BLOCKED" or g.status == "ACTIVE") then pending = g end
          end
        end
      end
      local want = M.autonomous_rate(rec, w, tech, pack)
      local needed = want - M.autonomous_total(rec, pack)
      if needed > 0 and not final and (pending or n < M.SCALE_MAX) then
        local key = surface .. "|" .. pack
        local mark = type(s.science_sized[key]) == "table" and s.science_sized[key] or {}
        -- Tried again when the rate wanted changes or after a backoff that doubles each time it stays short (a blocked goal is not planned
        -- again every decision).
        local tries = mark.want == needed and (mark.tries or 0) or 0
        local wait = M.SCALE_BACKOFF * 2 ^ math.max(tries - 1, 0)
        if mark.want ~= needed or (game.tick - (mark.tick or 0) >= wait and tries < 6) then
          local rate = needed
          if pending then
            -- A scale goal with nothing built is replaced at the rate that makes up the difference (its own counted when it was active).
            rate = needed + (pending.status == "ACTIVE" and pending.rate or 0)
            pending.status, pending.replaced = "CANCELLED", true
            goals.touch(pending, rec.id)
          end
          -- (A built one stays as it is: the difference is a further scale goal with its own index.)
          local tag = "scale" .. (n + 1)
          local ok, added = pcall(goals.add, rec, pack, rate, "AUTONOMOUS", nil, tag)
          s.science_sized[key] = {want = needed, tick = game.tick, tries = tries + 1}
          if ok and added then added.tag = tag end
          if ok and added and added.status == "ACTIVE" then
            tell(rec, "Next: the labs use " .. util.rate_text(want) .. " of " .. pack .. ": making " .. util.rate_text(rate) .. " more.")
          end
        end
      end
    end
  end
end

-- Carries out a milestone intent: a job, or nil, what it waits for, and why it gives up on it here (then
-- M.general skips it and chooses again) with a code when there is one (unlock.lua's, or CANCELLED).
function M.carry_out(rec, w, intent)
  local s, force = state(rec), rec.entity.force
  local tech = intent.tech and force.technologies[intent.tech]
  if intent.kind == "trigger" then
    if not tech or tech.researched then return nil, intent.tech .. " is researched" end
    local action, why, code = M.unlock.advance(rec, w, tech, H)
    if action then return action end
    return nil, why, code and why or nil, code
  elseif intent.kind == "automate" then
    -- (A goal for it the owner cancelled here: never added again.)
    for _, g in ipairs(goals.list(rec.id)) do
      if g.item == intent.pack and g.surface == rec.entity.surface.name and g.origin == "PLAYER" and g.status == "CANCELLED"
          and not M.goal_making(rec, intent.pack) then
        return nil, nil, "you cancelled your goal for " .. intent.pack .. " here; left alone", "CANCELLED"
      end
    end
    -- Through the goal ledger: the owner's goal for the pack is reused (never replanned, unpaused or
    -- replaced); keep-busy's own is added once, and planned again once per change of research or goals
    -- while blocked.
    local goal = M.goal_making(rec, intent.pack)
    local rev = (storage.milestones and storage.milestones[rec.id] or {}).rev
    s.replanned = s.replanned or {}
    if not goal or (goal.origin ~= "PLAYER" and goal.status == "BLOCKED" and s.replanned[intent.pack] ~= rev) then
      s.replanned[intent.pack] = rev
      local rate = M.autonomous_rate(rec, w, tech, intent.pack)
      local ok, added = pcall(goals.add, rec, intent.pack, rate, "AUTONOMOUS")
      if not ok then return nil, nil, "can't plan " .. intent.pack .. ": " .. tostring(type(added) == "table" and added.message or added) end
      goal = added
      if goal.status == "ACTIVE" then tell(rec, "Next: automating " .. intent.pack .. " (" .. util.rate_text(rate) .. ") for " .. intent.tech .. ".") end
    end
    if goal.status == "ACTIVE" or goal.status == "COMPLETE" then
      return nil, "automating " .. intent.pack .. " (" .. goal.id .. " " .. goal.status:lower() .. ")"
    end
    if goal.origin == "PLAYER" then return nil, nil, "your goal for " .. intent.pack .. " is " .. goal.status:lower() .. "; left as it is" end
    -- (Blocked on something from another planet: the owner is asked, with the goal's item, count and source.)
    local a = goal.ask_owner
    if a and tostring(goal.reason):find("NEEDS_IMPORT", 1, true) then
      return nil, nil, intent.pack .. " can't be automated yet: " .. tostring(goal.reason), "NEEDS_IMPORT",
        {items = prototypes.item[a.item] and {a.item} or {}, fluids = not prototypes.item[a.item] and {a.item} or nil,
          count = a.count, planets = a.planets, what = intent.pack .. " (goal " .. goal.id .. ")"}
    end
    return nil, nil, intent.pack .. " can't be automated yet: " .. tostring(goal.reason)
  elseif intent.kind == "research" then
    if not tech or tech.researched then return nil, intent.tech .. " is researched" end
    -- The technology first, then a lab that takes all its packs; the force's research is never reordered.
    local current = force.current_research
    if current and current.name ~= tech.name then return nil, "waiting: " .. current.name .. " is being researched" end
    M.reconcile_science(rec, w, tech)
    local action, why, stuck = cells.in_lab(rec, w, tech, H, "(keep-busy)")
    if action then return action end
    return nil, why, stuck and why or nil
  elseif intent.kind == "recycle" then
    -- (Nil, nil: the engineer can't do it here, and M.general asks.)
    return M.salvage.advance(rec, w, intent, H, M.unlock.advance)
  elseif intent.kind == "import" then
    -- (Item names kept as they are for the delivery check; fluids apart, only said.)
    local items, fluids, said = {}, {}, {}
    for _, n in ipairs(intent.needs or {}) do
      if n:sub(1, 2) == "f:" then fluids[#fluids + 1] = n:sub(3); said[#said + 1] = n:sub(3) .. " (fluid)"
      else items[#items + 1] = n; said[#said + 1] = n end
    end
    local why = intent.tech .. " needs " .. table.concat(said, ", ") .. " from another planet"
    if tech and tech.prototype.research_trigger then
      -- (Once what it needs is held, the trigger is tried: hand-crafting takes from the inventory.)
      local held = true
      for _, n in ipairs(intent.needs or {}) do
        if n:sub(1, 2) == "f:" or M.held(rec, n) < 1 then held = false; break end
      end
      if held then
        local action, waiting = M.unlock.advance(rec, w, tech, H)
        if action or waiting then return action, waiting end
      end
      return nil, nil, why, "NEEDS_IMPORT", {items = items, fluids = fluids, what = intent.tech}
    end
    -- A lab technology: its first pack no goal makes here goes through the ledger, whose goal says what to
    -- bring (item, count, source).
    for _, i in ipairs(tech and tech.research_unit_ingredients or {}) do
      local g = M.goal_making(rec, i.name)
      if not (g and (g.status == "ACTIVE" or g.status == "COMPLETE")) then
        return M.carry_out(rec, w, {kind = "automate", key = intent.key, pack = i.name, tech = intent.tech, text = intent.text})
      end
    end
    return nil, nil, why, "NEEDS_IMPORT", {items = items, fluids = fluids, what = intent.tech}
  end
  return nil, nil
end

-- Whether a machine of the engineer's is at work (a hand furnace smelting what's waited for, a drill, a lab).
M.WORKING_TYPES = {furnace = true, ["assembling-machine"] = true, lab = true, ["mining-drill"] = true}
function M.machines_working(rec)
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and M.WORKING_TYPES[entity.type] and entity.status == defines.entity_status.working then return true end
  end
  return false
end

-- How many of `item` the engineer has where it can take them: its inventory and its own chests.
function M.held(rec, item)
  local n = rec.entity.get_item_count(item)
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and entity.type == "container" and entity.surface == rec.entity.surface then n = n + entity.get_item_count(item) end
  end
  return n
end

-- What's done toward an intent, for the record: a craft trigger's credited crafts, a goal's id, status and
-- measured output, research progress.
function M.progress_of(rec, intent)
  local force = rec.entity.force
  local tech = intent.tech and force.technologies[intent.tech]
  local trigger = tech and tech.prototype.research_trigger
  if intent.kind == "trigger" and trigger then
    if trigger.type == "craft-item" then return triggers.progress(force, tech.name) .. " of " .. (trigger.count or 1) .. " crafted" end
    return "to " .. (intent.action or "do") .. " " .. tostring(intent.target)
  end
  if intent.kind == "automate" or intent.kind == "import" then
    local g = intent.pack and M.goal_making(rec, intent.pack)
    if g then
      local measured
      for _, t in ipairs(g.tasks or {}) do
        if t.kind == "VERIFY" and t.measured then measured = t.measured end
      end
      return "goal " .. g.id .. " " .. g.status:lower() .. (measured and (", " .. util.rate_text(measured) .. " measured") or "")
    end
  end
  if tech and force.current_research and force.current_research.name == tech.name then
    return "researching, " .. math.floor(force.research_progress * 100) .. "%"
  end
end

-- Keep-busy off Nauvis: its own goals first (built and fed as anywhere), then the next milestone
-- (milestones.lua) carried out (M.carry_out). An intent it can't carry out here is skipped, said once,
-- and another chosen; one needing something from another planet becomes a request to the owner (told once,
-- then waited for). The record (milestones.record) says where it stands: working, waiting (with why),
-- needs_owner or nothing_left; the last two wake the AI once (M.settle).
-- (Codes of things this world can't do until research changes it: skipped till then.)
M.STICKY = {UNSUPPORTED = true, NO_RECIPE = true}
function M.general(rec, w)
  local e = rec.entity
  local r = M.milestones.record(rec.id, e.surface)
  -- Requests: looked at again when research changed (the research revision, not a recomputed world status),
  -- and their delivery looked for now and then. A delivery lets the intent be tried again once per research
  -- revision; whether it was enough shows when it's tried (M.milestones.after).
  local research = M.milestones.research_rev(e.force)
  if r.research_rev ~= research then
    r.research_rev = research
    M.milestones.reopen_all(r)
    r.woken = nil
  elseif next(r.requests) and game.tick >= (r.check_at or 0) then
    r.check_at = game.tick + M.milestones.CHECK_TICKS
    for _, key in ipairs(M.milestones.delivered(r, function(item) return M.held(rec, item) end, research)) do
      M.milestones.unskip(rec.id, key)
      state(rec).replanned = {}
    end
  end
  -- (The fuel drill first: goal work keeps the engineer busy for long stretches, and the drill is what makes its burners' fuel by itself.)
  local action = M.fuel_drill(rec, w)
  if action then return M.settle(rec, r, "working", nil, action) end
  local goal_why
  action, goal_why = goal_work(rec, w, "AUTONOMOUS", true)
  if action then return M.settle(rec, r, "working", nil, action) end
  for _ = 1, 4 do
    local intent = M.milestones.current(rec, M.search_center(rec), goals.list(rec.id))
    if intent.kind == "idle" then
      r.tech, r.input, r.progress, r.next_check = nil, nil, nil, nil
      local asks = {}
      local keys = {}
      for k in pairs(r.requests) do keys[#keys + 1] = k end
      table.sort(keys)
      for _, k in ipairs(keys) do asks[#asks + 1] = M.milestones.request_text(r.requests[k]) end
      if #asks > 0 then return M.settle(rec, r, "needs_owner", table.concat(asks, "; ")) end
      local skipped = M.milestones.skipped(rec.id, 3)
      return M.settle(rec, r, "nothing_left", "nothing left it can research or automate here by itself" ..
        (#skipped > 0 and (" (left: " .. table.concat(skipped, "; ") .. ")") or ""))
    end
    r.tech, r.input = intent.tech, intent.pack or intent.target or (intent.needs and table.concat(intent.needs, ", "))
    r.ordinal = M.milestones.ordinal(goals.list(rec.id), e.surface.name)
    r.next_check = intent.ready_at
    local act, why, give_up, code, ask = M.carry_out(rec, w, intent)
    r.progress = M.progress_of(rec, intent)
    -- (What the owner brought got it going: said once, and the milestone moved on.)
    local done = M.milestones.after(r, intent.key, ask, function(item) return M.held(rec, item) end)
    if done == "got" then tell(rec, "Got what I asked for (" .. intent.text .. "): carrying on.") end
    if done then r.woken = nil end
    -- (A new target the engineer works on or waits for: needing the owner later is news again.)
    if (act or not give_up) and r.target_key ~= intent.key then r.target_key, r.woken = intent.key, nil end
    if act then return M.settle(rec, r, "working", nil, act) end
    -- (A recycler step it can't do here: said to the owner once and waited for.)
    if intent.kind == "recycle" and not give_up and not why then
      local step = M.milestones.recycle_step(intent.recycle, M.salvage.standing(rec, intent.recycle.machine))
      if r.told[intent.key] ~= step then
        r.told[intent.key] = step
        tell(rec, "I can't do the next step by myself yet: " .. step .. " (for " .. intent.tech .. ").")
        r.woken = nil
      end
      return M.settle(rec, r, "needs_owner", step)
    end
    if not give_up then
      local say = M.milestones.text(intent, game.tick) .. ((why or goal_why) and (": " .. (why or goal_why)) or "")
      -- (The base is at work when a goal of keep-busy's is being built, crafting is queued, the lab runs or
      -- a machine of the engineer's works.)
      local busy = rec.crafting or e.crafting_queue_size > 0 or goals.has_work(rec, true)
        or (intent.kind == "research" and e.force.current_research ~= nil) or M.machines_working(rec)
      return M.settle(rec, r, busy and "working" or "waiting", say)
    end
    if ask then
      if M.milestones.request(r, intent.key, ask) == "new" then
        tell(rec, "I need something from another planet: " .. M.milestones.request_text(ask) .. ". I'll carry on once it's here.")
        r.woken = nil
      end
      r.check_at = r.check_at or (game.tick + M.milestones.CHECK_TICKS)
    end
    -- (Said once per reason: a skip retried after research says it again only when the reason changed.)
    if M.milestones.skip_for(rec, intent.key, give_up, M.STICKY[code or ""] or code == "NEEDS_IMPORT") and not ask then
      tell(rec, "Leaving " .. intent.text .. " for now: " .. give_up .. ".")
    end
  end
  return M.settle(rec, r, "waiting", "choosing what's next")
end

-- Sets the record's state and the status line; needing the owner or having nothing left wakes the AI once
-- (an event). `r.woken` is cleared only when the milestone really changes (a new target, a request new or
-- delivered, research), never by a job alone: a finished goal's feeding mustn't wake the AI each cycle.
-- Returns the action (or nil and the status).
function M.settle(rec, r, st, reason, action)
  M.milestones.set_state(r, st, reason, game.tick)
  if (st == "needs_owner" or st == "nothing_left") and r.woken ~= st then
    r.woken = st
    -- (A request was told in the chat window already: the AI is told so, not to say it again.)
    util.emit(rec.id, st == "needs_owner" and "keep_busy_needs_owner" or "keep_busy_done",
      {surface = rec.entity.surface.name, reason = reason, told_owner = st == "needs_owner" or nil})
  end
  if action then return action end
  return nil, "keep-busy here: " .. (st == "needs_owner" and ("waiting for you to " .. reason) or reason)
end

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
