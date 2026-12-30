-- How an engineer's body and its vehicles move: the one place that writes a step, a pedal or a spidertron's way, or asks for a path (docs/decisions.md).
-- Where to is chosen by who asks (the walk, the drive, the way out of a box, a fight); this carries it out.
local util = require("scripts.core.util")

local M = {}

local STILL = {walking = false}

-- Seconds its legs will take over `tiles` (a tile a second at least): a walk still to come, so a slow of the moment (just after a
-- shot, a sticker) doesn't price it.
function M.walk_seconds(e, tiles) return tiles / math.max(e.character_running_speed * 60, e.prototype.running_speed * 60, 1) end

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

-- A car or tank's pedals (numbers of `defines.riding`; no direction: straight on).
function M.pedals(v, acceleration, direction)
  v.riding_state = {acceleration = acceleration, direction = direction or defines.riding.direction.straight}
end

-- A vehicle left going is stopped: a spidertron forgets where it was walking to, a car or tank brakes (an empty one keeps what it
-- was last told, so it must be told).
function M.stop(v)
  if not v.valid then return end
  if v.type == "spider-vehicle" then v.autopilot_destination = nil
  elseif v.type == "car" then M.pedals(v, defines.riding.acceleration.braking) end
end

-- Brakes until it stands, then lets go of the pedal; true once it does. A spidertron stands as soon as its way is gone.
function M.stopped(v)
  if v.type == "car" then
    if math.abs(v.speed) > 0.01 then
      M.stop(v)
      return false
    end
    M.pedals(v, defines.riding.acceleration.nothing)
  else
    M.stop(v)
  end
  return true
end

-- A spidertron's way: to `to` (`send`), or only when it has none (`keep`).
function M.send(v, to) v.autopilot_destination = to end
function M.keep(v, to)
  if not v.autopilot_destination then v.autopilot_destination = to end
end

-- A path for `walk`: what it had is dropped, `about` is what the pathfinder is told (the box, the mask, the start, the goal and
-- the margins are the asker's). The answer finds its engineer through `answered`.
function M.ask(rec, walk, about)
  walk.path, walk.index, walk.no_path = nil, 1, nil
  about.force, about.can_open_gates, about.pathfind_flags = rec.entity.force, true, {cache = false}
  walk.request = rec.entity.surface.request_path(about)
  storage.path_requests[walk.request] = rec
end

-- Who waits for path `id`, asked once: it is forgotten.
function M.answered(id)
  local rec = storage.path_requests[id]
  storage.path_requests[id] = nil
  return rec
end

return M
