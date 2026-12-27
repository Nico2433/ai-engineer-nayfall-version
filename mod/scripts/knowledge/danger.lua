-- How dangerous a spot is for the engineer: enemy nests and worms (by their real attack range, so modded
-- enemies count too), roaming enemies, and where the engineer died recently. Jobs refuse "deadly" spots,
-- and the corpse is only fetched from a "safe" one unless the owner insists.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local threat = require("scripts.knowledge.threat")
local locate = require("scripts.core.where")
local calm = require("scripts.knowledge.calm")
local M = {}

-- Whether enemies are too near for what is to be done where `e` stands: `what`, a name in knowledge/calm.lua.
function M.enemies_about(e, what) return enemies.any_near(e.surface, e.force, e.position, calm[what]) end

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

-- How far an enemy nest's, worm's, turret's or demolisher's harm reaches: a worm's attack range plus a margin (read from its
-- prototype, so modded worms count), and NEST_CLEARANCE for nests and anything without a range.
local function reach(entity)
  if entity.type == "unit-spawner" then return util.NEST_CLEARANCE end
  return enemies.reach(entity, WORM_MARGIN)
end
M.reach = reach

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

-- What `assess` reads of each: once, however many points of a route are judged against it (300 nests read again at every point
-- cost tens of ms in one tick).
local function read(entity)
  local p = entity.position
  return {x = p.x, y = p.y, position = p, type = entity.type, name = entity.name, r = reach(entity)}
end

