-- What keep-busy gave up on is tried again after a while: what failed may have been a biter, a player standing there or a
-- part that was missing. One thing at a time, half an hour of game after it was given up, doubling each time to two hours.
-- (What forgets by itself is left alone: turrets, growth in hand, storage, the ore lines' plan, goals, and jobs set aside. So is a step
-- marked "replaced" in `s.skipped`: something better does its work, nothing was given up.)
local P = {}
P.FIRST, P.MOST = 30 * 3600, 2 * 60 * 3600
P.GAP = 5 * 3600 -- between two things taken up again
P.EVERY = 600 -- how often it is looked at

local OWN = {turrets = true, grow = true, stash = true, ore_lines = true}

-- Everything given up: {[name] = {table, key}}.
local function given_up(s, max_fails, fuel_tries)
  local out = {}
  local function add(kind, t, key) out[kind .. ":" .. tostring(key)] = {t, key} end
  for key, n in pairs(s.fails or {}) do
    local k = tostring(key)
    -- (A drill's upgrade or repair is left after two tries, everything else after `max_fails`.)
    local limit = (k:find("^upgrade:") or k:find("^fix:")) and 2 or max_fails
    if not OWN[k] and not k:find("^goal:") and n >= limit then add("fails", s.fails, key) end
  end
  for key, why in pairs(s.skipped or {}) do
    if not OWN[key] and why ~= "replaced" then add("skipped", s.skipped, key) end
  end
  for key in pairs(s.skip or {}) do add("spot", s.skip, key) end
  -- (A column's room; a field's is looked for again by itself, its own mark only keeps it from being said twice.)
  for key in pairs(s.grow_blocked or {}) do
    if key:find("^column:") then add("grow", s.grow_blocked, key) end
  end
  if (s.fuel_drill_tries or 0) >= fuel_tries then add("own", s, "fuel_drill_tries") end
  return out
end

-- Takes up the thing that has waited longest, if its wait is over. `s`: the engineer's keep-busy state.
function P.again(s, max_fails, fuel_tries)
  local now = game.tick
  if now < (s.again_check or 0) then return end
  s.again_check = now + P.EVERY
  s.again = s.again or {} -- ({[name] = {due, times taken up, waiting}}: `times` outlives the wait, so it keeps growing)
  local given, best = given_up(s, max_fails, fuel_tries), nil
  for name in pairs(given) do
    local x = s.again[name] or {times = 0}
    s.again[name] = x
    if not x.due then x.due = now + math.min(P.FIRST * 2 ^ x.times, P.MOST) end
    -- (Ties by name: the same one on every peer.)
    local b = best and s.again[best]
    if x.due <= now and (not b or x.due < b.due or (x.due == b.due and name < best)) then best = name end
  end
  if not best or now < (s.again_at or 0) then return end
  local t, key = given[best][1], given[best][2]
  t[key] = nil
  if key == "fuel_drill_tries" then s.fuel_drill_repairs = nil end
  local x = s.again[best]
  x.due, x.times = nil, x.times + 1
  s.again_at, s.complete = now + P.GAP, nil
end

return P
