-- Job part: who has the engineer. Whatever wants it asks here by its name, does what it is told and adds no test of its own about who else
-- has it (docs/decisions.md has the table). What only the asker knows (health, a distance, enemies on its way, whether it has anything to do)
-- is whether it wants the engineer: it doesn't ask when it doesn't. A player's words for a job never ask: they cut (jobs.start).
--
-- What cuts the job it is at (or takes it free):
--   hit, near      something hit its body; an enemy in reach before the first hit
--   vehicle_hit    the vehicle it sits in was hit
--   storm          lightning, while it is hurt
--   reload         a turret under attack is nearly dry
--   sally          something of ours is bitten and it can win there
-- What takes it when it is free, in this order whichever clock looks first: nothing takes it while one above could.
--   1 corpse       its things, before anything else: the way is judged once, and it waits for nothing it could be sent on meanwhile
--   2 queue        what a player said last comes before what the mod does by itself; block, a player's too, waits for the queue itself
--   3 replace      a player's standing orders: a lost vehicle first (made once), then
--     keep_fed     the machines kept fed (due again every five seconds: after the one-off errand)
--     guard        turrets where something was lost in the last half minute (keep-busy's look sends for them): a loss that needs its
--                  turrets back doesn't wait for the pack, better ammo, a repair or the kit. A turret running low is loaded all the same.
--   4 its own      keep_busy (the goals and an order's drills too; it asks the keep-fed order's action itself), pack, refill (turrets low),
--                  better_ammo, repairs, kit and kit_pass. Among these no order but the clocks: keep-busy and the turrets' upkeep take
--                  turns (upkeep_turn, below), upkeep, repairs and kit share a clock and go in that order (events_ticks, `upkeep`)
-- A Stop (crew/stopped) is a fact read here, as the paused queue is: it holds corpse, replace, keep_fed, repairs, pack and sally; the kit's walks ask it
-- themselves (kit_stock).
-- Without walk or job, so in no order: rod (a lightning rod beside it), armour, leave_seat (its own work may get it out of a vehicle).
-- fall_back: getting away from what it can't meet, at once: over any job but one that gets away already.
-- A new claimant that holds others back counts as due only while its own look will take the engineer, or put it off: whatever its
-- look passes over would hold those below it for good.
local locate = require("scripts.core.where")
local job_chain = require("scripts.core.job_chain")
local engineer = require("scripts.crew.engineer")
local deaths = require("scripts.crew.deaths")
local memory = require("scripts.crew.memory")
local places = require("scripts.knowledge.guard_places")
local crafts = require("scripts.crew.crafts")
local shared = require("scripts.job.jobs_shared")
local stopped = require("scripts.crew.stopped")
local M = shared.facade
local kinds = shared.kinds

M.AI_QUIET_TICKS = 3 * 60 -- after the model's own call its turn may still be running: no errand of the mod's starts in it

-- What a job is, by its kind, else by its `defense` tag. One that is in neither may be cut by all of them.
local KINDS = {clear = "fight", evade = "fight", shelter = "shelter", drive = "drive", travel = "trip", volley = "gun"}
local TAGS = {arm = "arming", arty = "gun", fortify = "gun", upkeep = "reload", rounds = "rounds"}
-- What doesn't cut each.
local SPARED = {
  fight = {hit = true, near = true, vehicle_hit = true, storm = true, reload = true, sally = true},
  shelter = {storm = true, reload = true, sally = true},
  drive = {vehicle_hit = true, sally = true},
  trip = {sally = true},
  gun = {sally = true},
  arming = {reload = true, sally = true},
  reload = {reload = true},
  rounds = {hit = true, near = true, reload = true, sally = true, storm = true}, -- (the one trip for rounds: it goes bitten)
}

-- Nothing under way: no job, no order held for a refuelling trip, none waiting for its drills.
local function idle(rec) return not (rec.job or rec.starter or rec.held_order) end
-- Whether it may walk off for something of its own in front of what is asked of it: not over an order that waits (for its drills, or
-- for a refuelling trip). Whether something is on it is calm's to say.
-- Second result of a no: the reason, naming what waits.
function M.may_leave(rec)
  if rec.starter then return false, {code = "order_waits"} end
  if rec.held_order then return false, {code = "order_waits", refuelling = true} end
  return true
end
-- And free to walk off and work: on foot, nothing being crafted.
local function hands(rec) return idle(rec) and not rec.entity.vehicle and not crafts.busy(rec) end
local function talking(rec)
  local at = (storage.ai_turn or {})[rec.id]
  return at ~= nil and game.tick - at < M.AI_QUIET_TICKS
end
local function kit_off(rec) return rec.defense ~= nil and rec.defense.kit_on == false end
-- The job that takes a free moment: only what the mod does for keep-busy and the goals gives way, and is decided again; to a queued
-- step a hung block's job does too (the block starts it again).
local function next_step(rec, blocks_too)
  local job = rec.job
  if not job then return "free" end
  return (job.auto or job.rounds_trip or (blocks_too and job.block)) and "drop" or nil
end

-- Whether each could have the engineer now, the order aside: the setting, the Stop, the paused queue and the rest are read here.
local TAKES = {
  corpse = function(rec)
    return not (rec.job or rec.entity.vehicle or rec.corpse_forgotten or stopped.holds(rec, "corpse") or locate.aboard(rec)) and "free" or nil
  end,
  queue = function(rec)
    if rec.starter or rec.held_order or locate.aboard(rec) or M.queue_paused(rec) then return nil end
    return next_step(rec, true)
  end,
  block = function(rec)
    if rec.starter or rec.held_order or M.queued(rec, true) then return nil end
    if rec.entity.vehicle and not engineer.may_get_out(rec) then return nil end
    return next_step(rec)
  end,
  replace = function(rec) return hands(rec) and not (stopped.holds(rec, "orders") or talking(rec)) and "free" or nil end,
  keep_fed = function(rec) return hands(rec) and not (stopped.holds(rec, "orders") or locate.aboard(rec) or talking(rec)) and "free" or nil end,
  -- (An order waiting for its drills is keep-busy's to serve: no `idle` here.)
  keep_busy = function(rec) return not (rec.job or rec.crafting or talking(rec)) and "free" or nil end,
  -- (Keep-busy's look sends for the turrets: free as that is.)
  guard = function(rec) return not (rec.job or rec.crafting or talking(rec) or locate.aboard(rec)) and "free" or nil end,
  pack = function(rec) return hands(rec) and not (kit_off(rec) or stopped.holds(rec, "pack") or locate.aboard(rec)) and "free" or nil end,
  -- (In a seat too: it loads what the seat reaches. Its crafting goes on while it walks: ammo goes first in the craft queue.)
  refill = function(rec) return idle(rec) and "free" or nil end,
  better_ammo = function(rec) return idle(rec) and not crafts.busy(rec) and "free" or nil end,
  repairs = function(rec) return hands(rec) and not stopped.holds(rec, "mending") and "free" or nil end,
  kit = function(rec) return hands(rec) and not (kit_off(rec) or locate.aboard(rec)) and "free" or nil end,
  -- (What a job borrowed goes back whether the kit is on or off.)
  loan = function(rec) return hands(rec) and not locate.aboard(rec) and "free" or nil end,
  -- (A pass under way, or gear to put back: it may be crafting for it.)
  kit_pass = function(rec) return idle(rec) and not (rec.entity.vehicle or kit_off(rec) or locate.aboard(rec)) and "free" or nil end,
}
-- The order, and whether each of those that hold others back has something to do now (who keeps its list says).
local ORDER = {
  {"corpse", deaths.due},
  {"queue", function(rec) return M.queued(rec) end}, -- (job/tasks.lua's)
  {"replace", memory.replace_due},
  {"keep_fed", memory.keep_due},
  {"guard", places.due},
}
-- How many of ORDER go before each.
local BEHIND = {corpse = 0, queue = 1, block = 1, replace = 2, keep_fed = 3, keep_busy = 3, guard = 4, refill = 4,
  pack = 5, better_ammo = 5, repairs = 5, kit = 5, kit_pass = 5, loan = 5}

-- Whether `why` may have the engineer now, and what becomes of the job it is at: "free" (it is at nothing), "keep" (the job is set aside and
-- goes on after), "drop" (it is decided again); nil: it may not. `other` (sally): the thing bitten is another player's, so only when idle.
-- A second answer with some nils: "waits" (one above could take it now), "fighting" (a hit in its own fight: nothing to tell of).
function M.may_break(rec, why, other)
  local behind = BEHIND[why]
  if behind then
    local how = TAKES[why](rec)
    for i = 1, how and behind or 0 do
      local above = ORDER[i]
      if TAKES[above[1]](rec) and above[2](rec) then return nil, "waits" end
    end
    return how
  end
  local job = rec.job
  local vehicle = rec.entity.vehicle
  if why == "rod" then
    -- (Not while it flees or shelters; beside any other job it puts one up and goes on.)
    if vehicle or (job and (job.kind == "evade" or job.kind == "shelter")) then return nil end
    return job and "keep" or "free"
  end
  if why == "armour" then return not job and "free" or nil end
  -- (The one trip for rounds after a Stop: at nothing, or at an escape with nothing set aside under it, which the trip is instead.)
  if why == "rounds" then
    local away = not job or (job.kind == "evade" and not job.aside)
    return away and not (vehicle or rec.starter or rec.held_order or locate.aboard(rec)) and "free" or nil
  end
  if why == "fall_back" then
    -- (A job that went on would walk it back into what it falls back from: it waits.)
    if vehicle or (job and (job.kind == "evade" or job.kind == "shelter")) then return nil end
    return job and "keep" or "free"
  end
  if why == "leave_seat" then return (not vehicle or rec.starter or engineer.may_get_out(rec)) and "free" or nil end
  -- (A kind with a fight of its own says where it stands in it: "watching", "over", "fighting" or "between".)
  local kind = job and kinds[job.kind]
  local says = kind and kind.fighting and kind.fighting(rec, job)
  if why == "hit" and says == "fighting" then return nil, "fighting" end
  if why == "sally" and (locate.aboard(rec) or kit_off(rec) or stopped.holds(rec, "sally") or (other and not idle(rec))) then return nil end
  -- (In a vehicle's seat nothing is done on foot: only a hit on the vehicle itself has it drive off.)
  if vehicle and why ~= "vehicle_hit" then return nil end
  if not job then return "free" end
  -- (Spidertrons sent to fight are not its own fight: bitten where it stayed, it gets away; it loads a turret under attack and goes
  -- for a bite it can win; the clear waits, and goes on after.)
  if says == "watching" and (why == "hit" or why == "near" or why == "reload" or why == "sally") then return "keep" end
  local spared = SPARED[KINDS[job.kind] or TAGS[job.defense]]
  -- (Between its fights a bite gets through; over, and only waiting to fetch its turrets, an enemy in reach does too.)
  local through = (says == "between" and why == "hit") or (says == "over" and (why == "hit" or why == "near"))
  -- (Arming that stands at a machine has on what it fetched: a turret under attack doesn't wait for the rest.)
  local stands = job.current and job.current.says
  if spared and spared[why] and not (through or stands) then return nil end
  return "keep"
end

-- Keep-busy's jobs and the upkeep's take turns (autopilot asks before it decides): the upkeep goes first when its `try` takes
-- something up, a job or a craft, then keep-busy has one, so neither starves the other.
function M.upkeep_turn(rec, try)
  local d = rec.defense or {}
  rec.defense = d
  if d.had_turn then
    d.had_turn = nil
    return false
  end
  try(rec)
  d.had_turn = (rec.job or rec.crafting) and true or nil
  return d.had_turn == true
end

-- Whether a fight is among what it is at, also one set aside for a trip in the middle of it (a siege's).
function M.at_fight(rec)
  return job_chain.find(rec, function(job) return KINDS[job.kind] == "fight" end) ~= nil
end

return {}
