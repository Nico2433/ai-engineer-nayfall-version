-- The standing reaction kit: what the engineer always carries to meet an attack, the best there is at the moment, topped up in
-- idle time like care() does, never at a goal's expense. Everything is derived from prototypes (ranges, areas, healing, tiers),
-- never from item names, so a modded game gets the same kit from its own items.
--
--  * armor and its equipment grid (defense.arm: the best armor, the grid filled, a personal roboport among it when one is held);
--  * three weapon roles in the gun slots, each with ammo loaded: short range, long range (the non-area guns by range) and area (a
--    gun whose best ammo hits an area: threat.lua); the area one is never the gun in hand near own buildings;
--  * repair packs (the fastest), construction robots (only with a personal roboport worn: its robots then repair and build near it,
--    tested), a few thrown capsules (grenades; stocked, not thrown), healing items, a few turrets with ammo, and the raw
--    materials an emergency craft of turret, ammo, repair pack and wall needs.
-- Targets are small and grow with the share of technologies researched. Crafting uses spare materials only (defense.surplus_ok:
-- no goal saving plates, no turret short of ammo, and two sets held so the last stays), and a missing raw material is first taken
-- from the engineer's own chests.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local containers = require("scripts.core.containers")
local jobs = require("scripts.job.jobs")
local engineer = require("scripts.crew.engineer")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local storm = require("scripts.combat.storm")
local memory = require("scripts.crew.memory")
local H = defense.h
local M = {}

local PERIOD = 300 -- ticks between passes while idle

local function progress(rec)
  rec.defense = rec.defense or {}
  local d = rec.defense
  d.kit = d.kit or {}
  local k = d.kit
  if not k.p_tick or game.tick - k.p_tick > 18000 then
    local total, done = 0, 0
    for _, t in pairs(rec.entity.force.technologies) do
      if t.enabled and not t.prototype.hidden then
        total = total + 1
        if t.researched then done = done + 1 end
      end
    end
    k.p, k.p_tick = total > 0 and done / total or 0, game.tick
  end
  return k.p
end

function M.targets(rec)
  local p = progress(rec)
  return {ammo = math.floor(10 + 30 * p), packs = 3 + math.floor(7 * p), robots = 4 + math.floor(12 * p), capsules = 3 + math.floor(7 * p),
    heals = 2 + math.floor(4 * p), turrets = 1 + math.floor(3 * p), turret_ammo = H.AMMO_START, crafts = p > 0.5 and 2 or 1}
end

-- An item the engineer holds, or failing that one it has an enabled recipe for, from `names` by `score` (higher first, then name).
local function pick(e, names, score)
  local best, best_key
  for _, n in ipairs(names) do
    local recipe = e.force.recipes[n]
    local held = e.get_item_count(n) > 0
    if held or (recipe and recipe.enabled) then
      local key = (held and 1e6 or 0) + (score and score(n) or 0)
      if not best_key or key > best_key then best, best_key = n, key end
    end
  end
  return best
end

