-- Enemy kinds, and where the enemy's bases are (split from util.lua).

local locate = require("scripts.core.where")
local geometry = require("scripts.core.geometry")
local gunproto = require("scripts.core.gun_proto")

local M = {}

-- Enemy entity types, as find_entities_filtered type filters: the units that roam, the structures (nests and worms),
-- and all of them.
M.ROAMING_TYPES = {"unit", "spider-unit", "segmented-unit"}
M.BASE_TYPES = {"unit-spawner", "turret"}
-- Whether an entity type is one that roams (a unit of any kind), by ROAMING_TYPES.
local ROAMING = {}
for _, t in ipairs(M.ROAMING_TYPES) do ROAMING[t] = true end
function M.is_roaming(entity_type) return ROAMING[entity_type] == true end
-- What else of a hostile force shoots: a rival player's (or a mod's) gun turrets and characters. Danger, threat and the reaction
-- see them; `clear` never takes them (BASE_TYPES).
local ARMED = {"ammo-turret", "electric-turret", "fluid-turret", "artillery-turret", "character"}
M.ARMED_TYPES = ARMED
local GUN = {turret = true}
for _, t in ipairs(ARMED) do GUN[t] = true end
-- A worm, or anything ARMED: it fights from a distance.
function M.is_gun(entity_type) return GUN[entity_type] == true end
-- A unit or a character: what walks about, shot at and thrown at as such (not a nest, a worm or a building).
function M.moves(entity_type) return ROAMING[entity_type] == true or entity_type == "character" end
M.HOSTILE_TYPES = {"unit", "spider-unit", "segmented-unit", "turret", "unit-spawner", table.unpack(ARMED)}
-- What has a reach of its own to keep out of, wherever it roams: nests, worms, armed things and the big segmented units.
M.DANGER_TYPES = {"unit-spawner", "turret", "segmented-unit", table.unpack(ARMED)}

