-- What the force can really make where it stands: from prototypes (any mod's) and what's near home. Used by
-- self-running lines (lines.lua); the world profile and goals come next.
--
-- Module state: `T`, lookup tables built once per load from prototypes only. That is the stated exception
-- to "no state outside storage": prototypes are the same for every peer of a multiplayer game and every
-- list here is built in sorted name order, so every peer builds the same tables and makes the same
-- choices. Presence on the map goes through sources.present (storage). No time-based cut-offs: each
-- question is answered once a round (`ask`).
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local core_proto = require("scripts.core.proto")
local plan = require("scripts.knowledge.plan")
local sources = require("scripts.knowledge.sources")
local sorted = require("scripts.core.sorted")
local staged = require("scripts.core.staged")
local M = {}

M.MAX_DEPTH = 6 -- (of a salvage: recipes of recipes)
local NONE = {}
local RECYCLING = {recycling = true}

local T

local add = sorted.push

local sorted_keys = sorted.keys

-- drills[resource category], machines[crafting category], pumps, towers: {item, entity} placed by an item
-- (pumps also with the fluid their fluidbox is filtered to, if any; drills with `fluid_input` when they
-- have a fluidbox, for ores that need a fluid). seeds[plant] = seed items.
-- earlier[entity] = the entities that break down into it when mined (remains_when_mined, any stage back;
-- only stages minable without a fluid).
-- recycled[item] = visible recycling recipes making it (plan's index leaves recycling out; Fulgora's scrap
-- recycling is a real way to get things). fluid_tiles[fluid] = tiles that give it to a pump.
-- salvaged[item] = the hidden recycling recipes (the generated "X-recycling") giving it from another item,
-- most per craft first; power, accumulators, poles: {item, entity}. Both only for M.recycle_for.
local POWER = {["lightning-attractor"] = 1, ["solar-panel"] = 2, ["burner-generator"] = 3, generator = 4}

local STAGES = {
  {list = function(_, budget) return staged.names("item", budget) end,
    each = function(out, name)
      local it = prototypes.item[name]
      local e = it.place_result
      if e then
        local entry = {item = name, entity = e.name}
        if e.type == "mining-drill" then
          entry.fluid_input = #(e.fluidbox_prototypes or NONE) > 0
          for _, c in ipairs(sorted_keys(e.resource_categories or NONE)) do add(out.drills, c, entry) end
        elseif e.type == "offshore-pump" then
          local fb = e.fluidbox_prototypes and e.fluidbox_prototypes[1]
          entry.fluid = fb and fb.filter and fb.filter.name
          out.pumps[#out.pumps + 1] = entry
        elseif e.type == "agricultural-tower" then
          -- accepts: the seeds it takes (nil: any seed). Obsidiax's tower takes only rock seeds, vanilla's not those.
          local ok, list = pcall(function() return e.accepted_seeds end)
          if ok and list then
            entry.accepts = {}
            for _, s in pairs(list) do entry.accepts[type(s) == "table" and s.name or s] = true end
          end
          out.towers[#out.towers + 1] = entry
        end
        if e.crafting_categories and e.type ~= "character" then
          for _, c in ipairs(sorted_keys(e.crafting_categories)) do add(out.machines, c, entry) end
        end
      end
      if it.plant_result then add(out.seeds, it.plant_result.name, name) end
    end},
  {list = function(_, budget) return staged.names("entity", budget) end,
    each = function(out, name)
      local proto = prototypes.entity[name]
      local props = proto.mineable_properties
      if props and props.minable and not props.required_fluid then
        local ok, remains = pcall(function() return proto.remains_when_mined end)
        for _, r in ipairs(ok and remains or NONE) do add(out.parents, r.name, name) end
      end
    end},
  -- (Every earlier breakdown stage of each entity something turns into, once all parents are known.)
  {list = function(out) return sorted_keys(out.parents) end,
    each = function(out, name)
      local seen, list, todo = {[name] = true}, {}, {name}
      while #todo > 0 do
        local n = table.remove(todo)
        for _, p in ipairs(out.parents[n] or NONE) do
          if not seen[p] then seen[p] = true; list[#list + 1] = p; todo[#todo + 1] = p end
        end
      end
      table.sort(list)
      out.earlier[name] = list
    end},
  {list = function(_, budget) return staged.names("recipe", budget) end,
    each = function(out, name)
      local r = prototypes.recipe[name]
      if not r.hidden and util.crafted_by(r, RECYCLING) then
        local seen = {}
        for _, p in ipairs(r.products) do
          if not seen[p.name] then seen[p.name] = true; add(out.recycled, p.name, r) end
        end
      end
    end},
  {list = function(_, budget) return staged.names("recipe", budget) end,
    each = function(out, name)
      local r = prototypes.recipe[name]
      local i = r.hidden and util.crafted_by(r, RECYCLING) and #r.ingredients == 1 and r.ingredients[1]
      if i and i.type == "item" then
        for _, p in ipairs(r.products) do
          if p.type == "item" and p.name ~= i.name then add(out.salvaged, p.name, {recipe = r, from = i.name, yield = core_proto.average(p) / i.amount}) end
        end
      end
    end},
  {list = function(_, budget) return staged.names("item", budget) end,
    each = function(out, name)
      local e = prototypes.item[name].place_result
      if e then
        local entry = {item = name, entity = e.name, type = e.type}
        -- (A natural attractor has no buffer: it converts nothing.)
        local source = POWER[e.type] and e.electric_energy_source_prototype
        if POWER[e.type] and (e.type ~= "lightning-attractor" or (source and (source.buffer_capacity or 0) > 0)) then out.power[#out.power + 1] = entry
        elseif e.type == "accumulator" then out.accumulators[#out.accumulators + 1] = entry
        elseif e.type == "electric-pole" then out.poles[#out.poles + 1] = entry end
      end
    end},
  {list = function(_, budget) return staged.names("tile", budget) end,
    each = function(out, name)
      local f = prototypes.tile[name].fluid
      if f then add(out.fluid_tiles, f.name, name) end
    end},
  -- Fuel items that aren't buildings, by fuel value (highest first) then name, with their fuel categories
  -- (2.1: a list on the item; 2.0: one `fuel_category`).
  {list = function(_, budget) return staged.names("item", budget) end,
    each = function(out, name)
      local it = prototypes.item[name]
      if (it.fuel_value or 0) > 0 and not it.hidden and not it.place_result then
        local ok, list = pcall(function() return it.fuel_categories end)
        if not ok or type(list) ~= "table" then
          local ok1, one = pcall(function() return it.fuel_category end)
          list = ok1 and one and {one} or {}
        end
        out.fuels[#out.fuels + 1] = {name = name, value = it.fuel_value, categories = list}
      end
    end},
}
local build = staged.new(STAGES, function()
  return {drills = {}, machines = {}, pumps = {}, towers = {}, seeds = {}, earlier = {}, recycled = {}, fluid_tiles = {},
    parents = {}, salvaged = {}, power = {}, accumulators = {}, poles = {}, fuels = {}}
end, function(out)
  out.parents = nil
  for _, list in pairs(out.salvaged) do
    table.sort(list, function(a, b) if a.yield ~= b.yield then return a.yield > b.yield end return a.recipe.name < b.recipe.name end)
  end
  table.sort(out.power, function(a, b) if POWER[a.type] ~= POWER[b.type] then return POWER[a.type] < POWER[b.type] end return a.item < b.item end)
  table.sort(out.fuels, function(a, b) if a.value ~= b.value then return a.value > b.value end return a.name < b.name end)
end)
-- The tables a slice at a time (core/staged.lua), for callers that spread the build over ticks.
function M.warm(budget)
  T = T or build(budget)
  return T ~= nil
end

local function tables()
  if not T then T = build() end
  return T
end

M.surface_ok = core_proto.surface_ok -- (a recipe, or a machine, drill, pump or plant entity)

-- A context for makeable questions: `center` is the search center (the engineer's home). `opts.fluids`
-- also counts fluids (tile fluid plus a pump, or recipes): profile use only, lines stay item-only. `opts.pins` and `opts.memo`: a job's
-- pins and the table its answers are kept in (its storage, so a peer that rebuilds the context has the same ones).
function M.context(force, surface, center, opts)
  local pc = plan.context(force)
  pc.pins = opts and opts.pins
  return {force = force, surface = surface, center = center, plan = pc, memo = opts and opts.memo or {},
    fluids = opts and opts.fluids or nil, works = {}, salvage = {}, no_salvage = {}}
end

-- Drills placed by an item that mine `category`: {item, entity, fluid_input}, by item name.
function M.drills(category) return tables().drills[category] or NONE end

-- What standing for entity `name` means: it, or an earlier breakdown stage of it (a ruin that becomes it when mined).
local function stages(name)
  local names = {name}
  for _, n in ipairs(tables().earlier[name] or NONE) do names[#names + 1] = n end
  return {key = "entity:" .. name, names = names}
end

-- Whether entity `name` (or a stage of it) is within sources.REACH of the center (cached in storage by sources.present).
function M.present(ctx, name)
  local g = stages(name)
  return sources.present(ctx.surface, g.key, g.names, ctx.center)
end

-- M.present for many entities at once (one wide search for them together, sources.prime): the set of those within reach.
function M.present_set(ctx, names)
  local groups = {}
  for i, name in ipairs(names) do groups[i] = stages(name) end
  sources.prime(ctx.surface, groups, ctx.center)
  local found = {}
  for i, g in ipairs(groups) do
    if sources.present(ctx.surface, g.key, g.names, ctx.center) then found[names[i]] = true end
  end
  return found
end

-- surface_ok, remembered in the context ("r:" recipes, "e:" entities: a recipe and an entity can share a name).
local function works(ctx, kind, proto)
  local key = kind .. proto.name
  local ok = ctx.works[key]
  if ok == nil then ok = M.surface_ok(proto, ctx.surface); ctx.works[key] = ok end
  return ok
end

local function obtainable(ctx, item) return plan.have_recipe_for(ctx.plan, item) end

-- Questions run into each other in circles (a pack's recipes all do, through their machines), so a no said while another
-- question is still open may only be waiting for that one. They are asked in rounds (`M.makeable`): in a round each question is
-- answered once, a no counts for the rest of the round, and the round is asked again when one that was counted as a no turned out a
-- yes. In the last round none did: every no of it is final. A yes always is, so no order of asking changes an answer, and a round
-- costs no more than the recipes it reaches.
local makeable, fluid_makeable

-- Asks `key` (an item, or "fluid:" .. name) through `answer(ctx, name)`.
local function ask(ctx, key, name, answer)
  local known = ctx.memo[key]
  if known ~= nil then return known end
  local round = ctx.round
  if round[key] then
    if round[key] == "open" then round[key] = "leaned" end
    return false
  end
  round[key] = "open"
  if answer(ctx, name) then
    if round[key] == "leaned" then ctx.grew = true end
    ctx.memo[key] = true
    return true
  end
  round[key] = "no"
  return false
end

-- A question from outside: rounds until nothing it counted as a no turns out a yes.
local function settle(ctx, key, name, answer)
  if ctx.memo[key] ~= nil then return ctx.memo[key] end
  tables()
  repeat
    ctx.round, ctx.grew = {}, false
    if ask(ctx, key, name, answer) then return true end
  until not ctx.grew
  for k in pairs(ctx.round) do
    if ctx.memo[k] == nil then ctx.memo[k] = false end
  end
  return false
end

-- One of `list` ({item, entity}) the force has a recipe for, can make, and that works on this surface;
-- `want(m)` filters the list (a pump's fluid, a drill's fluid input).
local function any_made(ctx, list, item, want)
  for _, m in ipairs(list or NONE) do
    if m.item ~= item and (not want or want(m)) and obtainable(ctx, m.item) and works(ctx, "e:", prototypes.entity[m.entity]) and
      makeable(ctx, m.item) then return true end
  end
  return false
end

-- An enabled recipe for `item` that works here, crafted by hand or in a makeable machine (any of its
-- categories), from makeable ingredients.
local function by_recipe(ctx, item)
  local character = prototypes.entity.character
  local hand = character and character.crafting_categories
  local function crafted(recipe)
    if handcraft.by_hand(recipe, hand) then return true end
    for _, c in ipairs(util.categories(recipe)) do
      if any_made(ctx, T.machines[c], item) then return true end
    end
    return false
  end
  local function fed(recipe)
    for _, i in ipairs(recipe.ingredients) do
      local got = false
      if i.type == "item" then got = makeable(ctx, i.name) elseif ctx.fluids then got = fluid_makeable(ctx, i.name) end
      if not got then return false end
    end
    return true
  end
  local function try(list)
    for _, recipe in ipairs(list or NONE) do
      local r = ctx.force.recipes[recipe.name]
      if r and plan.enabled(ctx.plan, recipe.name) and works(ctx, "r:", recipe) and crafted(recipe) and fed(recipe) then return true end
    end
    return false
  end
  return try(ctx.plan.index[item]) or try(T.recycled[item])
end

local function accepts(tower, seed) return not tower.accepts or tower.accepts[seed] == true end

-- Plants grown from a makeable seed by a makeable agricultural tower that takes that seed. (Theory: nothing
-- plants or replants a farm yet; goals harvest existing plants.)
local function planted(ctx, plant)
  if not (T.seeds[plant] and works(ctx, "e:", prototypes.entity[plant])) then return false end
  for _, s in ipairs(T.seeds[plant]) do
    if makeable(ctx, s) and any_made(ctx, T.towers, nil, function(m) return accepts(m, s) end) then return true end
  end
  return false
end

local function with_fluid_input(m) return m.fluid_input end

-- A resource near home mined by a makeable drill; one needing a fluid (uranium ore and sulfuric acid) only
-- with ctx.fluids, that fluid makeable and a drill with a fluid input.
local function drilled(ctx, resource, item)
  if not M.present(ctx, resource) then return false end
  local proto = prototypes.entity[resource]
  local drills = T.drills[proto.resource_category]
  local fluid = proto.mineable_properties.required_fluid
  if not fluid then return any_made(ctx, drills, item) end
  return ctx.fluids and fluid_makeable(ctx, fluid) and any_made(ctx, drills, item, with_fluid_input) or false
end

-- Whether the force can really make `item` now: something near home drops it that the engineer can mine
-- by hand (an ore patch of its categories, trees, rocks, fish, plants; or an earlier breakdown stage of
-- one) or a drill it can make mines, or a makeable seed and agricultural tower grow it, or something it can
-- make spoils into it (spoil_result), or an enabled recipe makes it from such things. (A recipe can be
-- enabled and still out of reach: a deep-mining patch needs a deep miner.)
local function answer_item(ctx, item)
  if sources.hand_near(ctx.surface, item, ctx.center) then return true end
  -- (`ctx.farmed`: items a farm goal of the engineer's gives, set by the caller that knows its goals: a harvest chest is a source.)
  if ctx.farmed and ctx.farmed[item] then return true end
  -- (`ctx.held(item)`, set the same way: what is in hand is a source until it is used up (outside.holdings).)
  if ctx.held and ctx.held(item) then return true end
  for _, s in ipairs(sources.of(item)) do
    if s.hand then
      -- (hand_near looked for the entity itself; here only an earlier stage of it.)
      if T.earlier[s.name] ~= nil and M.present(ctx, s.name) then return true end
    elseif s.resource and drilled(ctx, s.name, item) then return true end
    if planted(ctx, s.name) then return true end
  end
  for _, from in ipairs(sources.spoils_into(item)) do
    if makeable(ctx, from) then return true end
  end
  return by_recipe(ctx, item)
end

makeable = function(ctx, item) return ask(ctx, item, item, answer_item) end


-- The tile/pump branch shared by fluid_makeable and goals (M.pumps_for): whether a tile giving `fluid` is
-- within REACH of home, the offshore pumps ({item, entity, fluid}, by item name) whose filter allows it and
-- that work here, and the pump items filtered to another fluid.
local function tile_near(ctx, fluid)
  local tiles = T.fluid_tiles[fluid]
  return tiles ~= nil and sources.tiles_present(ctx.surface, "tile-fluid:" .. fluid, tiles, ctx.center)
end
local function pump_list(ctx, fluid)
  local list, other = {}, {}
  for _, m in ipairs(T.pumps) do
    if m.fluid and m.fluid ~= fluid then other[#other + 1] = m.item
    elseif works(ctx, "e:", prototypes.entity[m.entity]) then list[#list + 1] = m end
  end
  return list, other
end

-- Offshore pumps for `fluid`: {near (a tile of it within REACH of home), candidates = {{fluid, pump_item,
-- pump_entity, unlocked}} (pumps that take it and work here, by item name; `unlocked`: the force has a recipe
-- for the pump), other = {pump items filtered to another fluid}}. Goals plan a pumped fluid as a raw source.
function M.pumps_for(ctx, fluid)
  tables()
  local list, other = pump_list(ctx, fluid)
  local out = {near = tile_near(ctx, fluid), candidates = {}, other = other}
  for _, m in ipairs(list) do
    out.candidates[#out.candidates + 1] = {fluid = fluid, pump_item = m.item, pump_entity = m.entity, unlocked = obtainable(ctx, m.item)}
  end
  return out
end

-- A fluid from a tile near home and a makeable offshore pump, or from a recipe (ctx.fluids only).
local function answer_fluid(ctx, fluid)
  if tile_near(ctx, fluid) and any_made(ctx, (pump_list(ctx, fluid))) then return true end
  return by_recipe(ctx, fluid)
end

fluid_makeable = function(ctx, fluid) return ask(ctx, "fluid:" .. fluid, fluid, answer_fluid) end

function M.makeable(ctx, item) return settle(ctx, item, item, answer_item) end

-- What M.recipe_for in core/handcraft.lua asks: what can be had around `e` (looked at from the middle of its 32-tile square).
-- Hand-crafts are planned many times a second and a look at the map costs milliseconds, so an answer is kept for its square until
-- research changes it (mods: events_boot), one wide search is made a tick for all of them (the rest by M.had_tick), and the
-- square's old answer is served meanwhile. Nil: not known yet. In storage, so every peer has the same answers:
-- had_here[force|surface|square] = {tick (last asked), surface, items = {[item] = {rev, had}}}.
local ASKED_TICKS = 600
local KEEP_PLACE = 36000 -- (a square nobody asked about for ten minutes is dropped, when another comes)

local function place_of(key, surface)
  local places = storage.had_here
  local place = places[key]
  if not place then
    for k, p in pairs(places) do
      if game.tick - (p.tick or 0) > KEEP_PLACE then places[k] = nil end
    end
    place = {surface = surface, items = {}}
    places[key] = place
  end
  place.tick = game.tick
  return place
end

-- One try at the question `q`, on the tick's search: its answer (kept, `q` no longer open), or nil when it needs more.
local function look(q)
  local budget = storage.had_budget
  if not budget or budget.tick ~= game.tick then
    budget = {tick = game.tick, left = 1}
    storage.had_budget = budget
  end
  local before = sources.cold_budget
  sources.cold_budget = budget
  local ok, had = pcall(function() return M.makeable(M.context(game.forces[q.force], game.surfaces[q.surface], q.at), q.item) end)
  sources.cold_budget = before
  if not ok and had == sources.YIELD then
    storage.had_open[q.place .. "|" .. q.item] = q
    return nil
  end
  -- (A bug here must not come back every tick and at every load, nor leave who asks waiting: it is logged, and the answer is no.)
  if not ok then
    util.unexpected("whether " .. q.item .. " can be had", had)
    had = false
  end
  place_of(q.place, q.surface).items[q.item] = {rev = q.rev, had = had}
  storage.had_open[q.place .. "|" .. q.item] = nil
  return had
end

function M.had_tick()
  local open = storage.had_open
  if not open or not next(open) then return end
  local first
  for key in pairs(open) do
    if not first or key < first then first = key end -- (the same one on every peer)
  end
  local q = open[first]
  -- (Its square left behind meanwhile, it would keep the others waiting: who comes back asks again.)
  local place = storage.had_here[q.place or ""]
  local wanted = place and game.tick - (place.tick or 0) < ASKED_TICKS
  if wanted and game.forces[q.force] and game.surfaces[q.surface] then look(q) else open[first] = nil end
end

function handcraft.had_here(e)
  return function(item)
    local function mid(v) return math.floor(v / 32) * 32 + 16 end
    local at = {x = mid(e.position.x), y = mid(e.position.y)}
    local key = e.force.index .. "|" .. e.surface.index .. "|" .. at.x .. "," .. at.y
    local rev = (storage.research_rev or {})[e.force.index] or 0
    storage.had_here, storage.had_open = storage.had_here or {}, storage.had_open or {}
    local hit = place_of(key, e.surface.index).items[item]
    if hit and hit.rev == rev then return hit.had end
    local had = look({place = key, rev = rev, force = e.force.index, surface = e.surface.index, at = at, item = item})
    if had ~= nil then return had end
    return hit and hit.had
  end
end

---------------------------------------------------------------------------
-- Salvage: what only comes out of a recycler's hidden recipes (Fulgora's green circuits off processing
-- units). Kept apart from M.makeable on purpose: only keep-busy's own recycle step (salvage.lua) runs a
-- recycler, so goals, orders and jobs must not count on it; the selector says it (world.frontier_facts) and a
-- blocked goal names it (goals' NEEDS_RECYCLER).

-- The first of `list` ({item, entity}) makeable and working here, or nil.
local function first_made(ctx, list, want)
  for _, m in ipairs(list) do
    if obtainable(ctx, m.item) and works(ctx, "e:", prototypes.entity[m.entity]) and (not want or want(m)) and M.makeable(ctx, m.item) then return m end
  end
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
  local r = ctx.force.recipes[m.item]
  local cost = {}
  for _, i in ipairs(r and r.ingredients or NONE) do cost[#cost + 1] = i.amount .. " " .. i.name end
  out.cost = table.concat(cost, ", ")
  if prototypes.entity[m.entity].electric_energy_source_prototype then
    -- (A steam or fluid generator also needs water.)
    local power = first_made(ctx, T.power, function(p) return p.type ~= "generator" or (ctx.fluids and M.fluid_makeable(ctx, "water")) end)
    if not power then out.blocker = out.blocker or ("no power for a " .. m.item .. " can be made here yet")
    else
      out.power = power.item
      local acc = (power.type == "lightning-attractor" or power.type == "solar-panel") and first_made(ctx, T.accumulators)
      out.accumulator = acc and acc.item or nil
      local pole = first_made(ctx, T.poles)
      out.pole = pole and pole.item or nil
    end
  end
  return out
end

local function salvage(ctx, item, depth, seen, recycling)
  if seen[item] or depth > M.MAX_DEPTH or M.makeable(ctx, item) then return nil end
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

-- (`plan`: as if the research unlocking the recycling recipes were done: what a goal runs prerequisites for.)
-- The first recycler step `item` waits for when M.makeable says no: {item (what comes out), from (what goes
-- in, makeable here), yield (of `item` per `from`), machine, cost, power, accumulator, pole, blocker}, or nil.
-- (Remembered in the context: every technology of a frontier asks it of the same few packs.)
function M.recycle_for(ctx, item, plan)
  tables()
  local key = (plan and "plan:" or "") .. item
  local known = ctx.salvage[key]
  if known == nil then
    known = (plan or may_salvage(ctx, item)) and salvage(ctx, item, 0, {}, plan) or false
    ctx.salvage[key] = known
  end
  return known or nil
end
function M.fluid_makeable(ctx, fluid) return settle(ctx, "fluid:" .. fluid, fluid, answer_fluid) end

-- Whether `item` comes out of a patch near home that the character also mines by hand and that drill item
-- `drill` (the one an order's starter places: jobs.STARTER_DRILL) mines, with the force able to make that
-- drill here and the drill working here. Its fuel is the caller's check (jobs.from_patch: goals.burner_fuel,
-- which reach can't require). Obsidiax (no patches: stone off rock plants) says false; Nauvis's stone true.
function M.drilled_here(ctx, item, drill)
  local place = prototypes.item[drill] and prototypes.item[drill].place_result
  if not (place and place.type == "mining-drill") then return false end
  local patch = false
  -- (Only good sources: a by-product by chance isn't a patch of the item, sources.by_yield.)
  local weak = {}
  local all = {}
  for _, s in ipairs(sources.of(item)) do all[#all + 1] = s.name end
  local first = sources.by_yield(item, all)
  if first then
    local good = {}
    for _, name in ipairs(first) do good[name] = true end
    for _, name in ipairs(all) do if not good[name] then weak[name] = true end end
  end
  for _, s in ipairs(sources.of(item)) do
    local proto = not weak[s.name] and s.resource and s.hand and prototypes.entity[s.name]
    if proto and (place.resource_categories or NONE)[proto.resource_category] and M.present(ctx, s.name) then
      patch = true
      break
    end
  end
  return patch and obtainable(ctx, drill) and works(ctx, "e:", place) and M.makeable(ctx, drill) or false
end

-- Items that spoil into `item` (prototypes' spoil_result only: Gleba Reborn's bacteria spoil into spoilage,
-- so they never count as a way to get ore). The autopilot's spoiling wait reads this.
function M.spoils_into(item) return sources.spoils_into(item) end

-- Fuel items that aren't buildings: {name, value, categories}, by fuel value (highest first) then name.
function M.fuels() return tables().fuels end

-- An entity prototype's burner (nil for a machine that doesn't burn fuel).
function M.burner(proto)
  local ok, b = pcall(function() return proto.burner_prototype end)
  return ok and b or nil
end

-- Whether fuel item `item` burns in `burner` (a LuaBurnerPrototype): its fuel categories meet the burner's set.
local fuel_named -- (T.fuels by name: asked for every fuel and burner of a plan)
function M.burns(burner, item)
  local cats = burner and burner.fuel_categories
  if not cats then return false end
  if not fuel_named then
    fuel_named = {}
    for _, f in ipairs(tables().fuels) do fuel_named[f.name] = f end
  end
  local f = fuel_named[item]
  for _, c in ipairs(f and f.categories or NONE) do if cats[c] then return true end end
  return false
end

-- Answers are kept this long per surface, force, machine and center (like sources.present: game ticks, the
-- same on every peer), and dropped when research finishes (control.lua).
local FUEL_TICKS = 1800

-- The best fuel for the burner machine `proto` (an entity prototype) the force can really get on `surface`
-- around `center` (default its spawn): the highest fuel value, then name, of the non-building fuels whose
-- categories meet the burner's and that are makeable there. Nil for no burner or no such fuel (a goal then
-- doesn't pick that machine). Biolab under Gleba Reborn: nutrients; Obsidiax's foundry: obsidian cubes.
function M.fuel_for(proto, surface, force, center, ctx)
  local burner = M.burner(proto)
  if not (burner and burner.fuel_categories) then return nil end
  center = center or force.get_spawn_position(surface)
  -- (A job pins it, and neither reads nor writes the cache.)
  local pins = ctx and ctx.plan.pins
  local cache, key = nil, proto.name .. "|" .. math.floor(center.x) .. "," .. math.floor(center.y)
  if pins then
    local v = pins.fuel[key]
    if v ~= nil then return v or nil end
  else
    storage.fuel_for = storage.fuel_for or {}
    cache = storage.fuel_for
    key = surface.index .. "|" .. force.index .. "|" .. key
    local hit = cache[key]
    if hit and game.tick < hit.till then return hit.fuel or nil end
    for k, v in pairs(cache) do
      if game.tick >= v.till then cache[k] = nil end
    end
  end
  tables()
  ctx = ctx or M.context(force, surface, center)
  local fuel = false
  for _, f in ipairs(T.fuels) do
    local fits = false
    for _, c in ipairs(f.categories) do if burner.fuel_categories[c] then fits = true; break end end
    if fits and M.makeable(ctx, f.name) then fuel = f.name; break end
  end
  if pins then pins.fuel[key] = fuel
  else cache[key] = {fuel = fuel, till = game.tick + FUEL_TICKS} end
  return fuel or nil
end

-- What planting `plant` (a plant entity) would take here now, honestly (the world profile and status; nothing
-- plants or replants yet: goals only harvest existing plants). `supplies` = {held = {item = true}, chest =
-- {item = true}}: what the force's engineers carry and starter chests near home hold; `power`: whether a power
-- machine is makeable (an electric tower). Nil when no seed grows it. Returns {plant, seed, products, grows,
-- tiles (when it doesn't grow: its planting tiles), seed_from ("held", "starter chest", "harvested",
-- "makeable" or nil), tower = {item, supplied, unlocked, makeable, burner, energy ("power", a fuel, or nil),
-- fuel_from, usable} or nil (no tower takes the seed here)}.
-- When `item` comes from living things (trees, plants) here and can be farmed, from the surface in `ctx` and the
-- prototype tables built once (T), not from scans: {harvest = living entities it's got from that stand near
-- home, via = items it spoils from (first is what the plant gives), plant, seed (from the seed item's
-- plant_result), tower (planting's pick for that seed: item, unlocked)}; else nil. Nil whenever the item has a
-- drillable deposit (a resource entity near home that a drill the force can make mines): then drills are a way. A plant
-- qualifies when it gives the item or one it spoils into it, grows here and has a seed and a tower.
function M.plant_hint(ctx, item)
  tables()
  local targets, via, depth = {[item] = true}, {}, 0
  local frontier = {item}
  local resources = {}
  while #frontier > 0 and depth < 3 do
    local nxt = {}
    for _, name in ipairs(frontier) do
      for _, s in ipairs(sources.of(name)) do
        -- (A deposit near home that a drill the force can make mines: drills are a way, no plant hint.)
        if s.resource and settle(ctx, "drilled:" .. s.name .. ">" .. name, s.name, function(c, r) return drilled(c, r, name) end) then return nil end
        resources[s.name] = true
      end
      for _, from in ipairs(sources.spoils_into(name)) do
        if not targets[from] then
          targets[from] = true
          via[#via + 1] = from
          nxt[#nxt + 1] = from
        end
      end
    end
    frontier, depth = nxt, depth + 1
  end
  for _, plant in ipairs(sorted_keys(T.seeds)) do
    local proto = prototypes.entity[plant]
    local gives = false
    for _, p in ipairs(proto and proto.mineable_properties and proto.mineable_properties.products or NONE) do
      if p.type == "item" and targets[p.name] then gives = true end
    end
    local planting = gives and M.planting(ctx, plant)
    if planting and planting.grows and planting.tower then
      -- Living things near home that give it by hand (what mine harvests).
      local harvest = {}
      for name in pairs(targets) do
        for _, s in ipairs(sources.of(name)) do
          local sp = prototypes.entity[s.name]
          if s.hand and sp and (sp.type == "plant" or sp.type == "tree") and M.present(ctx, s.name) then harvest[s.name] = true end
        end
      end
      return {harvest = sorted_keys(harvest), via = via, plant = plant, seed = planting.seed, tower = planting.tower.item,
        tower_unlocked = planting.tower.unlocked, seed_from = planting.seed_from}
    end
  end
  return nil
end

function M.planting(ctx, plant, supplies, power)
  tables()
  local proto = prototypes.entity[plant]
  local seed = proto and (T.seeds[plant] or NONE)[1]
  if not seed then return nil end
  local held, chest = supplies and supplies.held or NONE, supplies and supplies.chest or NONE
  local out = {plant = plant, seed = seed, products = {}}
  local drops = {}
  local props = proto.mineable_properties
  for _, p in ipairs(props and props.minable and props.products or NONE) do
    if p.type == "item" then drops[p.name] = true end
  end
  for _, name in ipairs(sorted_keys(drops)) do out.products[#out.products + 1] = name end
  -- Grows here: the surface's conditions suit it and one of its planting tiles (if it names any) is near home.
  local tiles = {}
  local ok, spec = pcall(function() return proto.autoplace_specification end)
  for _, r in ipairs(ok and spec and spec.tile_restriction or NONE) do
    if r.first then tiles[#tiles + 1] = r.first end
  end
  out.grows = works(ctx, "e:", proto) and (#tiles == 0 or sources.tiles_present(ctx.surface, "plant-tiles:" .. plant, tiles, ctx.center))
  if not out.grows and #tiles > 0 then out.tiles = tiles end
  -- The seed: carried, in a starter chest, off the plant near home, or makeable some other way.
  if held[seed] then out.seed_from = "held"
  elseif chest[seed] then out.seed_from = "starter chest"
  elseif drops[seed] and M.present(ctx, plant) then out.seed_from = "harvested"
  elseif M.makeable(ctx, seed) then out.seed_from = "makeable" end
  -- The tower: of those taking the seed and working here, the best by usable, supplied, unlocked, energy, name.
  local best, best_score
  for _, m in ipairs(T.towers) do
    local e = prototypes.entity[m.entity]
    if accepts(m, seed) and works(ctx, "e:", e) then
      local t = {item = m.item, supplied = held[m.item] and "held" or chest[m.item] and "starter chest" or nil}
      t.unlocked = obtainable(ctx, m.item)
      t.makeable = t.unlocked and M.makeable(ctx, m.item) or false
      local burner = M.burner(e)
      if burner then
        t.burner = true
        t.energy = M.fuel_for(e, ctx.surface, ctx.force, ctx.center, ctx)
        -- (Else fuel already at hand: Obsidiax's chest holds obsidian cubes.)
        for _, f in ipairs(t.energy and NONE or T.fuels) do
          if (held[f.name] or chest[f.name]) and M.burns(burner, f.name) then
            t.energy, t.fuel_from = f.name, held[f.name] and "held" or "starter chest"
            break
          end
        end
      elseif power then t.energy = "power" end
      t.usable = (t.supplied ~= nil or t.makeable) and t.energy ~= nil
      local score = (t.usable and 8 or 0) + (t.supplied and 4 or 0) + (t.unlocked and 2 or 0) + (t.energy and 1 or 0)
      if not best or score > best_score then best, best_score = t, score end
    end
  end
  out.tower = best
  return out
end

-- plan.context's fuel check (plan can't require reach), asked around `center` (the spawn when there is none): one reach context per plan
-- context.
plan.fuel_ok_for = function(force, surface, center, pins, memo)
  local rctx
  return function(p)
    rctx = rctx or M.context(force, surface, center or force.get_spawn_position(surface), pins and {pins = pins, memo = pins[memo]})
    return M.fuel_for(p, surface, force, rctx.center, rctx) ~= nil
  end
end

return M
