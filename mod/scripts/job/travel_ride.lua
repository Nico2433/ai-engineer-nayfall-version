-- Job kind travel on a one-way ride a compat pack offers (compat/loader.lua `ride`), where there's no ship: its own rocket, one each.
-- A loaded rocket is ridden only when its owner says so (the request names it, or `force`); the cargo then goes with it, as a player's.
-- What of its pack wouldn't go into the rocket's hold is left in chests first; it walks to the rocket, rides it up in its cargo pod and,
-- after a player's flight time, is taken out and stands on the other planet with its pack, as such a rocket's player is. By script, and
-- said so: the silo it launches is the pack's copy (the real one launches only by a player's button), and the arrival is a teleport.
-- Everything that can refuse is asked before the launch; from there the flight is `rec.ride`, run by `sweep` whatever becomes of the job,
-- with `rec.travel` as in any pod (crew/ship.lua). The pack never leaves the character.
local util = require("scripts.core.util")
local memory = require("scripts.crew.memory")
local ship = require("scripts.crew.ship")
local engineer = require("scripts.crew.engineer")
local crafts = require("scripts.job.crafts")
local danger = require("scripts.combat.danger")
local compat = require("scripts.compat.loader")
local sources = require("scripts.knowledge.sources")
local marks = require("scripts.crew.marks")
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

-- Where an item comes in the hold's filling, by its prototype: gear and ammo, then what gets built, then made things, made fuel, and
-- last what nature gives (ore, wood, coal: there is more of it where it lands).
local GEAR = {ammo = true, gun = true, armor = true, capsule = true, module = true, ["repair-tool"] = true}
local NATURE = {tree = true, plant = true, fish = true}
local function rank(name)
  local item = prototypes.item[name]
  if GEAR[item.type] or item.place_as_equipment_result then return 1 end
  if item.place_result or item.place_as_tile_result then return 2 end
  for _, source in ipairs(sources.of(name)) do
    if source.resource or NATURE[prototypes.entity[source.name].type] then return 5 end
  end
  return item.fuel_value > 0 and 4 or 3
end

