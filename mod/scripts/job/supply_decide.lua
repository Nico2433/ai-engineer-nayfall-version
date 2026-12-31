-- Supply, the working out: which places bring what is asked, by one table (ROWS). It is handed facts and gives an answer: nothing of the game is
-- read, nothing is kept, and a case is a row of facts (the `obtain` suite). supply.lua gathers them; nobody else asks here.
local choice = require("scripts.knowledge.supply_choice")

local D = {}

-- Who asks, and what that lets it do. `own`, `given`, `force`: whose places near it are asked; `far`: what is farther off, when nothing nearer brings it
-- all and the walk is worth it (`far = "part"`: also when it brings only a part of it; `least`: when what lies farther off brings that many). `keeps`, `put_away` = "left": what a chest keeps for what it feeds, and what an order had it put there, stay.
-- `again`: the row a take that fell short is asked again by, where it isn't its own. (One for each way it was asked before; they go with their askers.)
-- `machines = "left"`: what a chest keeps for what it feeds, its own machines keep too (what an arm takes on to a machine that needs it).
-- `calm`: a far place whose way is sure death isn't gone to.
-- `given = "anywhere"`: a given place is gone to however far, and not where the way there is sure death. `kit = "given"` (rounds): the kit chests count among them.
-- `kit = "first"` or "last": a kit chest comes before or after all else (`last`: only for its owner's ask), not among what was given. (No gathering has one: the gatherer lists none.) `waits`: it stands at a maker for its share. `belts = "left"`: a chest of its own keeps what an arm takes from it onto a belt too. `says`: a take that empties such a chest names the machine left without. `lists = false`: of these two a list of takes has neither. For the long way alone (D.long): `beside`: it goes at all only when a given chest or the force has some.
D.ROWS = {
  any = {own = true, given = true, force = true, far = true, calm = true}, -- what an order lacks, asked again
  order = {own = true, given = true, force = true, far = "part", waits = true, calm = true, kit = "last", lists = false}, -- give, insert, place
  order_big = {own = true, given = true, force = true, beside = true, kit = "last", lists = false}, -- the same, a big order that drills should make
  own_parts = {own = true, own_far = true, calm = true}, -- a goal's parts, out of its own buildings, past the view too where the walk is worth it
  far = {force = true, far = true, put_away = "left", calm = true}, -- the same past what it holds and was given, before it digs
  can_gather = {far = true, put_away = "left", calm = true}, -- whether those can be had
  before_drills = {far = true, again = "any", calm = true}, -- what an order lacks, before drills go up for it
  gear = {own = true, given = true, force = true, far = "part", keeps = "left", put_away = "left", calm = true}, -- arming, the kit
  -- the same for a clear somebody asked for: the kit chest after all else, as for their crafts
  gear_order = {own = true, given = true, force = true, far = "part", keeps = "left", put_away = "left", calm = true, kit = "last"},
  gear_near = {own = true, given = true, force = true, keeps = "left", put_away = "left"}, -- the same: how much is about
  -- a siege's support turrets and their rounds: `unweighed`, the walk is the asker's to judge (the siege's length, clear_support)
  support = {own = true, given = true, force = true, far = "part", keeps = "left", put_away = "left", calm = true, unweighed = true},
  support_order = {own = true, given = true, force = true, far = "part", keeps = "left", put_away = "left", calm = true, unweighed = true, kit = "last"},
  -- What the next pieces turn, a cell at a time, each set to what its askers get today:
  craft = {own = true, given = true, force = true, far = true, keeps = "left", calm = true}, -- its own crafts' parts
  -- a craft somebody asked for: a given chest at any distance, what a chest keeps for what it feeds taken and the machine named (`says`),
  -- its own machine that is making a part waited at, the kit chest last
  craft_order = {own = true, given = "anywhere", force = true, far = true, calm = true, kit = "last", waits = true, says = true},
  build = {own = true, given = true, force = true, far = true, keeps = "left", machines = "left", belts = "left", put_away = "left", calm = true}, -- its own works' parts
  build_order = {own = true, given = true, force = true, far = "part", keeps = "left", machines = "left", belts = "left", calm = true}, -- a player's ghosts
  feed = {own = true, given = true, force = true, far = true, keeps = "left", put_away = "left", calm = true}, -- its goals' labs and machines
  feed_order = {own = true, given = true, force = true, far = "part", least = 20, keeps = "left", calm = true}, -- a player's standing order (keep-fed)
  fuel = {own = true, given = true, force = true, far = "part", least = 20, keeps = "left", put_away = "left", calm = true}, -- keep-fed's fuel
  -- a mend's repair pack, the artillery's shells, a vehicle's fuel and rounds
  supplies = {own = true, given = "anywhere", force = true, far = "part", keeps = "left", put_away = "left", calm = true, kit = "given"},
  -- better rounds for the turrets
  rounds = {own = true, given = "anywhere", force = true, far = "part", keeps = "left", put_away = "left", calm = true, kit = "first"},
}

-- The row `name`, or its `_order` when somebody asked for it (`by`: whose order it is; nil: its own work). So no asker chooses between the two.
function D.row(name, by)
  return by and D.ROWS[name .. "_order"] or D.ROWS[name] or error("supply: no row " .. tostring(name))
end

local LOOKS = 24 -- its own machines asked for their arms, in one answer
local MAKERS, MAKER_LOOKS = 5, 24 -- the long way: its own it goes round, and how many are asked for their arms to tell which
local TRIPS = 10 -- the long way: the force's places it goes to, one a trip
local ROUNDS = 4 -- choices read live at most
local DEAD = 4 -- far ways found sure death in one answer: after so many it looks no farther, and says what it lacks

-- Why `p` is left, of the nearest whose way is sure death (`dead`), the nearest kept (`aside`) and what is too far: a code and the place.
local function left_for(p, dead, aside)
  if p == dead then return {code = "death", place = p} end
  if p ~= aside then return {code = "far", place = p} end
  return p.put_away and {code = "put_away", place = p} or {code = "kept", place = p}
end

-- The choice among `list` for `need` (choice.pick), its places read again: `now(place)`, how many it gives by now, nil when that is known. One that has
-- less counts for what it has, and the choice is made again. What gives nothing any more is no stop.
function D.choose(list, need, at, now)
  local stops, covers, cost
  for _ = 1, ROUNDS do
    stops, covers, cost = choice.pick(list, need, at)
    local less = false
    for _, p in ipairs(stops) do
      local n = now(p)
      if n then less, p.avail = less or n < math.min(p.avail, need), n end
    end
    if not less then break end
  end
  for i = #stops, 1, -1 do
    if stops[i].avail <= 0 then table.remove(stops, i) end
  end
  return stops, covers, cost
end

-- Whether a loose chest is among `lines`: what lies farther off is looked at first then.
local function loose(lines)
  for _, p in ipairs(lines) do
    if p.loose then return true end
  end
  return false
end

-- Which places bring `ask.need` of one item at `ask.quality` for the row `ask.row`: {state, lines, round, short, why}. "done": `lines` bring it all. "wait": the
-- base is still being looked through (`lines`: what is known by now). "no": `short` are had nowhere, `lines` are what near ones bring, `why` the nearest far
-- chest holding it was refused. `round`: the lines are in the order they are walked, else the fullest first. `ask.anyway`: it has been looked through for
-- long enough.
-- `facts`: here, at (where the round starts), looking, stack (the item's stack size), raw (a hand digs or smelts it), made (a hand can make what is asked, now); near, the places by now, each {unit, x, y,
-- n, whose = "own" | "given" | "force", keeps, put_away, lag, far}; and lookups, asked only of what is about to be chosen: far() (such places farther
-- off, and `why`; asked again without the places it is handed), deadly(place) (whether the way to it is sure death, asked only of a far one it would
-- go to), emptied(place, sure) (whether an arm empties its machine), now(place) (D.choose's).
-- Of a place it writes `avail`, `lag`, `cost` and `safe`, nothing else.
function D.decide(ask, facts)
  local row, need, list, seen, aside, theirs = D.row(ask.row, ask.by), ask.need, {}, {}, nil, nil
  local passed -- (the first that isn't worth the walk, or brings only a part where that won't do)
  local farther = (row.far or row.own_far) and ask.quality == "normal" and not ask.near -- (`near`: this once, no farther: the long way's way 2)
  local function add(p)
    local n = p.n - (row.keeps == "left" and p.keeps or 0)
    -- (The first that is left for what it holds, its own or the given ones before the force's, so who asked can say where it is.)
    if p.n > 0 and (n <= 0 or row.put_away == "left" and p.put_away) then
      if p.whose ~= "force" then aside = aside or p else theirs = theirs or p end
    end
    if seen[p.unit] or n <= 0 or not (p.far and (row.far or row.own_far and p.whose == "own") or not p.far and row[p.whose]) or row.put_away == "left" and p.put_away then return end
    -- (The force's came weighed: base_supply's holders and far.)
    -- (`made`: a hand makes it now, so it counts for what it is and not for a stack, the force's far places too.)
    local anywhere = row.given == "anywhere" and p.whose == "given"
    if not anywhere and (p.whose ~= "force" or p.far and facts.made) then
      local d = choice.between(p, facts.here)
      if d > choice.WALK and not row.unweighed and not choice.worth(need, n, d, facts.made and 1 or facts.stack, facts.raw) then
        passed = passed or p
        return
      end
    end
    p.avail, seen[p.unit], list[#list + 1] = n, true, p
  end
  -- (Its own machine that an arm empties counts as farther off. Asked only of those it would go to, LOOKS at most: with all of so many emptied by arms,
  -- so is the rest of the works.)
  local asked, armed, dead = {}, 0, {}
  -- (A given place this row goes to however far is left out of `of` where the way is sure death: judged only of those in `stops`.)
  local function leave_deadly(of, stops)
    local gone = {}
    for _, p in ipairs(row.given == "anywhere" and stops or {}) do
      if p.whose == "given" and not p.safe then
        if facts.deadly(p) then gone[p], dead[#dead + 1] = true, p else p.safe = true end
      end
    end
    for i = #of, 1, -1 do
      if gone[of[i]] then table.remove(of, i) end
    end
    return next(gone) ~= nil
  end
  local function chosen()
    while true do
      local stops, covers, cost = D.choose(list, need, facts.at, facts.now)
      local before = armed
      local function arm(p)
        if p.whose ~= "own" or p.far or asked[p.unit] then return end
        asked[p.unit] = true
        if facts.emptied(p, armed >= LOOKS) then armed, p.lag = armed + 1, choice.ARM_LAG end
      end
      for _, p in ipairs(stops) do arm(p) end
      if armed >= LOOKS and armed > before then for _, p in ipairs(list) do arm(p) end end
      if not leave_deadly(list, stops) and armed == before then return stops, covers, cost end
    end
  end
  -- (By what the places have now: one emptied while it was being chosen brings nothing, one that got more meanwhile brings it.)
  -- (`no`: why what is short isn't brought though some lies somewhere: {code, place}, the nearest to being had first.)
  local function answer(waits, lines, round, why)
    local short = need
    for _, p in ipairs(lines) do short = short - p.avail end
    local state = waits and "wait" or short <= 0 and "done" or "no"
    local p = state == "no" and (dead[1] or aside or theirs or passed) or nil
    return {state = state, lines = lines, round = round, short = short > 0 and short or nil, why = why, dead = dead[1] and dead or nil, aside = aside,
      no = p and left_for(p, dead[1], aside or theirs) or nil}
  end

  for _, p in ipairs(facts.near) do add(p) end
  local lines, covers, cost
  if ask.most then
    -- (A count: every place near, not a round of MOST stops; what is read now is what it gives. Of those farther off, one round.)
    lines = list
    leave_deadly(lines, {table.unpack(lines)})
    for _, p in ipairs(lines) do p.avail = facts.now(p) or p.avail end
    if facts.looking or not farther then return answer(facts.looking, lines, false) end
    list = {}
  else
    lines, covers, cost = chosen()
  end
  if covers and (cost <= choice.NEAR and not loose(lines) or not facts.looking and not farther) then return answer(false, lines, true) end
  if facts.looking and not (covers and ask.anyway) then return answer(true, lines, false) end
  if not farther then return answer(false, lines, covers) end
  local near, more, why = #list, facts.far()
  for _, p in ipairs(more) do add(p) end
  local gone, dead_ways = {}, 0
  while #list > near do
    local round, all = chosen()
    -- (No round brings it all: a row that goes for a part goes for the one that brings most; a count goes for what far ones bring besides.)
    local brings = 0
    for _, p in ipairs(round) do brings = brings + (p.far and p.avail or 0) end
    -- (Who says `own_part` goes for a part of it too, where all that lies far is its own: get_items.)
    local own_part = (row.own_far or ask.own_part) and brings > 0
    for _, p in ipairs(round) do own_part = own_part and (not p.far or p.whose == "own") end
    if not all and not ask.most and not own_part and (row.far ~= "part" or brings < (row.least or 0)) then
      passed = passed or list[near + 1]
      break
    end
    -- (A far stop whose way is sure death is no stop: judged only of those it would go to, each place once.)
    local again = false
    for _, p in ipairs(row.calm and round or {}) do
      if p.far and not p.safe and dead_ways < DEAD then
        local deadly, new = facts.deadly(p)
        if deadly then
          gone[p.unit], again, dead_ways, dead[#dead + 1] = true, true, dead_ways + (new and 1 or 0), p
        else
          p.safe = true
        end
      end
    end
    -- (After DEAD of them none is judged any more, and what isn't judged isn't gone to; what was found safe still is.)
    local over = dead_ways >= DEAD
    for i = #list, 1, -1 do
      local p = list[i]
      if gone[p.unit] or over and p.far and not p.safe then again = true table.remove(list, i) end
    end
    if not again then
      if ask.most then
        for _, p in ipairs(round) do lines[#lines + 1] = p end
        return answer(false, lines, false, why)
      end
      return answer(false, round, true, not all and why or nil)
    end
    if not over then
      for _, p in ipairs(facts.far(gone)) do add(p) end
    end
  end
  return answer(false, lines, covers, why)
end

-- The long way's own places, of `list` {unit, x, y, n (ready), makes, ...}: those with some or making it, the nearest MAKERS; one an arm empties
-- (`emptied`) counts as farther off.
function D.makers(list, here, emptied)
  local found, lags, plain = {}, {}, 0
  for _, p in ipairs(list) do
    if p.n > 0 or p.makes then p.d, found[#found + 1] = choice.between(p, here), p end
  end
  local function nearer(a, b)
    local da, db = a.d + (lags[a.unit] or 0), b.d + (lags[b.unit] or 0)
    if da ~= db then return da < db end
    return a.unit < b.unit
  end
  table.sort(found, nearer)
  -- (Asked of the nearest MAKER_LOOKS, until MAKERS of them have no lag: none after those comes before them.)
  for i, p in ipairs(found) do
    if i > MAKER_LOOKS or plain >= MAKERS then
      found[i] = nil
    elseif emptied(p, false) then
      lags[p.unit] = choice.ARM_LAG
    else
      plain = plain + 1
    end
  end
  table.sort(found, nearer)
  for i = #found, MAKERS + 1, -1 do found[i] = nil end
  return found
end

-- After them, of what was given: `list` {unit, x, y, n}, in its order, but those `have` has and, with a `need`, those not worth the walk.
function D.given(list, have, need, facts)
  local out = {}
  for _, p in ipairs(list) do
    local d = need and choice.between(p, facts.here)
    if not have[p.unit] and (not need or d <= choice.WALK or choice.worth(need, p.n, d, facts.stack, facts.raw)) then out[#out + 1] = p end
  end
  return out
end

-- The long way, for who waits for a whole order (supply.where's `long`): {state, lines, round, any (`first` alone)}. In this order: what the hand queue is making of it
-- is waited for (a line `how = "coming"`); a round of near places that brings it all (`round`, each `how = "take"`); its own that have or make it,
-- then what was given (`how`: "wait" at each for its share, or "take" what is ready); the force's, one a trip; then what is farther off, for what is still short, as a round. `ask`: row, need, first (nothing is planned: only `any`), after (a round or the makers have been gone to: the force's alone), broke (a round broke off), anyway (looked for long enough), trips (the force's so far).
-- `facts`, read only when reached: coming(), others() (a given chest or the force has some), has() (anybody's has some or makes it), round() (D.decide's answer), makers() (D.makers),
-- given(have) (D.given), force() -> the next place of the force's or nil, and whether the base is still being looked through,
-- far_round() (D.decide's answer with the row's far places), kit() (its kit chests that hold some, nearest first; only handed in for its owner's order).
function D.long(ask, facts)
  local row = D.row(ask.row)
  -- (A round of far places for a row that goes far: all of it, or a part for a row that goes for one; nil without one.)
  local function farther()
    if not row.far then return nil end
    local a = facts.far_round()
    if not a.round or a.state ~= "done" and row.far ~= "part" then return nil end
    for _, p in ipairs(a.lines) do
      if p.far then return a end
    end
  end
  -- (Asked before an order's first step: whether there is anything to set out for, wherever it lies.)
  if ask.first then
    local any
    if facts.coming() then any = true elseif row.beside then any = facts.others() else any = facts.has() or farther() end
    any = any or row.kit and facts.kit and #facts.kit() > 0
    return {state = "no", lines = {}, any = any and true or false}
  end
  if not ask.after then
    if facts.coming() then return {state = "wait", lines = {{how = "coming"}}} end
    -- (A round that broke off isn't tried again: its makers.)
    local a = not ask.broke and facts.round() or {state = "no"}
    if a.state == "done" and not loose(a.lines) then
      for _, p in ipairs(a.lines) do p.how = "take" end
      return {state = "done", lines = a.lines, round = true}
    end
    if a.state == "wait" and not ask.anyway then return {state = "wait", lines = {}} end
    local lines, have = facts.makers(), {}
    for _, p in ipairs(lines) do have[p.unit] = true end
    for _, p in ipairs(facts.given(have)) do
      if not (row.kit and p.kit) then lines[#lines + 1] = p end
    end
    if lines[1] then
      for _, p in ipairs(lines) do p.how = row.waits and "wait" or "take" end
      return {state = "no", lines = lines}
    end
  end
  local lent -- (a loose chest near: not gone to before what lies farther off has been looked at)
  if (ask.trips or 0) < TRIPS then
    local p, looking = facts.force()
    if looking then return {state = "wait", lines = {}} end
    if p then
      p.how, p.whose = "take", "force"
      if not p.loose then return {state = "no", lines = {p}} end
      lent = p
    end
  end
  local a = (ask.after or lent) and farther()
  if lent and not a then return {state = "no", lines = {lent}} end
  local lines, short = {}, ask.need or 1
  if a then
    lines, short = a.lines, a.short or 0
    for _, p in ipairs(lines) do p.how = "take" end
  end
  -- (Then the kit chest, for what is still short.)
  if ask.after and row.kit and facts.kit and short > 0 then
    for _, p in ipairs(facts.kit()) do
      if short <= 0 then break end
      p.how, p.avail, short = "take", p.n, short - p.n
      lines[#lines + 1] = p
    end
  end
  if not lines[1] then return {state = "no", lines = lines} end
  return {state = short <= 0 and "done" or "no", lines = lines, round = true}
end

return D
