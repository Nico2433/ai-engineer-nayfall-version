-- Which of two ways to get an item the planner takes (goals_search), and what needs space travel. An option: {blockers
-- (`ours`: only the engineer's limit), round (it needs something it is itself wanted for, so it gives none), research, size, renamed (a recipe not named after the item), plain (that recipe gives the item and nothing else, for certain), leaves and leaf_n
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

-- The planet technology `tech` opens, or false.
local travel = {}
local function opens(tech)
  if travel[tech] == nil then
    local place = false
    local proto = prototypes.technology[tech]
    for _, effect in ipairs(proto and proto.effects or {}) do
      if effect.type == "unlock-space-location" then place = effect.space_location; break end
    end
    travel[tech] = place
  end
  return travel[tech]
end

-- The first technology in `list` that opens a planet (and that planet): research behind space travel isn't a clear way.
function M.space_tech(list)
  for _, tech in ipairs(list) do
    if opens(tech) then return tech, opens(tech) end
  end
end

-- Whether some of `o`'s research opens a planet. A plan asks it of the same growing list again and again: kept on `o`, with how far it looked.
function M.far(o)
  local list = o.research
  while not o.far and (o.far_at or 0) < #list do
    o.far_at = (o.far_at or 0) + 1
    o.far = opens(list[o.far_at]) and true or nil
  end
  return o.far
end

-- How much stands in a way: how many blockers (space travel alone counts as one), then what kind they are. An item's own
-- recipe stopped only by the engineer's limit (`ours`, no space travel) is the one to say, not a renamed variant behind
-- space travel. (A blocker given as `false` is one not written out yet, see goals_search's lower bound.)
local function stops(o)
  local far = M.far(o)
  if not o.blockers[1] then
    if far then return 1, 1 end
    return 0, 0
  end
  local kind = (far or o.renamed) and 2 or 0
  for _, b in ipairs(o.blockers) do
    if not (b and b.ours) then kind = 2 end
  end
  return #o.blockers, kind
end

-- One that gives the item beats one that only hands it round (emptying what was just filled), however much stands in its
-- way; then less stands in the way; then what brings nothing in from another planet; then less research; then the item's own recipe,
-- unless nothing stands in the way and the other gives only the item from strictly fewer (of the same) things in no more
-- steps (it may take more of them, so where they're imports the own recipe stays: on Lignumis it takes half the iron, the
-- rest from its own gold); then fewer steps. Taking more or growing only makes an option worse, so one that isn't better
-- half-way never will be.
function M.better(a, b)
  if not a.round ~= not b.round then return not a.round end
  local an, ak = stops(a)
  local bn, bk = stops(b)
  if an ~= bn then return an < bn end
  if ak ~= bk then return ak < bk end
  if not a.brought ~= not b.brought then return not a.brought end
  if #a.research ~= #b.research then return #a.research < #b.research end
  if not a.renamed ~= not b.renamed then
    local renamed, own = a, b
    if b.renamed then renamed, own = b, a end
    local leaner = an == 0 and renamed.plain and renamed.size <= own.size and fewer(renamed, own)
    if leaner then return renamed == a end
    return own == a
  end
  return a.size < b.size
end

return M
