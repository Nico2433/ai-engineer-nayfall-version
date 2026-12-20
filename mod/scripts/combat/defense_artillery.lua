-- Defense artillery: reach, shells, flares and manual fire.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local jobs_chests = require("scripts.job.jobs_chests")
local threat = require("scripts.combat.threat")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.combat.arms")
local danger = require("scripts.combat.danger")
local enemies_of = require("scripts.core.enemies")
local locate = require("scripts.core.where")
local defense_ammo = require("scripts.combat.defense_ammo")
local ammo_count = defense_ammo.ammo_count
local ammo_inventory = defense_ammo.ammo_inventory
local BLAST_MARGIN = arms.BLAST_MARGIN
local own_near = arms.own_near

local function artillery_of(e)
  local out = e.surface.find_entities_filtered{force = e.force, type = {"artillery-turret", "artillery-wagon"}}
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end
M.artillery_of = artillery_of
-- (A prototype's ranges with the force's research: also what a gun still in the pack will have.)
local function proto_ranges(proto, force)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  local base = ok and ap and ap.range or proto.turret_range or 0
  local modifier = force.artillery_range_modifier or 0
  local auto = base * (1 + modifier)
  return auto, auto * (proto.manual_range_modifier or 1)
end
local function ranges(entity) return proto_ranges(entity.prototype, entity.force) end
M.ranges = ranges -- (the eval's setup places a nest between the two)
-- Said by `place` of an artillery turret (kind_place reads it through the jobs facade).
jobs.range_note = function(entity)
  local auto, manual = ranges(entity)
  return "it fires by itself up to " .. math.floor(auto) .. " tiles and at flares by hand up to " .. math.floor(manual) .. " (defense artillery fire does all of it)"
end
local function flare_name()
  local names = {}
  for name in pairs(prototypes.get_entity_filtered{{filter = "type", type = "artillery-flare"}}) do names[#names + 1] = name end
  table.sort(names)
  return names[1]
end
-- What the guns can be given and what is on hand. The pack and the chests the owner gave count (jobs.allowed_chests).
local function holdings(rec)
  local e, chests = rec.entity, jobs.allowed_chests(rec, nil, nil, true)
  return chests, function(name)
    local n = e.get_item_count(name)
    for _, c in ipairs(chests) do n = n + c.get_item_count(name) end
    return n
  end
end
-- Steps that take `need` of `item` into the pack: what the pack lacks, from the chests in turn.
local function take_steps(chests, item, have, need, steps)
  for _, st in ipairs(jobs_chests.take_from(chests, item, need - math.min(have, need), "shells")) do
    st.group = #steps + 1
    steps[#steps + 1] = st
  end
end
-- Shells it takes to destroy the nests and worms round `target` (units die of the blast and aren't counted): each one's health over what
-- one shell does to it after its resistances and the force's research, all of them taken, half again as margin. 2 when none is known.
local MARGIN = 1.5
local function shells_needed(rec, target, item, turret_name)
  local e = rec.entity
  local info = threat.ammo(item)
  local mult = threat.shot_stats(e.force, nil, item, turret_name).mult
  local total, seen = 0, false
  for _, en in ipairs(threat.enemies(e.surface, e.force, target, 14)) do
    local proto = prototypes.entity[en.name]
    if proto and (proto.type == "unit-spawner" or proto.type == "turret") then
      seen = true
      local per = threat.per_shot(info, en.resist, mult) + threat.over_time(info, en.resist, mult)
      total = total + en.weight * math.ceil(en.health / math.max(per, 1))
    end
  end
  return seen and math.max(math.ceil(total * MARGIN), 2) or 2
end
-- The shell item to use for guns taking `cats`: the best one on hand that is safe to fire, its count on hand.
local function shell_choice(rec, cats, total)
  local item, _, n = arms.pick{count = total, cats = cats}
  return item, n
end
-- Fills guns from the pack up to `to` shells each (the engineer must be within reach of them): what went in.
local function top_up(rec, guns, item, to)
  local e, put = rec.entity, 0
  for _, g in ipairs(guns) do
    local room = math.min(to - ammo_count(g), g.get_inventory(defines.inventory.turret_ammo).get_insertable_count(item), e.get_item_count(item))
    if room > 0 and e.can_reach_entity(g) then
      local took = e.remove_item{name = item, count = room}
      local gave = took > 0 and g.insert{name = item, count = took} or 0
      if gave < took then e.insert{name = item, count = took - gave} end
      put = put + gave
    end
  end
  return put
end

-- Artillery that reaches `target` and holds fewer shells than the fire needs: a steps job takes shells from the pack and the chests the owner gave
-- (jobs.allowed_chests) and tops each of those guns up, then fires (on_defense_finished). nil when there is nothing to load or no shells to be had.
local SHELLS_EACH = 10
-- Guns holding fewer than they should are topped up, not only empty ones: each up to what the fire needs (at least SHELLS_EACH), as far as
-- the gun takes them (its ammo inventory says, not the prototype: a gun takes more than its one slot's stack by hand).
local function load_artillery(rec, list, target, args)
  local e = rec.entity
  local chests, total = holdings(rec)
  local item = shell_choice(rec, arms.turret_categories(list[1]), total)
  local want, fill, inrange = {}, {}, 0
  for _, a in ipairs(list) do
    local _, manual = ranges(a)
    if util.distance(a.position, target) <= manual then inrange = inrange + 1 end
    if util.distance(a.position, target) <= manual and item then
      local to = math.max(SHELLS_EACH, shells_needed(rec, target, item, a.name))
      if ammo_count(a) < to and a.get_inventory(defines.inventory.turret_ammo).get_insertable_count(item) > 0 then
        want[#want + 1] = a
        fill[#want] = to - ammo_count(a)
      end
    end
  end
  if inrange > 0 and not item then return nil, "no artillery shells in the pack or in the chests you gave me" end
  if #want == 0 then return nil end
  local steps, need = {}, 0
  for i = 1, #want do need = need + fill[i] end
  need = math.min(need, total(item), e.get_item_count(item) + e.get_main_inventory().get_insertable_count(item))
  take_steps(chests, item, e.get_item_count(item), need, steps)
  local given, left = 0, need
  for i, a in ipairs(want) do
    local n = math.min(fill[i], left)
    if n > 0 then
      steps[#steps + 1] = {action = "insert", item = item, count = n, x = a.position.x, y = a.position.y, tag = "shells", group = #steps + 1}
      given, left = given + n, left - n
    end
  end
  if #steps == 0 then return nil end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "arty", describe = "loading " .. given .. " " .. item .. " into " .. #want .. " artillery turret(s)"})
  rec.job.then_fire = {x = target.x, y = target.y, count = args.count}
  return {loading = item, shells = given, into = #want}
end

---------------------------------------------------------------------------
-- No gun reaches: bring one. One trip with the turret and the shells, a spot inside the manual range with a margin, as far from the
-- enemies as that allows, clear of every worm's and nest's reach, towards the base; then place, and the volley loads the gun (as far as it
-- takes shells) and fires flares.

-- The artillery turret prototype whose item is on hand (pack or chests), by name: it and the item.
local function turret_on_hand(total)
  local names = {}
  for name in pairs(prototypes.get_entity_filtered{{filter = "type", type = "artillery-turret"}}) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do
    local proto = prototypes.entity[name]
    local ok, items = pcall(function() return proto.items_to_place_this end)
    local item = ok and items and items[1] and (items[1].name or items[1])
    if item and total(item) > 0 then return proto, item end
  end
end
-- Spots round `target` from the outer range inwards, the base's side first. Each must take the turret and be safe (danger.assess).
local SPOT_STEP, ANGLE_STEP, ASSESS_MAX, BASE_SEARCH = 10, 20, 12, 24
-- How many units the nests round `target` can send at the gun that shells them: each spawner's own count.
local function units_sendable(e, target)
  local n = 0
  for _, s in ipairs(enemies_of.near(e.surface, e.force, target, 60, {"unit-spawner"})) do n = n + (s.prototype.max_count_of_owned_units or 7) end
  return n
end
-- A free, safe spot between the base and the target (the enemies' side), clear of everything of ours, within `reach` of the target and
-- not closer than 60 tiles to it: tried at growing distances from the base and a little to either side.
local CLUTTER = 25
local function enemy_side(rec, target, proto, base, reach)
  local e = rec.entity
  local dist = util.distance(base, target)
  if dist < 100 then return nil end
  local ux, uy = (target.x - base.x) / dist, (target.y - base.y) / dist
  for _, s in ipairs({45, 70, 100, 140, 200}) do
    if s <= dist - 60 then
      for _, turn in ipairs({0, 0.3, -0.3, 0.6, -0.6}) do
        local c, sn = math.cos(turn), math.sin(turn)
        local p = {x = base.x + (ux * c - uy * sn) * s, y = base.y + (ux * sn + uy * c) * s}
        if e.surface.is_chunk_generated({x = math.floor(p.x / 32), y = math.floor(p.y / 32)}) then
          local at = e.surface.find_non_colliding_position(proto.name, p, 6, 2)
          if at and util.distance(at, target) <= reach and not own_near(e, at, CLUTTER) and danger.assess(e.surface, at, e.force).level == "safe" then return at end
        end
      end
    end
  end
  return nil
end
local function emplacement(rec, target, proto)
  local e = rec.entity
  local auto, manual = proto_ranges(proto, e.force)
  local margin = math.max(8, manual * 0.08)
  local base = locate.home(rec)
  local toward = math.atan2(base.y - target.y, base.x - target.x)
  -- At the base when it reaches from there (the manual range includes the margin): no trip, the chests and the base's own defences by it, and a
  -- gun left alone close to a nest draws its biters (a friend's gun placed 57 tiles from a nest was gone after its first shells).
  local by_base
  if util.distance(base, target) <= manual - margin then
    local at = e.surface.find_non_colliding_position(proto.name, base, BASE_SEARCH, 2)
    if at and util.distance(at, target) <= manual - margin and danger.assess(e.surface, at, e.force).level == "safe" then
      -- A gun that will draw an attack (nests with units to send) doesn't go up beside the owner's chests and machines when a free, safe spot
      -- on the enemies' side, still within manual range, does as well: the counterattack meets the gun and its turrets, not the base.
      if not (units_sendable(e, target) > 0 and own_near(e, at, CLUTTER)) then
        return at, auto, manual, util.distance(at, target), true
      end
      by_base = at
      local out = enemy_side(rec, target, proto, base, manual - margin)
      if out then return out, auto, manual, util.distance(out, target), false end
    end
  end
  if by_base then return by_base, auto, manual, util.distance(by_base, target), true end
  local assessed = 0
  local inner = math.max(auto * 0.6, 20)
  local d = manual - margin
  while d >= inner do
    for k = 0, 360 / ANGLE_STEP - 1 do
      -- (0, +20, -20, +40, ... degrees off the way to the base.)
      local turn = ((k % 2 == 1) and 1 or -1) * math.ceil(k / 2) * ANGLE_STEP * math.pi / 180
      local at = {x = target.x + d * math.cos(toward + turn), y = target.y + d * math.sin(toward + turn)}
      if e.surface.is_chunk_generated({x = math.floor(at.x / 32), y = math.floor(at.y / 32)})
        and e.surface.can_place_entity{name = proto.name, position = at, force = e.force} and assessed < ASSESS_MAX then
        assessed = assessed + 1
        if danger.assess(e.surface, at, e.force).level == "safe" then return at, auto, manual, d end
      end
    end
    d = d - SPOT_STEP
  end
  return nil, auto, manual
end
---------------------------------------------------------------------------
-- Holding the gun: shelling nests draws their units to the gun, so turrets go up round it before the first shot (fortify's own code, sized
-- by the units the nests can send), and the engineer stays to hold it until the counterattack is over or none comes.
local HOLD_TICKS, QUIET_TICKS, DEFENDED = 5 * 3600, 900, 25 -- the longest hold, how long without an enemy near ends it, how near counts as defended
local LEAST_BIG, BIG_UNITS = 3, 40 -- the fewest turrets that can hold a gun whose nests can send more than BIG_UNITS units (2 otherwise)
-- Loaded turrets of ours within DEFENDED tiles of `at` (a battery that already has them isn't built round again).
local function loaded_turrets_near(e, at)
  local n = 0
  for _, t in ipairs(e.surface.find_entities_filtered{position = at, radius = DEFENDED, force = e.force, type = "ammo-turret"}) do
    if ammo_count(t) > 0 then n = n + 1 end
  end
  return n
end
-- How many turrets could be had for the hold now (held, in the chests the owner gave, or craftable) and why none when none: with the ammo
-- they would need.
local function turrets_to_hold_with(rec, total, at, target)
  local e = rec.entity
  local expect = {enemies = threat.enemies(e.surface, e.force, target, 100)}
  local item = arms.item_for(e.force, "ammo-turret", total, e, at, expect)
  if not item then return 0, "no turret is held or can be made" end
  local recipe = e.force.recipes[item]
  local n = total(item) + ((recipe and recipe.enabled) and e.get_craftable_count(item) or 0)
  local placed = prototypes.item[item].place_result
  if placed and placed.type == "ammo-turret" then
    local ammo = arms.supply{e = e, cats = arms.proto_categories(placed), force = e.force, ap = placed.attack_parameters, enemies = expect.enemies,
      turret = placed.name, full = defense_ammo.AMMO_START, recipe = true, holder = {get_item_count = total}}
    if not ammo then return 0, "no ammo for the " .. item .. " is held or can be made" end
  end
  return n
end
-- What the hold needs for a gun at `at` firing at `target`: {units, have} - nil when it is off (hold false), nothing can come (no spawner to send
-- units) or the gun is already defended. How many turrets it gets is fortify's to size (by the wave, coverage and walls); here only whether
-- it can hold at all: it refuses (util.fail) when what can be had is under the least and `force` isn't set.
local function hold_check(rec, at, target, args, total)
  local e = rec.entity
  local units = units_sendable(e, target)
  -- (Remembered whatever the hold: a fortification built later is sized by what these nests can send - defense_expect.)
  if units > 0 then rec.defense = rec.defense or {}; rec.defense.shelled = {x = target.x, y = target.y, tick = game.tick, units = units} end
  if args.hold == false or units == 0 then return nil end
  if loaded_turrets_near(e, at) >= LEAST_BIG then return nil end
  local have, why = turrets_to_hold_with(rec, total, at, target)
  local least = units > BIG_UNITS and LEAST_BIG or 2
  if have < least and not args.force then
    util.fail(string.format("Not fired: I couldn't hold the gun. The nests there can send about %d units, holding it takes %d turrets at the least and I can build %d%s. " ..
      "Bring turrets and ammo to your chests, or call again with force true to fire anyway, or hold false.", units, least, have, why and (" (" .. why .. ")") or ""))
  end
  return {units = units, have = have}
end
local function plan_emplacement(rec, target, args)
  local e = rec.entity
  local chests, total = holdings(rec)
  local proto, turret_item = turret_on_hand(total)
  if not proto then
    util.fail("No artillery reaches " .. serpent.line(util.pos(target)) .. " and I have no artillery turret in the pack or in the chests you gave me to place one. " ..
      "Get one (craft it if the research is done) and ask again")
  end
  local shell = shell_choice(rec, arms.proto_categories(proto), total)
  if not shell then
    util.fail("No artillery reaches " .. serpent.line(util.pos(target)) .. " and there are no artillery shells in the pack or in the chests you gave me")
  end
  local at, auto, manual, _, at_base = emplacement(rec, target, proto)
  if not at then
    util.fail("No artillery reaches " .. serpent.line(util.pos(target)) .. ", and no free, safe spot lies within the manual range (" .. math.floor(manual) ..
      " tiles, automatic " .. math.floor(auto) .. ") of it, outside the reach of the worms and nests there. Clear them another way or aim elsewhere")
  end
  at = {x = math.floor(at.x) + 0.5, y = math.floor(at.y) + 0.5}
  local hold = hold_check(rec, at, target, args, total)
  local needed = shells_needed(rec, target, shell, proto.name)
  -- (One trip: the turret and the shells together; what the pack has no room for stays where it is, and the pack has to hold the turret.)
  local main = e.get_main_inventory()
  local room = main.get_insertable_count(shell) + e.get_item_count(shell)
  local carry = math.min(needed, total(shell), room)
  if carry <= 0 then util.fail("No room in my pack for the artillery shells: free some space first") end
  local steps = {}
  take_steps(chests, turret_item, e.get_item_count(turret_item), 1, steps)
  take_steps(chests, shell, e.get_item_count(shell), carry, steps)
  steps[#steps + 1] = {action = "place", item = turret_item, x = at.x, y = at.y, tag = "artillery"}
  local distance = util.distance(at, target)
  local manual_needed = args.mode == "manual" or distance > auto
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "arty",
    describe = "setting up artillery at " .. serpent.line(util.pos(at)) .. " to fire at " .. serpent.line(util.pos(target))})
  rec.job.then_fire = {x = target.x, y = target.y, count = args.count, volley = true, item = shell, manual = manual_needed,
    at = at, turret = proto.name, hold = hold, force = args.force}
  return {started = "taking " .. turret_item .. " and " .. carry .. " " .. shell .. " in one trip, placing the gun at " .. serpent.line(util.pos(at)) ..
    " and firing at " .. serpent.line(util.pos(target)),
    placed_at = util.pos(at), distance_to_target = math.floor(distance), range = {auto = math.floor(auto), manual = math.floor(manual)},
    mode = manual_needed and "manual" or "auto", at_base = at_base or nil, shells_carried = carry, shells_estimated_needed = needed,
    hold = hold and ("turrets go up round the gun first (sized by the " .. hold.units .. " units the nests can send), then I stay to hold it") or
      (args.hold == false and "not held (hold false)" or nil),
    note = "job_done says what was destroyed and how the hold went. Hitting nests sends their units to the gun and to me."}
end

-- The volley: the whole group of nests and worms the point belongs to (VOLLEY_LINK apart), aimed at by density: each pass puts one flare per
-- free loaded gun in manual reach (the engine shares flares among the guns: measured, one shell per flare per gun), the point that hits
-- most of what stands first, the next ones where that blast doesn't reach, and not at what a shell in flight will hit. A flare whose
-- target died is taken away; at the end (done, failed, stopped, dead: `release`) the flares left go and each gun's mode is put back.
local VOLLEY_TICKS, VOLLEY_LINK, VOLLEY_SEED, VOLLEY_LOOK, PASS_EVERY, SHELL_SPEED, LAND_SLACK = 3 * 3600, 30, 14, 400, 30, 1.0, 40
local FLARE_MAX_AGE, TOP_UP_TO, BLAST_MIN, ENGINEER_SIGHT = 1500, 10, 3, 100 -- (SIGHT of clear_scan: what the engineer sees by itself)
local function guns_in_reach(e, target)
  local out = {}
  for _, a in ipairs(artillery_of(e)) do
    local _, manual = ranges(a)
    if util.distance(a.position, target) <= manual then out[#out + 1] = a end
  end
  return out
end
-- The nests and worms the point belongs to, once: those within VOLLEY_SEED of it and everything linked to them, at most 400.
local function group_of(e, target)
  local all = enemies_of.near(e.surface, e.force, target, VOLLEY_LOOK, enemies_of.BASE_TYPES)
  table.sort(all, function(a, b) return a.unit_number < b.unit_number end)
  local out, taken = {}, {}
  for i, t in ipairs(all) do
    if util.distance(t.position, target) <= VOLLEY_SEED then taken[i] = true; out[#out + 1] = t end
  end
  local k = 1
  while out[k] and #out < 400 do
    for i, t in ipairs(all) do
      if not taken[i] and util.distance(out[k].position, t.position) <= VOLLEY_LINK then taken[i] = true; out[#out + 1] = t end
    end
    k = k + 1
  end
  return out
end
local function standing(job)
  local out = {}
  for _, t in ipairs(job.group or {}) do if t.valid then out[#out + 1] = t end end
  job.group = out
  return out
end
local function blast_of(item)
  local info = item and threat.ammo(item)
  return math.max(info and info.radius or 0, BLAST_MIN)
end
-- Aim points for up to `n` flares: the standing targets a shell in flight won't hit, scored by how many stand within the blast of each; the best
-- first, the next one only if its centre is outside the blast of the ones chosen. Work: one pass over pairs.
local function aim_points(job, targets, n, radius)
  local live = {}
  for _, t in ipairs(targets) do
    local covered = false
    for _, s in ipairs(job.inflight or {}) do
      if (s.x - t.position.x) ^ 2 + (s.y - t.position.y) ^ 2 <= radius ^ 2 then covered = true break end
    end
    if not covered then live[#live + 1] = t.position end
  end
  local score = {}
  for i, p in ipairs(live) do
    local c = 0
    for _, q in ipairs(live) do if (p.x - q.x) ^ 2 + (p.y - q.y) ^ 2 <= radius ^ 2 then c = c + 1 end end
    score[i] = c
  end
  local out = {}
  while #out < n do
    local best
    for i, p in ipairs(live) do
      local far = true
      for _, c in ipairs(out) do if (p.x - c.x) ^ 2 + (p.y - c.y) ^ 2 <= radius ^ 2 then far = false break end end
      if far and (not best or score[i] > score[best]) then best = i end
    end
    if not best then break end
    out[#out + 1] = {x = live[best].x, y = live[best].y}
  end
  return out, #live
end
-- What the volley set on the world, taken away: our flares, each gun's mode as it was.
local function volley_release(job)
  for _, f in ipairs(job.live or {}) do if f.entity.valid then f.entity.destroy() end end
  job.live = nil
  for _, g in ipairs(job.guns_seen or {}) do
    if g.entity.valid and job.manual then g.entity.artillery_auto_targeting = g.auto end
  end
  job.guns_seen = nil
end
jobs.kinds.volley = {
  release = volley_release,
  start = function(rec, args)
    return {target = args.target, item = args.item, manual = args.manual, began = game.tick, flares = 0, shots = 0, hold = args.hold, at = args.at,
      held = args.held, describe = "firing artillery at " .. serpent.line(util.pos(args.target))}
  end,
  tick = function(rec, job)
    local e = rec.entity
    -- (Not `since`: jobs.resume wipes that name on a job with an item and a target. Jobs saved by 0.2.80 still carry `since`, or nothing.)
    job.began = job.began or job.since or game.tick
    job.flares, job.shots = job.flares or 0, job.shots or 0
    -- After the last flare: staying to hold the gun, looked at once a second.
    if job.holding then
      if game.tick % 60 ~= 0 then return nil end
      local h = job.holding
      if #e.surface.find_enemy_units(job.at, 60, e.force) > 0 then h.quiet_from, h.seen = game.tick, (h.seen or 0) + 1 end
      local quiet = game.tick >= h.quiet_from + QUIET_TICKS
      if not (quiet or game.tick - h.from >= HOLD_TICKS) then return nil end
      local r = h.report
      r.hold = {held_for_seconds = math.floor((game.tick - h.from) / 60), counterattack = (h.seen or 0) > 0 and "it came and was met" or "none came",
        ended = quiet and "no enemy near the gun for 15 s" or "time limit (5 minutes)", turrets_loaded_round_it = loaded_turrets_near(e, job.at)}
      return r
    end
    if game.tick % PASS_EVERY ~= 0 then return nil end
    job.group = job.group or group_of(e, job.target)
    job.total = job.total or #job.group
    local targets = standing(job)
    local guns = guns_in_reach(e, job.target)
    if #guns == 0 then util.fail("The artillery that reached " .. serpent.line(util.pos(job.target)) .. " is gone") end
    -- Each gun's mode as the owner had it, noted once; manual here when asked.
    job.guns_seen = job.guns_seen or {}
    local noted = {}
    for _, g in ipairs(job.guns_seen) do noted[g.id] = true end
    for _, g in ipairs(guns) do
      if not noted[g.unit_number] then job.guns_seen[#job.guns_seen + 1] = {id = g.unit_number, entity = g, auto = g.artillery_auto_targeting} end
      if job.manual then g.artillery_auto_targeting = false end
    end
    local radius = blast_of(job.item)
    -- Flares: the ones taken by a gun are shells in flight; the ones whose target is dead (or that waited too long) are taken away.
    local live = {}
    for _, f in ipairs(job.live or {}) do
      if not f.entity.valid then
        job.shots = job.shots + 1
        job.inflight = job.inflight or {}
        job.inflight[#job.inflight + 1] = {x = f.x, y = f.y, land = game.tick + math.ceil(f.dist / SHELL_SPEED) + LAND_SLACK}
      else
        local wanted = false
        for _, t in ipairs(targets) do
          if (t.position.x - f.x) ^ 2 + (t.position.y - f.y) ^ 2 <= (radius + 2) ^ 2 then wanted = true break end
        end
        if wanted and game.tick - f.tick < FLARE_MAX_AGE then live[#live + 1] = f else f.entity.destroy() end
      end
    end
    job.live = live
    local flying = {}
    for _, s in ipairs(job.inflight or {}) do if s.land > game.tick then flying[#flying + 1] = s end end
    job.inflight = flying
    local function report(why)
      local shells, where = 0, nil
      for _, g in ipairs(guns) do shells = shells + ammo_count(g) end
      if #targets > 0 then where = {x = math.floor(targets[1].position.x), y = math.floor(targets[1].position.y)} end
      return {guns_used = #guns, flares = job.flares, shells_fired = job.shots, group_size = job.total, targets_left = #targets, nearest_left = where,
        destroyed = (job.total or 0) - #targets, shells_in_the_guns = shells, shells_in_my_pack = job.item and e.get_item_count(job.item) or nil, ended = why,
        held = job.held, note = (job.total or 0) == 0 and "No nest or worm stands within " .. VOLLEY_SEED .. " tiles of that point: nothing was fired at." or #targets > 0 and "Some nests or worms still stand; ask again for more shells or another way." or "Everything in the group round the target is destroyed."}
    end
    -- (With the gun to hold, the job goes on after the last flare: `done` instead of ending.)
    local function done(why)
      volley_release(job)
      local r = report(why)
      if job.hold and job.at then
        job.holding = {from = game.tick, quiet_from = game.tick, report = r}
        job.describe = "holding the artillery at " .. serpent.line(util.pos(job.at))
        return nil
      end
      return r
    end
    if #targets == 0 then return done("everything in the group round the target is destroyed") end
    if game.tick - job.began > VOLLEY_TICKS then return done("time ran out") end
    -- Guns that ran out are filled from the pack (those within my reach); the rest are fed by whoever feeds them.
    if job.item then
      local empty = {}
      for _, g in ipairs(guns) do if ammo_count(g) == 0 then empty[#empty + 1] = g end end
      if #empty > 0 then top_up(rec, empty, job.item, TOP_UP_TO) end
    end
    local free = 0
    for _, g in ipairs(guns) do if ammo_count(g) > 0 then free = free + 1 end end
    if free == 0 and #live == 0 and #flying == 0 then return done("the shells ran out") end
    free = free - #live
    if free <= 0 then return nil end
    local points, aimable = aim_points(job, targets, free, radius)
    if #points == 0 then
      if #live == 0 and #flying == 0 and aimable == 0 then return done("nothing left to aim at") end
      return nil
    end
    local nearest = math.huge
    for _, g in ipairs(guns) do nearest = math.min(nearest, util.distance(g.position, job.target)) end
    for _, pt in ipairs(points) do
      local keep = {}
      local ok, result = pcall(M.artillery, rec, {mode = "fire", x = pt.x, y = pt.y, keep = keep})
      if not ok then
        if #job.live == 0 and #flying == 0 and job.flares == 0 then util.fail(type(result) == "table" and result.message or tostring(result)) end
        break
      end
      for _, f in ipairs(keep) do
        job.live[#job.live + 1] = {entity = f, x = pt.x, y = pt.y, tick = game.tick, dist = nearest}
        job.flares = job.flares + 1
      end
    end
    return nil
  end,
}
-- Started by the arty job's finish (defense_fortify): `then_fire` as plan_emplacement made it.
function M.start_volley(rec, fire, job)
  local guns = guns_in_reach(rec.entity, fire)
  if #guns == 0 then
    local first = job and job.skipped and job.skipped[1]
    util.emit(rec.id, "job_failed", {job = job and job.describe, reason = "No artillery stands within range of " .. serpent.line(util.pos(fire)) ..
      (first and (": " .. tostring(first.action) .. " failed: " .. tostring(first.why):sub(1, 200)) or "")})
    return
  end
  local at = fire.at or guns[1].position
  -- The turrets first (fortify), then this again from its finish with `fire.held` set.
  if fire.hold and not fire.hold_started then
    fire.hold_started = true
    local ok, res = pcall(M.fortify, rec, {x = at.x, y = at.y, walls = true})
    if ok then
      rec.job.then_fire = fire
      return
    end
    local why = tostring(type(res) == "table" and res.message or res)
    if not why:find("already within", 1, true) then fire.held = {not_built = why:sub(1, 200)} end
  end
  -- Held by nothing and not forced: not fired, said so.
  if fire.hold and fire.held and (fire.held.not_built or (fire.held.turrets_loaded or 0) == 0) and not fire.force then
    util.emit(rec.id, "job_failed", {job = "firing artillery at " .. serpent.line(util.pos(fire)),
      reason = "Not fired: no turret could be put up round the gun (" .. tostring(fire.held.not_built or "none loaded") .. "). The gun stands at " ..
        serpent.line(util.pos(at)) .. "; give me turrets and ammo, or call defense artillery with force true."})
    return
  end
  jobs.start(rec, "volley", {target = {x = fire.x, y = fire.y}, item = fire.item, manual = fire.manual, hold = fire.hold ~= nil and fire.held ~= nil or nil,
    at = {x = at.x, y = at.y}, held = fire.held})
end
function M.artillery(rec, args)
  local e = rec.entity
  local list = artillery_of(e)
  local mode = args.mode
  if mode ~= "auto" and mode ~= "manual" and mode ~= "fire" and mode ~= nil then util.fail("mode is auto, manual or fire") end
  local out = {artillery = #list}
  local firing = mode == "fire" and type(args.x) == "number" and type(args.y) == "number"
  if #list == 0 and not (firing and args.from_tool) then
    util.fail("There is no artillery on this surface (artillery turrets or wagons of your force). Call defense artillery with mode fire and x, y: I take a turret and shells in one trip and place it myself")
  end
  local shells, empty = 0, 0
  for _, a in ipairs(list) do
    local n = ammo_count(a)
    shells = shells + n
    if n == 0 then empty = empty + 1 end
  end
  out.shells = shells
  out.empty = empty > 0 and empty or nil
  local auto_range, manual_range = 0, 0
  if list[1] then
    auto_range, manual_range = ranges(list[1])
    out.range = {auto = math.floor(auto_range), manual = math.floor(manual_range)}
  end

  -- (manual with a target is both: switch, then fire there.)
  local fire_after = mode == "manual" and type(args.x) == "number" and type(args.y) == "number"
  if mode == "auto" or mode == "manual" then
    local changed = 0
    for _, a in ipairs(list) do
      local want = mode == "auto"
      if a.artillery_auto_targeting ~= want then a.artillery_auto_targeting = want; changed = changed + 1 end
    end
    out.mode = mode
    out.changed = changed
    out.note = mode == "auto" and "Artillery picks its own targets within the automatic range."
      or "Artillery only fires at targets I set (fire), within the longer manual range."
    if not fire_after then return out end
    mode = "fire"
  end

  if mode == "fire" then
    local x, y = args.x, args.y
    if type(x) ~= "number" or type(y) ~= "number" then util.fail("fire needs x and y: where the shells should land") end
    local target = {x = x, y = y}
    local flare = flare_name()
    if not flare then util.fail("This game has no artillery flare (the artillery targeting remote's target), so artillery can't be aimed by script") end
    -- Friendly fire: what the loaded guns would throw spreads as far as its prototype says (an unreadable one counts as 6 tiles) and
    -- a margin more; nothing of ours may stand inside, the engineer included.
    local widest = 0
    if #list == 0 then
      -- (No gun yet: what the shells it would bring throw.)
      local _, total = holdings(rec)
      local proto = turret_on_hand(total)
      local shell = proto and shell_choice(rec, arms.proto_categories(proto), total)
      if shell then widest = math.max(widest, next(threat.ammo(shell).damage) == nil and 6 or threat.ammo(shell).radius) end
    end
    for _, a in ipairs(list) do
      local inv = ammo_inventory(a)
      for _, stack in ipairs(inv and inv.get_contents() or {}) do
        local info = threat.ammo(stack.name)
        widest = math.max(widest, next(info.damage) == nil and 6 or info.radius)
      end
    end
    local reach = widest + BLAST_MARGIN
    local own, own_d = own_near(e, target, reach)
    if util.distance(e.position, target) < reach and (not own_d or util.distance(e.position, target) < own_d) then
      own, own_d = nil, util.distance(e.position, target)
      util.fail("Not fired: " .. serpent.line(util.pos(target)) .. " is " .. math.floor(own_d) .. " tiles from the engineer itself and the shells' blast reaches " ..
        math.floor(widest) .. " tiles (plus " .. BLAST_MARGIN .. " margin)")
    end
    if own then
      util.fail("Not fired: " .. serpent.line(util.pos(target)) .. " is " .. math.floor(own_d) .. " tiles from your " .. own.name .. " at " ..
        serpent.line(util.pos(own.position)) .. " and the shells' blast reaches " .. math.floor(widest) .. " tiles (plus " .. BLAST_MARGIN ..
        " margin). Aim further from your own buildings")
    end
    -- From the tool: nothing standing within the blast of a charted spot is not fired at (force overrides); uncharted is said and allowed.
    if args.from_tool and not args.force then
      if util.distance(e.position, target) <= ENGINEER_SIGHT or e.force.is_chunk_charted(e.surface, {math.floor(x / 32), math.floor(y / 32)}) then
        if #enemies_of.near(e.surface, e.force, target, widest + BLAST_MARGIN + BLAST_MIN, enemies_of.BASE_TYPES) == 0 then
          local near, nd = enemies_of.enemy_bases(e.surface, target, 600, e.force), nil
          for _, b in ipairs(near) do local d = util.distance(b.position, target); if not nd or d < nd then nd, out.nearest_base = d, util.pos(b.position) end end
          util.fail("Not fired: no nest or worm stands within the blast of " .. serpent.line(util.pos(target)) .. (nd and (", the nearest one is at " ..
            serpent.line(out.nearest_base) .. ", " .. math.floor(nd) .. " tiles away") or " or within 600 tiles of it") .. ". Pass force true to fire anyway")
        end
      else
        out.uncharted = "that spot is not charted: I can't tell whether anything stands there"
      end
    end
    local reaching, loaded_far = 0, nil
    for _, a in ipairs(list) do
      local _, manual = ranges(a)
      local d = util.distance(a.position, target)
      if d <= manual and ammo_count(a) > 0 then reaching = reaching + 1
      elseif ammo_count(a) > 0 then loaded_far = math.min(loaded_far or d, d) end
    end
    -- Guns that reach and will draw an attack: turrets round them first (fortify's code), the volley after, the engineer holding (hold false: not).
    if args.from_tool and reaching > 0 and args.hold ~= false then
      local gun
      for _, a in ipairs(guns_in_reach(e, target)) do if ammo_count(a) > 0 then gun = a break end end
      local chests, total = holdings(rec)
      local hold = gun and hold_check(rec, gun.position, target, args, total)
      if hold then
        local fire = {x = target.x, y = target.y, count = args.count, volley = true, manual = args.mode == "manual" or util.distance(gun.position, target) > ranges(gun),
          item = shell_choice(rec, arms.turret_categories(gun), total), at = {x = gun.position.x, y = gun.position.y}, hold = hold, force = args.force}
        M.start_volley(rec, fire, nil)
        out.started = "turrets go up round the gun at " .. serpent.line(util.pos(gun.position)) .. " first (sized by the " .. hold.units ..
          " units the nests can send), then it fires, and I stay to hold it"
        out.hold = hold
        out.note = "job_done says what was destroyed and how the hold went."
        return out
      end
    end
    -- Guns that reach but hold fewer shells than the fire needs are topped up first (once: the finish of that job fires without `from_tool`).
    local loading, why
    local want_load = #list > 0
    if reaching > 0 then
      -- (Only when what they hold is less than the fire needs.)
      local held = 0
      local _, count = holdings(rec)
      for _, g in ipairs(list) do
        local _, manual = ranges(g)
        if util.distance(g.position, target) <= manual then held = held + ammo_count(g) end
      end
      local shell = shell_choice(rec, arms.turret_categories(list[1]), count)
      want_load = shell ~= nil and held < shells_needed(rec, target, shell, list[1].name)
    end
    if args.from_tool and want_load then loading, why = load_artillery(rec, list, target, args) end
    if reaching == 0 and not loading and not why and args.from_tool then
      -- Nothing of ours reaches it: bring a gun (take, place, load and fire).
      local planned = plan_emplacement(rec, target, args)
      planned.artillery = #list
      return planned
    end
    if loading then
      out.started = "loading the artillery first: " .. loading.shells .. " " .. loading.loading .. " into " .. loading.into .. " turret(s)"
      out.note = "It fires at " .. serpent.line(util.pos(target)) .. " once they are loaded; job_done says how many shells went in."
      return out
    end
    if reaching == 0 then
      if why then util.fail("No loaded artillery reaches " .. serpent.line(util.pos(target)) .. ": " .. why) end
      util.fail("No loaded artillery reaches " .. serpent.line(util.pos(target)) .. " (manual range " .. math.floor(manual_range) .. " tiles" ..
        (loaded_far and (", the nearest loaded one is " .. math.floor(loaded_far) .. " away") or ", none has shells: insert artillery-shell into them") .. ")")
    end
    -- Not held (hold false) and not a single spot asked for (`spot`, or a `count` of shells for it): the same volley, at the group, without the turrets.
    if args.from_tool and reaching > 0 and args.hold == false and not args.spot and not args.count then
      local gun
      for _, a in ipairs(guns_in_reach(e, target)) do if ammo_count(a) > 0 then gun = a break end end
      local _, total = holdings(rec)
      -- (No shells in the pack is fine: the guns hold their own, fed by whoever feeds them.)
      local item = gun and shell_choice(rec, arms.turret_categories(gun), total)
      if gun then
        jobs.start(rec, "volley", {target = {x = target.x, y = target.y}, item = item, manual = args.mode == "manual" or util.distance(gun.position, target) > ranges(gun),
          at = {x = gun.position.x, y = gun.position.y}})
        out.started = "firing at the group of nests and worms round " .. serpent.line(util.pos(target)) .. " with every loaded gun that reaches it"
        out.note = "job_done says how many were destroyed and how many stand; the flares are mine and are taken away at the end, each gun's mode put back."
        return out
      end
    end
    local count = math.floor(math.min(math.max(args.count or 1, 1), 10))
    local made = 0
    for _ = 1, count do
      local f = e.surface.create_entity{name = flare, position = target, force = e.force, movement = {0, 0}, height = 0,
        vertical_speed = 0, frame_speed = 1}
      if f then made = made + 1; if args.keep then args.keep[#args.keep + 1] = f end end
    end
    local auto_guns = 0
    for _, a in ipairs(list) do if a.artillery_auto_targeting then auto_guns = auto_guns + 1 end end
    out.auto_targeting_guns = auto_guns
    out.mode_now = auto_guns == 0 and "manual" or (auto_guns == #list and "auto" or "mixed")
    out.fired_at = util.pos(target)
    out.flares = made
    out.in_range = reaching
    out.range = out.range or {auto = math.floor(auto_range), manual = math.floor(manual_range)}
    local nearest
    for _, a in ipairs(list) do nearest = math.min(nearest or math.huge, util.distance(a.position, target)) end
    out.distance_to_target = nearest and math.floor(nearest) or nil
    out.note = made > 0 and ("Targeting flare placed like the artillery remote does; the guns turn and fire if in range." ..
      (auto_guns > 0 and " The guns are still in automatic mode: call mode manual if you were asked to switch them." or ""))
      or "The game refused the flare."
    return out
  end

  -- No mode: the state.
  local auto, manual = 0, 0
  for _, a in ipairs(list) do if a.artillery_auto_targeting then auto = auto + 1 else manual = manual + 1 end end
  out.auto_targeting = auto
  out.manual_only = manual
  return out
end

---------------------------------------------------------------------------
-- The tool

return {artillery_of = artillery_of}
