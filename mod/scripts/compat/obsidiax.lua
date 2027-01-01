-- Obsidiax (https://mods.factorio.com/mod/obsidiax): tips, and lava heating for our engineer's builds.
--
-- Tips: Obsidiax ships no Tips and Tricks, so these are short facts read from its 1.0.30 code and prototypes.
--
-- Heating: Obsidiax's control.lua (1.0.30: handle_built, handle_removed and the "Heat entities" part of on_tick)
-- puts a hidden 800° heater (obsidiax-heat-pipe) under every building a player or robot builds within 4 tiles of
-- lava (Chebyshev, from the building's position) and keeps it hot. It ignores script_raised_built, so our
-- engineer's buildings froze by lava. `built`, `removed` and `tick` do the same for our builds, in our own
-- storage (Obsidiax's is its own). Tied to the versions whose control.lua was read (1.0.31's is 1.0.30's): with another the heating is off (logged once per load)
-- and tick removes the heaters we made, one a tick.
local M = {name = "obsidiax"}

local VERSIONS = {["1.0.30"] = true, ["1.0.31"] = true}
local HEATER = "obsidiax-heat-pipe"
local HOT = 800

local version = script.active_mods["obsidiax"]
local heating = VERSIONS[version] == true
if not heating then
  log("AI Engineer: Obsidiax " .. tostring(version) .. " is loaded, but heating our engineer's builds by lava is "
    .. "tied to Obsidiax 1.0.30 and 1.0.31 (scripts/compat/obsidiax.lua): off")
end

-- Obsidiax's is_obsidiax: the obsidiax surface, or nauvis under Space Is Fake with its map set to obsidiax.
local function is_obsidiax(surface)
  if not (surface and surface.valid) then return false end
  if surface.name == "obsidiax" then return true end
  local sif = settings.startup["sif-map"]
  return surface.name == "nauvis" and script.active_mods["space-is-fake"] ~= nil and sif ~= nil and sif.value == "obsidiax"
end

-- Obsidiax's is_near_lava: a lava tile within 4 tiles of the position's tile, either way on each axis.
local function near_lava(surface, position)
  if not (surface and surface.valid) then return false end
  local px, py = math.floor(position.x), math.floor(position.y)
  -- (The 9x9 tiles around it in one call: farm sites ask this of up to a thousand spots.)
  return surface.count_tiles_filtered{name = "lava", area = {{px - 4, py - 4}, {px + 5, py + 5}}, limit = 1} > 0
end

---------------------------------------------------------------------------
-- Tips

local TIPS = {
  {id = "ai-engineer-obsidiax-planting", title = "Grown, not mined",
    text = "No ore patches: iron, copper and wood grow on rock plants (iron-rock-tree, copper-rock-tree, " ..
      "wood-rock-tree) in 5 minutes; a grown iron-rock-tree gives iron-rock-bacteria. The " ..
      "obsidiax-agricultural-tower plants rock seeds around itself and harvests them."},
  {id = "ai-engineer-obsidiax-seeds", title = "Rock seeds from lava",
    text = "Rock seeds (iron-rock-seed, copper-rock-seed, wood-rock-seed) are made from 1000 lava each in the " ..
      "obsidiax-ice-foundry, after researching rocks-iron-copper."},
  {id = "ai-engineer-obsidiax-bacteria", title = "Fresh rock bacteria",
    text = "Rock bacteria turn into stone 5 minutes after harvest, so smelt them fresh: 5 in a furnace give 1-3 " ..
      "plates (iron-bacteria-raw, after obsidiax-welcome), and once researched, 5 in the obsidiax-foundry give " ..
      "1-10 plates and 5 obsidian cubes."},
  {id = "ai-engineer-obsidiax-cubes", title = "Obsidian cubes",
    text = "The obsidiax-obsidian-cube is the fuel of the obsidiax-foundry, the obsidiax-ice-foundry and the " ..
      "obsidiax-agricultural-tower, and the science the obsidiax-lab consumes."},
  {id = "ai-engineer-obsidiax-cold", title = "The cold",
    text = "Machines freeze away from heat. Anything built within 4 tiles of lava is kept warm; elsewhere heat it " ..
      "with heat pipes from a heat source."},
  -- (Obsidiax 1.0.30's on_tower_mined_plant: a tower's harvest on frozen-obsidiax-tile or -foundation.)
  {id = "ai-engineer-obsidiax-ice", title = "Ice from towers",
    text = "Rock plants a tower harvests on frozen ground also give 1 ice each (a water source: melt it in the " ..
      "obsidiax-ice-foundry); hand harvesting doesn't."},
}

function M.tips(surface)
  return is_obsidiax(surface) and TIPS or nil
end

---------------------------------------------------------------------------
-- Farm sites (farm.lua): our builds by lava are heated (below), and a tower's harvest on frozen ground also
-- gives ice (Obsidiax's on_tower_mined_plant), so cells on frozen tiles count double.

local util = require("scripts.core.util")
local FROZEN = {["frozen-obsidiax-tile"] = true, ["frozen-obsidiax-foundation"] = true}

function M.heats_on(surface) return heating and is_obsidiax(surface) end

function M.heats(surface, name, position)
  return M.heats_on(surface) and near_lava(surface, position)
end

function M.site_bonus(surface, tower, cells)
  if not is_obsidiax(surface) then return 0 end
  local n = 0
  for _, c in ipairs(cells) do
    local tile = util.tile(surface, c.x, c.y)
    if tile and FROZEN[tile.name] then n = n + 1 end
  end
  return n
end

---------------------------------------------------------------------------
-- Heating

-- {entries = unit -> {parent, heater, hunit (the heater's unit number)} or {pipe}, keys = {unit...} (Obsidiax's
-- round-robin list), index, heaters = heater unit -> building unit}. Made on the first build here. A building
-- whose spot already had someone else's heater (Obsidiax's own, left by a building ours replaced) is recorded
-- with heater nil: if that heater goes, tick puts ours there.
local function state(make)
  local s = storage.compat_obsidiax
  if not s and make then
    s = {entries = {}, keys = {}, index = 1, heaters = {}}
    storage.compat_obsidiax = s
  end
  return s
end

local function add_key(s, unit)
  for _, k in ipairs(s.keys) do if k == unit then return end end
  s.keys[#s.keys + 1] = unit
end

local function remove_key(s, unit)
  for i, k in ipairs(s.keys) do
    if k == unit then table.remove(s.keys, i); return end
  end
end

-- Forgets the entry and destroys its heater (only ever ours).
local function drop(s, unit)
  local entry = s.entries[unit]
  if entry then
    if entry.hunit then s.heaters[entry.hunit] = nil end
    if entry.heater and entry.heater.valid then entry.heater.destroy() end
    s.entries[unit] = nil
  end
  remove_key(s, unit)
end

local function give(s, unit, entry, heater)
  heater.temperature = HOT
  entry.heater, entry.hunit = heater, heater.unit_number
  s.heaters[heater.unit_number] = unit
end

-- Keeps the building's spot heated: its heater at 800°; without one, a heater of ours whose building is gone
-- is taken over, an empty spot gets a new one (Obsidiax's handle_built), and someone else's (Obsidiax's) is
-- left to heat it.
local function warm(s, unit, entry)
  local heater = entry.heater
  if heater and heater.valid then heater.temperature = HOT; return end
  if entry.hunit then s.heaters[entry.hunit] = nil end
  entry.heater, entry.hunit = nil, nil
  local parent = entry.parent
  local existing = parent.surface.find_entities_filtered{name = HEATER, position = parent.position}
  if #existing == 0 then
    local new = parent.surface.create_entity{name = HEATER, position = parent.position, force = parent.force,
      create_build_effect_smoke = false}
    if new and new.valid then give(s, unit, entry, new) end
    return
  end
  for _, other in ipairs(existing) do
    local old = s.heaters[other.unit_number]
    local was = old and s.entries[old]
    if old and old ~= unit and not (was and was.parent and was.parent.valid) then
      if was then s.entries[old] = nil; remove_key(s, old) end
      give(s, unit, entry, other)
      return
    end
  end
end

-- Obsidiax's handle_built for our engineer's builds.
function M.built(entity)
  if not heating or not (entity and entity.valid) or not is_obsidiax(entity.surface) then return end
  local unit = entity.unit_number
  if not unit or not near_lava(entity.surface, entity.position) then return end
  local s = state(true)
  if entity.type == "heat-pipe" then
    entity.temperature = HOT
    s.entries[unit] = {pipe = entity}
  else
    local entry = {parent = entity}
    s.entries[unit] = entry
    warm(s, unit, entry)
  end
  add_key(s, unit)
end

-- Obsidiax's handle_removed: the building's heater goes with it (picked up, mined, died).
function M.removed(unit)
  local s = state()
  if s then drop(s, unit) end
end

-- Obsidiax's on_tick "Heat entities": one entry a tick, its spot kept heated while its building stands near
-- lava, else dropped with its heater. With heating off (another Obsidiax version than the one this copies),
-- only the dropping: one entry a tick until none is left.
function M.tick()
  local s = state()
  if not s then return end
  local keys = s.keys
  if #keys == 0 then
    if not heating then storage.compat_obsidiax = nil end
    return
  end
  if s.index > #keys then s.index = 1 end
  local unit = keys[s.index]
  local entry = s.entries[unit]
  local keep = false
  if heating and entry and entry.parent then
    local parent = entry.parent
    if parent.valid and near_lava(parent.surface, parent.position) then
      warm(s, unit, entry)
      keep = true
    end
  elseif heating and entry and entry.pipe then
    local pipe = entry.pipe
    if pipe.valid and near_lava(pipe.surface, pipe.position) then
      pipe.temperature = HOT
      keep = true
    end
  end
  if keep then s.index = s.index + 1 else drop(s, unit) end
end

return M
