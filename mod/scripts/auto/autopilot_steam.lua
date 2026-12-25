-- The power plant and coal supply: the steam plant (steam), its growth by rows and engines (more_power, upgrade, boiler_feed), coal to every boiler (feed_boilers, belt_drill_spot) and the coal mine.
--
-- More power: the plant grows into the room planned for it (power.plant). First a second engine on the
-- first boiler (a boiler makes steam for two), then rows further back, each a boiler (piped on from the
-- one before) and two engines, with a row of poles in the gap between rows powering the engines on both
-- sides. The new boilers are fueled by hand like the rest.
--
-- Every boiler on the coal belt: rows built before the belt get their inserter (boiler_feed), and the belt
-- gets an electric drill per boiler it feeds (a boiler burns about 0.45 coal a second at full load, an
-- electric drill mines 0.5), each beside the belt where it runs over coal, facing it, with a pole.
--
-- The coal mine: electric drills on the coal, each filling a chest, on a pole line from the network. The
-- engineer carries coal from the chests to the boilers (get_coal takes from them first). Built when the
-- coal belt can't reach the boiler, and for the boilers the belt doesn't feed: two drills per boiler.

local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local claims = require("scripts.production.claims")
local fluid_line = require("scripts.production.fluid_line")
local handcraft = require("scripts.core.handcraft")
local jobs = require("scripts.job.jobs")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local ledger = require("scripts.production.parts")
local cells = require("scripts.production.cells")
local reach = require("scripts.knowledge.reach")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_place = require("scripts.auto.autopilot_place")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_science = require("scripts.auto.autopilot_science")
local ap_coal = require("scripts.auto.autopilot_coal")
local ap_electric = require("scripts.auto.autopilot_electric")
local ap_footprint = require("scripts.auto.autopilot_footprint")
local footprint = ap_footprint.footprint
local CHEST = ap_core.CHEST
local poles = require("scripts.knowledge.poles")
local POLE = ap_core.POLE
local NORTH = ap_core.NORTH
local SOUTH = ap_core.SOUTH
local MAX_FAILS = ap_core.MAX_FAILS
local state = ap_core.state
local tell = ap_core.tell
local STEAM = ap_steps.STEAM
local INSERTER = ap_steps.INSERTER
local EDRILL = ap_steps.EDRILL
local BELT = ap_steps.BELT
local xy = ap_actions.xy
local can_place = ap_layout.can_place
local owner_clear = ap_layout.owner_clear
local offsets = ap_layout.offsets
local unlocked = ap_place.unlocked
local place_all = ap_place.place_all
local overlaps = ap_claims.overlaps
local box_at = ap_claims.box_at
local rotate = ap_claims.rotate
local SIDES = ap_claims.SIDES
local inserter_toward = ap_science.inserter_toward
local MIN_COAL = ap_coal.MIN_COAL
local epair_spot = ap_electric.epair_spot
local epair_build = ap_electric.epair_build
local power_load = ap_electric.power_load
local MAX_LOAD = ap_electric.MAX_LOAD
local GROW_LOAD = ap_electric.GROW_LOAD
local UNIT = ap_footprint.UNIT
local snap = ap_footprint.snap
local part_fits = ap_footprint.part_fits
local pole_bypass = ap_footprint.pole_bypass
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

P.PLANT = {"offshore-pump", "boiler", "steam-engine"}

