-- The one kept look at every chest, drill and lab of a force on a surface, for whoever looks past a short radius: a search of
-- the whole surface costs milliseconds however little it finds, counting in what it found next to nothing.
local containers = require("scripts.core.containers")
local TYPES = {"container", "logistic-container", "mining-drill", "lab"}
local KEPT = {}
for _, t in ipairs(TYPES) do KEPT[t] = true end
local LOOK = 600 -- ticks a look is kept at most (a script may build or remove one without raising an event)

local M = {}

-- The force's buildings of `type` (one of TYPES) on the surface, by unit number: one search for all of them, kept LOOK ticks or
-- until one is built or lost. Read, never written, by callers.
function M.of(surface, force, type)
  storage.standing = storage.standing or {}
  local key = surface.index .. "|" .. force.index
  local kept = storage.standing[key]
  if not (kept and kept[type]) or game.tick - kept.at >= LOOK then
    kept = {at = game.tick}
    for _, t in ipairs(TYPES) do kept[t] = {} end
    for _, m in ipairs(surface.find_entities_filtered{type = TYPES, force = force}) do
      local list = kept[m.type]
      list[#list + 1] = m
    end
    for _, t in ipairs(TYPES) do table.sort(kept[t], function(a, b) return a.unit_number < b.unit_number end) end
    storage.standing[key] = kept
  end
  local list, n = kept[type], 0
  for i = 1, #list do
    local m = list[i]
    list[i] = nil
    if m.valid then n = n + 1 list[n] = m end
  end
  return list
end

-- On build, mine and death: the next reader looks again.
function M.changed(entity)
  if not (entity and entity.valid) then return end
  if KEPT[entity.type] then storage.standing = nil end
  if containers.is_chest(entity.type) then storage.chest_rev = M.chest_rev() + 1 end
end

-- Moves with every chest built, mined or destroyed.
function M.chest_rev() return storage.chest_rev or 0 end

return M
