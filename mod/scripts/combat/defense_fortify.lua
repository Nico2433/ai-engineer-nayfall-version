-- Defense fortify: the turret and wall ring (spots, turret choice) and the result hooks of the tolerant jobs.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local claims = require("scripts.production.claims")
local geometry = require("scripts.core.geometry")
local handcraft = require("scripts.core.handcraft")
local jobs = require("scripts.job.jobs")
local jobs_place_spot = require("scripts.job.jobs_place_spot")
local threat = require("scripts.knowledge.threat")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.knowledge.arms")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_attack = require("scripts.combat.defense_attack")
local defense_reaction = require("scripts.combat.defense_reaction")
local layout = require("scripts.combat.defense_layout")
local defense_expect = require("scripts.combat.defense_expect")
local defense_look = require("scripts.combat.defense_look")
local walls = require("scripts.combat.defense_walls")
local cover = require("scripts.combat.defense_cover")
local enemies_of = require("scripts.core.enemies")
local places = require("scripts.knowledge.guard_places")
local sorted = require("scripts.core.sorted")
local gunproto = require("scripts.core.gun_proto")
require("scripts.combat.defense_result")
local AMMO_START = defense_ammo.AMMO_START
local RADIUS_MAX = defense_ammo.RADIUS_MAX
local RING_SLACK = defense_ammo.RING_SLACK
local SPACE_FOR_SPLASH = defense_ammo.SPACE_FOR_SPLASH
local TURRET_CAP = 16 -- the most turrets one call asks for
local MIN_SIZE = 6 -- the smallest shape worth building
local JOIN_TICKS, JOIN_NEAR = 3600 * 60, 20 -- a fortify within this long and this far of an earlier one joins it
local SHRINK = {0.8, 0.65, 0.5} -- the sizes tried, as shares of the one asked, when the walls or turrets can't hold it
-- How far from the center the turrets of a shape stand: a square's corners are 1.42 times its half-side out, and a spot may drift RING_SLACK.
local function shape_reach(shape_name, radius) return (shape_name == "square" and radius * 1.45 or radius) + RING_SLACK + 1 end
local WALL_GAP = defense_ammo.WALL_GAP
local WALL_MAX = defense_ammo.WALL_MAX
local ammo_count = defense_ammo.ammo_count
local ammo_for = defense_ammo.ammo_for
local proto_categories = defense_ammo.proto_categories
local why_not = defense_ammo.why_not
local nearest_enemy = defense_attack.nearest_enemy
local burning = defense_reaction.burning
local hazards_at = defense_reaction.hazards_at

