-- Salvage: what only comes out of a recycler's hidden recipes (Fulgora's green circuits off processing
-- units). Kept apart from M.makeable on purpose: only keep-busy's own recycle step (salvage.lua) runs a
-- recycler, so goals, orders and jobs must not count on it; the selector says it (world.frontier_facts) and a
-- blocked goal names it (goals' NEEDS_RECYCLER).
-- Part of reach (installed on its facade).
local handcraft = require("scripts.core.handcraft")
local util = require("scripts.core.util")
local plan = require("scripts.knowledge.plan")

local MAX_DEPTH = 6 -- recipes of recipes
local NONE = {}

return function(M, H)
  local works, obtainable = H.works, H.obtainable
  local T -- (reach's lookup tables, from the prototypes)

  -- The first of `list` ({item, entity}) makeable and working here, or nil.
  local function first_made(ctx, list, want)
    for _, m in ipairs(list) do
      if obtainable(ctx, m.item) and works(ctx, "e:", prototypes.entity[m.entity]) and (not want or want(m)) and M.makeable(ctx, m.item) then return m end
    end
  end

  -- (The hand-fed site and the sorting cell have one tile for their pole and for their power source.)
  local function one_tile(p)
    local proto = prototypes.entity[p.entity]
    return proto.tile_width == 1 and proto.tile_height == 1
  end

  -- The machine and power for a salvage recipe: {machine, cost (its recipe's ingredients), power, accumulator,
  -- pole, blocker (why it can't be done here, or nil)}.
  local function salvage_setup(ctx, recipe)
    local machines = {}
    for _, c in ipairs(util.categories(recipe)) do
      for _, m in ipairs(T.machines[c] or NONE) do machines[#machines + 1] = m end
    end
    local made = first_made(ctx, machines)
    local m = made or machines[1]
    if not m then return {blocker = "no machine does " .. recipe.name} end
    local out = {machine = m.item, blocker = not made and (m.item .. " can't be made here yet") or nil}
    local r = handcraft.item_recipe(ctx.force, m.item)
    local cost = {}
    for _, i in ipairs(r and r.ingredients or NONE) do cost[#cost + 1] = i.amount .. " " .. i.name end
    out.cost = table.concat(cost, ", ")
    if prototypes.entity[m.entity].electric_energy_source_prototype then
      -- (A steam or fluid generator also needs water.)
      local function usable(p) return p.type ~= "generator" or (ctx.fluids and M.fluid_makeable(ctx, "water")) end
      local power = first_made(ctx, T.power, function(p) return one_tile(p) and usable(p) end) or first_made(ctx, T.power, usable)
      if not power then out.blocker = out.blocker or ("no power for a " .. m.item .. " can be made here yet")
      else
        out.power = power.item
        local acc = (power.type == "lightning-attractor" or power.type == "solar-panel") and first_made(ctx, T.accumulators)
        out.accumulator = acc and acc.item or nil
        local pole = first_made(ctx, T.poles, one_tile) or first_made(ctx, T.poles)
        out.pole = pole and pole.item or nil
      end
    end
    return out
  end

  local function salvage(ctx, item, depth, seen, recycling)
    if seen[item] or depth > MAX_DEPTH or M.makeable(ctx, item) then return nil end
    seen[item] = true
    local found
    for _, s in ipairs(T.salvaged[item] or NONE) do
      local r = ctx.force.recipes[s.recipe.name]
      if r and (recycling or plan.enabled(ctx.plan, s.recipe.name)) and works(ctx, "r:", s.recipe) and (recycling and T.recycled[s.from] ~= nil or not recycling and M.makeable(ctx, s.from)) then
        found = salvage_setup(ctx, s.recipe)
        found.item, found.from, found.yield = item, s.from, s.yield
        break
      end
    end
    -- Else through an enabled recipe of its own whose missing ingredients all come out of salvage (a lab's).
    for _, recipe in ipairs(not found and ctx.plan.index[item] or NONE) do
      local r = ctx.force.recipes[recipe.name]
      if r and plan.enabled(ctx.plan, recipe.name) and works(ctx, "r:", recipe) then
        local first, all = nil, true
        for _, i in ipairs(recipe.ingredients) do
          if i.type ~= "item" then all = all and ctx.fluids and M.fluid_makeable(ctx, i.name) or false
          elseif not M.makeable(ctx, i.name) then
            local s = salvage(ctx, i.name, depth + 1, seen)
            if not s then all = false else first = first or s end
          end
          if not all then break end
        end
        if all and first then found = first; break end
      end
    end
    seen[item] = nil
    return found
  end

  -- Whether an open recycling recipe gives `item`, or something its open recipes take, however deep: without one salvage has nothing to
  -- find, and it asks of hundreds of items whether they can be made here. What it saw on the way to a no is a no too (ctx.no_salvage).
  local function may_salvage(ctx, item)
    local seen, open = {}, {item}
    while open[1] do
      local at = table.remove(open)
      if not seen[at] and not ctx.no_salvage[at] then
        seen[at] = true
        for _, s in ipairs(T.salvaged[at] or NONE) do
          if plan.enabled(ctx.plan, s.recipe.name) and works(ctx, "r:", s.recipe) then return true end
        end
        for _, recipe in ipairs(ctx.plan.index[at] or NONE) do
          if plan.enabled(ctx.plan, recipe.name) and works(ctx, "r:", recipe) then
            for _, i in ipairs(recipe.ingredients) do
              if i.type == "item" then open[#open + 1] = i.name end
            end
          end
        end
      end
    end
    for name in pairs(seen) do ctx.no_salvage[name] = true end -- (a set: no order in it)
    return false
  end

  -- (`as_if`: as if the research unlocking the recycling recipes were done: what a goal runs prerequisites for.)
  -- The first recycler step `item` waits for when M.makeable says no: {item (what comes out), from (what goes
  -- in, makeable here), yield (of `item` per `from`), machine, cost, power, accumulator, pole, blocker}, or nil.
  -- (Remembered in the context: every technology of a frontier asks it of the same few packs.)
  function M.recycle_for(ctx, item, as_if)
    T = H.tables()
    local key = (as_if and "plan:" or "") .. item
    local known = ctx.salvage[key]
    if known == nil then
      known = (as_if or may_salvage(ctx, item)) and salvage(ctx, item, 0, {}, as_if) or false
      ctx.salvage[key] = known
    end
    return known or nil
  end
end
