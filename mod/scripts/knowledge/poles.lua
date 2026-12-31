-- Which electric pole for a use, from prototype facts and what's at hand, never by name: the one owner of that choice.
-- A pole's facts are {name, item, w, h, supply (half the side of the square it powers, 0 for none), wire}, the shape
-- the bus blocks' placer takes too. `choose` and the counts are pure; `facts`, `cost` and `usable` read prototypes and
-- the force.
local core_proto = require("scripts.core.proto")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local copies = require("scripts.core.copy")
local M = {}
local box, overlaps = geometry.box, geometry.overlaps

-- What one more pole to carry, place and wire is worth, in units of material: what makes a few dear poles beat a long
-- row of cheap ones on a long way, and not on a short one. Worked out for ways of 20, 60, 150 and 300 tiles, every value
-- from 10 to 100: with the game's own poles (costs: small 1, medium 13, big 31, substation about 80) the pick is the
-- same from 17 up; with a cheap mod pole of 24 wire reach and no supply added (cost up to 10) it is the same from 17 to
-- 66. This is the middle of that.
M.PLACE_WORTH = 40

-- Wire kept short of its limit, as the planners have it (a pole's spot is a tile or so off the straight line).
M.SLACK = 0.5

-- {name, item, w, h, supply, wire} of an electric-pole prototype at `quality`. `supply`: half the side of the square it
-- powers, 0 when it powers none.
function M.facts(proto, quality)
  local placer = proto.items_to_place_this and proto.items_to_place_this[1]
  return {name = proto.name, item = placer and placer.name, w = proto.tile_width, h = proto.tile_height,
    supply = M.supply_of(proto.name, quality), wire = M.wire_of(proto.name, quality)}
end

-- Whether a pole at `at` supplying `supply` tiles each way powers what takes `box`: its square has to overlap it (touching
-- is not enough). The one test of "does this pole supply that".
-- (No table is made: a block's pole search asks this for every tile.)
function M.supplies(at, supply, box)
  local lt, rb = box.left_top, box.right_bottom
  return lt.x < at.x + supply and rb.x > at.x - supply and lt.y < at.y + supply and rb.y > at.y - supply
end

-- The widest supply any pole has at any quality (from prototypes only): how far round a box to look for its supplier.
local WIDEST
local function widest()
  if not WIDEST then
    WIDEST = 0
    for _, proto in pairs(prototypes.get_entity_filtered{{filter = "type", type = "electric-pole"}}) do
      for quality in pairs(prototypes.quality) do WIDEST = math.max(WIDEST, M.supply_of(proto.name, quality)) end
    end
  end
  return WIDEST
end

-- A standing pole of `force` that supplies `box`, or nil. `good(pole)`, optional: only one it says yes to (`fed`).
function M.supplier(surface, force, box, good)
  local by = widest()
  local round = geometry.box(box.left_top.x - by, box.left_top.y - by, box.right_bottom.x + by, box.right_bottom.y + by)
  for _, pole in ipairs(surface.find_entities_filtered{type = "electric-pole", force = force, area = round}) do
    if M.supplies(pole.position, M.supply_of(pole.name, pole.quality), box)
        and (not good or good(pole)) then return pole end
  end
end

-- A test of whether one of `sources` (power sources) feeds a pole's network.
function M.fed(sources)
  local nets = {}
  for _, source in ipairs(sources) do
    local id = source.electric_network_id
    if id then nets[id] = true end
  end
  return function(pole)
    local id = pole.electric_network_id
    return id ~= nil and nets[id] == true
  end
end

-- `force`'s poles that `where` (find_entities_filtered's area, or position and radius) finds on a fed network (network_fed).
function M.powered(surface, force, where)
  local query = {type = "electric-pole", force = force}
  for k, v in pairs(where) do query[k] = v end
  local known, out = {}, {}
  for _, pole in ipairs(surface.find_entities_filtered(query)) do
    if M.network_fed(pole, known) then out[#out + 1] = pole end
  end
  return out
end

-- A pole's reaches by name: how far its wire goes, and half the side of the square it powers.
M.wire_of, M.supply_of = core_proto.wire_of, core_proto.supply_of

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
-- Returns {cover = facts?, line = facts?}, or nil: no pole to hand does it. With one pole on the list, that pole.
function M.choose(list, use, need)
  local out = {}
  if use == "cover" or use == "outpost" then
    out.cover = best(list, function(p)
      return p.supply > 0 and p.supply >= (need.min_supply or 0) and p.w <= (need.max_w or math.huge) and p.h <= (need.max_h or math.huge)
    end, function(p) return M.cover_count(p, need.w, need.h) end, by_cover)
    if not out.cover then return nil end
  end
  if use == "line" or use == "outpost" then
    local to = out.cover and out.cover.wire or need.to
    out.line = best(list, function() return true end, function(p) return M.line_count(p, need.distance, need.from, to) end, by_line)
    if not out.line then return nil end
  end
  return out
end

-- Material units in one `item`: what its first recipe takes, ingredient by ingredient down to what nothing makes (a
-- ring of recipes, or one deeper than six, counts as one unit). Only for ranking poles against each other.
local COSTS = {} -- (by item, from prototypes only)

function M.cost(item, seen, depth)
  if not seen and COSTS[item] then return COSTS[item] end
  local outer = not seen
  seen, depth = seen or {}, depth or 0
  local name = core_proto.recipes_making(item)[1]
  if not name or seen[item] or depth >= 6 then return 1 end
  seen[item] = true
  local r, total = prototypes.recipe[name], 0
  for _, i in ipairs(r.ingredients) do
    total = total + i.amount * (i.type == "item" and M.cost(i.name, seen, depth + 1) or 0.1)
  end
  seen[item] = nil
  local cost = total / math.max(handcraft.makes(r, item), 1)
  if outer then COSTS[item] = cost end
  return cost
end

-- The pole prototypes a player could place, by name order, as facts (built once per load from prototypes only).
local KINDS
local function kinds()
  if not KINDS then
    KINDS = {}
    local protos = prototypes.get_entity_filtered{{filter = "type", type = "electric-pole"}}
    for _, name in ipairs(sorted.keys(protos)) do
      local proto = protos[name]
      local f = not proto.hidden and M.facts(proto, "normal")
      if f and f.item and not prototypes.item[f.item].hidden then KINDS[#KINDS + 1] = f end
    end
  end
  return KINDS
end

-- Whether force `force` can make more than one kind of pole.
function M.a_choice(force)
  local n = 0
  for _, kind in ipairs(kinds()) do
    for _, made in ipairs(core_proto.recipes_making(kind.item)) do
      local r = force.recipes[made]
      if r and r.enabled then n = n + 1 break end
    end
  end
  return n > 1
end

-- The poles engineer body `e` can use now, by name order: held, to be fetched, or of a recipe its force has enabled.
-- `rec` (its engineer's record, optional) counts those a build would fetch from chests (M.stock, set by the autopilot).
function M.usable(e, rec)
  local out = {}
  local stock = rec and M.stock and M.stock(rec)
  for _, kind in ipairs(kinds()) do
    local held, craftable, recipe = e.get_item_count(kind.item), 0, nil
    for _, made in ipairs(core_proto.recipes_making(kind.item)) do
      local r = e.force.recipes[made]
      if r and r.enabled then
        recipe = recipe or r
        craftable = math.max(craftable, handcraft.count(e, made) * handcraft.makes(r, kind.item))
      end
    end
    local fetched = stock and stock(kind.item) or 0
    if held > 0 or fetched > 0 or recipe then
      local f = copies.shallow(kind)
      f.ready = held + fetched + craftable
      f.makeable = recipe ~= nil
      f.cost = M.cost(f.item)
      out[#out + 1] = f
    end
  end
  return out
end

-- What makes electricity: the one list. A pole is on a powered network when one of these is on it.
M.SOURCES = {"generator", "burner-generator", "solar-panel", "electric-energy-interface", "fusion-generator", "lightning-attractor"}
local SOURCE_REACH, POLE_REACH = 256, 200

-- The find filter of `force`'s power sources within 256 tiles of `near`.
function M.source_filter(force, near) return {position = near, radius = SOURCE_REACH, force = force, type = M.SOURCES} end

-- Whether a pole's network offers power now (an engine with steam, panels by day), by the flow of the last update. What an
-- accumulator or an energy interface gives is "tertiary" and isn't counted: those are found by looking.
local function offers(pole)
  local sub = pole.electric_network
  if not sub then return false end
  local flow = sub.parent_network.flow_last_tick
  return flow.solar_output + flow.primary_output + flow.secondary_output > 0
end

local LOOK = 600 -- ticks the look over a whole surface for its sources is kept

-- Whether a source anywhere on `surface` is on the network `id`: one search of the surface for every asker, kept LOOK ticks as
-- one source of each network (a network joined to another is still known by its source).
local function anywhere(surface, id)
  storage.sources = storage.sources or {}
  local kept = storage.sources[surface.index]
  if not kept or game.tick - kept.at >= LOOK then
    kept = {at = game.tick, list = {}}
    storage.sources[surface.index] = kept
    local seen = {}
    for _, source in ipairs(surface.find_entities_filtered{type = M.SOURCES}) do
      local net = source.electric_network_id
      if net and not seen[net] then
        seen[net] = true
        kept.list[#kept.list + 1] = source
      end
    end
  end
  for _, source in ipairs(kept.list) do
    if source.valid and source.electric_network_id == id then return true end
  end
  return false
end

-- Whether the network of `pole` is fed, the one answer for every asker: a power source is on it, anyone's, however far off.
-- `known`: a plain table of the asker's ({} at first) for the poles of one question; with `known.near` set, the sources near
-- are in it already.
function M.network_fed(pole, known)
  local id = pole.electric_network_id
  if not id then return false end
  if known[id] == nil then
    local fed = offers(pole)
    if not fed and not known.near then
      known.near = true
      for _, source in ipairs(pole.surface.find_entities_filtered{type = M.SOURCES, position = pole.position, radius = SOURCE_REACH}) do
        local net = source.electric_network_id
        if net then known[net] = true end
      end
    end
    known[id] = fed or known[id] or anywhere(pole.surface, id)
  end
  return known[id]
end

-- Whether a pole of `force` within 200 of `near` is on a fed network.
function M.fed_near(surface, force, near)
  local known = {}
  for _, pole in ipairs(surface.find_entities_filtered{type = "electric-pole", force = force, position = near, radius = POLE_REACH}) do
    if M.network_fed(pole, known) then return true end
  end
  return false
end

-- The order poles are tried in: nearest first, ties by x, y, unit number. a, b: {d, x, y, un}.
local function before(a, b)
  if a.d ~= b.d then return a.d < b.d end
  if a.x ~= b.x then return a.x < b.x end
  if a.y ~= b.y then return a.y < b.y end
  return a.un < b.un
end

-- The poles on a fed network within 200 of `near`, a slice a call, its state a plain table `holder[field]` (kept by the
-- caller, so a save goes on from it): the networks of the sources near first (within 256, read in 16 squares), then the poles
-- in 16 squares, the `keep` nearest (all when nil). Returns false while it goes on, then {pole, d, x, y, un} nearest first.
-- (No filter finds "poles of a powered network": each pole's network is asked, so the area is read in parts. A circle, as
-- every other "within 256 tiles" here: the squares are only how it's sliced.)
function M.network_step(e, holder, field, near, keep)
  local N = holder[field]
  if not N then
    holder[field] = {nets = {near = true}, si = 0, i = 0, best = {}, seen = {}}
    return false
  end
  if N.si < 16 then
    local x0, y0 = near.x - SOURCE_REACH + N.si % 4 * 128, near.y - SOURCE_REACH + math.floor(N.si / 4) * 128
    N.si = N.si + 1
    for _, source in ipairs(e.surface.find_entities_filtered{area = {{x0, y0}, {x0 + 128, y0 + 128}}, type = M.SOURCES}) do
      local id = source.electric_network_id
      if id then N.nets[id] = true end
    end
    return false
  end
  if N.i < 16 then
    local x0, y0 = near.x - POLE_REACH + N.i % 4 * 100, near.y - POLE_REACH + math.floor(N.i / 4) * 100
    N.i = N.i + 1
    N.seen = N.seen or {} -- (a search saved by an earlier version)
    for _, pole in ipairs(e.surface.find_entities_filtered{type = "electric-pole", force = e.force, area = {{x0, y0}, {x0 + 100, y0 + 100}}}) do
      local un = pole.unit_number or 0
      if not N.seen[un] and M.network_fed(pole, N.nets) then
        local p = pole.position
        local found = {pole = pole, d = util.distance(p, near), x = p.x, y = p.y, un = un}
        if found.d <= POLE_REACH then
          N.seen[un] = true
          if keep then
            local at = #N.best + 1
            for i, b in ipairs(N.best) do
              if before(found, b) then at = i; break end
            end
            if at <= keep then
              table.insert(N.best, at, found)
              if #N.best > keep then table.remove(N.best) end
            end
          else
            N.best[#N.best + 1] = found
          end
        end
      end
    end
    return false
  end
  if not keep then table.sort(N.best, before) end
  holder[field] = nil
  return N.best
end

-- The same run to its end at once: the pole entities, nearest first.
function M.network(e, near)
  local holder, found = {}, nil
  repeat found = M.network_step(e, holder, "network", near) until found
  local out = {}
  for i, f in ipairs(found) do out[i] = f.pole end
  return out
end

-- Of `network` (nearest `near` first, as M.network gives it), the pole nearest `p`: the first of those as near.
function M.nearest(network, near, p)
  local best, d
  local off = util.distance(near, p)
  for _, pole in ipairs(network) do
    local at = pole.position
    -- (From here on none can be nearer.)
    if d and util.distance(at, near) - off > d then break end
    local pd = util.distance(at, p)
    if not d or pd < d then best, d = pole, pd end
  end
  return best
end

-- Whether a `pole` goes on the spot `p`. `asked`: what a search asked before in the same tick, `n` the questions put to the game: its
-- runs from one network to spots side by side pass the same tiles hundreds of times.
local function takes(e, pole, p, asked)
  if not asked then return util.can_build(e.surface, e.force, pole, p, 0) end
  local seen = asked[pole]
  if not seen then seen = {} asked[pole] = seen end
  local k = p.x * 8388608 + p.y -- (a map is a million tiles each way)
  if seen[k] == nil then
    asked.n = asked.n + 1
    seen[k] = util.can_build(e.surface, e.force, pole, p, 0)
  end
  return seen[k]
end

-- Whether the tile of the spot `p` is in one of `avoid`. (By numbers: no box made per test, a long list is looked through for
-- every tile tried.)
local function held(p, avoid)
  local x0, y0, x1, y1 = p.x - 0.5, p.y - 0.5, p.x + 0.5, p.y + 0.5
  for _, k in ipairs(avoid) do
    if x0 < k.right_bottom.x and k.left_top.x < x1 and y0 < k.right_bottom.y and k.left_top.y < y1 then return true end
  end
  return false
end

-- Poles from `from` (a powered pole) to `to`, each in wire reach of the last and placeable, outside the
-- keep-out areas; nil if there's no such line.
local function segment(e, from, to, wire, avoid, pole, asked)
  local d = util.distance(from, to)
  if d <= wire then return {} end
  local n = math.ceil(d / (wire - 0.5)) - 1
  local line, last = {}, from
  for i = 1, n do
    local tx, ty = from.x + (to.x - from.x) * i / (n + 1), from.y + (to.y - from.y) * i / (n + 1)
    local best, off
    for dx = -1, 1 do
      for dy = -1, 1 do
        local p = {x = math.floor(tx) + dx + 0.5, y = math.floor(ty) + dy + 0.5}
        local d = util.distance(p, {x = tx, y = ty})
        if (not off or d < off) and util.distance(p, last) <= wire and not held(p, avoid) and takes(e, pole, p, asked) then best, off = p, d end
      end
    end
    if not best then return nil end
    line[#line + 1] = best
    last = best
  end
  if util.distance(last, to) > wire then return nil end
  return line
end

local HOPS = 40 -- poles of a walk, at most

-- Pole by pole, each on the spot in wire reach nearest `to` that takes one: what gets past water, cliffs and buildings,
-- where the fixed spots of a straight run land on them. Nil when no pole gets nearer.
local function walk(e, from, to, wire, avoid, pole)
  local line, last, r = {}, from, math.ceil(wire)
  while util.distance(last, to) > wire do
    local best, left = nil, util.distance(last, to)
    local cx, cy = math.floor(last.x), math.floor(last.y)
    for dy = -r, r do
      for dx = -r, r do
        local p = {x = cx + dx + 0.5, y = cy + dy + 0.5}
        local d = util.distance(p, to)
        if d < left and util.distance(last, p) <= wire and not held(p, avoid) and util.can_build(e.surface, e.force, pole, p, 0) then
          best, left = p, d
        end
      end
    end
    if not best or #line >= HOPS then return nil end
    line[#line + 1], last = best, best
  end
  return line
end

-- How far the pole a run starts from reaches by wire: the one standing at `from`, at its quality; where none stands (a spot
-- planned before), the pole its `item` places, else `default`'s. No caller says it, so none can take the new pole's for it.
function M.wire_at(e, from, default)
  local pole = e.surface.find_entities_filtered{type = "electric-pole", force = e.force, position = from, limit = 1}[1]
  if pole then return M.wire_of(pole.name, pole.quality) end
  local item = from.item and prototypes.item[from.item]
  return M.wire_of(item and item.place_result.name or default)
end

-- The same, run straight along the map's axes: one straight line, or two meeting at a corner pole (an
-- L), and only a slanted line when neither fits.
local function neat(e, from, to, wire, avoid, pole, asked)
  if math.abs(from.x - to.x) < 1 or math.abs(from.y - to.y) < 1 or util.distance(from, to) <= wire then
    return segment(e, from, to, wire, avoid, pole, asked)
  end
  for _, corner in ipairs({{x = to.x, y = from.y}, {x = from.x, y = to.y}}) do
    local c = geometry.tile_center(corner.x, corner.y)
    local inside = false
    for _, k in ipairs(avoid) do if overlaps(box(c.x - 0.5, c.y - 0.5, c.x + 0.5, c.y + 0.5), k) then inside = true end end
    if not inside and takes(e, pole, c, asked) then
      local a = segment(e, from, c, wire, avoid, pole, asked)
      local b = a and segment(e, c, to, wire, avoid, pole, asked)
      if b then
        a[#a + 1] = c
        for _, p in ipairs(b) do a[#a + 1] = p end
        return a
      end
    end
  end
  return segment(e, from, to, wire, avoid, pole, asked)
end

-- The same, and where those spots can't take poles (water, a cliff, a building across the way), pole by pole round it.
-- `round`: only for a caller that has settled on its spot. A walk that gets nowhere costs some milliseconds, too much for
-- a search that tries spot after spot and can take another one.
function M.line(e, from, to, wire, avoid, pole, round, asked)
  -- (A hop is the shorter wire's of the two, and a shorter-reaching pole at `from` holds the whole run to it.)
  wire = math.min(wire, M.wire_at(e, from, pole))
  return neat(e, from, to, wire, avoid, pole, asked) or (round and walk(e, from, to, wire, avoid, pole) or nil)
end

-- Like `segment`, for a pole of any size between ends with their own reach: a hop to an end is the shorter wire's.
local function stretch(e, from, to, p, from_wire, to_wire, avoid, asked)
  local d = util.distance(from, to)
  local n = M.line_count(p, d, from_wire, to_wire)
  if n == 0 then return {} end
  local first, last_hop = math.min(p.wire, from_wire) - M.SLACK, math.min(p.wire, to_wire) - M.SLACK
  local half = p.w / 2
  local line, at = {}, from
  for i = 1, n do
    local along = n == 1 and math.max(0, math.min(d, (first + d - last_hop) / 2)) or first + (d - first - last_hop) * (i - 1) / (n - 1)
    local tx, ty = from.x + (to.x - from.x) * along / d, from.y + (to.y - from.y) * along / d
    local reach, best, off = i == 1 and first + M.SLACK or p.wire, nil, nil
    for dx = -p.w, p.w do
      for dy = -p.h, p.h do
        local q = {x = geometry.snap(tx, p.w) + dx, y = geometry.snap(ty, p.w) + dy}
        local k = box(q.x - half, q.y - half, q.x + half, q.y + half)
        -- (The last one must reach the far end too.)
        local d = util.distance(q, {x = tx, y = ty})
        local clear = (not off or d < off) and util.distance(q, at) <= reach and (i < n or util.distance(q, to) <= math.min(p.wire, to_wire))
        for _, a in ipairs(clear and avoid or {}) do clear = clear and not overlaps(k, a) end
        if clear and takes(e, p.name, q, asked) then best, off = q, d end
      end
    end
    if not best then return nil end
    line[#line + 1], at = best, best
  end
  if util.distance(at, to) > math.min(p.wire, to_wire) then return nil end
  return line
end

-- The poles for the way from the pole at `from` (standing, or planned: wire_at) to the spot of a `default` pole at `to`:
-- the positions, and the item to place there. A better pole from `list` (usable's) only when all it takes is held or
-- can be crafted now, so nothing waits for it; else, and with none better, the `default` pole's line as ever
-- (`slack`: the wire that line keeps short of its reach; `asked`: a search's, see `takes`).
function M.way(e, list, default, from, to, avoid, slack, round, asked)
  local plain = M.wire_of(default)
  local from_wire = M.wire_at(e, from, default)
  -- (Of the ground to keep off, what lies about a straight way: a big base claims hundreds of boxes, each tile tried is held against all.)
  if not round then
    local along, about = box(math.min(from.x, to.x) - 5, math.min(from.y, to.y) - 5, math.max(from.x, to.x) + 5, math.max(from.y, to.y) + 5), {}
    for _, k in ipairs(avoid) do
      if overlaps(along, k) then about[#about + 1] = k end
    end
    avoid = about
  end
  if #list > 1 or (list[1] and list[1].name ~= default) then
    local pick = M.choose(list, "line", {distance = util.distance(from, to), from = from_wire, to = plain})
    local p = pick and pick.line
    if p and p.name ~= default and p.ready >= M.line_count(p, util.distance(from, to), from_wire, plain) then
      local line = stretch(e, from, to, p, from_wire, plain, avoid, asked)
      if line then
        p.ready = p.ready - #line -- (spoken for: the next line chosen from this list counts what's left)
        return line, p.item
      end
    end
  end
  return M.line(e, from, to, plain - (slack or M.SLACK), avoid, default, round, asked), default
end

-- The pole that powers a `w` x `h` field's machines in fewer than the `default` one does: one tile (the layouts leave
-- single tiles), reaching at least as far round it, and all of them held or craftable now. Nil when none does.
function M.field(list, default, w, h)
  local plain
  for _, p in ipairs(list) do if p.name == default then plain = p end end
  if not plain then return nil end
  local pick = M.choose(list, "cover", {w = w, h = h, max_w = 1, max_h = 1, min_supply = plain.supply})
  local p = pick and pick.cover
  if p and p.name ~= default and p.ready >= M.cover_count(p, w, h) and M.cover_count(p, w, h) < M.cover_count(plain, w, h) then return p end
end

return M
