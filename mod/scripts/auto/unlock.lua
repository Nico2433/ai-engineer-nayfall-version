-- Research by doing: one executor for a trigger technology, shared by goals' research (cells.lua) and
-- keep-busy off Nauvis (autopilot's M.general). `advance` returns the next job, or nil and what it waits
-- for, and a code when it can't be done here: UNSUPPORTED (a trigger kind the engineer doesn't do, or an
-- entity it can't mine by hand), NOT_FOUND (nothing to mine within reach), NO_RECIPE (no recipe the engineer
-- can hand-craft makes the item), NO_SITE (nowhere legal to build it).
--
-- What the game credits by itself (probed on 2.1): the character's mining (the vault researched recycling).
-- What it doesn't: hand-crafting (triggers.update credits completed crafts) and buildings placed by script
-- (triggers.built, from jobs' place). So each kind is credited once. Codes add NO_INGREDIENT (an ingredient this
-- surface can't give now).
local util = require("scripts.core.util")
local plan = require("scripts.knowledge.plan")
local goals = require("scripts.production.goals")
local sources = require("scripts.knowledge.sources")
local triggers = require("scripts.job.triggers")
local jobs = require("scripts.job.jobs")
local reach = require("scripts.knowledge.reach")
local fluid_line = require("scripts.production.fluid_line")
local M = {}

local function names_of(x)
  if type(x) == "string" then return {x} end
  if type(x) ~= "table" then return {} end
  if x.name then return {x.name} end
  local out = {}
  for _, v in ipairs(x) do out[#out + 1] = type(v) == "table" and (v.name or v[1]) or v end
  return out
end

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

-- The recipe the engineer hand-crafts `item` with: its own-named one when enabled and hand-craftable, else
-- the first such recipe by name making it.
local function hand_recipe(e, item)
  local categories = e.prototype.crafting_categories or {}
  local function ok(r) return r and r.enabled and not r.hidden and util.crafted_by(r, categories) end
  if ok(e.force.recipes[item]) then return e.force.recipes[item] end
  local best
  for name, r in pairs(e.force.recipes) do
    if ok(r) and (not best or name < best.name) then
      for _, p in ipairs(r.products) do
        if p.type == "item" and p.name == item then best = r; break end
      end
    end
  end
  return best
end

local makes = triggers.makes

-- Crafts by product: only what's still to be crafted (the trigger's count less the completed crafts already
-- credited and what's queued), ingredients gathered first.
local function craft(rec, w, tech, trigger, h)
  local e = rec.entity
  local item = names_of(trigger.item)[1]
  local recipe = item and hand_recipe(e, item)
  -- Smelted (steam power's 50 iron plates): furnaces make them, and the game counts those itself. That much more
  -- than is held is asked for until the technology is done.
  if not recipe and item and h.smelt_recipe(rec, item, 0) then
    local action, why = h.get_items(rec, w, {{item, e.get_item_count(item) + (trigger.count or 1)}}, "unlocking " .. tech.name)
    return action, why
  end
  -- Smelted from a plant's product the wild plants no longer give (Obsidiax's iron-rock-trees cut out): a farm for it, waited for, not NO_RECIPE.
  if not recipe and item then
    local r = h.smelt_recipe(rec, item, 0, true)
    local ing = r and r.ingredients[1].name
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
  if not recipe then return nil, "no recipe the engineer can hand-craft makes " .. tostring(item) .. " yet (" .. tech.name .. ")", "NO_RECIPE" end
  local queued = 0
  if e.crafting_queue_size > 0 then
    for _, q in ipairs(e.crafting_queue) do
      local r = prototypes.recipe[q.recipe]
      if r then queued = queued + q.count * makes(r, item) end
    end
  end
  local remaining = (trigger.count or 1) - triggers.progress(e.force, tech.name) - queued
  if remaining <= 0 then return nil, "crafting " .. item .. " to unlock " .. tech.name end
  local times = math.ceil(remaining / math.max(makes(recipe, item), 0.001))
  local list = {}
  local ctx
  for _, i in ipairs(recipe.ingredients) do
    if i.type ~= "item" then return nil, recipe.name .. " needs " .. i.name .. ", which isn't hand-crafted (" .. tech.name .. ")", "NO_RECIPE" end
    list[#list + 1] = {i.name, i.amount * times}
    -- (An ingredient this surface can't give now, and too few held: given up on, not waited for.)
    if e.get_item_count(i.name) < i.amount * times then
      ctx = ctx or reach.context(e.force, e.surface, h.search_center(rec))
      ctx.farmed = goals.farmed_items(rec)
      if not reach.makeable(ctx, i.name) then
        return nil, recipe.name .. " needs " .. i.name .. ", which can't be had here now (" .. tech.name .. ")", "NO_INGREDIENT"
      end
    end
  end
  local action, waiting, busy = h.get_items(rec, w, list, "unlocking " .. tech.name)
  if busy then return action, waiting end
  h.craft(rec, recipe.name, times)
  return nil, "crafting " .. times .. " " .. recipe.name .. " to unlock " .. tech.name
end

-- Where jobs' place puts a building asked for at `p` (its center snapped to the tile grid by its size).
local function snapped(proto, p, dir)
  local tw, th = proto.tile_width, proto.tile_height
  if dir % 2 == 1 then tw, th = th, tw end
  local function snap(v, size) return size % 2 == 0 and math.floor(v + 0.5) or math.floor(v) + 0.5 end
  return {x = snap(p.x, tw), y = snap(p.y, th)}
end

-- A legal spot for `name`: an offshore pump at the shore spot nearest home over every fluid of a tile
-- (fluid_line's search rings: nearest first, ties by x, y, direction), anything else near home off
-- resources and planned areas (helpers.hand_spot). {x, y, dir} or nil.
local function build_site(rec, name, helpers)
  local e = rec.entity
  local proto = prototypes.entity[name]
  if proto.type ~= "offshore-pump" then
    local p = helpers.hand_spot(rec, name)
    return p and {x = p.x, y = p.y, dir = 0}
  end
  local center = helpers.search_center(rec)
  local fluids, seen = {}, {}
  for _, t in pairs(prototypes.tile) do
    if t.fluid and not seen[t.fluid.name] then seen[t.fluid.name] = true; fluids[#fluids + 1] = t.fluid.name end
  end
  table.sort(fluids)
  local spots = {}
  for _, fluid in ipairs(fluids) do
    for _, sp in ipairs(fluid_line.pump_spots(e.surface, e.force, {fluid = fluid, pump = name, home = center, avoid = {}})) do
      spots[#spots + 1] = sp
    end
  end
  table.sort(spots, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    if a.position.y ~= b.position.y then return a.position.y < b.position.y end
    return a.direction < b.direction
  end)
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
    local p = build_site(rec, name, h)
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

return M
