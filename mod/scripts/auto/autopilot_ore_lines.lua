-- Ore lines: once electric drills are researched, iron and copper come from electric drills in the ore field, belted to furnace rows (belt_world/belt_route, field_plan, smelter_layout, ore_lines).
--
-- Ore lines: once electric drills are researched, iron and copper come from electric drills in the ore
-- fields, a gap between them for poles, putting ore on a belt out of the field (never two ores on one belt),
-- to a smelting area: a row of stone furnaces per ore, inserters putting that ore in from its belt and
-- coal from a coal belt between the two rows (fed by a coal drill of its own), long-handed inserters taking
-- the plates out across the ore belt onto a plate belt, which ends in a chest. Built while the burner pairs
-- keep making plates; they're picked up once the lines run. The smelting area goes on the side with the
-- fewest obstacles, away from nests. Four iron drills, two copper, one coal (the stone drill is upgrade's).

local locate = require("scripts.core.where")
local steps_job = require("scripts.core.steps")
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local ledger = require("scripts.knowledge.parts")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local cells = require("scripts.production.cells")
local claims = require("scripts.production.claims")
local bus = require("scripts.production.bus")
local reach = require("scripts.knowledge.reach")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_place = require("scripts.auto.autopilot_place")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_build = require("scripts.auto.autopilot_build")
local rates = require("scripts.core.rates")
local ap_claims = require("scripts.auto.autopilot_claims")
local ap_electric = require("scripts.auto.autopilot_electric")
local growth = require("scripts.auto.autopilot_ore_growth")
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local poles = require("scripts.knowledge.poles")
local POLE = ap_core.POLE
local MAX_FAILS = ap_core.MAX_FAILS
local state = ap_core.state
local tell = ap_core.tell
local INSERTER = ap_steps.INSERTER
local EDRILL = ap_steps.EDRILL
local BELT = ap_steps.BELT
local survey = ap_survey.survey
local key_of = ap_survey.key_of
local xy = ap_actions.xy
local PASSABLE = ap_layout.PASSABLE
local can_place = ap_layout.can_place
local unlocked = ap_place.unlocked
local overlaps = ap_claims.overlaps
local grow = ap_claims.grow
local plan_changed = ap_claims.plan_changed
local power_load = ap_electric.power_load
local MAX_LOAD = ap_electric.MAX_LOAD
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

local LONG = "long-handed-inserter"
local ORE_LINES = {{ore = "iron-ore", drills = 4, furnaces = 6}, {ore = "copper-ore", drills = 2, furnaces = 3}}
local LINE_COAL_DRILLS = 1

local ap_belts = require("scripts.auto.autopilot_belts")
local ap_footprint = require("scripts.auto.autopilot_footprint")
local belt_route = ap_belts.belt_route
P.belt_route = ap_belts.belt_route
P.belt_world = ap_belts.belt_world

local ap_fields = require("scripts.auto.autopilot_fields")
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
    for _, p in ipairs(l.field.poles) do reserved[geometry.tile_key(p)] = true; taken[#taken + 1] = tile_box(p, 0.5) end
    for _, b in ipairs(l.field.belts) do reserved[geometry.tile_key(b.position)] = true end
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
        local charted = e.force.is_chunk_charted(surface, geometry.chunk(center))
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
      next_try(work, "no belt from the " .. l.ore .. " field to the smelting area (" .. tostring(why and words.say(why)) .. ")")
      return
    end
    for _, b in ipairs(route) do try.used[geometry.tile_key(b.position)] = true end
    try.routes[l.ore] = route
    try.k = try.k + 1
    if try.k > n then work.best, work.routes, work.inner, work.stage, work.try = site, try.routes, inner, "poles", nil end
  end

  -- Pole lines: to the smelting area and each field, from the nearest pole on the network or planned here
  -- (with no way, the next site or order is tried). Then the plan.
  local function poles_step(e, work, rec)
    local lines, best, routes, keep = work.lines, work.best, work.routes, work.keep
    local usable = poles.usable(e, rec)
    local network = cells.network_poles(e, work.center)
    if #network == 0 then work.done, work.why = true, "there's no power network to connect to"; return end
    local starts = {} -- (where a line can start: the network's poles and those planned here)
    for _, pole in ipairs(network) do starts[#starts + 1] = pole.position end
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
      for _, p in ipairs(starts) do
        local pd = util.distance(p, to)
        if not d or pd < d then from, d = p, pd end
      end
      local line, item = poles.way(e, usable, POLE, from, to, avoid)
      if not line then return false end
      local half = prototypes.item[item].place_result.tile_width / 2
      for _, p in ipairs(line) do
        places[#places + 1] = {item, {position = p}}
        starts[#starts + 1] = p
        avoid[#avoid + 1] = tile_box(p, half)
      end
      return true
    end
    -- (To whichever of the area's poles is nearest the network, tried nearest first: a line only runs
    -- straight or round one corner, so one to a pole on the far side of the area finds no way.)
    local targets = {}
    for _, pl in ipairs(best.places) do
      if pl[1] == POLE then
        local d
        for _, p in ipairs(starts) do d = math.min(d or math.huge, util.distance(p, pl[2].position)) end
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
      if pl[1] == POLE then starts[#starts + 1] = pl[2].position end
    end
    for _, l in ipairs(lines) do
      if not connect(l.field.poles[1]) then next_try(work, "no pole line from the power network to the " .. l.ore .. " field"); return end
      for _, p in ipairs(l.field.poles) do starts[#starts + 1] = p end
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
      local name = prototypes.item[pl[1]].place_result.name
      if not (ledger.stands_at(e.surface, e.force, name, pl[2].position, pl[2].direction or 0)
          or can_place(e.surface, e.force, name, pl[2].position, pl[2].direction, work.removable)) then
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
    if not reach.burns(reach.burner(prototypes.entity[FURNACE]), "coal") then
      work.done, work.why = true, "coal doesn't burn in a " .. FURNACE .. ", and the lines' furnaces are fed coal"
      return work
    end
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
    -- (Claims taken while this is planned are checked for when it's done, M.lines_clash.)
    local keep = claims.keep_out(rec, {without_plan = true})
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
    local function may_go(x) if x.unit_number and ap_footprint.movable(rec, x) then removable[x.unit_number] = true end end
    for _, pole in ipairs(w.poles) do may_go(pole) end
    for _, list in ipairs({w.burner_pairs, w.electric_pairs}) do
      for _, pair in ipairs(list) do
        if pair.furnace and (pair.ore == "iron-ore" or pair.ore == "copper-ore") then
          may_go(pair.drill)
          if pair.furnace.valid then may_go(pair.furnace) end
        end
      end
    end
    for _, drill in ipairs(w.count.coal_belt and w.loop_drills or {}) do may_go(drill) end
    work.removable = removable
    return work
  end

  -- One step of the ore lines' planning (s.lines_work), if it's under way.
  function P.lines_step(rec)
    local work = state(rec).lines_work
    if not work or work.done then return end
    local stage = work.stage
    local prof = helpers.create_profiler()
    local ok, err = pcall(STEPS[stage], rec.entity, work, rec)
    if not ok then util.unexpected("ore lines, " .. stage, err) end
    prof.stop()
    work.steps = work.steps + 1
    if not ok then work.done, work.why = true, "planning failed: " .. util.words(err) end
    log({"", "AI engineer: ore lines, ", stage, " step: ", prof})
  end

  -- Whether a finished plan still fits, right before it's published (s.ore_plan): until then nothing else
  -- keeps out of it (claims.planned), so a goal's column may have taken its place meanwhile, or something
  -- got built on it. (Every stage keeps out of the goals' areas known when it started, so any overlap is
  -- one taken since.) Why not, or nil.
  function P.lines_clash(rec, work)
    local e, plan = rec.entity, work.plan
    local prof = helpers.create_profiler()
    local why
    local areas = claims.keep_out(rec, {without_plan = true})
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
      if not why and not ledger.stands_at(e.surface, e.force, name, p, pl[2].direction or 0) and not can_place(e.surface, e.force, name, p, pl[2].direction, work.removable) then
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

-- Growing the smelting area with demand: autopilot_ore_growth.lua.
P.smelting_sample, P.grow_smelting = growth.smelting_sample, growth.grow_smelting


-- While the lines wait for plates: a burner pair whose ore ran out goes onto the ore of the plate that takes longest, when that is still
-- some way off. (No pairs are added for the lines, they come out with them; but with half of them dry an engineer saved for an hour.)
local MOVE_PAYS = 4 * 60 -- seconds of smelting still to come: the trip and the walk to fuel it are soon made up for
local function move_pair(rec, w, list)
  local pair = w.dry_pairs[1]
  local s = state(rec)
  -- (Not while the base is still being looked through for them: over in moments.)
  if not pair or (s.fails.move_pair or 0) >= MAX_FAILS or s.base_look_at == game.tick then return nil end
  local force = rec.entity.force
  local raw = ap_acquire.plan_crafts(rec.entity, list)
  local worst, ore
  for _, x in ipairs({"iron-ore", "copper-ore"}) do
    local short = raw[x == "iron-ore" and "iron-plate" or "copper-plate"] or 0
    local rate = rates.drill(prototypes.entity[ap_core.DRILL], prototypes.entity[x], x, force.mining_drill_productivity_bonus)
    local seconds = short > 0 and short / (rate * math.max(w.count["pair:" .. x] or 0, 0.1)) or 0
    if seconds >= MOVE_PAYS and seconds > (worst or 0) then worst, ore = seconds, x end
  end
  if not ore then return nil end
  local action = ap_build.build(rec, w, {kind = "pair", ore = ore, from = pair, label = (ore == "iron-ore" and "iron" or "copper") .. " drill and furnace"})
  -- (Its own to fail: the opening's pairs aren't given up for it.)
  if action and action.goal then action.goal, action.fix = nil, "move_pair" end
  return action
end

-- Whether anything of `plan` stands.
local function any_stands(e, plan)
  for _, pl in ipairs(plan.places) do
    if ledger.stands_at(e.surface, e.force, prototypes.item[pl[1]].place_result.name, pl[2].position, pl[2].direction) then return true end
  end
  return false
end

-- The ore lines' building doesn't stay (`why`): left half an hour. While anything of the plan stands it is kept, and goes on
-- from there; with nothing of it standing it is laid out anew, the drill and furnace pairs going on meanwhile. Goals don't
-- wait for the bus.
local REST = 30 * 3600
function P.rest(rec, why)
  local s = state(rec)
  s.lines_rest, s.lines_work = game.tick + REST, nil
  s.lines_failures = 6
  if not (s.ore_plan and (s.ore_plan.done or any_stands(rec.entity, s.ore_plan))) then
    s.ore_plan, s.skipped.ore_lines, s.lines_why = nil, true, tostring(why)
    s.lines_retry_at, s.lines_tried_ug = s.lines_rest, true
    plan_changed(rec)
  end
  tell(rec, "I stop building the ore lines for half an hour, then try again: " .. tostring(why))
end

-- Builds the ore lines (stockpiling everything they need first, while the burner pairs keep making plates),
-- then, once ore reaches their furnaces, picks up the drill/furnace pairs on iron and copper.
local function ore_lines(rec, w, limited)
  local s, e = state(rec), rec.entity
  -- (A replaced layout nothing stands of any more holds no ground.)
  if s.old_lines and not any_stands(e, s.old_lines) then
    s.old_lines = nil
    plan_changed(rec)
  end
  if (s.fails.ore_lines or 0) >= MAX_FAILS or game.tick < (s.lines_rest or 0) then return nil end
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
    local load = power_load(e, locate.home(rec))
    if not load or load > MAX_LOAD then return nil, {code = "lines_no_spare_power"} end
    -- (Planned a step at a time meanwhile, M.lines_step.)
    if not s.lines_work then s.lines_work = lines_plan(rec, w) end
    local work = s.lines_work
    if not work.done then return nil, {code = "ore_lines_planning"} end
    s.lines_work = nil
    log("AI engineer: ore lines planned in " .. work.steps .. " steps")
    -- (A layout with two parts on one spot is one that doesn't fit: said, and tried again in a few minutes.)
    local twice = work.plan and ap_place.doubled(work.plan.places)
    if twice then work.stale, work.why, work.plan = nil, "the layout puts " .. twice, nil end
    -- (Checked again now: the goals' columns kept out of it only from here on.)
    local clash = work.plan and M.lines_clash(rec, work)
    if clash then work.stale, work.why, work.plan = true, clash, nil end
    -- Out of date by the time it was done: planned again (a few times) right away.
    -- (`lines_replans` is another count than the stage's `replans`: a plan gone stale while it was being made, not one whose ground was taken.)
    if work.stale and (s.lines_replans or 0) < 3 then
      s.lines_replans = (s.lines_replans or 0) + 1
      log("AI engineer: ore lines planned again: " .. tostring(work.why))
      return nil, {code = "ore_lines_planning"}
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
      s.lines_retry_at = game.tick + util.RETRY_TICKS
      s.lines_tried_ug = unlocked(e.force, {"underground-belt"})
      s.lines_failures = (s.lines_failures or 0) + 1
      return nil
    end
    s.skipped.ore_lines, s.lines_why = nil, nil
    plan.surface = e.surface.name
    plan.pairs = {["iron-ore"] = w.count["pair:iron-ore"], ["copper-ore"] = w.count["pair:copper-ore"]}
    s.ore_plan = plan
    plan_changed(rec)
    tell(rec, "Setting up ore lines: electric drills putting iron, copper and coal on belts to a smelting area at "
      .. serpent.line(plan.site) .. ". Gathering what they need first.")
  end
  if not plan.done then
    -- (A plan from before the belt router kept off its own tiles may hold two parts on one: planned again. A new one
    -- like it isn't published, above, so this comes once.)
    if ap_place.doubled(plan.places) then
      -- (What stands of it goes on counting and being fed until the new one is built.)
      s.old_lines = any_stands(e, plan) and plan or s.old_lines
      s.ore_plan = nil
      plan_changed(rec)
      return nil, {code = "ore_lines_planning"}
    end
    if limited then return nil, {code = "ore_lines_held", held = limited} end
    -- (What of the engineer's is in a part's way is moved right before that part goes in.)
    local how, a, b, list = ap_place.stage(rec, w, {label = "ore lines", places = plan.places, works = s.works, row = "try"})
    if how == "wait" then return a or list and move_pair(rec, w, list), b end
    if how == "trip" then
      return {kind = "steps", args = {steps = a}, describe = "building the ore lines to the smelting area", fix = "ore_lines", partial = b}
    end
    local steps = a
    plan.done, s.old_lines = true, nil
    plan_changed(rec)
    tell(rec, steps.out and "The ore lines are built but for what was taken out by hand, which stays out."
      or "The ore lines are built: iron, copper and coal come by belt to the smelting area, plates go into its chests.")
  end
  -- Once ore reaches the furnaces, the drill/furnace pairs on iron and copper come out.
  local running = false
  for _, f in ipairs(w.line_furnaces) do
    local src = f.get_inventory(defines.inventory.crafter_input)
    local out = f.get_output_inventory()
    if (src and not src.is_empty()) or (out and not out.is_empty()) then running = true; break end
  end
  if not running then return nil, {code = "lines_no_ore"} end
  local steps = {}
  -- (Each ore's pairs only once the lines make its plates: iron reaching its column first left the base
  -- without copper.)
  local made = {["iron-ore"] = M.lines_make(w, "iron-plate"), ["copper-ore"] = M.lines_make(w, "copper-plate")}
  -- (With each pair the poles that only served it, but for the lines' own.)
  local gone, lines, full = {}, {}, false
  for _, pl in ipairs(plan.places or {}) do lines[prototypes.item[pl[1]].place_result.name .. "@" .. ap_survey.key_of(pl[2].position)] = true end
  local function lines_own(pole) return lines[pole.name .. "@" .. ap_survey.key_of(pole.position)] end
  local function out(pair)
    if full or #steps > 18 or not made[pair.ore] then return end
    local spent = ap_footprint.spent_poles(rec, pair.drill, gone, lines_own)
    -- (A pair and its poles go in one job; only a first pair's long line is cut, its drill left for the next.)
    if #steps > 0 and #steps + #spent + 2 > steps_job.MAX then full = true; return end
    for _, pole in ipairs(spent) do
      local px, py = xy(pole)
      steps[#steps + 1] = {action = "pick_up", x = px, y = py}
    end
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
  local partial = steps_job.cap(steps)
  return {kind = "steps", args = {steps = steps}, describe = "picking up the drill/furnace pairs: the ore lines make the plates now", fix = "ore_lines_cleanup",
    partial = partial}
end

-- Whether the lines are taking out the drill/furnace pair `entity` is of: the line's plan has the last word on whether a pair stays,
-- and the fuel round asks it. "gone": they make its plates (the clean-up takes it, or a part wants its ground). "soon": a part not yet
-- built wants its ground while they don't give yet, so it is still the plates. Nil: it stays, as it does once the lines are given up.
function P.leaving(rec, w, entity)
  local s = state(rec)
  local plan = s.ore_plan
  if not plan or M.lines_given_up(s) or (plan.surface or entity.surface.name) ~= entity.surface.name then return nil end
  for _, list in ipairs({w.burner_pairs or {}, w.electric_pairs or {}}) do
    for _, pair in ipairs(list) do
      local plate = pair.ore == "iron-ore" and "iron-plate" or pair.ore == "copper-ore" and "copper-plate"
      if plate and pair.furnace and pair.furnace.valid and (pair.drill == entity or pair.furnace == entity) then
        local made = M.lines_make(w, plate)
        if plan.done then return made and "gone" or nil end
        for _, pl in ipairs(plan.places) do
          local box = claims.place_box(pl)
          if overlaps(box, pair.drill.bounding_box) or overlaps(box, pair.furnace.bounding_box) then return made and "gone" or "soon" end
        end
        return nil
      end
    end
  end
end

function P.init(facade) M = facade; ap_belts.init(facade); ap_fields.init(facade); growth.init(facade, {LINE_COAL_DRILLS = LINE_COAL_DRILLS}) end
P.ore_lines = ore_lines
return P
