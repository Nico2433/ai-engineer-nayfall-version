-- How many turrets a fight takes and how many magazines: one answer for the assault's plan, the siege's front and what the job's sizer
-- has fetched.
local clear_scan = require("scripts.combat.clear_scan")
local threat = require("scripts.knowledge.threat")
local fight, keeping_up, MARGIN = clear_scan.fight, clear_scan.keeping_up, clear_scan.MARGIN
local AMMO_MARGIN = 1.5   -- a spare half on the turrets' rounds
local PER_TURRET = 10     -- and no turret with fewer magazines
local SIEGE_FRONT = 3     -- turrets a siege's front has at least

-- `list`: the foes (clear_scan.foes) the turrets of prototype `proto` face at `group`, with `ammo` (`stats`: threat.shot_stats).
-- `siege` (seconds): turrets holding the nests' waves for that long, at least three, instead of killing what is there.
-- {n (not capped), magazines (all of them), seconds, incoming}, or nil and the name of what resists the ammo.
local function need(e, group, list, proto, ammo, stats, siege)
  local seconds, incoming, blasts = fight(list, ammo, stats.rate, stats.mult, threat.resistances(proto))
  if not seconds then return nil, incoming end
  local busy = keeping_up(e, group, ammo, stats.rate, stats.mult)
  local hp = proto.get_max_health()
  local n = math.max(math.ceil(math.sqrt(incoming * seconds / hp) * MARGIN), math.ceil(busy * 2) + 1, siege and SIEGE_FRONT or 2)
  -- (What bites them blows up against them: spread over the turrets, a row of them taking each blast.)
  if blasts / n * 3 > hp then n = math.ceil(blasts * 3 / hp) end
  -- (The turrets busy with what spawns don't shoot the rest: the fight lasts longer and takes their rounds too.)
  local firing
  if siege then firing = math.max(busy, 0.3) * siege
  else seconds = seconds * n / (n - busy); firing = seconds end
  local per = math.max(prototypes.item[ammo].magazine_size or 1, 1)
  return {n = n, magazines = math.max(math.ceil(firing * stats.rate * AMMO_MARGIN / per), n * PER_TURRET), seconds = seconds, incoming = incoming}
end
return {need = need, SIEGE_FRONT = SIEGE_FRONT}
