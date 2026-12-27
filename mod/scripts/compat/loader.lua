-- Compat packs (docs/decisions.md, "General logic first; planet-specific knowledge in optional compat packs"):
-- what a supported mod needs that can't be read from prototypes or the map, one file per mod in this folder.
-- A pack is required only when its mod is active. script.active_mods is the same on every peer (a save only
-- loads with the same mods), so the same packs load everywhere. Packs register no events: control.lua and
-- jobs.lua call the hooks below, which do nothing when no pack is loaded.
--
-- A pack is a table with `name` (the mod's) and any of:
--   tips(surface) -> {{id, title, text}}: plain English tips for that surface's planet (its mod ships none)
--   built(entity): our engineer just placed `entity` (a script build, which some mods ignore)
--   removed(unit_number): our engineer just picked up the building with that unit number
--   tick(): every tick
--   keep_out() -> tiles, types: nothing of ours stands within that many tiles of a hostile thing of those types (0: off).
--     Every build asks it through util.kept_out.
--   boarding(vehicle) -> vehicle: our engineer is about to drive it or send it by remote; the entity as it is after
--   heats(surface, name, position) -> bool: the pack keeps `name` built there warm (Obsidiax: by lava)
--   heats_on(surface) -> bool: whether `heats` can be true anywhere on that surface (not given: it may)
--   site_bonus(surface, tower, cells) -> number: how much better a farm site is for this planet, given the
--     plantable cells' centers (Obsidiax: cells on frozen ground also give ice). General scoring stays neutral.
--   ride(surface) -> a one-way ride off that surface that the game's travel doesn't cover, or nil: {flight = ticks, planet() -> name,
--     has(force, surface), ready(force, surface) -> rockets {silo, hold}, refusal(force) -> why not, prepare(rocket) -> the silo that will
--     launch (nil: it couldn't be made), ready_wait = ticks it may take, is_ready(silo), launch(silo, rocket, character, destination) ->
--     bool: the rocket is used up, its hold's cargo in the character's pack}
local util = require("scripts.core.util")
local M = {}

local packs = {}
if script.active_mods["obsidiax"] then packs[#packs + 1] = require("scripts.compat.obsidiax") end
if script.active_mods["lignumis"] then packs[#packs + 1] = require("scripts.compat.lignumis") end
if script.active_mods["aai-programmable-vehicles"] then packs[#packs + 1] = require("scripts.compat.aai_vehicles") end

-- The names of the loaded packs, sorted.
function M.loaded()
  local names = {}
  for _, pack in ipairs(packs) do names[#names + 1] = pack.name end
  table.sort(names)
  return names
end

-- The packs' tips for the surface's planet: {{id, title, text}}, in pack order.
function M.tips(surface)
  local out = {}
  for _, pack in ipairs(packs) do
    if pack.tips then
      for _, tip in ipairs(pack.tips(surface) or {}) do out[#out + 1] = tip end
    end
  end
  return out
end

function M.built(entity)
  for _, pack in ipairs(packs) do
    if pack.built and entity.valid then pack.built(entity) end
  end
end

function M.removed(unit_number)
  if not unit_number then return end
  for _, pack in ipairs(packs) do
    if pack.removed then pack.removed(unit_number) end
  end
end

function M.keep_out()
  local range, types = 0, nil
  for _, pack in ipairs(packs) do
    if pack.keep_out then
      local r, t = pack.keep_out()
      if r > range then range, types = r, t end
    end
  end
  return range, types
end

function M.heats(surface, name, position)
  for _, pack in ipairs(packs) do
    if pack.heats and pack.heats(surface, name, position) then return true end
  end
  return false
end

-- Whether a pack might heat something on the surface by itself (M.heats): else only heat sources warm a building there.
function M.may_heat(surface)
  for _, pack in ipairs(packs) do
    if pack.heats and (not pack.heats_on or pack.heats_on(surface)) then return true end
  end
  return false
end

function M.site_bonus(surface, tower, cells)
  local n = 0
  for _, pack in ipairs(packs) do
    if pack.site_bonus then n = n + (pack.site_bonus(surface, tower, cells) or 0) end
  end
  return n
end

function M.ride(surface)
  for _, pack in ipairs(packs) do
    local ride = pack.ride and pack.ride(surface)
    if ride then return ride end
  end
end

function M.boarding(v)
  for _, pack in ipairs(packs) do
    if pack.boarding then v = pack.boarding(v) end
  end
  return v
end

function M.tick()
  for _, pack in ipairs(packs) do
    if pack.tick then pack.tick() end
  end
end

-- (core asks it: it can't require compat.)
util.keep_out = M.keep_out

return M
