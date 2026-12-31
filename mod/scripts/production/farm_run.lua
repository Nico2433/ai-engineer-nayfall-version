-- Running a farm: supplying and keeping the loop, M.decide, harvest events, evaluation and upkeep.
-- Part of farm (facade): this file's functions are installed on the facade table by init(M, shared).

local words = require("scripts.words.init")
local handcraft = require("scripts.core.handcraft")
local core_proto = require("scripts.core.proto")
local util = require("scripts.core.util")
local feed = require("scripts.job.feed")
local geometry = require("scripts.core.geometry")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local site = require("scripts.knowledge.site")
local memory = require("scripts.crew.memory")
local stash = require("scripts.production.stash")
local ledger = require("scripts.knowledge.goals_ledger")
local by_type = require("scripts.core.built")

local P = {}

function P.init(M, shared)
  local EVAL_TICKS = shared.EVAL_TICKS
  local FUEL_FILL = shared.FUEL_FILL
  local FUEL_LOW = shared.FUEL_LOW
  local INSERTER_FUEL = shared.INSERTER_FUEL
  local LOOP_PRIME = shared.LOOP_PRIME
  local MAKE_CHECK = shared.MAKE_CHECK
  local PEAT_FILL = shared.PEAT_FILL
  local PEAT_LOW = shared.PEAT_LOW
  local SEED_BATCH = shared.SEED_BATCH
  local SEED_LOW = shared.SEED_LOW
  local SEED_MAKE = shared.SEED_MAKE
  local add_loop = shared.add_loop
  local cap = shared.cap
  local find = shared.find
  local loop_starved = shared.loop_starved
  local part_at = shared.part_at
  local set_filter = shared.set_filter
  local tower_of = shared.tower_of

  local function job(goal, steps, describe)
    return {kind = "steps", describe = describe, args = {steps = steps},
      info = {goal_id = goal.id, origin = goal.origin, label = "farm for " .. goal.item}}
  end

  -- Whether the seed can be made here now (asked every MAKE_CHECK ticks: a reach context costs a few ms).
  local function seed_makeable(rec, F)
    if F.make_at and game.tick < F.make_at then return F.makeable end
    local e = rec.entity
    F.make_at = game.tick + MAKE_CHECK
    F.makeable = handcraft.enabled_for(e.force, F.seed) ~= nil and reach.makeable(reach.context(e.force, e.surface, F.home or e.position), F.seed) or false
    return F.makeable
  end

  -- Whether the seed can be had from what the world gives now, by hand or machine, fluids too (asked every MAKE_CHECK ticks).
  local function seed_in_world(rec, F)
    local e = rec.entity
    if not F.world_at or game.tick >= F.world_at then
      F.world_at = game.tick + MAKE_CHECK
      F.world = reach.makeable(reach.context(e.force, e.surface, F.home or e.position, {fluids = true}), F.seed) or false
    end
    return F.world
  end

  -- Whether a goal making the seed can still give any: not one whose every recipe takes this farm's own harvest (Gleba's fruit into
  -- seeds) with none of that harvest left. (Obsidiax's seeds come from lava.)
  local function seed_coming(rec, F, tower, chest)
    local sg, p = goals.seed_goal(rec, F.seed), F.product
    if not sg or sg.status == "BLOCKED" then return false end
    if not p or goals.outside.have(rec, p) > 0 or (chest and chest.get_item_count(p) > 0) or (tower and tower.get_item_count(p) > 0) then
      return true
    end
    for _, name in ipairs(core_proto.recipes_making(F.seed)) do
      local r = prototypes.recipe[name]
      if r and not r.hidden then
        local takes = false
        for _, i in ipairs(r.ingredients) do takes = takes or i.name == p end
        if not takes then return true end
      end
    end
    return false
  end

  -- Whether farm goal `goal` can't start again as things are: nothing grows there, no seed lies in its tower or chest, and none can be got
  -- (held, in a chest the engineer takes from, made already or from what the world gives now), and none is coming from a goal.
  function M.farm_dead(rec, goal)
    local F, e = goal.farm, rec.entity
    local S = F.site
    if not (S and F.area) or e.surface.count_entities_filtered{name = F.plant, area = F.area, limit = 1} > 0 then return false end
    local tower = tower_of(e.surface, F, S.tower, rec)
    local chest = find(e.surface, F.chest, S.chest, F.force)
    return not ((tower and tower.get_item_count(F.seed) > 0) or (chest and chest.get_item_count(F.seed) > 0)
      or goals.outside.have(rec, F.seed) > 0 or goals.farm_supplies(e, F.home or e.position).chest[F.seed]
      or goals.seed_stock(rec, F.seed) > 0 or seed_coming(rec, F, tower, chest) or seed_in_world(rec, F))
  end

  -- What such a farm's goal says: what is so, and what would start it again.
  local function no_seed(F)
    local ways, gives = {}, {}
    for _, name in ipairs(core_proto.recipes_making(F.seed)) do
      local r = prototypes.recipe[name]
      if r and not r.hidden and #ways < 2 then
        local from = {}
        for _, i in ipairs(r.ingredients) do from[#from + 1] = i.name end
        ways[#ways + 1] = name .. " (from " .. table.concat(from, " + ") .. ")"
      end
    end
    for _, p in ipairs(prototypes.entity[F.plant].mineable_properties.products or {}) do gives[#gives + 1] = p.name end
    return "the farm is empty: no " .. F.plant .. " grows there, and no " .. F.seed .. " is in hand, in a chest or in the tower, nor can one be " ..
      "got here. It starts again once there is one: ask your owner for some, or put them in a chest" ..
      (ways[1] and ("; " .. table.concat(ways, " or ") .. " makes it") or "") .. (gives[1] and ("; a grown wild " .. F.plant ..
      " gives " .. table.concat(gives, " and ") .. " to harvest") or "")
  end

  -- Out of seeds: said once (the owner's goals wake the AI with goal_blocked; the goal itself keeps running, its
  -- plants still grow and are harvested).
  local function out_of_seeds(rec, goal, h, left)
    local F = goal.farm
    if not goals.once(goal, "SEEDS") then return end
    local how = goals.how_to_get and goals.how_to_get(rec, F.seed) or "none can be had here yet"
    F.out_of_seeds = {code = "out_of_seeds", seed = F.seed, how = how, left = left > 0 and left or nil}
    h.tell(rec, "The " .. goal.item .. " farm: " .. words.say(F.out_of_seeds) .. ".")
    goals.news(rec.id, goal, "seeds running out: " .. words.say(F.out_of_seeds))
  end

  -- There are seeds again, or a way to them: running out is news once more.
  local function seeded(goal, F)
    F.out_of_seeds = nil
    goals.over(goal, "SEEDS")
  end

  -- Keeping the tower going: fuel (a burner tower), seeds, and the inserter's fuel. A steps job, or nil and why.
  local function supply(rec, w, goal, h, tower)
    local F, e = goal.farm, rec.entity
    local takes, inserts, gather = {}, {}, {}
    if F.fuel then
      local inv = tower.get_fuel_inventory()
      local have = inv and inv.get_item_count() or 0
      if inv and have < FUEL_LOW then
        local want = FUEL_FILL - have
        local held = e.get_item_count(F.fuel)
        -- (A fuel only a hand machine of ours makes, Obsidiax's cubes: the first ones are kept for that machine, which makes the rest.)
        local kept = h.hand_made_static and h.hand_made_static(F.fuel)
        local in_chests = goals.farm_supplies(e, F.home or e.position).chest[F.fuel] or 0
        want = feed.amount({item = F.fuel, world = true, fill = FUEL_FILL, fuel = have, have = held + in_chests, kept = kept})
        local steps, got = goals.starter_takes(e, F.home or e.position, held < want and {{F.fuel, want - held}} or {})
        for _, s in ipairs(steps) do takes[#takes + 1] = s end
        local n = math.min(want, held + (got[F.fuel] or 0))
        if n > 0 then inserts[#inserts + 1] = h.insert(tower, F.fuel, n)
        else gather[#gather + 1] = {F.fuel, want} end
      end
    end
    local input = tower.get_inventory(defines.inventory.agricultural_tower_input)
    local in_tower = input and input.get_item_count(F.seed) or 0
    -- (A seed loop seeds itself: by hand only to start it, a couple.)
    local batch = F.loop and LOOP_PRIME or SEED_BATCH
    local short = in_tower < SEED_LOW
    if F.loop then short = loop_starved(e.surface, F, tower) end
    if short then
      local held = e.get_item_count(F.seed)
      if F.loop then held = math.min(held, batch) end
      local steps, got = goals.starter_takes(e, F.home or e.position, {{F.seed, batch - held}})
      for _, s in ipairs(steps) do takes[#takes + 1] = s end
      local n = held + (got[F.seed] or 0)
      -- (Seeds the plant gave back, in the farm's chest.)
      local chest = F.site and find(e.surface, F.chest, F.site.chest, e.force)
      local back = chest and math.min(chest.get_item_count(F.seed), batch - n) or 0
      if back > 0 then
        takes[#takes + 1] = {action = "take", item = F.seed, count = back, x = chest.position.x, y = chest.position.y}
        n = n + back
      end
      -- (Seeds a goal of ours makes (Obsidiax's, from lava): taken from its chest; the goal is added when the tower's run short.)
      if n < batch and not F.self_seeding and not F.loop then
        local sg = goals.ensure_seed_goal(rec, F, goal.origin)
        if sg then F.seed_goal = sg.id end
        local _, chests = goals.seed_stock(rec, F.seed)
        for _, c in ipairs(chests) do
          local k = math.min(c.get_item_count(F.seed), batch - n)
          if k > 0 then
            takes[#takes + 1] = {action = "take", item = F.seed, count = k, x = c.position.x, y = c.position.y}
            n = n + k
          end
        end
      end
      if n > 0 then
        inserts[#inserts + 1] = h.insert(tower, F.seed, n)
        seeded(goal, F)
      elseif M.farm_dead(rec, goal) then
        goals.block(rec, goal, "NO_SEED", no_seed(F))
        goal.awaits = {F.seed}
        return nil, goal.reason
      elseif F.seed_goal and goals.seed_goal(rec, F.seed) then
        -- (A goal making the seed: waited for, not out of seeds.)
        seeded(goal, F)
      elseif goals.outside.have(rec, F.seed) > 0 or seed_makeable(rec, F) then
        gather[#gather + 1] = {F.seed, F.loop and LOOP_PRIME or SEED_MAKE}
        seeded(goal, F)
      else
        out_of_seeds(rec, goal, h, in_tower)
      end
    end
    local ins = find(e.surface, F.inserter, F.site.inserter, e.force)
    local fi = ins and ins.get_fuel_inventory()
    if fi and fi.is_empty() and F.inserter_fuel then
      -- (FEED says which: the farm's own first, held or in a starter chest; another only when there is none, and never what is kept
      -- back for a hand machine. An empty slot only: the other burns out before the farm's goes in again.)
      local kept = h.hand_made_static
      local ask = feed.asked(rec, F.inserter_fuel, ins.position)
      ask.spare[F.inserter_fuel] = e.get_item_count(F.inserter_fuel) + (goals.farm_supplies(e, F.home or e.position).chest[F.inserter_fuel] or 0)
      local free = ask.free
      ask.free = function(name) return free(name) - (kept and kept(name) and feed.RESERVE or 0) end
      ask.kept = function() return false end
      ask.level = function() return {fuel = 0, low = 1, fill = INSERTER_FUEL} end
      local want = feed.wants(rec, ins, "fuel", ask)
      if want and want.n > 0 then
        local held = e.get_item_count({name = want.item, quality = want.quality or "normal"})
        local n = math.min(want.n, held)
        if want.item == F.inserter_fuel and held < want.n then
          local steps, got = goals.starter_takes(e, F.home or e.position, {{want.item, want.n - held}})
          for _, s in ipairs(steps) do takes[#takes + 1] = s end
          n = n + (got[want.item] or 0)
        end
        if n > 0 then
          local visit = h.insert(ins, want.item, n)
          visit.step.quality = want.quality
          inserts[#inserts + 1] = visit
        end
      end
    end
    if #takes + #inserts > 0 then
      -- (The round carries it: a tower or arm whose way is sure death is left and said, the rest goes on.)
      local visits = {}
      for _, s in ipairs(takes) do visits[#visits + 1] = {pos = {x = s.x, y = s.y}, step = s} end
      local action, why = h.round(rec, inserts, "keeping the " .. goal.item .. " farm fuelled and seeded", {takes = visits})
      if action then action.info = {goal_id = goal.id, origin = goal.origin, label = "farm for " .. goal.item} end
      return action, why
    end
    if #gather > 0 then
      local action, waiting, busy = h.get_items(rec, w, gather, goal.item .. " farm")
      if busy then return action, waiting end
    end
    return nil, F.out_of_seeds or nil
  end

  -- A built seed loop: filters kept, the seed cap applied, the fuel chests stocked from the engineer's own fuel
  -- drill's chest (one is built when there's none: autopilot's fuel_drill), else from what's held, starter chests or
  -- gathering. L.source: that drill's position, for describe. A job, or nil and what it waits for.
  local function keep_loop(rec, w, goal, h, tower)
    local F, e = goal.farm, rec.entity
    local L = F.loop
    local low, need = {}, 0
    for _, part in ipairs(L.parts) do
      local entity = (part.filter or part.fuel) and find(e.surface, part.item, part.position, e.force)
      if entity and part.filter then set_filter(entity, part.filter) end
      if entity and part.fuel then
        local have = entity.get_item_count(L.fuel)
        if have < PEAT_LOW then
          low[#low + 1] = {position = entity.position, want = PEAT_FILL - have}
          need = need + PEAT_FILL - have
        end
      end
    end
    cap(e.surface, F, tower, rec.id, goal)
    local source = h.fuel_source(rec, L.fuel)
    L.source = source and util.pos(source.drill.position) or nil
    if need > 0 then
      local stocked = source and math.min(source.chest.get_item_count(L.fuel), need) or 0
      local held = e.get_item_count(L.fuel)
      local steps, got = goals.starter_takes(e, F.home or e.position, stocked + held < need and {{L.fuel, need - stocked - held}} or {})
      if stocked > 0 then
        local p = source.chest.position
        table.insert(steps, 1, {action = "take", item = L.fuel, count = stocked, x = p.x, y = p.y})
      end
      local left = stocked + held + (got[L.fuel] or 0)
      for _, c in ipairs(low) do
        local n = math.min(c.want, left)
        if n > 0 then
          steps[#steps + 1] = {action = "insert", item = L.fuel, count = n, x = c.position.x, y = c.position.y}
          left = left - n
        end
      end
      if #steps > 0 then return job(goal, steps, "stocking the " .. L.fuel .. " chests of the " .. goal.item .. " farm") end
    end
    if not source then
      local action = h.fuel_drill(rec, w, true)
      if action then return action end
    end
    if need == 0 then return nil end
    local action, waiting, busy = h.get_items(rec, w, {{L.fuel, need}}, goal.item .. " farm")
    if busy then return action, waiting end
  end

  -- What the farm still needs placed: {item, {position, direction}} (the pole line, the tower, the chest, the
  -- inserter (after what it takes from and drops into), the tower's pole).
  function M.places(F)
    local S = F.site
    local out = {}
    for _, p in ipairs(S.line or {}) do out[#out + 1] = {p.item or F.pole, {position = p}} end
    out[#out + 1] = {F.tower, {position = S.tower, seed = F.seed}}
    out[#out + 1] = {F.chest, {position = S.chest, farm_chest = true, exact = true}}
    out[#out + 1] = {F.inserter, {position = S.inserter, direction = S.dir}}
    for _, p in ipairs(F.loop and F.loop.parts or {}) do
      if not p.harvest then out[#out + 1] = {p.item, {position = p.position, direction = p.dir, recipe = p.recipe}} end
    end
    if S.pole then out[#out + 1] = {F.pole, {position = S.pole}} end
    return out
  end

  -- The farm's own harvest chest: the one at its chest spot that is bound to it (M.placed). A farm of an older save binds it once, when
  -- the engineer built what stands there. Nil for anyone else's: nothing is ever taken from a chest only because it stands there.
  local function own_chest(rec, F, surface)
    local chest = F.site and find(surface, F.chest, F.site.chest, rec.entity.force)
    if not chest then return nil end
    if not F.chest_unit and by_type.own(rec, chest.unit_number) then F.chest_unit = chest.unit_number end
    return F.chest_unit == chest.unit_number and chest or nil
  end


  -- The harvest chest stalls the tower's inserter once it is full, whatever fills it: a plant gives byproducts nobody asked for beside its
  -- product and seed (Lignumis's stromatolite gives 25 moist-stromatolite-remnant a plant; a farm of 20 plants fills a wooden chest in
  -- about 6 harvests), and then the tower stops harvesting. No filter helps (a filter on the farm's arm only fills the tower's own output
  -- slots, and chests have none), so once the chest is nearly full (at most a quarter of its usable slots empty, two at least) the
  -- engineer carries everything past one stack of each to a storage chest, placing one when none has room. Nothing is thrown away. What is
  -- wanted stays: the goal's product, what the harvest turns into on the way to it, the seed, what another farm of the engineer's
  -- grows, what another goal is at work on, the world's fuel. What the product turned into past that goes too: a chest full of it would leave the arm waiting for ever.
  local function unload(rec, w, goal, h, C, chest)
    local F, e = goal.farm, rec.entity
    local inv = chest.get_inventory(defines.inventory.chest)
    local bar = inv.supports_bar() and inv.get_bar() or (#inv + 1)
    local usable = math.min(#inv, bar - 1)
    -- (Counted slot by slot up to the bar: count_empty_stacks counts the barred slots too unless told not to.)
    local free = 0
    for i = 1, usable do if not inv[i].valid_for_read then free = free + 1 end end
    if free > math.max(2, math.floor(usable / 4)) then return nil end
    local wanted = {[F.seed] = true, [goal.item] = true}
    if F.product then wanted[F.product] = true end
    local turns = goals.spoils_chain(F.product or goal.item)
    for i, x in ipairs(turns) do
      if x == goal.item then for j = 1, i do wanted[turns[j]] = true end end
    end
    for _, other in ipairs(goals.here(rec)) do
      local G = other.farm
      if G and other ~= goal and other.status ~= "CANCELLED" and G.product then wanted[G.product] = true end
      if other ~= goal and other.status == "ACTIVE" and other.item then wanted[other.item] = true end
    end
    local fuel = goals.fuel_item(e.surface, e.force)
    local surplus = {}
    for _, st in ipairs(inv.get_contents()) do
      local n = not wanted[st.name] and st.name ~= fuel and inv.get_item_count(st.name) - prototypes.item[st.name].stack_size or 0
      if n > 0 and not surplus[st.name] then
        surplus[st.name] = n
        surplus[#surplus + 1] = st.name
      end
    end
    if #surplus == 0 then return nil end
    table.sort(surplus)
    local s = h.state(rec)
    -- One byproduct a trip, as much as the chest it goes to takes (the game's own count): the next look carries on, to another chest or a
    -- new one once this one is full.
    local name, main, p = surplus[1], e.get_main_inventory(), chest.position
    local n = math.min(surplus[name], main.get_insertable_count(name))
    if n <= 0 then return nil, {code = "farm_chest_no_carry", item = goal.item} end
    local to, steps = nil, {}
    for _, list in ipairs({memory.chests(rec, "storage"), stash.chests(rec, s)}) do
      for _, c in ipairs(list) do
        local fits = not to and c ~= chest and c.get_inventory(defines.inventory.chest).get_insertable_count(name) or 0
        if fits > 0 then to, n = c.position, math.min(n, fits) end
      end
    end
    if not to then
      local looking
      to, looking = stash.spot(rec, s, h, C.keep_out(rec, s, h))
      if looking then return nil, {code = "chest_spot_search"} end
      if not to then return nil, {code = "farm_chest_no_room", item = goal.item, holds = name} end
      local how, place, why = h.stage(rec, w, {label = "storage chest", places = {{stash.CHEST, {position = to}}}, row = "try", as_stands = true})
      if how == "wait" then return place, why end
      for _, step in ipairs(place) do steps[#steps + 1] = step end
      s.stash = s.stash or {}
      s.stash[#s.stash + 1] = {x = to.x, y = to.y, surface = rec.entity.surface.index}
    end
    steps[#steps + 1] = {action = "take", item = name, count = n, x = p.x, y = p.y}
    steps[#steps + 1] = {action = "insert", item = name, count = n, x = to.x, y = to.y}
    return job(goal, steps, "carrying " .. name .. " from the " .. goal.item .. " farm's chest to storage")
  end

  -- One share of the search for the farm's site (cells_plan): true once it's found, kept and said; else nil and what it
  -- waits for (a farm with no place is blocked here).
  function M.site_step(rec, goal, h, C)
    local F = goal.farm
    local s, why, looking
    if F.at then s, why = M.existing_site(rec, goal) else s, why, looking = M.find_site(rec, goal, h, C) end
    if looking then return nil, why end
    if not s then
      goals.block(rec, goal, "NO_PLACEMENT", why)
      return nil, why
    end
    F.site, F.area = s, site.tower_box(prototypes.entity[F.entity], s.tower)
    goals.touch(goal, rec.id)
    if s.existing then
      -- What runs by itself and what doesn't, said plainly.
      h.tell(rec, "Farming " .. goal.item .. " with the " .. F.tower .. " at " .. serpent.line(util.pos(s.tower)) .. ": " .. s.cells ..
        " of " .. s.total .. " cells can grow " .. F.seed .. ". Automated: planting, " .. (F.fuel and ("its " .. F.fuel .. ", ") or "") ..
        "seeds while there are any, and the harvest into the chest at " .. serpent.line(util.pos(s.chest)) ..
        (s.reused and " (its inserter and chest already there)" or "") .. ". Not automated yet: moving the harvest on to furnaces." ..
        (F.loop and (" Building a seed loop too: a burner assembler makes " .. F.seed .. " from part of the " .. goal.item ..
          " and returns it to this tower; I keep its " .. F.loop.fuel .. " chests stocked.")
        or (F.no_loop and (" No seed loop: " .. words.say(F.no_loop) .. ".") or "")))
    else
      h.tell(rec, "Farming " .. goal.item .. ": a " .. F.tower .. " at " .. serpent.line(util.pos(s.tower)) .. ", " .. s.cells ..
        " of " .. s.total .. " cells plantable" .. (s.bonus > 0 and (" (planet preference +" .. s.bonus .. ")") or "") ..
        ", the harvest into a chest; seeds: " .. (F.self_seeding and "self-seeding" or "finite") ..
        (s.wild and ("; it also harvests the wild " .. table.concat(s.wild, ", ") .. " in its area") or "") .. ".")
    end
    return true
  end

  -- The next job for a farm goal, or nil and what it waits for. `C` is cells.lua (keep-out areas, power lines).
  function M.decide(rec, w, goal, h, C)
    M.evaluate(rec, goal)
    if not goals.running(goal) then return nil end
    local F, e = goal.farm, rec.entity
    if not F.site then
      -- (The site: cells_plan, a share now and every tick until it's found.)
      local done, why = C.plan_site(rec, goal, h)
      if not done then return nil, why end
    end
    local surface = e.surface
    local t = F.site.tower
    -- Fuel and seeds held go into the tower (steps after placing it).
    local function primed(steps)
      -- (A fuel only a hand machine of ours makes, Obsidiax's cubes: kept for that machine, as a round keeps it.)
      local give = F.fuel and feed.amount({item = F.fuel, world = true, fill = FUEL_FILL, fuel = 0, have = e.get_item_count(F.fuel),
        kept = h.hand_made_static and h.hand_made_static(F.fuel)}) or 0
      if give > 0 then
        steps[#steps + 1] = {action = "insert", item = F.fuel, count = give, x = t.x, y = t.y}
      end
      local standing = F.loop and tower_of(surface, F, t, rec)
      if e.get_item_count(F.seed) > 0 and (not standing or loop_starved(surface, F, standing)) then
        steps[#steps + 1] = {action = "insert", item = F.seed, count = math.min(F.loop and LOOP_PRIME or SEED_BATCH, e.get_item_count(F.seed)),
          x = t.x, y = t.y}
      end
      return steps
    end
    local tower, replaced = tower_of(surface, F, t, rec)
    if replaced or (F.at and not tower) then
      local why = {code = "tower_gone", tower = F.tower, at = util.pos(t), replaced = replaced and true or nil}
      goals.block(rec, goal, "NO_PLACEMENT", why)
      return nil, why
    end
    -- A standing tower is kept fuelled and seeded first: it plants while the rest is still being made.
    if tower then
      add_loop(rec, goal, h, tower)
      local action, why = supply(rec, w, goal, h, tower)
      if action or goal.status == "BLOCKED" then return action, why end
      local chest = own_chest(rec, F, surface)
      if chest then
        action, why = unload(rec, w, goal, h, C, chest)
        F.chest_full = not action and why or nil
        if action or why then return action, why end
      end
    end
    local list = M.places(F)
    local missing = {}
    for _, pl in ipairs(list) do
      if not find(surface, pl[1], pl[2].position, F.force) then missing[pl[1]] = (missing[pl[1]] or 0) + 1 end
    end
    if next(missing) then
      -- What starter chests hold of it (the tower in Obsidiax's) is taken from there, not made.
      -- (And the seeds and the tower's fuel, on the same trip.)
      local wants = {}
      local items = {F.tower, F.chest, F.inserter}
      if F.pole then items[#items + 1] = F.pole end
      for _, p in ipairs(F.loop and F.loop.parts or {}) do
        if p.role == "assembler" then items[#items + 1] = p.item end
      end
      for _, item in ipairs(items) do
        local short = (missing[item] or 0) - e.get_item_count(item)
        if short > 0 then wants[#wants + 1] = {item, short} end
      end
      if #wants > 0 then
        if e.get_item_count(F.seed) == 0 then wants[#wants + 1] = {F.seed, F.loop and LOOP_PRIME or SEED_BATCH} end
        if F.fuel and e.get_item_count(F.fuel) == 0 then wants[#wants + 1] = {F.fuel, FUEL_FILL} end
      end
      local takes = goals.starter_takes(e, F.home or e.position, wants)
      if #takes > 0 then return job(goal, takes, "taking the " .. goal.item .. " farm's parts from the starter chest") end
      -- The tower at hand goes up at once (with its seeds and fuel), before the parts still to be made.
      -- (Its ground is asked first, the tower alone: the rest may not be at hand yet.)
      if not tower and e.get_item_count(F.tower) > 0 then
        local how, steps, more = h.stage(rec, w, {label = goal.item .. " farm", places = {{F.tower, {position = t, seed = F.seed}}}, row = "goal"})
        if how == "wait" then return steps, more end
        if how == "taken" then return goals.ground_taken(rec, goal, steps) end
        if how == "trip" then return job(goal, primed(steps), "placing the " .. F.tower .. " for " .. goal.item) end
      end
      -- (A loop's new arms are primed with its fuel as they're placed.)
      local extra = F.loop and missing[F.inserter] and {{F.loop.fuel, util.PRIME_FUEL * missing[F.inserter]}} or nil
      local how, steps, more = h.stage(rec, w, {label = goal.item .. " farm", places = list, extra = extra, row = "goal"})
      if how == "wait" then return steps, more end
      if how == "taken" then return goals.ground_taken(rec, goal, steps) end
      if #steps > 0 then
        -- (A long line of poles takes more than a trip: the tower is primed with the last of them, when it stands.)
        more = how == "trip" and more
        local action = job(goal, more and steps or primed(steps), "building the " .. goal.item .. " farm")
        action.info.partial = more or nil
        return action
      end
    end
    tower = tower or tower_of(surface, F, t, rec)
    if not tower then return nil, {code = "waiting_tower", tower = F.tower} end
    if F.electric and not tower.is_connected_to_electric_network() then
      return nil, {code = "tower_no_power", tower = F.tower}
    end
    if F.loop then
      local action, why = keep_loop(rec, w, goal, h, tower)
      if action or why then return action, why end
    end
    return nil, F.out_of_seeds
  end

  -- Harvest is counted from the game's own event (control.lua's on_tower_mined_plant): what a farm goal's tower mined of the goal's item, into F.harvested (in storage, with the goal).
  -- The event's buffer is only valid during the event. Items put into the chest or tower by anyone else never
  -- count. Every owner's farm goals on the tower's surface, by owner and goal order, only for the tower bound
  -- to the farm (F.unit and F.force: tower_of, M.placed).
  -- Every farm goal bound to `tower`, by owner and goal order.
  local function each_farm_of(tower, fn)
    local p, name = tower.position, tower.surface.name
    for goal, owner in ledger.each(name) do
      local F = goal.farm
      local at = F and F.site and F.site.tower
      if at and math.abs(at.x - p.x) < 0.6 and math.abs(at.y - p.y) < 0.6
        and F.unit == tower.unit_number and (not F.force or F.force == tower.force.name) then
        fn(goal, F, owner)
      end
    end
  end

  function M.tower_mined(event)
    local tower, buffer = event.tower, event.buffer
    if not (tower and tower.valid and buffer and buffer.valid) then return end
    each_farm_of(tower, function(goal, F, owner)
      local n = buffer.get_item_count(goal.item)
      if n > 0 then F.harvested = (F.harvested or 0) + n end
      if F.loop and goals.running(goal) then cap(tower.surface, F, tower, owner, goal) end
    end)
  end

  -- control.lua's on_tower_planted_seed: a seed left the tower, so the wood arm may be needed again.
  function M.tower_planted(event)
    local tower = event.tower
    if not (tower and tower.valid) then return end
    each_farm_of(tower, function(goal, F, owner)
      local L = F.loop
      if not L then return end
      L.planted = (L.planted or 0) + 1
      if goals.running(goal) then cap(tower.surface, F, tower, owner, goal) end
    end)
  end

  -- jobs' insert (goals.farm_inserted): seeds the engineer put into its loop's tower, whose plantings don't prove the loop.
  function M.inserted(rec, target, item, n)
    for _, goal in ipairs(goals.list(rec.id)) do
      local F = goal.farm
      if F and F.loop and goal.status ~= "CANCELLED" and F.unit == target.unit_number and F.seed == item then
        F.loop.primed = (F.loop.primed or 0) + n
      end
    end
  end

  goals.farm_inserted = M.inserted

  -- The farm's status from the world: built (tower, chest, inserter, power for an electric tower), what its
  -- tower harvested (M.tower_mined) and, apart, what reached the chest (delivered: the most it has held past
  -- what was there at the start), the seeds left (held, starter chests, the tower, the chest), plants growing
  -- in its area. Complete once a harvest has come and some of it reached the chest.
  function M.evaluate(rec, goal)
    if goal.evaluated and game.tick - goal.evaluated < EVAL_TICKS then return end
    goal.evaluated = game.tick
    local F, e = goal.farm, rec.entity
    local surface = e.surface
    local S = F.site
    local tower = S and tower_of(surface, F, S.tower, rec)
    local chest = S and find(surface, F.chest, S.chest, F.force)
    local ins = S and find(surface, F.inserter, S.inserter, F.force)
    local built = tower ~= nil and chest ~= nil and ins ~= nil and (not F.electric or tower.is_connected_to_electric_network())
    local out = tower and tower.get_inventory(defines.inventory.agricultural_tower_output)
    -- (Stock is only the delivery check: the most of it the chest itself has held past its start.)
    F.seen = (chest and chest.get_item_count(goal.item) or 0) + (out and out.get_item_count(goal.item) or 0)
    if chest then
      -- (An older save: chest_max and no reach; what that counted is in the chest already, not to be counted again.)
      F.reach = F.reach or {total = F.chest_max or 0, last = (F.chest_base or 0) + (F.chest_max or 0)}
      F.chest_max = goals.arrived(F.reach, chest.get_item_count(goal.item))
    end
    F.chest_max = F.chest_max or 0
    F.harvested = F.harvested or 0
    local supplies = goals.farm_supplies(e, F.home or e.position)
    -- The seed loop, in stages. Returned: what the assembler made that is no longer in it or in the arm back,
    -- with that arm dropping into this tower (the engineer never takes from this assembler: goals.fuel_chest), and
    -- no more than the tower planted past the seeds from elsewhere (one a player took out proves nothing).
    local L = F.loop
    if L then
      for _, part in ipairs(L.parts) do
        if not find(surface, part.item, part.position, F.force) then built = false end
      end
      local asm, arm = part_at(surface, L, "assembler", F.force), part_at(surface, L, "seed", F.force)
      local recipe = asm and asm.get_recipe()
      if not (recipe and handcraft.makes(recipe, F.seed) > 0) then built = false
      else
        local crafted = asm.products_finished * L.yield
        L.crafted = math.max(L.crafted, crafted)
        if arm and tower and geometry.inside(arm.drop_position, tower.bounding_box) then
          local held = arm.held_stack
          local pending = asm.get_output_inventory().get_item_count(F.seed) +
            (held.valid_for_read and held.name == F.seed and held.count or 0)
          L.returned = math.max(L.returned, math.min(crafted - pending, (L.planted or 0) - (L.primed or 0)))
        end
      end
      L.built = built
      -- (While parts are missing the harvest keeps going out as before.)
      if tower and built then cap(surface, F, tower, rec.id, goal) else M.release(goal) end
    end
    local input = tower and tower.get_inventory(defines.inventory.agricultural_tower_input)
    F.seeds_left = (supplies.held[F.seed] or 0) + (supplies.chest[F.seed] or 0) + (input and input.get_item_count(F.seed) or 0) +
      (out and out.get_item_count(F.seed) or 0) + (chest and chest.get_item_count(F.seed) or 0)
    F.growing = F.area and surface.count_entities_filtered{name = F.plant, area = F.area} or 0
    for _, t in ipairs(goal.tasks) do
      local before = t.status
      if t.kind == "BUILD" then
        t.built = built and 1 or 0
        t.status = built and "COMPLETE" or "AVAILABLE"
      elseif t.kind == "VERIFY" then
        t.measured = F.harvested
        t.loop = L and true or nil
        t.status = (built and F.harvested > 0 and F.chest_max > 0 and (not L or L.returned > 0)) and "COMPLETE"
          or (built and "VERIFYING" or "BLOCKED")
      end
      if t.status ~= before then t.changed = game.tick end
    end
    if goal.status == "ACTIVE" and goal.tasks[#goal.tasks].status == "COMPLETE" then
      goals.finish(rec, goal, "COMPLETE", goal.item .. " is farmed: a " .. F.tower .. " at " .. serpent.line(util.pos(S.tower)) ..
        " plants " .. F.seed .. " and its harvest reaches the chest (" .. F.harvested .. " harvested so far); seeds: " ..
        (L and ("made from its own " .. goal.item .. " and returned to this tower (" .. L.returned .. " so far)")
          or F.self_seeding and "self-seeding" or ("finite (" .. F.seeds_left .. " left)")))
    end
  end
end

return P
