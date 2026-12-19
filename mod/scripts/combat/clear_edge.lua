-- Clear, a vehicle's way round a group: where it stands to take the group from the outside in, and which part of the group's damage
-- reaches it there. (A part of scripts.combat.clear: same module table, see clear.lua.)
local util = require("scripts.core.util")
local clear_scan = require("scripts.combat.clear_scan")
local alive = clear_scan.alive
local worm_range = clear_scan.worm_range

local SPAWNER_CLEAR = 10 -- tiles it keeps from a spawner that is not the one it shoots (nothing to hurt it but what comes out)
local STEP = 0.4         -- radians of the arc between one post and the next
local M = {SPAWNER_CLEAR = SPAWNER_CLEAR}

-- How far a vehicle stays from what it shoots at with this gun: well inside its range, past a worm's reach where the gun allows.
function M.standoff(range, reach, min)
  return math.max(math.min(math.max(range * 0.8, reach + 2), range - 2), (min or 0) + 3, 8)
end
local standoff = M.standoff

local function centroid(list)
  local x, y, n = 0, 0, 0
  for _, t in ipairs(list) do
    if t.valid then x, y, n = x + t.position.x, y + t.position.y, n + 1 end
  end
  return n > 0 and {x = x / n, y = y / n} or nil
end

-- The worms of `list` whose reach covers `p` (their own reach and a little).
local function covering(list, p, skip)
  local out = {}
  for _, t in ipairs(list) do
    if t.valid and t ~= skip and t.type == "turret" and util.distance(p, t.position) <= worm_range(t) + 2 then out[#out + 1] = t end
  end
  return out
end

-- What a car or tank keeps out of while it circles `engaged`: the reach of every other worm and the room round every other spawner,
-- as {x, y, r}.
function M.zones(group, engaged, radius)
  local out = {}
  for _, t in ipairs(alive(group)) do
    if t ~= engaged then
      local p = t.position
      -- (The room round every one of them is hard: nothing there but to break out. A worm's reach is a soft zone, only steered from, and
      -- only where it can be kept out of while it stays `radius` from the engaged one: its far point from the zone's middle is out.)
      out[#out + 1] = {x = p.x, y = p.y, r = SPAWNER_CLEAR, hard = true}
      if t.type == "turret" then
        local r = worm_range(t) + 2
        if util.distance(p, engaged.position) + (radius or 0) >= r then out[#out + 1] = {x = p.x, y = p.y, r = r} end
      end
    end
  end
  return out
end

-- The group as its worst edge position meets it: every spawner (what comes out of them goes for the vehicle wherever it stands) and
-- only the worms that cover the one edge position that is covered by most of them (a worm deeper in is out of reach of an engaged
-- target on the edge). Standing at `standoff` from each target on the outer side, away from the group's middle.
function M.worst_edge(group, range, min)
  local middle = centroid(group)
  if not middle then return group end
  local worst, worst_n
  for _, t in ipairs(group) do
    if t.valid then
      local r = standoff(range, worm_range(t), min)
      local dx, dy = t.position.x - middle.x, t.position.y - middle.y
      local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
      local p = {x = t.position.x + dx / len * r, y = t.position.y + dy / len * r}
      local hit = covering(group, p, t)
      if t.type == "turret" then hit[#hit + 1] = t end
      if not worst_n or #hit > worst_n then worst, worst_n = hit, #hit end
    end
  end
  local out = {}
  for _, t in ipairs(group) do
    if t.valid and t.type == "unit-spawner" then out[#out + 1] = t end
  end
  for _, t in ipairs(worst or {}) do out[#out + 1] = t end
  return out
end

-- Where to stand to shoot `engaged`: on the circle of its standoff, a step or more round from where the vehicle is, on the outside
-- of the group: away from every other worm's reach and from the spawners, the group's middle behind it. Never the spot it is on
-- (a vehicle that arrives stops, and stopped it is hit), and the way round reverses when the outside runs out (`side` is kept by the
-- caller). `pressed`: the biters are on it or it is hurt: backed straight out from the group instead.
-- Returns the post and the side to go on round.
function M.post(group, from, engaged, plan, side, pressed)
  local list = alive(group)
  local middle = centroid(list) or engaged.position
  if pressed then
    local dx, dy = from.x - middle.x, from.y - middle.y
    local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
    return {x = from.x + dx / len * 16, y = from.y + dy / len * 16}, side
  end
  local center = engaged.position
  local r = standoff(plan.range, worm_range(engaged), plan.min)
  local base = math.atan2(from.y - center.y, from.x - center.x)
  local best, best_score, best_j
  for j = -3, 3 do
    if j ~= 0 then
      local a = base + j * STEP
      local p = {x = center.x + math.cos(a) * r, y = center.y + math.sin(a) * r}
      local score = -0.04 * util.distance(p, from) + 0.15 * util.distance(p, middle) + 0.25 * j * side
      for _, t in ipairs(list) do
        if t ~= engaged then
          local d = util.distance(p, t.position)
          if t.type == "turret" then
            local reach = worm_range(t) + 2
            if d < reach then score = score - 4 - (reach - d) * 0.3 end
          elseif d < SPAWNER_CLEAR then
            score = score - 3 - (SPAWNER_CLEAR - d) * 0.5
          end
        end
      end
      if not best_score or score > best_score then best, best_score, best_j = p, score, j end
    end
  end
  return best, best_j > 0 and 1 or -1
end

return M
