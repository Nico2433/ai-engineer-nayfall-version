-- Running a farm: supplying and keeping the loop, M.decide, harvest events, evaluation and upkeep.
-- Part of farm (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local site = require("scripts.production.site")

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
  local inside = shared.inside
  local loop_starved = shared.loop_starved
  local part_at = shared.part_at
  local set_filter = shared.set_filter
  local tower_of = shared.tower_of

  -- Take steps from starter chests near home for `wants` ({item, count} list): {steps, got = {item = n}}.
  local function starter_takes(F, e, wants)
    local steps, got = {}, {}
    local chests = e.surface.find_entities_filtered{position = F.home or e.position, radius = goals.STARTER_RADIUS,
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

  local function job(goal, steps, describe)
    return {kind = "steps", describe = describe, args = {steps = steps},
      info = {goal_id = goal.id, origin = goal.origin, label = "farm for " .. goal.item}}
  end

  -- Whether the seed can be made here now (asked every MAKE_CHECK ticks: a reach context costs a few ms).
  local function seed_makeable(rec, F)
    if F.make_at and game.tick < F.make_at then return F.makeable end
    local e = rec.entity
    F.make_at = game.tick + MAKE_CHECK
    local r = e.force.recipes[F.seed]
    F.makeable = (r ~= nil and r.enabled or false) and reach.makeable(reach.context(e.force, e.surface, F.home or e.position), F.seed) or false
    return F.makeable
  end

  -- Out of seeds: said once (the owner's goals wake the AI with goal_blocked; the goal itself keeps running, its
  -- plants still grow and are harvested).
  local function out_of_seeds(rec, goal, h, left)
    local F = goal.farm
    if F.out_of_seeds then return end
    local how = goals.how_to_get and goals.how_to_get(rec, F.seed) or "none can be had here yet"
    F.out_of_seeds = "no more " .. F.seed .. ": " .. how ..
      (left > 0 and (" (the tower still has " .. left .. " to plant)") or "")
    h.tell(rec, "The " .. goal.item .. " farm: " .. F.out_of_seeds .. ".")
    if goal.origin == "PLAYER" then
      util.emit(rec.id, "goal_blocked", {goal = goal.id, item = goal.item, result = "seeds running out: " .. F.out_of_seeds})
    end
  end

  -- Keeping the tower going: fuel (a burner tower), seeds, and the inserter's fuel. A steps job, or nil and why.
  local function supply(rec, w, goal, h, tower)
    local F, e = goal.farm, rec.entity
    local takes, inserts, gather = {}, {}, {}
    local tp = tower.position
    if F.fuel then
      local inv = tower.get_fuel_inventory()
      local have = inv and inv.get_item_count() or 0
      if inv and have < FUEL_LOW then
        local want = FUEL_FILL - have
        local held = e.get_item_count(F.fuel)
        -- (A fuel only a hand machine of ours makes, Obsidiax's cubes: the first ones are kept for that machine, which makes the rest.)
        local reserve = h.hand_made_static and h.hand_made_static(F.fuel) and 2 or 0
        local in_chests = goals.farm_supplies(e, F.home or e.position).chest[F.fuel] or 0
        want = math.max(0, math.min(want, held + in_chests - reserve))
        local steps, got = starter_takes(F, e, held < want and {{F.fuel, want - held}} or {})
        for _, s in ipairs(steps) do takes[#takes + 1] = s end
        local n = math.min(want, held + (got[F.fuel] or 0))
        if n > 0 then inserts[#inserts + 1] = {action = "insert", item = F.fuel, count = n, x = tp.x, y = tp.y}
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
      local steps, got = starter_takes(F, e, {{F.seed, batch - held}})
      for _, s in ipairs(steps) do takes[#takes + 1] = s end
      local n = held + (got[F.seed] or 0)
      -- (Seeds the plant gave back, in the farm's chest.)
      local chest = F.site and find(e.surface, F.chest, F.site.chest)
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
        inserts[#inserts + 1] = {action = "insert", item = F.seed, count = n, x = tp.x, y = tp.y}
        F.out_of_seeds = nil
      elseif F.seed_goal and goals.seed_goal(rec, F.seed) then
        -- (A goal making the seed: waited for, not out of seeds.)
        F.out_of_seeds = nil
      elseif seed_makeable(rec, F) then
        gather[#gather + 1] = {F.seed, F.loop and LOOP_PRIME or SEED_MAKE}
        F.out_of_seeds = nil
      else
        out_of_seeds(rec, goal, h, in_tower)
      end
    end
    local ins = find(e.surface, F.inserter, F.site.inserter)
    local fi = ins and ins.get_fuel_inventory()
    if fi and fi.is_empty() and F.inserter_fuel and e.get_item_count(F.inserter_fuel) > 0 then
      local p = ins.position
      inserts[#inserts + 1] = {action = "insert", item = F.inserter_fuel, count = math.min(INSERTER_FUEL, e.get_item_count(F.inserter_fuel)), x = p.x, y = p.y}
    end
    if #takes + #inserts > 0 then
      for _, s in ipairs(inserts) do takes[#takes + 1] = s end
      return job(goal, takes, "keeping the " .. goal.item .. " farm fuelled and seeded")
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
      local entity = (part.filter or part.fuel) and find(e.surface, part.item, part.position)
      if entity and part.filter then set_filter(entity, part.filter) end
      if entity and part.fuel then
        local have = entity.get_item_count(L.fuel)
        if have < PEAT_LOW then
          low[#low + 1] = {position = entity.position, want = PEAT_FILL - have}
          need = need + PEAT_FILL - have
        end
      end
    end
    cap(e.surface, F, tower)
    local source = h.fuel_source(rec, L.fuel)
    L.source = source and util.pos(source.drill.position) or nil
    if need > 0 then
      local stocked = source and math.min(source.chest.get_item_count(L.fuel), need) or 0
      local held = e.get_item_count(L.fuel)
      local steps, got = starter_takes(F, e, stocked + held < need and {{L.fuel, need - stocked - held}} or {})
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
  local function places(F)
    local S = F.site
    local out = {}
    for _, p in ipairs(S.line or {}) do out[#out + 1] = {F.pole, {position = p}} end
    out[#out + 1] = {F.tower, {position = S.tower, seed = F.seed}}
    out[#out + 1] = {F.chest, {position = S.chest, farm_chest = true, exact = true}}
    out[#out + 1] = {F.inserter, {position = S.inserter, direction = S.dir}}
    for _, p in ipairs(F.loop and F.loop.parts or {}) do
      if not p.harvest then out[#out + 1] = {p.item, {position = p.position, direction = p.dir, recipe = p.recipe}} end
    end
    if S.pole then out[#out + 1] = {F.pole, {position = S.pole}} end
    return out
  end

  -- The next job for a farm goal, or nil and what it waits for. `C` is cells.lua (keep-out areas, power lines).
  function M.decide(rec, w, goal, h, C)
    M.evaluate(rec, goal)
    if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return nil end
    local F, e = goal.farm, rec.entity
    if not F.site then
      local s, why
      if F.at then s, why = M.existing_site(rec, goal) else s, why = M.find_site(rec, goal, h, C) end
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
          or (F.no_loop and (" No seed loop: " .. F.no_loop .. ".") or "")))
      else
        h.tell(rec, "Farming " .. goal.item .. ": a " .. F.tower .. " at " .. serpent.line(util.pos(s.tower)) .. ", " .. s.cells ..
          " of " .. s.total .. " cells plantable" .. (s.bonus > 0 and (" (planet preference +" .. s.bonus .. ")") or "") ..
          ", the harvest into a chest; seeds: " .. (F.self_seeding and "self-seeding" or "finite") ..
          (s.wild and ("; it also harvests the wild " .. table.concat(s.wild, ", ") .. " in its area") or "") .. ".")
      end
    end
    local surface = e.surface
    local t = F.site.tower
    -- Fuel and seeds held go into the tower (steps after placing it).
    local function primed(steps)
      -- (A fuel only a hand machine of ours makes, Obsidiax's cubes: two stay with the engineer for that machine, which makes the rest.)
      local give = F.fuel and math.min(FUEL_FILL, e.get_item_count(F.fuel) - (h.hand_made_static and h.hand_made_static(F.fuel) and 2 or 0)) or 0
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
      local why = "the " .. F.tower .. " at " .. serpent.line(util.pos(t)) .. (replaced and " was replaced by another one; add the goal again to use it" or " is gone")
      goals.block(rec, goal, "NO_PLACEMENT", why)
      return nil, why
    end
    -- A standing tower is kept fuelled and seeded first: it plants while the rest is still being made.
    if tower then
      add_loop(rec, goal, h, tower)
      local action, why = supply(rec, w, goal, h, tower)
      if action then return action, why end
    end
    local list = places(F)
    local missing = {}
    for _, pl in ipairs(list) do
      if not find(surface, pl[1], pl[2].position) then missing[pl[1]] = (missing[pl[1]] or 0) + 1 end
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
      local takes = starter_takes(F, e, wants)
      if #takes > 0 then return job(goal, takes, "taking the " .. goal.item .. " farm's parts from the starter chest") end
      -- The tower at hand goes up at once (with its seeds and fuel), before the parts still to be made.
      if not tower and e.get_item_count(F.tower) > 0 then
        return job(goal, primed({{action = "place", item = F.tower, x = t.x, y = t.y, seed = F.seed}}), "placing the " .. F.tower .. " for " .. goal.item)
      end
      -- (A loop's new arms are primed with its fuel as they're placed.)
      local extra = F.loop and missing[F.inserter] and {{F.loop.fuel, util.PRIME_FUEL * missing[F.inserter]}} or nil
      local action, waiting, steps = h.place_all(rec, w, list, extra, goal.item .. " farm")
      if not steps then return action, waiting end
      if #steps > 0 then return job(goal, primed(steps), "building the " .. goal.item .. " farm") end
    end
    tower = tower or tower_of(surface, F, t, rec)
    if not tower then return nil, "waiting for the " .. F.tower end
    if F.electric and not tower.is_connected_to_electric_network() then
      return nil, "the " .. F.tower .. " has no power"
    end
    if F.loop then
      local action, why = keep_loop(rec, w, goal, h, tower)
      if action or why then return action, why end
    end
    return nil, F.out_of_seeds
  end

  -- Harvest is counted from the game's own event (control.lua's on_tower_mined_plant, docs/plans/api-audit.md
  -- item 3): what a farm goal's tower mined of the goal's item, into F.harvested (in storage, with the goal).
  -- The event's buffer is only valid during the event. Items put into the chest or tower by anyone else never
  -- count. Every owner's farm goals on the tower's surface, by owner and goal order, only for the tower bound
  -- to the farm (F.unit and F.force: tower_of, M.placed).
  -- Every farm goal bound to `tower`, by owner and goal order.
  local function each_farm_of(tower, fn)
    local p, name = tower.position, tower.surface.name
    local owners = {}
    for owner in pairs(storage.goals or {}) do owners[#owners + 1] = owner end
    table.sort(owners)
    for _, owner in ipairs(owners) do
      for _, goal in ipairs(storage.goals[owner].list or {}) do
        local F = goal.farm
        local at = F and F.site and F.site.tower
        if at and goal.status ~= "CANCELLED" and goal.surface == name and math.abs(at.x - p.x) < 0.6 and math.abs(at.y - p.y) < 0.6
          and F.unit == tower.unit_number and (not F.force or F.force == tower.force.name) then
          fn(goal, F)
        end
      end
    end
  end

  local function running(goal) return goal.status == "ACTIVE" or goal.status == "COMPLETE" end

  function M.tower_mined(event)
    local tower, buffer = event.tower, event.buffer
    if not (tower and tower.valid and buffer and buffer.valid) then return end
    each_farm_of(tower, function(goal, F)
      local n = buffer.get_item_count(goal.item)
      if n > 0 then F.harvested = (F.harvested or 0) + n end
      if F.loop and running(goal) then cap(tower.surface, F, tower) end
    end)
  end

  -- control.lua's on_tower_planted_seed: a seed left the tower, so the wood arm may be needed again.
  function M.tower_planted(event)
    local tower = event.tower
    if not (tower and tower.valid) then return end
    each_farm_of(tower, function(goal, F)
      local L = F.loop
      if not L then return end
      L.planted = (L.planted or 0) + 1
      if running(goal) then cap(tower.surface, F, tower) end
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

  -- The harvest chest stalls the tower's inserter once it is full, whatever fills it: a plant gives byproducts nobody asked for beside its
  -- product and seed (Lignumis's stromatolite gives 25 moist-stromatolite-remnant a plant; a farm of 20 plants fills a wooden chest in
  -- about 6 harvests). The farm's own upkeep: once the chest is nearly full (at most a quarter of its usable slots empty, two at least),
  -- every other item in it is cut down to one stack, the rest thrown away and counted in F.discarded (the goal's description says so,
  -- with what the item is good for). What is wanted is never touched: the goal's product, what spoils from it, the seed.
  -- (A chest can't filter by item (LuaInventory.supports_filters is false for it) and a burner inserter has no filter slots; the bar
  -- only limits the slots, not which item takes them.)
  local function drain_byproducts(rec, F, goal, chest)
    local inv = chest.get_inventory(defines.inventory.chest)
    if not inv then return end
    local bar = inv.supports_bar() and inv.get_bar() or (#inv + 1)
    local usable = math.min(#inv, bar - 1)
    -- (Counted slot by slot up to the bar: count_empty_stacks counts the barred slots too unless told not to.)
    local free = 0
    for i = 1, usable do if not inv[i].valid_for_read then free = free + 1 end end
    if free > math.max(2, math.floor(usable / 4)) then return end
    local wanted = {[F.seed] = true, [goal.item] = true}
    if F.product then wanted[F.product] = true end
    for _, x in ipairs(goals.spoils_chain(goal.item)) do wanted[x] = true end
    for _, x in ipairs(goals.spoils_chain(F.product or goal.item)) do wanted[x] = true end
    for _, other in ipairs(goals.list(rec.id)) do
      local G = other.farm
      if G and other ~= goal and other.status ~= "CANCELLED" and G.product then wanted[G.product] = true end
    end
    local names = {}
    -- (Nor what another farm of the engineer's grows, nor the world's fuel.)
    local fuel = goals.fuel_item(rec.entity.surface, rec.entity.force)
    for _, st in ipairs(inv.get_contents()) do
      if not wanted[st.name] and st.name ~= fuel then names[#names + 1] = st.name end
    end
    table.sort(names)
    for _, name in ipairs(names) do
      local keep = prototypes.item[name].stack_size
      local n = inv.get_item_count(name) - keep
      if n > 0 then
        local removed = inv.remove{name = name, count = n}
        if removed > 0 then
          F.discarded = F.discarded or {}
          F.discarded[name] = (F.discarded[name] or 0) + removed
        end
      end
    end
  end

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
    local chest = S and find(surface, F.chest, S.chest)
    local ins = S and find(surface, F.inserter, S.inserter)
    local built = tower ~= nil and chest ~= nil and ins ~= nil and (not F.electric or tower.is_connected_to_electric_network())
    local out = tower and tower.get_inventory(defines.inventory.agricultural_tower_output)
    -- (Stock is only the delivery check: the most of it the chest itself has held past its start.)
    F.seen = (chest and chest.get_item_count(goal.item) or 0) + (out and out.get_item_count(goal.item) or 0)
    F.chest_max = math.max(F.chest_max or 0, (chest and chest.get_item_count(goal.item) or 0) - (F.chest_base or 0))
    F.harvested = F.harvested or 0
    local supplies = goals.farm_supplies(e, F.home or e.position)
    -- The seed loop, in stages. Returned: what the assembler made that is no longer in it or in the arm back,
    -- with that arm dropping into this tower (the engineer never takes from this assembler: goals.fuel_chest), and
    -- no more than the tower planted past the seeds from elsewhere (one a player took out proves nothing).
    local L = F.loop
    if L then
      for _, part in ipairs(L.parts) do
        if not find(surface, part.item, part.position) then built = false end
      end
      local asm, arm = part_at(surface, L, "assembler"), part_at(surface, L, "seed")
      local recipe = asm and asm.get_recipe()
      if not (recipe and recipe.name == F.seed) then built = false
      else
        local crafted = asm.products_finished * L.yield
        L.crafted = math.max(L.crafted, crafted)
        if arm and tower and inside(arm.drop_position, tower.bounding_box) then
          local held = arm.held_stack
          local pending = asm.get_output_inventory().get_item_count(F.seed) +
            (held.valid_for_read and held.name == F.seed and held.count or 0)
          L.returned = math.max(L.returned, math.min(crafted - pending, (L.planted or 0) - (L.primed or 0)))
        end
      end
      L.built = built
      -- (While parts are missing the harvest keeps going out as before.)
      if tower and built then cap(surface, F, tower) else M.release(goal) end
    end
    local input = tower and tower.get_inventory(defines.inventory.agricultural_tower_input)
    F.seeds_left = (supplies.held[F.seed] or 0) + (supplies.chest[F.seed] or 0) + (input and input.get_item_count(F.seed) or 0) +
      (out and out.get_item_count(F.seed) or 0) + (chest and chest.get_item_count(F.seed) or 0)
    F.growing = F.area and surface.count_entities_filtered{name = F.plant, area = F.area} or 0
    if chest then drain_byproducts(rec, F, goal, chest) end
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

  -- Every farm goal that runs: its harvest chest kept clear of byproducts (goals.replan_tick calls this, so a busy engineer doesn't leave it).
  function M.upkeep(rec, book)
    local surface = rec.entity.surface
    for _, goal in ipairs(book.list) do
      local F = goal.farm
      if F and F.site and (goal.status == "ACTIVE" or goal.status == "COMPLETE") and goal.surface == surface.name then
        local chest = find(surface, F.chest, F.site.chest)
        if chest then drain_byproducts(rec, F, goal, chest) end
      end
    end
  end

  goals.farm_upkeep = M.upkeep

  goals.evaluate_farm = M.evaluate
end

return P
