-- The sentences of combat/'s and knowledge/threat's reasons (words/init.lua).
local pos_text = require("scripts.words.pos_text")

return {
  -- The clear's estimates (combat/clear_estimate).
  -- `turrets`: {item, reach} each.
  electric_unpowered = function(r)
    local out = {}
    for _, t in ipairs(r.turrets) do out[#out + 1] = t.item .. " (reach " .. t.reach .. ")" end
    return "; " .. table.concat(out, ", ") .. " would out-reach it, but electric turrets need a power supply on the spot and I carry none that far (a pole line or portable power to the nest first)"
  end,
  -- `parts`: {item, more, need, have} each.
  clear_short = function(r)
    local out = {}
    for _, p in ipairs(r.parts) do out[#out + 1] = p.more .. " " .. p.item .. " (" .. p.need .. " wanted, " .. p.have .. " held or makeable from the pack)" end
    return "short " .. table.concat(out, ", ")
  end,
  turret_none = function() return "no gun turret can be made yet" end,
  turret_no_ammo = function(r) return "no ammo for " .. r.turret .. " can be made yet" end,
  turret_farther_ammo = function(r) return r.ammo .. " reaches " .. r.reach .. ", " .. r.far .. " " .. r.far_reach .. " (past the " .. r.worms .. " of the worms)" end,
  turrets_kept_out = function(r)
    return "this map's mods don't let me build within " .. r.tiles .. " tiles of a nest, and " .. r.turret .. " reaches " .. r.reach .. ": no assault with turrets"
  end,
  turret_min_range = function(r) return r.turret .. " can't hit closer than " .. r.tiles .. " tiles: no good against a nest it has to creep up on" end,
  turret_resisted = function(r) return r.by .. " resists " .. r.ammo .. ": better ammo is needed" end,
  turret_outranged = function(r, to, say)
    return "the " .. r.worm .. " out-ranges " .. r.turret .. " (" .. r.worm_reach .. " against " .. r.reach ..
      " tiles) and no side lets me place turrets without standing in its reach for too long (about " .. r.cost ..
      " damage): artillery, a tank or a spidertron, or much better armor" .. (r.electric and say(r.electric, to) or "")
  end,
  turret_too_many = function(r)
    return "too strong for " .. r.turret .. " with " .. r.ammo .. " (it would take " .. r.n .. " at once and an assault puts down " .. r.most .. " at most): better ammo, or artillery"
  end,
  way_turrets = function(r) return r.turret .. " turrets" end,
  way_siege = function(r) return "the " .. r.gun .. " in a siege" end,
  -- `way`: what would do it; `said`: what it is short of; `dry`: its gun has no rounds at all.
  with_way = function(r, to, say)
    return "with " .. say(r.way, to) .. (r.dry and " I could, but I have no rounds for it: " or " I can, ") .. say(r.said, to)
  end,
  reasons_joined = function(r, to, say)
    local out = {}
    for _, why in ipairs(r.list) do out[#out + 1] = say(why, to) end
    return table.concat(out, "; ")
  end,
  on_foot = function(r, to, say) return "on foot: " .. say(r.because, to) end,
  foot_no_gun = function() return "on foot: no loaded gun" end,
  foot_atomic_ammo = function(r) return "on foot: " .. r.ammo .. " blasts " .. r.blast .. " tiles: the atomic rocket's own plan fires it, not a fight on foot" end,
  foot_blast_near = function(r)
    return "on foot: " .. r.ammo .. "'s blast (" .. r.blast .. " tiles and " .. r.margin .. " of margin) reaches the spot " .. r.gun ..
      " shoots from (" .. r.from .. " tiles from the target)"
  end,
  -- `counted`: of `of` targets, where the count stopped.
  foot_numbers = function(r)
    local text = string.format("about %d damage over %.0f s (%d worm reaches over the spot, units %.0f a second) against %d health, %d shield and %d healing",
      r.damage, r.seconds, r.covered, r.units, r.health, r.shield, r.healing)
    if r.counted then text = text .. string.format(" (counted only %d of %d targets: already over)", r.counted, r.of) end
    return text
  end,
  foot_overrun = function(r) return "on foot: the nests spawn faster than " .. r.gun .. " kills" end,
  foot_too_much = function(r, to, say)
    return "on foot: " .. say(r.numbers, to) .. (r.asked and ": more than it can take. " or " (not asked for on foot, so under 60% of what it can take): ") ..
      string.format("what would make it possible: %d more health, shield or healing (better armor or shields), or a gun that reaches past the worms (mine reaches %d tiles)",
        r.more, r.reach)
  end,
  foot_few_rounds = function(r) return "on foot: not enough " .. r.ammo end,
  roamers_near_way = function(r, to, say)
    return "on foot, " .. r.units .. " roam near the way (about " .. serpent.line(r.at) .. "): " .. say(r.because, to)
  end,
  siege_no_gun = function() return "siege: no loaded gun" end,
  siege_outranged = function(r)
    return "siege: " .. r.gun .. " reaches " .. r.reach .. " tiles, the position out of every reach is " .. r.depth .. " from the nest (the longest reach there is " ..
      r.longest .. ")" .. (r.kept_out and ("; this map's mods don't let me build within " .. r.kept_out .. " tiles of a nest") or "")
  end,
  siege_cant_hurt = function(r) return "siege: " .. r.gun .. " can't hurt a " .. r.what end,
  siege_no_turret = function() return "siege: no turret to hold the waves can be made yet" end,
  siege_no_ground = function(r) return "siege: no turret can stand on the ground at " .. r.depth .. " tiles from the nest, whichever side" end,
  under_gun = function(r)
    return "the " .. r.gun .. " of force " .. r.force .. " at " .. serpent.line(r.at) .. " reaches every side I could fight this nest from, so I leave the nest alone while that gun stands"
  end,
  siege_with_short = function(r, to, say) return "siege with " .. r.gun .. ": " .. say(r.because, to) end,
  may_end_short = function(r)
    return "I have " .. r.have .. " rounds for about " .. r.shots .. " shots, and biters in the way may take half: I may end short of the last nest"
  end,
  siege_left = function(r)
    local function some(n, what) return n .. " " .. what .. (n == 1 and "" or "s") end
    return some(r.nests, "nest") .. " and " .. some(r.worms, "worm") .. " left at " .. serpent.line(r.at)
  end,
  siege_ran_short = function(r)
    return "I ran out of " .. r.ammo .. ": " .. r.left .. ", about " .. r.shots .. " shots, so I need " .. r.more .. " more " .. r.ammo
  end,
  -- `what`: the thing of mine or a friend's; none: a player or an engineer.
  atomic_own_inside = function(r)
    return "atomic rocket: my " .. (r.what or "character (a player or another engineer)") .. " at " .. serpent.line(r.at) ..
      " is inside the blast (" .. r.radius .. " tiles) and its margin"
  end,
  atomic_in_vehicle = function() return "atomic rocket: not from a vehicle" end,
  atomic_none_held = function() return "atomic rocket: none held, or no launcher for it" end,
  atomic_no_point = function() return "atomic rocket: no point where it kills at least two nests or worms" end,
  atomic_flight_unread = function(r) return "atomic rocket: how " .. r.ammo .. " flies can't be read" end,
  atomic_too_slow = function(r)
    return string.format("atomic rocket: from %d tiles (the launcher's reach) it lands in %.1f s and I run %.1f tiles in that time; the blast reaches %d tiles (+%d margin, x%.1f safety): " ..
      "short by %.1f tiles, I would need to run %.2f tiles a second instead of %.2f (exoskeletons, or a vehicle)", r.from, r.seconds, r.run, r.blast, r.margin, r.safety,
      r.short, r.wanted, r.speed)
  end,
  atomic_no_way = function() return "atomic rocket: no free way to run from the impact" end,
  atomic_outrun = function(r)
    return "atomic rocket: " .. r.unit .. "s outside the blast are faster than me (" .. string.format("%.2f", r.theirs) .. " against " .. string.format("%.2f", r.mine) .. " tiles a second)"
  end,
  atomic_before = function(r, to, say) return "atomic rocket: " .. say(r.because, to) end,
  vehicle_named = function(r, to, say)
    return "with the " .. r.vehicle .. ": " .. say(r.because, to) .. ". Your owner named the " .. r.vehicle ..
      ": tell them this is why it cannot, and do not use another vehicle or way unasked"
  end,
  no_artillery_in_range = function() return "no loaded artillery in range" end,
  assault_summary = function(r)
    return r.n .. " " .. r.turret .. ", about " .. r.seconds .. " s" ..
      (r.dash and (", standing in a worm's reach for a dash worth about " .. r.dash .. " damage") or ", no reach crossed")
  end,
  assault_not_possible = function(r, to, say) return "not possible (" .. say(r.because, to) .. ")" end,
  -- `support`: {n, item} or nil.
  siege_summary = function(r)
    return r.gun .. " (" .. r.reach .. " tiles) from " .. r.depth .. " tiles, about " .. r.seconds .. " s and " .. r.shots .. " shots, " .. r.n .. " " .. r.turret ..
      " for the waves" .. (r.support and (" and " .. r.support.n .. " " .. r.support.item .. " in support") or "") .. ", nothing inside any reach" ..
      (r.stands and (", " .. r.stands .. " stands, the last about " .. r.last .. " tiles off; " .. r.n .. " " .. r.turret .. " a stand: with " ..
        2 * r.n .. " none behind is taken up on the way") or "")
  end,
  assault_cant = function() return "the assault can't be done" end,
  assault_way_unsafe = function() return "the way to the assault's spot is not safe" end,
  assault_dashes = function() return "the assault stands in a worm's reach, the siege never does" end,
  assault_crowd = function(r) return "the assault needs " .. r.n .. " turrets at once" end,
  assault_quicker = function() return "the assault crosses no reach and needs few turrets: it costs less than a siege from this near" end,
  siege_first = function() return "it is taken first when my gun reaches well past all of them and has rounds enough: a siege never stands in any reach" end,
  may_die = function(r)
    return "I may die there: " .. r.ammo .. " doesn't hurt a " .. r.by .. ", and what the nests' units do to me isn't counted. Better rounds or more damage research is what helps"
  end,
  on_vehicle_way = function(r) return "the " .. r.name .. " at " .. serpent.line(r.at) .. " is on a vehicle's straight way: clear it first" end,
  -- What a vehicle holds (`held`: clear_vehicle.held_report's list, or nil where it has no gun) and why some of it can't go in.
  veh_held = function(r, to, say)
    if not r.held then return "nothing" end
    local parts = {}
    for _, h in ipairs(r.held) do parts[#parts + 1] = h.name .. " x" .. h.n .. (h.why and (" (not usable: " .. say(h.why, to) .. ")") or "") end
    return #parts > 0 and table.concat(parts, ", ") or "no ammo for its guns"
  end,
  blast_held = function(r) return (r.name and ("your " .. r.name .. " at " .. r.at) or "something of ours") .. " is within " .. r.ammo .. "'s blast: not fired" end,
  -- (`ammo`: said where the ammo isn't named beside it, as it is in the list of what is held.)
  blast_on_yours = function(r) return (r.ammo and r.ammo .. "'s" or "its") .. " blast (" .. r.blast .. " tiles) reaches your " .. r.name end,
  blast_wider = function(r) return "its blast (" .. r.blast .. " tiles) is wider than the distance the " .. r.vehicle .. " fights from" end,
  ammo_blast_wider = function(r) return r.ammo .. "'s blast (" .. r.blast .. " tiles) is wider than the distance the " .. r.vehicle .. " fights from" end,
  resisted_by = function(r) return r.by .. " resists it" end,
  resists_ammo = function(r) return r.by .. " resists " .. r.ammo end,
  veh_no_weapons = function(r) return "the " .. r.vehicle .. " has no weapons" end,
  veh_would_die = function(r)
    local worms = r.worm and (r.worm:gsub("%-turret$", "") .. "s") or "worms"
    return string.format("%d units and %d %s would destroy the %s: about %d damage, it has %d. What works: artillery with turrets round it",
      r.units, r.worms, worms, r.vehicle, r.loss, r.health)
  end,
  veh_few_rounds = function(r, to, say) return "not enough " .. r.ammo .. " for the " .. r.vehicle .. " (" .. say({code = "veh_held", held = r.held}, to) .. ")" end,
  veh_no_ammo = function(r) return "the " .. r.vehicle .. " has no ammo" end,
  veh_no_usable_ammo = function(r, to, say) return "the " .. r.vehicle .. " has no ammo it can use: " .. say({code = "veh_held", held = r.held}, to) end,
  rockets_on_yours = function(r) return "its rockets would reach your " .. r.name end,
  -- `dropped`: {vehicle, why} each.
  fleet_none = function(r, to, say)
    local why = {}
    for _, d in ipairs(r.dropped) do why[#why + 1] = d.vehicle .. ": " .. say(d.why, to) end
    return #why > 0 and table.concat(why, "; ") or "there is no spidertron of yours to send"
  end,
  fleet_uncovered = function(r) return string.format("the ammo in their slots covers about %d%% of what it takes", r.percent) end,
  veh_no_fuel = function(r) return "the " .. r.vehicle .. " has no fuel" end,
  veh_fuel_short = function(r)
    return string.format("the %s has fuel for about %d s (burner, trunk and my pack), and getting there and fighting takes about %d s", r.vehicle, r.seconds, r.takes)
  end,
  -- `busy`, `items`: lines of combat/vehicle's and of the kit's.
  veh_none_free = function(r) return #r.busy > 0 and table.concat(r.busy, "; ", 1, math.min(#r.busy, 3)) or "no car, tank or spidertron of yours is near" end,
  veh_but_items = function(r, to, say) return (r.because and say(r.because, to) or "") .. "; but " .. table.concat(r.items, "; ") end,
  veh_chosen = function(r)
    local each = {}
    for _, o in ipairs(r.others) do each[#each + 1] = o.vehicle .. " " .. string.format("%.1f s, %.1f%% of its health lost", o.seconds, o.loss * 100) end
    return r.vehicle .. " chosen (" .. table.concat(each, "; ") .. ")"
  end,
  gather_unseen = function() return "I couldn't look through the base for what it takes" end,
  -- `items`: {item, n} that nothing gives; `because`: what the plan of the gathering said of it.
  gather_short = function(r, to, say)
    local none = {}
    for _, x in ipairs(r.items) do none[#none + 1] = x.n .. " " .. x.item end
    none = table.concat(none, ", ")
    return "I can't make it either: " .. (r.because and ("I'm short of " .. none .. ". " .. say(r.because, to)) or "no source I may use has " .. none)
  end,
  settled_left = function(r, to, say) return "at " .. serpent.line(r.at) .. " stands what went up after the order and I can't take on: " .. say(r.because, to) end,
  settled_again = function(r) return "nests or worms still go up at " .. serpent.line(r.at) .. " after " .. r.rounds .. " rounds of taking the new ones: I stop here" end,
  siege_early = function(r) return "something has me in sight that I can't meet on foot: the turrets go up here, " .. r.tiles .. " tiles short of my spot" end,
  survivor_fled = function(r, to, say) return "a survivor ran to the nest at " .. serpent.line(r.at) .. " that I can't take on: " .. say(r.because, to) end,
  artillery_left = function(r, to, say) return "the artillery left " .. r.n .. " standing: " .. say(r.because, to) end,
  hurt_retreat = function(r)
    local said = "I was getting badly hurt"
    if r.at then said = said .. ": " .. r.nests .. " nests and " .. r.worms .. " worms left at " .. pos_text.short(r.at) end
    if r.ammo then said = said .. "; I had " .. r.rounds .. " rounds of " .. r.ammo .. (r.shots and (" for about " .. r.shots .. " shots") or "") end
    return said .. ". It takes better armor or shields, artillery or a tank"
  end,
  out_of_fuel = function() return "out of fuel" end,
  siege_walls = function(r) return r.n .. " " .. (r.item or "wall") .. " stay standing where I sieged from: walls aren't picked up" end,
  veh_stays = function(r) return "The " .. r.vehicle .. " stays at " .. r.at end,
  stuck_on_way_back = function() return "stuck on the way back" end,
  wrecked_left = function(r) return "wrecked (" .. r.health .. " health left)" end,
  veh_ran_dry = function(r) return "the " .. r.vehicle .. " ran out of fuel and I got out" end,
  clear_stalled = function(r)
    return "nothing has fallen in " .. r.minutes .. " minutes (" .. r.left .. " of " .. r.all .. " nests and worms stand; I was at '" .. tostring(r.stage) .. "'): giving up here"
  end,
  same_gear = function(r, to, say) return say(r.because, to) .. ". The same gear is on me and in your chests as at the last refusal of this fight: it needs other gear, not another trip" end,
  ran_out = function(r) return "I ran out of " .. r.ammo end,
  siege_no_shot = function(r, to, say)
    return "no shot from the siege's position: " .. r.gun .. " reaches " .. r.reach .. " tiles and I couldn't get that near what is left of the nest: " .. say(r.because, to)
  end,
  atomic_unfired = function(r)
    return string.format("the atomic rocket wasn't fired: %.0f tiles from the impact (the launcher's reach %.0f), gun %s in hand (slot %s, wanted %s), %s in its slot, nearest hostile %s",
      r.off, r.reach, r.gun or "none", tostring(r.selected), tostring(r.wanted), r.slot and (r.slot.name .. " x" .. r.slot.count) or "nothing",
      r.nearest and string.format("%.0f tiles", r.nearest) or "none")
  end,
  atomic_chosen = function(r, to, say) return "no other way beat this group: " .. (r.because and say(r.because, to) or "") end,
  -- `name`: the thing inside the blast; `mine`, else `force`: whose it is.
  would_hit = function(r) return "it would reach " .. (r.mine and ("my " .. r.name) or (r.name .. (r.force and (" of force " .. r.force) or ""))) end,
  would_hit_me = function() return "it would reach me" end,
  no_safe_side = function(r) return "a " .. r.gun .. " reaches the turret and it has no safe side" end,
  harm_unread = function(r, to, say) return "the harm of " .. r.unit .. " can't be read: " .. say(r.because, to) end,
  enemies_at_turret = function(r) return r.n .. " enemies are at it (" .. r.unit .. "), more than I, or the turrets once loaded, come through" end,
  unread_body = function() return "it hurts with its body and its territory, which no attack of its prototype tells" end,
  unread_feet = function() return "its feet hurt, and how often they come down isn't in its prototype" end,
  unread_ammo = function() return "what it deals is its ammunition's" end,
  sally_elsewhere = function() return "it isn't where I am" end,
  sally_hurt = function() return "I'm hurt" end,
  sally_stopped = function() return "I was stopped, and until a new message or Autopilot turned on I only do what I'm asked" end,
  errands_off = function() return "my own errands are switched off (defense kit)" end,
  sally_aboard = function() return "I'm aboard a vehicle" end,
  -- `other`: what is bitten is another player's; `doing`: the job's own line.
  sally_busy = function(r) return (r.other and "it's another player's and " or "") .. "I'm busy" .. (r.doing and (": " .. r.doing) or "") end,
  sally_far = function(r) return "it's " .. r.tiles .. " tiles off and I go " .. r.most .. " at most" end,
  sally_following = function() return "I'm following someone who isn't near it" end,
  match_no_gun = function() return "no loaded gun against them" end,
  match_resisted = function(r) return r.name .. " resists " .. r.ammo end,
  -- (Counted in rounds, said in magazines.)
  match_rounds = function(r) return "not the rounds for them: " .. r.held .. " magazines of " .. r.ammo .. " and about " .. r.needed .. " needed" end,
  match_too_much = function(r, to, say) return "about " .. r.damage .. " damage against " .. r.budget .. " health, shield and healing with " ..
    r.gun .. " and " .. r.ammo .. (r.because and ("; and " .. say(r.because, to)) or "") end,
  guards_unloaded = function(r) return r.empty .. " turrets at " .. r.at .. " are out of magazines: they get theirs before more go up." end,
  guards_resisted = function(r) return "Raids at " .. r.at .. " are " .. r.wave .. " " .. r.resists .. ": no turret ammo I have or can make harms them." end,
  gear_swapped = function(r)
    local out = {}
    for _, s in ipairs(r.swaps) do out[#out + 1] = s.item .. (s.worn and " on" or " loaded") .. " instead of " .. s.was end
    return "Changed gear: " .. table.concat(out, ", ") .. "."
  end,
  guards_barred = function(r, to, say) return "No turret can stand at " .. r.at .. ": " .. say(r.because, to) .. "." end,
  guards_lost_again = function(r) return "Turrets at " .. r.at .. " were put back and lost again to the same enemy, " .. r.slain .. "." end,
  guards_fortified = function(r) return "The ring at " .. r.at .. " was built by order with " .. r.ring .. " turrets; raids there now ask for " .. r.asks .. "." end,
  guards_carried = function(r) return "No turret goes up at " .. r.at .. ": the magazines I carry are for my gun, and I can't make more yet." end,
  guards_raided = function(r) return r.enemies .. " enemies at " .. r.at .. ": " .. r.turrets .. " turrets won't hold them, I go when they leave." end,
  guards_too_big = function(r) return "Raids at " .. r.at .. " reach about " .. r.wave .. "; that takes " .. r.asks .. " turrets and I pay for " .. r.most .. "." end,
  guards_plates = function(r) return r.stand .. " of " .. r.want .. " turrets stand at " .. r.at .. "; the next pair waits for plates." end,
  guards_no_turret = function() return "I can't make a turret yet." end,
  guards_no_room = function(r) return "There's no room for turrets near " .. r.at .. ": the ground there is taken or built on." end,
  capsule_nothing = function() return "nothing worth throwing" end,
  capsule_no = function(r, to, say) return r.name .. ": " .. say(r.because, to) end,
  fleet_would_wreck = function(r) return "the group would wreck them one by one: about " .. r.damage .. " damage could land on one with " .. r.health .. " health" end,
  fleet_taken = function(r) return r.who .. " got into it" end,
  -- What was seen on a way that isn't safe (knowledge/calm's figures: `nest` {name, sends}, `nearest` {name, away}).
  way_seen = function(r)
    local parts = {}
    if r.units > 0 then parts[#parts + 1] = r.units .. " enemy units" end
    if r.guns > 0 then parts[#parts + 1] = r.guns .. " worms or turrets" end
    if r.nests > 0 then parts[#parts + 1] = r.nests .. " nests whose units aren't out yet" ..
      (r.nest and (" (" .. r.nest.name .. (r.nest.sends and (", which sends " .. r.nest.sends) or "") .. ")") or "") end
    if r.unknown > 0 then parts[#parts + 1] = r.unknown .. " enemies whose harm can't be read" end
    local near = r.nearest and (", the nearest (" .. r.nearest.name .. ") " .. math.floor(r.nearest.away) .. " tiles from there") or ""
    return table.concat(parts, " and ") .. near .. "; about " .. math.ceil(r.damage) .. " damage against its " .. math.floor(r.pool) .. " (seen now)"
  end,
  artillery_not_placed = function(r, to, say) return "the artillery couldn't be placed, so nothing was fortified: " .. say(r.because, to) end,
  artillery_unfortified = function(r, to, say) return "the artillery stands at " .. serpent.line({x = r.at.x, y = r.at.y}) .. ", but no turrets or walls round it: " .. say(r.because, to) end,
  -- Why a support turret that is had stays behind a siege (`item`: the turret).
  clear_unread = function() return "I haven't read what the base's chests hold yet, so I choose this fight by what I carry and what's near" end,
  support_unread = function(r) return "the " .. r.item .. " is left out: I have too few rounds for it in my pack, and the base still isn't read for them" end,
  support_no_ground = function(r) return "the " .. r.item .. " is left out: I found no ground it could shoot the nest from in safety" end,
  support_short = function(r)
    return "the " .. r.item .. " is left out: it reaches " .. r.range .. " tiles, and with the " .. r.gun .. " (" .. r.reach .. " tiles) I stand farther from the nests than that"
  end,
  support_no_room = function(r)
    return r.laid .. " of the " .. r.n .. " " .. r.item .. " go up here: there is no room for more that reaches the nests from behind my turrets"
  end,
  support_rounds_short = function(r)
    return "each " .. r.item .. " gets " .. r.each .. " " .. r.ammo .. " of the " .. r.need .. " it would fire: there are no more in my pack or that I may take"
  end,
  support_not_worth = function(r) return "the " .. r.item .. " is left out: it would save less than laying it takes" end,
  support_trip_long = function(r) return "the " .. r.item .. " is left out: going for it would take longer than the siege" end,
  support_trip_unquiet = function(r) return "the " .. r.item .. " is left out: with enemies about me or on the way, I don't go for it" end,
  grid_roboport_idle = function() return "a roboport with no construction robots to charge stays out" end,
  grid_left_out = function() return "the grid's plan left it out" end,
  -- `more`: what of them lies where it isn't fetched from, or "".
  artillery_no_shells = function(r) return "no artillery shells in the pack or anywhere I may take them from" .. r.more end,
  layout_asked = function(r) return "asked for: " .. r.shape end,
  layout_behind = function(r) return "the enemies come from one side and " .. r.percent .. "% of the ground behind is water or cliff: a line across their way" end,
  layout_flanks = function(r) return "water or cliff closes both flanks (" .. r.left .. "% and " .. r.right .. "%): a chokepoint, a line across it" end,
  layout_base = function(r) return r.buildings .. " buildings of the base fill about " .. r.w .. "x" .. r.h .. " tiles: a square round the area" end,
  layout_no_base = function() return "round a point, the enemies' side first (no ground to build a line on, no base area to close in)" end,
  layout_no_direction = function() return "round a point: no enemy direction is known" end,
  layout_joins = function(r) return "joins the " .. r.shape .. " of size " .. r.radius .. " that stands here" end,
  wall_claimed = function() return "that ground is planned for a goal or a building" end,
  wall_blocked = function(r) return "a " .. r.name .. " at " .. r.at .. " keeps a wall off and units walk over it; no way round within " .. r.tiles .. " tiles" end,
  wall_ground = function() return "the ground there can't take a wall" end,
  fortify_no_wall = function(r, to, say) return "no wall left to put there (" .. say(r.because, to) .. ")" end,
  fortify_turret_there = function() return "a turret of this plan stands there" end,
  fortify_open_flood = function() return "open: the flood fill got through here" end,
  spacing_apart = function(r) return "the turrets stand " .. r.apart .. " tiles apart, a splash (radius " .. r.splash .. ") covers one" end,
  spacing_close = function(r) return "the turrets stand " .. r.apart .. " tiles apart; a splash of radius " .. r.splash .. " would want " .. r.wanted ..
    ", but a wider ring was measured to lose turrets to spitters (the turrets stop covering each other), so the ring stays at the radius asked" end,
  spacing_no_splash = function() return "tight: the enemies expected have no splash (melee or single-target)" end,
  -- `power`: the turret that needs a pole with power.
  -- Turrets laid whose rounds aren't gone for (defense_fortify, defense_result). `death`: an order's way, refused only as that.
  fortify_will_be_empty = function(r, to, say)
    return r.n .. " turret(s) will stand empty for now: the rounds are at (" .. r.at.x .. ", " .. r.at.y .. "), and going there " ..
      (r.death and "is sure death" or "is too dangerous") .. " (" .. say(r.because, to) .. "). I load them by myself once the way is free"
  end,
  fortify_empty = function(r)
    return r.n .. " turret(s) stand empty: the rounds are at (" .. r.at.x .. ", " .. r.at.y .. ") and I didn't go (" .. r.why ..
      "). I load them by myself once the way is free"
  end,
  fortify_no_spot = function(r) return "no free spot within " .. r.tiles .. " tiles of the " .. r.shape .. (r.off_planned and ", off planned ground" or "") ..
    (r.power and (" where a pole with power reaches (" .. r.power .. " needs power)") or "") end,
  vehicle_direct_kept = function(r) return r.keep .. " of " .. r.of .. " " .. r.vehicle .. " guns stay on " .. r.ammo ..
    (r.scattered and (" (the group is scattered: " .. r.scattered .. " per blast)") or " for what comes close") end,
  vehicle_not_dense = function(r) return "the group is not dense (" .. r.dense .. " per blast of " .. r.ammo .. ")" end,
  vehicle_blast_near = function(r) return "something is within " .. r.radius .. " + " .. r.margin .. " of the " .. r.vehicle .. " (enemies, my buildings or a player)" end,
  upkeep_uncraftable = function() return "ammo for them can't be crafted from what I carry" end,
  remote_unknown_name = function() return "I know of none by that name here" end,
  remote_way_deadly = function(r) return "its way there is too dangerous (" .. r.danger .. ")" end,
  remote_only_spidertrons = function() return "only spidertrons can be sent together" end,
  remote_no_spidertron = function() return "there is no spidertron of yours here" end,
  remote_gone = function() return "it is gone" end,
}
