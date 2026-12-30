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

-- A goal's job refused or turned back for danger (`job.no`). What stands (`no.by`: a worm, turret or nest) counts as any trip
-- that failed, so the other parts get their turn, and when the goal is given up on it is blocked till that is gone. What roams,
-- and until then, the goal waits a while and says why, since the first of these in a row. `goals`: theirs; `fails`: the build
-- order's counts.
function P.left(goals, rec, fails, goal, job, why)
  local by = job.no.by
  if by then
    local key = "goal:" .. goal.id
    local over = P.trip(goal, job, false)
    if over == nil then
      fails[key] = (fails[key] or 0) + 1
      over = fails[key] >= MAX
    end
    if over then
      fails[key], goal.left_since = nil, nil
      P.over(goal)
      -- (A finished goal's missing parts: it still works, so it is only left till the next check.)
      if goals.stood(goal) then goal.parts_checked = game.tick
      else
        goals.block(rec, goal, "ENEMY_NEAR", {code = "stands_holds", why = why, at = math.floor(by.x) .. "," .. math.floor(by.y)},
          {x = by.x, y = by.y, stands = true})
      end
      return
    end
  end
  goals.note_waiting(rec, goal, nil, why)
  if goal.waiting then
    goal.left_since = goal.left_since or game.tick
    goal.waiting.since, goal.waiting.till = goal.left_since, game.tick + 600
  end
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
