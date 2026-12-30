-- Defense artillery: reach, shells, flares and manual fire.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local claims = require("scripts.production.claims")
local inventory = require("scripts.core.inventory")
local handcraft = require("scripts.core.handcraft")
local copies = require("scripts.core.copy")
local sorted = require("scripts.core.sorted")
local jobs = require("scripts.job.jobs")
local supply = require("scripts.job.supply")
local threat = require("scripts.knowledge.threat")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.knowledge.arms")
local danger = require("scripts.knowledge.danger")
local enemies_of = require("scripts.core.enemies")
local locate = require("scripts.core.where")
local defense_ammo = require("scripts.combat.defense_ammo")
local volley = require("scripts.combat.defense_volley")
local gunproto = require("scripts.core.gun_proto")
local ammo_count = defense_ammo.ammo_count
local ammo_inventory = defense_ammo.ammo_inventory
local BLAST_MARGIN = arms.BLAST_MARGIN
local ENGINEER_SIGHT = 100 -- (SIGHT of clear_scan: what the engineer sees by itself)
local own_near = arms.own_near

local function artillery_of(e)
  local out = e.surface.find_entities_filtered{force = e.force, type = {"artillery-turret", "artillery-wagon"}}
  table.sort(out, function(a, b) return a.unit_number < b.unit_number end)
  return out
end
M.artillery_of = artillery_of
-- (A prototype's ranges with the force's research: also what a gun still in the pack will have.) The prototype's part is kept by name
-- (read per gun and per target); `modifier`: the force's artillery_range_modifier, when the caller read it for a whole pass.
local reach_of = {}
local function proto_ranges(proto, force, modifier)
  local name = proto.name
  local kept = reach_of[name]
  if not kept then
    local ap = gunproto.attack(proto)
    kept = {base = ap and ap.range or proto.turret_range or 0, manual = proto.manual_range_modifier or 1}
    reach_of[name] = kept
  end
  local auto = kept.base * (1 + (modifier or force.artillery_range_modifier or 0))
  return auto, auto * kept.manual
