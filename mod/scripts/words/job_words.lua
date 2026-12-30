-- The sentences of job/'s reasons (words/init.lua).
local pos_text = require("scripts.words.pos_text")

local function building(r) return "the " .. r.name .. " at " .. serpent.line(r.at) end
-- Where the engine's `no` (job/supply.lua) says `item` lies.
local function lies(r) return r.have .. " " .. r.item .. " in the " .. r.at.name .. string.format(" at (%g,%g): ", r.at.x, r.at.y) end

-- How many of the things destroyed are named.
local NAMED = 8

return {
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
  death = function(r, to, say) return lies(r) .. say("may_well_kill", to) end,
  put_away = function(r, to, say) return lies(r) .. "an order had it put there, so I leave it: " .. say("take_it_first", to) end,
  kept = function(r, to, say) return lies(r) .. "that chest keeps it for a machine that uses it: " .. say("take_it_first", to) end,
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
}
