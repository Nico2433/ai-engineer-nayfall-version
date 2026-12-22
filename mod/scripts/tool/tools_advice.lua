-- Advice text: how to get a missing item, plant and import notes, research and lab notes, science-pack goal notes (no handlers).
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local core_proto = require("scripts.core.proto")
local locate = require("scripts.core.where")
local jobs = require("scripts.job.jobs")
local power = require("scripts.knowledge.power")
local plan = require("scripts.knowledge.plan")
local goals = require("scripts.production.goals")
local imports = require("scripts.knowledge.imports")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local salvage = require("scripts.production.salvage")
local M = {}
local plant_note -- (assigned below, after unlocked_by)

-- The technology that unlocks `recipe` (the first by name), or nil.
local function unlocked_by(force, recipe)
  local found
  for name, tech in pairs(force.technologies) do
    if tech.enabled and not tech.researched and not tech.prototype.hidden and (not found or name < found) then
      for _, effect in ipairs(tech.prototype.effects or {}) do
        if effect.type == "unlock-recipe" and effect.recipe == recipe then found = name; break end
      end
    end
  end
  return found
end

-- The real path for an item that only comes from a plant here (reach.plant_hint), with the research that
-- unlocks the agricultural tower when it isn't unlocked yet; nil for anything else.
plant_note = function(rec, item, hint)
  local e = rec.entity
  hint = hint or (type(item) == "string" and reach.plant_hint(reach.context(e.force, e.surface, locate.home(rec)), item))
  if not hint then return nil end
  local text = sources.plant_text(item, hint)
  if not hint.tower_unlocked then
    local tech = unlocked_by(e.force, hint.tower)
    if tech then text = text .. " (research " .. tech .. " first: it unlocks the " .. hint.tower .. ")" end
  end
  return text
end

-- The category of a recipe's machine (plan.recipe_machine's pick among its categories), for messages.
-- `ctx` is a plan context made on first use (it indexes every recipe).

local function machine_category(ctx, force, recipe, surface)
  ctx.plan = ctx.plan or plan.context(force, surface)
  local _, category = plan.recipe_machine(ctx.plan, recipe)
  return category
end

