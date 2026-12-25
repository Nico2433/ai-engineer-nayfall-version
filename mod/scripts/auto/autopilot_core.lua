-- Shared by autopilot's parts: the build order's constants, its state record (rec.auto) and its log (note, tell).

local jobs = require("scripts.job.jobs")
local where = require("scripts.core.where")
local gui = require("scripts.ui.gui")
local P = {}

-- (DRILL is what an order's starter places: jobs.from_patch checks exactly that drill.)
local DRILL, FURNACE, CHEST = jobs.STARTER_DRILL, jobs.STARTER_FURNACE, jobs.STARTER_CHEST
local POLE, LAB, PACK = "small-electric-pole", "lab", "automation-science-pack"
local NORTH, EAST, SOUTH, WEST = 0, 1, 2, 3 -- tool direction arguments

-- The AI counts as busy for this long after the app last said it was in a turn (it polls twice a second).
P.AI_QUIET_TICKS = 3 * 60
-- How long something waited on may give nothing to do, or get nowhere, before the rest goes on without it.
P.STALL_TICKS = 18000
-- A goal that failed this many times is skipped until keep-busy is turned on again.
local MAX_FAILS = 3
P.MAX_FAILS = MAX_FAILS -- (for test:lines-race)
-- Refuel when a machine is below LOW coal, then top up every machine below REFUEL to FILL (big top-ups
-- mean fewer trips around the base).
local LOW, REFUEL, FILL = 3, 10, 20
P.OTHER_FILL = 6 -- (a fuel of another kind: topped up to this)
-- Furnace outputs are collected from this many plates (a stone furnace stops at 100).
local COLLECT_AT = 40
-- Plates collected only while holding fewer than this many of them (10 stacks).
local CARRY_MAX = 1000
-- Kept on hand while plates smelt during the base: coal for refueling, stone for the next furnaces.
local COAL_RESERVE, STONE_RESERVE = 30, 20
-- Wood collected while waiting, once the base is up, for power poles (one wood makes two).
local WOOD_RESERVE = 50
-- Science packs kept in the lab, and crafted at a time; what the science assembler is topped up to.
local LAB_LOW, PACK_BATCH = 5, 10
local ASSEMBLER_LOW, ASSEMBLER_FILL = 5, 20
-- Iron gear wheels crafted in free time, up to this many, a batch at a time.
local GEAR, GEAR_TARGET, GEAR_BATCH = "iron-gear-wheel", 100, 10

-- A goal's name in survey's counts, and for failures and skips.
local function id(goal) return goal.count or (goal.kind .. ":" .. goal.ore) end
local key = id

local function state(rec)
  rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}}
  return rec.auto
end

