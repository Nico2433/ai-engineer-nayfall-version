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
local PACK = P_core.PACK
local POLE = P_core.POLE
local EAST = P_core.EAST
local NORTH = P_core.NORTH
local SOUTH = P_core.SOUTH
local WEST = P_core.WEST
local MAX_FAILS = P_core.MAX_FAILS
local REFUEL = P_core.REFUEL
local WOOD_RESERVE = P_core.WOOD_RESERVE
local PACK_BATCH = P_core.PACK_BATCH
local LAB_LOW = P_core.LAB_LOW
local GEAR = P_core.GEAR
local GEAR_TARGET = P_core.GEAR_TARGET
local GEAR_BATCH = P_core.GEAR_BATCH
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
local BASE = P_steps.BASE
local GROWTH = P_steps.GROWTH
local STEAM = P_steps.STEAM
local POWERED_LAB = P_steps.POWERED_LAB
local SCIENCE = P_steps.SCIENCE
local SCIENCE_GEARS = P_steps.SCIENCE_GEARS
local RESEARCH = P_steps.RESEARCH
local INSERTER = P_steps.INSERTER
local EDRILL = P_steps.EDRILL
local BELT = P_steps.BELT
local COAL_BELT = P_steps.COAL_BELT


---------------------------------------------------------------------------
-- What's built

local P_survey = require("scripts.auto.autopilot_survey")
local adopt = P_survey.adopt
local fuel = P_survey.fuel
local ore_under = P_survey.ore_under
local key_of = P_survey.key_of
local survey = P_survey.survey

---------------------------------------------------------------------------
local P_actions = require("scripts.auto.autopilot_actions")
P_actions.init(M)
local xy = P_actions.xy
local insert = P_actions.insert
local take = P_actions.take
local route = P_actions.route
local mine = P_actions.mine
---------------------------------------------------------------------------
local P_upkeep = require("scripts.auto.autopilot_upkeep")
P_upkeep.init(M)
local maintenance = P_upkeep.maintenance
M.feeder_fuel = P_upkeep.feeder_fuel
M.report_stuck_drills = P_upkeep.report_stuck_drills
---------------------------------------------------------------------------
local P_layout = require("scripts.auto.autopilot_layout")
local PASSABLE = P_layout.PASSABLE
local can_place = P_layout.can_place
local owner_clear = P_layout.owner_clear
local offsets = P_layout.offsets
---------------------------------------------------------------------------
local P_acquire = require("scripts.auto.autopilot_acquire")
P_acquire.init(M)
local craft = P_acquire.craft
local get_items = P_acquire.get_items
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
local repair = P_build.repair
---------------------------------------------------------------------------
-- Steam power, the lab and research

local P_place = require("scripts.auto.autopilot_place")
local unlocked = P_place.unlocked
local unlock_hint = P_place.unlock_hint
local present = P_place.present
local place_all = P_place.place_all

