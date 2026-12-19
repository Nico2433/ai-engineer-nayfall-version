-- Defense fortify: the turret and wall ring (spots, turret choice) and the result hooks of the tolerant jobs.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local jobs_chests = require("scripts.job.jobs_chests")
local jobs_place_spot = require("scripts.job.jobs_place_spot")
local threat = require("scripts.combat.threat")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.combat.arms")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_attack = require("scripts.combat.defense_attack")
local defense_reaction = require("scripts.combat.defense_reaction")
local layout = require("scripts.combat.defense_layout")
local AMMO_START = defense_ammo.AMMO_START
local RADIUS_MAX = defense_ammo.RADIUS_MAX
local RING_SLACK = defense_ammo.RING_SLACK
local SPACE_FOR_SPLASH = defense_ammo.SPACE_FOR_SPLASH
local TURRET_CAP, ENEMIES_PER_TURRET = 16, 12 -- (the most it asks for, and how many expected enemies one turret answers)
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
-- planned; nil when none.
local function find_spot(e, name, ideal, dev, planned, slack)
  local proto = prototypes.entity[name]
  for _, o in ipairs(OFFSETS) do
    local p = snap(proto, {x = ideal.x + o[1], y = ideal.y + o[2]})
    if dev(p) <= slack and not overlaps(p, proto, planned)
      and util.can_build(e.surface, e.force, name, p, 0) and (not arms.needs_power(proto) or arms.powered(e, p))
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
  local at = enemy and enemy.position or (rec.defense and rec.defense.last and game.tick - rec.defense.last.tick < 10 * 3600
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
    local ok, ap = pcall(function() return a.prototype.attack_parameters end)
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

-- Plans and starts the job: N gun turrets on a shape (a ring, a square or a line, by the threat and the ground) of size `radius` round
-- (x, y), the long-range ones (with a minimum range) behind, ones with none in front, walls that close it a little further out, ammo in
-- every turret. Never moves the center or the radius (a spot further than RING_SLACK from the curve is skipped, not taken).
function M.fortify(rec, args)
  local e = rec.entity
  local center = {x = args.x, y = args.y}
  local radius = math.floor(math.min(math.max(args.radius or args.default_radius or 8, 3), RADIUS_MAX))
  local want = math.floor(math.min(math.max(args.turrets or 4, 1), TURRET_CAP))
  local main = e.get_main_inventory()
  -- What is held, and what the kit chests (and the ones the owner pointed at) hold: the turrets and their ammo are taken from them first
  -- when the pack lacks them, so none stands empty (`take` steps ahead of the places).
  local chests = (M.kit and M.kit.chests_near) and M.kit.chests_near(rec) or {}
  local function in_chests(n)
    local sum = 0
    for _, c in ipairs(chests) do sum = sum + c.get_item_count({name = n, quality = "normal"}) end
    return sum
  end
  local held = function(n) return main.get_item_count(n) + in_chests(n) end
  local packed = function(n) return main.get_item_count(n) end
  local takes, taken = {}, {}
  -- Take steps for `need` of an item beyond what the pack holds, from the chests in turn; counts what is already asked.
  local function take_for(item, need)
    local want = math.max(need - packed(item) - (taken[item] or 0), 0)
    for _, st in ipairs(jobs_chests.take_from(chests, item, want, "fortify-take")) do
      st.group = "take-" .. item .. "-" .. #takes
      takes[#takes + 1] = st
      taken[item] = (taken[item] or 0) + st.count
    end
  end

  local enemies = threat.enemies(e.surface, e.force, center, 100)
  local theta, threat_text = bearing_to(rec, center)
  -- (The attack that sent it here: that many enemies are to be shot, however few are in sight now.)
  local last = rec.defense and rec.defense.last
  local wave = last and game.tick - last.tick < 10 * 3600 and last.attackers or nil
  -- Not asked for a number: as many as the enemies expected call for (the ones in sight, or the attack that sent it here), not the default
  -- four (of which the ones already standing take their share: three new ones against two hundred attackers was this).
  if args.turrets == nil then
    local seen = 0
    for _, en in ipairs(enemies) do seen = seen + (en.weight or 1) end
    local expected = math.max(wave or 0, seen)
    want = math.floor(math.min(math.max(math.ceil(expected / ENEMIES_PER_TURRET), want), TURRET_CAP))
  end
  -- (A ring that takes that many: about three tiles of it for each.)
  if args.radius == nil and want > 8 then radius = math.min(math.max(radius, math.ceil(want * 3 / (2 * math.pi))), RADIUS_MAX) end
  local shape_name, shape_why, square_half = layout.choose(e.surface, e.force, center, radius, theta, args.layout, RADIUS_MAX)
  if shape_name == "square" and square_half and args.radius == nil then radius = square_half end
  local shape = layout.shape(shape_name, center, theta, radius)
  local expect = {enemies = enemies, bearing = theta}
  local turret, turret_why = item_for(e.force, "ammo-turret", held, e, center, expect)
  if not turret then
    util.fail("There is no turret I can build here (none held and no turret recipe is researched" ..
      (e.force.recipes["gun-turret"] and ": research gun-turret" or "") .. ")")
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
  if splash > 0 and want > 1 then
    local need = 2 * splash + 2
    local ap_ok, tap = pcall(function() return prototypes.entity[turret_entity].attack_parameters end)
    local reach = ap_ok and tap and tap.range or 18
    local widest = math.min(RADIUS_MAX, math.max(radius, math.floor(reach * 0.6)))
    local wanted = math.ceil(want * need / (2 * math.pi))
    local fixed = args.radius ~= nil
    if not fixed and SPACE_FOR_SPLASH then radius = math.min(math.max(radius, wanted), widest) end
    local apart = 2 * math.pi * radius / want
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
    local ok, placed = pcall(function() return prototypes.item[item].place_result end)
    if not (ok and placed and placed.type == "ammo-turret") then return end
    for _, k in ipairs(kinds) do if k.item == item then k.role = k.role or role return end end
    local okp, ap = pcall(function() return placed.attack_parameters end)
    kinds[#kinds + 1] = {item = item, entity = placed.name, count = count, tough = toughness(placed), range = okp and ap and ap.range or 0,
      min = okp and ap and ap.min_range or 0, role = role}
  end
  local function can_have(item) return held(item) + ((e.force.recipes[item] and e.force.recipes[item].enabled) and e.get_craftable_count(item) or 0) end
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
  for _, t in ipairs(e.surface.find_entities_filtered{type = "ammo-turret", force = e.force, position = center, radius = radius + RING_SLACK + 1}) do
    existing[#existing + 1] = t
  end
  table.sort(existing, function(a, b) return a.unit_number < b.unit_number end)
  local to_place = math.max(want - #existing, 0)
  local can = 0
  for _, k in ipairs(kinds) do can = can + k.count end
  local notes = {}
  if to_place > can then
    notes[#notes + 1] = "only " .. can .. " of " .. to_place .. " new turret(s) can be afforded now (" .. why_not(e, turret) .. ")"
    to_place = can
  end

  local planned, steps, skipped_plan = {}, {}, {}
  for _, t in ipairs(existing) do planned[#planned + 1] = {x = t.position.x, y = t.position.y, w = 2, h = 2} end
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
  local pts = layout.points(shape, radius, math.max(want, 1))
  local chosen = {}
  for i = 1, to_place do chosen[i] = pts[i] end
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
  for _, t in ipairs(existing) do others[#others + 1] = {x = t.position.x, y = t.position.y, r = 1} end
  for _, sl in ipairs(slots) do others[#others + 1] = {x = sl.ideal.x, y = sl.ideal.y, r = util.body_radius(prototypes.entity[sl.kind.entity])} end
  local function room_of(kind, only)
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
  local ammo, off_ammo
  if not electric then
    local ctx = {e = e, cats = proto_categories(prototypes.entity[turret_entity]), force = e.force, ap = prototypes.entity[turret_entity].attack_parameters,
      enemies = enemies, turret = turret_entity, full = {AMMO_START * math.max(to_place, 1), AMMO_START}, recipe = true, holder = {get_item_count = held},
      room = primary_kind and room_of(primary_kind) or nil}
    ammo = arms.supply(ctx)
    if not ammo then
      local _, _, _, off = arms.pick{cats = ctx.cats, count = function(n) return can_have(n) end, force = e.force, ap = ctx.ap, enemies = enemies,
        turret = turret_entity, room = ctx.room, holder = false}
      off_ammo = off
    end
  end
  if ammo then each, enemies_near = ammo_for(e, ammo, turret_entity, center, math.max(want, 1), wave) end
  if not ammo and not electric then
    notes[#notes + 1] = off_ammo and ("no ammo for the " .. turret .. " is safe where it stands: " .. off_ammo.ammo .. " would reach " .. off_ammo.hits .. "; they stand empty")
      or "no ammo for the turrets can be made yet: they will stand empty"
  end

  local spots, spot_kind, spot_band = {}, {}, {}
  for _, sl in ipairs(slots) do
    local p = find_spot(e, sl.kind.entity, sl.ideal, sl.dev, planned, RING_SLACK)
    if p then
      planned[#planned + 1] = {x = p.x, y = p.y, w = 2, h = 2}
      spots[#spots + 1] = p
      spot_kind[#spots] = sl.kind
      spot_band[#spots] = sl.band
    else
      skipped_plan[#skipped_plan + 1] = {tag = "turret", near = util.pos(sl.ideal), why = "no free spot within " .. RING_SLACK .. " tiles of the " .. shape_name}
    end
  end
  local blocked_ammo = {}
  local need_items = {}
  for si, p in ipairs(spots) do
    -- (One with a narrow arc looks outward.)
    local kind = spot_kind[si] or kinds[1]
    local ok, ap = pcall(function() return prototypes.entity[kind.entity].attack_parameters end)
    -- (Toward the threat when it is known - a turret behind the front ones faces the same way they do, its arc being all it has; else outward.)
    local facing
    if ok and ap and (ap.turn_range or 1) < 1 then
      local dx, dy
      if theta then dx, dy = math.cos(theta), math.sin(theta) else dx, dy = p.x - center.x, p.y - center.y end
      -- (The nearest of the 4, 8 or 16 directions its prototype can face: a mod's diagonal turrets.)
      facing = util.direction_name(util.facing(prototypes.entity[kind.entity], dx, dy))
    end
    steps[#steps + 1] = {action = "place", item = kind.item, x = p.x, y = p.y, direction = facing, tag = "turret", group = #steps + 1}
    need_items[kind.item] = (need_items[kind.item] or 0) + 1
    local kind_ammo, kind_each = ammo, each
    if kind.item ~= turret then
      local kcats = proto_categories(prototypes.entity[kind.entity])
      local kctx = {holder = {get_item_count = held}, cats = kcats, force = e.force, ap = prototypes.entity[kind.entity].attack_parameters, enemies = enemies, turret = kind.entity,
        e = e, room = room_of(kind)}
      kctx.least = AMMO_START
      local name, _, _, off = arms.pick(kctx)
      kind_ammo = name
      if not kind_ammo then kctx.least = 1; kind_ammo, _, _, off = arms.pick(kctx) end
      if not kind_ammo and off then blocked_ammo[kind.item] = off end
      if kind_ammo then kind_each = ammo_for(e, kind_ammo, kind.entity, center, math.max(want, 1), wave) end
    end
    if kind_ammo then
      steps[#steps + 1] = {action = "insert", item = kind_ammo, count = kind_each, x = p.x, y = p.y, tag = "ammo", group = #steps}
      need_items[kind_ammo] = (need_items[kind_ammo] or 0) + kind_each
    end
  end
  for item, off in pairs(blocked_ammo) do
    notes[#notes + 1] = "no ammo for the " .. item .. " is safe where it stands: " .. off.ammo .. " would reach " .. off.hits
  end
  -- Turrets already standing are topped up (with ammo whose blast fits where each stands).
  if ammo then
    for _, t in ipairs(existing) do
      local n = ammo_count(t)
      local ap_ok, ap = pcall(function() return t.prototype.attack_parameters end)
      local fits = not arms.too_wide(ammo, arms.blast_room(t.prototype, t.position, arms.neighbours(e.surface, e.force, t.position, (ap_ok and ap and ap.range or 0) + 4, t)))
      if n < each and fits then
        steps[#steps + 1] = {action = "insert", item = ammo, count = each - n, x = t.position.x, y = t.position.y, tag = "ammo", group = #steps + 1}
        need_items[ammo] = (need_items[ammo] or 0) + (each - n)
      end
    end
  end

  -- Walls: they close the shape all the way round (a line: its front, with returns), a few tiles outside the turrets, as many as can be
  -- had now - the ones where the enemies come first. A gate at the back (the farthest tile from the threat) when one can be had, else
  -- that tile is left open for the engineer, the owner and vehicles to get through.
  local wall_item = args.walls ~= false and item_for(e.force, "wall", held, e) or nil
  local wall_count, gates, wall_needed = 0, 0, 0
  local gate_item
  if wall_item then
    local wall_entity = prototypes.item[wall_item].place_result.name
    local afford = can_have(wall_item)
    local rw = radius + WALL_GAP
    local tiles = layout.wall_tiles(shape, rw)
    local gate_tile
    if shape_name ~= "line" and #tiles > 8 then gate_tile = tiles[#tiles] end
    local g = item_for(e.force, "gate", held, e)
    if g and gate_tile and can_have(g) > 0 then gate_item = g end
    wall_needed = #tiles - (gate_tile and 1 or 0)
    local proto = prototypes.entity[wall_entity]
    local n = math.min(afford, WALL_MAX)
    if n > 0 then
      for _, p in ipairs(tiles) do
        if p == gate_tile then
          if gate_item then
            local gate_entity = prototypes.item[gate_item].place_result.name
            if not overlaps(p, prototypes.entity[gate_entity], planned) and util.can_build(e.surface, e.force, gate_entity, p, 0) then
              local ang = math.atan2(p.y - center.y, p.x - center.x)
              local horizontal = math.abs(math.sin(ang)) > 0.7 or (shape_name == "square" and math.abs(p.y - center.y) > math.abs(p.x - center.x))
              steps[#steps + 1] = {action = "place", item = gate_item, x = p.x, y = p.y, direction = horizontal and "east" or "north", tag = "gate", group = #steps + 1}
              gates = gates + 1
            end
          end
        elseif wall_count < n and not overlaps(p, proto, planned) and util.can_build(e.surface, e.force, wall_entity, p, 0) then
          steps[#steps + 1] = {action = "place", item = wall_item, x = p.x, y = p.y, tag = "wall", group = #steps + 1}
          wall_count = wall_count + 1
        end
      end
      if not theta then notes[#notes + 1] = "no enemy nearby to face: the wall starts on the north side" end
      if wall_count < wall_needed then
        notes[#notes + 1] = "walls: " .. wall_count .. " of the " .. wall_needed .. " tiles that close the " .. shape_name .. " can be had now (" .. why_not(e, wall_item) .. "); they stand where the enemies come first"
      end
      if gate_tile and not gate_item then notes[#notes + 1] = "no gate to be had: one tile at the back is left open for me to get through" end
    elseif afford == 0 then
      notes[#notes + 1] = "no walls: none held and " .. why_not(e, wall_item)
    end
  end

  -- What the pack lacks and a chest holds is taken first.
  local names = {}
  for item in pairs(need_items) do names[#names + 1] = item end
  table.sort(names)
  for _, item in ipairs(names) do take_for(item, need_items[item]) end
  if wall_item and wall_count > 0 then take_for(wall_item, wall_count) end
  if gate_item and gates > 0 then take_for(gate_item, gates) end
  if #takes > 0 and #steps > 0 then
    -- (A step's group is the position of the first step of its group: they all move down by the steps put in front.)
    for _, st in ipairs(steps) do if type(st.group) == "number" then st.group = st.group + #takes end end
    for i = #takes, 1, -1 do table.insert(steps, 1, takes[i]) end
  end
  if #steps == 0 then
    util.fail("Nothing to build at " .. serpent.line(util.pos(center)) .. ": " ..
      (#existing >= want and (#existing .. " turret(s) are already within " .. radius .. " tiles and loaded") or
        (#skipped_plan > 0 and ("no free spot on the " .. shape_name) or "no turret can be afforded")) ..
      (#notes > 0 and ("; " .. table.concat(notes, "; ")) or ""))
  end
  local describe = "fortifying " .. serpent.line(util.pos(center)) .. " (" .. shape_name .. ") size " .. radius .. ": " .. #spots .. " " .. turret ..
    (wall_count > 0 and (", " .. wall_count .. " " .. wall_item) or "")
  local started = jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "fortify", describe = describe})
  rec.defense = rec.defense or {}
  rec.defense.fortify = {x = center.x, y = center.y, radius = radius, tick = game.tick, turrets = want, shape = shape_name}
  started.center, started.radius = util.pos(center), radius
  started.layout = {shape = shape_name, why = shape_why, facing_threat = theta and true or false}
  started.turrets = {item = turret, spots = (function() local o = {} for i, p in ipairs(spots) do o[i] = util.pos(p) end return o end)(),
    already = #existing > 0 and #existing or nil, ammo = ammo, ammo_each = ammo and each or nil,
    ammo_for = ammo and (enemies_near > 0 and ("about " .. enemies_near .. " enemies near") or "no enemy near: the floor") or nil}
  started.walls = wall_item and {item = wall_item, count = wall_count, of = wall_needed, gates = gates > 0 and gates or nil, closes = shape_name ~= "line" and "all the way round" or "its front"} or nil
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
local function short(text)
  text = tostring(text)
  return #text > 160 and (text:sub(1, 157) .. "...") or text
end
-- The result of a finished tolerant job: what stands and what was skipped (set as jobs.defense_result).
jobs.defense_result = function(rec, job)
  if job.defense == "arm" then
    local out = job.arm_report or {}
    local skipped = {}
    for i, s in ipairs(job.skipped or {}) do
      if i <= 6 then skipped[#skipped + 1] = (s.item or s.action) .. ": " .. tostring(s.why):sub(1, 160) end
    end
    out.skipped = #skipped > 0 and skipped or nil
    return out
  end
  local placed, loaded, magazines = {}, 0, 0
  for _, d in ipairs(job.done_steps or {}) do
    local step = job.steps[d.step]
    if step and step.action == "place" then placed[step.tag or "building"] = (placed[step.tag or "building"] or 0) + 1 end
    if step and step.action == "insert" then loaded = loaded + 1; magazines = magazines + (d.result.inserted or 0) end
  end
  local skipped = {}
  for i, s in ipairs(job.skipped or {}) do
    if i <= 6 then skipped[#skipped + 1] = {what = s.tag or s.action, at = s.x and {x = s.x, y = s.y} or nil, why = short(s.why)} end
  end
  local out = {placed = placed, turrets_loaded = loaded, ammo_put_in = magazines,
    skipped = #skipped > 0 and skipped or nil, skipped_total = #(job.skipped or {}) > 0 and #job.skipped or nil}
  -- Read back: the turrets of this force near the fortified spot and their ammo.
  local f = rec.defense and rec.defense.fortify
  if f and job.defense == "fortify" then
    local list = {}
    for _, t in ipairs(rec.entity.surface.find_entities_filtered{type = "ammo-turret", force = rec.entity.force,
      position = {x = f.x, y = f.y}, radius = f.radius + RING_SLACK + 1}) do
      list[#list + 1] = {at = util.pos(t.position), ammo = ammo_count(t)}
    end
    table.sort(list, function(a, b) if a.at.x ~= b.at.x then return a.at.x < b.at.x end return a.at.y < b.at.y end)
    out.turrets_standing = list
  end
  return out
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
    M.start_volley(rec, fire, job)
    return true
  end
  if job.defense == "arty" then
    local n = 0
    for _, a in ipairs(M.artillery_of(rec.entity)) do n = n + ammo_count(a) end
    local result = {shells_in_the_artillery = n}
    -- (Placed and loaded by the tool's own plan: a volley of flares, which says how it ended as its own job.)
    if ok and job.then_fire and job.then_fire.volley then
      M.start_volley(rec, job.then_fire, job)
      return true
    end
    if ok and job.then_fire then
      local fired, res = pcall(M.artillery, rec, {mode = "fire", x = job.then_fire.x, y = job.then_fire.y, count = job.then_fire.count})
      result.fired = fired and res or nil
      result.not_fired = (not fired) and tostring(type(res) == "table" and res.message or res) or nil
    end
    util.emit(rec.id, ok and "job_done" or "job_failed", {job = job.describe, result = ok and result or nil, reason = (not ok) and result or nil})
    return true
  end
  if job.defense == "upkeep" then
    if job.skipped and #job.skipped > 0 then d.next_upkeep = game.tick + 600 end
    if job.aside_upkeep and rec.job == nil then jobs.resume(rec, job.aside_upkeep) end
    return true
  end
  -- The kit's restocking from chests: quiet; a failure waits a while.
  if job.defense == "kit" then
    d.kit_last = {tick = game.tick, done = #(job.done_steps or {}), skipped = job.skipped and job.skipped[1] and job.skipped[1].why or nil}
    if job.skipped and #job.skipped > 0 then d.kit_next = game.tick + 3600 end
    return true
  end
  -- A job that armed first (`clear`) goes on once the loadout is fetched.
  if job.defense == "arm" and job.then_job and ok then
    job.then_job.armed = job.arm_report and job.arm_report.equipped
    if rec.job == nil then jobs.resume(rec, job.then_job) end
    -- (A clear says it all itself; a follow or a come would lose the arm's result - the gear it missed - so that is told.)
    return job.then_job.kind == "clear"
  end
  -- An arm that failed while another job waited for it: that job is named as lost, not left to vanish.
  if job.defense == "arm" and job.then_job and not ok then
    util.emit(rec.id, "job_failed", {job = job.then_job.describe or "the job that waited for the arming", reason = "arming failed first: " .. tostring(type(result) == "table" and result.message or result)})
  end
  -- Fended off (or given up on): what it was doing goes on from where it was.
  if job.defense == "evade" then
    if job.aside and rec.job == nil then jobs.resume(rec, job.aside) end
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