-- What of the main inventory a hold of `slots` stacks wouldn't take, whole items, the hold filled in `rank` then name order:
-- {item, count}. Ammo slots, trash and what is worn stay on it, as on a player.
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
  local ranks = {}
  for _, name in ipairs(names) do ranks[name] = rank(name) end
  table.sort(names, function(a, b)
    if ranks[a] ~= ranks[b] then return ranks[a] < ranks[b] end
    return a < b
  end)
  local out, used = {}, 0
  for _, name in ipairs(names) do
    if used + stacks[name] <= slots then used = used + stacks[name] else out[#out + 1] = {item = name, count = count[name]} end
  end
  return out
end

-- {item, count} entries, the most first, `n` of them named.
local function few(items, n)
  local list = {}
  for _, it in ipairs(items) do list[#list + 1] = it end
  table.sort(list, function(a, b)
    if a.count ~= b.count then return a.count > b.count end
    return a.item < b.item
  end)
  local named = {}
  for i = 1, math.min(#list, n) do named[i] = list[i].count .. " " .. list[i].item end
  return table.concat(named, ", ") .. (#list > n and (" and " .. (#list - n) .. " more kinds") or "")
end

-- What a hold carries: {item, count} by name, and the slots it takes.
local function cargo_of(hold)
  local out, at, used = {}, {}, 0
  for i = 1, #hold do
    local st = hold[i]
    if st.valid_for_read then
      used = used + 1
      if not at[st.name] then out[#out + 1] = {item = st.name, count = 0}; at[st.name] = #out end
      local it = out[at[st.name]]
      it.count = it.count + st.count
    end
  end
  return out, used
end

-- The slots of a rocket's hold left for its own pack.
local function room(rocket)
  local hold = hold_of(rocket)
  local _, used = cargo_of(hold)
  return #hold - used
end

local function dangerous(rec, surface, spot, force_it)
  local a = danger.assess(surface, spot, rec.entity.force)
  if a.level == "deadly" or (a.level == "risky" and not force_it) then
    return "where I would land on " .. surface.name .. " is " .. danger.describe(a) ..
      (a.level == "deadly" and "" or ". Tell me to go anyway (travel again with force true) only if your owner says so")
  end
end

-- The rocket it takes, of the ready ones nobody else is on the way to: the one the request names, loaded or not; else the nearest empty
-- one; else, with `force_it`, the nearest loaded one. Returns it, whether its cargo may fly, and how many were free; else nil and why.
local function pick(rec, ride, force_it)
  local e = rec.entity
  local best, loaded, free = {}, {}, 0
  local function nearer(key, rocket)
    local d = util.distance(e.position, rocket.silo.position)
    if not best[key] or d < best[key].d then best[key] = {rocket = rocket, d = d} end
  end
  for _, rocket in ipairs(ride.ready(e.force, e.surface)) do
    if not claimed(rec, rocket.silo) then
      free = free + 1
      if marks.names(rec, rocket.hold) then nearer("named", rocket)
      elseif hold_of(rocket).is_empty() then nearer("empty", rocket)
      else
        local items, used = cargo_of(hold_of(rocket))
        loaded[#loaded + 1] = "the one at " .. serpent.line(util.pos(rocket.silo.position)) .. " carries " .. few(items, 3) .. " (" .. used .. " of " ..
          #hold_of(rocket) .. " slots)"
        nearer("loaded", rocket)
      end
    end
  end
  if best.named then return best.named.rocket, true, free, true end
  if best.empty then return best.empty.rocket, false, free end
  if best.loaded and force_it then return best.loaded.rocket, true, free end
  if best.loaded then
    table.sort(loaded)
    return nil, "every ready rocket left here is loaded: " .. table.concat(loaded, "; ") ..
      ". I fly with that cargo aboard if my owner says so: ask them which (a ping on it), or if they already said to, travel again with force true"
  end
  return nil, "no rocket of yours here is ready (each of us needs their own)"
end

-- Where it will stand on `surface`: free ground near the spawn, else nil.
local function landing(rec, surface)
  return surface.find_non_colliding_position("character", rec.entity.force.get_spawn_position(surface), 64, 0.5)
end

-- The job, or a failure with why not. `args.force`: go though it leaves the others without a rocket, or it looks risky there.
function P.start(rec, ride, args, by)
  local e = rec.entity
  local why = ride.refusal(e.force)
  if why then util.fail("I can't take the one-way rocket: " .. why) end
  local rocket, cargo, free, named = pick(rec, ride, args.force)
  if not rocket then util.fail("I can't take the one-way rocket: " .. cargo) end
  local others = 0
  for _, player in pairs(e.force.players) do
    if player.physical_surface == e.surface then others = others + 1 end
  end
  if others > free - 1 and not (args.force or named) then
    util.fail("I'd leave the others without a rocket: " .. others .. " player(s) are still on " .. e.surface.name .. " and " .. (free - 1) ..
      " ready rocket(s) would be left for them. Tell me to go anyway (force true) only if your owner says so")
  end
  local planet = ride.planet()
  local surface = game.planets[planet].surface
  local risk = dangerous(rec, surface, e.force.get_spawn_position(surface), args.force)
  if risk then util.fail("Not going: " .. risk) end
  local over = overflow(rec, room(rocket))
  local _, left = memory.store_plan(rec, shared_tiers(rec), over)
  if #left > 0 then
    util.fail("My pack doesn't fit the rocket's hold and I have nowhere to leave the rest (" .. left[1].count .. " " .. left[1].item ..
      " and more may stay over): give me a chest with room (memory action chest) or empty my pack; I don't drop things on the ground")
  end
  if rec.travel and rec.travel.token or rec.recall_token then ship.release(rec) end
  memory.told(rec, by, "sent me to " .. planet .. " by the one-way rocket")
  local aboard = cargo_of(hold_of(rocket))
  return {kind_of = "ride", ride_silo = rocket.silo, rocket = rocket, cargo = cargo or nil, planet = planet, force = args.force or nil, stage = "store",
    started = game.tick, by = by, describe = "travelling to " .. planet .. " by the one-way rocket",
    warnings = {"one way: this rocket can't come back; I stay on " .. planet .. " until there is a ship and a rocket silo",
      #over == 0 and "everything I carry fits the rocket's hold" or ("doesn't fit the rocket's hold, so it stays here in chests: " .. few(over, 4)),
      #aboard > 0 and ("the rocket's cargo comes with me: " .. few(aboard, 4)) or nil}}
end

-- What is asked again right before the launch: the landing spot there, or a failure with why not.
local function last_checks(rec, job)
  local surface = game.planets[job.planet].surface
  local risk = dangerous(rec, surface, rec.entity.force.get_spawn_position(surface), job.force)
  if risk then util.fail("Not going: " .. risk) end
  local spot = landing(rec, surface)
  if not spot then util.fail("There is no free ground near the spawn of " .. job.planet .. " to land on") end
  return surface, spot
end

local function arrived(rec, job)
  local e = rec.entity
  if e.surface.name ~= job.planet then util.fail("The rocket didn't take me to " .. job.planet .. ": I'm on " .. e.surface.name) end
  return util.by_script({arrived_on = job.planet, position = util.pos(e.position), warnings = job.warnings,
    cargo_in_my_pack = job.carried and #job.carried > 0 and few(job.carried, 8) or nil,
    note = "I'm on " .. job.planet .. " with what I carried and wear. This was one way: what I built on " .. job.from .. " stays there."},
    "the ready silo was swapped by script for one a character can launch, and I was taken from the pod to " .. job.planet ..
    " by script, as its player is")
end

-- `drop_off` (kind_travel): walks to the next chest of job.plan and leaves that there.
function P.tick(rec, job, drop_off)
  local e = rec.entity
  if job.stage == "fly" then
    if rec.ride then return nil end
    return arrived(rec, job)
  end
  local ride = compat.ride(e.surface)
  if not ride then util.fail("I'm not where that rocket stands any more") end
  local rocket = job.rocket
  if not (rocket.silo.valid and rocket.hold.valid) then util.fail("The rocket I was going to ride is gone") end
  if not (job.cargo or hold_of(rocket).is_empty()) then
    util.fail("Somebody put things into the rocket's hold: I fly with them only if my owner says so (ask again)")
  end
  if job.stage == "store" then
    crafts.cancel(rec, "all")
    local over = overflow(rec, room(rocket))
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
  if not approach(rec, job, rocket.silo.position, REACH) then return nil end
  if wait_for_robots(rec, job) then return nil end
  if #overflow(rec, room(rocket)) > 0 then job.stage = "store" return nil end
  local surface, spot = last_checks(rec, job)
  if not (job.copy and job.copy.valid) then
    job.copy = ride.prepare(rocket)
    if not job.copy then util.fail("I couldn't ready the rocket: nothing was used, it stands as before") end
    job.ready_by = game.tick + ride.ready_wait - 1
    job.describe = "boarding the rocket to " .. job.planet
    return nil
  end
  if not ride.is_ready(job.copy) then
    if game.tick >= job.ready_by then
      job.copy.destroy()
      util.fail("The rocket didn't get ready: nothing was used, it stands as before")
    end
    return nil
  end
  crafts.cancel(rec, "all")
  engineer.halt(rec)
  e.driving = false
  job.from = e.surface.name
  local used
  job.carried, used = cargo_of(hold_of(rocket))
  if e.get_main_inventory().count_empty_stacks() < used then
    job.copy.destroy()
    util.fail("My pack has no room for the rocket's cargo: nothing was used, it stands as before")
  end
  if not ride.launch(job.copy, rocket, e, {type = defines.cargo_destination.surface, surface = surface, position = spot}) then
    job.copy.destroy()
    util.fail("The rocket wouldn't launch: nothing was used, it stands as before")
  end
  rec.travel = {name = job.planet, from = job.from, at = job.from, stage = "pod"}
  rec.ride = {unit = e.unit_number, from = job.from, planet = job.planet, spot = spot, at = game.tick + ride.flight}
  job.stage, job.describe = "fly", "riding the rocket to " .. job.planet
  return nil
end

-- Every tick: a flight whose time is up is over, its passenger on the other planet.
function P.sweep()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local flight = rec.ride
    if flight then
      local e = rec.entity
      if not (e and e.valid and e.unit_number == flight.unit) then
        rec.ride = nil -- (it died: ship.died has ended the trip)
      elseif game.tick >= flight.at then
        local pod = e.cargo_pod
        if pod then
          pod.set_passenger(nil)
          pod.destroy()
        end
        local surface = game.planets[flight.planet].surface
        local spawn = e.force.get_spawn_position(surface)
        if e.teleport(landing(rec, surface) or spawn, surface) then
          rec.ride, rec.travel = nil, nil
          engineer.halt(rec)
          ship.switch_surface(rec, flight.from, surface.name)
        end
      end
    end
  end
end

-- `tiers(rec)`: the chests kind_travel leaves things in.
function P.init(tiers) shared_tiers = tiers end

return P
