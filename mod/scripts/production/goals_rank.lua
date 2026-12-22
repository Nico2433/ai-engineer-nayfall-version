-- Which of two ways to get an item the goal planner takes (goals_graph's choose).
local M = {}

-- The first technology in `list` that opens a planet (and that planet): research behind space travel isn't a clear way.
local travel = {}
function M.space_tech(list)
  for _, tech in ipairs(list) do
    if travel[tech] == nil then
      local place = false
      local proto = prototypes.technology[tech]
      for _, effect in ipairs(proto and proto.effects or {}) do
        if effect.type == "unlock-space-location" then place = effect.space_location; break end
      end
      travel[tech] = place
    end
    if travel[tech] then return tech, travel[tech] end
  end
end

-- How much stands in a way: its blockers (space travel alone counts as one), then what kind they are. An item's own recipe
-- stopped only by the engineer's limit (`ours`, no space travel) is the one to say, not a renamed variant behind space travel.
local function stops(o)
  local travel = M.space_tech(o.research)
  if not o.blockers[1] then
    if travel then return 1, 1 end
    return 0, 0
  end
  local kind = (travel or o.renamed) and 2 or 0
  for _, b in ipairs(o.blockers) do
    if not b.ours then kind = 2 end
  end
  return #o.blockers, kind
end

local function score(o)
  local n, kind = stops(o)
  return {n, kind, #o.research, o.renamed and 1 or 0, o.size}
end

function M.better(a, b)
  local sa, sb = score(a), score(b)
  for i = 1, #sa do
    if sa[i] ~= sb[i] then return sa[i] < sb[i] end
  end
  return false
end

return M
