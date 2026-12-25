-- What a placement occupies and what in the way can be cleared: footprint, part_fits, pole_swap and clear_way (the planned parts' own entities are swapped or removed, the owner's never).

local util = require("scripts.core.util")
local ledger = require("scripts.production.parts")
local geometry = require("scripts.core.geometry")
local smelter = require("scripts.core.smelter")
local ap_core = require("scripts.auto.autopilot_core")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_claims = require("scripts.auto.autopilot_claims")
local poles = require("scripts.knowledge.poles")
local claims = require("scripts.production.claims")
local POLE = ap_core.POLE
local EAST = ap_core.EAST
local NORTH = ap_core.NORTH
local WEST = ap_core.WEST
local key_of = ap_survey.key_of
local PASSABLE = ap_layout.PASSABLE
local can_place = ap_layout.can_place
local offsets = ap_layout.offsets
local box_at = ap_claims.box_at
local wire_reach = ap_claims.wire_reach
local P = {}

local UNIT = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}

local function snap(p) return {x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5} end

-- The area an entity takes at p facing dir (0-3); collision boxes are given facing north.
local function footprint(name, p, dir)
  local b = prototypes.entity[name].collision_box
  local l, t, r, bt = b.left_top.x, b.left_top.y, b.right_bottom.x, b.right_bottom.y
  if dir == EAST or dir == WEST then l, t, r, bt = t, l, bt, r end
  return {{p.x + l, p.y + t}, {p.x + r, p.y + bt}}
end

