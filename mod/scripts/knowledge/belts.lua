-- Following standing belts: THE one reading of what comes next on a belt, both ends of an underground pair being
-- neighbours. A splitter is a belt like any other here: a caller that stops at one says so.

local M = {}

-- What `b` hands its items on to: an underground entrance its exit (none while it has no partner).
function M.ahead(b)
  if b.type == "underground-belt" and b.belt_to_ground_type == "input" then return {b.underground_belt_neighbour} end
  return b.belt_neighbours.outputs
end

-- What feeds `b`: whatever goes or side-loads into it, and an underground exit its entrance too.
function M.behind(b)
  local back = b.belt_neighbours.inputs
  if b.type == "underground-belt" and b.belt_to_ground_type == "output" and b.underground_belt_neighbour then
    back[#back + 1] = b.underground_belt_neighbour
  end
  return back
end

-- The belts from `start` on, breadth first along `next_of` (M.ahead, M.behind or a caller's pick of them), as a list in the
-- order met, `start` first. `pass(b)`: whether `b` is walked at all. With `gap`, no further than that many belts past the
-- last one `visit(b)` said true of; with `most`, no more belts than that. A `visit` that says "stop" ends the walk there.
function M.walk(start, next_of, pass, visit, gap, most)
  if not (start and pass(start)) then return {} end
  local out, far, seen = {start}, {0}, {[start.unit_number] = true}
  local head = 1
  while out[head] and head <= (most or math.huge) do
    local b, n = out[head], far[head]
    head = head + 1
    local said = visit and visit(b)
    if said == "stop" then break end
    if said then n = 0 end
    if not gap or n < gap then
      for _, x in ipairs(next_of(b)) do
        if pass(x) and not seen[x.unit_number] then
          seen[x.unit_number] = true
          out[#out + 1], far[#out + 1] = x, n + 1
        end
      end
    end
  end
  return out
end

return M
