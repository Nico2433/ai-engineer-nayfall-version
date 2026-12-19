-- Clear plans: the estimates and the turret, vehicle, foot, siege and atomic plans, and the route's threat.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local arms = require("scripts.combat.arms")
local vehicle = require("scripts.combat.vehicle")
local M = require("scripts.combat.clear_shared")
local clear_scan = require("scripts.combat.clear_scan")
local clear_edge = require("scripts.combat.clear_edge")
local standoff = clear_edge.standoff
local LINK = clear_scan.LINK
local MARGIN = clear_scan.MARGIN
local TURRET_CAP = clear_scan.TURRET_CAP
local alive = clear_scan.alive
local counts = clear_scan.counts
local craftable = clear_scan.craftable
local dash = clear_scan.dash
local fight = clear_scan.fight
local foes = clear_scan.foes
local healing = clear_scan.healing
local hostile = clear_scan.hostile
local keeping_up = clear_scan.keeping_up
local positions = clear_scan.positions
local reach_of = clear_scan.reach_of
local targets = clear_scan.targets
local worm_range = clear_scan.worm_range
local ammo_names, categories_of = arms.ammo_list, arms.categories

-- The turret creep plan for a group, or nil and why not.
-- What a group is expected to bring, for weighing turrets and their ammo: its members and what the nests spawn, by family; the turrets
-- are put facing the nest, so their arcs count as facing the threat.
-- How far apart creeping turrets stand: close, unless the enemies splash (then a splash diameter between centers, within what the rows allow).
function M.gap_for(expect)
  local splash = threat.splash(expect.enemies)
  -- (Spacing them for the splash was measured to lose turrets, as in fortify: the gap stays close; the splash is reported.)
  return 2.2 + 0 * splash
