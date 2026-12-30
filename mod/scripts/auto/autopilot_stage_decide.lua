-- The next trip of a plan, from facts alone: no game, no storage, no require. auto/autopilot_place gathers them and hands the trip over.
local D = {}
D.MAX = 20 -- a steps job's most
-- What a part whose spot something stays on does to the plan. `ends`: nothing goes, the plan is told taken at once. `waits`: the others go first,
-- then the plan is told taken. Neither: the trip goes all the same, that part last, and the placing names what is there.
D.ROWS = {
  plan = {ends = true}, -- a plan its owner makes anew
  goal = {waits = true}, -- a goal's own that stays where it is
  try = {}, -- one whose spot is looked for anew each time, or that says so by failing
}
-- parts: {{stays = something stays there}, ...} in the order they go up. Gives {state = "done" | "taken" | "trip", go = {..}, taken = {..}}.
function D.trip(parts, row)
  local r, go, taken = D.ROWS[row], {}, {}
  for _, p in ipairs(parts) do
    if p.stays then taken[#taken + 1] = p else go[#go + 1] = p end
  end
  if not parts[1] then return {state = "done", go = go, taken = taken} end
  if taken[1] and (r.ends or r.waits and not go[1]) then return {state = "taken", go = {}, taken = taken} end
  if not r.waits then for _, p in ipairs(taken) do go[#go + 1] = p end end
  return {state = "trip", go = go, taken = taken}
end
-- How many of `n` steps go now, with `after` more that go with the last of them; and whether that is all. (The last trip always has one left.)
function D.cut(n, after)
  if n + after <= D.MAX then return n, true end
  return n > D.MAX and D.MAX or D.MAX - after, false
end
return D
