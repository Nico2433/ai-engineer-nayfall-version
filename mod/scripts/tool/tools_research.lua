-- Tools about research and the plan: research, plan.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local locate = require("scripts.core.where")
local power = require("scripts.knowledge.power")
local plan = require("scripts.knowledge.plan")
local goals = require("scripts.production.goals")
local research_own = require("scripts.production.research_own")
local imports = require("scripts.knowledge.imports")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local labs = require("scripts.core.labs")
local common = require("scripts.tool.tools_common")
local trigger_text = plan.trigger_text
local tools = common.tools
local advice = require("scripts.tool.tools_advice")
local first_pack = advice.first_pack
local pack_goal_note = advice.pack_goal_note
local lab_note = advice.lab_note
local not_a_technology = advice.not_a_technology
local missing_prerequisites = advice.missing_prerequisites
local automate_hint = advice.automate_hint
tools.research = function(rec, args)
  local hint
  local force = rec.entity.force
  if args.technology then
    local tech = force.technologies[args.technology]
    if not tech then util.fail(not_a_technology(force, args.technology)) end
    if tech.researched then util.fail(args.technology .. " is already researched") end
    hint = automate_hint(tech)
    local missing = missing_prerequisites(tech)
    if #missing > 0 then
      util.fail(args.technology .. " needs " .. table.concat(missing, ", ") .. " first" .. (hint and (". " .. hint) or ""))
    end
    local trigger = tech.prototype.research_trigger
    if trigger then
      util.fail(args.technology .. " isn't researched in labs; it unlocks when you " .. trigger_text(trigger) ..
        (hint and (". " .. hint) or ""))
    end
    -- (Asked for: theirs from here, even where the engineer had queued it itself.)
    research_own.theirs(force, args.technology)
    local queued = false
    for _, t in ipairs(force.research_queue) do queued = queued or t.name == args.technology end
    if not (queued or force.add_research(tech)) then util.fail("Can't start researching " .. args.technology) end
  end
  local current = force.current_research
  local available, by_doing = {}, {}
  for name, tech in pairs(force.technologies) do
    if tech.enabled and not tech.researched and #missing_prerequisites(tech) == 0 then
      local trigger = tech.prototype.research_trigger
      if trigger then by_doing[#by_doing + 1] = name .. ": " .. trigger_text(trigger)
      elseif #available < 15 then available[#available + 1] = name end
    end
  end
  table.sort(available)
  table.sort(by_doing)
  -- (The lab types makeable on this planet, by their own names: Lignumis's is the wood-lab, not the vanilla lab. And how many labs stand.)
  local e = rec.entity
  local types = util.makeable_labs(force, e.surface)
  local own = labs.count(e.surface, force)
  return {current = current and current.name or nil, progress = current and math.floor(force.research_progress * 100) or nil,
    available_in_labs = #available > 0 and available or nil, unlock_by_doing = #by_doing > 0 and by_doing or nil,
    lab_types_here = #types > 0 and types or nil, labs_built = own, automate = hint, first_pack_goal = pack_goal_note(rec, first_pack(rec)),
    note = current and lab_note(rec) or nil}
end

-- The plan for this planet: recipes that work here (and in a machine that does), ingredients this surface
-- gives first, and raw materials said as they are here: what's near home, or an import.
tools.plan = function(rec, args)
  local e = rec.entity
  local surface, home = e.surface, locate.home(rec)
  local chk = imports.checker(e.force, surface, home)
  local rctx = reach.context(e.force, surface, home)
  local hand = e.prototype.crafting_categories or {}
  local machines_ok = {}
  local function category_ok(c)
    if machines_ok[c] == nil then
      machines_ok[c] = false
      for _, p in pairs(prototypes.get_entity_filtered({{filter = "crafting-category", crafting_category = c}})) do
        if p.type ~= "character" and reach.surface_ok(p, surface) then machines_ok[c] = true; break end
      end
    end
    return machines_ok[c]
  end
  local here = {}
  function here.recipe_ok(recipe)
    if not reach.surface_ok(recipe, surface) then return false end
    if handcraft.by_hand(recipe, hand) then return true end
    for _, c in ipairs(util.categories(recipe)) do if category_ok(c) then return true end end
    return false
  end
  local fctx = reach.context(e.force, surface, home, {fluids = true})
  function here.ready(i)
    if i.type == "fluid" then return reach.fluid_makeable(fctx, i.name) end
    return reach.makeable(fctx, i.name)
  end
  -- (The same rule as imports: what this surface can ever give.)
  function here.possible(i) return chk.native((i.type == "fluid" and "f:" or "") .. i.name) end
  -- Whether the engineer's surface gives `item` at home straight from the ground or from living things (a patch, trees, grown
  -- plants near home): plan.lua takes that route before a recipe that makes it from something else.
  function here.local_route(item)
    if not prototypes.item[item] then return false end
    local names = {}
    for _, s in ipairs(sources.of(item)) do names[#names + 1] = s.name end
    -- (Only good sources: a by-product by chance isn't a route, sources.by_yield.)
    local good = {}
    for _, name in ipairs(sources.by_yield(item, names) or names) do good[name] = true end
    for _, s in ipairs(sources.of(item)) do
      if good[s.name] and reach.present(rctx, s.name) then
        if s.hand then return true end -- (hand-minable: a patch, trees, grown plants)
        local proto = prototypes.entity[s.name]
        if s.resource and proto then
          -- (Not minable by hand: a drill the force can make that works here and mines it.)
          for _, d in ipairs(reach.drills(proto.resource_category)) do
            if reach.surface_ok(prototypes.entity[d.entity], surface) and reach.makeable(rctx, d.item) then return true end
          end
        end
      end
    end
    -- (Or a plant route: reach's farming path for what living things give.)
    return reach.plant_hint(rctx, item) ~= nil
  end
  function here.present(name) return reach.present(rctx, name) end
  function here.raw(item)
    if not prototypes.item[item] then
      -- (Fluids: water only from water tiles near home; others as the plan says.)
      if item == "water" and not sources.tiles_present(surface, "tile-fluid:water", power.tiles_of("water"), home) then
        return "no water near home"
      end
      return nil
    end
    local planets = chk.import(item)
    if planets then return "can't be made on " .. chk.planet .. ": ask your owner to bring it (found on " .. table.concat(planets, ", ") .. ")" ..
      goals.outside.far_note(rec, item) end
    local other
    for _, s in ipairs(sources.of(item)) do
      -- (A patch near home: drills, as the plan says.)
      if s.resource and reach.present(rctx, s.name) then return nil end
      if not s.resource and not other and reach.present(rctx, s.name) then other = s end
    end
    if other then
      local t = prototypes.entity[other.name].type
      if t == "tree" then
        if item == "wood" then return nil end
        return "chop " .. other.name .. " near home"
      end
      if t == "plant" then return "harvest grown " .. other.name .. " near home" end
      return "gather from " .. other.name .. " near home"
    end
    return chk.native(item) and "none near home yet" or ("not found on " .. chk.planet)
  end
  -- What a standing goal has chosen is what's planned with: read from the goals, never searched for here.
  local chosen
  function here.chosen(item)
    chosen = chosen or goals.chosen_recipes(rec)
    return chosen[item]
  end
  local out = plan.run(rec, args, here)
  -- (With no goal asked, the plan's own default: a pack whose goal is COMPLETE already has none to add.)
  -- (What only a launch gives is no goal's to automate.)
  if type(out) == "table" and (type(args.goal) == "string" or type(out.goal) == "string") and not sources.launch_text(args.goal or out.goal) then
    out.automate_with = pack_goal_note(rec, args.goal or out.goal)
  end
  return out
end
