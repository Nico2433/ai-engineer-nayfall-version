-- The sentences of job/'s reasons (words/init.lua).
local pos_text = require("scripts.words.pos_text")

local function building(r) return "the " .. r.name .. " at " .. serpent.line(r.at) end
-- Where the engine's `no` (job/supply.lua) says `item` lies.
local function lies(r) return r.have .. " " .. r.item .. " in the " .. r.at.name .. string.format(" at (%g,%g): ", r.at.x, r.at.y) end

-- The memory call that places `item` at p (supply_ask).
local function placing(r, p, more) return "memory {\"action\":\"place\",\"name\":\"" .. r.item .. "\",\"x\":" .. p.x .. ",\"y\":" .. p.y .. more .. "}" end

-- How many of the things destroyed are named.
local NAMED = 8

return {
  -- Following: the way to who it follows is death for now (job/kind_walk).
  follow_barred = function(r) return "I can't get to " .. (r.who or "you") .. " for now. " .. r.why .. ". I stay as near as is safe and catch up when the way opens." end,
  -- What an order lacks and somebody else has, or makes (job/supply.before_drills), asked before drills go up. `there`: a stock {n, who,
  -- name, at, all (with the others), why, off, chest, x, y}; else `made` {rate a minute, name, at, far}. `x`, `y`: the spot a no forbids.
  supply_ask = function(r)
    local t, m = r.there, r.made
    local text = "for " .. (r.what or "the order") .. " you lack " .. r.n .. " more " .. r.item .. " (you hold " .. r.held .. "): "
    local yes
    if t then
      text = text .. t.n .. " " .. r.item .. " in " .. (t.who and (t.who .. "'s ") or "the ") .. t.name .. " at " .. t.at ..
        (t.all and (", " .. t.all .. " with the others") or "") .. ": " ..
        (t.why or t.not_yours and "not yours to take from yet" or t.off and (t.off .. " tiles off, farther than you go by yourself for this") or "take it from there first")
      yes = t.chest and "call " .. placing(r, t, "")
        or "call take {\"x\":" .. t.x .. ",\"y\":" .. t.y .. ",\"item\":\"" .. r.item .. "\",\"count\":" .. r.n .. "}"
    else
      text = text .. "the base makes about " .. m.rate .. " a minute of it (" .. (m.name and (m.name .. " at " .. m.at) or "round here") .. "), but " ..
        (m.far and "that is farther than you go by yourself for this" or "it goes off on belts, and you take none from those")
      yes = "a memory place call like the next one, without take, at a chest that gets it, or the map setting turned on"
    end
    return text .. ". No drills are built for it. If they already said to take it from the base, that is the yes; else ask them now. " ..
      "Yes: " .. yes .. ", then the same order again. No: call " .. placing(r, r, ",\"take\":false")
  end,
  -- Following: its gun for the nests and worms they attack is nearly empty (job/kind_walk).
  few_for_nests = function() return "I have few rounds left for the nests and worms: I keep them to defend myself" end,
  -- `refuelling`: the order held for a refuelling trip, else one waiting for its drills.
  order_waits = function(r) return "an order of yours waits " .. (r.refuelling and "while I refuel for it" or "for its drills") end,
  -- `things` {name, x, y}: what the vehicle it drove destroyed of its force's.
  vehicle_broke = function(r)
    local said = {}
    for i = 1, math.min(#r.things, NAMED) do
      local t = r.things[i]
      said[i] = t.name .. string.format(" at (%g,%g)", t.x, t.y)
    end
    return "The vehicle destroyed buildings of yours on the way: " .. table.concat(said, ", ") ..
      (#r.things > NAMED and (" and " .. (#r.things - NAMED) .. " more") or "")
  end,
  -- Remnants a character can mine (knowledge/remnants): `left_by`, what leaves those taken when destroyed; `minutes`, how long they last.
  remnants_none = function(r)
    return "none left to mine: they are what some destroyed nests and worms leave, gone after " .. r.minutes .. " minutes"
  end,
  remnants_over = function(r)
    return "that was all of them: they are what " .. (r.left_by[1] and ("a destroyed " .. table.concat(r.left_by, " or ")) or "something destroyed") ..
      " leaves, gone after " .. r.minutes .. " minutes"
  end,
  -- `because`: why nothing else gives it; `other`: what there is to say of the remnants that would.
  nor_remnants = function(r, to, say) return say(r.because, to) .. ". Nest remnants that give it: " .. say(r.other, to) end,
  remnants_left = function(r)
    return r.n .. (r.n == 1 and " more lies" or " more lie") .. " where I don't go (by enemy nests, or out of reach): left there"
  end,
  -- `plant`, `secs`: mining, with only plants near home that are still growing.
  growing = function(r)
    return r.plant .. " near home still growing, ready in " .. r.secs .. " s; call remind_me(seconds=" ..
      math.min(r.secs + 5, 600) .. ") and mine it then"
  end,
  goals_recipe = function(r)
    return "the " .. r.machine .. " makes " .. r.makes .. " for the goal of " .. r.item .. ": it isn't set to anything else while the goal has it"
  end,
  not_a_building = function(r) return "'" .. r.name .. "' is not a building that can be placed" end,
  cant_place_here = function(r, to, say) return "can't be placed at " .. pos_text.short(r.at) .. ": " .. say(r.because, to) end,
  nothing_placed = function(r) return "the game placed nothing at " .. pos_text.short(r.at) end,
  -- What keeps a building off a spot (build_site): `name`, `at` the thing that stands there.
  stands_there = function(r, to, say) return "the " .. r.name .. " at " .. pos_text.short(r.at) .. " stands there and " .. say(r.because, to) end,
  not_ours = function() return "isn't ours" end,
  in_the_way_of = function(r) return "is in the way of a " .. r.name end,
  players_own = function(r) return "is " .. r.player .. "'s" end,
  -- `of`: the tiles under the drill, `n` of which have `resource`.
  few_ore_tiles = function(r) return "only " .. r.n .. " of " .. r.of .. " tiles have " .. r.resource end,
  -- `feeds`: what the nearest drill already feeds; else it drops at `drop`, `far` from the spot asked.
  not_at_drill = function(r)
    return "not at any drill's output: the " .. r.name .. " at " .. serpent.line(r.at) ..
      (r.feeds and (" already feeds the " .. r.feeds) or (" drops at " .. serpent.line(r.drop) ..
        (r.far and ", too far from here to snap to it (place the chest there)" or ", where it can't be placed")))
  end,
  -- Somebody to walk to or give to who can't be reached (jobs_policy.person): said after their name.
  engineer_gone = function() return "isn't in the game any more" end,
  engineer_dead = function() return "is dead and waits to respawn" end,
  engineer_elsewhere = function(r) return "is on " .. r.surface .. " (I can travel there if you want me to; I don't go by myself)" end,
  -- `rockets`: each {at, items = {{item, count}}, used, slots}.
  rockets_loaded = function(r)
    local lines = {}
    for _, x in ipairs(r.rockets) do
      local list, named = {table.unpack(x.items)}, {}
      table.sort(list, function(a, b)
        if a.count ~= b.count then return a.count > b.count end
        return a.item < b.item
      end)
      for i = 1, math.min(#list, 3) do named[i] = list[i].count .. " " .. list[i].item end
      lines[#lines + 1] = "the one at " .. serpent.line(x.at) .. " carries " .. table.concat(named, ", ") ..
        (#list > 3 and (" and " .. (#list - 3) .. " more kinds") or "") .. " (" .. x.used .. " of " .. x.slots .. " slots)"
    end
    table.sort(lines)
    return "every ready rocket left here is loaded: " .. table.concat(lines, "; ") ..
      ". I fly with that cargo aboard if my owner says so: ask them which (a ping on it), or if they already said to, travel again with force true"
  end,
  no_rocket_ready = function() return "no rocket of yours here is ready (each of us needs their own)" end,
  -- A take from the force's production that no longer holds (base_supply.withdraw).
  production_off = function() return "using the force's production was turned off in the map settings" end,
  source_gone = function() return "the source is gone" end,
  source_changed_hands = function() return "the source changed hands" end,
  drill_gone = function() return "the drill that filled the belt is gone" end,
  not_output_now = function(r) return building(r) .. " isn't production output any more" end,
  may_not_take = function(r, to, say) return "I may not take from " .. building(r) .. ": " .. say(r.because, to) end,
  no_room_for = function(r) return "no room in the inventory for " .. r.item end,
  drawn_down = function(r) return r.n .. " " .. r.item .. " left there: the rest stays for what draws on it" end,
  only_left = function(r) return "only " .. r.n .. " " .. r.item .. " left there" end,
  -- `because`: what the fuel would take (goals.fuel_ask's words).
  nothing_burns = function(r, to, say) return "nothing here burns in a " .. r.machine .. (r.because and (": it " .. say(r.because, to)) or "") end,
  no_hand_source = function(r) return "it needs " .. table.concat(r.missing, ", ") .. ", which can't be mined, smelted or hand-crafted here" end,
  -- `item`, `have`, `at` {name, x, y}: it lies there and isn't fetched.
  may_well_kill = function() return "the way there may well kill me" end,
  take_it_first = function() return "take it from there first" end,
  far = function(r, to, say) return lies(r) .. r.tiles .. " tiles off, farther than I go by myself for " .. r.n .. ": " .. say("take_it_first", to) end,
  death = function(r, to, say) return lies(r) .. say("may_well_kill", to) end,
  put_away = function(r, to, say) return lies(r) .. "an order had it put there, so I leave it: " .. say("take_it_first", to) end,
  kept = function(r) return lies(r) .. "that chest keeps it for a machine that uses it: take it out yourself if you want it used here" end,
  -- The walker's refusals (job/jobs_walking.lua). `n` times driven off; `spot`, `because`: what calm saw.
  driven_off = function(r) return "Left for now: I was driven off on the way there " .. r.n .. " times" end,
  too_dangerous = function(r, to, say) return r.spot .. " is too dangerous for the engineer (" .. say(r.because, to) .. ")" end,
  at_own_corpse = function(r, to, say) return say(r.because, to) .. ". That's where your corpse is: recover_corpse goes in and out for it" end,
  nest_too_close = function(r)
    return "an enemy " .. r.name .. " at " .. r.x .. "," .. r.y .. " is too close to build at " .. r.spot .. ": destroy it (the clear tool there, or turrets)"
  end,
  -- A trip to a corpse that isn't begun (job/kind_recover.lua): `because`, `help`: calm's; `left`: seconds the corpse lasts.
  trip_blocked = function(r, to, say)
    return say(r.because, to) .. ". What would make it possible: " .. say(r.help, to) ..
      (r.left and (". The corpse lasts " .. math.ceil(r.left / 60) .. " more minutes") or "")
  end,
  corpse_trip = function(r, to, say) return "the trip to the corpse at " .. r.spot .. " is " .. say(r.because, to) end,
  not_started = function(r, to, say) return "Not started: " .. say(r.because, to) end,
  as_now = function(r, to, say) return "As I am now: " .. say(r.because, to) end,
  judge_again = function(r, to, say) return "I judge the trip again once I'm armed, and may refuse it then. " .. say(r.because, to) end,
  -- Somebody's owner who can't be reached (jobs_policy.person): said after who it is.
  person_disconnected = function() return "isn't connected" end,
  person_absent = function() return "isn't here (not in the game, or on another surface)" end,
  -- Why nothing is smelted (jobs_making.furnace_steps).
  no_furnace_room = function() return "there's no room nearby for a furnace" end,
  no_furnace = function() return "there's no furnace to smelt in: none stands free nearby, it holds none that burns fuel and can't make one now" end,
  -- `short`: each {need, item, held}.
  lacking = function(r)
    local parts = {}
    for _, s in ipairs(r.short) do parts[#parts + 1] = s.need .. " more " .. s.item .. " (you hold " .. s.held .. ")" end
    return table.concat(parts, " and ")
  end,
  -- `max`: the most that is mined by hand.
  by_hand = function(r) return ". There is no chest or machine of the base with that many for you, and it is more than is mined by hand (over " .. r.max .. ")" end,
  -- An order that lacks ore. `drills`: how many a big order gets; none: they were built for it already, or nobody wants them.
  lacks_ore = function(r, to, say)
    return "it lacks " .. say({code = "lacking", short = r.short}, to) .. say({code = "by_hand", max = r.max}, to) ..
      (r.drills and ("; a big order gets at least " .. r.drills .. " drills") or "; no more drills are built for it")
  end,
  mod_took_it = function() return "a mod on this map took it away as soon as I built it" end,
  -- The ghost job: its result's notes, and why a ghost is left.
  ghosts_to_robots = function(r)
    return "Left " .. r.n .. " ghosts to the construction robots" ..
      (r.make and ": the base makes what those take into their network." or " now that they cover them (in range, powered and stocked with what they take).")
  end,
  ghosts_cold = function(r)
    return r.name .. " at " .. r.at .. (r.more > 0 and (" and " .. r.more .. " more") or "") .. ": " .. r.note .. "."
  end,
  ghosts_by_robots = function() return "Construction robots built the ones under built_by_robots before the engineer got there." end,
  ghosts_no_drills = function(r, to, say) return "No drills were built for it: " .. say(r.lacks, to) .. ". Tell your owner what is missing and ask where to take it from." end,
  ghosts_by_others = function() return "Somebody else built the ones under built_by_others before the engineer got there." end,
  ghosts_removed = function() return "The ghosts of those under removed_before were taken away before the engineer got there: they aren't built." end,
  ghosts_want_items = function() return "The blueprint also asks for items (modules, fuel) in the buildings listed under items_not_delivered: insert them" end,
  ghosts_lack = function(r, to, say) return "for " .. r.what .. " you lack " .. say(r.lacking, to) .. say(r.by_hand, to) end,
  ghosts_wait_drills = function(r) return "waiting for drills to make " .. r.ore .. " (no more than " .. r.max .. " by hand)" end,
  ghost_unsafe = function(r) return "too dangerous there (" .. r.foe .. ")" end,
  ghost_unjudged = function() return "I couldn't tell whether it is safe there" end,
  -- The hand (base_supply_hand): why it takes nothing from a building.
  take_gone = function() return "it is gone" end,
  take_off_surface = function() return "it is on another surface" end,
  take_other_force = function() return "it is another force's" end,
  take_hands_off = function() return "it is for its owner to load and empty" end,
  take_kit = function() return "the kit chest is kept for arming" end,
  take_fuel = function() return "it holds a belt line's fuel" end,
  take_reserved = function() return "a goal reserves it" end,
  take_anothers = function() return "it is another engineer's" end,
  take_not_given = function() return "it is neither the engineer's own nor given to it, and using the force's production is off in the map settings" end,
  take_storage = function() return "it is somebody's storage: nothing fills or empties it" end,
  take_requested = function() return "it is a requester chest, or a buffer with requests: what is in it was asked for there" end,
  took_loose = function(r) return "took from " .. (#r.at > 1 and "loose chests" or "the loose chest") .. " at " .. table.concat(r.at, ", ") .. " (nothing fills or empties " .. (#r.at > 1 and "them" or "it") .. ")" end,
  take_told_no = function() return "you were told not to take from it" end,
  take_feeds = function() return "it feeds a turret or a burner with it" end,
  take_kept = function() return "the rest stays for what draws on it" end,
  not_mine_to_take = function(r) return r.ping and "not mine to take" or "not mine to take unasked" end,
}