-- Whether a part fits: placeable once trees and rocks are chopped (placing does that), with someone standing
-- there not counting (placing steps aside; the engineer often stands right where it just built). Also
-- returns what's in the way: why, and the entities.
local function part_fits(surface, force, part)
  local name = prototypes.item[part[1]].place_result.name
  if ledger.stands_at(surface, force, name, part[2], part[3]) or can_place(surface, force, name, part[2], part[3] or NORTH) then return true end
  local passable = {}
  for _, t in ipairs(PASSABLE) do passable[t] = true end
  local names, blockers = {}, {}
  for _, other in ipairs(surface.find_entities_filtered{area = footprint(name, part[2], part[3] or NORTH)}) do
    if not passable[other.type] then
      names[#names + 1] = {name = other.name, box = other.bounding_box}
      blockers[#blockers + 1] = other
    end
  end
  return false, (#names > 0 and geometry.areas(names) or "terrain") .. " in the way of a " .. name .. " at " .. serpent.line(util.pos(part[2])), blockers
end

-- What of the force takes power from the pole `old`'s own area (`reach`), whatever else powers it.
local function powered_round(surface, force, old, reach)
  local o, out = old.position, {}
  for _, x in ipairs(surface.find_entities_filtered{area = {{o.x - reach, o.y - reach}, {o.x + reach, o.y + reach}}, force = force}) do
    if x ~= old and x.prototype.electric_energy_source_prototype and x.type ~= "electric-pole" then out[#out + 1] = x end
  end
  return out
end

-- A spot for a pole of ours that's in the way, within 2 tiles of it, outside `avoid` (areas as
-- {{x1, y1}, {x2, y2}}): it still powers everything the old one did (or another pole does) and reaches
-- every pole the old one is wired to... or nil.
local function pole_swap(e, old, avoid)
  local surface, force = e.surface, e.force
  local reach, wire = poles.supply_of(POLE), wire_reach()
  local o = old.position
  local powered = powered_round(surface, force, old, reach)
  local others = {}
  for _, p in ipairs(surface.find_entities_filtered{type = "electric-pole", force = force, position = o, radius = wire + reach * 2}) do
    if p ~= old then others[#others + 1] = p end
  end
  local function inside(box, b)
    return box.left_top.x < b[2][1] and b[1][1] < box.right_bottom.x and box.left_top.y < b[2][2] and b[1][2] < box.right_bottom.y
  end
  local best, best_d
  for dx = -2, 2 do
    for dy = -2, 2 do
      local p = {x = o.x + dx, y = o.y + dy}
      local d = math.abs(dx) + math.abs(dy)
      local pbox = box_at(p, 0.5)
      local ok = d > 0 and (not best_d or d < best_d) and can_place(surface, force, POLE, p, NORTH)
      for _, a in ipairs(ok and avoid or {}) do if inside(pbox, a) then ok = false end end
      for _, x in ipairs(ok and powered or {}) do
        local covered = poles.supplies(p, reach, x.bounding_box)
        for _, q in ipairs(others) do
          if not covered and poles.supplies(q.position, reach, x.bounding_box) then covered = true end
        end
        if not covered then ok = false end
      end
      for _, q in ipairs(ok and others or {}) do
        if util.distance(q.position, o) <= wire and util.distance(q.position, p) > wire then ok = false end
      end
      if ok then best, best_d = p, d end
    end
  end
  return best
end

-- The poles that take over from `old`, to stand out of `avoid`: one near it (pole_swap), else one that powers what only the old one did and a
-- line (poles.way) from it to each pole the old one held. Nil when there's no way round.
local BYPASS_TRIES = 12
local function pole_bypass(e, old, avoid)
  local near = pole_swap(e, old, avoid)
  if near then return {near} end
  local surface, force, o = e.surface, e.force, old.position
  local reach, wire = poles.supply_of(POLE), wire_reach()
  local boxes = {}
  for i, a in ipairs(avoid) do boxes[i] = geometry.box(a[1][1], a[1][2], a[2][1], a[2][2]) end
  local alone = {}
  for _, x in ipairs(powered_round(surface, force, old, reach)) do
    if not poles.supplier(surface, force, x.bounding_box, function(p) return p ~= old end) then alone[#alone + 1] = x end
  end
  local held = {}
  for _, c in ipairs(old.get_wire_connector(defines.wire_connector_id.pole_copper, true).connections) do
    local q = c.target.owner
    if q.type == "electric-pole" then held[#held + 1] = q end
  end
  local tries = 0
  for _, d in ipairs(offsets()) do
    local p = {x = o.x + d[1], y = o.y + d[2]}
    local ok = math.abs(d[1]) <= wire and math.abs(d[2]) <= wire and claims.free(boxes, box_at(p, 0.5)) and can_place(surface, force, POLE, p, NORTH)
    for _, x in ipairs(ok and alone or {}) do ok = ok and poles.supplies(p, reach, x.bounding_box) end
    if ok then
      tries = tries + 1
      local out = {p}
      for _, q in ipairs(held) do
        local line = poles.way(e, {}, POLE, q.position, p, boxes, nil, true)
        if not line then out = nil break end
        for _, at in ipairs(line) do out[#out + 1] = at end
      end
      if out then return out end
      if tries >= BYPASS_TRIES then return nil end
    end
  end
end

-- Whether `other` is the engineer's to move out of a planned part's way (clear_way).
local KEEP = {boiler = true, generator = true, ["offshore-pump"] = true, pipe = true, ["pipe-to-ground"] = true, lab = true,
  ["assembling-machine"] = true, radar = true, ["transport-belt"] = true, ["underground-belt"] = true, splitter = true, inserter = true}
local function movable(rec, other)
  return (rec.built or {})[other.unit_number] and not other.last_user and (not KEEP[other.type] or smelter.is(other))
end

-- The building that has the spot of `part` ({item, position, direction}) and stays there, or nil. (Not who or what only passes by.)
local PASSES = {unit = true, ["spider-unit"] = true, ["segmented-unit"] = true, segment = true, car = true, ["spider-vehicle"] = true,
  ["combat-robot"] = true, ["construction-robot"] = true, ["logistic-robot"] = true}
function P.taken(rec, part)
  local _, _, blockers = part_fits(rec.entity.surface, rec.entity.force, part)
  for _, other in ipairs(blockers or {}) do
    if other.unit_number and not PASSES[other.type] and not movable(rec, other) then return other end
  end
end

-- `steps` with what is in their way moved first (clear_way), at most a steps job's 20, and whether that is all of them; or nil and what
-- stays where a part should go: the plan of step `key` is out of date and is to be made anew. Third, whether that has been done
-- REPLANS times in a row for nothing: given up for now.
local REPLANS = 3
function P.cleared(rec, steps, places, key)
  local n, s = #steps, ap_core.state(rec)
  s.replans = s.replans or {}
  for i = n, 21, -1 do steps[i] = nil end
  for _, step in ipairs(steps) do
    local other = step.action == "place" and P.taken(rec, {step.item, {x = step.x, y = step.y}, step.direction})
    if other then
      local times = (s.replans[key] or 0) + 1
      s.replans[key] = times <= REPLANS and times or nil
      return nil, "a " .. other.name .. " stands where its " .. step.item .. " goes", times > REPLANS
    end
  end
  s.replans[key] = nil
  steps = P.clear_way(rec, steps, places)
  local all = n <= 20 and #steps <= 20
  for i = #steps, 21, -1 do steps[i] = nil end
  return steps, all
end

-- Place steps with what of the engineer's is in each part's way moved first, right before that part (so
-- drills and furnaces it replaces keep working till then): picked up, and a pole only after a bypass pole
-- that keeps powering what it did (pole_swap) is up, so nothing loses power; with no spot for one it's
-- picked up anyway. What the base runs on stays (the power plant, belts, inserters, assemblers, labs, the
-- radar), as does everything the owner built: those steps fail as before.
function P.clear_way(rec, steps, places)
  local e = rec.entity
  local surface = e.surface
  -- (The plan's own parts, built already, stay.)
  local own = {}
  for _, pl in ipairs(places) do own[prototypes.item[pl[1]].place_result.name .. "@" .. key_of(pl[2].position)] = true end
  local function box_of(step)
    local name = prototypes.item[step.item].place_result.name
    return footprint(name, {x = step.x, y = step.y}, step.direction or NORTH), name
  end
  local avoid = {}
  for _, step in ipairs(steps) do
    if step.action == "place" then avoid[#avoid + 1] = box_of(step) end
  end
  local out, seen = {}, {}
  for _, step in ipairs(steps) do
    if step.action == "place" then
      -- (Whole tiles: the game snaps a part to the tile grid, so a pole planned on a tile's edge takes the
      -- tiles beside it.)
      local area, name = box_of(step)
      area = {{math.floor(area[1][1] + 0.05) + 0.05, math.floor(area[1][2] + 0.05) + 0.05},
        {math.ceil(area[2][1] - 0.05) - 0.05, math.ceil(area[2][2] - 0.05) - 0.05}}
      -- (No force filter: `invert` would turn that round too. rec.built says what's ours.)
      for _, other in ipairs(surface.find_entities_filtered{area = area, type = PASSABLE, invert = true}) do
        local id = other.unit_number
        if id and not seen[id] and movable(rec, other) and not own[other.name .. "@" .. key_of(other.position)]
          and not (other.name == name and util.distance(other.position, step) < 0.1) then
          seen[id] = true
          if other.type == "electric-pole" then
            local item = other.prototype.items_to_place_this and other.prototype.items_to_place_this[1]
            local to = pole_swap(e, other, avoid)
            if to and item then
              out[#out + 1] = {action = "place", item = item.name, x = to.x, y = to.y}
              avoid[#avoid + 1] = {{to.x - 0.5, to.y - 0.5}, {to.x + 0.5, to.y + 0.5}}
            end
          elseif other.type == "ammo-turret" then
            -- A turret goes up again nearby first (the nearest spot clear of the plan); its ammo comes back
            -- with the pickup, and the upkeep loads the new one.
            local o = other.position
            for _, d in ipairs(offsets()) do
              local to = {x = o.x + d[1], y = o.y + d[2]}
              local box = footprint(other.name, to, NORTH)
              local ok = (d[1] ~= 0 or d[2] ~= 0) and math.abs(d[1]) <= 8 and math.abs(d[2]) <= 8 and can_place(surface, e.force, other.name, to, NORTH)
              for _, a in ipairs(ok and avoid or {}) do
                if box[1][1] < a[2][1] and a[1][1] < box[2][1] and box[1][2] < a[2][2] and a[1][2] < box[2][2] then ok = false; break end
              end
              if ok then
                out[#out + 1] = {action = "place", item = other.name, x = to.x, y = to.y}
                avoid[#avoid + 1] = box
                break
              end
            end
          end
          out[#out + 1] = {action = "pick_up", x = other.position.x, y = other.position.y}
        end
      end
    end
    out[#out + 1] = step
  end
  return out
end

P.UNIT = UNIT
P.snap = snap
P.footprint = footprint
P.part_fits = part_fits
P.pole_swap = pole_swap
P.pole_bypass = pole_bypass
return P
