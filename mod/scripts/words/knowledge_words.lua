-- The sentences of knowledge/'s reasons (words/init.lua). `because`: what calm saw on the way (way_seen).
return {
  -- Why a walk judged on the way turns back (calm.turns).
  turned_hostiles = function() return "Turned back: hostile units came near" end,
  -- (Not asked for: refused or turned before, calm.rested.)
  left_stands = function(r) return r.spot .. " is left alone: the worm, turret or nest at " .. r.by .. " that kept me from it still stands" end,
  left_rests = function(r) return r.spot .. " is left alone for a while: I was turned from there" end,
  turned_bare = function(r)
    return "Turned back: I'm unarmed, " .. r.name .. " are faster than me and my loaded turrets only get farther this way"
  end,
  turned_death = function(r, to, say) return "Turned back: going on is sure death (" .. say(r.because, to) .. ")" end,
  -- (Not begun, at the first look along the path: work, then any.)
  not_gone = function(r, to, say) return "Not gone: it may well kill me (" .. say(r.because, to) .. ")" end,
  not_gone_death = function(r, to, say) return "Not gone: going there is sure death (" .. say(r.because, to) .. ")" end,
  turned_reaches = function(r, to, say) return "Turned back: a worm or turret reaches the way there (" .. say(r.because, to) .. ")" end,
  -- Why a trip isn't begun: `n` units within `within` tiles.
  trip_sure_death = function(r, to, say) return "sure death (" .. say(r.because, to) .. ")" end,
  trip_risky = function(r, to, say) return "a risky way (" .. say(r.because, to) .. ")" end,
  trip_units = function(r) return "deadly: " .. r.n .. " hostile units near the corpse or on the way (within " .. r.within .. " tiles)" end,
  -- `worse`: it looks worse than what that trip was judged by, `damage_then` of damage.
  trip_died = function(r, to, say)
    local so = not r.worse and "nothing it goes by has changed" or
      (r.damage_then > 0 and "it looked better then (about " .. math.ceil(r.damage_then) .. " damage)" or "it looked safe then") ..
      " and looks worse now"
    return "I died on that very trip: " .. so .. " (" .. say(r.because, to) .. ")"
  end,
  -- What would make a way possible. `deadly`: an enemy on it whose harm can't be read.
  way_help = function(r)
    if r.deadly then return "a vehicle, or another way round" end
    return "armor, a vehicle, the nests cleared first (clear), or waiting for the units to go"
  end,
  -- An order to go to (`x`, `y`) that is refused.
  order_death = function(r, to, say)
    return r.x .. ", " .. r.y .. " is sure death: " .. say(r.because, to) .. ". What would make it possible: " .. say(r.help, to)
  end,
}
