-- How an engineer's body moves: the one place that writes a step (docs/decisions.md). Where to is chosen by who asks (the walk, the
-- way out of a box, a fight); this carries it out.
local util = require("scripts.core.util")

local M = {}

local STILL = {walking = false}

-- A step toward `direction`, until told otherwise; nil: it stands. `rec.led`: when a job last led the body.
function M.step(rec, direction)
  rec.led = game.tick
  rec.entity.walking_state = direction and {walking = true, direction = direction} or STILL
end

-- The reflex's step: only for a body no job has led since the last tick. True when it took it.
function M.push(rec, direction)
  if (rec.led or 0) >= game.tick - 1 then return false end
  rec.entity.walking_state = {walking = true, direction = direction}
  return true
end

-- A tick along `points` (positions or a path's waypoints) from the `i`th: one nearer than `near` is passed. After the last,
-- straight for `last`. Returns the index, and where it steps to (nil: none left, nothing set).
function M.along(rec, points, i, near, last)
  local p, at = rec.entity.position, points[i]
  while at and util.distance(p, at.position or at) < near do
    i = i + 1
    at = points[i]
  end
  at = at and (at.position or at) or last
  if at then M.step(rec, util.direction_to(p, at)) end
  return i, at
end

return M
