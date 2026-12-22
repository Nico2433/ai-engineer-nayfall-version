-- The once-per-load prototype memos, filled a slice a tick after a load (the first use would otherwise build
-- them all in one tick, seconds of prototype reads). Only pure memos are touched and no game state is written,
-- so peers may be at different slices (a player who just joined) and still compute the same: whatever a
-- memo still lacks when it's needed, its owner builds then.
local util = require("scripts.core.util")
local core_proto = require("scripts.core.proto")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local imports = require("scripts.knowledge.imports")
local F = require("scripts.knowledge.world_facts")
local profile = require("scripts.knowledge.world_profile")
local kit = require("scripts.combat.kit")
local M = {}

-- About this many prototype names a tick.
local SLICE = 350

local function engineer()
  local id = util.engineer_order()[1]
  local e = id and storage.engineers[id].entity
  return e and e.valid and e or nil
end

-- Each does one slice and returns whether it is complete, in the order they are run.
local WARMERS = {
  function() return F.protos_step(SLICE) end,
  function() return profile.warm(SLICE) end,
  function() return reach.warm(SLICE) end,
  function() return sources.warm(SLICE) end,
  function() return core_proto.warm(SLICE) end,
  kit.warm,
  -- (Each engineer's surface's recipe structure.)
  function()
    local e = engineer()
    return not e or imports.warm(e.surface, SLICE)
  end,
  -- (What that surface's map generation gives, and where else things come from.)
  function()
    local e = engineer()
    if e then imports.unplaced(e.surface) end
    return true
  end,
  function()
    local e = engineer()
    if e then imports.from_map(e.surface) end
    return true
  end,
  function()
    local e = engineer()
    if e then imports.others(e.surface) end
    return true
  end,
}

local at = 1
function M.tick()
  local warm = WARMERS[at]
  if warm and warm() then at = at + 1 end
end

return M
