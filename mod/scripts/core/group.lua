-- A group found by chain: a seed, everything like it a few tiles from it, everything like it from those, until none is left
-- (a furnace line, a row of touching chests). Bounded by count and reach, the same on every peer (each look is sorted by unit
-- number). M.cluster applies the same rule to a list already in hand (a search's).
local geometry = require("scripts.core.geometry")
local core_proto = require("scripts.core.proto")

local M = {}

-- The tiles, edge to edge, a line of machines leaves between its members. Measured: 0-1 along our own rows (belt_line,
-- smelter_layout), 3 between two columns round one belt (smelter_layout, and the owner's line of 20 furnaces: inserter, belt,
-- inserter), 4 with two belts, 5 with long-handed inserters reaching over a belt from each side. Lines of the same machine
-- making something else never merge (the product is part of being alike).
M.GAP = 5
M.MAX, M.REACH = 128, 128 -- members, and tiles from the seed
local MARGIN = 0.6 -- (collision boxes stand inside their tiles)

local MACHINES = {furnace = true, ["assembling-machine"] = true}
M.MACHINE_TYPES = {"furnace", "assembling-machine"}

-- `seed` and, breadth first, what `opts.filter` (find_entities_filtered's name or type) finds of its force within `opts.gap`
-- tiles of a member, that `opts.accept` takes: at most `opts.max`, none further than `opts.reach` from the seed. Seed first.
function M.chain(seed, opts)
  if not (seed and seed.valid and seed.unit_number) then return {} end
  local surface, force, origin = seed.surface, seed.force, seed.position
  local out, seen = {seed}, {[seed.unit_number] = true}
  local pad = opts.gap + MARGIN
  local head = 1
  while out[head] and #out < opts.max do
    local box = out[head].bounding_box
    head = head + 1
    local query = {force = force, area = geometry.grow(box, pad)}
    for k, v in pairs(opts.filter) do query[k] = v end
    local found = surface.find_entities_filtered(query)
    table.sort(found, function(a, b) return (a.unit_number or 0) < (b.unit_number or 0) end)
    for _, c in ipairs(found) do
      if c.unit_number and not seen[c.unit_number] and #out < opts.max and geometry.distance(c.position, origin) <= opts.reach
          and (not opts.accept or opts.accept(c)) then
        seen[c.unit_number] = true
        out[#out + 1] = c
      end
    end
  end
  return out
end

-- The recipe a furnace or assembler is set to, or (a furnace between crafts) made last; a rocket silo's;
-- nil for anything else.
function M.recipe_of(m)
  if not MACHINES[m.type] and m.type ~= "rocket-silo" then return nil end
  local recipe = m.get_recipe()
  if recipe or m.type ~= "furnace" then return recipe end
  local last = m.previous_recipe
  local name = last and last.name
  if name and type(name) ~= "string" then name = name.name end
  return name and m.force.recipes[name] or nil
end

-- What drill `m` digs: {name, type, rate} a product, `rate` its items (or units) a second on average, its bonus counted;
-- empty with nothing to mine under it.
function M.digs(m)
  local target = m.mining_target
  local props = target and target.valid and target.prototype.mineable_properties
  local out = {}
  for _, p in ipairs(props and props.products or {}) do
    out[#out + 1] = {name = p.name, type = p.type,
      rate = m.prototype.mining_speed / props.mining_time * core_proto.average(p, m.productivity_bonus)}
  end
  return out
end

-- What a machine makes: what its recipe is for (core/proto.product; a fluid's recipe: its first), else what its output holds; nil
-- for an idle empty one.
function M.product(m)
  local recipe = M.recipe_of(m)
  if recipe then
    local first = recipe.products[1]
    return core_proto.product(recipe.prototype) or first and first.name
  end
  local output = MACHINES[m.type] and m.get_output_inventory()
  local first = output and output.get_contents()[1]
  return first and first.name
end

-- Whether machine `m` makes `item` or holds it ready.
function M.gives(m, item)
  if not MACHINES[m.type] then return false end
  local recipe = M.recipe_of(m)
  for _, p in ipairs(recipe and recipe.products or {}) do
    if p.name == item then return true end
  end
  local output = m.get_output_inventory()
  return output ~= nil and output.get_item_count(item) > 0
end

-- The line `seed` is in: machines of its name making what it makes (an idle empty one counts as the line's), seed first, and
-- that product (nil: none of them has made anything). `accept` leaves machines out.
function M.machines(seed, accept)
  local product = M.product(seed)
  local list = M.chain(seed, {filter = {name = seed.name}, gap = M.GAP, max = M.MAX, reach = M.REACH, accept = function(c)
    if accept and not accept(c) then return false end
    local p = M.product(c)
    if p and product and p ~= product then return false end
    product = product or p
    return true
  end})
  return list, product
end

-- The groups among `list` ({name, l, t, r, b: its bounding box as four numbers, a base having tens of thousands}, all making or holding the same): same-named ones within `gap`
-- tiles of each other, by chain, as M.chain joins them (without its bounds). Resumable, for a long list: the state is
-- plain data (storage), stepped until it gives the groups, in the order of their first member, members in the list's;
-- each also has l, t, r, b, count, rate and states (collect).
local CELL, WIDE = 8, 1048576 -- (cell keys are numbers: cx * WIDE + cy)
function M.cluster_start(list, gap)
  return {list = list, pad = gap + MARGIN, at = 1, parent = {}, grid = {}, done = 0, out = {}, at_root = {}}
end

-- The one that stands for `i`'s group, where `parent[x]` is the next on x's way there (itself at the end).
local function root(parent, i)
  while parent[i] ~= i do
    parent[i] = parent[parent[i]]
    i = parent[i]
  end
  return i
end
M.root = root

-- A member into the group it ended up in, with what a search says of a group kept as it goes: the box round it, the sums
-- of `count` and `rate`, and how many are in each `state`.
local function collect(s, i)
  local x = s.list[i]
  local of = root(s.parent, i)
  local at = s.at_root[of]
  local g
  if not at then
    g = {l = x.l, t = x.t, r = x.r, b = x.b, count = 0, rate = 0, states = {}}
    s.out[#s.out + 1] = g
    s.at_root[of] = #s.out
  else
    g = s.out[at]
    if x.l < g.l then g.l = x.l end
    if x.t < g.t then g.t = x.t end
    if x.r > g.r then g.r = x.r end
    if x.b > g.b then g.b = x.b end
  end
  g[#g + 1] = x
  g.count, g.rate = g.count + (x.count or 0), g.rate + (x.rate or 0)
  if x.state then g.states[x.state] = (g.states[x.state] or 0) + 1 end
end

local COLLECT = 4 -- members collected for the cost of one joined

-- Goes on for `budget` members joined (or COLLECT times as many collected); the groups once all are in, else nil.
function M.cluster_step(s, budget)
  local list, parent, grid, pad, floor = s.list, s.parent, s.grid, s.pad, math.floor
  local last = math.min(#list, s.at + budget - 1)
  for i = s.at, last do
    parent[i] = i
    local x = list[i]
    local name = x.name
    local l, t, r, b = x.l - pad, x.t - pad, x.r + pad, x.b + pad
    local mine = i
    for cx = floor(l / CELL), floor(r / CELL) do
      for cy = floor(t / CELL), floor(b / CELL) do
        local of = grid[cx * WIDE + cy]
        for k = 1, of and #of or 0 do
          local j = of[k]
          local other = root(parent, j)
          if other ~= mine then
            local y = list[j]
            if y.name == name and l < y.r and y.l < r and t < y.b and y.t < b then
              parent[mine] = other
              mine = other
            end
          end
        end
      end
    end
    for cx = floor(x.l / CELL), floor(x.r / CELL) do
      for cy = floor(x.t / CELL), floor(x.b / CELL) do
        local key = cx * WIDE + cy
        local of = grid[key]
        if not of then of = {} grid[key] = of end
        of[#of + 1] = i
      end
    end
  end
  budget = budget - math.max(0, last - s.at + 1)
  s.at = math.max(s.at, last + 1)
  if s.at <= #list or (budget <= 0 and #list > 0 and s.done == 0) then return nil end
  local to = math.min(#list, s.done + budget * COLLECT)
  for i = s.done + 1, to do collect(s, i) end
  s.done = to
  if s.done < #list then return nil end
  return s.out
end

function M.cluster(list, gap)
  return M.cluster_step(M.cluster_start(list, gap), 2 * #list + 1)
end

-- The entity nearest `point` among those `query` (find_entities_filtered's fields) finds within `radius` that `accept` takes.
function M.nearest(surface, point, radius, query, accept)
  local q = {position = point, radius = radius}
  for k, v in pairs(query) do q[k] = v end
  local best, bd
  for _, c in ipairs(surface.find_entities_filtered(q)) do
    local d = geometry.distance(c.position, point)
    if c.unit_number and (not bd or d < bd or (d == bd and c.unit_number < best.unit_number)) and (not accept or accept(c)) then
      best, bd = c, d
    end
  end
  return best
end

return M
