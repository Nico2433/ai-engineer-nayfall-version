-- The way round what stands and reaches a walk's path: the worms and others' guns it knows of (a part of knowledge/calm, which
-- judges a way; this one finds another).
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local locate = require("scripts.core.where")
local danger = require("scripts.knowledge.danger")
local M = {}

-- The way round a worm: `path` (waypoints from the pathfinder, which knows nothing of enemies) from `from` to `to` passes within the
-- reach of a worm seen on the map, and neither end is within it: a point outside that reach, on the side the path already passes,
-- to go by. The first such worm along the path; nil: none. A worm never seen isn't known.
local DETOUR_CLEAR = 10 -- tiles beyond the reach the way goes by
local STRETCH = 32 -- waypoints of a path looked at together
function M.way_round(surface, force, path, from, to)
  local hostile = enemies.forces(force)
  if #hostile == 0 or #path < 2 then return nil end
  -- (The path in stretches, each with its box: a worm whose reach touches none of them costs a few comparisons, not every waypoint.)
  local stretches, box = {}, nil
  local left, top, right, bottom = from.x, from.y, from.x, from.y
  for i, w in ipairs(path) do
    local p = w.position
    if not box or i - box.first >= STRETCH then
      box = {first = i, last = i, left = p.x, top = p.y, right = p.x, bottom = p.y}
      stretches[#stretches + 1] = box
    else
      box.last = i
      box.left, box.top = math.min(box.left, p.x), math.min(box.top, p.y)
      box.right, box.bottom = math.max(box.right, p.x), math.max(box.bottom, p.y)
    end
    left, top, right, bottom = math.min(left, p.x), math.min(top, p.y), math.max(right, p.x), math.max(bottom, p.y)
  end
  local first, at, closest
  local guns = {"turret", "ammo-turret", "electric-turret", "fluid-turret"}
  for _, worm in ipairs(surface.find_entities_filtered{area = {{left - 64, top - 64}, {right + 64, bottom + 64}}, force = hostile, type = guns}) do
    local r, c = danger.reach(worm), worm.position
    local seen
    if worm.type == "turret" then
      seen = util.distance(from, c) > r and util.distance(to, c) > r and locate.seen_ground(force, surface, c.x, c.y)
    else
      -- (A gun is gone round unless the start or the target is truly under it: enemies.covers, as the walk is refused.)
      local under, a, b = enemies.reach(worm, 2), util.distance(from, c), util.distance(to, c)
      seen = a > under and b > under and enemies.walk_counts(force, surface, worm)
      r = math.max(under, math.min(r, a - 1, b - 1))
    end
    if seen then
      -- (Its first waypoint inside, and the closest the path comes to it.)
      local enters, near, nearest
      for _, s in ipairs(stretches) do
        if c.x > s.left - r and c.x < s.right + r and c.y > s.top - r and c.y < s.bottom + r then
          for i = s.first, s.last do
            local p = path[i].position
            local d = util.distance(p, c)
            if d < r then
              enters = enters or i
              if not near or d < near then near, nearest = d, p end
            end
          end
        end
      end
      if enters and (not at or enters < at) then first, at, closest = worm, enters, nearest end
    end
  end
  if not first then return nil end
  local c, r = first.position, danger.reach(first) + DETOUR_CLEAR
  -- (Across the way from the worm, to the side the path is on.)
  local dx, dy = to.x - from.x, to.y - from.y
  local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
  local ux, uy = -dy / len, dx / len
  if (closest.x - c.x) * ux + (closest.y - c.y) * uy < 0 then ux, uy = -ux, -uy end
  return {x = c.x + ux * r, y = c.y + uy * r}
end
return M
