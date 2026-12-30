-- The sentences of crew/'s reasons (words/init.lua).
local pos_text = require("scripts.words.pos_text")
return {
  no_ground = function(r) return "There is no ground to stand on within " .. r.radius .. " tiles of " .. pos_text.short(r.near) end,
  not_created = function(r) return "Could not create the engineer near " .. pos_text.short(r.near) end,
  no_room_by_hub = function(r) return "there is no room beside the hub of " .. r.platform end,
  no_hatch = function(r) return "the hub of " .. r.platform .. " has no free cargo hatch right now" end,
  -- Why it came back there and not at the starting area (engineer_body.safe_respawn_spot).
  respawn_turret = function() return "beside its turret" end,
  respawn_away = function() return "away from them" end,
  respawn_room = function() return "as far from them as there is room" end,
  -- Getting out of a ship's hub (ship.leave_hub).
  no_exit_hub = function(r) return "the game would not let me out of the hub of " .. r.platform end,
  cannot_return = function(r) return "I could not get back to " .. r.platform .. ": I'm standing on " .. r.surface .. " at " .. pos_text.short(r.at) end,
  pod_refused = function(r) return "the pod did not take me: I'm standing beside the hub of " .. r.platform end,
  -- Where a platform is: `at` the location it orbits, else on its way `along` a connection, `from` where it was last.
  ship_where = function(r)
    if r.at then return "at " .. r.at end
    return "flying" .. (r.along and (" along " .. r.along) or "") .. (r.from and (" from " .. r.from) or "")
  end,
  -- `ships`: each {name, at, along, from, no_thrusters}.
  ship_list = function(r, to, say)
    local out = {}
    for _, p in ipairs(r.ships) do
      out[#out + 1] = p.name .. " (" .. say({code = "ship_where", at = p.at, along = p.along, from = p.from}, to) .. (p.no_thrusters and ", no thrusters" or "") .. ")"
    end
    return #out > 0 and table.concat(out, "; ") or "none"
  end,
  no_ship = function(r, to, say) return "No ship called '" .. r.name .. "'. Ships: " .. say({code = "ship_list", ships = r.ships}, to) end,
  several_ships = function(r, to, say) return "Several ships match '" .. r.name .. "'. Ships: " .. say({code = "ship_list", ships = r.ships}, to) end,
  -- Why what it wears can't be used for a craft (gear_swap).
  craft_needs_normal = function(r) return "it is " .. r.quality .. " quality, and hand-crafting takes normal quality only" end,
  kept_on = function() return "it is kept on as asked (worn=false)" end,
  not_better = function(r) return r.product .. " isn't better for you than what you wear; if your owner wants it used anyway, call craft with worn=true" end,
  in_the_air = function() return "you're in the air" end,
  enemies_about = function() return "enemies are about" end,
  no_room_off = function() return "your inventory has no room for what comes off" end,
  -- `items`: the ingredients there are too few of; none named: it can't tell which.
  short_of = function(r) return "short of " .. (#r.items > 0 and table.concat(r.items, ", ") or "ingredients") end,
  -- `label`: the job that waits; `task`: the build the carried `item` is set aside for.
  set_aside = function(r) return r.label .. ": waiting, the " .. r.item .. " carried is set aside to build " .. r.task end,
  -- Why a remembered place is no longer what it was (memory).
  place_cancelled = function(r) return "the " .. r.item .. " production there was cancelled" end,
  surface_missing = function() return "that surface is gone" end,
  mined_out = function(r) return "the " .. r.ore .. " there is mined out" end,
  ore_unknown = function(r) return "there is no " .. r.ore .. " in this game any more" end,
}
