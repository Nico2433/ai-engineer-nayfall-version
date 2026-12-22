-- Lignumis (compat pack): its wooden rocket flies one way, to the second planet of its settings. A ready rocket is the silo plus the
-- container it puts on top (the hold), and its only launch is a button a player presses: its handlers are keyed by that player, so a
-- script must never call launch_rocket on it (they would fail 23 s later, or carry off player 1). See `ride` in loader.lua.
local SILO, HOLD = "provisional-rocket-silo", "provisional-rocket-silo-ready"

local pack = {name = "lignumis"}

-- The planet the rocket flies to, as Lignumis reads it.
local function planet()
  local aps = script.active_mods["any-planet-start"] and settings.startup["aps-planet"]
  if aps and aps.value ~= "none" then return aps.value end
  local second = settings.startup["lignumis-second-planet"]
  return second and second.value or "nauvis"
end

local ride = {
  -- (About as long as a player's flight: Lignumis moves its passenger 23 s after the button.)
  flight = 23 * 60,
  planet = planet,
  has = function(force, surface) return surface.count_entities_filtered{name = SILO, force = force, limit = 1} > 0 end,
  -- The ready rockets of `force` there: {silo, hold}.
  ready = function(force, surface)
    local out = {}
    for _, hold in ipairs(surface.find_entities_filtered{name = HOLD, force = force}) do
      local silo = surface.find_entities_filtered{name = SILO, force = force, position = hold.position, radius = 0.5}[1]
      if silo then out[#out + 1] = {silo = silo, hold = hold} end
    end
    return out
  end,
  -- Why nobody of `force` can be sent yet, or nil.
  refusal = function(force)
    local to = planet()
    local tech = force.technologies["planet-discovery-" .. to]
    if tech and not tech.researched then return "planet-discovery-" .. to .. " isn't researched yet: the rocket doesn't fly to " .. to .. " before that" end
    local seen = remote.interfaces.lignumis and remote.interfaces.lignumis.nauvis_visited
    if (seen and not remote.call("lignumis", "nauvis_visited")) or not (game.planets[to] and game.planets[to].surface) then
      return "nobody has arrived on " .. to .. " yet, and the first arrival sets it up (the crash site, the enemies around it): my owner goes first"
    end
  end,
  -- The rocket is gone, as after a launch.
  leave = function(rocket)
    rocket.hold.destroy()
    rocket.silo.destroy()
  end,
}

function pack.ride(surface)
  if surface.name == "lignumis" then return ride end
end

return pack
