-- The plan tool: works out from the game's own tech tree and recipes what to research next for a
-- goal, which science packs that takes, and how many machines make them, so the progression comes from
-- the game itself rather than a hand-written plan.
local techs = require("scripts.knowledge.tech")
local rates = require("scripts.core.rates")
local ways = require("scripts.knowledge.ways")
local sources = require("scripts.knowledge.sources")
local util = require("scripts.core.util")
local core_proto = require("scripts.core.proto")
local sorted = require("scripts.core.sorted")
local labs = require("scripts.core.labs")
local M = {}

-- The default goals, in order: the next science pack the force can't make yet, then the rocket silo.
-- (Military science is not on the road to the rocket, so it is skipped.)
local FINAL = "rocket-silo"
local DEFAULT_RATE = 10 -- per minute, of each science pack (and the goal item)
local RESEARCH_LIMIT = 25
local MAX_DEPTH = 15

M.trigger_text = techs.trigger_text -- (for the modules that only have plan)

-- Recipes that are real ways to make things: not hidden, not recycling, not blueprint parameters,
-- and not filling or emptying barrels (water and crude oil come from pumps).
local NOT_MAKING = {["fill-barrel"] = true, ["empty-barrel"] = true}
local RECYCLING = {recycling = true}
local function usable(recipe)
  return not recipe.hidden and not util.crafted_by(recipe, RECYCLING) and not recipe.name:find("parameter", 1, true) and
    not NOT_MAKING[recipe.subgroup.name]
end

local function makes(recipe, item)
  local total = 0
  for _, p in ipairs(recipe.products) do
    if p.name == item then
      total = total + core_proto.average(p)
    end
  end
  return total
end

local function uses(recipe, item)
  for _, i in ipairs(recipe.ingredients) do if i.name == item then return true end end
  return false
end

