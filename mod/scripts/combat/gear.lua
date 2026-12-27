-- GEAR: which guns the engineer carries, in which role, with which rounds and how many.
local handcraft = require("scripts.core.handcraft")
local enemies = require("scripts.core.enemies")
local gunproto = require("scripts.core.gun_proto")
local arms = require("scripts.knowledge.arms")
local threat = require("scripts.knowledge.threat")

local M = {}

-- How wide `name` hits, 0 for one target. (Chain lightning has no blast of its own to keep clear of - safe area: it counts a width of a
-- few targets.)
local function area_radius(name)
  local radius = threat.blast(name)
  if radius == 0 and threat.ammo(name).chain ~= nil then radius = 2.5 end
  return radius
end
-- A gun's standing: its range, whether its best available ammo hits an area, and damage a second with that ammo.
-- `has(ammo name)`: whether that ammo can be had; default: held or makeable.
-- `count(ammo name)`: how many can be had (default: held, plus what is makeable now). A gun is only as good as the rounds it can
-- shoot: ammo with fewer than ENOUGH_ROUNDS behind it is passed over for one that has them, and a gun with none enough ranks after
-- the guns that do (`enough`).
local ENOUGH_ROUNDS = 30
local function gun_info(e, g, has, count)
  local ap = gunproto.attack(prototypes.item[g])
  local cats = arms.categories(ap)
  -- (Whether an ammo can be had at all, and how many rounds there are of it.)
  local function can_have(name)
    if has then return has(name) end
    return e.get_item_count(name) > 0 or handcraft.count(e, name) > 0
  end
  local function rounds_of(name)
    local n = count and count(name) or math.max(e.get_item_count(name), handcraft.count(e, name))
    local okm, mag = pcall(function() return prototypes.item[name].magazine_size end)
    return n * (okm and mag or 1)
  end
  local avail = function(name) return can_have(name) and 1 or 0 end
  -- (Ammo that has the rounds beats ammo that has not; then the damage.)
  local tier = function(name) return rounds_of(name) >= ENOUGH_ROUNDS and 1 or 0 end
  -- The ammo the gun has loaded now: kept unless another is clearly better (15% more damage: arms.pick's rule, the one arm and the fill
  -- use too) - the loadout doesn't flip between two near ammos as stock counts change.
  local loaded
  do
    local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
    for i = 1, #guns do
      if guns[i].valid_for_read and guns[i].name == g and ammo[i].valid_for_read then loaded = ammo[i].name end
    end
  end
  local best = arms.pick{cats = cats, count = avail, tier = tier, loaded = loaded, keep_held = true}
  -- A gun that can fire ammo that hits an area is the area gun, and its ammo is picked by what the blast does to a group (damage times
  -- how many stand inside it, a unit to every ~4 square tiles), not by what one hit does to one target: an explosive rocket over a
  -- plain one that hits harder alone.
  local area_best = arms.pick{cats = cats, count = avail, tier = tier, filter = function(name) return area_radius(name) > 0 end,
    score = function(name) return arms.rank(name) * math.max(1, math.min(8, math.pi * area_radius(name) ^ 2 / 4)) end}
  if area_best then best = area_best end
  local best_rounds = best and rounds_of(best) or 0
  return {name = g, range = arms.range_with(ap, best), area = best and (threat.blast(best) > 0 or threat.ammo(best).chain ~= nil) or false, ammo = best,
    line = best and threat.ammo(best).line or false, enough = best_rounds >= ENOUGH_ROUNDS,
    dps = best and arms.gun_value(e.force, g, nil, best) or 0}
end

