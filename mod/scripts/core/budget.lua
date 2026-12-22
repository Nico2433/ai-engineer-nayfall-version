-- The tick's planning budget and the turn queues that share it (split from util.lua).
local event_queue = require("scripts.core.event_queue")

local M = {}

-- Who may plan this tick: one search slice a tick across every goal and owner (outposts, fluid lines), the goals
-- asking taking turns (a queue in storage in the order they joined or were last served; a goal that stops asking drops
-- out). The first that is ready is served: one that isn't (say for want of the tick's budget) keeps its place and is passed
-- over, but only STARVE times, after which the others wait for it, so a big request isn't starved by small ones. One that
-- hasn't asked for a few decisions (cancelled, its engineer busy with a job) keeps its place but nobody waits for it.
-- `clock` (tests) stands in for game.tick. In storage: a peer joining, or a save loaded, must see the same queue and the
-- same last-served tick.
local STARVE = 4
function M.turn(id, clock, ready)
  storage.outpost_turn = storage.outpost_turn or {tick = -1, q = {}}
  local turn = storage.outpost_turn
  local now = clock or game.tick
  local q = turn.q
  -- (A place is kept while the work still asks: engineers decide in turn, each every 30 ticks times their number, so the
  -- time without asking that gives a place up grows with it.)
  local engineers = table_size(storage.engineers)
  local ttl, quiet = 600 + 60 * engineers, 60 + 60 * engineers
  for i = #q, 1, -1 do
    if now - q[i][2] > ttl or now < q[i][2] then table.remove(q, i) end
  end
  local mine
  for _, x in ipairs(q) do if x[1] == id then mine = x end end
  if not mine then mine = {id, now}; q[#q + 1] = mine end
  mine[2] = now
  -- (Asking once the tick is taken says nothing about being ready, its budget is used by then: the place is kept, as ready.)
  if turn.tick == now then
    if mine[3] == nil then mine[3] = true end
    return false
  end
  mine[3] = ready ~= false
  if not mine[3] then return false end
  local at
  for i, x in ipairs(q) do
    if x == mine then at = i break end
    if now - x[2] <= quiet and (x[3] or (x[4] or 0) >= STARVE) then return false end
  end
  for i = 1, at - 1 do q[i][4] = (q[i][4] or 0) + 1 end
  turn.tick = now
  table.remove(q, at)
  return true
end

-- The tick's shared planning budget: fluid-line searches, their sweeps and verdicts draw on it, so a tick with several
-- of them is as long as one (units as fluid_line's: about 50 microseconds). In storage; `clock` stands in for game.tick.
M.TICK_UNITS = 24
-- What one search step takes (an outpost's, an ore line's): background sweeps leave this much of a tick for it.
M.SEARCH_UNITS = 16
local function budget(clock)
  local now = clock or game.tick
  local b = storage.tick_budget
  if not b or b.tick ~= now then b = {tick = now, used = 0}; storage.tick_budget = b end
  return b
end
-- Units still free this tick.
function M.budget_left(clock) return M.TICK_UNITS - budget(clock).used end
-- Takes up to `n` units; returns how many it got.
function M.take(n, clock)
  local b = budget(clock)
  local got = math.max(0, math.min(n, M.TICK_UNITS - b.used))
  b.used = b.used + got
  return got
end
-- One engineer's decision a tick (the keep-busy and goal decision that can search, survey and plan): the engineers take
-- turns, in id order starting after the one served last (`storage.decision_turn`: the tick it was served and who), so with
-- several engineers ready none is passed over by the ones before it. Engineers busy with a job never ask. `clock` (tests)
-- stands in for game.tick.
function M.decision_order()
  local order = event_queue.engineer_order()
  local last = (storage.decision_turn or {}).last
  local start = 1
  for i, id in ipairs(order) do
    if last ~= nil and id > last then start = i break end
  end
  local out = {}
  for i = 0, #order - 1 do out[#out + 1] = order[(start - 1 + i) % #order + 1] end
  return out
end
function M.decision_turn(id, clock)
  local now = clock or game.tick
  local d = storage.decision_turn
  if not d then d = {tick = -1}; storage.decision_turn = d end
  if d.tick == now then return d.id == id end
  d.tick, d.id, d.last = now, id, id
  return true
end

-- Takes `n` units or none; whether it did.
function M.afford(n, clock)
  local b = budget(clock)
  if M.TICK_UNITS - b.used < n then return false end
  b.used = b.used + n
  return true
end

return M
