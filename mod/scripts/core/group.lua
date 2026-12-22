-- A group found by chain: a seed, everything like it a few tiles from it, everything like it from those, until none is left
-- (a furnace line, a row of touching chests). Bounded by count and reach, the same on every peer (each look is sorted by unit
-- number), never a search over the whole surface.
local geometry = require("scripts.core.geometry")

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
    local query = {force = force, area = {left_top = {x = box.left_top.x - pad, y = box.left_top.y - pad},
      right_bottom = {x = box.right_bottom.x + pad, y = box.right_bottom.y + pad}}}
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

-- The recipe a furnace or assembler is set to, or (a furnace between crafts) made last; nil for anything else.
local function recipe_of(m)
  if not MACHINES[m.type] then return nil end
  local recipe = m.get_recipe()
  if recipe or m.type ~= "furnace" then return recipe end
  local last = m.previous_recipe
  local name = last and last.name
  if name and type(name) ~= "string" then name = name.name end
  return name and m.force.recipes[name] or nil
end

-- What a machine makes: its recipe's main product, else what its output holds; nil for an idle empty one.
function M.product(m)
  local recipe = recipe_of(m)
  if recipe then
    local main = recipe.prototype.main_product or recipe.products[1]
    return main and main.name
  end
  local output = MACHINES[m.type] and m.get_output_inventory()
  local first = output and output.get_contents()[1]
  return first and first.name
end

-- Whether machine `m` makes `item` or holds it ready.
function M.gives(m, item)
  if not MACHINES[m.type] then return false end
  local recipe = recipe_of(m)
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
