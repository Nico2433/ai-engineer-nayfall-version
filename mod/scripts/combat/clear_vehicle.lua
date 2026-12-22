-- Clear plans, the vehicle part: what a vehicle's guns hold and may fire, the gun that takes a group soonest, and the vehicle chosen.
-- (A part of scripts.combat.clear_estimate; clear.lua names the whole.)
local util = require("scripts.core.util")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local arms = require("scripts.combat.arms")
local vehicle = require("scripts.combat.vehicle")
local route = require("scripts.combat.vehicle_route")
local clear_scan = require("scripts.combat.clear_scan")
local clear_edge = require("scripts.combat.clear_edge")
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
local function held_report(rec, v, gun, slot, group, load)
  local e, ap = rec.entity, gun.attack_parameters
  local cats, out = categories_of(ap), {}
  for _, a in ipairs(ammo_names()) do
    if cats[a.category] then
      local n = (load and load.left(a.name) or defense.held_for(rec, v, a.name)) + ((slot and slot.name == a.name) and slot.count or 0)
      if n > 0 then
        local hit, blast, why = arms.blast_hit(e, a.name, v.position, v), threat.blast(a.name), nil
        if hit then why = "its blast (" .. blast .. " tiles) reaches your " .. hit.name
        elseif blast > 0 and standoff(ap.range, 0, ap.min_range) < blast + 2 then
          why = "its blast (" .. blast .. " tiles) is wider than the distance the " .. v.name .. " fights from"
        elseif group then
          local stats = threat.shot_stats(e.force, ap, a.name)
          local seconds, incoming = fight(foes(e, group), a.name, stats.rate, stats.mult, threat.resistances(v.prototype))
          if not seconds then why = incoming .. " resists it" end
        end
        out[#out + 1] = {name = a.name, n = n, why = why}
      end
    end
  end
  return out
end
-- `held_report` as a sentence: what is held and which of it can't be used, and why.
local function held_text(list)
  local parts = {}
  for _, h in ipairs(list) do parts[#parts + 1] = h.name .. " x" .. h.n .. (h.why and (" (not usable: " .. h.why .. ")") or "") end
  return #parts > 0 and table.concat(parts, ", ") or "no ammo for its guns"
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
-- `fighting`: already in it (a vehicle with the group half dead is not judged for wrecking again, only for what it can still fire).
local function vehicle_gun(rec, group, v, fighting, load)
  local e = rec.entity
  local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  local guns = v.prototype.indexed_guns
  local best, why = nil, "the " .. v.name .. " has no ammo"
  for i = 1, inv and guns and #inv or 0 do
    local gun, slot = guns[i], held_in(inv, i, load)
    -- (An area gun only when its blast stays clear of the vehicle at the distance it fights from.)
    local blast = gun and slot and threat.blast(slot.name) or 0
    if gun and slot and (blast == 0 or standoff(gun.attack_parameters.range, 0, gun.attack_parameters.min_range) >= blast + 2) then
      local ap = gun.attack_parameters
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local seconds, incoming = fight(foes(e, group), slot.name, rate, mult, threat.resistances(v.prototype))
      if seconds then
        -- (It works the group from the outside in: only the spawners' units and the worms that cover the worst edge position reach it.)
        local _, edge = fight(foes(e, clear_edge.worst_edge(group, ap.range, ap.min_range)), slot.name, rate, mult, threat.resistances(v.prototype))
        incoming = edge or incoming
      end
      if not seconds then why = incoming .. " resists " .. slot.name
      elseif not fighting and incoming * seconds / 2 > v.health * TUNE.wreck_limit then
        -- (Who loses and why, with the numbers: read as "their rockets wreck it", the model changed the ammo and the vehicle and asked four times.)
        local units, worms, worm_name = 0, 0, "worms"
        for _, f in ipairs(foes(e, group)) do
          if f.proto.type == "turret" then worms = worms + f.n; worm_name = f.proto.name:gsub("%-turret$", "") .. "s"
          elseif f.proto.type ~= "unit-spawner" then units = units + f.n end
        end
        local loss = math.floor(incoming * seconds / 2)
        why = string.format("%d units and %d %s would destroy the %s: about %d damage, it has %d. What works: artillery with turrets round it", units, worms, worm_name, v.name, loss, math.floor(v.health))
        -- (The numbers behind it, for the one who asks: not in the sentence.)
        rec.defense = rec.defense or {}
        rec.defense.refusal_numbers = {vehicle = v.name, ammo = slot.name, units = units, worms = worms, damage_a_second = math.floor(incoming),
          seconds_to_kill = math.floor(seconds), damage_taken = loss, health = math.floor(v.health), limit = TUNE.wreck_limit, tick = game.tick}
      elseif seconds * rate * 1.5 > usable_rounds(held_report(rec, v, gun, slot, nil, load)) then
        why = "not enough " .. slot.name .. " for the " .. v.name .. " (" .. held_text(held_report(rec, v, gun, slot, group, load)) .. ")"
      elseif not best or seconds < best.seconds then
        best = {vehicle = v, range = ap.range, ammo = slot.name, gun = i, seconds = seconds, min = ap.min_range or 0, blast = blast,
          loss = incoming * seconds / 2 / v.health}
      end
    elseif gun and slot then
      why = slot.name .. "'s blast (" .. blast .. " tiles) is wider than the distance the " .. v.name .. " fights from"
    end
  end
  -- (Nothing loaded to judge: what it does hold, and why that can't go in.)
  if not best and why == "the " .. v.name .. " has no ammo" and guns and guns[1] then
    local held = held_report(rec, v, guns[1], held_in(inv, 1, load), group, load)
    if #held > 0 then why = "the " .. v.name .. " has no ammo it can use: " .. held_text(held) end
  end
  return best, why
end
-- A vehicle mid-fight whose gun ran dry: its guns filled again from the trunk and pack against the enemies there (the best safe kind
-- of everything held), then the plan moved to the gun that can go on, with that ammo's range, blast and distance. True when one can;
-- else false and what is still held and why it isn't usable.
local function retarget(rec, job, v)
  local e, plan = rec.entity, job.plan
  defense.fill_vehicle(rec, v, function() return threat.enemies(e.surface, e.force, job.center or v.position, 60) end)
  local best = vehicle_gun(rec, alive(job.group), v, true)
  if best then
    plan.gun, plan.range, plan.ammo, plan.min, plan.blast = best.gun, best.range, best.ammo, best.min, best.blast
    return true
  end
  local guns, inv = v.prototype.indexed_guns, v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  local gun = guns and guns[plan.gun]
  return false, gun and held_text(held_report(rec, v, gun, held_in(inv, plan.gun), alive(job.group))) or "nothing"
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
  defense.load_vehicle(rec, v, threat.enemies(e.surface, e.force, group[1].position, 40))
  local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  local st = plan.gun and held_in(inv, plan.gun)
  if st then plan.ammo, plan.blast = st.name, (threat.blast(st.name)) end
end
-- The vehicle of ours (cars, tanks, spidertrons) that takes the group losing the least of its health (its guns against their
-- resistances, their damage against its own), or nil and why not.
-- `only`: the vehicle the owner named (its name, or what it called one of its own): no other is considered.
local function vehicle_plan(rec, group, only)
  local e = rec.entity
  -- (A vehicle the owner named is found wherever it stands on the surface; else the ones within 80 tiles.)
  local list = e.surface.find_entities_filtered{position = (not only) and e.position or nil, radius = (not only) and 80 or nil, force = e.force, type = {"car", "spider-vehicle"}}
  if only then
    local keep = {}
    for _, v in ipairs(list) do if vehicle.is_named(rec, v, only) then keep[#keep + 1] = v end end
    list = keep
  end
  table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
  local why, best, others = "no car, tank or spidertron of yours is near", nil, {}
  -- (One that is only an item - in the pack or a chest I may take from - is named, with how to put it down.)
  local items = defense.kit and defense.kit.vehicle_items_at_hand and defense.kit.vehicle_items_at_hand(rec) or {}
  if #items > 0 then why = why .. "; but " .. table.concat(items, "; ") end
  local enemies = threat.enemies(e.surface, e.force, group[1].position, 40)
  for _, v in ipairs(list) do
    if route.free_for(rec, v) then
      local fuel = v.get_fuel_inventory()
      local fuelled = not fuel or not fuel.is_empty()
      for _, stack in ipairs(e.get_main_inventory().get_contents()) do
        fuelled = fuelled or (fuel ~= nil and prototypes.item[stack.name].fuel_value > 0 and fuel.can_insert{name = stack.name})
      end
      if not fuelled then why = "the " .. v.name .. " has no fuel"
      else
        -- (Judged by what it would be loaded with: nothing moves until the engineer gets into the one chosen.)
        local plan, no = vehicle_gun(rec, group, v, false, defense.plan_load(rec, v, enemies))
        if not plan then why = no
        else
          others[#others + 1] = v.name .. " " .. string.format("%.1f s, %.1f%% of its health lost", plan.seconds, plan.loss * 100)
          if not best or plan.loss < best.loss or (plan.loss == best.loss and plan.seconds < best.seconds) then best = plan end
        end
      end
    end
  end
  if best and #others > 1 then best.why = best.vehicle.name .. " chosen (" .. table.concat(others, "; ") .. ")" end
  return best, why
end

return {tune = TUNE, held_report = held_report, held_text = held_text, usable_rounds = usable_rounds, vehicle_gun = vehicle_gun, board_load = board_load, retarget = retarget, vehicle_plan = vehicle_plan}
