-- Advice text: how to get a missing item, plant and import notes, research and lab notes, science-pack goal notes (no handlers).
local techs = require("scripts.knowledge.tech")
local protos = require("scripts.core.proto")
local util = require("scripts.core.util")
local words = require("scripts.words.init")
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
local ways = require("scripts.knowledge.ways")
local salvage = require("scripts.production.salvage")
local labs = require("scripts.core.labs")
local made_here = require("scripts.knowledge.made_here")
local M = {}
local plant_note -- (assigned below, after unlocked_by)

-- The technology to research for `recipe`, as text (knowledge/tech: never one that can't be), or nil.
local function unlocked_by(force, recipe)
  local tech = techs.opening(force, recipe)
  return tech and techs.text(tech)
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
    -- (The sources that surely give it first: not a nearer one that gives it now and then, peat for wood.)
    local sure = sources.by_yield(item, names)
    local ready = sure and jobs.nearest(e.surface, sure, home, nil, sources.REACH) or jobs.nearest(e.surface, names, home, nil, sources.REACH)
    if ready then return "mine it (" .. ready.name .. " near home)" end
    -- Only plants still growing: mined now they'd give nothing.
    local soon, plant = sources.grown_in(e.surface, names, home)
    if soon then return plant .. " near home gives it, ready in " .. math.ceil(soon / 60) .. " s: wait for it (remind_me)" end
  end
  local categories = e.prototype.crafting_categories or {}
  local machine, short, locked, locked_rank
  local names, everyday = ways.making(item)
  for n, rname in ipairs(names) do
    -- (An odd way is said only where no everyday one has anything to say.)
    if n > everyday and (machine or locked or short) then break end
    local recipe = e.force.recipes[rname]
    if handcraft.gives(recipe.prototype, item) and reach.surface_ok(recipe.prototype, e.surface) then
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
  return machine or locked or (short and ("not yet: " .. short)) or sources.launch_text(item) or "no recipe you can use here yet"
end
-- (Farms' "no more <seed>: <how>" and what farming lacks, said the same way.)
goals.how_to_get = function(rec, item) return how_to_get(rec, item, {}) end

-- For an item this surface can't give but another planet does: goals' NEEDS_IMPORT words ("needs X, which
-- can't be made on P: ask your owner to bring N (found on ...)"), else nil. `chk` reuses one checker.
local function import_note(rec, item, count, chk)
  local e = rec.entity
  chk = chk or imports.checker(e.force, e.surface, locate.home(rec))
  local planets = chk.import(item)
  return planets and imports.ask_text(item, chk.planet, math.max(1, count), planets) .. goals.outside.far_note(rec, item) or nil, chk
end

local trigger_text = plan.trigger_text

local missing_prerequisites = protos.missing_prerequisites

-- What an unknown technology name probably meant: small models asked for "red-science" and "lab" in circles.
local function not_a_technology(force, name)
  -- (A recipe's name, or an item made by a recipe of another name; not what the ground gives, that some recipe only leaves over.)
  local recipe = force.recipes[name] or (prototypes.item[name] and not sources.of(name)[1] and handcraft.item_recipe(force, name))
  if recipe and recipe.enabled then
    return name .. " isn't a technology: it's already unlocked, so craft it (or build it) instead"
  end
  if recipe then
    for tech_name, tech in pairs(force.technologies) do
      for _, effect in ipairs(tech.prototype.effects or {}) do
        if effect.type == "unlock-recipe" and effect.recipe == recipe.name then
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
  local standing = {table.unpack(labs.standing(e.surface, e.force))} -- (a copy: sorted below)
  if #standing == 0 or util.labs_for(e.force, e.surface, e.force.current_research) == 0 then
    -- (The lab the force can make that takes the current research's packs, by name.)
    local lab, why = util.lab_to_make(e.force, e.surface, e.force.current_research)
    return (#standing == 0 and "There's no lab: research only runs in a lab (powered or fueled) with science packs in it"
      or "None of your labs takes the packs this research needs") .. (lab and ("; build a " .. lab) or ("; " .. words.say(why)))
  end
  local status = defines.entity_status
  local no_power, no_fuel, no_packs = nil, nil, false
  -- (Nearest first: the one the advice names.)
  table.sort(standing, function(a, b)
    local da, db = util.distance(a.position, e.position), util.distance(b.position, e.position)
    if da ~= db then return da < db end
    return a.unit_number < b.unit_number
  end)
  for _, lab in ipairs(standing) do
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
    local ask = goals.fuel_ask(no_fuel.prototype, e.surface, e.force, home, rec)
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
-- inputs a goal here gives already or machines standing here make (knowledge/made_here; the owner asking for "the next pack"
-- after the first is automated gets the second: Lignumis's steam-science-pack after wood-science-pack), or nil, also while
-- it isn't known yet what the machines make.
local function first_pack(rec)
  local surface = rec.entity.surface
  local done = {}
  for _, goal in ipairs(goals.here(rec)) do
    if goals.gives(goal) then done[goal.item] = true end
  end
  for _, name in ipairs(labs.types()) do
    local proto = prototypes.entity[name]
    if labs.surface_fits(surface, proto) then
      for _, pack in ipairs(proto.lab_inputs or {}) do
        if not done[pack] then
          local made = made_here.of(surface, rec.entity.force, pack)
          if not made then return made == false and pack or nil end
        end
      end
    end
  end
end

-- What to do to automate `item` when it is a science pack no goal of this engineer and no machine here makes: call goal with it
-- (said where models look first: research, plan, goal's refusal of a technology). On a planet whose copper only a recycler
-- gives it says the goal runs the recycler prerequisites itself.
local function pack_goal_note(rec, item)
  local proto = prototypes.item[item or ""]
  if not (proto and labs.is_pack(item)) then return nil end
  for _, goal in ipairs(goals.here(rec)) do
    if goal.item == item and goal.status ~= "CANCELLED" then return nil end
  end
  local e = rec.entity
  -- (Not promised where no recipe of it works: Space Age's packs each want their own planet.)
  local why
  for _, name in ipairs(core_proto.recipes_making(item)) do
    local ok, not_here = reach.surface_ok(prototypes.recipe[name], e.surface)
    if ok then why = nil break end
    why = why or not_here
  end
  if why then return item .. " can't be made on " .. imports.planet_name(e.surface) .. " (" .. words.say(why) .. "): no goal here makes it." end
  if made_here.of(e.surface, e.force, item) ~= false then return nil end -- (made already, or not known yet)
  local text = "To automate " .. item .. ", call goal with item " .. item .. ": it researches and builds what it needs itself"
  -- (The sorting cell and what leads to it are red science's alone, and only where scrap and lightning are: goals_create.)
  local rctx = item == "automation-science-pack" and reach.context(e.force, e.surface, locate.home(rec), {fluids = true})
  if rctx and salvage.sort_here(rctx, e.surface) then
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
jobs.far_note = function(rec, item, need, plain) return goals.outside.far_note(rec, item, nil, plain, need) end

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
