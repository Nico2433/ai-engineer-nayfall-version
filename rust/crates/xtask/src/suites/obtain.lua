-- Supply's working out, a case a row: facts, what is asked, and the answer in one line. No scene, no ticks. (Run by suites/obtain.rs.)
local D, LAGS = mod("supply_decide"), mod("supply_choice").LAG
local out, n = {}, 0

-- A place: `whose` by its first letter, `n` of the item at `x` tiles east. `more`: what else is true of it.
local WHOSE, LAG = {o = "own", g = "given", f = "force"}, {o = LAGS[1], g = LAGS[2], f = LAGS[3]}
local function at(unit, whose, x, n_, more)
  local p = {unit = unit, x = x, y = 0, n = n_, whose = WHOSE[whose], keeps = 0, lag = LAG[whose]}
  for k, v in pairs(more or {}) do p[k] = v end
  return p
end
local function far(p) p.far = true return p end

-- What decide says, in one line: its state, "unit:how many" in order, what is short, and why.
local function said(row, need, near, f)
  f = f or {}
  local a = D.decide({row = row, need = need, quality = f.quality or "normal", anyway = f.anyway, near = f.near_only, most = f.most, own_part = f.own_part}, {here = {x = 0, y = 0}, at = f.at or {x = 0, y = 0},
    looking = f.looking or false, stack = f.stack or 50, raw = f.stack == nil, near = near, emptied = f.emptied or function() return false end,
    made = f.made, now = f.now or function() return nil end, deadly = f.deadly or function() return false end, far = f.far and function() return f.far, f.why end or function() return {}, f.why end})
  local t = {a.state}
  for _, p in ipairs(a.lines) do t[#t + 1] = p.unit .. ":" .. p.avail end
  if a.short then t[#t + 1] = "short " .. a.short end
  if a.why then t[#t + 1] = "(" .. a.why .. ")" end
  return table.concat(t, " "), a
end
local function is(name, got, want)
  n = n + 1
  if got ~= want then out[#out + 1] = name .. ": " .. got .. ", not " .. want end
end

-- 1. The table, read off its answers and written here a second time: a cell turned is a cell noticed. A letter a cell, y or n:
-- own near, given near, the force's near, any of them far off, what a chest keeps, what an order put away.
local TABLE = {any = "yyyyyy", order = "yyyyyy", order_big = "yyynyy", own_parts = "ynnyyy", far = "nnyyyn", can_gather = "nnnyyn",
  before_drills = "nnnyyy", gear = "yyyynn", gear_order = "yyyynn", gear_near = "yyynnn", support = "yyyynn", support_order = "yyyynn",
  supplies = "yyyynn", rounds = "yyyynn", craft = "yyyyny", build = "yyyynn", build_order = "yyyyny", feed = "yyyynn", craft_order = "yyyyyy", feed_order = "yyyyny", fuel = "yyyynn"}
for name in pairs(D.ROWS) do if not TABLE[name] then out[#out + 1] = "the row " .. name .. " has no line here" end end -- (into a list of faults: the order is no matter)
for name, cells in pairs(TABLE) do
  local function gives(near, f) return said(name, 5, near, f):find("^done") and "y" or "n" end
  -- (A place this row does go to, for the two cells that say what stays in it.)
  local function its(more)
    if cells:sub(1, 1) == "y" then return {at(1, "o", 10, 20, more)} end
    return {}, {far = {far(at(1, "o", 150, 20, more))}, stack = 100}
  end
  is("row " .. name, gives({at(1, "o", 10, 20)}) .. gives({at(1, "g", 10, 20)}) .. gives({at(1, "f", 10, 20)}) .. gives({}, {far = {far(at(1, "o", 150, 20))}, stack = 100})
    .. gives(its({keeps = 20})) .. gives(its({put_away = true})), cells)
end
for _, name in ipairs({"build", "craft", "feed"}) do
  is("whose word it is chooses the row: " .. name, tostring(D.row(name) == D.ROWS[name] and D.row(name, 1) == D.ROWS[name .. "_order"]), "true")
end
for name, row in pairs(D.ROWS) do
  is("its own machines keep what they feed: " .. name, tostring(row.machines == "left"), tostring(name == "build" or name == "build_order"))
end
is("a row there isn't", tostring(pcall(D.decide, {row = "anny", need = 1, quality = "normal"}, {})), "false")

-- 2. Near and far.
is("near and enough", said("any", 5, {at(1, "o", 10, 20)}), "done 1:20")
is("near and enough: nothing farther is asked for", tostring(pcall(function()
  D.decide({row = "any", need = 5, quality = "normal"}, {here = {x = 0, y = 0}, at = {x = 0, y = 0}, looking = false, near = {at(1, "o", 10, 20)}, stack = 50, raw = true,
    emptied = function() return false end, now = function() return nil end, far = error})
end)), "true")
is("a long round near: what lies farther off is weighed too", said("any", 5, {at(1, "g", 95, 20)}, {far = {far(at(2, "f", 70, 20))}}), "done 2:20")
is("a long round near, nothing better farther off", said("any", 5, {at(1, "g", 70, 20)}, {far = {far(at(2, "f", 90, 20))}}), "done 1:20")
is("short near, enough far", said("any", 20, {at(1, "o", 10, 5)}, {far = {far(at(2, "f", 200, 50))}}), "done 2:50")
is("short near, short far: the near ones, and why the far one was refused", said("any", 60, {at(1, "o", 10, 5), at(2, "g", 20, 9)}, {far = {far(at(3, "f", 200, 20))}, why = "not mine to take"}),
  "no 2:9 1:5 short 46 (not mine to take)")
is("nowhere", said("any", 7, {}, {why = "not mine to take"}), "no short 7 (not mine to take)")
-- (What the getting is short of, a part of it in its own chest past the view: it goes there for that part; not to the force's.
-- A build that doesn't say so goes only for all of it.)
is("a part of it in its own chest past the view: own_parts", said("own_parts", 20, {}, {far = {far(at(1, "o", 150, 5))}, stack = 100}), "no 1:5 short 15")
is("a part of it in its own chest past the view: the getting", said("build", 20, {}, {own_part = true, far = {far(at(1, "o", 150, 5))}, stack = 100}), "no 1:5 short 15")
is("a part of it in its own chest past the view: a build", said("build", 20, {}, {far = {far(at(1, "o", 150, 5))}, stack = 100}), "no short 20")
is("a part of it in the force's far chest: the getting", said("build", 20, {}, {own_part = true, far = {far(at(1, "f", 150, 5))}, stack = 100}), "no short 20")
is("another quality isn't looked for far off", said("any", 5, {}, {quality = "uncommon", far = {far(at(1, "f", 200, 50))}}), "no short 5")
is("a place both looks find counts once", said("any", 30, {at(1, "f", 60, 20)}, {far = {far(at(1, "f", 60, 20)), far(at(2, "f", 70, 5))}}), "no 1:20 short 10")

-- 3. While the base is still being looked through.
is("enough close by: no wait", said("any", 5, {at(1, "o", 10, 20)}, {looking = true}), "done 1:20")
is("enough a long way off: waits", said("any", 5, {at(1, "g", 95, 20)}, {looking = true}), "wait 1:20")
is("who never goes far waits for it too", said("order_big", 5, {at(1, "g", 95, 20)}, {looking = true}), "wait 1:20")
is("the same once it has taken long enough", said("any", 5, {at(1, "g", 95, 20)}, {looking = true, anyway = true}), "done 1:20")
is("short: waits", said("any", 30, {at(1, "o", 10, 20)}, {looking = true}), "wait 1:20 short 10")
is("short, and it has taken long enough: waits still, its asker gives up", said("any", 30, {at(1, "o", 10, 20)}, {looking = true, anyway = true}), "wait 1:20 short 10")

-- 4. The walk.
is("its own past 100 tiles, a thing only machines make: a stack's worth of walk", said("any", 5, {at(1, "o", 120, 20)}, {stack = 100}), "done 1:20")
is("its own past 100 tiles, something dug: the ten it may bring aren't worth it", said("any", 5, {at(1, "o", 120, 20)}), "no short 5")
is("given, past 100 tiles, something dug: a stack of it is worth the walk", said("any", 5, {at(1, "g", 120, 200)}), "done 1:200")
is("at 100 tiles nothing is weighed", said("any", 1, {at(1, "o", 100, 1)}), "done 1:1")
is("the force's comes weighed", said("any", 1, {at(1, "f", 120, 1)}), "done 1:1")
is("the round starts where the last stop left it", said("any", 5, {at(1, "o", 10, 20), at(2, "o", 60, 20)}, {at = {x = 60, y = 0}}), "done 2:20")

-- 5. Whose, between about equal ones; the fewest stops; ties.
is("its own before a given one a little nearer", said("any", 5, {at(1, "g", 10, 20), at(2, "o", 12, 20)}), "done 2:20")
is("a given one that much nearer", said("any", 5, {at(1, "g", 10, 20), at(2, "o", 16, 20)}), "done 1:20")
is("equal in all: the lower number", said("any", 5, {at(9, "o", 10, 20), at(4, "o", 10, 20)}), "done 4:20")
is("two near ones or one a little farther: one stop", said("any", 20, {at(1, "o", 10, 10), at(2, "o", -10, 10), at(3, "o", 20, 20)}), "done 3:20")
do
  local many = {}
  for i = 1, 30 do many[i] = at(i, "o", i, 1) end
  local _, a = said("any", 30, many)
  is("thirty places with one each: twenty-four stops", a.state .. " " .. #a.lines .. " short " .. tostring(a.short), "no 24 short 6")
end

-- 6. Its own machine that an arm empties.
local function arm(...) local set = {} for _, u in ipairs({...}) do set[u] = true end return function(p, sure) return sure or set[p.unit] == true end end
is("the one no arm empties, a little farther", said("any", 5, {at(1, "o", 10, 20), at(2, "o", 30, 20)}, {emptied = arm(1)}), "done 2:20")
is("the one an arm empties when the other is a long way off", said("any", 5, {at(1, "o", 10, 20), at(2, "o", 60, 20)}, {emptied = arm(1)}), "done 1:20")
do
  local many, sure, unsure, others = {}, 0, 0, 0
  for i = 1, 60 do many[i] = at(i, "o", i, 1) end
  many[61], many[62] = at(61, "g", 5, 1), at(62, "f", 5, 1)
  said("any", 60, many, {emptied = function(p, is_sure)
    if p.whose ~= "own" then others = others + 1 end
    if is_sure then sure = sure + 1 else unsure = unsure + 1 end
    return true
  end})
  is("sixty emptied by arms: twenty-four are asked, the rest taken to be", (unsure <= 24 and "24 at most" or unsure) .. ", " .. (sure > 0 and "then sure" or "none sure") .. ", " .. others .. " not its own", "24 at most, then sure, 0 not its own")
end

-- 7. What it holds by now.
is("less than when it was looked at: another", said("any", 10, {at(1, "f", 10, 20), at(2, "f", 30, 20)}, {now = function(p) return p.unit == 1 and 3 or 20 end}), "done 2:20")
is("gone by now", said("any", 10, {at(1, "f", 10, 20)}, {now = function() return 0 end}), "no short 10")
is("enough by now, less when it was looked at", said("order", 10, {at(1, "f", 10, 4)}, {now = function() return 12 end}), "done 1:12")

-- 8. What stays.
is("part of it is promised to somebody else", said("gear", 10, {at(1, "o", 10, 20, {keeps = 15})}), "no 1:5 short 5")
is("the same to who takes it all", said("any", 10, {at(1, "o", 10, 20, {keeps = 15})}), "done 1:20")
is("a machine's gears stay in its chest, there are others", said("gear", 5, {at(1, "o", 10, 20, {keeps = 20}), at(2, "g", 40, 9)}), "done 2:9")
is("what an order put away stays, there is more", said("gear", 5, {at(1, "o", 10, 20, {put_away = true}), at(2, "f", 40, 9)}), "done 2:9")

-- 9. The long way. Its own: those with some or making it, the nearest five, one an arm empties counted farther off.
local function makers(list, emptied)
  local t = {}
  for _, p in ipairs(D.makers(list, {x = 0, y = 0}, emptied or function() return false end)) do t[#t + 1] = p.unit end
  return table.concat(t, " ")
end
local function maker(unit, x, n_, makes) return {unit = unit, x = x, y = 0, n = n_, makes = makes} end
is("makers: nearest first, ties by number, one with nothing that makes none left out",
  makers({maker(3, 30, 1), maker(2, 10, 0, true), maker(5, 10, 4), maker(1, 20, 0)}), "2 5 3")
is("one an arm empties after a farther one", makers({maker(1, 10, 5), maker(2, 30, 5)}, function(p) return p.unit == 1 end), "2 1")
is("emptied, and yet nearer by more than that", makers({maker(1, 10, 5), maker(2, 60, 5)}, function(p) return p.unit == 1 end), "1 2")
do
  local six, asked, many = {}, 0, {}
  for i = 1, 6 do six[i] = maker(i, i, 1) end
  is("six makers give five", makers(six), "1 2 3 4 5")
  for i = 1, 40 do many[i] = maker(i, i, 1) end
  makers(many, function() asked = asked + 1 return true end)
  is("forty emptied: twenty-four are asked", tostring(asked), "24")
end

is("an order goes far", said("order", 20, {at(1, "o", 10, 5)}, {far = {far(at(2, "f", 200, 50))}}), "done 2:50")
local function part(need, near, fars) return said("order", need, near, {far = fars, stack = 100}) end
is("a far place with a part of it", part(25, {}, {far(at(1, "o", 300, 20))}), "no 1:20 short 5")
is("too little to be worth the walk", said("order", 10, {}, {far = {far(at(1, "o", 300, 5))}}), "no short 10")
is("near and far together bring it all", part(25, {at(1, "o", 10, 10)}, {far(at(2, "o", 300, 20))}), "done 1:10 2:20")
is("two far places, not enough between them", part(25, {}, {far(at(1, "o", 300, 12)), far(at(2, "o", 310, 8))}), "no 1:12 2:8 short 5")
is("another row goes only for all of it", said("any", 25, {}, {far = {far(at(1, "o", 300, 20))}, stack = 100}), "no short 25")
is("a big order doesn't", said("order_big", 20, {at(1, "o", 10, 5)}, {far = {far(at(2, "f", 200, 50))}}), "no 1:5 short 15")
is("asked near, an order goes no farther", said("order", 20, {at(1, "o", 10, 5)}, {near_only = true, far = {far(at(2, "f", 200, 50))}}), "no 1:5 short 15")
-- Sure death on the way: judged only of a far place it would go to.
local judged
local function dead(...) local set = {} for _, u in ipairs({...}) do set[u] = true end judged = 0 return function(p) judged = judged + 1 return set[p.unit] == true, true end end -- (each a place of its own, judged just now)
local two = {far(at(1, "o", 300, 20)), far(at(2, "f", 320, 20))}
is("sure death on the way: not gone to", said("order", 5, {}, {far = {far(at(1, "o", 300, 20))}, stack = 100, deadly = dead(1)}), "no short 5")
is("sure death on the way: the next one instead", said("order", 5, {}, {far = two, stack = 100, deadly = dead(1)}), "done 2:20")
is("one judged when the first will do", said("order", 5, {}, {far = two, stack = 100, deadly = dead()}) .. " judged " .. judged, "done 1:20 judged 1")
is("none judged when none would be gone to", said("order", 10, {}, {far = {far(at(1, "o", 300, 5))}, deadly = dead()}) .. " judged " .. judged, "no short 10 judged 0")
for _, row in ipairs({"any", "craft", "far", "can_gather", "before_drills", "gear"}) do
  is("sure death on the way, row " .. row, said(row, 5, {}, {far = {far(at(1, "o", 300, 20))}, stack = 100, deadly = dead(1)}), "no short 5")
end
-- What a hand can make now counts by the piece, not for a stack.
is("made by hand: one isn't worth 300 tiles", said("order", 1, {}, {far = {far(at(1, "o", 300, 100))}, stack = 100, made = true}), "no short 1")
is("made by hand: two hundred are", said("order", 200, {}, {far = {far(at(1, "o", 300, 200))}, stack = 100, made = true}), "done 1:200")
is("made by hand: the force's too, weighed as they come", said("order", 1, {}, {far = {far(at(1, "f", 300, 100))}, stack = 100, made = true}), "no short 1")
is("not made by hand: one is worth a stack", said("order", 1, {}, {far = {far(at(1, "o", 300, 100))}, stack = 100}), "done 1:100")
is("sure death: after four dead ways it looks no farther", said("order", 5, {}, {far = {far(at(1, "o", 300, 20)), far(at(2, "o", 310, 20)), far(at(3, "o", 320, 20)), far(at(4, "o", 330, 20)), far(at(5, "o", 340, 20))}, stack = 100, deadly = dead(1, 2, 3, 4)}) .. " judged " .. judged, "no short 5 judged 4")
-- (Four of one place are one dead way: the safe one past them is still looked at.)
local camp = dead(1, 2, 3, 4)
local seen
is("sure death: four dead ones of one place hide no other", said("order", 5, {}, {far = {far(at(1, "o", 300, 20)), far(at(2, "o", 301, 20)), far(at(3, "o", 302, 20)), far(at(4, "o", 303, 20)), far(at(5, "o", 340, 20))}, stack = 100, deadly = function(p) local is_dead = camp(p) local new = not is_dead or not seen seen = seen or is_dead return is_dead, new end}) .. " judged " .. judged, "done 5:20 judged 5")
-- How much a trip brings, for counting: a part is brought too.
local function trip(near, ...) return said("gear", 50, near, {far = {...}, stack = 50}) end
is("counting: twenty in its own far chest", trip({}, far(at(1, "o", 200, 20))), "no 1:20 short 30")
is("counting: fifteen to spare in the force's", trip({}, far(at(1, "f", 200, 15))), "no 1:15 short 35")
is("counting: three near and twenty far", trip({at(1, "o", 10, 3)}, far(at(2, "o", 200, 20))), "no 2:20 1:3 short 27")
is("counting: twelve and eight in two far chests", trip({}, far(at(1, "o", 200, 12)), far(at(2, "o", 210, 8))), "no 1:12 2:8 short 30")
is("counting: four hundred in the force's", trip({}, far(at(1, "f", 200, 400))), "done 1:400")
-- Arming takes by the row it counts with: a far place that holds a part is gone to.
is("gear: twenty of the fifty wanted in its own far chest", said("gear", 50, {}, {far = {far(at(1, "o", 200, 20))}, stack = 50}), "no 1:20 short 30")
for row, want in pairs({gear = "no short 5", support = "done 1:5"}) do -- (a list of two: the order is no matter)
  is(row .. ": five, 150 off: a siege's support is gone for, the walk is the siege's to judge", said(row, 5, {}, {far = {far(at(1, "o", 150, 5))}}), want)
end
-- What was given: after them, one far off only when worth it.
local function given(list, have, need)
  local t = {}
  for _, p in ipairs(D.given(list, have or {}, need, {here = {x = 0, y = 0}, stack = 50, raw = true})) do t[#t + 1] = p.unit end
  return table.concat(t, " ")
end
is("given: 150 off, a stack of it is worth it, five aren't", given({maker(1, 150, 200), maker(2, 150, 5)}, {}, 5), "1")
is("given: with no need all of them, but those already among the makers", given({maker(1, 150, 5), maker(2, 10, 5)}, {[2] = true}), "1")

-- The order of its ways.
local function long(ask, f)
  ask.row, ask.need = ask.row or "order", ask.need or 5
  local a = D.long(ask, {coming = function() return f.coming end, others = function() return f.others end, has = function() return f.has end,
    round = function() return f.round or {state = "no", lines = {}} end,
    makers = function() local l = {} for i, u in ipairs(f.makers or {}) do l[i] = {unit = u} end return l end,
    given = function() local l = {} for i, u in ipairs(f.given or {}) do l[i] = {unit = u} end return l end,
    force = function() return f.force and {unit = f.force}, f.looking end,
    kit = f.kit and function() return {{unit = f.kit, n = 10}} end,
    far_round = function() return f.far_round or {state = "no", lines = {}} end})
  if ask.first then return a.any and "some" or "none" end
  local t = {a.state}
  for _, p in ipairs(a.lines) do t[#t + 1] = p.how .. (p.unit and (":" .. p.unit) or "") end
  if a.round then t[#t + 1] = "round" end
  return table.concat(t, " ")
end
local round = {state = "done", lines = {{unit = 7}}}
local function farther() return {state = "done", round = true, lines = {{unit = 8, far = true}}} end
is("long: what is farther off, when the force's near are done", long({after = true}, {far_round = farther()}), "done take:8 round")
is("long: the kit chest after all else", long({after = true}, {kit = 6}), "done take:6 round")
is("long: the kit chest after what is farther off, for what that leaves", long({after = true, need = 9}, {kit = 6, far_round = {state = "no", short = 4, round = true, lines = {{unit = 8, far = true}}}}), "done take:8 take:6 round")
is("long: no kit chest when what is farther off has it all", long({after = true}, {kit = 6, far_round = farther()}), "done take:8 round")
is("long: the force's near before the kit chest", long({after = true}, {kit = 6, force = 9}), "no take:9")
is("long: no kit chest while what was given has some", long({}, {kit = 6, given = {3}}), "no wait:3")
is("long: an owner's order sets out for the kit chest alone", long({first = true}, {kit = 6}), "some")
is("long: a guest's doesn't (no kit is handed in)", long({first = true}, {}), "none")
is("long: a guest's takes nothing of it", long({after = true}, {}), "no")
is("long: the force's near before what is farther off", long({after = true}, {force = 9, far_round = farther()}), "no take:9")
is("long: nothing far before a round and the makers", long({}, {far_round = farther()}), "no")
is("long: a far round that brings a part is gone, by the row that goes for one", long({after = true}, {far_round = {state = "no", short = 2, round = true, lines = {{unit = 8, far = true}}}}), "no take:8 round")
is("long: worth setting out for what only lies far off", long({first = true}, {far_round = farther()}), "some")
is("long: a big order doesn't", long({row = "order_big", first = true}, {far_round = farther()}), "none")
is("long: the hand queue first", long({}, {coming = true, round = round, makers = {1}}), "wait coming")
is("long: a round that brings it all", long({}, {round = round, makers = {1}}), "done take:7 round")
is("long: its own then what was given, waited at", long({}, {makers = {1, 2}, given = {3}, force = 9}), "no wait:1 wait:2 wait:3")
is("long: a big order takes what is ready, from its own too", long({row = "order_big"}, {others = true, makers = {1}, given = {3}}), "no take:1 take:3")
is("long: a big order with only its own stock sets out for nothing", long({row = "order_big", first = true}, {others = false, has = true}), "none")
is("long: a big order sets out when others have some", long({row = "order_big", first = true}, {others = true}), "some")
is("long: any other sets out for what anybody has or makes", long({first = true}, {has = true}), "some")
is("long: and not for nothing", long({first = true}, {}), "none")
is("long: what the hand queue makes is worth setting out for", long({first = true}, {coming = true}), "some")
is("long: a round that broke off: its makers", long({broke = true}, {round = round, makers = {1}}), "no wait:1")
is("long: once it has set out, what others have is not asked again", long({row = "order_big"}, {others = false, makers = {1}}), "no take:1")
is("long: the look isn't over: waits", long({}, {round = {state = "wait", lines = {}}, makers = {1}}), "wait")
is("long: looked for long enough: no round, its makers", long({anyway = true}, {round = {state = "wait", lines = {{unit = 7}}}, makers = {1}}), "no wait:1")
is("long: the force's one at a time", long({}, {force = 9}), "no take:9")
is("long: after a round or the makers, the force's alone", long({after = true}, {round = round, makers = {1}, force = 9}), "no take:9")
is("long: the force's still looked through", long({after = true}, {looking = true}), "wait")
is("long: the tenth of the force's", long({after = true, trips = 9}, {force = 9}), "no take:9")
is("long: the tenth was the last", long({after = true, trips = 10}, {force = 9}), "no")

-- A mend's pack, a gun's shells, a vehicle's fuel and rounds: what was given is walked to however far, unless the way is sure death.
is("supplies: 20 shells in a given chest 300 off", said("supplies", 20, {at(1, "g", 300, 20)}, {stack = 1}), "done 1:20")
is("supplies: its own that far is weighed", said("supplies", 20, {at(1, "o", 300, 20)}, {stack = 1}), "no short 20")
local function past(units) local set = {} for _, u in ipairs(units) do set[u] = true end return function(p) return set[p.unit] == true, true end end
local line, a = said("supplies", 5, {at(1, "g", 30, 20)}, {stack = 100, deadly = past({1})})
is("supplies: a given chest past a nest", line, "no short 5")
is("supplies: and which chest it is", a.dead and a.dead[1].unit .. " " .. a.dead[1].x .. " " .. a.dead[1].avail or "none told", "1 30 20")
is("supplies: the next one instead", said("supplies", 5, {at(1, "g", 30, 20), at(2, "g", 40, 20)}, {stack = 100, deadly = past({1})}), "done 2:20")
local _, put = said("supplies", 5, {at(1, "o", 10, 20, {put_away = true})}, {stack = 100})
is("supplies: what an order put away is left, and told", put.aside and put.aside.unit .. " " .. put.state or "none told", "1 no")
is("supplies: a count leaves the chest past a nest too", said("supplies", 1000, {at(1, "g", 30, 20), at(2, "g", 40, 7)}, {stack = 100, most = true, deadly = past({1})}), "no 2:7 short 993")
is("supplies: an order's row isn't judged so", said("order", 5, {at(1, "g", 30, 20)}, {stack = 100, deadly = past({1})}), "done 1:20")

rcon.print(#out == 0 and "ok " .. n or table.concat(out, "\n"))
