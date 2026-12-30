-- The match on foot: whether the engineer comes through `units` (nothing spawns more) with the guns, armor and health it has,
-- and the sums it stands on. It reads, and changes nothing. A sally, a hunt and an order ask "apart" (the units of a whole radius
-- don't come at once: crowd by crowd); what is already coming at it is asked "together".
local words = require("scripts.words.init")
local arms = require("scripts.knowledge.arms")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")
local threat = require("scripts.knowledge.threat")

local healing, shield_of = threat.healing, threat.shield_of
local MARGIN = 1.25           -- on the damage counted, and on the turrets the estimate asks for
local PUDDLE = 1.5            -- on spit damage to someone on the move: its puddles and stickers slow them down (a crude allowance)

local function damage_per_second(proto, resist, moving)
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  if not (ok and ap) then return 0 end
  -- (`moving`: what it costs someone who has to run through it: a spit's puddles and stickers slow them down, a crude allowance.)
  return threat.unit_dps(proto, resist) * (moving and ap.type == "stream" and PUDDLE or 1)
end
-- What a fight on foot costs, of `resisted` damage (after the armor) and `raw` (before it): a shield takes the damage before the armor's
-- resistances do, so what it absorbs counts unresisted. The total, and the shield's part of it: only the rest is judged against health
-- (a shield is there to be spent; wearing one never makes a fight look worse).
local function foot_cost(shield, resisted, raw)
  local absorbed = math.min(shield, raw)
  return absorbed + resisted * (raw > 0 and (raw - absorbed) / raw or 0), absorbed
end
-- Seconds one gun takes for all of `list` (ammo's damage after resistances, at `per_second` shots, damage times `mult`), the
-- damage a second they deal to a body with `resist` and what their deaths do to one right by them; or nil and the enemy the
-- ammo can't hurt.
local function fight(list, ammo, per_second, mult, resist, moving)
  local info, seconds, incoming, blasts = threat.ammo(ammo), 0, 0, 0
  for _, f in ipairs(list) do
    local theirs = threat.resistances(f.proto)
    -- (What it heals back while shot at comes off.)
    local dps = threat.per_shot(info, theirs, mult) * per_second + threat.over_time(info, theirs, mult) - (f.proto.healing_per_tick or 0) * 60
    if dps < 0.5 * per_second then return nil, f.proto.name end
    seconds = seconds + (f.health or f.n * f.proto.get_max_health()) / dps
    incoming = incoming + f.n * damage_per_second(f.proto, resist, moving)
    -- (Only what bites is right by it when it dies.)
    local ok, ap = pcall(function() return gunproto.attack(f.proto) end)
    if f.proto.type == "unit" and ok and ap and ap.range < 4 then
      local death = threat.death(f.proto)
      if death.radius >= ap.range then
        blasts = blasts + f.n * (threat.per_shot(death, resist) + threat.over_time(death, resist))
      end
    end
  end
  return seconds, incoming, blasts
end
local function past(gun, slot, stats)
  return "the " .. slot.name .. " of the " .. gun.name .. " flies past anything nearer than " .. math.floor(stats.dead) .. " tiles: no gun against what bites"
end

-- The sum `meets` stands on: the enemies as they come. The gun kills them one after another, whole shots, what bites before what spits
-- and what stands last; each one alive past its arrival hurts until it dies. Its numbers were held against thousands of fights played.
local PER_SHELL = 3   -- kills a shell makes at most: at 4, a yes was to a fight it died in
local STAYED = 0.5    -- of what a spit's puddles add to someone who stays in them: with all of it, won fights were refused and no death avoided
local SHARE = 0.45    -- of health, shield and healing that a "yes" may expect to lose: at 0.50, a yes was to a fight it died in
local BITES_AT = 8    -- tiles: about where what comes to bite is hit, for the pellets that land

-- One kind of enemy against one gun: what it does a second, when it gets to the engineer and what killing one takes. nil: the gun
-- can't hurt it.
local function against(proto, gun)
  local info, rate = gun.info, gun.rate
  local theirs = threat.resistances(proto)
  local ok, ap = pcall(gunproto.attack, proto)
  local range = ok and ap and ap.range or 0
  -- (A worm or a turret stands. A spider-unit says no speed: it is taken to be there at once.)
  local speed = proto.type == "unit" and proto.speed * 60 or proto.type == "spider-unit" and math.huge or 0
  local melee = range < 4 and speed > 0
  local shot = threat.per_shot(info, theirs, gun.mult) * threat.landed(info, range < 4 and BITES_AT or math.min(range, gun.reach))
  -- (What it heals back while shot at comes off.)
  local per_second = shot * rate + threat.over_time(info, theirs, gun.mult) - (proto.healing_per_tick or 0) * 60
  if per_second < 0.5 * rate then return nil end
  local k = {range = range, speed = speed, melee = melee, shot = shot, stretch = math.max(1, shot * rate / per_second), death = 0}
  local stream = ok and ap and ap.type == "stream"
  local stand = threat.unit_dps(proto, gun.resist, true)
  if speed == 0 then k.dps = stand * (stream and STAYED or 1)
  else
    local hits = threat.unit_dps(proto, gun.resist)
    k.dps = stream and hits + (stand - hits) * STAYED or hits
  end
  -- (Only what bites is right by it when it dies.)
  if proto.type == "unit" and range < 4 then
    local death = threat.death(proto)
    if death.radius >= range then k.death = threat.per_shot(death, gun.resist) + threat.over_time(death, gun.resist) end
  end
  return k
end
-- The damage it expects to take meeting `units` (read once for all guns: name, prototype, health, distance) with `gun`, and the seconds it shoots; math.huge: one that bites is inside the dead
-- zone of its rounds before it is down. nil and the enemy's name: the gun can't hurt it.
local function expected(e, gun, units)
  local kinds, line = {}, {}
  -- (On foot to what stands: its own pace.)
  local pace = math.max(e.character_running_speed * 60, 1)
  for i, u in ipairs(units) do
    local k = kinds[u.name]
    if k == nil then
      k = against(u.proto, gun) or false
      kinds[u.name] = k
    end
    if not k then return nil, u.name end
    local d = u.d
    -- (No run-in counted past the gun's reach: a fight planned from afar begins when they come into it.)
    local from = math.min(d, gun.reach)
    local arrives = k.speed > 0 and math.max(0, from - k.range - 0.5) / k.speed or 0
    local kill = math.ceil(u.health / math.max(k.shot, 1e-3)) / gun.rate
    if gun.pellets and k.shot >= u.health then kill = math.max(u.health / k.shot, 1 / PER_SHELL) / gun.rate end
    line[i] = {k = k, d = d, at = arrives, kill = kill * k.stretch,
      -- (The gun takes the nearest: what comes to bite is shot before what spits from its range, what stands last.)
      order = k.speed == 0 and 1e9 or (k.melee and 0 or 1e6) + arrives,
      lost = gun.dead and k.melee and math.max(0, from - gun.dead) / k.speed or nil}
  end
  table.sort(line, function(a, b) return a.order < b.order end)
  local t, total = 0, 0
  for _, u in ipairs(line) do
    local k = u.k
    t = t + u.kill
    if u.lost and t > u.lost then return math.huge, t end
    if k.speed == 0 then
      -- (Walked into from its range to the gun's, then shot from there; its range is from its edge, three tiles more.)
      local walk = math.max(0, k.range - gun.reach + 1) / pace
      total = total + k.dps * (walk + (k.range + 3 >= math.min(u.d, gun.reach - 1) and u.kill or 0))
    else total = total + k.dps * math.max(0, t - u.at) end
    total = total + k.death / 2
  end
  return total, t
end
-- Whether the engineer on foot comes through meeting `units` (nothing spawns more): nil when it does, else why not and the share of
-- its health, shield and healing it expects to lose (over 1: a sure death; math.huge: it can't be told, or can't be done with what it
-- has). The guns it has loaded against their resistances, what they do to its armor while they live.
local function outmatched(rec, units)
  local e = rec.entity
  if #units == 0 or e.vehicle then return nil end
  -- (What it can't tell the harm of, it doesn't come through. Each enemy read once, whatever the guns: every read asks the game.)
  local seen, list, at = {}, {}, e.position
  for i, u in ipairs(units) do
    local name, p = u.name, u.position
    local proto = seen[name]
    if not proto then
      proto = u.prototype
      seen[name] = proto
      local unread = threat.bite(proto).unread
      if unread then return words.say({code = "harm_unread", unit = name, because = unread}), math.huge end
    end
    list[i] = {name = name, proto = proto, health = u.health, d = geometry.distance(at, p)}
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local shield = shield_of(e)
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local why, short, risk = "no loaded gun against them", nil, math.huge
  for i = 1, #guns do
    local gun, slot = guns[i], slots[i]
    if gun.valid_for_read and slot.valid_for_read and threat.blast(slot.name) == 0 then
      local ap = gunproto.attack(gun.prototype)
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local info = threat.ammo(slot.name)
      local cost, seconds = expected(e, {info = info, rate = stats.rate, mult = stats.mult, dead = stats.dead, resist = resist,
        reach = arms.range_with(ap, slot.name), pellets = threat.pellets(info)}, list)
      -- (A reason with no figure doesn't stand over one the player may insist on.)
      if not cost then
        if risk == math.huge then why = seconds .. " resists " .. slot.name end
      elseif cost == math.huge then
        if risk == math.huge then why = past(gun, slot, stats) end
      else
        local budget = e.health + shield + healing(e, seconds)
        local size = math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        local rounds = e.get_item_count(slot.name) * size
        local needed = math.ceil(threat.rounds_for(slot.name, seconds * stats.rate * 1.5))
        local survives = cost <= SHARE * budget
        if survives and rounds >= needed then return nil end
        -- (Counted in rounds, said in magazines.)
        local ammo = "not the rounds for them: " .. e.get_item_count(slot.name) .. " magazines of " .. slot.name .. " and about " ..
          math.ceil(needed / size) .. " needed"
        if survives then short = ammo
        else
          local share = rounds < needed and math.huge or cost / budget
          if share <= risk then
            risk = share
            why = "about " .. math.floor(cost) .. " damage against " .. math.floor(budget) .. " health, shield and healing with " ..
              gun.name .. " and " .. slot.name .. (rounds < needed and ("; and " .. ammo) or "")
          end
        end
      end
    end
  end
  if short then return short, math.huge end
  return why, risk
end
-- Tiles round the first unit of a crowd within which the others are met with it. Chosen from hunts played, not read from the game: with
-- 30 or less, some it said yes to were sure deaths (they see 30 tiles).
local TOGETHER = 35
-- Whether the engineer comes through each crowd in `units`, met one at a time (the units of a whole radius don't come at once):
-- nil when it does, else why not, the worst crowd and its share.
local function outmatched_crowd(rec, units)
  local taken, why, crowd, risk, at = {}, nil, nil, -1, {}
  for i, u in ipairs(units) do at[i] = u.position end
  for i, u in ipairs(units) do
    if not taken[i] then
      local one, p = {u}, at[i]
      for j = i + 1, #units do
        if not taken[j] then
          local q = at[j]
          if (p.x - q.x) ^ 2 + (p.y - q.y) ^ 2 <= TOGETHER ^ 2 then
            taken[j] = true
            one[#one + 1] = units[j]
          end
        end
      end
      local no, share = outmatched(rec, one)
      if no and share > risk then why, crowd, risk = no, one, share end
      if risk == math.huge then break end
    end
  end
  return why, crowd, why and risk
end
-- Whether it comes through `units`, `how`: "together", all at once, or "apart", one crowd at a time. true; or false, why not, the
-- units that are too much and the share of its health, shield and healing it expects to lose (see `outmatched`).
local function meets(rec, units, how)
  local why, crowd, risk
  if how == "apart" then why, crowd, risk = outmatched_crowd(rec, units)
  else
    why, risk = outmatched(rec, units)
    crowd = units
  end
  if why then return false, why, crowd, risk end
  return true
end

return {MARGIN = MARGIN, damage_per_second = damage_per_second, fight = fight, foot_cost = foot_cost, meets = meets, past = past}
