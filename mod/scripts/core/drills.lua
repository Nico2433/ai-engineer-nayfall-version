-- The one owner of "which drill feeds what": where a drill drops, which drills feed a machine or chest, which furnaces and
-- chests drills feed round a spot, and the ore under a drill.
local proto = require("scripts.core.proto")

local M = {}

M.target = proto.drill_target

-- How far a drill's center can be from what it drops into or onto: the largest drill's half size plus its drop vector (and a tile
-- for the rounding), read from the prototypes once.
local reach
function M.reach()
  if reach then return reach end
  local r = 0
  for _, p in pairs(prototypes.get_entity_filtered({{filter = "type", type = "mining-drill"}})) do
    local v = p.vector_to_place_result
    local vx, vy = v and (v.x or v[1]) or 0, v and (v.y or v[2]) or 0
    r = math.max(r, math.max(p.tile_width, p.tile_height) / 2 + math.sqrt(vx * vx + vy * vy) + 1)
  end
  reach = r
  return r
end

-- The drills of `machine`'s force that drop into it, in the game's order: any size of drill, however far its center.
function M.feeders(machine)
  local box, r = machine.bounding_box, M.reach()
  local out = {}
  for _, drill in ipairs(machine.surface.find_entities_filtered{type = "mining-drill", force = machine.force,
      area = {{box.left_top.x - r, box.left_top.y - r}, {box.right_bottom.x + r, box.right_bottom.y + r}}}) do
    if M.target(drill) == machine then out[#out + 1] = drill end
  end
  return out
end

-- What the drills of `force` drop into within `radius` of `position` (by the receiver's center): {machine, drills}, each
-- receiver once, in the order its first drill is found. Whose the receiver is, is the caller's question.
function M.fed(surface, force, position, radius)
  local out, seen = {}, {}
  for _, drill in ipairs(surface.find_entities_filtered{type = "mining-drill", force = force, position = position, radius = radius + M.reach()}) do
    local m = M.target(drill)
    if m and m.valid and m.unit_number then
      local dx, dy = m.position.x - position.x, m.position.y - position.y
      if dx * dx + dy * dy <= radius * radius then
        local entry = seen[m.unit_number]
        if not entry then
          entry = {machine = m, drills = {}}
          seen[m.unit_number], out[#out + 1] = entry, entry
        end
        entry.drills[#entry.drills + 1] = drill
      end
    end
  end
  return out
end

-- The box a drill named `name` mines when it stands at `p` (wider with its `quality`), and the tiles along a side of it.
function M.mining_area(name, p, quality)
  local r = prototypes.entity[name].get_mining_drill_radius(quality)
  return {{p.x - r, p.y - r}, {p.x + r, p.y + r}}, math.floor(2 * r + 0.5)
end

-- The resource `drill` digs: the one it is on, else the first in its mining area that it can mine (not an oil well beside
-- the ore). nil: none.
function M.ore_under(drill)
  if drill.mining_target then return drill.mining_target end
  local mines = drill.prototype.resource_categories
  local area = M.mining_area(drill.name, drill.position, drill.quality)
  for _, found in ipairs(drill.surface.find_entities_filtered{type = "resource", area = area}) do
    if mines[found.prototype.resource_category] then return found end
  end
end

return M
