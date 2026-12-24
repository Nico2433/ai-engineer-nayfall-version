-- The ledger of goals: whose they are, where they stand and the ground they hold. It requires `core/` alone, so whoever only asks about
-- goals already there needs nothing of how they are planned (goals.lua hands its functions on). The one file that reads
-- `storage.goals`, {[engineer id] = {next = n, list = {goal, ...}}}. Goal ids (g1, ...) are the engineer's own.

local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local containers = require("scripts.core.containers")

local M = {}

-- An engineer's book, made when there is none.
function M.book(id)
  storage.goals = storage.goals or {}
  storage.goals[id] = storage.goals[id] or {next = 1, list = {}}
  return storage.goals[id]
end

-- The same, nil when there is none: for what must not make one.
function M.peek(id) return (storage.goals or {})[id] end

-- The engineers who have a book, in order.
function M.owners() return sorted.keys(storage.goals or {}) end

-- Every engineer's goals, in owner and ledger order, each with its owner: `for goal, owner in ledger.each(surface) do`. On `surface` (a name) only,
-- when given; the cancelled ones only with `cancelled`.
function M.each(surface, cancelled)
  local owners = M.owners()
  local o, i, list = 0, 0, {}
  return function()
    while true do
      i = i + 1
      local goal = list[i]
      if not goal then
        o, i = o + 1, 0
        if not owners[o] then return nil end
        list = storage.goals[owners[o]].list
      elseif (cancelled or goal.status ~= "CANCELLED") and (not surface or goal.surface == surface) then
        return goal, owners[o]
      end
    end
  end
end

-- An engineer's goals on every planet: for telling of them, and for what is asked of one by its id.
function M.list(id) return M.book(id).list end

