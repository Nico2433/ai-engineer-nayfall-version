-- Tips and Tricks have no runtime prototype class: copy what scripts/tips.lua needs into a mod-data prototype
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

-- Planets with lightning (no runtime field says so): scripts/storm.lua keeps the engineer out from under it.
local storms = {}
for name, planet in pairs(data.raw["planet"] or {}) do
  if planet.lightning_properties then storms[name] = {search_radius = planet.lightning_properties.search_radius or 10} end
end
data:extend({{type = "mod-data", name = "ai-engineer-storms", data_type = "ai-engineer.storms", data = storms}})

-- A chain attack's action (tesla and the like) has no runtime field either: scripts/threat.lua reads it from here.
local chains = {}
for name, chain in pairs(data.raw["chain-active-trigger"] or {}) do
  chains[name] = {action = table.deepcopy(chain.action), max_jumps = chain.max_jumps, max_range_per_jump = chain.max_range_per_jump,
    fork_chance = chain.fork_chance}
end
data:extend({{type = "mod-data", name = "ai-engineer-chains", data_type = "ai-engineer.chains", data = chains}})

-- A cloud's lifetime and how often its action repeats have no runtime field: scripts/threat.lua reads them from here.
local clouds = {}
for name, smoke in pairs(data.raw["smoke-with-trigger"] or {}) do
  clouds[name] = {duration = smoke.duration, cooldown = smoke.action_cooldown or 30}
end
data:extend({{type = "mod-data", name = "ai-engineer-clouds", data_type = "ai-engineer.clouds", data = clouds}})
