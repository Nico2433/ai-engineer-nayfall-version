-- How an item can be had on a surface, apart from mining or picking it up: the one answer for goal's refusals, find and plan, so
-- that none of them says "by hand" or "explore" where something here makes it. (Requires nothing that requires plan: plan asks it.)
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local core_proto = require("scripts.core.proto")
local handcraft = require("scripts.core.handcraft")
local sources = require("scripts.knowledge.sources")

local M = {}

local RECYCLING = {recycling = true}

-- Whether the recipe prototype `proto` is an odd way to `item`, one nobody means who asks how it is made: recycling, emptying
-- a barrel, or making more of what it takes (kovarex).
local function odd(proto, item)
  if proto.subgroup.name == "empty-barrel" or proto.name:find("recycling", 1, true) or util.crafted_by(proto, RECYCLING) then return true end
  for _, i in ipairs(proto.ingredients) do
    if i.name == item then return true end
  end
  return false
end

-- The recipes that make `item`, the everyday ones first (the one of its name foremost), then the odd ones; and how many are
-- everyday.
function M.making(item)
  local names, odds = {}, {}
  for _, name in ipairs(core_proto.recipes_making(item)) do
    local list = odd(prototypes.recipe[name], item) and odds or names
    table.insert(list, name == item and 1 or #list + 1, name)
  end
  local everyday = #names
  for _, name in ipairs(odds) do names[#names + 1] = name end
  return names, everyday
end

-- The recipe that makes `item` (its main product) on the surface of the engineer `e`: {name, by_hand} of the first enabled one,
-- else {name, by_hand, locked = true} of the first one left to research; nil when none does. The recipe named after the item
-- comes first (else a foundry's casting, first by name, would stand for the ordinary one).
-- A recipe counts only where a hand or a machine that stands and runs on this surface makes it, as the goal's planner asks
-- (`planner`: knowledge/plan.lua, which requires this file).
function M.recipe(e, item, planner)
  local ctx, locked
  for _, name in ipairs({item, table.unpack((M.making(item)))}) do
    local own = e.force.recipes[name]
    local proto = own and own.prototype
    if proto and handcraft.gives(proto, item) and not proto.hidden and not util.crafted_by(proto, RECYCLING) and core_proto.surface_ok(proto, e.surface) then
      local how = {name = name, by_hand = handcraft.by_hand(own, e.prototype.crafting_categories) and true or false}
      local m = not how.by_hand
      if m then
        ctx = ctx or planner.context(e.force, e.surface)
        m = planner.recipe_machine(ctx, own)
      end
      if how.by_hand or m and m.built and core_proto.surface_ok(m.proto, e.surface) then
        if own.enabled then return how end
        how.locked = true
        locked = locked or how
      end
    end
  end
  return locked
end

-- Whether `item` is a thing that is put together: not dug as a resource, and some recipe has it as its own product, or
-- gives it beside another from solids that can be brought (jelly from jellynuts; no asteroid chunks).
-- (What ruins or rocks drop beside that doesn't make it the ground's.)
function M.manufactured(item)
  if not prototypes.item[item] then return false end
  for _, source in ipairs(sources.of(item)) do
    if prototypes.entity[source.name].type == "resource" then return false end
  end
  for _, name in ipairs(core_proto.recipes_making(item)) do
    local proto = prototypes.recipe[name]
    if not proto.hidden and not util.crafted_by(proto, RECYCLING) then
      local used, brought = false, true
      for _, i in ipairs(proto.ingredients) do
        used = used or i.name == item
        brought = brought and i.type == "item" and not prototypes.asteroid_chunk[i.name]
      end
      local main = proto.main_product
      if not used and (brought or main and main.name == item) then return true end
    end
  end
  return false
end

-- Why no recipe of `item` works on this surface, for what no ground gives either; nil when one does, or none makes it.
local function nowhere(e, item)
  if sources.of(item)[1] then return nil end
  local why
  for _, name in ipairs(core_proto.recipes_making(item)) do
    local proto = prototypes.recipe[name]
    if not proto.hidden and not util.crafted_by(proto, RECYCLING) then
      local ok, not_here = core_proto.surface_ok(proto, e.surface)
      if ok then return nil end
      why = why or not_here
    end
  end
  return why and (item .. " can't be made on " .. (e.surface.planet and e.surface.planet.name or e.surface.name) .. " (" .. words.say(why) .. ")")
end

-- What `plan` says of `item` in place of machines to build, or nil when it lists them: that no recipe of it works here; or, for
-- a building asked without a rate, that it is made once from its recipe.
function M.once(e, item, rate_asked, planner)
  local cant = nowhere(e, item)
  if cant then return cant end
  local proto = prototypes.item[item]
  if rate_asked or not (proto and proto.place_result) then return nil end
  local how = M.recipe(e, item, planner)
  if not how then return nil end
  local parts = {}
  for _, i in ipairs(e.force.recipes[how.name].ingredients) do parts[#parts + 1] = i.amount .. " " .. i.name end
  return "make " .. item .. " once from its recipe (" .. table.concat(parts, ", ") .. "), " ..
    (how.by_hand and "by hand (craft, or give gathers what it takes)" or "in a machine (recipes says which)")
end

-- The enabled recycling recipe that gives `item` out of something the ground here gives (`ground(item)`): {name, from}, or nil.
-- (Fulgora's scrap; not the recipes that take a crafted thing apart again.)
function M.recycled(force, surface, item, ground)
  for _, name in ipairs(core_proto.recipes_making(item)) do
    local own = force.recipes[name]
    local proto = own and own.prototype
    local i = proto and own.enabled and not proto.hidden and util.crafted_by(proto, RECYCLING) and #proto.ingredients == 1
      and proto.ingredients[1]
    if i and i.type == "item" and i.name ~= item and core_proto.surface_ok(proto, surface) and ground(i.name) then
      return {name = name, from = i.name}
    end
  end
end

-- The recipe of `item` that takes `item` itself and gives more of it (Gleba's pentapod egg): the first has to be brought. The
-- planner leaves such recipes out. {name, takes, gives}, or nil.
function M.seeded(surface, item)
  for _, name in ipairs(core_proto.recipes_making(item)) do
    local proto = prototypes.recipe[name]
    if not proto.hidden and not util.crafted_by(proto, RECYCLING) and core_proto.surface_ok(proto, surface) then
      local takes, gives = 0, 0
      for _, i in ipairs(proto.ingredients) do if i.name == item then takes = takes + i.amount end end
      for _, p in ipairs(proto.products) do if p.name == item then gives = gives + core_proto.average(p) end end
      if takes > 0 and gives > takes then return {name = name, takes = takes, gives = gives} end
    end
  end
end

return M
