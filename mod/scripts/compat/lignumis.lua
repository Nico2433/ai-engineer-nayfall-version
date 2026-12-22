-- Lignumis (compat pack): its wooden rocket flies one way, to the second planet of its settings. A ready rocket is the silo plus the
-- container it puts on top (the hold), and its only launch is a button a player presses: its handlers are keyed by that player, so a
-- script must never call launch_rocket on it (they would fail 23 s later, or carry off player 1). The engineer launches a copy of our own
-- in its place (lignumis_data.lua) and this file does what Lignumis does to the silo afterwards. See `ride` in loader.lua.
--
-- storage.lignumis_silos: our copies, {silo, expires} until launched (an unused one is taken away), then {silo, launched}.
local SILO, HOLD = "provisional-rocket-silo", "provisional-rocket-silo-ready"
local OURS = "ai-engineer-wooden-silo" -- (compat/lignumis_data.lua)
-- Lignumis's times after its button, in ticks: the silo burns, smokes, the passenger arrives, the silo dies.
local BURN, SMOKE, ARRIVE, DIE = 14 * 59, 17 * 59, 23 * 59, 28 * 59
-- How long our copy may take to be ready before it is taken away again.
local READY_WAIT = 20 * 60

local pack = {name = "lignumis"}

-- The planet the rocket flies to, as Lignumis reads it.
local function planet()
  local aps = script.active_mods["any-planet-start"] and settings.startup["aps-planet"]
  if aps and aps.value ~= "none" then return aps.value end
  local second = settings.startup["lignumis-second-planet"]
  return second and second.value or "nauvis"
end

local function copies()
  storage.lignumis_silos = storage.lignumis_silos or {}
  return storage.lignumis_silos
end

local ride = {
  flight = ARRIVE,
  ready_wait = READY_WAIT,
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
  -- Our copy over that rocket, getting ready; nil when the game won't make it. The real one is left as it is until the launch.
  prepare = function(rocket)
    local s = rocket.silo
    local copy = s.surface.create_entity{name = OURS, position = s.position, force = s.force, quality = s.quality, create_build_effect_smoke = false}
    if not copy then return nil end
    copy.operable = false
    copy.rocket_parts = 1
    local list = copies()
    list[#list + 1] = {silo = copy, expires = game.tick + READY_WAIT}
    return copy
  end,
  is_ready = function(copy) return copy.rocket_silo_status == defines.rocket_silo_status.rocket_ready end,
  -- The launch, `passenger` aboard, the hold's cargo then in its pack (same tick: never in two places); then the real rocket goes. False:
  -- nothing changed. The destination is only for a pod nobody
  -- takes the passenger out of in time (the arrival does, as Lignumis does).
  launch = function(copy, rocket, passenger, destination)
    if not copy.launch_rocket(destination, passenger) then return false end
    local main, hold = passenger.get_main_inventory(), rocket.hold.get_inventory(defines.inventory.chest)
    for i = 1, #hold do
      local stack = hold[i]
      if stack.valid_for_read then
        local free = main.find_empty_stack(stack.name)
        -- (The room was counted before the launch: what still finds none lies by the silo rather than being lost.)
        if free then free.swap_stack(stack)
        else copy.surface.spill_item_stack{position = copy.position, stack = stack, allow_belts = false} stack.clear() end
      end
    end
    rocket.hold.destroy()
    rocket.silo.destroy()
    for _, c in ipairs(copies()) do
      if c.silo == copy then c.launched, c.expires = game.tick, nil end
    end
    return true
  end,
}

local function somewhere(box)
  return {(box.left_top.x + box.right_bottom.x) / 2 + (box.right_bottom.x - box.left_top.x) * 0.8 * (math.random() - 0.5),
    (box.left_top.y + box.right_bottom.y) / 2 + (box.right_bottom.y - box.left_top.y) * 0.5 * (math.random() - 0.5)}
end

local function burn(silo)
  local surface, box = silo.surface, silo.bounding_box
  for _ = 1, 6 do
    local at = somewhere(box)
    surface.create_entity{name = "crash-site-fire-flame", position = at}
    local smoke = surface.create_entity{name = "crash-site-fire-smoke", position = at}
    smoke.time_to_live = math.random(9 * 59, 14 * 59)
    smoke.time_to_next_effect = math.random(2 * 59)
  end
end

local function smoulder(silo)
  local surface, box = silo.surface, silo.bounding_box
  for _ = 1, 3 do
    local smoke = surface.create_entity{name = "crash-site-explosion-smoke", position = somewhere(box)}
    smoke.time_to_live = math.random(6 * 59, 11 * 59)
    smoke.time_to_next_effect = math.random(3 * 59)
  end
end

-- What happens to a launched silo, whatever became of the trip; an unused copy goes. (From storage, every tick: a save keeps it.)
function pack.tick()
  local list = storage.lignumis_silos
  if not list then return end
  for i = #list, 1, -1 do
    local c = list[i]
    if not c.silo.valid then table.remove(list, i)
    elseif c.expires then
      if game.tick >= c.expires then c.silo.destroy() table.remove(list, i) end
    else
      local t = game.tick - c.launched
      if t == BURN then burn(c.silo)
      elseif t == SMOKE then smoulder(c.silo)
      elseif t >= DIE then c.silo.die() table.remove(list, i) end
    end
  end
end

function pack.ride(surface)
  if surface.name == "lignumis" then return ride end
end

return pack