-- An offshore pump at the water nearest home, piped inland to a boiler and steam engine where there's room
-- to add more later (right by the water when there's no such room), the boiler fueled.
local function steam(rec, w)
  local s, e = state(rec), rec.entity
  local items = {"offshore-pump", "boiler", "steam-engine"}
  local ok, missing = unlocked(e.force, items)
  if not ok then return nil, "steam power: waiting for " .. unlock_hint(e.force, missing), nil, true end
  local water = power.nearest_water(e.surface, s.home, 512)
  if not water then return nil, "there's no water within 512 tiles", true end
  -- Plan once: the layout is kept (also while it's half built), so gathering for its pipes doesn't change it.
  local spot = s.plant
  if not (spot and (present(e.surface, "boiler", spot.boiler.position)
      or can_place(e.surface, e.force, "boiler", spot.boiler.position, spot.boiler.direction))) then
    -- (Out of fluid lines' blocks, a tile round: a steam pipe beside a line's would join the two.)
    -- (Every engineer's fluid goals on this surface, and everything the others have planned, not just this one's.)
    local fluid_areas = {}
    for _, id in ipairs(util.engineer_order()) do
      for _, goal in ipairs(goals.list(id)) do
        local a = goal.status ~= "CANCELLED" and goal.surface == e.surface.name and goal.block and goal.block.fluid and goal.block.area
        if a then
          fluid_areas[#fluid_areas + 1] = {left_top = {x = a.left_top.x - 1, y = a.left_top.y - 1},
            right_bottom = {x = a.right_bottom.x + 1, y = a.right_bottom.y + 1}}
        end
      end
    end
    -- (planned_areas isn't declared yet here: the shared claims helper reads it when called.)
    for _, box in ipairs(M.claims(rec)) do fluid_areas[#fluid_areas + 1] = box end
    spot = power.plant(e.surface, e.force, water, s.home, (unlocked(e.force, {"pipe"})), fluid_areas)
    if spot then spot.surface = e.surface.name end -- (no room: spot is nil and the check below says so)
    s.plant = spot
    goals.bump(e.surface.name) -- (a plant's room is reserved: a row's check reads it)
  end
  if not (spot and spot.boiler) then return nil, "there's no room by the water near " .. serpent.line(util.pos(water)), true end
  local places = {{items[1], spot.offshore_pump}}
  for _, p in ipairs(spot.pipes) do places[#places + 1] = {"pipe", {position = p}} end
  places[#places + 1] = {items[2], spot.boiler}
  places[#places + 1] = {items[3], spot.steam_engine}
  -- The whole footprint against every claim as it stands now (a plan kept from before may sit on what was claimed since).
  local clash = M.footprint_clash(rec, places)
  if clash then
    s.plant = nil
    return nil, "steam power: the planned plant " .. clash .. "; planning it again", true
  end
  local action, waiting, steps = place_all(rec, w, places, {{"coal", 20}}, STEAM.label)
  if not steps then return action, waiting end
  steps[#steps + 1] = {action = "insert", item = "coal", count = 20, x = spot.boiler.position.x, y = spot.boiler.position.y}
  return {kind = "steps", describe = "building a " .. STEAM.label, goal = STEAM, args = {steps = steps}}
end

local P_claims = require("scripts.auto.autopilot_claims")
P_claims.init(M)
local overlaps = P_claims.overlaps
local box_at = P_claims.box_at
local rotate = P_claims.rotate
local wire_reach = P_claims.wire_reach
local SIDES = P_claims.SIDES
local planned_areas = P_claims.planned_areas
M.claims = P_claims.claims
M.footprint_clash = P_claims.footprint_clash
M.place_box = P_claims.place_box
M.plan_changed = P_claims.plan_changed
M.planned_all = P_claims.planned_all

local P_science = require("scripts.auto.autopilot_science")
P_science.init(M)
local powered_lab = P_science.powered_lab
local inserter_toward = P_science.inserter_toward
local science = P_science.science
local more_science = P_science.more_science
local feed_science = P_science.feed_science

---------------------------------------------------------------------------
-- Coal by belt: two electric drills on the coal, a belt from them to the boiler and an inserter into it,
-- with poles along the belt. The belt ends beside the boiler on the side away from the engine, a tile out
-- (belt, inserter, boiler in a line), and in the fuel lane it runs straight along the line more boilers go
-- in, so each later boiler gets an inserter off it.

local P_coal = require("scripts.auto.autopilot_coal")
P_coal.init(M)
local MIN_COAL = P_coal.MIN_COAL
local coal_belt = P_coal.coal_belt

-- The first technology of RESEARCH (or a prerequisite of it) still to research.
local function next_research(force)
  local function open(tech)
    for _, pre in pairs(tech.prerequisites) do
      if not pre.researched then return open(pre) end
    end
    return tech
  end
  for _, name in ipairs(RESEARCH) do
    local tech = force.technologies[name]
    if tech and not tech.researched then return open(tech) end
  end
end

-- Researches RESEARCH in the lab, crafting red science and keeping the lab stocked. Nil when all done.
local function research(rec, w)
  local s, e = state(rec), rec.entity
  local force = e.force
  local tech = next_research(force)
  if not tech then return nil end
  if tech.prototype.research_trigger then return nil, "waiting for " .. tech.name .. " to unlock" end
  -- The owner's own research choice stands; packs go into the lab either way.
  if not force.current_research then force.add_research(tech) end
  if s.researching ~= tech.name then
    s.researching = tech.name
    tell(rec, "Researching " .. tech.name .. ".")
  end
  local progress = "researching " .. tech.name .. " (" .. math.floor(force.research_progress * 100) .. "%)"
  -- The science assembler makes the packs once it's up; it only needs feeding.
  if w.count.science then
    local action, waiting = feed_science(rec, w)
    return action, waiting or progress
  end
  local lab = w.labs[1]
  local in_lab = lab.get_inventory(defines.inventory.lab_input).get_item_count(PACK)
  local have = e.get_item_count(PACK)
  if in_lab < LAB_LOW and have > 0 then return route(rec, {insert(lab, PACK, have)}, "filling the lab with science") end
  if in_lab + have < PACK_BATCH then
    local action, waiting, busy = get_items(rec, w, {{PACK, PACK_BATCH}}, "science packs")
    if busy then return action, waiting end
    return nil, "crafting science packs for " .. tech.name
  end
  return nil, progress
end

---------------------------------------------------------------------------

local function next_goal(rec, w, limited)
  local s = state(rec)
  local base = true
  -- Burner coal drills are done with once the coal belt runs (repair picks them up).
  local function met(goal)
    return (w.count[key(goal)] or 0) >= goal.target or (goal.ore == "coal" and w.count.coal_belt ~= nil)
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
  -- No more drills while pollution is held back from the nests.
  if limited then return nil end
  local best, best_r
  for _, goal in ipairs(GROWTH) do
    local r = met(goal) and 1 or (w.count[key(goal)] or 0) / goal.target
    if r < 1 and not s.skipped[id(goal)] and (not goal.without or s.skipped[goal.without]) and (not best_r or r < best_r) then
      best, best_r = goal, r
    end
  end
  return best
end
M.next_goal = next_goal -- (for test:lines-race)

-- After the drills: steam power, the lab, then research, with a science assembler once automation is in.
-- Returns the action or why it waits; done is true once all of it is.
local function later_steps(rec, w)
  local s = state(rec)
  local automation = rec.entity.force.technologies[RESEARCH[1]]
  local steps = {{STEAM, steam}, {POWERED_LAB, powered_lab}}
  if automation and automation.researched then
    steps[3] = {SCIENCE, science}
    steps[4] = {SCIENCE_GEARS, science}
  end
  for _, step in ipairs(steps) do
    local goal, run_step = step[1], step[2]
    local optional = goal == SCIENCE or goal == SCIENCE_GEARS
    -- The gear assembler goes with a science assembler.
    local skip = optional and (s.skipped[goal.count] or (goal == SCIENCE_GEARS and not w.count.science))
    if (w.count[goal.count] or 0) == 0 and not skip then
      if s.skipped[goal.count] then return nil, "skipped the " .. goal.label end
      local action, why, stuck = run_step(rec, w, goal)
      if stuck then
        s.skipped[goal.count] = true
        tell(rec, "Skipping the " .. goal.label .. ": " .. why .. ".")
      end
      -- Without the assemblers, research carries on with hand-crafted packs (or gears).
      if not (stuck and optional) then return action, why end
    end
  end
  local action, why = research(rec, w)
  if action or why then return action, why end
  if (w.count.coal_belt or 0) == 0 and not s.skipped.coal_belt then
    local stuck
    action, why, stuck = coal_belt(rec, w)
    if not stuck then return action, why end
    s.skipped.coal_belt = true
    tell(rec, "Skipping the " .. COAL_BELT.label .. ": " .. why .. ".")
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
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and entity.type == "mining-drill" then
      local ore = ore_under(entity)
      if ore then
        drills[ore] = drills[ore] or {burner = 0, electric = 0}
        local kind = entity.name == DRILL and "burner" or "electric"
        drills[ore][kind] = drills[ore][kind] + 1
      end
    end
  end
  local built = {}
  for _, ore in ipairs({"iron-ore", "copper-ore", "coal", "stone"}) do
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
  if e.crafting_queue_size > 0 or (why and why:find("iron-plate", 1, true)) then return end
  local have = e.get_item_count(GEAR)
  if have >= GEAR_TARGET then return end
  local n = math.min(GEAR_BATCH, GEAR_TARGET - have, e.get_craftable_count(GEAR))
  if n > 0 and e.get_item_count("iron-plate") >= 2 * n + 10 then craft(rec, GEAR, n) end
end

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
local GROW_LOAD = P_electric.GROW_LOAD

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

local UNIT = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}

local function snap(p) return {x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5} end

-- The area an entity takes at p facing dir (0-3); collision boxes are given facing north.
local function footprint(name, p, dir)
  local b = prototypes.entity[name].collision_box
  local l, t, r, bt = b.left_top.x, b.left_top.y, b.right_bottom.x, b.right_bottom.y
  if dir == EAST or dir == WEST then l, t, r, bt = t, l, bt, r end
  return {{p.x + l, p.y + t}, {p.x + r, p.y + bt}}
end

-- Whether a part fits: placeable once trees and rocks are chopped (placing does that), with someone standing
-- there not counting (placing steps aside; the engineer often stands right where it just built). Also
-- returns what's in the way: why, and the entities.
local function part_fits(surface, force, part)
  local name = prototypes.item[part[1]].place_result.name
  if can_place(surface, force, name, part[2], part[3] or NORTH) then return true end
  local passable = {}
  for _, t in ipairs(PASSABLE) do passable[t] = true end
  local names, blockers = {}, {}
  for _, other in ipairs(surface.find_entities_filtered{area = footprint(name, part[2], part[3] or NORTH)}) do
    if not passable[other.type] then
      names[#names + 1] = other.name .. " at " .. serpent.line(util.pos(other.position))
      blockers[#blockers + 1] = other
    end
  end
  return false, (#names > 0 and table.concat(names, ", ") or "terrain") .. " in the way of a " .. name .. " at " .. serpent.line(util.pos(part[2])), blockers
end

-- A spot for a pole of ours that's in the way, within 2 tiles of it, outside `avoid` (areas as
-- {{x1, y1}, {x2, y2}}): it still powers everything the old one did (or another pole does) and reaches
-- every pole the old one is wired to... or nil.
local function pole_swap(e, old, avoid)
  local surface, force = e.surface, e.force
  local proto = prototypes.entity[POLE]
  local reach, wire = proto.get_supply_area_distance(), wire_reach()
  local o = old.position
  local powered = {}
  for _, x in ipairs(surface.find_entities_filtered{area = {{o.x - reach, o.y - reach}, {o.x + reach, o.y + reach}}, force = force}) do
    if x ~= old and x.prototype.electric_energy_source_prototype and x.type ~= "electric-pole" then powered[#powered + 1] = x end
  end
  local others = {}
  for _, p in ipairs(surface.find_entities_filtered{type = "electric-pole", force = force, position = o, radius = wire + reach * 2}) do
    if p ~= old then others[#others + 1] = p end
  end
  local function inside(box, b)
    return box.left_top.x < b[2][1] and b[1][1] < box.right_bottom.x and box.left_top.y < b[2][2] and b[1][2] < box.right_bottom.y
  end
  local best, best_d
  for dx = -2, 2 do
    for dy = -2, 2 do
      local p = {x = o.x + dx, y = o.y + dy}
      local d = math.abs(dx) + math.abs(dy)
      local pbox = box_at(p, 0.5)
      local ok = d > 0 and (not best_d or d < best_d) and can_place(surface, force, POLE, p, NORTH)
      for _, a in ipairs(ok and avoid or {}) do if inside(pbox, a) then ok = false end end
      for _, x in ipairs(ok and powered or {}) do
        local covered = overlaps(box_at(p, reach), x.bounding_box)
        for _, q in ipairs(others) do
          if not covered and overlaps(box_at(q.position, reach), x.bounding_box) then covered = true end
        end
        if not covered then ok = false end
      end
      for _, q in ipairs(ok and others or {}) do
        if util.distance(q.position, o) <= wire and util.distance(q.position, p) > wire then ok = false end
      end
      if ok then best, best_d = p, d end
    end
  end
  return best
end

-- Place steps with what of the engineer's is in each part's way moved first, right before that part (so
-- drills and furnaces it replaces keep working till then): picked up, and a pole only after a bypass pole
-- that keeps powering what it did (pole_swap) is up, so nothing loses power; with no spot for one it's
-- picked up anyway. What the base runs on stays (the power plant, belts, inserters, assemblers, labs, the
-- radar), as does everything the owner built: those steps fail as before.
function M.clear_way(rec, steps, places)
  local e = rec.entity
  local surface = e.surface
  -- (The plan's own parts, built already, stay.)
  local own = {}
  for _, pl in ipairs(places) do own[prototypes.item[pl[1]].place_result.name .. "@" .. key_of(pl[2].position)] = true end
  local KEEP = {boiler = true, generator = true, ["offshore-pump"] = true, pipe = true, ["pipe-to-ground"] = true, lab = true,
    ["assembling-machine"] = true, radar = true, ["transport-belt"] = true, ["underground-belt"] = true, splitter = true, inserter = true}
  local function box_of(step)
    local name = prototypes.item[step.item].place_result.name
    return footprint(name, {x = step.x, y = step.y}, step.direction or NORTH), name
  end
  local avoid = {}
  for _, step in ipairs(steps) do
    if step.action == "place" then avoid[#avoid + 1] = box_of(step) end
  end
  local out, seen = {}, {}
  for _, step in ipairs(steps) do
    if step.action == "place" then
      -- (Whole tiles: the game snaps a part to the tile grid, so a pole planned on a tile's edge takes the
      -- tiles beside it.)
      local area, name = box_of(step)
      area = {{math.floor(area[1][1] + 0.05) + 0.05, math.floor(area[1][2] + 0.05) + 0.05},
        {math.ceil(area[2][1] - 0.05) - 0.05, math.ceil(area[2][2] - 0.05) - 0.05}}
      -- (No force filter: `invert` would turn that round too. rec.built says what's ours.)
      for _, other in ipairs(surface.find_entities_filtered{area = area, type = PASSABLE, invert = true}) do
        local id = other.unit_number
        local ours = id and (rec.built or {})[id] and not other.last_user
        if ours and not seen[id] and not KEEP[other.type] and not own[other.name .. "@" .. key_of(other.position)]
          and not (other.name == name and util.distance(other.position, step) < 0.1) then
          seen[id] = true
          if other.type == "electric-pole" then
            local to = pole_swap(e, other, avoid)
            local item = other.prototype.items_to_place_this and other.prototype.items_to_place_this[1]
            if to and item then
              out[#out + 1] = {action = "place", item = item.name, x = to.x, y = to.y}
              avoid[#avoid + 1] = {{to.x - 0.5, to.y - 0.5}, {to.x + 0.5, to.y + 0.5}}
            end
          elseif other.type == "ammo-turret" then
            -- A turret goes up again nearby first (the nearest spot clear of the plan); its ammo comes back
            -- with the pickup, and defend loads the new one from what's on hand.
            local o = other.position
            for _, d in ipairs(offsets()) do
              local to = {x = o.x + d[1], y = o.y + d[2]}
              local box = footprint(other.name, to, NORTH)
              local ok = (d[1] ~= 0 or d[2] ~= 0) and math.abs(d[1]) <= 8 and math.abs(d[2]) <= 8 and can_place(surface, e.force, other.name, to, NORTH)
              for _, a in ipairs(ok and avoid or {}) do
                if box[1][1] < a[2][1] and a[1][1] < box[2][1] and box[1][2] < a[2][2] and a[1][2] < box[2][2] then ok = false; break end
              end
              if ok then
                out[#out + 1] = {action = "place", item = other.name, x = to.x, y = to.y}
                avoid[#avoid + 1] = box
                break
              end
            end
          end
          out[#out + 1] = {action = "pick_up", x = other.position.x, y = other.position.y}
        end
      end
    end
    out[#out + 1] = step
  end
  return out
end

-- Positions in the plant's frame: a tiles further back from the water than the first boiler, c to its
-- engines' side.
local function plant_frame(plant)
  local pd = plant.offshore_pump.direction
  local back, side = UNIT[(pd + 2) % 4], UNIT[(pd + 3) % 4]
  local b = plant.boiler.position
  return function(a, c) return {x = b.x + a * back[1] + c * side[1], y = b.y + a * back[2] + c * side[2]} end, plant.boiler.direction
end

-- A boiler row `a` tiles back (pipes from the row at `prev`, water flowing through the boilers), its two
-- engines, and poles past it that power its engines and the next row's.
local function row_parts(at, turned, prev, a)
  local parts = {}
  for k = prev + 2, a - 2 do parts[#parts + 1] = {"pipe", snap(at(k, -0.5))} end
  parts[#parts + 1] = {"boiler", at(a, 0), turned}
  parts[#parts + 1] = {"steam-engine", at(a, 3.5), turned}
  parts[#parts + 1] = {"steam-engine", at(a, 8.5), turned}
  parts[#parts + 1] = {POLE, snap(at(a + 2, 3.5))}
  parts[#parts + 1] = {POLE, snap(at(a + 2, 8.5))}
  return parts
end

local MAX_ROW = 12 -- rows fit in the plan's room, 12 tiles back

-- Every boiler burns coal from the one coal belt: a row's boiler gets an inserter off it where the belt runs
-- past (belt, inserter, boiler in a line, as coal_line_plan lays it), with a pole beside it unless one
-- already reaches it. One yellow belt carries 15 coal a second, enough for about 30 boilers, far more than
-- the plant's room holds, so the plant never needs a second belt here.
-- `built`: only for a row whose boiler is already there (else the inserter would drop coal on the ground).
local function boiler_feed(e, at, a, built)
  local surface = e.surface
  local ins, belt = snap(at(a, -1.5)), snap(at(a, -2.5))
  if a == 0 or not surface.find_entities_filtered{type = "transport-belt", position = belt, radius = 0.3}[1] then return {} end
  if built and not surface.find_entities_filtered{type = "boiler", position = at(a, 0), radius = 0.6}[1] then return {} end
  local origin, out = at(0, 0), at(0, 1)
  local parts = {{INSERTER, ins, inserter_toward({out.x - origin.x, out.y - origin.y})}}
  local r = prototypes.entity[POLE].get_supply_area_distance() + 0.4
  if not surface.find_entities_filtered{type = "electric-pole", force = e.force, area = {{ins.x - r, ins.y - r}, {ins.x + r, ins.y + r}}}[1] then
    parts[2] = {POLE, snap(at(a + 2, -1.5))}
  end
  return parts
end

-- The parts still to build for the next growth step, or nil and why there's none. First a second engine on
-- the first boiler, then rows, each a few tiles further back where it fits (a belt or pole of the coal
-- line may be in the first spot).
local function power_parts(rec, s)
  local e = rec.entity
  local surface, force = e.surface, e.force
  local at, turned = plant_frame(s.plant)
  local function fed(parts, a)
    for _, part in ipairs(boiler_feed(e, at, a)) do parts[#parts + 1] = part end
    return parts
  end
  local function missing(parts)
    local out = {}
    for _, part in ipairs(parts) do
      if not present(surface, prototypes.item[part[1]].place_result.name, part[2]) then out[#out + 1] = part end
    end
    return out
  end
  -- Whether all parts fit; poles of ours in the way are moved (s.pole_moves), which counts as fitting.
  local function check(parts)
    local avoid = {}
    for _, part in ipairs(parts) do
      avoid[#avoid + 1] = footprint(prototypes.item[part[1]].place_result.name, part[2], part[3] or NORTH)
    end
    local moves = {}
    for _, part in ipairs(parts) do
      local ok, why, blockers = part_fits(surface, force, part)
      if not ok then
        if not blockers or #blockers == 0 then return false, why end
        for _, b in ipairs(blockers) do
          -- Only our own poles (the owner's are left alone).
          local ours = b.type == "electric-pole" and b.name == POLE and b.unit_number and (rec.built or {})[b.unit_number]
          local to = ours and pole_swap(e, b, avoid)
          if not to then return false, why end
          moves[#moves + 1] = {from = b.position, to = to}
          avoid[#avoid + 1] = {{to.x - 0.5, to.y - 0.5}, {to.x + 0.5, to.y + 0.5}}
        end
      end
    end
    s.pole_moves = #moves > 0 and moves or nil
    return true
  end
  local first = missing({{"steam-engine", at(0, 8.5), turned}, {POLE, snap(at(2, 3.5))}, {POLE, snap(at(2, 8.5))}})
  if #first > 0 then
    local ok, why = check(first)
    if ok then return first end
    return nil, why
  end
  s.plant.rows = s.plant.rows or {}
  local prev = 0
  for _, a in ipairs(s.plant.rows) do
    local todo = missing(fed(row_parts(at, turned, prev, a), a))
    if #todo > 0 then
      local ok, why = check(todo)
      if ok then return todo end
      return nil, why
    end
    prev = a
  end
  local why = "its room is full"
  for a = prev + 4, math.min(prev + 7, MAX_ROW) do
    local todo = missing(fed(row_parts(at, turned, prev, a), a))
    local ok, blocked = check(todo)
    if ok then
      table.insert(s.plant.rows, a)
      return todo
    end
    why = blocked
  end
  return nil, why
end

-- `limited`: pollution is near a nest, so only steam engines are added (a boiler's second engine), no
-- boilers, which burn coal and pollute.
local function more_power(rec, w, load, limited)
  local s, e = state(rec), rec.entity
  if load < GROW_LOAD or game.tick < (s.power_retry or 0) or (s.fails.power or 0) >= MAX_FAILS or not (s.plant and s.plant.room) or not w.engine then
    return nil
  end
  s.pole_moves = nil
  local parts, why = power_parts(rec, s)
  for _, part in ipairs(limited and parts or {}) do
    if part[1] == "boiler" then
      s.pole_moves = nil
      return nil
    end
  end
  if not parts or #parts == 0 then
    -- Tried again later: a belt or pole may move.
    tell(rec, "The power plant can't grow yet: " .. tostring(why) .. ".")
    s.power_retry = game.tick + 5 * 3600
    return nil
  end
  -- Our poles in the way move first: the new one goes up before the old one comes down, so nothing loses power.
  if s.pole_moves then
    local places = {}
    for _, m in ipairs(s.pole_moves) do places[#places + 1] = {POLE, {position = m.to}} end
    local action, waiting, steps = place_all(rec, w, places, nil, "moving a pole for the power plant")
    if not steps then return action, waiting end
    for _, m in ipairs(s.pole_moves) do steps[#steps + 1] = {action = "pick_up", x = m.from.x, y = m.from.y} end
    return {kind = "steps", args = {steps = steps}, describe = "moving a pole out of the power plant's way", fix = "power"}
  end
  local places = {}
  -- The step's first pole joins the network (the plant's own poles, or the line to the lab).
  for _, part in ipairs(parts) do
    if part[1] == POLE then
      local network = cells.network_poles(e, part[2])
      local line = network[1] and cells.pole_line(e, network[1].position, part[2], cells.wire_reach() - 0.5, {})
      for _, p in ipairs(line or {}) do places[#places + 1] = {POLE, {position = p}} end
      break
    end
  end
  local boiler
  for _, part in ipairs(parts) do
    places[#places + 1] = {part[1], {position = part[2], direction = part[3]}}
    if part[1] == "boiler" then boiler = part[2] end
  end
  local action, waiting, steps = place_all(rec, w, places, boiler and {{"coal", 20}} or nil, "more steam power")
  if not steps then return action, waiting end
  if boiler then steps[#steps + 1] = {action = "insert", item = "coal", count = 20, x = boiler.x, y = boiler.y} end
  return {kind = "steps", args = {steps = steps}, describe = "adding to the power plant (engines at " .. math.floor(load * 100) .. "%)",
    fix = "power", grow_power = true}
end

local function upgrade(rec, w)
  local s, e = state(rec), rec.entity
  local recipe = e.force.recipes[EDRILL]
  if not (recipe and recipe.enabled) or s.skipped.upgrade or #w.burner_pairs == 0 then return nil end
  local load = power_load(e, s.home or e.position)
  if not load then return nil end
  if load > MAX_LOAD then return nil, "electric drills: waiting for spare power (engines at " .. math.floor(load * 100) .. "%)" end
  s.upgrades = s.upgrades or {}
  for _, pair in ipairs(w.burner_pairs) do
    local unit = pair.drill.unit_number
    local fix = "upgrade:" .. unit
    -- A drill paused for pollution stays as it is (its electric replacement would run). Iron and copper
    -- get ore lines instead, unless those couldn't be laid out.
    local metal = pair.ore == "iron-ore" or pair.ore == "copper-ore"
    if ((metal and s.skipped.ore_lines) or pair.kind == "chest") and (s.fails[fix] or 0) < 2 and not pair.drill.disabled_by_script then
      -- Planned once per pair (kept while half built, so a build cut short carries on).
      local plan = s.upgrades[unit]
      if not (plan and (present(e.surface, EDRILL, plan.drill) or can_place(e.surface, e.force, EDRILL, plan.drill, SOUTH))) then
        plan = epair_spot(rec, w, pair)
        s.upgrades[unit] = plan
      end
      if plan then
        local places = {}
        for _, p in ipairs(plan.line) do places[#places + 1] = {POLE, {position = p}} end
        places[#places + 1] = {POLE, {position = plan.pole}}
        places[#places + 1] = {EDRILL, {position = plan.drill, direction = SOUTH}}
        if plan.chest then places[#places + 1] = {CHEST, {position = plan.chest}}
        else places[#places + 1] = {FURNACE, {position = plan.furnace}} end
        local action, waiting, steps = place_all(rec, w, places, plan.furnace and {{"coal", 5}} or nil, "electric drill on " .. pair.ore)
        if not steps then return action, waiting end
        if plan.furnace then steps[#steps + 1] = {action = "insert", item = "coal", count = 5, x = plan.furnace.x, y = plan.furnace.y} end
        local dx, dy = xy(pair.drill)
        steps[#steps + 1] = {action = "pick_up", x = dx, y = dy}
        local out = pair.furnace or pair.chest
        if out and out.valid then
          local fx, fy = xy(out)
          steps[#steps + 1] = {action = "pick_up", x = fx, y = fy}
        end
        return {kind = "steps", args = {steps = steps}, describe = "replacing a burner drill on " .. pair.ore .. " with an electric drill",
          fix = fix, upgrade = pair.ore}
      end
      s.fails[fix] = 2 -- no room for one near it: leave this pair
    end
  end
end

---------------------------------------------------------------------------
-- Every boiler on the coal belt: rows built before the belt get their inserter (boiler_feed), and the belt
-- gets an electric drill per boiler it feeds (a boiler burns about 0.45 coal a second at full load, an
-- electric drill mines 0.5), each beside the belt where it runs over coal, facing it, with a pole.

local BELT_DRILLS_PER_BOILER = 1

-- A spot for one more drill on `ore` onto a belt (`belts`: {position, direction 0-3}, in the order they flow),
-- nearest its start: beside a belt tile over the ore, else (with `extend`) beside the belt made up to that
-- many tiles longer, straight back from its start (it often starts at the ore's edge, with the field behind
-- it). {drill, dir, pole, line, belts (the new ones, furthest first)}, or nil. `removable`: the engineer's
-- things that count as clear (clear_way moves them first). (On M: this file is at Lua's limit of local names.)
function M.belt_drill_spot(e, belts, ore, room, extend, removable)
  local surface, force = e.surface, e.force
  local proto = prototypes.entity[EDRILL]
  local v = proto.vector_to_place_result or {0, -2.3}
  local reach, wire = prototypes.entity[POLE].get_supply_area_distance(), cells.wire_reach() - 0.5
  if not belts[1] then return nil end
  local on_belt = {}
  for _, b in ipairs(belts) do on_belt[math.floor(b.position.x) .. "," .. math.floor(b.position.y)] = true end
  local tiles = {}
  for _, b in ipairs(belts) do tiles[#tiles + 1] = {position = b.position, direction = b.direction, new = 0} end
  local first = belts[1]
  local back = SIDES[(first.direction + 2) % 4]
  local added = {}
  for j = 1, extend or 0 do
    local p = {x = first.position.x + j * back[1], y = first.position.y + j * back[2]}
    if (room and overlaps(box_at(p, 0.5), room)) or not can_place(surface, force, BELT, p, first.direction, removable) then break end
    added[j] = {position = p, direction = first.direction}
    on_belt[math.floor(p.x) .. "," .. math.floor(p.y)] = true
    tiles[#tiles + 1] = {position = p, direction = first.direction, new = j}
  end
  local function new_belts(n)
    local out = {}
    for j = n, 1, -1 do out[#out + 1] = added[j] end
    return out
  end
  local network = cells.network_poles(e, first.position)
  for _, b in ipairs(tiles) do
    local t = b.position
    for _, turn in ipairs({1, 3}) do
      local side = SIDES[(b.direction + turn) % 4]
      local dir = (b.direction + turn + 2) % 4
      local c = {x = t.x + 2 * side[1], y = t.y + 2 * side[2]}
      local vx, vy = rotate(v, dir)
      local counts = jobs.drill_resources(surface, proto, c)
      local drill_box = box_at(c, 1.5)
      if math.floor(c.x + vx) == math.floor(t.x) and math.floor(c.y + vy) == math.floor(t.y)
        and (counts[ore] or 0) >= MIN_COAL and table_size(counts) == 1 and not (room and overlaps(drill_box, room))
        -- (can_place allows a drill where one stands: it would only be turned.)
        and not present(surface, EDRILL, c) and can_place(surface, force, EDRILL, c, dir, removable) and owner_clear(surface, force, c) then
        local r = reach + 1.5
        for _, pole in ipairs(surface.find_entities_filtered{type = "electric-pole", force = force, area = {{c.x - r, c.y - r}, {c.x + r, c.y + r}}}) do
          -- (Not one that's moved out of the way.)
          if not (removable and removable[pole.unit_number]) then return {drill = c, dir = dir, line = {}, belts = new_belts(b.new)} end
        end
        for _, o in ipairs(offsets()) do
          if math.abs(o[1]) <= 3 and math.abs(o[2]) <= 3 then
            local p = {x = math.floor(c.x) + o[1] + 0.5, y = math.floor(c.y) + o[2] + 0.5}
            local pbox = box_at(p, 0.5)
            if not overlaps(pbox, drill_box) and overlaps(box_at(p, reach), drill_box) and not on_belt[math.floor(p.x) .. "," .. math.floor(p.y)]
              and not (room and overlaps(pbox, room)) and can_place(surface, force, POLE, p, NORTH) then
              local nearest = network[1]
              for _, pole in ipairs(network) do
                if util.distance(pole.position, p) < util.distance(nearest.position, p) then nearest = pole end
              end
              local line = nearest and cells.pole_line(e, nearest.position, p, wire, {room})
              if line then return {drill = c, dir = dir, pole = p, line = line, belts = new_belts(b.new)} end
            end
          end
        end
      end
    end
  end
end

-- `limited`: pollution is near a nest, so no more drills (inserters still go in).
local function feed_boilers(rec, w, limited)
  local s, e = state(rec), rec.entity
  if not (w.count.coal_belt and s.plant and s.plant.room and s.coal_line) or (s.fails.feed_boilers or 0) >= MAX_FAILS then return nil end
  local places = {}
  -- Boiler rows the belt runs past without an inserter off it.
  local at = plant_frame(s.plant)
  for _, a in ipairs(s.plant.rows or {}) do
    for _, part in ipairs(boiler_feed(e, at, a, true)) do
      if not present(e.surface, part[1], part[2]) then places[#places + 1] = {part[1], {position = part[2], direction = part[3]}} end
    end
  end
  local describe = "putting the boilers on the coal belt"
  -- Then a drill onto the belt per boiler it feeds.
  local wanted = math.max(2, math.ceil((w.belt_boilers or 0) * BELT_DRILLS_PER_BOILER))
  -- (The coal mine's drills, chests and poles count as clear: a longer belt over the coal replaces them.
  -- Tried again every 5 minutes: what's in the way may go.)
  local removable = {}
  for _, pole in ipairs(w.poles) do removable[pole.unit_number] = true end
  for _, part in ipairs(w.mine_parts or {}) do if part.unit_number then removable[part.unit_number] = true end end
  -- A drill planned before and now built: its belts are the coal belt's start now.
  local plan = s.belt_drill
  if plan and plan.belts and present(e.surface, EDRILL, plan.drill) then
    for i = #plan.belts, 1, -1 do table.insert(s.coal_line.belts, 1, plan.belts[i]) end
    plan.belts = nil
  end
  if #places == 0 and not limited and (w.belt_drills or 0) < wanted and game.tick >= (s.belt_drills_retry_at or 0) then
    if not (plan and (present(e.surface, EDRILL, plan.drill) or can_place(e.surface, e.force, EDRILL, plan.drill, plan.dir, removable))) then
      plan = M.belt_drill_spot(e, s.coal_line.belts, "coal", s.plant.room, 12, removable)
      if not plan then
        s.belt_drills_retry_at = game.tick + 5 * 60 * 60
        if not s.belt_drills_told then
          s.belt_drills_told = true
          tell(rec, "There's no room for more electric drills on the coal belt to the boilers: the coal mine fills chests for the boilers it can't keep up with.")
        end
        return nil
      end
      s.belt_drill = plan
    end
    for _, b in ipairs(plan.belts or {}) do places[#places + 1] = {BELT, b} end
    for _, p in ipairs(plan.line) do places[#places + 1] = {POLE, {position = p}} end
    if plan.pole then places[#places + 1] = {POLE, {position = plan.pole}} end
    places[#places + 1] = {EDRILL, {position = plan.drill, direction = plan.dir}}
    describe = (plan.belts and #plan.belts > 0 and "making the coal belt to the boilers longer over the coal, for another drill"
      or "adding an electric drill to the coal belt") .. " (" .. (w.belt_boilers or 0) .. " boilers on it)"
  end
  if #places == 0 then return nil end
  local action, waiting, steps = place_all(rec, w, places, nil, describe)
  if not steps then return action, waiting end
  if #steps == 0 then
    s.belt_drill = nil
    return nil
  end
  steps = M.clear_way(rec, steps, places)
  -- (Bypass poles are gathered too, as for the ore lines.)
  local counts, list = {}, {}
  for _, step in ipairs(steps) do
    if step.action == "place" then counts[step.item] = (counts[step.item] or 0) + 1 end
  end
  for item, n in pairs(counts) do list[#list + 1] = {item, n} end
  local got, got_why, busy = get_items(rec, w, list, describe)
  if busy then return got, got_why end
  while #steps > 20 do table.remove(steps) end
  return {kind = "steps", args = {steps = steps}, describe = describe, fix = "feed_boilers"}
end

---------------------------------------------------------------------------
-- The coal mine: electric drills on the coal, each filling a chest, on a pole line from the network. The
-- engineer carries coal from the chests to the boilers (get_coal takes from them first). Built when the
-- coal belt can't reach the boiler, and for the boilers the belt doesn't feed: two drills per boiler.

local MINE_DRILLS_PER_BOILER, MAX_MINE_DRILLS = 2, 8

-- A mine drill at p (its center) facing south into a chest, with a pole beside it.
local function mine_parts(p)
  local v = prototypes.entity[EDRILL].vector_to_place_result or {0, -2.3}
  local vx, vy = rotate(v, SOUTH)
  return {drill = p, chest = {x = math.floor(p.x + vx) + 0.5, y = math.floor(p.y + vy) + 0.5}, pole = {x = p.x + 2, y = p.y}}
end

local function mine_fits(surface, force, p)
  local parts = mine_parts(p)
  local counts = jobs.drill_resources(surface, prototypes.entity[EDRILL], p)
  local name, n = next(counts)
  return name == "coal" and next(counts, name) == nil and n >= 12 and can_place(surface, force, EDRILL, p, SOUTH)
    and can_place(surface, force, CHEST, parts.chest, NORTH) and can_place(surface, force, POLE, parts.pole, NORTH)
end

local function coal_mine(rec, w)
  local s, e = state(rec), rec.entity
  local recipe = e.force.recipes[EDRILL]
  if not (recipe and recipe.enabled) or s.skipped.coal_mine or (s.fails.coal_mine or 0) >= MAX_FAILS or not w.engine then return nil end
  local boilers = e.surface.count_entities_filtered{type = "boiler", force = e.force, position = s.home or e.position, radius = 256}
  -- Boilers the belt feeds and has drills enough for.
  local fed = math.min(w.belt_boilers or 0, math.floor((w.belt_drills or 0) / BELT_DRILLS_PER_BOILER))
  local wanted = math.min(MINE_DRILLS_PER_BOILER * math.max(boilers - fed, 0), MAX_MINE_DRILLS)
  if (w.mine_drills or 0) >= wanted then return nil end
  -- Next to the mine's last drill, else on the coal nearest home.
  local plan = s.mine_plan
  if not (plan and (present(e.surface, EDRILL, plan.drill) or mine_fits(e.surface, e.force, plan.drill))) or present(e.surface, EDRILL, plan.drill) then
    plan = nil
    local anchor = s.mine_anchor
    if not anchor then
      local bases = util.enemy_bases(e.surface, s.home or e.position, 256 + util.NEST_CLEARANCE)
      local coal = jobs.nearest(e.surface, {"coal"}, s.home or e.position, nil, 256, bases)
      if not coal then
        s.skipped.coal_mine = true
        tell(rec, "No coal within 256 tiles that's safe from nests: the boilers get coal from the loops only.")
        return nil
      end
      anchor = coal.position
    end
    local network = cells.network_poles(e, anchor)
    local wire = cells.wire_reach() - 0.5
    local ax, ay = math.floor(anchor.x), math.floor(anchor.y)
    for _, o in ipairs(offsets()) do
      local p = {x = ax + o[1] + 0.5, y = ay + o[2] + 0.5}
      if not s.skip[p.x .. "," .. p.y] and mine_fits(e.surface, e.force, p) and owner_clear(e.surface, e.force, p) then
        local parts = mine_parts(p)
        local nearest = network[1]
        for _, pole in ipairs(network) do
          if util.distance(pole.position, parts.pole) < util.distance(nearest.position, parts.pole) then nearest = pole end
        end
        parts.line = nearest and cells.pole_line(e, nearest.position, parts.pole, wire, {s.plant and s.plant.room})
        if parts.line then
          plan = parts
          break
        end
      end
    end
    if not plan then
      s.skipped.coal_mine = true
      tell(rec, "There's no room for electric drills on the coal near " .. serpent.line(util.pos(anchor)) .. " with power to them.")
      return nil
    end
    s.mine_plan, s.mine_anchor = plan, plan.drill
  end
  local places = {}
  for _, p in ipairs(plan.line) do places[#places + 1] = {POLE, {position = p}} end
  places[#places + 1] = {POLE, {position = plan.pole}}
  places[#places + 1] = {EDRILL, {position = plan.drill, direction = SOUTH}}
  places[#places + 1] = {CHEST, {position = plan.chest}}
  local action, waiting, steps = place_all(rec, w, places, nil, "coal mine")
  if not steps then return action, waiting end
  if #steps == 0 then
    s.mine_plan = nil
    return nil
  end
  local partial = #steps > 20
  while #steps > 20 do table.remove(steps) end
  return {kind = "steps", args = {steps = steps}, describe = "building an electric coal drill into a chest for the boilers",
    fix = "coal_mine", partial = partial, mine = true}
end

---------------------------------------------------------------------------
-- Defense: where biters destroy something of ours near the base (or kill the engineer), two gun turrets
-- go up, and every turret of ours is kept loaded. Before that, while pollution spreads toward a nest
-- (pollution.lua), turrets go up on that side and ammo is kept on hand.

local TURRET, AMMO = "gun-turret", "firearm-magazine"
local AMMO_LOW, AMMO_FILL, TURRET_COVER, ATTACK_MEMORY = 10, 25, 15, 60 * 60 * 60
-- New turrets go up as soon as they can, with this many magazines each; they're filled up afterwards, a
-- batch of magazines at a time, so making ammo never holds the turrets (or anything else) up for long.
local AMMO_START, AMMO_BATCH = 2, 10
-- Magazines carried while pollution nears a nest, for the turrets and the engineer's pistol.
local AMMO_RESERVE = 30
-- Turret spots for pollution that failed: left alone this long.
local GUARD_RETRY = 10 * 3600

-- control.lua calls this when biters destroy something of the player force.
function M.attacked(entity)
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local s = rec.auto
    if s and rec.entity and rec.entity.valid and entity.force == rec.entity.force and entity.surface == rec.entity.surface
      and util.distance(entity.position, s.home or rec.entity.position) < 200 then
      s.attacks = s.attacks or {}
      -- (Each engineer's own record: an attack already noted for one never skips the others.)
      local known
      for _, a in ipairs(s.attacks) do
        if util.distance(a.position, entity.position) < TURRET_COVER then a.tick = game.tick; known = true; break end
      end
      if not known then
        s.attacks[#s.attacks + 1] = {position = {x = entity.position.x, y = entity.position.y}, tick = game.tick}
        while #s.attacks > 10 do table.remove(s.attacks, 1) end
      end
    end
  end
end

-- Two turret spots near `near`, off the tiles in `planned` ("x,y": the ore lines' parts not built yet).
local function turret_spot(e, near, planned)
  local cx, cy = math.floor(near.x), math.floor(near.y)
  local function free(p)
    for x = p.x - 1, p.x do
      for y = p.y - 1, p.y do if planned[x .. "," .. y] then return false end end
    end
    return can_place(e.surface, e.force, TURRET, p, NORTH)
  end
  for _, o in ipairs(offsets()) do
    if math.abs(o[1]) <= 8 and math.abs(o[2]) <= 8 then
      local a, b = {x = cx + o[1], y = cy + o[2]}, {x = cx + o[1] + 3, y = cy + o[2]}
      if free(a) and free(b) then return a, b end
    end
  end
end

-- The tiles of the ore lines' parts while they're still to be built ("x,y"). (On M: this file is at Lua's
-- limit of local names.)
function M.planned_tiles(s)
  local out = {}
  local plan = s.ore_plan
  for _, pl in ipairs(plan and not plan.done and plan.places or {}) do
    local box = footprint(prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction or NORTH)
    for x = math.floor(box[1][1] + 0.05), math.ceil(box[2][1] - 0.05) - 1 do
      for y = math.floor(box[1][2] + 0.05), math.ceil(box[2][2] - 0.05) - 1 do out[x .. "," .. y] = true end
    end
  end
  return out
end

-- Under attack, or pollution nearing a nest, without turrets: research them first (in labs; the build
-- order's lab may not be up yet). A switch, not a job, so it's done while the engineer is busy too. 2.0
-- keeps the progress of what was being researched.
local function turrets_first(rec)
  local s, e = state(rec), rec.entity
  local force = e.force
  local tech = force.technologies[TURRET]
  if not tech or tech.researched or (force.current_research and force.current_research.name == TURRET) then return end
  local threatened = pollution.threatened(rec, s.home or e.position)
  if not (threatened or (s.attacks and #s.attacks > 0)) then return end
  for _, pre in pairs(tech.prerequisites) do
    if not pre.researched then return end
  end
  local queue = {TURRET}
  for _, t in ipairs(force.research_queue or {}) do
    if t.name ~= TURRET then queue[#queue + 1] = t.name end
  end
  force.research_queue = queue
  -- (The queue drops what can't be researched, so this is said once.)
  if force.current_research and force.current_research.name == TURRET then
    tell(rec, "Researching gun turrets first: " .. (threatened and "pollution is nearing an enemy nest." or "biters attacked."))
  end
end

local function defend(rec, w)
  local s, e = state(rec), rec.entity
  local force = e.force
  local threatened, p = pollution.threatened(rec, s.home or e.position)
  -- Turrets that keep failing to go up (biters still there, no room): give up on those spots for now.
  if (s.fails.turrets or 0) >= MAX_FAILS then
    s.attacks, s.fails.turrets = nil, nil
    if threatened then s.guard_retry = game.tick + GUARD_RETRY end
  end
  local recipe = force.recipes[TURRET]
  if not (recipe and recipe.enabled) then
    -- Meanwhile ammo for the pistol.
    if threatened and e.get_item_count(AMMO) < AMMO_RESERVE then
      local action, waiting, busy = get_items(rec, w, {{AMMO, AMMO_RESERVE}}, "ammo")
      if busy then return action, waiting end
    end
    return nil
  end
  -- Two turrets with a few magazines each.
  local function turrets_at(a, b, describe, flag)
    local action, waiting, steps = place_all(rec, w, {{TURRET, {position = a}}, {TURRET, {position = b}}}, {{AMMO, 2 * AMMO_START}}, "turrets")
    if not steps then return action, waiting end
    steps[#steps + 1] = {action = "insert", item = AMMO, count = AMMO_START, x = a.x, y = a.y}
    steps[#steps + 1] = {action = "insert", item = AMMO, count = AMMO_START, x = b.x, y = b.y}
    local out = {kind = "steps", args = {steps = steps}, describe = describe, fix = "turrets"}
    out[flag] = true
    return out
  end
  -- Turrets where we were attacked.
  for i = #(s.attacks or {}), 1, -1 do
    local a = s.attacks[i]
    local covered = e.surface.count_entities_filtered{type = "ammo-turret", force = force, position = a.position, radius = TURRET_COVER} > 0
    if covered or game.tick - a.tick > ATTACK_MEMORY then
      table.remove(s.attacks, i)
    else
      local p, q = turret_spot(e, a.position, M.planned_tiles(s))
      if not p then
        table.remove(s.attacks, i)
      else
        return turrets_at(p, q, "putting up gun turrets where biters attacked", "turrets")
      end
    end
  end
  -- Pollution nearing a nest: turrets by our buildings on that side, before any attack.
  for _, guard in ipairs(threatened and game.tick >= (s.guard_retry or 0) and p.guards or {}) do
    local a, b
    if e.surface.count_entities_filtered{type = "ammo-turret", force = force, position = guard, radius = TURRET_COVER} == 0 then
      a, b = turret_spot(e, guard, M.planned_tiles(s))
    end
    if a then return turrets_at(a, b, "putting up gun turrets toward the nest pollution is spreading to", "guard_turrets") end
  end
  -- Then keep every turret loaded: what's on hand goes in first, and more is made a batch at a time.
  local todo, short, have = {}, 0, e.get_item_count(AMMO)
  for _, t in ipairs(w.turrets) do
    local n = t.get_item_count(AMMO)
    if n < AMMO_LOW then
      local want = AMMO_FILL - n
      local give = math.min(want, have)
      if give > 0 then
        todo[#todo + 1] = insert(t, AMMO, give)
        have = have - give
      end
      short = short + want - give
    end
  end
  if #todo > 0 then return route(rec, todo, "loading the gun turrets") end
  if short > 0 then
    local action, waiting, busy = get_items(rec, w, {{AMMO, math.min(short, AMMO_BATCH)}}, "turret ammo")
    if busy then return action, waiting end
  end
  if not threatened then return nil end
  -- And spare ammo on hand.
  if e.get_item_count(AMMO) < AMMO_RESERVE then
    local action, waiting, busy = get_items(rec, w, {{AMMO, AMMO_RESERVE}}, "spare ammo")
    if busy then return action, waiting end
  end
end

---------------------------------------------------------------------------
-- A radar once one can be made: in the middle of the base, by the power pole nearest the middle (outside
-- the power plant's growth and the goals' columns), so the map around the base keeps being revealed.

local RADAR = "radar"
local function radar(rec, w)
  local s, e = state(rec), rec.entity
  local recipe = e.force.recipes[RADAR]
  if not (recipe and recipe.enabled) or s.skipped.radar or (s.fails.radar or 0) >= MAX_FAILS then return nil end
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and entity.type == "radar" then return nil end
  end
  local spot = s.radar_spot
  if not (spot and (present(e.surface, RADAR, spot) or can_place(e.surface, e.force, RADAR, spot, NORTH))) then
    spot = nil
    local sx, sy, n = 0, 0, 0
    for _, entity in pairs(rec.built or {}) do
      if entity.valid then sx, sy, n = sx + entity.position.x, sy + entity.position.y, n + 1 end
    end
    if n == 0 then return nil end
    local middle = {x = sx / n, y = sy / n}
    local keep = M.planned_all(rec, false)
    if s.plant and s.plant.room then keep[#keep + 1] = power.growth_area(s.plant) end
    for _, box in ipairs(goals.areas_on(rec.entity.surface.name)) do keep[#keep + 1] = box end
    local reach = prototypes.entity[POLE].get_supply_area_distance()
    for _, pole in ipairs(cells.network_poles(e, middle)) do
      local c = pole.position
      for _, o in ipairs(offsets()) do
        if math.abs(o[1]) <= 4 and math.abs(o[2]) <= 4 then
          local p = {x = math.floor(c.x) + o[1] + 0.5, y = math.floor(c.y) + o[2] + 0.5}
          local box = box_at(p, 1.5)
          local ok = overlaps(box, box_at(c, reach)) and can_place(e.surface, e.force, RADAR, p, NORTH)
          for _, k in ipairs(ok and keep or {}) do
            if overlaps(box, k) then ok = false end
          end
          if ok then spot = p; break end
        end
      end
      if spot then break end
    end
    if not spot then
      s.skipped.radar = true
      tell(rec, "There's no room for a radar by a power pole in the middle of the base.")
      return nil
    end
    s.radar_spot = spot
  end
  local action, waiting, steps = place_all(rec, w, {{RADAR, {position = spot}}}, nil, "radar")
  if not steps then return action, waiting end
  if #steps == 0 then
    s.radar_spot = nil
    return nil
  end
  return {kind = "steps", args = {steps = steps}, describe = "putting up a radar in the middle of the base", fix = "radar"}
end

---------------------------------------------------------------------------
-- Scouting: with no nest known and the pollution cloud nearing the edge of the revealed map, walk to that
-- edge (the engineer reveals the map around it as it goes, `run`), so the cloud can grow once there's
-- nothing there, or the nest that is gets watched.

local SIGHT = 64
local function scout(rec)
  -- A chunk is scouted at most SCOUT_TRIES times; trips go at most every SCOUT_EVERY ticks (unless the
  -- cloud is already held back at the edge), and are announced at most every SCOUT_TELL_EVERY. (Not at the
  -- top: this file is at Lua's limit of local names.)
  local SCOUT_TRIES, SCOUT_EVERY, SCOUT_TELL_EVERY = 2, 2 * 3600, 10 * 3600
  local s, e = state(rec), rec.entity
  local target = pollution.scout(rec, s.home or e.position)
  if not target then return nil end
  local urgent = rec.pollution and rec.pollution.edge_level == "reduce"
  if not urgent and s.scouted_at and game.tick < s.scouted_at + SCOUT_EVERY then return nil end
  s.scouted = s.scouted or {}
  local k = math.floor(target.x / 32) .. "," .. math.floor(target.y / 32)
  if (s.scouted[k] or 0) >= SCOUT_TRIES then return nil end
  s.scouted[k] = (s.scouted[k] or 0) + 1
  s.scouted_at = game.tick
  -- Stopping a chunk short of it reveals it.
  local d = util.distance(e.position, target)
  local stop = math.max(0, d - 32) / math.max(d, 1)
  local to = {x = e.position.x + (target.x - e.position.x) * stop, y = e.position.y + (target.y - e.position.y) * stop}
  if game.tick >= (s.scout_told_at or -SCOUT_TELL_EVERY) + SCOUT_TELL_EVERY then
    s.scout_told_at = game.tick
    tell(rec, "No enemy nest is known and the pollution is nearing the edge of the revealed map: scouting it.")
  end
  return {kind = "walk", args = {x = to.x, y = to.y}, describe = "scouting the edge of the map the pollution is spreading toward"}
end

-- What cells.lua uses to work on goals.
local H = {hand_made_static = function(item) return M.hand_made_static(item) end, state = state, tell = tell, offsets = offsets, get_items = get_items, route = route, insert = insert, take = take,
  place_all = place_all, craft = craft, steam = steam, powered_lab = powered_lab, feed_science = feed_science,
  planned_areas = planned_areas}
M.H = H -- (tests)

---------------------------------------------------------------------------
-- Getting anything else (acquire's last resort), from the game's prototypes rather than names: mined by
-- hand from what drops it nearby (rocks, trees, fish, plants, ore patches the character can mine),
-- smelted in a furnace fed by hand from such things, or spoiled from them. On Lignumis: gold ore from
-- stromatolites, smelted into the gold plates its burner drill needs. (On M: this file is at Lua's limit
-- of 200 locals.)

-- Where sources are looked for: home, which the mine jobs started here search around too (M.mine_near).
function M.search_center(rec)
  return state(rec).home or rec.entity.position
end

-- Whether something the engineer can mine by hand for `item` is within sources.REACH of home (the answer
-- is kept a while in storage: sources.present).
function M.minable_near(rec, item)
  return M.sources.hand_near(rec.entity.surface, item, M.search_center(rec))
end

-- Whether a resource patch giving `ore` is within sources.REACH of home: iron and copper plates come from
-- drill and furnace pairs on it (bootstrap); without one (Gleba: ore off stromatolites) they're smelted
-- by hand from what's mined (M.hand_smelt), like any other plate.
function M.ore_patch_near(rec, ore)
  local names = {}
  for _, src in ipairs(M.sources.of(ore)) do
    if src.resource then names[#names + 1] = src.name end
  end
  return M.sources.present(rec.entity.surface, "patch:" .. ore, names, M.search_center(rec))
end

-- Whether the build order's standard start fits here (world.lua's vanilla_build_order: iron, copper, coal
-- and stone patches near home): observe's base_progress previews its steps only then.
function M.vanilla_here(rec)
  for _, ore in ipairs({"iron-ore", "copper-ore", "coal", "stone"}) do
    if not M.ore_patch_near(rec, ore) then return false end
  end
  return true
end

-- What the engineer's drills have dropped of `item` into their chests (a peat drill's by-product wood), taken
-- before mining it by hand: a trip for whatever they hold (up to `count`; the rest is mined on the next
-- decision). Only chests the engineer built. Nil when they hold none.
function M.from_drills(rec, w, item, count)
  local todo, got = {}, 0
  local chests, built = {}, rec.built or {}
  for _, pair in ipairs(w.burner_pairs or {}) do
    if pair.chest then chests[#chests + 1] = pair.chest end
  end
  for _, chest in ipairs(w.mine_chests or {}) do chests[#chests + 1] = chest end
  -- (And every owned outlet of the item, burner or electric: the same records the wait reads.)
  for _, o in ipairs(M.outlets(rec, item)) do chests[#chests + 1] = o.chest end
  local counted = {}
  for _, chest in ipairs(chests) do
    local own = chest.valid and chest.unit_number and built[chest.unit_number] == chest and not counted[chest.unit_number]
    if own then counted[chest.unit_number] = true end
    local n = own and chest.get_item_count(item) or 0
    if n > 0 and got < count then
      n = math.min(n, count - got)
      todo[#todo + 1] = take(chest, item, n)
      got = got + n
    end
  end
  -- (And what their furnaces finished: bricks from a stone drill into a furnace, plates of a pair.)
  for _, pair in ipairs(w.burner_pairs or {}) do
    local f = pair.furnace
    local own = f and f.valid and f.unit_number and built[f.unit_number] == f
    local n = own and f.get_output_inventory().get_item_count(item) or 0
    if n > 0 and got < count then
      todo[#todo + 1] = take(f)
      got = got + n
    end
  end
  if got > 0 then return route(rec, todo, "collecting " .. item .. " from the drills' chests and furnaces") end
end

-- A drill of its own on the world's fuel patch (Lignumis's peat), into a chest, once the engineer runs a few burner machines on it: built primed
-- with fuel (10 of it, enough for its first run), kept running by the ordinary refueling (it is one of the burners, refueled before
-- anything is mined), and emptied by maintenance's fuel step (from_chests) before it mines fuel by hand. Only on the general route, where
-- there is no coal loop; one drill; retried at most every 30 s. Nil when it isn't due or can't be built.
-- `wanted`: asked for by what burns it (a farm's seed loop, farm.lua), whatever the route and the burner count.
M.FUEL_DRILL_BURNERS = 3
M.FUEL_DRILL_TRIES = 3
function M.fuel_drill(rec, w, wanted)
  local s, e = state(rec), rec.entity
  if not wanted and (M.route(rec) ~= "general" or #w.burners < M.FUEL_DRILL_BURNERS) then return nil end
  if game.tick < (s.fuel_drill_at or 0) then return nil end
  -- (`fuel_drill_note`: the last time it was really asked, what came of it; not overwritten while the cooldown runs.)
  s.fuel_drill_note = "asked at " .. game.tick .. " with " .. #w.burners .. " burners"
  local fuel_item = goals.fuel_item(e.surface, e.force)
  s.fuel_drill_note = "fuel " .. tostring(fuel_item)
  if not fuel_item or fuel_item == "coal" then return nil end
  if not jobs.from_patch(fuel_item, rec) then s.fuel_drill_note = "fuel " .. fuel_item .. " is not from_patch"; return nil end
  local res = M.fuel_resource(fuel_item)
  s.fuel_drill_note = "resource " .. tostring(res)
  if not res then return nil end
  -- (Done only when an outlet of its own stands: a drill feeding someone else's chest isn't one.)
  if #M.outlets(rec, res) > 0 then s.fuel_drill_tries, s.fuel_drill_repairs = nil, nil; return nil end
  if type(s.fuel_drill_repairs) ~= "table" then s.fuel_drill_repairs = {} end
  -- (Retried at most every 30 s whatever came of it; a new drill is placed at most FUEL_DRILL_TRIES times, a missing chest tried as often.)
  s.fuel_drill_at = game.tick + 1800
  -- A drill of its own already stands there without its chest (placement was cut short): the chest first, even at the cap of new drills.
  for _, u in ipairs(w.unfed) do
    if u.ore == res and u.drill.valid and (s.fuel_drill_repairs[u.drill.unit_number] or 0) < M.FUEL_DRILL_TRIES then
      local p = u.drill.drop_position
      if e.get_item_count(CHEST) == 0 then
        if e.get_craftable_count(CHEST) == 0 then return nil end
        craft(rec, CHEST, 1)
      end
      -- (A budget per drill: one that can't be finished doesn't use up the next one's.)
      s.fuel_drill_repairs[u.drill.unit_number] = (s.fuel_drill_repairs[u.drill.unit_number] or 0) + 1
      return {kind = "steps", describe = "finishing the " .. fuel_item .. " drill: its chest", args = {steps = {
        {action = "place", item = CHEST, x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5, exact = true}}}}
    end
  end
  if (s.fuel_drill_tries or 0) >= M.FUEL_DRILL_TRIES or s.skipped["chest:" .. res] then return nil end
  local action, why = build(rec, w, {kind = "chest", ore = res, target = 1, label = fuel_item .. " drill and chest", fuel = {drill = 10, furnace = 0}})
  if not action then s.fuel_drill_note = "build gave nothing: " .. tostring(why) end
  if action then
    action.describe = "burner demand has started: " .. action.describe .. " (its own " .. fuel_item .. ")"
    s.fuel_drill_note = "built an action for " .. res
    if action.goal then s.fuel_drill_tries = (s.fuel_drill_tries or 0) + 1 end
    return action
  end
end

-- The resource that gives `fuel`: the entity a fuel drill is placed on.
function M.fuel_resource(fuel)
  local names = {}
  for _, src in ipairs(M.sources.of(fuel)) do
    if src.resource then names[#names + 1] = src.name end
  end
  return (M.sources.by_yield(fuel, names) or names)[1]
end

-- The engineer's own drill and chest giving `fuel`: the best stocked (then the oldest), or nil. Not for coal, which
-- get_coal already collects.
function M.fuel_source(rec, fuel)
  local res = fuel ~= "coal" and M.fuel_resource(fuel)
  local best, most
  for _, o in ipairs(res and M.outlets(rec, res) or {}) do
    local n = o.chest.get_item_count(fuel)
    if not best or n > most or (n == most and o.drill.unit_number < best.drill.unit_number) then best, most = o, n end
  end
  return best
end
H.fuel_drill, H.fuel_source = M.fuel_drill, M.fuel_source

-- Raw item `item` hand-mined again and again (three finished hand-mine jobs, counted by jobs.lua from each job's result): one drill into a chest
-- of its own on its patch, built once, so the next asks are collected from the chest or waited for. Not planned while its own materials are being
-- acquired (building it asks for stone, which must not plan it again): `s.outlet_planning`. Nil when it isn't recurring yet, an outlet is up, or none
-- can be built (then it is not planned again until another hand-mine finished); the caller mines then.
M.RECURRING = 3
function M.recurring_outlet(rec, w, item, count)
  local s, e = state(rec), rec.entity
  local due = (s.hand_mined or {})[item] and s.hand_mined[item] >= M.RECURRING and (w.count["chest:" .. item] or 0) == 0
    and #M.outlets(rec, item) == 0 and (s.outlet_fails or {})[item] ~= (s.hand_mined[item] or 0) and not s.skipped["chest:" .. item]
  -- (A patch the starter's drill mines: Lignumis's gold-patch is deep, minable only with a fluid, and `build` takes an ore's name for
  -- its resource, which "gold-ore" isn't: it failed every ten seconds, feeding never went on.)
  if due and not s.outlet_planning and M.ore_patch_near(rec, item) and jobs.from_patch(item, rec) and unlocked(e.force, {DRILL, CHEST}) then
    s.outlet_planning = true
    local ok, action = pcall(build, rec, w, {kind = "chest", ore = item, target = 1, label = item .. " drill and chest"})
    s.outlet_planning = nil
    if not ok then error(action, 0) end
    if action then
      action.describe = "recurring " .. item .. " by hand: " .. action.describe
      return action
    end
    -- (Nothing could be planned: not tried again until another hand-mine finished.)
    s.outlet_fails = s.outlet_fails or {}
    s.outlet_fails[item] = s.hand_mined[item]
  end
  return nil
end

-- What the engineer's own chests hold of `item` (a fuel drill's chest, a drill's output), taken before mining it by hand: a trip for what they hold,
-- up to `count`. Nil when they hold none.
function M.from_chests(rec, w, item, count)
  local todo, got = {}, 0
  for _, chest in ipairs(w.chests or {}) do
    -- (Never a line's, outpost's or seed loop's fuel chest: that is for its own arms.)
    -- (Counted first: fuel_chest walks every goal, so only chests holding the item ask it.)
    local n = chest.valid and chest.get_item_count(item) or 0
    if n > 0 and goals.fuel_chest(chest) then n = 0 end
    if n > 0 and got < count then
      n = math.min(n, count - got)
      todo[#todo + 1] = take(chest, item, n)
      got = got + n
    end
  end
  if got > 0 then return route(rec, todo, "collecting " .. item .. " from the chests") end
end

-- A mine job for `count` of `item`, searching around the same center minable_near checked.
function M.mine_near(rec, item, count)
  return mine(item, count, "gathering " .. item, M.search_center(rec))
end

-- Whether the engineer can come by `item`: it holds some, mines it nearby, or smelts or spoils it from such.
-- With `more`, only whether more can be gathered: what it holds of `item` itself doesn't count.
function M.obtainable(rec, item, depth, more)
  depth = depth or 0
  if depth > 4 then return false end
  if (not more and rec.entity.get_item_count(item) > 0) or M.minable_near(rec, item) then return true end
  -- (A farm goal of ours giving it: its harvest chest is a source, waited for while empty.)
  if #goals.farms_of(rec, item) > 0 then return true end
  if M.smelt_recipe(rec, item, depth + 1) then return true end
  for _, from in ipairs(M.reach.spoils_into(item)) do
    if M.obtainable(rec, from, depth + 1) then return true end
  end
  return false
end

-- Whether a goal making a farm's seeds (goals.ensure_seed_goal: `for_farm`) is still building its line while the goal now being decided
-- is another one: the farm's harvest is then kept for it. The seeds are what keeps the farm going, and the plates its parts are made of
-- come out of that harvest; a science goal that carried it all off left the seed goal nothing (and the farm, no seeds).
M.SEED_LIMIT = 36000 -- (ten minutes from the seed goal's start: whatever it is doing, the other goals go on)
M.SEED_HOLD = 9000 -- (two and a half minutes of game time)
function M.seed_pending(rec)
  local d = rec.deciding_goal
  if d and d.for_farm then return false end
  for _, goal in ipairs(goals.list(rec.id)) do
    -- (Bounded: the harvest rots to stone in its chest in five minutes, so the reservation lasts SEED_HOLD ticks from the first harvest that
    -- came while the seed goal was still unbuilt; after that the goal that can use it takes it, whatever the seed goal is doing.)
    local harvested = 0
    for _, g in ipairs(goals.list(rec.id)) do
      if g.farm and g.status ~= "CANCELLED" then harvested = harvested + (g.farm.harvested or 0) end
    end
    if harvested > 0 and not goal.reserve_since then goal.reserve_since = game.tick end
    local idle = (goal.reserve_since and game.tick - goal.reserve_since > M.SEED_HOLD) or game.tick - (goal.created or game.tick) > M.SEED_LIMIT
    if goal.for_farm and goal.status == "ACTIVE" and goal ~= d and not (goal.block and goal.block.placed) and not idle then return true end
  end
  return false
end

-- The machine the engineer smelts `recipe` in by hand (hand_smelt): the stone furnace where it takes it, else a burner
-- machine making its category that works here, can be had (its recipe enabled) and has a fuel here (Obsidiax's
-- foundry for the bacteria that give plates and cubes). Nil when there's none.
function M.hand_machine(rec, recipe)
  local e = rec.entity
  local furnace = prototypes.entity[FURNACE]
  if furnace and util.crafted_by(recipe, furnace.crafting_categories) then return FURNACE end
  -- (Kept for the tick, as belt_makeable: asked for each recipe of an item many times in a decision.)
  if M.machine_tick ~= game.tick then M.machine_tick, M.machine_cache = game.tick, {} end
  local key = e.force.index .. "|" .. e.surface.index .. "|" .. recipe.name
  if M.machine_cache[key] ~= nil then return M.machine_cache[key] or nil end
  local found = false
  -- (Items in and out only: a fluid recipe isn't something to feed by hand.)
  local plain = true
  for _, x in ipairs(recipe.products) do plain = plain and x.type == "item" end
  for _, x in ipairs(recipe.ingredients) do plain = plain and x.type == "item" end
  for _, name in ipairs(plain and M.machine_list() or {}) do
    local p = prototypes.entity[name]
    local item = p.items_to_place_this and p.items_to_place_this[1]
    local r = item and e.force.recipes[item.name]
    if not found and not p.hidden and M.reach.burner(p) and util.crafted_by(recipe, p.crafting_categories)
        and M.reach.surface_ok(p, e.surface) and r and r.enabled and M.reach.fuel_for(p, e.surface, e.force, M.search_center(rec)) then
      found = name
    end
  end
  M.machine_cache[key] = found
  return found or nil
end

-- Whether `entity` is a machine of ours smelting by hand (hand_smelt).
function M.is_hand_machine(rec, entity)
  for _, at in pairs(state(rec).hand_spots or {}) do
    if math.abs(at.x - entity.position.x) < 0.6 and math.abs(at.y - entity.position.y) < 0.6 then return true end
  end
  return false
end

-- The machines (assembling machines and furnaces, by name) a hand machine may be.
function M.machine_list()
  if not M.machine_names then
    M.machine_names = {}
    for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = {"assembling-machine", "furnace"}}})) do
      M.machine_names[#M.machine_names + 1] = name
    end
    table.sort(M.machine_names)
  end
  return M.machine_names
end

-- The same from the prototypes alone (any recipe, enabled or not): some recipe giving `item` is crafted by a burner machine that burns it.
function M.hand_made_static(item)
  M.static_made = M.static_made or {}
  if M.static_made[item] ~= nil then return M.static_made[item] end
  local found = false
  for _, name in ipairs(M.sources.smelted_by(item)) do
    local r = prototypes.recipe[name]
    for _, mname in ipairs(r and not r.hidden and M.machine_list() or {}) do
      local p = prototypes.entity[mname]
      local b = M.reach.burner(p)
      if b and not p.hidden and M.reach.burns(b, item) and util.crafted_by(r, p.crafting_categories) then found = true end
    end
  end
  M.static_made[item] = found
  return found
end

-- Whether `item` (a fuel) is only made by a hand machine that burns it (Obsidiax's cubes from the foundry's bacteria recipes).
function M.hand_made(rec, item)
  for _, name in ipairs(M.sources.smelted_by(item)) do
    local r = rec.entity.force.recipes[name]
    local machine = r and r.enabled and M.hand_machine(rec, r.prototype)
    local proto = machine and machine ~= FURNACE and prototypes.entity[machine]
    if proto and M.reach.burns(M.reach.burner(proto), item) then return true end
  end
  return false
end

-- The engineer's own burner (rec.built) holding the most of fuel `item` in its fuel slots, other than the hand machines: where the cubes a
-- model put into a tower or a foundry by hand are taken back from. entity, count; nil when none holds any.
function M.reclaimable(rec, item)
  local best, most
  for _, entity in pairs(rec.built or {}) do
    if entity.valid and entity.surface == rec.entity.surface and not M.is_hand_machine(rec, entity) then
      local fi = entity.get_fuel_inventory()
      local n = fi and fi.get_item_count(item) or 0
      if n > 0 and (not best or n > most or (n == most and entity.unit_number < best.unit_number)) then best, most = entity, n end
    end
  end
  return best, most
end

-- Where `item` sits in fuel slots of the force's machines that aren't the engineer's own (a player's, left alone): " (it sits in ...)" or "".
function M.fuel_sitting(rec, item)
  local e, out = rec.entity, {}
  for _, entity in ipairs(e.surface.find_entities_filtered{position = M.search_center(rec), radius = 200, force = e.force}) do
    local fi = entity.type ~= "character" and entity.get_fuel_inventory()
    if fi and fi.get_item_count(item) > 0 and (rec.built or {})[entity.unit_number] ~= entity then
      out[#out + 1] = fi.get_item_count(item) .. " in the " .. entity.name .. " at " .. math.floor(entity.position.x) .. "," .. math.floor(entity.position.y)
    end
    if #out >= 3 then break end
  end
  return #out > 0 and (" (" .. item .. " sits in machines that aren't the engineer's own, left alone: " .. table.concat(out, ", ") .. ")") or ""
end

-- The fuel `proto` (a hand-fed machine) is started with to smelt `recipe`, that doesn't wait on the machine itself: one its burner takes
-- that is held or in a starter chest, else one got another way (mined, or smelted in a machine other than this one: Obsidiax's cubes
-- come out of the foundry that burns them, so they never are). Nil and the text of the cycle when there's none (kept in `rec.fuel_cycle`).
-- Kept for the tick.
function M.machine_fuel(rec, proto, recipe)
  local e = rec.entity
  if M.fuel_tick ~= game.tick then M.fuel_tick, M.fuel_cache, M.fuel_busy = game.tick, {}, {} end
  local key = e.force.index .. "|" .. proto.name
  local hit = M.fuel_cache[key]
  if hit ~= nil then return hit[1], hit[2] end
  -- (Asked again inside itself, through the smelting of a fuel: that is the cycle.)
  if M.fuel_busy[key] then return nil, "cycle" end
  M.fuel_busy[key] = true
  local burner = M.reach.burner(proto)
  local sup = goals.farm_supplies(e, M.search_center(rec))
  local found
  for _, f in ipairs(M.reach.fuels()) do
    if not found and M.reach.burns(burner, f.name) and ((sup.held[f.name] or 0) > 0 or (sup.chest[f.name] or 0) > 0) then found = f.name end
  end
  -- (Cubes a model put into a machine of ours by hand are taken back from it: hand_smelt does it.)
  for _, f in ipairs(found and {} or M.reach.fuels()) do
    if not found and M.reach.burns(burner, f.name) and M.reclaimable(rec, f.name) then found = f.name end
  end
  local cyclic
  for _, f in ipairs(found and {} or M.reach.fuels()) do
    if not found and M.reach.burns(burner, f.name) then
      if M.minable_near(rec, f.name) then
        found = f.name
      else
        -- (Asked while this machine is being looked at, its own recipes are passed over: what is left is another way, or none.)
        if M.smelt_recipe(rec, f.name, 1) then
          found = f.name
        else
          for _, name in ipairs(M.sources.smelted_by(f.name)) do
            local r = e.force.recipes[name]
            if r and r.enabled and M.hand_machine(rec, r.prototype) == proto.name then cyclic = cyclic or f.name end
          end
        end
      end
    end
  end
  M.fuel_busy[key] = nil
  local why
  if not found and cyclic then
    why = "the " .. proto.name .. " burns only " .. cyclic .. " (nothing else it takes can be had here), and " .. cyclic ..
      " comes out of smelting in the same " .. proto.name .. ": it needs " .. M.FUEL_START .. " " .. cyclic ..
      " once, from your starter chest or your owner" .. M.fuel_sitting(rec, cyclic) .. " (cycle)"
    rec.fuel_cycle = {item = cyclic, text = why, tick = game.tick}
  end
  M.fuel_cache[key] = {found, why}
  return found, why
end
M.FUEL_START = 2 -- (what a first batch of a hand machine takes)
M.FUEL_RESERVE = 5 -- (held of a fuel only a hand machine makes, kept for it)

-- Whether a hand machine `name` of ours stands with fuel in it (hand_spots): it needs no first fuel.
function M.running_machine(rec, name)
  local e = rec.entity
  for _, at in pairs(state(rec).hand_spots or {}) do
    local m = e.surface.find_entities_filtered{name = name, force = e.force, position = at, radius = 0.5}[1]
    local fi = m and m.get_fuel_inventory()
    if fi and not fi.is_empty() then return true end
  end
  return false
end

-- An enabled recipe `item` is smelted with by hand, from one ingredient the engineer can come by (recipes by name): the
-- stone furnace's, or one a burner machine takes (hand_machine) that gives more of `item` for the ingredient (Obsidiax's
-- bacteria: 1-3 plates in a furnace, 1-10 and cubes in the foundry). With `any`, failing that the first enabled one: its
-- output may be waiting in a furnace.
function M.smelt_recipe(rec, item, depth, any)
  local force = rec.entity.force
  local first, best, best_yield, best_standing
  for _, name in ipairs(M.sources.smelted_by(item)) do
    local r = force.recipes[name]
    local machine = r and r.enabled and not r.hidden and M.hand_machine(rec, r.prototype)
    -- (A machine that burns what its own recipes give needs another fuel for the first batch, or one standing already with fuel in it;
    -- else the stone furnace's recipe, if there is one, is what is smelted.)
    if machine and machine ~= FURNACE and not M.running_machine(rec, machine) and not M.machine_fuel(rec, prototypes.entity[machine], r) then
      machine = nil
    end
    if machine then
      if M.obtainable(rec, r.ingredients[1].name, (depth or 0) + 1) then
        local yield = M.makes(r, item) / r.ingredients[1].amount
        -- (The same yield: the recipe a machine of ours is set to already, so it isn't switched back and forth.)
        local standing = machine ~= FURNACE and (state(rec).hand_spots or {})[name] ~= nil
        if not best or yield > best_yield + 1e-9 or (standing and yield > best_yield - 1e-9 and not best_standing) then
          best, best_yield, best_standing = r, yield, standing
        end
      end
      first = first or r
    end
  end
  return best or (any and first) or nil
end

-- How many `item` one craft of `recipe` makes.
function M.makes(recipe, item)
  local n = 0
  for _, p in ipairs(recipe.products) do
    if p.name == item then n = n + M.sources.amount(p) end
  end
  return n > 0 and n or 1
end

-- How many `plate` the furnaces will still make with `recipe`: the craft under way, and its ingredient in
-- the input of a furnace that is smelting it or idle (a furnace busy with another recipe doesn't count;
-- nor does an output slot: iron plates in an iron furnace aren't steel on its way).
function M.smelting(w, plate, recipe)
  local ore, per = recipe.ingredients[1].name, recipe.ingredients[1].amount
  local makes, n = M.makes(recipe, plate), 0
  for _, furnace in ipairs(w.furnaces) do
    local current = furnace.is_crafting() and furnace.get_recipe()
    if not current or current.name == recipe.name then
      local input = furnace.get_inventory(defines.inventory.crafter_input)
      n = n + math.floor((input and input.get_item_count(ore) or 0) / per) * makes
      if current then n = n + makes end
    end
  end
  return n
end

-- A furnace holding nothing but `recipe`'s ingredient and `plate` (one smelting something else is left alone).
function M.free_for(furnace, recipe, plate)
  local input = furnace.get_inventory(defines.inventory.crafter_input)
  for _, it in ipairs(input and input.get_contents() or {}) do
    if it.name ~= recipe.ingredients[1].name then return false end
  end
  -- (Its outputs: the plates, and what else the recipe makes beside them, Obsidiax's cubes.)
  local products = {[plate] = true}
  for _, p in ipairs(recipe.products) do products[p.name] = true end
  for _, it in ipairs(furnace.get_output_inventory().get_contents()) do
    if not products[it.name] then return false end
  end
  return true
end

-- A spot near home for a furnace fed by hand: off resources, out of goals' blocks and planned areas.
function M.hand_furnace_spot(rec)
  return M.hand_spot(rec, FURNACE)
end

-- The same for any building `name` (a burner lab): a tile's margin round it; odd sizes centered on a tile.
function M.hand_spot(rec, name)
  local s, e = state(rec), rec.entity
  local home = s.home or e.position
  local avoid = cells.keep_out(rec, s, H)
  local proto = prototypes.entity[name]
  local odd = proto and proto.tile_width % 2 == 1 and 0.5 or 0
  local half = proto and math.ceil(proto.tile_width / 2) + 1 or 2
  -- (Where machines freeze (Obsidiax), the first spot that stays warm: round home, the nearest liquid of each kind (lava shores, which
  -- its compat pack heats) and heat source, as a column's (cells.find_column). Heat is only looked for with a heat source within reach
  -- of the spots, as before, else the first spot.)
  local cold = proto and M.site.needs_heat(e.surface, proto)
  local anchors = {home}
  if cold then
    local near = power.nearest_fluids(e.surface, home, 256)
    local labels = {}
    for label in pairs(near) do labels[#labels + 1] = label end
    table.sort(labels)
    for _, label in ipairs(labels) do anchors[#anchors + 1] = near[label].position end
    local heat = M.site.nearest_heat(e.surface, home, 64)
    if heat then anchors[#anchors + 1] = heat.position end
  end
  local first
  for _, anchor in ipairs(anchors) do
    local hx, hy = math.floor(anchor.x + 0.5), math.floor(anchor.y + 0.5)
    for _, o in ipairs(offsets()) do
      local p = {x = hx + o[1] + odd, y = hy + o[2] + odd}
      local area = {left_top = {x = p.x - half, y = p.y - half}, right_bottom = {x = p.x + half, y = p.y + half}}
      local clear = not s.skip[p.x .. "," .. p.y]
      for _, a in ipairs(avoid) do
        if clear and a.left_top.x < area.right_bottom.x and area.left_top.x < a.right_bottom.x
            and a.left_top.y < area.right_bottom.y and area.left_top.y < a.right_bottom.y then clear = false end
      end
      if clear and e.surface.count_entities_filtered{area = area, type = "resource", limit = 1} == 0
          and can_place(e.surface, e.force, name, p, NORTH) and owner_clear(e.surface, e.force, p) then
        if not cold or cells.stays_warm(e.surface, name, p, 0) then return p end
        first = first or p
      end
    end
  end
  -- (A cold machine with no warm spot at all isn't put where it would freeze, unless a heat source is near enough to build on.)
  if cold and not M.site.nearest_heat(e.surface, home, 24) then return nil end
  return first
end

-- A burner lab `name` (cells.lab_for chose it: it takes the research's packs) near home, without poles,
-- fueled with the world's fuel where it burns that, else its own (reach.fuel_for). Planned once (kept
-- while it's gathered for). Nil, why and true when it can't be built.
function M.burner_lab(rec, w, name)
  local s, e = state(rec), rec.entity
  local proto = prototypes.entity[name]
  local item = proto.items_to_place_this and proto.items_to_place_this[1]
  if not item then return nil, name .. " can't be placed", true end
  local fuel_item = goals.fuel_item(e.surface, e.force)
  if not M.reach.burns(proto.burner_prototype, fuel_item) then
    fuel_item = M.reach.fuel_for(proto, e.surface, e.force, M.search_center(rec))
  end
  if not fuel_item then return nil, name .. " needs fuel; none obtainable here", true end
  -- (A lab standing on the spot counts only when it's the engineer's own: someone else's is left alone.)
  local spot = s.burner_lab
  local there = spot and spot.name == name and e.surface.find_entities_filtered{name = name, position = {spot.x, spot.y}, radius = 0.5}[1]
  local own = there and (rec.built or {})[there.unit_number] == there
  if not (spot and spot.name == name and (own or (not there and can_place(e.surface, e.force, name, spot, NORTH)))) then
    local p = M.hand_spot(rec, name)
    if not p then return nil, "there's no room near home for a " .. name, true end
    spot = {x = p.x, y = p.y, name = name}
    s.burner_lab = spot
  end
  local action, waiting, steps = place_all(rec, w, {{item.name, {position = {x = spot.x, y = spot.y}}}}, {{fuel_item, 5}}, "lab")
  if not steps then return action, waiting end
  steps[#steps + 1] = {action = "insert", item = fuel_item, count = 5, x = spot.x, y = spot.y}
  return {kind = "steps", describe = "building a " .. name .. " near home", args = {steps = steps}}
end
H.burner_lab = M.burner_lab
-- (salvage.lua's.)
H.mine_near, H.minable_near = M.mine_near, M.minable_near
H.fuel_item = function(e) return goals.fuel_item(e.surface, e.force) end
H.keep_out = function(rec) return cells.keep_out(rec, state(rec), H) end
H.search_center = M.search_center
H.smelt_recipe = M.smelt_recipe
H.hand_spot = M.hand_spot
-- (A goal's prerequisite steps, salvage.lua's: the same executor keep-busy's trigger steps use.)
H.unlock_advance = function(rec, w, tech, h) return M.unlock.advance(rec, w, tech, h) end

-- (get_items calls acquire, which may come back here for an ingredient: at most a few deep in a tick.)
function M.nested(rec, fn, key)
  local s = state(rec)
  if s.nest_tick ~= game.tick then s.nest_tick, s.nest, s.nest_stack = game.tick, 0, {} end
  -- (`key`: what this level gets; the same one asked again inside itself is a cycle, said as that and not nested further.)
  if key and s.nest_stack[key] then
    local c = rec.fuel_cycle
    -- (Said as a cycle only when it is the fuel's: the text of a real cycle carries "(cycle)" and may block the goal; this one only stops the nesting.)
    return nil, (c and c.tick == game.tick and c.text) or ("getting " .. key .. " needs " .. key .. " itself; waiting"), true
  end
  if s.nest >= 4 then return nil, "can't work out how to get it", true end
  s.nest = s.nest + 1
  if key then s.nest_stack[key] = true end
  local action, waiting, busy = fn()
  if key then s.nest_stack[key] = nil end
  s.nest = s.nest - 1
  return action, waiting, busy
end

-- Take steps from the starter chests near home (neutral containers) for `wants` ({item, count}): {steps, got = {item = n}}.
function M.starter_takes(rec, wants)
  local e = rec.entity
  local steps, got = {}, {}
  local chests = e.surface.find_entities_filtered{position = M.search_center(rec), radius = goals.STARTER_RADIUS,
    type = {"container", "logistic-container"}, force = "neutral"}
  table.sort(chests, function(a, b)
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    return a.position.y < b.position.y
  end)
  for _, want in ipairs(wants) do
    local item, n = want[1], want[2]
    for _, c in ipairs(chests) do
      local have = n > 0 and c.get_item_count(item) or 0
      if have > 0 then
        local k = math.min(have, n)
        steps[#steps + 1] = {action = "take", item = item, count = k, x = c.position.x, y = c.position.y}
        got[item] = (got[item] or 0) + k
        n = n - k
      end
    end
  end
  return steps, got
end

-- `short` more `plate` smelted by `recipe` in a machine fed by hand near home (hand_machine: the stone furnace, or Obsidiax's
-- foundry set to the bacteria recipe, where it stays warm): the one used before while it's free, else a new one. Its ingredient,
-- fuel and the machine are gathered first (get_items), what a starter chest holds of the machine and a fuel nothing here makes
-- yet (the first cubes) taken from there.
function M.hand_smelt(rec, w, plate, short, recipe)
  local s, e = state(rec), rec.entity
  local ore, per = recipe.ingredients[1].name, recipe.ingredients[1].amount
  local count = math.min(math.ceil(short / M.makes(recipe, plate)) * per, 50)
  -- Only a farm's chest gives the ore (no wild plant near): what is there now, one batch, smelted at once: the bacteria turn to stone in 5
  -- minutes. Nothing there yet: waited for, said.
  -- (Also the wild plants: the red-science goal smelted them all before the seed goal's line was up, and then nothing gave plates for it.)
  if #goals.farms_of(rec, ore) > 0 and M.seed_pending(rec) then
    return nil, "waiting for the goal making the " .. ore .. " farm's seeds to be built: the " .. ore .. " is kept for it"
  end
  if not M.minable_near(rec, ore) and #goals.farms_of(rec, ore) > 0 then
    local avail = e.get_item_count(ore) + goals.farm_stock(rec, ore)
    if avail < per then
      return nil, "waiting for " .. ore .. " in the harvest chest of its farm goal (the farm is automated; the engineer carries one batch at a time to smelt it at once)"
    end
    count = math.min(count, math.floor(avail / per) * per)
  end
  local machine = M.hand_machine(rec, recipe.prototype) or FURNACE
  local proto = prototypes.entity[machine]
  local by_recipe = machine ~= FURNACE
  local item = proto.items_to_place_this[1].name
  local fuel_item, cycle
  if by_recipe then
    fuel_item, cycle = M.machine_fuel(rec, proto, recipe)
    -- (One of ours standing with fuel in it is refuelled from what comes out of it: the cubes held.)
    if not fuel_item and M.running_machine(rec, machine) then
      fuel_item = goals.burner_fuel(proto, e.surface, e.force, M.search_center(rec))
    end
  else
    fuel_item = goals.fuel_item(e.surface, e.force)
  end
  if not fuel_item then return nil, cycle or ("nothing here fuels the " .. machine .. " to smelt " .. plate) end
  -- (Only the engineer's own machine at that spot: someone else may have built there since.)
  local function standing(at)
    local m = at and e.surface.find_entities_filtered{name = machine, force = e.force, position = at, radius = 0.5}[1]
    return m and (rec.built or {})[m.unit_number] == m and m or nil
  end
  local at = by_recipe and (s.hand_spots or {})[recipe.name] or s.hand_furnace
  local furnace = standing(at)
  if furnace and not M.free_for(furnace, recipe, plate) then furnace = nil end
  -- A machine of ours standing empty and set to another recipe is switched to this one instead of a second made (the first one
  -- needed the plates this one is for); what it still holds is taken out first.
  local switch
  if by_recipe and not furnace then
    local others = {}
    for name in pairs(s.hand_spots or {}) do
      if name ~= recipe.name then others[#others + 1] = name end
    end
    table.sort(others)
    for _, name in ipairs(others) do
      local m = not switch and standing(s.hand_spots[name])
      if m and not m.is_crafting() and m.get_inventory(defines.inventory.crafter_input).is_empty() then
        if not m.get_output_inventory().is_empty() then
          return route(rec, {take(m)}, "emptying the " .. machine .. " for " .. plate)
        end
        furnace, switch = m, name
      end
    end
  end
  -- One of ours standing for another recipe but busy (crafting, or holding what it is to make): that batch is waited for, not a second
  -- machine made, which would ask for the very plates this smelting is for.
  if by_recipe and not furnace then
    for name in pairs(s.hand_spots or {}) do
      if standing(s.hand_spots[name]) then
        return nil, "waiting for the " .. machine .. " to finish the " .. name .. " it is smelting before it does " .. plate
      end
    end
  end
  local spot = furnace and furnace.position or M.hand_spot(rec, machine)
  if not spot then return nil, "there's no " .. (by_recipe and "warm " or "") .. "room near home for a " .. machine .. " to smelt " .. plate end
  local add_fuel = math.max(0, (by_recipe and 2 or 5) - (furnace and fuel(furnace) or 0))
  local list = {{ore, count}}
  if add_fuel > 0 then list[#list + 1] = {fuel_item, add_fuel} end
  if not furnace then list[#list + 1] = {item, 1} end
  local steps = {}
  -- (What a starter chest has of those is taken there: nothing else makes a machine's first fuel.)
  local from_chest = {}
  for _, l in ipairs(by_recipe and list or {}) do
    if l[1] ~= ore then from_chest[#from_chest + 1] = {l[1], math.max(0, l[2] - e.get_item_count(l[1]))} end
  end
  local takes, got = M.starter_takes(rec, from_chest)
  for _, st in ipairs(takes) do steps[#steps + 1] = st end
  -- Still short of the fuel to start with, and a machine of ours holds some (put there by hand): taken back from the fullest, said.
  local short_fuel = by_recipe and add_fuel > 0 and add_fuel - e.get_item_count(fuel_item) - (got[fuel_item] or 0) or 0
  if short_fuel > 0 then
    local holder, n = M.reclaimable(rec, fuel_item)
    if holder then
      n = math.min(n, short_fuel)
      steps[#steps + 1] = {action = "take", item = fuel_item, count = n, x = holder.position.x, y = holder.position.y}
      got[fuel_item] = (got[fuel_item] or 0) + n
      tell(rec, "Taking " .. n .. " " .. fuel_item .. " back out of the " .. holder.name .. " at " .. math.floor(holder.position.x) .. "," ..
        math.floor(holder.position.y) .. " to start the " .. machine .. ": nothing else makes the first ones.")
    end
  end
  local rest = {}
  for _, l in ipairs(list) do
    local n = l[2] - (got[l[1]] or 0)
    if n > 0 then rest[#rest + 1] = {l[1], n} end
  end
  local action, waiting, busy = M.nested(rec, function() return get_items(rec, w, rest, "smelting " .. plate) end, "smelt:" .. plate)
  if busy then return action, waiting end
  if by_recipe then
    s.hand_spots = s.hand_spots or {}
    if switch then s.hand_spots[switch] = nil end
    s.hand_spots[recipe.name] = {x = spot.x, y = spot.y}
  else
    s.hand_furnace = {x = spot.x, y = spot.y}
  end
  if not furnace then steps[#steps + 1] = {action = "place", item = item, x = spot.x, y = spot.y, recipe = by_recipe and recipe.name or nil} end
  if add_fuel > 0 then steps[#steps + 1] = {action = "insert", item = fuel_item, count = add_fuel, x = spot.x, y = spot.y} end
  steps[#steps + 1] = {action = "insert", item = ore, count = count, x = spot.x, y = spot.y, recipe = switch and recipe.name or nil}
  return {kind = "steps", describe = "smelting " .. plate .. " from " .. ore .. " by hand" .. (by_recipe and (" in the " .. machine) or ""),
    spot = not furnace and spot or nil, args = {steps = steps}}
end

-- `count` of `item` mined by hand nearby, or let spoil from something the engineer holds or can get: only
-- what isn't already spoiling in its inventory (every precursor, every stack) is mined or gathered, of the
-- first precursor by name more of which can be gathered, then it waits. Nil when nothing works. What spoils
-- into what is the prototypes' spoil_result (reach.spoils_into): under Gleba Reborn bacteria spoil into
-- spoilage, so it never waits on them for ore.
function M.obtain(rec, w, item, count)
  local e = rec.entity
  local held, why = 0, nil
  for _, from in ipairs(M.reach.spoils_into(item)) do
    local n = e.get_item_count(from)
    if n > 0 then held, why = held + n, why or ("waiting for " .. from .. " to spoil into " .. item) end
  end
  if held >= count then return nil, why end
  if M.minable_near(rec, item) then
    local from = M.from_drills(rec, w, item, count - held)
    if from then return from end
    -- (An owned drill into a chest that works makes it: waited for, never mined beside; a recurring ask gets one.)
    if M.outlet_productive(rec, item) then return nil, "waiting for " .. item .. " from the drill" end
    return M.recurring_outlet(rec, w, item, count - held) or M.mine_near(rec, item, count - held)
  end
  for _, from in ipairs(M.reach.spoils_into(item)) do
    if M.obtainable(rec, from, 1, true) then
      local want = e.get_item_count(from) + count - held
      local action, waiting, busy = M.nested(rec, function()
        return get_items(rec, w, {{from, want}}, "getting " .. from .. " to spoil") end)
      if busy then return action, waiting end
      return nil, "waiting for " .. from .. " to spoil into " .. item
    end
  end
  if held > 0 then return nil, why end
end

-- Science packs keep-busy automates by itself once the build order is done, per minute.
local AUTO_RATE = 10

-- The next job for goals from `origin`, or nil and what the first of them waits for.
local function goal_work(rec, w, origin, keep_busy)
  local why
  for _, goal in ipairs(goals.runnable(rec, keep_busy)) do
    if goal.origin == origin then
      local action, waiting = cells.decide(rec, w, goal, H)
      if action then return action end
      why = why or waiting
    end
  end
  return nil, why
end

-- After the build order: keep-busy picks the next science pack to automate (nothing while one is under way).
local function autonomous(rec, w)
  local s = state(rec)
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
    if item == "mall" then ok, goal = pcall(goals.add_mall, rec, "AUTONOMOUS")
    else ok, goal = pcall(goals.add, rec, item, AUTO_RATE, "AUTONOMOUS") end
    if ok and goal.status == "ACTIVE" then tell(rec, "Next: automating " .. item .. " (" .. util.rate_text(AUTO_RATE) .. ").")
    elseif ok then tell(rec, "Can't automate " .. item .. " yet: " .. tostring(goal.reason) .. ".") end
  end
  return goal_work(rec, w, "AUTONOMOUS", true)
end

-- The next job, or nil and what it's waiting for. With keep-busy off it only works on the owner's goals.
local function decide(rec, w, keep_busy)
  local s, e = state(rec), rec.entity
  -- (Defense, scouting, the build order's repairs and storage chests are the vanilla route's; maintenance
  -- runs everywhere.)
  local vanilla = keep_busy and s.route == "vanilla"
  local action = maintenance(rec, w) or (vanilla and (defend(rec, w) or scout(rec) or repair(rec, w)) or nil)
  if action then return action end
  -- A nearly full inventory can't take what jobs pick up or craft: what isn't needed goes into storage,
  -- kept out of the room planned for other things.
  if vanilla then
    local avoid = M.planned_all(rec, false)
    if s.plant and s.plant.room then avoid[#avoid + 1] = power.growth_area(s.plant) end
    for _, box in ipairs(goals.areas_on(rec.entity.surface.name, true)) do avoid[#avoid + 1] = box end
    action = stash.decide(rec, w, H, avoid)
    if action then return action end
  end
  -- With the bus up, what was built before it (fed by hand) moves onto it, before anything new (the bus is
  -- the vanilla route's).
  if s.route == "vanilla" and bus.geometry(s.ore_plan) ~= nil and unlocked(e.force, bus.ITEMS) then
    action = cells.move_to_bus(rec, w, H, keep_busy)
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
    if action or why_starter then return action, why_starter end
  end
  if not keep_busy then return nil, why_player end
  -- Off Nauvis, keep-busy's general route: never the vanilla steps below.
  if s.route ~= "vanilla" then return M.general(rec, w) end
  -- While pollution is held back from nests: no new drills, boilers or production (the owner's goals still run).
  local limited = pollution.limited(rec, s.home or e.position)
  local goal = next_goal(rec, w, limited)
  local why, stuck, done
  if goal then
    action, why, stuck = build(rec, w, goal)
    if stuck then
      s.skipped[id(goal)] = true
      tell(rec, "Skipping the " .. goal.label .. ": " .. why .. ".")
    end
  end
  -- Once the coal belt runs, a drill waiting (for power, say) doesn't hold up the rest, which may be what
  -- it's waiting for.
  if not goal or (not action and w.count.coal_belt) then
    action, why, done = later_steps(rec, w)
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
      if feed_action then return feed_action end
      local mine_action = not limited and not feed_why and coal_mine(rec, w)
      if mine_action then return mine_action end
      local load = power_load(e, s.home or e.position)
      local power_action = load and more_power(rec, w, load, limited)
      if power_action then return power_action end
      -- Burner drills out of the ore fields early: ore lines for iron and copper, electric ones pollute less
      -- and need no coal (the swap goes on while pollution holds new buildings back; new lines don't).
      local lines_action, lines_why = ore_lines(rec, w, limited)
      if lines_action then return lines_action end
      local upgrade_action, upgrade_why = upgrade(rec, w)
      if upgrade_action then return upgrade_action end
      -- More plates as they're wanted: the smelting columns longer, the fields with them.
      local grow_action, grow_why = M.grow_smelting(rec, w, limited)
      if grow_action then return grow_action end
      upgrade_why = upgrade_why or grow_why
      local radar_action = not limited and radar(rec, w)
      if radar_action then return radar_action end
      local science_action = not limited and more_science(rec, w)
      if science_action then return science_action end
      local next_action, next_why
      if limited then next_why = "holding back on new buildings: pollution is near an enemy nest"
      else next_action, next_why = autonomous(rec, w) end
      if next_action then return next_action end
      -- Meanwhile the lab works through the tech tree with the science the base makes.
      local research_action, research_why = cells.keep_researching(rec, w, H)
      if research_action then return research_action end
      gears(rec)
      s.researching_more = research_why ~= nil
      return nil, lines_why or upgrade_why or next_why or research_why or why_player or "nothing left it can build or research yet; keeping everything fueled"
    end
  end
  s.complete = false
  -- Waiting: craft gears and collect wood for poles meanwhile (once the base is up).
  if not action and s.base_done then
    gears(rec, why)
    if e.get_item_count("wood") < WOOD_RESERVE then return mine("wood", 10, "collecting wood for poles") end
  end
  return action, why
end

-- The owner's give or insert can wait many minutes on its drills and furnaces (400 plates for 100
-- magazines take 3 burner pairs about 9), longer than their coal lasts. Every few seconds, when something
-- the engineer built is about to run out, the order is set aside (rec.held_order) for a refueling trip,
-- and picked up again when the trip ends (M.finished), keep-busy on or off. (On M: this file is at Lua's
-- limit of 200 locals.)
M.SURVEY_UNITS = 24 -- of the tick's planning budget a survey for a held order's refuelling takes (all of it: one a tick)
M.ORDER_KINDS = {give = true, insert = true}
-- A hand-mining trip of the build order's own lasts minutes (50 coal: two), and refueling is only decided between jobs: a
-- line's drills ran dry one after another meanwhile, the engineer holding coal. The trip ends when a machine is about to go
-- out and it holds enough to fill one; the next decision refuels first, then goes on mining.
function M.cut_for_fuel(rec, s)
  local e = rec.entity
  -- (Never a trip an order of the owner's waits on: cut, it would be dropped: held_order, starter.)
  if rec.held_order or rec.starter or rec.job.held_order then return end
  -- Only the trip that gathers the world's fuel itself: a goal's own mining (a vault for the research it unlocks) isn't cut.
  -- (A burnable item first: goals.fuel_item settles and remembers the world's fuel, which waits for what the world's own goals set up.)
  local mined = rec.job.item and prototypes.item[rec.job.item]
  if not (mined and (mined.fuel_value or 0) > 0) then return end
  local fuel_item = goals.fuel_item(e.surface, e.force)
  if rec.job.item ~= fuel_item then return end
  if game.tick < (s.order_check or 0) or e.get_item_count(fuel_item) < REFUEL then return end
  if not util.turn(rec.id .. ":fuel", nil, util.budget_left() >= M.SURVEY_UNITS) then return end
  util.take(M.SURVEY_UNITS)
  s.order_check = game.tick + 300
  local action = maintenance(rec, survey(rec), true)
  if action and action.describe == "refueling machines" then jobs.cancel(rec) end
end

function M.fuel_order(rec, s)
  local job = rec.job
  -- (Not while it's taking from the base, jobs' stock stage: short trips, around where it stands.)
  if not M.ORDER_KINDS[job.kind] or job.stock or job.direct or rec.crafting or game.tick < (s.order_check or 0) then return end
  -- (A survey of the whole base: one a tick across all engineers, under the shared budget; one that isn't served asks again.)
  if not util.turn(rec.id .. ":fuel", nil, util.budget_left() >= M.SURVEY_UNITS) then return end
  util.take(M.SURVEY_UNITS)
  s.order_check = game.tick + 300
  local action = maintenance(rec, survey(rec), true)
  if not action then return end
  rec.job, rec.held_order = nil, job
  if action.kind == "mine" and not action.args.home then action.args.home = util.pos(M.search_center(rec)) end
  action.describe = action.describe .. " for your " .. job.kind
  note(rec, action.describe)
  -- (origin: kept when keep-busy is turned off, like the owner's goals' jobs.)
  local info = {held_order = true, origin = "PLAYER"}
  local ok = pcall(jobs.start, rec, action.kind, action.args, info)
  if not ok then jobs.resume(rec, job) end
end

-- The route keep-busy takes where the engineer is (docs/plans/keep-busy-anywhere.md): the vanilla build
-- order on Nauvis only, the general route (milestones.lua) everywhere else, a vanilla-like custom surface
-- too. run decides it once per call into s.route, which deciding and reporting both read.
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
