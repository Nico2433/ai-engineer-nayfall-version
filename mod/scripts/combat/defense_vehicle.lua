-- Defense vehicles: vehicle weapons and what a vehicle is loaded with.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local util = require("scripts.core.util")
local words = require("scripts.words.init")
local spider_aim = require("scripts.core.spider_aim")
local route = require("scripts.crew.vehicle_route")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local enemies = require("scripts.core.enemies")
local threat = require("scripts.knowledge.threat")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.knowledge.arms")
local defense_ammo = require("scripts.combat.defense_ammo")
require("scripts.combat.defense_reaction")
local containers = require("scripts.core.containers")
local gunproto = require("scripts.core.gun_proto")
local gear = require("scripts.combat.gear")
local categories_of = defense_ammo.categories_of
local BLAST_MARGIN = arms.BLAST_MARGIN
local shot = require("scripts.crew.shot")

-- The widest area ammo in `v`'s guns and how far that gun reaches with it (nil: none loaded).
local function widest_area(v)
  local inv = containers.ammo_of(v)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  local name, wide, range = nil, 0, nil
  for i = 1, inv and ok and guns and #inv or 0 do
    local st = inv[i]
    local blast = st.valid_for_read and guns[i] and threat.blast(st.name) or 0
    if blast > wide then name, wide, range = st.name, blast, arms.range_with(gunproto.attack(guns[i]), st.name) end
  end
  return name, range
end
M.widest_area = widest_area
-- "May vehicle `v`'s rockets fire here?" (crew/shot's rule, for the widest blast it has loaded): nil when they may, else what of ours
-- they would reach, or "foes" when enemies stand so near that it would hurt `v` itself. `at`: the target; nil: its own aim, which
-- shoots whatever is in reach.
function M.rockets_reach(rec, v, at)
  local name, range = widest_area(v)
  if not name then return nil end
  local ok, hit
  if at then ok, hit = shot.clear_to_fire(rec, name, at, {body = v, range = range})
  else ok, hit = shot.aim_may_fire(rec, name, {body = v, range = range, self = true}) end
  if not ok then return hit or "foes" end
  return nil
end

---------------------------------------------------------------------------
-- Vehicle weapons: every gun of a car, tank or spidertron gets the best matching ammo the engineer carries (the same damage logic as
-- arm), by the prototype's own gun list, so a modded vehicle of those types works too.
local VEHICLE_FILL = 20
-- Fills each gun's ammo slot (slot i belongs to gun i) with the best ammo the engineer carries against `enemies` (given, else the ones
-- near the vehicle, read only when two ammos are to be weighed; arms.pick, the choice arm and the kit make, what is loaded kept unless
-- another does 15% more), unloads area ammo that would reach own buildings around the vehicle, and turns a spidertron's own targeting
-- on only when none of what it fires can reach them. Returns one line per gun, nil with no guns.
-- The vehicle's own trunk: a source for its guns before the engineer's pack (what was put into the vehicle stays its own).
-- How many of `name` the vehicle's guns can still be fed with: its trunk and the engineer's pack (the slots not counted).
function M.held_for(rec, v, name)
  local trunk = containers.trunk_of(v)
  return (trunk and trunk.get_item_count(name) or 0) + rec.entity.get_main_inventory().get_item_count(name)
end
-- All of `name` on the engineer and in `v` (nil: none), wherever in them: what is fired is what this falls by.
function M.carried(rec, v, name)
  return rec.entity.get_item_count(name) + (v and v.valid and v.get_item_count(name) or 0)
end
-- How many of `name` the vehicle itself holds: loaded in its guns and in its trunk.
function M.aboard(v, name)
  local guns = containers.ammo_of(v)
  local trunk = containers.trunk_of(v)
  return (guns and guns.get_item_count(name) or 0) + (trunk and trunk.get_item_count(name) or 0)
end
-- Moves up to `n` of `name` into `slot`, the trunk's first (then the pack).
local function load_slot(trunk, main, slot, name, n)
  for _, from in ipairs({trunk or main, main}) do
    local stack = n > 0 and from.find_item_stack(name)
    if stack then
      local before = slot.valid_for_read and slot.count or 0
      slot.transfer_stack(stack, math.min(stack.count, n))
      n = n - ((slot.valid_for_read and slot.count or 0) - before)
    end
    if from == main then break end
  end
