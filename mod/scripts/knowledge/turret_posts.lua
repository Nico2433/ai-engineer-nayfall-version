-- Which turrets guard a place of ours and which stand out in the open (left from a fight), told from what stands today: a
-- turret guards when something of ours that works or stores is near it. What the engineer says of turrets comes from here
-- (defense status, find, pick_up, deconstruct), so it doesn't pack the base's guards as a fight's leftovers.
local arms = require("scripts.knowledge.arms")
local poles = require("scripts.knowledge.poles")
local copies = require("scripts.core.copy")

local M = {}

local COVER = 15 -- tiles: a turret this near a thing of ours stands by it
local PLACE = 32 -- a place is a square of the ground this wide, with what its turrets guard
local FEW = 5 -- places said, those with the most turrets; the rest are counted
-- (Not poles, belts, pipes or walls: those run out to where nothing is.)
local WORKS = copies.shallow(poles.SOURCES)
for _, t in ipairs({"mining-drill", "furnace", "assembling-machine", "lab", "boiler", "accumulator", "offshore-pump",
    "rocket-silo", "roboport", "radar", "container", "logistic-container"}) do
  WORKS[#WORKS + 1] = t
end

local function name_of(thing)
  local ore = thing.type == "mining-drill" and thing.mining_target
  return ore and (ore.name .. " drills") or thing.name
end

-- What names a place: what matters most there, machines and drills before labs and power, before chests. (Poles and pipes
-- are no part of one.)
local RANK = {["mining-drill"] = 1, furnace = 1, ["assembling-machine"] = 1, ["rocket-silo"] = 1, container = 3,
  ["logistic-container"] = 3}

-- (The turrets of one place are looked at together and the ground once for all of them: a base walled round has a thousand.)
local function cell_of(at) return math.floor(at.x / PLACE), math.floor(at.y / PLACE) end

-- `turrets` (of one surface) by their place, in the order given: {cx, cy, turrets = {{entity, x, y}}}.
local function cells_of(turrets)
  local cells, by_key = {}, {}
  for _, t in ipairs(turrets) do
    local at = t.position
    local cx, cy = cell_of(at)
    local key = cx * 100000 + cy
    local cell = by_key[key]
    if not cell then
      cell = {cx = cx, cy = cy, turrets = {}}
      by_key[key] = cell
      cells[#cells + 1] = cell
    end
    cell.turrets[#cell.turrets + 1] = {entity = t, x = at.x, y = at.y}
  end
  return cells
end

-- What of ours stands round the turrets of a place: {entity, x, y, its box, rank}.
local function works_round(surface, force, turrets)
  local x1, y1, x2, y2 = math.huge, math.huge, -math.huge, -math.huge
  for _, t in ipairs(turrets) do
    x1, y1, x2, y2 = math.min(x1, t.x), math.min(y1, t.y), math.max(x2, t.x), math.max(y2, t.y)
  end
  local out = {}
  for _, x in ipairs(surface.find_entities_filtered{force = force, type = WORKS,
      area = {{x1 - COVER, y1 - COVER}, {x2 + COVER, y2 + COVER}}}) do
    local at, box = x.position, x.bounding_box
    out[#out + 1] = {entity = x, x = at.x, y = at.y, left = box.left_top.x, top = box.left_top.y,
      right = box.right_bottom.x, bottom = box.right_bottom.y, rank = RANK[x.type] or 2}
  end
  return out
end

local function near(work, turret)
  local dx = turret.x - math.max(work.left, math.min(turret.x, work.right))
  local dy = turret.y - math.max(work.top, math.min(turret.y, work.bottom))
  return dx * dx + dy * dy <= COVER * COVER
end

-- What `turret` stands by, of the `works` round its place: one within COVER of it; nil out in the open.
local function beside(turret, works)
  for _, work in ipairs(works) do
    if near(work, turret) then return work end
  end
end

-- The name and the spot of a place whose turrets `guards` stand by some of `works`: the thing of the highest rank by any
-- of them, the nearest to their middle among equals.
local function call(guards, works)
  local mx, my = 0, 0
  for _, t in ipairs(guards) do mx, my = mx + t.x, my + t.y end
  mx, my = mx / #guards, my / #guards
  local best, best_d
  for _, work in ipairs(works) do
    local d = (work.x - mx) ^ 2 + (work.y - my) ^ 2
    if not best or work.rank < best.rank or work.rank == best.rank and (d < best_d or d == best_d and (work.x < best.x or work.x == best.x and work.y < best.y)) then
      for _, t in ipairs(guards) do
        if near(work, t) then best, best_d = work, d; break end
      end
    end
  end
  if best then return {x = best.x, y = best.y}, name_of(best.entity) end
end

-- The turrets of one place, told apart: those that guard (and the place's spot and name), and those in the open (and the
-- spot they are at, the westmost).
local function look(cell, surface, force)
  local works = works_round(surface, force, cell.turrets)
  cell.guards, cell.open = {}, {}
  for _, t in ipairs(cell.turrets) do
    if beside(t, works) then cell.guards[#cell.guards + 1] = t
    else
      cell.open[#cell.open + 1] = t
      local first = cell.spot
      if not first or t.x < first.x or t.x == first.x and t.y < first.y then cell.spot = {x = t.x, y = t.y} end
    end
  end
  if #cell.guards > 0 then cell.at, cell.name = call(cell.guards, works) end
  return cell
end

local function turrets_of(surface, force, area)
  return surface.find_entities_filtered{force = force, type = arms.DEFENDER_TYPES, area = area}
end

local function where(p) return "(" .. math.floor(p.x) .. "," .. math.floor(p.y) .. ")" end

local function one(p) return (p.name and ("by the " .. p.name .. " at ") or "at ") .. where(p.at) end

-- The places with the most turrets, by name, and the rest counted.
local function list(places)
  table.sort(places, function(a, b)
    if a.n ~= b.n then return a.n > b.n end
    if a.at.x ~= b.at.x then return a.at.x < b.at.x end
    return a.at.y < b.at.y
  end)
  local out, more = {}, 0
  for i, p in ipairs(places) do
    if i <= FEW then out[i] = p.n .. " " .. one(p) else more = more + p.n end
  end
  local text = table.concat(out, ", ")
  if more > 0 then text = text .. ", and " .. more .. " more at " .. (#places - FEW) .. " other places" end
  return text
end

-- The words for `turrets` (the asker's own), {guarding, in_the_open}, and for the rest of the force's where `asker`
-- (the engineer's entity) is, {others}; each nil when there are none.
function M.words(turrets, asker)
  local mine, surfaces, order = {}, {}, {}
  local function survey(surface, force)
    local key = surface.index .. ":" .. force.name
    if not surfaces[key] then
      surfaces[key] = {surface = surface, force = force, here = surface == asker.surface and force == asker.force}
      order[#order + 1] = surfaces[key]
    end
  end
  survey(asker.surface, asker.force)
  for _, t in ipairs(turrets) do
    if t.valid then
      mine[t.unit_number] = true
      survey(t.surface, t.force)
    end
  end
  local guarded, open, others, n = {}, {}, {}, 0
  for _, s in ipairs(order) do
    for _, cell in ipairs(cells_of(turrets_of(s.surface, s.force))) do
      look(cell, s.surface, s.force)
      local g, o, x = 0, 0, 0
      for _, t in ipairs(cell.guards) do
        if mine[t.entity.unit_number] then g = g + 1 elseif s.here and arms.can_fire(t.entity) then x = x + 1 end
      end
      for _, t in ipairs(cell.open) do
        if mine[t.entity.unit_number] then o = o + 1 end
      end
      if g > 0 then guarded[#guarded + 1] = {at = cell.at, name = cell.name, n = g} end
      if x > 0 then others[#others + 1] = {at = cell.at, name = cell.name, n = x}; n = n + x end
      if o > 0 then open[#open + 1] = {at = cell.spot, n = o} end
    end
  end
  return {
    guarding = #guarded > 0 and ("guarding the base: " .. list(guarded)) or nil,
    in_the_open = #open > 0 and ("by nothing of ours (put down for fights): " .. list(open)) or nil,
    others = n > 0 and (n .. " more, not mine: " .. list(others)) or nil,
  }
end

-- The places left without a turret once those of `going` (of one surface) are taken, with what is marked for
-- deconstruction; nil when none. Only the places of those going are looked at.
function M.left_bare(going)
  local gone, turrets = {}, {}
  for _, t in ipairs(going) do
    if arms.DEFENDER_SET[t.type] then -- (a tree, a rock and what lies on the ground are among what is taken)
      gone[t.unit_number] = true
      turrets[#turrets + 1] = t
    end
  end
  if #turrets == 0 then return nil end
  local surface, force = turrets[1].surface, turrets[1].force
  local function stays(t) return not (gone[t.unit_number] or t.to_be_deconstructed()) and arms.can_fire(t) end
  local bare = {}
  for _, cell in ipairs(cells_of(turrets)) do
    local x, y = cell.cx * PLACE, cell.cy * PLACE
    local held = false
    -- (A place isn't bare while a loaded turret of it stands.)
    for _, t in ipairs(turrets_of(surface, force, {{x, y}, {x + PLACE, y + PLACE}})) do
      local cx, cy = cell_of(t.position)
      if cx == cell.cx and cy == cell.cy and stays(t) then held = true; break end
    end
    if not held then
      local works = works_round(surface, force, cell.turrets)
      local beyond = turrets_of(surface, force, {{x - 2 * COVER, y - 2 * COVER}, {x + PLACE + 2 * COVER, y + PLACE + 2 * COVER}})
      local standing = {}
      for _, t in ipairs(beyond) do
        if stays(t) then
          local at = t.position
          standing[#standing + 1] = {x = at.x, y = at.y}
        end
      end
      -- Of what the taken ones stood by, what no turret from outside the place is near either.
      local uncovered = {}
      for _, t in ipairs(cell.turrets) do
        local work = beside(t, works)
        local covered = false
        for _, other in ipairs(work and standing or {}) do covered = covered or near(work, other) end
        if work and not covered then uncovered[#uncovered + 1] = t end
      end
      if #uncovered > 0 then
        local at, name = call(uncovered, works)
        bare[#bare + 1] = {at = at, name = name}
      end
    end
  end
  if #bare == 0 then return nil end
  local out = {}
  for i = 1, math.min(#bare, FEW) do out[i] = "the " .. (bare[i].name or "guarded spot") .. " at " .. where(bare[i].at) end
  if #bare > FEW then out[#out + 1] = (#bare - FEW) .. " more places" end
  return "no turret left guarding " .. table.concat(out, ", ") .. " (done as asked: tell your owner)"
end

return M
