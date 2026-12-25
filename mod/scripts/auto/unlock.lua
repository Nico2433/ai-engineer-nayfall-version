-- Research by doing: one executor for a trigger technology, shared by goals' research (cells.lua) and
-- keep-busy off Nauvis (autopilot's M.general). `advance` returns the next job, or nil and what it waits
-- for, and a code when it can't be done here: UNSUPPORTED (a trigger kind the engineer doesn't do, or an
-- entity it can't mine by hand), NOT_FOUND (nothing to mine within reach), NO_RECIPE (no recipe the engineer
-- can hand-craft makes the item), NO_SITE (nowhere legal to build it).
--
-- What the game credits by itself (probed on 2.1): the character's mining (the vault researched recycling).
-- What it doesn't: hand-crafting (job/crafts.lua has triggers.lua credit completed crafts) and buildings placed by script
-- (triggers.built, from jobs' place). So each kind is credited once. Codes add NO_INGREDIENT (an ingredient this
-- surface can't give now).
local util = require("scripts.core.util")
local crafts = require("scripts.job.crafts")
local handcraft = require("scripts.core.handcraft")
local core_names = require("scripts.core.names")
local plan = require("scripts.knowledge.plan")
local goals = require("scripts.production.goals")
local sources = require("scripts.knowledge.sources")
local triggers = require("scripts.job.triggers")
local jobs = require("scripts.job.jobs")
local claims = require("scripts.production.claims")
local techs = require("scripts.knowledge.tech")
local research_own = require("scripts.production.research_own")
local fluid_line = require("scripts.production.fluid_line")
local snapped = require("scripts.job.jobs_place_spot").snapped -- (where jobs' place puts a building asked for at a point)
local M = {}

local names_of = core_names.names_of

-- Whether the character mines `proto` by hand (sources.lua's rule): minable, no fluid, a resource only of
-- its own categories.
local function hand_minable(proto)
  local props = proto.mineable_properties
  if not (props and props.minable) or props.required_fluid then return false end
  if proto.type ~= "resource" then return true end
  local character = prototypes.entity.character
  return (character and character.resource_categories or {})[proto.resource_category] == true
end

local function mine(rec, tech, trigger, h)
  local e = rec.entity
  local center = h.search_center(rec)
  local names, cant = {}, {}
  for _, n in ipairs(names_of(trigger.entities or trigger.entity)) do
    local proto = prototypes.entity[n]
    if proto and hand_minable(proto) then names[#names + 1] = n
    elseif proto then cant[#cant + 1] = n end
  end
  if #names == 0 then
    return nil, (cant[1] or "it") .. " can't be mined by hand (" .. tech.name .. ")", "UNSUPPORTED"
  end
  -- A mature one of the trigger's entities is near home: the job mines one of that name, the nearest mature
  -- one when it starts (not necessarily this one), and after it the trigger is checked again. A resource
  -- tile isn't gone after one mining: there the job ends at its first product.
  local target = jobs.nearest(e.surface, names, e.position, nil, sources.REACH, nil, center)
  if target then
    local args = {name = target.name, home = util.pos(center)}
    if target.type == "resource" then args.count = 1 else args.targets = 1 end
    return {kind = "mine", args = args, describe = "mining " .. target.name .. " to unlock " .. tech.name}
  end
  local soon, plant = sources.grown_in(e.surface, names, center)
  if soon then return nil, plant .. " near home still growing, ready in " .. math.ceil(soon / 60) .. " s (to unlock " .. tech.name .. ")" end
  return nil, "no " .. table.concat(names, " or ") .. " within " .. sources.REACH .. " tiles of home (to unlock " .. tech.name .. ")", "NOT_FOUND"
end

local makes = handcraft.makes

-- Crafts by product: only what's still to be crafted (the trigger's count less the completed crafts already
-- credited and what's queued), ingredients gathered first.
local function craft(rec, w, tech, trigger, h)
  local e = rec.entity
  local item = names_of(trigger.item)[1]
  local recipe = item and handcraft.recipe_for(e, item)
  -- Smelted (steam power's 50 iron plates): furnaces make them, and the game counts those itself. That much more
  -- than is held is asked for until the technology is done.
  local smelt = not recipe and item and h.smelt_recipe(rec, item, 0, true)
  local short
  if smelt then
    -- (Enough to smelt it from for all that is still asked, or it is waited for for ever. The ingredient is asked about, not the
    -- plates: those held count nothing toward a trigger.)
    local ing, n = handcraft.ore_for(smelt, item, math.max(1, (trigger.count or 1) - triggers.progress(e.force, tech.name)))
    if not goals.can_have(rec, {[ing] = n}, h.gathers, h.search_center(rec)) then short = {bill = {[ing] = n}, tick = game.tick, ore = ing} end
  end
  if not short and not recipe and item and h.smelt_recipe(rec, item, 0) then
    local action, why = h.get_items(rec, w, {{item, e.get_item_count(item) + (trigger.count or 1)}}, "unlocking " .. tech.name)
    return action, why
  end
  -- Smelted from a plant's product the wild plants no longer give (Obsidiax's iron-rock-trees cut out): a farm for it, waited for, not NO_RECIPE.
  if not recipe and item then
    local ing = smelt and smelt.ingredients[1].name
    local plant = false
    for _, src in ipairs(ing and sources.of(ing) or {}) do
      local proto = prototypes.entity[src.name]
      if proto and proto.type == "plant" then plant = true end
    end
    if ing and plant then
      local origin = goals.any_player_goal(rec) and "PLAYER" or "AUTONOMOUS"
      local fg, why = goals.ensure_farm(rec, ing, 30, origin)
      if fg then return nil, "the farm " .. fg.id .. " is growing " .. ing .. " for the " .. item .. " that " .. tech.name .. " asks for" end
      if why then return nil, "no recipe the engineer can hand-craft makes " .. item .. " yet (" .. tech.name .. "): " .. ing .. " has no source left and no farm can be added: " .. tostring(why):sub(1, 200), "NO_RECIPE" end
    end
  end
  if short then
    rec.unlock_short = short
    return nil, item .. " for " .. tech.name .. " is smelted from " .. short.ore .. ", which can't be had here now: bring " ..
      short.bill[short.ore] .. " " .. short.ore .. " (plates don't count)", "NO_INGREDIENT"
  end
  if not recipe then return nil, "no recipe the engineer can hand-craft makes " .. tostring(item) .. " yet (" .. tech.name .. ")", "NO_RECIPE" end
  local queued = crafts.queued(rec, item)
  local remaining = (trigger.count or 1) - triggers.progress(e.force, tech.name) - queued
  if remaining <= 0 then return nil, "crafting " .. item .. " to unlock " .. tech.name end
  local times = math.ceil(remaining / math.max(makes(recipe, item), 0.001))
  local list, bill, wanted = {}, {}, {}
  for _, i in ipairs(recipe.ingredients) do
    if i.type ~= "item" then return nil, recipe.name .. " needs " .. i.name .. ", which isn't hand-crafted (" .. tech.name .. ")", "NO_RECIPE" end
    list[#list + 1] = {i.name, i.amount * times}
    bill[i.name] = i.amount * times
    wanted[#wanted + 1] = i.amount * times .. " " .. i.name
  end
  -- (What is held is made before anything more is fetched: the ground may not give the rest.)
  local held = math.min(handcraft.count(e, recipe), times)
  if held > 0 and not crafts.held(rec) then
    h.craft(rec, recipe.name, held)
    return nil, "crafting " .. held .. " " .. recipe.name .. " to unlock " .. tech.name
  end
  -- (Then only the next batch is fetched: a stack of each ingredient at most.)
  local batch = times
  for _, i in ipairs(recipe.ingredients) do
    batch = math.min(batch, math.max(1, math.floor(prototypes.item[i.name].stack_size / i.amount)))
  end
  if batch < times then
    times, list, bill, wanted = batch, {}, {}, {}
    for _, i in ipairs(recipe.ingredients) do
      list[#list + 1] = {i.name, i.amount * times}
      bill[i.name] = i.amount * times
      wanted[#wanted + 1] = i.amount * times .. " " .. i.name
    end
  end
  -- (What this surface can't give and too little of is held for: given up on, not waited for.)
  if not goals.can_have(rec, bill, h.gathers, h.search_center(rec)) then
    rec.unlock_short = {bill = bill, tick = game.tick}
    return nil, recipe.name .. " needs " .. table.concat(wanted, ", ") .. ", which can't be had here now (" .. tech.name ..
      "): bring them, or what they're made of", "NO_INGREDIENT"
  end
  -- (`keep`: the wood chopped for Lignumis's lumber went into the kit's magazines before the lumber was made, and was chopped again.)
  local action, waiting, busy = h.get_items(rec, w, list, "unlocking " .. tech.name, {keep = true})
  if busy then return action, waiting end
  h.craft(rec, recipe.name, times)
  return nil, "crafting " .. times .. " " .. recipe.name .. " to unlock " .. tech.name
end

-- A legal spot for `name`: an offshore pump at the shore spot nearest home over every fluid of a tile (fluid_line.pump_step:
-- stepped, warm, off claimed ground), anything else near home off resources and claimed areas (helpers.hand_spot).
-- {x, y, dir}, nil when there is none, or nil and true while the shores are still being read.
local function build_site(rec, name, helpers)
  local e = rec.entity
  local proto = prototypes.entity[name]
  if proto.type ~= "offshore-pump" then
    local p = helpers.hand_spot(rec, name)
    return p and {x = p.x, y = p.y, dir = 0}
  end
  local center = helpers.search_center(rec)
  local state = helpers.state(rec)
  local L = state.shore_search
  if not (L and L.name == name and L.surface == e.surface.name) then
    L = {name = name, surface = e.surface.name}
    state.shore_search = L
  end
  -- (What it keeps off is read once, as the search begins.)
  local spots = fluid_line.pump_step(L, "search", e.surface, e.force, {pump = name, home = center, avoid = not L.search and claims.keep_out(rec) or nil})
  if not spots then return nil, true end
  state.shore_search = nil
  for _, sp in ipairs(spots) do
    local p = snapped(proto, sp.position, sp.direction)
    if util.can_build(e.surface, e.force, name, p, sp.direction) then return {x = p.x, y = p.y, dir = sp.direction} end
  end
end

-- Builds the entity the trigger names: its placing item gathered (crafted) and placed at a legal spot
-- (kept in state while it's gathered for); triggers.built credits it once placed.
local function build(rec, w, tech, trigger, h)
  local e = rec.entity
  local name = names_of(trigger.entity)[1]
  local proto = name and prototypes.entity[name]
  local place = proto and proto.items_to_place_this and proto.items_to_place_this[1]
  local item = place and (place.name or place)
  if not item then return nil, tostring(name) .. " can't be placed (" .. tech.name .. ")", "UNSUPPORTED" end
  local s = h.state(rec)
  local spot = s.unlock_site
  if not (spot and spot.tech == tech.name and util.can_build(e.surface, e.force, name, spot, spot.dir)) then
    local p, looking = build_site(rec, name, h)
    if looking then return nil, "looking for a shore to build " .. name .. " on (" .. tech.name .. ")" end
    if not p then return nil, "nowhere legal near home to build " .. name .. " (" .. tech.name .. ")", "NO_SITE" end
    spot = {x = p.x, y = p.y, dir = p.dir, tech = tech.name}
    s.unlock_site = spot
  end
  local action, waiting, steps = h.place_all(rec, w, {{item, {position = {x = spot.x, y = spot.y}, direction = spot.dir}}}, nil,
    "unlocking " .. tech.name)
  if not steps then return action, waiting end
  if #steps == 0 then
    -- (Something of that name stands there already and the trigger didn't count it: another spot next time.)
    s.unlock_site = nil
    return nil, name .. " already stands at the spot for " .. tech.name .. "; looking for another"
  end
  return {kind = "steps", describe = "building a " .. name .. " to unlock " .. tech.name, args = {steps = steps}}
end

-- The next step toward `tech`'s research trigger (h: autopilot's helpers).
function M.advance(rec, w, tech, h)
  local trigger = tech.prototype.research_trigger
  if not trigger then return nil, tech.name .. " is researched in a lab", "UNSUPPORTED" end
  if trigger.type == "mine-entity" then return mine(rec, tech, trigger, h) end
  if trigger.type == "craft-item" then return craft(rec, w, tech, trigger, h) end
  if trigger.type == "build-entity" then return build(rec, w, tech, trigger, h) end
  return nil, tech.name .. " unlocks when you " .. plan.trigger_text(trigger) .. ", which the engineer doesn't do by itself", "UNSUPPORTED"
end

-- Works toward `tech`, which something waits for: of what is ready on the way to it (its own prerequisites researched), a
-- trigger technology is done by doing and one for the labs is queued. Returns the job, or nil and why it waits, naming that one.
function M.toward(rec, w, label, tech, h)
  local doing, lab
  for _, t in ipairs(techs.path(tech)) do
    local ready = true
    for _, before in pairs(t.prerequisites) do ready = ready and before.researched end
    if ready and t.prototype.research_trigger then doing = doing or t
    elseif ready then lab = lab or t end
  end
  if lab then research_own.queue(rec, lab) end
  if not doing then return nil, label .. ": waiting for " .. (lab or tech).name end
  local action, why = M.advance(rec, w, doing, h)
  return action, label .. ": waiting for " .. techs.text(doing) .. (why and ("; " .. why) or "")
end

-- The same for an item whose recipe no technology has opened yet.
function M.waits(rec, w, label, item, h)
  local tech = techs.opening(rec.entity.force, item)
  if not tech then return nil, label .. ": waiting for research" end
  return M.toward(rec, w, label, tech, h)
end

return M
