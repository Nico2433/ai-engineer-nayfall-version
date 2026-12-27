-- GROUND: what keeps a building from standing on a spot. It gathers the facts, asks job/ground_decide and words its no. It takes nothing
-- away, writes nothing and tells nobody.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local D = require("scripts.job.ground_decide")

local M = {}

local PASSABLE = {}
for _, t in ipairs(geometry.PASSABLE) do PASSABLE[t] = true end

-- What stands there, as facts: what the building would collide with.
local function things(surface, part, proto)
  local out = {}
  if not proto then return out end
  for _, x in ipairs(geometry.in_the_way(surface, proto, part.position, part.direction or 0)) do
    if not PASSABLE[x.type] then out[#out + 1] = {entity = x, type = x.type, name = x.name, box = x.bounding_box} end
  end
  return out
end

-- part = {name, position, direction (0-3)}; `row`: of ground_decide.ROWS. Returns D.decide's answer.
function M.at(rec, part, row)
  local r, surface = D.ROWS[row], rec.entity.surface
  local proto = prototypes.entity[part.name]
  local f = {refused = true, things = things(surface, part, proto)}
  if r.water and proto and not f.things[1] then
    f.water = surface.count_tiles_filtered{area = geometry.footprint(proto, part.position, part.direction or 0),
      collision_mask = "water_tile"} > 0
  end
  local answer = D.decide(f, row)
  answer.surface, answer.position = surface, part.position
  return answer
end

-- An answer's no as a sentence, or nil.
function M.said(answer)
  local no = answer.no
  if no == "taken" then return geometry.areas(answer.things) end
  if no == "water" then return "water" end
  if no == "refused" then
    local tile = util.tile(answer.surface, answer.position.x, answer.position.y)
    return tile and ("ground it can't stand on (" .. tile.name .. ")") or "ground the game hasn't made yet"
  end
end

return M
