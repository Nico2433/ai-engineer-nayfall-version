-- Defense fortify: the turret and wall ring (spots, turret choice) and the result hooks of the tolerant jobs.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.combat.threat")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_attack = require("scripts.combat.defense_attack")
local defense_reaction = require("scripts.combat.defense_reaction")
local AMMO_START = defense_ammo.AMMO_START
local RADIUS_MAX = defense_ammo.RADIUS_MAX
local RING_SLACK = defense_ammo.RING_SLACK
local SPACE_FOR_SPLASH = defense_ammo.SPACE_FOR_SPLASH
local TURRET_MAX = defense_ammo.TURRET_MAX
local WALL_GAP = defense_ammo.WALL_GAP
local WALL_MAX = defense_ammo.WALL_MAX
local ammo_count = defense_ammo.ammo_count
local ammo_for = defense_ammo.ammo_for
local ammo_names = defense_ammo.ammo_names
local best_ammo = defense_ammo.best_ammo
local craftable_ammo = defense_ammo.craftable_ammo
local makeable_ammo = defense_ammo.makeable_ammo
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
local function snap(proto, p)
  local w, h = proto.tile_width or 1, proto.tile_height or 1
  return {x = (w % 2 == 1) and (math.floor(p.x) + 0.5) or math.floor(p.x + 0.5),
    y = (h % 2 == 1) and (math.floor(p.y) + 0.5) or math.floor(p.y + 0.5)}
end
local function overlaps(p, proto, planned)
  local w, h = proto.tile_width or 1, proto.tile_height or 1
  for _, q in ipairs(planned) do
    if math.abs(p.x - q.x) < (w + q.w) / 2 and math.abs(p.y - q.y) < (h + q.h) / 2 then return true end
  end
  return false
end
-- A spot for `name` near `ideal`, within RING_SLACK of `radius` from `center`, clear of what is already planned; nil when none.
-- Whether an electric pole of the force supplies `p` (where a turret that needs power can work).
local function powered(e, p)
  for _, pole in ipairs(e.surface.find_entities_filtered{position = p, radius = 24, type = "electric-pole", force = e.force}) do
    local reach = pole.prototype.get_supply_area_distance(pole.quality) + 0.9
    if math.abs(pole.position.x - p.x) <= reach and math.abs(pole.position.y - p.y) <= reach then return true end
  end
  return false
end
local function needs_power(proto)
  local ok, source = pcall(function() return proto.electric_energy_source_prototype end)
  return ok and source ~= nil
end
local function find_spot(e, name, ideal, center, radius, planned, slack)
  local proto = prototypes.entity[name]
  for _, o in ipairs(OFFSETS) do
    local p = snap(proto, {x = ideal.x + o[1], y = ideal.y + o[2]})
    if math.abs(util.distance(p, center) - radius) <= slack and not overlaps(p, proto, planned)
      and util.can_build(e.surface, e.force, name, p, 0) and (not needs_power(proto) or powered(e, p))
      and burning(hazards_at(e.surface, p, 6), p, 2) == 0 then
      return p
    end
  end
