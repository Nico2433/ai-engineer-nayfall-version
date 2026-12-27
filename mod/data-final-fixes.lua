-- Tips and Tricks have no runtime prototype class: copy what scripts/ui/tips.lua needs into a mod-data prototype
-- (prototypes.mod_data["ai-engineer-tips"].data). Final fixes, so tips other mods add in data/updates are in.
-- Plain values only: no simulations (their scripts and saves stay out).

-- A trigger reduced to a flat list of {type, surface, technology}, walking and/or/sequence children.
local function reduce(trigger, out)
  out = out or {}
  if type(trigger) ~= "table" then return out end
  if trigger.triggers then
    for _, child in ipairs(trigger.triggers) do reduce(child, out) end
  elseif trigger.type then
    out[#out + 1] = {type = trigger.type,
      surface = type(trigger.surface) == "string" and trigger.surface or nil,
      technology = type(trigger.technology) == "string" and trigger.technology or nil}
  end
  return out
end

local function strings(list)
  if type(list) ~= "table" then return nil end
  local out = {}
  for _, v in ipairs(list) do if type(v) == "string" then out[#out + 1] = v end end
  return #out > 0 and out or nil
end

local categories = {}
for name, c in pairs(data.raw["tips-and-tricks-item-category"] or {}) do categories[name] = c.order or "" end

local tips = {}
for name, tip in pairs(data.raw["tips-and-tricks-item"] or {}) do
  local trigger, skip = reduce(tip.trigger), reduce(tip.skip_trigger)
  local sim = type(tip.simulation) == "table" and tip.simulation or nil
  tips[name] = {
    name = name,
    order = tip.order or "",
    category = tip.category,
    category_order = tip.category and categories[tip.category] or nil,
    indent = tip.indent or 0,
    dependencies = strings(tip.dependencies),
    tag = type(tip.tag) == "string" and tip.tag or nil,
    trigger = #trigger > 0 and trigger or nil,
    skip_trigger = #skip > 0 and skip or nil,
    planet = sim and type(sim.planet) == "string" and sim.planet or nil,
    -- LocalisedStrings are plain tables of strings; nil means the default keys.
    localised_name = tip.localised_name,
    localised_description = tip.localised_description,
  }
end

data:extend({{type = "mod-data", name = "ai-engineer-tips", data_type = "ai-engineer.tips", data = tips}})

-- Planets with lightning, and how much of it by day and by night (no runtime field says so): scripts/combat/storm.lua keeps the engineer out
-- from under it.
local storms = {}
for name, planet in pairs(data.raw["planet"] or {}) do
  local l = planet.lightning_properties
  if l then storms[name] = {day = l.lightning_multiplier_at_day or 0, night = l.lightning_multiplier_at_night or 1} end
end
data:extend({{type = "mod-data", name = "ai-engineer-storms", data_type = "ai-engineer.storms", data = storms}})

-- A chain attack's action (tesla and the like) has no runtime field either: scripts/knowledge/threat.lua reads it from here.
local chains = {}
for name, chain in pairs(data.raw["chain-active-trigger"] or {}) do
  chains[name] = {action = table.deepcopy(chain.action), max_jumps = chain.max_jumps, max_range_per_jump = chain.max_range_per_jump,
    fork_chance = chain.fork_chance}
end
data:extend({{type = "mod-data", name = "ai-engineer-chains", data_type = "ai-engineer.chains", data = chains}})

-- Which forces a flying projectile can hit (`force_condition`) has no runtime field either: scripts/knowledge/threat.lua reads it from here, so
-- that a bullet that flies past our own things isn't held back for them. Only the projectiles that set one are listed.
local flights, piercing = {}, {}
for name, projectile in pairs(data.raw["projectile"] or {}) do
  if projectile.force_condition then flights[name] = projectile.force_condition end
  -- (Nor has `piercing_damage`: one that goes through what it hits isn't stopped by a tree.)
  if (projectile.piercing_damage or 0) > 0 then piercing[name] = true end
end
data:extend({{type = "mod-data", name = "ai-engineer-projectiles", data_type = "ai-engineer.projectiles", data = flights},
  {type = "mod-data", name = "ai-engineer-piercing", data_type = "ai-engineer.piercing", data = piercing}})

-- Whether a vehicle can be driven from the map (`allow_remote_driving`: the base tank and spidertron, a mod's tanks and buggies) has no
-- runtime field either: scripts/core/proto.lua's `remote_driving` reads it from here. Only the vehicles that set it are listed.
local remote = {}
for _, kind in ipairs({"car", "spider-vehicle"}) do
  for name, vehicle in pairs(data.raw[kind] or {}) do
    if vehicle.allow_remote_driving == true then remote[name] = true end
  end
end
data:extend({{type = "mod-data", name = "ai-engineer-remote", data_type = "ai-engineer.remote", data = remote}})

-- A cloud's lifetime and how often its action repeats have no runtime field: scripts/knowledge/threat.lua reads them from here.
local clouds = {}
-- (Whether what the cloud does is damage, and how far: a cloud a dying unit leaves is something to stand out of, and scripts/combat/defense.lua
-- keeps off it. Visual-only smoke does no damage and isn't.)
local function scan_cloud(t, acc, depth)
  if type(t) ~= "table" or depth > 14 then return end
  if t.type == "damage" and t.damage then acc.harm = true end
  for k, v in pairs(t) do
    if k == "radius" and type(v) == "number" then acc.radius = math.max(acc.radius or 0, v) end
    if type(v) == "table" then scan_cloud(v, acc, depth + 1) end
  end
end
for name, smoke in pairs(data.raw["smoke-with-trigger"] or {}) do
  local acc = {}
  scan_cloud(smoke.action, acc, 0)
  clouds[name] = {duration = smoke.duration, cooldown = smoke.action_cooldown or 30, harm = acc.harm or nil, radius = acc.radius}
end
data:extend({{type = "mod-data", name = "ai-engineer-clouds", data_type = "ai-engineer.clouds", data = clouds}})

-- What the ground a fire leaves does to what stands in it (`on_damage_tick_effect`: a spit's puddle burns through this, its
-- `damage_per_tick` being 0) has no runtime field either: scripts/knowledge/threat.lua reads it from here.
local fires = {}
local function damages(t, out, depth)
  if type(t) ~= "table" or depth > 10 then return end
  if t.type == "damage" and type(t.damage) == "table" and t.damage.type then out[#out + 1] = {type = t.damage.type, amount = t.damage.amount or 0} end
  for _, v in pairs(t) do if type(v) == "table" then damages(v, out, depth + 1) end end
end
for name, fire in pairs(data.raw["fire"] or {}) do
  local hits = {}
  damages(fire.on_damage_tick_effect, hits, 0)
  if #hits > 0 then
    fires[name] = {hits = hits, max = fire.maximum_damage_multiplier or 1, step = fire.damage_multiplier_increase_per_added_fuel or 0,
      decay = fire.damage_multiplier_decrease_per_tick or 0,
      -- (A mask keeps it off what isn't a target of that kind: the game's acid burns ground units, not buildings.)
      units_only = fire.on_damage_tick_effect.trigger_target_mask ~= nil}
  end
end
data:extend({{type = "mod-data", name = "ai-engineer-fires", data_type = "ai-engineer.fires", data = fires}})

-- Compat packs that need prototypes of their own.
require("scripts.compat.lignumis_data")
