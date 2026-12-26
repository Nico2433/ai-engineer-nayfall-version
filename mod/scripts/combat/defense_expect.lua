-- Defense expect: what a fortification is for. The wave it has to answer (not only who stands near now: the largest of what is in sight,
-- the worst attack remembered, the nests just shelled, the nests round it), how long a wall tile lasts against its melee units, how long
-- the turrets need to kill it, and so how many layers of wall and how many turrets on the attacked side hold it. Prototypes only: no
-- names. (A part of scripts.combat.defense used by defense_fortify; arithmetic and one search, no placing.)
local util = require("scripts.core.util")
local threat = require("scripts.knowledge.threat")
local enemies_of = require("scripts.core.enemies")
local sorted = require("scripts.core.sorted")
local M = {}

M.RECALL_TICKS = 30 * 3600 -- an attack or a shelling counts for half an hour
local NEST_REACH, NEST_SHARE, NEST_CAP = 150, 0.25, 400 -- nests within this reach count a quarter of what they can send, up to the cap
M.FRONT = 3        -- melee units that can stand at one wall tile at once
M.MAX_LAYERS = 3

-- The kinds of the units within `radius` of `position`: {name = count}, to remember an attack by.
function M.kinds_near(surface, force, position, radius)
  local out = {}
  for _, u in ipairs(enemies_of.near(surface, force, position, radius, enemies_of.ROAMING_TYPES)) do out[u.name] = (out[u.name] or 0) + 1 end
  return out
end

