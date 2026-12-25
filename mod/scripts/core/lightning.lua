-- Where and when lightning strikes (mod data of the planets that have it), and the rods against it: facts both the storm's
-- reactions (combat/storm.lua) and the trip back to a corpse (crew/corpse.lua) ask.
local proto = require("scripts.core.proto")
local util = require("scripts.core.util")
local M = {}

local OPEN_WALK = 30 -- tiles: further than this with no rod in hand is better walked after dawn

local function lightning(surface)
  local md = prototypes.mod_data["ai-engineer-storms"]
  local planet = surface.planet and surface.planet.name
  return md and planet and md.data[planet] or nil
end
function M.stormy(surface) return lightning(surface) ~= nil end

-- Whether lightning strikes now: in the dark half, between dusk and dawn (daytime 0 is noon), unless its planet has it otherwise.
function M.strikes(surface)
  local l, t = lightning(surface), surface.daytime
  if not l then return false end
  if t >= surface.dusk and t <= surface.dawn then return l.night > 0 end
  return l.day > 0
end

local items
function M.rod_items()
  if not items then
    items = proto.item_names(function(_, placed) return placed and placed.type == "lightning-attractor" end)
  end
  return items
end

function M.held_rod(e)
  for _, name in ipairs(M.rod_items()) do
    if e.get_item_count(name) > 0 then return name end
  end
end

-- Whether a walk of its own from where `e` stands to `to` had better wait for dawn: lightning strikes now and stops by day,
-- there is no rod in hand, and the way is a long one.
function M.waits_for_dawn(e, to)
  local l = lightning(e.surface)
  if not (l and l.day == 0 and M.strikes(e.surface)) or util.distance(e.position, to) <= OPEN_WALK then return false end
  return M.held_rod(e) == nil
end

return M
