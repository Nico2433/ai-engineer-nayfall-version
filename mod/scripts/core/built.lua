-- The buildings the engineer put up, by unit number (`rec.built`), and the same grouped by type (`rec.built_index`), so that who wants
-- its drills or chests doesn't walk every belt and wall: the one place that writes both. A building's type and name never change, so
-- they are read once, as it is added. Every group keeps rec.built's own order, which the order of a decision's lists comes from.
-- The groups are made again when rec.built is another table or holds another number of entries than they know (an older save's
-- first use; a test writing rec.built itself). Groups are read, never written, by callers.
local M = {}

-- What the autopilot's survey reads (auto/autopilot_survey.lua): the rest (belts, pipes, walls) it never looks at.
local SURVEYED = {["mining-drill"] = true, furnace = true, ["assembling-machine"] = true, inserter = true, ["electric-pole"] = true,
  ["ammo-turret"] = true, container = true, boiler = true, generator = true, lab = true}
local PRUNE_EVERY = 600
local NONE = {}

local function put(index, unit, entity)
  local t = entity.type
  local of = index.types[t]
  if not of then of = {} index.types[t] = of end
  of[unit] = entity
  index.kind[unit], index.name[unit] = t, entity.name
  local group = SURVEYED[t] and index.surveyed or index.others
  group[unit] = entity
end

local function index_of(rec)
  -- (A table of its own even while empty: a shared placeholder kept in storage is another table after a load, and the joining peer
  -- alone would make the groups again.)
  rec.built = rec.built or {}
  local built = rec.built
  local index = rec.built_index
  if index and index.of == built and index.n == table_size(built) then return index end
  index = {of = built, n = 0, types = {}, kind = {}, name = {}, surveyed = {}, others = {}, pruned = game.tick}
  for unit, entity in pairs(built) do
    if entity.valid then
      put(index, unit, entity)
      index.n = index.n + 1
    else
      built[unit] = nil
    end
  end
  rec.built_index = index
  return index
end

-- A building of the engineer's came to exist (placed, a ghost revived, adopted from an older save).
function M.add(rec, entity)
  rec.built = rec.built or {}
  local unit = entity.unit_number
  local index = rec.built_index
  local new = rec.built[unit] == nil
  rec.built[unit] = entity
  if index and index.of == rec.built and new then
    put(index, unit, entity)
    index.n = index.n + 1
  end
end

-- It is gone.
function M.remove(rec, unit)
  if not (rec.built and rec.built[unit] ~= nil) then return end
  rec.built[unit] = nil
  if storage.drill_ore then storage.drill_ore[unit] = nil end
  local index = rec.built_index
  local t = index and index.of == rec.built and index.kind[unit]
  if not t then return end
  index.types[t][unit], index.kind[unit], index.name[unit], index.surveyed[unit], index.others[unit] = nil, nil, nil, nil, nil
  index.n = index.n - 1
end

-- The engineer's buildings of type `t`, by unit number (also ones no longer valid: check).
function M.of(rec, t)
  return index_of(rec).types[t] or NONE
end

-- What the survey reads: the buildings of its types, and each one's type and name by unit number.
function M.surveyed(rec)
  local index = index_of(rec)
  return index.surveyed, index.kind, index.name
end

-- Drops what is gone among the types nobody walks every pass, now and then.
function M.prune(rec)
  local index = index_of(rec)
  if game.tick - index.pruned < PRUNE_EVERY then return end
  index.pruned = game.tick
  for unit, entity in pairs(index.others) do
    if not entity.valid then M.remove(rec, unit) end
  end
end

return M