-- What the build order did, for the app's terminal (it gets the last lines with each poll) and as a log
-- line in the owner's chat window (unless `told`: tell shows it as a progress line instead).
local LOG_KEEP = 20
local function note(rec, text, told)
  local s = state(rec)
  s.log = s.log or {}
  if #s.log > 0 and s.log[#s.log].text == text then return end
  -- (Off Nauvis a goal's job and keep-busy's waiting line alternate while one waits on the other: a line
  -- among the last few isn't said again.)
  if s.route == "general" then
    for i = math.max(1, #s.log - 3), #s.log do
      if s.log[i].text == text then return end
    end
  end
  s.log_n = (s.log_n or 0) + 1
  s.log[#s.log + 1] = {n = s.log_n, text = text}
  if #s.log > LOG_KEEP then table.remove(s.log, 1) end
  local player = not told and where.owner_player(rec) or nil
  if player then gui.note(rec.id, "build order: " .. text) end
end

-- Tell the owner in the chat window (as a grey progress line), and keep it for observe.
local function tell(rec, text)
  local s = state(rec)
  s.news = text
  note(rec, text, true)
  local player = where.owner_player(rec)
  if player then gui.log(rec.id, rec.name or "Engineer", text, true) end
end

-- The same failure said once: again only when the reason is another (what was given up is tried again after a while).
local function tell_once(rec, key, text)
  local s = state(rec)
  s.said = s.said or {}
  if s.said[key] == text then return end
  s.said[key] = text
  tell(rec, text)
end
P.tell_once = tell_once

P.DRILL = DRILL
P.CHEST = CHEST
P.FURNACE = FURNACE
P.PACK = PACK
P.POLE = POLE
P.LAB = LAB
P.EAST = EAST
P.NORTH = NORTH
P.SOUTH = SOUTH
P.WEST = WEST
P.MAX_FAILS = MAX_FAILS

-- Any action that keeps failing for the same reason is set aside for a while, whatever it is (M.finished counts, choose skips it):
-- one without a goal or a `fix` of its own would be chosen again for ever. Numbers don't make it another action or reason. Each
-- round doubles the wait, up to an hour; it is told once a reason, again only after it has worked in between. `essential` (fuel and
-- the machines' upkeep, the owner's standing orders, an order's own trip) is looked at again every 5 minutes for as long as it takes.
local ASIDE_FOR, ASIDE_MOST, FORGET = 5 * 3600, 60 * 3600, 60 * 3600
local function same(text) return (tostring(text):gsub("%d+", "#")) end
function P.open(rec, action)
  local aside = action and rec.auto and rec.auto.aside
  local entry = aside and aside[same(action.describe)]
  return (not entry or game.tick >= entry.till) and action or nil
end
-- Why the job `action` is set aside: its last failure.
function P.why_aside(rec, action)
  local entry = rec.auto.aside[same(action.describe)]
  return tostring(entry.why)
end
-- A build job that went through, yet put down a part where it had put the same one down CHURN times in CHURN_TICKS: what
-- it builds doesn't stay, and counting failures never sees it. The words for it, or nil.
local CHURN, CHURN_TICKS = 5, 10 * 3600
function P.churn(rec, steps)
  local s, now, said = P.state(rec), game.tick, nil
  s.placed = s.placed or {}
  for k, x in pairs(s.placed) do if now - x.tick > CHURN_TICKS then s.placed[k] = nil end end
  for _, st in ipairs(steps or {}) do
    if st.action == "place" and st.x then
      local k = st.item .. " at " .. st.x .. "," .. st.y
      local x = s.placed[k] or {n = 0, tick = now}
      s.placed[k], x.n = x, x.n + 1
      if x.n >= CHURN then said, s.placed[k] = "the " .. k .. " was put down " .. CHURN .. " times and never stayed", nil end
    end
  end
  return said
end
function P.tally(rec, what, ok, result, essential)
  local s, key, now = P.state(rec), same(what), game.tick
  s.tries, s.aside = s.tries or {}, s.aside or {}
  for k, x in pairs(s.tries) do if now - x.tick > FORGET then s.tries[k] = nil end end
  for k, x in pairs(s.aside) do if now - x.till > FORGET then s.aside[k] = nil end end
  if ok then
    s.tries[key], s.aside[key] = nil, nil
    return
  end
  local why, was = same(result), s.tries[key]
  if not (was and was.why == why) then
    was = {why = why, n = 0}
    s.tries[key] = was
  end
  was.n, was.tick = was.n + 1, now
  if was.n < MAX_FAILS then return end
  s.tries[key] = nil
  local entry = s.aside[key] or {rounds = 0, told = {}}
  s.aside[key] = entry
  entry.rounds, entry.why = entry.rounds + 1, tostring(result)
  entry.till = now + (essential and ASIDE_FOR or math.min(ASIDE_FOR * 2 ^ (entry.rounds - 1), ASIDE_MOST))
  if entry.told[why] then return end
  entry.told[why] = true
  P.tell(rec, what .. " failed " .. MAX_FAILS .. " times the same way, so I leave it a while and try again" ..
    (essential and " every 5 minutes (it keeps the base running: have a look)" or " less and less often") .. ": " .. tostring(result))
end
P.REFUEL = REFUEL
P.LOW = LOW
P.FILL = FILL
P.COLLECT_AT = COLLECT_AT
P.CARRY_MAX = CARRY_MAX
P.COAL_RESERVE = COAL_RESERVE
P.STONE_RESERVE = STONE_RESERVE
P.WOOD_RESERVE = WOOD_RESERVE
P.PACK_BATCH = PACK_BATCH
P.LAB_LOW = LAB_LOW
P.ASSEMBLER_LOW = ASSEMBLER_LOW
P.ASSEMBLER_FILL = ASSEMBLER_FILL
P.GEAR = GEAR
P.GEAR_TARGET = GEAR_TARGET
P.GEAR_BATCH = GEAR_BATCH
P.id = id
P.key = key
-- What keep-busy looks after on Nauvis whichever route it takes (turrets, pollution, repairs, storage).
function P.on_nauvis(rec)
  local planet = rec.entity.surface.planet
  return planet ~= nil and planet.name == "nauvis"
end
P.state = state
P.note = note
P.tell = tell
return P
