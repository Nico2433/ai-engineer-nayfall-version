-- Graph of the world as it stands (game_graph) and of a test fixture (fixture_graph).
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local words = require("scripts.words.init")
local techs = require("scripts.knowledge.tech")
local rates = require("scripts.core.rates")
local core_proto = require("scripts.core.proto")
local util = require("scripts.core.util")
local plan = require("scripts.knowledge.plan")
local sorted = require("scripts.core.sorted")
local ways = require("scripts.knowledge.ways")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")
local pipe_net = require("scripts.production.pipe_net")
local piped = require("scripts.production.piped_column")

local P = {}

function P.init(M, shared)
  local IMPORT_MINUTES = shared.IMPORT_MINUTES
  local append_unique = shared.append_unique
  local harvest_text = shared.harvest_text
  local unlock_research = shared.unlock_research

  -- The loaded game's recipes and technologies, for one force on one surface. Raw sources are what this
  -- surface has (placed by its map generation, or near `center`, default the spawn), and imports what it
  -- can't give but other planets do: asked of reach and imports.lua afresh (one memo per graph), never of
  -- world.lua's cached facts. `g.rctx` is that reach context, for the caller's own makeable questions.
  -- What a job's graph reads of the world, each kept at its first read (plain data, for storage): presence and counts on the map
  -- (sources.pinned), recipes enabled, technology states, its reach contexts' answers, fuels and power.
  function M.new_pins()
    return {seen = {}, count = {}, recipe = {}, tech = {}, reach = {}, reach_fuel = {}, reach_hand = {}, made = {}, fuel = {}, nets = {}, one = {},
      asking = {reach = {}, reach_fuel = {}, reach_hand = {}, made = {}}} -- (by memo: the question a tick had no room for, reach.context)
  end

  -- What graphs take from the prototypes alone, kept for the load and only read: the names of the recipes making an item ("item:" or
  -- "fluid:" and its name), and a recipe's {ingredients, products, energy, fluid (whether it has any)}.
  local producers_of, consumers_of, facts_of = {}, {}, {}

  -- `pins` (a job's, with sources.pinned set to them while the graph is used): the graph answers from them, so one built again from the
  -- same pins says the same.
  function M.game_graph(force, surface, center, at_hand, pins, any_size)
    center = center or force.get_spawn_position(surface)
    local rctx = reach.context(force, surface, center, pins and {pins = pins, memo = pins.reach, asking = pins.asking and pins.asking.reach})
    local chk = imports.checker(force, surface, center, rctx)
    local mgs = surface.map_gen_settings
    -- (With the surface: a burner machine counts only when something obtainable here fuels it. For a fluid line's
    -- machine also a fuel at hand (`at_hand`, a set of items the engineer holds or a starter chest has: Obsidiax's
    -- obsidian cubes for its ice foundry); never for other recipes, whose machines would burn that up and stop.)
    local ctx = plan.context(force, surface, center, pins)
    local hctx = ctx
    if at_hand and ctx.fuel_ok then
      hctx = plan.context(force, surface, center, pins, "reach_hand")
      local base = hctx.fuel_ok
      hctx.fuel_ok = function(p)
        if base(p) then return true end
        local burner = reach.burner(p)
        for name in pairs(at_hand) do
          if reach.burns(burner, name) then return true end
        end
        return false
      end
    end
    -- A piped machine counts where a net of the force near here has one's worth of its fluid to spare.
    local nets, short = {}, {}
    local supply_of -- (below, once the graph is there)
    -- (What a net of `fluid` carries, as `pins` first read it: plain numbers, no entities.)
    local function nets_of(fluid)
      if not pins then return pipe_net.nets(surface, force, fluid, center, piped.REACH) end
      pins.nets = pins.nets or {} -- (a job saved by an older version)
      if not pins.nets[fluid] then
        local out = {}
        for i, net in ipairs(pipe_net.nets(surface, force, fluid, center, piped.REACH)) do
          out[i] = {temperature = net.temperature, made = net.made, taken = net.taken, unknown = net.unknown}
        end
        pins.nets[fluid] = out
      end
      return pins.nets[fluid]
    end
    local function joinable(p)
      local fluid = plan.power_fluid(p)
      if not fluid then return false end
      nets[fluid] = nets[fluid] or nets_of(fluid)
      for _, net in ipairs(nets[fluid]) do
        local d = pipe_net.demand(p, fluid, net.temperature)
        if d and pipe_net.spares(net, d) then return true end
        if d and not short[fluid] then
          short[fluid] = "; your " .. fluid .. " line spares " .. util.per_s(math.max(0, net.made - net.taken) * 60) .. " a second and " ..
            util.per_s(d * pipe_net.MARGIN * 60) .. " is wanted"
        end
      end
      return false
    end
    -- A piped machine is one to build where a line can be joined, or a supply of its own fed.
    local function powered(p)
      if joinable(p) then return true end
      local fluid = plan.power_fluid(p)
      return fluid ~= nil and supply_of(fluid) ~= nil
    end
    ctx.piped, hctx.piped = powered, powered
    -- (Goals build columns; a block on a bus, `any_size`, takes a machine of any size.)
    ctx.column, hctx.column = not any_size, not any_size
    -- The same without the fuel check, to tell "only unfuelable burners make this" (NO_FUEL) apart.
    local plain = plan.context(force, nil, nil, pins)
    plain.column = not any_size
    local found, machines, unfit = {}, {}, {}
    -- (`makes`: with fluids counted too, for what a recycler is asked about, reach.recycle_for.)
    local makes = reach.context(force, surface, center, {fluids = true, pins = pins, memo = pins and pins.made, asking = pins and pins.asking and pins.asking.made})
    local g = {rctx = rctx, makes = makes, planet = chk.planet, import = chk.import, native = chk.native, elsewhere = chk.elsewhere}
    g.kind = function(name) return not prototypes.item[name] and prototypes.fluid[name] and "fluid" or "item" end
    -- Electricity the engineer can't supply here: no power source near home (evaluate's POWER) and no water
    -- tiles for the steam it builds (Obsidiax). Asked only when a category has both burners and other machines.
    local no_power
    local function unpowered()
      if no_power == nil then
        local power = pins and pins.one.power
        if power == nil then
          power = M.has_power(surface, force, center)
          if pins then pins.one.power = power end
        end
        no_power = not power and not g.pumps("water").present
      end
      return no_power
    end
    ctx.unpowered, hctx.unpowered = unpowered, unpowered
    -- (Recipes making it as that kind: an item and a fluid may share a name.)
    g.producers = function(item, kind)
      local want = kind == "fluid" and "fluid" or "item"
      local pkey = want .. ":" .. item
      if producers_of[pkey] then return producers_of[pkey] end
      local out = {}
      for _, r in ipairs(ctx.index[item] or {}) do
        local makes = false
        for _, p in ipairs(r.products) do
          if p.name == item and (p.type == "fluid") == (want == "fluid") then makes = true end
        end
        if makes then out[#out + 1] = r.name end
      end
      table.sort(out)
      producers_of[pkey] = out
      return out
    end
    -- (The recipes taking `fluid` as an ingredient, by name: for a fluid some recipe makes that nothing in the plan uses.)
    g.consumers = function(fluid)
      if consumers_of[fluid] then return consumers_of[fluid] end
      local out = {}
      for name, r in pairs(prototypes.get_recipe_filtered{{filter = "has-ingredient-fluid", elem_filters = {{filter = "name", name = fluid}}}}) do
        if not r.hidden then out[#out + 1] = name end
      end
      table.sort(out)
      consumers_of[fluid] = out
      return out
    end
    -- (Kept for the graph's life: the category follows the machines the force can build, which a plan doesn't change.)
    local recipes_of = {}
    g.recipe = function(name)
      if recipes_of[name] then return recipes_of[name] end
      local r = prototypes.recipe[name]
      local facts = facts_of[name]
      if not facts then
        facts = {ingredients = r.ingredients, products = r.products, energy = r.energy, fluid = plan.recipe_fluids(r) ~= nil}
        facts_of[name] = facts
      end
      -- Of several categories, the one whose machine plan.recipe_machine picks (the first with a buildable
      -- machine, else the first with any machine, in the recipe's order).
      local _, category = plan.recipe_machine(ctx, r)
      recipes_of[name] = {name = name, ingredients = facts.ingredients, products = facts.products, category = category, energy = facts.energy, fluid = facts.fluid}
      return recipes_of[name]
    end
    -- (Kept for the graph's life, like g.recipe: asked for every recipe of every item a plan weighs, and a plan changes neither.)
    local enabled_of, surface_of = {}, {}
    g.enabled = function(name)
      local cached = enabled_of[name]
      if cached == nil then
        cached = plan.enabled(ctx, name)
        enabled_of[name] = cached
      end
      return cached
    end
    -- (0 none, 1 researched, 2 open, 3 disabled.)
    local function tech_state(name)
      local v = pins and pins.tech[name]
      if v == nil then
        local t = force.technologies[name]
        v = not t and 0 or t.researched and 1 or t.enabled and 2 or 3
        if pins then pins.tech[name] = v end
      end
      return v
    end
    g.surface_ok = function(name)
      local c = surface_of[name]
      if not c then
        local ok, why = reach.surface_ok(prototypes.recipe[name], surface)
        c = {ok, why}
        surface_of[name] = c
      end
      return c[1], c[2]
    end
    local passable = {}
    g.unlocks = function(name)
      local out = {}
      for _, t in ipairs(util.unlockers(name)) do
        if techs.can_open(t, tech_state, passable) then out[#out + 1] = t end
      end
      return out
    end
    -- The first technology unlocking recipe `name` that is still to research but can't be (it, or one before it, is disabled).
    g.shut = function(name)
      for _, t in ipairs(util.unlockers(name)) do
        local state = tech_state(t)
        if state >= 2 and not prototypes.technology[t].hidden and not techs.can_open(t, tech_state, passable) then return t end
      end
    end
    -- (Kept for the graph's life: a plan asks for the same technologies for every recipe they unlock.)
    local techs = {}
    g.tech = function(name)
      if techs[name] == nil then
        local t = force.technologies[name]
        local trigger = t and t.prototype.research_trigger
        techs[name] = t and {name = name, prerequisites = sorted.keys(t.prerequisites), researched = tech_state(name) == 1,
          trigger = trigger and plan.trigger_text(trigger)} or false
      end
      return techs[name] or nil
    end
    -- Only what this surface has: an entity dropping it that its map generation places or that's near home
    -- (an earlier breakdown stage counts, reach.present). A resource first, else trees, rocks, ruins, plants.
    -- A fluid (`kind` "fluid") only from a resource (crude oil); tiles of it are g.pumps'.
    g.source = function(item, kind)
      local fluid = kind == "fluid"
      local key = fluid and ("fluid:" .. item) or item
      if found[key] == nil then
        local s = false
        do
          -- (Resources by any product, fluids too: crude oil is a resource's fluid, not in sources.of.)
          for _, name in ipairs(imports.protos().resources[item] or {}) do
            if imports.placed(mgs, name) or reach.present(rctx, name) then
              local res = prototypes.entity[name]
              local miner = plan.miner_for(ctx, res.resource_category)
              s = {kind = "mine", entity = name, miner = miner and miner.name, text = "mined from " .. name}
              break
            end
          end
          local other
          for _, src in ipairs((s or fluid) and {} or sources.of(item)) do
            if not src.resource and (imports.placed(mgs, src.name) or reach.present(rctx, src.name)) then
              other = src
              break
            end
          end
          if not s and other then
            local kind = prototypes.entity[other.name].type
            -- (Plants: the executor harvests grown ones and waits for growing ones; nothing plants or replants them.)
            s = kind == "tree" and {kind = "chop", entity = other.name, text = "chopped from trees"}
              or kind == "plant" and {kind = "gather", plant = true, entity = other.name, text = harvest_text(other.name)}
              or {kind = "gather", entity = other.name, text = "gathered from " .. other.name}
          end
        end
        found[key] = s
      end
      return found[key] or nil
    end
    g.seeded = function(item) return ways.seeded(surface, item) end
    g.recycled = function(item)
      return ways.recycled(force, surface, item, function(from)
        local s = g.source(from)
        return s ~= nil and s.kind == "mine"
      end)
    end
    g.patch_way = function(item)
      if M.patch_way then return M.patch_way(surface, rctx.center, item) end
    end
    -- The resource that gives `fluid` (a name), when one does, whether or not a well is here: for the NO_WELL blocker.
    g.wells = function(fluid)
      local names = imports.protos().resources[fluid]
      return names and names[1] or nil
    end
    -- Tiles giving `fluid` (placed by this surface's map generation or near home) and the offshore pumps for
    -- it (reach.pumps_for): {present, candidates, other}.
    g.pumps = function(fluid)
      local p = reach.pumps_for(rctx, fluid)
      local present = p.near
      local tiles = mgs.autoplace_settings and mgs.autoplace_settings.tile and mgs.autoplace_settings.tile.settings
      for _, t in ipairs(not present and tiles and imports.protos().fluid_tiles[fluid] or {}) do
        if tiles[t] then present = true; break end
      end
      return {present = present, candidates = p.candidates, other = p.other}
    end
    -- Whether a line of the force can be joined for machine `name` (an entity name).
    g.joinable = function(name) return joinable(prototypes.entity[name]) end
    -- A supply of `fluid` the engineer can build into a column: an enabled recipe of one item (with a source here) giving it, in
    -- a burner furnace it can have. {recipe, category, ingredient, amount, yield, machine}; the first by name, or nil.
    local supplies = {}
    supply_of = function(fluid)
      if supplies[fluid] == nil then
        supplies[fluid] = false
        for _, name in ipairs(g.producers(fluid, "fluid")) do
          local r = g.enabled(name) and g.surface_ok(name) and g.recipe(name)
          local one = r and #r.ingredients == 1 and r.ingredients[1].type == "item" and r.ingredients[1]
          local m = one and plan.machine_for(plain, r.category, prototypes.recipe[name])
          if m and m.built and m.proto.type == "furnace" and m.proto.burner_prototype and g.source(one.name) then
            local yield, temperature = 0, prototypes.fluid[fluid].default_temperature
            for _, x in ipairs(prototypes.recipe[name].products) do
              if x.name == fluid then
                yield = core_proto.average(x, rates.bonus(force, name, m.proto))
                temperature = x.temperature or temperature
              end
            end
            supplies[fluid] = {recipe = name, category = r.category, ingredient = one.name, amount = one.amount, yield = yield,
              machine = m.proto.name, temperature = temperature, energy = r.energy, speed = plan.crafting_speed(m.proto)}
            break
          end
        end
      end
      return supplies[fluid] or nil
    end
    g.supply = supply_of
    -- The machine for `category`; with `recipe` (a name), one with a fluid box for each of its fluids. Nil and
    -- {name, why, text} when machines make the category but none can be used here (see below).
    -- What gives `fluid` here, recipes then boilers: those the force has now, and those still to research.
    g.gives = function(fluid)
      local have, later = {}, {}
      -- (The list `recipe` belongs in: nil when it can't be had here.)
      local function listed(recipe)
        if not g.surface_ok(recipe) then return nil end
        return g.enabled(recipe) and have or g.unlocks(recipe)[1] and later or nil
      end
      for _, name in ipairs(g.producers(fluid, "fluid")) do
        local out = listed(name)
        if out then out[#out + 1] = "the recipe " .. name end
      end
      for _, name in ipairs(sorted.keys(prototypes.get_entity_filtered({{filter = "type", type = "boiler"}}))) do
        local p = prototypes.entity[name]
        local makes = false
        for _, b in ipairs(p.fluidbox_prototypes) do
          if b.production_type == "output" and b.filter and b.filter.name == fluid then makes = true end
        end
        local item = p.items_to_place_this and p.items_to_place_this[1]
        for _, r in ipairs(makes and item and g.producers(item.name) or {}) do
          local out = listed(r)
          if out then out[#out + 1] = "a " .. name; break end
        end
      end
      return have, later
    end
    -- The productivity recipe `name` has in the machine a goal would build for it (core/rates).
    g.bonus = function(name)
      local m = g.machine(g.recipe(name).category, name)
      return rates.bonus(force, name, m and prototypes.entity[m.name])
    end
    g.machine = function(category, recipe)
      local proto_r = recipe and prototypes.recipe[recipe]
      local key = proto_r and plan.recipe_fluids(proto_r) and (category .. "|" .. recipe) or category
      if machines[key] == nil then
        -- (A fluid recipe's machine may burn a fuel at hand: hctx.)
        local c = key ~= category and hctx or ctx
        local m = plan.machine_for(c, category, proto_r)
        -- Every machine the force can build now for this is a burner nothing obtainable here fuels (Fulgora's
        -- stone furnace at the start): say so (NO_FUEL) rather than plan research for one that isn't a burner.
        local no_fuel
        if c.fuel_ok then
          local any = m
          if not (m and m.built) then
            local built = plan.machine_for(plain, category, proto_r)
            if built and built.built and built.proto.burner_prototype then any = built end
          end
          -- (Also machine_for's unfuelled burner where there's no electricity.)
          -- (Unless a fuel it burns has come from elsewhere: then it works like any burner.)
          if any and any.proto.burner_prototype and not c.fuel_ok(any.proto) and g.brought_fuel and g.brought_fuel(any.proto) then
            m = any
          elseif any and any.proto.burner_prototype and not c.fuel_ok(any.proto) then
            local cats = sorted.keys(any.proto.burner_prototype.fuel_categories or {})
            no_fuel = {name = any.proto.name, categories = cats, energy = any.proto.energy_usage or 0}
            -- (The burner itself: with fuel brought it works, and no research toward another machine is planned.)
            m = any
          end
        end
        -- None here: why, when machines make the category at all ({name, why}): none has the recipe's fluid boxes
        -- ("fluid"), or the one that does can't work on this surface ("surface", with the reason) or burns
        -- nothing obtainable here ("fuel"). Nil: no machine makes the category.
        if not m then
          local fits = plan.machine_for(plain, category, proto_r)
          if fits then
            local ok, why = reach.surface_ok(fits.proto, surface)
            unfit[key] = ok and {name = fits.proto.name, why = "fuel"} or {name = fits.proto.name, why = "surface", text = why and words.say(why)}
          elseif key ~= category then
            local any = plan.machine_for(plain, category)
            unfit[key] = any and {name = any.proto.name, why = "fluid"} or nil
          end
          -- (Only machines too big for a column make it.)
          if not unfit[key] and plain.column and proto_r then
            local big = plan.recipe_machine(plan.context(force, nil, nil, pins), proto_r)
            if big and not plan.fits_column(big.proto) then
              unfit[key] = {name = big.proto.name, why = "size", size = big.proto.tile_width .. "x" .. big.proto.tile_height}
            end
          end
          -- (Only machines that run on piped steam make it: Lignumis's steam assembler.)
          if not unfit[key] then
            local piped = plan.piped_for(category)
            local fluid = piped and plan.power_fluid(prototypes.entity[piped])
            local from, later = {}, {}
            if fluid then from, later = g.gives(fluid) end
            unfit[key] = piped and {name = piped, why = "piped", fluid = fluid, from = from, later = later, short = short[fluid]} or nil
          end
        end
        local item = m and m.proto.items_to_place_this and m.proto.items_to_place_this[1]
        machines[key] = m and {name = m.proto.name, type = m.proto.type, speed = plan.crafting_speed(m.proto),
          unlocked = m.built, item = item and item.name, no_fuel = no_fuel} or false
      end
      if machines[key] then return machines[key] end
      return nil, unfit[key]
    end
    -- Research by doing within reach now (prerequisites done, a mine-entity trigger whose entity is near home
    -- or placed by this surface's map generation) that unlocks a recipe making something `want` accepts:
    -- "mine fulgoran-ruin-vault to unlock recycling". Technologies by name; nil when there's none.
    g.doing_hint = function(want)
      local names = {}
      for name in pairs(prototypes.technology) do
        if tech_state(name) == 2 then names[#names + 1] = name end
      end
      table.sort(names)
      for _, name in ipairs(names) do
        local tech = force.technologies[name]
        local trigger = tech.prototype.research_trigger
        local ready = trigger ~= nil and trigger.type == "mine-entity"
        for _, pre in pairs(ready and tech.prerequisites or {}) do
          if tech_state(pre.name) ~= 1 then ready = false end
        end
        -- (2.1 lists `entities`; one `entity` before. The first by name that's here.)
        local entity
        if ready then
          local list = {}
          for _, x in pairs(trigger.entities or {trigger.entity}) do list[#list + 1] = type(x) == "table" and x.name or x end
          table.sort(list)
          for _, n in ipairs(list) do
            if not entity and (imports.placed(mgs, n) or reach.present(rctx, n)) then entity = n end
          end
        end
        if entity then
          for _, effect in ipairs(tech.prototype.effects or {}) do
            local r = effect.type == "unlock-recipe" and prototypes.recipe[effect.recipe]
            for _, p in ipairs(r and r.products or {}) do
              if p.type == "item" and want(p.name) then return "mine " .. entity .. " to unlock " .. name end
            end
          end
        end
      end
    end
    -- For burner `nf` nothing here fuels yet: the way to a fuel it burns that is the least research away (Obsidiax: the
    -- foundry's bacteria recipes give obsidian cubes). {recipe, fuel, research (its technologies, prerequisites first),
    -- first (what the first of them asks, or nil), by_action (every one of them a research trigger: no lab, no packs),
    -- plan (the technologies of every recipe giving that fuel that costs no more and is by action too, to be researched)}, or nil.
    local fuel_plans = {}
    g.fuel_plan = function(nf)
      if fuel_plans[nf.name] ~= nil then return fuel_plans[nf.name] or nil end
      local burner, best, found = reach.burner(prototypes.entity[nf.name]), nil, {}
      local function by_action(list)
        for _, t in ipairs(list) do
          local tech = g.tech(t)
          if not (tech and tech.trigger) then return false end
        end
        return true
      end
      for _, f in ipairs(reach.fuels()) do
        for _, name in ipairs(reach.burns(burner, f.name) and g.producers(f.name) or {}) do
          local u = not g.enabled(name) and g.surface_ok(name) and unlock_research(g, name)
          if u and not u.blockers[1] and u.research[1] then
            local c = {recipe = name, fuel = f.name, research = u.research}
            found[#found + 1] = c
            if not best or #c.research < #best.research or (#c.research == #best.research and name < best.recipe) then best = c end
          end
        end
      end
      if not best then fuel_plans[nf.name] = false; return nil end
      best.first = g.tech(best.research[1]).trigger
      best.by_action = by_action(best.research)
      -- (Every recipe of that fuel as near, by action: Obsidiax's iron and copper bacteria both give cubes and plates.)
      best.plan = {}
      local seen = {}
      append_unique(best.plan, seen, best.research)
      for _, c in ipairs(found) do
        if best.by_action and c.fuel == best.fuel and #c.research <= #best.research and by_action(c.research) then
          append_unique(best.plan, seen, c.research)
        end
      end
      fuel_plans[nf.name] = best
      return best
    end
    -- The same as text after the NO_FUEL blocker, or "".
    g.fuel_hint = function(nf)
      local best = g.fuel_plan(nf)
      if not best then return "" end
      return " (the recipe " .. best.recipe .. " gives " .. best.fuel .. ": research " .. table.concat(best.research, ", ") ..
        (best.first and ("; first: " .. best.first) or "") .. ", then ask for this again)"
    end
    -- A fuel to ask the owner for when nothing here fuels burner `nf` (g.machine's no_fuel): one it burns that
    -- can't be made here now (whatever this planet gives later: Fulgora's coal synthesis) but another planet
    -- gives; a mined resource's first (coal), then ones that don't spoil, then by fuel value and name. One that is never
    -- dug or picked up and that this planet gives itself (Obsidiax's cubes, a by-product) is researched to, not asked for.
    -- {item, planets, per_machine (IMPORT_MINUTES of one machine at full use)} or nil. (Asked for every recipe weighed: no
    -- text is made here, see import_hint.)
    g.fuel_import = function(nf)
      if not chk.elsewhere then return nil end
      local cats = {}
      for _, c in ipairs(nf.categories) do cats[c] = true end
      local best, best_rank
      for _, f in ipairs(reach.fuels()) do
        local fits = false
        for _, c in ipairs(f.categories) do if cats[c] then fits = true end end
        local planets = fits and not reach.makeable(rctx, f.name) and not (not sources.of(f.name)[1] and chk.native(f.name)) and
          chk.elsewhere(f.name)
        if planets and #planets > 0 then
          local it = prototypes.item[f.name]
          local rank = ((imports.protos().resources[f.name] or {})[1] ~= nil and 0 or 2) + ((it.get_spoil_ticks() or 0) > 0 and 1 or 0)
          -- (reach.fuels is by fuel value, then name: the first of the best rank wins.)
          if not best or rank < best_rank then best, best_rank = {item = f.name, planets = planets, value = f.value}, rank end
          if rank == 0 then break end
        end
      end
      if not best then return nil end
      best.per_machine = rates.count(nf.energy * 60 * 60 * IMPORT_MINUTES / best.value)
      return best
    end
    -- Research by doing that gives burner `name` a fuel, for the text that asks the owner for one, or nil. It walks every
    -- technology: only for what is shown, and once a burner.
    local import_hints = {}
    g.import_hint = function(name)
      local hint = import_hints[name]
      if hint == nil then
        hint = g.doing_hint(function(item) return reach.burns(prototypes.entity[name].burner_prototype, item) end) or false
        import_hints[name] = hint
      end
      return hint or nil
    end
    return g
  end

  -- A made-up graph for tests: {recipes = {{name, ingredients, products, category, energy, enabled}} (an
  -- ingredient or product is {name, amount, type} or [name, amount, type], type "item" by default or "fluid"),
  -- technologies = {{name, prerequisites, unlocks, researched}}, sources = {item names}, fluid_sources = {fluids
  -- mined from a resource}, fluids = {names that are only fluids}, tiles = {fluids with tiles here}, pumps =
  -- {{name, item, fluid (its filter; none takes any), unlocked}}, fluid_miner = the drill entity of the fluid sources, machines = {category = machine or [machines]}
  -- with machine = {name, speed, unlocked, item, type, inputs, outputs} (inputs/outputs: fluid box filters, "*"
  -- for any), wrong_surface = {recipe names}}.
  function M.fixture_graph(f)
    local recipes, techs, unlocks, producers, sources, wrong = {}, {}, {}, {}, {}, {}
    for _, r in ipairs(f.recipes or {}) do
      local function list(xs)
        local out = {}
        for _, x in ipairs(xs or {}) do
          out[#out + 1] = {name = x.name or x[1], amount = x.amount or x[2] or 1, type = x.type or x[3] or "item", probability = x.probability,
            extra_count_fraction = x.extra_count_fraction, independent_probability = x.independent_probability, shared_probability = x.shared_probability}
        end
        return out
      end
      recipes[r.name] = {name = r.name, ingredients = list(r.ingredients), products = list(r.products), category = r.category or "crafting",
        energy = r.energy or 1, enabled = r.enabled == true}
      recipes[r.name].fluid = plan.recipe_fluids(recipes[r.name]) ~= nil
      for _, p in ipairs(recipes[r.name].products) do
        local uses = false
        for _, i in ipairs(recipes[r.name].ingredients) do if i.name == p.name then uses = true end end
        local key = (p.type == "fluid" and "fluid:" or "") .. p.name
        if not uses then
          sorted.push(producers, key, r.name)
        end
      end
    end
    for _, list in pairs(producers) do table.sort(list) end
    for _, t in ipairs(f.technologies or {}) do
      techs[t.name] = {name = t.name, prerequisites = t.prerequisites or {}, researched = t.researched == true}
      table.sort(techs[t.name].prerequisites)
      for _, r in ipairs(t.unlocks or {}) do
        sorted.push(unlocks, r, t.name)
      end
    end
    for _, s in ipairs(f.sources or {}) do sources[s] = {kind = "mine", text = "mined"} end
    -- (`fluid_miner`: the drill entity of the fluid resources, so the executor can plan a pumpjack for them.)
    for _, s in ipairs(f.fluid_sources or {}) do sources["fluid:" .. s] = {kind = "mine", text = "mined", miner = f.fluid_miner, entity = f.fluid_miner and "crude-oil" or nil} end
    local only_fluids, tiles = {}, {}
    for _, n in ipairs(f.fluids or {}) do only_fluids[n] = true end
    for _, n in ipairs(f.tiles or {}) do tiles[n] = true end
    for _, r in ipairs(f.wrong_surface or {}) do wrong[r] = true end
    local machines = f.machines or {crafting = {name = "assembler", speed = 1, unlocked = true}}
    local function boxes(m)
      local out = {}
      for _, x in ipairs(m.inputs or {}) do out[#out + 1] = {kind = "input", filter = x ~= "*" and x or nil} end
      for _, x in ipairs(m.outputs or {}) do out[#out + 1] = {kind = "output", filter = x ~= "*" and x or nil} end
      return out
    end
    -- imports = {item = {planets}}: items this surface can't give that those planets do; native = {items}:
    -- items it gives some other way (no import asked for below them). Without `imports`, no import logic.
    local elsewhere, native = f.imports, {}
    for _, n in ipairs(f.native or {}) do native[n] = true end
    local import = elsewhere and function(item)
      local p = not native[item] and elsewhere[item]
      return p and #p > 0 and p or nil
    end or nil
    return {
      planet = f.planet or "this planet",
      import = import,
      manufactured = function(item) return producers[item] ~= nil end, -- (its items have no prototypes to ask)
      native = function(item) return native[item] == true end,
      elsewhere = function(item) return elsewhere and elsewhere[item] or {} end,
      kind = function(name) return only_fluids[name] and "fluid" or "item" end,
      producers = function(item, kind) return producers[(kind == "fluid" and "fluid:" or "") .. item] or {} end,
      recipe = function(name) return recipes[name] end,
      consumers = function(fluid)
        local out = {}
        for name, r in pairs(recipes) do
          for _, i in ipairs(r.ingredients) do if i.type == "fluid" and i.name == fluid then out[#out + 1] = name; break end end
        end
        table.sort(out)
        return out
      end,
      enabled = function(name) return recipes[name].enabled end,
      surface_ok = function(name) return not wrong[name], "wrong surface" end,
      unlocks = function(name)
        local out = {}
        for _, t in ipairs(unlocks[name] or {}) do if not techs[t].researched then out[#out + 1] = t end end
        return out
      end,
      tech = function(name) return techs[name] end,
      source = function(item, kind) return sources[(kind == "fluid" and "fluid:" or "") .. item] end,
      pumps = function(fluid)
        local out = {present = tiles[fluid] == true, candidates = {}, other = {}}
        for _, p in ipairs(f.pumps or {}) do
          if p.fluid and p.fluid ~= fluid then out.other[#out.other + 1] = p.item or p.name
          else
            out.candidates[#out.candidates + 1] = {fluid = fluid, pump_item = p.item or p.name, pump_entity = p.name, unlocked = p.unlocked ~= false}
          end
        end
        return out
      end,
      -- (Of a category's machines in order, the first with fluid boxes for the recipe's fluids.)
      machine = function(category, recipe)
        local list = machines[category]
        if not list then return nil end
        if list.name then list = {list} end
        local fl = recipe and recipes[recipe] and plan.recipe_fluids(recipes[recipe])
        for _, m in ipairs(list) do
          if not fl or plan.boxes_fit(boxes(m), fl) then
            return {name = m.name, type = m.type or "assembling-machine", speed = m.speed or 1, unlocked = m.unlocked ~= false, item = m.item}
          end
        end
        return nil, list[1] and {name = list[1].name, why = "fluid"}
      end,
    }
  end
end

return P
