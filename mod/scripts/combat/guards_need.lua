-- Guards, the number: the raid to expect at a place and the turrets for it. Facts in, numbers out, nothing changed. (Measured over eight
-- long runs: the raid is the larger of the largest counted there and 1.75 times what the nests the cloud reaches can send; a turret for
-- nine small biters holds it.)
local sorted = require("scripts.core.sorted")
local threat = require("scripts.knowledge.threat")
local gunproto = require("scripts.core.gun_proto")
local turret_need = require("scripts.combat.turret_need")
local M = {}

local NESTS_SHARE = 1.75 -- the one number fitted

-- The raid where `raid` ({n, kinds}) is the largest counted and the nests send `nests` of `unit`, `most` at once at the most: its size
-- and kind (the nests' kind; with none, the strongest counted).
function M.wave(raid, nests, unit, most)
  local n = math.min(math.max(raid and raid.n or 0, math.ceil(NESTS_SHARE * nests)), most)
  if not unit then
    local hp
    for _, name in ipairs(raid and raid.kinds and sorted.keys(raid.kinds) or {}) do
      local proto = prototypes.entity[name]
      local health = proto and proto.get_max_health()
      if health and (not hp or health > hp) then unit, hp = name, health end
    end
  end
  return n, unit
end

-- The turrets (`turret` prototype with `ammo`) that hold `wave` of `unit`, two at least, and the magazines each is filled to, ten at least;
-- nil when the ammo does them no harm.
function M.turrets(e, wave, unit, turret, ammo)
  local proto = unit and prototypes.entity[unit]
  local ap = gunproto.attack(turret)
  if not (proto and wave > 0 and ap and ammo) then return 2, 10 end
  local got = turret_need.need(e, {}, {{proto = proto, n = wave}}, turret, ammo, threat.shot_stats(e.force, ap, ammo, turret.name))
  if not got then return nil end
  return got.n, math.max(math.ceil(got.magazines / got.n), 10)
end

return M
