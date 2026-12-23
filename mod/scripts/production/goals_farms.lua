-- Farm, seed, recycle and sorting plans of a goal.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local locate = require("scripts.core.where")
local containers = require("scripts.core.containers")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local site = require("scripts.production.site")
local salvage = require("scripts.production.salvage")
local milestones = require("scripts.auto.milestones")

local P = {}

function P.init(M, shared)
  local DEFAULT_RATE = shared.DEFAULT_RATE
  local FARM_RETRY = shared.FARM_RETRY
  local FARM_RETRY_FAILED = shared.FARM_RETRY_FAILED
  local VANILLA_KIT = shared.VANILLA_KIT
  local ledger = shared.ledger
  local obtainable = shared.obtainable
  local power_sources = shared.power_sources

  ---------------------------------------------------------------------------
  -- Farms: an agricultural tower planting seeds and harvesting what grows, an inserter taking the harvest into
  -- a chest (farm.lua builds and keeps them). Planned from prototypes and what's at hand, any planet: the plant
  -- grows near home, its seed is held, in a starter chest, harvested or makeable, a tower that takes the seed
  -- is held, in a starter chest or makeable, with a fuel it burns or a power network near home, and the
  -- inserter and chest can be had.

  -- Starter chests: the map's own containers (neutral force) within this many tiles of home.
  M.STARTER_RADIUS = 64

  -- What's at hand for farming: {held = {item = count}, chest = {item = count}}: the engineer's own inventory
  -- (owner isolation) and starter chests near `home`.
  function M.farm_supplies(e, home)
    local supplies = {held = {}, chest = {}}
    for _, c in ipairs(e.surface.find_entities_filtered{position = home, radius = M.STARTER_RADIUS,
        type = containers.CHEST_TYPES, force = "neutral"}) do
      local inv = c.get_inventory(defines.inventory.chest)
      for _, s in ipairs(inv and inv.get_contents() or {}) do supplies.chest[s.name] = (supplies.chest[s.name] or 0) + s.count end
    end
    local inv = e.get_main_inventory()
    for _, s in ipairs(inv and inv.get_contents() or {}) do supplies.held[s.name] = (supplies.held[s.name] or 0) + s.count end
    return supplies
  end

  -- Steps taking `wants` ({item, count}) from the starter chests near `home`, in a fixed order: steps, and {item = count} they give.
  function M.starter_takes(e, home, wants)
    local steps, got = {}, {}
    local chests = e.surface.find_entities_filtered{position = home, radius = M.STARTER_RADIUS,
      type = containers.CHEST_TYPES, force = "neutral"}
    table.sort(chests, function(a, b)
      if a.position.x ~= b.position.x then return a.position.x < b.position.x end
      return a.position.y < b.position.y
    end)
    for _, want in ipairs(wants) do
      local item, n = want[1], want[2]
      for _, c in ipairs(chests) do
        local have = n > 0 and c.get_item_count(item) or 0
        if have > 0 then
          local k = math.min(have, n)
          steps[#steps + 1] = {action = "take", item = item, count = k, x = c.position.x, y = c.position.y}
          got[item] = (got[item] or 0) + k
          n = n - k
        end
      end
    end
    return steps, got
  end

  -- Fuels at hand (a set of item names): the non-building fuels (reach.fuels) the engineer holds or a starter chest
  -- near `home` has. Goals count a burner machine they fuel as usable (game_graph's `at_hand`), and fluid lines take
  -- them from there (cells.lua).
  function M.fuel_at_hand(e, home)
    local supplies = M.farm_supplies(e, home)
    local out
    for _, f in ipairs(reach.fuels()) do
      if (supplies.held[f.name] or 0) > 0 or (supplies.chest[f.name] or 0) > 0 then
        out = out or {}
        out[f.name] = true
      end
    end
    return out
  end

  -- The plant's products, in its own order (the first is what a farm of its seed is for).
  local function plant_products(plant)
    local out = {}
    local props = prototypes.entity[plant].mineable_properties
    for _, p in ipairs(props and props.minable and props.products or {}) do
      if p.type == "item" then out[#out + 1] = p.name end
    end
    return out
  end

  -- Whether `item` is a seed or a product of a plant grown from one (what an agricultural tower can farm).
  function M.farm_item(item)
    local it = prototypes.item[item]
    if it and it.plant_result then return true end
    for _, si in pairs(prototypes.item) do
      if si.plant_result then
        for _, p in ipairs(plant_products(si.plant_result.name)) do if p == item then return true end end
      end
    end
    return false
  end

  -- A farm for `item` (a plant's product, or a seed: farming what it grows), or nil and why the best plant can't
  -- be farmed yet (nil, nil: no plant gives it). `g` is the goal's game graph (its reach context around home).
  function M.farm_plan(rec, g, item)
    local e = rec.entity
    local it = prototypes.item[item]
    local plants = {}
    if it and it.plant_result then
      plants[1] = it.plant_result.name
    else
      for _, src in ipairs(sources.of(item)) do
        local proto = prototypes.entity[src.name]
        if proto and proto.type == "plant" then plants[#plants + 1] = src.name end
      end
      table.sort(plants)
    end
    if #plants == 0 then return nil end
    local rctx = g.rctx
    local home = rctx.center
    local supplies = M.farm_supplies(e, home)
    local have = {held = {}, chest = {}}
    for k in pairs(supplies.held) do have.held[k] = true end
    for k in pairs(supplies.chest) do have.chest[k] = true end
    local powered = #power_sources(e.surface, e.force, home) > 0
    local function obtainable_part(name)
      return have.held[name] or have.chest[name] or (obtainable(e.force, name) and reach.makeable(rctx, name))
    end
    local function how(name)
      local text = M.how_to_get and M.how_to_get(rec, name)
      return text and (" (" .. text .. ")") or ""
    end
    local why
    for _, plant in ipairs(plants) do
      local p = reach.planting(rctx, plant, have, powered)
      if p then
        local missing = {}
        if not p.grows then
          missing[#missing + 1] = plant .. " doesn't grow near home" .. (p.tiles and (" (it needs " .. table.concat(p.tiles, ", ") .. ")") or "")
        end
        if not p.seed_from then missing[#missing + 1] = "no " .. p.seed .. " here" .. how(p.seed) end
        local t = p.tower
        local proto = t and prototypes.entity[prototypes.item[t.item].place_result.name]
        local electric = proto and proto.electric_energy_source_prototype ~= nil
        if not t then
          missing[#missing + 1] = "no agricultural tower takes " .. p.seed
        else
          if not (t.supplied or t.makeable) then missing[#missing + 1] = "no " .. t.item .. how(t.item) end
          if not t.energy then
            missing[#missing + 1] = t.burner and ("nothing here fuels the " .. t.item) or "no power network near home for the " .. t.item
          end
        end
        local kit = M.cell_kit(e.force, false, rctx)
        local parts = {kit.inserter, kit.chest}
        if electric then parts[#parts + 1] = VANILLA_KIT.pole end
        for _, part in ipairs(parts) do
          if not obtainable_part(part) then missing[#missing + 1] = "no " .. part .. how(part) end
        end
        if #missing == 0 then
          local products = plant_products(plant)
          local self_seeding = false
          for _, x in ipairs(products) do if x == p.seed then self_seeding = true end end
          local product = item
          if it and it.plant_result then
            product = products[1] or item
            for _, x in ipairs(products) do if x ~= p.seed then product = x; break end end
          end
          -- (A burner inserter's fuel: what it burns here.)
          local inserter_fuel = M.burner_fuel(prototypes.entity[kit.inserter], e.surface, e.force, home)
          return {plant = plant, seed = p.seed, product = product, products = products, self_seeding = self_seeding,
            seed_from = p.seed_from, tower = t.item, entity = proto.name, electric = electric,
            fuel = (not electric) and t.energy or nil, inserter = kit.inserter, chest = kit.chest,
            pole = electric and VANILLA_KIT.pole or nil, inserter_fuel = inserter_fuel, harvested = 0, seen = 0,
            -- (bind: its tower is bound to this farm when the engineer builds it, farm.placed.)
            home = {x = home.x, y = home.y}, bind = true}
        end
        why = why or table.concat(missing, "; ")
      end
    end
    return nil, why
  end

  -- A farm goal: one BUILD task (the tower, its inserter and chest) and a VERIFY task (the harvest reaches the chest).
  local function add_farm(rec, book, key, rate, origin, farm)
    local e = rec.entity
    local goal = {id = "g" .. book.next, key = key, kind = "farm", item = farm.product, rate = rate, origin = origin,
      root_origin = origin, status = "ACTIVE", created = game.tick, surface = e.surface.name, made = 0, units = {}, samples = {},
      farm = farm, trace = {"farm: " .. farm.seed .. " -> " .. farm.plant .. " -> " .. table.concat(farm.products, " + ") ..
        ", planted and harvested by a " .. farm.tower .. " (" .. (farm.electric and "power" or ("burns " .. tostring(farm.fuel))) ..
        "), its harvest taken by a " .. farm.inserter .. " into a " .. farm.chest,
        "seed: " .. farm.seed_from .. (farm.self_seeding and " (the plant gives its seed back: self-seeding)" or " (finite: the plant doesn't give it back)")}}
    book.next = book.next + 1
    goal.tasks = {
      {kind = "BUILD", target = farm.tower, item = farm.product, rate = rate, count = 1, machine = farm.entity, executor = "farm"},
      {kind = "VERIFY", target = farm.product, rate = rate, farm = true},
    }
    for _, t in ipairs(goal.tasks) do
      t.id = goal.id .. "/" .. t.kind:lower() .. ":" .. t.target
      t.parent, t.status = goal.id, "AVAILABLE"
    end
    book.list[#book.list + 1] = goal
    M.touch(goal, rec.id)
    return goal, false
  end

  -- The seeds (by name) whose plant gives `item`: from the prototypes alone, worked out once.
  local seed_names = {}
  local function seeds_giving(item)
    local names = seed_names[item]
    if names then return names end
    names = {}
    for name, si in pairs(prototypes.item) do
      if si.plant_result then
        for _, p in ipairs(plant_products(si.plant_result.name)) do if p == item then names[#names + 1] = name; break end end
      end
    end
    table.sort(names)
    seed_names[item] = names
    return names
  end

  -- A farm goal on the agricultural tower standing at `at` (the owner's or an allowed player's, on the engineer's
  -- force): `item` a seed it takes or a product of a plant grown from one. Its soil is checked for that seed and
  -- its fuel; farm.lua then adds the harvest inserter and chest (or uses ones already taking from it) and keeps it
  -- fuelled and seeded, as for a tower it built. Fails saying why it can't.
  function M.add_farm_at(rec, item, at, rate, origin)
    local e = rec.entity
    local surface = e.surface
    local tower = surface.find_entities_filtered{type = "agricultural-tower", position = at, radius = 2}[1]
    local where = serpent.line(util.pos(at))
    if not tower then util.fail("No agricultural tower at " .. where .. " (observe or marks give positions)") end
    local user = tower.last_user
    if tower.force ~= e.force or (user and not util.may_use(rec, user)) then
      util.fail("The " .. tower.name .. " at " .. where .. " isn't one you may use (another force's, or placed by a player who can't use you)")
    end
    local proto = tower.prototype
    -- The seed and plant: the item itself as a seed, else the first seed (by name) the tower takes whose plant gives it.
    local it = prototypes.item[item]
    local cands = {}
    if it and it.plant_result then
      local p = site.seed_plant(tower.name, item)
      if not p then util.fail("The " .. tower.name .. " doesn't take " .. item) end
      cands[1] = {seed = item, plant = p}
    else
      for _, name in ipairs(seeds_giving(item)) do
        local p = site.seed_plant(tower.name, name)
        if p then cands[#cands + 1] = {seed = name, plant = p} end
      end
      if #cands == 0 then util.fail("No seed the " .. tower.name .. " takes grows into " .. item) end
    end
    -- The seed whose plant grows on the cells around this tower (site.plantable is the one owner of that): cells
    -- growing the crop already count (the tower harvests them and plants again), else free cells. Of those that
    -- fit, one held or in a starter chest first, then by name. None fits: the first one's reason, said.
    local supplies = #cands > 1 and M.farm_supplies(e, locate.home(rec)) or {held = {}, chest = {}}
    for _, c in ipairs(cands) do
      c.n, c.total = site.plantable(surface, tower.name, tower.position, {plant = c.plant, free = true})
      c.growing = c.n == 0 and site.plantable(surface, tower.name, tower.position, {plant = c.plant}) or 0
      c.fits = c.n > 0 or c.growing > 0
      c.at_hand = (supplies.held[c.seed] or supplies.chest[c.seed]) and true or false
    end
    local best
    for _, c in ipairs(cands) do
      if c.fits and (not best or (c.at_hand and not best.at_hand)) then best = c end
    end
    if not best then
      local c = cands[1]
      local needs = site.needs(c.plant)
      util.fail("None of the " .. c.total .. " cells around the " .. tower.name .. " at " .. where .. " can grow " .. c.seed ..
        (needs and (": " .. needs .. ", or water or buildings in them") or " (water or buildings in them)") ..
        (#cands > 1 and (" (nor any of the " .. #cands .. " seeds giving " .. item .. ")") or ""))
    end
    local seed, plant = best.seed, best.plant
    -- Claimed already: any owner's goal (not cancelled) farming this tower, by its unit number or its position
    -- (farm.at, or a farm's own site). The same owner's for the same seed is that goal; anything else is refused.
    local book = ledger(rec.id)
    local tp = util.pos(tower.position)
    local function same(p) return p and math.abs(p.x - tp.x) < 0.6 and math.abs(p.y - tp.y) < 0.6 end
    local owners = sorted.keys(storage.goals or {})
    for _, o in ipairs(owners) do
      for _, goal in ipairs(storage.goals[o].list) do
        local F = goal.farm
        -- (A goal blocked because the tower it farmed was replaced doesn't hold this one: the caller's own is
        -- cancelled, as a blocked goal asked for again is.)
        local stale = F and F.unit and F.unit ~= tower.unit_number and goal.status == "BLOCKED"
        if stale and o == rec.id then
          goal.status = "CANCELLED" M.touch(goal, o)
          if M.farm_release then M.farm_release(goal) end
        end
        if F and not stale and goal.surface == surface.name and goal.status ~= "CANCELLED"
            and (F.unit == tower.unit_number or same(F.at) or same(F.site and F.site.tower)) then
          if o ~= rec.id then
            util.fail("The " .. tower.name .. " at " .. where .. " is already farmed by another player's engineer")
          end
          if F.seed ~= seed then
            util.fail("The " .. tower.name .. " at " .. where .. " already farms " .. F.seed .. " (goal " .. goal.id .. "); cancel that goal first")
          end
          if goal.status == "PAUSED" and origin == "PLAYER" then goal.status, goal.reason = goal.paused_from or "ACTIVE", nil end
          return goal, true
        end
      end
    end
    local home = locate.home(rec)
    local electric = proto.electric_energy_source_prototype ~= nil
    local fuel
    if not electric then
      fuel = M.burner_fuel(proto, surface, e.force, home)
      local inv = not fuel and tower.get_fuel_inventory()
      local held = inv and inv.get_contents()[1]
      fuel = fuel or (held and held.name)
      if not fuel then util.fail("Nothing here fuels the " .. tower.name .. " at " .. where) end
    end
    local products = plant_products(plant)
    local self_seeding = false
    for _, x in ipairs(products) do if x == seed then self_seeding = true end end
    local product = item
    if it and it.plant_result then
      product = products[1] or item
      for _, x in ipairs(products) do if x ~= seed then product = x; break end end
    end
    local kit = M.cell_kit(e.force, false, reach.context(e.force, surface, home))
    local supplies = M.farm_supplies(e, home)
    local farm = {plant = plant, seed = seed, product = product, products = products, self_seeding = self_seeding,
      seed_from = (supplies.held[seed] and "held") or (supplies.chest[seed] and "a starter chest") or "none at hand yet",
      tower = proto.items_to_place_this[1].name, entity = tower.name, electric = electric, fuel = fuel,
      inserter = kit.inserter, chest = kit.chest, pole = electric and VANILLA_KIT.pole or nil,
      inserter_fuel = M.burner_fuel(prototypes.entity[kit.inserter], surface, e.force, home), harvested = 0, seen = 0,
      home = {x = home.x, y = home.y}, at = tp, unit = tower.unit_number, force = tower.force.name}
    return add_farm(rec, book, "farm:" .. product .. ":" .. surface.name .. ":" .. tp.x .. "," .. tp.y, rate or DEFAULT_RATE, origin, farm)
  end

  -- A recycle goal (Fulgora: what only a recycler gives, reach.recycle_for): the engineer feeds a recycler of its own by
  -- hand (salvage.lua) and carries the products into a chest. It ends at a count, never at a measured rate, and says
  -- "hand-fed recycling", never "automated". The count: the goal's rate times RECYCLE_MINUTES (a goal has only a rate;
  -- one item a minute asks for 5), at least 1 and at most RECYCLE_MAX.
  local RECYCLE_MINUTES = 5

  local RECYCLE_MAX = 100

  local function add_recycle(rec, book, key, rate, origin, route, kit, sort, sci)
    local e = rec.entity
    local count = math.min(RECYCLE_MAX, math.max(1, math.ceil(rate * RECYCLE_MINUTES - 1e-9)))
    -- (A red science goal's item is the pack, made by an assembler of the sorting cell from the copper plates it sorts.)
    local item = sci and sci.recipe or route.item
    local goal = {id = "g" .. book.next, key = key, kind = "recycle", item = item, rate = rate, origin = origin,
      root_origin = origin, status = "ACTIVE", created = game.tick, surface = e.surface.name, force = e.force.name, made = 0, units = {},
      samples = {}, recycle = {from = route.from, machine = route.machine, count = count, collected = 0, chest = kit.chest},
      trace = {"recycle: " .. route.item .. " only comes out of a " .. route.machine .. " here; the engineer feeds it " .. route.from ..
        " by hand in batches (" .. tostring(route.power or "no power source") .. " powers it) and carries the " .. route.item ..
        " to a " .. kit.chest,
        "ends when " .. count .. " " .. route.item .. " are in the chest (" .. RECYCLE_MINUTES .. " minutes of the asked rate, " .. RECYCLE_MAX ..
        " at most): collected by hand-fed recycling, not an automated line"}}
    if sort then
      -- A sorting cell: two recyclers and filtered inserters sort scrap into gears and copper plates, the scrap still brought by hand.
      goal.recycle.sort = {inserter = VANILLA_KIT.inserter}
      goal.recycle.sci = sci
      goal.trace = {"sorting cell: " .. route.item .. " only comes out of recycling " .. route.from .. ", which scrap gives; the engineer brings scrap " ..
        "by hand into a chest (not an automated feed), a " .. route.machine .. " recycles it and filtered inserters sort the products: gears " ..
        (sci and ("straight into an " .. sci.machine .. " making " .. item .. ", ") or "into one chest, ") .. route.from .. " into a second " ..
        route.machine .. " whose " .. route.item .. " goes " .. (sci and "to the assembler" or "into another chest") .. ", the rest into overflow chests",
        "ends when " .. count .. " " .. item .. " are in its chest (" .. RECYCLE_MINUTES .. " minutes of the asked rate, " .. RECYCLE_MAX ..
        " at most), with the rate measured over the game time it took"}
    end
    book.next = book.next + 1
    goal.tasks = {
      {kind = "BUILD", target = route.machine, item = item, rate = rate, count = 1, machine = route.machine, executor = sort and "sort" or "recycle", sci = sci ~= nil},
      {kind = "VERIFY", target = item, rate = rate, recycle = true},
    }
    for _, t in ipairs(goal.tasks) do
      t.id = goal.id .. "/" .. t.kind:lower() .. ":" .. t.target
      t.parent, t.status = goal.id, "AVAILABLE"
    end
    book.list[#book.list + 1] = goal
    M.touch(goal, rec.id)
    return goal, false
  end

  -- A sorting-cell goal (salvage.lua) for `item` (copper plates, or red science packs with `sci`): blocked RATE_LIMIT before anything is
  -- built when the lightning power the cell can have gives less than asked.
  function M.add_sorting(rec, book, key, rate, origin, route, kit, item, sci, assume)
    local e = rec.entity
    -- The scrap drill (when the force has one and a scrap patch is near): it runs on the same lightning as the recycler, so the
    -- energy per scrap is both machines'; without it the engineer carries the scrap and the recycler alone uses the lightning.
    local home = locate.home(rec)
    local drilled = salvage.drill_now(e) ~= nil and e.surface.count_entities_filtered{name = "scrap", position = home, radius = 150, limit = 1} > 0
    local most, acc, by_hand = salvage.sort_limit(e, route, assume or salvage.accumulators(e), drilled)
    local how = function(n) return n .. " accumulator" .. (n == 1 and "" or "s") end
    -- Nothing the lightning could power: said before anything is built.
    if most and most <= 0.01 then
      local goal, again = add_recycle(rec, book, key, rate, origin, route, kit, true, sci)
      M.block(rec, goal, "RATE_LIMIT", item .. " off a sorting cell needs lightning power and with " .. how(acc) .. " it gives next to nothing")
      return goal, again
    end
    -- Asked for more than the lightning gives: built for what it gives (the goal's target, which its end measures against), and said.
    local capped = most and rate > most
    local goal, again = add_recycle(rec, book, key, capped and most or rate, origin, route, kit, true, sci)
    goal.recycle.expect_drill = drilled or nil
    if capped then
      local planet = e.surface.name:sub(1, 1):upper() .. e.surface.name:sub(2)
      goal.capped = "asked " .. util.rate_text(rate) .. "; lightning power on " .. planet .. " caps this at about " .. util.rate_text_down(most) ..
        (drilled and (" with a scrap drill on the same lightning (" .. util.rate_text_down(by_hand) .. " if I carried the scrap by hand)") or "") ..
        ", so I'm building for that (one lightning-rod keeps a recycler running " .. math.floor(salvage.UPTIME[0] * 100 + 0.5) .. "% of the day, " ..
        math.floor(salvage.UPTIME[1] * 100 + 0.5) .. "% with an accumulator, " .. math.floor(salvage.UPTIME[2] * 100 + 0.5) ..
        "% with two, measured; with " .. how(acc) .. (acc < salvage.MAX_ACC and ", more only with more accumulators" or "") .. ")"
      goal.trace[#goal.trace + 1] = goal.capped
    end
    return goal, again
  end

  -- A new goal to automate `item` at `rate` per minute, or the same one if it's already there.
  -- origin: "PLAYER" (the owner asked) or "AUTONOMOUS" (keep-busy chose it).
  -- What a blocked plan waits for that only a recycler gives (reach.recycle_for: Fulgora's green circuits and
  -- plates), the most downstream first: the goal's item, its recipes' products, then raws. Only said: no goal
  -- runs a recycler (salvage.lua does, for keep-busy's research steps), and one is fed by hand.
  local function recycler_blocker(rec, p, item, home)
    local e = rec.entity
    local rctx = reach.context(e.force, e.surface, home, {fluids = true})
    local wanted = {item}
    for i = #p.recipes, 1, -1 do wanted[#wanted + 1] = p.recipes[i].item end
    for _, r in ipairs(p.raw) do
      if not (r.supplied or r.fluid) then wanted[#wanted + 1] = r.item end
    end
    for _, name in ipairs(wanted) do
      local s = prototypes.item[name] and reach.recycle_for(rctx, name)
      if s then
        local standing = salvage.standing(rec, s.machine)
        local todo = standing and ("recycle " .. s.from .. " for " .. s.item .. " in my " .. s.machine) or milestones.recycle_step(s)
        return {code = "NEEDS_RECYCLER", what = s.item, text = s.item .. " only comes out of a recycler here, fed by hand (not an automated line), " ..
          "and goals don't run one yet: " .. todo ..
          ((standing or not s.blocker) and ". Do it with place, insert and take; keep-busy does it by itself only for research that needs it" or "") ..
          (salvage.sort_route(s) and ". Once electronics is researched a goal for copper-plate builds a sorting cell (two recyclers, filtered inserters, scrap brought by hand) " ..
            "and, once automation is, one for automation-science-pack adds an assembler to it, so ask for those instead (limited by the lightning power)" or "")}
      end
    end
  end

  -- Whether `p` is in the planting area of a tower of the engineer's farm goals (the crops there are the farm's, never cleared for a building).
  function M.in_farm_area(rec, p)
    for _, goal in ipairs(ledger(rec.id).list) do
      local a = goal.farm and goal.status ~= "CANCELLED" and goal.farm.area
      if a and geometry.inside(p, a) then return true end
    end
    return false
  end

  -- Whether `from` is `item` or spoils into it, through up to three steps (Lignumis: gold-bacteria spoil into gold-ore in a minute).
  local function ends_as(from, item, depth)
    if from == item then return true end
    if (depth or 0) >= 3 then return false end
    for _, pre in ipairs(sources.spoils_into(item)) do
      if ends_as(from, pre, (depth or 0) + 1) then return true end
    end
    return false
  end

  -- What `item` turns into by spoiling, each step (up to three): a farm's product gold-bacteria is gold-ore in its chest a minute later.
  local function spoils_to(item)
    local out, cur = {}, item
    for _ = 1, 3 do
      local it = prototypes.item[cur or ""]
      local r = it and it.spoil_result
      if not r then break end
      out[#out + 1] = r.name
      cur = r.name
    end
    return out
  end

  -- What `item` turns into by spoiling, step by step (farm.lua keeps these in the harvest chest).
  function M.spoils_chain(item) return spoils_to(item) end

  -- The engineer's farm goals (not cancelled, on its surface) whose plant gives `item`, or something that spoils into it (in the harvest chest).
  function M.farms_of(rec, item)
    local out = {}
    for _, goal in ipairs(ledger(rec.id).list) do
      local F = goal.farm
      if F and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED" and goal.surface == rec.entity.surface.name then
        local gives = F.product == item
        for _, x in ipairs(F.products or {}) do gives = gives or x == item end
        -- (Only the product a goal asked for: the seed and by-products it also gives aren't what the goal farms.)
        gives = gives or (F.product ~= nil and F.product ~= F.seed and ends_as(F.product, item))
        if gives then out[#out + 1] = goal end
      end
    end
    return out
  end

  -- The items some farm goal of the engineer's gives: set. (What the wild plants' horizon check isn't the only source of.)
  function M.farmed_items(rec)
    local out = {}
    for _, goal in ipairs(ledger(rec.id).list) do
      local F = goal.farm
      if F and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED" and goal.surface == rec.entity.surface.name then
        for _, x in ipairs(F.products or {}) do out[x] = true end
        if F.product then
          out[F.product] = true
          for _, x in ipairs(spoils_to(F.product)) do out[x] = true end
        end
      end
    end
    return out
  end

  -- What the harvest chests of the engineer's farm goals hold of `item`, and those chests (entities).
  function M.farm_stock(rec, item)
    local n, chests = 0, {}
    for _, goal in ipairs(M.farms_of(rec, item)) do
      local F = goal.farm
      local at = F.site and F.site.chest
      local chest = at and rec.entity.surface.find_entities_filtered{type = "container", force = rec.entity.force, position = at, radius = 0.5}[1]
      if chest then
        n = n + chest.get_item_count(item)
        chests[#chests + 1] = chest
      end
    end
    return n, chests
  end

  -- The engineer's goal making `seed` (a fluid line: Obsidiax's seeds from lava in the ice foundry), not cancelled, on its surface.
  function M.seed_goal(rec, seed)
    for _, goal in ipairs(ledger(rec.id).list) do
      if goal.kind == "automate" and goal.item == seed and goal.status ~= "CANCELLED" and goal.surface == rec.entity.surface.name then return goal end
    end
  end

  -- What the output chests of the goals making `seed` hold, and those chests.
  function M.seed_stock(rec, seed)
    local n, chests = 0, {}
    for _, goal in ipairs(ledger(rec.id).list) do
      local at = goal.kind == "automate" and goal.item == seed and goal.status ~= "CANCELLED" and goal.block and goal.block.fluid and goal.block.fluid.chest
      local chest = at and rec.entity.surface.find_entities_filtered{type = "container", force = rec.entity.force, position = at, radius = 0.5}[1]
      if chest then
        n = n + chest.get_item_count(seed)
        chests[#chests + 1] = chest
      end
    end
    return n, chests
  end

  -- A farm's finite seeds run out: a goal making the seed where a recipe gives it from what is here (Obsidiax: 1000 lava in the ice foundry,
  -- a fluid line), added once an hour at most; the engineer carries its chest's seeds to the tower. The goal (or nil, why) and whether new.
  function M.ensure_seed_goal(rec, F, origin)
    local have = M.seed_goal(rec, F.seed)
    if have then return have end
    rec.seed_tried = rec.seed_tried or {}
    local tried = rec.seed_tried[F.seed]
    if tried and game.tick - tried < FARM_RETRY then return nil end
    rec.seed_tried[F.seed] = game.tick
    local makes
    local names = sorted.keys(prototypes.recipe)
    for _, name in ipairs(names) do
      local r = prototypes.recipe[name]
      for _, pr in ipairs(r.products) do
        if pr.name == F.seed and not r.hidden and not name:find("recycling", 1, true) then makes = makes or name end
      end
    end
    if not makes then return nil end
    -- (The recipe pinned: asked for a seed no recipe enabled makes yet, the goal would be a farm of what it grows.)
    local ok, goal = pcall(M.add, rec, F.seed, 6, origin, makes)
    if not ok then util.unexpected("goal " .. F.seed, goal) end
    if not ok then F.seed_err = tostring(goal) end
    if ok and goal and goal.kind == "automate" then goal.for_farm = true return goal, true end
    return nil
  end

  -- A goal smelting a plant's product by hand from wild plants (goal.watch, set when planned): once few of those plants are left near home, a
  -- farm for it is added at once, while the engineer still holds plates for the tower's inserter (waiting until none are left leaves it nothing to
  -- build one from). Looked at every 10 s of game time; the farm once per hour at most (ensure_farm).
  M.WILD_LOW = 10

  function M.watch_wild(rec, goal)
    if not goal.watch or game.tick - (goal.watch_at or 0) < 600 then return end
    goal.watch_at = game.tick
    local e = rec.entity
    local home = locate.home(rec)
    for _, w in ipairs(goal.watch) do
      if not M.farmed_items(rec)[w.item] then
        local have = sources.count_near(e.surface, "plants:" .. w.entity, {w.entity}, home, M.WILD_LOW + 1)
        if have <= M.WILD_LOW then
          local fg = M.ensure_farm(rec, w.item, w.rate, goal.origin)
          if fg then
            goal.farm_fed = goal.farm_fed or {}
            goal.farm_fed[w.item] = fg.id
          end
        end
      end
    end
  end

  -- A new farm whose seeds are finite and that a recipe here can make more of: the goal making them is added with it (not once the tower runs
  -- short), so the farm's harvest is kept for building that line from the start (autopilot.seed_pending).
  function M.seed_with_farm(rec, farm_goal, origin)
    local F = farm_goal.farm
    if F and not F.self_seeding and not F.loop then
      local sg = M.ensure_seed_goal(rec, F, origin)
      if sg then F.seed_goal = sg.id end
    end
  end

  -- A farm goal for `item` (a plant's product) when the wild plants won't last: the engineer's own one if there is (never a second), else added
  -- where a tower can be used now (farm_plan). Nil, why when none can be. Tried once an hour per item.
  -- What a farm grows for `item`: itself when a plant gives it (or it is a seed), else the first item spoiling into it that a plant gives
  -- (Lignumis's gold-ore: the gold-stromatolite-plant gives gold-bacteria, which spoil into it).
  local function farm_item(item, depth)
    local it = prototypes.item[item]
    if it and it.plant_result then return item end
    for _, s in ipairs(sources.of(item)) do
      local proto = prototypes.entity[s.name]
      if proto and proto.type == "plant" then return item end
    end
    if (depth or 0) >= 3 then return nil end
    for _, pre in ipairs(sources.spoils_into(item)) do
      local got = farm_item(pre, (depth or 0) + 1)
      if got then return got end
    end
    return nil
  end

  M.farm_item = function(item) return farm_item(item) end

  function M.ensure_farm(rec, item, rate, origin)
    local have = M.farms_of(rec, item)
    if have[1] then return have[1] end
    local wanted = item
    item = farm_item(item) or item
    if item ~= wanted then
      have = M.farms_of(rec, item)
      if have[1] then return have[1] end
    end
    rec.farm_tried = rec.farm_tried or {}
    rec.farm_why = rec.farm_why or {}
    local tried = rec.farm_tried[item]
    -- (A try that found no way is made again in five minutes: what was missing (a tower, a part, research) may be there by then.)
    if tried and game.tick - tried < FARM_RETRY_FAILED then return nil, rec.farm_why[item] end
    rec.farm_tried[item] = game.tick
    local e = rec.entity
    local home = locate.home(rec)
    -- A tower of the engineer's standing already, farmed by no goal (placed by hand: a model puts one down and plants by hand): that one first.
    -- (Its own, or one near home: each is tried in full.)
    local towers = {}
    for _, tower in ipairs(e.surface.find_entities_filtered{type = "agricultural-tower", force = e.force}) do
      if (rec.built or {})[tower.unit_number] or util.distance(tower.position, home) <= sources.REACH then towers[#towers + 1] = tower end
    end
    table.sort(towers, function(a, b)
      local da, db = util.distance(a.position, home), util.distance(b.position, home)
      if da ~= db then return da < db end
      return a.unit_number < b.unit_number
    end)
    for _, tower in ipairs(towers) do
      local ok, goal = pcall(M.add_farm_at, rec, item, tower.position, math.max(1, math.floor(rate or DEFAULT_RATE)), origin)
      if not ok then util.unexpected("farm goal " .. item, goal) end
      if ok and goal and goal.farm and goal.status ~= "BLOCKED" then
        rec.farm_why[item] = nil
        M.seed_with_farm(rec, goal, origin)
        return goal
      end
    end
    local g = M.game_graph(e.force, e.surface, home, M.fuel_at_hand(e, home))
    local farm, why = M.farm_plan(rec, g, item)
    if not farm then
      rec.farm_why[item] = why or "no agricultural tower can be used here"
      return nil, rec.farm_why[item]
    end
    local ok, goal = pcall(M.add, rec, item, math.max(1, math.floor(rate or DEFAULT_RATE)), origin)
    if not ok then util.unexpected("goal " .. item, goal) end
    if ok and goal and goal.farm and goal.status ~= "BLOCKED" then
      rec.farm_why[item] = nil
      M.seed_with_farm(rec, goal, origin)
      return goal
    end
    rec.farm_why[item] = ok and goal and goal.reason or tostring(goal)
    return nil, rec.farm_why[item]
  end

  shared.add_farm = add_farm
  shared.add_recycle = add_recycle
  shared.recycler_blocker = recycler_blocker
end

return P
