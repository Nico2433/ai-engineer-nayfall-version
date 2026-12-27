-- Which turrets guard a place of ours and which stand out in the open (left from a fight), told from what stands today: a
-- turret guards when something of ours that works or stores is near it, or the places guarded (guard_places) say it holds one.
-- What the engineer says of turrets comes from here
-- (defense status, find, pick_up, deconstruct), so it doesn't pack the base's guards as a fight's leftovers.
local util = require("scripts.core.util")
local arms = require("scripts.knowledge.arms")
local poles = require("scripts.knowledge.poles")
local copies = require("scripts.core.copy")
local places_guarded = require("scripts.knowledge.guard_places")

local M = {}

local COVER = 15 -- tiles: a turret this near a thing of ours stands by it
local PLACE = 32 -- a place is a square of the ground this wide, with what its turrets guard
local FEW = 5 -- places said, those with the most turrets; the rest are counted
-- What a turret stands by, in the order of what names a place: machines and drills, then labs and power, then chests.
-- (Not poles, belts, pipes or walls: those run out to where nothing is.)
local POWER = copies.shallow(poles.SOURCES)
for _, t in ipairs({"lab", "boiler", "accumulator", "offshore-pump", "roboport", "radar"}) do POWER[#POWER + 1] = t end
local RANKS = {{"mining-drill", "furnace", "assembling-machine", "rocket-silo"}, POWER, {"container", "logistic-container"}}
local REACH = COVER + 8 -- a building whose middle is farther than this has no edge within COVER

local function name_of(thing)
  local ore = thing.type == "mining-drill" and thing.mining_target
  return ore and (ore.name .. " drills") or thing.name
end

-- (The turrets of one place are looked at together and the ground once for all of them: a base walled round has a thousand.)
local function cell_of(at) return math.floor(at.x / PLACE), math.floor(at.y / PLACE) end

-- `turrets` (of one surface) by their place, in the order given: {cx, cy, turrets = {{entity, x, y}}}.
local function cells_of(turrets)
  local cells, by_key = {}, {}
  for _, t in ipairs(turrets) do
    local at = t.position
    local cx, cy = cell_of(at)
    local column = by_key[cx] or {}
    by_key[cx] = column
    local cell = column[cy]
    if not cell then
      cell = {cx = cx, cy = cy, turrets = {}}
      column[cy] = cell
      cells[#cells + 1] = cell
    end
    cell.turrets[#cell.turrets + 1] = {entity = t, x = at.x, y = at.y}
  end
  return cells
end

-- What of ours stands round the turrets of a place, {entity, rank}, the ranks in order. (Where each is, is read when first
-- asked: most are never.)
local function works_round(surface, force, turrets)
  local x1, y1, x2, y2 = math.huge, math.huge, -math.huge, -math.huge
  for _, t in ipairs(turrets) do
    x1, y1, x2, y2 = math.min(x1, t.x), math.min(y1, t.y), math.max(x2, t.x), math.max(y2, t.y)
  end
  local out, area = {}, {{x1 - COVER, y1 - COVER}, {x2 + COVER, y2 + COVER}}
  for rank, types in ipairs(RANKS) do
    for _, x in ipairs(surface.find_entities_filtered{force = force, type = types, area = area}) do
      out[#out + 1] = {entity = x, rank = rank}
    end
  end
  return out
end

local function at_of(work)
  work.at = work.at or work.entity.position
  return work.at
end

-- Whether an edge of `work` is within COVER of `turret`.
local function near(work, turret)
  local d = util.distance(turret, at_of(work))
  if d <= COVER then return true end
  if d > REACH then return false end
  local box = work.box
  if not box then box = work.entity.bounding_box; work.box = box end
  local dx = turret.x - math.max(box.left_top.x, math.min(turret.x, box.right_bottom.x))
  local dy = turret.y - math.max(box.left_top.y, math.min(turret.y, box.right_bottom.y))
  return dx * dx + dy * dy <= COVER * COVER
end

-- What `turret` stands by, of the `works` round its place: one within COVER of it; nil out in the open.
local function beside(turret, works)
  for _, work in ipairs(works) do
    if near(work, turret) then return work end
  end
end

-- The spot and the name of a place whose turrets `guards` stand by some of `works`: the thing of the first rank by any of
-- them, the nearest to their middle among equals.
local function call(guards, works)
  local mx, my = 0, 0
  for _, t in ipairs(guards) do mx, my = mx + t.x, my + t.y end
  local middle = {x = mx / #guards, y = my / #guards}
  local best, best_d
  for _, work in ipairs(works) do
    if best and work.rank > best.rank then break end
    local at = at_of(work)
    local d = util.distance(at, middle)
    if not best or d < best_d or d == best_d and (at.x < best.at.x or at.x == best.at.x and at.y < best.at.y) then
      for _, t in ipairs(guards) do
        if near(work, t) then best, best_d = work, d; break end
      end
    end
  end
  if best then return best.at, name_of(best.entity) end
end

-- The turrets of one place, told apart: those that guard (and what they stand among), and those in the open.
local function look(cell, surface, force, held)
  cell.works = works_round(surface, force, cell.turrets)
  cell.guards, cell.open = {}, {}
  local last
  for _, t in ipairs(cell.turrets) do
    -- (Turrets of a line stand by the same thing: the last one found is asked first.)
    local work = last and near(last, t) and last or beside(t, cell.works)
    last = work or last
    local into = (work or held(t)) and cell.guards or cell.open
    into[#into + 1] = t
  end
  return cell
end

-- The spot turrets are said to be at: the westmost's.
local function spot(turrets)
  local best
  for _, t in ipairs(turrets) do
    if not best or t.x < best.x or t.x == best.x and t.y < best.y then best = t end
  end
  return {x = best.x, y = best.y}
end

local function turrets_of(surface, force, area)
  return surface.find_entities_filtered{force = force, type = arms.DEFENDER_TYPES, area = area}
end

local function where(p) return "(" .. math.floor(p.x) .. "," .. math.floor(p.y) .. ")" end

-- The places with the most turrets, by name ({n, cell} of a guarded one, {n, at} of turrets in the open), and the rest
-- counted. Only those said are looked over for a name.
local function list(places)
  table.sort(places, function(a, b)
    if a.n ~= b.n then return a.n > b.n end
    if a.order.x ~= b.order.x then return a.order.x < b.order.x end
    return a.order.y < b.order.y
  end)
  local out, more = {}, 0
  for i, p in ipairs(places) do
    if i <= FEW then
      local at, name = p.at, nil
      if p.cell then
        at, name = call(p.cell.guards, p.cell.works)
        at = at or spot(p.cell.guards) -- (nothing of ours by them: a place guarded whose building is gone, or not built)
      end
      out[i] = p.n .. " " .. (name and ("by the " .. name .. " at ") or "at ") .. where(at or p.order)
    else
      more = more + p.n
    end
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
    local key = surface.index .. ":" .. force.name -- (no key of the save)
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
    local held = places_guarded.holder(s.surface.index, s.force.index)
    for _, cell in ipairs(cells_of(turrets_of(s.surface, s.force))) do
      look(cell, s.surface, s.force, held)
      local g, o, x = 0, 0, 0
      for _, t in ipairs(cell.guards) do
        if mine[t.entity.unit_number] then g = g + 1 elseif s.here and arms.can_fire(t.entity) then x = x + 1 end
      end
      for _, t in ipairs(cell.open) do
        if mine[t.entity.unit_number] then o = o + 1 end
      end
      if g > 0 then guarded[#guarded + 1] = {cell = cell, order = cell.turrets[1], n = g} end
      if x > 0 then others[#others + 1] = {cell = cell, order = cell.turrets[1], n = x}; n = n + x end
      if o > 0 then
        local at = spot(cell.open)
        open[#open + 1] = {at = at, order = at, n = o}
      end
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
  -- The loaded turrets of a square that stay, read once however many places near it are asked about.
  local read = {}
  local function staying(cx, cy)
    local column = read[cx] or {}
    read[cx] = column
    local out = column[cy]
    if out then return out end
    out = {}
    for _, t in ipairs(turrets_of(surface, force, {{cx * PLACE, cy * PLACE}, {(cx + 1) * PLACE, (cy + 1) * PLACE}})) do
      if not gone[t.unit_number] then
        local at = t.position
        local x, y = cell_of(at)
        if x == cx and y == cy and not t.to_be_deconstructed() and arms.can_fire(t) then out[#out + 1] = {x = at.x, y = at.y} end
      end
    end
    column[cy] = out
    return out
  end
  local bare, said = {}, {} -- (said: the guarded places already in it)
  local held = places_guarded.holder(surface.index, force.index)
  -- Whether a loaded turret that stays covers the guarded place `p`.
  local function still_holds(p)
    local cx, cy = cell_of(p.position)
    for x = cx - 1, cx + 1 do
      for y = cy - 1, cy + 1 do
        for _, other in ipairs(staying(x, y)) do
          if util.distance(p.position, other) <= places_guarded.COVER then return true end
        end
      end
    end
    return false
  end
  for _, cell in ipairs(cells_of(turrets)) do
    -- (A place isn't bare while a loaded turret of it stands.)
    if #staying(cell.cx, cell.cy) == 0 then
      local works = works_round(surface, force, cell.turrets)
      -- Of what the taken ones stood by, what no turret from a square beside is near either.
      local uncovered = {}
      for _, t in ipairs(cell.turrets) do
        local work = beside(t, works)
        local covered = false
        for cx = cell.cx - 1, work and cell.cx + 1 or cell.cx - 2 do
          for cy = cell.cy - 1, cell.cy + 1 do
            for _, other in ipairs(staying(cx, cy)) do covered = covered or near(work, other) end
          end
        end
        if work and not covered then uncovered[#uncovered + 1] = t end
        -- (Nothing of ours by it: a guarded place it holds, its building gone or not built yet, is left bare the same.)
        local p = not work and held(t)
        if p and not said[p] and not still_holds(p) then
          said[p] = true
          bare[#bare + 1] = {at = p.position}
        end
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
