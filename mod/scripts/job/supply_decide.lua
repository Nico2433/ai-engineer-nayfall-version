-- Supply, the working out: which places bring what is asked, by one table (ROWS). It is handed facts and gives an answer: nothing of the game is
-- read, nothing is kept, and a case is a row of facts (the `obtain` suite). supply.lua gathers them; nobody else asks here.
local choice = require("scripts.knowledge.supply_choice")

local D = {}

-- Who asks, and what that lets it do. `own`, `given`, `force`: whose places near it are asked; `far`: what is farther off, when nothing nearer brings it
-- all and the walk is worth it. `keeps`, `put_away` = "left": what a chest keeps for what it feeds, and what an order had it put there, stay.
-- `again`: the row a take that fell short is asked again by, where it isn't its own. (One for each way it was asked before; they go with their askers.)
D.ROWS = {
  any = {own = true, given = true, force = true, far = true}, -- keep-fed, better rounds, a clear's ammo, a craft's raw parts
  order = {own = true, given = true, force = true}, -- give, insert, place
  craft_made = {own = true, given = true, force = true, far = true, keeps = "left"}, -- a craft's made parts
  quality = {own = true, given = true}, -- a ghost's part, at its quality
  own_parts = {own = true}, -- a goal's parts, out of its own buildings
  far = {force = true, far = true, put_away = "left"}, -- the same past what it holds and was given, before it digs
  can_gather = {far = true, put_away = "left"}, -- whether those can be had
  before_drills = {far = true, again = "any"}, -- what an order lacks, before drills go up for it
  gear = {own = true, given = true, force = true, far = true, keeps = "left", put_away = "left"}, -- arming, the kit
  gear_near = {own = true, given = true, force = true, keeps = "left", put_away = "left"}, -- the same: how much is about
}

function D.row(name)
  return D.ROWS[name] or error("supply: no row " .. tostring(name))
end

local LOOKS = 24 -- its own machines asked for their arms, in one answer
local ROUNDS = 4 -- choices read live at most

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

-- Which places bring `ask.need` of one item at `ask.quality` for the row `ask.row`: {state, lines, round, short, why}. "done": `lines` bring it all. "wait": the
-- base is still being looked through (`lines`: what is known by now). "no": `short` are had nowhere, `lines` are what near ones bring, `why` the nearest far
-- chest holding it was refused. `round`: the lines are in the order they are walked, else the fullest first. `ask.anyway`: it has been looked through for
-- long enough.
-- `facts`: here, at (where the round starts), looking, stack (the item's stack size), raw (a hand digs or smelts it); near, the places by now, each {unit, x, y,
-- n, whose = "own" | "given" | "force", keeps, put_away, lag, far}; and lookups, asked only of what is about to be chosen: far() (such places farther
-- off, and `why`), emptied(place, sure) (whether an arm empties its machine), now(place) (D.choose's).
-- Of a place it writes `avail`, `lag` and `cost`, nothing else.
function D.decide(ask, facts)
  local row, need, list, seen = D.row(ask.row), ask.need, {}, {}
  local farther = row.far and ask.quality == "normal"
  local function add(p)
    local n = p.n - (row.keeps == "left" and p.keeps or 0)
    if seen[p.unit] or n <= 0 or not (p.far and row.far or not p.far and row[p.whose]) or row.put_away == "left" and p.put_away then return end
    -- (The force's came weighed: base_supply's holders and far.)
    if p.whose ~= "force" then
      local d = choice.between(p, facts.here)
      if d > choice.WALK and not choice.worth(need, n, d, facts.stack, facts.raw) then return end
    end
    p.avail, seen[p.unit], list[#list + 1] = n, true, p
  end
  -- (Its own machine that an arm empties counts as farther off. Asked only of those it would go to, LOOKS at most: with all of so many emptied by arms,
  -- so is the rest of the works.)
  local asked, armed = {}, 0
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
      if armed == before then return stops, covers, cost end
      if armed >= LOOKS then for _, p in ipairs(list) do arm(p) end end
    end
  end
  -- (By what the places have now: one emptied while it was being chosen brings nothing, one that got more meanwhile brings it.)
  local function answer(waits, lines, round, why)
    local short = need
    for _, p in ipairs(lines) do short = short - p.avail end
    return {state = waits and "wait" or short <= 0 and "done" or "no", lines = lines, round = round, short = short > 0 and short or nil, why = why}
  end

  for _, p in ipairs(facts.near) do add(p) end
  local lines, covers, cost = chosen()
  if covers and (cost <= choice.NEAR or not facts.looking and not farther) then return answer(false, lines, true) end
  if facts.looking and not (covers and ask.anyway) then return answer(true, lines, false) end
  if not farther then return answer(false, lines, covers) end
  local near, more, why = #list, facts.far()
  for _, p in ipairs(more) do add(p) end
  if #list > near then
    local round, all = chosen()
    if all then return answer(false, round, true) end
  end
  return answer(false, lines, covers, why)
end

return D
