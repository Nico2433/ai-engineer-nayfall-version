-- What a plan's machine choice reads of the prototypes: what a recipe asks of a machine, which fluid boxes take its
-- fluids, and which machines craft each category. All of prototypes alone, kept for the load and the same on every peer;
-- built as asked, or ahead in slices (M.warm, knowledge/warm.lua): a first ask otherwise reads them all at once.
local util = require("scripts.core.util")
local staged = require("scripts.core.staged")
local M = {}

-- The fluids a recipe takes in and gives out (distinct, sorted): {inputs, outputs}, or nil when it has none.
-- Also `in_list` / `out_list`: {name, index (the recipe's explicit fluidbox_index, or nil)} in the recipe's own
-- order, which is the order the game gives its fluids to the machine's boxes.
-- Works on prototypes and on goals' fixture recipes alike (both list `type` per ingredient and product).
local function read_fluids(recipe)
  local ins, outs, seen = {}, {}, {}
  local in_list, out_list = {}, {}
  for _, i in ipairs(recipe.ingredients or {}) do
    if i.type == "fluid" and not seen["<" .. i.name] then
      seen["<" .. i.name] = true; ins[#ins + 1] = i.name
      local ok, idx = pcall(function() return i.fluidbox_index end)
      in_list[#in_list + 1] = {name = i.name, index = ok and idx or nil}
    end
  end
  for _, p in ipairs(recipe.products or {}) do
    if p.type == "fluid" and not seen[">" .. p.name] then
      seen[">" .. p.name] = true; outs[#outs + 1] = p.name
      local ok, idx = pcall(function() return p.fluidbox_index end)
      out_list[#out_list + 1] = {name = p.name, index = ok and idx or nil}
    end
  end
  if #ins == 0 and #outs == 0 then return nil end
  table.sort(ins)
  table.sort(outs)
  return {inputs = ins, outputs = outs, in_list = in_list, out_list = out_list}
end

-- The names of `fl`'s fluids with the box each asks for, in the recipe's order: all that bind_boxes looks at.
local function fluid_key(fl)
  local out = {}
  for _, list in ipairs({fl.in_list, fl.out_list}) do
    for _, f in ipairs(list) do out[#out + 1] = f.name .. "@" .. (f.index or "") end
    out[#out + 1] = ">"
  end
  return table.concat(out, ",")
end

-- What a machine for `recipe` is asked by: {categories, fluids (read_fluids, or nil), boxes (fluid_key)}. A prototype's is kept for the load (a plan asks for each of thousands of recipes, again and again) and only read; a
-- force's or a fixture's recipe is read afresh.
local asks_of = {}
local function asks(recipe)
  local name = recipe.object_name == "LuaRecipePrototype" and recipe.name
  local cached = name and asks_of[name]
  if cached then return cached end
  local fl = read_fluids(recipe)
  local out = {categories = util.categories(recipe), fluids = fl, boxes = fl and fluid_key(fl)}
  if name then asks_of[name] = out end
  return out
end

local function recipe_fluids(recipe) return asks(recipe).fluids end

-- Which fluid box (its `index`, else its place in the list) takes each fluid of `fl` (recipe_fluids): {inputs =
-- {fluid = box}, outputs = {fluid = box}}, or nil when the machine's boxes (`{kind = production_type, filter =
-- fluid name or nil, index}`) can't take them all. A fluid the recipe gives an explicit fluidbox_index goes to that
-- box of its kind (the n-th input or output box, which must take it); the rest in the recipe's order: a box filtered to the fluid first, else the first
-- unfiltered box of the right kind not yet used. Filtered boxes are given out first, so the greedy match is exact.
local INPUT_BOXES, OUTPUT_BOXES = {input = true, ["input-output"] = true}, {output = true}
local function bind_boxes(boxes, fl)
  local function box_index(i) return boxes[i].index or i end
  local function binds(list, names, kinds)
    local used, got = {}, {}
    local function ordered()
      if list then return list end
      local l = {}
      for _, n in ipairs(names) do l[#l + 1] = {name = n} end
      return l
    end
    local todo = ordered()
    -- Explicit indices first. A recipe's fluidbox_index counts the machine's input boxes (for ingredients) or its output
    -- boxes (for products) on their own, in order: the n-th of that kind, whatever boxes of the other kind lie between.
    local ordinal = {}
    for i, b in ipairs(boxes) do
      if kinds[b.kind] then ordinal[#ordinal + 1] = i end
    end
    for _, f in ipairs(todo) do
      if f.index then
        local i = ordinal[f.index]
        local b = i and boxes[i]
        if not b or used[i] or (b.filter ~= nil and b.filter ~= f.name) then return nil end
        used[i], got[f.name] = true, box_index(i)
      end
    end
    for pass = 1, 2 do
      for _, f in ipairs(todo) do
        if not got[f.name] then
          for i, b in ipairs(boxes) do
            if not used[i] and kinds[b.kind] and ((pass == 1 and b.filter == f.name) or (pass == 2 and b.filter == nil)) then
              used[i], got[f.name] = true, box_index(i)
              break
            end
          end
        end
      end
    end
    for _, f in ipairs(todo) do if not got[f.name] then return nil end end
    return got
  end
  local ins = binds(fl.in_list, fl.inputs, INPUT_BOXES)
  if not ins then return nil end
  local outs = binds(fl.out_list, fl.outputs, OUTPUT_BOXES)
  if not outs then return nil end
  return {inputs = ins, outputs = outs}
end

-- The order a machine's fluid storages have once it is set to a recipe (a live entity keeps only the boxes the recipe uses:
-- its input fluids' boxes in box order, then its output fluids'): `bound` is bind_boxes' answer. Returns {{name, kind
-- ("input"/"output"), box (the prototype's box index)}, ...}; a live box index (get_fluid, get_fluid_box_pipe_connections)
-- is the place in it.
local function live_order(bound)
  local out = {}
  for _, kind in ipairs({"input", "output"}) do
    local list = {}
    for name, idx in pairs(bound[kind .. "s"]) do list[#list + 1] = {name = name, kind = kind, box = idx} end
    table.sort(list, function(a, b) return a.box < b.box end)
    for _, e in ipairs(list) do out[#out + 1] = e end
  end
  return out
end

-- Whether fluid boxes `boxes` have one box per fluid of `fl` (bind_boxes).
local function boxes_fit(boxes, fl)
  return bind_boxes(boxes, fl) ~= nil
end

-- A machine prototype's fluid boxes in boxes_fit's terms. A filter is a LuaFluidPrototype (userdata), not a
-- table. A fluid energy source's box (what the machine burns) never takes an ingredient: left out when the
-- list has it (no crafting machine of base or Space Age has one, so that's untested in game). Matched by
-- LuaFluidBoxPrototype.index (its index in the owning entity): 2.1 has no other identifying key (no volume),
-- and prototype objects raise on unknown keys.
-- (Kept per prototype for the load: callers only read them, and a plan asks it for every machine and fluid set.)
local boxes_of = {}
local function proto_boxes(p)
  if boxes_of[p.name] then return boxes_of[p.name] end
  local ok, list = pcall(function() return p.fluidbox_prototypes end)
  local got, fe = pcall(function() return p.fluid_energy_source_prototype end)
  local energy = {}
  if got and fe then
    for _, key in ipairs({"fluid_box", "output_fluid_box"}) do
      local okb, eb = pcall(function() return fe[key] end)
      if okb and eb then energy[eb.index] = true end
    end
  end
  local out = {}
  for _, b in ipairs(ok and list or {}) do
    if not energy[b.index] then
      local f = b.filter
      out[#out + 1] = {kind = b.production_type, filter = f and (type(f) == "string" and f or f.name) or nil, index = b.index}
    end
  end
  boxes_of[p.name] = out
  return out
end

-- Whether machine prototype `p` burns a fluid (steam) piped into it: no crafting machine of base or Space Age does, Lignumis's
-- steam assembler does. (pcall: prototype objects raise on unknown keys.)
local piped_of = {}
function M.steam_piped(p)
  local name = p.name
  local cached = piped_of[name]
  if cached == nil then
    local ok, fe = pcall(function() return p.fluid_energy_source_prototype end)
    cached = ok and fe ~= nil
    piped_of[name] = cached
  end
  return cached
end

-- The fluid piped into machine prototype `p` to power it (its energy port's filter), or nil when it takes none or any.
function M.power_fluid(p)
  local fe = p.fluid_energy_source_prototype
  local filter = fe and fe.fluid_box.filter
  return filter and filter.name or nil
end

-- The first (by name) machine of `category` that runs on piped steam, or nil.
function M.piped_for(category)
  local best
  for name, p in pairs(prototypes.get_entity_filtered({{filter = "crafting-category", crafting_category = category}})) do
    if p.type ~= "character" and not p.hidden and M.steam_piped(p) and (not best or name < best) then best = name end
  end
  return best
end

-- The entities that craft each category, in the order prototypes.entity gives them (pick's ties follow it): one pass for the load,
-- not one over every entity for each category and fluid set (a pack of 226 mods held the game for a minute that way).
-- `by` = those of each category that can be built. `open` = the categories a hand or a machine with no surface condition
-- has, `gated` = the machines with one, by category (imports.lua asks them which work on a surface); hidden ones count in
-- both, since a script may have placed one.
local build_crafters = staged.new({
  {list = function() return staged.raw_names("entity") end,
    each = function(out, name)
      local p = prototypes.entity[name]
      local categories = p.crafting_categories
      if not categories then return end
      local conditions = p.type ~= "character" and p.surface_conditions
      local gated = conditions and conditions[1] ~= nil
      -- (Not the character and nothing hidden: neither is a machine to build; both are fixed by the prototype.)
      local buildable = p.type ~= "character" and not p.hidden
      for c in pairs(categories) do
        if gated then
          out.gated[c] = out.gated[c] or {}
          table.insert(out.gated[c], p)
        else
          out.open[c] = true
        end
        if buildable then
          out.by[c] = out.by[c] or {}
          table.insert(out.by[c], p)
        end
      end
    end},
}, function() return {by = {}, open = {}, gated = {}} end)
local crafters_of
-- The three tables, a slice of `budget` entities a call (all when nil): nil until complete.
local function standing(budget)
  crafters_of = crafters_of or build_crafters(budget)
  return crafters_of
end
M.standing = standing
local function crafters(category)
  return standing().by[category] or {}
end

-- Whether a column of a goal's can hold machine `p`: up to 3x3 (cells_geometry's cells, the bus's labs).
local function fits_column(p) return p.tile_width <= 3 and p.tile_height <= 3 end

-- The machines of `category` whose boxes take the fluids of `asked` (asks; nil: any), in crafters' order: one table for each different list,
-- kept for the load. (A pack has hundreds of sets of fluids and few lists: what a plan finds out about a list serves them all.)
local takers_of, lists = {}, {}
local function takers(category, asked, column)
  local fl = asked and asked.fluids
  local narrow = column and not fl -- (one with fluids is built by fluid_line, which takes a machine of any size)
  local key = category .. (fl and "|" .. asked.boxes or narrow and "|column" or "")
  local cached = takers_of[key]
  if cached then return cached end
  local list, names = {}, {category}
  for _, p in ipairs(crafters(category)) do
    if (not fl or boxes_fit(proto_boxes(p), fl)) and (not narrow or fits_column(p)) then list[#list + 1], names[#names + 1] = p, p.name end
  end
  local id = table.concat(names, "|")
  lists[id] = lists[id] or list
  takers_of[key] = lists[id]
  return lists[id]
end

local build_asked = staged.new({
  {list = function(_, budget) return staged.names("recipe", budget) end, cost = 4,
    each = function(_, name)
      local asked = asks(prototypes.recipe[name])
      for _, category in ipairs(asked.categories) do
        takers(category, asked, false)
        takers(category, asked, true)
      end
    end},
}, function() return {} end)
-- The tables for every recipe, a slice of `budget` a call (all when nil): whether they are complete. (The crafters
-- first: M.takers would otherwise build them whole.)
function M.warm(budget)
  return standing(budget) ~= nil and build_asked(budget) ~= nil
end

M.asks, M.recipe_fluids, M.takers, M.fits_column = asks, recipe_fluids, takers, fits_column
M.boxes_fit, M.proto_boxes, M.bind_boxes, M.live_order = boxes_fit, proto_boxes, bind_boxes, live_order
return M
