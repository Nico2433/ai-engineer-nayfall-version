-- The stage's rows and the trip's cut (autopilot_stage_decide) from made-up facts, and every cell of its table. No ticks.
-- (Run by the case `stagerows`.)
local D = mod('autopilot_stage_decide')
local out = {}
local function eq(what, got, want) if got ~= want then out[#out + 1] = what .. ': ' .. tostring(got) .. ', not ' .. tostring(want) end end
-- Every plan of up to 60 steps with 0 to 5 after: ends, never over 20, the after steps go once, with the last.
for n = 0, 60 do for after = 0, 5 do
  local left, trips, given, all = n, 0, 0
  repeat
    local k
    k, all = D.cut(left, after)
    if k + (all and after or 0) > 20 then out[#out + 1] = 'over 20 at ' .. n .. '+' .. after end
    if not all and k == 0 then out[#out + 1] = 'stuck at ' .. n .. '+' .. after end
    left, trips = left - k, trips + 1
    if all then given = given + 1 end
  until all or trips > 10
  if given ~= 1 or left ~= 0 then out[#out + 1] = 'after given ' .. given .. ' times, ' .. left .. ' left at ' .. n .. '+' .. after end
end end
eq('cut 19+1', D.cut(19, 1), 19) eq('cut 20+1', D.cut(20, 1), 19) eq('cut 21+1', D.cut(21, 1), 20)
local function plan(n, set) local t = {} for i = 1, n do t[i] = {i = i, stays = set[i]} end return t end
local function is(what, row, facts, state, go)
  local a = D.trip(facts, row)
  eq(what .. ', state', a.state, state) eq(what .. ', go', #a.go, go)
  return a
end
for row in pairs(D.ROWS) do is('nothing left, ' .. row, row, {}, 'done', 0) is('free, ' .. row, row, plan(3, {}), 'trip', 3) end
is('plan, one taken among 8', 'plan', plan(8, {[8] = true}), 'taken', 0)
is('goal, one taken: the others first', 'goal', plan(8, {[1] = true}), 'trip', 7)
is('goal, only taken left', 'goal', plan(1, {true}), 'taken', 0)
is('try, only taken left', 'try', plan(1, {true}), 'trip', 1)
eq('try, taken last', is('try, one taken', 'try', plan(3, {[1] = true}), 'trip', 3).go[3].i, 1)
local cells = {plan = {true, false}, goal = {false, true}, try = {false, false}}
for name, want in pairs(cells) do
  local r = D.ROWS[name]
  if not r or (r.ends == true) ~= want[1] or (r.waits == true) ~= want[2] then out[#out + 1] = 'ROWS.' .. name end
end
for name in pairs(D.ROWS) do if not cells[name] then out[#out + 1] = 'ROWS.' .. name .. ' has no row' end end
eq('MAX', D.MAX, 20)
rcon.print(#out == 0 and 'ok' or table.concat(out, '; ', 1, math.min(#out, 5)))
