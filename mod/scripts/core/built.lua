-- The buildings the engineer put up, by unit number (`rec.built`: on every planet), and the same grouped by the surface they stand on and
-- by type (`rec.built_index`), so that who wants its drills or chests doesn't walk every belt and wall: the one place that writes both.
-- What the readers here give is the surface the engineer stands on, so that no caller has to compare it (none without a body);
-- `everywhere` is for who really wants every planet's. (`rec.built[unit]` only answers whether one building is its own; `check` refuses a
-- walk over it outside this file.) A building's type, name and surface never change, so they are read once, as it is added.
-- Every group keeps rec.built's own order, which the order of a decision's lists comes from.
-- The groups are made again when rec.built is another table or holds another number of entries than they know (an older save's
-- first use; a test writing rec.built itself). Groups are read, never written, by callers.
local containers = require("scripts.core.containers")

local M = {}

-- What the autopilot's survey reads (auto/autopilot_survey.lua): the rest (belts, pipes, walls) it never looks at.
local SURVEYED = {["mining-drill"] = true, furnace = true, ["assembling-machine"] = true, inserter = true, ["electric-pole"] = true,
  ["ammo-turret"] = true, container = true, ["logistic-container"] = true, boiler = true, generator = true, lab = true}
local PRUNE_EVERY = 600
local NONE = {}
local EMPTY = {all = NONE, surveyed = NONE, types = NONE}

local function put(index, unit, entity)
  local t, surface = entity.type, entity.surface_index
  local on = index.on[surface]
  if not on then on = {all = {}, surveyed = {}, types = {}} index.on[surface] = on end
  local of = on.types[t]
  if not of then of = {} on.types[t] = of end
  of[unit], on.all[unit] = entity, entity
  if SURVEYED[t] then on.surveyed[unit] = entity end
  index.kind[unit], index.name[unit], index.at[unit] = t, entity.name, surface
end

-- The index, if it is rec.built's. (One without `on` is of a save from before the surfaces were told apart.)
local function known(rec)
  local index = rec.built_index
  return index and index.on and index.of == rec.built and index or nil
end

local function index_of(rec)
  -- (A table of its own even while empty: a shared placeholder kept in storage is another table after a load, and the joining peer
  -- alone would make the groups again.)
  rec.built = rec.built or {}
  local built = rec.built
  local index = known(rec)
  if index and index.n == table_size(built) then return index end
  index = {of = built, n = 0, on = {}, kind = {}, name = {}, at = {}, pruned = game.tick}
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

-- The groups of the surface the engineer stands on, and the index.
local function here(rec)
  local index, e = index_of(rec), rec.entity
  return e and e.valid and index.on[e.surface_index] or EMPTY, index
end

-- Whether the building with unit number `unit` is one the engineer put up.
function M.own(rec, unit) return (rec.built or {})[unit] ~= nil end
-- Whether any engineer put `entity` up.
function M.anyones(entity)
  for _, rec in pairs(storage.engineers) do
    if M.own(rec, entity.unit_number) then return true end
  end
  return false
end
-- That building, or nil when `unit` isn't one of its.
function M.get(rec, unit) return (rec.built or {})[unit] end

-- A building of the engineer's came to exist (placed, a ghost revived, adopted from an older save).
function M.add(rec, entity)
  rec.built = rec.built or {}
  local unit = entity.unit_number
  local index = known(rec)
  local new = rec.built[unit] == nil
  rec.built[unit] = entity
  if index and new then
    put(index, unit, entity)
    index.n, index.added = index.n + 1, (index.added or 0) + 1
  end
end

-- For who keeps a list made from these: the same two answers, and no building has come to it since (rec.built written past
-- M.add, by a test or an older version, makes another index).
function M.stamp(rec)
  local index = index_of(rec)
  return index, index.added or 0
end

-- It is gone.
function M.remove(rec, unit)
  if not (rec.built and rec.built[unit] ~= nil) then return end
  rec.built[unit] = nil
  if storage.drill_ore then storage.drill_ore[unit] = nil end
  local index = known(rec)
  local t = index and index.kind[unit]
  if not t then return end
  local on = index.on[index.at[unit]]
  on.types[t][unit], on.all[unit], on.surveyed[unit] = nil, nil, nil
  index.kind[unit], index.name[unit], index.at[unit] = nil, nil, nil
  index.n = index.n - 1
end

local function spot(entity) return entity.surface_index .. "|" .. entity.position.x .. "," .. entity.position.y end

-- `old`, one of an engineer's, is being built over (a player's hand, on_pre_build) or has just been mined (a fast replace by
-- robots raises that for the old one, then the new one's build, in one tick): noted for `replaced`, for this tick only, so
-- that nothing outlives the action (a mark that is cancelled, a building mined or destroyed and another put there later).
function M.replacing(old)
  if not (old and old.valid and old.unit_number) then return end
  for id, rec in pairs(storage.engineers) do
    if (rec.built or {})[old.unit_number] == old then
      storage.replacing = storage.replacing or {}
      for key, note in pairs(storage.replacing) do
        if note.tick ~= game.tick then storage.replacing[key] = nil end
      end
      storage.replacing[spot(old)] = {old = old, unit = old.unit_number, owner = id, type = old.type, tick = game.tick}
    end
  end
end

-- `new` was built by a player or a robot: where it took the place of an engineer's building, in this tick, it is the
-- engineer's now. (A plain chest and a logistic one are one chest: upgraded into each other, it is still the engineer's.)
function M.replaced(new)
  if not (storage.replacing and new and new.valid and new.unit_number) then return end
  local key = spot(new)
  local note = storage.replacing[key]
  if not note or note.old.valid then return end
  storage.replacing[key] = nil
  local rec = storage.engineers[note.owner]
  if note.tick == game.tick and rec and (rec.built or {})[note.unit] and (new.type == note.type or containers.is_chest(new.type) and containers.CHEST_SET[note.type]) then
    M.remove(rec, note.unit)
    M.add(rec, new)
  end
end

-- The engineer's buildings of type `t` here, by unit number (also ones no longer valid: check).
function M.of(rec, t)
  return here(rec).types[t] or NONE
end

-- All of them here, of every type.
function M.here(rec)
  return here(rec).all
end

-- The first it built here of those that stand, or nil. `surface` (an index): there instead of where it stands.
function M.first(rec, surface)
  local on = surface and index_of(rec).on[surface] or not surface and here(rec) or EMPTY
  for _, entity in pairs(on.all) do
    if entity.valid then return entity end
  end
end

-- Every building of its on every planet.
function M.everywhere(rec)
  return rec.built or NONE
end

-- What the survey reads: the buildings of its types here, and each one's type and name by unit number.
function M.surveyed(rec)
  local on, index = here(rec)
  return on.surveyed, index.kind, index.name
end

local function drop_gone(rec)
  for unit, entity in pairs(rec.built or NONE) do
    if not entity.valid then M.remove(rec, unit) end
  end
end

-- Drops what is gone, now and then: the types and the planets nobody walks every pass.
function M.prune(rec)
  local index = index_of(rec)
  if game.tick - index.pruned < PRUNE_EVERY then return end
  index.pruned = game.tick
  drop_gone(rec)
end

-- A surface is deleted or cleared, and what stands on it with it (asked before it goes): another one may get its index at once.
function M.forget_surface(surface)
  for _, rec in pairs(storage.engineers) do
    local index = index_of(rec)
    for unit in pairs(index.on[surface] and index.on[surface].all or NONE) do M.remove(rec, unit) end
    index.on[surface] = nil
  end
end

return M