-- The forces whose things nothing of ours may blast: its own, its friends' and other players' it isn't at war with, sorted.
-- (Neutral - rocks, wrecks - is nobody's.)
function M.spared(ours)
  local out = {}
  for name, other in pairs(game.forces) do
    if other == ours or (name ~= "neutral" and not M.hostile_force(ours, other)
        and (ours.get_friend(other) or other.get_friend(ours) or #other.players > 0)) then
      out[#out + 1] = name
    end
  end
  table.sort(out)
  return out
end

-- How many units a spawner keeps out at once (7 when its prototype doesn't say): what it can send at whoever attacks it.
function M.sends(proto) return proto.max_count_of_owned_units or 7 end

-- What one of `proto` has whole: the one standing (`entity`) says it itself; for one not there yet, the prototype's, a nest's raised
-- by the evolution on `surface` as the game raises it (nests only: worms and units keep their prototype's).
function M.max_health(proto, surface, entity)
  if entity then return entity.max_health end
  local health = proto.get_max_health()
  if proto.type ~= "unit-spawner" then return health end
  return health * prototypes.utility_constants.spawner_evolution_factor_health_modifier ^ game.forces.enemy.get_evolution_factor(surface)
end

-- The unit a spawner is most likely to send at this evolution: the one of its result units with the most weight there.
function M.spawned(proto, evolution)
  local best, best_w
  for _, r in ipairs(proto.result_units or {}) do
    local points, weight = r.spawn_points, 0
    for i, p in ipairs(points) do
      local q = points[i + 1]
      if evolution >= p.evolution_factor then
        local w = p.weight or p.spawn_weight or 0
        if q and evolution < q.evolution_factor then
          local f = (evolution - p.evolution_factor) / (q.evolution_factor - p.evolution_factor)
          w = w + f * ((q.weight or q.spawn_weight or 0) - w)
        end
        weight = w
      end
    end
    if not best_w or weight > best_w then best, best_w = r.unit, weight end
  end
  return best and prototypes.entity[best]
end

-- How close the engineer may go to an enemy nest or worm. Defenders attack anyone near their base,
-- and a pistol can't win that fight.
M.NEST_CLEARANCE = 40

-- How close to a nest or worm the engineer may build or go to build: NEST_CLEARANCE, and past it a worm's own range and a margin.
function M.keeps_off(entity)
  if entity.type ~= "turret" then return M.NEST_CLEARANCE end
  return math.max(M.NEST_CLEARANCE, M.reach(entity, 8))
end

-- A spawner with loaded turrets of ours by it holds ground only out to the nearest of them: beyond the turret is ours. Not a worm:
-- it shoots over them.
local TURRETS = {"ammo-turret", "electric-turret", "fluid-turret"}
local HELD_LEAST = 12
local function held_to(spawner, reach, force)
  local at = spawner.position
  for _, t in ipairs(spawner.surface.find_entities_filtered{position = at, radius = reach, force = force, type = TURRETS}) do
    if t.type ~= "ammo-turret" or not t.get_inventory(defines.inventory.turret_ammo).is_empty() then
      reach = math.min(reach, math.max(HELD_LEAST, geometry.distance(t.position, at)))
    end
  end
  return reach
end

-- Positions of enemy nests and worms within `radius` of `position`, with the `reach` each holds against `force`: those that would attack it unprovoked (M.attackers). `all`: every hostile one, for who goes to destroy them.
function M.enemy_bases(surface, position, radius, force, all)
  assert(force, "enemy_bases: whose engineer asks?") -- (left out, only the force named `enemy` was seen)
  local bases = {}
  local hostile = all and M.forces(force) or M.attackers(surface, force)
  if #hostile == 0 then return bases end
  for _, entity in ipairs(surface.find_entities_filtered{position = position, radius = radius, force = hostile,
    type = M.BASE_TYPES}) do
    local reach = M.keeps_off(entity)
    if not all and entity.type == "unit-spawner" then reach = held_to(entity, reach, force) end
    bases[#bases + 1] = {name = entity.name, position = entity.position, reach = reach}
  end
  return bases
end

-- The base from `bases` whose ground `position` is on (M.keeps_off), if any.
function M.base_near(bases, position)
  for _, base in ipairs(bases) do
    if geometry.distance(base.position, position) < (base.reach or M.NEST_CLEARANCE) then return base end
  end
end

-- The ground no goal is sited on: round each nest and worm within `radius` of `center`, a box of M.keeps_off each way, tagged
-- `enemy` (its name) and `at`. One search an area (`center` to the chunk), kept THREAT_TICKS in storage: a site search asks each
-- call, and a nest moves in far more slowly.
local THREAT_TICKS = 600
function M.ground(surface, force, center, radius)
  local cx, cy = math.floor(center.x / 32) * 32 + 16, math.floor(center.y / 32) * 32 + 16
  local key = surface.name .. "|" .. force.index .. "|" .. cx .. "," .. cy .. "|" .. radius
  storage.threats = storage.threats or {}
  local hit = storage.threats[key]
  if hit and game.tick < hit.till then return hit.boxes end
  for k, v in pairs(storage.threats) do
    if game.tick >= v.till then storage.threats[k] = nil end
  end
  local boxes = {}
  for _, b in ipairs(M.enemy_bases(surface, {x = cx, y = cy}, radius + 23, force)) do
    local p, r = b.position, b.reach
    boxes[#boxes + 1] = {left_top = {x = p.x - r, y = p.y - r}, right_bottom = {x = p.x + r, y = p.y + r}, enemy = b.name,
      at = {x = p.x, y = p.y}}
  end
  storage.threats[key] = {till = game.tick + THREAT_TICKS, boxes = boxes}
  return boxes
end

-- The kept boxes are dropped: something seen to be gone must be gone for the next search too.
function M.forget_ground() storage.threats, storage.kept_about = nil, nil end

-- Of `tiles` (positions), those not on a nest's ground (the `enemy` boxes among `avoid`): for a search that looks at only so many
-- of the nearest, which a nest beside the nearest patch must not use up.
function M.off_nests(tiles, avoid)
  local nests = {}
  for _, a in ipairs(avoid or {}) do
    if a.enemy then nests[#nests + 1] = a end
  end
  if not nests[1] then return tiles end
  local out = {}
  for _, p in ipairs(tiles) do
    local on = false
    for _, a in ipairs(nests) do
      if geometry.inside(p, a) then on = true break end
    end
    if not on then out[#out + 1] = p end
  end
  return out
end

-- Who is hostile: THE rule every module reads (observe, threat, clear, defense, danger, the respawn spot, the corpse trip).
-- `ours` (a LuaForce) is hostile to `other` when it is at war with it OR `other` is at war with it: Factorio's cease-fire is one
-- way (`player.set_cease_fire("enemy", true)` stops OUR side, the biters still attack, so `ours.is_enemy(other)` says no while
-- they kill the engineer), and also when `other` has attacked something of `ours` (`note_aggressor`, recorded from a real attack):
-- anything that attacks counts from then on, whatever its force. Neutral (trees, rocks) and friends never are. What `other`
-- did to another force says nothing about this one: `storage.aggressors[ours.name][other.name]`.
function M.hostile_force(ours, other)
  if other == ours or other.name == "neutral" or ours.get_friend(other) then return false end
  if ours.is_enemy(other) or other.is_enemy(ours) then return true end
  local mine = (storage.aggressors or {})[ours.name]
  return mine ~= nil and mine[other.name] ~= nil
end

function M.hostile(force, entity) return M.hostile_force(force, entity.force) end

-- `other` attacked something of `ours`'s: hostile to `ours` from now on (until it becomes a friend).
function M.note_aggressor(ours, other)
  if other == ours or other.name == "neutral" or ours.get_friend(other) then return end
  storage.aggressors = storage.aggressors or {}
  local mine = storage.aggressors[ours.name] or {}
  storage.aggressors[ours.name] = mine
  mine[other.name] = mine[other.name] or game.tick
end

-- The names of the forces hostile to `force`, sorted (one answer in every game); nil `force` (nobody to ask) is the vanilla enemy
-- force. Used as the `force` filter of a search, so no entity needs its own test, and an empty list means nothing to search for.
function M.forces(force)
  if not force then return {"enemy"} end
  local out = {}
  for name, other in pairs(game.forces) do
    if M.hostile_force(force, other) then out[#out + 1] = name end
  end
  table.sort(out)
  return out
end

-- Whether any nest of a force hostile to `force` stands on `surface`, wherever.
function M.any_nest(surface, force)
  local hostile = M.forces(force)
  return #hostile > 0 and surface.count_entities_filtered{type = "unit-spawner", force = hostile, limit = 1} > 0
end

-- Of the forces hostile to `force`, those that would attack it on `surface` unprovoked: not the map's enemy on a peaceful map
-- (another force's turrets shoot there all the same), and not one that
-- holds its own fire (cease-fire on its side) unless it has attacked. THE rule for where the engineer may go and build.
function M.attackers(surface, force)
  local out, struck = {}, force and (storage.aggressors or {})[force.name] or {}
  for _, name in ipairs(M.forces(force)) do
    if not (surface.peaceful_mode and name == "enemy") and (not force or game.forces[name].is_enemy(force) or struck[name]) then
      out[#out + 1] = name
    end
  end
  return out
end

-- Whether it could shoot now, as far as can be read: a gun turret without ammo, one without power or without its fluid can't; a
-- worm, a unit, a character and what can't be read count as loaded.
function M.can_fire(entity)
  local ok, out = pcall(function()
    local t = entity.type
    if t == "ammo-turret" then return not entity.get_inventory(defines.inventory.turret_ammo).is_empty() end
    if t == "artillery-turret" then return not entity.get_inventory(defines.inventory.artillery_turret_ammo).is_empty() end
    if t == "electric-turret" then return not entity.prototype.electric_energy_source_prototype or entity.energy > 0 end
    if t == "fluid-turret" then return entity.get_fluid_count() > 0 end
    return true
  end)
  return not ok or out
end

-- Fixed guns that shoot somebody walking by (artillery doesn't; a worm has its own rules).
local FIXED = {"ammo-turret", "electric-turret", "fluid-turret"}
local IS_FIXED = {}
for _, t in ipairs(FIXED) do IS_FIXED[t] = true end
local GUN_SEARCH = 100 -- tiles round a way that guns reaching it are looked for

-- Whether `gun` is a fixed gun that can fire and reaches `position`: THE question for getting out of its range and for not
-- walking into it.
function M.covers(gun, position)
  if not (IS_FIXED[gun.type] and M.can_fire(gun)) then return false end
  local p, r = gun.position, M.reach(gun, 2)
  return (p.x - position.x) ^ 2 + (p.y - position.y) ^ 2 <= r * r
end

-- Whether a walk of `force`'s takes `gun` into account, for going round it (knowledge/calm_round.way_round) and for not walking
-- under it (M.gun_over) alike: it can fire, and stands on ground the force has seen.
function M.walk_counts(force, surface, gun)
  return M.can_fire(gun) and locate.seen_ground(force, surface, gun.position.x, gun.position.y)
end

-- The first such gun, of a force that would attack `force`, over the way `points` (positions; the first is where it sets out):
-- over its end, else over somewhere on it without being over its start already (walking out is no way in). Second: "place" or
-- "way".
function M.gun_over(surface, force, points)
  local hostile = M.attackers(surface, force)
  if #hostile == 0 then return nil end
  local first, last = points[1], points[#points]
  local left, top, right, bottom = first.x, first.y, first.x, first.y
  for _, p in ipairs(points) do
    left, top, right, bottom = math.min(left, p.x), math.min(top, p.y), math.max(right, p.x), math.max(bottom, p.y)
  end
  local area = {{left - GUN_SEARCH, top - GUN_SEARCH}, {right + GUN_SEARCH, bottom + GUN_SEARCH}}
  if surface.count_entities_filtered{area = area, type = FIXED, force = hostile, limit = 1} == 0 then return nil end
  for _, gun in ipairs(surface.find_entities_filtered{area = area, type = FIXED, force = hostile}) do
    if M.walk_counts(force, surface, gun) then
      if M.covers(gun, last) then return gun, "place" end
      if not M.covers(gun, first) then
        for i = 2, #points - 1 do
          if M.covers(gun, points[i]) then return gun, "way" end
        end
      end
    end
  end
end

-- Whether such a gun still stands at `position`, able to fire: for what waits for it to be gone.
function M.gun_at(surface, force, position)
  local hostile = M.attackers(surface, force)
  if #hostile == 0 then return false end
  for _, gun in ipairs(surface.find_entities_filtered{position = position, radius = 1, type = FIXED, force = hostile}) do
    if M.can_fire(gun) then return true end
  end
  return false
end

local MOVED = 8 -- tiles
-- Whether autopilot leaves the machine at (x, y) out: a walk to it was refused for a gun that still stands.
function M.left_out(rec, x, y)
  local key = x .. "," .. y
  local gun = rec.guns_left and rec.guns_left[key]
  if not gun then return false end
  local e = rec.entity
  -- (Refused for the way there, not the place: that holds only where it was asked from.)
  local from = gun.from
  if from and (from.x - e.position.x) ^ 2 + (from.y - e.position.y) ^ 2 > MOVED * MOVED then return false end
  if M.gun_at(e.surface, e.force, gun) then return true end
  rec.guns_left[key] = nil
  return false
end

-- Whether a worm, turret or nest still stands at `position`: for what is left till it's gone.
local STANDS = {"turret", "ammo-turret", "electric-turret", "fluid-turret", "unit-spawner"}
function M.stands_at(surface, force, position) return M.any_near(surface, force, position, 1, STANDS) end

-- The hostile entities of `types` within `radius` of `position`.
function M.near(surface, force, position, radius, types)
  -- (Nothing of these types there at all, the usual answer: given before the forces are gone through, which costs more than looking.)
  if surface.count_entities_filtered{position = position, radius = radius, type = types or M.HOSTILE_TYPES, limit = 1} == 0 then return {} end
  local hostile = M.forces(force)
  if #hostile == 0 then return {} end
  return surface.find_entities_filtered{position = position, radius = radius, force = hostile, type = types or M.HOSTILE_TYPES}
end

-- The forces hostile to `force` that the engine's nearest-enemy search leaves out: those it holds fire on, attackers or not.
-- (Its count of enemy units does see them, tested: `find_enemy_units` needs nothing here.)
local function unseen(force)
  local out = {}
  for _, name in ipairs(M.forces(force)) do
    if not force.is_enemy(game.forces[name]) then out[#out + 1] = name end
  end
  return out
end

-- The nearest hostile to `position` within `max_distance`, or nil. The engine's search is cheap over a wide ring and is asked
-- first; only the forces it can't see are searched for, ring by ring outwards and no further than what it found.
function M.nearest(surface, force, position, max_distance)
  local found = surface.find_nearest_enemy{position = position, max_distance = max_distance, force = force}
  local hidden = unseen(force)
  if #hidden == 0 then return found end
  local far = found and geometry.distance(found.position, position) or max_distance
  local radius = 32
  while true do
    local r = math.min(radius, far)
    local list = surface.find_entities_filtered{position = position, radius = r, force = hidden, type = M.HOSTILE_TYPES}
    if list[1] then return surface.get_closest(position, list) end
    if r >= far then return found end
    radius = radius * 2
  end
end

-- Whether anything hostile to `force` of `types` is within `radius` of `position`: where only that matters, the engine stops at
-- the first one.
function M.any_near(surface, force, position, radius, types)
  local hostile = M.forces(force)
  return #hostile > 0 and surface.count_entities_filtered{position = position, radius = radius, force = hostile,
    type = types or M.HOSTILE_TYPES, limit = 1} > 0
end

-- What `read` says, kept `ticks` under `key` (in storage: a player who joins has the same); old ones are swept now and then.
local SWEEP = 600
function M.kept(key, ticks, read)
  local k = storage.kept_about
  if not k or game.tick >= k.sweep then
    local next_k = {sweep = game.tick + SWEEP, at = {}}
    for name, v in pairs(k and k.at or {}) do
      if game.tick < v.till then next_k.at[name] = v end
    end
    k, storage.kept_about = next_k, next_k
  end
  local v = k.at[key]
  if not v or game.tick >= v.till then
    v = {till = game.tick + ticks, said = read()}
    k.at[key] = v
  end
  return v.said
end

-- Whether anything hostile to `force` may be within a circle, by what is kept of each SQUARE-tile square about it: for one
-- question of many circles, `near(position, radius)`, which looks at a square once. False: nothing was there when last looked
-- (what walks: MOVED ticks ago at most; what stands: STOOD). True says only: look.
local SQUARE, MOVED, STOOD = 64, 30, 600
local MOVING = {"unit", "spider-unit", "segmented-unit", "character"}
local STANDING = {"turret", "unit-spawner", "ammo-turret", "electric-turret", "fluid-turret", "artillery-turret"}
function M.somebody(surface, force)
  local seen, hostile = {}, nil
  local function there(cx, cy, types)
    hostile = hostile or M.forces(force)
    return #hostile > 0 and surface.count_entities_filtered{area = {{cx * SQUARE, cy * SQUARE}, {(cx + 1) * SQUARE, (cy + 1) * SQUARE}},
      force = hostile, type = types, limit = 1} > 0
  end
  return function(position, radius)
    for cx = math.floor((position.x - radius) / SQUARE), math.floor((position.x + radius) / SQUARE) do
      for cy = math.floor((position.y - radius) / SQUARE), math.floor((position.y + radius) / SQUARE) do
        local n = cx * 1048576 + cy
        local found = seen[n]
        if found == nil then
          local key = surface.index .. "|" .. force.index .. "|" .. cx .. "," .. cy
          found = M.kept(key .. ",m", MOVED, function() return there(cx, cy, MOVING) end)
            or M.kept(key .. ",s", STOOD, function() return there(cx, cy, STANDING) end)
          seen[n] = found
        end
        if found then return true end
      end
    end
    return false
  end
end

-- An expansion has put a nest or worm down at `position` (on_biter_base_built): what is kept of what stands in its square goes,
-- and how far guns were to be looked for (it may reach farther than any did). What a script or an enemy player's turret puts
-- down is seen up to STOOD ticks late. `entity`: what it put down; a worm or turret is kept for the walks under way, whose own
-- reading of them is a minute old at most (calm.guns_along).
local NEWS = 2 * 60 * 60
function M.settled(surface, position, entity)
  if entity and (entity.type == "turret" or IS_FIXED[entity.type]) then
    local news = {}
    for _, new in ipairs(storage.new_guns or {}) do
      if game.tick - new.tick < NEWS then news[#news + 1] = new end
    end
    news[#news + 1] = {tick = game.tick, entity = entity}
    storage.new_guns = news
  end
  local at = storage.kept_about and storage.kept_about.at
  if not at then return end
  local cx, cy = math.floor(position.x / SQUARE), math.floor(position.y / SQUARE)
  for _, force in pairs(game.forces) do
    at[surface.index .. "|" .. force.index .. "|" .. cx .. "," .. cy .. ",s"] = nil
  end
  for key in pairs(at) do
    if key:find("^0|%d+|guns|") then at[key] = nil end
  end
end

local SIGHT = 30 -- how far a unit comes from when its prototype doesn't say
-- How far off a unit takes notice of a body and comes: its sight, and no less than a step past its own range.
function M.notice(proto)
  local ok, v = pcall(function() return proto.vision_distance end)
  local oka, ap = pcall(gunproto.attack, proto)
  return math.max(ok and v or SIGHT, (oka and ap and ap.range or 0) + 1)
end

-- How far an enemy's units or weapons reach a body: a unit's vision (it chases from there), a worm's range, else NEST_CLEARANCE;
-- plus a margin. From the prototype, so modded enemies count.
function M.reach(entity, margin)
  local proto = entity.prototype
  local r
  if entity.type == "character" then
    -- (It has no attack of its own: the farthest of the guns it carries.)
    local guns = entity.get_inventory(defines.inventory.character_guns)
    r = 0
    for i = 1, guns and #guns or 0 do
      local ap = guns[i].valid_for_read and gunproto.attack(guns[i].prototype)
      if ap then r = math.max(r, ap.range or 0) end
    end
  elseif GUN[entity.type] then
    local ap = gunproto.attack(proto)
    r = ap and ap.range or nil
  elseif entity.type ~= "unit-spawner" then
    local ok, v = pcall(function() return proto.vision_distance end)
    r = ok and v or nil
  end
  return (r or M.NEST_CLEARANCE) + (margin or 8)
end

return M