end
local function ranges(entity, modifier) return proto_ranges(entity.prototype, entity.force, modifier) end
M.ranges = ranges -- (the eval's setup places a nest between the two)
-- Said by `place` of an artillery turret (kind_place reads it through the jobs facade).
jobs.range_note = function(entity)
  local auto, manual = ranges(entity)
  return "it fires by itself up to " .. math.floor(auto) .. " tiles and at flares by hand up to " .. math.floor(manual) .. " (defense artillery fire does all of it)"
end
local function flare_name()
  local names = sorted.keys(prototypes.get_entity_filtered{{filter = "type", type = "artillery-flare"}})
  return names[1]
end
local SHELLS_EACH, HOLD_SLOTS, HOLD_ASK = 10, 12, 200
-- How many of `item` are on hand for `need`: in the pack and where the engine says they are had; and its answer.
local function on_hand(rec, item, need)
  local held = rec.entity.get_item_count(item)
  local a = M.supplies(rec, item, math.max(need - held, 1))
  return held + M.supply_brings(a), a
end
-- The same as a lookup, for who only weighs one kind against another.
local function holdings(rec, need)
  return function(name) return (on_hand(rec, name, need)) end
end
-- Steps that take `need` of `item` into the pack: what the pack lacks, from where it is had.
local function take_steps(rec, item, need, steps)
  local lacking = need - rec.entity.get_item_count(item)
  if lacking <= 0 then return end
  local _, a = on_hand(rec, item, need)
  M.supply_takes(rec, a, item, lacking, steps, "shells")
end
-- What an ask says of `item` when none is had but some lies somewhere: " <where and why>", or "".
local function not_fetched(rec, item, need)
  local said = M.supply_said(rec, M.supplies(rec, item, need), item, need)
  return said and (". " .. said) or ""
end
-- The same for whatever shell the guns of `cats` take.
local function no_shells(rec, cats, need)
  if not supply.look_over(rec) then supply.refuse() end
  for _, a in ipairs(arms.ammo_list()) do
    if cats[a.category] then
      local said = not_fetched(rec, a.name, need)
      if said ~= "" then return said end
    end
  end
  return ""
end
-- Shells it takes to destroy the nests and worms `targets` (volley.entries; units die of the blast and aren't counted): each one's health over
-- what one shell does to it after its resistances and the force's research, with threat.KILL_MARGIN over. 2 when there are none.
local function shells_needed(rec, targets, item, turret_name)
  local info = threat.ammo(item)
  local mult = threat.shot_stats(rec.entity.force, nil, item, turret_name).mult
  local total, each = 0, {}
  for _, t in ipairs(targets) do
    local name = t.entity.name
    if not each[name] then
      local resist = threat.resistances(prototypes.entity[name])
      each[name] = math.max(threat.per_shot(info, resist, mult) + threat.over_time(info, resist, mult), 1)
    end
    total = total + math.ceil(t.entity.health / each[name])
  end
  return math.max(math.ceil(total * threat.KILL_MARGIN), 2)
end
-- The shell item to use for guns taking `cats`: the best one on hand that is safe to fire, its count on hand.
local function shell_choice(rec, cats, total)
  local item, _, n = arms.pick{count = total, cats = cats}
  return item, n
end
-- The shells of the pack that `gun` fires, if any: what `clear`'s artillery stage feeds the guns with.
function M.shells_in_pack(rec, gun)
  return (shell_choice(rec, arms.turret_categories(gun), function(n) return rec.entity.get_item_count(n) end))
end
-- Fills guns from the pack up to `to` shells each (the engineer must be within reach of them): what went in.
local function top_up(rec, guns, item, to)
  local e, put = rec.entity, 0
  local main = e.get_main_inventory()
  for _, g in ipairs(guns) do
    if e.can_reach_entity(g) then
      local ammo = arms.ammo_inventory(g)
      -- (Each quality's own stacks: taken and put back by name alone, it isn't kept.)
      for _, c in ipairs(main.get_contents()) do
        local room = c.name == item and to - ammo_count(g) or 0
        if room > 0 then put = put + inventory.move_items(main, ammo, item, c.quality, room) end
      end
    end
  end
  return put
end
M.top_up_guns = top_up

-- How many shells to take along of the `needed` ones: what is to be had and the pack has room for. A shell can take a whole slot, so when turrets,
-- ammo and walls are to be fetched too (`hold`) HOLD_SLOTS slots are left for them.
local function shells_to_carry(rec, shell, needed, hold)
  local e = rec.entity
  local room = e.get_main_inventory().get_insertable_count(shell)
  if hold then room = math.max(room - HOLD_SLOTS * prototypes.item[shell].stack_size, math.min(room, SHELLS_EACH)) end
  return math.min(needed, (on_hand(rec, shell, needed)), e.get_item_count(shell) + room)
end
-- The guns that reach `target` (`guns`) topped up before they fire, when together they hold fewer shells than `needed`: a steps job takes shells
-- from the pack and the chests the owner gave (jobs.allowed_chests), puts them in, and then goes on with `fire` (the `arty` kind's end). Each gun
-- up to its share, at least SHELLS_EACH, as far as it takes them (its ammo inventory says, not the prototype). nil when nothing is to be loaded,
-- and why when there are no shells to be had.
local function load_artillery(rec, guns, needed, fire)
  local total = holdings(rec, SHELLS_EACH)
  local held = 0
  for _, g in ipairs(guns) do held = held + ammo_count(g) end
  if #guns == 0 or held >= needed then return nil end
  local item = shell_choice(rec, arms.turret_categories(guns[1]), total)
  if not item then
    return nil, "no artillery shells in the pack or anywhere I may take them from" .. no_shells(rec, arms.turret_categories(guns[1]), SHELLS_EACH)
  end
  local to = math.max(SHELLS_EACH, math.ceil(needed / #guns))
  local want, fill, need = {}, {}, 0
  for _, g in ipairs(guns) do
    local room = math.min(to - ammo_count(g), arms.ammo_inventory(g).get_insertable_count(item))
    if room > 0 then want[#want + 1], fill[#fill + 1], need = g, room, need + room end
  end
  local steps = {}
  need = shells_to_carry(rec, item, need, fire.hold)
  take_steps(rec, item, need, steps)
  local given, left = 0, need
  for k, g in ipairs(want) do
    local n = math.min(fill[k], left)
    if n > 0 then
      steps[#steps + 1] = {action = "insert", item = item, count = n, x = g.position.x, y = g.position.y, tag = "shells", bundle = #steps + 1}
      given, left = given + n, left - n
    end
  end
  if #steps == 0 then return nil end
  jobs.start(rec, "arty", {steps = steps, tolerant = true, defense = "arty", describe = "loading " .. given .. " " .. item .. " into " .. #want .. " artillery turret(s)"})
  rec.job.then_fire = fire
  return {loading = item, shells = given, into = #want}
end

---------------------------------------------------------------------------
-- No gun reaches: bring one. One trip with the turret and the shells, a spot inside the manual range with a margin, as far from the
-- enemies as that allows, clear of every worm's and nest's reach, towards the base; then place, and the volley loads the gun (as far as it
-- takes shells) and fires flares.

-- The artillery turret prototype whose item is on hand (pack or chests), by name: it and the item.
local function turret_on_hand(total)
  local names = sorted.keys(prototypes.get_entity_filtered{{filter = "type", type = "artillery-turret"}})
  for _, name in ipairs(names) do
    local proto = prototypes.entity[name]
    local ok, items = pcall(function() return proto.items_to_place_this end)
    local item = ok and items and items[1] and (items[1].name or items[1])
    if item and total(item) > 0 then return proto, item end
  end
end
local function no_turret(rec)
  for _, name in ipairs(sorted.keys(prototypes.get_entity_filtered{{filter = "type", type = "artillery-turret"}})) do
    local item = prototypes.entity[name].items_to_place_this
    local said = item and not_fetched(rec, item[1].name or item[1], 1) or ""
    if said ~= "" then return said end
  end
  return ""
end
-- Spots round `target` from the outer range inwards, the base's side first. Each must take the turret and be safe (danger.assess).
local SPOT_STEP, ANGLE_STEP, ASSESS_MAX, BASE_SEARCH = 10, 20, 12, 24
-- How many units the nests of `targets` can send at the gun that shells them: each spawner's own count;
-- and the kind most of them send now (nil: no spawner among them), which the defenses are sized against however far off the nests stand.
local function units_sendable(targets)
  local n, by, kind = 0, {}, nil
  for _, t in ipairs(targets) do
    if t.entity.type == "unit-spawner" then
      local proto = t.entity.prototype
      local count = enemies_of.sends(proto)
      n = n + count
      by[proto.name] = (by[proto.name] or 0) + count
      if not kind or by[proto.name] > by[kind] then kind = proto.name end
    end
  end
  local surface = kind and targets[1].entity.surface
  local unit = kind and enemies_of.spawned(prototypes.entity[kind], game.forces.enemy.get_evolution_factor(surface))
  return n, unit and unit.name or nil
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
        if e.surface.is_chunk_generated(geometry.chunk(p)) then
          local at = e.surface.find_non_colliding_position(proto.name, p, 6, 2)
          if at and util.distance(at, target) <= reach and not own_near(e, at, CLUTTER) and danger.assess(e.surface, at, e.force).level == "safe" then return at end
        end
      end
    end
  end
  return nil
end
local function emplacement(rec, target, proto, units)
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
      if not (units > 0 and own_near(e, at, CLUTTER)) then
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
      if e.surface.is_chunk_generated(geometry.chunk(at))
        and assessed < ASSESS_MAX and util.can_build(e.surface, e.force, proto.name, at, 0) then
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
-- The fewest loaded turrets that can hold a gun against `units` attackers.
local LEAST, LEAST_BIG, BIG_UNITS = 2, 3, 40
function M.turrets_to_hold(units) return units > BIG_UNITS and LEAST_BIG or LEAST end
-- Turrets of ours that can fire within DEFENDED tiles of `at` (a battery that already has them isn't built round again).
local function loaded_turrets_near(e, at)
  return #arms.defenders(e.surface, e.force, at, DEFENDED)
end
M.loaded_turrets_near = loaded_turrets_near
-- How many turrets could be had for the hold now (held, in the chests the owner gave, or craftable) and why none when none: with the ammo
-- they would need.
local function turrets_to_hold_with(rec, total, at, target)
  local e = rec.entity
  local expect = {enemies = threat.enemies(e.surface, e.force, target, threat.AROUND)}
  local item = arms.item_for(e.force, "ammo-turret", total, e, at, expect)
  if not item then return 0, "no turret is held or can be made" end
  local n = total(item) + handcraft.count(e, item)
  local placed = prototypes.item[item].place_result
  if placed and placed.type == "ammo-turret" then
    local ctx = arms.turret_ctx(e.force, placed, {enemies = expect.enemies})
    ctx.e, ctx.full, ctx.recipe, ctx.holder = e, defense_ammo.AMMO_START, true, {get_item_count = total}
    local ammo = arms.supply(ctx)
    if not ammo then return 0, "no ammo for the " .. item .. " is held or can be made" end
  end
  return n
end
-- What the hold needs for a gun at `at` firing at `target`, whose nests can send `units`: {units, have} - nil when it is off (hold false), nothing
-- can come or the gun is already defended. How many turrets it gets is fortify's to size (by the wave, coverage and walls); here only whether
-- it can hold at all, with the loaded ones that stand there counted: it refuses (util.fail) under the least when `force` isn't set.
local function hold_check(rec, at, target, args, total, units)
  total = holdings(rec, HOLD_ASK) -- (turrets' magazines: more than the shells' lookup asks for)
  local e = rec.entity
  if args.hold == false or units == 0 then return nil end
  local standing = loaded_turrets_near(e, at)
  if standing >= LEAST_BIG then return nil end
  local have, why = turrets_to_hold_with(rec, total, at, target)
  local least = M.turrets_to_hold(units)
  if have + standing < least and not args.force then
    util.fail(string.format("Not fired: I couldn't hold the gun. The nests there can send about %d units, holding it takes %d loaded turrets at the least; %d stand there and I can build %d%s. " ..
      "Bring turrets and ammo to your chests, or call again with force true to fire anyway, or hold false.", units, least, standing, have, why and (" (" .. why .. ")") or ""))
  end
  return {units = units, have = have}
end
-- The order to fire at the whole group `targets` round `target` with the gun at `at` and the others that reach it:
-- the one shape every way of firing makes, run by M.start_volley. Refuses when the gun can't be held.
local function fire_order(rec, target, args, targets, at, item, total)
  local units, unit = units_sendable(targets)
  return {x = target.x, y = target.y, volley = true, item = item, at = util.pos(at), units = units, unit = unit, force = args.force,
    hold = hold_check(rec, at, target, args, total, units)}
end
local function hold_text(hold)
  return "turrets go up round the gun first (sized by the " .. hold.units .. " units the nests can send), then it fires, and I stay to hold it"
end
-- What the nests round `target` can send is remembered: a fortification is sized by it, this one and later ones (defense_expect).
local function remember_shelled(rec, target, units, unit)
  if units <= 0 then return end
  rec.defense = rec.defense or {}
  rec.defense.shelled = {x = target.x, y = target.y, tick = game.tick, units = units, unit = unit}
end
-- `fortify` with `artillery` true (a fortified artillery at the place the owner names): one trip with a gun and shells, the gun goes up at the
-- place itself and is loaded, and then the turrets and walls close round it (the `arty` kind's end starts `args` as the fortify it is). One that
-- stands there already is loaded and fortified. Nothing is fired: `clear` and `defense artillery` do that, with every gun in reach.
local GUN_SLACK = 8
function M.fortified_gun(rec, args)
  local e, center = rec.entity, {x = args.x, y = args.y}
  local total = holdings(rec, SHELLS_EACH)
  local there, at
  for _, g in ipairs(artillery_of(e)) do if not there and util.distance(g.position, center) <= GUN_SLACK then there, at = g, util.pos(g.position) end end
  local proto, turret_item = turret_on_hand(total)
  local steps = {}
  if not there then
    if not proto then
      if not supply.look_over(rec) then supply.refuse() end
      util.fail("I have no artillery turret in the pack or anywhere I may take one from. Get one (craft it if the research is done), or call fortify without artillery for the turrets and walls alone" .. no_turret(rec))
    end
    at = e.surface.find_non_colliding_position(proto.name, center, GUN_SLACK, 1, true)
    if not at then util.fail("No free spot for the " .. turret_item .. " within " .. GUN_SLACK .. " tiles of " .. serpent.line(util.pos(center))) end
    -- (The gun stays: the nearest spot off claimed ground within the same slack; none: where it was asked for, and said.)
    local claimed = claims.claimed_in(rec)
    if claimed(proto, at) then
      local off
      for _, r in ipairs({3, 5, 7}) do
        for _, o in ipairs({{-1, 0}, {0, -1}, {0, 1}, {1, 0}, {-1, -1}, {-1, 1}, {1, -1}, {1, 1}}) do
          local p = e.surface.find_non_colliding_position(proto.name, {x = center.x + o[1] * r, y = center.y + o[2] * r}, 2, 1, true)
          if p and util.distance(p, center) <= GUN_SLACK and not claimed(proto, p) then off = p break end
        end
        if off then break end
      end
      if off then at = off else claims.say_taken(rec, proto.name, at) end
    end
    take_steps(rec, turret_item, 1, steps)
  end
  local _, manual = proto_ranges(there and there.prototype or proto, e.force)
  local targets = volley.entries(enemies_of.near(e.surface, e.force, at, manual, enemies_of.BASE_TYPES))
  local shell = shell_choice(rec, there and arms.turret_categories(there) or arms.proto_categories(proto), total)
  local carry = 0
  if shell then
    local needed = math.max(shells_needed(rec, targets, shell, there and there.name or proto.name), SHELLS_EACH)
    carry = shells_to_carry(rec, shell, needed, true)
    take_steps(rec, shell, carry, steps)
  end
  if not there then steps[#steps + 1] = {action = "place", item = turret_item, x = at.x, y = at.y, tag = "artillery"} end
  local fill = math.min(carry, SHELLS_EACH - (there and ammo_count(there) or 0))
  if fill > 0 then steps[#steps + 1] = {action = "insert", item = shell, count = fill, x = at.x, y = at.y, tag = "shells", bundle = #steps + 1} end
  local round = copies.shallow(args)
  round.artillery, round.x, round.y = nil, at.x, at.y
  -- (Sized by what the nearest base in its range can send: the gun fires at that one by itself.)
  local nearest = geometry.nearest(targets, at)
  if nearest then round.sendable, round.sendable_unit = units_sendable(volley.group_of(e, nearest)) end
  if #steps == 0 then return M.fortify_tool(rec, round) end
  jobs.start(rec, "arty", {steps = steps, tolerant = true, defense = "arty", describe = "setting up a fortified artillery at " .. serpent.line(util.pos(at))})
  rec.job.then_fortify = round
  return {started = (there and "loading the artillery that stands at " or ("taking " .. turret_item .. " and placing it at ")) .. serpent.line(util.pos(at)) ..
      ", then the turrets and walls round it", shells_carried = carry, range = {manual = math.floor(manual)}, nests_and_worms_in_range = #targets,
    note = (shell and "" or "There are no artillery shells in the pack or anywhere I may take them from" .. no_shells(rec, arms.proto_categories(proto), SHELLS_EACH) .. ": it will stand empty. ") .. "job_done says what stands; then clear shells the nests in its range."}
end
local SPOT_NEAR = 12
local function plan_emplacement(rec, target, args)
  local e = rec.entity
  local total = holdings(rec, SHELLS_EACH)
  local proto, turret_item = turret_on_hand(total)
  if not proto then
    if not supply.look_over(rec) then supply.refuse() end
    util.fail("No artillery reaches " .. serpent.line(util.pos(target)) .. " and I have no artillery turret in the pack or anywhere I may take one from to place one. " ..
      "Get one (craft it if the research is done) and ask again" .. no_turret(rec))
  end
  local shell = shell_choice(rec, arms.proto_categories(proto), total)
  if not shell then
    local none = no_shells(rec, arms.proto_categories(proto), SHELLS_EACH)
    util.fail("No artillery reaches " .. serpent.line(util.pos(target)) .. " and there are no artillery shells in the pack or anywhere I may take them from" .. none)
  end
  local targets = volley.group_of(e, target)
  -- (`spot`, or a `count` of shells: what stands at that point alone.)
  local spot = (args.spot or args.count) and {} or nil
  if spot then
    for _, t in ipairs(targets) do if util.distance(t, target) <= SPOT_NEAR then spot[#spot + 1] = t end end
    targets = spot
  end
  local at, auto, manual, _, at_base = emplacement(rec, target, proto, (units_sendable(targets)))
  if not at then
    util.fail("No artillery reaches " .. serpent.line(util.pos(target)) .. ", and no free, safe spot lies within the manual range (" .. math.floor(manual) ..
      " tiles, automatic " .. math.floor(auto) .. ") of it, outside the reach of the worms and nests there. Clear them another way or aim elsewhere")
  end
  at = geometry.tile_center(at.x, at.y)
  -- (Nothing known to stand at the spot - uncharted, or `force`: the shells asked for fall there, no group to finish.)
  local blind = spot and #spot == 0
  local fire = blind and {x = target.x, y = target.y, count = args.count or 1} or fire_order(rec, target, args, targets, at, shell, total)
  fire.group = not blind and spot or nil
  local needed = math.max(shells_needed(rec, targets, shell, proto.name), args.count or 1)
  -- (One trip: the turret and the shells together; what the pack has no room for stays where it is, and the pack has to hold the turret.)
  local carry = shells_to_carry(rec, shell, needed, fire.hold)
  if carry <= 0 then util.fail("No room in my pack for the artillery shells: free some space first") end
  local steps = {}
  take_steps(rec, turret_item, 1, steps)
  take_steps(rec, shell, carry, steps)
  steps[#steps + 1] = {action = "place", item = turret_item, x = at.x, y = at.y, tag = "artillery"}
  if blind then steps[#steps + 1] = {action = "insert", item = shell, count = math.min(carry, SHELLS_EACH), x = at.x, y = at.y, tag = "shells", bundle = #steps + 1} end
  local distance = util.distance(at, target)
  jobs.start(rec, "arty", {steps = steps, tolerant = true, defense = "arty",
    describe = "setting up artillery at " .. serpent.line(util.pos(at)) .. " to fire at " .. serpent.line(util.pos(target))})
  rec.job.then_fire = fire
  return {started = "taking " .. turret_item .. " and " .. carry .. " " .. shell .. " in one trip, placing the gun at " .. serpent.line(util.pos(at)) ..
    " and firing at " .. serpent.line(util.pos(target)),
    placed_at = util.pos(at), distance_to_target = math.floor(distance), range = {auto = math.floor(auto), manual = math.floor(manual)},
    mode = distance > auto and "manual" or "auto", at_base = at_base or nil, shells_carried = carry, shells_estimated_needed = needed,
    hold = fire.hold and hold_text(fire.hold) or (args.hold == false and "not held (hold false)" or nil),
    note = "job_done says what was destroyed and how the hold went. Hitting nests sends their units to the gun and to me."}
end

---------------------------------------------------------------------------
-- The artillery's lists, run by the steps kind, each with its own end. `defense` stays on the job: it is what the others ask of it.

-- Loading guns before a volley, and bringing one up.
jobs.kinds.arty = {
  start = jobs.kinds.steps.start, tick = jobs.kinds.steps.tick,
  shows = "steps", was = {tag = "arty"},
  finished = function(rec, job, ok, result)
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
  end,
}
-- A fortify round a gun with a volley waiting for it (M.start_volley): the turrets are up, or were not, and it starts with how that went.
jobs.kinds.fortify_fire = {
  start = jobs.kinds.steps.start, tick = jobs.kinds.steps.tick,
  shows = "steps", was = {tag = "fortify", holds = "then_fire"},
  finished = function(rec, job, ok)
    local fire = job.then_fire
    local r = ok and jobs.defense_result(rec, job) or {}
    fire.held = {turrets_loaded = r.turrets_loaded or 0, ammo_put_in = r.ammo_put_in, skipped = r.skipped_total, not_built = (not ok) and "the fortify job failed" or nil}
    local why = M.start_volley(rec, fire, job)
    if why then util.emit(rec.id, "job_failed", {job = job.describe, reason = why}) end
    return true
  end,
}

---------------------------------------------------------------------------
-- Firing at a group (defense_volley), and then, with a gun to hold, staying until the counterattack is over.
jobs.kinds.volley = {
  release = volley.release,
  start = function(rec, args)
    return {target = args.target, group = args.group, item = args.item, began = game.tick, hold = args.hold, at = args.at,
      held = args.held, describe = "firing artillery at " .. serpent.line(util.pos(args.target))}
  end,
  tick = function(rec, job)
    local h = job.holding
    if not h then
      local r = volley.step(rec, job, job)
      if not r then return nil end
      r.held = job.held
      if not (job.hold and job.at) then return r end
      job.holding = {from = game.tick, quiet_from = game.tick, report = r}
      job.describe = "holding the artillery at " .. serpent.line(util.pos(job.at))
      return nil
    end
    -- (Looked at once a second.)
    if game.tick % 60 ~= 0 then return nil end
    local e = rec.entity
    if enemies_of.any_near(e.surface, e.force, job.at, 60, enemies_of.ROAMING_TYPES) then h.quiet_from, h.seen = game.tick, (h.seen or 0) + 1 end
    local quiet = game.tick >= h.quiet_from + QUIET_TICKS
    if not (quiet or game.tick - h.from >= HOLD_TICKS) then return nil end
    h.report.hold = {held_for_seconds = math.floor((game.tick - h.from) / 60), counterattack = (h.seen or 0) > 0 and "it came and was met" or "none came",
      ended = quiet and "no enemy near the gun for 15 s" or "time limit (5 minutes)", turrets_loaded_round_it = loaded_turrets_near(e, job.at)}
    return h.report
  end,
}
-- Runs a fire order (fire_order): the turrets first when the gun is to be held (fortify, which comes back here when it ends), then the volley.
-- Returns why it wasn't started, or nil. `job`: the one that placed or loaded the guns.
function M.start_volley(rec, fire, job)
  local e = rec.entity
  local guns = volley.guns_in_reach(e, fire)
  if #guns == 0 then
    local first = job and job.skipped and job.skipped[1]
    return "No artillery stands within range of " .. serpent.line(util.pos(fire)) ..
      (first and (": " .. tostring(first.action) .. " failed: " .. tostring(first.why):sub(1, 200)) or "")
  end
  local at = fire.at or guns[1].position
  if fire.shelled_before == nil then fire.shelled_before = rec.defense and rec.defense.shelled or false end
  remember_shelled(rec, fire, fire.units or 0, fire.unit)
  if fire.hold and not fire.hold_started then
    fire.hold_started = true
    local ok, res = pcall(M.fortify, rec, {x = at.x, y = at.y, walls = true})
    if not ok then util.unexpected("artillery fortify", res) end
    if ok then
      rec.job.then_fire, rec.job.kind = fire, "fortify_fire"
      return nil
    end
    local why = tostring(type(res) == "table" and res.message or res)
    local no = util.walk_no(res)
    fire.held = {not_built = not (no and no.code == "turrets_there") and why:sub(1, 200) or nil}
  end
  -- Held by nothing and not forced: not fired, said so. (The loaded turrets that stand there count, whoever built them.)
  if fire.hold and not fire.force and loaded_turrets_near(e, at) == 0 then
    if rec.defense then rec.defense.shelled = fire.shelled_before or nil end -- (not fired: nothing was stirred up)
    return "Not fired: no loaded turret stands round the gun (" .. tostring(fire.held and fire.held.not_built or "none could be put up") .. "). The gun stands at " ..
      serpent.line(util.pos(at)) .. "; give me turrets and ammo, or call defense artillery with force true."
  end
  jobs.start(rec, "volley", {target = {x = fire.x, y = fire.y}, group = fire.group, item = fire.item, hold = fire.hold ~= nil or nil,
    at = util.pos(at), held = fire.held})
  return nil
end
-- Fires at the whole group round `target` with every gun that reaches it (the tool's own fire, unless one spot or a number of shells was asked
-- for): loads them first when they hold too few shells. nil when no gun reaches or none has shells nor can be given any.
local function fire_at_group(rec, target, args)
  local e = rec.entity
  local guns = volley.guns_in_reach(e, target)
  local gun = guns[1]
  if not gun then return nil end
  local total = holdings(rec, SHELLS_EACH)
  local item = shell_choice(rec, arms.turret_categories(gun), total)
  for _, g in ipairs(guns) do if ammo_count(g) > 0 then gun = g break end end
  if ammo_count(gun) == 0 and not item then return nil end
  local targets = volley.group_of(e, target)
  local fire = fire_order(rec, target, args, targets, gun.position, item, total)
  local out = {hold = fire.hold and hold_text(fire.hold) or nil,
    note = "job_done says how many were destroyed and how many stand, and how the hold went; the flares are mine and go at the end, each gun's mode is put back."}
  local loading = item and load_artillery(rec, guns, shells_needed(rec, targets, item, gun.name), fire)
  if loading then
    out.started = "loading the artillery first: " .. loading.shells .. " " .. loading.loading .. " into " .. loading.into .. " turret(s)"
  else
    local why = M.start_volley(rec, fire)
    if why then util.fail(why) end
    out.started = "firing at the group of " .. #targets .. " nests and worms round " .. serpent.line(util.pos(target)) .. " with the " .. #guns .. " gun(s) that reach it"
  end
  return out
end
-- Friendly fire: what the loaded guns would throw spreads as far as its prototype says (an unreadable one counts as 6 tiles) and
-- a margin more.
function M.shell_blast(rec, list)
  local widest = 0
  if #list == 0 then
    -- (No gun yet: what the shells it would bring throw.)
    local total = holdings(rec, SHELLS_EACH)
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
  return widest
end
-- Why nothing is fired at `target` with a blast of `widest`, or nil: nothing of ours, a friend's or a peaceful player's may stand
-- inside it and its margin, the engineer included. Asked in the tick a flare goes down, and while it waits (defense_volley).
function M.blast_blocker(e, target, widest)
  local reach = widest + BLAST_MARGIN
  local own, own_d = own_near(e, target, reach)
  if util.distance(e.position, target) < reach and (not own_d or util.distance(e.position, target) < own_d) then
    return "Not fired: " .. serpent.line(util.pos(target)) .. " is " .. math.floor(util.distance(e.position, target)) ..
      " tiles from the engineer itself and the shells' blast reaches " .. math.floor(widest) .. " tiles (plus " .. BLAST_MARGIN .. " margin)"
  end
  if own then
    return "Not fired: " .. serpent.line(util.pos(target)) .. " is " .. math.floor(own_d) .. " tiles from " .. (own.force == e.force and "your " or "") ..
      arms.named(e, own) .. " at " .. serpent.line(util.pos(own.position)) .. " and the shells' blast reaches " .. math.floor(widest) ..
      " tiles (plus " .. BLAST_MARGIN .. " margin). Aim further from your own buildings"
  end
end
function M.artillery(rec, args)
  local e = rec.entity
  local list = args.guns or artillery_of(e)
  local mode = args.mode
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
    local widest = M.shell_blast(rec, list)
    local blocked = M.blast_blocker(e, target, widest)
    if blocked then util.fail(blocked) end
    -- From the tool: nothing standing within the blast of a charted spot is not fired at (force overrides); uncharted is said and allowed.
    if args.from_tool and not args.force then
      if util.distance(e.position, target) <= ENGINEER_SIGHT or e.force.is_chunk_charted(e.surface, {math.floor(x / 32), math.floor(y / 32)}) then
        if #enemies_of.near(e.surface, e.force, target, widest + BLAST_MARGIN + volley.BLAST_MIN, enemies_of.BASE_TYPES) == 0 then
          local near, nd = enemies_of.enemy_bases(e.surface, target, 600, e.force, true), nil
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
    -- The tool's own fire: the whole group, by a gun brought there when none reaches. (`spot`, or a `count` of shells: that point alone.)
    if args.from_tool and not (args.spot or args.count) then
      local started = fire_at_group(rec, target, args)
      if started then
        for k, value in pairs(started) do out[k] = value end
        return out
      end
    end
    local loading, why
    if args.from_tool then
      loading, why = load_artillery(rec, volley.guns_in_reach(e, target), math.floor(math.max(args.count or 1, 1)), {x = target.x, y = target.y, count = args.count or 1})
    end
    if loading then
      out.started = "loading the artillery first: " .. loading.shells .. " " .. loading.loading .. " into " .. loading.into .. " turret(s)"
      out.note = "It fires at " .. serpent.line(util.pos(target)) .. " once they are loaded; job_done says how many shells went in."
      return out
    end
    if reaching == 0 and not why and args.from_tool then
      -- Nothing of ours reaches it: bring a gun (take, place, load and fire).
      local planned = plan_emplacement(rec, target, args)
      planned.artillery = #list
      return planned
    end
    if reaching == 0 then
      if why then util.fail("No loaded artillery reaches " .. serpent.line(util.pos(target)) .. ": " .. why) end
      util.fail("No loaded artillery reaches " .. serpent.line(util.pos(target)) .. " (manual range " .. math.floor(manual_range) .. " tiles" ..
        (loaded_far and (", the nearest loaded one is " .. math.floor(loaded_far) .. " away") or ", none has shells: insert artillery-shell into them") .. ")")
    end
    local count = math.floor(math.min(math.max(args.count or 1, 1), 10))
    local made = 0
    for _ = 1, count do
      -- (By script: the artillery remote thrown with `use_capsule` makes this same flare, but needs a remote in the engineer's pack.)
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
    if made > 0 then util.by_script(out, "the targeting flare was placed without holding an artillery remote") end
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