-- Candidate offsets around an ideal point, nearest first (so the spot chosen drifts as little as the ground allows).
local OFFSETS = {}
for dx = -3, 3 do
  for dy = -3, 3 do OFFSETS[#OFFSETS + 1] = {dx, dy} end
end
table.sort(OFFSETS, function(a, b)
  local da, db = a[1] ^ 2 + a[2] ^ 2, b[1] ^ 2 + b[2] ^ 2
  if da ~= db then return da < db end
  if a[1] ~= b[1] then return a[1] < b[1] end
  return a[2] < b[2]
end)
local snap = jobs_place_spot.snapped -- (where the game puts a building asked for at a point)
local function overlaps(p, proto, planned)
  local w, h = proto.tile_width or 1, proto.tile_height or 1
  for _, q in ipairs(planned) do
    if math.abs(p.x - q.x) < (w + q.w) / 2 and math.abs(p.y - q.y) < (h + q.h) / 2 then return true end
  end
  return false
end
-- A spot for `name` near `ideal`, within `slack` of the shape's curve (`dev(p)`: how far a point is from it), clear of what is already
-- planned; nil when none. `claimed` (claims.claimed_in), optional: off claimed ground.
local function find_spot(e, name, ideal, dev, planned, slack, claimed)
  local proto = prototypes.entity[name]
  for _, o in ipairs(OFFSETS) do
    local p = snap(proto, {x = ideal.x + o[1], y = ideal.y + o[2]})
    -- (Why a spot of this plan was refused by a mod's guard: said if nothing is left to build.)
    planned.kept = planned.kept or util.kept_out(e.surface, e.force, name, p)
    if dev(p) <= slack and not overlaps(p, proto, planned) and not (claimed and claimed(proto, p))
      and util.can_build(e.surface, e.force, name, p, 0) and (not arms.needs_power(proto) or arms.powered(e, p, proto))
      and burning(hazards_at(e.surface, p, 6), p, 2) == 0 then
      return p
    end
  end
end
-- (The turret and wall to place are chosen by arms.item_for, the set of turrets by arms.turret_set: one valuation of turret and ammo
-- against the enemies expected.)
local item_for = arms.item_for
-- The center of the threat for facing the defences: the nearest enemy structure or unit, else where the last attack was.
local function bearing_to(rec, center)
  local e = rec.entity
  local enemy = nearest_enemy(e, center, 300)
  local at = enemy and enemy.position or (rec.defense and rec.defense.last and game.tick - rec.defense.last.tick < defense_expect.RECALL_TICKS
    and rec.defense.last.position) or nil
  if not at then return nil, nil end
  return math.atan2(at.y - center.y, at.x - center.x), enemy and enemy.name or "the last attack"
end
-- The own artillery as the ring sees it: each gun's real ranges (the automatic one it shoots at by itself, the longer manual one it only
-- reaches with a flare), its minimum range (the prototype's: a gun can't hit what is nearer), its mode and shells; and whether its AUTOMATIC
-- fire, shells in, covers the band from `near` to `far` tiles round `center` all the way round (16 directions, 3 distances: each point
-- inside some loaded automatic gun's [minimum, automatic range]) - the band the ring's long-range turrets would be there to hold.
local function artillery_cover(e, center, near, far)
  local list, guns = {}, {}
  for _, a in ipairs(M.artillery_of(e)) do
    local auto, manual = M.ranges(a)
    local ok, ap = pcall(function() return gunproto.attack(a.prototype) end)
    local shells = ammo_count(a)
    local min = ok and ap and ap.min_range or 0
    local mode = a.artillery_auto_targeting and "auto" or "manual"
    list[#list + 1] = {at = util.pos(a.position), distance = math.floor(util.distance(a.position, center)), auto_range = math.floor(auto),
      manual_range = math.floor(manual), min_range = min > 0 and min or nil, mode = mode, shells = shells}
    if mode == "auto" and shells > 0 then guns[#guns + 1] = {p = a.position, auto = auto, min = min} end
  end
  local covers = #guns > 0 and far > near
  for k = 0, 15 do
    for _, s in ipairs({near, (near + far) / 2, far}) do
      if not covers then break end
      local pt = {x = center.x + s * math.cos(k * math.pi / 8), y = center.y + s * math.sin(k * math.pi / 8)}
      local hit = false
      for _, g in ipairs(guns) do
        local d = util.distance(g.p, pt)
        if d >= g.min and d <= g.auto then hit = true break end
      end
      covers = hit
    end
  end
  return list, covers
end
-- The spots' ideal places by shape: `n_front` on the curve of size `radius`, `n_back` on a smaller one behind them.
local function back_size(radius) return math.max(1, math.min(math.max(radius - 6, radius * 0.4, 2.5), radius - 1.5)) end

-- How many turrets, where, how big a shape: by the wave. Every stretch of the wall under the fire of two turrets (the wave's attacked
-- side: as many as the walls need to hold until they have killed it, defense_expect.solve), by their real reach (defense_cover); with
-- less than that in hand a smaller shape that closes round what matters (the gun, the chests, a vehicle), never a thin spread.
-- `c`: what M.fortify knows by then. Returns the size: {shape, radius, chosen (places, the attacked side first), to_place, want, layers, solved,
-- layers_short, front_need, dps, wall_item, wall_place, wall_proto}; what falls short is said in c.notes.
local function size_shape(c)
  local e, args, center, theta, shape_name, held, can_have = c.e, c.args, c.center, c.theta, c.shape_name, c.held, c.can_have
  local enemies, expected, existing, can, notes, want, radius, shape = c.enemies, c.expected, c.existing, c.can, c.notes, c.want, c.radius, nil
  local chests, joins, turret, turret_entity = c.chests, c.joins, c.turret, c.turret_entity
  local turret_proto = prototypes.entity[turret_entity]
  local turret_ap = gunproto.attack(turret_proto)
  local wall_item = args.walls ~= false and item_for(e.force, "wall", held, e) or nil
  local wall_place = wall_item and prototypes.item[wall_item].place_result
  local wall_proto = wall_place and prototypes.entity[wall_place.name] or nil
  local walls_afford = wall_item and math.min(can_have(wall_item), WALL_MAX) or 0
  local best_ammo = turret_proto.type ~= "electric-turret" and arms.pick{cats = proto_categories(turret_proto), count = can_have, force = e.force,
    ap = turret_ap, enemies = enemies, turret = turret_entity, holder = false} or nil
  local dps = threat.value_vs(e.force, turret_ap, best_ammo, expected.entries, turret_entity)
  local k_max = math.max(math.min(can + #existing, 10), 2)
  local solved, layers_short
  if expected.n > 0 and wall_proto then solved, layers_short = defense_expect.solve(expected, wall_proto, dps, 3, k_max) end
  local front_need = solved and solved.turrets or (expected.n > 0 and k_max or 2)
  local reach_t = math.max((turret_ap and arms.range_with(turret_ap, best_ammo) or 18) - 1, 4)
  front_need = math.max(front_need, math.min(defense_expect.stop_shelled(e.force, expected, turret_ap, best_ammo, turret_entity, reach_t), k_max, want or k_max))
  local layers = args.layers and math.floor(math.min(math.max(args.layers, 1), defense_expect.MAX_LAYERS))
    or (solved and solved.layers) or ((expected.n > 0 and wall_proto) and defense_expect.MAX_LAYERS or 1)
  local function metric(p)
    local dx, dy = p.x - center.x, p.y - center.y
    if shape_name == "square" then return math.max(math.abs(dx), math.abs(dy)) end
    return math.sqrt(dx * dx + dy * dy)
  end
  local r_min = MIN_SIZE
  for _, ent in ipairs(e.surface.find_entities_filtered{position = center, radius = radius * 1.5 + 2, force = e.force,
    type = {"artillery-turret", "artillery-wagon", "car", "spider-vehicle"}}) do r_min = math.max(r_min, math.ceil(metric(ent.position)) + 2) end
  for _, chest in ipairs(chests) do
    if chest.valid and util.distance(chest.position, center) <= radius * 1.5 + 2 then r_min = math.max(r_min, math.ceil(metric(chest.position)) + 2) end
  end
  r_min = math.min(r_min, radius)
  local standing = {}
  for _, t in ipairs(existing) do standing[#standing + 1] = {x = t.position.x, y = t.position.y} end
  local function evaluate(r, cap)
    local sh = layout.shape(shape_name, center, theta, r)
    sh.radius = r
    return sh, cover.plan(sh, r, r + WALL_GAP, reach_t, front_need, standing, cap, cap < cover.TURRETS and want and math.max(want - #existing, 0) or nil)
  end
  local existing_walls = e.surface.count_entities_filtered{type = {"wall", "gate"}, force = e.force, position = center, radius = shape_reach(shape_name, radius) + WALL_GAP + 2}
  local sizes = {radius}
  if args.radius == nil and not joins then
    for _, f in ipairs(SHRINK) do
      local r = math.floor(radius * f)
      if r >= r_min and r < sizes[#sizes] then sizes[#sizes + 1] = r end
    end
  end
  local plan
  for _, r in ipairs(sizes) do
    local sh, pl = evaluate(r, can)
    shape, plan, radius = sh, pl, r
    local closure = #layout.wall_loop(sh, r + WALL_GAP)
    if pl.met and (not wall_item or closure <= walls_afford + existing_walls) then break end
  end
  local _, full = evaluate(radius, cover.TURRETS)
  local chosen = plan.chosen
  local to_place = math.min(#chosen, can, want and math.max(want - #existing, 0) or #chosen)
  for i = #chosen, to_place + 1, -1 do chosen[i] = nil end
  want = #existing + to_place
  if radius ~= sizes[1] then
    notes[#notes + 1] = "not enough to hold the size asked: a smaller " .. shape_name .. " (size " .. radius .. " instead of " .. sizes[1] ..
      ") that closes round the gun, the chests and the vehicles"
  end
  if not (plan.met and plan.count >= full.count) then
    notes[#notes + 1] = "holds with " .. want .. " turret(s) of the " .. full.count .. " the wave calls for (" .. math.max(full.count - want, 0) ..
      " missing: " .. why_not(e, turret) .. "); the attacked side first, none spread thin"
  end
  return {shape = shape, radius = radius, chosen = chosen, to_place = to_place, want = want, layers = layers, solved = solved, layers_short = layers_short,
    front_need = front_need, dps = dps, wall_item = wall_item, wall_place = wall_place, wall_proto = wall_proto}
end
-- Walls: they close the shape all the way round (a line: its front, with returns), a few tiles outside the turrets, the line first and the
-- attacked side first, then thickened outward (`layers`, by the wave: defense_expect). A tile with something in the way is bridged (the
-- line goes round it, defense_walls); a gate at the back (the farthest tile from the threat) when one can be had, else that tile is
-- left open for the engineer, the owner and vehicles to get through. The line is checked once for leaks and "closes" says what it found.
-- Puts the steps into c.steps and what to know into c.notes; returns how many walls, how many gates, the gate's item and the report.
local function wall_steps(c, size)
  local e, center, theta, shape_name, held, can_have = c.e, c.center, c.theta, c.shape_name, c.held, c.can_have
  local expected, steps, planned, notes = c.expected, c.steps, c.planned, c.notes
  local shape, radius, layers = size.shape, size.radius, size.layers
  local wall_item, wall_place, wall_proto = size.wall_item, size.wall_place, size.wall_proto
  local wall_count, gates, wall_needed = 0, 0, 0
  local gate_item
  local wall_report
  if wall_item then
    local wall_entity = wall_place.name
    local afford = can_have(wall_item)
    local rw = radius + WALL_GAP
    local gate_tile
    if shape_name ~= "line" then
      local loop = layout.wall_loop(shape, rw)
      if #loop > 8 then for _, t in ipairs(loop) do if not gate_tile or t.away > gate_tile.away then gate_tile = t end end end
    end
    local g = item_for(e.force, "gate", held, e)
    if g and gate_tile and can_have(g) > 0 then gate_item = g end
    -- (A unit the enemy here really sends: the biggest of the wave, else what the nearest nest sends, else the first unit prototype by name.)
    local unit_name = expected.biggest and expected.biggest.name or expected.sends
    if not unit_name then unit_name = sorted.keys(prototypes.get_entity_filtered{{filter = "type", type = "unit"}})[1] end
    local ctx = {surface = e.surface, force = e.force, wall = wall_entity, unit = prototypes.entity[unit_name],
      claimed = function(p) return c.claimed(wall_proto, p) end}
    local wp = walls.plan(ctx, shape, rw, layers, gate_tile)
    wall_needed = wp.need
    local n = math.min(afford, WALL_MAX)
    local built, open = {}, {}
    for _, o in ipairs(wp.open) do open[#open + 1] = o end
    if n > 0 then
      for _, p in ipairs(wp.tiles) do
        if wall_count >= n then
          if p.layer == 1 then open[#open + 1] = {x = p.x, y = p.y, why = "no wall left to put there (" .. why_not(e, wall_item) .. ")"} end
        elseif overlaps(p, wall_proto, planned) then
          if p.layer == 1 then open[#open + 1] = {x = p.x, y = p.y, why = "a turret of this plan stands there"} end
        elseif util.kept_out(e.surface, e.force, wall_entity, p) then
          if p.layer == 1 then open[#open + 1] = {x = p.x, y = p.y, why = util.kept_out(e.surface, e.force, wall_entity, p)} end
        else
          steps[#steps + 1] = {action = "place", item = wall_item, x = p.x, y = p.y, tag = "wall", bundle = #steps + 1}
          wall_count = wall_count + 1
          built[#built + 1] = {x = p.x, y = p.y}
        end
      end
      if gate_tile and gate_item then
        local gate_entity = prototypes.item[gate_item].place_result.name
        if not overlaps(gate_tile, prototypes.entity[gate_entity], planned) and not c.claimed(prototypes.entity[gate_entity], gate_tile)
          and util.can_build(e.surface, e.force, gate_entity, gate_tile, 0) then
          local ang = math.atan2(gate_tile.y - center.y, gate_tile.x - center.x)
          local horizontal = math.abs(math.sin(ang)) > 0.7 or (shape_name == "square" and math.abs(gate_tile.y - center.y) > math.abs(gate_tile.x - center.x))
          steps[#steps + 1] = {action = "place", item = gate_item, x = gate_tile.x, y = gate_tile.y, direction = horizontal and "east" or "north", tag = "gate", bundle = #steps + 1}
          gates = gates + 1
          built[#built + 1] = {x = gate_tile.x, y = gate_tile.y}
        end
      end
      if not theta then notes[#notes + 1] = "no enemy nearby to face: the wall starts on the north side" end
      if gate_tile and not gate_item then notes[#notes + 1] = "no gate to be had: one tile at the back is left open for me to get through" end
    elseif afford == 0 then
      notes[#notes + 1] = "no walls: none held and " .. why_not(e, wall_item)
    end
    -- The check, once: what the walls that will stand leave open (water, cliffs and what units can't cross count as closed).
    local leaks = n > 0 and walls.leaks(ctx, shape, rw, layers, built, (gate_tile and not gate_item) and gate_tile or nil) or {}
    local gaps = {}
    for _, o in ipairs(open) do gaps[#gaps + 1] = {at = util.pos(o), why = o.why} end
    for _, l in ipairs(leaks) do
      local known
      for _, g in ipairs(gaps) do if math.abs(g.at.x - l.x) <= 3 and math.abs(g.at.y - l.y) <= 3 then known = true break end end
      if not known then gaps[#gaps + 1] = {at = util.pos(l), why = "open: the flood fill got through here"} end
    end
    local shown = {}
    for i = 1, math.min(#gaps, 5) do shown[i] = gaps[i] end
    wall_report = {item = wall_item, count = wall_count, of = wall_needed, layers = layers, gates = gates > 0 and gates or nil, bridged = wp.detours > 0 and wp.detours or nil,
      closes = (#gaps == 0 and n > 0) and (shape_name ~= "line" and "all the way round" or "its front") or nil,
      open = #gaps > 0 and shown or nil, open_total = #gaps > 5 and #gaps or nil}
    if #gaps > 0 and n > 0 then
      notes[#notes + 1] = "the wall does NOT close: " .. #gaps .. " open stretch(es), the first at " .. serpent.line(shown[1].at) .. " (" .. shown[1].why .. ")"
    end
    if wall_count < wall_needed and n > 0 then
      notes[#notes + 1] = "walls: " .. wall_count .. " of the " .. wall_needed .. " tiles that close the " .. shape_name .. " can be had now (" .. why_not(e, wall_item) .. "); they stand in one stretch where the enemies come first"
    end
  end
  return wall_count, gates, gate_item, wall_report
end
-- Thickness, from the wave: how long a tile lasts against its melee units against how long the turrets in reach need to kill it.
local function wall_thickness(expected, size)
  local wall_item, wall_proto, layers, solved, layers_short = size.wall_item, size.wall_proto, size.layers, size.solved, size.layers_short
  local dps, front_need = size.dps, size.front_need
  local thickness
  if wall_item and expected.n > 0 then
    local life = defense_expect.wall_life(wall_proto, expected)
    local kill = defense_expect.kill_time(expected, dps, front_need)
    thickness = {layers = layers, expected = expected.n, largest = expected.biggest and expected.biggest.name or nil, from = expected.text,
      wall_tile_lasts_s = life ~= math.huge and math.floor(life) or nil, turrets_need_s = math.floor(kill), turrets_in_reach = front_need,
      holds = solved ~= nil, says = string.format("thickness %d: about %d %s expected%s", layers, expected.n, expected.biggest and expected.biggest.name or "enemies",
        solved and "" or (layers_short and (" - " .. layers_short .. " layers would be needed, so more turrets are the answer") or ""))}
    if solved and solved.ranged and solved.ranged > 0 then
      thickness.ranged = "of them " .. math.floor(solved.ranged) .. " shoot or spit over a wall: what stops those is turrets that out-range them, and more of them"
    end
  end
  return thickness
end
-- Plans and starts the job: N gun turrets on a shape (a ring, a square or a line, by the threat and the ground) of size `radius` round
-- (x, y), the long-range ones (with a minimum range) behind, ones with none in front, walls that close it a little further out, ammo in
-- every turret. Never moves the center or the radius (a spot further than RING_SLACK from the curve is skipped, not taken).
function M.fortify(rec, args)
  local e = rec.entity
  local center = {x = args.x, y = args.y}
  local radius = math.floor(math.min(math.max(args.radius or args.default_radius or 8, 3), RADIUS_MAX))
  local want = args.turrets and math.floor(math.min(math.max(args.turrets, 1), TURRET_CAP)) or nil -- (nil: sized by the wave, below)
  local main = e.get_main_inventory()
  -- What is held, and what the gear chests hold and supply brings: the turrets and their ammo are taken from there first when the pack lacks
  -- them, so none stands empty (`take` steps ahead of the places).
  local hand = M.kit.at_hand(rec)
  local packed = function(n) return math.min(main.get_item_count(n), util.turret_spare(e, n)) end
  local held = function(n) return packed(n) + hand.count(n) end
  local takes, taken = {}, {}
  -- Take steps for `need` of an item beyond what the pack holds, from the chests in turn; counts what is already asked.
  local function take_for(item, need)
    local want = math.max(need - packed(item) - (taken[item] or 0), 0)
    local n = #takes
    M.kit.take(rec, hand, item, want, takes, "fortify-take")
    for i = n + 1, #takes do
      takes[i].bundle = "take-" .. item .. "-" .. i - 1
      taken[item] = (taken[item] or 0) + takes[i].count
    end
  end

  local enemies = threat.enemies(e.surface, e.force, center, threat.AROUND)
  local theta, threat_text = bearing_to(rec, center)
  -- (The attack that sent it here: that many enemies are to be shot, however few are in sight now.)
  local last = rec.defense and rec.defense.last
  local wave = last and game.tick - last.tick < defense_expect.RECALL_TICKS and last.attackers or nil
  -- What it answers: the largest of what is in sight, the worst attack remembered, the nests just shelled or round it (defense_expect).
  -- The ammo is sized by that count, and the turrets are judged against the kinds in it as well as the worms and nests in sight.
  local expected = defense_expect.wave(rec, center, args.sendable, args.sendable_unit)
  wave = {n = math.max(wave or 0, expected.n), entries = expected.entries} -- (what the ammo is sized by: defense_ammo.ammo_for)
  do
    local merged = {}
    for _, en in ipairs(enemies) do
      local proto = prototypes.entity[en.name]
      if not (proto and enemies_of.is_roaming(proto.type)) then merged[#merged + 1] = en end
    end
    for _, en in ipairs(expected.entries) do merged[#merged + 1] = en end
    enemies = merged
  end
  -- A second fortify of the same place joins what stands (its size and shape) instead of drawing a second, bigger ring.
  local before = rec.defense and rec.defense.fortify
  local joins = before and args.radius == nil and args.layout == nil and game.tick - before.tick < JOIN_TICKS and util.distance(before, center) <= JOIN_NEAR
  if joins then radius = before.radius end
  local shape_name, shape_why, square_half = layout.choose(e.surface, e.force, center, radius, theta, args.layout or (joins and before.shape) or nil, RADIUS_MAX)
  if shape_name == "square" and square_half and args.radius == nil and not joins then radius = square_half end
  if joins then shape_why = "joins the " .. before.shape .. " of size " .. before.radius .. " that stands here" end
  local shape = layout.shape(shape_name, center, theta, radius)
  local expect = {enemies = enemies, bearing = theta}
  local turret, turret_why = item_for(e.force, "ammo-turret", held, e, center, expect)
  if not turret then
    local tech = arms.turret_research(e.force)
    util.fail("There is no turret I can build here (none held and no turret recipe is researched" ..
      (tech and ": research " .. tech or "") .. ")")
  end
  -- The turrets that cover [0, the longest reach] without a dead zone: the best one, one with no minimum range for the inner band when
  -- it has one, a longer one behind (arms.turret_set). The artillery's real reach (automatic, with its minimum range) over the band the
  -- long one would hold leaves that band to the artillery: the long-range turret is left out.
  local set, _, gap = arms.turret_set(e.force, held, e, center, expect)
  local art_list, art_covers = artillery_cover(e, center, radius + (#set == 2 and set[1].range or 0), radius + (set[#set] and set[#set].range or 0))
  local dropped, art_note
  if art_covers and #set == 2 then
    dropped = set[2].item
    art_note = "the artillery's automatic range covers the outer band: no long-range turret (" .. dropped .. ") is added for it"
    if turret == dropped then turret = set[1].item end
  end
  local turret_entity = prototypes.item[turret].place_result.name
  -- Spacing against splash: spitters' and worms' acid, explosive biters' death blasts, clouds - one splash must not take several turrets.
  -- The ring is widened (unless the owner fixed the radius) so the turrets stand at least a splash diameter apart, as far as their
  -- own reach lets the neighbours still cover each other's front; against melee-only enemies the ring stays tight.
  local splash = threat.splash(enemies)
  local spacing
  local want_est = want or 4
  if splash > 0 and want_est > 1 then
    local need = 2 * splash + 2
    local ap_ok, tap = pcall(function() return gunproto.attack(prototypes.entity[turret_entity]) end)
    local reach = ap_ok and tap and tap.range or 18
    local widest = math.min(RADIUS_MAX, math.max(radius, math.floor(reach * 0.6)))
    local wanted = math.ceil(want_est * need / (2 * math.pi))
    local fixed = args.radius ~= nil
    if not fixed and SPACE_FOR_SPLASH then radius = math.min(math.max(radius, wanted), widest) end
    local apart = 2 * math.pi * radius / want_est
    spacing = {splash_radius = math.floor(splash * 10) / 10, wanted_apart = math.floor(need * 10) / 10, apart = math.floor(apart * 10) / 10, radius = radius,
      why = apart >= need and ("the turrets stand " .. math.floor(apart) .. " tiles apart, a splash (radius " .. math.floor(splash) .. ") covers one") or
        ("the turrets stand " .. math.floor(apart) .. " tiles apart; a splash of radius " .. math.floor(splash) .. " would want " .. math.floor(need) ..
          ", but a wider ring was measured to lose turrets to spitters (the turrets stop covering each other), so the ring stays at the radius asked")}
  else
    spacing = {splash_radius = 0, why = "tight: the enemies expected have no splash (melee or single-target)"}
  end
  shape.radius = radius
  -- Every kind of ammo turret it holds (the primary one first) and the ones of the set: the tougher stand in front, facing the threat,
  -- and the fragile (or long-ranged: the ones that need to live to shoot far, and with a minimum range the ones the enemies must not
  -- reach) behind them, walls in front of all.
  local function toughness(proto) return threat.toughness(proto.get_max_health(), threat.resistances(proto), enemies) end
  local kinds = {}
  local function add_kind(item, count, role)
    local placed = arms.fortify_turret(item)
    if not placed then return end
    for _, k in ipairs(kinds) do if k.item == item then k.role = k.role or role return end end
    local okp, ap = pcall(function() return gunproto.attack(placed) end)
    kinds[#kinds + 1] = {item = item, entity = placed.name, count = count, tough = toughness(placed), range = okp and ap and ap.range or 0,
      min = okp and ap and ap.min_range or 0, role = role}
  end
  local function can_have(item) return held(item) + handcraft.count(e, item) end
  add_kind(turret, can_have(turret))
  for _, entry in ipairs(set) do
    if entry.item ~= dropped then add_kind(entry.item, can_have(entry.item), entry.role) end
  end
  for _, st in ipairs(main.get_contents()) do
    if st.name ~= dropped then add_kind(st.name, st.count) end
  end
  do
    local have = {}
    for _, k in ipairs(kinds) do if k.count > 0 then have[#have + 1] = k end end
    if #have > 0 then kinds = have end
  end
  table.sort(kinds, function(a, b) if a.tough ~= b.tough then return a.tough > b.tough end return a.item < b.item end)
  local existing = {}
  -- (Standing already: ammo turrets, loaded here or not yet, and any other turret that can fire.)
  for _, t in ipairs(e.surface.find_entities_filtered{type = arms.DEFENDER_TYPES, force = e.force, position = center, radius = shape_reach(shape_name, radius)}) do
    if t.type == "ammo-turret" or arms.can_fire(t) then existing[#existing + 1] = t end
  end
  table.sort(existing, function(a, b) return a.unit_number < b.unit_number end)
  local can = 0
  for _, k in ipairs(kinds) do can = can + k.count end
  local notes = {}

  local ctx = {e = e, args = args, center = center, theta = theta, shape_name = shape_name, held = held, can_have = can_have, chests = hand.chests, joins = joins,
    enemies = enemies, expected = expected, existing = existing, can = can, notes = notes, want = want, radius = radius, turret = turret, turret_entity = turret_entity}
  local size = size_shape(ctx)
  local chosen, to_place = size.chosen, size.to_place
  shape, radius, want = size.shape, size.radius, size.want

  local planned, steps, skipped_plan = {}, {}, {}
  for _, t in ipairs(existing) do planned[#planned + 1] = {x = t.position.x, y = t.position.y, w = t.prototype.tile_width, h = t.prototype.tile_height} end
  -- Which kind stands where: a turret with a minimum range stands behind (when one without it stands in front: its dead zone is then
  -- covered), the rest in front, the toughest first from the threat round to the one farthest from it.
  local front_kinds, back_kinds = {}, {}
  for _, k in ipairs(kinds) do
    if k.min > 0 then back_kinds[#back_kinds + 1] = k else front_kinds[#front_kinds + 1] = k end
  end
  if #front_kinds == 0 then front_kinds, back_kinds = back_kinds, {} end
  -- The places: `want` of them round the shape, the first facing the threat; the ones for the turrets still to come are used (those standing
  -- count among the wanted). With several kinds they are taken from the one nearest the threat round to the one farthest from it: the
  -- front kinds first, the ones with a minimum range last, and pulled in toward the center (the band behind), so what they cannot hit
  -- close up is covered by the front ones.
  local mixed = #back_kinds > 0 and #front_kinds > 0 and to_place >= 2
  local layered = #kinds >= 2 and to_place >= 2
  if layered then
    local function away(p) return math.abs(((math.atan2(p.y - center.y, p.x - center.x) - shape.theta + math.pi) % (2 * math.pi)) - math.pi) end
    table.sort(chosen, function(a, b) return away(a) < away(b) end)
  end
  local counts, front_have, back_have = {}, 0, 0
  for _, k in ipairs(kinds) do counts[k.item] = k.count end
  for _, k in ipairs(front_kinds) do front_have = front_have + k.count end
  for _, k in ipairs(back_kinds) do back_have = back_have + k.count end
  local function next_kind(list)
    for _, k in ipairs(list) do if counts[k.item] > 0 then counts[k.item] = counts[k.item] - 1 return k end end
    return nil
  end
  local n_back = 0
  if mixed then n_back = math.max(math.min(back_have, math.max(math.floor(to_place / 3), to_place - front_have)), 1) end
  n_back = math.min(n_back, to_place - 1)
  local back_r = back_size(radius)
  local front_dev, back_dev = layout.deviation(shape, radius), layout.deviation(shape, back_r)
  local slots = {}
  for i = 1, to_place do
    local p = chosen[i]
    if i > to_place - n_back then
      local k = next_kind(back_kinds) or back_kinds[1]
      local f = back_r / radius
      slots[#slots + 1] = {ideal = {x = center.x + (p.x - center.x) * f, y = center.y + (p.y - center.y) * f}, kind = k, dev = back_dev, band = "back"}
    else
      local k = layered and (next_kind(front_kinds) or front_kinds[1]) or kinds[1]
      slots[#slots + 1] = {ideal = p, kind = k, dev = front_dev, band = "front"}
    end
  end
  -- The room each turret's ammo has for a blast (arms.blast_room): the dead zone's edge, the other turrets of the plan and standing ones.
  local others = {}
  for _, t in ipairs(existing) do others[#others + 1] = {x = t.position.x, y = t.position.y, r = util.body_radius(t.prototype)} end
  for _, sl in ipairs(slots) do others[#others + 1] = {x = sl.ideal.x, y = sl.ideal.y, r = util.body_radius(prototypes.entity[sl.kind.entity])} end
  local function room_of(kind)
    local room
    for _, sl in ipairs(slots) do
      if sl.kind == kind then
        local r = arms.blast_room(prototypes.entity[kind.entity], sl.ideal, others)
        room = room and math.min(room, r) or r
      end
    end
    return room or arms.turret_room(kind.entity)
  end
  -- (A couple of strong magazines left over don't beat plenty of weaker ones: enough for every turret, then for one.)
  local electric = prototypes.entity[turret_entity].type == "electric-turret"
  local each, enemies_near = AMMO_START, 0
  local primary_kind
  for _, k in ipairs(kinds) do if k.item == turret then primary_kind = k end end
  -- (The ammo by what it does against the enemies expected, as the turret was chosen; one 15% better doesn't replace what is held. Ammo
  -- whose blast doesn't fit in the room its turret has is never taken: the turrets stand where the enemies come.)
  local ammo, off_ammo, source
  if not electric then
    local ctx = arms.turret_ctx(e.force, prototypes.entity[turret_entity], {enemies = enemies, room = primary_kind and room_of(primary_kind) or nil})
    ctx.e, ctx.full, ctx.recipe, ctx.holder = e, {AMMO_START * math.max(to_place, 1), AMMO_START}, true, {get_item_count = held}
    ammo, source = arms.supply(ctx)
    if not ammo then
      local _, _, _, off = arms.pick{cats = ctx.cats, count = function(n) return can_have(n) end, force = e.force, ap = ctx.ap, enemies = enemies,
        turret = turret_entity, room = ctx.room, holder = false}
      off_ammo = off
    end
  end
  if ammo then each, enemies_near = ammo_for(e, ammo, turret_entity, center, math.max(want, 1), wave) end
  -- The best ammo held (the supply above wants as many of ONE kind as there are turrets, so a few of a better kind lost to plenty of a
  -- weaker one) goes to the turrets of the attacked side as far as it goes, the rest get the plenty.
  local premium, premium_n, premium_each, premium_used = nil, 0, 0, 0
  if ammo and not electric then
    local pctx = arms.turret_ctx(e.force, prototypes.entity[turret_entity], {enemies = enemies, room = primary_kind and room_of(primary_kind) or nil})
    pctx.count, pctx.holder = held, false
    local name = arms.pick(pctx)
    if name and name ~= ammo and held(name) > 0 then
      premium = name
      premium_each = ammo_for(e, name, turret_entity, center, math.max(want, 1), wave)
      premium_n = math.floor(held(name) / math.max(premium_each, 1))
    end
  end
  -- (Only a recipe for it: nobody has it and nothing here makes it, so it says that instead of naming it as the turrets' ammo.)
  local unheld = source == "recipe"
  if not ammo and not electric then
    notes[#notes + 1] = off_ammo and ("no ammo for the " .. turret .. " is safe where it stands: " .. off_ammo.ammo .. " would reach " .. off_ammo.hits .. "; they stand empty")
      or "no ammo for the turrets can be made yet: they will stand empty"
  end

  local spots, spot_kind, spot_band = {}, {}, {}
  -- (Whose ground: turrets and walls stay, so they keep off what is planned or reserved. With spots outside it for less than half of
  -- the turrets, standing ones counted, that wouldn't hold: the ones without a spot stand on it, and it says so.)
  local claimed = claims.claimed_in(rec, geometry.box_around(center, RADIUS_MAX + 24))
  local function needs_power(kind) return arms.needs_power(prototypes.entity[kind.entity]) end
  local unpowered = false
  local function place_slots(list, avoid)
    local left = {}
    for _, sl in ipairs(list) do
      local p = find_spot(e, sl.kind.entity, sl.ideal, sl.dev, planned, RING_SLACK, avoid)
      -- (Where no pole with power reaches, a spare turret that needs none stands instead.)
      if not p and needs_power(sl.kind) then
        for _, k in ipairs(kinds) do
          if not needs_power(k) and counts[k.item] > 0 then
            p = find_spot(e, k.entity, sl.ideal, sl.dev, planned, RING_SLACK, avoid)
            if p then counts[k.item], sl.kind = counts[k.item] - 1, k break end
          end
        end
      end
      if p then
        local box = prototypes.entity[sl.kind.entity]
        planned[#planned + 1] = {x = p.x, y = p.y, w = box.tile_width, h = box.tile_height}
        spots[#spots + 1] = p
        spot_kind[#spots] = sl.kind
        spot_band[#spots] = sl.band
      else
        left[#left + 1] = sl
        unpowered = unpowered or needs_power(sl.kind)
        skipped_plan[#skipped_plan + 1] = {tag = "turret", near = util.pos(sl.ideal),
          why = "no free spot within " .. RING_SLACK .. " tiles of the " .. shape_name .. (avoid and ", off planned ground" or "") ..
            (needs_power(sl.kind) and (" where a pole with power reaches (" .. sl.kind.item .. " needs power)") or "")}
      end
    end
    return left
  end
  local left = place_slots(slots, claimed)
  if (#spots + #existing) * 2 < #slots + #existing then
    skipped_plan = {}
    local before = #spots
    place_slots(left, nil)
    local taken = 0
    for si = before + 1, #spots do
      if claimed(prototypes.entity[spot_kind[si].entity], spots[si]) then
        if taken == 0 then claims.say_taken(rec, spot_kind[si].entity, spots[si]) end
        taken = taken + 1
      end
    end
    if taken > 0 then
      notes[#notes + 1] = "there was no room to hold outside planned ground: " .. taken .. " of the turrets stand on it"
    end
  end
  local blocked_ammo = {}
  local need_items = {}
  for si, p in ipairs(spots) do
    -- (One with a narrow arc looks outward.)
    local kind = spot_kind[si] or kinds[1]
    local ok, ap = pcall(function() return gunproto.attack(prototypes.entity[kind.entity]) end)
    -- (Toward the threat when it is known - a turret behind the front ones faces the same way they do, its arc being all it has; else outward.)
    local facing
    if ok and ap and (ap.turn_range or 1) < 1 then
      local dx, dy
      if theta then dx, dy = math.cos(theta), math.sin(theta) else dx, dy = p.x - center.x, p.y - center.y end
      -- (The nearest of the 4, 8 or 16 directions its prototype can face: a mod's diagonal turrets.)
      facing = util.direction_name(util.facing(prototypes.entity[kind.entity], dx, dy))
    end
    steps[#steps + 1] = {action = "place", item = kind.item, x = p.x, y = p.y, direction = facing, tag = "turret", bundle = #steps + 1}
    need_items[kind.item] = (need_items[kind.item] or 0) + 1
    local kind_ammo, kind_each = ammo, each
    if prototypes.entity[kind.entity].type ~= "ammo-turret" then kind_ammo = nil end
    if premium and kind.item == turret and premium_used < premium_n then kind_ammo, kind_each, premium_used = premium, premium_each, premium_used + 1 end
    if kind.item ~= turret and prototypes.entity[kind.entity].type == "ammo-turret" then
      local kctx = arms.turret_ctx(e.force, prototypes.entity[kind.entity], {enemies = enemies, room = room_of(kind)})
      kctx.holder, kctx.e, kctx.least = {get_item_count = held}, e, AMMO_START
      local name, _, _, off = arms.pick(kctx)
      kind_ammo = name
      if not kind_ammo then kctx.least = 1; kind_ammo, _, _, off = arms.pick(kctx) end
      if not kind_ammo and off then blocked_ammo[kind.item] = off end
      if kind_ammo then kind_each = ammo_for(e, kind_ammo, kind.entity, center, math.max(want, 1), wave) end
    end
    if kind_ammo then
      steps[#steps + 1] = {action = "insert", item = kind_ammo, count = kind_each, x = p.x, y = p.y, tag = "ammo", bundle = #steps}
      need_items[kind_ammo] = (need_items[kind_ammo] or 0) + kind_each
    end
  end
  for item, off in pairs(blocked_ammo) do
    notes[#notes + 1] = "no ammo for the " .. item .. " is safe where it stands: " .. off.ammo .. " would reach " .. off.hits
  end
  -- Turrets already standing are topped up (with ammo whose blast fits where each stands).
  for _, t in ipairs(existing) do
    if t.type == "ammo-turret" then
      local standing = arms.turret_ctx(e.force, t.prototype, {surface = e.surface, at = t.position, self = t, enemies = {}})
      local name = ammo
      -- (The turret chosen takes none - it is electric: what suits this one.)
      if not name and standing then
        standing.holder, standing.e, standing.least = {get_item_count = held}, e, 1
        name = arms.pick(standing)
      end
      local n = ammo_count(t)
      if name and standing and n < each and not arms.too_wide(name, standing.room) then
        steps[#steps + 1] = {action = "insert", item = name, count = each - n, x = t.position.x, y = t.position.y, tag = "ammo", bundle = #steps + 1}
        need_items[name] = (need_items[name] or 0) + (each - n)
      end
    end
  end

  if unheld then
    local empty = 0
    for si in ipairs(spots) do if (spot_kind[si] or kinds[1]).item == turret then empty = empty + 1 end end
    for _, t in ipairs(existing) do if t.type == "ammo-turret" and ammo_count(t) == 0 then empty = empty + 1 end end
    if empty > 0 then notes[#notes + 1] = "nobody has " .. ammo .. " and I lack what it is made of: " .. empty .. " turret(s) stand empty until it can be made" end
  end
  ctx.steps, ctx.planned, ctx.claimed = steps, planned, claimed
  local wall_item = size.wall_item
  local wall_count, gates, gate_item, wall_report = wall_steps(ctx, size)
  local thickness = wall_thickness(expected, size)

  -- What the pack lacks and a chest holds is taken first.
  local names = sorted.keys(need_items)
  for _, item in ipairs(names) do take_for(item, need_items[item]) end
  if wall_item and wall_count > 0 then take_for(wall_item, wall_count) end
  if gate_item and gates > 0 then take_for(gate_item, gates) end
  if #takes > 0 and #steps > 0 then
    -- (A bundle is the position of its first step: they all move down by the steps put in front.)
    for _, st in ipairs(steps) do if type(st.bundle) == "number" then st.bundle = st.bundle + #takes end end
    for i = #takes, 1, -1 do table.insert(steps, 1, takes[i]) end
  end
  if #steps == 0 then
    util.fail("Nothing to build at " .. serpent.line(util.pos(center)) .. ": " ..
      (#existing >= want and (#existing .. " turret(s) are already within " .. radius .. " tiles and loaded") or
        (#skipped_plan > 0 and ("no free spot on the " .. shape_name .. (unpowered and " where a pole with power reaches (" .. turret .. " needs power)" or "")) or "no turret can be afforded")) ..
      (planned.kept and ("; " .. planned.kept) or "") .. (#notes > 0 and ("; " .. table.concat(notes, "; ")) or ""))
  end
  local describe = "fortifying " .. serpent.line(util.pos(center)) .. " (" .. shape_name .. ") size " .. radius .. ": " .. #spots .. " " .. turret ..
    (wall_count > 0 and (", " .. wall_count .. " " .. wall_item) or "")
  local started = jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "fortify", describe = describe})
  rec.defense = rec.defense or {}
  rec.defense.fortify = {x = center.x, y = center.y, radius = radius, tick = game.tick, turrets = want, shape = shape_name, reach = shape_reach(shape_name, radius), recorded = true}
  places.ring(rec, center, shape_reach(shape_name, radius), want)
  started.center, started.radius = util.pos(center), radius
  started.layout = {shape = shape_name, why = shape_why, facing_threat = theta and true or false}
  started.turrets = {item = turret, spots = (function() local o = {} for i, p in ipairs(spots) do o[i] = util.pos(p) end return o end)(),
    already = #existing > 0 and #existing or nil, ammo = not unheld and ammo or nil, ammo_each = not unheld and ammo and each or nil,
    best_ammo = premium and {ammo = premium, turrets = premium_used, each = premium_each} or nil,
    ammo_for = ammo and (enemies_near > 0 and ("about " .. enemies_near .. " enemies near") or "no enemy near: the floor") or nil}
  started.walls = wall_report
  started.thickness = thickness
  started.expected = {enemies = expected.n, from = expected.text}
  started.facing = theta and threat_text or nil
  started.turret_choice = turret_why
  started.spacing = spacing
  do
    local roles = {}
    for _, entry in ipairs(set) do
      roles[#roles + 1] = entry.item .. " " .. entry.role .. " (reach " .. math.floor(entry.min) .. "-" .. math.floor(entry.range) .. ")"
    end
    started.coverage = {set = #roles > 0 and roles or nil, gap = gap and ("no turret reaches " .. gap.from .. "-" .. gap.to .. " tiles from itself") or nil,
      note = art_note}
  end
  started.artillery = #art_list > 0 and art_list or nil
  if #front_kinds + #back_kinds >= 2 then
    local by = {}
    for si, p in ipairs(spots) do
      local k = spot_kind[si]
      by[#by + 1] = k.item .. " (" .. spot_band[si] .. ") at " .. serpent.line(util.pos(p))
    end
    started.layers = {order = (function() local o = {} for _, k in ipairs(kinds) do o[#o + 1] = k.item .. " (toughness " .. math.floor(k.tough) .. ", reach " .. math.floor(k.min) .. "-" .. math.floor(k.range) .. ")" end return o end)(), placed = by,
      note = "the tougher kinds in front, facing the threat; the ones with a minimum range behind them; walls outside all"}
  end
  started.skipped = #skipped_plan > 0 and skipped_plan or nil
  started.note = #notes > 0 and table.concat(notes, "; ") or nil
  started.automation = "Placed and loaded by hand by me; I top the turrets up from my inventory, chests or crafted magazines while idle. Nothing feeds them by belt."
  return started
end
jobs.on_defense_finished = function(rec, job, ok, result)
  local d = rec.defense or {}
  rec.defense = d
  if job.defense == "arm" then d.arm_done = game.tick end
  -- The turrets round a gun are up (or were not): the volley it waited for starts, with how the hold went.
  if job.defense == "fortify" and job.then_fire then
    local fire = job.then_fire
    local r = ok and jobs.defense_result(rec, job) or {}
    fire.held = {turrets_loaded = r.turrets_loaded or 0, ammo_put_in = r.ammo_put_in, skipped = r.skipped_total, not_built = (not ok) and "the fortify job failed" or nil}
    local why = M.start_volley(rec, fire, job)
    if why then util.emit(rec.id, "job_failed", {job = job.describe, reason = why}) end
    return true
  end
  if job.looks_for then return defense_look.over(rec, job, ok, result) end
  if job.defense == "arty" then
    local n = 0
    for _, a in ipairs(M.artillery_of(rec.entity)) do n = n + ammo_count(a) end
    local out = {shells_in_the_artillery = n}
    -- (Placed and loaded by the tool's own plan: a volley of flares, which says how it ended as its own job.)
    if ok and job.then_fire and job.then_fire.volley then
      local why = M.start_volley(rec, job.then_fire, job)
      if why then util.emit(rec.id, "job_failed", {job = job.describe, reason = why}) end
      return true
    end
    -- (fortify's gun is up: the turrets and walls round it.)
    if ok and job.then_fortify then
      local round, why = job.then_fortify, nil
      for _, s in ipairs(job.skipped or {}) do
        if s.tag == "artillery" then why = "the artillery couldn't be placed, so nothing was fortified: " .. M.short(s.why) end
      end
      if not why then
        local started, res = pcall(M.fortify_tool, rec, round)
        if not started then util.unexpected("fortify", res) end
        if not started then why = "the artillery stands at " .. serpent.line({x = round.x, y = round.y}) .. ", but no turrets or walls round it: " .. tostring(type(res) == "table" and res.message or res) end
      end
      if why then util.emit(rec.id, "job_failed", {job = job.describe, reason = why}) end
      return true
    end
    if ok and job.then_fire then
      local fired, res = pcall(M.artillery, rec, {mode = "fire", x = job.then_fire.x, y = job.then_fire.y, count = job.then_fire.count})
      if not fired then util.unexpected("artillery", res) end
      out.fired = fired and res or nil
      out.not_fired = (not fired) and tostring(type(res) == "table" and res.message or res) or nil
    end
    util.emit(rec.id, ok and "job_done" or "job_failed", {job = job.describe, result = ok and out or nil, reason = (not ok) and result or nil})
    return true
  end
  if job.defense == "upkeep" then
    -- (A step that can't be done waits longer each time in a row, up to a minute: never the same walk every few seconds for ever.)
    d.skips = job.skipped and #job.skipped > 0 and (d.skips or 0) + 1 or nil
    if d.skips then d.next_upkeep = game.tick + math.min(600 * 2 ^ (d.skips - 1), 3600) end
    jobs.go_on(rec, job.aside_upkeep)
    return true
  end
  -- The kit's restocking from chests: quiet; a failure waits a while.
  if job.defense == "kit" then
    if job.skipped and #job.skipped > 0 then d.kit_next = game.tick + 3600 end
    return true
  end
  -- A job that armed first (`clear`) goes on once the loadout is fetched.
  if job.defense == "arm" and job.then_job and ok then
    job.then_job.armed = job.arm_report and job.arm_report.equipped
    jobs.go_on(rec, job.then_job)
    -- (A clear says it all itself; a follow or a come would lose the arm's result - the gear it missed - so that is told.)
    return job.then_job.kind == "clear"
  end
  -- An arm that failed while another job waited for it: that job is named as lost, not left to vanish.
  if job.defense == "arm" and job.then_job and not ok then
    jobs.fail_waiting(rec, job.then_job, "arming failed first: " .. tostring(type(result) == "table" and result.message or result))
  end
  -- Fended off (or given up on): what it was doing goes on from where it was.
  if job.defense == "evade" then
    jobs.go_on(rec, job.aside)
    return true
  end
  -- Repairs are quiet; what was done is in the status.
  if job.defense == "repair" then
    d.last_repair = {tick = game.tick, ok = ok, result = ok and result or nil, why = (not ok) and tostring(result) or nil}
    if not ok then d.next_repair = game.tick + 1800 end
    return true
  end
  return false
end

---------------------------------------------------------------------------
-- Ammo upkeep: owned turrets and artillery are kept loaded when the engineer is idle

return {item_for = item_for}
