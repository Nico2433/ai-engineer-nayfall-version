-- The match on foot: whether the engineer comes through `units` (nothing spawns more) with the guns, armor and health it has,
-- and the sums it stands on. It reads, and changes nothing. A sally, a hunt and an order ask "apart" (the units of a whole radius
-- don't come at once: crowd by crowd); what is already coming at it is asked "together".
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
  -- (What it can't tell the harm of, it doesn't come through.)
  for _, f in ipairs(list) do
    local unread = threat.bite(f.proto).unread
    if unread then return "the harm of " .. f.proto.name .. " can't be read: " .. unread end
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local shield = shield_of(e)
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local why, short = "no loaded gun against them", nil
  for i = 1, #guns do
    local gun, slot = guns[i], slots[i]
    if gun.valid_for_read and slot.valid_for_read and threat.blast(slot.name) == 0 then
      local ap = gunproto.attack(gun.prototype)
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local seconds, incoming, blasts = fight(list, slot.name, rate, mult, resist, true)
      if stats.dead then why = past(gun, slot, stats)
      elseif seconds then
        local _, raw = fight(list, slot.name, rate, mult, {}, true)
        -- (No factor here: the 2.5 is the worms'. Measured on groups hunted in the open, this already overstates about threefold.)
        local cost, absorbed = foot_cost(shield, incoming * seconds / 2 + blasts / 2, raw * seconds / 2 + blasts / 2)
        local budget = e.health + shield + healing(e, seconds)
        local rounds = e.get_item_count(slot.name) * math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        local needed = math.ceil(threat.rounds_for(slot.name, seconds * rate * 1.5))
        local survives = (cost - absorbed) * MARGIN <= (budget - shield) * 0.6
        if survives and rounds >= needed then return nil end
        local damage = "about " .. math.floor(cost) .. " damage against " .. math.floor(budget) .. " health, shield and healing with " .. gun.name
        -- (Counted in rounds, said in magazines.)
        local size = math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        local ammo = "not the rounds for them: " .. e.get_item_count(slot.name) .. " magazines of " .. slot.name .. " and about " ..
          math.ceil(needed / size) .. " needed"
        if survives then short = ammo
        else why = damage .. (rounds < needed and ("; and " .. ammo) or "") end
      else why = incoming .. " resists " .. slot.name end
    end
  end
  return short or why
end
-- Tiles from one unit to the next within which they stand together and are met as one crowd. Chosen, not read from the game (a
-- unit's prototype has no call radius): a standing crowd's units are a few tiles apart, hunts were won against groups 15 and more apart.
local TOGETHER = 10
-- Whether the engineer comes through each crowd in `units`, met one at a time (the units of a whole radius don't come at once):
-- nil when it does, else why not and the crowd it is.
local function outmatched_crowd(rec, units)
  local cells, taken = {}, {}
  local function cell(x, y) return x .. "," .. y end
  for i, u in ipairs(units) do
    local k = cell(math.floor(u.position.x / TOGETHER), math.floor(u.position.y / TOGETHER))
    cells[k] = cells[k] or {}
    table.insert(cells[k], i)
  end
  for first, unit in ipairs(units) do
    if not taken[first] then
      taken[first] = true
      local crowd, at = {unit}, 1
      while crowd[at] do
        local p = crowd[at].position
        local x, y = math.floor(p.x / TOGETHER), math.floor(p.y / TOGETHER)
        for dx = -1, 1 do
          for dy = -1, 1 do
            for _, i in ipairs(cells[cell(x + dx, y + dy)] or {}) do
              local q = units[i].position
              if not taken[i] and (p.x - q.x) ^ 2 + (p.y - q.y) ^ 2 <= TOGETHER ^ 2 then
                taken[i] = true
                crowd[#crowd + 1] = units[i]
              end
            end
          end
        end
        at = at + 1
      end
      local why = outmatched(rec, crowd)
      if why then return why, crowd end
    end
  end
end
-- Whether it comes through `units`, `how`: "together", all at once, or "apart", one crowd at a time. true; or false, why not
-- and the units that are too much.
local function meets(rec, units, how)
  local why, crowd
  if how == "apart" then why, crowd = outmatched_crowd(rec, units)
  else why, crowd = outmatched(rec, units), units end
  if why then return false, why, crowd end
  return true
end

return {MARGIN = MARGIN, damage_per_second = damage_per_second, fight = fight, foot_cost = foot_cost, meets = meets, past = past}