-- item or fluid name -> the usable recipe prototypes that make it (without using it, so no catalyst loops),
-- in the prototypes' own order; nil for none. Filled a name at a time as asked, from core/proto.lua's recipe
-- index (which has no hidden ones): a memo of prototypes only, shared by every context. Read-only, and only
-- by name: it can't be walked.
local found = {} -- name -> list, or false
local INDEX = setmetatable({}, {__index = function(_, item)
  local list = found[item]
  if list == nil then
    list = {}
    for _, name in ipairs(core_proto.recipes_making_raw(item)) do
      local recipe = prototypes.recipe[name]
      if usable(recipe) and not uses(recipe, item) then list[#list + 1] = recipe end
    end
    list = list[1] and list or false
    found[item] = list
  end
  return list or nil
end})

-- Whether the force has recipe `name` enabled. A job that pins what it reads (ctx.pins) reads it once.
local function enabled(ctx, name)
  local pins = ctx.pins
  local v = pins and pins.recipe[name]
  if v == nil then
    local r = ctx.force.recipes[name]
    v = r ~= nil and r.enabled
    if pins then pins.recipe[name] = v end
  end
  return v
end

-- The recipe to plan with: the one a standing goal chose (`ctx.here.chosen`, the plan tool's), else one the force has, then the
-- one named after the item, then the main product.
local function recipe_for(ctx, item)
  local best, best_score
  local chosen = ctx.here and ctx.here.chosen and ctx.here.chosen(item)
  for _, recipe in ipairs(ctx.index[item] or {}) do
    -- (`ctx.here`, the plan tool's: only recipes that work on the engineer's surface.)
    if not (ctx.here and not ctx.here.recipe_ok(recipe)) then
      if recipe.name == chosen then return recipe end
      -- (A recipe with an ingredient this surface can never give (`here.possible`: Obsidiax's iron ore) loses
      -- to any whose ingredients it can, unlocked or not: Obsidiax's plates from rock bacteria, never ore.
      -- Among the rest, unlocked alike, one whose ingredients can be had now first; unlocked wins a tie.)
      local native = 0
      if ctx.here then
        local possible, ready = true, true
        for _, i in ipairs(recipe.ingredients) do
          if not ctx.here.ready(i) then
            ready = false
            if not ctx.here.possible(i) then possible = false; break end
          end
        end
        native = (possible and 16 or 0) + (possible and ready and 4 or 0)
      end
      local score = native + (enabled(ctx, recipe.name) and 4 or 0) + (recipe.name == item and 2 or 0) +
        (recipe.main_product and recipe.main_product.name == item and 1 or 0) - #recipe.ingredients * 0.01
      if not best_score or score > best_score then best, best_score = recipe, score end
    end
  end
  return best
end

local function have_recipe_for(ctx, item)
  for _, recipe in ipairs(ctx.index[item] or {}) do
    if enabled(ctx, recipe.name) then return true end
  end
  return false
end

-- (Kept per prototype for the load, like boxes_of: a plan asks it for every machine of a category again and again.)
local speed_of = {}
local function crafting_speed(p)
  local name = p.name
  local cached = speed_of[name]
  if cached then return cached end
  local ok, v = pcall(function() return p.get_crafting_speed() end)
  cached = ok and v or p.crafting_speed or 1
  speed_of[name] = cached
  return cached
end

-- The name of the item that places entity prototype `p` (false for none), kept per prototype for the load.
local placer_of = {}
local function placer_name(p)
  local name = p.name
  local cached = placer_of[name]
  if cached == nil then
    local item = p.items_to_place_this and p.items_to_place_this[1]
    cached = item and item.name or false
    placer_of[name] = cached
  end
  return cached
end

-- Pick from machines (entity prototypes): the fastest the force can build, else the slowest it can't yet.
-- `bootstrap(item)`: true for a machine that can't be built before there's one already (a steel furnace
-- needs steel and bricks, which only furnaces make): passed over while another can be built.
local function pick(ctx, machines, speed, bootstrap)
  local now, later
  local has = ctx.has
  for _, p in ipairs(machines) do
    local item = placer_name(p)
    if item then
      if has[item] == nil then has[item] = have_recipe_for(ctx, item) end
      if has[item] and not (bootstrap and bootstrap(item)) then
        if not now or speed(p) > speed(now) then now = p end
      elseif not later or speed(p) < speed(later) then later = p end
    end
  end
  return now or later, now ~= nil
end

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

-- The machine for `category`; with `recipe` (one with fluids), only machines with a fluid box for each of its
-- fluids (boxes_fit). With the context's surface, only machines that work there.
-- `ctx.unpowered()` (goals' graph: no power network, and no water for the steam the engineer builds): burners
-- before electric machines, even ones nothing fuels yet (Obsidiax's ice foundry over an assembling machine).
-- The entities that craft each category, in the order prototypes.entity gives them (pick's ties follow it): one pass for the load,
-- not one over every entity for each category and fluid set (a pack of 226 mods held the game for a minute that way).
local crafters_of
local function crafters(category)
  if not crafters_of then
    crafters_of = {}
    for _, p in pairs(prototypes.entity) do
      -- (Not the character and nothing hidden: neither is a machine to build; both are fixed by the prototype.)
      for c in pairs(p.crafting_categories or {}) do
        if p.type ~= "character" and not p.hidden then
          crafters_of[c] = crafters_of[c] or {}
          table.insert(crafters_of[c], p)
        end
      end
    end
  end
  return crafters_of[category] or {}
end

-- Whether a column of a goal's can hold machine `p`: up to 3x3 (cells_geometry's cells, the bus's labs).
local function fits_column(p) return p.tile_width <= 3 and p.tile_height <= 3 end
M.fits_column = fits_column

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

-- The one category every recipe making `item` is of; false when there are several, or no recipe (from the index: kept for the load).
local sole_of = {}
local function sole_category(item)
  local cached = sole_of[item]
  if cached == nil then
    cached = false
    for i, r in ipairs(INDEX[item] or {}) do
      local categories = util.categories(r)
      if #categories > 1 or i > 1 and categories[1] ~= cached then cached = false break end
      cached = categories[1]
    end
    sole_of[item] = cached
  end
  return cached
end

-- Whether what makes `item` needs a part only machines of `category` make. (The base's iron and copper plates don't count: they
-- come from its own furnaces.)
local SUPPLIED = {["iron-plate"] = true, ["copper-plate"] = true}
local function needs_own(ctx, item, category)
  local recipe = recipe_for(ctx, item)
  for _, i in ipairs(recipe and recipe.ingredients or {}) do
    if not SUPPLIED[i.name] and sole_category(i.name) == category then return true end
  end
  return false
end

-- `ctx.column`: the plan is for such a column, so a bigger machine is passed over for a recipe without fluids (one with fluids is built
-- by fluid_line, which takes a machine of any size).
local function machine_for(ctx, category, recipe)
  local machines = takers(category, recipe and asks(recipe), ctx.column)
  if ctx.machines[machines] == nil then
    local all, burners = {}, {}
    for _, p in ipairs(machines) do
      -- (A machine that runs on piped steam, Lignumis's steam assembler: nothing builds the boiler and pipes to it, so a plan
      -- with it would stand idle with "no input fluid" for good.)
      if (not M.steam_piped(p) or ctx.piped and ctx.piped(p))
          and not (ctx.surface and not core_proto.surface_ok(p, ctx.surface)) then
        all[#all + 1] = p
        if p.burner_prototype then burners[#burners + 1] = p end
      end
    end
    local unpowered = #burners > 0 and #burners < #all and ctx.unpowered and ctx.unpowered()
    -- `ctx.fuel_ok(p)` (goals' graph sets it: reach.fuel_for on its surface): a burner machine nothing
    -- obtainable fuels is passed over for the next one (Obsidiax's foundry without obsidian cubes).
    local list = {}
    for _, p in ipairs(unpowered and burners or all) do
      if not (ctx.fuel_ok and p.burner_prototype and not ctx.fuel_ok(p)) then list[#list + 1] = p end
    end
    if unpowered and #list == 0 then list = burners end
    -- (What the engineer can craft by hand doesn't count: gears for an assembler.)
    local hand = prototypes.entity["character"]
    local by_hand = hand and hand.crafting_categories and hand.crafting_categories[category]
    -- (The same few machines are in many of a category's lists: each one's answer is kept with ctx.machines.)
    local own = ctx.own[category] or {}
    ctx.own[category] = own
    local function bootstrap(item)
      if by_hand then return false end
      if own[item] == nil then own[item] = needs_own(ctx, item, category) end
      return own[item]
    end
    local machine, built = pick(ctx, list, crafting_speed, bootstrap)
    if not built then machine, built = pick(ctx, list, crafting_speed) end
    ctx.machines[machines] = machine and {proto = machine, built = built} or false
  end
  return ctx.machines[machines] or nil
end

-- The machine for a recipe of several categories (Gleba Reborn's `organic`): in the recipe's own order,
-- the first category whose machine the force can build, else the first with any machine. Returns the
-- machine and that category (nil and the first category when none has one). A recipe with fluids only
-- gets a machine with fluid boxes for them (machine_for).
local function recipe_machine(ctx, recipe)
  local list = asks(recipe).categories
  local first, first_category
  for _, c in ipairs(list) do
    local m = machine_for(ctx, c, recipe)
    if m and m.built then return m, c end
    if m and not first then first, first_category = m, c end
  end
  return first, first_category or list[1]
end

-- The drills of each resource category, in the order prototypes.entity gives them (pick's ties follow it): one pass for the load.
local drills_of
local function miner_for(ctx, category)
  if not drills_of then
    drills_of = {}
    for _, p in pairs(prototypes.entity) do
      if p.type == "mining-drill" and not p.hidden then
        for c in pairs(p.resource_categories or {}) do
          drills_of[c] = drills_of[c] or {}
          table.insert(drills_of[c], p)
        end
      end
    end
  end
  local list = drills_of[category] or {}
  local miner, built = pick(ctx, list, function(p) return p.mining_speed or 0 end)
  return miner, built
end

-- The resource giving `item`: by name, so every game picks alike; with `prefer` (a function of a resource's name), the
-- first one it likes (one this planet places) before the others.
-- (From prototypes only, so the sorted names are kept per item for the load: the lookup runs in decisions.)
local resources_of
local function resource_for(item, prefer)
  if not resources_of then
    resources_of = {}
    local names = {}
    for name, p in pairs(prototypes.entity) do
      if p.type == "resource" and p.mineable_properties and p.mineable_properties.minable then names[#names + 1] = name end
    end
    table.sort(names)
    for _, name in ipairs(names) do
      for _, product in ipairs(prototypes.entity[name].mineable_properties.products or {}) do
        local list = resources_of[product.name] or {}
        if list[#list] ~= name then list[#list + 1] = name end
        resources_of[product.name] = list
      end
    end
  end
  local names = resources_of[item]
  if not names then return nil end
  if prefer then
    for _, name in ipairs(names) do
      if prefer(name) then return prototypes.entity[name] end
    end
  end
  return prototypes.entity[names[1]]
end

-- Adds what it takes to make `rate` per minute of item to ctx.made (recipes) and ctx.raw.
local function expand(ctx, item, rate, depth, stack)
  -- A route this surface gives at home (a patch, trees, grown plants: `ctx.here.local_route`) wins over a recipe that makes
  -- the item from something else, and is named by its own source (raw_line); the recipe only when nothing here gives it.
  local recipe = not stack[item] and depth < MAX_DEPTH and not (ctx.here and ctx.here.local_route and ctx.here.local_route(item)) and recipe_for(ctx, item)
  if not recipe then
    if not ctx.raw[item] then ctx.raw[item] = 0; ctx.raw_order[#ctx.raw_order + 1] = item end
    ctx.raw[item] = ctx.raw[item] + rate
    return
  end
  local entry = ctx.made[recipe.name]
  -- (Fewer crafts, and ingredients, with the productivity of the recipe and of the machine that would make it.)
  local machine = not entry and recipe_machine(ctx, recipe)
  local bonus = entry and entry.bonus or rates.bonus(ctx.force, recipe.name, machine and machine.proto)
  local crafts = rate / math.max(rates.yield(recipe, item, bonus), 0.001)
  if not entry then
    entry = {item = item, recipe = recipe, rate = 0, crafts = 0, bonus = bonus}
    ctx.made[recipe.name] = entry
    ctx.made_order[#ctx.made_order + 1] = recipe.name
  end
  entry.rate, entry.crafts = entry.rate + rate, entry.crafts + crafts
  stack[item] = true
  for _, i in ipairs(recipe.ingredients) do expand(ctx, i.name, crafts * i.amount, depth + 1, stack) end
  stack[item] = nil
end

-- Whether a goal might choose another recipe for `item` than the plan's: none has chosen, and more than one works here.
local function open_choice(ctx, item)
  if not (ctx.here and ctx.here.chosen) or ctx.here.chosen(item) then return false end
  local n = 0
  for _, recipe in ipairs(ctx.index[item] or {}) do
    if ctx.here.recipe_ok(recipe) then n = n + 1 end
  end
  return n > 1
end

local function build_lines(ctx)
  local lines = {}
  for _, name in ipairs(ctx.made_order) do
    local entry = ctx.made[name]
    local recipe = entry.recipe
    local machine, category = recipe_machine(ctx, recipe)
    local text
    if machine then
      local count = rates.count(entry.crafts * recipe.energy / (60 * crafting_speed(machine.proto)))
      text = count .. " " .. machine.proto.name .. (machine.built and "" or " (not unlocked yet)")
    else
      text = "a " .. category .. " machine"
    end
    text = text .. " making " .. entry.item .. " (" .. util.rate_text(entry.rate) .. (recipe.name ~= entry.item and (", recipe " .. recipe.name) or "") ..
      (ctx.force.recipes[name].enabled and "" or (", recipe not unlocked yet" ..
        (ctx.unlocks and ctx.unlocks[name] and (": research " .. ctx.unlocks[name]) or ""))) .. ")" ..
      (open_choice(ctx, entry.item) and "; a goal may choose another recipe" or "")
    lines[#lines + 1] = text
  end
  for _, item in ipairs(ctx.raw_order) do
    local rate = ctx.raw[item]
    local text = util.rate_text(rate) .. " " .. item .. ": "
    -- (The resource this planet really has near home first: not the first one by name, which may be on another planet.)
    local resource = resource_for(item, ctx.here and ctx.here.present)
    -- (`ctx.here.raw`: what this surface says instead: an import, rock plants, nothing near home.)
    local here = not sources.launch_text(item) and ctx.here and ctx.here.raw(item)
    if here then
      text = text .. here
    elseif item == "water" then
      text = text .. "an offshore pump on water"
    elseif item == "wood" then
      text = text .. "chop trees"
    elseif resource then
      local miner, built = miner_for(ctx, resource.resource_category)
      local props = resource.mineable_properties
      if not miner then
        text = text .. "mine " .. resource.name
      elseif resource.infinite_resource then
        text = text .. miner.name .. "s on " .. resource.name .. " (output depends on the field)"
      else
        local per_drill = rates.drill(miner, resource, item, ctx.force.mining_drill_productivity_bonus) * 60
        local count = per_drill > 0 and rates.count(rate / per_drill) or 1
        text = text .. count .. " " .. miner.name .. (built and "" or " (not unlocked yet)") .. " on " .. resource.name
      end
    else
      text = text .. (sources.launch_text(item) or "no recipe or ore makes it")
    end
    lines[#lines + 1] = text
  end
  return lines
end

local ready = core_proto.prerequisites_done

-- The unresearched technology that unlocks a recipe for item (knowledge/tech's choice).
local function unlocking_tech(ctx, item)
  local names, seen = {}, {}
  for _, recipe in ipairs(ctx.index[item] or {}) do
    if usable(recipe) and makes(recipe, item) > 0 and not uses(recipe, item) and not (ctx.here and not ctx.here.recipe_ok(recipe)) then
      for _, name in ipairs(util.unlockers(recipe.name)) do
        if not seen[name] then seen[name] = true; names[#names + 1] = name end
      end
    end
  end
  return (techs.best(ctx.force, names))
end

local function tech_suggestions(force, goal)
  local found = {}
  local wanted = tostring(goal):lower():gsub("[%s_]", "-")
  for name, tech in pairs(force.technologies) do
    if tech.enabled and not tech.researched and name:find(wanted, 1, true) then found[#found + 1] = name end
  end
  table.sort(found)
  while #found > 8 do table.remove(found) end
  return found
end

-- goal -> technology to reach (or nil when nothing needs researching) and the item to plan making (or nil).
local function resolve(ctx, goal)
  local force = ctx.force
  if goal == nil then
    for _, pack in ipairs(labs.ladder()) do
      if pack ~= "military-science-pack" and ctx.index[pack] and not have_recipe_for(ctx, pack) then return resolve(ctx, pack) end
    end
    local silo = force.technologies[FINAL]
    if silo and not silo.researched then return silo, nil, FINAL end
    util.fail("Every science pack and the rocket silo are unlocked; call plan with a goal (a technology or an item)")
  end
  -- Some names are both a technology and an item (automation-science-pack, rocket-silo): plan both.
  local tech = force.technologies[goal]
  local is_item = (prototypes.item[goal] or prototypes.fluid[goal]) and (ctx.index[goal] or sources.launch_text(goal)) and true
  if tech and not tech.researched then return tech, is_item and goal or nil, goal end
  if tech and not is_item then util.fail(goal .. " is already researched") end
  if prototypes.item[goal] or prototypes.fluid[goal] then
    if have_recipe_for(ctx, goal) or not ctx.index[goal] then return nil, goal, goal end
    local unlock = unlocking_tech(ctx, goal)
    if not unlock then
      util.fail(techs.not_open_for(force, ctx.index[goal], goal) or "No technology left to research unlocks a recipe for " .. goal)
    end
    return unlock, goal, goal
  end
  local close = tech_suggestions(force, goal)
  util.fail("No technology or item called " .. tostring(goal) .. "." ..
    (#close > 0 and (" Technologies with that in the name: " .. table.concat(close, ", ") .. ".") or util.did_you_mean(goal)))
end

local function research_line(tech)
  local trigger = tech.prototype.research_trigger
  local text
  if trigger then
    text = tech.name .. ": unlocks when you " .. M.trigger_text(trigger)
  else
    local parts = {}
    for _, i in ipairs(tech.research_unit_ingredients) do parts[#parts + 1] = i.name end
    local minutes = tech.research_unit_count * tech.research_unit_energy / 3600
    text = tech.name .. ": " .. (#parts > 0 and (tech.research_unit_count .. " x (" .. table.concat(parts, " + ") .. ") in labs") or
      "in labs, no science packs") .. ", about " ..
      math.max(1, math.ceil(minutes)) .. " lab-minutes"
  end
  return text .. (ready(tech) and " (ready now)" or "")
end

-- For goals.lua, which plans from the same recipes.
M.recipe_for, M.usable, M.makes, M.uses, M.crafting_speed, M.resource_for = recipe_for, usable, makes, uses, crafting_speed, resource_for
M.enabled = enabled
M.machine_for, M.recipe_machine, M.miner_for, M.have_recipe_for = machine_for, recipe_machine, miner_for, have_recipe_for
M.recipe_fluids, M.boxes_fit, M.proto_boxes, M.bind_boxes, M.live_order = recipe_fluids, boxes_fit, proto_boxes, bind_boxes, live_order
-- `M.fuel_ok_for(force, surface, center, pins, memo)`: set by reach.lua when it loads (it requires plan, so plan can't require it):
-- a check that something obtainable on the surface fuels a burner machine.
-- With `surface`, machine_for passes over burner machines nothing obtainable there fuels, and machines whose
-- surface conditions it doesn't meet, for every caller (goals, cells, the plan tool, tools' messages) alike.
-- `pins` (a job's, sources.pinned): recipes and the fuel check read through them, its reach memo pins[`memo`].
function M.context(force, surface, center, pins, memo)
  -- (`machines`, `has` and `own`: what machine_for found, for this context's life.)
  local ctx = {force = force, index = INDEX, machines = {}, has = {}, own = {}, surface = surface, pins = pins}
  if surface and M.fuel_ok_for then ctx.fuel_ok = M.fuel_ok_for(force, surface, center, pins, memo or "reach_fuel") end
  return ctx
end

-- `here` (tools.lua's, from reach and imports, which plan can't require): {recipe_ok(recipe) (works on
-- this surface, in a machine that does), ready(ingredient) (an item or fluid that can be had here now),
-- possible(ingredient) (this surface can ever give it: imports.native), raw(item) (what to say for a raw
-- material instead of the standard text, or nil)}.
function M.run(rec, args, here)
  local e = rec.entity
  local force = e.force
  local ctx = M.context(force, e.surface)
  ctx.here = here
  ctx.made, ctx.made_order, ctx.raw, ctx.raw_order = {}, {}, {}, {}
  local tech, item, goal = resolve(ctx, args.goal)
  -- (Asked in items a second, or per minute: kept per minute inside.)
  local rate = args.per_second and args.per_second * 60 or args.per_minute or DEFAULT_RATE
  local path = tech and techs.path(tech) or {}

  -- Science packs the path needs, in total.
  local packs, pack_order = {}, {}
  local standing = path[1] and labs.standing(e.surface, force)[1]
  local drain = labs.drain(standing and standing.prototype)
  for _, t in ipairs(path) do
    if not t.prototype.research_trigger then
      for _, i in ipairs(t.research_unit_ingredients) do
        if not packs[i.name] then packs[i.name] = 0; pack_order[#pack_order + 1] = i.name end
        packs[i.name] = packs[i.name] + labs.packs(force, t.research_unit_count, i.amount, drain)
      end
    end
  end
  local pack_lines = {}
  for _, pack in ipairs(pack_order) do
    local can = have_recipe_for(ctx, pack)
    local unlock = not can and unlocking_tech(ctx, pack)
    local launch = not can and not ctx.index[pack] and sources.launch_text(pack)
    pack_lines[#pack_lines + 1] = pack .. ": " .. packs[pack] .. " needed" ..
      (can and "" or (", " .. (launch or "recipe unlocked by " .. (unlock and unlock.name or "nothing left to research")))) ..
      ", have " .. e.get_item_count(pack)
    expand(ctx, pack, rate, 0, {})
  end
  -- A goal material gets a production line too; a goal building is just crafted when it's unlocked.
  -- (A building asked without a rate isn't expanded: it is made once. Nor is what no recipe makes here.)
  local once = item and not packs[item] and ways.once(e, item, args.per_second or args.per_minute, M)
  if item and not packs[item] and not once then expand(ctx, item, rate, 0, {}) end
  -- Recipes planned that aren't unlocked yet: what to research for each (Obsidiax's iron-bacteria-raw:
  -- obsidiax-welcome), in the build lines and, with nothing else to research, as the next step.
  ctx.unlocks = {}
  local locked
  for i = #ctx.made_order, 1, -1 do
    local name = ctx.made_order[i]
    if not force.recipes[name].enabled then
      local unlock = techs.opening(ctx.force, name)
      ctx.unlocks[name] = unlock and techs.text(unlock)
      if ctx.unlocks[name] and not locked then locked = name end
    end
  end

  local below = not once and "build the machines below"
    or #ctx.made_order > 0 and ("build the machines below for the research and " .. once) or once

  -- The one next thing to do.
  local current = force.current_research
  local next_text, shut = nil, techs.shut(path)
  local first
  for _, t in ipairs(path) do if ready(t) then first = t; break end end
  if shut then
    next_text = techs.shut_text(shut)
  elseif not first and locked then
    next_text = "Unlock the recipe " .. locked .. ": research " .. ctx.unlocks[locked] .. ", then " .. below
  elseif not first and item and not ctx.index[item] and sources.launch_text(item) then
    next_text = item .. ": " .. sources.launch_text(item)
  elseif not first then
    next_text = "Nothing to research: " .. (once or "build the machines below to make " .. tostring(item or goal))
  elseif first.prototype.research_trigger then
    next_text = "Unlock " .. first.name .. ": " .. M.trigger_text(first.prototype.research_trigger)
  elseif current and current.name == first.name and util.labs_for(force, e.surface, first) > 0 then
    next_text = "The labs are researching " .. first.name .. " (" .. math.floor(force.research_progress * 100) ..
      "%): keep them stocked with science packs, and " .. below .. " meanwhile"
  else
    local missing, launch = {}, nil
    for _, i in ipairs(first.research_unit_ingredients) do
      if not have_recipe_for(ctx, i.name) then
        local text = not ctx.index[i.name] and sources.launch_text(i.name)
        if text then launch = launch or (i.name .. ": " .. text) else missing[#missing + 1] = i.name end
      end
    end
    if launch and #missing == 0 then
      next_text = launch
    elseif #missing > 0 then
      next_text = "Unlock the recipe for " .. table.concat(missing, ", ") .. " first"
    elseif util.labs_for(force, e.surface, first) == 0 then
      -- (No lab at all, or none that takes this research's packs: the one the force can make that does is named.)
      local lab, why = util.lab_to_make(force, e.surface, first)
      next_text = (labs.count(e.surface, e.force) > 0 and "No lab here takes the packs " .. first.name .. " needs. " or "") ..
        (lab and ("Build a " .. lab .. ", power or fuel it, put science packs in it, then research " .. first.name)
          or ("Research " .. first.name .. " can't be run yet: " .. why))
    else
      next_text = "Research " .. first.name .. " (research tool with technology " .. first.name .. "), and keep the labs stocked" ..
        (current and (" (the labs are on " .. current.name .. ", which isn't on the way)") or "")
    end
  end

  local research = {}
  for i, t in ipairs(path) do
    if i > RESEARCH_LIMIT then
      research[#research + 1] = "... and " .. (#path - RESEARCH_LIMIT) .. " more"
      break
    end
    research[#research + 1] = research_line(t)
  end
  return {goal = goal, next = next_text, research = #research > 0 and research or nil,
    science_packs = #pack_lines > 0 and pack_lines or nil, per_second = util.per_s(rate),
    build = build_lines(ctx), labs = labs.count(e.surface, e.force)}
end

return M