-- What a gun or a turret is fed with and how much, {{ammo, count}}: `first` as far as `count(name)` has it, then the next best its
-- categories take, until there are `want` in all. The one answer to what is fetched and what of it is kept: a few of the best never stand
-- in for plenty of the good. `ctx`: what arms.pick weighs them by, and what it may take (`filter`).
local function feed(ctx, first, want, count)
  local out, taken, name, of = {}, {}, first, {}
  for k, v in pairs(ctx) do of[k] = v end
  of.count, of.filter = count, function(a) return not taken[a] and (not ctx.filter or ctx.filter(a)) end
  while name and want > 0 do
    local n = math.min(count(name), want)
    if n > 0 then out[#out + 1] = {ammo = name, count = n} end
    taken[name], want = true, want - n
    name = arms.pick(of)
  end
  return out
end
-- The gun of a role (`info`): two stacks of its ammo, never fewer than the rounds that count as enough (a stack of railgun ammo is 10);
-- `least`: more than that, for a job. `count`: what there is to take it from (nil: what it holds).
function M.feed_gun(e, info, count, least)
  local item = prototypes.item[info.ammo]
  local want = math.max(2 * item.stack_size, math.ceil(ENOUGH_ROUNDS / math.max(item.magazine_size or 1, 1)), least or 0)
  -- (The area gun's is made up with area ammo alone: a plain rocket is no next best for a group.)
  local hits_an_area = info.area and function(name) return area_radius(name) > 0 end or nil
  return feed({cats = arms.categories(gunproto.attack(prototypes.item[info.name])), filter = hits_an_area}, info.ammo, want,
    count or function(n) return e.get_item_count(n) end)
end
-- Turrets (entity prototype `proto`) with `want` rounds between them: `first` is the ammo picked for them, against `against` (nil: nobody).
function M.feed_turrets(e, proto, first, want, count, against)
  local ap = gunproto.attack(proto)
  return feed({cats = arms.categories(ap), force = e.force, ap = ap, turret = proto.name, enemies = against or {}, e = e, at = e.position},
    first, want, count or function(n) return e.get_item_count(n) end)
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
  return arms.gun_value(e.force, g, {threat.entry(proto, 1, enemies.max_health(proto, e.surface))}, ammo)
end
-- The keys of what `roles` chooses, in the order the slots and the fetch take them.
M.ROLE_KEYS = {"general", "area", "priority", "backup", "spare"}
-- The roles over the guns it has or could make (with `has(item)`: over what can be fetched): a gun_info or nil for each of M.ROLE_KEYS.
local function choose_roles(e, has, count)
  local names = {}
  local seen = {}
  local function add(g) if g and not seen[g] then seen[g] = true; names[#names + 1] = g end end
  local guns = e.get_inventory(defines.inventory.character_guns)
  for i = 1, #guns do if guns[i].valid_for_read and not guns[i].prototype.hidden then add(guns[i].name) end end
  for _, g in ipairs(arms.hand_guns()) do
    local ok
    if has then ok = has(g) else ok = e.get_main_inventory().get_item_count(g) > 0 or handcraft.count(e, g) > 0 end
    if ok then add(g) end
  end
  -- The loadout is the best SET of up to three guns for the threat, not three fixed ranges:
  --   general  - the gun for the bulk of what comes: sustained damage, weighed by its reach (short to mid range; a gun that covers short
  --              range better than another makes the other redundant);
  --   area     - the gun whose shot hits an area (explosive rockets, flame, chain lightning) for a dense group;
  --   priority - the gun that kills the big enemy of the place armed for (damage a shot after its resistances, against its health): the
  --              gun with the longest reach and the heaviest shot when no such enemy is known (a sniper rifle, a railgun).
  --   backup   - a gun that out-reaches the general one, else one clearly stronger up close;
  --   spare    - a slot still empty: the best other gun at hand, of another kind.
  local plains, area = {}, nil
  for _, g in ipairs(names) do
    local info = gun_info(e, g, has, count)
    if info.ammo then
      local st = threat.shot_stats(e.force, gunproto.attack(prototypes.item[g]), info.ammo)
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
      local ap = gunproto.attack(prototypes.item[g])
      -- (Plain ammo: the area gun has its own slot. At least ENOUGH_ROUNDS behind it.)
      local function rounds(name)
        local ok
        if has then ok = has(name) else ok = e.get_item_count(name) > 0 or handcraft.count(e, name) > 0 end
        if not ok then return 0 end
        local n = count and count(name) or e.get_item_count(name)
        local okm, mag = pcall(function() return prototypes.item[name].magazine_size end)
        return n * (okm and mag or 1)
      end
      local name, v, r = arms.pick{cats = arms.categories(ap), count = rounds, least = ENOUGH_ROUNDS,
        filter = function(n) return threat.blast(n) == 0 and threat.ammo(n).chain == nil end,
        score = function(n) return value_vs(e, g, n, proto) end}
      if name and (not best or v > best.value) then best = {gun = g, ammo = name, value = v, rounds = r, ap = ap} end
     end
    end
    local have = value_vs(e, general.name, general.ammo, proto)
    if best and best.value > have * 1.5 then
      local info = {name = best.gun, range = arms.range_with(best.ap, best.ammo), ammo = best.ammo, enough = true, dps = best.value,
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
  -- (Only where a slot is left for it: a fourth gun was fetched and taken back at every arming.)
  local taken, open = {}, #guns
  for _, p in ipairs({general or false, area or false, priority or false}) do
    if p and not taken[p.name] then taken[p.name], open = true, open - 1 end
  end
  for _, p in ipairs(open > 0 and plains or {}) do
    if p ~= general and p ~= priority and not (priority and priority.name == p.name) and not (area and area.name == p.name) and is_reach(p)
        and (not backup or p.range > backup.range) then backup = p end
  end
  for _, p in ipairs(open > 0 and plains or {}) do
    if p ~= general and p ~= priority and not (priority and priority.name == p.name) and not (area and area.name == p.name) and p ~= backup then
      if not backup and is_close(p) then backup = p end
    end
  end
  -- A slot still empty takes the best other gun at hand with enough ammo, of another kind than the ones chosen (no ammo in common): a player
  -- doesn't leave a slot empty with a loaded gun in the chest. Never one that would have to be made for it.
  local chosen, kinds, filled = {}, {}, 0
  for _, p in ipairs({general or false, area or false, priority or false, backup or false}) do
    if p and not chosen[p.name] then
      chosen[p.name], filled = true, filled + 1
      for c in pairs(arms.categories(gunproto.attack(prototypes.item[p.name]))) do kinds[c] = true end
    end
  end
  local spare
  if filled < #guns then
    for _, p in ipairs(plains) do
      local at_hand = not chosen[p.name] and p.enough and (has and has(p.name) or e.get_item_count(p.name) > 0)
      if at_hand then
        for c in pairs(arms.categories(gunproto.attack(prototypes.item[p.name]))) do at_hand = at_hand and not kinds[c] end
      end
      if at_hand and (not spare or coverage(p) > coverage(spare)) then spare = p end
    end
  end
  for _, p in ipairs(plains) do
    if not chosen[p.name] and p ~= spare then
      notes[#notes + 1] = p.name .. " left out: " .. (open <= 0 and (is_reach(p) or is_close(p)) and "the gun slots are taken"
        or (general.name .. " covers its job (" .. math.floor(general.dps + 0.5) .. " against its " .. math.floor(p.dps + 0.5) .. " damage a second, reach " .. math.floor(general.range) .. " against " .. math.floor(p.range) .. ")"))
    end
  end
  -- Every gun weighed and what it came to (the arm says it: why a gun in a chest wasn't taken is read from here, not guessed).
  local considered = {}
  local function weighed(p, why) considered[#considered + 1] = {gun = p.name, ammo = p.ammo, dps = math.floor(p.dps + 0.5), range = p.range, enough = p.enough, kept = why} end
  for _, p in ipairs(plains) do
    local why = (p == general and "general") or (priority and p.name == priority.name and "priority") or (backup and p.name == backup.name and "backup")
      or (p == spare and "spare") or "left out"
    weighed(p, why)
  end
  if area then weighed(area, "area") end
  table.sort(considered, function(a, b) if a.dps ~= b.dps then return a.dps > b.dps end return a.gun < b.gun end)
  return {general = general, area = area, priority = priority, backup = backup, spare = spare, notes = notes, considered = considered,
    short = general, long = priority or general}
end
function M.roles(e, has, count) return handcraft.look(e, choose_roles, e, has, count) end
-- Whether what the gun `g` would be fed with, of what it holds or can make, hits an area.
function M.hits_area(e, g) return gun_info(e, g).area end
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

return M
