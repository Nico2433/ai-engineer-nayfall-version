-- Job kind `travel` (the `travel` tool): to a planet or to a space platform, by the game's own rocket and cargo pods, as a player goes
-- (proven with a player-less character: docs/research/space-travel.md). It empties its pack into chests first (only what is EQUIPPED goes: armor with
-- its grid, the guns), walks to a ready rocket silo of the force and launches with itself in the pod to the ship's hub, where it stays
-- (inside the hub, never walking about the platform), waits while the ship flies, and comes down in a pod made at the hub: to a cargo landing
-- pad of the force there, else to the force's spawn of that planet. It never flies a ship by itself: a ship that isn't going there is said
-- so. `fly` sends the ONE ship its owner named as the engineer's (memory action ship) with a temporary schedule stop, and puts back what it
-- changed. By script, and said so where it matters: leaving the hub (crew/ship.lua `leave_hub`) and a planet's surface made on first landing.
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local memory = require("scripts.crew.memory")
local left_pack = require("scripts.crew.left_pack")
local ship = require("scripts.crew.ship")
local crafts = require("scripts.crew.crafts")
local danger = require("scripts.knowledge.danger")
local compat = require("scripts.compat.loader")
local travel_ride = require("scripts.job.travel_ride")
local shared = require("scripts.job.jobs_shared")
local M = shared.facade -- (the jobs facade: `allowed_chests` is read from it at call time)
local jobs_walking = require("scripts.job.jobs_walking")
local approach, wait_for_robots = jobs_walking.approach, jobs_walking.wait_for_robots

local P = {}

local REACH = 8               -- how near a silo it walks before it launches
local CHEST_REACH = 3         -- and how near a chest it empties its pack into
local WAIT_TELL = 5 * 3600    -- the ship still flying after this long: told once
local ASIDE, ASIDE_TICKS = 9, 600 -- after landing: how far it steps aside, and for how long it tries
local BLOCK_WAIT = 30 * 60 -- somebody stands where it would land: it waits this long, then says so
local HATCH_WAIT = 60 * 60    -- no cargo hatch free at the hub for this long: fails

local function platform_by_index(rec, index) return ship.platform(rec.entity.force, index) end
local WAIT_LOOK = 30 -- ticks between looks while it only waits for a ship

---------------------------------------------------------------------------
-- The pack: nothing but what is equipped goes up (the owner's rule, stricter than the engine's, which lets a character carry anything).

