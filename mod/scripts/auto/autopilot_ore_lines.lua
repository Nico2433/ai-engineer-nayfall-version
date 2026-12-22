-- Ore lines: once electric drills are researched, iron and copper come from electric drills in the ore field, belted to furnace rows (belt_world/belt_route, field_plan, smelter_layout, ore_lines).
--
-- Ore lines: once electric drills are researched, iron and copper come from electric drills in the ore
-- fields, a gap between them for poles, putting ore on a belt out of the field (never two ores on one belt),
-- to a smelting area: a row of stone furnaces per ore, inserters putting that ore in from its belt and
-- coal from a coal belt between the two rows (fed by a coal drill of its own), long-handed inserters taking
-- the plates out across the ore belt onto a plate belt, which ends in a chest. Built while the burner pairs
-- keep making plates; they're picked up once the lines run. The smelting area goes on the side with the
-- fewest obstacles, away from nests. Four iron drills, two copper, one coal (the stone drill is upgrade's).

local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local bus = require("scripts.production.bus")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_place = require("scripts.auto.autopilot_place")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_electric = require("scripts.auto.autopilot_electric")
local by_type = require("scripts.core.built")
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local POLE = ap_core.POLE
local NORTH = ap_core.NORTH
local MAX_FAILS = ap_core.MAX_FAILS
local state = ap_core.state
local tell = ap_core.tell
local INSERTER = ap_steps.INSERTER
local EDRILL = ap_steps.EDRILL
local BELT = ap_steps.BELT
local ore_under = ap_survey.ore_under
local survey = ap_survey.survey
local key_of = ap_survey.key_of
local xy = ap_actions.xy
local PASSABLE = ap_layout.PASSABLE
local can_place = ap_layout.can_place
local get_items = ap_acquire.get_items
local unlocked = ap_place.unlocked
local place_all = ap_place.place_all
local overlaps = ap_claims.overlaps
local rotate = ap_claims.rotate
local grow = ap_claims.grow
local plan_changed = ap_claims.plan_changed
local planned_areas = ap_claims.planned_areas
local power_load = ap_electric.power_load
local MAX_LOAD = ap_electric.MAX_LOAD
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

local LONG = "long-handed-inserter"
local ORE_LINES = {{ore = "iron-ore", drills = 4, furnaces = 6}, {ore = "copper-ore", drills = 2, furnaces = 3}}
local LINE_COAL_DRILLS = 1

local ap_belts = require("scripts.auto.autopilot_belts")
local dir_index = ap_belts.dir_index
local belt_route = ap_belts.belt_route
P.belt_route = ap_belts.belt_route
P.belt_world = ap_belts.belt_world

local ap_fields = require("scripts.auto.autopilot_fields")
local edrill_fits = ap_fields.edrill_fits
local field_plan, smelter_sites = ap_fields.field_plan, ap_fields.smelter_sites
local area_clear = ap_fields.area_clear
local smelter_layout = ap_fields.smelter_layout
P.GROW_ROWS = ap_fields.GROW_ROWS

local tile_box = geometry.box_around

-- Planning the ore lines takes the game too long for one tick (seconds on a big base), so it's done a step
-- at a time, one step per autopilot tick whatever the engineer is doing (M.lines_step), in a table kept in
-- storage (s.lines_work): the fields one ore at a time, the smelting area's site one column of places at a
-- time, the belts one site and order at a time, then pole lines from the network. lines_plan starts it;
-- it ends with work.done, and work.plan ({places, parts, ...}) or work.why. (In a block: this file is at
-- Lua's limit of local names.)
local lines_plan
do
  local SITES_TRIED = 8

  -- The fields, each belt flowing toward the middle of them all: a share of one ore's (work.part of
  -- FIELD_PARTS), the best kept.
  local FIELD_PARTS = 36 -- (a part is a column or two of belt tiles: about 12 ms)
  local function field_step(e, work)
    local l = work.lines[work.i]
    work.part = (work.part or 0) + 1
    local field, score = field_plan(e, l.ore, l.drills, l.anchor, work.center, work.part, FIELD_PARTS, work.removable, work.keep)
    if field and (not l.score or score < l.score) then l.field, l.score = field, score end
    if work.part < FIELD_PARTS then return end
    work.part = nil
    if not l.field then
      work.done, work.why = true, "there's no room for " .. l.drills .. " electric drills in a row on the " .. l.ore .. " near " .. serpent.line(util.pos(l.anchor))
      return
    end
    local reserved, taken = work.reserved, work.taken
    for _, d in ipairs(l.field.drills) do
      taken[#taken + 1] = tile_box(d.position, 1.5)
      for x = -1, 1 do for y = -1, 1 do reserved[math.floor(d.position.x + x) .. "," .. math.floor(d.position.y + y)] = true end end
    end
    for _, p in ipairs(l.field.poles) do reserved[math.floor(p.x) .. "," .. math.floor(p.y)] = true; taken[#taken + 1] = tile_box(p, 0.5) end
    for _, b in ipairs(l.field.belts) do reserved[math.floor(b.position.x) .. "," .. math.floor(b.position.y)] = true end
    work.i = work.i + 1
    if work.i > #work.lines then work.stage, work.i = "sites", -12 end
  end

  -- How bad the ground under the bus (its sub-factory slots and labs, bus.area) is for building on, in
  -- frame g: water, ore and buildings block it, cliffs block it until cliff explosives (much later), dense
  -- trees take time to chop, land not revealed yet is a risk, and an enemy nest near it the worst.
  -- (`charted`: whether this map charts at all; a headless server never does, so there only land not
  -- generated yet counts, as pollution.lua's revealer does.)
  local function bus_ground(surface, force, g, nest, removable, charted)
    local box = bus.area(g)
    local a = {{box.left_top.x, box.left_top.y}, {box.right_bottom.x, box.right_bottom.y}}
    local score = 0.05 * (surface.count_tiles_filtered{area = a, collision_mask = "water_tile"}
      + surface.count_entities_filtered{area = a, type = "resource"})
      + 3 * surface.count_entities_filtered{area = a, type = "cliff"}
      + 0.02 * surface.count_entities_filtered{area = a, type = "tree"}
    for _, other in ipairs(surface.find_entities_filtered{area = a, type = PASSABLE, invert = true}) do
      if other.type ~= "cliff" and not (other.unit_number and removable and removable[other.unit_number]) then score = score + 1 end
    end
    for cx = math.floor(a[1][1] / 32), math.floor(a[2][1] / 32) do
      for cy = math.floor(a[1][2] / 32), math.floor(a[2][2] / 32) do
        local seen = charted and force.is_chunk_charted(surface, {cx, cy}) or (not charted and surface.is_chunk_generated({cx, cy}))
        if not seen then score = score + 8 end
      end
    end
    -- (Heavy, and the nearer the worse: within 300 tiles it outweighs crossing an ore field.)
    if nest then
      local mid = {x = (a[1][1] + a[2][1]) / 2, y = (a[1][2] + a[2][2]) / 2}
      score = score + 2 * math.max(0, 300 - util.distance(mid, nest))
    end
    return score
  end

  -- The smelting area: clear ground near the middle of the fields, away from nests, its trunk's start
  -- toward the fields, facing whichever way has the best ground for the bus (bus_ground): a frame of the
  -- eight (bus.FRAMES) for one column of places (gx = work.i, frame work.f) a step, the best SITES_TRIED
  -- kept.
  local function sites_step(e, work)
    local surface = e.surface
    local lines, center, keep, taken, nest = work.lines, work.center, work.keep, work.taken, work.nest
    local n_iron, n_copper = ORE_LINES[1].furnaces, ORE_LINES[2].furnaces
    local sites, gx = work.sites, work.i
    work.f = work.f or 1
    local m = bus.FRAMES[work.f]; local at = smelter_sites(n_iron, n_copper, m)
    for gy = -12, 12 do
      local x0, y0 = math.floor(center.x) + 4 * gx, math.floor(center.y) + 4 * gy
      local _, box = at(x0, y0, false)
      local margin = grow(box, 2)
      local ok = true
      for _, k in ipairs(keep) do if overlaps(margin, k) then ok = false; break end end
      for _, k in ipairs(ok and taken or {}) do if overlaps(margin, k) then ok = false; break end end
      local clear, moved = false, 0
      if ok then clear, moved = area_clear(surface, margin, work.removable) end
      if clear then
        local mid = {x = (box.left_top.x + box.right_bottom.x) / 2, y = (box.left_top.y + box.right_bottom.y) / 2}
        local base = util.distance(mid, center) - (nest and 0.5 * math.min(util.distance(mid, nest), 200) or 0)
          + 0.2 * surface.count_entities_filtered{area = {{box.left_top.x, box.left_top.y}, {box.right_bottom.x, box.right_bottom.y}}, type = {"tree", "simple-entity"}}
          + 2 * moved
        -- (Fields past the trunk's start cost a longer way round to its entries.)
        local _, _, _, g = at(x0, y0, false)
        for _, l in ipairs(lines) do
          if bus.where(g, l.field.out) > 0 then base = base + 20 end
        end
        local charted = e.force.is_chunk_charted(surface, {math.floor(center.x / 32), math.floor(center.y / 32)})
        base = base + bus_ground(surface, e.force, g, nest, work.removable, charted)
        -- The main bus continues past the trunk's end: better where its first sub-factories have room.
        if g then
          local first = bus.box(g, g.X + 1, 2, bus.feeder_x(g, 2) + 9, 21)
          local blocked = not area_clear(surface, first)
          for _, k in ipairs(blocked and {} or keep) do if overlaps(first, k) then blocked = true; break end end
          if blocked then base = base + 30 end
        end
        -- The trunk's belts all come in at its start, side by side; seen from there, the fields should lie
        -- in that order too, or one belt has to cross another. (In the frame's terms.)
        for _, flip in ipairs({false, true}) do
          local entries, _, chests, frame, inner, entry_dir, last = at(x0, y0, flip)
          local order = {}
          for _, l in ipairs(lines) do
            local tx, ty = bus.where(frame, {x = entries[l.ore].x + 0.5, y = entries[l.ore].y + 0.5})
            local fx, fy = bus.where(frame, l.field.out)
            order[#order + 1] = {x = ty, angle = math.atan2(fy - ty, tx - fx)}
          end
          table.sort(order, function(a, b) return a.x < b.x end)
          local score = base
          for i = 1, #order do
            for j = i + 1, #order do
              if order[i].angle > order[j].angle then score = score + 40 end
            end
          end
          sites[#sites + 1] = {entries = entries, box = box, chests = chests, x0 = x0, y0 = y0, score = score,
            frame = frame, inner = inner, entry_dir = entry_dir,
            -- (How it was laid out, so it can be laid out again longer: its columns stay above `room`.)
            layout = {x0 = x0, y0 = y0, n_iron = n_iron, n_copper = n_copper, flip = flip, m = m, room = last + M.GROW_ROWS}}
          work.site_count = work.site_count + 1
        end
      end
    end
    -- The best, at most two (a site's two orders) facing each way: neighboring sites facing the same way
    -- tend to fail for the same reason.
    table.sort(sites, function(a, b) return a.score < b.score end)
    local kept, per = {}, {}
    for _, st in ipairs(sites) do
      local k = serpent.line(st.frame.m)
      if #kept < SITES_TRIED and (per[k] or 0) < 2 then
        kept[#kept + 1] = st
        per[k] = (per[k] or 0) + 1
      end
    end
    for i = 1, math.max(#sites, #kept) do sites[i] = kept[i] end
    for _, st in ipairs(sites) do st.places = st.places or (smelter_layout(st.x0, st.y0, n_iron, n_copper, st.layout.flip, st.layout.m)) end -- (only the kept ones get places)
    work.f = work.f + 1
    if work.f > #bus.FRAMES then work.f, work.i = 1, gx + 1 end
    if work.i > 12 then
      if #sites == 0 then
        work.done, work.why = true, "there's no clear ground for a smelting area near the ore fields"
        return
      end
      work.stage, work.i = "routes", 1
    end
  end

  -- On to the next site and order after one didn't work out (work.why says why the first didn't).
  local function next_try(work, why)
    work.why = work.why or why
    work.try, work.stage, work.i = nil, "routes", work.i + 1
    if work.i > 2 * #work.sites then work.done = true end
  end

  -- Belts from each field to its row's start, the smelting area and other belts kept clear. The best few
  -- sites are tried, each routing the belts in two orders (one belt can wall off another's way in): work.i
  -- is the site ((i + 1) // 2) and order (odd in the fields' order, even the other way round), work.try
  -- the belts so far. One belt.
  local function routes_step(e, work)
    local site = work.sites[math.floor((work.i + 1) / 2)]
    local inner = site.inner
    local try = work.try
    if not try then
      local used = {}
      for k in pairs(work.reserved) do used[k] = true end
      for _, t in pairs(site.entries) do used[t.x .. "," .. t.y] = true end
      try = {k = 1, used = used, routes = {}}
      work.try = try
    end
    local n = #work.lines
    local l = work.lines[work.i % 2 == 1 and try.k or n + 1 - try.k]
    -- (Not across the bus this site leads to either: its slots' splitters go on its rows later.)
    local route_keep = {inner, bus.area(site.frame)}
    for _, k in ipairs(work.keep) do route_keep[#route_keep + 1] = k end
    local to = site.entries[l.ore]
    try.used[to.x .. "," .. to.y] = nil
    local route, why = belt_route(e, l.field.out, l.field.out_dir, to, site.entry_dir, route_keep, try.used, work.ug, work.removable)
    if not route then
      next_try(work, "no belt from the " .. l.ore .. " field to the smelting area (" .. tostring(why) .. ")")
      return
    end
    for _, b in ipairs(route) do try.used[math.floor(b.position.x) .. "," .. math.floor(b.position.y)] = true end
    try.routes[l.ore] = route
    try.k = try.k + 1
    if try.k > n then work.best, work.routes, work.inner, work.stage, work.try = site, try.routes, inner, "poles", nil end
  end

  -- Pole lines: to the smelting area and each field, from the nearest pole on the network or planned here
  -- (with no way, the next site or order is tried). Then the plan.
  local function poles_step(e, work)
    local lines, best, routes, keep = work.lines, work.best, work.routes, work.keep
    local wire = cells.wire_reach() - 0.5
    local network = cells.network_poles(e, work.center)
    if #network == 0 then work.done, work.why = true, "there's no power network to connect to"; return end
    local poles = {}
    for _, pole in ipairs(network) do poles[#poles + 1] = pole.position end
    local avoid = {work.inner}
    for _, k in ipairs(keep) do avoid[#avoid + 1] = k end
    for _, k in ipairs(work.taken) do avoid[#avoid + 1] = k end
    for _, k in ipairs(bus.corridor(best.frame)) do avoid[#avoid + 1] = k end
    for _, l in ipairs(lines) do
      for _, b in ipairs(l.field.belts) do avoid[#avoid + 1] = tile_box(b.position, 0.5) end
      for _, b in ipairs(routes[l.ore]) do avoid[#avoid + 1] = tile_box(b.position, 0.5) end
    end
    local places = {}
    local function connect(to)
      local from, d
      for _, p in ipairs(poles) do
        local pd = util.distance(p, to)
        if not d or pd < d then from, d = p, pd end
      end
      local line = cells.pole_line(e, from, to, wire, avoid)
      if not line then return false end
      for _, p in ipairs(line) do
        places[#places + 1] = {POLE, {position = p}}
        poles[#poles + 1] = p
        avoid[#avoid + 1] = tile_box(p, 0.5)
      end
      return true
    end
    -- (To whichever of the area's poles is nearest the network, tried nearest first: a line only runs
    -- straight or round one corner, so one to a pole on the far side of the area finds no way.)
    local targets = {}
    for _, pl in ipairs(best.places) do
      if pl[1] == POLE then
        local d
        for _, p in ipairs(poles) do d = math.min(d or math.huge, util.distance(p, pl[2].position)) end
        targets[#targets + 1] = {p = pl[2].position, d = d}
      end
    end
    table.sort(targets, function(a, b) return a.d < b.d end)
    local joined = false
    for i = 1, math.min(#targets, 6) do
      if connect(targets[i].p) then joined = true; break end
    end
    if not joined then next_try(work, "no pole line from the power network to the smelting area"); return end
    for _, pl in ipairs(best.places) do
      if pl[1] == POLE then poles[#poles + 1] = pl[2].position end
    end
    for _, l in ipairs(lines) do
      if not connect(l.field.poles[1]) then next_try(work, "no pole line from the power network to the " .. l.ore .. " field"); return end
      for _, p in ipairs(l.field.poles) do poles[#poles + 1] = p end
    end
    -- In order: poles to the smelting area, the area, then each field and its belt.
    local parts = {}
    for _, pl in ipairs(best.places) do
      places[#places + 1] = pl
      if pl[1] == FURNACE or pl[1] == CHEST then parts[key_of(pl[2].position)] = prototypes.item[pl[1]].place_result.name end
    end
    for _, l in ipairs(lines) do
      for _, p in ipairs(l.field.poles) do places[#places + 1] = {POLE, {position = p}} end
      for _, d in ipairs(l.field.drills) do
        places[#places + 1] = {EDRILL, {position = d.position, direction = d.direction}}
        parts[key_of(d.position)] = EDRILL
      end
      for _, b in ipairs(l.field.belts) do places[#places + 1] = {BELT, b} end
      for _, b in ipairs(routes[l.ore]) do places[#places + 1] = {b.item or BELT, b} end
    end
    -- What was built while it was planned (a step at a time) may be in the way now: then it's planned again
    -- (work.stale). The engineer's removable buildings don't count: they're moved when building (clear_way).
    for _, pl in ipairs(places) do
      if not can_place(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction, work.removable) then
        work.done, work.stale = true, true
        work.why = "something got built where a " .. pl[1] .. " goes (" .. serpent.line(util.pos(pl[2].position)) .. ") while they were planned"
        return
      end
    end
    local fields = {}
    for _, l in ipairs(lines) do fields[l.ore] = l.field.line end
    work.done, work.plan = true, {places = places, parts = parts, chests = best.chests, site = {x = best.x0, y = best.y0}, box = best.box,
      frame = best.frame, layout = best.layout, fields = fields}
  end

  local STEPS = {fields = field_step, sites = sites_step, routes = routes_step, poles = poles_step}

  -- Starts planning the ore lines: where each field is and what to keep clear. Returns the work.
  lines_plan = function(rec, w)
    local s, e = state(rec), rec.entity
    local surface = e.surface
    local work = {stage = "fields", i = 1, steps = 0}
    local bases = util.enemy_bases(surface, s.home, 256 + util.NEST_CLEARANCE)
    local lines = {}
    for _, l in ipairs(ORE_LINES) do lines[#lines + 1] = {ore = l.ore, drills = l.drills} end
    lines[#lines + 1] = {ore = "coal", drills = LINE_COAL_DRILLS}
    local center = {x = 0, y = 0}
    for _, l in ipairs(lines) do
      local first = l.ore ~= "coal" and w.first["pair:" .. l.ore]
      local anchor = first and first.position
      if not anchor then
        local ore = jobs.nearest(surface, {l.ore}, s.home, nil, 256, bases)
        if not ore then
          work.done, work.why = true, "there's no " .. l.ore .. " within 256 tiles that's safe from enemy nests"
          return work
        end
        anchor = ore.position
      end
      l.anchor = {x = anchor.x, y = anchor.y}
      center.x, center.y = center.x + anchor.x / #lines, center.y + anchor.y / #lines
    end
    local keep = {}
    if s.plant and s.plant.room then keep[#keep + 1] = power.growth_area(s.plant) end
    -- (Goals' areas taken while this is planned are checked for when it's done, M.lines_clash.)
    for _, box in ipairs(goals.areas_on(rec.entity.surface.name)) do keep[#keep + 1] = box end
    -- (Other engineers' plans too: their plant room, science unit, ore plan and bus.)
    for _, box in ipairs(cells.sibling_areas(rec, false, planned_areas)) do keep[#keep + 1] = box end
    for _, pl in ipairs(s.science_spot and s.science_spot.places or {}) do keep[#keep + 1] = tile_box(pl[2].position, 2.5) end
    local nest = rec.pollution and rec.pollution.nearest
    work.lines, work.center, work.keep, work.nest = lines, center, keep, nest and {x = nest.x, y = nest.y}
    work.reserved, work.taken, work.sites, work.site_count = {}, {}, {}, 0
    work.ug = unlocked(e.force, {"underground-belt"})
    -- What can be moved out of their way: the iron and copper drill/furnace pairs (burner and electric; the
    -- ore lines replace them, and they aren't rebuilt once lines are planned), the coal loops once the coal
    -- belt runs, and the engineer's poles (a bypass pole goes in first, clear_way). Not the stone drill,
    -- belts or anything else the base runs on.
    local removable = {}
    for _, pole in ipairs(w.poles) do removable[pole.unit_number] = true end
    for _, list in ipairs({w.burner_pairs, w.electric_pairs}) do
      for _, pair in ipairs(list) do
        if pair.furnace and (pair.ore == "iron-ore" or pair.ore == "copper-ore") then
          removable[pair.drill.unit_number] = true
          if pair.furnace.valid and pair.furnace.unit_number then removable[pair.furnace.unit_number] = true end
        end
      end
    end
    for _, drill in ipairs(w.count.coal_belt and w.loop_drills or {}) do removable[drill.unit_number] = true end
    work.removable = removable
    return work
  end

  -- One step of the ore lines' planning (s.lines_work), if it's under way.
  function P.lines_step(rec)
    local work = state(rec).lines_work
    if not work or work.done then return end
    local stage = work.stage
    local prof = helpers.create_profiler()
    local ok, err = pcall(STEPS[stage], rec.entity, work)
    prof.stop()
    work.steps = work.steps + 1
    if not ok then work.done, work.why = true, "planning failed: " .. tostring(err) end
    log({"", "AI engineer: ore lines, ", stage, " step: ", prof})
  end

  -- Whether a finished plan still fits, right before it's published (s.ore_plan): until then nothing else
  -- keeps out of it (planned_areas), so a goal's column may have taken its place meanwhile, or something
  -- got built on it. (Every stage keeps out of the goals' areas known when it started, so any overlap is
  -- one taken since.) Why not, or nil.
  function P.lines_clash(rec, work)
    local e, plan = rec.entity, work.plan
    local prof = helpers.create_profiler()
    local why
    local areas = goals.areas_on(rec.entity.surface.name)
    -- (And what other engineers published meanwhile: a sibling's ore plan or science unit planned over the same ground.)
    for _, box in ipairs(cells.sibling_areas(rec, false, planned_areas)) do areas[#areas + 1] = box end
    for _, a in ipairs(plan.box and areas or {}) do
      if overlaps(a, plan.box) then why = "a goal's machines went where the smelting area goes while it was planned"; break end
    end
    -- (The whole published footprint: the plan's future main bus too, against every claim.)
    local g = not why and bus.geometry(plan, true)
    if g then
      local corridor = bus.area(g)
      for _, a in ipairs(areas) do
        if overlaps(a, corridor) then why = "a goal's or another engineer's claim went where the main bus goes while it was planned"; break end
      end
    end
    for _, pl in ipairs(why and {} or plan.places) do
      local name = prototypes.item[pl[1]].place_result.name
      local p = pl[2].position
      local box = M.place_box(pl)
      for _, a in ipairs(areas) do
        if overlaps(a, box) then why = "a goal's machines went where a " .. pl[1] .. " goes (" .. serpent.line(util.pos(p)) .. ") while they were planned"; break end
      end
      if not why and not can_place(e.surface, e.force, name, p, pl[2].direction, work.removable) then
        why = "something got built where a " .. pl[1] .. " goes (" .. serpent.line(util.pos(p)) .. ") while they were planned"
      end
      if why then break end
    end
    prof.stop()
    log({"", "AI engineer: ore lines, publication check (", #plan.places, " parts): ", prof})
    return why
  end
end
P.lines_plan = lines_plan -- (for planning on a saved game in tests)
P.smelter_layout = smelter_layout -- (for test:smelter)
P.survey = survey

-- Growing the smelting area with demand (the owner's stage 4: "expansion needs to be as easy as
-- possible"). Every EVERY ticks each column's furnaces are looked at (M.smelting_sample); over SAMPLES of
-- those, a column busy nearly all the time with nothing backing up (its plates taken as fast as they're
-- made) gets two more furnaces: the layout laid out again two longer, into its growth rows, and what's
-- new built. A column short of ore gets another drill. Each field keeps the drills its column needs (and
-- coal enough for every furnace), its line made longer upstream two drills at a time (a pole each and
-- four more belts); drills on ore that ran out come out. Plans from before don't grow (no `layout`).
-- (In a block: this file is at Lua's limit of local names.)
do
  local EVERY, SAMPLES = 600, 30 -- every 10 seconds, decided over 5 minutes
  local BUSY, STARVED, BACKED_UP = 0.85, 0.3, 0.1
  local FIELD_RETRY = 5 * 60 * 60
  local S = defines.entity_status
  local ORES = {"iron-ore", "copper-ore"}

  -- The column (by its ore) a smelting area furnace at p is in.
  local function column_of(plan, p)
    local a, b = "iron-ore", "copper-ore"
    if plan.layout.flip then a, b = b, a end
    return bus.where(plan.frame, p) < (plan.frame.hook or 16) and a or b
  end

  -- Per second: ore a drill mines, plates a furnace makes, coal a furnace burns.
  local function drill_rate(ore)
    return prototypes.entity[EDRILL].mining_speed / prototypes.entity[ore].mineable_properties.mining_time
  end
  local function plate_rate(ore)
    local plate = ore == "iron-ore" and "iron-plate" or "copper-plate"
    return prototypes.entity[FURNACE].get_crafting_speed() / prototypes.recipe[plate].energy
  end
  local function coal_rate()
    return prototypes.entity[FURNACE].get_max_energy_usage() * 60 / prototypes.item.coal.fuel_value
  end

  -- The drills a field needs for its column (coal: for every furnace, with half again to spare). (A
  -- column has its furnaces in pairs: 3 is 4.)
  local function needed(plan, ore)
    local L = plan.layout
    local function built(n) return 2 * math.ceil(n / 2) end
    if ore == "coal" then
      return math.max(LINE_COAL_DRILLS, math.ceil(1.5 * (built(L.n_iron) + built(L.n_copper)) * coal_rate() / drill_rate("coal")))
    end
    return math.ceil(built(ore == "iron-ore" and L.n_iron or L.n_copper) * plate_rate(ore) / drill_rate(ore))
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

  -- The belt a field's drills feed, followed downstream through underground belts to the first splitter
  -- (the trunk): each plain belt's {position, direction 0-3}, for drills beside it where it still runs over
  -- the ore (a field at the ore's edge, its route leaving across the rest of it).
  local function line_belts(rec, plan, ore)
    local b
    for _, d in pairs(by_type.of(rec, "mining-drill")) do
      if d.valid and d.name == EDRILL and plan.parts[key_of(d.position)] == EDRILL and ore_under(d) == ore then
        b = d.surface.find_entities_filtered{position = d.drop_position, radius = 0.3, type = "transport-belt"}[1]
        if b then break end
      end
    end
    local out, seen = {}, {}
    while b and b.type ~= "splitter" and not seen[b.unit_number] and table_size(seen) < 200 do
      seen[b.unit_number] = true
      if b.type == "transport-belt" then out[#out + 1] = {position = b.position, direction = b.direction / 4} end
      if b.type == "underground-belt" and b.belt_to_ground_type == "input" then b = b.underground_belt_neighbour
      else b = b.belt_neighbours.outputs[1] end
    end
    return out
  end

  -- A field's line one step longer upstream (where its belt starts): a drill either side that fits, each
  -- with its pole, and the four belts past them. The places and the step, or nil.
  local function field_more(e, line, ore)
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
          and edrill_fits(e, ore, c, dir) and can_place(e.surface, e.force, POLE, pole, NORTH) then
        places[#places + 1] = {POLE, {position = pole}}
        places[#places + 1] = {EDRILL, {position = c, direction = dir}}
      end
    end
    if #places == 0 then return nil end
    local dir = dir_index({line.fwd * al[1], line.fwd * al[2]})
    local t0 = line.fwd > 0 and 4 * k - 1 or 4 * k + 1
    for i = 0, 3 do
      local p = at(t0 + line.fwd * i, 0)
      if not can_place(e.surface, e.force, BELT, p, dir) then return nil end
      places[#places + 1] = {BELT, {position = p, direction = dir}}
    end
    return places, k
  end

  -- The smelting area laid out again with `ore`'s column two furnaces longer: what's new (all of it
  -- placeable), the new furnace counts; nil if that won't fit in its growth rows or something's in the way.
  local function column_more(e, plan, ore)
    local L = plan.layout
    -- (Counted as built: in pairs.)
    local n_iron = 2 * math.ceil(L.n_iron / 2) + (ore == "iron-ore" and 2 or 0)
    local n_copper = 2 * math.ceil(L.n_copper / 2) + (ore == "copper-ore" and 2 or 0)
    local places, _, _, _, _, _, _, last = smelter_layout(L.x0, L.y0, n_iron, n_copper, L.flip, L.m)
    if last > L.room then return nil end
    local new = {}
    for _, pl in ipairs(places) do
      local name = prototypes.item[pl[1]].place_result.name
      if not util.standing(e.surface, e.force, name, pl[2].position) then
        if not can_place(e.surface, e.force, name, pl[2].position, pl[2].direction or NORTH) then return nil end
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
    for _, f in pairs((by_type.surveyed(rec))) do
      if f.valid and smelter.is(f) and plan.parts[key_of(f.position)] == f.name then
        local c, st = g[column_of(plan, f.position)], f.status
        c.n = c.n + 1
        if st == S.working then c.working = c.working + 1
        elseif st == S.no_ingredients or st == S.item_ingredient_shortage then c.starved = c.starved + 1
        elseif st == S.full_output then c.full = c.full + 1 end
      end
    end
    g.samples = g.samples + 1
  end

  -- What to grow next, or nil.
  local function next_growth(rec, s, plan, have)
    local e = rec.entity
    -- Ore first: each field the drills its column needs (more since the column grew, or one ran dry).
    -- (A field that can't get a drill is tried again every FIELD_RETRY: drills run dry, things move.)
    s.field_retry_at = s.field_retry_at or {}
    for _, ore in ipairs({"iron-ore", "copper-ore", "coal"}) do
      local line = plan.fields[ore]
      if line and game.tick >= (s.field_retry_at[ore] or 0) and (have[ore] or 0) < needed(plan, ore) + (s.want_drills[ore] or 0) then
        local places, k = field_more(e, line, ore)
        if places then
          return {kind = "field", ore = ore, k = k, places = places, describe = "making the " .. ore .. " line longer: more drills"}
        end
        -- Else beside its belt further down, where that still runs over the ore.
        local spot = M.belt_drill_spot(e, line_belts(rec, plan, ore), ore, s.plant and s.plant.room)
        if spot then
          places = {}
          for _, p in ipairs(spot.line) do places[#places + 1] = {POLE, {position = p}} end
          if spot.pole then places[#places + 1] = {POLE, {position = spot.pole}} end
          places[#places + 1] = {EDRILL, {position = spot.drill, direction = spot.dir}}
          return {kind = "beside", ore = ore, places = places, describe = "adding a drill beside the " .. ore .. " line's belt, where it crosses the " .. ore}
        end
        s.field_retry_at[ore] = game.tick + FIELD_RETRY
        if not s.grow_blocked[ore] then
          s.grow_blocked[ore] = true
          tell(rec, "The " .. ore .. " line to the smelting area has no room for more drills (its ore ends there, or something's in the way): more "
            .. ore .. " needs a new field. Trying again every few minutes.")
        end
      end
    end
    local g = s.grow_samples
    if not g or g.samples < SAMPLES then return nil end
    s.grow_samples = nil
    for _, ore in ipairs(ORES) do
      local c = g[ore]
      if c and c.n > 0 and c.full / c.n <= BACKED_UP then
        if c.working / c.n >= BUSY and not s.grow_blocked[ore] and not s.grow_blocked["column:" .. ore] then
          local places, n_iron, n_copper = column_more(e, plan, ore)
          if places then
            return {kind = "column", ore = ore, n_iron = n_iron, n_copper = n_copper, places = places,
              describe = "adding two furnaces to the " .. ore .. " column: its plates are used as fast as they're made"}
          end
          s.grow_blocked["column:" .. ore] = true
          tell(rec, "The " .. ore .. " smelting column is as long as its room allows: more plates need another column.")
        elseif c.starved / c.n >= STARVED then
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
    if s.growing and (s.fails.grow or 0) >= MAX_FAILS then
      if s.growing.kind == "column" then s.grow_blocked["column:" .. s.growing.ore] = true
      else s.field_retry_at[s.growing.ore] = game.tick + 3 * FIELD_RETRY end
      tell(rec, "Gave up " .. s.growing.describe .. ".")
      s.growing, s.fails.grow = nil, nil
    end
    s.growing = s.growing or next_growth(rec, s, plan, have)
    local job = s.growing
    if not job then return nil end
    local load = power_load(e, s.home or e.position)
    if not load or load > MAX_LOAD then return nil, "growing the smelting area: waiting for spare power" end
    local action, waiting, steps = place_all(rec, w, job.places, nil, "smelting area")
    if not steps then return action, waiting end
    if #steps > 0 then
      local partial = #steps > 20
      while #steps > 20 do table.remove(steps) end
      return {kind = "steps", args = {steps = steps}, describe = job.describe, fix = "grow", partial = partial}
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
      local line = plan.fields[job.ore]
      if job.k then
        if job.k < line.kmin then line.kmin = job.k else line.kmax = job.k end
      end
      local added = 0
      for _, pl in ipairs(job.places) do if pl[1] == EDRILL then added = added + 1 end end
      tell(rec, (job.k and "Made the " .. job.ore .. " line longer: " or "Added a drill beside the " .. job.ore .. " line's belt: ")
        .. ((have[job.ore] or 0) + added) .. " drills on it now.")
    end
    -- (A longer column is looked at afresh; more drills don't change what the furnaces were doing.)
    if job.kind == "column" then s.grow_samples = nil end
    s.growing = nil
    -- And on to what's next (a column grown wants more drills).
    return M.grow_smelting(rec, w, limited)
  end
end

-- Builds the ore lines (stockpiling everything they need first, while the burner pairs keep making plates),
-- then, once ore reaches their furnaces, picks up the drill/furnace pairs on iron and copper.
local function ore_lines(rec, w, limited)
  local s, e = state(rec), rec.entity
  if (s.fails.ore_lines or 0) >= MAX_FAILS then return nil end
  -- (The trunk's branches take splitters and underground belts.)
  if not unlocked(e.force, {EDRILL, BELT, INSERTER, LONG, POLE, FURNACE, CHEST, "splitter", "underground-belt"}) then return nil end
  local plan = s.ore_plan
  if not plan then
    -- A layout that didn't fit is tried again every few minutes (the base changes, underground belts get
    -- researched), sooner once they are.
    if s.skipped.ore_lines then
      local ug = unlocked(e.force, {"underground-belt"})
      if game.tick < (s.lines_retry_at or 0) and not (ug and not s.lines_tried_ug) then return nil end
    end
    if limited then return nil end
    local load = power_load(e, s.home or e.position)
    if not load or load > MAX_LOAD then return nil, "ore lines: waiting for spare power" end
    -- (Planned a step at a time meanwhile, M.lines_step.)
    if not s.lines_work then s.lines_work = lines_plan(rec, w) end
    local work = s.lines_work
    if not work.done then return nil, "ore lines: planning the layout" end
    s.lines_work = nil
    log("AI engineer: ore lines planned in " .. work.steps .. " steps")
    -- (Checked again now: the goals' columns kept out of it only from here on.)
    local clash = work.plan and M.lines_clash(rec, work)
    if clash then work.stale, work.why, work.plan = true, clash, nil end
    -- Out of date by the time it was done: planned again (a few times) right away.
    if work.stale and (s.lines_replans or 0) < 3 then
      s.lines_replans = (s.lines_replans or 0) + 1
      log("AI engineer: ore lines planned again: " .. tostring(work.why))
      return nil, "ore lines: planning the layout"
    end
    s.lines_replans = nil
    local why
    plan, why = work.plan, work.why
    if not plan then
      -- (Said the first time and when the reason changes.)
      if s.lines_why ~= tostring(why) then
        tell(rec, "Can't lay out ore lines yet (" .. tostring(why) .. "): keeping the drill and furnace pairs, trying again in a few minutes.")
      end
      s.skipped.ore_lines, s.lines_why = true, tostring(why)
      s.lines_retry_at = game.tick + 5 * 3600
      s.lines_tried_ug = unlocked(e.force, {"underground-belt"})
      s.lines_failures = (s.lines_failures or 0) + 1
      return nil
    end
    s.skipped.ore_lines, s.lines_why = nil, nil
    plan.surface = e.surface.name
    s.ore_plan = plan
    plan_changed(rec)
    tell(rec, "Setting up ore lines: electric drills putting iron, copper and coal on belts to a smelting area at "
      .. serpent.line(plan.site) .. ". Gathering what they need first.")
  end
  if not plan.done then
    if limited then return nil, "ore lines: holding back while pollution is near a nest" end
    local action, waiting, steps = place_all(rec, w, plan.places, nil, "ore lines")
    if not steps then return action, waiting end
    -- What of the engineer's is in a part's way is moved right before that part goes in (M.clear_way).
    steps = M.clear_way(rec, steps, plan.places)
    -- (Bypass poles and moved turrets are gathered too, or placing them would craft them on the spot.)
    local counts, order = {}, {}
    for _, step in ipairs(steps) do
      if step.action == "place" then
        if not counts[step.item] then counts[step.item] = 0; order[#order + 1] = step.item end
        counts[step.item] = counts[step.item] + 1
      end
    end
    local list = {}
    for _, item in ipairs(order) do list[#list + 1] = {item, counts[item]} end
    local got, got_why, busy = get_items(rec, w, list, "ore lines")
    if busy then return got, got_why end
    if #steps > 0 then
      local partial = #steps > 20
      while #steps > 20 do table.remove(steps) end
      return {kind = "steps", args = {steps = steps}, describe = "building the ore lines to the smelting area", fix = "ore_lines", partial = partial}
    end
    plan.done = true
    plan_changed(rec)
    tell(rec, "The ore lines are built: iron, copper and coal come by belt to the smelting area, plates go into its chests.")
  end
  -- Once ore reaches the furnaces, the drill/furnace pairs on iron and copper come out.
  local running = false
  for _, f in ipairs(w.line_furnaces) do
    local src = f.get_inventory(defines.inventory.crafter_input)
    local out = f.get_output_inventory()
    if (src and not src.is_empty()) or (out and not out.is_empty()) then running = true; break end
  end
  if not running then return nil, "ore lines: waiting for ore to reach the furnaces" end
  local steps = {}
  -- (Each ore's pairs only once the lines make its plates: iron reaching its column first left the base
  -- without copper.)
  local made = {["iron-ore"] = M.lines_make(w, "iron-plate"), ["copper-ore"] = M.lines_make(w, "copper-plate")}
  local function out(pair)
    if #steps > 18 or not made[pair.ore] then return end
    local x, y = xy(pair.drill)
    steps[#steps + 1] = {action = "pick_up", x = x, y = y}
    if pair.furnace and pair.furnace.valid then
      local fx, fy = xy(pair.furnace)
      steps[#steps + 1] = {action = "pick_up", x = fx, y = fy}
    end
  end
  for _, pair in ipairs(w.burner_pairs) do out(pair) end
  for _, pair in ipairs(w.electric_pairs) do out(pair) end
  if #steps == 0 then return nil end
  return {kind = "steps", args = {steps = steps}, describe = "picking up the drill/furnace pairs: the ore lines make the plates now", fix = "ore_lines_cleanup"}
end

function P.init(facade) M = facade; ap_belts.init(facade); ap_fields.init(facade) end
P.ore_lines = ore_lines
return P