-- Those of the surface the engineer stands on, in ledger order (none without a body): what any decision here reads, since what a goal
-- has built, makes or takes is places of its own planet. Read, never written: the ledger's own list while all of it is of this surface.
function M.here(rec)
  local e, list, out = rec.entity, M.book(rec.id).list, nil
  if not (e and e.valid) then return {} end
  local surface = e.surface.name
  for i, goal in ipairs(list) do
    if goal.surface ~= surface then
      out = out or {table.unpack(list, 1, i - 1)}
    elseif out then
      out[#out + 1] = goal
    end
  end
  return out or list
end

function M.get(owner, id)
  for _, goal in ipairs(M.book(owner).list) do
    if goal.id == id then return goal end
  end
end

-- The boxes of ground one goal holds: its column or fluid line, farm, outpost and hung block. The one reading of it, for the
-- lists below and for the index.
function M.boxes_of(goal)
  local out = {}
  -- (A fluid line's block has a box per part and run of pipe, and its pairing lanes' ends; older ones, one box.)
  if goal.block and goal.block.boxes then
    for _, box in ipairs(goal.block.boxes) do out[#out + 1] = box end
  elseif goal.block and goal.block.area then out[#out + 1] = goal.block.area end
  if goal.farm and goal.farm.area then out[#out + 1] = goal.farm.area end
  -- (An outpost: its parts' box, and each pole of its connecting line on its own.)
  for _, box in ipairs(goal.outpost and goal.outpost.boxes or {}) do out[#out + 1] = box end
  -- (A block hung from a bus: its ground and its taps' tiles.)
  for _, box in ipairs(goal.hung and goal.hung.boxes or {}) do out[#out + 1] = box end
  return out
end

-- The areas goals take on the map, for anything else looking for room: each goal's block (column or line) and
-- each farm's planting area (from when its site is chosen: its tower may not stand yet). Cancelled ones aside
-- unless `cancelled` (their buildings stay: stash keeps out of them too).
-- With `surface` (a name), only that surface's goals'.
local function add_areas(out, list, cancelled, surface)
  for _, goal in ipairs(list) do
    if (cancelled or goal.status ~= "CANCELLED") and (not surface or goal.surface == surface) then
      for _, box in ipairs(M.boxes_of(goal)) do out[#out + 1] = box end
    end
  end
end

-- Where a goal's buildings are: the middle of the biggest box it takes, or nil (memory.lua's places follow it).
function M.site(goal)
  local boxes = {}
  add_areas(boxes, {goal}, true)
  local best, size
  for _, b in ipairs(boxes) do
    local x0, y0 = b.left_top and b.left_top.x or b[1][1], b.left_top and b.left_top.y or b[1][2]
    local x1, y1 = b.right_bottom and b.right_bottom.x or b[2][1], b.right_bottom and b.right_bottom.y or b[2][2]
    local n = (x1 - x0) * (y1 - y0)
    if not size or n > size then best, size = {x = (x0 + x1) / 2, y = (y0 + y1) / 2}, n end
  end
  return best
end

function M.areas(owner, cancelled, surface)
  local out = {}
  add_areas(out, M.book(owner).list, cancelled, surface)
  return out
end

-- The areas of every owner's goals on `surface` (a name), in owner order: what a new layout must keep out of, whoever
-- asked for the others.
function M.areas_on(surface, cancelled)
  local out = {}
  for _, o in ipairs(M.owners()) do add_areas(out, storage.goals[o].list, cancelled, surface) end
  return out
end

-- Whether `entity` is a belt line's fuel chest (any goal's, any origin, not cancelled): nothing takes from it but
-- the line (jobs' give and collecting, other goals' stock).
-- Also a farm's seed loop: its fuel chests, and its assembler (the seeds there are the tower's).
function M.fuel_chest(entity)
  if not (entity and entity.valid and (containers.is_chest(entity.type)
      or entity.type == "assembling-machine")) then return false end
  local p, surface = entity.position, entity.surface.name -- (read once: asked of every goal of every engineer)
  -- (An assembler is only ever a seed loop's: no belt or outpost chests to look through for one.)
  local assembler = entity.type == "assembling-machine"
  for _, book in pairs(storage.goals or {}) do
    for _, goal in ipairs(book.list) do
      local loop = goal.status ~= "CANCELLED" and goal.surface == surface and goal.farm and goal.farm.loop
      for _, part in ipairs(loop and loop.parts or {}) do
        if (part.role == "assembler" or (not assembler and part.fuel))
            and math.abs(part.position.x - p.x) < 0.1 and math.abs(part.position.y - p.y) < 0.1 then
          return true
        end
      end
      local L = not assembler and goal.status ~= "CANCELLED" and goal.block and goal.block.belt
      local at = L and L.fuel_chest
      if at and goal.surface == surface and math.abs(at.x - p.x) < 0.1 and math.abs(at.y - p.y) < 0.1 then return true end
      -- (A mining outpost's burner lanes' chests.)
      local chests = not assembler and goal.outpost and goal.outpost.fuel_chests
      if chests and goal.status ~= "CANCELLED" and goal.surface == surface then
        for _, c in ipairs(chests) do
          if math.abs(c.x - p.x) < 0.1 and math.abs(c.y - p.y) < 0.1 then return true end
        end
      end
    end
  end
  return false
end

-- The unit number of the tower whose seed loop (farm.lua) has a part, or the tower itself, named `name` at p, among
-- this engineer's farms: those parts may stand in that tower's planting area, and are fed by their own arms.
function M.has_loops(rec)
  for _, goal in ipairs(M.here(rec)) do
    if goal.farm and goal.farm.loop then return true end
  end
  return false
end
function M.loop_tower(rec, name, p)
  local function at(q) return math.abs(q.x - p.x) < 0.1 and math.abs(q.y - p.y) < 0.1 end
  for _, goal in ipairs(M.here(rec)) do
    local F = goal.farm
    if F and F.loop and F.site and goal.status ~= "CANCELLED" then
      if name == F.entity and at(F.site.tower) then return F.unit end
      for _, part in ipairs(F.loop.parts) do
        if at(part.position) and prototypes.item[part.item].place_result.name == name then return F.unit end
      end
      -- (A harvest inserter and chest already there aren't among the parts.)
      if (at(F.site.inserter) and name == prototypes.item[F.inserter].place_result.name)
        or (at(F.site.chest) and name == prototypes.item[F.chest].place_result.name) then return F.unit end
    end
  end
end

-- Whether `p` is in the planting area of a tower of the engineer's farm goals (the crops there are the farm's, never cleared for a building).
function M.in_farm_area(rec, p)
  for _, goal in ipairs(M.here(rec)) do
    local a = goal.farm and goal.status ~= "CANCELLED" and goal.farm.area
    if a and geometry.inside(p, a) then return true end
  end
  return false
end

return M
