-- Growing the smelting area with demand (the owner's stage 4: "expansion needs to be as easy as
-- possible"). Every EVERY ticks each column's furnaces are looked at (M.smelting_sample); over SAMPLES of
-- those, a column busy nearly all the time with nothing backing up (its plates taken as fast as they're
-- made) gets two more furnaces: the layout laid out again two longer, into its growth rows, and what's
-- new built. A column short of ore gets another drill. Each field keeps the drills its column needs (and
-- coal enough for every furnace), its line made longer upstream two drills at a time (a pole each and
-- four more belts), or a side belt with drills run into it where the ore goes on beside it; drills on ore that ran out come out. Plans from before don't grow (no `layout`).
-- Part of autopilot_ore_lines (which puts smelting_sample and grow_smelting on its own table).
local locate = require("scripts.core.where")
local steps_job = require("scripts.core.steps")
local geometry = require("scripts.core.geometry")
local rates = require("scripts.core.rates")
local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local belts = require("scripts.knowledge.belts")
local bus = require("scripts.production.bus")
local cells = require("scripts.production.cells")
local claims = require("scripts.production.claims")
local parts = require("scripts.knowledge.parts")
local poles = require("scripts.knowledge.poles")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_place = require("scripts.auto.autopilot_place")
local ap_claims = require("scripts.auto.autopilot_claims")
local job_ground = require("scripts.job.ground")
local plan_changed = ap_claims.plan_changed
local ap_electric = require("scripts.auto.autopilot_electric")
local by_type = require("scripts.core.built")
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local POLE = ap_core.POLE
local NORTH = ap_core.NORTH
local MAX_FAILS = ap_core.MAX_FAILS
local state = ap_core.state
local tell = ap_core.tell
local EDRILL = ap_steps.EDRILL
local BELT = ap_steps.BELT
local ore_under = ap_survey.ore_under
local key_of = ap_survey.key_of
local xy = ap_actions.xy
local can_place = ap_layout.can_place
local place_all = ap_place.place_all
local rotate = ap_claims.rotate
local SIDES = ap_claims.SIDES
local power_load = ap_electric.power_load
local MAX_LOAD = ap_electric.MAX_LOAD
local ap_belts = require("scripts.auto.autopilot_belts")
local ap_footprint = require("scripts.auto.autopilot_footprint")
local dir_index = ap_belts.dir_index
local ap_fields = require("scripts.auto.autopilot_fields")
local edrill_fits = ap_fields.edrill_fits
local smelter_layout = ap_fields.smelter_layout
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)
local LINE_COAL_DRILLS

function P.init(facade, constants) M, LINE_COAL_DRILLS = facade, constants.LINE_COAL_DRILLS end

local EVERY, SAMPLES = 600, 30 -- every 10 seconds, decided over 5 minutes
local BUSY, STARVED, BACKED_UP = 0.85, 0.3, 0.1
local FIELD_RETRY = util.RETRY_TICKS
local BRANCH, BRANCH_TRIES = 24, 8 -- how far beside a line ore counts for a side belt, and the rows tried
local S = defines.entity_status
local ORES = {"iron-ore", "copper-ore"}

-- The column (by its ore) a smelting area furnace at p is in.
local function column_of(plan, p)
  local a, b = "iron-ore", "copper-ore"
  if plan.layout.flip then a, b = b, a end
  return bus.where(plan.frame, p) < (plan.frame.hook or 16) and a or b
end

-- Per second: ore a drill mines, plates a furnace makes, coal a furnace burns.
local function drill_rate(ore, force)
  return rates.drill(prototypes.entity[EDRILL], prototypes.entity[ore], ore, force.mining_drill_productivity_bonus)
end
local function plate_rate(ore)
  local plate = ore == "iron-ore" and "iron-plate" or "copper-plate"
  return prototypes.entity[FURNACE].get_crafting_speed() / prototypes.recipe[plate].energy
end
local function coal_rate()
  return rates.burner_watts(prototypes.entity[FURNACE]) / prototypes.item.coal.fuel_value
end

