-- Clear: scanning for the groups to take on (nests, worms, forces), the fight estimate's inputs and the summary.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local enemies = require("scripts.core.enemies")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local M = require("scripts.combat.clear_shared")
local locate = require("scripts.core.where")
local gunproto = require("scripts.core.gun_proto")

local SCAN = 500              -- how far nests are looked for (charted ground and what is in sight, unless a point is named)
local SIGHT = 100             -- the engineer sees this far by itself
local BASE_RADIUS = 200       -- "near the base" without a radius
local POINT_RADIUS = 32       -- round a named point
local LINK = 20               -- nests and worms this close to each other are one group
local TURRET_CAP = 12
local MARGIN = 1.25           -- on the turrets the estimate asks for
local GROUP_TICKS = 5 * 60 * 60
local NO_PROGRESS = 40 * 60
local CHEST_ROUNDS = 200      -- turret ammo fetched from chests, with up to TURRET_CAP turrets
local PUDDLE = 1.5              -- on spit damage to someone on the move: its puddles and stickers slow them down (a crude allowance)
local CALM = 10 * 60          -- no biter near this long after the shells: the survivors aren't coming
local function hostile(force, entity) return enemies.hostile(force, entity) end
-- Spawners and worms (any mod's: enemy `unit-spawner` and `turret` entities) round `center` (`radius` nil: on the whole surface).
local function targets(e, center, radius, charted, polluted)
  local out = {}
  for _, t in ipairs(enemies.near(e.surface, e.force, radius and center, radius, enemies.BASE_TYPES)) do
    local p = t.position
    if (not charted or util.distance(p, e.position) <= SIGHT
      or e.force.is_chunk_charted(e.surface, geometry.chunk(p)))
      and (not polluted or e.surface.get_pollution(p) > 0) then out[#out + 1] = t end
  end
  return out
end
-- Groups of targets linked by LINK, the nearest to `from` first (`list` is sorted so). Each place is read once, and a target's
-- neighbours are looked for only in the squares of LINK round it: every pair compared took 36 ms at 500 nests, 150 ms at 1,000.
local function groups(list, from)
  local at = {}
  for i, t in ipairs(list) do
    local p = t.position
    at[i] = {t = t, x = p.x, y = p.y, id = t.unit_number, d = util.distance(p, from)}
  end
  table.sort(at, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    return a.id < b.id
  end)
  local floor = math.floor
  local cells = {}
  for i, v in ipairs(at) do
    list[i] = v.t
    v.cx, v.cy = floor(v.x / LINK), floor(v.y / LINK)
    local column = cells[v.cx]
    if not column then column = {}; cells[v.cx] = column end
    local cell = column[v.cy]
    if not cell then cell = {}; column[v.cy] = cell end
    cell[#cell + 1] = i
  end
  local used, out = {}, {}
  for i = 1, #at do
    if not used[i] then
      used[i] = true
      local group = {i}
      local k = 1
      while group[k] do
        local a, found = at[group[k]], {}
        for cx = a.cx - 1, a.cx + 1 do
          for cy = a.cy - 1, a.cy + 1 do
            local cell = cells[cx] and cells[cx][cy]
            if cell then
              for _, j in ipairs(cell) do
                local b = at[j]
                if not used[j] and (a.x - b.x) ^ 2 + (a.y - b.y) ^ 2 <= LINK * LINK then used[j] = true; found[#found + 1] = j end
              end
            end
          end
        end
        table.sort(found)
        for _, j in ipairs(found) do group[#group + 1] = j end
        k = k + 1
      end
      for n, j in ipairs(group) do group[n] = at[j].t end
      out[#out + 1] = group
    end
  end
  return out
end
local function alive(list)
  local out = {}
  for _, t in ipairs(list) do if t.valid then out[#out + 1] = t end end
  return out
end
local function counts(list)
  local spawners, worms = 0, 0
  for _, t in ipairs(list) do if t.type == "unit-spawner" then spawners = spawners + 1 else worms = worms + 1 end end
  return spawners, worms
end
local home = locate.home_or_spawn
-- For `defense` status: the nearest charted groups.
function M.summary(rec)
  local e = rec.entity
  local list = targets(e, e.position, SCAN, true)
  if #list == 0 then return nil end
  local out = {total = #list, groups = {}}
  for i, group in ipairs(groups(list, e.position)) do
    if i > 5 then break end
    local spawners, worms = counts(group)
    out.groups[i] = {at = util.pos(group[1].position), spawners = spawners, worms = worms,
      distance = math.floor(util.distance(e.position, group[1].position)),
      polluted = e.surface.get_pollution(group[1].position) > 0 or nil}
  end
  return out
end
defense.nests = M.summary

---------------------------------------------------------------------------
-- The estimate
-- The unit a spawner is most likely to send at this evolution (core/enemies.lua: fortify asks the same).
local spawned = enemies.spawned
-- What has to be fought: {proto, n} per spawner, worm and the units the spawners keep.
local function foes(e, group)
  local by, list = {}, {}
  -- (`health`: what stands there, all of them - a nest holds more than its prototype says, the more the enemy has evolved; for
  -- units still to come, the prototype's.)
  local function add(proto, n, health)
    if not by[proto.name] then by[proto.name] = {proto = proto, n = 0, health = 0}; list[#list + 1] = by[proto.name] end
    local f = by[proto.name]
    f.n, f.health = f.n + n, f.health + (health or n * enemies.max_health(proto, group[1].surface))
  end
  local evolution = game.forces.enemy.get_evolution_factor(e.surface)
  for _, t in ipairs(group) do
    add(t.prototype, 1, t.health)
    if t.type == "unit-spawner" then
      local unit = spawned(t.prototype, evolution)
      if unit then add(unit, enemies.sends(t.prototype)) end
    end
  end
  return list
end
-- How many of the turrets are kept busy by what the nests send while under attack (a new unit every spawn cooldown, shorter
-- the more evolved the enemy): each unit's shots, whole, against the shots a turret has a second.
local function keeping_up(e, group, ammo, per_second, mult)
  local evolution = game.forces.enemy.get_evolution_factor(e.surface)
  local info, busy = threat.ammo(ammo), 0
  for _, t in ipairs(group) do
    local c = t.type == "unit-spawner" and t.prototype.spawn_cooldown
    local unit = c and spawned(t.prototype, evolution)
    if unit then
      local theirs = threat.resistances(unit)
      local per_shot = threat.per_shot(info, theirs, mult) + threat.over_time(info, theirs, mult) / per_second
      local interval = c.min + (c.max - c.min) * evolution -- (min: at evolution 0, the longer one)
      busy = busy + math.ceil(unit.get_max_health() / math.max(per_shot, 0.1)) / per_second * 60 / math.max(interval, 1)
    end
  end
  return busy
end
-- What healing items add to the damage it can take over `seconds` (one use each half second, as engineer.care eats them).
local function healing(e, seconds)
  local uses, total = math.floor(seconds * 2) + 1, 0
  for _, h in ipairs(threat.heal_items()) do
    local n = math.min(e.get_item_count(h.name), uses)
    total, uses = total + n * h.heal, uses - n
  end
  return total
end
-- The shield it wears: its full charge (it recharges between fights, and may have been spent a moment ago), of the character's grid (the
-- armor stack's reads no shield).
local function shield_of(e) return e.grid and e.grid.max_shield or 0 end
-- What a fight on foot costs, of `resisted` damage (after the armor) and `raw` (before it): a shield takes the damage before the armor's
-- resistances do, so what it absorbs counts unresisted. The total, and the shield's part of it: only the rest is judged against health
-- (a shield is there to be spent; wearing one never makes a fight look worse).
local function foot_cost(shield, resisted, raw)
  local absorbed = math.min(shield, raw)
  return absorbed + resisted * (raw > 0 and (raw - absorbed) / raw or 0), absorbed
end
-- Seconds its legs take over `tiles` (slowed to a crawl: a tile a second at least).
local function walk_seconds(e, tiles) return tiles / math.max(e.character_running_speed * 60, 1) end
local function damage_per_second(proto, resist, moving)
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  if not (ok and ap) then return 0 end
  -- (`moving`: what it costs someone who has to run through it: a spit's puddles and stickers slow them down, a crude allowance.)
  return threat.unit_dps(proto, resist) * (moving and ap.type == "stream" and PUDDLE or 1)
end
-- How far a nest or worm reaches: a worm by its spit, a nest by its guards.
local function reach_of(t)
  local ok, ap = pcall(function() return gunproto.attack(t.prototype) end)
  return math.max(ok and ap and ap.range or 0, 16)
end
local function worm_range(t)
  if t.type ~= "turret" then return 0 end
  local ok, ap = pcall(function() return gunproto.attack(t.prototype) end)
  return ok and ap and ap.range or 0
end
-- Where to stand, place and wait for a group. The nearest nest (else worm) is shot at from just inside the turrets' range, from the
-- engineer's own side (up to 45 degrees off it where that keeps the hands less far inside a worm's reach: further round would mean
-- walking through the reaches to get there). The hands stand as far back as they can still build from. `depth`: how far inside
-- the worst worm's reach that spot is.
local function positions(e, group, range)
  local first, best_key
  for _, t in ipairs(group) do
    local key = util.distance(e.position, t.position) + (t.type == "unit-spawner" and 0 or 1000)
    if not best_key or key < best_key then first, best_key = t, key end
  end
  local own = math.atan2(e.position.y - first.position.y, e.position.x - first.position.x)
  local best
  for k = 0, 4 do
    local turn = (k % 2 == 0 and 1 or -1) * math.ceil(k / 2) * math.pi / 8
    local a = own + turn
    local function at(d) return {x = first.position.x + math.cos(a) * d, y = first.position.y + math.sin(a) * d} end
    local stand, depth = at(range + 5), 0
    for _, t in ipairs(group) do depth = math.max(depth, worm_range(t) - util.distance(stand, t.position)) end
    if not best or depth < best.depth - 0.5 then best = {depth = depth, at = at(range - 3), stand = stand, a = a} end
  end
  -- (Where to wait: straight back from there, out of every reach.)
  local far = util.NEST_CLEARANCE + 4
  for _, t in ipairs(group) do far = math.max(far, reach_of(t) + util.distance(t.position, first.position) + 8) end
  local safe = {x = first.position.x + math.cos(best.a) * far, y = first.position.y + math.sin(best.a) * far}
  return best.at, best.stand, safe, first, best.depth
end
-- What placing from inside worm reach would cost: the run in and out at walking speed, under every worm that covers the spot.
local function dash(e, group, stand, depth)
  if depth <= 0 then return 0 end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local seconds = walk_seconds(e, 2 * depth) + 1.5
  local damage = 0
  for _, t in ipairs(group) do
    if worm_range(t) > util.distance(stand, t.position) then damage = damage + damage_per_second(t.prototype, resist, true) * seconds end
  end
  return damage, e.health + shield_of(e) + healing(e, seconds)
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
local function craftable(e, name)
  return handcraft.count(e, name)
end

return {BASE_RADIUS = BASE_RADIUS, CALM = CALM, CHEST_ROUNDS = CHEST_ROUNDS, GROUP_TICKS = GROUP_TICKS, LINK = LINK, MARGIN = MARGIN, NO_PROGRESS = NO_PROGRESS, POINT_RADIUS = POINT_RADIUS, SCAN = SCAN, SIGHT = SIGHT, TURRET_CAP = TURRET_CAP, alive = alive, counts = counts, craftable = craftable, dash = dash, fight = fight, foes = foes, foot_cost = foot_cost, shield_of = shield_of, walk_seconds = walk_seconds, groups = groups, healing = healing, home = home, hostile = hostile, keeping_up = keeping_up, positions = positions, reach_of = reach_of, targets = targets, worm_range = worm_range}
