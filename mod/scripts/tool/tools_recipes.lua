-- Tools about recipes and items: recipes, items, craft.
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local core_proto = require("scripts.core.proto")
local locate = require("scripts.core.where")
local crafts = require("scripts.crew.crafts")
local gear = require("scripts.crew.gear_swap")
local gather = require("scripts.job.craft_gather")
local ammo_upgrade = require("scripts.combat.ammo_upgrade")
local jobs = require("scripts.job.jobs")
jobs.plan_fetch, jobs.craft_coming = gather.plan, gather.coming
jobs.plan_gather = gather.plan_list -- (clear's: what its plan is short of)
local sorted = require("scripts.core.sorted")
local plan = require("scripts.knowledge.plan")
local imports = require("scripts.knowledge.imports")
local reach = require("scripts.knowledge.reach")
require("scripts.combat.vehicle")
local common = require("scripts.tool.tools_common")
local tools = common.tools
local waiting_output = common.waiting_output
local FURTHER_RADIUS = common.FURTHER_RADIUS
local off_world = common.off_world
local advice = require("scripts.tool.tools_advice")
local plant_note = advice.plant_note
local sources = require("scripts.knowledge.sources")
local how_to_get = advice.how_to_get
local import_note = advice.import_note
local machine_category = advice.machine_category
tools.recipes = function(rec, args)
  local e = rec.entity
  -- An item this planet can't give but another does is an import, not local work.
  local import = type(args.item) == "string" and off_world(rec, args.item, nil, tonumber(args.count))
  if import then return {item = args.item, import = import, say = "Tell your owner: " .. import} end
  local categories = e.prototype.crafting_categories or {}
  local ctx, chk = {}, nil
  -- One recipe's entry (`product` the one asked for; nil when the recipe itself was named) and its rank:
  -- enabled, every input found here, a machine for it here (or by hand).
  local function entry(name, recipe, product)
    local ingredients, not_here = {}, nil
    for _, i in ipairs(recipe.ingredients) do
      ingredients[#ingredients + 1] = {name = i.name, amount = i.amount}
      -- An ingredient this planet never gives (Obsidiax's iron ore): said, so it isn't sought here.
      if i.type == "item" then
        local text
        text, chk = off_world(rec, i.name, chk)
        if text or not chk.native(i.name) then
          not_here = not_here or {}
          not_here[#not_here + 1] = i.name
        end
      end
    end
    local hand = handcraft.by_hand(recipe, categories)
    local machine
    if not hand then
      ctx.plan = ctx.plan or plan.context(e.force, e.surface)
      local m = plan.recipe_machine(ctx.plan, recipe)
      machine = m and m.built and reach.surface_ok(m.proto, e.surface) and m.proto.name or nil
    end
    -- (What one craft gives on average: a range's middle, a chance's share.)
    local makes
    if product then makes = core_proto.average(product)
    else
      makes = {}
      for _, p in ipairs(recipe.products) do makes[#makes + 1] = {name = p.name, amount = core_proto.average(p)} end
    end
    local o = {recipe = name, enabled = recipe.enabled, time = recipe.energy, ingredients = ingredients,
      makes = makes, handcraftable = hand,
      machine_only = not hand and machine_category(ctx, e.force, recipe, e.surface) or nil, machine = machine,
      can_craft_now = handcraft.count(e, recipe),
      not_found_on_this_planet = not_here}
    -- (At hand: crafted by hand, or its machine held or one of the force's within 64 tiles: usable right now.)
    local places = machine and prototypes.entity[machine].items_to_place_this
    local at_hand = hand or (machine and ((places and places[1] and e.get_item_count(places[1].name) > 0) or e.surface.count_entities_filtered{name = machine,
      force = e.force, position = e.position, radius = 64, limit = 1} > 0))
    local rank = (recipe.enabled and 8 or 0) + (not_here and 0 or 4) + ((hand or machine) and 2 or 0) + (at_hand and 1 or 0)
    return o, rank
  end
  local found, elsewhere = {}, 0
  for _, name in ipairs(type(args.item) == "string" and core_proto.recipes_making(args.item) or {}) do
    local recipe = e.force.recipes[name]
    -- (Only recipes whose surface conditions this surface meets.)
    for _, product in ipairs(recipe.products) do
      if product.name == args.item then
        if reach.surface_ok(recipe.prototype, e.surface) then found[#found + 1] = {name = name, product = product}
        else elsewhere = elsewhere + 1 end
        break
      end
    end
  end
  -- Every match ranked before the first five are kept (by name in a tie: the same in every game).
  local ranked = {}
  for _, f in ipairs(found) do
    local o, rank = entry(f.name, e.force.recipes[f.name], f.product)
    ranked[#ranked + 1] = {o = o, rank = rank}
  end
  table.sort(ranked, function(a, b)
    if a.rank ~= b.rank then return a.rank > b.rank end
    return a.o.recipe < b.o.recipe
  end)
  local out = {}
  for i = 1, math.min(#ranked, 5) do out[i] = ranked[i].o end
  -- Plant-sourced (gold-ore): the real path, whatever recipes there are.
  local plant = type(args.item) == "string" and plant_note(rec, args.item)
  if #out == 0 and plant then return {recipes = {}, note = plant} end
  local launch = #out == 0 and type(args.item) == "string" and sources.launch_text(args.item)
  if launch then return {recipes = {}, note = args.item .. ": " .. launch} end
  if #out == 0 and elsewhere > 0 then
    util.fail("No recipe for " .. tostring(args.item) .. " works on " .. imports.planet_name(e.surface) ..
      " (its " .. elsewhere .. " need another planet's conditions)")
  end
  if #out == 0 then
    -- A recipe's own name (iron-bacteria-raw): what it makes, from what, in what.
    local named = type(args.item) == "string" and e.force.recipes[args.item]
    if named and not named.hidden then
      local o = entry(args.item, named)
      return {recipes = {o}, note = args.item .. " is a recipe, not an item; it makes " ..
        table.concat((function()
          local names = {}
          for _, p in ipairs(o.makes) do names[#names + 1] = p.name end
          return names
        end)(), ", ") .. (reach.surface_ok(named.prototype, e.surface) and "" or ", but not on this planet")}
    end
    util.fail("No recipe makes " .. tostring(args.item) .. "." .. util.did_you_mean(args.item))
  end
  return {recipes = out, more = #ranked > 5 and (#ranked - 5) or nil, note = plant}
end

-- What players call kinds of items, for search ("weapon" -> guns, ammo, grenades, armor).
local ITEM_WORDS = {weapon = {"gun", "ammo", "capsule", "armor"}, weapons = {"gun", "ammo", "capsule", "armor"},
  guns = {"gun"}, ammunition = {"ammo"}, bullets = {"ammo"}, grenade = {"grenade", "capsule"}, grenades = {"grenade", "capsule"},
  armour = {"armor"}, vehicle = {"car", "tank", "locomotive", "wagon", "spidertron"}, vehicles = {"car", "tank", "locomotive", "wagon", "spidertron"},
  turret = {"turret"}, turrets = {"turret"}, belts = {"belt"}, pipes = {"pipe"}, poles = {"pole"}, science = {"science-pack"}}

-- Items players can have: not hidden, and not the blueprint parameter placeholders.
-- (A memo of prototypes only, made once per load; callers only read it.)
local listed
local function listed_items()
  if listed then return listed end
  -- (Each item's sort keys are read once: read in the comparison, thousands of items took over 60 ms.)
  local keys = {}
  for name, item in pairs(prototypes.item) do
    local sub = item.subgroup
    if not item.hidden and sub.name ~= "parameters" then
      keys[#keys + 1] = {item = item, name = name, group = item.group.order, sub = sub.order, order = item.order}
    end
  end
  table.sort(keys, function(a, b)
    if a.group ~= b.group then return a.group < b.group end
    if a.sub ~= b.sub then return a.sub < b.sub end
    if a.order ~= b.order then return a.order < b.order end
    return a.name < b.name
  end)
  local out = {}
  for i, k in ipairs(keys) do out[i] = k.item end
  listed = out
  return out
end

local ITEMS_LIMIT = 150

-- Items listed by group or search: the ones this planet can't give but another does go apart, as imports
-- ({name, found_on}), so they aren't taken for local work. `chk` is one imports.checker for the call.
local ELSEWHERE_NOTE = "can't be made on this planet: ask your owner to bring them (found_on says where)"
local function sort_out(rec, names)
  local here, elsewhere, chk = {}, {}, nil
  local e = rec.entity
  for _, name in ipairs(names) do
    chk = chk or imports.checker(e.force, e.surface, locate.home(rec))
    local planets = chk.import(name)
    if planets then elsewhere[#elsewhere + 1] = {name = name, found_on = planets}
    else here[#here + 1] = name end
  end
  return here, #elsewhere > 0 and elsewhere or nil
end

tools.items = function(rec, args)
  local items = listed_items()
  if args.group then
    local names, count = {}, 0
    for _, item in ipairs(items) do
      if item.group.name == args.group and count < ITEMS_LIMIT then
        names[#names + 1] = item.name
        count = count + 1
      end
    end
    if count == 0 then util.fail("No item group called " .. tostring(args.group) .. "; call items with no arguments for the groups") end
    local here, elsewhere = sort_out(rec, names)
    local local_ok, by_subgroup, subgroups = {}, {}, {}
    for _, name in ipairs(here) do local_ok[name] = true end
    for _, name in ipairs(names) do
      if local_ok[name] then
        local sub = prototypes.item[name].subgroup.name
        if not by_subgroup[sub] then by_subgroup[sub] = {}; subgroups[#subgroups + 1] = sub end
        table.insert(by_subgroup[sub], name)
      end
    end
    local out = {}
    for _, sub in ipairs(subgroups) do out[#out + 1] = {subgroup = sub, items = by_subgroup[sub]} end
    return {group = args.group, subgroups = #out > 0 and out or nil, elsewhere = elsewhere, elsewhere_note = elsewhere and ELSEWHERE_NOTE or nil}
  end
  if args.search then
    local words = {}
    for word in tostring(args.search):lower():gmatch("[%w%-]+") do
      for _, w in ipairs(ITEM_WORDS[word] or {word}) do words[#words + 1] = w end
    end
    local found = {}
    for _, item in ipairs(items) do
      local text = item.name .. " " .. item.type .. " " .. item.subgroup.name .. " " .. item.group.name
      for _, w in ipairs(words) do
        if text:find(w, 1, true) then
          if #found < ITEMS_LIMIT then found[#found + 1] = {name = item.name, type = item.type, group = item.group.name} end
          break
        end
      end
    end
    if #found == 0 then util.fail("No item matches " .. tostring(args.search) .. "." .. util.did_you_mean(args.search)) end
    local names = {}
    for _, f in ipairs(found) do names[#names + 1] = f.name end
    local here, elsewhere = sort_out(rec, names)
    local keep, out = {}, {}
    for _, name in ipairs(here) do keep[name] = true end
    for _, f in ipairs(found) do if keep[f.name] then out[#out + 1] = f end end
    return {found = #out > 0 and out or nil, elsewhere = elsewhere, elsewhere_note = elsewhere and ELSEWHERE_NOTE or nil}
  end
  local groups, order = {}, {}
  for _, item in ipairs(items) do
    local name = item.group.name
    local g = groups[name]
    if not g then
      g = {name = name, count = 0, subgroups = {}, seen = {}}
      groups[name] = g
      order[#order + 1] = g
    end
    g.count = g.count + 1
    if not g.seen[item.subgroup.name] then g.seen[item.subgroup.name] = true; table.insert(g.subgroups, item.subgroup.name) end
  end
  for _, g in ipairs(order) do g.seen = nil end
  return {groups = order}
end

-- Said with a craft of ammo when a better one for the same guns is held or can be had.
local function weaker_ammo(rec, args)
  local e = rec.entity
  local recipe = e.force.recipes[args.recipe]
  for _, p in ipairs(recipe and recipe.products or {}) do
    local item = p.type == "item" and prototypes.item[p.name]
    if item and item.type == "ammo" then
      local ctx = {cats = {[item.ammo_category.name] = true}, force = e.force, e = e, at = e.position}
      local better = ammo_upgrade.better_ammo(rec, ctx, p.name, (args.count or 1) * (p.amount or 1))
      if better then return better .. " does more than " .. p.name .. " in the same guns and can be had: craft that unless your owner wants " .. p.name .. "." end
    end
  end
end
local function craft(rec, args)
  local e = rec.entity
  local recipe = e.force.recipes[args.recipe]
  if not recipe then util.fail("Unknown recipe " .. args.recipe .. "." .. util.did_you_mean(args.recipe)) end
  -- The product as an import (Lignumis's iron plates): said only on a failure where the inventory can't cover
  -- the recipe either, so plates the owner brought are told research or craft into gears.
  local function away()
    for _, i in ipairs(recipe.ingredients) do
      if i.type == "item" and e.get_item_count(i.name) < i.amount then
        local product = recipe.prototype.main_product
        return product and product.type == "item" and off_world(rec, product.name, nil, (args.count or 1) * (product.amount or 1)) or nil
      end
    end
    return nil
  end
  if not recipe.enabled then util.fail(away() or (args.recipe .. " isn't researched yet")) end
  if not util.crafted_by(recipe, e.prototype.crafting_categories) then
    local import = away()
    if import then util.fail(import) end
    util.fail(args.recipe .. " needs a machine (" .. table.concat(util.categories(recipe), " or ") .. "), it can't be crafted by hand" ..
      (util.crafted_by(recipe, {smelting = true}) and ". To get some for your owner, call give with the item and count: it smelts them in a furnace first" or ""))
  end
  local wanted = args.count or 1
  crafts.unslot(e, args.recipe, wanted)
  -- (Not what the orders waiting already hold: the same craft asked twice needs its parts twice.)
  local function craftable()
    local low, high = 0, handcraft.count(e, args.recipe)
    if not crafts.ordered_away(rec, args.recipe, high) then return high end
    while low + 1 < high do
      local mid = math.floor((low + high) / 2)
      if crafts.ordered_away(rec, args.recipe, mid) then high = mid else low = mid end
    end
    return low
  end
  local can = craftable()
  -- What it wears counts when it may come off for this (crew/gear_swap.lua); when it may not and that is all there is, said.
  local worn = gear.ask(rec, args.recipe, wanted, args.worn)
  -- (Asked to use it and it may not: one is made from plates, fetched if need be, and the answer says why.)
  if worn and worn.why and can == 0 and args.worn ~= true then util.fail("Can't craft " .. args.recipe .. ": " .. gear.said(worn) .. ".") end
  local kept = args.worn == true and worn and worn.why and gear.said(worn) or nil
  local of_worn = worn and worn.n or 0
  can = math.max(can, of_worn)
  -- Short of materials: fetch them first (own, given, then the force's production), as one job that then crafts.
  local short, scanning, told
  local ordered = select(2, util.asking(rec)) == "owner"
  if can < wanted then
    -- (Only for what was asked is there a job_done to wait for: keep-busy's job, a block's, the kit's give way, as to any job asked for.)
    local busy = jobs.asked(rec)
    local steps
    local coming = gear.lending(rec, args.recipe, wanted, args.worn, function()
      local first = gather.coming(rec, recipe, wanted)
      if not first then steps, short, scanning, told = gather.plan(rec, recipe, wanted, busy, ordered, nil, true) end
      return first
    end)
    for _, step in ipairs(steps or {}) do
      if step.action == "craft" and step.recipe == recipe.name then step.worn = args.worn end
    end
    local looking = coming or scanning and next(scanning) ~= nil
    if (steps or looking) and busy then
      util.fail("A job is running (" .. (busy.describe or busy.kind or "job") .. "): call craft again after its job_done, it then fetches what " .. args.recipe .. " needs")
    elseif steps or looking then
      local started = steps and jobs.start(rec, "steps", {steps = steps, describe = "fetching what " .. args.recipe .. " needs, then crafting " .. wanted})
        or jobs.start(rec, "fetch_craft", {recipe = args.recipe, count = wanted, ordered = ordered, worn = args.worn})
      started.recipe, started.asked = args.recipe, wanted
      local seconds = handcraft.seconds(e, recipe, wanted)
      started.craft_time = seconds > 60 and handcraft.about(seconds) or nil
      started.note = "It lacked materials: " .. (coming and ("waiting for the " .. coming .. " being crafted, fetching the rest") or "fetching them") ..
        ", then crafting, as one job. Wait for its job_done; start nothing else." ..
        (steps and told and (" " .. told) or "") .. (kept and (" Not from what you wear: " .. kept .. ".") or "")
      return started
    end
  end
  -- (What the kit or keep-busy is crafting may hold what it lacks: that gives way.)
  if can < wanted and crafts.give_way_for(rec, args.recipe, wanted) then can = math.max(craftable(), of_worn) end
  if can == 0 then
    local import = away()
    if import then util.fail(import) end
    local missing = {}
    local waiting = waiting_output(rec, FURTHER_RADIUS)
    local chk, ctx, held = nil, {}, crafts.waiting_uses(rec)
    for _, i in ipairs(recipe.ingredients) do
      local have = math.max(0, e.get_item_count(i.name) - (held[i.name] or 0))
      if have < i.amount then
        local w = waiting[i.name]
        local how = w and (w.count .. " are ready in machines: take them from " .. geometry.short_text(w.at[1]) ..
          (#w.at > 1 and (" and " .. (#w.at - 1) .. " more") or "") .. " first")
        if not how and i.type == "item" then how, chk = import_note(rec, i.name, i.amount * wanted - have, chk) end
        how = how or how_to_get(rec, i.name, ctx)
        missing[#missing + 1] = i.name .. " (have " .. have .. ", need " .. i.amount .. " each; " .. how .. ")"
      end
    end
    -- (Raw materials behind a hand-craftable intermediate: named too, with where they could come from.)
    for _, item in ipairs(short and sorted.keys(short) or {}) do
      if #missing == 0 then
        missing[1] = item .. " (short " .. short[item] .. "; " .. how_to_get(rec, item, ctx) .. ")"
      end
    end
    util.fail("Can't craft " .. args.recipe .. ": missing " .. (#missing > 0 and table.concat(missing, ", ") or "intermediate items") ..
      (told and (". " .. told) or "") .. (kept and (". Not from what you wear: " .. kept) or ""))
  end
  -- (Not quiet: the AI's crafting always reports back.)
  local seconds = handcraft.seconds(e, recipe, math.min(wanted, can)) -- (before the order takes the ingredients)
  local _, started = crafts.order(rec, {recipe = args.recipe, count = math.min(wanted, can), by = "request", worn = args.worn})
  local note = started < wanted and "Only had ingredients for " .. started .. (told and (". " .. told) or "") or nil
  if kept then note = (note and (note .. ". ") or "") .. "Not from what you wear: " .. kept .. "." end
  if of_worn > 0 and not worn.why then
    note = (note and (note .. ". ") or "") .. "It takes what you wear: that comes off for it and goes back, or the new one goes on, when it ends."
  end
  return {crafting = started, recipe = args.recipe, asked = wanted, craft_time = seconds > 60 and handcraft.about(seconds) or nil,
    note = note}
end
tools.craft = function(rec, args)
  local better = weaker_ammo(rec, args) -- (before the craft spends anything)
  local out = craft(rec, args)
  if better and type(out) == "table" then out.better_ammo = better end
  return out
end
