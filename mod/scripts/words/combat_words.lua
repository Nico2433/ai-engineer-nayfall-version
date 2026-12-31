-- The sentences of combat/'s and knowledge/threat's reasons (words/init.lua).
local pos_text = require("scripts.words.pos_text")

return {
  -- What a vehicle holds (`held`: clear_vehicle.held_report's list, or nil where it has no gun) and why some of it can't go in.
  veh_held = function(r, to, say)
    if not r.held then return "nothing" end
    local parts = {}
    for _, h in ipairs(r.held) do parts[#parts + 1] = h.name .. " x" .. h.n .. (h.why and (" (not usable: " .. say(h.why, to) .. ")") or "") end
    return #parts > 0 and table.concat(parts, ", ") or "no ammo for its guns"
  end,
  blast_on_yours = function(r) return "its blast (" .. r.blast .. " tiles) reaches your " .. r.name end,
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
  survivor_fled = function(r, to, say) return "a survivor ran to the nest at " .. serpent.line(r.at) .. " that I can't take on: " .. say(r.because, to) end,
  artillery_left = function(r, to, say) return "the artillery left " .. r.n .. " standing: " .. say(r.because, to) end,
  hurt_retreat = function(r)
    local said = "I was getting badly hurt"
    if r.at then said = said .. ": " .. r.nests .. " nests and " .. r.worms .. " worms left at " .. pos_text.short(r.at) end
    if r.ammo then said = said .. "; I had " .. r.rounds .. " rounds of " .. r.ammo .. (r.shots and (" for about " .. r.shots .. " shots") or "") end
    return said .. ". It takes better armor or shields, artillery or a tank"
  end,
  out_of_fuel = function() return "out of fuel" end,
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
  support_no_ground = function(r) return "the " .. r.item .. " is left out: I found no ground it could shoot the nest from in safety" end,
  support_not_worth = function(r) return "the " .. r.item .. " is left out: it would save less than laying it takes" end,
  support_trip_long = function(r) return "the " .. r.item .. " is left out: going for it would take longer than it saves" end,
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
