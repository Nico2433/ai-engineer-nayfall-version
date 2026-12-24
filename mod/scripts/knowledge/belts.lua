-- Following standing belts: THE one reading of what comes next on a belt, both ends of an underground pair being
-- neighbours. A splitter is a belt like any other here: a caller that stops at one says so.

local M = {}

-- What `b` hands its items on to: an underground entrance its exit (none while it has no partner).
function M.ahead(b)
  if b.type == "underground-belt" and b.belt_to_ground_type == "input" then return {b.underground_belt_neighbour} end
  return b.belt_neighbours.outputs
end

-- What feeds `b`: an underground exit its entrance.
function M.behind(b)
  if b.type == "underground-belt" and b.belt_to_ground_type == "output" then return {b.underground_belt_neighbour} end
  return b.belt_neighbours.inputs
end

return M