end
local function expect_of(e, group, reach_first)
  local list = {}
  for _, f in ipairs(foes(e, group)) do list[#list + 1] = threat.entry(f.proto, f.n) end
  return {enemies = list, bearing = true, reach_first = reach_first}
end
-- Electric turrets (lasers, tesla) held, in the chests the engineer may take from, or makeable, that reach past `reach` - said when an ammo
-- turret is out-ranged, since they need a power supply at the nest and the engineer carries none that far ("nothing portable").
local function electric_note(rec, reach)
  local e = rec.entity
  local names = arms.electric_turret_items()
  local have = {}
  for _, c in ipairs(jobs.allowed_chests(rec, nil, nil, true)) do
    for _, st in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do have[st.name] = true end
  end
  local out = {}
  for _, n in ipairs(names) do
    local ok, ap = pcall(function() return prototypes.item[n].place_result.attack_parameters end)
    local recipe = e.force.recipes[n]
    if ok and ap and (ap.range or 0) > reach and (e.get_item_count(n) > 0 or have[n] or (recipe and recipe.enabled)) then
      out[#out + 1] = n .. " (reach " .. math.floor(ap.range) .. ")"
    end
  end
  if #out == 0 then return "" end
  return "; " .. table.concat(out, ", ") .. " would out-reach it, but electric turrets need a power supply on the spot and I carry none that far (a pole line or portable power to the nest first)"
end
local function turret_plan(rec, group)
  local e = rec.entity
  local held = function(n) return e.get_item_count(n) end
  local expect = expect_of(e, group, true)
  local turret, turret_why = arms.item_for(e.force, "ammo-turret", held, e, nil, expect)
  if not turret then return nil, "no gun turret can be made yet" end
  local proto = prototypes.item[turret].place_result
  local cats = arms.categories(proto.attack_parameters)
  -- (Ammo by what it does against the enemies expected, as the turret was chosen: ten held, else hand-craftable, else any held, else researched.)
  local ammo = arms.supply{e = e, cats = cats, force = e.force, ap = proto.attack_parameters, enemies = expect.enemies, turret = proto.name,
    full = 10, recipe = true}
  if not ammo then return nil, "no ammo for " .. turret .. " can be made yet" end
  local ap = proto.attack_parameters
  -- Out-ranged by a worm, trade damage for reach when an ammo held reaches past it: the range an ammo gives is the turret's times its
  -- range modifier.
  local reach_note
  local worm_reach = 0
  for _, t in ipairs(group) do worm_reach = math.max(worm_reach, worm_range(t)) end
  local function range_of(a) return ap.range * (threat.ammo(a).range_mod or 1) end
  if worm_reach > range_of(ammo) then
    local far, far_r
    -- (The held ammo, ten or more, with the longest reach that is no area ammo.)
    far = arms.pick{holder = e, cats = cats, least = 10, filter = function(n) return threat.blast(n) == 0 end, score = range_of}
    far_r = far and range_of(far)
    if far and far_r <= range_of(ammo) then far, far_r = nil, nil end
    if far then
      reach_note = ammo .. " reaches " .. math.floor(range_of(ammo)) .. ", " .. far .. " " .. math.floor(far_r) .. " (past the " .. math.floor(worm_reach) .. " of the worms)"
      ammo = far
    end
  end
  ap = setmetatable({range = range_of(ammo)}, {__index = ap})
  if (ap.min_range or 0) > ap.range - 8 then
    return nil, turret .. " can't hit closer than " .. math.floor(ap.min_range) .. " tiles: no good against a nest it has to creep up on"
  end
  local stats = threat.shot_stats(e.force, ap, ammo, proto.name)
  local mult, rate = stats.mult, stats.rate
  local list = foes(e, group)
  local seconds, incoming, blasts = fight(list, ammo, rate, mult, threat.resistances(proto))
  if not seconds then return nil, incoming .. " resists " .. ammo .. ": better ammo is needed" end
  local busy = keeping_up(e, group, ammo, rate, mult)
  local n = math.max(math.ceil(math.sqrt(incoming * seconds / proto.get_max_health()) * MARGIN), math.ceil(busy * 2) + 1, 2)
  -- (What bites them blows up against them: spread over the turrets, a row of them taking each blast.)
  if blasts / n * 3 > proto.get_max_health() then
    n = math.ceil(blasts * 3 / proto.get_max_health())
  end
  -- (The turrets busy with what spawns don't shoot the nests: the fight lasts longer and takes their rounds too.)
  seconds = seconds * n / (n - busy)
  -- (A spare half on the rounds, and no turret with less than 10 magazines.)
  local magazines = math.max(math.ceil(seconds * rate * 1.5 / math.max(prototypes.item[ammo].magazine_size or 1, 1)), n * 10)
  local _, stand, _, _, depth = positions(e, group, ap.range)
  local cost, health = dash(e, group, stand, depth)
  if cost > (health or 0) * 0.5 and depth > 0 then
    local worst, r = nil, 0
    for _, t in ipairs(group) do if worm_range(t) > r then worst, r = t, worm_range(t) end end
    return nil, "the " .. worst.name .. " out-ranges " .. turret .. " (" .. math.floor(r) .. " against " .. math.floor(ap.range) ..
      " tiles) and no side lets me place turrets without standing in its reach for too long (about " .. math.floor(cost) ..
      " damage): artillery, a tank or a spidertron, or much better armor" .. electric_note(rec, r)
  end
  local turrets, rounds = held(turret) + craftable(e, turret), held(ammo) + craftable(e, ammo)
  if n > TURRET_CAP then
    return nil, "too strong for " .. turret .. " with " .. ammo .. " (it would take " .. n .. " at once, over " .. TURRET_CAP ..
      "): better ammo, or artillery"
  end
  if turrets < n or rounds < magazines then
    return nil, "need " .. n .. " " .. turret .. " (have or can make " .. turrets .. ") and " .. magazines .. " " .. ammo ..
      " (have or can make " .. rounds .. ")"
  end
  return {turret = turret, proto = proto.name, ammo = ammo, n = n, each = math.ceil(magazines / n), range = ap.range, why = reach_note,
    seconds = seconds, cost = cost, depth = depth, choice = turret_why, gap = M.gap_for(expect), splash = threat.splash(expect.enemies)}
end
-- What of the gun's ammo kinds the vehicle still has (its trunk, the pack, what is in the slot) and why some can't be used here:
-- {name, n, why}, `why` nil for one that can. A blast that reaches something of ours, or is wider than the distance it would fight
-- from allows, or an enemy that resists it (when the group is known).
local function held_report(rec, v, gun, slot, group)
  local e, ap = rec.entity, gun.attack_parameters
  local cats, out = categories_of(ap), {}
  for _, a in ipairs(ammo_names()) do
    if cats[a.category] then
      local n = defense.held_for(rec, v, a.name) + ((slot and slot.valid_for_read and slot.name == a.name) and slot.count or 0)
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
local function vehicle_gun(rec, group, v, fighting)
  local e = rec.entity
  local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  local guns = v.prototype.indexed_guns
  local best, why = nil, "the " .. v.name .. " has no ammo"
  for i = 1, inv and guns and #inv or 0 do
    local gun, slot = guns[i], inv[i]
    -- (An area gun only when its blast stays clear of the vehicle at the distance it fights from.)
    local blast = gun and slot.valid_for_read and threat.blast(slot.name) or 0
    if gun and slot.valid_for_read and (blast == 0 or standoff(gun.attack_parameters.range, 0, gun.attack_parameters.min_range) >= blast + 2) then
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
      elseif not fighting and incoming * seconds / 2 > v.health * 0.6 then
        -- (Who loses and why, with the numbers: read as "their rockets wreck it", the model changed the ammo and the vehicle and asked four times.)
        local units, worms = 0, 0
        for _, f in ipairs(foes(e, group)) do
          if f.proto.type == "turret" then worms = worms + f.n elseif f.proto.type ~= "unit-spawner" then units = units + f.n end
        end
        why = string.format("the group would wreck the %s with %s: the %d units and %d worms there deal it about %d damage a second, it needs about %d seconds to kill them with %s, so it would take about %d of its %d health (refused above 60%%). " ..
          "It is the group's damage against the %s, not %s: another ammo changes it only if it kills much faster, another vehicle only if it is tougher. What works: artillery in range, turrets (clear without vehicle), or much more gear",
          v.name, slot.name, units, worms, math.floor(incoming), math.floor(seconds), slot.name, math.floor(incoming * seconds / 2), math.floor(v.health), v.name, slot.name)
      elseif seconds * rate * 1.5 > usable_rounds(held_report(rec, v, gun, slot)) then
        why = "not enough " .. slot.name .. " for the " .. v.name .. " (" .. held_text(held_report(rec, v, gun, slot, group)) .. ")"
      elseif not best or seconds < best.seconds then
        best = {vehicle = v, range = ap.range, ammo = slot.name, gun = i, seconds = seconds, min = ap.min_range or 0, blast = blast,
          loss = incoming * seconds / 2 / v.health}
      end
    elseif gun and slot.valid_for_read then
      why = slot.name .. "'s blast (" .. blast .. " tiles) is wider than the distance the " .. v.name .. " fights from"
    end
  end
  -- (Nothing loaded to judge: what it does hold, and why that can't go in.)
  if not best and why == "the " .. v.name .. " has no ammo" and guns and guns[1] then
    local held = held_report(rec, v, guns[1], inv and inv[1], group)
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
  return false, gun and held_text(held_report(rec, v, gun, inv and inv[plan.gun], alive(job.group))) or "nothing"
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
    local driver = v.get_driver()
    if not driver or driver == e then
      local fuel = v.get_fuel_inventory()
      local fuelled = not fuel or not fuel.is_empty()
      for _, stack in ipairs(e.get_main_inventory().get_contents()) do
        fuelled = fuelled or (fuel ~= nil and prototypes.item[stack.name].fuel_value > 0 and fuel.can_insert{name = stack.name})
      end
      if not fuelled then why = "the " .. v.name .. " has no fuel"
      else
        -- (Its guns are fed from the pack: where `arm` loaded every magazine of a kind, half comes out of its own gun.)
        local main, own = e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo)
        for i = 1, #own do
          if own[i].valid_for_read and own[i].count > 1 and main.get_item_count(own[i].name) == 0 then
            util.move_stack(own[i], main, math.floor(own[i].count / 2)) -- (a part-used magazine, spoilage and quality go with it)
          end
        end
        defense.fill_vehicle(rec, v, enemies)
        local plan, no = vehicle_gun(rec, group, v)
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
-- On foot (what it wears, carries and can eat against what the group does to it), judged by the estimate and not by a rule on the
-- worms' size: one target at a time from the group's edge (the nearest to where it stands, then the nearest to that one: along the
-- edge), each shot from `range - 3` outside it, only the worms whose reach covers that spot hurting it meanwhile, plus the closing
-- in under a worm that out-ranges the gun, and what the nests send (units: half their bites land before they die). Area ammo
-- (explosive rockets) counts when the spot is beyond its blast and margin; the other gun takes over when something comes close.
-- `explicit`: the owner asked for it on foot - then it goes unless the estimate is hopeless (more than it can take), else only when
-- the damage stays under 60% of what it can take. `tune.foot_fudge` (2.5): measured fights (defense vehammo foot-*) against the prediction - lone medium and big worms cost
-- 2.0-2.3 times the ideal-shooting figure, every other set-up less.
local TUNE = {foot_fudge = 2.5} -- (the test sets 1.0 to measure the model alone; `vehammo` foot-*)
local function foot_plan(rec, group, explicit)
  local e = rec.entity
  local list = alive(group)
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  -- (The grid of the character, not the armor stack's: the stack's reads no shield. A shield takes the damage before the armor's
  -- resistances do, so what it absorbs is counted unresisted.)
  local shield = e.grid and e.grid.max_shield or 0 -- (its full charge: it recharges between fights, and may have been spent a moment ago)
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local speed = math.max(e.character_running_speed, 0.05)
  local best, why = nil, "on foot: no loaded gun"
  local units = {}
  for _, f in ipairs(foes(e, list)) do if f.proto.type == "unit" then units[#units + 1] = f end end
  -- (Which of its guns takes over from an area one when something comes close: any loaded one that blasts nothing.)
  local alt
  for i = 1, #guns do
    if guns[i].valid_for_read and slots[i].valid_for_read and threat.blast(slots[i].name) == 0 then alt = alt or i end
  end
  for i = 1, #guns do
    local gun, slot = guns[i], slots[i]
    local blast = (gun.valid_for_read and slot.valid_for_read) and threat.blast(slot.name) or 0
    local ap = gun.valid_for_read and gun.prototype.attack_parameters
    local reach = (ap and slot.valid_for_read) and (ap.range or 0) * (threat.ammo(slot.name).range_mod or 1) or 0
    if gun.valid_for_read and slot.valid_for_read and blast > 8 then
      why = "on foot: " .. slot.name .. " blasts " .. math.floor(blast) .. " tiles: the atomic rocket's own plan fires it, not a fight on foot"
    elseif gun.valid_for_read and slot.valid_for_read and blast > 0 and reach - 3 < blast + arms.BLAST_MARGIN then
      why = "on foot: " .. slot.name .. "'s blast (" .. math.floor(blast) .. " tiles and " .. arms.BLAST_MARGIN .. " of margin) reaches the spot " .. gun.name ..
        " shoots from (" .. math.floor(reach - 3) .. " tiles from the target)"
    elseif gun.valid_for_read and slot.valid_for_read then
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local stand_d = reach - 3
      local pos, left, total, worms_cost, worms_raw, bad = {x = e.position.x, y = e.position.y}, {}, 0, 0, 0, nil
      local covered = 0
      for _, t in ipairs(list) do left[#left + 1] = t end
      -- (A group of hundreds: the per-prototype figures are worked out once, and the count stops as soon as the worms alone are more
      -- than it could take with every healing item it holds - the verdict is the same, the rest of the sum would only be longer.)
      local memo = {}
      local function figures(proto)
        local f = memo[proto.name]
        if not f then
          local secs, res = fight({{proto = proto, n = 1}}, slot.name, rate, mult, resist, true)
          local _, raw = fight({{proto = proto, n = 1}}, slot.name, rate, mult, {}, true)
          f = {secs = secs, res = res, raw = raw}
          memo[proto.name] = f
        end
        return f
      end
      local ceiling = (e.health + shield + healing(e, 1e6)) * (explicit and 1 or 0.6 / MARGIN)
      local stopped
      while #left > 0 and not bad and not stopped do
        local k, kd = 1, nil
        for j, t in ipairs(left) do
          local d = util.distance(pos, t.position)
          if not kd or d < kd then k, kd = j, d end
        end
        local t = table.remove(left, k)
        local own = figures(t.prototype)
        local secs, mine, mine_raw = own.secs, own.res, own.raw
        if not secs then bad = mine .. " resists " .. slot.name
        else
          -- Where it stands for this one: stand_d out from it on the side it came from.
          local dx, dy = pos.x - t.position.x, pos.y - t.position.y
          local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
          local stand = {x = t.position.x + dx / len * math.min(stand_d, len), y = t.position.y + dy / len * math.min(stand_d, len)}
          local dps, dps_raw, depth = 0, 0, 0
          for _, w in ipairs(left) do
            if w.type == "turret" and util.distance(stand, w.position) <= worm_range(w) + 1 then
              local wf = figures(w.prototype)
              dps, dps_raw = dps + (wf.res or 0), dps_raw + (wf.raw or 0)
              depth = math.max(depth, worm_range(w) - util.distance(stand, w.position))
              covered = covered + 1
            end
          end
          -- (The one it shoots at, if it is a worm that reaches the spot, and the way in under whoever out-ranges the gun.)
          if t.type == "turret" and worm_range(t) >= stand_d - 1 then
            dps, dps_raw = dps + (mine or 0), dps_raw + (mine_raw or 0)
            depth = math.max(depth, worm_range(t) - stand_d)
          end
          local exposed = secs + math.max(depth, 0) / (speed * 60)
          worms_cost, worms_raw = worms_cost + dps * exposed, worms_raw + dps_raw * exposed
          total = total + secs
          if worms_cost * TUNE.foot_fudge > ceiling then stopped = true end
        end
        pos = {x = t.position.x, y = t.position.y}
      end
      if bad then why = "on foot: " .. bad
      else
        local useconds, uincoming, ublasts, uraw = 0, 0, 0, 0
        if #units > 0 then
          useconds, uincoming, ublasts = fight(units, slot.name, rate, mult, resist, true)
          local _, raw = fight(units, slot.name, rate, mult, {}, true)
          uraw = raw or 0
        end
        local seconds = total
        local busy = keeping_up(e, list, slot.name, rate, mult)
        seconds = seconds / math.max(1 - busy, 0.01)
        -- (On foot it shoots what comes before it bites: half their deaths happen by it.)
        local resisted = worms_cost + (uincoming or 0) * seconds / 2 + (ublasts or 0) / 2
        local raw = worms_raw + uraw * seconds / 2 + (ublasts or 0) / 2
        local absorbed = math.min(shield, raw)
        local cost = (absorbed + resisted * (raw > 0 and (raw - absorbed) / raw or 0)) * TUNE.foot_fudge
        local healed = healing(e, seconds)
        local budget = e.health + shield + healed
        local rounds = (slot.count + e.get_item_count(slot.name)) * math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        local numbers = string.format("about %d damage over %.0f s (%d worm reaches over the spot, units %.0f a second) against %d health, %d shield and %d healing",
          math.floor(cost), seconds, covered, uincoming or 0, math.floor(e.health), math.floor(shield), math.floor(healed))
        if stopped then numbers = numbers .. string.format(" (counted only %d of %d targets: already over)", #list - #left, #list) end
        local limit = explicit and budget or budget * 0.6 / MARGIN
        if busy >= 0.7 then why = "on foot: the nests spawn faster than " .. gun.name .. " kills"
        elseif cost > limit then
          why = "on foot: " .. numbers .. (explicit and ": more than it can take. " or " (not asked for on foot, so under 60% of what it can take): ") ..
            string.format("what would make it possible: %d more health, shield or healing (better armor or shields), or a gun that reaches past the worms (%d tiles)",
              math.ceil(cost - limit), math.floor(reach))
        elseif rounds < seconds * rate * 1.5 then why = "on foot: not enough " .. slot.name
        elseif not best or cost < best.expected then
          best = {gun = i, range = reach, ammo = slot.name, seconds = seconds, blast = blast, alt = blast > 0 and alt or nil, expected = cost, budget = budget,
            estimate = {method = "on foot", gun = gun.name, ammo = slot.name, expected_damage = math.floor(cost), seconds = math.floor(seconds), budget = math.floor(budget), numbers = numbers}}
        end
      end
    end
  end
  return best, why
end
local function loaded_artillery(e, group)
  local reach = {}
  for _, a in ipairs(e.surface.find_entities_filtered{force = e.force, type = {"artillery-turret", "artillery-wagon"}}) do
    if a.get_item_count() > 0 then
      local _, manual = defense.ranges(a)
      for _, t in ipairs(group) do
        if util.distance(a.position, t.position) <= manual then reach[#reach + 1] = a break end
      end
    end
  end
  return reach[1] ~= nil
end
-- A nest or worm not in the group whose reach covers the spidertron's way there (it walks straight).
local function in_the_way(e, group)
  local from, to = e.position, group[1].position
  for _, t in ipairs(group) do if util.distance(from, t.position) < util.distance(from, to) then to = t.position end end
  local dx, dy = to.x - from.x, to.y - from.y
  local len = math.sqrt(dx * dx + dy * dy)
  local mine = {}
  for _, t in ipairs(group) do mine[t.unit_number] = true end
  for _, t in ipairs(targets(e, {x = from.x + dx / 2, y = from.y + dy / 2}, len / 2 + 50)) do
    if not mine[t.unit_number] then
      local p = t.position
      local along = len > 0 and ((p.x - from.x) * dx + (p.y - from.y) * dy) / len or 0
      local ok, ap = pcall(function() return t.prototype.attack_parameters end)
      -- (Short of the last stretch, where the group's own neighbours stand.)
      if along > 0 and along < len - LINK and math.abs((p.x - from.x) * dy - (p.y - from.y) * dx) / len < math.max(ok and ap and ap.range or 0, 16) + 4 then
        return t
      end
    end
  end
end

-- How to take a group: {method, ...} or nil and why each way fails.
---------------------------------------------------------------------------
-- Enemies that roam: units, spider units and segmented units belong to no nest group, so nothing above counts them, and one big one
-- on the way killed an engineer that had planned 9 turrets for the nest it was going to.
local ROAMER_TYPES = {"unit", "spider-unit", "segmented-unit"}
local ROAMER_SEEN = 45   -- tiles from a point of the route that roaming enemies are looked for
-- The hostile mobile things within `radius` of `at`.
local function roamers(e, at, radius)
  local out = {}
  for _, u in ipairs(e.surface.find_entities_filtered{position = at, radius = radius, type = ROAMER_TYPES}) do
    if hostile(e.force, u) then out[#out + 1] = u end
  end
  return out
end
-- Whether the engineer on foot comes through meeting `units` (nothing spawns more): nil when it does, else why not. The guns it has
-- loaded against their resistances, what they deal to its armor, over the time it takes, against its health, shield and healing.
local function outmatched(rec, units)
  local e = rec.entity
  if #units == 0 or e.vehicle then return nil end
  local by, list = {}, {}
  for _, u in ipairs(units) do
    local f = by[u.name]
    if not f then f = {proto = u.prototype, n = 0}; by[u.name] = f; list[#list + 1] = f end
    f.n = f.n + 1
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local shield = armor.valid_for_read and armor.grid and armor.grid.shield or 0
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local why = "no loaded gun against them"
  for i = 1, #guns do
    local gun, slot = guns[i], slots[i]
    if gun.valid_for_read and slot.valid_for_read and threat.blast(slot.name) == 0 then
      local ap = gun.prototype.attack_parameters
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local seconds, incoming, blasts = fight(list, slot.name, rate, mult, resist, true)
      if seconds then
        local cost = incoming * seconds / 2 + blasts / 2
        local budget = e.health + shield + healing(e, seconds)
        local rounds = (slot.count + e.get_item_count(slot.name)) * math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        if cost * MARGIN <= budget * 0.6 and rounds >= seconds * rate * 1.5 then return nil end
        why = "about " .. math.floor(cost) .. " damage against " .. math.floor(budget) .. " health, shield and healing with " .. gun.name
      else why = incoming .. " resists " .. slot.name end
    end
  end
  return why
end
local function describe_units(units)
  local by, names = {}, {}
  for _, u in ipairs(units) do
    if not by[u.name] then by[u.name] = 0; names[#names + 1] = u.name end
    by[u.name] = by[u.name] + 1
  end
  table.sort(names)
  for i, n in ipairs(names) do names[i] = by[n] .. " " .. n end
  return table.concat(names, ", ")
end
-- The straight way from the engineer to `to`, roaming enemies within ROAMER_SEEN of it, group by group along it: why it isn't
-- safe on foot, or nil.
local function route_threat(rec, to, ignore)
  local e = rec.entity
  if e.vehicle then return nil end
  local from = e.position
  local d = util.distance(from, to)
  local steps = math.max(math.ceil(d / 25), 1)
  local seen = {}
  for i = 0, steps do
    local p = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
    local near = {}
    for _, u in ipairs(roamers(e, p, ROAMER_SEEN)) do
      -- (What stands at the nest itself is part of the nest's own estimate.)
      if not seen[u.unit_number] and util.distance(u.position, to) > 40 and not (ignore and ignore(u)) then
        seen[u.unit_number] = true
        near[#near + 1] = u
      end
    end
    local why = outmatched(rec, near)
    if why then
      return "on foot, " .. describe_units(near) .. " roam near the way (about " .. serpent.line(util.pos(near[1].position)) .. "): " .. why
    end
  end
  return nil
end
-- A siege (the group is too strong, or out-ranges the turrets, to assault): a fortified position just outside every reach of the group
-- (turrets and walls in front, support turrets behind with target filters), and the engineer shooting from it with the gun that out-ranges
-- the worms - range times its ammo's range modifier - worms first, then the nests that feed the waves, the position moving up as they fall.
local SIEGE_MARGIN = 5       -- tiles outside the farthest reach, for the engineer
local SIEGE_FRONT = 2        -- the turrets stand this much nearer the nest than the engineer (still outside every reach)
local function structures(list)
  local out = {}
  for _, f in ipairs(list) do if f.proto.type ~= "unit" then out[#out + 1] = f end end
  return out
end
-- Where the siege stands for `group`: {first (the nearest member), stand, at (turrets), safe, depth (stand's distance to first)}.
local function from_toward(from, toward, distance)
  local x, y = toward.x - from.x, toward.y - from.y
  local len = math.sqrt(x * x + y * y)
  if len < 0.1 then x, y, len = -1, 0, 1 end
  return {x = from.x + x / len * distance, y = from.y + y / len * distance}
end
local function siege_positions(e, group)
  local first
  for _, t in ipairs(group) do
    if not first or util.distance(e.position, t.position) < util.distance(e.position, first.position) then first = t end
  end
  local dist = 0
  for _, t in ipairs(group) do dist = math.max(dist, reach_of(t) + util.distance(t.position, first.position)) end
  dist = dist + SIEGE_MARGIN
  return {first = first, stand = from_toward(first.position, e.position, dist), at = from_toward(first.position, e.position, dist - SIEGE_FRONT),
    safe = from_toward(first.position, e.position, dist + 14), depth = dist}
end
-- The loaded (or loadable) gun with the longest effective range: {gun slot, ammo, range, rate, mult, name}.
local function long_gun(e)
  local guns, slots, best = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo), nil
  for i = 1, #guns do
    local gun = guns[i]
    if gun.valid_for_read then
      local ap = gun.prototype.attack_parameters
      local ammo = slots[i].valid_for_read and slots[i].name or arms.pick{holder = e, cats = arms.categories(ap), least = 10}
      if ammo and threat.blast(ammo) == 0 then
        local range = (ap.range or 0) * (threat.ammo(ammo).range_mod or 1)
        local stats = threat.shot_stats(e.force, ap, ammo)
        if not best or range > best.range then best = {gun = i, ammo = ammo, range = range, rate = stats.rate, mult = stats.mult, name = gun.name} end
      end
    end
  end
  return best
end
-- Turrets of the pack that reach as far as the gun (mortars, artillery pieces of a turret kind), with ammo to match: they take the targets
-- the siege names and nothing else.
local function support_plan(e, reach, front)
  local best
  for _, st in ipairs(e.get_main_inventory().get_contents()) do
    local ok, placed = pcall(function() return prototypes.item[st.name].place_result end)
    if ok and placed and placed.type == "ammo-turret" and placed.name ~= front then
      local ap = placed.attack_parameters
      local ammo = arms.pick{holder = e, cats = arms.categories(ap), least = 4}
      if ap and ammo and (ap.range or 0) * (threat.ammo(ammo).range_mod or 1) >= reach * 0.8 and (not best or ap.range > best.range) then
        best = {item = st.name, proto = placed.name, ammo = ammo, range = ap.range, n = math.min(st.count, 3),
          each = math.max(math.min(math.floor(e.get_item_count(ammo) / math.min(st.count, 3)), 20), 1)}
      end
    end
  end
  return best
end
-- The siege plan, or nil and why not. `waves`: the front turrets are sized for what the nests send over the whole siege.
local function siege_plan(rec, group)
  local e = rec.entity
  local gun = long_gun(e)
  if not gun then return nil, "siege: no loaded gun" end
  local pos = siege_positions(e, group)
  local worst = 0
  for _, t in ipairs(group) do worst = math.max(worst, reach_of(t)) end
  if gun.range < pos.depth + 1 then
    return nil, "siege: " .. gun.name .. " reaches " .. math.floor(gun.range) .. " tiles, the position out of every reach is " .. math.floor(pos.depth) ..
      " from the nest (the longest reach there is " .. math.floor(worst) .. ")"
  end
  local list = foes(e, group)
  local mine = structures(list)
  local seconds, why = fight(mine, gun.ammo, gun.rate, gun.mult, {})
  if not seconds then return nil, "siege: " .. gun.name .. " can't hurt a " .. tostring(why) end
  seconds = seconds * 1.3
  local rounds = seconds * gun.rate * 1.5
  local have = (e.get_inventory(defines.inventory.character_ammo)[gun.gun].valid_for_read and e.get_inventory(defines.inventory.character_ammo)[gun.gun].count or 0)
    + e.get_item_count(gun.ammo)
  if have * math.max(prototypes.item[gun.ammo].magazine_size or 1, 1) < rounds then
    return nil, "siege: " .. gun.ammo .. " for about " .. math.floor(rounds) .. " shots (have " .. have .. " magazines)"
  end
  -- Front turrets for the waves: the units the nests send over the siege (the units present now, the ones a spawn cooldown a nest brings,
  -- each by its damage and health), the same arithmetic as the assault's.
  local held = function(n) return e.get_item_count(n) end
  local expect = expect_of(e, group)
  local turret, turret_why = arms.item_for(e.force, "ammo-turret", held, e, nil, expect)
  local front
  if turret then
    local proto = prototypes.item[turret].place_result
    local ammo = arms.supply{e = e, cats = arms.categories(proto.attack_parameters), force = e.force, ap = proto.attack_parameters,
      enemies = expect.enemies, turret = proto.name, full = 10}
    if ammo then
      local ap = proto.attack_parameters
      local stats = threat.shot_stats(e.force, ap, ammo, proto.name)
      local units = {}
      for _, f in ipairs(list) do if f.proto.type == "unit" then units[#units + 1] = f end end
      local usec, incoming = fight(units, ammo, stats.rate, stats.mult, threat.resistances(proto))
      local busy = keeping_up(e, group, ammo, stats.rate, stats.mult)
      local n = 3
      if usec then n = math.max(math.ceil(math.sqrt(incoming * usec / proto.get_max_health()) * MARGIN), math.ceil(busy * 2) + 1, 3) end
      -- (The nests keep sending for the whole siege: a turret's rounds cover what arrives in it.)
      local per_unit = 0
      for _, f in ipairs(units) do per_unit = per_unit + f.proto.get_max_health() end
      local magazines = math.max(math.ceil(math.max(busy, 0.3) * seconds * stats.rate * 1.5 / math.max(prototypes.item[ammo].magazine_size or 1, 1)), n * 10)
      if n > TURRET_CAP then return nil, "siege: the waves would take " .. n .. " " .. turret .. " (over " .. TURRET_CAP .. ")" end
      local have_t, have_a = held(turret) + craftable(e, turret), held(ammo) + craftable(e, ammo)
      if have_t < n or have_a < magazines then
        return nil, "siege: " .. n .. " " .. turret .. " (have or can make " .. have_t .. ") and " .. magazines .. " " .. ammo .. " (" .. have_a .. ") for the waves"
      end
      front = {turret = turret, proto = proto.name, ammo = ammo, n = n, each = math.ceil(magazines / n), range = ap.range, choice = turret_why, gap = M.gap_for(expect)}
    end
  end
  if not front then return nil, "siege: no turret to hold the waves can be made yet" end
  local support = support_plan(e, gun.range, front.turret)
  return {gun = gun.gun, ammo = gun.ammo, range = gun.range, gun_name = gun.name, turret = front.turret, proto = front.proto, tammo = front.ammo,
    n = front.n, each = front.each, support = support, choice = front.choice, gap = front.gap, seconds = seconds, rounds = rounds, reach = worst, depth = pos.depth}
end
-- An atomic rocket, for a cluster nothing else here beats: allowed counting the engineer's own legs. It fires at the point that kills the
-- most spawners (worms next) and runs the tick it fires: the rocket takes a while to land, and what the engineer puts between itself and
-- the impact in that time has to pass the blast's radius with a margin (and a safety factor on the speed). Not with an own building or
-- vehicle inside the blast and its margin, nor with no way to run, nor a swarm outside the blast that would run it down.
local BIG_BLAST = 8          -- an ammo whose blast over what is its own is wider than this is this kind
local BLAST_MARGIN = 6
local ESCAPE_FACTOR = 1.3
local REACTION = 8           -- ticks before the legs carry it (the shot itself, turning)
-- How fast the engineer runs, tiles a tick: the game's own figure, which counts the research, the exoskeletons the grid runs, the ground
-- and stickers (LuaControl.character_running_speed).
local function run_speed(e) return e.character_running_speed end
local function atomic_plan(rec, group)
  local e = rec.entity
  if e.vehicle then return nil, "atomic rocket: not from a vehicle" end
  local guns = e.get_inventory(defines.inventory.character_guns)
  local gun, ammo, radius, range
  local held = e.get_main_inventory().get_contents()
  local slots = e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #slots do if slots[i].valid_for_read then held[#held + 1] = {name = slots[i].name, count = slots[i].count} end end
  -- Not in the pack: the chests it may take from (jobs.allowed_chests) - fetched only if this plan is the one chosen.
  local from_chest
  for _, c in ipairs(jobs.allowed_chests(rec, nil, nil, true)) do
    for _, st in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do
      local it = prototypes.item[st.name]
      if it.type == "ammo" and (threat.blast(st.name) or 0) > BIG_BLAST then
        held[#held + 1] = {name = st.name, count = st.count, chest = c}
      end
    end
  end
  for _, st in ipairs(held) do
    local item = prototypes.item[st.name]
    local own = item.type == "ammo" and threat.blast(st.name) or 0
    if own and own > BIG_BLAST and not (ammo and own >= radius) then
      -- (Of the launchers that take it, the one that reaches farthest; the first on a tie. Not the last one found.)
      local pick, pick_range = arms.launcher(guns, st.name)
      if pick then gun, ammo, radius, from_chest, range = pick, st.name, own, st.chest, pick_range end
    end
  end
  if not ammo then return nil, "atomic rocket: none held, or no launcher for it" end
  local alive_group = alive(group)
  local info = threat.ammo(ammo)
  local mult = threat.shot_stats(e.force, guns[gun].prototype.attack_parameters, ammo).mult
  local best
  for _, c in ipairs(alive_group) do
    local score, spawners, worms = 0, 0, 0
    for _, t in ipairs(alive_group) do
      if util.distance(c.position, t.position) <= radius and threat.per_shot(info, threat.resistances(t.prototype), mult) >= t.health then
        if t.type == "unit-spawner" then score, spawners = score + 10, spawners + 1 else score, worms = score + 3, worms + 1 end
      end
    end
    if not best or score > best.score or (score == best.score and util.distance(e.position, c.position) < util.distance(e.position, best.at)) then
      best = {score = score, spawners = spawners, worms = worms, at = {x = c.position.x, y = c.position.y}}
    end
  end
  if not best or best.spawners + best.worms < 2 then return nil, "atomic rocket: no point where it kills at least two nests or worms" end
  -- Nothing of its own near the blast.
  for _, o in ipairs(e.surface.find_entities_filtered{position = best.at, radius = radius + BLAST_MARGIN, force = e.force}) do
    -- (Other players and engineers are people: never in it. The engineer's own combat robots may be: they follow it, not the impact.)
    if (o.type ~= "character" or o ~= e) and o.type ~= "character-corpse" and o.type ~= "combat-robot" then
      return nil, "atomic rocket: my " .. (o.type == "character" and "character (a player or another engineer)" or o.name) .. " at " .. serpent.line(util.pos(o.position)) ..
        " is inside the blast (" .. math.floor(radius) .. " tiles) and its margin"
    end
  end
  local fire_d = math.max(range - 1.5, 5)
  local fire = from_toward(best.at, e.position, fire_d)
  local flight = threat.flight(ammo)
  if not flight then return nil, "atomic rocket: how " .. ammo .. " flies can't be read" end
  local ticks = threat.flight_ticks(flight, fire_d)
  local speed = run_speed(e)
  local need = radius + BLAST_MARGIN - fire_d
  local gain = speed * math.max(ticks - REACTION, 0)
  if need > 0 and gain < need * ESCAPE_FACTOR then
    local wanted = need * ESCAPE_FACTOR / math.max(ticks - REACTION, 1)
    return nil, string.format("atomic rocket: from %d tiles (the launcher's reach) it lands in %.1f s and I run %.1f tiles in that time; the blast reaches %d tiles (+%d margin, x%.1f safety): " ..
      "short by %.1f tiles, I would need to run %.2f tiles a second instead of %.2f (exoskeletons, or a vehicle)", math.floor(fire_d), ticks / 60, gain,
      math.floor(radius), BLAST_MARGIN, ESCAPE_FACTOR, need * ESCAPE_FACTOR - gain, wanted * 60, speed * 60)
  end
  -- The way out: straight back, free ground.
  local out = from_toward(best.at, e.position, math.max(radius + BLAST_MARGIN + 12, fire_d + 10))
  local free = e.surface.find_non_colliding_position("character", out, 8, 1)
  if not free or util.distance(free, out) > 6 then return nil, "atomic rocket: no free way to run from the impact" end
  -- A swarm outside the blast that outruns the engineer would catch it on the way.
  for _, u in ipairs(e.surface.find_entities_filtered{position = best.at, radius = radius + 60, type = {"unit", "spider-unit"}}) do
    if not hostile(e.force, u) then goto skip end
    local ok, sp = pcall(function() return u.prototype.speed end)
    if util.distance(u.position, best.at) > radius and ok and sp and sp > speed then
      return nil, "atomic rocket: " .. u.name .. "s outside the blast are faster than me (" .. string.format("%.2f", sp * 60) .. " against " .. string.format("%.2f", speed * 60) .. " tiles a second)"
    end
    ::skip::
  end
  return {gun = gun, ammo = ammo, range = range, radius = radius, from_chest = from_chest, impact = best.at, fire = fire, escape = free, flight_ticks = ticks, gain = gain, need = need,
    spawners = best.spawners, worms = best.worms, n = 0, each = 0}
end
local function choose(rec, job, group)
  local why = {}
  -- A vehicle named (clear's `vehicle`): it is the way, or the job says why not.
  if job.vehicle_only then
    local plan, no = vehicle_plan(rec, group, job.vehicle_only)
    if plan then plan.method = plan.vehicle.type == "spider-vehicle" and "spidertron" or "vehicle"; return plan end
    return nil, "with the " .. job.vehicle_only .. ": " .. no .. ". Your owner named the " .. job.vehicle_only .. ": tell them this is why it cannot, and do not use another vehicle or way unasked"
  end
  -- (Getting there on foot: turrets and the gun both walk it. A vehicle drives past, or fights.)
  -- Asked to go on foot (`clear` on_foot): that way or the numbers of why not.
  if job.foot_only then
    local plan, no = foot_plan(rec, group, true)
    if plan then plan.method = "on foot"; return plan end
    return nil, no
  end
  local blocked = route_threat(rec, group[1].position)
  if not job.no_artillery and loaded_artillery(rec.entity, group) then return {method = "artillery"} end
  why[#why + 1] = job.artillery_why or "no loaded artillery in range"
  local plan, no = turret_plan(rec, group)
  -- Assault or siege: the siege when the assault can't be done, would put someone inside a worm's reach (a dash in to place turrets) or
  -- takes a crowd of turrets; the estimate of both goes with the plan.
  local siege, siege_no = siege_plan(rec, group)
  if siege then
    local assault = plan and (plan.n .. " " .. plan.turret .. ", about " .. math.floor(plan.seconds) .. " s" ..
      ((plan.cost or 0) > 0 and (", standing in a worm's reach for a dash worth about " .. math.floor(plan.cost) .. " damage") or ", no reach crossed")) or
      ("not possible (" .. no .. ")")
    local sieging = siege.gun_name .. " (" .. math.floor(siege.range) .. " tiles) from " .. math.floor(siege.depth) .. " tiles, about " ..
      math.floor(siege.seconds) .. " s and " .. math.floor(siege.rounds) .. " shots, " .. siege.n .. " " .. siege.turret ..
      " for the waves" .. (siege.support and (" and " .. siege.support.n .. " " .. siege.support.item .. " in support") or "") .. ", nothing inside any reach"
    local pick_siege = not plan or blocked or (plan.cost or 0) > 0 or plan.n > 6
    siege.estimate = {assault = assault, siege = sieging,
      chosen = pick_siege and "siege" or "assault",
      why = pick_siege and (not plan and "the assault can't be done" or blocked and "the way to the assault's spot is not safe" or
        (plan.cost or 0) > 0 and "the assault stands in a worm's reach, the siege never does" or "the assault needs " .. plan.n .. " turrets at once") or
        "the assault crosses no reach and needs few turrets: it's quicker"}
    if pick_siege then siege.method = "siege"; return siege end
    if plan and not blocked then plan.method = "turrets"; plan.estimate = siege.estimate; return plan end
  end
  if siege_no then why[#why + 1] = siege_no end
  if plan and not blocked then plan.method = "turrets"; return plan end
  why[#why + 1] = plan and blocked or no
  local other = in_the_way(rec.entity, group)
  if other then
    why[#why + 1] = "the " .. other.name .. " at " .. serpent.line(util.pos(other.position)) .. " is on a vehicle's straight way: clear it first"
  else
    plan, no = vehicle_plan(rec, group)
    if plan then plan.method = plan.vehicle.type == "spider-vehicle" and "spidertron" or "vehicle"; return plan end
    why[#why + 1] = no
  end
  plan, no = foot_plan(rec, group, false)
  if plan and not blocked then plan.method = "on foot"; return plan end
  why[#why + 1] = plan and blocked or no
  -- The last resort: an atomic rocket, when the legs allow it.
  local atomic, atomic_no
  if job.no_atomic then atomic_no = "atomic rocket: " .. job.no_atomic
  else atomic, atomic_no = atomic_plan(rec, group) end
  if atomic and not blocked then atomic.method = "atomic"; atomic.others = table.concat(why, "; "); return atomic end
  why[#why + 1] = atomic and blocked or atomic_no
  return nil, table.concat(why, "; ")
end

---------------------------------------------------------------------------
-- The job

return {tune = TUNE, ROAMER_SEEN = ROAMER_SEEN, choose = choose, retarget = retarget, describe_units = describe_units, outmatched = outmatched, roamers = roamers, run_speed = run_speed, siege_positions = siege_positions, standoff = standoff}
