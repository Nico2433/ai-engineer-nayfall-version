-- Shared by autopilot's parts: the build order's constants, and what failed too often set aside. (Its state record and its log are crew/news.lua's.)

local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local news = require("scripts.crew.news")
local P = {}

-- (DRILL is what an order's starter places: jobs.from_patch checks exactly that drill.)
local DRILL, FURNACE, CHEST = jobs.STARTER_DRILL, jobs.STARTER_FURNACE, jobs.STARTER_CHEST
local POLE, LAB, PACK = "small-electric-pole", "lab", "automation-science-pack"
local NORTH, EAST, SOUTH, WEST = 0, 1, 2, 3 -- tool direction arguments

-- The AI counts as busy for this long after the app last said it was in a turn (it polls twice a second).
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
  -- (A machine another force's guns keep it from is left out of a round, the others are served.)
  if action and action.kind == "steps" and rec.guns_left and not action.args.tolerant then
    local kept = {}
    for _, s in ipairs(action.args.steps) do
      if not ((s.action == "insert" or s.action == "take") and enemies.left_out(rec, s.x, s.y)) then kept[#kept + 1] = s end
    end
    if #kept == 0 then return nil end
    action.args.steps = kept
  end
  local aside = action and rec.auto and rec.auto.aside
  local entry = aside and aside[same(action.describe)]
  return (not entry or game.tick >= entry.till) and action or nil
end
-- Why the job `action` is set aside: its last failure.
function P.why_aside(rec, action)
  local entry = rec.auto.aside[same(action.describe)]
  return tostring(entry.why)
end
-- (`key`: what it is counted under, when not its words.)
function P.tally(rec, what, ok, result, essential, key)
  local s, now = P.state(rec), game.tick
  key = key or same(what)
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
  entry.said = what .. " failed " .. MAX_FAILS .. " times the same way, so I leave it a while and try again" ..
    (essential and " every 5 minutes (it keeps the base running: have a look)" or " less and less often") .. ": " .. tostring(result)
  if entry.told[why] then return end
  entry.told[why] = true
  P.tell(rec, entry.said)
end
-- The stops of a round that went on past those that refused, each counted by its place: what keeps refusing rests alone, and it is
-- said. (Not the turrets' and arming's lists, which are no rounds. A stop whose item wasn't brought refused nothing: its failure
-- says `none`. `unbrought`: a step that never ran because its bundle failed, and what a save of the version before says of both.)
local function stop_key(x, y) return "fuel at " .. x .. "," .. y end -- (saved under this name since 0.2.80)
function P.tally_stops(rec, job)
  if job.defense then return end
  for _, d in ipairs(job.done_steps or {}) do
    local s = job.steps[d.step]
    if s.action == "insert" then P.tally(rec, "", true, nil, true, stop_key(s.x, s.y)) end
  end
  for _, s in ipairs(job.skipped or {}) do
    if s.action == "insert" and s.no ~= "none" and not s.unbrought then
      P.tally(rec, "putting " .. s.item .. " into the machine at " .. geometry.short_text(s), false, s.why, true, stop_key(s.x, s.y))
    end
  end
end
-- Nil, or while the stop at (x, y) rests the sentence that says so.
function P.stop_rests(rec, x, y)
  local aside = rec.auto and rec.auto.aside
  local entry = aside and aside[stop_key(x, y)]
  if not (entry and game.tick < entry.till) then return nil end
  return entry.said or "a machine at " .. geometry.short_text({x = x, y = y}) .. " refused " .. MAX_FAILS .. " times: " .. entry.why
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
P.state, P.note, P.tell, P.tell_once = news.state, news.note, news.tell, news.tell_once
return P
