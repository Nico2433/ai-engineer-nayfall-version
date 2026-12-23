-- Which of two ways to get an item the planner takes (goals_graph.choose). An option: {blockers, research, size, renamed
-- (a recipe not named after the item), plain (that recipe gives the item and nothing else, for certain), leaves and leaf_n
-- (the set of what it takes from the ground or the base)}.
local M = {}

-- Adds `name` to what `o` takes.
function M.leaf(o, name)
  o.leaves = o.leaves or {}
  if not o.leaves[name] then o.leaves[name], o.leaf_n = true, (o.leaf_n or 0) + 1 end
  return o
end

-- Adds what `from` takes to what `into` takes.
function M.join(into, from)
  for name in pairs(from.leaves or {}) do M.leaf(into, name) end -- (a set and its count: no order in it)
  if from.brought then into.brought = (into.brought or 0) + from.brought end
end

-- Whether a recipe's `products` are `item` alone, surely: not recycling or a by-product.
function M.plain(item, products)
  local p = products[1]
  if #products ~= 1 or p.name ~= item then return false end
  -- (2.1 gives every product both rolls, {min = 0, max = 1} and 1 when it always comes. A range or a recycling share may
  -- start at none.)
  local s = p.shared_probability
  return (p.probability or 1) >= 1 and (p.independent_probability or 1) >= 1 and (not s or (s.min <= 0 and s.max >= 1))
    and (p.amount or p.amount_min or 0) > 0
end

local function fewer(a, b)
  if (a.leaf_n or 0) >= (b.leaf_n or 0) then return false end
  for name in pairs(a.leaves or {}) do
    if not (b.leaves or {})[name] then return false end
  end
  return true
end

-- The other recipes worth naming beside `chosen`: those `enabled` (the owner could ask for them now), at most four and
-- then "+n" for the rest; nil for none. A big pack has dozens a part, most of them locked.
function M.offer(names, chosen, enabled)
  local out, more = {}, 0
  for _, name in ipairs(names or {}) do
    if name ~= chosen and enabled(name) then
      if #out < 4 then out[#out + 1] = name else more = more + 1 end
    end
  end
  if more > 0 then out[#out + 1] = "+" .. more end
  return out[1] and out or nil
end

-- Fewer blockers; then what brings nothing in from another planet; then less research; then the item's own recipe, unless nothing has to be brought in and the other
-- gives only the item from strictly fewer (of the same) things in no more steps (it may take more of them, so where
-- they're imports the own recipe stays: on Lignumis it takes half the iron, the rest from its own gold); then fewer steps.
-- Taking more or growing only makes an option worse, so one that isn't better half-way never will be.
function M.better(a, b)
  if #a.blockers ~= #b.blockers then return #a.blockers < #b.blockers end
  if not a.brought ~= not b.brought then return not a.brought end
  if #a.research ~= #b.research then return #a.research < #b.research end
  if not a.renamed ~= not b.renamed then
    local renamed, own = a, b
    if b.renamed then renamed, own = b, a end
    local leaner = #a.blockers == 0 and renamed.plain and renamed.size <= own.size and fewer(renamed, own)
    if leaner then return renamed == a end
    return own == a
  end
  return a.size < b.size
end

return M