end
-- The ammo gun `gun` of `v` is to hold, of what `count(name)` says there is (`loaded`: what its slot holds, kept unless another does
-- 15% more).
local function choose_ammo(rec, v, gun, count, loaded, enemies, targets)
  local ap = gunproto.attack(gun)
  return (arms.pick{count = count, cats = categories_of(ap), enemies = enemies, e = rec.entity, at = not targets and v.position or nil, ignore = v,
    loaded = loaded, filter = targets and function(n) return not M.blast_on(rec, v, ap, n, targets) end or nil})
end
-- What of ours `name`, fired from `v`'s gun `ap` at any of `targets` (entities), would reach: nil when nothing.
function M.blast_on(rec, v, ap, name, targets)
  if threat.blast(name) <= 0 then return nil end
  for _, t in ipairs(targets) do
    if t.valid then
      local ok, hit = shot.clear_to_fire(rec, name, t.position, {body = v, range = arms.range_with(ap, name), planned = true})
      if not ok then return hit end
    end
  end
  return nil
end
local function near_enemies(e, v)
  local near
  return function()
    near = near or threat.enemies(e.surface, e.force, v.position, threat.ARMING)
    return near
  end
end
-- Half of each magazine stack loaded in the engineer's own gun of which the pack holds none ({slot = stack, name, count}): where `arm`
-- loaded every magazine of a kind, a vehicle that takes it gets half.
local function own_spare(e)
  local main, own, out = e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo), {}
  local seen = {}
  for i = 1, #own do
    local st = own[i]
    if st.valid_for_read and st.count > 1 and not seen[st.name] and main.get_item_count(st.name) == 0 then
      seen[st.name] = true
      out[#out + 1] = {slot = st, name = st.name, count = math.floor(st.count / 2)}
    end
  end
  return out
end
-- What loading `v` (M.load_vehicle) would leave in each gun's slot, nothing moved: {slots = {[gun] = {name, count}}, left = count(name)
-- of what stays in its trunk, the pack and the engineer's spare}.
function M.plan_load(rec, v, enemies, targets)
  local e = rec.entity
  local inv = containers.ammo_of(v)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  local held, spare = {}, {}
  for _, s in ipairs(own_spare(e)) do spare[s.name] = s.count end
  local function left(name)
    held[name] = held[name] or (M.held_for(rec, v, name) + (spare[name] or 0))
    return held[name]
  end
  local function back(st) if st then held[st.name] = left(st.name) + st.count end end
  local slots = {}
  enemies = enemies or near_enemies(e, v)
  for i = 1, inv and ok and guns and #inv or 0 do
    local gun, slot = guns[i], inv[i]
    if gun then
      local st = slot.valid_for_read and {name = slot.name, count = slot.count} or nil
      if st and not targets and arms.blast_hit(e, st.name, v.position, v) then back(st); st = nil end
      local name = choose_ammo(rec, v, gun, function(n) return left(n) + ((st and st.name == n) and st.count or 0) end,
        st and st.name or nil, enemies, targets)
      if name then
        if st and st.name ~= name then back(st); st = nil end
        local take = math.min(VEHICLE_FILL - (st and st.count or 0), left(name))
        if take > 0 then
          held[name] = left(name) - take
          st = {name = name, count = (st and st.count or 0) + take}
        end
      end
      slots[i] = st
    end
  end
  return {slots = slots, left = left}
end
-- The vehicle a clear fights from, loaded as the engineer gets into it: the spare of its own magazines to the pack (a part-used one,
-- spoilage and quality go with it), then M.fill_vehicle.
function M.load_vehicle(rec, v, enemies, targets)
  local e = rec.entity
  for _, s in ipairs(own_spare(e)) do util.move_stack(s.slot, e.get_main_inventory(), s.count) end
  return M.fill_vehicle(rec, v, enemies, targets)
end
function M.fill_vehicle(rec, v, enemies, targets)
  local e = rec.entity
  local inv = containers.ammo_of(v)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  if not (inv and ok and guns) then return nil end
  local main, trunk = e.get_main_inventory(), containers.trunk_of(v)
  local function held_with(slot) -- (what the slot already holds counts as held for its own kind: keeping it needs no stock)
    return function(n) return M.held_for(rec, v, n) + ((slot.valid_for_read and slot.name == n) and slot.count or 0) end
  end
  enemies = enemies or near_enemies(e, v)
  local lines, area_loaded = {}, 0
  for i = 1, #inv do
    local gun = guns[i]
    if gun then
      local slot = inv[i]
      -- (Area ammo already in the slot goes back to the pack when its blast would reach something of ours near the vehicle.)
      if not targets then arms.unload_unsafe(e, slot, main, v.position, v) end
      local name = choose_ammo(rec, v, gun, held_with(slot), slot.valid_for_read and slot.name or nil, enemies, targets)
      if name and slot.valid_for_read and slot.name ~= name then util.move_stack(slot, main) end
      if name and not slot.valid_for_read then load_slot(trunk, main, slot, name, VEHICLE_FILL)
      elseif name and slot.name == name and slot.count < VEHICLE_FILL then load_slot(trunk, main, slot, name, VEHICLE_FILL - slot.count) end
      if slot.valid_for_read then
        lines[#lines + 1] = gun.name .. ": " .. slot.name .. " x" .. slot.count
        local r = threat.blast(slot.name)
        if r > 0 then area_loaded = math.max(area_loaded, r) end
      else
        lines[#lines + 1] = gun.name .. ": no ammo"
      end
    end
  end
  local note
  if v.type == "spider-vehicle" then
    local unsafe = M.rockets_reach(rec, v)
    local hit = unsafe == "foes" and "the spidertron itself (enemies are right by it)" or "buildings of yours"
    if spider_aim.at_work(rec, v) then
      note = spider_aim.switch(rec, v, not unsafe) and (unsafe and ("its own targeting is off while I use it: its rockets would reach " .. hit)
        or "its own targeting is on (the game aims and fires)") or nil
    else
      local okp, p = pcall(function() return v.vehicle_automatic_targeting_parameters end)
      note = okp and p and ("its own targeting is " .. (p.auto_target_without_gunner and "on" or "off") .. ", as you set it" ..
        (unsafe and ("; its rockets would reach " .. hit) or "")) or nil
    end
  end
  return {guns = lines, note = note}
end

---------------------------------------------------------------------------
-- Area and direct ammo by the situation. A gun that fires both (a spidertron's launchers: rockets that blast and plain ones; by the ammo
-- prototypes, no names) is loaded by where the fight is, not by where the vehicle stood when it was filled: the direct kind in the base and
-- whenever something comes within the blast (+ margin) of the vehicle - enemies, buildings of ours, another player -; the area kind once the
-- vehicle is clear of them and the group it fires at is dense (units per blast). clear's combat and leave stages call tune_vehicle_ammo
-- every 15 ticks; a stack swaps slot <-> trunk whole (a part-used magazine keeps its rounds), at most one swap a gun per TUNE_HOLD ticks
-- back to area (to direct it is at once: the safe side comes first), so it does not flip every tick.
local TUNE_HOLD = 120
local AREA_BACK = 6 -- extra tiles of clearance before area ammo goes back in
local DENSE = 3     -- units in one blast of the group's centre that make area ammo worth it

-- The best area ammo (never one whose blast is too big) and the best direct ammo a gun of these categories fires, of what `count(name)`
-- says there is: names or nil.
local function kinds_of(e, cats, count, enemies)
  local area = arms.pick{count = count, cats = cats, enemies = enemies, e = e, force = e.force,
    filter = function(n) return threat.blast(n) > 0 and not threat.too_big(n) end}
  local direct = arms.pick{count = count, cats = cats, enemies = enemies, e = e, force = e.force, filter = function(n) return threat.blast(n) == 0 end}
  return area, direct
end
-- The same for every gun of `v`: {gun, area, direct} each. What is fetched for a vehicle, what of the pack is kept for it and what its guns
-- are swapped between all come from here.
function M.vehicle_kinds(e, v, count, enemies)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  local out = {}
  for _, gun in ipairs(ok and guns or {}) do
    local area, direct = kinds_of(e, categories_of(gunproto.attack(gun)), count, enemies)
    out[#out + 1] = {gun = gun, area = area, direct = direct}
  end
  return out
end
-- The ammo fetched for a vehicle ({name = count}) goes into its trunk, up to what was wanted there: its guns are fed from it in a fight, and
-- left in the pack it would go back to the chest as ammo no gun in hand fires. A stack of what the engineer's own guns fire stays with it.
function M.stock_trunk(rec, v, ammo)
  local e, trunk = rec.entity, containers.trunk_of(v)
  if not trunk then return nil end
  local main, own, put = e.get_main_inventory(), {}, {}
  local r = gear.roles(e, nil, M.foes(rec))
  for _, key in ipairs(gear.ROLE_KEYS) do if r[key] and r[key].ammo then own[r[key].ammo] = true end end
  for _, name in ipairs(sorted.keys(ammo or {})) do
    local spare = main.get_item_count(name) - (own[name] and prototypes.item[name].stack_size or 0)
    local n = math.min(ammo[name] - M.aboard(v, name), spare)
    local moved = n > 0 and util.move_items(main, trunk, name, nil, n) or 0
    if moved > 0 then put[#put + 1] = name .. " x" .. moved end
  end
  return #put > 0 and put or nil
end
-- Of the `same` guns of one kind, whether the one at `i` is kept on direct ammo all the time: with 3 or more launchers one (two with 6 or
-- more) stays plain for what comes close; with the group scattered (area ammo hits little) half of them do. `dense`: units per blast.
-- (Of one kind: the guns that fire the same ammo categories - a spidertron's four launchers are four gun items of their own names.)
local function kind_key(gun)
  local list = sorted.keys(categories_of(gunproto.attack(gun)))
  return table.concat(list, ",")
end
local function kept_direct(guns, i, dense)
  local same, rank = 0, 0
  local key = kind_key(guns[i])
  for j = 1, #guns do
    if guns[j] and kind_key(guns[j]) == key then
      same = same + 1
      if j <= i then rank = rank + 1 end
    end
  end
  local keep = same >= 6 and 2 or (same >= 3 and 1 or 0)
  if same >= 2 and dense < DENSE then keep = math.ceil(same / 2) end
  return rank > same - keep, keep, same
end
-- `center`: the group's centre (nil: none in sight: direct everywhere). Returns {swapped = n, notes = {..}} or nil with no such gun.
function M.tune_vehicle_ammo(rec, v, center)
  local e = rec.entity
  local inv = containers.ammo_of(v)
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  if not (inv and ok and guns) then return nil end
  local main, trunk = e.get_main_inventory(), containers.trunk_of(v)
  local state = rec.ammo_swap
  if not state or state.unit ~= v.unit_number then state = {unit = v.unit_number, at = {}}; rec.ammo_swap = state end
  local list
  local function foes() list = list or threat.enemies(e.surface, e.force, center or v.position, 60) return list end
  local cache = {}
  -- Nothing hostile and nothing of ours (buildings, other players) within `r` + margin + `pad` of the vehicle.
  local function clear_of(name, range, pad)
    local key = name .. ":" .. pad
    if cache[key] == nil then
      -- (Enemies right by it are its own blast's next targets; then the rule, at the group or, with none, round itself.)
      cache[key] = not enemies.any_near(e.surface, e.force, v.position, threat.blast(name) + BLAST_MARGIN + pad, enemies.ROAMING_TYPES)
        and shot.clear_to_fire(rec, name, center, {body = v, range = range})
    end
    return cache[key]
  end
  local function density(r)
    return center and #enemies.near(e.surface, e.force, center, r, enemies.HOSTILE_TYPES) or 0
  end
  local swapped, notes = 0, {}
  for i = 1, #inv do
    local gun, slot = guns[i], inv[i]
    if gun then
      local function held(n) return M.held_for(rec, v, n) + ((slot.valid_for_read and slot.name == n) and slot.count or 0) end
      local area, direct = kinds_of(e, categories_of(gunproto.attack(gun)), held, foes)
      if area and direct then
        local r = (threat.blast(area))
        local dense = density(r)
        local reserved, keep, same = kept_direct(guns, i, dense)
        local mode = (slot.valid_for_read and threat.blast(slot.name) > 0) and "area" or "direct"
        local safe = clear_of(area, arms.range_with(gunproto.attack(gun), area), mode == "area" and 0 or AREA_BACK)
        local want, why = "area", nil
        if reserved then want, why = "direct", {code = "vehicle_direct_kept", keep = keep, of = same, vehicle = route.name(v), ammo = direct, scattered = dense < DENSE and dense or nil}
        elseif dense < DENSE then want, why = "direct", {code = "vehicle_not_dense", dense = dense, ammo = area}
        elseif not safe then want, why = "direct", {code = "vehicle_blast_near", radius = r, margin = BLAST_MARGIN, vehicle = route.name(v)} end
        local target = want == "area" and area or direct
        if want ~= mode and (want == "direct" or game.tick - (state.at[i] or -1e9) >= TUNE_HOLD) and not (slot.valid_for_read and slot.name == target) then
          if slot.valid_for_read then
            util.move_stack(slot, trunk or main)
            if slot.valid_for_read then util.move_stack(slot, main) end
          end
          if not slot.valid_for_read then
            -- (The direct kind shared out: with little of it the first gun would take all and leave the others on area ammo.)
            load_slot(trunk, main, slot, target, want == "direct" and math.max(math.min(math.floor(held(target) / same), VEHICLE_FILL), 1) or VEHICLE_FILL)
            state.at[i] = game.tick
            swapped = swapped + 1
            notes[#notes + 1] = gun.name .. " -> " .. target .. (why and (": " .. words.say(why)) or ": a dense group (" .. dense .. " per blast) and nothing within the blast")
          end
        end
      end
    end
  end
  -- (A spidertron fires at what is near by itself: its own aim is off only while area ammo is loaded and something is close.)
  if v.type == "spider-vehicle" then
    spider_aim.switch(rec, v, not M.rockets_reach(rec, v))
  end
  if swapped > 0 then state.last = table.concat(notes, "; ") end
  return {swapped = swapped, notes = notes}
end

-- One line when a vehicle's gun could fire an area kind of ammo that nothing at hand holds (not the slots, trunk, pack or where arm takes from): the
-- plain one is used, and how much more the area one would do (against `foes` when given). Nil when there is none to wish for or it is held.
function M.area_gap(rec, v, foes)
  local e = rec.entity
  local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
  local gun = ok and guns and guns[1]
  if not gun then return nil end
  local cats = categories_of(gunproto.attack(gun))
  local hand = M.kit.at_hand(rec, true)
  if hand.looking then return nil end -- ("no X in your chests" is only said of chests that were read)
  local function held(n) return M.held_for(rec, v, n) + hand.count(n) end
  local best
  for _, a in ipairs(arms.ammo_list()) do
    if cats[a.category] and threat.blast(a.name) > 0 and not threat.too_big(a.name) then
      if held(a.name) > 0 then return nil end
      if not best or arms.rank(a.name) > arms.rank(best) then best = a.name end
    end
  end
  if not best then return nil end
  local direct = arms.pick{count = held, cats = cats, enemies = foes or {}, e = e, force = e.force, filter = function(n) return threat.blast(n) == 0 end}
  if not direct then return nil end
  local text = "no " .. best .. " in your chests or on me: I use " .. direct
  if foes and #foes > 0 then
    local a, d = threat.value_vs(e.force, gunproto.attack(gun), best, foes), threat.value_vs(e.force, gunproto.attack(gun), direct, foes)
    if d > 0 and a / d >= 1.2 then text = text .. "; " .. best .. " would do about " .. string.format("%.1f", a / d) .. " times as much a target here, and hits what stands in the blast" end
  end
  local craftable = handcraft.count(e, best)
  if craftable > 0 then text = text .. " (I could craft " .. craftable .. " by hand now)" end
  return text
end