end
-- The item placing a turret or wall, from the prototypes: one held, else one that can be crafted now, else one researched. A turret is
-- weighed by the threat (turret_value): its damage a second against the enemies expected - their resistances per family, taken
-- together by time to kill -, its reach against the worms' reach, its toughness against the damage they deal, and its arc and dead zone only
-- when it can't face the threat; walls by health. (Names never decide: a mod's early turret and the vanilla one are weighed the same way.)
-- A turret that needs power (electric ones, and ammo ones like lens lasers) only counts where `at` is supplied. `expect`: {enemies (the
-- list threat.enemies gives, or built from entries), bearing (the threat's direction, if known)}; without it the enemies near the
-- engineer are read. Second result: the reasoning for the choice (what each candidate was worth, the best first).
local function turret_value(force, e, proto, held_of, expect)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  if not (ok and ap) then return nil end
  local enemies = expect.enemies or {}
  local best_v, best_ammo = 0, nil
  if proto.type == "electric-turret" then
    best_v = threat.value_vs(force, ap, nil, enemies, proto.name)
  else
    -- (Ammo in hand or that can be made now first; only without any, what is researched.)
    for pass = 1, 2 do
      for _, a in ipairs(ammo_names()) do
        -- (Not ammo that blows up over a radius round the turret's own ground: the turrets stand where the enemies come.)
        if proto_categories(proto)[a.category] and threat.blast(a.name) <= 8 then
          local r = force.recipes[a.name]
          local ready = held_of(a.name) > 0 or (e and r and r.enabled and e.get_craftable_count(a.name) > 0)
          if ready or (pass == 2 and r and r.enabled) then
            local v = threat.value_vs(force, ap, a.name, enemies, proto.name)
            if v > best_v then best_v, best_ammo = v, a.name end
          end
        end
      end
      if best_v > 0 then break end
    end
  end
  if best_v <= 0 then return nil end
  local range = (ap.range or 0) * (best_ammo and threat.ammo(best_ammo).range_mod or 1)
  local worm = 0
  for _, en in ipairs(enemies) do if (en.range or 0) > 5 and en.weight > 0 then worm = math.max(worm, en.range) end end
  -- (For the creep plan (`expect.reach_first`) a turret the worms out-range can't be placed and left to fire, whatever it does in damage: the
  -- plan refuses it. So there the reach outweighs the damage a second.)
  local reach = worm > 0 and (range > worm and (expect.reach_first and 3 or 1.4) or 0.7) or 1
  local tough = threat.toughness(proto.get_max_health(), threat.resistances(proto), enemies)
  local durable = 0.75 + 0.25 * math.min(tough / 800, 2)
  local narrow = (ap.turn_range or 1) < 1
  local dead = (ap.min_range or 0) > 0
  -- (Facing the threat, a narrow arc and a dead zone cost nothing: the enemies come at it from that side. Not knowing where from, they do.)
  local arc = (narrow and not expect.bearing) and 0.5 or 1
  local zone = (dead and not expect.bearing) and 0.6 or 1
  return {value = best_v * reach * durable * arc * zone, dps = best_v, ammo = best_ammo, range = range, tough = tough}
end
local function item_for(force, entity_type, held_of, e, at, expect)
  local names = {}
  for name, item in pairs(prototypes.item) do
    local placed = item.place_result
    if placed and not item.hidden and (placed.type == entity_type or (entity_type == "ammo-turret" and placed.type == "electric-turret"))
      and (not needs_power(placed) or (at and e and powered(e, at))) then names[#names + 1] = name end
  end
  table.sort(names)
  if entity_type == "ammo-turret" and not expect then
    expect = {enemies = e and threat.enemies(e.surface, e.force, at or e.position, 100) or {}}
  end
  local best, best_score, why = nil, nil, {}
  for _, n in ipairs(names) do
    local recipe = force.recipes[n]
    local held = held_of(n) > 0
    if held or (recipe and recipe.enabled) then
      local proto = prototypes.item[n].place_result
      local score = proto.get_max_health()
      if entity_type == "ammo-turret" then
        local v = turret_value(force, e, proto, held_of, expect)
        if v then
          -- (What is held beats what has to be made, which beats what is only researched.)
          -- (Held beats makeable now beats only researched, whatever the values: a turret that can't be had is no choice.)
          local tier = held and 3 or ((e and recipe and recipe.enabled and e.get_craftable_count(n) > 0) and 2 or 1)
          score = tier * 1e15 + v.value
          why[#why + 1] = {item = n, score = score, text = n .. ": " .. string.format("%.0f", v.dps) .. " damage a second against what is expected" ..
            (v.ammo and (" with " .. v.ammo) or "") .. ", reach " .. math.floor(v.range) .. ", toughness " .. math.floor(v.tough)}
        else
          score = -1
        end
      else
        if held then score = score + 1e7 end
        if e and recipe and recipe.enabled and e.get_craftable_count(n) > 0 then score = score + 1e6 end
      end
      if not best_score or score > best_score then best, best_score = n, score end
    end
  end
  table.sort(why, function(a, b) return a.score > b.score end)
  local lines = {}
  for i, w in ipairs(why) do if i <= 4 then lines[#lines + 1] = w.text end end
  return best, #lines > 0 and table.concat(lines, "; ") or nil
end
-- The center of the threat for facing the defences: the nearest enemy structure or unit, else where the last attack was.
local function bearing_to(rec, center)
  local e = rec.entity
  local enemy = nearest_enemy(e, center, 300)
  local at = enemy and enemy.position or (rec.defense and rec.defense.last and game.tick - rec.defense.last.tick < 10 * 3600
    and rec.defense.last.position) or nil
  if not at then return nil, nil end
  return math.atan2(at.y - center.y, at.x - center.x), enemy and enemy.name or "the last attack"
end
-- Plans and starts the job: N gun turrets on a ring of `radius` round (x, y), walls in an arc a little further out, ammo in every
-- turret. Never moves the center or the radius (a spot further than RING_SLACK from the ring is skipped, not taken).
function M.fortify(rec, args)
  local e = rec.entity
  local center = {x = args.x, y = args.y}
  local radius = math.floor(math.min(math.max(args.radius or args.default_radius or 8, 3), RADIUS_MAX))
  local want = math.floor(math.min(math.max(args.turrets or 4, 1), TURRET_MAX))
  local main = e.get_main_inventory()
  local held = function(n) return main.get_item_count(n) end

  local enemies = threat.enemies(e.surface, e.force, center, 100)
  local theta, threat_text = bearing_to(rec, center)
  local turret, turret_why = item_for(e.force, "ammo-turret", held, e, center, {enemies = enemies, bearing = theta})
  if not turret then
    util.fail("There is no turret I can build here (none held and no turret recipe is researched" ..
      (e.force.recipes["gun-turret"] and ": research gun-turret" or "") .. ")")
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
  -- Every kind of ammo turret it holds (the primary one first): when there are several, the tougher stand in front, facing the threat,
  -- and the fragile (or long-ranged: the ones that need to live to shoot far) behind them, walls in front of all.
  local function toughness(proto) return threat.toughness(proto.get_max_health(), threat.resistances(proto), enemies) end
  local kinds = {}
  local function add_kind(item, count)
    local ok, placed = pcall(function() return prototypes.item[item].place_result end)
    if not (ok and placed and placed.type == "ammo-turret") then return end
    for _, k in ipairs(kinds) do if k.item == item then return end end
    local okp, ap = pcall(function() return placed.attack_parameters end)
    kinds[#kinds + 1] = {item = item, entity = placed.name, count = count, tough = toughness(placed), range = okp and ap and ap.range or 0}
  end
  add_kind(turret, held(turret) + ((e.force.recipes[turret] and e.force.recipes[turret].enabled) and e.get_craftable_count(turret) or 0))
  for _, st in ipairs(main.get_contents()) do add_kind(st.name, st.count) end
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
  local cats = proto_categories(prototypes.entity[turret_entity])
  -- (A couple of strong magazines left over don't beat plenty of weaker ones: enough for every turret, then for one.)
  local electric = prototypes.entity[turret_entity].type == "electric-turret"
  local each, enemies_near = AMMO_START, 0
  -- (The ammo by what it does against the enemies expected, as the turret was chosen; one 10% better doesn't replace what is held.)
  local vs = {force = e.force, ap = prototypes.entity[turret_entity].attack_parameters, enemies = enemies, turret = turret_entity}
  local ammo = not electric and (best_ammo(e, cats, AMMO_START * math.max(to_place, 1), vs) or best_ammo(e, cats, AMMO_START, vs) or craftable_ammo(e, cats)
    or best_ammo(e, cats, nil, vs) or makeable_ammo(e.force, cats)) or nil
  if ammo then each, enemies_near = ammo_for(e, ammo, turret_entity, center, math.max(want, 1)) end
  if not ammo and not electric then notes[#notes + 1] = "no ammo for the turrets can be made yet: they will stand empty" end

  local first = theta or (-math.pi / 2)
  local spots, spot_kind = {}, {}
  -- Which kind stands where: the ring's places sorted from the one facing the threat round to the one farthest from it; the toughest kind
  -- takes the first of them, what is left the rest (one kind: as before, round from the threat).
  local layered = #kinds >= 2 and to_place >= 2
  local angles = {}
  for i = 1, to_place do angles[i] = first + (i - 1) * 2 * math.pi / math.max(want, 1) end
  if layered then
    local function away(a) return math.abs(((a - first + math.pi) % (2 * math.pi)) - math.pi) end
    table.sort(angles, function(x, y) return away(x) < away(y) end)
  end
  local left = {}
  for _, k in ipairs(kinds) do left[#left + 1] = {kind = k, n = k.count} end
  local function next_kind()
    for _, l in ipairs(left) do if l.n > 0 then l.n = l.n - 1 return l.kind end end
    return kinds[1]
  end
  for i = 1, to_place do
    local a = angles[i]
    local ideal = {x = center.x + radius * math.cos(a), y = center.y + radius * math.sin(a)}
    local kind = layered and next_kind() or kinds[1]
    local p = find_spot(e, kind.entity, ideal, center, radius, planned, RING_SLACK)
    if p then
      planned[#planned + 1] = {x = p.x, y = p.y, w = 2, h = 2}
      spots[#spots + 1] = p
      spot_kind[#spots] = kind
    else
      skipped_plan[#skipped_plan + 1] = {tag = "turret", near = util.pos(ideal), why = "no free spot within " .. RING_SLACK .. " tiles of the ring"}
    end
  end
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
    local kind_ammo, kind_each = ammo, each
    if kind.item ~= turret then
      local kcats = proto_categories(prototypes.entity[kind.entity])
      kind_ammo = best_ammo(e, kcats, AMMO_START, {force = e.force, ap = prototypes.entity[kind.entity].attack_parameters, enemies = enemies, turret = kind.entity})
        or best_ammo(e, kcats)
      if kind_ammo then kind_each = ammo_for(e, kind_ammo, kind.entity, center, math.max(want, 1)) end
    end
    if kind_ammo then
      steps[#steps + 1] = {action = "insert", item = kind_ammo, count = kind_each, x = p.x, y = p.y, tag = "ammo", group = #steps}
    end
  end
  -- Turrets already standing are topped up.
  if ammo then
    for _, t in ipairs(existing) do
      local n = ammo_count(t)
      if n < each then
        steps[#steps + 1] = {action = "insert", item = ammo, count = each - n, x = t.position.x, y = t.position.y, tag = "ammo", group = #steps + 1}
      end
    end
  end

  -- Walls: an arc facing the threat a few tiles outside the turrets, only as many as can be had now.
  local wall_item = args.walls ~= false and item_for(e.force, "wall", held, e) or nil
  local wall_count, gates = 0, 0
  if wall_item then
    local wall_entity = prototypes.item[wall_item].place_result.name
    local afford = held(wall_item) + ((e.force.recipes[wall_item] and e.force.recipes[wall_item].enabled) and e.get_craftable_count(wall_item) or 0)
    local rw = radius + WALL_GAP
    local n = math.min(afford, WALL_MAX)
    if n > 0 then
      -- A run of wall one tile apart along the circle, centered on the threat (north when none is known), with a two-tile gate
      -- after every ten (so the engineer, the owner and vehicles can get through).
      local mid = theta or (-math.pi / 2)
      local total = n + 2 * math.floor(n / 10)
      local half = math.min(total / (2 * rw), math.pi)
      local proto = prototypes.entity[wall_entity]
      local seen = {}
      for t = 0, total - 1 do
        local a = mid - half + (t + 0.5) / rw
        local ideal = {x = center.x + rw * math.cos(a), y = center.y + rw * math.sin(a)}
        local p = snap(proto, ideal)
        local key = p.x .. "," .. p.y
        if t % 12 >= 10 then
          gates = gates + 1
        elseif wall_count < n and not seen[key] and math.abs(util.distance(p, center) - rw) <= 1.5 and not overlaps(p, proto, planned)
          and util.can_build(e.surface, e.force, wall_entity, p, 0) then
          seen[key] = true
          steps[#steps + 1] = {action = "place", item = wall_item, x = p.x, y = p.y, tag = "wall", group = #steps + 1}
          wall_count = wall_count + 1
        end
      end
      if not theta then notes[#notes + 1] = "no enemy nearby to face: the wall arc is on the north side" end
    elseif afford == 0 then
      notes[#notes + 1] = "no walls: none held and " .. why_not(e, wall_item)
    end
  end

  if #steps == 0 then
    util.fail("Nothing to build at " .. serpent.line(util.pos(center)) .. ": " ..
      (#existing >= want and (#existing .. " turret(s) are already within " .. radius .. " tiles and loaded") or
        (#skipped_plan > 0 and "no free spot on the ring" or "no turret can be afforded")) ..
      (#notes > 0 and ("; " .. table.concat(notes, "; ")) or ""))
  end
  local describe = "fortifying " .. serpent.line(util.pos(center)) .. " radius " .. radius .. ": " .. #spots .. " " .. turret ..
    (wall_count > 0 and (", " .. wall_count .. " " .. wall_item) or "")
  local started = jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "fortify", describe = describe})
  rec.defense = rec.defense or {}
  rec.defense.fortify = {x = center.x, y = center.y, radius = radius, tick = game.tick, turrets = want}
  started.center, started.radius = util.pos(center), radius
  started.turrets = {item = turret, spots = (function() local o = {} for i, p in ipairs(spots) do o[i] = util.pos(p) end return o end)(),
    already = #existing > 0 and #existing or nil, ammo = ammo, ammo_each = ammo and each or nil,
    ammo_for = ammo and (enemies_near > 0 and ("about " .. enemies_near .. " enemies near") or "no enemy near: the floor") or nil}
  started.walls = wall_item and {item = wall_item, count = wall_count, gates = gates > 0 and gates or nil} or nil
  started.facing = theta and threat_text or nil
  started.turret_choice = turret_why
  started.spacing = spacing
  if layered then
    local by = {}
    for si, p in ipairs(spots) do
      local k = spot_kind[si]
      by[#by + 1] = k.item .. " at " .. serpent.line(util.pos(p))
    end
    started.layers = {order = (function() local o = {} for _, k in ipairs(kinds) do o[#o + 1] = k.item .. " (toughness " .. math.floor(k.tough) .. ")" end return o end)(), placed = by,
      note = "the tougher kinds in front, facing the threat; the rest behind them"}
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
  if job.defense == "arty" then
    local n = 0
    for _, a in ipairs(M.artillery_of(rec.entity)) do n = n + ammo_count(a) end
    local result = {shells_in_the_artillery = n}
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
    return true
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
