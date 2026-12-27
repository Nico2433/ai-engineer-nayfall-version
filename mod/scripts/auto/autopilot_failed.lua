-- Which part of a goal can't go up: a trip that failed counts on the part it was at (`goal.failed` = {parts = {[tile] = n}, idle = trips in a
-- row that put nothing up}). That part goes behind the others (autopilot_place); the goal is given up on when one failed MAX times, or after ROW idle trips.
local geometry = require("scripts.core.geometry")
local ap_core = require("scripts.auto.autopilot_core")

local P = {}

local MAX, ROW = ap_core.MAX_FAILS, 8

-- The trip `job` of `goal` ended. Nil when it wasn't at a placing (its own count goes on), else whether the goal is given up on, and after how many tries.
function P.trip(goal, job, ok)
  local steps, last = job.steps or {}, ok and #(job.steps or {}) or (job.index or 0) - 1
  local f, put = goal.failed, false
  for i = 1, last do
    if steps[i].action == "place" then
      put = true
      if f then f.parts[geometry.tile_key(steps[i])] = nil end
    end
  end
  if ok then
    if f and put then f.idle = 0 end
    if f and not next(f.parts) then goal.failed = nil end
    return nil
  end
  local at = steps[last + 1]
  if not (at and at.action == "place") then return nil end
  f = f or {parts = {}, idle = 0}
  goal.failed = f
  local key = geometry.tile_key(at)
  local n = (f.parts[key] or 0) + 1
  f.parts[key], f.idle = n, put and 1 or f.idle + 1
  return n >= MAX or f.idle >= ROW, math.max(n, f.idle)
end

-- Given up on for now: forgotten, or (`lost`: what was destroyed is asked for again every minute) one more try is enough.
function P.over(goal, lost)
  if lost and goal.failed then goal.failed.idle = ROW - 1 else goal.failed = nil end
end

-- `steps` with those that failed behind the rest, the fewest failures first, else in the plan's order.
function P.last(goal, steps)
  local f = goal and goal.failed
  if not f then return end
  local at = {}
  for i, s in ipairs(steps) do at[s] = {f.parts[geometry.tile_key(s)] or 0, i} end
  table.sort(steps, function(a, b)
    local x, y = at[a], at[b]
    if x[1] ~= y[1] then return x[1] < y[1] end
    return x[2] < y[2]
  end)
end

return P