-- The plant's start: pump, pipes, boiler and engine as planned.
function P.first_places(spot)
  local places = {{P.PLANT[1], spot.offshore_pump}}
  for _, p in ipairs(spot.pipes) do places[#places + 1] = {"pipe", {position = p}} end
  places[#places + 1] = {P.PLANT[2], spot.boiler}
  places[#places + 1] = {P.PLANT[3], spot.steam_engine}
  return places
end

-- An offshore pump at the water nearest home, piped inland to a boiler and steam engine where there's room
-- to add more later (right by the water when there's no such room), the boiler fueled.
-- What a plant's pipes keep off: the fluid lines' blocks, a tile round (a steam pipe beside a line's would join the two), of every engineer's
-- goals on this surface, and everything the others have planned, not just this one's.
local function fluid_claims(rec)
  local e, out = rec.entity, {}
  for _, id in ipairs(util.engineer_order()) do
    for _, goal in ipairs(goals.list(id)) do
      local a = goal.status ~= "CANCELLED" and goal.surface == e.surface.name and goal.block and goal.block.fluid and goal.block.area
      if a then
        out[#out + 1] = {left_top = {x = a.left_top.x - 1, y = a.left_top.y - 1},
          right_bottom = {x = a.right_bottom.x + 1, y = a.right_bottom.y + 1}}
      end
    end
  end
  for _, box in ipairs(claims.keep_out(rec, {without_plan = true, without_plant = true})) do out[#out + 1] = box end
  return out
end

-- One step of looking for the first plant's shore; the pump's spots once it's over (kept until the plant is planned). Asked by `run` too,
-- from the moment the base is up: a step a decision, between refueling trips, it took minutes with the plant's parts in the pack.
function P.shore(rec)
  local s, e = state(rec), rec.entity
  s.pump_spots = s.pump_spots or fluid_line.pump_step(s, "pump_search", e.surface, e.force, {pump = "offshore-pump", fluid = "water", home = s.home,
    avoid = not s.pump_search and fluid_claims(rec) or nil})
  return s.pump_spots
end

local function steam(rec, w)
  local s, e = state(rec), rec.entity
  local items = P.PLANT
  local ok, missing = unlocked(e.force, items)
  if not ok then
    local action, why = M.unlock.waits(rec, w, "steam power", missing, M.H)
    return action, why, nil, true
  end
  local water = power.nearest_water(e.surface, s.home, 512)
  if not water then return nil, "there's no water within 512 tiles", true end
  -- Plan once: the layout is kept (also while it's half built), so gathering for its pipes doesn't change it.
  local spot = s.plant
  if not (spot and (ledger.stands_at(e.surface, e.force, "boiler", spot.boiler.position)
      or can_place(e.surface, e.force, "boiler", spot.boiler.position, spot.boiler.direction))) then
    local pumps = P.shore(rec)
    if not pumps then return nil, "steam power: looking for a shore for the offshore pump" end
    s.pump_spots = nil
    spot = power.plant(e.surface, e.force, pumps, s.home, (unlocked(e.force, {"pipe"})), fluid_claims(rec))
    if spot then spot.surface = e.surface.name end -- (no room: spot is nil and the check below says so)
    s.plant = spot
    goals.bump(e.surface.name) -- (a plant's room is reserved: a row's check reads it)
  end
  if not (spot and spot.boiler) then return nil, "there's no room by the water near " .. serpent.line(util.pos(water)), true end
  local places = P.first_places(spot)
  -- The whole footprint against every claim as it stands now (a plan kept from before may sit on what was claimed since).
  local clash = M.footprint_clash(rec, places)
  if clash then
    s.plant = nil
    return nil, "steam power: the planned plant " .. clash .. "; planning it again", true
  end
  local fuel = goals.carried_fuel(prototypes.entity["boiler"], e, s.home, 20)
  if not fuel then return nil, "steam power: nothing that burns in a boiler can be had here" end
  local action, waiting, steps = place_all(rec, w, places, {{fuel, 20}}, STEAM.label, s.works)
  if not steps then return action, waiting end
  if #steps == 0 and steps.out then return nil, steps.out end
  -- (What has come to stand on any part's spot since: moved if it is the engineer's to move, else the plant is planned beside it at once.)
  local all, stuck
  steps, all, stuck = ap_footprint.cleared(rec, steps, places, STEAM.count)
  if not steps then
    s.plant = nil
    goals.bump(e.surface.name)
    return nil, "steam power: planned again (" .. all .. ")", stuck
  end
  local got, got_why, busy = ap_place.gather(rec, w, steps, STEAM.label)
  if busy then return got, got_why end
  -- (A steps job holds 20: the fuel comes with the last of them.)
  all = all and #steps < 20
  if all then steps[#steps + 1] = {action = "insert", item = fuel, count = 20, x = spot.boiler.position.x, y = spot.boiler.position.y} end
  return {kind = "steps", describe = "building a " .. STEAM.label, goal = STEAM, args = {steps = steps}, partial = not all}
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
  if a == 0 or not surface.find_entities_filtered{type = "transport-belt", position = belt, radius = 0.3, limit = 1}[1] then return {} end
  if built and not surface.find_entities_filtered{type = "boiler", position = at(a, 0), radius = 0.6, limit = 1}[1] then return {} end
  local origin, out = at(0, 0), at(0, 1)
  local parts = {{INSERTER, ins, inserter_toward({out.x - origin.x, out.y - origin.y})}}
  local body = geometry.footprint(prototypes.item[INSERTER].place_result, ins, 0, 0)
  if not poles.supplier(surface, e.force, body, poles.fed(goals.power_sources(surface, e.force, ins))) then
    parts[2] = {POLE, snap(at(a + 2, -1.5))}
  end
  return parts
end

-- Whether an engineer put `entity` up (any of them: what one planned is in the other's way too).
local function engineers_own(entity)
  for _, id in ipairs(util.engineer_order()) do
    if (storage.engineers[id].built or {})[entity.unit_number] == entity then return true end
  end
  return false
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
      if not ledger.stands_at(surface, e.force, prototypes.item[part[1]].place_result.name, part[2], part[3]) and not (s.works and ledger.removed_at(s.works, part[2])) then out[#out + 1] = part end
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
          -- Only the engineers' own poles (a player's are left alone, and a goal's, which it would put back there).
          local to = b.type == "electric-pole" and b.name == POLE and engineers_own(b) and not ledger.of_goal(b.unit_number) and pole_bypass(e, b, avoid)
          if not to then return false, why end
          moves[#moves + 1] = {from = b.position, to = to}
          for _, p in ipairs(to) do avoid[#avoid + 1] = {{p.x - 0.5, p.y - 0.5}, {p.x + 0.5, p.y + 0.5}} end
        end
      end
    end
    s.pole_moves = #moves > 0 and moves or nil
    return true
  end
  -- (A plant sited anew, for want of room at the one before: it comes first.)
  local base = {}
  for _, pl in ipairs(s.plants and P.first_places(s.plant) or {}) do base[#base + 1] = {pl[1], pl[2].position, pl[2].direction} end
  if base[1] then base[#base + 1] = {POLE, snap(at(2, 3.5))} end
  base = missing(base)
  if #base > 0 then
    local ok, why = check(base)
    if ok then return base end
    return nil, why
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

-- The plant can't grow where it is (its room is full, or what stands in it isn't the engineers' to move), which nothing changes by itself:
-- another one by the water, with room to grow, on the same network (power_parts builds it). Said once. Nil, and why it waits.
local ANEW_RETRY, APART = 30 * 3600, 20
function P.plant_anew(rec, why)
  local s, e = state(rec), rec.entity
  local pumps = P.shore(rec)
  if not pumps then return nil, "more steam power: looking for a shore for the offshore pump" end
  s.pump_spots = nil
  s.plants = s.plants or {}
  local avoid, open = fluid_claims(rec), {}
  local old = {s.plant, table.unpack(s.plants)}
  for _, plant in ipairs(old) do avoid[#avoid + 1] = power.growth_area(plant) end
  for _, p in ipairs(pumps) do
    local clear = true
    for _, plant in ipairs(old) do clear = clear and util.distance(p.position, plant.offshore_pump.position) > APART end
    if clear then open[#open + 1] = p end
  end
  local spot = power.plant(e.surface, e.force, open, s.home or e.position, (unlocked(e.force, {"pipe"})), avoid)
  if not (spot and spot.room) or M.footprint_clash(rec, P.first_places(spot)) then
    if #s.plants == 0 then s.plants = nil end
    s.power_retry = game.tick + ANEW_RETRY
    ap_core.tell_once(rec, "plant_room", "The power plant can't grow: " .. why .. ". There's no room by the water near home for another one either.")
    return nil
  end
  spot.surface = e.surface.name
  table.insert(s.plants, 1, s.plant)
  s.plant = spot
  goals.bump(e.surface.name)
  ap_core.tell_once(rec, "plant_anew:" .. #s.plants, "The power plant can't grow: " .. why .. ". I build another one at " .. serpent.line(util.pos(spot.boiler.position)) .. ".")
  return nil
end

-- `limited`: what pollutes is held back (pollution.hold), so only steam engines are added (a boiler's second engine), no
-- boilers, which burn coal and pollute.
local function more_power(rec, w, load, limited)
  local s, e = state(rec), rec.entity
  if load < GROW_LOAD or game.tick < (s.power_retry or 0) or (s.fails.power or 0) >= MAX_FAILS or not (s.plant and s.plant.room) or not w.engine
      -- (Short for want of steam, not of engines: more engines wouldn't help.)
      or w.engine.status == defines.entity_status.no_input_fluid then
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
    -- (Another plant is boilers too: not while they are held back.)
    if not limited then return P.plant_anew(rec, tostring(why)) end
    s.power_retry = game.tick + util.RETRY_TICKS
    return nil
  end
  -- Our poles in the way move first: the new one goes up before the old one comes down, so nothing loses power.
  if s.pole_moves then
    local places = {}
    for _, m in ipairs(s.pole_moves) do
      for _, p in ipairs(m.to) do places[#places + 1] = {POLE, {position = p}} end
    end
    local action, waiting, steps = place_all(rec, w, places, nil, "moving a pole for the power plant", s.works)
    if not steps then return action, waiting end
    for _, m in ipairs(s.pole_moves) do steps[#steps + 1] = {action = "pick_up", x = m.from.x, y = m.from.y} end
    return {kind = "steps", args = {steps = steps}, describe = "moving a pole out of the power plant's way", fix = "power"}
  end
  local places, avoid = {}, {}
  for _, part in ipairs(parts) do
    local b = footprint(prototypes.item[part[1]].place_result.name, part[2], part[3] or NORTH)
    avoid[#avoid + 1] = geometry.box(b[1][1], b[1][2], b[2][1], b[2][2])
  end
  for _, k in ipairs(claims.keep_out(rec, {without_plant = true})) do avoid[#avoid + 1] = k end
  -- The step's first pole joins the network (the plant's own poles, or the line to the lab).
  for _, part in ipairs(parts) do
    if part[1] == POLE then
      local network = cells.network_poles(e, part[2])
      local line, item
      if network[1] then
        line, item = poles.way(e, poles.usable(e, rec), POLE, network[1].position, part[2], avoid, nil, true)
      end
      for _, p in ipairs(line or {}) do places[#places + 1] = {item, {position = p}} end
      break
    end
  end
  local boiler
  for _, part in ipairs(parts) do
    places[#places + 1] = {part[1], {position = part[2], direction = part[3]}}
    if part[1] == "boiler" then boiler = part[2] end
  end
  local fuel = boiler and goals.carried_fuel(prototypes.entity["boiler"], e, s.home, 20)
  if boiler and not fuel then return nil end
  local action, waiting, steps = place_all(rec, w, places, boiler and {{fuel, 20}} or nil, "more steam power", s.works)
  if not steps then return action, waiting end
  -- (A steps job holds 20: the way to a plant sited anew may take more, the rest follows.)
  local partial = #steps > 19
  while #steps > 19 do table.remove(steps) end
  if boiler and not partial then steps[#steps + 1] = {action = "insert", item = fuel, count = 20, x = boiler.x, y = boiler.y} end
  return {kind = "steps", args = {steps = steps}, describe = "adding to the power plant (power at " .. math.floor(load * 100) .. "%)",
    fix = "power", grow_power = not partial or nil, partial = partial}
end

local function upgrade(rec, w)
  local s, e = state(rec), rec.entity
  local recipe = handcraft.enabled_for(e.force, EDRILL)
  if not (recipe and recipe.enabled) or s.skipped.upgrade or #w.burner_pairs == 0 then return nil end
  local load = power_load(e, s.home or e.position)
  if not load then return nil end
  if load > MAX_LOAD then return nil, "electric drills: waiting for spare power (power at " .. math.floor(load * 100) .. "%)" end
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
      if not (plan and (ledger.stands_at(e.surface, e.force, EDRILL, plan.drill) or can_place(e.surface, e.force, EDRILL, plan.drill, SOUTH))) then
        plan = epair_spot(rec, w, pair)
        s.upgrades[unit] = plan
        if not plan and not s.upgrade_room_told then
          s.upgrade_room_told = true
          tell(rec, "There's no free ground with power for an electric drill to replace the burner one near " .. serpent.line(util.pos(pair.drill.position)) .. ".")
        end
      end
      if plan then
        local action, waiting, steps = epair_build(rec, w, plan, "electric drill on " .. pair.ore)
        if not steps then return action, waiting end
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

local BELT_DRILLS_PER_BOILER = 1

-- A spot for one more drill on `ore` onto a belt (`belts`: {position, direction 0-3}, in the order they flow),
-- nearest its start: beside a belt tile over the ore, else (with `extend`) beside the belt made up to that
-- many tiles longer, straight back from its start (it often starts at the ore's edge, with the field behind
-- it). {drill, dir, pole, line, belts (the new ones, furthest first)}, or nil. `removable`: the engineer's
-- things that count as clear (clear_way moves them first). (On M: this file is at Lua's limit of local names.)
function P.belt_drill_spot(e, belts, ore, room, extend, removable, rec)
  local surface, force = e.surface, e.force
  local proto = prototypes.entity[EDRILL]
  local v = proto.vector_to_place_result or {0, -2.3}
  local reach = poles.supply_of(POLE)
  if not belts[1] then return nil end
  local on_belt = {}
  for _, b in ipairs(belts) do on_belt[math.floor(b.position.x) .. "," .. math.floor(b.position.y)] = true end
  local tiles = {}
  for _, b in ipairs(belts) do tiles[#tiles + 1] = {position = b.position, direction = b.direction, new = 0} end
  local taken, emptied = rec and claims.keep_out(rec) or {}, rec and claims.emptied(rec) or {}
  for _, box in ipairs(emptied) do taken[#taken + 1] = box end
  local first = belts[1]
  local back = SIDES[(first.direction + 2) % 4]
  local added = {}
  for j = 1, extend or 0 do
    local p = {x = first.position.x + j * back[1], y = first.position.y + j * back[2]}
    if (room and overlaps(box_at(p, 0.5), room)) or not claims.free(taken, box_at(p, 0.5))
        or not can_place(surface, force, BELT, p, first.direction, removable) then break end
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
  local fed = poles.fed(goals.power_sources(surface, force, first.position))
  -- (A pole that's moved out of the way powers nothing.)
  local function powers(pole) return fed(pole) and not (removable and removable[pole.unit_number]) end
  local usable = poles.usable(e, rec)
  -- (The pole line keeps off what others hold; the plant's own strip it may cross.)
  local claimed = rec and claims.keep_out(rec, {without_plant = true}) or {}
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
        and (counts[ore] or 0) >= MIN_COAL and table_size(counts) == 1 and not (room and overlaps(drill_box, room)) and claims.free(taken, drill_box)
        -- (can_place allows a drill where one stands: it would only be turned.)
        and not ledger.stands_at(surface, e.force, EDRILL, c) and can_place(surface, force, EDRILL, c, dir, removable) and owner_clear(surface, force, c) then
        local body = geometry.footprint(proto, c, dir, 0)
        if poles.supplier(surface, force, body, powers) then return {drill = c, dir = dir, line = {}, belts = new_belts(b.new)} end
        for _, o in ipairs(offsets()) do
          if math.abs(o[1]) <= 3 and math.abs(o[2]) <= 3 then
            local p = {x = math.floor(c.x) + o[1] + 0.5, y = math.floor(c.y) + o[2] + 0.5}
            local pbox = box_at(p, 0.5)
            if not overlaps(pbox, drill_box) and poles.supplies(p, reach, body) and not on_belt[math.floor(p.x) .. "," .. math.floor(p.y)]
              and not (room and overlaps(pbox, room)) and claims.free(taken, pbox) and can_place(surface, force, POLE, p, NORTH) then
              local nearest = network[1]
              for _, pole in ipairs(network) do
                if util.distance(pole.position, p) < util.distance(nearest.position, p) then nearest = pole end
              end
              local line, item
              if nearest then
                -- (Off the drill's own ground and the belts it makes the line longer by.)
                local avoid = {drill_box, table.unpack(emptied)}
                avoid[#avoid + 1] = room
                for j = 1, b.new do table.insert(avoid, 2, box_at(added[j].position, 0.5)) end
                for _, k in ipairs(claimed) do avoid[#avoid + 1] = k end
                line, item = poles.way(e, usable, POLE, nearest.position, p, avoid)
              end
              if line then return {drill = c, dir = dir, pole = p, line = line, line_item = item, belts = new_belts(b.new)} end
            end
          end
        end
      end
    end
  end
end

-- `limited`: what pollutes is held back (pollution.hold), so no more drills (inserters still go in).
local function feed_boilers(rec, w, limited)
  local s, e = state(rec), rec.entity
  if not (w.count.coal_belt and s.plant and s.plant.room and s.coal_line) or (s.fails.feed_boilers or 0) >= MAX_FAILS then return nil end
  local places = {}
  -- Boiler rows the belt runs past without an inserter off it.
  local at = plant_frame(s.plant)
  for _, a in ipairs(s.plant.rows or {}) do
    for _, part in ipairs(boiler_feed(e, at, a, true)) do
      if not ledger.stands_at(e.surface, e.force, prototypes.item[part[1]].place_result.name, part[2], part[3])
          and not (s.works and ledger.removed_at(s.works, part[2])) then
        places[#places + 1] = {part[1], {position = part[2], direction = part[3]}}
      end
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
  if plan and plan.belts and ledger.stands_at(e.surface, e.force, EDRILL, plan.drill) then
    for i = #plan.belts, 1, -1 do table.insert(s.coal_line.belts, 1, plan.belts[i]) end
    plan.belts = nil
  end
  if #places == 0 and not limited and (w.belt_drills or 0) < wanted and game.tick >= (s.belt_drills_retry_at or 0) then
    if not (plan and (ledger.stands_at(e.surface, e.force, EDRILL, plan.drill) or can_place(e.surface, e.force, EDRILL, plan.drill, plan.dir, removable))) then
      plan = M.belt_drill_spot(e, s.coal_line.belts, "coal", s.plant.room, 12, removable, rec)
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
    for _, p in ipairs(plan.line) do places[#places + 1] = {plan.line_item or POLE, {position = p}} end
    if plan.pole then places[#places + 1] = {POLE, {position = plan.pole}} end
    places[#places + 1] = {EDRILL, {position = plan.drill, direction = plan.dir}}
    describe = (plan.belts and #plan.belts > 0 and "making the coal belt to the boilers longer over the coal, for another drill"
      or "adding an electric drill to the coal belt") .. " (" .. (w.belt_boilers or 0) .. " boilers on it)"
  end
  if #places == 0 then return nil end
  local action, waiting, steps = place_all(rec, w, places, nil, describe, s.works)
  if not steps then return action, waiting end
  if #steps == 0 then
    s.belt_drill = nil
    return nil
  end
  steps = M.clear_way(rec, steps, places)
  local got, got_why, busy = ap_place.gather(rec, w, steps, describe)
  if busy then return got, got_why end
  while #steps > 20 do table.remove(steps) end
  return {kind = "steps", args = {steps = steps}, describe = describe, fix = "feed_boilers"}
end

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
  local recipe = handcraft.enabled_for(e.force, EDRILL)
  if not reach.burns(reach.burner(prototypes.entity["boiler"]), "coal") then return nil end
  if not (recipe and recipe.enabled) or s.skipped.coal_mine or (s.fails.coal_mine or 0) >= MAX_FAILS or not w.engine then return nil end
  local boilers = power.own_boilers(rec, s.home or e.position, 256)
  -- Boilers the belt feeds and has drills enough for.
  local fed = math.min(w.belt_boilers or 0, math.floor((w.belt_drills or 0) / BELT_DRILLS_PER_BOILER))
  local wanted = math.min(MINE_DRILLS_PER_BOILER * math.max(boilers - fed, 0), MAX_MINE_DRILLS)
  if (w.mine_drills or 0) >= wanted then return nil end
  -- Next to the mine's last drill, else on the coal nearest home.
  local plan = s.mine_plan
  if not (plan and (ledger.stands_at(e.surface, e.force, EDRILL, plan.drill) or mine_fits(e.surface, e.force, plan.drill))) or ledger.stands_at(e.surface, e.force, EDRILL, plan.drill) then
    plan = nil
    local anchor = s.mine_anchor
    if not anchor then
      local bases = util.enemy_bases(e.surface, s.home or e.position, 256 + util.NEST_CLEARANCE)
      local coal = jobs.nearest(e.surface, {"coal"}, s.home or e.position, nil, 256, bases)
      if not coal then
        s.skipped.coal_mine = true
        ap_core.tell_once(rec, "coal_mine", "No coal within 256 tiles that's safe from nests: the boilers get coal from the loops only.")
        return nil
      end
      anchor = coal.position
    end
    local network = cells.network_poles(e, anchor)
    local usable = poles.usable(e, rec)
    local ax, ay = math.floor(anchor.x), math.floor(anchor.y)
    local avoid = claims.keep_out(rec)
    for _, box in ipairs(claims.emptied(rec)) do avoid[#avoid + 1] = box end
    local taken = claims.round(avoid, geometry.box_around(anchor, 26))
    local function unclaimed(p)
      local parts = mine_parts(p)
      return claims.free(taken, geometry.box_around(parts.drill, 1.5)) and claims.free(taken, geometry.box_around(parts.chest, 0.5))
        and claims.free(taken, geometry.box_around(parts.pole, 0.5))
    end
    for _, o in ipairs(offsets()) do
      local p = {x = ax + o[1] + 0.5, y = ay + o[2] + 0.5}
      if not s.skip[p.x .. "," .. p.y] and mine_fits(e.surface, e.force, p) and unclaimed(p) and owner_clear(e.surface, e.force, p) then
        local parts = mine_parts(p)
        local nearest = network[1]
        for _, pole in ipairs(network) do
          if util.distance(pole.position, parts.pole) < util.distance(nearest.position, parts.pole) then nearest = pole end
        end
        if nearest then
          -- (The way there stays off the ground the mine's own drill and chest are about to take.)
          local n = #avoid
          avoid[n + 1], avoid[n + 2] = geometry.box_around(parts.drill, 1.5), geometry.box_around(parts.chest, 0.5)
          parts.line, parts.line_item = poles.way(e, usable, POLE, nearest.position, parts.pole, avoid)
          avoid[n + 1], avoid[n + 2] = nil, nil
        end
        if parts.line then
          plan = parts
          break
        end
      end
    end
    if not plan then
      s.skipped.coal_mine = true
      ap_core.tell_once(rec, "coal_mine", "There's no room for electric drills on the coal near " .. serpent.line(util.pos(anchor)) .. " with power to them, off ground that's taken.")
      return nil
    end
    s.mine_plan, s.mine_anchor = plan, plan.drill
  end
  local places = {}
  for _, p in ipairs(plan.line) do places[#places + 1] = {plan.line_item or POLE, {position = p}} end
  places[#places + 1] = {POLE, {position = plan.pole}}
  places[#places + 1] = {EDRILL, {position = plan.drill, direction = SOUTH}}
  places[#places + 1] = {CHEST, {position = plan.chest}}
  local action, waiting, steps = place_all(rec, w, places, nil, "coal mine", s.works)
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

function P.init(facade) M = facade end
P.steam = steam
P.more_power = more_power
P.upgrade = upgrade
P.feed_boilers = feed_boilers
P.coal_mine = coal_mine
return P