-- {level = "safe" | "risky" | "deadly", reasons = {...}} for the engineer of `force` standing at `position`.
-- `bases` (a route's, `bases_along`, already read): what to judge by, instead of searching round the spot.
-- `riding`: in a vehicle, which what can't be read on foot doesn't forbid.
function M.assess(surface, position, force, bases, riding)
  local hostile = enemies.attackers(surface, force)
  if #hostile == 0 then return {level = "safe"} end
  local level, reasons = 0, {}
  local function worse(to, why)
    level = math.max(level, LEVELS[to])
    reasons[#reasons + 1] = why
  end
  if not bases then
    bases = {}
    for _, b in ipairs(surface.find_entities_filtered{position = position, radius = SEARCH, force = hostile,
      type = enemies.DANGER_TYPES}) do if enemies.can_fire(b) then bases[#bases + 1] = read(b) end end
  end
  local px, py = position.x, position.y
  for _, enemy in ipairs(bases) do
    local dx, dy, r = enemy.x - px, enemy.y - py, enemy.r
    -- (Too far to matter, by arithmetic alone: a spawner within its reach or right by it, anything else within half again.)
    local d2 = dx * dx + dy * dy
    local far = enemy.type == "unit-spawner" and math.max(r, SPAWNER_QUIET) or r * 1.5
    local d = d2 < far * far and math.sqrt(d2)
    if not d then
    elseif enemy.type == "unit-spawner" then
      -- A spawner doesn't shoot: it is its defenders that kill. Units out round it (awake, or still coming) make its whole clearance
      -- deadly; a quiet one only the ground next to it (where they come out the moment someone is there).
      if enemy.awake == nil then enemy.awake = enemies.any_near(surface, force, enemy.position, SPAWNER_UNITS, ROAMING) end
      local awake = enemy.awake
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
  local base = level == LEVELS.deadly or nil -- (deadly by a nest or worm alone, before the roaming ones are counted)
  local roaming, kinds, unread = 0, {}, nil
  for _, enemy in ipairs(surface.find_entities_filtered{position = position, radius = ROAMING_RADIUS, force = hostile, type = ROAMING}) do
    roaming = roaming + 1
    kinds[enemy.name] = (kinds[enemy.name] or 0) + 1
    -- (One whose harm can't be read is deadly alone: `clear` won't meet it on foot, and no walk goes into it.)
    if not unread and threat.bite(enemy.prototype).unread then unread = enemy.name end
  end
  local named = {}
  for name, n in pairs(kinds) do named[#named + 1] = n .. " " .. name end
  table.sort(named)
  local what = roaming .. " enemies roaming nearby (" .. table.concat(named, ", ") .. ")"
  if unread and not riding then worse("deadly", what .. ": the harm of " .. unread .. " can't be read")
  elseif roaming >= 10 then worse("deadly", what)
  elseif roaming > 0 then worse("risky", what) end
  -- One death alone says nothing (its corpse is always where it died, and a killer still around is found
  -- above); dying there again is a trap the checks above miss.
  local deaths = recent_deaths(surface, position)
  -- (A warning, never a refusal by itself: a corpse and a tank stood at a spot where it died twice and nothing hostile was left.)
  local warnings
  if deaths >= 2 then warnings = {"the engineer died here " .. deaths .. " times in the last 30 minutes"} end
  local name = level == 2 and "deadly" or level == 1 and "risky" or "safe"
  return {level = name, base = base, reasons = #reasons > 0 and reasons or nil, warnings = warnings}
end

-- The nests, worms, turrets and demolishers within SEARCH of anywhere on the line from `from` to `to`, each once: a few wide searches along it (their
-- circles cover the band) instead of one of SEARCH tiles at every step of the route.
local function bases_along(surface, from, to, force)
  local hostile = enemies.attackers(surface, force)
  if #hostile == 0 then return {} end
  local n = math.max(1, math.ceil(util.distance(from, to) / SEARCH))
  local out, seen = {}, {}
  for i = 0, n do
    local at = {x = from.x + (to.x - from.x) * i / n, y = from.y + (to.y - from.y) * i / n}
    for _, b in ipairs(surface.find_entities_filtered{position = at, radius = math.sqrt(SEARCH ^ 2 + (SEARCH / 2) ^ 2), force = hostile,
      type = enemies.DANGER_TYPES}) do
      if not seen[b.unit_number] and enemies.can_fire(b) then
        seen[b.unit_number] = true
        out[#out + 1] = read(b)
      end
    end
  end
  return out
end

-- The worst spot on the straight line from `from` to `to` (the path walked can differ, but it goes the same way).
function M.assess_route(surface, from, to, force, riding)
  local d = util.distance(from, to)
  local steps = math.max(1, math.ceil(d / ROUTE_STEP))
  local worst = {level = "safe"}
  local bases = bases_along(surface, from, to, force)
  for i = 1, steps do
    local t = i / steps
    local at = {x = from.x + (to.x - from.x) * t, y = from.y + (to.y - from.y) * t}
    local a = M.assess(surface, at, force, bases, riding)
    if LEVELS[a.level] > LEVELS[worst.level] then
      worst = a
      worst.at = util.pos(at)
    end
  end
  return worst
end

-- The way round a worm: `path` (waypoints from the pathfinder, which knows nothing of enemies) from `from` to `to` passes within the
-- reach of a worm seen on the map, and neither end is within it: a point outside that reach, on the side the path already passes,
-- to go by. The first such worm along the path; nil: none. A worm never seen isn't known.
local DETOUR_CLEAR = 10 -- tiles beyond the reach the way goes by
local STRETCH = 32 -- waypoints of a path looked at together
function M.way_round(surface, force, path, from, to)
  local hostile = enemies.forces(force)
  if #hostile == 0 or #path < 2 then return nil end
  -- (The path in stretches, each with its box: a worm whose reach touches none of them costs a few comparisons, not every waypoint.)
  local stretches, box = {}, nil
  local left, top, right, bottom = from.x, from.y, from.x, from.y
  for i, w in ipairs(path) do
    local p = w.position
    if not box or i - box.first >= STRETCH then
      box = {first = i, last = i, left = p.x, top = p.y, right = p.x, bottom = p.y}
      stretches[#stretches + 1] = box
    else
      box.last = i
      box.left, box.top = math.min(box.left, p.x), math.min(box.top, p.y)
      box.right, box.bottom = math.max(box.right, p.x), math.max(box.bottom, p.y)
    end
    left, top, right, bottom = math.min(left, p.x), math.min(top, p.y), math.max(right, p.x), math.max(bottom, p.y)
  end
  local first, at, closest
  local guns = {"turret", "ammo-turret", "electric-turret", "fluid-turret"}
  for _, worm in ipairs(surface.find_entities_filtered{area = {{left - 64, top - 64}, {right + 64, bottom + 64}}, force = hostile, type = guns}) do
    local r, c = reach(worm), worm.position
    local seen
    if worm.type == "turret" then
      seen = util.distance(from, c) > r and util.distance(to, c) > r and locate.seen_ground(force, surface, c.x, c.y)
    else
      -- (A gun is gone round unless the start or the target is truly under it: enemies.covers, as the walk is refused.)
      local under, a, b = enemies.reach(worm, 2), util.distance(from, c), util.distance(to, c)
      seen = a > under and b > under and enemies.walk_counts(force, surface, worm)
      r = math.max(under, math.min(r, a - 1, b - 1))
    end
    if seen then
      -- (Its first waypoint inside, and the closest the path comes to it.)
      local enters, near, nearest
      for _, s in ipairs(stretches) do
        if c.x > s.left - r and c.x < s.right + r and c.y > s.top - r and c.y < s.bottom + r then
          for i = s.first, s.last do
            local p = path[i].position
            local d = util.distance(p, c)
            if d < r then
              enters = enters or i
              if not near or d < near then near, nearest = d, p end
            end
          end
        end
      end
      if enters and (not at or enters < at) then first, at, closest = worm, enters, nearest end
    end
  end
  if not first then return nil end
  local c, r = first.position, reach(first) + DETOUR_CLEAR
  -- (Across the way from the worm, to the side the path is on.)
  local dx, dy = to.x - from.x, to.y - from.y
  local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
  local ux, uy = -dy / len, dx / len
  if (closest.x - c.x) * ux + (closest.y - c.y) * uy < 0 then ux, uy = -ux, -uy end
  return {x = c.x + ux * r, y = c.y + uy * r}
end

-- A readable summary: "deadly: within reach of an enemy medium-worm-turret (20 tiles away)".
-- (The first two reasons - the nearest things were found first - and how many more: a dozen spawners are no use to read.)
local SHOWN = 2
function M.describe(a)
  local reasons
  if a.reasons then
    local shown = {}
    for i = 1, math.min(#a.reasons, SHOWN) do shown[i] = a.reasons[i] end
    reasons = table.concat(shown, "; ") .. (#a.reasons > SHOWN and ("; and " .. (#a.reasons - SHOWN) .. " more") or "")
  end
  return a.level .. (reasons and (": " .. reasons) or "") ..
    (a.warnings and ("; note: " .. table.concat(a.warnings, "; ")) or "")
end

return M
