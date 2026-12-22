-- Job kind travel on a one-way ride a compat pack offers (compat/loader.lua `ride`), where there's no ship: its own rocket, one each.
-- What of its pack wouldn't go into the rocket's hold is left in chests first; it walks to the rocket, stands by it for the flight and is
-- then on the other planet with its pack, the rocket used up. By script, and said so: such a rocket has no launch a character without a
-- player can do. The pack never leaves it, so a stop or a failure on the way loses nothing.
local util = require("scripts.core.util")
local memory = require("scripts.crew.memory")
local ship = require("scripts.crew.ship")
local engineer = require("scripts.crew.engineer")
local crafts = require("scripts.job.crafts")
local danger = require("scripts.combat.danger")
local compat = require("scripts.compat.loader")
local jobs_walking = require("scripts.job.jobs_walking")
local approach, wait_for_robots = jobs_walking.approach, jobs_walking.wait_for_robots

local P = {}
local shared_tiers -- (rec) -> the chests it may leave things in (kind_travel's)
local REACH = 8 -- how near the rocket it boards

local function hold_of(rocket) return rocket.hold.get_inventory(defines.inventory.chest) end

-- Whether another engineer is on its way to that rocket.
local function claimed(rec, silo)
  for _, id in ipairs(util.engineer_order()) do
    local r = storage.engineers[id]
    if r ~= rec then
      for _, job in pairs({r.job, r.held_order}) do
        if job.ride_silo == silo then return true end
      end
    end
  end
  return false
end

-- What of the main inventory a hold of `slots` stacks wouldn't take, whole items in name order: {item, count}. Ammo slots, trash and
-- what is worn stay on it, as on a player.
local function overflow(rec, slots)
  local main = rec.entity.get_main_inventory()
  local stacks, count, names = {}, {}, {}
  for i = 1, #main do
    local st = main[i]
    if st.valid_for_read then
      if not stacks[st.name] then stacks[st.name], count[st.name] = 0, 0; names[#names + 1] = st.name end
      stacks[st.name], count[st.name] = stacks[st.name] + 1, count[st.name] + st.count
    end
  end
  table.sort(names)
  local out, used = {}, 0
  for _, name in ipairs(names) do
    if used + stacks[name] <= slots then used = used + stacks[name] else out[#out + 1] = {item = name, count = count[name]} end
  end
  return out
end

local function dangerous(rec, surface, spot, force_it)
  local a = danger.assess(surface, spot, rec.entity.force)
  if a.level == "deadly" or (a.level == "risky" and not force_it) then
    return "where I would land on " .. surface.name .. " is " .. danger.describe(a) ..
      (a.level == "deadly" and "" or ". Tell me to go anyway (travel again with force true) only if your owner says so")
  end
end

-- The rocket it takes: ready, its hold empty, nobody else's on the way to it; the nearest. Else nil and why.
local function pick(rec, ride)
  local e = rec.entity
  local ready = ride.ready(e.force, e.surface)
  local best, best_d, loaded, free = nil, nil, false, 0
  for _, rocket in ipairs(ready) do
    if not claimed(rec, rocket.silo) then
      free = free + 1
      if not hold_of(rocket).is_empty() then loaded = true
      else
        local d = util.distance(e.position, rocket.silo.position)
        if not best_d or d < best_d then best, best_d = rocket, d end
      end
    end
  end
  if best then return best, nil, free end
  return nil, loaded and "the hold of every ready rocket has things somebody else put in: I don't take them, nor fly with them"
    or "no rocket of yours here is ready (each of us needs their own)"
end

-- The job, or a failure with why not. `args.force`: go though it leaves the others without a rocket, or it looks risky there.
function P.start(rec, ride, args, by)
  local e = rec.entity
  local why = ride.refusal(e.force)
  if why then util.fail("I can't take the one-way rocket: " .. why) end
  local rocket, none, free = pick(rec, ride)
  if not rocket then util.fail("I can't take the one-way rocket: " .. none) end
  local others = 0
  for _, player in pairs(e.force.players) do
    if player.physical_surface == e.surface then others = others + 1 end
  end
  if others > free - 1 and not args.force then
    util.fail("I'd leave the others without a rocket: " .. others .. " player(s) are still on " .. e.surface.name .. " and " .. (free - 1) ..
      " ready rocket(s) would be left for them. Tell me to go anyway (force true) only if your owner says so")
  end
  local planet = ride.planet()
  local surface = game.planets[planet].surface
  local risk = dangerous(rec, surface, e.force.get_spawn_position(surface), args.force)
  if risk then util.fail("Not going: " .. risk) end
  local _, left = memory.store_plan(rec, shared_tiers(rec), overflow(rec, #hold_of(rocket)))
  if #left > 0 then
    util.fail("My pack doesn't fit the rocket's hold and I have nowhere to leave the rest (" .. left[1].count .. " " .. left[1].item ..
      " and more may stay over): give me a chest with room (memory action chest) or empty my pack; I don't drop things on the ground")
  end
  if rec.travel and rec.travel.token or rec.recall_token then ship.release(rec) end
  memory.told(rec, by, "sent me to " .. planet .. " by the one-way rocket")
  return {kind_of = "ride", ride_silo = rocket.silo, rocket = rocket, planet = planet, force = args.force or nil, stage = "store",
    started = game.tick, by = by, describe = "travelling to " .. planet .. " by the one-way rocket",
    warnings = {"one way: this rocket can't come back; I stay on " .. planet .. " until there is a ship and a rocket silo",
      "my pack goes with me in the rocket's hold; what doesn't fit is left in chests"}}
end

-- `drop_off` (kind_travel): walks to the next chest of job.plan and leaves that there.
function P.tick(rec, job, drop_off)
  local e = rec.entity
  local ride = compat.ride(e.surface)
  if not ride then util.fail("I'm not where that rocket stands any more") end
  local rocket = job.rocket
  if not (rocket.silo.valid and rocket.hold.valid) then util.fail("The rocket I was going to ride is gone") end
  if not hold_of(rocket).is_empty() then util.fail("Somebody put things into the rocket's hold: I don't fly with them") end
  if job.stage == "store" then
    crafts.cancel(rec, "all")
    local over = overflow(rec, #hold_of(rocket))
    if #over == 0 then job.stage, job.plan = "board", nil return nil end
    if not job.plan or #job.plan == 0 then
      job.tries = (job.tries or 0) + 1
      local plan, left = memory.store_plan(rec, shared_tiers(rec), over)
      if job.tries > 4 or #left > 0 then util.fail("I can't leave what doesn't fit the rocket's hold, so I'm not boarding") end
      job.plan = plan
    end
    drop_off(rec, job)
    return nil
  end
  if not approach(rec, job, rocket.silo.position, REACH) then job.launch_at = nil return nil end
  if wait_for_robots(rec, job) then return nil end
  if not job.launch_at then
    job.launch_at = game.tick + ride.flight
    job.describe = "riding the rocket to " .. job.planet
  end
  if game.tick < job.launch_at then return nil end
  if #overflow(rec, #hold_of(rocket)) > 0 then job.stage, job.launch_at = "store", nil return nil end
  local surface = game.planets[job.planet].surface
  local spawn = e.force.get_spawn_position(surface)
  local risk = dangerous(rec, surface, spawn, job.force)
  if risk then util.fail("Not going: " .. risk) end
  local spot = surface.find_non_colliding_position("character", spawn, 64, 0.5)
  if not spot then util.fail("There is no free ground near the spawn of " .. job.planet .. " to land on") end
  crafts.cancel(rec, "all")
  local from = e.surface.name
  e.driving = false
  if not e.teleport(spot, surface) then util.fail("I couldn't get to " .. job.planet) end
  ride.leave(rocket)
  engineer.halt(rec)
  ship.switch_surface(rec, from, surface.name)
  return util.by_script({arrived_on = surface.name, position = util.pos(e.position), warnings = job.warnings,
    note = "I'm on " .. surface.name .. " with what I carried and wear. This was one way: what I built on " .. from .. " stays there."},
    "moved to " .. job.planet .. " and the rocket used up by script: its launch button works only for a player")
end

-- `tiers(rec)`: the chests kind_travel leaves things in.
function P.init(tiers) shared_tiers = tiers end

return P
