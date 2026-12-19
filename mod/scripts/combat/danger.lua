-- How dangerous a spot is for the engineer: enemy nests and worms (by their real attack range, so modded
-- enemies count too), roaming enemies, and where the engineer died recently. Jobs refuse "deadly" spots,
-- and the corpse is only fetched from a "safe" one unless the owner insists.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local M = {}

local SEARCH = 160              -- tiles around a spot searched for nests and worms
local WORM_MARGIN = 8           -- tiles kept beyond a worm's range
local ROAMING = enemies.ROAMING_TYPES
local ROAMING_RADIUS = 30
local SPAWNER_QUIET = 12        -- tiles from a spawner with no units out where its defenders still come at once
local SPAWNER_UNITS = 30        -- units this near a spawner count as its defenders being out
local DEATH_RADIUS = 20         -- deaths this close to a spot count against it
local DEATH_MEMORY = 30 * 3600  -- ticks a death is remembered (30 minutes)
local ROUTE_STEP = 8            -- tiles between the points checked along a route

local LEVELS = {safe = 0, risky = 1, deadly = 2}

-- How far an enemy nest's or worm's defenders reach: a worm's attack range plus a margin (read from its
-- prototype, so modded worms count), and NEST_CLEARANCE for nests and anything without a range.
local function reach(entity)
  if entity.type == "turret" then
    local attack = entity.prototype.attack_parameters
    if attack and attack.range then return attack.range + WORM_MARGIN end
  end
  return util.NEST_CLEARANCE
end

-- Remembered where the engineer died (`cause` is what killed it, if known).
function M.record_death(surface, position, cause)
  storage.deaths = storage.deaths or {}
  local list = storage.deaths[surface.name] or {}
  storage.deaths[surface.name] = list
  list[#list + 1] = {position = util.pos(position), tick = game.tick, cause = cause}
  while #list > 20 do table.remove(list, 1) end
end

local function recent_deaths(surface, position)
  local n = 0
  for _, d in ipairs((storage.deaths or {})[surface.name] or {}) do
    if game.tick - d.tick < DEATH_MEMORY and util.distance(d.position, position) < DEATH_RADIUS then n = n + 1 end
  end
  return n
end

-- The forces hostile to `force` (`enemies.hostile_force`, the one rule: war either way, or one that attacked), so a mod's hostile natives count as
-- vanilla's "enemy" does. Nil `force` (nobody to ask) is the vanilla enemy force. Sorted by name: one answer in every game.
local function enemy_forces(force)
  if not force then return {"enemy"} end
  local out = {}
  for name, other in pairs(game.forces) do
    if enemies.hostile_force(force, other) then out[#out + 1] = name end
  end
  table.sort(out)
  return out
end

-- {level = "safe" | "risky" | "deadly", reasons = {...}} for the engineer of `force` standing at `position`.
function M.assess(surface, position, force)
  local hostile = enemy_forces(force)
  if #hostile == 0 then return {level = "safe"} end
  local level, reasons = 0, {}
  local function worse(to, why)
    level = math.max(level, LEVELS[to])
    reasons[#reasons + 1] = why
  end
  for _, enemy in ipairs(surface.find_entities_filtered{position = position, radius = SEARCH, force = hostile,
    type = enemies.BASE_TYPES}) do
    local d, r = util.distance(enemy.position, position), reach(enemy)
    if enemy.type == "unit-spawner" then
      -- A spawner doesn't shoot: it is its defenders that kill. Units out round it (awake, or still coming) make its whole clearance
      -- deadly; a quiet one only the ground next to it (where they come out the moment someone is there).
      local awake = surface.count_entities_filtered{position = enemy.position, radius = SPAWNER_UNITS, force = hostile, type = ROAMING, limit = 1} > 0
      if d < SPAWNER_QUIET or (awake and d < r) then
        worse("deadly", "within reach of an enemy " .. enemy.name .. " (" .. math.floor(d) .. " tiles away" .. (awake and ", its units are out" or "") .. ")")
      elseif d < r then
        worse("risky", "close to a quiet enemy " .. enemy.name .. " (" .. math.floor(d) .. " tiles away, no units out)")
      end
    elseif d < r then
      worse("deadly", "within reach of an enemy " .. enemy.name .. " (" .. math.floor(d) .. " tiles away)")
    elseif d < r * 1.5 then
      worse("risky", "close to an enemy " .. enemy.name .. " (" .. math.floor(d) .. " tiles away)")
    end
  end
  local roaming, kinds = 0, {}
  for _, enemy in ipairs(surface.find_entities_filtered{position = position, radius = ROAMING_RADIUS, force = hostile, type = ROAMING}) do
    roaming = roaming + 1
    kinds[enemy.name] = (kinds[enemy.name] or 0) + 1
  end
  local named = {}
  for name, n in pairs(kinds) do named[#named + 1] = n .. " " .. name end
  table.sort(named)
  local what = roaming .. " enemies roaming nearby (" .. table.concat(named, ", ") .. ")"
  if roaming >= 10 then worse("deadly", what)
  elseif roaming > 0 then worse("risky", what) end
  -- One death alone says nothing (its corpse is always where it died, and a killer still around is found
  -- above); dying there again is a trap the checks above miss.
  local deaths = recent_deaths(surface, position)
  -- (A warning, never a refusal by itself: a corpse and a tank stood at a spot where it died twice and nothing hostile was left.)
  local warnings
  if deaths >= 2 then warnings = {"the engineer died here " .. deaths .. " times in the last 30 minutes"} end
  local name = level == 2 and "deadly" or level == 1 and "risky" or "safe"
  return {level = name, reasons = #reasons > 0 and reasons or nil, warnings = warnings}
end

-- The worst spot on the straight line from `from` to `to` (the path walked can differ, but it goes the same way).
function M.assess_route(surface, from, to, force)
  local d = util.distance(from, to)
  local steps = math.max(1, math.ceil(d / ROUTE_STEP))
  local worst = {level = "safe"}
  for i = 1, steps do
    local t = i / steps
    local at = {x = from.x + (to.x - from.x) * t, y = from.y + (to.y - from.y) * t}
    local a = M.assess(surface, at, force)
    if LEVELS[a.level] > LEVELS[worst.level] then
      worst = a
      worst.at = util.pos(at)
    end
  end
  return worst
end

-- A readable summary: "deadly: within reach of an enemy medium-worm-turret (20 tiles away)".
function M.describe(a)
  return a.level .. (a.reasons and (": " .. table.concat(a.reasons, "; ")) or "") ..
    (a.warnings and ("; note: " .. table.concat(a.warnings, "; ")) or "")
end

return M
