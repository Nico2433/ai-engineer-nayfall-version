-- The sentences of auto/'s reasons (words/init.lua).
local pos_text = require("scripts.words.pos_text")

local function at_xy(p) return p.x .. "," .. p.y end

return {
  -- A belt route (autopilot_belts.lua).
  belt_end_blocked = function(r) return "the belt's end at " .. at_xy(r) .. " is blocked" end,
  belt_start_blocked = function(r) return "the field's belt start at " .. at_xy(r) .. " is blocked" end,
  belt_no_route = function(r) return "there's no belt route from " .. at_xy(r.from) .. " to " .. at_xy(r.to) end,
  belt_field_far = function() return "the field is too far from the smelting area" end,
  belt_route_broke = function() return "the belt route broke off" end,
  belt_route_crosses = function(r) return "the only belt route crosses itself at " .. r.at end,
  -- The build order.
  crafting_packs = function(r) return "crafting science packs for " .. r.tech end,
  -- (`named`: the fuel there is, where it can't be taken.)
  fuel_spoiling = function(r)
    return (r.named and r.named .. "; " or "no " .. r.item .. " for the burners yet: ") .. "I'm gathering " .. r.from ..
      ", which takes about " .. r.minutes .. " minutes to spoil into " .. (r.named and r.item or "it")
  end,
  labs_none_left = function(r) return "no " .. r.item .. " left to take for the labs" end,
  step_skipped = function(r) return "skipped the " .. r.label end,
  no_grid_lab = function(r, to, say) return "no lab on the power near home yet: " .. say(r.because, to) end,
  -- What was planned and found taken as it went up (`why`: ap_place's words still).
  plan_again = function(r) return r.what .. ": planned again (" .. r.why .. ")" end,
  -- The coal belt (autopilot_coal.lua). `tried`: the tiles beside the boiler, with what stands there.
  no_engine_boiler = function() return "there's no boiler by the steam engine" end,
  no_safe_coal = function(r) return "there's no coal within " .. r.reach .. " tiles that's safe from enemy nests" end,
  inserter_drop_unknown = function() return "can't work out which way an inserter drops" end,
  no_boiler_inserter_room = function(r)
    local tried = {}
    for i, t in ipairs(r.tried or {}) do
      tried[i] = serpent.line(t.at) .. (t.has and #t.has > 0 and (" has " .. table.concat(t.has, "/")) or "")
    end
    return "there's no room for an inserter beside the boiler at " .. serpent.line(r.at) .. " (tried " .. table.concat(tried, ", ") .. ")"
  end,
  no_coal_route = function(r)
    return "there's no belt route from the coal to the boiler (within " .. r.belts .. " belts; " .. r.spots ..
      " drill spots in reach, " .. r.fitting .. " with room, coal at " .. serpent.line(r.at) .. ")"
  end,
  coal_no_burn = function() return "coal doesn't burn in a boiler" end,
  coal_belt_planning = function() return "planning the coal belt" end,
  no_coal_poles = function() return "there's no way to run poles along the coal belt" end,
  coal_unreached = function() return "the coal belt is built but no coal reaches the boiler" end,
  -- Electric drills.
  drills_no_power = function() return "electric drills: waiting for power" end,
  drills_no_spare_power = function(r) return "electric drills: waiting for spare power (power at " .. r.percent .. "%)" end,
  no_safe_ore = function(r)
    return "there's no " .. r.ore .. " within " .. r.reach .. " tiles that's " ..
      (r.kept and "out of reach of the worms, turrets or nests that kept me from it" or "safe from enemy nests")
  end,
  electric_spot_search = function(r) return "looking for a clear spot for an electric drill on " .. r.on end,
  no_electric_room = function(r) return "there's no room for an electric drill on " .. r.ore .. " near the others" end,
  -- The power plant.
  no_water = function(r) return "there's no water within " .. r.reach .. " tiles" end,
  steam_shore_search = function(r) return (r.more and "more " or "") .. "steam power: looking for a shore for the offshore pump" end,
  no_water_room = function(r) return "there's no room by the water near " .. serpent.line(r.at) end,
  plant_clash = function(r) return "steam power: the planned plant " .. r.clash .. "; planning it again" end,
  no_boiler_fuel = function() return "steam power: nothing that burns in a boiler can be had here" end,
  -- The lab and red science.
  lab_spot_search = function() return "looking for a clear spot for a lab by the power poles" end,
  no_pole_lab_room = function() return "there's no room for a lab by the power poles near home" end,
  no_spare_power = function(r) return "the power network at " .. pos_text.short(r.at) .. " has no spare power: more engines or fuel would give it" end,
  no_own_network = function(r) return "there's no electric network of ours within " .. r.reach .. " tiles of home: a power plant there would give one" end,
  no_plant_lab_room = function() return "there's no room for a lab outside the power plant's area" end,
  lab_unpowered = function() return "the lab and its poles are placed but the lab has no power" end,
  no_science_room = function() return "there's no room by the lab for the science and gear assemblers with their inserters, chests and poles" end,
  science_unfed = function() return "the science assemblers are placed but don't feed the lab" end,
  radar_spot_search = function() return "looking for a clear spot for a radar" end,
  -- Ore lines.
  growth_no_spare_power = function() return "growing the smelting area: waiting for spare power" end,
  lines_no_spare_power = function() return "ore lines: waiting for spare power" end,
  ore_lines_planning = function() return "ore lines: planning the layout" end,
  ore_lines_held = function(r) return "ore lines wait: " .. r.held end,
  lines_no_ore = function() return "ore lines: waiting for ore to reach the furnaces" end,
  -- Keep-busy's route, and an order that waited for its drills.
  planning_pack = function(r) return "planning " .. r.item end,
  waiting_to_hang = function(r) return "waiting to hang " .. r.item .. " from the bus, after the block being built" end,
  automating_pack = function(r) return "automating " .. r.item .. " (" .. r.goal .. " " .. r.status .. ")" end,
  autopilot_here = function(r) return "Autopilot here: " .. (r.needs_owner and ("waiting for you to " .. r.reason) or r.reason) end,
  order_started = function(r) return "started the " .. r.order .. " with what the base has" end,
  order_started_built = function(r) return "started the " .. r.order .. " it was building for" end,
  -- What a replacement waits for (replace.lua).
  nothing_places = function(r) return "nothing places " .. r.name end,
  no_spot_near_me = function(r) return "no free spot for the " .. r.name .. " near me" end,
  drill_no_burn = function(r) return r.ore .. " doesn't burn in a " .. r.drill .. ", so drills can't feed each other on it" end,
  ring_would_jam = function(r) return r.ore .. " gives more than fuel, which would jam drills feeding each other" end,
  engines_not_mine = function() return "the coal belt feeds a power plant of mine, and I have none: the engines standing aren't mine" end,
  no_steam_engine = function() return "there's no steam engine" end,
  -- `what`: the job's own line; `last`: what it failed with.
  keeps_failing = function(r) return "'" .. r.what .. "' keeps failing (" .. r.last .. "): left a while" end,
  nothing_left_to_do = function() return "nothing left it can build or research yet; keeping everything fueled" end,
  no_furnace_fuel = function(r) return r.label .. ": nothing that burns in a furnace can be had here" end,
  job_failed = function(r) return r.what .. " failed " .. r.n .. " times: " .. r.last end,
  -- An order whose drills can't be built: `lacks`, supply's words for each material; `last`, why the build gave up.
  drills_lack = function(r)
    return table.concat(r.lacks, "; ") .. ". Say what is missing and ask your owner where to take it from (no drills for it: " .. r.last .. ")"
  end,
  drills_first = function(r) return "couldn't build the drills it needs first: " .. r.last end,
  failed_too_often = function(r) return "the " .. r.what .. " failed too often" end,
  a_thing_at = function(r) return "a " .. r.name .. " at " .. serpent.line(r.at) end,
  -- Why the ore lines can't be laid, or were planned again (ore_lines).
  no_drill_row = function(r) return "there's no room for " .. r.drills .. " electric drills in a row on the " .. r.ore .. " near " .. serpent.line(r.at) end,
  no_smelting_ground = function() return "there's no clear ground for a smelting area near the ore fields" end,
  no_network = function() return "there's no power network to connect to" end,
  built_where = function(r) return "something got built where a " .. r.name .. " goes (" .. serpent.line(r.at) .. ") while they were planned" end,
  claimed_where = function(r) return "a goal's machines went where a " .. r.name .. " goes (" .. serpent.line(r.at) .. ") while they were planned" end,
  claimed_area = function() return "a goal's machines went where the smelting area goes while it was planned" end,
  claimed_bus = function() return "a goal's or another engineer's claim went where the main bus goes while it was planned" end,
  furnace_no_coal = function(r) return "coal doesn't burn in a " .. r.furnace .. ", and the lines' furnaces are fed coal" end,
  ore_planning_failed = function(r) return "planning failed: " .. r.error end,
  layout_puts = function(r) return "the layout puts " .. r.twice end,
  -- `things`: what stands there, as positions; none: the ground itself.
  in_way_of = function(r) return (r.things or "terrain") .. " in the way of a " .. r.name .. " at " .. serpent.line(r.at) end,
  got_nowhere = function(r) return r.label .. ": it got nowhere, left for a few minutes" end,
  plan_puts = function(r) return "I can't build the " .. r.label .. ": its plan puts " .. r.twice end,
  robots_putting = function(r) return r.label .. ": the base's robots are putting " .. r.n .. " back" end,
  -- (pollution.HOLDING's words, which it puts before its own line too.)
  holding_back = function(r, to, say) return "holding back new drills and machines: " .. say(r.because, to) end,
  -- A burner fed only what comes out of itself; `sitting`: where some stands in machines that are not the engineer's.
  only_burns_itself = function(r)
    local at = {}
    for i, x in ipairs(r.sitting) do at[i] = x.count .. " in the " .. x.name .. " at " .. x.x .. "," .. x.y end
    return "the " .. r.machine .. " burns only " .. r.burns .. " (nothing else it takes can be had here), and " .. r.burns ..
      " comes out of smelting in the same " .. r.machine .. ": it needs " .. r.n .. " " .. r.burns .. " once, from your starter chest or your owner" ..
      (#at > 0 and (" (" .. r.burns .. " sits in machines that aren't the engineer's own, left alone: " .. table.concat(at, ", ") .. ")") or "") .. " (cycle)"
  end,
  cant_be_placed = function(r) return r.name .. " can't be placed" end,
  lab_needs_fuel = function(r) return r.name .. " needs fuel; none obtainable here" end,
  no_room_near_home = function(r) return "there's no room near home for a " .. r.name end,
  needs_itself = function(r) return "getting " .. r.key .. " needs " .. r.key .. " itself; waiting" end,
  too_deep = function() return "can't work out how to get it" end,
  farm_seeds_wanted = function(r) return "waiting for the goal making the " .. r.ore .. " farm's seeds to be built: the " .. r.ore .. " is kept for it" end,
  harvest_wanted = function(r)
    return "waiting for " .. r.ore .. " in the harvest chest of its farm goal (the farm is automated; the engineer carries one batch at a time to smelt it at once)"
  end,
  nothing_fuels = function(r) return "nothing here fuels the " .. r.machine .. " to smelt " .. r.plate end,
  machine_busy = function(r) return "waiting for the " .. r.machine .. " to finish the " .. r.name .. " it is smelting before it does " .. r.plate end,
  no_room_to_smelt = function(r) return "there's no " .. (r.warm and "warm " or "") .. "room near home for a " .. r.machine .. " to smelt " .. r.plate end,
  spoil_wait = function(r) return "waiting for " .. r.from .. " to spoil into " .. r.item end,
  own_drill_wait = function(r) return "waiting for " .. r.item .. " from the drill" end,
  growing_wait = function(r) return "waiting for " .. r.what .. " near home to grow (" .. r.secs .. " s)" end,
  loops_wait = function(r) return "waiting for the " .. r.item .. " loops" end,
  drill_spot_search = function(r) return "looking for a clear spot for a drill on " .. r.on end,
  -- (`for_drill`: said to who only asked for the drill.)
  no_free_spot = function(r) return "there's no free spot " .. (r.for_drill and "for a drill" or ("fully on " .. r.ore)) .. " near " .. serpent.line(r.at) end,
  plant_full = function() return "its room is full" end,
  -- Keep-busy's route (autopilot_routes), and what its owner has to do about it.
  tech_researched = function(r) return r.tech .. " is researched" end,
  you_cancelled = function(r) return "you cancelled the goal for " .. r.pack .. ": say so if you want it again" end,
  say_if_again = function(r) return "say if you want the goal for " .. r.pack .. " again (you cancelled it)" end,
  cant_plan = function(r) return "can't plan " .. r.pack .. ": " .. r.error end,
  your_goal_left = function(r) return "your goal for " .. r.pack .. " is " .. r.status .. "; left as it is" end,
  resume_paused = function(r) return "resume the goal for " .. r.pack .. " (it is paused)" end,
  cant_automate = function(r) return r.pack .. " can't be automated yet: " .. r.last end,
  under_way = function(r) return r.tech .. " is being researched and nothing here makes its " .. r.pack end,
  unqueue = function(r) return "take " .. r.tech .. " off the research queue (nothing here makes its " .. r.pack .. ")" end,
  -- `needs`: names, a fluid's with "f:" before it.
  needs_planet = function(r)
    local said = {}
    for i, n in ipairs(r.needs) do said[i] = n:sub(1, 2) == "f:" and n:sub(3) .. " (fluid)" or n end
    return r.tech .. " needs " .. table.concat(said, ", ") .. " from another planet" .. table.concat(r.notes)
  end,
  -- Getting (autopilot_acquire).
  no_hand_furnace = function(r) return "no stone furnace in this game to smelt " .. r.plate .. " by hand" end,
  needs_to_smelt = function(r) return "needs " .. r.needs .. " to smelt " .. r.plate end,
  waiting_supply_goal = function(r) return "waiting for " .. r.plate .. " from its supply goal" end,
  waiting_stone_drill = function() return "waiting for stone from the stone drill" end,
  needs_none_near = function(r) return "needs " .. r.needs .. " to smelt " .. r.plate .. ", and there's none within " .. r.reach .. " tiles" end,
  waiting_smelted = function(r) return "waiting for " .. r.n .. " more " .. r.item .. " to smelt" end,
  cant_be_made_yet = function(r) return "needs " .. r.needs .. ", which can't be made yet" end,
  for_label = function(r, to, say) return r.label .. ": " .. say(r.because, to) end,
  and_not_taken = function(r, to, say) return say(r.because, to) .. ". Not taken: " .. say(r.also, to) end,
  seeing_what_is_had = function() return "seeing what can be had here" end,
  crafting_held = function() return "hand crafting is stopped until you ask me for something again" end,
  waiting_for_crafting = function() return "waiting for crafting" end,
  craft_wont_start = function(r)
    return "crafting " .. r.item .. " doesn't start (crafting is stopped, its parts are set aside, or the game can't chain it)"
  end,
}