-- How to get a missing ingredient, so the AI doesn't guess (small models think furnaces need bricks), from
-- what this planet really has (reach): a hand source near home, else a recipe that works here and whose
-- ingredients can be had here, else the research that unlocks one. Never an ore that isn't here.
-- `ctx` is shared across one call's ingredients.
local function how_to_get(rec, item, ctx)
  local e = rec.entity
  local home = locate.home(rec)
  ctx.reach = ctx.reach or reach.context(e.force, e.surface, home, {fluids = true})
  local names = sources.hand(item)
  if #names > 0 and sources.hand_near(e.surface, item, home) then
    local ready = jobs.nearest(e.surface, names, home, nil, sources.REACH)
    if ready then return "mine it (" .. ready.name .. " near home)" end
    -- Only plants still growing: mined now they'd give nothing.
    local soon, plant = sources.grown_in(e.surface, names, home)
    if soon then return plant .. " near home gives it, ready in " .. math.ceil(soon / 60) .. " s: wait for it (remind_me)" end
  end
  local categories = e.prototype.crafting_categories or {}
  local machine, short, locked, locked_rank
  for _, rname in ipairs(core_proto.recipes_making(item)) do
    local recipe = e.force.recipes[rname]
    local product = recipe.prototype.main_product
    if product and product.name == item and reach.surface_ok(recipe.prototype, e.surface) then
      local parts, lacking = {}, nil
      for _, i in ipairs(recipe.ingredients) do
        parts[#parts + 1] = i.amount .. " " .. i.name
        local got = i.type == "fluid" and reach.fluid_makeable(ctx.reach, i.name) or (i.type ~= "fluid" and reach.makeable(ctx.reach, i.name))
        if not lacking and not got then lacking = i.name end
      end
      local from = table.concat(parts, " + ")
      if not recipe.enabled then
        if not lacking then
          -- (Of those, one crafted by hand or in a machine the force can already build, then by name.)
          ctx.plan = ctx.plan or plan.context(e.force, e.surface)
          local m = not handcraft.by_hand(recipe, categories) and plan.recipe_machine(ctx.plan, recipe) or nil
          local rank = ((handcraft.by_hand(recipe, categories) or (m and m.built)) and "0" or "1") .. recipe.name
          local tech = (not locked_rank or rank < locked_rank) and unlocked_by(e.force, recipe.name)
          if tech then
            locked, locked_rank = "research " .. tech .. " for the recipe " .. recipe.name .. " (from " .. from .. ")", rank
          end
        end
      elseif lacking then
        short = short or (recipe.name .. " needs " .. lacking .. ", which can't be had here yet")
      else
        if handcraft.by_hand(recipe, categories) then return "craft it from " .. from end
        local smelted = util.crafted_by(recipe, {smelting = true})
        machine = machine or ((smelted and "smelt " or ("make it in a " .. machine_category(ctx, e.force, recipe, e.surface) .. " machine from ")) .. from ..
          (smelted and " in a furnace" or ""))
      end
    end
  end
  return machine or locked or (short and ("not yet: " .. short)) or "no recipe you can use here yet"
end
-- (Farms' "no more <seed>: <how>" and what farming lacks, said the same way.)
goals.how_to_get = function(rec, item) return how_to_get(rec, item, {}) end

-- For an item this surface can't give but another planet does: goals' NEEDS_IMPORT words ("needs X, which
-- can't be made on P: ask your owner to bring N (found on ...)"), else nil. `chk` reuses one checker.
local function import_note(rec, item, count, chk)
  local e = rec.entity
  chk = chk or imports.checker(e.force, e.surface, locate.home(rec))
  local planets = chk.import(item)
  return planets and imports.ask_text(item, chk.planet, math.max(1, count), planets) or nil, chk
end

local trigger_text = plan.trigger_text

local function missing_prerequisites(tech)
  local missing = {}
  for name, pre in pairs(tech.prerequisites) do if not pre.researched then missing[#missing + 1] = name end end
  table.sort(missing)
  return missing
end

-- What an unknown technology name probably meant: small models asked for "red-science" and "lab" in circles.
local function not_a_technology(force, name)
  local recipe = force.recipes[name]
  if recipe and recipe.enabled then
    return name .. " isn't a technology: it's already unlocked, so craft it (or build it) instead"
  end
  if recipe then
    for tech_name, tech in pairs(force.technologies) do
      for _, effect in ipairs(tech.prototype.effects or {}) do
        if effect.type == "unlock-recipe" and effect.recipe == name then
          return name .. " isn't a technology: research " .. tech_name .. " to unlock it"
        end
      end
    end
  end
  return "Unknown technology " .. name .. ". Technologies are named for what they unlock; science packs are items " ..
    "(red science is automation-science-pack, crafted by hand) that labs use up. Call research with no technology to list what's available"
end

-- Why research isn't moving, if it isn't: no lab, none powered or fueled, or none with science packs. A
-- burner lab (Lignumis's wood lab) is told the fuel this world gives it; an electric one steam power only
-- where water can be pumped here.
local function lab_note(rec)
  local e = rec.entity
  local labs = e.surface.find_entities_filtered{type = "lab", force = e.force, position = e.position, radius = 200}
  if #labs == 0 or util.labs_for(e.force, e.surface, e.force.current_research) == 0 then
    -- (The lab the force can make that takes the current research's packs, by name.)
    local lab, why = util.lab_to_make(e.force, e.surface, e.force.current_research)
    return (#labs == 0 and "There's no lab: research only runs in a lab (powered or fueled) with science packs in it"
      or "None of your labs takes the packs this research needs") .. (lab and ("; build a " .. lab) or ("; " .. why))
  end
  local status = defines.entity_status
  local no_power, no_fuel, no_packs = nil, nil, false
  for _, lab in ipairs(labs) do
    if lab.status == status.working then return nil end
    -- (A burner lab out of fuel says no_power too.)
    local burner = lab.prototype.burner_prototype ~= nil
    if lab.status == status.no_fuel or (burner and lab.status == status.no_power) then no_fuel = no_fuel or lab
    elseif lab.status == status.no_power then no_power = no_power or lab end
    no_packs = no_packs or lab.status == status.missing_science_packs
  end
  local home = locate.home(rec)
  if no_fuel then
    local fuel = goals.burner_fuel(no_fuel.prototype, e.surface, e.force, home)
    if fuel then return "Your " .. no_fuel.name .. " has no fuel: insert " .. fuel .. " into it, with science packs" end
    local ask = goals.fuel_ask(no_fuel.prototype, e.surface, e.force, home)
    return "Your " .. no_fuel.name .. " has no fuel, and nothing here burns in it yet" .. (ask and ("; it " .. ask) or "")
  end
  if no_power then
    -- (Water tiles near home, as reach counts them: not Obsidiax's lava or Fulgora's oil.)
    local water = sources.tiles_present(e.surface, "tile-fluid:water", power.tiles_of("water"), home)
    return "Your lab has no power: research needs it on an electric network" ..
      (water and " (steam power, poles to the lab)" or " (poles to a power source)") .. " with science packs in it"
  end
  if no_packs then
    local current = e.force.current_research
    local packs = {}
    for _, i in ipairs(current and current.research_unit_ingredients or {}) do packs[#packs + 1] = i.name end
    return "Your lab has no science packs: insert " .. (#packs > 0 and table.concat(packs, " and ") or "the science packs research needs") .. " into it"
  end
  return nil
end

-- A technology named for an item it unlocks: automating that item is a goal, which does the research itself.
local function automate_hint(tech)
  for _, effect in ipairs(tech.prototype.effects or {}) do
    local recipe = effect.type == "unlock-recipe" and prototypes.recipe[effect.recipe]
    for _, product in ipairs(recipe and recipe.products or {}) do
      if product.type == "item" and product.name == tech.name then
        return "To automate " .. product.name .. ", call goal with item " .. product.name .. "; it does this research itself."
      end
    end
  end
end

-- The science pack to name next: the first input of the first lab type that fits the surface (vanilla's first), skipping the
-- inputs whose goal here is already COMPLETE (the owner asking for "the next pack" after the first is automated gets the
-- second: Lignumis's steam-science-pack after wood-science-pack), or nil.
local function first_pack(rec)
  local surface = rec.entity.surface
  local names = {}
  for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do names[#names + 1] = name end
  table.sort(names, function(a, b) if (a == "lab") ~= (b == "lab") then return a == "lab" end return a < b end)
  local done = {}
  for _, goal in ipairs(goals.list(rec.id)) do
    if goal.status == "COMPLETE" and goal.surface == surface.name then done[goal.item] = true end
  end
  for _, name in ipairs(names) do
    local proto = prototypes.entity[name]
    local fits = true
    for _, c in ipairs(proto.surface_conditions or {}) do
      local ok, value = pcall(surface.get_property, c.property)
      if ok and value and ((c.min and value < c.min) or (c.max and value > c.max)) then fits = false end
    end
    if fits then
      for _, pack in ipairs(proto.lab_inputs or {}) do
        if not done[pack] then return pack end
      end
    end
  end
end

-- What to do to automate `item` when it is a science pack no goal of this engineer makes here: call goal with it (said where
-- models look first: research, plan, goal's refusal of a technology). On a planet whose copper only a recycler gives it
-- says the goal runs the recycler prerequisites itself.
local function pack_goal_note(rec, item)
  local proto = prototypes.item[item or ""]
  local is_pack = false
  for _, lab in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do
    for _, pack in pairs(lab.lab_inputs or {}) do if pack == item then is_pack = true end end
  end
  if not (proto and is_pack) then return nil end
  for _, goal in ipairs(goals.list(rec.id)) do
    if goal.item == item and goal.status ~= "CANCELLED" and goal.surface == rec.entity.surface.name then return nil end
  end
  local e = rec.entity
  local text = "To automate " .. item .. ", call goal with item " .. item .. ": it researches and builds what it needs itself"
  local rctx = reach.context(e.force, e.surface, locate.home(rec), {fluids = true})
  if salvage.sort_route(reach.recycle_for(rctx, "copper-plate") or reach.recycle_for(rctx, "copper-plate", true), true) then
    text = text .. ", the recycler prerequisites too (mining the vault, a lightning-powered recycler, electronics, the lab, automation), " ..
      "then a sorting cell and an assembler"
  end
  return text .. "; don't mine, craft or research by hand first."
end

-- goal's refusal for a technology named as the item (a small model sent "obsidiax-welcome"): how it unlocks, and
-- the items to ask for instead.
local function technology_not_item(tech)
  local unlocks, seen = {}, {}
  for _, effect in ipairs(tech.prototype.effects or {}) do
    local recipe = effect.type == "unlock-recipe" and prototypes.recipe[effect.recipe]
    for _, product in ipairs(recipe and recipe.products or {}) do
      if product.type == "item" and not seen[product.name] and #unlocks < 4 then
        seen[product.name] = true
        unlocks[#unlocks + 1] = product.name
      end
    end
  end
  local text = tech.name .. " is a technology, not an item: "
  local trigger = tech.prototype.research_trigger
  if tech.researched then
    text = text .. "it's already researched"
  elseif trigger then
    text = text .. "it unlocks when you " .. trigger_text(trigger) .. " (the research tool lists triggers)"
  else
    local packs = {}
    for _, i in ipairs(tech.research_unit_ingredients) do packs[#packs + 1] = i.name end
    text = text .. "labs research it with " .. table.concat(packs, " and ") ..
      " (to automate a science pack, call goal with that item; research with technology " .. tech.name .. " starts it)"
  end
  if #unlocks > 0 then
    text = text .. "; to automate what it unlocks (" .. table.concat(unlocks, ", ") .. "), call goal with that item"
  end
  return text
end

-- give's "can't get or make it" failure (only that one) says who can bring it, as goals do: jobs.lua uses
-- this hook, so the wording lives in one place.
jobs.import_note = function(rec, item, count) return (import_note(rec, item, count)) end

M.plant_note = plant_note
M.how_to_get = how_to_get
M.import_note = import_note
M.machine_category = machine_category
M.first_pack = first_pack
M.pack_goal_note = pack_goal_note
M.lab_note = lab_note
M.technology_not_item = technology_not_item
M.not_a_technology = not_a_technology
M.missing_prerequisites = missing_prerequisites
M.automate_hint = automate_hint
return M
