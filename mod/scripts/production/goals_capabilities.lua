-- Power sources, the cell kit, fuel and what a goal's tasks need (the fluid shapes: goals_fluid.lua).
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local pole_facts = require("scripts.knowledge.poles")
local sorted = require("scripts.core.sorted")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local proto = require("scripts.core.proto")
local core_proto = proto -- (for where `proto` names a prototype)
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")

local piped = require("scripts.production.piped_column")
local poles = require("scripts.knowledge.poles")
local pipe_net = require("scripts.production.pipe_net")
local block_facts = require("scripts.production.block_facts")
local kits = require("scripts.production.goal_kit")

local P = {}

function P.init(M, shared)
  local round = shared.round

  local function power_sources(surface, force, near) return surface.find_entities_filtered(poles.source_filter(force, near)) end

  M.power_sources = power_sources

  function M.has_power(surface, force, near)
    local filter = poles.source_filter(force, near)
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


-- About this many recipes a call (knowledge/warm.lua's).
local RECIPE_SLICE = 1400
  local CELL_SUPPLY = 2.5 -- tiles of supply a column's pole must give: its cell's machine, inserters and chest

  local function one_tile(e) return e.tile_width == 1 and e.tile_height == 1 end

  -- Whether the raw of an item is on the surface of `rctx`, as goals ask it: what the map gives or is near, or an open recipe out of
  -- such things. (A map with no tree near by still has wood; Vulcanus has none.) Returns the test, its answers kept while it lives.
  -- (`got`: what else is had, such as what a goal brings from elsewhere.)
  function M.had_here(force, rctx, got)
    -- (The map's own, not imports.checker's native: that looks around the base again in every call, tiles and all, when the map
    -- says no; what stands near is reach.makeable's to say.)
    local from_map, can = imports.from_map(rctx.surface), {}
    local function from_here(item, depth)
      if can[item] ~= nil then return can[item] end
      can[item] = false -- (a ring of recipes gives nothing)
      local yes = (got and got(item)) or from_map[item] == true or reach.makeable(rctx, item)
      local r = not yes and depth < 6 and handcraft.enabled_for(force, item)
      if r then
        yes = true
        for _, i in ipairs(r.ingredients) do yes = yes and i.type == "item" and from_here(i.name, depth + 1) end
      end
      can[item] = yes
      return yes
    end
    return function(item) return from_here(item, 0) end
  end

  -- How an item can be had, the one test for a layout's parts: 0 held or stocked (`has`) or made here (`rctx`), 2 a recipe
  -- for it but not from what is here, 1 or 2 once researched, 3 never. `tiers`: a table the caller may keep.
  function M.part_tier(force, rctx, has, by_hand, tiers)
    tiers = tiers or {}
    -- (`by_hand`: true, what can be made from what is here; or the caller's own test of it.)
    local here = type(by_hand) == "function" and by_hand or rctx and (by_hand and function(item) return reach.makeable(rctx, item) end or M.had_here(force, rctx))
    -- (A recipe the force has and may use: goals plan with no hidden one.)
    local function open(item)
      local r = handcraft.enabled_for(force, item)
      return r and not r.hidden
    end
    local function tier(item)
      if not tiers[item] then
        if has and has(item) then tiers[item] = 0
        elseif open(item) then tiers[item] = (not here or here(item)) and 0 or 2
        else
          local found = 3 -- (no recipe of it that research could open)
          -- (Locked, and of what isn't here either: no better than an open one of what isn't here.)
          for _, name in ipairs(proto.recipes_making(item)) do
            local r = force.recipes[name]
            if r and not r.hidden then
              local of = 1
              for _, i in ipairs(here and r.ingredients or {}) do
                if i.type == "item" and not here(i.name) then of = 2 end
              end
              found = math.min(found, of)
            end
          end
          tiers[item] = found -- (only when all is asked: `here` may end the call)
        end
      end
      return tiers[item]
    end
    return tier
  end

  -- The parts each cell of a goal is built from, chosen by what they do among what the force can have, never by name: of the
  -- arms, long arms, chests and poles that fit a cell, what is held (`has`) or can be made here (`rctx`) first, then what research
  -- would open, then what takes something this surface doesn't give; the cheapest of those, then by name. Goals with an electric
  -- machine take electric inserters and a pole; goals whose machines all burn fuel take burner inserters and no pole, so they work
  -- where electricity is out of reach (Lignumis), or the electric parts where there is no burner one.
  -- `step` (a table the caller keeps in storage): the kit is made over several calls, nil until done.
  -- (`by_hand`: for a recycler's site, built while that recycler isn't running: what it would give back isn't counted.)
  function M.cell_kit(force, electric_machines, rctx, step, has, by_hand)
    -- The surface's recipe graph, when nothing has built it yet (a surface come to after the load): a slice a call, then what the
    -- map gives in a call of its own. Counted in `step`, not asked of the memo, which a joining peer doesn't have.
    if step and rctx and not by_hand then
      local slices = math.ceil(#prototypes.recipe / RECIPE_SLICE) + 1
      step.warmed = (step.warmed or 0) + 1
      if step.warmed <= slices then imports.warm(rctx.surface, RECIPE_SLICE) return nil end
      if step.warmed == slices + 1 then imports.from_map(rctx.surface) return nil end
    end
    local tiers = step and step.tiers or {}
    if step then step.tiers = tiers end
    local tier = M.part_tier(force, rctx, has, by_hand, tiers)
    -- The best of `items` (nil: none can ever be had).
    local function best(items)
      local found, at, price
      for _, item in ipairs(items) do
        local t = tier(item)
        if t < 3 and (not at or t <= at) then
          local c = block_facts.price(force, item)
          if not at or t < at or c < price or (c == price and item < found) then found, at, price = item, t, c end
        end
      end
      return found
    end
    -- (`filters`: how many it must have, for a sorting cell.)
    local function arms(burner, far, filters)
      local out = {}
      for _, item in ipairs(proto.placing("inserter")) do
        local e = prototypes.item[item].place_result
        local fed
        if burner then fed = e.burner_prototype else fed = e.electric_energy_source_prototype end
        if e.type == "inserter" and not e.hidden and one_tile(e) and fed and (not filters or (e.filter_count or 0) >= filters)
            and (block_facts.inserter(e.name, force).reach > 1) == far then
          out[#out + 1] = item
        end
      end
      return out
    end
    local function chests()
      local out = {}
      for _, item in ipairs(proto.placing("container")) do
        local e = prototypes.item[item].place_result
        if e.type == "container" and not e.hidden and one_tile(e) then out[#out + 1] = item end
      end
      return out
    end
    local function poles_of()
      local out = {}
      for _, item in ipairs(proto.placing("electric-pole")) do
        local e = prototypes.item[item].place_result
        if e.type == "electric-pole" and not e.hidden and one_tile(e) and pole_facts.supply_of(e.name) >= CELL_SUPPLY then
          out[#out + 1] = item
        end
      end
      return out
    end
    local function electric_kit()
      return {inserter = best(arms(false, false)) or kits.VANILLA.inserter, pole = best(poles_of()) or kits.VANILLA.pole,
        chest = best(chests()) or kits.VANILLA.chest, long = best(arms(false, true)), sorter = best(arms(false, false, 2))}
    end
    local function burner_kit()
      local inserter, chest = best(arms(true, false)), best(chests())
      if not (inserter and chest) then return electric_kit() end
      return {inserter = inserter, chest = chest, long = best(arms(true, true))}
    end
    local make = electric_machines and electric_kit or burner_kit
    if not step then return make() end
    -- (One wide map search a call, 1.6 ms cold: a call that runs into a second ends, the answers so far kept in storage.)
    sources.cold_budget = {left = 1}
    local ok, kit = pcall(make)
    sources.cold_budget = nil
    if ok then return kit end
    if kit ~= sources.YIELD then error(kit, 0) end
    return nil
  end

  -- The parts a kit puts in every cell, to plan their research and crafting.
  -- The parts of the cells of a goal whose machines are `machines`, from what `rec` has and can get here: for one that isn't planned
  -- through M.add (the mall), or was saved without any.
  function M.kit_for(rec, rctx, machines)
    local any = false
    for _, name in pairs(machines) do any = any or name and electric(name) or false end
    return M.cell_kit(rec.entity.force, any, rctx, nil, function(item) return M.outside.have(rec, item) > 0 end)
  end

  local function kit_items(kit)
    local out = {kit.inserter, kit.chest}
    if kit.pole then out[#out + 1] = kit.pole end
    return out
  end

  -- Whether coal is a fuel at all in what the engineer's first machines are (a mod may take it out of them).
  local function coal_burns()
    if not prototypes.item.coal then return false end
    for _, name in ipairs({"stone-furnace", "burner-mining-drill", "boiler"}) do
      local proto = prototypes.entity[name]
      local burner = proto and reach.burner(proto)
      if burner and not reach.burns(burner, "coal") then return false end
    end
    return true
  end

  -- The fuel the engineer carries to burner machines on `surface`: coal where it burns and is there, else the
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

  -- The stand-in while no fuel is found: coal, or where coal is none, the first that burns in a furnace.
  local function stand_in()
    if coal_burns() then return "coal" end
    local proto = prototypes.entity["stone-furnace"]
    local burner = proto and reach.burner(proto)
    for _, f in ipairs(reach.fuels()) do
      if burner and reach.burns(burner, f.name) then return f.name end
    end
    -- (A name this game has: callers count it in inventories, which raises on an unknown one.)
    return prototypes.item.coal and "coal" or sorted.keys(prototypes.get_item_filtered{{filter = "fuel"}})[1]
  end

  -- (A fuel found is kept for good, as a string; the "coal" stand-in while none is, as {fuel, till} for
  -- FALLBACK_TICKS, so the wide searches don't run on every refuel.)
  local FALLBACK_TICKS = 1800

  function M.fuel_item(surface, force)
    storage.fuel_items = storage.fuel_items or {}
    local cached = storage.fuel_items[surface.name]
    if type(cached) == "string" then return cached end
    if cached and game.tick < cached.till then return cached.fuel end
    local home = force.get_spawn_position(surface)
    local fuel
    if coal_burns() and sources.there(force, surface, "coal", home) then
      fuel = "coal"
    else
      fuel = sources.start_fuel(force, surface, home) or furnace_fuel(surface, force)
    end
    if not fuel then
      fuel = stand_in()
      storage.fuel_items[surface.name] = {fuel = fuel, till = game.tick + FALLBACK_TICKS}
      return fuel
    end
    -- (Where the map makes coal the answer is asked again, whichever it is: a patch comes onto the map, another runs out.)
    local controls = surface.map_gen_settings.autoplace_controls or {}
    storage.fuel_items[surface.name] = controls.coal and {fuel = fuel, till = game.tick + FALLBACK_TICKS} or fuel
    return fuel
  end

  -- What drill `drill` burns instead when `item` is a fuel the mod keeps out of it, or nil when it may go in. A coal drill fueled with anything
  -- else can't take the coal its partner mines (the loop jams), and wood is for poles: drills burn coal or the world's own fuel (Lignumis:
  -- peat). Only a drill that fuel doesn't burn in (a modded burner) takes another: what reach.fuel_for finds for it, or any its burner takes
  -- but wood. THE one answer: insert refuses by it, the fuel round plans by it.
  function M.drill_refuses(drill, item)
    if drill.type ~= "mining-drill" or item == "coal" or prototypes.item[item].fuel_value <= 0 then return nil end
    local world = M.fuel_item(drill.surface, drill.force)
    if item == world then return nil end
    local burner = reach.burner(drill.prototype)
    local other = burner and burner.fuel_categories and not reach.burns(burner, world)
    local own = other and reach.fuel_for(drill.prototype, drill.surface, drill.force) or nil
    if other and (item == own or item ~= "wood" and reach.burns(burner, item)) then return nil end
    return own or world
  end

  -- The fuel `e` works with here when it takes `n` of one: the world's own, but while it hasn't that many of it and holds as much coal, the
  -- coal (a map may have none and somebody have brought it): wood was chopped with two hundred of it in the pack. `stocked()`, when
  -- given: the coal its chests hold, which is coal to be had as well.
  function M.work_fuel(e, n, stocked)
    local fuel = M.fuel_item(e.surface, e.force)
    if fuel ~= "coal" and e.get_item_count(fuel) < n and coal_burns()
      and (util.held(e, "coal") >= n or stocked and stocked() >= n) then return "coal" end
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
    if world ~= best and reach.burns(burner, world) and reach.makeable(reach.now(force, surface, center), world) then return world end
    return best
  end

  -- The fuel `e` is to carry `n` of to burner `proto`: one it holds that many of (M.burner_fuel's if that is one of them),
  -- else M.burner_fuel's, else whatever it holds that burns there. nil: none.
  function M.carried_fuel(proto, e, center, n)
    local burner = reach.burner(proto)
    if not (burner and burner.fuel_categories) then return nil end
    local best = M.burner_fuel(proto, e.surface, e.force, center)
    if best and e.get_item_count(best) >= n then return best end
    local enough = {}
    for _, s in ipairs(e.get_main_inventory().get_contents()) do
      if e.get_item_count(s.name) >= n then enough[#enough + 1] = s.name end
    end
    return core_proto.best_fuel(enough, burner.fuel_categories) or best or (reach.held_fuel(burner, e))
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
    local hint = g.import_hint(proto.name)
    return imports.ask_text(fuel.item, g.planet or "this planet", fuel.per_machine, fuel.planets) ..
      (hint and ("; or " .. hint) or "") ..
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

  shared.electric = electric
  shared.kit_items = kit_items
  shared.obtainable = obtainable
  shared.power_sources = power_sources
  shared.tasks_for = tasks_for
end

return P
