-- The build order's next step: research (what the lab researches next), next_goal, later_steps, progress (the one number the log shows) and the gear crafting between steps.

local classes = require("scripts.words.classes")
local locate = require("scripts.core.where")
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local research_own = require("scripts.production.research_own")
local techs = require("scripts.knowledge.tech")
local power = require("scripts.knowledge.power")
local ap_core = require("scripts.auto.autopilot_core")
local crafts = require("scripts.crew.crafts")
local handcraft = require("scripts.core.handcraft")
local id = ap_core.id
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_steam = require("scripts.auto.autopilot_steam")
local ap_science = require("scripts.auto.autopilot_science")
local ap_coal = require("scripts.auto.autopilot_coal")
local by_type = require("scripts.core.built")
local DRILL = ap_core.DRILL
local PACK = ap_core.PACK
local PACK_BATCH = ap_core.PACK_BATCH
local LAB_LOW = ap_core.LAB_LOW
local GEAR = ap_core.GEAR
local GEAR_TARGET = ap_core.GEAR_TARGET
local GEAR_BATCH = ap_core.GEAR_BATCH
local key = ap_core.key
local state = ap_core.state
local tell = ap_core.tell
local BASE = ap_steps.BASE
local GROWTH = ap_steps.GROWTH
local STEAM = ap_steps.STEAM
local POWERED_LAB = ap_steps.POWERED_LAB
local SCIENCE = ap_steps.SCIENCE
local SCIENCE_GEARS = ap_steps.SCIENCE_GEARS
local RESEARCH = ap_steps.RESEARCH
local COAL_BELT = ap_steps.COAL_BELT
local ore_under = ap_survey.ore_under
local insert = ap_actions.insert
local round = ap_actions.round
local craft = ap_acquire.craft
local get_items = ap_acquire.get_items
local steam = ap_steam.steam
local powered_lab = ap_science.powered_lab
local science = ap_science.science
local feed_science = ap_science.feed_science
local coal_belt = ap_coal.coal_belt
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- The first technology of RESEARCH (or a prerequisite of it) still to research.
local function next_research(force)
  for _, name in ipairs(RESEARCH) do
    local tech = force.technologies[name]
    if tech and not tech.researched then return techs.first(tech) end
  end
end

-- Whether all of those are researched: from then on a technology picked beside the build order takes nothing from it.
function P.researched(force) return next_research(force) == nil end

-- Researches RESEARCH in the lab, crafting red science and keeping the lab stocked. Nil when all done.
local function research(rec, w)
  local s, e = state(rec), rec.entity
  local force = e.force
  local tech = next_research(force)
  if not tech then return nil end
  if tech.prototype.research_trigger then return M.unlock.toward(rec, w, "research", tech, M.H) end
  -- The owner's own research choice stands; packs go into the lab either way.
  research_own.queue(rec, tech)
  if s.researching ~= tech.name then
    s.researching = tech.name
    tell(rec, "Researching " .. tech.name .. ".")
  end
  local progress = "researching " .. tech.name .. " (" .. math.floor(techs.progress(force, tech) * 100) .. "%)"
  -- The science assembler makes the packs once it's up; it only needs feeding.
  if w.count.science then
    local action, waiting = feed_science(rec, w)
    return action, waiting or progress
  end
  local lab = w.labs[1]
  local in_lab = lab.get_inventory(defines.inventory.lab_input).get_item_count(PACK)
  local have = e.get_item_count(PACK)
  if in_lab < LAB_LOW and have > 0 then return round(rec, {insert(lab, PACK, have)}, "filling the lab with science") end
  if in_lab + have < PACK_BATCH then
    local action, waiting, busy = get_items(rec, w, {{PACK, PACK_BATCH}}, "science packs")
    if busy then return action, waiting end
    return nil, {code = "crafting_packs", tech = tech.name}
  end
  return nil, progress
end

---------------------------------------------------------------------------

