-- Clear plans, the vehicle part: what a vehicle's guns hold and may fire, the gun that takes a group soonest, and the vehicle chosen.
-- (A part of scripts.combat.clear_estimate; clear.lua names the whole.)
local util = require("scripts.core.util")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local shot = require("scripts.crew.shot")
local arms = require("scripts.knowledge.arms")
local vehicle = require("scripts.combat.vehicle")
local route = require("scripts.crew.vehicle_route")
local clear_scan = require("scripts.combat.clear_scan")
local clear_edge = require("scripts.combat.clear_edge")
local containers = require("scripts.core.containers")
local gunproto = require("scripts.core.gun_proto")
local standoff = clear_edge.standoff
local alive = clear_scan.alive
local fight = clear_scan.fight
local foes = clear_scan.foes
local ammo_names, categories_of = arms.ammo_list, arms.categories
-- What gun `i`'s slot holds, as {name, count}: from the slot, or from a planned load (`load`: defense.plan_load).
local function held_in(inv, i, load)
  if load then return load.slots[i] end
  local st = inv and inv[i]
  return st and st.valid_for_read and {name = st.name, count = st.count} or nil
end
-- What of the gun's ammo kinds the vehicle still has (its trunk, the pack, what is in the slot) and why some can't be used here:
-- {name, n, why}, `why` nil for one that can. A blast that reaches something of ours, or is wider than the distance it would fight
-- from allows, or an enemy that resists it (when the group is known).
-- (`wreck_limit`: the part of its health a vehicle may lose before the estimate refuses it; the tests set it high to see what really happens.)
local TUNE = {wreck_limit = 0.6}
local function held_report(rec, v, gun, slot, group, load, targets)
  targets = targets or group
  local e, ap = rec.entity, gunproto.attack(gun)
  local cats, out = categories_of(ap), {}
  for _, a in ipairs(ammo_names()) do
    if cats[a.category] then
      local n = (load and load.left(a.name) or defense.held_for(rec, v, a.name)) + ((slot and slot.name == a.name) and slot.count or 0)
      if n > 0 then
        local hit, blast, why = targets and defense.blast_on(rec, v, ap, a.name, targets), threat.blast(a.name), nil
        if hit then why = {code = "blast_on_yours", blast = blast, name = hit.name .. " at " .. serpent.line(util.pos(hit.position))}
        elseif blast > 0 and standoff(arms.range_with(ap, a.name), 0, ap.min_range) < blast + 2 then
          why = {code = "blast_wider", blast = blast, vehicle = route.name(v)}
        elseif group then
          local stats = threat.shot_stats(e.force, ap, a.name)
          local seconds, incoming = fight(foes(e, group), a.name, stats.rate, stats.mult, threat.resistances(v.prototype))
          if not seconds then why = {code = "resisted_by", by = incoming} end
        end
        out[#out + 1] = {name = a.name, n = n, why = why}
      end
    end
  end
  return out
end
-- The rounds the gun can fire at all (its slot, trunk and pack, of every kind that is usable here), as the estimate counts them.
local function usable_rounds(list)
  local rounds = 0
  for _, h in ipairs(list) do
    if not h.why then rounds = rounds + h.n * math.max(prototypes.item[h.name].magazine_size or 1, 1) end
  end
  return rounds
end
-- The loaded gun of a vehicle that takes the group soonest without wrecking it: {vehicle, range, ammo, gun}, or nil and why not.
-- `shared`: one of several (fleet_guns), which judges rounds and damage for all of them together: a table for what the group comes
-- to, worked out once for all of them.
-- `fighting`: already in it (a vehicle with the group half dead is not judged for wrecking again, only for what it can still fire).
local function vehicle_gun(rec, group, v, fighting, load, shared)
  local e = rec.entity
  local inv = containers.ammo_of(v)
  local guns = gunproto.guns(v.prototype)
  local best, why = nil, nil
  local known = shared or {}
  local function met()
    known.all = known.all or foes(e, group)
    return known.all
  end
  local function met_at_the_edge(range, min)
    local key = range .. " " .. (min or 0)
    known[key] = known[key] or foes(e, clear_edge.worst_edge(group, range, min))
    return known[key]
  end
  if not (guns and next(guns)) then return nil, {code = "veh_no_weapons", vehicle = route.name(v)} end
  for i = 1, inv and guns and #inv or 0 do
    local gun, slot = guns[i], held_in(inv, i, load)
    -- (An area gun only when its blast stays clear of the vehicle at the distance it fights from.)
    local blast = gun and slot and threat.blast(slot.name) or 0
    local ours = gun and slot and blast > 0 and defense.blast_on(rec, v, gunproto.attack(gun), slot.name, group)
    if ours then
      why = {code = "blast_on_yours", ammo = slot.name, blast = blast, name = ours.name .. " at " .. serpent.line(util.pos(ours.position))}
    elseif gun and slot and (blast == 0 or standoff(arms.range_with(gunproto.attack(gun), slot.name), 0, gunproto.attack(gun).min_range) >= blast + 2) then
      local ap = gunproto.attack(gun)
      local range = arms.range_with(ap, slot.name)
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local seconds, incoming = fight(met(), slot.name, rate, mult, threat.resistances(v.prototype))
      if seconds then
        -- (It works the group from the outside in: only the spawners' units and the worms that cover the worst edge position reach it.)
        local _, edge = fight(met_at_the_edge(range, ap.min_range), slot.name, rate, mult, threat.resistances(v.prototype))
        incoming = edge or incoming
      end
      if not seconds then why = {code = "resists_ammo", by = incoming, ammo = slot.name}
      elseif not fighting and incoming * seconds / 2 > v.health * TUNE.wreck_limit then
        -- (Who loses and why, with the numbers: read as "their rockets wreck it", the model changed the ammo and the vehicle and asked four times.)
        local units, worms, worm = 0, 0, nil
        for _, f in ipairs(met()) do
          if f.proto.type == "turret" then worms = worms + f.n; worm = f.proto.name
          elseif f.proto.type ~= "unit-spawner" then units = units + f.n end
        end
        local loss = math.floor(incoming * seconds / 2)
        why = {code = "veh_would_die", units = units, worms = worms, worm = worm, vehicle = route.name(v), loss = loss, health = math.floor(v.health)}
      -- (Asked of one not yet in it only, as for wrecking: mid-fight it fires what is left, it doesn't quit holding it.)
      elseif not fighting and threat.rounds_for(slot.name, seconds * rate * 1.5) > usable_rounds(held_report(rec, v, gun, slot, nil, load, group)) then
        why = {code = "veh_few_rounds", ammo = slot.name, vehicle = route.name(v), held = held_report(rec, v, gun, slot, group, load)}
      elseif not best or seconds < best.seconds then
        best = {vehicle = v, range = range, ammo = slot.name, gun = i, seconds = seconds, min = ap.min_range or 0, blast = blast,
          loss = incoming * seconds / 2 / v.health, rate = rate,
          rounds = shared and usable_rounds(held_report(rec, v, gun, slot, nil, load, group)) or nil}
      end
    elseif gun and slot then
      why = {code = "ammo_blast_wider", ammo = slot.name, blast = blast, vehicle = route.name(v)}
    end
  end
  -- (Nothing loaded to judge: what it does hold, and why that can't go in.)
  if not why then
    why = {code = "veh_no_ammo", vehicle = route.name(v)}
    local held = not best and guns and guns[1] and held_report(rec, v, guns[1], held_in(inv, 1, load), group, load)
    if held and #held > 0 then why = {code = "veh_no_usable_ammo", vehicle = route.name(v), held = held} end
  end
  return best, why
end
-- What a vehicle's slots hold and nothing else: no ammo moves from its trunk or the engineer when nobody is near it.
local function slots_only(v)
  local inv, slots = containers.ammo_of(v), {}
  for i = 1, inv and #inv or 0 do slots[i] = held_in(inv, i) end
  return {slots = slots, left = function(name)
    local n = 0
    for _, s in pairs(slots) do if s.name == name then n = n + s.count end end
    return n
  end}
end
-- Which of several spidertrons can fire at `group`, and what they have between them: {members, dropped = {{vehicle, why}}, seconds, range,
-- min, rate, ammo (of each), health (the least)}, or nil and why not. Their fire adds up; each does the part of the job its ammo
-- covers. (What it costs them is clear_fleet.lua's, from where they stand.)
local function fleet_guns(rec, group, members)
  local usable, dropped, ammo, shared = {}, {}, {}, {}
  local speed, covered, range, min, rate, health = 0, 0, nil, 0, nil, nil
  for _, m in ipairs(members) do
    local v = m.vehicle
    local load = slots_only(v)
    local why
    -- (Every slot fires by itself: area ammo in any of them is judged against what is ours at every nest.)
    local blast = 0
    for _, s in pairs(load.slots) do blast = math.max(blast, (threat.blast(s.name))) end
    for _, s in pairs(load.slots) do
      local hit = defense.blast_on(rec, v, gunproto.attack(gunproto.guns(v.prototype)[1]), s.name, group)
      if hit then why = {code = "rockets_on_yours", name = hit.name .. " at " .. serpent.line(util.pos(hit.position))} break end
    end
    local plan
    if not why then plan, why = vehicle_gun(rec, group, v, true, load, shared) end
    if plan then
      m.blast = blast
      usable[#usable + 1], ammo[#ammo + 1] = m, plan.ammo
      speed = speed + 1 / plan.seconds
      covered = covered + plan.rounds / threat.rounds_for(plan.ammo, plan.seconds * plan.rate * 1.5)
      range = math.min(range or plan.range, plan.range)
      min = math.max(min, plan.min)
      rate = math.min(rate or plan.rate, plan.rate)
      health = math.min(health or v.health, v.health)
    else
      dropped[#dropped + 1] = {vehicle = m.name, why = why}
    end
  end
  if #usable == 0 then
    return nil, {code = "fleet_none", dropped = dropped}
  end
  if covered < 1 then return nil, {code = "fleet_uncovered", percent = math.floor(covered * 100)} end
  return {method = "spidertrons", members = usable, dropped = dropped, seconds = 1 / speed, range = range, min = min, rate = rate,
    ammo = ammo, health = health}
end
-- A vehicle mid-fight whose gun ran dry: its guns filled again from the trunk and pack against the enemies there (the best safe kind
-- of everything held), then the plan moved to the gun that can go on, with that ammo's range, blast and distance. True when one can;
-- else false and what is still held and why it isn't usable.
local function retarget(rec, job, v)
  local e, plan = rec.entity, job.plan
  defense.fill_vehicle(rec, v, function() return threat.enemies(e.surface, e.force, job.center or v.position, 60) end, alive(job.group))
  local best = vehicle_gun(rec, alive(job.group), v, true)
  if best then
    plan.gun, plan.range, plan.ammo, plan.min, plan.blast = best.gun, best.range, best.ammo, best.min, best.blast
    return true
  end
  local guns, inv = gunproto.guns(v.prototype), containers.ammo_of(v)
  local gun = guns and guns[plan.gun]
  return false, {code = "veh_held", held = gun and held_report(rec, v, gun, held_in(inv, plan.gun), alive(job.group)) or nil}
end
local BLAST_WAIT = 5 * 60 -- held fire this long with something of ours in the blast: called off
-- Refused for something of ours and no other ammo swapped in: after a while, why the clear leaves; nil until then.
local function blocked(rec, job, ammo, at)
  local ok, hit = shot.clear_to_fire(rec, ammo, at)
  if ok or not hit then job.blocked_since = nil return nil end
  job.blocked_since = job.blocked_since or game.tick
  if game.tick - job.blocked_since <= BLAST_WAIT then return nil end
  job.blocked_since = nil
  return "your " .. hit.name .. " at " .. serpent.line(util.pos(hit.position)) .. " is within " .. ammo .. "'s blast: not fired"
end
-- Swaps the vehicle's guns between area and direct ammo for the situation; the plan follows the ammo of the gun it fires, and what was done is kept for the result.
local function tune_ammo(rec, job, v, plan, center)
  local r = defense.tune_vehicle_ammo(rec, v, center)
  if not (r and r.swapped > 0) then return end
  job.ammo_swaps = (job.ammo_swaps or 0) + r.swapped
  job.ammo_notes = job.ammo_notes or {}
  for _, n in ipairs(r.notes) do if #job.ammo_notes < 6 then job.ammo_notes[#job.ammo_notes + 1] = n end end
  local inv = containers.ammo_of(v)
  local slot = plan.gun and inv and inv[plan.gun]
  if slot and slot.valid_for_read then plan.ammo, plan.blast = slot.name, (threat.blast(slot.name)) end
end
-- Loads the vehicle of `job.plan` once, as the engineer boards it, against what stands at the group; the plan follows what the gun
-- it fires ended with.
local function board_load(rec, job)
  local e, plan = rec.entity, job.plan
  local v = plan.vehicle
  if job.loaded == v.unit_number then return end
  job.loaded = v.unit_number
  local group = alive(job.group)
  if not group[1] then return end
  defense.load_vehicle(rec, v, threat.enemies(e.surface, e.force, group[1].position, 40), group)
  local inv = containers.ammo_of(v)
  local st = plan.gun and held_in(inv, plan.gun)
  if st then plan.ammo, plan.blast = st.name, (threat.blast(st.name)) end
end
-- A fight from a car is left when less than this much running (ticks at full power) is left in reach; a way there is reckoned at this
-- speed (tiles a tick).
local FUEL_RESERVE, DRIVE_SPEED = 20 * 60, 0.15
-- The vehicle of ours (cars, tanks, spidertrons) that takes the group losing the least of its health (its guns against their
-- resistances, their damage against its own), or nil and why not.
-- `only`: the vehicle the owner named (its name, or what it called one of its own): no other is considered.
local function vehicle_plan(rec, group, only)
  local e = rec.entity
  local why, others = nil, {}
  local enemies = threat.enemies(e.surface, e.force, group[1].position, 40)
  -- (Which one is vehicle.which's: here, what each would do in this fight.)
  local best, free, busy = vehicle.which(rec, "fight", only, function(v)
    local _, left = defense.vehicle_fuel(e, v, true)
    if left and left <= 0 then why = {code = "veh_no_fuel", vehicle = route.name(v)}
    else
      -- (Judged by what it would be loaded with: nothing moves until the engineer gets into the one chosen.)
      local plan, no = vehicle_gun(rec, group, v, false, defense.plan_load(rec, v, enemies, group))
      local takes = plan and FUEL_RESERVE + util.distance(v.position, group[1].position) / DRIVE_SPEED + plan.seconds * 60
      if not plan then why = no
      elseif left and left < takes then
        why = {code = "veh_fuel_short", vehicle = route.name(v), seconds = math.floor(left / 60), takes = math.ceil(takes / 60)}
      else
        others[#others + 1] = {vehicle = route.name(v), seconds = plan.seconds, loss = plan.loss}
        return plan
      end
    end
  end)
  if free == 0 then
    why = {code = "veh_none_free", busy = busy}
    -- (One that is only an item - in the pack or a chest I may take from - is named, with how to put it down.)
    local items = defense.kit and defense.kit.vehicle_items_at_hand and defense.kit.vehicle_items_at_hand(rec) or {}
    if #items > 0 then why = {code = "veh_but_items", because = why, items = items} end
  end
  if best and #others > 1 then best.why = {code = "veh_chosen", vehicle = route.name(best.vehicle), others = others} end
  return best, why
end

return {blocked = blocked, tune_ammo = tune_ammo, FUEL_RESERVE = FUEL_RESERVE, tune = TUNE, held_report = held_report, usable_rounds = usable_rounds, vehicle_gun = vehicle_gun, fleet_guns = fleet_guns, wreck_limit = TUNE, board_load = board_load, retarget = retarget, vehicle_plan = vehicle_plan}
