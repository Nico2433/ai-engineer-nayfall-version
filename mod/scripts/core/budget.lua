-- The tick's planning budget and the turn queues that share it (split from util.lua).
local event_queue = require("scripts.core.event_queue")

local M = {}

-- Who may plan this tick: one search slice a tick across every goal and owner (outposts, fluid lines), the goals
-- asking taking turns (a queue in storage kept by who asked last; a goal that stops asking drops out after 300
-- ticks). `clock` (tests) stands in for game.tick. In storage: a peer joining, or a save loaded, must see the same
-- queue and the same last-served tick.
function M.turn(id, clock, ready)
  storage.outpost_turn = storage.outpost_turn or {tick = -1, q = {}}
  local turn = storage.outpost_turn
  local now = clock or game.tick
  local q = turn.q
  -- (A place is kept while the work still asks: engineers decide in turn, each every 30 ticks times their number, so the
  -- time without asking that gives a place up grows with it.)
  local ttl = 600 + 60 * table_size(storage.engineers)
  for i = #q, 1, -1 do
    if now - q[i][2] > ttl or now < q[i][2] then table.remove(q, i) end
  end
  local mine
  for _, x in ipairs(q) do if x[1] == id then mine = x end end
  if not mine then mine = {id, now}; q[#q + 1] = mine end
  mine[2] = now
  -- (`ready` false: it asks and keeps its place but isn't served, say for want of the tick's budget.)
  if ready == false or turn.tick == now or q[1] ~= mine then return false end
  turn.tick = now
  table.remove(q, 1)
  return true
end

-- The tick's shared planning budget: fluid-line searches, their sweeps and verdicts draw on it, so a tick with several
-- of them is as long as one (units as fluid_line's: about 50 microseconds). In storage; `clock` stands in for game.tick.
M.TICK_UNITS = 24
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

-- A rate kept per minute, said per second (the owner's and the model's unit): `per_s` the number with three significant digits
-- (0.0167, 0.2, 1.5), `rate_text` "0.2/s".
function M.per_s(per_minute) return tonumber(string.format("%.3g", per_minute / 60)) end
function M.rate_text(per_minute) return M.per_s(per_minute) .. "/s" end
-- The same rounded DOWN to three significant digits: a limit said as "ask for at most X/s" must itself pass (rounding to nearest may go over).
function M.per_s_down(per_minute)
  local v = per_minute / 60
  if not (v > 0) then return 0 end
  local scale = 10 ^ (math.floor(math.log(v, 10) + 1e-12) - 2)
  return tonumber(string.format("%.3g", math.floor(v / scale + 1e-9) * scale))
end
function M.rate_text_down(per_minute) return M.per_s_down(per_minute) .. "/s" end

-- Takes `n` units or none; whether it did.
function M.afford(n, clock)
  local b = budget(clock)
  if M.TICK_UNITS - b.used < n then return false end
  b.used = b.used + n
  return true
end

return M