-- The drills a field needs for its column (coal: for every furnace, with half again to spare). (A
-- column has its furnaces in pairs: 3 is 4.)
local function needed(plan, ore, force)
  local L = plan.layout
  local function built(n) return 2 * math.ceil(n / 2) end
  if ore == "coal" then
    return math.max(LINE_COAL_DRILLS, math.ceil(1.5 * (built(L.n_iron) + built(L.n_copper)) * coal_rate() / drill_rate("coal", force)))
  end
  return math.ceil(built(ore == "iron-ore" and L.n_iron or L.n_copper) * plate_rate(ore) / drill_rate(ore, force))
end

-- The ore lines' drills still mining, by ore, and those whose ore ran out.
local function line_drills(rec, plan)
  local have, dry = {}, {}
  for _, d in pairs(by_type.of(rec, "mining-drill")) do
    if d.valid and d.name == EDRILL and plan.parts[key_of(d.position)] == EDRILL then
      if d.status == S.no_minable_resources then
        dry[#dry + 1] = d
      else
        local ore = ore_under(d)
        if ore then have[ore] = (have[ore] or 0) + 1 end
      end
    end
  end
  return have, dry
end

-- The belt a field's drills feed, from the line's start (from a drill, if that belt is gone), followed downstream through underground belts to the first splitter
-- (the trunk): each plain belt's {position, direction 0-3}, for drills beside it where it still runs over
-- the ore (a field at the ore's edge, its route leaving across the rest of it).
local function line_belts(rec, plan, ore)
  local line = plan.fields and plan.fields[ore]
  local t = line and (line.fwd > 0 and 4 * line.kmin - 1 or 4 * line.kmax + 1)
  local b = line and util.standing_type(rec.entity.surface, rec.entity.force, "transport-belt", {line.bx + t * line.along[1] + 0.5, line.by + t * line.along[2] + 0.5}, 0.3)
  for _, d in pairs(b and {} or by_type.of(rec, "mining-drill")) do
    if d.valid and d.name == EDRILL and plan.parts[key_of(d.position)] == EDRILL and ore_under(d) == ore then
      b = util.standing_type(d.surface, nil, "transport-belt", d.drop_position, 0.3)
      if b then break end
    end
  end
  local out = {}
  -- (One way on, to the first splitter, no more than 200 belts.)
  belts.walk(b, function(x) return {belts.ahead(x)[1]} end, function(x) return x.type ~= "splitter" end, function(x)
    if x.type == "transport-belt" then out[#out + 1] = {position = x.position, direction = x.direction / 4} end
  end, nil, 200)
  return out
end

P.line_belts = line_belts -- (test belts)

-- Whose ground a growth keeps off: everything claimed but the smelting area's own plan, which it is part of.
local function ground(rec)
  local s = state(rec)
  local taken = claims.keep_out(rec, {without_plan = true})
  for _, box in ipairs(claims.planned({science_spot = s.science_spot, coal_line = s.coal_line, skipped = s.skipped}, true,
      rec.entity.surface.name)) do
    taken[#taken + 1] = box
  end
  return taken
end

local function unclaimed(taken, item, position, direction)
  return claims.free(taken, claims.place_box({item, {position = position, direction = direction}}))
end

-- A field's line one step longer upstream (where its belt starts): a drill either side that fits, each
-- with its pole, and the four belts past them. The places and the step, or nil. `rec`: a small pole of the engineer's on those
-- belt tiles doesn't stop it (the job moves it); third then, a pole that does, as words.
local function field_more(e, line, ore, taken, rec)
  local k = line.fwd > 0 and line.kmin - 1 or line.kmax + 1
  local al, ac = line.along, line.across
  local function at(t, side) return {x = line.bx + t * al[1] + side * ac[1] + 0.5, y = line.by + t * al[2] + side * ac[2] + 0.5} end
  local v = prototypes.entity[EDRILL].vector_to_place_result or {0, -2.3}
  local front = at(4 * k, 0)
  local places = {}
  for _, sgn in ipairs({-1, 1}) do
    local c = at(4 * k, 2 * sgn)
    local dir = dir_index({-sgn * ac[1], -sgn * ac[2]})
    local vx, vy = rotate(v, dir)
    local pole = {x = c.x + 2 * al[1], y = c.y + 2 * al[2]}
    if math.floor(c.x + vx) == math.floor(front.x) and math.floor(c.y + vy) == math.floor(front.y)
        -- (can_place allows a drill where one stands: it would only be turned.)
        and not util.standing(e.surface, e.force, EDRILL, c) and edrill_fits(e, ore, c, dir) and can_place(e.surface, e.force, POLE, pole, NORTH)
        and unclaimed(taken, EDRILL, c, dir) and unclaimed(taken, POLE, pole) then
      places[#places + 1] = {POLE, {position = pole}}
      places[#places + 1] = {EDRILL, {position = c, direction = dir}}
    end
  end
  if #places == 0 then return nil end
  local dir = dir_index({line.fwd * al[1], line.fwd * al[2]})
  local t0 = line.fwd > 0 and 4 * k - 1 or 4 * k + 1
  for i = 0, 3 do
    local p = at(t0 + line.fwd * i, 0)
    if not unclaimed(taken, BELT, p, dir) then return nil end
    if not can_place(e.surface, e.force, BELT, p, dir) then
      local answer = ap_footprint.ground(rec or {entity = e}, {BELT, p, dir})
      if answer.no then
        if not rec or #answer.things == 0 then return nil end
        for _, t in ipairs(answer.things) do
          local x = t.entity
          if not (x.name == POLE and job_ground.movable(rec, x)) then
            return nil, nil, x.type == "electric-pole" and "a " .. x.name .. " at " .. serpent.line(util.pos(x.position)) or nil
          end
        end
      end
    end
    places[#places + 1] = {BELT, {position = p, direction = dir}}
  end
  return places, k
end

-- Where a line and the places beside it are full or mined out while the ore goes on to its side (a line along the field's edge): a side belt
-- straight out over the most ore, running into one of the line's belts, with its first drills. field_more makes it longer like the line.
-- One row a call, `at` {i: the last one looked at, n: how many were open}. Its places and its line, or nil and `at` to go on from (nil: no more).
local function field_branch(rec, plan, ore, at)
  local e = rec.entity
  local surface, force = e.surface, e.force
  -- The box beside belt tile `p` from `a` to `b` tiles out, `half` wide either side.
  local function strip(p, out, a, b, half)
    local x1, x2 = p.x + out[1] * a, p.x + out[1] * b
    local y1, y2 = p.y + out[2] * a, p.y + out[2] * b
    local hx, hy = out[1] == 0 and half or 0.5, out[2] == 0 and half or 0.5
    return geometry.box(math.min(x1, x2) - hx, math.min(y1, y2) - hy, math.max(x1, x2) + hx, math.max(y1, y2) + hy)
  end
  local rows = {}
  for _, b in ipairs(line_belts(rec, plan, ore)) do
    for _, turn in ipairs({1, 3}) do
      local out = SIDES[(b.direction + turn) % 4]
      local n = surface.count_entities_filtered{name = ore, area = strip(b.position, out, 1, BRANCH, 4)}
      if n > 0 then rows[#rows + 1] = {p = b.position, out = out, n = n, i = #rows} end
    end
  end
  table.sort(rows, function(a, b) if a.n ~= b.n then return a.n > b.n end return a.i < b.i end)
  local kept = ground(rec)
  for i = at.i + 1, at.n < BRANCH_TRIES and #rows or 0 do
    local p, out = rows[i].p, rows[i].out
    local dir = dir_index({-out[1], -out[2]})
    -- (Another belt there would be turned.)
    local function free(j)
      local q = {x = p.x + j * out[1], y = p.y + j * out[2]}
      return surface.count_entities_filtered{position = q, radius = 0.3, type = {"transport-belt", "underground-belt", "splitter"}, limit = 1} == 0
        and can_place(surface, force, BELT, q, dir)
    end
    -- (Most rows are shut by the line's own drills and poles.)
    if free(1) and free(2) then
      -- (From 3 tiles out: the first drills clear of the line's belt.)
      for g = 3, BRANCH - 4 do
        if not (free(g) and free(g + 1)) then break end
        local line = {bx = math.floor(p.x) + g * out[1], by = math.floor(p.y) + g * out[2], fwd = -(out[1] + out[2]), kmin = 1, kmax = -1,
          along = {math.abs(out[1]), math.abs(out[2])}, across = {math.abs(out[2]), math.abs(out[1])}}
        local places = field_more(e, line, ore, kept)
        if places then
          for j = g - 3, 1, -1 do places[#places + 1] = {BELT, {position = {x = p.x + j * out[1], y = p.y + j * out[2]}, direction = dir}} end
          local row, field, taken = strip(p, out, 1, g + 1, 0.5), strip(p, out, g - 2, g + 2, 3.5), claims.keep_out(rec)
          local pole = places[1][2].position
          local nearest = poles.nearest(cells.network_poles(e, p), p, pole)
          local way, item
          if nearest and claims.free(taken, row) and claims.free(taken, field) then
            way, item = poles.way(e, poles.usable(e, rec), POLE, nearest.position, pole, {row, field, table.unpack(kept)})
          end
          if way then
            for n, q in ipairs(way) do table.insert(places, n, {item or POLE, {position = q}}) end
            line.kmin, line.kmax = 0, 0
            return places, line
          end
          break
        end
      end
      return nil, {i = i, n = at.n + 1}
    end
  end
end

-- The smelting area laid out again with `ore`'s column two furnaces longer: what's new (all of it
-- placeable), the new furnace counts; nil if that won't fit in its growth rows or something's in the way.
local function column_more(e, plan, ore, taken)
  local L = plan.layout
  -- (Counted as built: in pairs.)
  local n_iron = 2 * math.ceil(L.n_iron / 2) + (ore == "iron-ore" and 2 or 0)
  local n_copper = 2 * math.ceil(L.n_copper / 2) + (ore == "copper-ore" and 2 or 0)
  local places, _, _, _, _, _, _, last = smelter_layout(L.x0, L.y0, n_iron, n_copper, L.flip, L.m)
  if last > L.room then return nil end
  local new = {}
  for _, pl in ipairs(places) do
    local name = prototypes.item[pl[1]].place_result.name
    -- (An arm a player turned round is still there: theirs to set, and no other goes into it.)
    if not (parts.stands_at(e.surface, e.force, name, pl[2].position, pl[2].direction)
        or parts.on_spot(e.surface, e.force, name, pl[2].position)) then
      if not (can_place(e.surface, e.force, name, pl[2].position, pl[2].direction or NORTH)
          and unclaimed(taken, pl[1], pl[2].position, pl[2].direction)) then return nil end
      new[#new + 1] = pl
    end
  end
  return new, n_iron, n_copper
end

function P.smelting_sample(rec)
  local s = state(rec)
  local plan = s.ore_plan
  if not (plan and plan.done and plan.layout) or s.growing or game.tick < (s.grow_sample_at or 0) then return end
  s.grow_sample_at = game.tick + EVERY
  local g = s.grow_samples or {samples = 0}
  s.grow_samples = g
  for _, ore in ipairs(ORES) do g[ore] = g[ore] or {n = 0, working = 0, starved = 0, full = 0} end
  -- (What stands on the plan's spots, in whatever tier a player has made it and whoever's it counts as since.)
  local surface, force = rec.entity.surface, rec.entity.force
  for key, name in pairs(plan.parts) do
    local p = prototypes.entity[name]
    if p and smelter.is(p) then
      local x, y = key:match("^(.-),(.*)$")
      local at = {x = tonumber(x) + (p.tile_width % 2) * 0.5, y = tonumber(y) + (p.tile_height % 2) * 0.5}
      local f = parts.on_spot(surface, force, name, at, 0)
      if f then
        local c, st = g[column_of(plan, f.position)], f.status
        c.n = c.n + 1
        if st == S.working then c.working = c.working + 1
        elseif st == S.no_ingredients or st == S.item_ingredient_shortage then c.starved = c.starved + 1
        elseif st == S.full_output then c.full = c.full + 1 end
      end
    end
  end
  g.samples = g.samples + 1
end

-- One more drill or two for `ore`'s field: its line or a side belt of it longer, a drill beside its belt, else (over the next turns, a row each)
-- a new side belt. The job, or nil and whether it is still looking.
local function field_job(rec, s, plan, ore)
  local e, line = rec.entity, plan.fields[ore]
  s.branch_at = s.branch_at or {}
  local at = s.branch_at[ore]
  if at then
    local places, x = field_branch(rec, plan, ore, at)
    s.branch_at[ore] = not places and x or nil
    if not places then return nil, x ~= nil end
    -- (What a thin edge made it ask for doesn't count for the ore further in.)
    s.want_drills[ore] = nil
    return {kind = "branch", ore = ore, line = x, places = places, describe = "running a side belt with drills into the " .. ore .. " line, over the ore beside it"}
  end
  local kept = ground(rec)
  local places, k, pole = field_more(e, line, ore, kept, rec)
  s.in_way = s.in_way or {}
  s.in_way[ore] = pole
  for _, side in ipairs(plan.branches and plan.branches[ore] or {}) do
    if places then break end
    line = side
    places, k = field_more(e, line, ore, kept, rec)
  end
  if places then
    return {kind = "field", ore = ore, k = k, line = line, places = places, describe = "making the " .. ore .. " line longer: more drills"}
  end
  -- Else beside its belt further down, where that still runs over the ore.
  local spot, looking = M.belt_drill_spot(e, line_belts(rec, plan, ore), ore, s.plant and s.plant.room, nil, nil, rec)
  if looking then return nil, true end
  if spot then
    places = {}
    for _, p in ipairs(spot.line) do places[#places + 1] = {spot.line_item or POLE, {position = p}} end
    if spot.pole then places[#places + 1] = {POLE, {position = spot.pole}} end
    places[#places + 1] = {EDRILL, {position = spot.drill, direction = spot.dir}}
    return {kind = "beside", ore = ore, places = places, describe = "adding a drill beside the " .. ore .. " line's belt, where it crosses the " .. ore}
  end
  s.branch_at[ore] = {i = 0, n = 0}
  return nil, true
end

-- What to grow next, or nil.
local function next_growth(rec, s, plan, have)
  local e = rec.entity
  -- Ore first: each field the drills its column needs (more since the column grew, or one ran dry).
  -- (A field that can't get a drill is tried again every FIELD_RETRY: drills run dry, things move.)
  s.field_retry_at = s.field_retry_at or {}
  for _, ore in ipairs({"iron-ore", "copper-ore", "coal"}) do
    local line = plan.fields[ore]
    if line and game.tick >= (s.field_retry_at[ore] or 0) and (have[ore] or 0) < needed(plan, ore, e.force) + (s.want_drills[ore] or 0) then
      local job, looking = field_job(rec, s, plan, ore)
      if job then s.grow_blocked[ore] = nil end
      if job or looking then return job end
      s.field_retry_at[ore] = game.tick + FIELD_RETRY
      s.grow_blocked[ore] = true
      local pole = (s.in_way or {})[ore]
      ap_core.tell_once(rec, "field:" .. ore, "The " .. ore .. " line to the smelting area has no room for more drills ("
        .. (pole and pole .. " stands where its belt goes on" or "its ore ends there, or something's in the way") .. "): more "
        .. ore .. " needs a new field. Trying again every few minutes.")
    end
  end
  local g = s.grow_samples
  if not g or g.samples < SAMPLES then return nil end
  s.grow_samples = nil
  for _, ore in ipairs(ORES) do
    local c = g[ore]
    if c and c.n > 0 and c.full / c.n <= BACKED_UP then
      if c.working / c.n >= BUSY and not s.grow_blocked[ore] and not s.grow_blocked["column:" .. ore] then
        local places, n_iron, n_copper = column_more(e, plan, ore, ground(rec))
        if places then
          return {kind = "column", ore = ore, n_iron = n_iron, n_copper = n_copper, places = places,
            describe = "adding two furnaces to the " .. ore .. " column: its plates are used as fast as they're made"}
        end
        s.grow_blocked["column:" .. ore] = true
        ap_core.tell_once(rec, "column:" .. ore, "The " .. ore .. " smelting column is as long as its room allows: more plates need another column.")
      elseif c.starved / c.n >= STARVED and (have[ore] or 0) >= needed(plan, ore, e.force) + (s.want_drills[ore] or 0) then
        -- Short of ore with the drills it should need (thin ore, say): one more.
        s.want_drills[ore] = (s.want_drills[ore] or 0) + 1
      end
    end
  end
  return nil
end

-- The next job growing the smelting area, or nil (and why it waits).
function P.grow_smelting(rec, w, limited)
  local s, e = state(rec), rec.entity
  local plan = s.ore_plan
  if not (plan and plan.done and plan.layout and plan.fields) then return nil end
  s.grow_blocked, s.want_drills = s.grow_blocked or {}, s.want_drills or {}
  local have, dry = line_drills(rec, plan)
  -- (Their poles stay: the other drills' power runs through them.)
  if #dry > 0 then
    local steps = {}
    for i = 1, math.min(#dry, 10) do
      local x, y = xy(dry[i])
      steps[#steps + 1] = {action = "pick_up", x = x, y = y}
    end
    return {kind = "steps", args = {steps = steps}, describe = "picking up ore line drills whose ore ran out", fix = "grow_dry"}
  end
  if limited then return nil end
  -- Something that can't be built is given up on (and that field or column isn't grown again).
  if s.growing and ((s.fails.grow or 0) >= MAX_FAILS or ap_place.doubled(s.growing.places)) then
    if s.growing.kind == "column" then s.grow_blocked["column:" .. s.growing.ore] = true
    else s.field_retry_at[s.growing.ore] = game.tick + 3 * FIELD_RETRY end
    ap_core.tell_once(rec, "grow:" .. s.growing.ore, "Gave up " .. s.growing.describe .. ".")
    s.growing, s.fails.grow = nil, nil
    plan_changed(rec)
  end
  if not s.growing then
    s.growing = next_growth(rec, s, plan, have)
    -- (Its parts are claimed from now: claims.unbuilt.)
    if s.growing then plan_changed(rec) end
  end
  local job = s.growing
  if not job then return nil end
  local load = power_load(e, locate.home(rec))
  if not load or load > MAX_LOAD then return nil, "growing the smelting area: waiting for spare power" end
  local action, waiting, steps = place_all(rec, w, job.places, nil, "smelting area", s.works)
  if not steps then return action, waiting end
  if #steps > 0 then
    -- (A pole of ours on the belt's tiles is moved first, and the pole that takes its place gathered.)
    local moved = ap_footprint.clear_way(rec, steps, job.places)
    if #moved > #steps then
      local got, got_why, busy = ap_place.gather(rec, w, moved, "smelting area")
      if busy then return got, got_why end
      steps = moved
    end
    local partial = steps_job.cap(steps)
    return {kind = "steps", args = {steps = steps}, describe = job.describe, fix = "grow", partial = partial}
  end
  s.growing = nil
  -- Nothing left to place, and none of its drills or furnaces stands: taken out by hand, not built.
  local added = 0
  for _, pl in ipairs(job.places) do
    if (pl[1] == EDRILL or pl[1] == FURNACE) and parts.stands_at(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction) then added = added + 1 end
  end
  if added == 0 then
    if job.kind == "column" then s.grow_blocked["column:" .. job.ore] = true else s.field_retry_at[job.ore] = game.tick + 3 * FIELD_RETRY end
    plan_changed(rec)
    return nil, steps.out
  end
  -- Built: the plan knows its new parts (survey counts them as the ore lines').
  for _, pl in ipairs(job.places) do
    if pl[1] == FURNACE or pl[1] == CHEST or pl[1] == EDRILL then plan.parts[key_of(pl[2].position)] = prototypes.item[pl[1]].place_result.name end
  end
  if job.kind == "column" then
    plan.layout.n_iron, plan.layout.n_copper = job.n_iron, job.n_copper
    tell(rec, "Added two furnaces to the " .. job.ore .. " smelting column (" .. (job.ore == "iron-ore" and job.n_iron or job.n_copper)
      .. " now): its plates were used as fast as they were made.")
  else
    local line = job.line or plan.fields[job.ore]
    if job.kind == "branch" then
      plan.branches = plan.branches or {}
      plan.branches[job.ore] = plan.branches[job.ore] or {}
      table.insert(plan.branches[job.ore], line)
    end
    if job.k then
      if job.k < line.kmin then line.kmin = job.k else line.kmax = job.k end
    end
    tell(rec, (job.kind == "branch" and "Ran a side belt into the " .. job.ore .. " line, over the ore beside it: " or job.k and "Made the " .. job.ore .. " line longer: " or "Added a drill beside the " .. job.ore .. " line's belt: ")
      .. ((have[job.ore] or 0) + added) .. " drills on it now.")
  end
  -- (A longer column is looked at afresh; more drills don't change what the furnaces were doing.)
  if job.kind == "column" then s.grow_samples = nil end
  plan_changed(rec)
  -- (What's next, more drills for a column grown, at the next decision: no step calls itself.)
  return nil
end

return P
