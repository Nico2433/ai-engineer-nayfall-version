-- Which electric pole for a use, from prototype facts and what's at hand, never by name: the one owner of that choice.
-- A pole's facts are {name, item, w, h, supply (half the side of the square it powers, 0 for none), wire}, the shape
-- the bus blocks' placer takes too. `choose` and the counts are pure; `facts`, `cost` and `usable` read prototypes and
-- the force.
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local M = {}

-- What one more pole to carry, place and wire is worth, in units of material: what makes a few dear poles beat a long
-- row of cheap ones on a long way, and not on a short one. (To be measured.)
M.PLACE_WORTH = 30

-- Wire kept short of its limit, as the planners have it (a pole's spot is a tile or so off the straight line).
M.SLACK = 0.5

-- {name, item, w, h, supply, wire} of an electric-pole prototype at `quality`. `supply`: half the side of the square it
-- powers, 0 when it powers none.
function M.facts(proto, quality)
  local placer = proto.items_to_place_this and proto.items_to_place_this[1]
  return {name = proto.name, item = placer and placer.name, w = proto.tile_width, h = proto.tile_height,
    supply = proto.get_supply_area_distance(quality), wire = proto.get_max_wire_distance(quality)}
end

-- How far apart two poles may stand and still be wired: the shorter wire of the two.
function M.wire(a, b) return math.min(a.wire, b.wire) end

-- Poles of `p` needed between two ends `distance` apart whose own wires reach `from` and `to`.
function M.line_count(p, distance, from, to)
  if distance <= math.min(from, to) - M.SLACK then return 0 end
  local a, b = math.min(p.wire, from) - M.SLACK, math.min(p.wire, to) - M.SLACK
  return math.max(1, math.ceil((distance - a - b) / (p.wire - M.SLACK)) + 1)
end

-- Poles of `p` needed to power a `w` x `h` rectangle: a grid, as far apart as both its supply and its wire allow.
function M.cover_count(p, w, h)
  local step = math.min(2 * p.supply, math.floor(p.wire))
  return math.ceil(w / step) * math.ceil(h / step)
end

-- The best of `list` for one use, or nil. Each entry is facts plus `ready` (held, or craftable now from what's at
-- hand), `makeable` (can be had at all) and `cost` (material units for one). One whose whole count is ready beats one
-- that has to be waited for; then `rank`'s figures, smaller first, and the name.
local function best(list, fits, count, rank)
  local found, key
  for _, p in ipairs(list) do
    if fits(p) then
      local n = count(p)
      local ready = (p.ready or 0) >= n
      if ready or p.makeable then
        local k = rank(p, n)
        table.insert(k, 1, ready and 0 or 1)
        k[#k + 1] = p.name
        local better = not key
        if key then
          for i = 1, #k do
            if k[i] ~= key[i] then better = k[i] < key[i] break end
          end
        end
        if better then found, key = p, k end
      end
    end
  end
  return found
end

-- Powering a rectangle: fewest poles, their footprint counted; the cheaper of equals.
local function by_cover(p, n) return {n * p.w * p.h, n, n * (p.cost or 0)} end
-- A long way: fewest poles, their cost counted.
local function by_line(p, n) return {n * (M.PLACE_WORTH + (p.cost or 0)), n} end

-- use = "cover": need {w, h (the rectangle), max_w, max_h, min_supply (what the layout was drawn for)}.
-- use = "line": need {distance, from, to (the wire reach of what stands at each end)}.
-- use = "outpost": both, the line ending at the chosen cover pole.
-- Returns {cover = facts?, line = facts?}, or nil and why. With one pole on the list, that pole.
function M.choose(list, use, need)
  local out = {}
  if use == "cover" or use == "outpost" then
    out.cover = best(list, function(p)
      return p.supply > 0 and p.supply >= (need.min_supply or 0) and p.w <= (need.max_w or math.huge) and p.h <= (need.max_h or math.huge)
    end, function(p) return M.cover_count(p, need.w, need.h) end, by_cover)
    if not out.cover then return nil, "no electric pole to hand can power it" end
  end
  if use == "line" or use == "outpost" then
    local to = out.cover and out.cover.wire or need.to
    out.line = best(list, function() return true end, function(p) return M.line_count(p, need.distance, need.from, to) end, by_line)
    if not out.line then return nil, "no electric pole to hand for the way there" end
  end
  return out
end

-- The recipes that make each item, by name (built once per load from prototypes only).
local MADE_BY
local function made_by(item)
  if not MADE_BY then
    MADE_BY = {}
    for _, name in ipairs(sorted.keys(prototypes.recipe)) do
      local r = prototypes.recipe[name]
      if not r.hidden then
        for _, p in ipairs(r.products) do
          if p.type == "item" then
            local list = MADE_BY[p.name] or {}
            list[#list + 1] = name
            MADE_BY[p.name] = list
          end
        end
      end
    end
  end
  return MADE_BY[item] or {}
end

-- Material units in one `item`: what its first recipe takes, ingredient by ingredient down to what nothing makes (a
-- ring of recipes, or one deeper than six, counts as one unit). Only for ranking poles against each other.
function M.cost(item, seen, depth)
  seen, depth = seen or {}, depth or 0
  local name = made_by(item)[1]
  if not name or seen[item] or depth >= 6 then return 1 end
  seen[item] = true
  local r, total = prototypes.recipe[name], 0
  for _, i in ipairs(r.ingredients) do
    total = total + i.amount * (i.type == "item" and M.cost(i.name, seen, depth + 1) or 0.1)
  end
  seen[item] = nil
  return total / math.max(handcraft.makes(r, item), 1)
end

-- The poles engineer body `e` can use now, by name order: held, or of a recipe its force has enabled. `obtainable(item)`
-- (optional) says whether that recipe's materials can be had at all here.
function M.usable(e, obtainable)
  local out = {}
  local protos = prototypes.get_entity_filtered{{filter = "type", type = "electric-pole"}}
  for _, name in ipairs(sorted.keys(protos)) do
    local proto = protos[name]
    local f = not proto.hidden and M.facts(proto, "normal")
    if f and f.item and not prototypes.item[f.item].hidden then
      local held, craftable, recipe = e.get_item_count(f.item), 0, nil
      for _, made in ipairs(made_by(f.item)) do
        local r = e.force.recipes[made]
        if r and r.enabled then
          recipe = recipe or r
          craftable = math.max(craftable, handcraft.count(e, made) * handcraft.makes(r, f.item))
        end
      end
      if held > 0 or recipe then
        f.ready = held + craftable
        f.makeable = recipe ~= nil and (not obtainable or obtainable(f.item))
        f.cost = M.cost(f.item)
        out[#out + 1] = f
      end
    end
  end
  return out
end

return M
