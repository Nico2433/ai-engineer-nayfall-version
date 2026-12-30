-- What a Stop holds, and until when. One mark, `rec.still`, that says by whose word it was: {by = by, asked = {[what] = true} or nil}
-- (`asked`: what was since asked for by name). It is held until a message or the Autopilot lets it go (M.let_go). Who has the
-- engineer is job/jobs_break's to say: this is a fact it reads, as it reads the paused queue.
-- (Hand crafting that was stopped is another question, "may I craft by myself", and crew/crafts keeps it.)
local job_chain = require("scripts.core.job_chain")
local M = {}

-- "player" (the chat's Stop, the button), "passed" (the model's `stop` with autopilot off: the player's word passed on).
-- In this order: a weaker one leaves a stronger one.
local HOLDS = {
  player = {corpse = true, orders = true, mending = true, kit = true, sally = true, pack = true, goals = true},
  passed = {corpse = true, orders = true, mending = true, kit = true, sally = true, pack = true, goals = true},
}
local RANK = {player = 2, passed = 1}

-- A Stop `by` that word. What was asked for by name is held again.
function M.hold(rec, by)
  local was = rec.still and HOLDS[rec.still.by] and rec.still.by -- (a build before marked a new chat too: that holds nothing)
  -- (A Stop that calls it back from its one trip for rounds doesn't allow the next bite another.)
  local went = job_chain.find(rec, function(job) return job.rounds_trip end) ~= nil or nil
  rec.still = {by = was and RANK[was] > RANK[by] and was or by, went = went}
end

-- One trip to its chest for rounds a Stop, when bitten without any (combat/rounds_trip). A look that found nothing to go for holds a
-- while: it is asked at every bite, and costs a few ms (the while is what combat/sally weighs a place at).
local LOOK_AGAIN = 300
function M.may_trip(rec)
  local mark = rec.still
  return M.holds(rec, "kit") and not mark.went and not (mark.none_at and game.tick - mark.none_at < LOOK_AGAIN)
end
function M.none_found(rec) rec.still.none_at = game.tick end
function M.went(rec) rec.still.went = true end

-- Whether a Stop holds `what` ("corpse", "orders", "mending", "kit": the kit's walks, "sally": going by itself for what is bitten,
-- "pack": the walk for its left pack,
-- "goals": work on them; their own status and pause stay).
function M.holds(rec, what)
  local mark = rec.still
  return mark ~= nil and HOLDS[mark.by] ~= nil and HOLDS[mark.by][what] == true and not (mark.asked and mark.asked[what])
end

-- Whether this Stop, which holds `what`, has yet to say so: once a Stop.
function M.first_time(rec, what)
  if not M.holds(rec, what) or rec.still.told then return false end
  rec.still.told = true
  return true
end

-- `what` was asked for by name: that alone is let go.
function M.asked(rec, what)
  local mark = rec.still
  if not mark then return end
  mark.asked = mark.asked or {}
  mark.asked[what] = true
end

-- The model started the next thing: the Stop it passed on is over. A player's own isn't, and stopped hand crafting stays stopped.
function M.moved_on(rec)
  if rec.still and rec.still.by == "passed" then rec.still = nil end
end

-- A message, the Autopilot switched on: what a Stop held may go on. (Who lets go asks crew/crafts to resume beside it.)
function M.let_go(rec) rec.still = nil end

-- A save from before there was one mark (up to 0.2.80: `keep_held`, `corpse_held`; a build in between: `still` true).
function M.migrate(rec)
  -- (With the Autopilot on only /ai clear left one, which holds nothing now: the model's `stop` leaves none there.)
  local by = rec.keep_held and "player" or (rec.corpse_held or rec.still == true) and not (storage.keep_busy or {})[rec.id] and "passed" or nil
  -- (By name: they are fields of no record any more, so on no list of crew/by_planet.)
  for _, old in ipairs({"keep_held", "corpse_held"}) do rec[old] = nil end
  if by then rec.still = {by = by} end
end

return M
