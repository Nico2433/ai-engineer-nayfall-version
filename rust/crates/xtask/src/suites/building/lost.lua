-- What becomes of a lost part (autopilot_rebuild_decide) from made-up facts, a row a case, and every cell of its table. No ticks.
-- (Run by the case `lostrows`.)
local D = mod('autopilot_rebuild_decide')
local out = {}
local function yes(v) return function() return v end end
local function is(name, f, want)
  local got = D.decide(f)
  if got ~= want then out[#out + 1] = name .. ': ' .. tostring(got) .. ', not ' .. want end
end
local all = {dry = yes(true), robots = true, left = true, danger = yes('stays'), ground = yes('stays')}
local function without(...)
  local f = {}
  for k, v in pairs(all) do f[k] = v end
  for _, k in ipairs({...}) do f[k] = nil end
  return f
end
is('standing first', {standing = true, dry = yes(true), robots = true}, 'bind')
is('dry before robots', all, 'drop')
is('robots before left', without('dry'), 'robots')
is('left before danger', without('dry', 'robots'), 'left')
is('a nest before the ground', without('dry', 'robots', 'left'), 'deadly')
is('what roams', {danger = yes('roams'), ground = yes('stays')}, 'soon')
is('something stays', {ground = yes('stays'), other = yes(nil)}, 'taken')
is('a pole with another spot', {ground = yes('stays'), other = yes({x = 1, y = 1})}, 'aside')
is('only ours to move', {ground = yes('moves')}, 'clear')
is('nothing there', {ground = yes(nil), danger = yes(nil)}, 'hand')
is('the ground not asked', {}, 'hand')

-- name = {goes up now, the rounds wait for it}
local cells = {bind = {false, false}, drop = {false, false}, robots = {false, false}, left = {false, false}, deadly = {false, false},
  soon = {false, true}, taken = {false, false}, aside = {true, true}, clear = {true, true}, hand = {true, true}}
for name, want in pairs(cells) do
  local a = D.ANSWERS[name]
  if not a or (a.hand == true) ~= want[1] or (a.owed == true) ~= want[2] then out[#out + 1] = 'ANSWERS.' .. name end
end
for name in pairs(D.ANSWERS) do
  if not cells[name] then out[#out + 1] = 'ANSWERS.' .. name .. ' has no row' end
end
rcon.print(#out == 0 and 'ok' or table.concat(out, '; '))
