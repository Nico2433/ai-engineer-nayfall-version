-- What kind a goal is, and what each kind answers for itself. A goal's kind is the field its engine keeps its own state in (goal.farm,
-- goal.outpost...), so it is never saved a second time; a goal with none of them is a plain one. An engine says its kind's answers once,
-- while loading (`add`), and whoever has to know asks `of(goal)`, never a list of kinds. It requires nothing.
-- `supply` is no kind but a tag beside it (goals.is_supply).
--
-- The answers, each left out where a plain goal's answer holds:
--   decide(rec, w, goal, h, cells, goals)  its next job, or nil and what it waits for, in place of all a plain goal does (cells_upkeep)
--   measure(rec, goal, goals)  its tasks' status read from the world, and its end (goals_measure)
--   view(goal, d)              what it says of itself, into `d` (goals_view)
--   task(t)                    the words of one of its tasks; nil: a plain goal's
--   resource(goal)             what it stands on, which its site is looked for by, and where when not from its site or home
--   boxes(goal, out)           adds the ground it holds besides its block's to `out`
--   fuel_at(goal, p, assembler) whether a chest (or the assembler) at p is its own fuel's, besides its belt's
--   reserves(goal, area, spot) says what nobody takes from, besides its block's: area(box, chests_may_be_used), spot(position)
--   going_up(goal)             whether it is still being built; left out: its block or outpost isn't placed yet
--   stays                      its machines can't be moved to another site (true)
--   holds(goal)                a cancelled one stays in the ledger
--   drop(goal)                 throws away its search, once cancelled
--   places(rec, goal)          the places of its plan ({{item, {position, direction...}}...}), or nil; left out: its block's column
--   outputs(goal, add)         add(position) for each output chest its block or outpost doesn't list
--   release(goal)              leaves what stands of it working by itself: it is paused, blocked, cancelled or its engineer gone
--   again(rec, goal, goals)    a blocked one: whether what it was blocked for is there now, so that it goes on as it stands
--   resume(goal)               a blocked one told to go on: its engine takes its work up where it stopped; false: it can't
-- and these, true where it isn't as with a plain goal:
--   unsupplied                 its machines aren't given what the base supplies
--   tells_fed                  its view always says itself how it is fed: never "by hand" for want of a word
--   keeps_output               no other goal counts on what it makes
--   measures_itself            the last task's measured rate isn't its output's
--   not_again                  blocked, it isn't planned again by itself
local M = {}

-- In this order: of a goal with two (only another mod's items make `line` + `fluid` or `products` + `fluid`), the first.
local ORDER = {"farm", "outpost", "hung", "recycle", "products", "line", "fluid"}

local PLAIN = {}
local KINDS = {}
for _, name in ipairs(ORDER) do KINDS[name] = PLAIN end

function M.add(name, answers)
  if KINDS[name] ~= PLAIN then error("goal kind " .. name .. (KINDS[name] and " is there already" or " has no place in the order")) end
  KINDS[name] = answers
end

function M.of(goal)
  for _, name in ipairs(ORDER) do
    if goal[name] then return KINDS[name] end
  end
  return PLAIN
end

-- The answer `name` of the first of `goal`'s kinds that has one, or nil: a goal may be of two (a mall with a fluid line).
function M.answer(goal, name)
  for _, kind in ipairs(ORDER) do
    if goal[kind] and KINDS[kind][name] then return KINDS[kind][name] end
  end
end

-- What stands of `goal` is left working by itself (the kind's `release`).
function M.release(goal)
  local release = M.of(goal).release
  if release then release(goal) end
end

return M