-- The wave to expect at `center`: {n, entries (threat.entry per kind, weight = how many), biggest (the entry of the largest health),
-- text (where the number comes from), shelling (how many of them nests being shelled send: those keep sending while they stand)}. Never smaller than any of its sources.
function M.wave(rec, center, sendable, sendable_unit)
  local e = rec.entity
  local d = rec.defense or {}
  local evolution = game.forces.enemy.get_evolution_factor(e.surface)
  local by, seen_n = {}, 0
  local function mobile(name) local p = prototypes.entity[name] return p and enemies_of.is_roaming(p.type) and p or nil end
  for _, en in ipairs(threat.enemies(e.surface, e.force, center, threat.AROUND)) do
    if mobile(en.name) then by[en.name] = (by[en.name] or 0) + en.weight; seen_n = seen_n + en.weight end
  end
  local recalled, kinds, ago = 0, nil, nil
  local worst = d.worst
  if worst and game.tick - worst.tick < M.RECALL_TICKS then recalled, kinds, ago = worst.attackers or 0, worst.kinds, game.tick - worst.tick end
  local shelled = 0
  local sh = d.shelled
  if sh and game.tick - sh.tick < M.RECALL_TICKS and util.distance(sh, center) < 800 then shelled = math.min(sh.units or 0, NEST_CAP) end
  local ahead = math.min(sendable or 0, NEST_CAP) -- (what the nests a gun to be fortified will fire at can send)
  local nearby, nearest_unit = 0, nil
  for _, s in ipairs(enemies_of.near(e.surface, e.force, center, NEST_REACH, {"unit-spawner"})) do
    nearby = nearby + enemies_of.sends(s.prototype)
    nearest_unit = nearest_unit or enemies_of.spawned(s.prototype, evolution)
  end
  nearby = math.min(nearby, NEST_CAP)
  local n = math.max(seen_n, recalled, shelled, ahead, math.floor(nearby * NEST_SHARE))
  -- The kinds of what is not in sight: those of the attack remembered, scaled to its count.
  if kinds and recalled > seen_n then
    local total = 0
    local names = sorted.keys(kinds)
    for _, name in ipairs(names) do total = total + kinds[name] end
    for _, name in ipairs(names) do
      if mobile(name) then by[name] = math.max(by[name] or 0, math.ceil(kinds[name] * recalled / math.max(total, 1))) end
    end
  end
  -- The rest of the count is the strongest kind known, else what the nests there send. What the shelled nests send is known however far they
  -- stand (artillery reaches far past NEST_REACH): with no kind the wave would weigh nothing, and a stray small one near isn't what comes.
  local names = sorted.keys(by)
  local have = 0
  for _, name in ipairs(names) do have = have + by[name] end
  if n > have then
    local best, best_hp
    for _, name in ipairs(names) do
      local hp = prototypes.entity[name].get_max_health()
      if not best_hp or hp > best_hp then best, best_hp = name, hp end
    end
    for _, name in pairs({ahead > 0 and sendable_unit or nil, shelled > 0 and sh.unit or nil}) do
      local proto = mobile(name) -- (nil: a mod taken out since)
      local hp = proto and proto.get_max_health()
      if hp and (not best_hp or hp > best_hp) then best, best_hp = name, hp end
    end
    best = best or (nearest_unit and nearest_unit.name)
    if best then by[best] = (by[best] or 0) + (n - have) end
  end
  names = sorted.keys(by)
  local entries, biggest = {}, nil
  for _, name in ipairs(names) do
    local entry = threat.entry(prototypes.entity[name], by[name])
    entries[#entries + 1] = entry
    if not biggest or entry.health > biggest.health then biggest = entry end
  end
  local from = {}
  if seen_n > 0 then from[#from + 1] = seen_n .. " in sight" end
  if recalled > 0 then from[#from + 1] = recalled .. " in the attack " .. math.floor(ago / 3600) .. " min ago" end
  if shelled > 0 then from[#from + 1] = "nests just shelled can send " .. shelled end
  if ahead > 0 then from[#from + 1] = "nests in the artillery's range can send " .. ahead end
  if nearby > 0 then from[#from + 1] = "nests within " .. NEST_REACH .. " tiles can send " .. nearby .. " (a quarter counted)" end
  return {n = n, shelling = math.max(shelled, ahead), entries = entries, biggest = biggest, sends = nearest_unit and nearest_unit.name or nil, text = #from > 0 and table.concat(from, "; ") or "no enemy in sight or remembered"}
end

-- How long one wall tile lasts, in seconds, against the melee units of the wave with M.FRONT of them at it at once; how many of the wave
-- are melee and how many shoot (a spit or a worm's shot flies over a wall or splashes: thickness doesn't stop those).
function M.wall_life(wall_proto, wave)
  local resist = threat.resistances(wall_proto)
  local dps, melee, ranged = 0, 0, 0
  for _, en in ipairs(wave.entries) do
    if en.range < threat.MELEE_RANGE then
      dps = dps + threat.unit_dps(prototypes.entity[en.name], resist) * en.weight
      melee = melee + en.weight
    else
      ranged = ranged + en.weight
    end
  end
  if melee == 0 or dps <= 0 then return math.huge, melee, ranged end
  return wall_proto.get_max_health() / (M.FRONT * dps / melee), melee, ranged
end

-- Seconds `k` turrets need to kill the whole wave, each worth `dps` against it (threat.value_vs).
function M.kill_time(wave, dps, k)
  local hp = 0
  for _, en in ipairs(wave.entries) do hp = hp + en.health * en.weight end
  return hp / math.max(dps * k, 0.01)
end

-- How many turrets stop what the nests being shelled send before it touches them: each kills so many while one crosses its reach (whole shots:
-- one that kills ten times over still kills one). For those only: they come all at once, from every nest the shells wake. The walls hold a few of
-- them, so never more than UNITS_A_TURRET allow: one nest of strong ones isn't met with all the turrets there are.
local UNITS_A_TURRET = 10
function M.stop_shelled(force, wave, ap, ammo, turret_name, reach)
  if wave.shelling <= 0 or not (ap and ammo) then return 0 end
  local shot, info = threat.shot_stats(force, ap, ammo, turret_name), threat.ammo(ammo)
  local total, need = 0, 0
  for _, en in ipairs(wave.entries) do total = total + en.weight end
  for _, en in ipairs(wave.entries) do
    local proto = prototypes.entity[en.name]
    local crossing = reach / math.max((proto.speed or 0.2) * 60, 1)
    local shots = math.ceil(en.health / math.max(threat.per_shot(info, en.resist, shot.mult), 0.1))
    need = need + wave.shelling * en.weight / math.max(total, 1) * shots / math.max(shot.rate * crossing, 1)
  end
  return math.min(math.ceil(need), 2 + math.ceil(wave.shelling / UNITS_A_TURRET))
end

-- Layers of wall that hold for `kill` seconds when one lasts `life`: 1 when it holds, up to M.MAX_LAYERS, else nil and what it would take.
function M.layers_for(life, kill)
  if life >= kill then return 1 end
  local l = math.ceil(kill / life)
  if l <= M.MAX_LAYERS then return l end
  return nil, l
end

-- The solution of both: the fewest turrets on the attacked side (from `from` to `to`) for which the wall holds with at most two layers,
-- else with three at `to`: {turrets, layers, kill, life, melee, ranged}; nil and the layers it would still need when not even that.
function M.solve(wave, wall_proto, dps, from, to)
  local life, melee, ranged = M.wall_life(wall_proto, wave)
  if life == math.huge then return {turrets = from, layers = 1, kill = M.kill_time(wave, dps, from), life = life, melee = melee, ranged = ranged} end
  local worst
  for k = from, to do
    local kill = M.kill_time(wave, dps, k)
    local l, need = M.layers_for(life, kill)
    worst = need
    if l and l <= 2 then return {turrets = k, layers = l, kill = kill, life = life, melee = melee, ranged = ranged} end
  end
  local kill = M.kill_time(wave, dps, to)
  local l = M.layers_for(life, kill)
  if l then return {turrets = to, layers = l, kill = kill, life = life, melee = melee, ranged = ranged} end
  return nil, worst, {kill = kill, life = life, melee = melee, ranged = ranged}
end

return M
