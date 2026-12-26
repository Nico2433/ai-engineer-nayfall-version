-- The lab on a pole and the red science line: lab_spot/powered_lab, science_spot, science_plan, science, more_science, feed_science.

local locate = require("scripts.core.where")
local steps_job = require("scripts.core.steps")
local pole_facts = require("scripts.knowledge.poles")
local util = require("scripts.core.util")
local ledger = require("scripts.production.parts")
local crafts_queue = require("scripts.job.crafts")
local power = require("scripts.knowledge.power")
local geometry = require("scripts.core.geometry")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_place = require("scripts.auto.autopilot_place")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_electric = require("scripts.auto.autopilot_electric")
local pole_rules = require("scripts.knowledge.poles")
local claims = require("scripts.production.claims")
local parts = require("scripts.production.parts")
local CHEST = ap_core.CHEST
local PACK = ap_core.PACK
local POLE = ap_core.POLE
local LAB = ap_core.LAB
local NORTH = ap_core.NORTH
local MAX_FAILS = ap_core.MAX_FAILS
local ASSEMBLER_LOW = ap_core.ASSEMBLER_LOW
local ASSEMBLER_FILL = ap_core.ASSEMBLER_FILL
local GEAR = ap_core.GEAR
local state = ap_core.state
local note = ap_core.note
local POWERED_LAB = ap_steps.POWERED_LAB
local SCIENCE = ap_steps.SCIENCE
local INSERTER = ap_steps.INSERTER
local ASSEMBLER = ap_steps.ASSEMBLER
local insert = ap_actions.insert
local route = ap_actions.route
local can_place = ap_layout.can_place
local offsets = ap_layout.offsets
local get_items = ap_acquire.get_items
local unlocked = ap_place.unlocked
local place_all = ap_place.place_all
local cleared = require("scripts.auto.autopilot_footprint").cleared
local overlaps = ap_claims.overlaps
local box_at = ap_claims.box_at
local rotate = ap_claims.rotate
local wire_reach = ap_claims.wire_reach
local SIDES = ap_claims.SIDES
local grow = ap_claims.grow
local keep_clear = ap_claims.keep_clear
local plan_changed = ap_claims.plan_changed
local FULL_LOAD = ap_electric.FULL_LOAD
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- A straight line of poles from the steam engine, along one of the map's axes, and a lab by the last pole,
-- beside the line and clear of the plant's room and the strip it grows into (`room` is both), with space
-- beside it for the science assemblers. Out to the sides of the way the plant grows first (toward home
-- first), then along it, and toward the water last.
local MAX_LAB_POLES = 12
local function lab_spot(e, engine, room, home, growth)
  local reach, wire = pole_facts.supply_of(POLE), wire_reach()
  local lab_half = prototypes.entity[LAB].collision_box.right_bottom.x
  local engine_box, keep = engine.bounding_box, grow(room, 1)
  local c = engine.position
  local hx, hy = home.x - c.x, home.y - c.y
  local function rank(v)
    if growth and v[1] == growth[1] and v[2] == growth[2] then return 1 end
    if growth and v[1] == -growth[1] and v[2] == -growth[2] then return 2 end
    return 0
  end
  local ways = {}
  for side = 0, 3 do ways[#ways + 1] = SIDES[side] end
  table.sort(ways, function(a, b)
    if rank(a) ~= rank(b) then return rank(a) < rank(b) end
    return a[1] * hx + a[2] * hy > b[1] * hx + b[2] * hy
  end)
  local function free(p, poles)
    local box = box_at(p, 0.5)
    for _, q in ipairs(poles) do
      if overlaps(box, box_at(q, 0.5)) then return false end
    end
    return can_place(e.surface, e.force, POLE, p, NORTH)
  end
  local function lab_by(pole, poles)
    for lx = -4, 4 do
      for ly = -4, 4 do
        local lab = {x = pole.x + lx, y = pole.y + ly}
        local box = box_at(lab, lab_half)
        local clear = pole_rules.supplies(pole, reach, box) and not overlaps(box, keep) and not overlaps(box, engine_box)
        for _, q in ipairs(poles) do
          if overlaps(box, box_at(q, 0.5)) then clear = false end
        end
        if clear and can_place(e.surface, e.force, LAB, lab, NORTH) then return lab end
      end
    end
  end
  for _, way in ipairs(ways) do
    -- The first pole powers the engine, as far along the way as it can be.
    local first, best
    local cx, cy = math.floor(c.x), math.floor(c.y)
    for _, o in ipairs(offsets()) do
      if math.abs(o[1]) <= 6 and math.abs(o[2]) <= 6 then
        local p = {x = cx + o[1] + 0.5, y = cy + o[2] + 0.5}
        local along = (p.x - c.x) * way[1] + (p.y - c.y) * way[2]
        if (not best or along > best) and pole_rules.supplies(p, reach, engine_box) and free(p, {}) then first, best = p, along end
      end
    end
    local poles = {first}
    while first and #poles <= MAX_LAB_POLES do
      local last = poles[#poles]
      local lab = lab_by(last, poles)
      if lab then return poles, lab end
      -- The next pole a wire's length on, or as near that as there's room for, keeping in line.
      local tx, ty = last.x + (wire - 0.5) * way[1], last.y + (wire - 0.5) * way[2]
      local next_pole, next_d
      for dx = -2, 2 do
        for dy = -2, 2 do
          local p = {x = math.floor(tx) + dx + 0.5, y = math.floor(ty) + dy + 0.5}
          local off = math.abs((p.x - poles[1].x) * way[2] - (p.y - poles[1].y) * way[1])
          local d = util.distance(p, {x = tx, y = ty}) + 10 * off
          if util.distance(p, last) <= wire and util.distance(p, last) > 2 and (not next_d or d < next_d) and free(p, poles) then
            next_pole, next_d = p, d
          end
        end
      end
      if not next_pole then break end
      poles[#poles + 1] = next_pole
    end
  end
end

-- How far from home a power network is looked for, and how many of its poles are tried for a spot.
local GRID_REACH, GRID_POLES = 128, 40
local GRID_LOOK = 1 -- of them a decision: on built-up ground it takes some 600 questions whether a lab fits
-- Whether the network of `pole` can take a lab: what draws from it got its power last tick and its engines, if any, aren't at
-- full load. With nothing drawing, something has to be producing; nil for a bare line of poles. (Not by the machines' status:
-- an idle lab on a dead network says it has no research, not that it has no power.)
local function serves(pole, interfaces)
  local load = power.pole_load(pole, interfaces)
  if not load then return nil end
  return load < FULL_LOAD
end

-- A lab on the force's power where the engineer has no engine of its own: under a standing pole, else beside one new pole
-- within wire reach, on a network that can take it (serves). Returns the new poles and the lab's spot, or nil, why and whether
-- that is final (else it goes on from there next time: `lab_look`, how many poles were tried).
local function grid_lab_spot(rec, taken, name)
  local e, s = rec.entity, state(rec)
  local home = locate.home(rec)
  local poles = e.surface.find_entities_filtered{type = "electric-pole", force = e.force, position = home, radius = GRID_REACH}
  -- (Each asked where it stands once: a big base has thousands, and a sort compares each some twenty times.)
  for i, pole in ipairs(poles) do poles[i] = {entity = pole, d = util.distance(pole.position, home), id = pole.unit_number} end
  table.sort(poles, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    return a.id < b.id
  end)
  local proto = prototypes.entity[name]
  local half = proto.collision_box.right_bottom.x
  -- (A lab an odd number of tiles wide stands on a tile's middle, an even one on a corner.)
  local shift = proto.tile_width % 2 == 1 and 0.5 or 0
  local reach, wire = pole_facts.supply_of(POLE), wire_reach()
  local function clear(box)
    for _, t in ipairs(taken) do
      if overlaps(box, t) then return false end
    end
    return true
  end
  -- A spot for the lab under the pole at `at` supplying `supply` tiles round it (`new`: the pole about to be placed there).
  -- (The same spots come up for every pole beside each other, 18,000 times a standing pole: whether a lab fits is asked once of each.)
  local fits = {}
  local function lab_under(at, supply, new)
    local ax, ay = math.floor(at.x), math.floor(at.y)
    for x = ax - 4, ax + 4 do
      local column = fits[x]
      if not column then column = {} fits[x] = column end
      for y = ay - 4, ay + 4 do
        if column[y] ~= false then
          local lab = {x = x + shift, y = y + shift}
          local box = box_at(lab, half)
          if column[y] == nil then column[y] = clear(box) and can_place(e.surface, e.force, name, lab, NORTH) or false end
          if column[y] and pole_rules.supplies(at, supply, box) and not (new and overlaps(box, box_at(new, 0.5))) then return lab end
        end
      end
    end
  end
  local short, tried, verdicts = nil, 0, {}
  local from = s.lab_look or 0
  s.lab_look = nil
  local interfaces = power.interfaces(e.surface, e.force, home)
  for _, at in ipairs(poles) do
    local pole = at.entity
    local id = pole.electric_network_id
    if verdicts[id] == nil then verdicts[id] = {serves(pole, interfaces)} end
    local ok = verdicts[id][1]
    if ok and tried < from then
      tried = tried + 1
    elseif ok then
      if tried >= from + GRID_LOOK then
        s.lab_look = tried
        return nil, "looking for a clear spot for a lab by the power poles", false
      end
      tried = tried + 1
      local lab = lab_under(pole.position, pole_facts.supply_of(pole.name, pole.quality))
      if lab then return {}, lab end
      for _, o in ipairs(offsets()) do
        local q = {x = math.floor(pole.position.x) + o[1] + 0.5, y = math.floor(pole.position.y) + o[2] + 0.5}
        if math.abs(o[1]) <= 7 and math.abs(o[2]) <= 7 and util.distance(q, pole.position) <= wire then
          -- (The lab first: with no room for one, whether the pole fits needn't be asked.)
          local at = lab_under(q, reach, q)
          if at and clear(box_at(q, 0.5)) and can_place(e.surface, e.force, POLE, q, NORTH) then return {q}, at end
        end
      end
      if tried >= GRID_POLES then break end
    elseif ok == false then
      short = short or pole.position
    end
  end
  if tried > 0 then return nil, "there's no room for a lab by the power poles near home", true end
  if short then return nil, "the power network at " .. geometry.short_text(short) .. " has no spare power: more engines or fuel would give it", true end
  return nil, "there's no electric network of ours within " .. GRID_REACH .. " tiles of home: a power plant there would give one", true
end

function P.lab_places(spot)
  local places = {}
  for _, p in ipairs(spot.poles) do places[#places + 1] = {POLE, {position = p}} end
  local item = spot.name and prototypes.entity[spot.name].items_to_place_this[1].name
  places[#places + 1] = {item or LAB, {position = spot.lab}}
  return places
end

-- A lab `name` on power: the plain one, or another electric lab, which goes by a powered pole, never beside the engine.
local function lab_on_power(rec, w, name)
  local s, e = state(rec), rec.entity
  local ok, missing = unlocked(e.force, {prototypes.entity[name].items_to_place_this[1].name, POLE})
  if not ok then return M.unlock.waits(rec, w, "lab", missing, M.H) end
  -- Planned once (kept while half built), like the power plant.
  local spot = s.lab_spot
  if not (spot and (spot.name or LAB) == name
      and (ledger.stands_at(e.surface, e.force, name, spot.lab) or can_place(e.surface, e.force, name, spot.lab, NORTH))) then
    local poles, lab
    if w.engine and name == LAB then
      poles, lab = lab_spot(e, w.engine, keep_clear(s, w.engine), s.home, power.growth_dir(s.plant))
      if not poles then return nil, "there's no room for a lab outside the power plant's area", true end
    else
      local taken = goals.areas_on(e.surface.name, true)
      for _, box in ipairs(claims.keep_out(rec)) do taken[#taken + 1] = box end
      local final
      poles, lab, final = grid_lab_spot(rec, taken, name)
      if not poles then return nil, lab, final end
    end
    spot = {poles = poles, lab = lab, name = name ~= LAB and name or nil}
    s.lab_spot = spot
  end
  local places = P.lab_places(spot)
  local action, waiting, steps = place_all(rec, w, places, nil, POWERED_LAB.label, s.works)
  if not steps then return action, waiting end
  if #steps == 0 then
    if steps.out then return nil, steps.out end
    s.lab_spot = nil
    return nil, "the lab and its poles are placed but the lab has no power", true
  end
  local stuck
  steps, waiting, stuck = cleared(rec, steps, places, POWERED_LAB.count)
  if not steps then
    s.lab_spot = nil
    return nil, "lab: planned again (" .. waiting .. ")", stuck
  end
  local got, got_why, busy = ap_place.gather(rec, w, steps, POWERED_LAB.label)
  if busy then return got, got_why end
  return {kind = "steps", describe = "building a " .. POWERED_LAB.label, goal = POWERED_LAB, args = {steps = steps}}
end

-- The direction an inserter faces to drop toward `u` (a unit vector).
local function inserter_toward(u)
  local drop = prototypes.entity[INSERTER].inserter_drop_position
  for d = 0, 3 do
    local dx, dy = rotate(drop, d)
    if dx * u[1] + dy * u[2] > 0.5 then return d end
  end
end

-- Red science made from plates (the owner's layout), on one side of the lab outside the power plant's
-- room. A unit is, in a line out from a lab: an inserter into it, a science assembler 4 tiles from its
-- center, an inserter into that from a chest of copper plates. Units stand side by side 8 tiles apart (a
-- lab each), with a gear assembler in each other gap between them, its own inserter from a chest of iron
-- plates, and inserters passing gears to the science assemblers either side; the first unit's gear
-- assembler is beside it. Poles in the gaps, either side of the inserters there, power it all; the first is
-- within wire reach of a pole already there, or of one more pole placed between. Places past the first
-- unit are `extra` (built later, by more_science). Science already by the lab (an older save's) keeps its
-- side; what's already in place counts as fitting, so the rest is added around it.
local SCIENCE_UNITS = 3
local function science_spot(e, lab, poles, room, built, units, claims)
  local wire = wire_reach()
  local L = lab.position
  local sides = {}
  if built and util.distance(built.position, L) < 4.5 then
    local dx, dy = built.position.x - L.x, built.position.y - L.y
    sides[1] = math.abs(dx) >= math.abs(dy) and {dx > 0 and 1 or -1, 0} or {0, dy > 0 and 1 or -1}
  else
    for side = 0, 3 do sides[#sides + 1] = SIDES[side] end
  end
  local function at(p, v, n) return {x = p.x + n * v[1], y = p.y + n * v[2]} end
  local function wired(p)
    for _, pole in ipairs(poles) do
      if pole.valid and util.distance(p, pole.position) <= wire then return true end
    end
  end
  local blocked
  for _, v in ipairs(sides) do
    local back = {-v[1], -v[2]}
    local asm = at(L, v, 4)
    -- The side a gear assembler already stands on first.
    local perps = {{v[2], -v[1]}, {-v[2], v[1]}}
    if parts.stands_at(e.surface, e.force, ASSEMBLER, at(asm, perps[2], 4)) then perps = {perps[2], perps[1]} end
    for _, p in ipairs(perps) do
      local places = {}
      local function put(item, where, extra) places[#places + 1] = {item, where, extra = extra or nil} end
      local back_p = {-p[1], -p[2]}
      for g = 2, 8 * (units - 1) + 2, 4 do
        if g == 2 or g < 8 * (units - 1) then
          put(POLE, {position = at(at(asm, p, g), back, 1)}, g > 2)
          put(POLE, {position = at(at(asm, p, g), v, 1)}, g > 2)
        end
      end
      for k = 0, units - 1 do
        local a, l = at(asm, p, 8 * k), at(L, p, 8 * k)
        if k > 0 then put(LAB, {position = l}, true) end
        put(ASSEMBLER, {position = a, recipe = PACK}, k > 0)
        put(INSERTER, {position = at(l, v, 2), direction = inserter_toward(back)}, k > 0)
        put(INSERTER, {position = at(a, v, 2), direction = inserter_toward(back)}, k > 0)
        put(CHEST, {position = at(a, v, 3)}, k > 0)
      end
      -- Gear assembler j stands between science assemblers j and j + 1, passing gears to both.
      for j = 0, math.max(0, units - 2) do
        local gear = at(asm, p, 8 * j + 4)
        put(ASSEMBLER, {position = gear, recipe = GEAR}, j > 0)
        put(INSERTER, {position = at(gear, v, 2), direction = inserter_toward(back)}, j > 0)
        put(CHEST, {position = at(gear, v, 3)}, j > 0)
        put(INSERTER, {position = at(gear, back_p, 2), direction = inserter_toward(back_p)}, j > 0)
        if j + 1 < units then put(INSERTER, {position = at(gear, p, 2), direction = inserter_toward(p)}, true) end
      end
      local fits = true
      for _, pl in ipairs(places) do
        local name, where = pl[1], pl[2]
        local half = (name == ASSEMBLER or name == LAB) and 1.5 or 0.5
        local in_room = room and overlaps(box_at(where.position, half), room)
        -- (Everything else claimed on the surface: goals' areas and other engineers' plant room, science, ore plan and bus.)
        local claimed
        for _, c in ipairs(claims or {}) do
          if overlaps(box_at(where.position, half), c) then claimed = true break end
        end
        in_room = in_room or claimed
        if in_room or not (ledger.stands_at(e.surface, e.force, name, where.position)
            or can_place(e.surface, e.force, name, where.position, where.direction or NORTH)) then
          fits = false
          blocked = blocked or (name .. " at " .. serpent.line(util.pos(where.position)) .. (in_room and " would be in the power plant's room" or " is blocked"))
          break
        end
      end
      if fits then
        local first = places[1][2].position
        if ledger.stands_at(e.surface, e.force, POLE, first) or wired(first) then return {places = places, units = units} end
        -- One more pole to reach the network.
        for _, o in ipairs(offsets()) do
          if math.abs(o[1]) <= 6 and math.abs(o[2]) <= 6 then
            local q = {x = math.floor(first.x) + o[1] + 0.5, y = math.floor(first.y) + o[2] + 0.5}
            local free = util.distance(q, first) <= wire and wired(q) and can_place(e.surface, e.force, POLE, q, NORTH)
            -- (The pole is part of the footprint too: it keeps out of every claim.)
            for _, c in ipairs(free and claims or {}) do
              if overlaps(box_at(q, 0.5), c) then free = false break end
            end
            for _, pl in ipairs(free and places or {}) do
              local half = (pl[1] == ASSEMBLER or pl[1] == LAB) and 1.5 or 0.5
              if overlaps(box_at(q, 0.5), box_at(pl[2].position, half)) then free = false end
            end
            if free then
              table.insert(places, 1, {POLE, {position = q}})
              return {places = places, units = units}
            end
          end
        end
        blocked = blocked or "no pole reaches it from the network"
      end
    end
  end
  return nil, blocked
end

-- The science layout by the first lab: planned once for SCIENCE_UNITS units, else just one.
local function science_plan(rec, w)
  local s, e = state(rec), rec.entity
  local lab = w.labs[1]
  local spot = s.science_spot
  if spot and spot.lab == lab.unit_number and spot.places and spot.units then return spot end
  local room = w.engine and keep_clear(s, w.engine)
  local why
  -- (Not the engineer's own plans: the unit being planned again stands on its own old ground.)
  local taken = claims.keep_out(rec, {without_plan = true, without_plant = true})
  spot, why = science_spot(e, lab, w.poles, room, w.assembler, SCIENCE_UNITS, taken)
  if not spot then
    note(rec, "red science: no room by the lab for " .. SCIENCE_UNITS .. " units (" .. tostring(why) .. "), planning one")
    spot = science_spot(e, lab, w.poles, room, w.assembler, 1, taken)
  end
  if not spot then return nil end
  spot.lab = lab.unit_number
  spot.surface = e.surface.name -- (a plan belongs to the surface it was made on, whatever becomes of the body)
  s.science_spot = spot
  plan_changed(rec)
  return spot
end

-- Red science on power: the first unit's science and gear assemblers, their inserters and chests
-- (science_spot). Goal is SCIENCE (the science assembler feeding the lab) or SCIENCE_GEARS (the gear
-- assembler feeding it, for a save from before that was part of it); one build does both.
local function science(rec, w, goal)
  local s, e = state(rec), rec.entity
  goal = goal or SCIENCE
  local ok, missing = unlocked(e.force, {ASSEMBLER, INSERTER, POLE, CHEST})
  if not ok then return M.unlock.waits(rec, w, "science assembler", missing, M.H) end
  local spot = science_plan(rec, w)
  if not spot then
    return nil, "there's no room by the lab for the science and gear assemblers with their inserters, chests and poles", true
  end
  local places = {}
  for _, pl in ipairs(spot.places) do
    if not pl.extra then places[#places + 1] = pl end
  end
  local action, waiting, steps = place_all(rec, w, places, nil, goal.label, s.works)
  if not steps then return action, waiting end
  if #steps == 0 then
    if steps.out then return nil, steps.out, true end
    s.science_spot = nil
    plan_changed(rec)
    return nil, "the science assemblers are placed but don't feed the lab", true
  end
  local stuck
  steps, waiting, stuck = cleared(rec, steps, places, goal.count)
  if not steps then
    s.science_spot = nil
    plan_changed(rec)
    return nil, "red science: planned again (" .. waiting .. ")", stuck
  end
  local got, got_why, busy = ap_place.gather(rec, w, steps, goal.label)
  if busy then return got, got_why end
  return {kind = "steps", describe = "building a " .. goal.label, goal = goal, args = {steps = steps}}
end

-- Once the starting base is up: the rest of the science units (three times the red science, with a lab
-- each to use it).
local function more_science(rec, w)
  local s, e = state(rec), rec.entity
  -- (Not once the ore lines are planned: the main bus's red science, fed by belt, takes over.)
  if s.skipped.more_science or s.ore_plan or (s.fails.more_science or 0) >= MAX_FAILS or not w.count.science_gears or #w.labs == 0 then return nil end
  local spot = science_plan(rec, w)
  -- Planned again (twice at most) when it was one unit (three may fit by now, around what's built) or
  -- something has since taken one of its spots.
  local stale = spot and spot.units <= 1
  for _, pl in ipairs(spot and not stale and spot.places or {}) do
    local name, at = prototypes.item[pl[1]].place_result.name, pl[2]
    if not (ledger.stands_at(e.surface, e.force, name, at.position) or can_place(e.surface, e.force, name, at.position, at.direction or NORTH)) then
      stale = true
      break
    end
  end
  if stale and (s.science_replans or 0) < 2 then
    s.science_replans = (s.science_replans or 0) + 1
    s.science_spot = nil
    plan_changed(rec)
    spot = science_plan(rec, w)
  end
  if not spot or spot.units <= 1 or (w.count.science_units or 0) >= spot.units then return nil end
  local action, waiting, steps = place_all(rec, w, spot.places, nil, "more red science", s.works)
  if not steps then return action, waiting end
  if #steps == 0 then
    s.skipped.more_science = true
    return nil
  end
  local partial = steps_job.cap(steps)
  return {kind = "steps", args = {steps = steps}, describe = "adding red science assemblers and labs (three times the science)",
    fix = "more_science", partial = partial}
end

-- Keeps red science supplied: copper plates into each science assembler's chest and iron plates into each
-- gear assembler's (straight into the assemblers when they have no chest, and gears by hand when there's
-- no gear assembler).
local CHEST_LOW, CHEST_FILL = 20, 100
local function feed_science(rec, w)
  -- (Not once a goal makes the pack and has some to carry to the labs: carrying is cheaper than making more.)
  local goal = M.goal_making(rec, PACK)
  if goal and goals.built_up(goal) and #cells.holding(rec, PACK) > 0 then return nil end
  local function fill(entity, inventory, item, low, full)
    return {entity = entity, inv = entity.get_inventory(inventory), item = item, low = low, full = full}
  end
  local asm_in = defines.inventory.crafter_input
  local fills, seen = {}, {}
  local units = #w.science > 0 and w.science or {{asm = w.assembler}}
  for _, unit in ipairs(units) do
    if unit.chest then fills[#fills + 1] = fill(unit.chest, defines.inventory.chest, "copper-plate", CHEST_LOW, CHEST_FILL)
    else fills[#fills + 1] = fill(unit.asm, asm_in, "copper-plate", ASSEMBLER_LOW, ASSEMBLER_FILL) end
    if unit.gear then
      if not seen[unit.gear.unit_number] then
        seen[unit.gear.unit_number] = true
        if unit.gear_chest then fills[#fills + 1] = fill(unit.gear_chest, defines.inventory.chest, "iron-plate", CHEST_LOW, CHEST_FILL)
        else fills[#fills + 1] = fill(unit.gear, asm_in, "iron-plate", ASSEMBLER_LOW, ASSEMBLER_FILL) end
      end
    else
      fills[#fills + 1] = fill(unit.asm, asm_in, GEAR, ASSEMBLER_LOW, ASSEMBLER_FILL)
    end
  end
  local todo, list, used = {}, {}, {}
  for _, f in ipairs(fills) do
    local n = f.inv.get_item_count(f.item)
    if n < f.low then
      local want, have = f.full - n, crafts_queue.free(rec, f.item) - (used[f.item] or 0)
      if have >= math.min(want, 5) then
        local give = math.min(have, want)
        todo[#todo + 1] = insert(f.entity, f.item, give)
        used[f.item] = (used[f.item] or 0) + give
      else
        list[#list + 1] = {f.item, want}
      end
    end
  end
  if #todo > 0 then return route(rec, todo, "filling the science assembler") end
  if #list > 0 then
    local action, waiting, busy = get_items(rec, w, list, "science assembler")
    if busy then return action, waiting end
  end
end

function P.init(facade) M = facade end
P.lab_on_power = lab_on_power
-- The build order's step (called with the step's goal too, which is no lab's name).
P.powered_lab = function(rec, w) return lab_on_power(rec, w, LAB) end
P.inserter_toward = inserter_toward
P.science = science
P.more_science = more_science
P.feed_science = feed_science
return P
