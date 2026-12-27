-- The once-per-load prototype memos, built ahead: the first use would otherwise build them all in one tick, a second
-- or more of prototype reads, and keep-busy asks within half a second of a load. What only prototypes make is built
-- while the save loads (M.load, behind the loading screen); what needs the game, a slice a tick after, and what
-- needs an engineer's surface once there is an engineer (a new world has none at load). Only pure
-- memos are touched and no game state is written, so peers may be at different slices (a new game has no load) and
-- still compute the same: whatever a memo still lacks when it's needed, its owner builds then.
local util = require("scripts.core.util")
local core_proto = require("scripts.core.proto")
local smelter = require("scripts.core.smelter")
local labs = require("scripts.core.labs")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local machines = require("scripts.knowledge.plan_machines")
local imports = require("scripts.knowledge.imports")
local F = require("scripts.knowledge.world_facts")
local profile = require("scripts.knowledge.world_profile")
local kit = require("scripts.combat.kit")
local M = {}

-- About this many prototype names a tick.
local SLICE = 350

-- The first engineer's body. (Not util.engineer_order, which may write what it keeps: this is asked every tick while there
-- is none, by some peers and not others.)
local function engineer()
  local id
  for k in pairs(storage.engineers or {}) do id = math.min(k, id or k) end
  local e = id and storage.engineers[id].entity
  return e and e.valid and e or nil
end

-- The memos of prototypes alone: each does a slice of `budget` (all when nil) and returns whether it is complete.
local PROTOTYPES = {F.protos_step, profile.warm, reach.warm, sources.warm, core_proto.warm, kit.warm, smelter.warm}

local at = 1

-- (From on_load: no `game` and no writes to `storage`; every peer runs it, one joining too.)
function M.load()
  for _, warm in ipairs(PROTOTYPES) do
    while not warm() do end
  end
  while not labs.ladder_step() do end
  while not machines.warm() do end
  at = #PROTOTYPES + 1
end

-- Each does one slice and returns whether it is complete, in the order they are run: a new game's prototype memos
-- (built already after a load), then what needs the game, the surface's first (a choice asks for them).
local WARMERS = {}
for i, warm in ipairs(PROTOTYPES) do WARMERS[i] = function() return warm(SLICE) end end
-- (Which machines stand where, first: the recipe structure reads it.)
WARMERS[#WARMERS + 1] = function() return machines.standing(SLICE) ~= nil end
-- (A new game's machine tables after that: a first choice makes what it needs of them; a goal asked for would make them all.)
WARMERS[#WARMERS + 1] = function() return machines.warm(SLICE) end
-- (A new game's science ladder last: keep-busy's first choices ask for the surface's memos, and for it only once research comes.)
WARMERS[#WARMERS + 1] = function() return labs.ladder_step(SLICE) end

-- The first engineer's surface's, in this order, once the memos of prototypes and the machines' places are built.
local SURFACE = {
  -- (Its recipe structure; a recipe is cheaper to read than the rest, and the first choice comes about twenty ticks
  -- after a load.)
  function(surface) return imports.warm(surface, SLICE * 4) end,
  -- (What its map generation gives, and where else things come from.)
  function(surface) imports.unplaced(surface) return true end,
  function(surface) imports.from_map(surface) return true end,
  function(surface) return imports.warm_others(surface, SLICE) end,
}
local surface_at = 1

function M.tick()
  -- (Waited for, not passed: without an engineer yet the first plan would build them all in its tick.)
  local first = at > #PROTOTYPES + 1 and SURFACE[surface_at]
  local e = first and engineer()
  if e then
    if first(e.surface) then surface_at = surface_at + 1 end
    return
  end
  local warm = WARMERS[at]
  if warm and warm() then at = at + 1 end
end

return M
