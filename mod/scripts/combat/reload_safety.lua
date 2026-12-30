-- Whether a walk to load a turret is one the engineer comes back from, asked before setting out and again under way; and where a
-- turret under attack is served from.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local threat = require("scripts.knowledge.threat")
local gunproto = require("scripts.core.gun_proto")
local defense_expect = require("scripts.combat.defense_expect")
local how_near = require("scripts.knowledge.calm")
local match = require("scripts.combat.match")
local M = {}

local CLEAR = 8 -- tiles beyond a unit's own range, for a spot a turret under attack is loaded from
local NEST = 16 -- tiles: no nearer a nest than this
local FARTHEST = 60 -- tiles: no enemy's range and CLEAR reach farther
local NEAR = how_near.turret

-- How far `foe`'s own attack reaches (0: none).
local function range_of(foe)
  local ok, ap = pcall(gunproto.attack, foe.prototype)
  return ok and ap and ap.range or 0, ok and ap ~= nil
end
-- Whether nothing hostile hits the straight way from `from` to `to`, its end included, from where it stands now: no gun
-- (knowledge/calm.may, a reload), and no unit within its range and CLEAR.
local function open_way(e, from, to)
  if not how_near.may(e, to, "reload", {path = {from, to}}).go then return false end
  local steps = math.max(1, math.ceil(util.distance(from, to) / 4))
  for i = 0, steps do
    local at = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
    for _, foe in ipairs(enemies.near(e.surface, e.force, at, FARTHEST)) do
      local range, attacks = range_of(foe)
      if enemies.is_roaming(foe.type) and attacks and util.distance(foe.position, at) <= range + CLEAR then return false end
    end
  end
  return true
end
-- Where a turret under attack is loaded from: within the hand's reach on its far side from the nearest enemy, out of every enemy's
-- reach and not up against a nest; nil: there is none now.
function M.far_side(e, t)
  local foe = enemies.nearest(e.surface, e.force, t.position, FARTHEST)
  if not foe then return nil end
  local dx, dy = t.position.x - foe.position.x, t.position.y - foe.position.y
  local d, back = math.max(math.sqrt(dx * dx + dy * dy), 0.1), e.reach_distance - 2 -- (a floor: one standing on its centre)
  local at = {x = t.position.x + dx / d * back, y = t.position.y + dy / d * back}
  if not enemies.any_near(e.surface, e.force, at, NEST, {"unit-spawner"}) and open_way(e, e.position, at) then return at end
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
-- A gun that covers the turret wants a safe side. Units are come through by the engineer's own guns (combat/match.lua) or by
-- the turrets once loaded; what can't be read of one is a no.
function M.ask(rec, e, t, ammo, turrets)
  local units, gun = {}, how_near.may(e, t.position, "reload").thing
  for _, foe in ipairs(enemies.near(e.surface, e.force, t.position, FARTHEST)) do
    local d = util.distance(foe.position, t.position)
    if enemies.is_roaming(foe.type) and d <= NEAR then units[#units + 1] = foe end
  end
  if gun then
    local from = M.far_side(e, t)
    if from then return true, from end
    return false, {code = "no_safe_side", gun = gun.name}
  end
  if #units == 0 then return true end
  for _, u in ipairs(units) do
    local unread = threat.bite(u.prototype).unread
    if unread then return false, {code = "harm_unread", unit = u.name, because = unread} end
  end
  if (not e.vehicle and match.meets(rec, units, "together")) or turrets_hold(e, t, ammo, units, turrets) then return true end
  return false, {code = "enemies_at_turret", n = #units, unit = units[1].name}
end

return M
