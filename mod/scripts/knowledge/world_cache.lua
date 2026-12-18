-- World cache: the static and dynamic profile caches in storage, their stale marks and revisions.
local util = require("scripts.core.util")
local F = require("scripts.knowledge.world_facts")
local static_facts = F.static_facts
local M = {}
local W -- (the world facade: static, profile and status are read through it when called)
function M.init(facade) W = facade end

-- Caches (B2b), all in storage and on game ticks, so every peer has the same:
-- - storage.world_static[surface index]: the static part. Cleared when the mods change and when the surface
--   is deleted or cleared; not kept while fewer than 49 chunks (7x7) around home are generated.
-- - storage.world_dynamic[force index][surface index][center tile "|" engineer id]: {dynamic, status, till, stale}, kept
--   DYNAMIC_TICKS (5 game minutes), stale once research finishes or is reversed (control.lua) or the
--   engineer changes surface (poll). Recomputed only inside the `world` op and /ai world (RCON and commands
--   run in a tick on every peer). Goals and the autopilot never read these.
-- - storage.world_rev[force index][surface index]: bumped when a stale mark is set and when a recomputed
--   status differs from the one before; poll returns it as `world_rev` for the engineer's force and surface.
local DYNAMIC_TICKS = 18000
local NEAR = 16

local function tile_key(center) return math.floor(center.x) .. "," .. math.floor(center.y) end

local function bump(force_index, surface_index)
  storage.world_rev = storage.world_rev or {}
  local by_force = storage.world_rev[force_index] or {}
  storage.world_rev[force_index] = by_force
  by_force[surface_index] = (by_force[surface_index] or 0) + 1
end

-- The revision of `force`'s dynamic facts on `surface` (0 before anything changed).
function M.rev(force, surface)
  local by_force = storage.world_rev and storage.world_rev[force.index]
  return by_force and by_force[surface.index] or 0
end

-- Marks `force`'s cached dynamic facts stale (on `surface`, or every surface) and bumps their revision.
function M.stale(force, surface)
  local by_force = storage.world_dynamic and storage.world_dynamic[force.index] or {}
  if surface then
    for _, c in pairs(by_force[surface.index] or {}) do c.stale = true end
    bump(force.index, surface.index)
  else
    for _, by_center in pairs(by_force) do
      for _, c in pairs(by_center) do c.stale = true end
    end
    -- (Every surface, asked about yet or not: few, and the app compares the number only.)
    for _, s in pairs(game.surfaces) do bump(force.index, s.index) end
  end
end

-- Forgets a deleted or cleared surface's cached facts (every force), and bumps their revisions.
function M.forget_surface(surface_index)
  if storage.world_static then storage.world_static[surface_index] = nil end
  for fi, by_force in pairs(storage.world_dynamic or {}) do
    if by_force[surface_index] then by_force[surface_index] = nil; bump(fi, surface_index) end
  end
end

-- After the mods changed: nothing cached is trusted, and every revision moves on.
function M.reset()
  storage.world_static = {}
  storage.world_dynamic = {}
  storage.world_rev = storage.world_rev or {}
  for fi, by_force in pairs(storage.world_rev) do
    for si in pairs(by_force) do bump(fi, si) end
  end
end

-- Whether the 7x7 chunks around `center` are generated (the static part is cached only then).
local function chunks_ready(surface, center)
  local cx, cy = math.floor(center.x / 32), math.floor(center.y / 32)
  for dx = -3, 3 do
    for dy = -3, 3 do
      if not surface.is_chunk_generated({cx + dx, cy + dy}) then return false end
    end
  end
  return true
end

-- The static part for `surface`, from the cache when there.
function M.static(surface, center)
  storage.world_static = storage.world_static or {}
  local s = storage.world_static[surface.index]
  if s then return s end
  s = static_facts(surface)
  if chunks_ready(surface, center) then storage.world_static[surface.index] = s end
  return s
end

-- The profile with its status text, from the caches when they're fresh: what the world op answers.
-- (`engineer`: the asking engineer's id, for held seeds; part of the cache key, so engineers never see each other's inventory.)
function M.get(force, surface, center, engineer)
  center = util.pos(center)
  local static = W.static(surface, center)
  storage.world_dynamic = storage.world_dynamic or {}
  local by_force = storage.world_dynamic[force.index] or {}
  storage.world_dynamic[force.index] = by_force
  local by_center = by_force[surface.index] or {}
  by_force[surface.index] = by_center
  local key = tile_key(center) .. "|" .. tostring(engineer or "-")
  local c = by_center[key]
  -- An engineer with no home asks about wherever it stands: an answer computed for a spot within NEAR tiles of it still holds
  -- (the profile reads ranges of hundreds of tiles), so walking or driving doesn't recompute it (6 ms) every call.
  if not (c and not c.stale and game.tick < c.till) then
    for _, o in pairs(by_center) do
      if not o.stale and game.tick < o.till and o.engineer == engineer and o.center and util.distance(o.center, center) <= NEAR then c = o break end
    end
  end
  if c and not c.stale and game.tick < c.till then
    return {surface = surface.name, planet = surface.planet and surface.planet.name or nil, center = c.center or center,
      static = static, dynamic = c.dynamic}, c.status
  end
  local p = W.profile(force, surface, center, static, engineer)
  local status = W.status(p)
  if c and c.status ~= status and not c.stale then bump(force.index, surface.index) end
  for k, old in pairs(by_center) do
    if game.tick >= old.till then by_center[k] = nil end
  end
  by_center[key] = {dynamic = p.dynamic, status = status, till = game.tick + DYNAMIC_TICKS, center = center, engineer = engineer}
  return p, status
end


return M
