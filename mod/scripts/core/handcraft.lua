-- The pure rules of hand-crafting (no storage, no queue: crew/crafts.lua has those): whether the engineer can make a recipe by
-- hand, how many it can make now, what a craft makes, and the walk down a recipe tree.
local proto = require("scripts.core.proto")
local util = require("scripts.core.util")
local labs = require("scripts.core.labs")

local M = {}

local DEPTH = 32 -- (a guard: deeper is taken as raw)

-- Whether a character with `categories` can craft `recipe` at all (enabled or not): one of its categories, no fluid ingredient.
function M.by_hand(recipe, categories)
  if not proto.crafted_by(recipe, categories) then return false end
  for _, i in ipairs(recipe.ingredients) do
    if i.type == "fluid" then return false end
  end
  return true
end

-- M.by_hand for `e`'s own categories, worked out once a character and recipe: prototypes only, so never stale and the same on
-- every peer. (A big pack asks of the same recipe dozens of times a decision, and each answer read three tables of the game.)
local by_character = {}
local function hand(e, recipe)
  local who = e.prototype.name
  local known = by_character[who]
  if not known then known = {}; by_character[who] = known end
  local out = known[recipe.name]
  if out == nil then
    out = M.by_hand(recipe, e.prototype.crafting_categories)
    known[recipe.name] = out
  end
  return out
end

-- Whether `e` can hand-craft `recipe` (a name or a LuaRecipe) once it has the ingredients.
function M.can(e, recipe)
  if type(recipe) == "string" then recipe = M.named(e, recipe) end
  return recipe ~= nil and recipe.enabled and hand(e, recipe)
end

-- How many crafts of `recipe` (a name or a LuaRecipe) can be made now from what `e` holds. The game walks the recipe's tree each time
-- (0.07 ms in a big pack), so within M.look each is counted once.
function M.count(e, recipe)
  local name = type(recipe) == "string" and recipe or recipe.name
  local known = M.looking and M.looking.e == e and M.looking.counts or {}
  if not known[name] then
    known[name] = M.can(e, recipe) and e.get_craftable_count(type(recipe) == "string" and M.named(e, recipe).name or name) or 0
  end
  return known[name]
end