-- What the pack, ammo slots and trash hold, by item: {item, count}; a craft in the queue is cancelled first (its ingredients come back). (A character with no
-- player has no cursor.)
local function load_of(rec, settle)
  local e = rec.entity
  if settle then crafts.cancel(rec, "all") end
  local by, order = {}, {}
  for _, inv in ipairs(util.inventories(e)) do
    for _, st in ipairs(inv.get_contents()) do
      if not by[st.name] then by[st.name] = 0; order[#order + 1] = st.name end
      by[st.name] = by[st.name] + st.count
    end
  end
  table.sort(order)
  local out = {}
  for _, name in ipairs(order) do out[#out + 1] = {item = name, count = by[name]} end
  return out
end

-- The chests it may leave things in: its storage chests first, then the others it works with (kit, build, ammo, the pinged ones).
local function chest_tiers(rec)
  return {memory.chests(rec, "storage"), M.allowed_chests(rec, nil, nil, true)}
end

-- The placements for everything it carries, or nil and what stays over.
local function plan_pack(rec, settle)
  local items = load_of(rec, settle)
  if #items == 0 then return {}, {} end
  return memory.store_plan(rec, chest_tiers(rec), items)
end

local function describe_left(left)
  local parts = {}
  for i, it in ipairs(left) do
    if i > 6 then parts[#parts + 1] = "..." break end
    parts[#parts + 1] = it.count .. " " .. it.item
  end
  return table.concat(parts, ", ")
end

-- Moves `count` of `item` (any quality) from the engineer into the chest; how many went.
local function move_into(e, chest, item, count)
  local inv, moved = chest.get_inventory(defines.inventory.chest), 0
  for _, src in ipairs(util.inventories(e)) do
    for _, st in ipairs(src.get_contents()) do
      if st.name == item and moved < count then
        moved = moved + util.move_items(src, inv, item, st.quality, count - moved)
      end
    end
  end
  return moved
end

local function empty_pack(rec)
  local e = rec.entity
  for _, inv in ipairs(util.inventories(e)) do
    if not inv.is_empty() then return false end
  end
  return not crafts.busy(rec)
end

-- Where what it emptied its pack of on this trip lies, in words; nil when it left nothing.
local function where_chests(rec, job) return left_pack.where(rec, job.left_at) end

-- Walks to the chest of job.plan's next step and leaves that there; the plan is made again when the chest can't take it all.
local function drop_off(rec, job)
  local e = rec.entity
  local step = job.plan[1]
  if not (step.chest.valid and step.chest.surface == e.surface) then job.plan = nil return end
  if not approach(rec, job, step.chest.position, CHEST_REACH) then return end
  local before = step.chest.get_item_count(step.item)
  local moved = move_into(e, step.chest, step.item, step.count)
  left_pack.add(rec, step.chest, step.item, step.chest.get_item_count(step.item) - before)
  job.left_at = job.left_at or {}
  local entry
  for _, c in ipairs(job.left_at) do if c.chest == step.chest then entry = c end end
  if not entry then entry = {chest = step.chest, count = 0}; job.left_at[#job.left_at + 1] = entry end
  entry.count = entry.count + moved
  table.remove(job.plan, 1)
  if moved < step.count then
    -- (It didn't all fit: the rest is planned again, a few times at most.)
    job.tries = (job.tries or 0) + 1
    if job.tries > 6 then util.fail("My chests keep filling up: I can't leave everything I carry, so I'm not boarding") end
    job.plan = nil
  end
end
travel_ride.init(chest_tiers, where_chests)

local kind_travel = {
  start = function(rec, args)
    local e = rec.entity
    local force = e.force
    -- Whoever may talk to the engineer may send it (the owner is told when a guest does): but only the one who is asking now. When that one can't be
    -- answered any more it doesn't start a trip by itself.
    local by, who = util.asker_name(rec)
    if who == "lapsed" then
      util.fail("Nobody I can answer is asking me to travel now (the one who asked left, or may not talk to me any more): ask again")
    end
    if rec.travel and rec.travel.stage == "pod" then util.fail("I'm in a cargo pod right now: wait for it to land") end
    if type(args.to) ~= "string" or args.to == "" then
      util.fail("travel needs `to`: a planet (" .. ship.planets_text() .. ") or a ship. Ships: " .. ship.list_text(rec))
    end
    local here = e.surface
    -- A ship's whole name first, then a planet, then part of a ship's name ("vulcanus" is the planet even when a ship is called "Vulcanus Runner").
    local target, kind = ship.find(rec, args.to, true), "ship"
    if not target then
      local planet = ship.planet(args.to)
      if planet then
        target, kind = planet, "planet"
      else
        local why, several
        target, why, several = ship.find(rec, args.to)
        if not target then
          util.fail((several and words.say(why) or ("No planet or ship called '" .. args.to .. "'. Planets: " .. ship.planets_text() .. ". Ships: " .. ship.list_text(rec))))
        end
      end
    end
    -- A one-way rocket of a mod, where no ship of its own can take it from here.
    local ride = kind == "planet" and compat.ride(here)
    if ride and ride.planet() == target.name and (ride.has(force, here) or not force.unlock_travel_to_space_platforms) then
      local mine = ship.remembered(rec)
      local above = mine and mine.space_location and here.planet and mine.space_location.name == here.planet.name
      if not (above and force.unlock_travel_to_space_platforms and ship.silo(rec)) then return travel_ride.start(rec, ride, args, by) end
    end
    if not force.unlock_travel_to_space_platforms then
      util.fail("Your force hasn't unlocked travelling to space platforms yet: nobody can ride a rocket up")
    end
    if kind == "planet" and not force.is_space_location_unlocked(target.name) then
      util.fail(target.name .. " isn't unlocked for your force yet: the game doesn't let anyone fly there")
    end
    local aboard = here.platform
    if kind == "planet" and not aboard and here.planet and here.planet.name == target.name then
      util.fail("I'm already on " .. target.name)
    end
    -- The ship that carries it: the platform asked for, else the one remembered. Never picked by itself.
    local carrier = kind == "ship" and target or ship.remembered(rec)
    if aboard then carrier = aboard end
    if not carrier then
      util.fail("Which ship do I travel on? None is remembered (memory action ship, name; your owner says which). Ships: " .. ship.list_text(rec))
    end
    local mine = ship.remembered(rec)
    if args.fly and not (mine and mine.index == carrier.index) then
      util.fail("I only send the ship my owner named as mine (memory action ship): " .. carrier.name .. " isn't it. It flies by its own schedule")
    end
    if aboard and kind == "ship" then
      util.fail("I'm aboard " .. aboard.name .. " in its hub" .. (aboard.index == target.index and "" or ": go down to a planet first, then up to " .. target.name))
    end
    -- (On a platform with no record of how it got there: it went up some other way.)
    if aboard and not rec.travel then
      local from = aboard.space_location
      rec.travel = {ship = aboard.index, name = aboard.name, from = from and game.surfaces[from.name] and from.name or "nauvis", at = here.name, stage = e.hub and "aboard" or "outside"}
    end
    local job = {kind_of = kind, fly = args.fly or nil, force = args.force or nil, ship = carrier.index, ship_name = carrier.name,
      planet = kind == "planet" and target.name or nil, stage = aboard and "wait_ship" or "store", started = game.tick}
    job.describe = "travelling to " .. target.name
    job.by = by
    job.warnings = ship.warnings(rec, kind == "planet" and target or nil)
    -- A ship that can't get where this trip needs it: said before anything is done, with everything that shows from here.
    local legs = {}
    if not aboard and args.fly and here.planet then legs[1] = here.planet.name end
    if kind == "planet" then legs[#legs + 1] = target.name end
    for _, leg in ipairs(legs) do
      local why = ship.stuck(carrier, leg, args.fly and rec)
      if why then util.fail(why) end
      local at = carrier.space_location
      if not args.fly and not (at and at.name == leg) and not ship.heads_for(carrier, leg) then
        job.warnings[#job.warnings + 1] = carrier.name .. " has no stop at " .. leg ..
          " on its schedule: I'll wait in its hub until it gets one (I don't fly it unless asked)"
      end
    end
    if not aboard then
      -- The ship has to be where the rocket goes: above this planet.
      local at = carrier.space_location
      local planet_here = here.planet
      if not (at and planet_here and at.name == planet_here.name) then
        if not args.fly then
          util.fail(carrier.name .. " is " .. ship.where(carrier) .. ", not above " .. (planet_here and planet_here.name or here.name) ..
            ": I can't get aboard from here, and I don't fly ships unless asked (fly true, only for the ship you named mine)")
        end
        job.stage = "recall"
      end
      local silo, others = ship.silo(rec)
      if not silo and job.stage ~= "recall" then
        util.fail("No rocket silo of yours on " .. here.name .. " has a rocket ready" ..
          (#others > 0 and (": " .. table.concat(others, "; ")) or " (there is none)"))
      end
      -- The pack goes into chests first: say now if it can't (never dropped on the ground, never destroyed).
      local _, left = plan_pack(rec)
      if #left > 0 then
        util.fail("I can't board with a full pack and nowhere to leave it: " .. describe_left(left) .. " would stay over. " ..
          "Give me a chest with room (memory action chest) or empty my pack; I don't drop things on the ground")
      end
    end
    -- A new trip replacing a running one: the stop of the old one (another ship or planet) goes before the new one is sent.
    local old = rec.travel and rec.travel.token or rec.recall_token
    if old and (kind ~= "planet" or old.ship ~= carrier.index or old.station ~= target.name) then ship.release(rec) end
    memory.told(rec, by, "sent me to " .. target.name .. " on the ship " .. carrier.name .. (args.fly and ", flying it there" or ""))
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    if job.kind_of == "ride" then return travel_ride.tick(rec, job, drop_off) end
    local carrier = platform_by_index(rec, job.ship)
    if not carrier then util.fail("The ship " .. job.ship_name .. " is gone") end
    local t = ship.update(rec)
    if (job.stage == "recall" or job.stage == "wait_ship") and game.tick % WAIT_LOOK ~= 0 then return nil end
    if job.stage == "recall" then
      -- (Only for the ship named mine: a temporary stop above this planet.)
      local why = not rec.recall_token and ship.stuck(carrier, e.surface.planet.name, rec)
      if why then util.fail(why) end
      rec.recall_token = rec.recall_token or ship.send(carrier, e.surface.planet.name, rec, true)
      local at = carrier.space_location
      if at and at.name == e.surface.planet.name then
        -- (The ship waits at our stop - ten minutes - while the engineer empties its pack and rides up; the stop goes once it is aboard.)
        job.stage = "store"
      elseif game.tick - job.started > WAIT_TELL and not job.told then
        job.told = true
        util.emit(rec.id, "travel_waiting", {job = job.describe, note = carrier.name .. " is still " .. ship.where(carrier) .. "; I wait for it here."})
      end
      return nil
    end
    if job.stage == "store" then
      job.plan = job.plan or plan_pack(rec, true)
      if not job.plan[1] then
        if not empty_pack(rec) then
          -- (Something came into the pack on the way, or a chest filled: plan again.)
          job.tries = (job.tries or 0) + 1
          local plan, left = plan_pack(rec, true)
          if job.tries > 4 or #left > 0 then
            util.fail("I can't leave everything I carry: " .. describe_left(#left > 0 and left or load_of(rec)) .. ". I don't drop things on the ground, so I'm not boarding")
          end
          job.plan = plan
          return nil
        end
        job.stage = "silo"
        return nil
      end
      drop_off(rec, job)
      return nil
    end
    if job.stage == "silo" then
      -- (The silo is looked for once and again when it gets there: the walk is long.)
      local silo = job.silo
      if not (silo and silo.valid) then
        local others
        silo, others = ship.silo(rec)
        if not silo then
          util.fail("No rocket silo of yours on " .. e.surface.name .. " has a rocket ready any more" .. (#others > 0 and (": " .. table.concat(others, "; ")) or ""))
        end
        job.silo = silo
      end
      if not approach(rec, job, silo.position, REACH) then return nil end
      local ready, others = ship.silo(rec)
      if not ready then
        util.fail("No rocket silo of yours on " .. e.surface.name .. " has a rocket ready any more" .. (#others > 0 and (": " .. table.concat(others, "; ")) or ""))
      end
      silo = ready
      local at = carrier.space_location
      if not (at and e.surface.planet and at.name == e.surface.planet.name) then
        util.fail(carrier.name .. " left: it is " .. ship.where(carrier))
      end
      if wait_for_robots(rec, job) then return nil end
      if not empty_pack(rec) then util.fail("My pack isn't empty: I don't board with anything but what I wear") end
      -- To the hub itself, as a player goes: it stays inside it.
      local ok = silo.launch_rocket({type = defines.cargo_destination.station, station = carrier.hub}, e)
      if not ok then util.fail("The rocket at " .. serpent.line(util.pos(silo.position)) .. " wasn't ready to launch after all") end
      rec.travel = {ship = carrier.index, name = carrier.name, from = e.surface.name, at = e.surface.name, stage = "pod", token = rec.recall_token}
      rec.recall_token = nil
      job.stage = "pod_up"
      job.describe = "riding the rocket to " .. carrier.name
      return nil
    end
    if job.stage == "pod_up" then
      if not t then util.fail("The trip up ended before reaching " .. carrier.name) end
      if t.stage ~= "aboard" then return nil end
      -- (Aboard: the stop that brought the ship here has done its work.)
      ship.restore(t.token)
      t.token = nil
      if job.kind_of == "ship" then
        local result = {aboard = carrier.name, where = ship.where(carrier), inside = "the hub", left_in_chests = where_chests(rec, job),
          note = "I'm in the hub of the ship; travel to a planet when you want me down.", warnings = job.warnings}
        return result
      end
      job.stage = "wait_ship"
      job.describe = "aboard " .. carrier.name .. ", waiting to reach " .. job.planet
    end
    if job.stage == "wait_ship" then
      if not t then util.fail("I'm not aboard any ship any more") end
      if t.stage == "outside" then
        -- (A trip that left it beside the hub: back in before anything else.)
        if game.tick < (job.retry_at or 0) then return nil end
        local ok, why = ship.enter_hub(rec, carrier)
        if not ok and not rec.travel then util.fail(why) end -- (the exit left it off the platform: the trip is over)
        job.retry_at = game.tick + ship.RETRY
        job.outside = (job.outside or 0) + 1
        if not ok and job.outside > 20 then util.fail(why) end
        return nil
      end
      if t.stage ~= "aboard" then return nil end
      local at = carrier.space_location
      if at and at.name == job.planet then
        job.stage = "descend"
      else
        local why
        if not job.sent then why = ship.stuck(carrier, job.planet, job.fly and rec) end
        if job.fly and not t.token and not job.sent then
          if why then util.fail(why) end
          t.token = ship.send(carrier, job.planet, rec)
          job.sent = true
        end
        if game.tick - job.started > WAIT_TELL and not job.told then
          job.told = true
          util.emit(rec.id, "travel_waiting", {job = job.describe, note = (why or carrier.name .. " is " .. ship.where(carrier) ..
            (job.fly and "" or " and not heading for " .. job.planet .. " (I don't fly it unless asked)")) .. "; I wait in its hub."})
        end
        return nil
      end
    end
    if job.stage == "descend" then
      if game.tick < (job.retry_at or 0) then return nil end
      -- (Waiting for a hatch: the ship may have gone on meanwhile.)
      local now = carrier.space_location
      if not (now and now.name == job.planet) then
        job.stage, job.hatch, job.retry_at = "wait_ship", nil, nil
        return nil
      end
      local planet = game.planets[job.planet]
      local surface = planet.surface
      -- (The pad found is kept: while somebody stands there it is asked again every half second, on the whole surface.)
      local pad = job.pad
      if not (pad and pad.valid and pad.surface == surface) then
        pad = surface and surface.find_entities_filtered{type = "cargo-landing-pad", force = e.force, limit = 1}[1]
        job.pad = pad
      end
      local spawn = e.force.get_spawn_position(surface or game.surfaces[1])
      -- A cargo landing pad of the force there, else the spawn of that planet: no other place, and none chosen.
      local landing = pad and {type = defines.cargo_destination.station, station = pad} or nil
      local spot = landing and pad.position or spawn
      if surface and not job.dangers_seen then
        local a = danger.assess(surface, spot, e.force)
        if a.level == "deadly" or (a.level == "risky" and not job.force) then
          util.fail("Not going down: where I would land (" .. (landing and "the cargo landing pad" or "the spawn of " .. job.planet) .. " at " .. serpent.line(util.pos(spot)) .. ") is " ..
            danger.describe(a) .. (a.level == "deadly" and "" or ". Tell me to go anyway (travel again with force true) only if your owner says so"))
        end
        job.dangers_seen = true
      end
      if not empty_pack(rec) then util.fail("My pack isn't empty: nothing but what I wear goes down") end
      if not surface then
        surface, job.made_surface = planet.create_surface(), true
        spawn = e.force.get_spawn_position(surface)
      end
      if not ship.landing_blocked(surface, spot, rec) then job.blocked_since = nil end
      if ship.landing_blocked(surface, spot, rec) then
        -- (Somebody stands where the pod would come down, or another pod is landing: it waits, in the hub, for half a minute.)
        job.blocked_since = job.blocked_since or game.tick
        if game.tick - job.blocked_since > BLOCK_WAIT then
          util.fail("Somebody keeps standing where my pod would come down on " .. job.planet .. " (at " .. serpent.line(util.pos(spot)) .. "): I won't drop on them. I stay in the hub; ask them to step aside")
        end
        job.retry_at = game.tick + ship.RETRY
        return nil
      end
      local ok, why = ship.leave_hub(rec, carrier, landing or {type = defines.cargo_destination.surface, surface = surface, position = spawn})
      if not ok then
        if not rec.travel then util.fail(why) end
        job.hatch = job.hatch or game.tick
        if game.tick - job.hatch > HATCH_WAIT then util.fail(why) end
        job.retry_at = game.tick + ship.RETRY
        return nil
      end
      ship.restore(t.token)
      t.token = nil
      t.landing, t.landing_spot = surface.name, spot
      job.landing = landing and "the cargo landing pad" or "the spawn"
      job.stage = "pod_down"
      job.describe = "riding the pod down to " .. job.planet
      return nil
    end
    if job.stage == "pod_down" then
      if t then return nil end
      -- Landed (`update` already switched its per-surface state). It steps a few tiles aside before the job ends: the next pod comes down on the
      -- same spot and would hurt whoever still stands there.
      if not job.aside_to then
        local angle = (rec.id % 6) * math.pi / 3
        local want = {x = e.position.x + ASIDE * math.cos(angle), y = e.position.y + ASIDE * math.sin(angle)}
        job.aside_to = e.surface.find_non_colliding_position("character", want, 6, 0.5) or want
        job.aside_since = game.tick
      end
      if util.distance(e.position, job.aside_to) > 2 and game.tick - job.aside_since < ASIDE_TICKS then
        approach(rec, job, job.aside_to, 1.5)
        return nil
      end
      local result = {arrived_on = e.surface.name, at = job.landing, position = util.pos(e.position), warnings = job.warnings, left_in_chests = where_chests(rec, job),
        note = "I'm on " .. e.surface.name .. " with my armor and guns only. What I built there earlier is still there; my goals of the planet I left wait for my return.",
        ship_cargo = "The ship's cargo stays aboard: I take nothing down from it."}
      util.by_script(result, "moved from the ship's hub into its pod (a character without a player has no action to leave a hub); the pod flew by itself")
      if job.made_surface then util.by_script(result, "the surface of " .. job.planet .. " didn't exist yet: it was made by script, as the game does when a pod lands there") end
      return result
    end
  end,
}

P.kind_travel = kind_travel
return P
