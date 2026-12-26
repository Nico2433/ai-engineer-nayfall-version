-- Where the engineer works from, where the base is, and who owns the engineer (reads rec and the game at call time).
--
-- Two different questions. `home`: the middle of the engineer's own work (autopilot's: its first building on this planet), that its
-- searches go round. `base`: the place a person means by "the base", found from what stands there; whoever is sent to "the base" or
-- told where it is asks that.
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")

local M = {}

-- Where the engineer's things go (home), else where it stands.
function M.home(rec)
  return (rec.auto and rec.auto.home) or rec.entity.position
end

-- Home, else (a fight or a walk back: the engineer moves) the force's spawn position.
function M.home_or_spawn(rec)
  local e = rec.entity
  return (rec.auto and rec.auto.home) or e.force.get_spawn_position(e.surface)
end

-- What makes a base, and what does when a force has none of that yet (a base just begun).
local MAKERS = {"assembling-machine", "furnace", "lab", "rocket-silo"}
local EARLY = {"mining-drill", "boiler", "generator", "container", "logistic-container"}
-- Buildings in cells this wide that touch are one base.
local CELL = 64
-- This many make a base of their own where there are bigger ones (less is a lone furnace at an outpost), and one player's part in it.
local OWN = 4
-- How old a reading may be: for someone who asks to go there, and for the look around that says how far it is.
M.FRESH, M.KEPT = 600, 5 * 3600

-- Who placed it, as a player index, or nil (the engineer's own buildings too). (A function of its own: a headless game has no player.)
function M.builder(entity)
  local user = entity.last_user
  return user and user.index or nil
end

local function standing(surface, force, types)
  local out = {}
  for _, e in ipairs(surface.find_entities_filtered{force = force, type = types}) do
    if not e.name:find("^crash%-site") then out[#out + 1] = e end
  end
  return out
end

-- The groups of `force`'s buildings on `surface`: {x, y (a building near the middle), left, top, right, bottom, n, by = {[player index] = how many}}.
local function read(surface, force)
  local found = standing(surface, force, MAKERS)
  if #found == 0 then found = standing(surface, force, EARLY) end
  local cells = {}
  for _, e in ipairs(found) do
    local p = e.position
    sorted.push(cells, math.floor(p.x / CELL) .. "," .. math.floor(p.y / CELL), {x = p.x, y = p.y, by = M.builder(e)})
  end
  local out, seen = {}, {}
  for _, first in ipairs(sorted.keys(cells)) do
    if not seen[first] then
      seen[first] = true
      local open, all = {first}, {}
      while #open > 0 do
        local key = table.remove(open)
        for _, b in ipairs(cells[key]) do all[#all + 1] = b end
        local cx, cy = key:match("^(.-),(.*)$")
        for dx = -1, 1 do
          for dy = -1, 1 do
            local near = (cx + dx) .. "," .. (cy + dy)
            if cells[near] and not seen[near] then
              seen[near] = true
              open[#open + 1] = near
            end
          end
        end
      end
      local g = {n = #all, by = {}, left = all[1].x, top = all[1].y, right = all[1].x, bottom = all[1].y}
      local sx, sy = 0, 0
      for _, b in ipairs(all) do
        sx, sy = sx + b.x, sy + b.y
        g.left, g.top = math.min(g.left, b.x), math.min(g.top, b.y)
        g.right, g.bottom = math.max(g.right, b.x), math.max(g.bottom, b.y)
        if b.by then g.by[b.by] = (g.by[b.by] or 0) + 1 end
      end
      local middle = geometry.nearest(all, {x = sx / #all, y = sy / #all})
      g.x, g.y = middle.x, middle.y
      out[#out + 1] = g
    end
  end
  return out
end

local function groups(surface, force, age)
  storage.bases = storage.bases or {}
  local key = surface.index .. "|" .. force.index
  local kept = storage.bases[key]
  -- (Nothing found is not kept: a base just begun is one at once.)
  if not (kept and kept.list[1] and game.tick - kept.tick <= age) then
    kept = {tick = game.tick, list = read(surface, force)}
    storage.bases[key] = kept
  end
  return kept.list
end

local function filter(list, keep)
  local out = {}
  for _, g in ipairs(list) do if keep(g) then out[#out + 1] = g end end
  return out
end

local function holds(g, p)
  return p.x >= g.left - CELL and p.x <= g.right + CELL and p.y >= g.top - CELL and p.y <= g.bottom + CELL
end

-- Where the base is on the engineer's surface, as `asker` (a player, or nil) means it: the nearest of the bases they built; with
-- none of their own, the one the engineer works from; else the nearest of its force's. {x, y, left, top, right, bottom, which (in
-- words)}, or nil with nothing built here. `age`: how old a reading will do (M.FRESH).
function M.base(rec, asker, age)
  local e = rec.entity
  local all = groups(e.surface, e.force, age or M.FRESH)
  local real = filter(all, function(g) return g.n >= OWN end)
  if #real == 0 then real = all end
  local index = asker and asker.index
  local theirs = index and filter(all, function(g) return (g.by[index] or 0) >= OWN end) or {}
  if #theirs == 0 and index then theirs = filter(real, function(g) return (g.by[index] or 0) * 2 > g.n end) end
  local found, which
  if #theirs > 0 then
    found = geometry.nearest(theirs, e.position)
    which = (index == rec.owner and "the base your owner built" or "the base " .. asker.name .. " built") ..
      (#theirs > 1 and " (the nearest of " .. #theirs .. ")" or "")
  else
    local home = rec.auto and rec.auto.home
    found = home and filter(real, function(g) return holds(g, home) end)[1]
    which = "the base you work from"
    if not found then
      found = geometry.nearest(real, e.position)
      which = #real > 1 and "the nearest of your force's " .. #real .. " bases" or "your force's base"
    end
  end
  if not found then return nil end
  return {x = found.x, y = found.y, left = found.left, top = found.top, right = found.right, bottom = found.bottom, which = which}
end

-- The player at index `index` (an owner index; 0 is "no player": test engineers), or nil.
function M.player_of(index)
  return index > 0 and game.get_player(index) or nil
end

-- The owner of engineer `rec` as a player, or nil (a test engineer has none; so does a missing record).
function M.owner_player(rec)
  return rec and rec.owner > 0 and game.get_player(rec.owner) or nil
end

-- Whether the engineer is away from any planet's ground: in a cargo pod, or on a space platform. Jobs of the build order, goals, the task queue,
-- corpse trips, upkeep and the tools that work on the ground wait until it is back on a planet (crew/ship.lua keeps `rec.travel`).
function M.aboard(rec)
  if rec.travel then return true end
  local e = rec.entity
  return e ~= nil and e.valid and e.surface.platform ~= nil
end

-- Whether `force` has the ground at (x, y) on its map: the chunk charted, or asked to be charted a moment ago (a headless game
-- with nobody connected never finishes the second: the same ground).
function M.seen_ground(force, surface, x, y)
  local c = {math.floor(x / 32), math.floor(y / 32)}
  return force.is_chunk_charted(surface, c) or force.is_chunk_requested_for_charting(surface, c)
end

return M
