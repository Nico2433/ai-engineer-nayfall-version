-- What things do and what they resist, read from prototypes only (any mod): the damage types and amounts of an ammo item, a
-- turret's or a unit's attack, whether an attack hits an area (and how far), what an enemy resists, and what armor resists.
-- Nothing is named here: an attack's effects are walked as plain data (`damage` effects, `area` triggers, `nested-result`,
-- the projectiles and explosions it creates), so a modded weapon or a Lignumis native is read the same way as vanilla's.
local M = {}

local DEPTH = 30
-- Effects that spread over an area without saying how far (flames, gas clouds, fire, stickers): treated as this wide.
local SPREADING = {["create-fire"] = true, ["create-sticker"] = true, ["create-smoke"] = true, ["create-trivial-smoke"] = false,
  ["create-smoke-with-trigger"] = true}
M.SPREAD_RADIUS = 3

-- Walks an attack's data. `acc`: {damage = {type = amount}, radius = widest area}. `radius`: the area the node sits in.
local function walk(node, acc, radius, depth, seen)
  if type(node) ~= "table" or depth > DEPTH then return end
  local here = radius
  if node.type == "area" and type(node.radius) == "number" then here = math.max(radius, node.radius) end
  if node.type == "damage" and type(node.damage) == "table" and node.damage.type then
    local amount = node.damage.amount or 0
    acc.damage[node.damage.type] = (acc.damage[node.damage.type] or 0) + amount
    acc.radius = math.max(acc.radius, here)
  end
  if SPREADING[node.type] then
    acc.radius = math.max(acc.radius, M.SPREAD_RADIUS)
    acc.spreads = true
  end
  -- A projectile, explosion or stream the effect creates: what that prototype does when it hits.
  for _, key in ipairs({"entity_name", "projectile", "stream", "explosion"}) do
    local name = node[key]
    if type(name) == "string" and not seen[name] then
      seen[name] = true
      local proto = prototypes.entity[name]
      if proto then
        local ok, results = pcall(function() return {proto.attack_result, proto.final_attack_result} end)
        if ok then walk(results, acc, here, depth + 1, seen) end
        if proto.type == "fire" or proto.type == "stream" or proto.type == "smoke-with-trigger" then
          acc.radius = math.max(acc.radius, M.SPREAD_RADIUS)
          acc.spreads = true
        end
      end
    end
  end
  for _, child in pairs(node) do
    if type(child) == "table" then walk(child, acc, here, depth + 1, seen) end
  end
end

local function analyse(action, hit_radius)
  local acc = {damage = {}, radius = 0}
  walk(action, acc, hit_radius or 0, 0, {})
  return acc
end

-- An ammo item's damage by type, and its area radius (0: it hits what it is aimed at only). Cached per load: prototypes only.
local ammo_cache = {}
function M.ammo(name)
  local cached = ammo_cache[name]
  if cached then return cached end
  local item = prototypes.item[name]
  local ok, ammo_type = pcall(function() return item and item.get_ammo_type("player") or nil end)
  local out = {damage = {}, radius = 0}
  if ok and ammo_type then out = analyse(ammo_type.action) end
  ammo_cache[name] = out
  return out
end

-- What an entity prototype's own attack does (a unit's bite, a worm's spit, a turret's gun with no ammo item).
function M.attack(proto)
  local ok, ap = pcall(function() return proto.attack_parameters end)
  if not (ok and ap and ap.ammo_type) then return {damage = {}, radius = 0} end
  return analyse(ap.ammo_type.action)
end

-- What an entity prototype resists: {type = {decrease, percent}}.
function M.resistances(proto)
  local out = {}
  local ok, list = pcall(function() return proto.resistances end)
  if ok then
    for kind, r in pairs(list or {}) do out[kind] = {decrease = r.decrease or 0, percent = r.percent or 0} end
  end
  return out
end

-- Factorio's rule: flat decrease first (a decrease past the damage leaves a sliver), then the percentage.
function M.after(amount, resistance)
  if not resistance then return amount end
  local d, p = resistance.decrease or 0, resistance.percent or 0
  local left
  if amount > d then left = amount - d else left = 1 / (d - amount + 2) end
  return left * (1 - math.min(p, 1))
end

-- Damage per hit against `enemies` (a list of {resist = {...}, weight = n}): the mean over them by weight.
function M.effective(info, enemies)
  local total, weights = 0, 0
  for _, enemy in ipairs(enemies) do
    local sum = 0
    for kind, amount in pairs(info.damage) do sum = sum + M.after(amount, enemy.resist[kind]) end
    total = total + sum * (enemy.weight or 1)
    weights = weights + (enemy.weight or 1)
  end
  return weights > 0 and (total / weights) or 0
end

-- The enemies near `center`: {name, resist, attack, weight}, units, worms and spawners (any prototype of an enemy force), by name.
local ENEMY_TYPES = {"unit", "spider-unit", "segmented-unit", "turret", "unit-spawner"}
function M.enemies(surface, force, center, radius)
  local by = {}
  local list = {}
  for _, e in ipairs(surface.find_entities_filtered{position = center, radius = radius or 120, type = ENEMY_TYPES}) do
    if e.force ~= force and force.is_enemy(e.force) then
      local entry = by[e.name]
      if not entry then
        entry = {name = e.name, resist = M.resistances(e.prototype), attack = M.attack(e.prototype), weight = 0}
        by[e.name] = entry
        list[#list + 1] = entry
      end
      entry.weight = entry.weight + 1
    end
  end
  table.sort(list, function(a, b) return a.name < b.name end)
  return list
end

-- The damage types the enemies deal, with their amounts (weighted).
function M.incoming(enemies)
  local out = {}
  for _, enemy in ipairs(enemies) do
    for kind, amount in pairs(enemy.attack.damage) do out[kind] = (out[kind] or 0) + amount * enemy.weight end
  end
  return out
end

-- How much of `incoming` an armor item takes off: the sum over damage types of what its resistances remove.
function M.armor_saves(armor_name, incoming)
  local resist = M.resistances(prototypes.item[armor_name])
  local saved = 0
  for kind, amount in pairs(incoming) do saved = saved + (amount - M.after(amount, resist[kind])) end
  return saved
end

-- The widest area an item's attack covers, 0 when it hits only its target; with the plain "how" for the result.
function M.blast(ammo_name)
  local info = M.ammo(ammo_name)
  return info.radius, info.spreads
end

-- Whether two entity prototypes collide: their collision masks share a layer. A vehicle drives over what shares none with it
-- (a transport belt, not an underground belt's ends), so such things neither stop it nor get hurt by it.
function M.collides(a, b)
  local ma, mb = a.collision_mask, b.collision_mask
  if not (ma and mb and ma.layers and mb.layers) then return false end
  for layer in pairs(ma.layers) do
    if mb.layers[layer] then return true end
  end
  return false
end

return M
