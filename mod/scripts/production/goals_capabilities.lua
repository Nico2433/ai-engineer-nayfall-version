-- Power sources, the cell kit, fuel and what a goal's tasks need (the fluid shapes: goals_fluid.lua).
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local sorted = require("scripts.core.sorted")
local handcraft = require("scripts.core.handcraft")
local copies = require("scripts.core.copy")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")

local piped = require("scripts.production.piped_column")
local pipe_net = require("scripts.production.pipe_net")

local P = {}

function P.init(M, shared)
  local round = shared.round

  local function power_filter(force, near)
    return {position = near, radius = 256, force = force, type = {"generator", "solar-panel", "electric-energy-interface", "burner-generator"}}
  end
  local function power_sources(surface, force, near) return surface.find_entities_filtered(power_filter(force, near)) end

  M.power_sources = power_sources

  function M.has_power(surface, force, near)
    local filter = power_filter(force, near)
    filter.limit = 1
    return surface.count_entities_filtered(filter) > 0
  end

  local executor = shared.executor

  -- Adds to plan `p` the supply cell for each fluid its piped machines take and no line can be joined for (g.supply): its
  -- recipe entry (first: the rest stand on it) and what it takes among the raws.
  function M.add_supply(g, p)
    if not g.supply then return end
    local wanted = {}
    for _, e in ipairs(p.recipes) do
      local fluid = e.machine and piped.fluid(e.machine)
      if fluid and not g.joinable(e.machine) then
        local s = g.supply(fluid)
        local d = s and pipe_net.demand(prototypes.entity[e.machine], fluid, s.temperature)
        wanted[fluid] = (wanted[fluid] or 0) + (d or 0) * (e.count or 1)
      end
    end
    for _, fluid in ipairs(sorted.keys(wanted)) do
      local s = g.supply(fluid)
      -- (One supply machine a column: more than it gives is left to a line of the owner's.)
      if s and wanted[fluid] <= s.yield * s.speed / s.energy then
        local crafts = wanted[fluid] / s.yield * 60 -- (a minute)
        table.insert(p.recipes, 1, {recipe = s.recipe, item = fluid, supply = true, category = s.category, machine = s.machine,
          machine_type = "furnace", count = 1, rate = wanted[fluid] * 60, crafts = crafts, energy = s.energy, ingredients = 1,
          items_in = 1, items_list = {{name = s.ingredient, amount = s.amount}}, outs = {}, ins = {}})
        p.raw[#p.raw + 1] = {item = s.ingredient, rate = crafts * s.amount, source = g.source(s.ingredient)}
      end
    end
  end

  -- Whether a machine runs on electricity (a made-up machine in a test graph counts as electric).
  local function electric(machine)
    local proto = machine and prototypes.entity[machine]
    if not proto then return true end
    return proto.electric_energy_source_prototype ~= nil
  end

  -- Whether an item's recipe is enabled now, or one that the force has yet to research makes it.
  local function obtainable(force, item)
    return handcraft.enabled_for(force, item) ~= nil
  end

  -- The parts each cell of a goal is built from. Goals with an electric machine use the vanilla ones (an
  -- electric inserter, a small pole, a wooden chest, long-handed inserters over a parts belt). Goals whose
  -- machines all burn fuel use what this world has: its burner inserter, any chest, no pole, so they work
  -- where electricity is out of reach (Lignumis: bricks from stone furnaces, burner inserters, wooden chests).
  local VANILLA_KIT = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"}

  M.VANILLA_KIT = VANILLA_KIT

  -- `step` (a table the caller keeps in storage): the kit is made over several calls, nil until done (the prototypes' part first,
  -- then one chest's makeable check a call: cold, each reads recipes), the same answer as without it.
  function M.cell_kit(force, electric_machines, rctx, step)
    -- (A copy: goals keep it in storage, where one table shared by them all is told apart from a loaded save's.)
    if electric_machines then return copies.shallow(VANILLA_KIT) end
    local inserter, long, chest
    local chests = {}
    if step and step.chests then inserter, long, chests = step.inserter, step.long, step.chests end
    if not (step and step.chests) then
    -- (The items placing an inserter or a container, by the game's own filter: a walk over every item read each one's
    -- place_result, 2-5 ms cold.)
    local found = {}
    for _, t in ipairs({"inserter", "container"}) do
      for name, item in pairs(prototypes.get_item_filtered{{filter = "place-result", elem_filters = {{filter = "type", type = t}}}}) do found[name] = item end
    end
    for name, item in pairs(found) do
      local e = item.place_result
      if e and not item.hidden and obtainable(force, name) then
        if e.type == "inserter" and e.burner_prototype then
          local pickup = e.inserter_pickup_position
          local far = pickup and math.max(math.abs(pickup.x or pickup[1] or 0), math.abs(pickup.y or pickup[2] or 0)) > 1.5
          -- (The vanilla names first, then by name: the same choice every time.)
          if far then
            if not long or name < long then long = name end
          elseif not inserter or name == "burner-inserter" or (inserter ~= "burner-inserter" and name < inserter) then
            inserter = name
          end
        elseif e.type == "container" then
          chests[#chests + 1] = name
        end
      end
    end
    table.sort(chests)
    if step then
      step.inserter, step.long, step.chests, step.ranks = inserter, long, chests, {}
      return nil
    end
    end
    -- A chest the engineer can make here first (`rctx`: Fulgora has no wood, but iron from its ruins), then
    -- the vanilla name, then by name.
    do
    local ranks = step and step.ranks or {}
    local function rank(name)
      if not ranks[name] then ranks[name] = (rctx and not reach.makeable(rctx, name) and 2 or 0) + (name == "wooden-chest" and 0 or 1) end
      return ranks[name]
    end
    if step then
      -- (One wide map search a call, 1.6 ms cold: a call that runs into a second ends, the answers so far kept in storage.)
      sources.cold_budget = {left = 1}
      local ok, err = pcall(function() for _, name in ipairs(chests) do rank(name) end end)
      sources.cold_budget = nil
      if not ok then
        if err ~= sources.YIELD then error(err, 0) end
        return nil
      end
    end
    for _, name in ipairs(chests) do
      if not chest or rank(name) < rank(chest) then chest = name end
    end
    if not (inserter and chest) then return copies.shallow(VANILLA_KIT) end
    return {inserter = inserter, chest = chest, long = long}
    end
  end

  -- The parts a kit puts in every cell, to plan their research and crafting.
  local function kit_items(kit)
    local out = {kit.inserter, kit.chest}
    if kit.pole then out[#out + 1] = kit.pole end
    return out
  end

  -- The fuel the engineer carries to burner machines on `surface`: coal where the map makes it, else the
  -- richest fuel found around the start (Lignumis: peat), else the best a stone furnace (or the first burner
  -- furnace by name) can get there now (Fulgora Extended: solid fuel from ruins). Worked out once per surface;
  -- while nothing is found it's "coal" and asked again next time (fuel_for keeps its answer 30 s).
  local function furnace_fuel(surface, force)
    local proto = prototypes.entity["stone-furnace"]
    if not (proto and reach.burner(proto)) then
      proto = nil
      for name, p in pairs(prototypes.get_entity_filtered({{filter = "type", type = "furnace"}})) do
        if reach.burner(p) and (not proto or name < proto.name) then proto = p end
      end
    end
    return proto and reach.fuel_for(proto, surface, force)
  end

  -- (A fuel found is kept for good, as a string; the "coal" stand-in while none is, as {fuel, till} for
  -- FALLBACK_TICKS, so the wide searches don't run on every refuel.)
  local FALLBACK_TICKS = 1800

  function M.fuel_item(surface, force)
    storage.fuel_items = storage.fuel_items or {}
    local cached = storage.fuel_items[surface.name]
    if type(cached) == "string" then return cached end
    if cached and game.tick < cached.till then return cached.fuel end
    local controls = surface.map_gen_settings.autoplace_controls or {}
    local fuel
    if prototypes.item.coal and (controls.coal or surface.name == "nauvis") then
      fuel = "coal"
    else
      fuel = sources.start_fuel(surface, force.get_spawn_position(surface)) or furnace_fuel(surface, force)
    end
    if not fuel then
      storage.fuel_items[surface.name] = {fuel = "coal", till = game.tick + FALLBACK_TICKS}
      return "coal"
    end
    storage.fuel_items[surface.name] = fuel
    return fuel
  end

  -- The fuel the engineer gives burner `proto` (an entity prototype) on `surface` around `center`: the world's
  -- own fuel where it burns in it and can be had (Nauvis: coal), else the best that can (reach.fuel_for:
  -- Lignumis's peat, a wood lab's wood). Nil when it isn't a burner or nothing obtainable here burns in it
  -- (Fulgora's stone furnace at the start): never a fuel from elsewhere.
  function M.burner_fuel(proto, surface, force, center)
    local burner = reach.burner(proto)
    if not (burner and burner.fuel_categories) then return nil end
    center = center or force.get_spawn_position(surface)
    local best = reach.fuel_for(proto, surface, force, center)
    if not best then return nil end
    local world = M.fuel_item(surface, force)
    if world ~= best and reach.burns(burner, world) and reach.makeable(reach.context(force, surface, center), world) then return world end
    return best
  end

  -- For burner `proto` nothing here fuels: the fuel to ask the owner for, as goals do (NEEDS_IMPORT of a fuel:
  -- "needs coal, which can't be made on fulgora: ask your owner to bring 14 (found on nauvis)", with the
  -- research hint), or nil when no other planet gives one either.
  function M.fuel_ask(proto, surface, force, center, rec)
    local burner = reach.burner(proto)
    if not (burner and burner.fuel_categories) then return nil end
    local g = M.game_graph(force, surface, center)
    local cats = sorted.keys(burner.fuel_categories)
    local fuel = g.fuel_import({name = proto.name, categories = cats, energy = proto.energy_usage or 0})
    if not fuel then return nil end
    return imports.ask_text(fuel.item, g.planet or "this planet", fuel.per_machine, fuel.planets) ..
      (fuel.hint and ("; or " .. fuel.hint) or "") ..
      (rec and M.outside.far_note(rec, fuel.item) or "")
  end

  -- Whether any of the goal's machines needs an electric network (burner furnaces and assemblers don't), or,
  -- for goals planned with a kit, whether its cells have poles.
  function M.needs_power(goal)
    if goal.kit then return goal.kit.pole ~= nil end
    for _, t in ipairs(goal.tasks or {}) do
      if t.kind == "BUILD" and electric(t.machine) then return true end
    end
    return false
  end

  -- The tasks for a plan. Ids are the goal's plus what the task is for, so the same plan gives the same ids.
  local function tasks_for(goal, p)
    local tasks = {}
    -- (A fluid supply's id says so, "supply:fluid:<name>": an item and a fluid may share a name.)
    local function add(t)
      t.id = goal.id .. "/" .. t.kind:lower() .. ":" .. (t.fluid and "fluid:" or "") .. (t.target or "")
      t.parent = goal.id
      t.status = "AVAILABLE"
      tasks[#tasks + 1] = t
      return t
    end
    local research = {}
    for _, tech in ipairs(p.research) do research[#research + 1] = add({kind = "RESEARCH", target = tech}).id end
    local powered = false
    for _, e in ipairs(p.recipes) do if electric(e.machine) then powered = true end end
    if goal.kit then powered = goal.kit.pole ~= nil end
    if powered then add({kind = "POWER", target = "electric network"}) end
    for _, r in ipairs(p.raw) do
      add({kind = "SUPPLY", target = r.item, fluid = r.fluid, rate = round(r.rate), supplied = r.supplied, text = r.supplied and "from the base" or (r.source and r.source.text)})
    end
    local blockers = {}
    for _, e in ipairs(p.recipes) do
      local how, why, code = executor(e, p, goal)
      -- (No machine: the plan's own blocker says why.)
      if not how and (e.machine or not p.blockers[1]) then blockers[#blockers + 1] = {code = code or "UNKNOWN_CAPABILITY", what = e.recipe, text = "the engineer " .. why} end
      -- (A fluid line: what fluid_line.lua builds, kept on the goal.)
      if how == "fluid_line" then goal.fluid = why end
      add({kind = "BUILD", target = e.recipe, item = e.item, rate = round(e.rate), count = e.count, machine = e.machine, executor = how,
        depends = research})
    end
    add({kind = "VERIFY", target = goal.item, rate = goal.rate, recipe = p.recipe})
    return tasks, blockers
  end

  shared.VANILLA_KIT = VANILLA_KIT
  shared.electric = electric
  shared.kit_items = kit_items
  shared.obtainable = obtainable
  shared.power_sources = power_sources
  shared.tasks_for = tasks_for
end

return P
