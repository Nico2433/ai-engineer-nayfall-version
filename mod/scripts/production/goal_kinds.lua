-- What kind a goal is, and what each kind answers for itself. A goal's kind is the field its engine keeps its own state in (goal.farm,
-- goal.outpost...), so it is never saved a second time; a goal with none of them is a plain one. An engine says its kind's answers once,
-- while loading (`add`), and whoever has to know asks `of(goal)`, never a list of kinds. It requires nothing.
-- `supply` is no kind but a tag beside it (goals.is_supply).
--
-- The answers, each left out where a plain goal's answer holds:
--   boxes(goal, out)           adds the ground it holds besides its block's to `out`
--   fuel_at(goal, p, assembler) whether a chest (or the assembler) at p is its own fuel's, besides its belt's
--   reserves(goal, area, spot) says what nobody takes from, besides its block's: area(box, chests_may_be_used), spot(position)
--   holds(goal)                a cancelled one stays in the ledger
local M = {}

-- In this order: of a goal with two (only another mod's items make `line` + `fluid` or `products` + `fluid`), the first.
local ORDER = {"farm", "outpost", "hung", "recycle", "products", "fluid", "line"}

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

return M