-- How many of `goal` stand for this engineer: its own, and of the drill and furnace pairs the opening grows by also those of the force's
-- other engineers in keep-busy mode at this base, whoever owns them, as each last counted them. (Each put up all ten: twice the drills to
-- refuel, twice the pollution, and power no sooner. The first of each kind, the coal and the stone stay each one's own: nobody takes from
-- another's.)
local function shared(rec, w, goal)
  local n, s = w.count[key(goal)] or 0, state(rec)
  if goal.kind ~= "pair" then return n end
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    local o = other ~= rec and (storage.keep_busy or {})[id] and other.auto
    if o and o.stands and o.stands.surface == rec.entity.surface.name and o.stands.force == rec.entity.force.name and o.home and s.home
        and util.distance(o.home, s.home) <= M.sources.REACH then
      n = n + (o.stands.count[key(goal)] or 0)
    end
  end
  return n
end

-- Iron pairs of its own an engineer stops at while guarding comes first (M.guard_first). Power, a lab, ten packs and two loaded turrets take
-- some 250 iron, and a pair costs its building and refueling before it gives any: measured with one and two engineers on two maps, the
-- first loaded turret stood at minutes 12.3 to 14.4 with 4 pairs, 11.6 to 15.3 with 5 to 7 and 11.9 to 18.6 with all ten; with 2, up to 19.4.
local GUARD_PAIRS = 4

local function next_goal(rec, w)
  local s = state(rec)
  local base = true
  -- Burner coal drills are done with once the coal belt runs (repair picks them up).
  local function met(goal, n)
    return (n or w.count[key(goal)] or 0) >= goal.target or (goal.ore == "coal" and w.count.coal_belt ~= nil)
      -- Iron and copper pairs are done with once ore lines are planned, or being planned (they replace them,
      -- on the same fields), unless building them was given up before they were done (M.lines_given_up):
      -- then pairs moved out of their way are built again, or those plates stop.
      or (goal.kind == "pair" and (s.ore_plan ~= nil or s.lines_work ~= nil) and not M.lines_given_up(s))
  end
  for _, goal in ipairs(BASE) do
    if not met(goal) then
      base = false
      if not s.skipped[id(goal)] then return goal end
    end
  end
  -- "Stop hand mining": once the base is up, coal and stone come from the drills.
  if base and not s.base_done then
    s.base_done = true
    tell(rec, "The base is up: no more hand mining, coal and stone come from the drills now.")
  end
  local best, best_r
  local guard = M.guard_first(rec, w)
  for _, goal in ipairs(GROWTH) do
    local n = shared(rec, w, goal)
    local enough = guard and goal.ore == "iron-ore" and (w.count[key(goal)] or 0) >= GUARD_PAIRS
    local r = (enough or met(goal, n)) and 1 or n / goal.target
    if r < 1 and not s.skipped[id(goal)] and (not goal.without or s.skipped[goal.without]) and (not best_r or r < best_r) then
      best, best_r = goal, r
    end
  end
  return best
end
P.next_goal = next_goal -- (for test:lines-race)

-- The iron or copper pair to put back while the ore lines that will replace them still wait for their plates, or nil: next_goal is done with pairs
-- once the lines are planned, and after biters took them nothing made the plates the lines wait for. As many as stood when the lines were
-- planned (`plan.pairs`), at least LEAST, never more than the build order's own (a dry one counts: it is moved).
-- `down`: the same for lines that were done and make none of a plate, what was destroyed of them waiting for plates (autopilot_decide).
local PLATE_OF = {["iron-ore"] = "iron-plate", ["copper-ore"] = "copper-plate"}
local LEAST = {["iron-ore"] = GUARD_PAIRS, ["copper-ore"] = 1}
-- (`back`: a burner drill still in the pack does, ap_build.build.)
local function lost_pair(goal) return {kind = goal.kind, ore = goal.ore, target = goal.target, label = goal.label, back = true} end
function P.pairs_back(rec, w, down)
  local s = state(rec)
  local plan = s.ore_plan
  if not (plan and s.base_done and s.route == "vanilla") or (down and not plan.done) or not down and (plan.done or #w.line_furnaces > 0) then return nil end
  local best, best_r
  for _, goal in ipairs(GROWTH) do
    if goal.kind == "pair" and not (down and M.lines_make(w, PLATE_OF[goal.ore])) and not s.skipped[id(goal)] and shared(rec, w, goal) < goal.target then
      local want = math.min(goal.target, math.max(LEAST[goal.ore], (plan.pairs or {})[goal.ore] or 0))
      local r = ((w.count[key(goal)] or 0) + #w.dry_pairs) / want
      if r < 1 and (not best_r or r < best_r) then best, best_r = lost_pair(goal), r end
    end
  end
  return best
end

-- The pair that makes `plate`, to put up where `bootstrap` would dig its ore by hand: the base has been up, so its drills are gone. Nil when all
-- the build order has of them stand, or keep-busy isn't at its build order.
function P.pair_for(rec, w, ore)
  local s = state(rec)
  if not (s.base_done and s.route == "vanilla" and (storage.keep_busy or {})[rec.id]) then return nil end
  for _, goal in ipairs(GROWTH) do
    if goal.kind == "pair" and goal.ore == ore and not s.skipped[id(goal)] and shared(rec, w, goal) + #w.dry_pairs < goal.target then return lost_pair(goal) end
  end
end

-- The coal loop to put up before any machine is refueled, or nil: the base is up and nothing mines coal for it any more (biters took the
-- loops). Refueling first burnt what was dug by hand for the loop, again and again, and it never went up.
function P.coal_first(rec, w)
  local s = state(rec)
  if not s.base_done or s.route ~= "vanilla" or #w.loop_drills > 0 or w.count.coal_belt or w.mine_chests then return nil end
  local goal = next_goal(rec, w)
  return goal and goal.kind == "loop" and goal or nil
end

local GRID_RETRY = 3600 -- how soon a network that couldn't carry a lab is looked at again

-- After the drills: steam power, the lab, then research, with a science assembler once automation is in.
-- Returns the action or why it waits; done is true once all of it is.
local function later_steps(rec, w)
  local s, e = state(rec), rec.entity
  local automation = e.force.technologies[RESEARCH[1]]
  -- (No plant of its own to be had, but the force has power near home: the lab goes on that network, and the rest follows.)
  local theirs = s.skipped.steam and (w.count.steam or 0) == 0 and power.load(e.surface, e.force, locate.home(rec)) ~= nil
  local steps = {{STEAM, steam}, {POWERED_LAB, powered_lab}}
  if automation and automation.researched then
    steps[3] = {SCIENCE, science}
    steps[4] = {SCIENCE_GEARS, science}
  end
  for _, step in ipairs(steps) do
    local goal, run_step = step[1], step[2]
    local optional = goal == SCIENCE or goal == SCIENCE_GEARS
    -- The gear assembler goes with a science assembler.
    local skip = optional and (s.skipped[goal.count] or (goal == SCIENCE_GEARS and not w.count.science)) or goal == STEAM and theirs
    local on_theirs = goal == POWERED_LAB and theirs
    if (w.count[goal.count] or 0) == 0 and not skip then
      if s.skipped[goal.count] then return nil, {code = "step_skipped", label = goal.label} end
      if on_theirs and game.tick < (s.grid_retry or 0) then return nil, s.grid_why end
      local action, why, stuck = run_step(rec, w, goal)
      if stuck and on_theirs then
        -- (Said once and looked at again soon: whose network it is may make it grow.)
        s.grid_retry, s.grid_why = game.tick + GRID_RETRY, words.wrap(why, {code = "no_grid_lab"})
        ap_core.tell_once(rec, "grid_lab", "I have no lab on the power near home yet: " .. words.say(why) .. ".")
        return nil, s.grid_why
      end
      if stuck then
        s.skipped[goal.count] = true
        ap_core.tell_once(rec, goal.count, "Skipping the " .. goal.label .. ": " .. words.say(why) .. ".")
      end
      -- Without the assemblers, research carries on with hand-crafted packs (or gears).
      if not (stuck and optional) then return action, why end
    end
  end
  local action, why = research(rec, w)
  if action or why then return action, why end
  -- (Running: what is built is known by the works, its plan claims no ground any more.)
  if (w.count.coal_belt or 0) > 0 and s.coal_line then s.coal_line.done = true end
  if (w.count.coal_belt or 0) == 0 and not s.skipped.coal_belt then
    local stuck
    action, why, stuck = coal_belt(rec, w)
    if not stuck then return action, why end
    s.skipped.coal_belt = true
    ap_core.tell_once(rec, "coal_belt", "Skipping the " .. COAL_BELT.label .. ": " .. words.say(why) .. ".")
  end
  return nil, nil, true
end

-- The build order's steps, and whether each is done, for observe (so the AI knows
-- not to start them over).
local function progress(rec, w)
  local e = rec.entity
  -- Written for a standard start: elsewhere (no such patches near home) it would only teach Nauvis's steps.
  if not M.vanilla_here(rec) then return nil end
  local c = w.count
  local function of(n, target) return (n or 0) .. " of " .. target .. ((n or 0) >= target and " (done)" or "") end
  -- What's really built on each ore, by kind of drill (counted from the map, so it's never a plan).
  local drills = {}
  for _, entity in pairs(by_type.of(rec, "mining-drill")) do
    if entity.valid then
      local ore = ore_under(entity)
      if ore then
        drills[ore] = drills[ore] or {burner = 0, electric = 0}
        local kind = entity.name == DRILL and "burner" or "electric"
        drills[ore][kind] = drills[ore][kind] + 1
      end
    end
  end
  local built = {}
  for _, ore in ipairs(M.sources.START_ORES) do
    local d = drills[ore] or {burner = 0, electric = 0}
    built[#built + 1] = ore .. " " .. d.burner .. " burner/" .. d.electric .. " electric"
  end
  local plan = state(rec).ore_plan
  local lines = {
    "drills on each ore now: " .. table.concat(built, ", "),
    "iron drill/furnace pairs: " .. of(c["pair:iron-ore"], 10) .. (plan and " (being replaced by ore lines)" or ""),
    "coal drills in loops: " .. (c["loop:coal"] or 0) .. ((c["ring:coal"] or 0) > 0 and ", with a ring of four (done)" or ", no ring of four yet"),
    "copper drill/furnace pairs: " .. of(c["pair:copper-ore"], 2) .. (plan and " (being replaced by ore lines)" or ""),
    "stone drill into a chest: " .. of(c["chest:stone"], 1),
    "iron gear wheels: " .. of(e.get_item_count(GEAR), GEAR_TARGET),
    "steam power: " .. ((c.steam or 0) > 0 and (c.steam .. " steam engines") or "not yet"),
    "lab on power: " .. ((c.lab or 0) > 0 and (c.lab .. " labs") or "not yet"),
    "red science assemblers feeding labs: " .. (c.science_units or 0),
    "gear assembler feeding them, plates from chests: " .. ((c.science_gears or 0) > 0 and "done" or "not yet"),
    "ore lines (electric drills, belts, smelting area): " .. (not plan and "not yet" or plan.done and "built" or "being built"),
  }
  local done = {}
  for _, name in ipairs(RESEARCH) do
    local tech = e.force.technologies[name]
    done[#done + 1] = name .. (tech and tech.researched and " (done)" or " (not yet)")
  end
  lines[#lines + 1] = "research: " .. table.concat(done, ", ")
  lines[#lines + 1] = COAL_BELT.label .. ": " .. ((c.coal_belt or 0) > 0 and "done" or "not yet")
  return lines
end

-- Free time: hand-craft iron gear wheels from spare plates, up to 100 (drills and the
-- science assembler use them).
local function gears(rec, why)
  local e = rec.entity
  if crafts.busy(rec) or classes.mentions(why, "iron-plate") then return end
  local have = e.get_item_count(GEAR)
  if have >= GEAR_TARGET then return end
  local n = math.min(GEAR_BATCH, GEAR_TARGET - have, handcraft.count(e, GEAR))
  if n > 0 and e.get_item_count("iron-plate") >= 2 * n + 10 then craft(rec, GEAR, n) end
end

function P.init(facade) M = facade end
P.research = research
P.next_goal = next_goal
P.later_steps = later_steps
P.progress = progress
P.gears = gears
return P