local function sorted_items(want)
  local out = {}
  for name, it in pairs(prototypes.item) do
    if not it.hidden and want(it) then out[#out + 1] = name end
  end
  table.sort(out)
  return out
end

local cache = {}
local function roboport_items()
  cache.roboport = cache.roboport or sorted_items(function(it) local q = it.place_as_equipment_result return q and q.type == "roboport-equipment" end)
  return cache.roboport
end
local function robot_items()
  cache.robot = cache.robot or sorted_items(function(it) local q = it.place_result return q and q.type == "construction-robot" end)
  return cache.robot
end
local function thrown_items()
  if not cache.thrown then
    cache.thrown = {}
    for _, n in ipairs(H.items_of_type("capsule")) do if threat.capsule(n) then cache.thrown[#cache.thrown + 1] = n end end
  end
  return cache.thrown
end
-- What a capsule does a second when thrown at what stands in its area (hits only: the damage ones).
local function capsule_dps(cap)
  local sum = 0
  for _, h in ipairs(cap.info.hits) do sum = sum + h.amount * h.count end
  return sum * 60 / math.max(cap.cooldown, 1)
end

local function damage_only(cap) return #cap.info.hits > 0 and not cap.sticker and not cap.robots end

-- Whether the area gun it carries, with its ammo to hand, does more than its best damage capsule: from then on damage grenades are
-- not stocked, crafted or thrown (utility capsules are).
function M.better_area(e)
  local area = M.roles(e).area
  if not (area and area.ammo and e.get_item_count(area.ammo) + (function()
    local n, ammo, guns = 0, e.get_inventory(defines.inventory.character_ammo), e.get_inventory(defines.inventory.character_guns)
    for i = 1, #guns do if ammo[i].valid_for_read and ammo[i].name == area.ammo then n = n + ammo[i].count end end
    return n
  end)() > 0) then return false end
  local best = 0
  for _, name in ipairs(H.items_of_type("capsule")) do
    local cap = threat.capsule(name)
    local recipe = e.force.recipes[name]
    -- (Only what it has or could make now: a better grenade it can't get doesn't keep it from the launcher.)
    local at_hand = e.get_item_count(name) > 0 or (recipe and recipe.enabled and e.get_craftable_count(name) > 0)
    if cap and at_hand and damage_only(cap) then best = math.max(best, capsule_dps(cap)) end
  end
  return area.dps > best
end

-- The capsules worth stocking: all of them until a better area gun is at hand, then the utility ones.
local function usable_capsules(e)
  local out, better = {}, M.better_area(e)
  for _, n in ipairs(thrown_items()) do
    if not (better and damage_only(threat.capsule(n))) then out[#out + 1] = n end
  end
  return out
end

local function heal_names()
  if not cache.heal then
    cache.heal = {}
    for _, h in ipairs(threat.heal_items()) do cache.heal[#cache.heal + 1] = h.name end
  end
  return cache.heal
end

local function thrown_score(n, e)
  local t = threat.capsule(n)
  local sum = (t.robots and threat.robot_worth(t, e and threat.robot_context(e) or nil) or 0) + (t.sticker and 30 or 0)
  for _, h in ipairs(t.info.hits) do sum = sum + h.amount * h.count end
  for _, d in ipairs(t.info.dot) do sum = sum + d.amount * 5 end
  return sum
end

-- A gun's standing: its range, whether its best available ammo hits an area, and damage a second with that ammo.
-- `has(ammo name)`: whether that ammo can be had; default: held or makeable.
-- `count(ammo name)`: how many can be had (default: held, plus what is makeable now). A gun is only as good as the rounds it can
-- shoot: ammo with fewer than ENOUGH_ROUNDS behind it is passed over for one that has them, and a gun with none enough ranks after
-- the guns that do (`enough`).
local ENOUGH_ROUNDS = 30
local function gun_info(e, g, has, count)
  local ap = prototypes.item[g].attack_parameters
  local cats = H.categories_of(ap)
  local best, best_sum, best_rounds
  local function pick(name, sum, rounds, enough)
    -- (Ammo that has the rounds beats ammo that has not; then the damage.)
    local cur = best and best_rounds >= ENOUGH_ROUNDS
    if best and cur and not enough then return end
    if not best or (enough and not cur) or sum > best_sum or (sum == best_sum and H.ammo_rank(name) > H.ammo_rank(best)) then
      best, best_sum, best_rounds = name, sum, rounds
    end
  end
  -- The ammo the gun has loaded now: kept unless another is clearly better (15% more damage) - the loadout doesn't flip between two
  -- near ammos as stock counts change.
  local loaded
  do
    local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
    for i = 1, #guns do
      if guns[i].valid_for_read and guns[i].name == g and ammo[i].valid_for_read then loaded = ammo[i].name end
    end
  end
  local cands = {}
  for _, a in ipairs(H.ammo_names()) do
    local recipe = e.force.recipes[a.name]
    local ok
    if has then ok = has(a.name) else ok = e.get_item_count(a.name) > 0 or (recipe and recipe.enabled and e.get_craftable_count(a.name) > 0) end
    if cats[a.category] and ok then
      local sum = 0
      for _, amount in pairs(threat.ammo(a.name).damage) do sum = sum + amount end
      local n = count and count(a.name) or math.max(e.get_item_count(a.name), recipe and recipe.enabled and e.get_craftable_count(a.name) or 0)
      local okm, mag = pcall(function() return prototypes.item[a.name].magazine_size end)
      local rounds = n * (okm and mag or 1)
      cands[a.name] = {sum = sum, rounds = rounds}
      pick(a.name, sum, rounds, rounds >= ENOUGH_ROUNDS)
    end
  end
  local keep = loaded and cands[loaded]
  if keep and best ~= loaded and keep.rounds >= ENOUGH_ROUNDS and best_sum < keep.sum * 1.15 then
    best, best_sum, best_rounds = loaded, keep.sum, keep.rounds
  end
  -- A gun that can fire ammo that hits an area is the area gun, and its ammo is picked by what the blast does to a group (damage times
  -- how many stand inside it, a unit to every ~4 square tiles), not by what one hit does to one target: an explosive rocket over a
  -- plain one that hits harder alone.
  local area_best, area_value, area_rounds
  for _, a in ipairs(H.ammo_names()) do
    local recipe = e.force.recipes[a.name]
    local ok
    if has then ok = has(a.name) else ok = e.get_item_count(a.name) > 0 or (recipe and recipe.enabled and e.get_craftable_count(a.name) > 0) end
    local radius = ok and cats[a.category] and threat.blast(a.name) or 0
    -- (Chain lightning has no blast of its own to keep clear of - safe area: it counts a width of a few targets.)
    if ok and cats[a.category] and radius == 0 and threat.ammo(a.name).chain ~= nil then radius = 2.5 end
    if radius > 0 then
      local sum = 0
      for _, amount in pairs(threat.ammo(a.name).damage) do sum = sum + amount end
      local value = sum * math.max(1, math.min(8, math.pi * radius * radius / 4))
      local n = count and count(a.name) or math.max(e.get_item_count(a.name), recipe and recipe.enabled and e.get_craftable_count(a.name) or 0)
      local okm, mag = pcall(function() return prototypes.item[a.name].magazine_size end)
      local rounds = n * (okm and mag or 1)
      if not area_best or (rounds >= ENOUGH_ROUNDS and area_rounds < ENOUGH_ROUNDS) or (value > area_value and not (area_rounds >= ENOUGH_ROUNDS and rounds < ENOUGH_ROUNDS)) then
        area_best, area_value, area_rounds = a.name, value, rounds
      end
    end
  end
  if area_best then best, best_rounds = area_best, area_rounds end
  return {name = g, range = ap.range or 0, area = best and (threat.blast(best) > 0 or threat.ammo(best).chain ~= nil) or false, ammo = best,
    line = best and threat.ammo(best).line or false, enough = (best_rounds or 0) >= ENOUGH_ROUNDS,
    dps = (best_sum or 0) * (best and threat.shot_stats(e.force, ap, best).mult or 1) * (best and threat.shot_stats(e.force, ap, best).rate or 1)}
end

---------------------------------------------------------------------------
-- The priority enemy of the place being armed for: the toughest thing there (the most health). The loadout must hold a gun that can
-- kill it (a big unit with resistances that the guns for small ones barely scratch), read from the shot math.

local PRIORITY_TICKS = 20 * 3600

-- Remembers the toughest of `enemies` (threat.enemies entries) as the one this engineer arms against.
function M.note_priority(e, enemies)
  local top, hp
  for _, en in ipairs(enemies) do
    local proto = prototypes.entity[en.name]
    local ok, health = pcall(function() return proto.get_max_health() end)
    if ok and proto.type ~= "unit-spawner" and (not hp or health > hp) then top, hp = en.name, health end
  end
  storage.arm_priority = storage.arm_priority or {}
  storage.arm_priority[e.unit_number] = top and {name = top, tick = game.tick} or nil
end

local function priority_of(e)
  local t = storage.arm_priority and storage.arm_priority[e.unit_number]
  if t and game.tick - t.tick < PRIORITY_TICKS and prototypes.entity[t.name] then return prototypes.entity[t.name] end
end

-- What a gun firing `ammo` is worth against `proto`: a shot's damage after its resistances, capped at its health, times the shots a
-- second, plus damage over time.
local function value_vs(e, g, ammo, proto)
  local ap = prototypes.item[g].attack_parameters
  local st = threat.shot_stats(e.force, ap, ammo)
  local info = threat.ammo(ammo)
  local resist = threat.resistances(proto)
  return math.min(threat.per_shot(info, resist, st.mult), proto.get_max_health()) * st.rate + threat.over_time(info, resist, st.mult)
end

-- The three roles over the guns it has or could make (with `has(item)`: over what can be fetched): {short, long, area}, each a
-- gun_info or nil.
local function roles(e, has, count)
  local names = {}
  local seen = {}
  local function add(g) if g and not seen[g] then seen[g] = true; names[#names + 1] = g end end
  local guns = e.get_inventory(defines.inventory.character_guns)
  for i = 1, #guns do if guns[i].valid_for_read then add(guns[i].name) end end
  for _, g in ipairs(H.items_of_type("gun")) do
    local recipe = e.force.recipes[g]
    local ok
    if has then ok = has(g) else ok = e.get_main_inventory().get_item_count(g) > 0 or (recipe and recipe.enabled and e.get_craftable_count(g) > 0) end
    if ok then add(g) end
  end
  -- The loadout is the best SET of up to three guns for the threat, not three fixed ranges:
  --   general  - the gun for the bulk of what comes: sustained damage, weighed by its reach (short to mid range; a gun that covers short
  --              range better than another makes the other redundant);
  --   area     - the gun whose shot hits an area (explosive rockets, flame, chain lightning) for a dense group;
  --   priority - the gun that kills the big enemy of the place armed for (damage a shot after its resistances, against its health): the
  --              gun with the longest reach and the heaviest shot when no such enemy is known (a sniper rifle, a railgun).
  -- A third slot nobody needs stays empty, or holds a close-range backup that is clearly stronger up close than the general gun.
  local plains, area = {}, nil
  for _, g in ipairs(names) do
    local info = gun_info(e, g, has, count)
    if info.ammo then
      local st = threat.shot_stats(e.force, prototypes.item[g].attack_parameters, info.ammo)
      info.alpha, info.rate = threat.per_shot(threat.ammo(info.ammo), {}, st.mult), st.rate
      if info.area then
        if not area or (info.enough and not area.enough) or (info.enough == area.enough and info.dps > area.dps) then area = info end
      else
        plains[#plains + 1] = info
      end
    end
  end
  -- A heavy gun - a shot several times heavier than any other's, fired slower - is no gun for the bulk: it is the priority gun's.
  local heavy
  do
    local top, second_alpha, second_rate = nil, 0, 0
    for _, p in ipairs(plains) do
      if not top or p.alpha > top.alpha then
        if top then second_alpha, second_rate = math.max(second_alpha, top.alpha), math.max(second_rate, top.rate) end
        top = p
      else
        second_alpha, second_rate = math.max(second_alpha, p.alpha), math.max(second_rate, p.rate)
      end
    end
    if top and #plains >= 2 and top.alpha >= 3 * second_alpha and top.rate < second_rate then heavy = top end
  end
  local widest = 0
  for _, p in ipairs(plains) do if p ~= heavy then widest = math.max(widest, p.range) end end
  -- (A gun whose shot scatters pellets lands them all only up close: half its sum counts for the bulk of what comes.)
  local function coverage(p) return p.dps * (0.5 + 0.5 * p.range / math.max(widest, 1)) * (p.line and 0.5 or 1) end
  local general
  for _, p in ipairs(plains) do
    if p ~= heavy and (not general or (p.enough and not general.enough) or (p.enough == general.enough and coverage(p) > coverage(general))) then general = p end
  end
  if not general then general = heavy; heavy = nil end
  local notes = {}
  local priority, backup
  local proto = priority_of(e)
  if proto and general then
    local best
    for _, g in ipairs(names) do
     if not (area and area.name == g) then -- (A gun fills one slot: the area gun is not the priority one too.)
      local ap = prototypes.item[g].attack_parameters
      local cats = H.categories_of(ap)
      for _, a in ipairs(H.ammo_names()) do
        -- (Plain ammo: the area gun has its own slot.)
        if cats[a.category] and threat.blast(a.name) == 0 and threat.ammo(a.name).chain == nil then
          local recipe = e.force.recipes[a.name]
          local ok
          if has then ok = has(a.name) else ok = e.get_item_count(a.name) > 0 or (recipe and recipe.enabled and e.get_craftable_count(a.name) > 0) end
          if ok then
            local n = count and count(a.name) or e.get_item_count(a.name)
            local okm, mag = pcall(function() return prototypes.item[a.name].magazine_size end)
            local rounds = n * (okm and mag or 1)
            if rounds >= ENOUGH_ROUNDS then
              local v = value_vs(e, g, a.name, proto)
              if not best or v > best.value then best = {gun = g, ammo = a.name, value = v, rounds = rounds, ap = ap} end
            end
          end
        end
      end
     end
    end
    local have = value_vs(e, general.name, general.ammo, proto)
    if best and best.value > have * 1.5 then
      local info = {name = best.gun, range = best.ap.range or 0, ammo = best.ammo, enough = true, dps = best.value,
        area = threat.blast(best.ammo) > 0 or threat.ammo(best.ammo).chain ~= nil, line = threat.ammo(best.ammo).line or false,
        priority = proto.name}
      if info.area then area = info elseif info.name ~= general.name then priority = info end
    end
  elseif general then
    -- No big enemy known: the long-reach, heavy-shot gun, when it clearly out-reaches and out-hits the general one.
    for _, p in ipairs(plains) do
      if p ~= general and p.enough and p.range >= general.range * 1.3 and p.alpha >= general.alpha * 1.5 and (not priority or p.range > priority.range) then priority = p end
    end
    if not priority and heavy and heavy ~= general and heavy.enough and heavy.range >= general.range then priority = heavy end
  end
  -- (A gun that out-reaches the general one is its backup at range, and comes before one that out-hits it at shorter reach, up close: the
  -- sniper rifle a siege needs is never given up for a pistol. Its ammo need not be stocked yet - arm fetches it - only available.)
  local function is_reach(p) return p.range > general.range * 1.1 and p.dps >= general.dps * 0.2 end
  local function is_close(p) return p.enough and p.range < general.range and p.dps >= general.dps * 1.3 end
  for _, p in ipairs(plains) do
    if p ~= general and p ~= priority and not (priority and priority.name == p.name) and not (area and area.name == p.name) and is_reach(p)
        and (not backup or p.range > backup.range) then backup = p end
  end
  for _, p in ipairs(plains) do
    if p ~= general and p ~= priority and not (priority and priority.name == p.name) and not (area and area.name == p.name) and p ~= backup then
      if not backup and is_close(p) then backup = p
      else notes[#notes + 1] = p.name .. " left out: " .. general.name .. " covers its job (" .. math.floor(general.dps + 0.5) .. " against its " .. math.floor(p.dps + 0.5) .. " damage a second, reach " .. math.floor(general.range) .. " against " .. math.floor(p.range) .. ")" end
    end
  end
  return {general = general, area = area, priority = priority, backup = backup, notes = notes,
    short = general, long = priority or general}
end

-- One line for arm's reasoning: the toughest enemy where it is arming for and the gun in hand that hurts it most.
function M.priority_line(e, enemies, why_there)
  local top, hp
  for _, en in ipairs(enemies) do
    local proto = prototypes.entity[en.name]
    local ok, health = pcall(function() return proto.get_max_health() end)
    if ok and proto.type ~= "unit-spawner" and (not hp or health > hp) then top, hp = proto, health end
  end
  if not top then return nil end
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local best_gun, best_ammo, best_v
  for i = 1, #guns do
    if guns[i].valid_for_read and ammo[i].valid_for_read then
      local v = value_vs(e, guns[i].name, ammo[i].name, top)
      if not best_v or v > best_v then best_gun, best_ammo, best_v = guns[i].name, ammo[i].name, v end
    end
  end
  return "priority enemy " .. top.name .. " (" .. math.floor(hp) .. " health, from " .. (why_there or "the target") .. "): " ..
    (best_gun and (best_gun .. " with " .. best_ammo .. " does about " .. math.floor(best_v) .. " a second to it") or "no loaded gun to hurt it")
end

-- The role of what is in each gun slot, from the gun and the ammo loaded (never from a name).
local function slot_roles(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local list = {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local a = ammo[i]
      local ap = guns[i].prototype.attack_parameters
      local radius = a.valid_for_read and threat.blast(a.name) or 0
      local chained = a.valid_for_read and threat.ammo(a.name).chain ~= nil
      local info = gun_info(e, guns[i].name)
      list[#list + 1] = {slot = i, gun = guns[i].name, range = ap.range or 0, area = radius > 0 or chained or (not a.valid_for_read and info.area),
        ammo = a.valid_for_read and a.name or nil, count = a.valid_for_read and a.count or 0}
    end
  end
  local plain = {}
  local widest = 0
  for _, s in ipairs(list) do
    if not s.area then
      plain[#plain + 1] = s
      widest = math.max(widest, s.range)
      if s.ammo then
        local st = threat.shot_stats(e.force, prototypes.item[s.gun].attack_parameters, s.ammo)
        s.alpha = threat.per_shot(threat.ammo(s.ammo), {}, st.mult)
        s.dps = s.alpha * st.rate
      end
    end
  end
  -- (From what is loaded, never from a name: the gun for the bulk is the one with the most sustained damage weighed by reach; the priority one
  -- out-reaches it with a heavier shot; what is left is a backup for up close.)
  local general
  for _, s in ipairs(plain) do
    local v = (s.dps or 0) * (0.5 + 0.5 * s.range / math.max(widest, 1)) * ((s.ammo and threat.ammo(s.ammo).line) and 0.5 or 1)
    s.value = v
    if not general or v > general.value then general = s end
  end
  for _, s in ipairs(list) do
    if s.area then s.role = "area"
    elseif s == general then s.role = "general"
    elseif general and s.range >= general.range * 1.3 and (s.alpha or 0) >= (general.alpha or 0) * 1.5 then s.role = "priority"
    elseif general and s.range > general.range then s.role = "long-reach backup"
    else s.role = "close-range backup" end
  end
  return list
end
M.slot_roles = slot_roles
M.roles = roles

-- Which gun is in hand: the long-range one while the nearest enemy is beyond the short one's reach, the short one when they are
-- close (cornered), the area one only for a clump of them with nothing of ours in the blast. Never the area one near own buildings.
function M.select(rec)
  local e = rec.entity
  local list = slot_roles(e)
  if #list < 2 then return end
  local loaded = {}
  for _, s in ipairs(list) do if s.ammo then loaded[#loaded + 1] = s end end
  if #loaded == 0 then return end
  local widest = 0
  for _, s in ipairs(loaded) do if s.range > widest then widest = s.range end end
  local nearest, nd
  local near_count = 0
  for _, en in ipairs(e.surface.find_entities_filtered{position = e.position, radius = widest + 2, type = {"unit", "spider-unit", "segmented-unit"}}) do
    if en.force ~= e.force and e.force.is_enemy(en.force) then
      local d = util.distance(e.position, en.position)
      if not nd or d < nd then nearest, nd = en, d end
    end
  end
  local short, long, area
  for _, s in ipairs(loaded) do
    if s.area then if not area or s.range > area.range then area = s end
    else
      if not short or s.range < short.range then short = s end
      if not long or s.range > long.range then long = s end
    end
  end
  local pick_slot
  if nearest then
    for _, en in ipairs(e.surface.find_entities_filtered{position = nearest.position, radius = 6, type = {"unit", "spider-unit", "segmented-unit"}}) do
      if en.force ~= e.force and e.force.is_enemy(en.force) then near_count = near_count + 1 end
    end
    local blast = area and threat.blast(area.ammo) or 0
    if area and near_count >= 3 and nd <= area.range and (blast == 0 or (nd > blast + H.BLAST_MARGIN and H.own_near(e, nearest.position, blast + H.BLAST_MARGIN) == nil
      and H.own_near(e, e.position, blast + H.BLAST_MARGIN) == nil)) then
      pick_slot = area
    else
      -- The priority target and the gun for it (M.engage); the old short/long rule when there is none.
      local eng = M.engage(rec)
      if eng then
        for _, s in ipairs(loaded) do if s.slot == eng.slot then pick_slot = s end end
      end
      if not pick_slot then
        if short and long and nd <= short.range then pick_slot = short else pick_slot = long or short end
      end
    end
  end
  -- Pellets would go through something of ours on the way: the other gun instead (the guard holds fire with no other).
  if pick_slot and nearest and engineer.shoot_guard and not engineer.shoot_guard(rec, pick_slot.ammo, nearest.position) then
    for _, s in ipairs(loaded) do
      if s ~= pick_slot and not s.area and engineer.shoot_guard(rec, s.ammo, nearest.position) then pick_slot = s break end
    end
  end
  local current = e.selected_gun_index or 1
  -- No enemy near: whatever is in hand stays, unless it is an area gun with something of ours in its blast.
  if not pick_slot then
    for _, s in ipairs(list) do
      if s.slot == current and s.area and s.ammo and H.own_near(e, e.position, threat.blast(s.ammo) + H.BLAST_MARGIN) then pick_slot = long or short end
    end
  end
  if pick_slot and pick_slot.slot ~= current then e.selected_gun_index = pick_slot.slot end
end
engineer.select_gun = M.select

---------------------------------------------------------------------------
-- Target priority and the gun per target (what the engineer shoots first, and with which gun).
--
-- Each hostile mobile thing within reach of a loaded gun is scored by what it is to the engineer: what it deals a second to the armor
-- worn, plus a share of its health (a thing that takes long to kill), over how soon it is on the engineer. The biggest score is the
-- priority target. For a target every non-area gun is worth min(damage of a shot after the target's resistances, the health it has)
-- times the shots a second: a slow heavy shot is wasted on a small unit (the overkill) and is the gun for a big one; few rounds left
-- are kept for the priority target. The area gun is left to M.select's clump rule. The pick is kept unless another is clearly
-- better, so it doesn't flip from tick to tick.
local KEEP = 1.3        -- a new target or gun must be this much better than the one held
local KEEP_TICKS = 45   -- held at least this long

local function armor_resistances(e)
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  return armor.valid_for_read and threat.resistances(armor.prototype) or {}
end

-- {slot, target} for the moment, or nil when nothing is in reach of a loaded gun.
function M.engage(rec)
  local e = rec.entity
  local list = slot_roles(e)
  local guns = {}
  local widest = 0
  for _, s in ipairs(list) do
    if s.ammo and not s.area then
      local ap = prototypes.item[s.gun].attack_parameters
      s.stats = threat.shot_stats(e.force, ap, s.ammo)
      s.info = threat.ammo(s.ammo)
      guns[#guns + 1] = s
      widest = math.max(widest, s.range)
    end
  end
  if #guns == 0 then return nil end
  local resist = armor_resistances(e)
  local best, best_score
  local scored = {}
  for _, en in ipairs(e.surface.find_entities_filtered{position = e.position, radius = widest, type = {"unit", "spider-unit", "segmented-unit"}}) do
    if en.force ~= e.force and e.force.is_enemy(en.force) then
      local d = util.distance(e.position, en.position)
      local proto = en.prototype
      local ok, ap = pcall(function() return proto.attack_parameters end)
      local reach = ok and ap and ap.range or 1
      local speed = math.max(proto.speed or 0.2, 0.02)
      local seconds = math.max(d - reach, 0) / speed / 60
      local score = (threat.dps_of(proto, resist) + 0.05 * en.health) / (1 + seconds / 4)
      scored[#scored + 1] = {en = en, score = score, d = d}
      if not best_score or score > best_score then best, best_score = en, score end
    end
  end
  if not best then return nil end
  -- (Holding the target it had unless the other is clearly worse for it.)
  local held = rec.engage
  local target = best
  if held and held.target and held.target.valid and game.tick - held.tick < KEEP_TICKS then
    for _, sc in ipairs(scored) do
      if sc.en == held.target and sc.score * KEEP >= best_score then target = held.target end
    end
  end
  local tresist = threat.resistances(target.prototype)
  local hp = target.health
  local d = util.distance(e.position, target.position)
  local pick, pick_value
  for _, s in ipairs(guns) do
    if s.range >= d then
      local per = threat.per_shot(s.info, tresist, s.stats.mult)
      local value = math.min(per, hp) * s.stats.rate + threat.over_time(s.info, tresist, s.stats.mult)
      -- (Rounds left: a gun nearly out is the priority target's, and loses the rest.)
      local rounds = s.count * (prototypes.item[s.ammo].magazine_size or 1)
      if rounds < 10 and target ~= best then value = value * rounds / 10 end
      if not pick_value or value > pick_value then pick, pick_value = s, value end
    end
  end
  if not pick then return nil end
  local current = held and held.slot
  if held and held.slot ~= pick.slot and game.tick - held.tick < KEEP_TICKS then
    for _, s in ipairs(guns) do
      if s.slot == held.slot and s.range >= d then
        local per = threat.per_shot(s.info, tresist, s.stats.mult)
        local value = math.min(per, hp) * s.stats.rate + threat.over_time(s.info, tresist, s.stats.mult)
        if value * KEEP >= pick_value then pick = s end
      end
    end
  end
  if not held or held.target ~= target or held.slot ~= pick.slot then
    rec.engage = {target = target, slot = pick.slot, tick = game.tick, gun = pick.gun, ammo = pick.ammo}
  end
  rec.engage.seen = game.tick
  return rec.engage
end


-- Guns into the slots for the roles that are missing and ammo into every slot (the best by damage; area ammo not near own buildings).
local function ammo_value(name, enemies)
  local info = threat.ammo(name)
  if #enemies > 0 then return threat.effective(info, enemies) end
  local sum = 0
  for _, amount in pairs(info.damage) do sum = sum + amount end
  return sum
end

local function fill_guns(rec, e, t)
  local enemies
  t = t or {ammo = 100}
  local main = e.get_main_inventory()
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local r = roles(e)
  local want = {}
  local function add(info) if info then for _, w in ipairs(want) do if w.name == info.name then return end end want[#want + 1] = info end end
  -- (A gun is kept and equipped in a role only with its ammo in hand (fetched by arm, held, or makeable now). A gun whose ammo stayed in a chest is left.)
  for _, info in ipairs({r.general or false, r.area or false, r.priority or false, r.backup or false}) do
    local recipe = info and e.force.recipes[info.ammo]
    if info and (e.get_item_count(info.ammo) > 0 or (recipe and recipe.enabled and e.get_craftable_count(info.ammo) > 0)) then add(info) end
  end
  -- A gun no role wants (the pistol, once a better one fills its role) goes back to the pack, its ammo with it, when something wanted is held
  -- (remembered in `displaced`: the arm job puts them in the kit chest).
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local keep = false
      for _, x in ipairs(want) do if x.name == guns[i].name then keep = true end end
      local waiting = false
      for _, x in ipairs(want) do
        local held = main.get_item_count(x.name) > 0
        local placed = false
        for j = 1, #guns do if guns[j].valid_for_read and guns[j].name == x.name then placed = true end end
        waiting = waiting or (held and not placed)
      end
      if not keep and waiting then
        local name = guns[i].name
        if ammo[i].valid_for_read then util.move_stack(ammo[i], main) end
        util.move_stack(guns[i], main)
        rec.defense.displaced = rec.defense.displaced or {}
        rec.defense.displaced[name] = (rec.defense.displaced[name] or 0) + 1
      end
    end
  end
  local crafted
  for _, w in ipairs(want) do
    local equipped = false
    for i = 1, #guns do if guns[i].valid_for_read and guns[i].name == w.name then equipped = true end end
    if not equipped then
      local stack = main.find_item_stack(w.name)
      if stack then
        -- A free slot, else the slot of a gun that isn't wanted.
        local slot
        for i = 1, #guns do if not guns[i].valid_for_read then slot = i break end end
        if not slot then
          for i = 1, #guns do
            local keep = false
            for _, x in ipairs(want) do if x.name == guns[i].name then keep = true end end
            if not keep then slot = i break end
          end
        end
        if slot then
          if guns[slot].valid_for_read then guns[slot].swap_stack(stack) else guns[slot].transfer_stack(stack, 1) end
        end
      elseif not crafted and e.crafting_queue_size == 0 and H.can_craft(e, w.name) and H.surplus_ok(rec, w.name) and H.craft(rec, w.name, 1, true) > 0 then
        crafted = w.name
      end
    end
  end
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local cats = H.categories_of(guns[i].prototype.attack_parameters)
      local slot = ammo[i]
      -- (Area ammo comes out with something of ours in its blast.)
      if slot.valid_for_read then
        local radius = threat.blast(slot.name)
        if radius > 0 and H.own_near(e, e.position, radius + H.BLAST_MARGIN) then util.move_stack(slot, main) end
      end
      local name = H.choose_ammo(e, main, cats, {}, e.position)
      if name and (not slot.valid_for_read or slot.name ~= name) then
        -- (The best held ammo by what it does to the enemies of the place armed for - the same choice arm makes, with the same keep-what-is-
        -- loaded rule, so the two never trade a gun's ammo back and forth.)
        enemies = enemies or threat.enemies(e.surface, e.force, defense.arm_target(rec), 150)
        local best, v = H.choose_ammo(e, main, cats, enemies, e.position)
        name = H.keep_loaded(slot, cats, best or name, v, enemies)
        if slot.valid_for_read and slot.name ~= name then util.move_stack(slot, main) end
      end
      if name and not slot.valid_for_read then
        local stack = main.find_item_stack(name)
        if stack then slot.transfer_stack(stack, math.min(stack.count, t.ammo)) end
      elseif name and slot.valid_for_read and slot.name == name and slot.count < t.ammo then
        local stack = main.find_item_stack(name)
        if stack then slot.transfer_stack(stack, math.min(stack.count, t.ammo - slot.count)) end
      end
    end
  end
  return crafted
end

M.fill_guns = fill_guns


-- Whether an item is combat kit (guns, ammo, armor, equipment, capsules, repair and healing items, turrets, walls, robots).
local function is_kit(name)
  local it = prototypes.item[name]
  if not it then return false end
  if it.type == "gun" or it.type == "ammo" or it.type == "armor" or it.type == "capsule" or it.type == "repair-tool" then return true end
  if it.place_as_equipment_result or threat.heal(name) > 0 then return true end
  local placed = it.place_result
  return placed ~= nil and (placed.type == "ammo-turret" or placed.type == "electric-turret" or placed.type == "wall" or placed.type == "gate"
    or placed.type == "construction-robot" or placed.type == "logistic-robot")
end
M.is_kit = is_kit

-- A chest the owner pinged and arm took its gear from, when no kit chest is remembered: it becomes the kit chest (the gear is kept there),
-- so after a respawn, with no ping this request, arm still finds it. Returns a sentence for the owner, or nil.
function M.remember_kit_chest(rec, wants)
  if memory.chest(rec, "kit") then return nil end
  local by, at, best, best_n = {}, {}, nil, 0
  for _, w in ipairs(wants) do by[w.unit] = (by[w.unit] or 0) + 1; at[w.unit] = {x = w.x, y = w.y} end
  for unit, n in pairs(by) do if n > best_n then best, best_n = unit, n end end
  local chest
  if best then
    for _, c in ipairs(rec.entity.surface.find_entities_filtered{position = at[best], radius = 0.6, type = containers.CHEST_TYPES}) do
      if c.unit_number == best then chest = c end
    end
  end
  if not (chest and chest.valid) then return nil end
  memory.designate(rec, chest, "kit")
  return "I took the gear from the chest at " .. serpent.line(util.pos(chest.position)) .. " and remembered it as my kit chest (tell me if it isn't)"
end

-- "Store what you don't need": everything in the pack that is combat gear it doesn't use now - spare guns, armor and grid equipment,
-- ammo no gun or turret it holds fires, capsules but the best kind, a remote with no equipment for it - goes into a chest in one job:
-- the owner's storage chest, else the chests at a ping (nearest), else the nearest container of its own. What is equipped, the kit's
-- stock (turrets, repair packs, healing, robots, walls, the best capsule, ammo its guns and turrets fire) and every item that is no
-- combat gear (materials goals and building need) stay. Said: what went where.
-- The gear in the pack the plan doesn't keep: guns, armor and grid equipment, ammo nothing it holds fires, remotes with no equipment for
-- them, capsules but the best kind. {item, count} each. What is equipped, the kit's stock and the materials aren't in it.
function M.surplus(rec)
  local e = rec.entity
  local main = e.get_main_inventory()
  -- The ammo categories something it holds fires.
  local fired = {}
  local guns = e.get_inventory(defines.inventory.character_guns)
  for i = 1, #guns do
    if guns[i].valid_for_read then for c in pairs(H.categories_of(guns[i].prototype.attack_parameters)) do fired[c] = true end end
  end
  for _, s in ipairs(main.get_contents()) do
    local placed = prototypes.item[s.name].place_result
    local okp, ap = pcall(function() return placed and placed.attack_parameters end)
    if placed and okp and ap and ap.ammo_categories then for c in pairs(H.categories_of(ap)) do fired[c] = true end end
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local grid = armor.valid_for_read and armor.grid
  local best_capsule, best_score = nil, -1
  for _, n in ipairs(usable_capsules(e)) do
    if e.get_item_count(n) > 0 and thrown_score(n, e) > best_score then best_capsule, best_score = n, thrown_score(n, e) end
  end
  local steps = {}
  for _, s in ipairs(main.get_contents()) do
    local it = prototypes.item[s.name]
    local drop = false
    if it.type == "gun" or it.type == "armor" then drop = true
    elseif it.place_as_equipment_result then drop = true
    elseif it.type == "ammo" then
      local okc, cat = pcall(function() return it.ammo_category and it.ammo_category.name end)
      drop = not (okc and cat and fired[cat])
    elseif it.type == "capsule" then
      local okc, ca = pcall(function() return it.capsule_action end)
      if okc and ca and ca.type == "equipment-remote" then
        local has = false
        for _, q in ipairs(grid and grid.equipment or {}) do if q.name == ca.equipment then has = true end end
        drop = not has
      else
        drop = s.name ~= best_capsule
      end
    end
    if drop then steps[#steps + 1] = {item = s.name, count = s.count} end
  end
  return steps
end

function M.stow(rec, args)
  local e = rec.entity
  local main = e.get_main_inventory()
  local chest, why
  local stor = memory.chest(rec, "storage")
  if stor and stor.valid then chest, why = stor, "your storage chest" end
  if not chest then
    local allowed = jobs.allowed_chests(rec)
    if allowed[1] then chest, why = allowed[1], "the chest you pointed at" end
  end
  if not chest then
    local near = e.surface.find_entities_filtered{position = e.position, radius = 40, force = e.force, type = containers.CHEST_TYPES}
    table.sort(near, function(a, b) return util.distance(a.position, e.position) < util.distance(b.position, e.position) end)
    if near[1] then chest, why = near[1], "the nearest chest of yours" end
  end
  if not chest then util.fail("No chest to store things in: none designated as storage, none pinged and none of yours within 40 tiles") end
  local steps = {}
  for _, s in ipairs(M.surplus(rec)) do
    if #steps < 20 then steps[#steps + 1] = {action = "insert", item = s.item, count = s.count, x = chest.position.x, y = chest.position.y, tag = "stow", group = #steps + 1} end
  end
  if #steps == 0 then return {stowed = {}, note = "Nothing in the pack is gear I don't need: what is equipped, the kit's stock and the materials stay."} end
  local started = jobs.start(rec, "steps", {steps = steps, tolerant = true, describe = "storing what I don't need in " .. why .. " at " .. serpent.line(util.pos(chest.position))})
  started.into = why
  started.items = #steps
  started.note = "job_done says what went in. What is equipped, the kit's stock and materials stay on me."
  return started
end

local function memory_of() return memory end
function M.kit_chest(rec) return memory.chest(rec, "kit") end

-- Before combat: the building items carried (anything placeable that isn't kit) go into the `build` chest the engineer remembers, so
-- the pack has room for the kit. {item, count, x, y} steps; nothing without such a chest.
function M.swap_steps(rec)
  local mem = memory_of()
  local chest = mem and mem.chest(rec, "build")
  if not chest then return {} end
  local steps = {}
  for _, s in ipairs(rec.entity.get_main_inventory().get_contents()) do
    local it = prototypes.item[s.name]
    if it.place_result and not is_kit(s.name) and H.quality_name(s.quality) == "normal" then
      steps[#steps + 1] = {action = "insert", item = s.name, count = s.count, x = chest.position.x, y = chest.position.y, tag = "swap"}
    end
  end
  return steps
end

-- After combat, once it is quiet and the engineer idle: the kit carried and not worn goes back into the `kit` chest and the building
-- items it put away come out again.
local function swap_back(rec, e)
  local d = rec.defense
  local swapped = d.swapped
  if not swapped or game.tick - swapped.tick < 1800 then return false end
  if rec.job or rec.starter or rec.held_order or e.vehicle then return false end
  if #defense.hostile_near(e, 45) > 0 then return false end
  local mem = memory_of()
  local build, kit = mem and mem.chest(rec, "build"), mem and mem.chest(rec, "kit")
  d.swapped = nil
  local steps = {}
  if kit then
    for _, s in ipairs(e.get_main_inventory().get_contents()) do
      if is_kit(s.name) and H.quality_name(s.quality) == "normal" then
        steps[#steps + 1] = {action = "insert", item = s.name, count = s.count, x = kit.position.x, y = kit.position.y, tag = "swap"}
      end
    end
  end
  if build then
    for item, n in pairs(swapped.items) do
      steps[#steps + 1] = {action = "take", item = item, count = n, x = build.position.x, y = build.position.y, tag = "swap"}
    end
  end
  if #steps == 0 then return false end
  table.sort(steps, function(a, b) if a.action ~= b.action then return a.action == "insert" end return a.item < b.item end)
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "kit", describe = "putting the kit away and taking the building items back"})
  return true
end

-- The chests arm may take from: the remembered kit chests first (the gear is kept there, wherever they are), then jobs.allowed_chests (the
-- owner's role chests and every container within a few tiles of a spot pinged in this request: the several chests at one ping all count).
local function chests_near(rec)
  local out, seen = {}, {}
  local function add(c)
    if c and c.valid and c.unit_number and not seen[c.unit_number] then seen[c.unit_number] = true; out[#out + 1] = c end
  end
  local mem = memory_of()
  for _, c in ipairs(mem and mem.chests(rec, "kit") or {}) do add(c) end
  for _, c in ipairs(jobs.allowed_chests(rec)) do add(c) end
  return out
end

-- What `arm` takes from the chests for its loadout: {item, count, x, y, unit} per chest, in walking order. The best armor, the
-- equipment its grid plan wants, a gun and a couple of stacks of ammo per role, and the kit's stock (turrets, ammo, repairs...).
-- `more`: {turrets, turret_ammo} a job wants beyond the standing stock (`clear`).
function M.fetch_plan(rec, more)
  local e = rec.entity
  local main = e.get_main_inventory()
  local chests = chests_near(rec)
  local total = {}
  for _, c in ipairs(chests) do
    for _, s in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do
      if H.quality_name(s.quality) == "normal" then total[s.name] = (total[s.name] or 0) + s.count end
    end
  end
  if not next(total) then return {} end
  local function stock(name) return total[name] or 0 end
  local function has(name) return e.get_item_count(name) > 0 or stock(name) > 0 end
  local want, order = {}, {}
  -- (What fits in the pack: its empty slots, less a few kept free, each item taking the slots its count needs; the first things asked for
  -- - armor, grid, guns - get the room, a long list of supplies for a job gets what is left.)
  local free = 0
  for i = 1, #main do if not main[i].valid_for_read then free = free + 1 end end
  local slots_left, slots_of = math.max(free - 4, 0), {}
  local function need(name, count)
    count = math.min(count, stock(name))
    local stack = math.max(prototypes.item[name].stack_size or 1, 1)
    local slots = math.ceil(math.max(count, 0) / stack)
    local extra = slots - (slots_of[name] or 0)
    if extra > slots_left then
      count = ((slots_of[name] or 0) + slots_left) * stack
      slots = (slots_of[name] or 0) + slots_left
      extra = slots_left
    end
    if count <= (want[name] or 0) then return end
    slots_left, slots_of[name] = slots_left - math.max(extra, 0), math.max(slots, slots_of[name] or 0)
    if not want[name] then order[#order + 1] = name end
    want[name] = count
  end

  -- Armor, then what its grid should hold.
  -- Armed for where the enemies are, not where it stands: the enemy-side ping of this request, the nest it is sent to... (defense.arm_target).
  local at = defense.arm_target(rec)
  local seen = threat.enemies(e.surface, e.force, at, 150)
  M.note_priority(e, seen)
  -- (A nest there: turrets and their ammo come along, what the clear that will follow needs.)
  if not more and #e.surface.find_entities_filtered{position = at, radius = 60, type = enemies.BASE_TYPES, force = "enemy", limit = 1} > 0 then
    more = {turrets = 12, turret_ammo = 10, sizer = defense.job_sizer and defense.job_sizer(rec, at) or nil}
  end
  local sizer = more and more.sizer
  local sized = {}   -- what was fetched for the job, and why (reported)
  -- (The guns' ammo first: it gets the room in the pack before the grid's equipment and the supplies do.)
  -- A gun of each role and its ammo.
  local r = roles(e, has, function(n) return e.get_item_count(n) + stock(n) end)
  for _, info in ipairs({r.general or false, r.area or false, r.priority or false, r.backup or false}) do
    if info then
      if e.get_item_count(info.name) == 0 then need(info.name, 1) end
      need(info.ammo, 2 * prototypes.item[info.ammo].stack_size - e.get_item_count(info.ammo))
      -- A job's gun ammo covers the enemies' health (after what they resist) with a margin, not two stacks: said below.
      if sizer and not info.area and (info == r.general or info == r.priority) then
        local items, seconds = sizer.gun(info.name, info.ammo)
        if items and items > e.get_item_count(info.ammo) then
          local before = want[info.ammo] or 0
          need(info.ammo, items - e.get_item_count(info.ammo))
          if (want[info.ammo] or 0) > before then
            sized[#sized + 1] = info.ammo .. " x" .. want[info.ammo] .. " for the " .. info.name .. ": " .. math.floor(sizer.health) ..
              " health of nests, worms and what they send takes about " .. math.floor(seconds) .. " s of fire, " .. items .. " magazines with margin"
          end
        end
      end
    end
  end

  local incoming = threat.incoming(seen)
  local worn = e.get_inventory(defines.inventory.character_armor)[1]
  local armor = worn.valid_for_read and worn.name or nil
  local best = armor and H.armor_value(armor, incoming) or -1
  for _, a in ipairs(H.items_of_type("armor")) do
    if has(a) and H.armor_value(a, incoming) > best then armor, best = a, H.armor_value(a, incoming) end
  end
  if armor and e.get_item_count(armor) == 0 then need(armor, 1) end
  local grid = armor and prototypes.item[armor].equipment_grid
  local roboport = false
  if grid then
    local width, height = grid.width, grid.height
    local fixed, pool, within = {}, {}, {}
    if worn.valid_for_read and worn.grid then
      if worn.name == armor then width, height = worn.grid.width, worn.grid.height end
      for _, q in ipairs(worn.grid.equipment) do
        if not H.KINDS[q.type] then
          if worn.name == armor then fixed[#fixed + 1] = q end
        else
          local item = q.prototype.take_result and q.prototype.take_result.name or q.name
          within[item] = (within[item] or 0) + 1
          H.pool_add(pool, item, H.quality_name(q.quality), 1)
        end
      end
    end
    for _, s in ipairs(main.get_contents()) do H.pool_add(pool, s.name, H.quality_name(s.quality), s.count) end
    for name, n in pairs(total) do H.pool_add(pool, name, "normal", n) end
    local used = {}
    local robots = H.robots_in(main)
    for _, name in ipairs(robot_items()) do robots = robots + stock(name) end
    local fuel_held = {get_contents = function() return {} end}
    local function can_burn(categories)
      for name, n in pairs(total) do
        local it = prototypes.item[name]
        local ok, cats = pcall(function() return it.fuel_categories end)
        local burns = false
        for k, v in pairs(ok and cats or {}) do burns = burns or categories[type(k) == "string" and k or v] == true end
        if n > 0 and burns and (it.fuel_value or 0) > 0 then return name end
      end
      return H.fuel_for(main, categories)
    end
    local function remote_ok(name) local r = H.remote_for(name) return r ~= nil and has(r) end
    for _, p in ipairs(H.plan_grid(width, height, grid.equipment_categories, fixed, pool, robots, function(c) return can_burn(c) ~= nil end, remote_ok)) do
      used[p.c.item] = (used[p.c.item] or 0) + 1
      -- (An on-demand weapon needs its remote in the pack.)
      local remote = H.remote_for(p.c.eq)
      if remote and e.get_item_count(remote) == 0 then need(remote, 1) end
      if p.c.fuel then
        local fuel = can_burn(p.c.fuel)
        if fuel and e.get_item_count(fuel) < 20 then need(fuel, 20 - e.get_item_count(fuel)) end
      end
      roboport = roboport or p.c.kind == "roboport"
    end
    local names = {}
    for name in pairs(used) do names[#names + 1] = name end
    table.sort(names)
    for _, name in ipairs(names) do need(name, used[name] - (within[name] or 0) - main.get_item_count(name)) end
  end

  -- The kit's stock.
  local t = M.targets(rec)
  if more then t.turrets, t.turret_ammo = more.turrets, more.turret_ammo end
  local function top(names, score, target)
    local pick_name, key
    for _, n in ipairs(names) do
      local k = has(n) and (score and score(n) or 0)
      if k and (not key or k > key) then pick_name, key = n, k end
    end
    if pick_name then need(pick_name, target - e.get_item_count(pick_name)) end
    return pick_name
  end
  -- The turrets first: a job's size is theirs (how many, the rounds each takes, the damage they will take: what repair packs are for).
  -- (Weighed against the enemies of the job when there is one - the nests' worms and units - not against what is near the engineer.)
  local turret = H.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) + stock(n) end, e, sizer and at or nil, sizer and sizer.expect or nil)
  local turret_ammo
  local size
  if turret and has(turret) then
    local cats = H.categories_of(prototypes.item[turret].place_result.attack_parameters)
    turret_ammo = H.choose_ammo(e, {get_item_count = function(n) return e.get_item_count(n) + stock(n) end}, cats, {}, e.position)
    size = sizer and turret_ammo and sizer.turrets(prototypes.item[turret].place_result, turret_ammo) or nil
    if size then
      t.turrets, t.turret_ammo = size.turrets, size.each
      sized[#sized + 1] = turret .. " x" .. size.turrets .. " with " .. turret_ammo .. " x" .. size.each .. " each: the waves of " .. sizer.units ..
        " units and " .. math.floor(sizer.health) .. " health in " .. sizer.groups .. " group(s), rounds with margin"
    end
    need(turret, t.turrets - e.get_item_count(turret))
    if turret_ammo and (more or not want[turret_ammo]) then need(turret_ammo, t.turrets * t.turret_ammo - e.get_item_count(turret_ammo)) end
  end
  local pack = top(H.items_of_type("repair-tool"), function(n) return prototypes.item[n].speed or 0 end, t.packs)
  if sizer and pack then
    local packs = sizer.packs(pack, size and size.turrets or t.turrets, size and size.damage or 0)
    if packs > t.packs then
      local before = want[pack] or 0
      need(pack, packs - e.get_item_count(pack))
      if (want[pack] or 0) > before then sized[#sized + 1] = pack .. " x" .. want[pack] .. ": " .. packs .. " for " .. (size and size.turrets or t.turrets) .. " turrets and the damage they are expected to take" end
    end
  end
  top(heal_names(), function(n) return threat.heal(n) end, t.heals)
  local capsule = top(usable_capsules(e), function(n) return thrown_score(n, e) end, t.capsules)
  if sizer and capsule and sizer.capsules > t.capsules then
    local before = want[capsule] or 0
    need(capsule, sizer.capsules - e.get_item_count(capsule))
    if (want[capsule] or 0) > before then sized[#sized + 1] = capsule .. " x" .. want[capsule] .. ": about one for every 3 of the " .. sizer.units .. " units" end
  end
  if roboport then
    local robot = top(robot_items(), nil, t.robots)
    if sizer and robot and sizer.robots > t.robots then
      local before = want[robot] or 0
      need(robot, sizer.robots - e.get_item_count(robot))
      if (want[robot] or 0) > before then sized[#sized + 1] = robot .. " x" .. want[robot] .. ": to repair what the fight breaks" end
    end
  end

  local out = {}
  for _, c in ipairs(chests) do
    for _, name in ipairs(order) do
      local n = math.min(want[name], c.get_item_count({name = name, quality = "normal"}))
      if n > 0 then
        out[#out + 1] = {item = name, count = n, x = c.position.x, y = c.position.y, unit = c.unit_number}
        want[name] = want[name] - n
      end
    end
  end
  out.sized = #sized > 0 and sized or nil
  return out
end

-- The raw materials an emergency craft needs: the leaves (items nothing in hand can make) of the recipes of the turret, its
-- ammo, a repair pack and a wall, times `crafts`. Walked through enabled hand recipes, deepest 6.
local function leaves(e, items, crafts)
  local out = {}
  local function expand(name, qty, depth)
    local recipe = e.force.recipes[name]
    if recipe and recipe.enabled and depth < 6 and util.crafted_by(recipe, e.prototype.crafting_categories) then
      local per = 1
      for _, p in ipairs(recipe.products) do if p.name == name then per = p.amount or p.amount_max or 1 end end
      local n = math.ceil(qty / per)
      for _, ing in ipairs(recipe.ingredients) do
        if ing.type == "item" then expand(ing.name, ing.amount * n, depth + 1) end
      end
    else
      out[name] = (out[name] or 0) + qty
    end
  end
  for _, name in ipairs(items) do expand(name, crafts, 0) end
  return out
end

-- The kit as it stands against its targets: one entry per thing, what is held, the target, and where it can come from.
local function inventory(rec, e)
  local t = M.targets(rec)
  local main = e.get_main_inventory()
  local k = {t = t}
  local function entry(name, want) return {item = name, have = name and e.get_item_count(name) or 0, want = want} end
  k.packs = entry(pick(e, H.items_of_type("repair-tool"), function(n) return prototypes.item[n].speed or 0 end), t.packs)
  k.heals = entry(pick(e, heal_names(), function(n) return threat.heal(n) end), t.heals)
  k.capsules = entry(pick(e, usable_capsules(e), function(n) return thrown_score(n, e) end), t.capsules)
  k.turret = entry(H.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) end, e), t.turrets)
  k.roboport = entry(pick(e, roboport_items()), 1)
  -- Where lightning strikes, a couple of rods to put up beside itself (storm.lua).
  k.rods = entry(storm.stormy(e.surface) and pick(e, storm.rod_items()) or nil, 2)
  k.robots = entry(pick(e, robot_items()), t.robots)
  -- A roboport worn already needs no more.
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local worn_port = false
  if armor.valid_for_read and armor.grid then
    for _, q in ipairs(armor.grid.equipment) do if q.type == "roboport-equipment" then worn_port = true end end
  end
  k.worn_roboport = worn_port
  if worn_port then k.roboport.have = 1 end
  if not worn_port and k.roboport.have == 0 then k.robots.want = 0 end
  -- Ammo for the turrets it carries: the best ammo of the turret's category.
  local turret_proto = k.turret.item and prototypes.item[k.turret.item].place_result
  local cats = turret_proto and H.categories_of(turret_proto.attack_parameters) or {}
  local ammo_name = H.choose_ammo(e, main, cats, {}, e.position) or H.craftable_ammo(e, cats) -- (held, else what can be made now)
  if not ammo_name then
    for _, a in ipairs(H.ammo_names()) do
      local recipe = e.force.recipes[a.name]
      if cats[a.category] and recipe and recipe.enabled and (not ammo_name or H.ammo_rank(a.name) > H.ammo_rank(ammo_name)) then ammo_name = a.name end
    end
  end
  k.turret_ammo = entry(ammo_name, (k.turret.item and t.turrets or 0) * t.turret_ammo)
  -- Everything held beyond what the gun itself is to carry: crafted magazines go straight into a character's ammo slot, so
  -- counting the pack alone saw none and crafted until the plates were gone.
  if ammo_name then
    local have = e.get_item_count(ammo_name)
    local slots = e.get_inventory(defines.inventory.character_ammo)
    for i = 1, #slots do
      if slots[i].valid_for_read and slots[i].name == ammo_name then have = have - math.min(slots[i].count, t.ammo) end
    end
    k.turret_ammo.have = math.max(have, 0)
  end
  local wall = H.item_for(e.force, "wall", function(n) return e.get_item_count(n) end, e)
  local kit_items = {}
  for _, n in ipairs({k.turret.item, ammo_name, k.packs.item, wall}) do if n then kit_items[#kit_items + 1] = n end end
  k.leaves = {}
  for name, qty in pairs(leaves(e, kit_items, t.crafts)) do
    -- (Items a recipe takes that aren't plain stock: leave those that can't be taken from a chest or made, like fluids, out.)
    if prototypes.item[name] then k.leaves[#k.leaves + 1] = {item = name, have = e.get_item_count(name), want = qty} end
  end
  table.sort(k.leaves, function(a, b) return a.item < b.item end)
  return k
end

local function deficits(k)
  local out = {}
  for _, key in ipairs({"rods", "packs", "turret", "heals", "roboport", "robots", "capsules", "turret_ammo"}) do
    local x = k[key]
    if x.item and x.have < x.want then out[#out + 1] = {key = key, item = x.item, have = x.have, want = x.want} end
  end
  return out
end

-- The state of the kit for status and observe: guns by slot and role, the stock against its target, what is missing and what
-- isn't to be had yet.
function M.summary(rec)
  local e = rec.entity
  if not (e and e.valid) then return nil end
  local k = inventory(rec, e)
  local guns = {}
  for _, s in ipairs(slot_roles(e)) do
    guns[#guns + 1] = {slot = s.slot, gun = s.gun, role = s.role, ammo = s.ammo and (s.ammo .. " x" .. s.count) or "no ammo loaded"}
  end
  local function text(x) return x.item and (x.item .. " " .. x.have .. "/" .. x.want) or nil end
  local stock, not_yet = {}, {}
  for _, pair in ipairs({{"repair packs", k.packs}, {"healing", k.heals}, {"grenades", k.capsules}, {"turrets", k.turret}, {"turret ammo", k.turret_ammo},
    {"construction robots", k.robots}, {"lightning rods", k.rods}}) do
    if pair[2].item then
      if pair[2].want > 0 then stock[#stock + 1] = pair[1] .. ": " .. text(pair[2]) end
    elseif pair[1] ~= "lightning rods" or storm.stormy(e.surface) then
      not_yet[#not_yet + 1] = pair[1]
    end
  end
  local port = k.worn_roboport and "personal roboport worn" or (k.roboport.item and (k.roboport.item .. " in the pack, not fitted") or nil)
  if not port then not_yet[#not_yet + 1] = "personal roboport" end
  local mats = {}
  for _, l in ipairs(k.leaves) do mats[#mats + 1] = l.item .. " " .. l.have .. "/" .. l.want end
  local missing = {}
  for _, d in ipairs(deficits(k)) do missing[#missing + 1] = d.item .. " " .. d.have .. "/" .. d.want end
  for _, l in ipairs(k.leaves) do if l.have < l.want then missing[#missing + 1] = l.item .. " " .. l.have .. "/" .. l.want .. " (raw material)" end end
  return {guns = #guns > 0 and guns or nil, stock = stock, roboport = port, materials = #mats > 0 and mats or nil,
    missing = #missing > 0 and missing or nil, not_yet_available = #not_yet > 0 and not_yet or nil,
    healing = rec.healed and {item = rec.healed.item, restored = rec.healed.amount, seconds_ago = math.floor((game.tick - rec.healed.tick) / 60)} or nil,
    by = "carried and crafted by hand from spare materials; nothing here is automatic production"}
end

-- Takes a missing raw material from the engineer's own chests (steps: take), quietly.
local function restock_from_chests(rec, e, k)
  local steps = {}
  for _, l in ipairs(k.leaves) do
    local need = l.want - l.have
    if need > 0 then
      for _, c in ipairs(H.owned(rec, {container = true})) do
        local n = c.get_item_count(l.item)
        if n > 0 and need > 0 then
          local take = math.min(n, need)
          steps[#steps + 1] = {action = "take", item = l.item, count = take, x = c.position.x, y = c.position.y, tag = "kit", group = #steps + 1}
          need = need - take
        end
      end
    end
  end
  if #steps == 0 then return false end
  while #steps > 6 do table.remove(steps) end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "kit", describe = "restocking my kit from my chests"})
  return true
end

-- One pass while idle: armor, grid, slot guns and ammo (defense.arm, from spare materials), the role guns, then the stock, taking
-- raw materials from chests first and crafting one missing thing from spare materials.
function M.tick(rec, e)
  local d = rec.defense or {}
  rec.defense = d
  if d.kit_on == false then return end
  if swap_back(rec, e) then return end
  -- On once there is something to defend with (a turret item held or its recipe enabled), or once the engineer was told to defend or
  -- was attacked (defense.lua turns it on); before that the early game is left alone.
  if d.kit_on == nil then
    local has = H.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) end, e)
    if not has then return end
  end
  if rec.job or rec.starter or rec.held_order or rec.crafting or e.crafting_queue_size > 0 or e.vehicle then return end
  if game.tick < (d.kit_next or 0) then return end
  d.kit_next = game.tick + PERIOD
  local t = M.targets(rec)
  defense.arm(rec, {surplus = true, quiet = true})
  fill_guns(rec, e, t)
  local k = inventory(rec, e)
  if restock_from_chests(rec, e, k) then return end
  for _, def in ipairs(deficits(k)) do
    local name = def.item
    local recipe = e.force.recipes[name]
    -- (A roboport item is fitted by arm's grid pass; robots are made only with a roboport worn or held.)
    if recipe and recipe.enabled and H.can_craft(e, name) and H.surplus_ok(rec, name) then
      -- (A few at a time: a long queue would keep the kit, and the engineer's hands, busy for minutes.)
      local n = math.max(1, math.min(def.want - def.have, e.get_craftable_count(name) - 1, 5))
      if H.craft(rec, name, n, true) > 0 then return end
    end
  end
end

-- The standing kit is on for every engineer once a turret can be had (`kit_on = false` in rec.defense turns it off); a call to the defense
-- tools or an attack turns it on whatever the research.
function M.enable(rec)
  rec.defense = rec.defense or {}
  rec.defense.kit_on = true
end

-- One line for observe: the guns by role, and what the kit lacks.
function M.line(rec)
  local s = M.summary(rec)
  if not s then return nil end
  local guns = {}
  for _, g in ipairs(s.guns or {}) do guns[#guns + 1] = g.gun .. " (" .. g.role .. ", " .. g.ammo .. ")" end
  return {guns = #guns > 0 and guns or nil, missing = s.missing, not_yet_available = s.not_yet_available}
end

defense.kit = M
return M
