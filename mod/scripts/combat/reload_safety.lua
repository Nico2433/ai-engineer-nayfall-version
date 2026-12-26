-- Whether a walk to load a turret is one the engineer comes back from, asked before setting out and again under way; and where a
-- turret under attack is served from.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local threat = require("scripts.knowledge.threat")
local danger = require("scripts.knowledge.danger")
local gunproto = require("scripts.core.gun_proto")
local defense_expect = require("scripts.combat.defense_expect")
local defense = require("scripts.combat.defense_shared")
local M = {}

local CLEAR = 8 -- tiles beyond an enemy's own range, for a spot a turret under attack is loaded from
local FARTHEST = 60 -- tiles: no enemy's range and CLEAR reach farther
local NEAR = 35 -- tiles round a turret for the enemies at it, and the turrets that fight them with it

-- How far `foe`'s own attack reaches (0: none).
local function range_of(foe)
  local ok, ap = pcall(gunproto.attack, foe.prototype)
  return ok and ap and ap.range or 0, ok and ap ~= nil
end
-- Whether nothing hostile hits the straight way from `from` to `to`, its end included, from where it stands now.
local function open_way(e, from, to)
  local steps = math.max(1, math.ceil(util.distance(from, to) / 4))
  for i = 0, steps do
    local at = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
    for _, foe in ipairs(enemies.near(e.surface, e.force, at, FARTHEST)) do
      local range, attacks = range_of(foe)
      if attacks and util.distance(foe.position, at) <= range + CLEAR then return false end
    end
  end
  return true
end
-- Where a turret under attack is loaded from: within the hand's reach on its far side from the nearest enemy, out of every enemy's
-- own reach and not a spot the danger engine calls deadly; nil: there is none now.
function M.far_side(e, t)
  local foe = enemies.nearest(e.surface, e.force, t.position, FARTHEST)
  if not foe then return nil end
  local dx, dy = t.position.x - foe.position.x, t.position.y - foe.position.y
  local d, back = math.max(math.sqrt(dx * dx + dy * dy), 0.1), e.reach_distance - 2 -- (a floor: one standing on its centre)
  local at = {x = t.position.x + dx / d * back, y = t.position.y + dy / d * back}
  if danger.assess(e.surface, at, e.force).level ~= "deadly" and open_way(e, e.position, at) then return at end
end

-- What the engineer's best loaded gun adds against `enemies` (nothing with a blast: not fired among its own turrets).
local function own_dps(e, enemy_entries)
  local guns, slots, best = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo), 0
  for i = 1, #guns do
    if guns[i].valid_for_read and slots[i].valid_for_read and threat.blast(slots[i].name) == 0 then
      best = math.max(best, threat.value_vs(e.force, gunproto.attack(guns[i].prototype), slots[i].name, enemy_entries))
    end
  end
  return best
end
-- Whether the turrets of `turrets` round `t`, loaded with `ammo`, and the engineer's gun beside them kill `units` before a turret
-- falls (the sum fortify and the upgrade ask: defense_expect).
local function turrets_hold(e, t, ammo, units, turrets)
  if not ammo or t.type ~= "ammo-turret" then return false end
  local by, wave = {}, {entries = {}}
  for _, u in ipairs(units) do
    local entry = by[u.name]
    if not entry then
      entry = threat.entry(u.prototype, 0)
      by[u.name], wave.entries[#wave.entries + 1] = entry, entry
    end
    entry.weight = entry.weight + 1
  end
  local k = 0
  for _, other in ipairs(turrets) do
    if other.valid and other.type == "ammo-turret" and util.distance(other.position, t.position) <= NEAR then k = k + 1 end
  end
  local dps = threat.value_vs(e.force, gunproto.attack(t.prototype), ammo, wave.entries, t.name)
  return defense_expect.kill_time(wave, dps * k + own_dps(e, wave.entries), 1) <= defense_expect.wall_life(t.prototype, wave)
end

-- May the engineer walk to load `t` (with `ammo`)? true, and the spot to serve it from when it must be one; else false and why not.
-- A gun that covers the turret wants a safe side. Units are come through by the engineer's own guns (defense.comes_through) or by
-- the turrets once loaded; what can't be read of one is a no.
function M.ask(rec, e, t, ammo, turrets)
  local units, gun = {}, nil
  for _, foe in ipairs(enemies.near(e.surface, e.force, t.position, FARTHEST)) do
    local d = util.distance(foe.position, t.position)
    if enemies.is_roaming(foe.type) then
      if d <= NEAR then units[#units + 1] = foe end
    else
      local range, attacks = range_of(foe)
      if attacks and d <= range + CLEAR then gun = foe end
    end
  end
  if gun then
    local from = M.far_side(e, t)
    if from then return true, from end
    return false, "a " .. gun.name .. " reaches the turret and it has no safe side"
  end
  if #units == 0 then return true end
  for _, u in ipairs(units) do
    local unread = threat.bite(u.prototype).unread
    if unread then return false, "the harm of " .. u.name .. " can't be read: " .. unread end
  end
  if defense.comes_through(rec, units) or turrets_hold(e, t, ammo, units, turrets) then return true end
  return false, #units .. " enemies are at it (" .. units[1].name .. "), more than I, or the turrets once loaded, come through"
end

return M