-- A way to call functions that only look, all sharing one set of answers: nothing in them, or between the calls, changes what
-- `e` holds or can make. look(fn, ...) is fn(...) (within another look, that one's answers).
function M.looks(e)
  local seen = {e = e, counts = {}, lists = {}}
  return function(fn, ...)
    if M.looking and M.looking.e == e then return fn(...) end
    return util.during(M, "looking", seen, fn, ...)
  end
end

-- One such call.
function M.look(e, fn, ...) return M.looks(e)(fn, ...) end

-- Calls fn with `items` ({[item] = n}) counted by M.expand as `e`'s own, after what it holds: what it wears and may use
-- (crew/gear_swap.lua), for those who plan what to fetch and don't ask about that.
function M.lend(e, items, fn, ...) return util.during(M, "lent", {e = e, items = items}, fn, ...) end

-- How many of `item` one craft of `recipe` (a prototype or LuaRecipe) makes, on average.
function M.makes(recipe, item)
  local n = 0
  for _, p in ipairs(recipe.products) do
    if p.name == item then n = n + proto.average(p) end
  end
  return n
end

-- Whether the recipe prototype `recipe` is a way to `item`: its main product is; of one with none, everything it gives more
-- of than it takes (uranium processing gives both uraniums).
function M.gives(recipe, item)
  local main = recipe.main_product
  if main then return main.name == item end
  local taken = 0
  for _, i in ipairs(recipe.ingredients) do
    if i.name == item then taken = taken + i.amount end
  end
  return M.makes(recipe, item) > taken
end

-- (core/proto's, where core/group can ask it too: this file requires util, which requires group.)
M.product = proto.product

-- How many of `item` one craft of `recipe` gives for certain (0 for a roll): what the crafts for a count are worked out by.
function M.sure(recipe, item)
  local n = 0
  for _, p in ipairs(recipe.products) do
    if p.name == item and proto.chance(p) >= 1 then n = n + (p.amount or p.amount_min or 1) end
  end
  return n
end

-- What can't be crafted is smelted: the ore for `n` of `item` by `recipe` (one ingredient), how much of it, and in how many
-- crafts. THE one sum for it: by what a craft gives for certain, else (a roll) on average.
function M.ore_for(recipe, item, n)
  local sure = M.sure(recipe, item)
  local crafts = math.ceil(n / math.max(sure > 0 and sure or M.makes(recipe, item), 0.001))
  local ore = recipe.ingredients[1]
  return ore.name, crafts * ore.amount, crafts
end

-- Whether `r` makes `item` out of something else (not one that only unpacks, recycles or gives it for nothing).
local function another(r, item)
  if not (r.prototype.allow_decomposition and M.makes(r, item) > 0 and #r.ingredients > 0) then return false end
  for _, i in ipairs(r.ingredients) do
    if i.name == item then return false end
  end
  return true
end

-- The enabled recipe `force` makes `item` by (by hand or not): the one of its name, else the first by name that makes it out
-- of something else. nil: none. (An item's recipe need not carry its name.)
function M.enabled_for(force, item)
  local own = force.recipes[item]
  if own and own.enabled then return own end
  for _, name in ipairs(proto.recipes_making(item)) do
    local r = force.recipes[name]
    if r and r.enabled and another(r, item) then return r end
  end
end

labs.enabled_for = M.enabled_for

-- The recipe `item` is made by for `force`, researched or not: the enabled one (M.enabled_for), else the one of its name,
-- else the first by name that makes it out of something else. nil: none.
function M.item_recipe(force, item)
  local r = M.enabled_for(force, item) or force.recipes[item]
  if r then return r end
  for _, name in ipairs(proto.recipes_making(item)) do
    local other = force.recipes[name]
    if other and another(other, item) then return other end
  end
end

-- Of the items `names`, the one to use: one held, else one an enabled recipe makes; the best by `score`, then by name order. nil: none can be had.
function M.pick(e, names, score)
  local best, best_key
  for _, n in ipairs(names) do
    local recipe = M.enabled_for(e.force, n)
    local held = e.get_item_count(n) > 0
    if held or (recipe and recipe.enabled) then
      local key = (held and 1e6 or 0) + (score and score(n) or 0)
      if not best_key or key > best_key then best, best_key = n, key end
    end
  end
  return best
end

-- The item `force` can make that places an entity of `type`: the one of that very name (the base game's pipe is "pipe"), else the
-- first by name. nil: none.
function M.part(force, type)
  local own = prototypes.item[type]
  if own and own.place_result and own.place_result.type == type and M.enabled_for(force, type) then return type end
  for _, name in ipairs(proto.placing(type)) do
    if M.enabled_for(force, name) then return name end
  end
end

-- What `name` means where a recipe is asked for: the recipe of that name, else (an item made only under other names) the one
-- M.recipe_for picks. nil: neither.
function M.named(e, name)
  return e.force.recipes[name] or (prototypes.item[name] and M.recipe_for(e, name)) or nil
end

-- The recipe the engineer hand-crafts `n` of `item` with, THE one choice for every hand-craft: of those it can, the item's
-- own-named first and then by name, the first it can make now from what it holds, else the first whose ingredients are held or
-- can be had here (M.had_here, set by knowledge/reach, which requires this file), else the first. nil: none.
-- Second result: true while what can be had isn't known yet, so the choice may change.
function M.recipe_for(e, item, n)
  -- (The recipes to choose from don't depend on the count: within a look, listed once an item.)
  local lists = M.looking and M.looking.e == e and M.looking.lists
  local list = lists and lists[item]
  if not list then
    local function ok(r) return r and not r.hidden and M.can(e, r) end
    local own = e.force.recipes[item]
    list = {}
    if ok(own) then list[1] = own end
    for _, name in ipairs(proto.recipes_making(item)) do
      local r = name ~= item and e.force.recipes[name]
      if r and ok(r) and another(r, item) then list[#list + 1] = r end
    end
    if lists then lists[item] = list end
  end
  if #list < 2 then return list[1] end
  local function times(r) return math.ceil((n or 1) / math.max(M.makes(r, item), 1e-6)) end
  for _, r in ipairs(list) do
    if M.count(e, r) >= times(r) then return r end
  end
  local had, unknown = M.had_here and M.had_here(e), nil
  for _, r in ipairs(had and list or {}) do
    local all = true
    for _, i in ipairs(r.ingredients) do
      if e.get_item_count(i.name) < i.amount * times(r) then
        local can = had(i.name)
        if can == nil then unknown = true end
        if not can then all = false break end
      end
    end
    if all then return r, unknown end
  end
  return list[1], unknown
end

-- Crafting time a second: the character's and the force's bonuses.
function M.speed(e)
  return (1 + e.character_crafting_speed_modifier) * (1 + e.force.manual_crafting_speed_modifier)
end

-- "about 8 min", for `seconds` of crafting.
function M.about(seconds)
  if seconds < 90 then return "about " .. math.max(1, math.ceil(seconds)) .. " s" end -- (never "0 s", nor "-0 s")
  return "about " .. math.ceil(seconds / 60) .. " min"
end

-- `list` with what others on it are made of last. What is held or crafted of such an item first is taken by their crafts (the game
-- takes what is in the pack): a steam engine took the pipe made before it, and the step placing that pipe found none.
local function consumers_first(e, list, limit)
  if #list < 2 then return list end
  local below = {} -- (per listed item: how many others on the list are made of it, directly or further up)
  for _, item in ipairs(list) do
    local seen = {}
    local function walk(name, depth)
      local recipe = e.force.recipes[name]
      if depth >= limit or not (recipe and hand(e, recipe)) then return end
      for _, i in ipairs(recipe.ingredients) do
        if i.type == "item" and not seen[i.name] then
          seen[i.name] = true
          walk(i.name, depth + 1)
        end
      end
    end
    walk(item[1], 0)
    for name in pairs(seen) do
      if name ~= item[1] then below[name] = (below[name] or 0) + 1 end
    end
  end
  local out, at = {}, {}
  for i, item in ipairs(list) do out[i], at[item] = item, i end
  table.sort(out, function(a, b)
    local x, y = below[a[1]] or 0, below[b[1]] or 0
    if x ~= y then return x < y end
    return at[a] < at[b]
  end)
  return out
end

-- (For planning what to gather: get_craftable_count says how many can be made, not what is missing.)
-- What `list` ({{item, n}, ...}) takes, walked down the hand recipes (M.recipe_for): held first (surplus of a craft counts too), then
-- `opts.stock`, then crafted, else raw. Returns {raw = {[item] = n}, crafts = {{recipe, times, depth, other}, ...} (ingredients before
-- what they go into), mid = {{item, n}, ...} (hand-craftable intermediates, as met), used = {[item] = n} (from stock)}.
-- opts: avail (what is held, kept across calls), stock(item) -> how many, stock(item, n) takes them, leaf(item, n, depth) ->
-- true ends a branch its own way, fresh (ignore what is held and left over), depth (deeper is raw), at (depth of `list`),
-- crafts (a list to add to). `totals`: stock is told a third thing, how many of the item the whole list asks of it (not the branch met
-- first), for who weighs a walk by that; `count` (a table) is filled with those numbers.
local function totals(e, list, opts)
  -- (First with nothing had: all that could be asked. Then with what stock says of that had, so a part had ready asks nothing of what it
  -- is made of; until the numbers hold.)
  local last
  for _ = 1, 4 do
    local count, avail = {}, {}
    for name, n in pairs(opts.avail or {}) do avail[name] = n end -- (a copy: the order is no matter)
    M.expand(e, list, {avail = avail, depth = opts.depth, at = opts.at, fresh = opts.fresh, count = count, stock = last and function(name, used)
      if not used then return opts.stock(name, nil, last[name] or 0) end
    end})
    local same = last ~= nil
    for name, n in pairs(count) do same = same and last[name] == n end -- (all of them, so in no order)
    last = count
    if same then break end
  end
  return last
end

function M.expand(e, list, opts)
  opts = opts or {}
  local total = opts.totals and opts.stock and totals(e, list, opts)
  local out = {raw = {}, crafts = opts.crafts or {}, mid = {}, used = {}}
  local avail, extra, path = opts.avail or {}, {}, {}
  local limit = opts.depth or DEPTH
  local lent, lends = M.lent and M.lent.e == e and not opts.fresh and M.lent.items, {}
  local function need(name, n, depth)
    if not opts.fresh then
      if avail[name] == nil then avail[name] = e.get_item_count(name) end
      local use = math.min(avail[name], n)
      avail[name], n = avail[name] - use, n - use
    end
    if n > 0 and lent and lent[name] then
      lends[name] = lends[name] or lent[name]
      local use = math.min(lends[name], n)
      lends[name], n = lends[name] - use, n - use
    end
    if n > 0 and opts.count then opts.count[name] = (opts.count[name] or 0) + n end
    if n > 0 and opts.stock then
      local whole = total and math.max(total[name] or 0, n) or nil
      if extra[name] == nil then extra[name] = prototypes.item[name] and opts.stock(name, nil, whole) or 0 end
      local take = math.min(extra[name], n)
      if take > 0 then
        extra[name], n = extra[name] - take, n - take
        out.used[name] = (out.used[name] or 0) + take
        opts.stock(name, take, whole)
      end
    end
    if n <= 0 or (opts.leaf and opts.leaf(name, n, depth)) then return end
    local recipe = e.force.recipes[name]
    -- (An item whose own recipe is a hand's: which recipe is M.recipe_for's. One smelted or made only otherwise stays raw.)
    if not opts.any and depth < limit and not path[name] and recipe and hand(e, recipe) then
      local chosen, unknown = M.recipe_for(e, name, n)
      recipe, out.unknown = chosen or recipe, out.unknown or unknown
    end
    -- (`opts.any`: every recipe of the force's, researched or not and whatever crafts it: what a thing takes, not what can be
    -- made of it now.)
    local makes = depth < limit and not path[name] and (opts.any and recipe ~= nil or M.can(e, recipe)) and M.sure(recipe, name) or 0
    if makes <= 0 then
      out.raw[name] = (out.raw[name] or 0) + n
      return
    end
    if depth > 0 then out.mid[#out.mid + 1] = {name, n} end
    local times = math.ceil(n / makes)
    path[name] = true
    for _, i in ipairs(recipe.ingredients) do
      if i.type == "item" then need(i.name, i.amount * times, depth + 1) end
    end
    path[name] = nil
    if not opts.fresh then avail[name] = avail[name] + math.floor(times * makes - n) end
    -- (`other`: not the item's own recipe, so the game wouldn't pick it for an intermediate: it is queued by itself.)
    out.crafts[#out.crafts + 1] = {recipe.name, times, depth, other = recipe.name ~= name or nil}
  end
  for _, item in ipairs(consumers_first(e, list, limit)) do need(item[1], item[2], opts.at or 0) end
  return out
end

-- Seconds `count` crafts of `recipe` take by hand, with the intermediates it doesn't hold.
function M.seconds(e, recipe, count)
  local list = {}
  for _, i in ipairs(recipe.ingredients) do
    if i.type == "item" then list[#list + 1] = {i.name, i.amount * count} end
  end
  local total = recipe.energy * count
  for _, c in ipairs(M.expand(e, list).crafts) do total = total + prototypes.recipe[c[1]].energy * c[2] end
  return total / math.max(M.speed(e), 0.001)
end

return M
