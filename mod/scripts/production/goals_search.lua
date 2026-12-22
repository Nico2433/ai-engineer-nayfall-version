-- The planner's search over a recipe graph: an item can be made by any of its recipes (OR); a recipe needs all of its ingredients, its
-- unlocking research, a machine and a surface it works on (AND). The graph is the loaded game's (game_graph) or a small made-up one for
-- tests (fixture_graph), so the search itself never touches the game.

local copies = require("scripts.core.copy")

local M = {}

local MAX_DEPTH = 12
-- How many items one plan may weigh at most. A pack of mods that recycle and crush everything into everything has cycles under nearly every item;
-- past this the plan stops with TOO_COMPLEX rather than hold the game (one plan once froze it for good).
local CHOOSE_MAX = 20000

local function append_unique(list, seen, items)
  for _, x in ipairs(items) do
    if not seen[x] then seen[x] = true; list[#list + 1] = x end
  end
end

-- Unresearched technologies up to and including `name`, prerequisites first, and what stops them: {list, blockers}. Kept for the graph's
-- life (`g.paths`), but not one a cycle cut short: a big mod pack's tree was walked again from the root for every recipe of a plan.
local function tech_path(g, name, stack)
  g.paths = g.paths or {}
  if g.paths[name] then return g.paths[name] end
  local t = g.tech(name)
  if not t then return {list = {}, blockers = {{code = "UNKNOWN_TECH", what = name, text = "no technology " .. name}}} end
  if t.researched then return {list = {}, blockers = {}} end
  if stack[name] then return {list = {}, blockers = {{code = "CYCLE", what = name, text = name .. " needs itself"}}, cut = true} end
  stack[name] = true
  local list, seen, blockers, listed, cut = {}, {}, {}, {}, false
  for _, pre in ipairs(t.prerequisites) do
    local p = tech_path(g, pre, stack)
    append_unique(list, seen, p.list)
    for _, b in ipairs(p.blockers) do
      local k = b.code .. ":" .. b.what
      if not listed[k] then listed[k] = true; blockers[#blockers + 1] = b end
    end
    cut = cut or p.cut
  end
  stack[name] = nil
  append_unique(list, seen, {name})
  local path = {list = list, blockers = blockers, cut = cut or nil}
  if not cut then g.paths[name] = path end
  return path
end

-- The research that unlocks a recipe: the shortest path among the technologies that unlock it. Kept for the graph's life (`g.unlocked`):
-- callers only read it.
local function unlock_research(g, recipe)
  g.unlocked = g.unlocked or {}
  if g.unlocked[recipe] ~= nil then return g.unlocked[recipe] or nil end
  local best
  for _, tech in ipairs(g.unlocks(recipe)) do
    local p = tech_path(g, tech, {})
    local out, blockers = p.list, p.blockers
    if not best or #blockers < #best.blockers or (#blockers == #best.blockers and #out < #best.research) then
      best = {research = out, blockers = blockers, tech = tech}
    end
  end
  g.unlocked[recipe] = best or false
  return best
end

-- The research that lets the engineer have `item` at all: machines and cell parts are hand-crafted, so
-- they need a recipe unlocked, not a production line (which would be circular: assemblers make the
-- circuits that assemblers are made of).
-- (Kept for the graph's life like `g.unlocked`: callers only read what it returns.)
local function unlock_item(ctx, item)
  local g = ctx.g
  g.item_unlocks = g.item_unlocks or {}
  local cached = g.item_unlocks[item]
  if cached then return cached end
  local best
  for _, name in ipairs(g.producers(item)) do
    if g.enabled(name) then
      cached = {research = {}, blockers = {}, size = 0}
      g.item_unlocks[item] = cached
      return cached
    end
    local u = unlock_research(g, name)
    if u and (not best or #u.blockers < #best.blockers or (#u.blockers == #best.blockers and #u.research < #best.research)) then
      best = {research = u.research, blockers = u.blockers, size = 0}
    end
  end
  cached = best or {research = {}, blockers = {{code = "RECIPE_LOCKED", what = item, text = "no research left unlocks " .. item}}, size = 0}
  g.item_unlocks[item] = cached
  return cached
end

local function score(o) return {#o.blockers, #o.research, o.renamed and 1 or 0, o.size} end

local function better(a, b)
  local sa, sb = score(a), score(b)
  for i = 1, #sa do
    if sa[i] ~= sb[i] then return sa[i] < sb[i] end
  end
  return false
end

local function merge(into, from)
  append_unique(into.research, into.research_seen, from.research)
  -- (`blocker_seen` holds the first `blocker_n` blockers; those added to `into.blockers` directly since are caught up here.)
  local seen = into.blocker_seen or {}
  into.blocker_seen = seen
  for i = (into.blocker_n or 0) + 1, #into.blockers do
    local b = into.blockers[i]
    seen[b.code .. ":" .. b.what] = true
  end
  for _, b in ipairs(from.blockers) do
    local k = b.code .. ":" .. b.what
    if not seen[k] then seen[k] = true; into.blockers[#into.blockers + 1] = b end
  end
  into.blocker_n = #into.blockers
  into.size = into.size + (from.size or 0)
  -- (The items on the stack it met again: it holds only while they are there, see enter.)
  if from.cycle then
    into.cycle = into.cycle or {}
    for k in pairs(from.cycle) do into.cycle[k] = true end
  end
end

-- An item that can't be had here (no source, nothing that works here makes it) but another planet has:
-- what's below it becomes one NEEDS_IMPORT of it (the owner brings plates, not ore), the highest such
-- item in the chain winning; never the goal's own item (depth 0). Below an item this surface does give
-- another way (Fulgora's plates from scrap), an import isn't asked for: it stays a missing source.
-- Only graphs with `import` (the game's, or a fixture's `imports`) do this. `best` is returned as is
-- when nothing changes; blockers are copied, never edited (other choices share them).
local function imported(ctx, item, depth, best)
  local g = ctx.g
  if not g.import then return best end
  if not best.blockers[1] then return best end
  local imports_below = false
  for _, b in ipairs(best.blockers) do
    if b.code == "NEEDS_IMPORT" then imports_below = true end
  end
  local planets = depth > 0 and g.import(item)
  if planets then
    return {source = {kind = "import", planets = planets, text = "brought by your owner (found on " .. table.concat(planets, ", ") .. ")"},
      research = {}, size = 0, import = planets,
      blockers = {{code = "NEEDS_IMPORT", what = item, item = item, planets = planets, text = "needs " .. item}}}
  end
  if imports_below and g.native(item) then
    local o = copies.shallow(best)
    o.blockers = {}
    for _, b in ipairs(best.blockers) do
      o.blockers[#o.blockers + 1] = (b.code ~= "NEEDS_IMPORT" or b.fuel) and b or {code = "NO_SOURCE", what = b.what,
        text = "no " .. b.what .. " on " .. g.planet .. " (" .. item .. " comes here another way the engineer can't automate yet)"}
    end
    return o
  end
  return best
end

-- A fluid from a tile of it here with an offshore pump that takes it: a raw source (the pump, like a machine,
-- only needs its recipe unlocked: it's hand-crafted). Nil when no tile of it is here; a NO_PUMP blocker when
-- no pump takes it. Of several pumps, the one needing the least (blockers, research), then the first by item.
local function pumped(ctx, fluid)
  local p = ctx.g.pumps and ctx.g.pumps(fluid)
  if not (p and p.present) then return nil end
  local best
  for _, c in ipairs(p.candidates) do
    local o = {source = {kind = "pump", fluid = fluid, pump_item = c.pump_item, pump_entity = c.pump_entity,
      text = "pumped by " .. (c.pump_entity:find("^[aeiou]") and "an " or "a ") .. c.pump_entity .. " from " .. fluid .. " tiles"}, research = {}, research_seen = {}, blockers = {}, size = 0}
    if not c.unlocked then merge(o, unlock_item(ctx, c.pump_item)) end
    o.research_seen = nil
    if not best or better(o, best) then best = o end
  end
  return best or {research = {}, blockers = {{code = "NO_PUMP", what = fluid, text = "no offshore pump here takes " .. fluid ..
    (#p.other > 0 and (" (" .. table.concat(p.other, ", ") .. " only pump other fluids)") or "")}}, size = 0}
end

-- The best way to get `item` (`kind` "fluid" for a fluid, else an item) is {recipe or source, research, blockers, size}, memoized by kind
-- and name. One a cycle shaped (`cycle`: the items further up the stack it met again) is kept apart and used again only while all of those
-- are on the stack again: reached another way the same item can be fine. Without that the search was exponential in a pack where nearly
-- every item is in a cycle. A fluid is never supplied, acquired as an item or imported: a fluid resource (crude oil) is mined, a tile of
-- it pumped, else it's made by a recipe.
--
-- The search is a machine (`m`: a frame a node being weighed, and the stack of their keys) that stops after any step. A step raises before
-- its first write to the machine or not at all.

local function key_of(item, kind) return kind == "fluid" and ("fluid:" .. item) or item end

-- Asks for a node: its result when it needs no weighing, else nil with a frame pushed for it.
local function enter(m, item, depth, kind)
  local ctx, g = m.ctx, m.ctx.g
  local fluid = kind == "fluid"
  local key = key_of(item, kind)
  if ctx.memo[key] then return ctx.memo[key] end
  local held = ctx.cyclic[key]
  if held and not m.stack[key] then
    local all = true
    for k in pairs(held.cycle) do if not m.stack[k] then all = false; break end end
    if all then return held end
  end
  if not fluid and ctx.supplied[item] then return {supplied = true, research = {}, blockers = {}, size = 0} end
  local source = g.source(item, kind)
  if source then
    local o = {source = source, research = {}, blockers = {}, size = 0}
    ctx.memo[key] = o
    return o
  end
  local pump = fluid and pumped(ctx, item) or nil
  if pump and not pump.blockers[1] then
    ctx.memo[key] = pump
    return pump
  end
  if m.stack[key] then
    return {research = {}, blockers = {{code = "CYCLE", what = item, text = item .. " is needed to make itself"}}, size = 0, cycle = {[key] = true}}
  end
  if depth > MAX_DEPTH then
    return {research = {}, blockers = {{code = "TOO_DEEP", what = item, text = item .. " is too many steps away"}}, size = 0}
  end
  local candidates = ctx.only and ctx.only[item] and {ctx.only[item]} or g.producers(item, kind)
  ctx.calls = (ctx.calls or 0) + 1
  if ctx.calls > CHOOSE_MAX then
    return {research = {}, blockers = {{code = "TOO_COMPLEX", what = item, text = "too many ways to make " .. item ..
      " to weigh them all (the recipes of the mods here loop into each other)"}}, size = 0}
  end
  m.stack[key] = true
  m.frames[#m.frames + 1] = {key = key, item = item, kind = kind, depth = depth, candidates = candidates, ci = 1, pump = pump}
end

-- Recipe `name` for `item` before its ingredients: {recipe, research, blockers, size, renamed} and the recipe, or nil when it can't
-- beat `best`.
local function weigh(ctx, name, item, best)
  local g = ctx.g
  local r = g.recipe(name)
  local o = {recipe = name, research = {}, research_seen = {}, blockers = {}, size = 1, renamed = name ~= item}
  local unlock = not g.enabled(name) and unlock_research(g, name)
  -- (What it surely costs, its own research: one already no better than the best is passed over before anything is merged.)
  local least = unlock and {blockers = unlock.blockers, research = unlock.research, renamed = o.renamed, size = 1}
    or {blockers = g.enabled(name) and {} or {false}, research = {}, renamed = o.renamed, size = 1}
  if best and not better(least, best) then return nil end
  if not g.enabled(name) then
    if unlock then
      merge(o, {research = unlock.research, blockers = unlock.blockers})
    else
      o.blockers[#o.blockers + 1] = {code = "RECIPE_LOCKED", what = name, text = "no research left unlocks the recipe " .. name}
    end
  end
  local ok, why = g.surface_ok(name)
  if not ok then o.blockers[#o.blockers + 1] = {code = "NO_VALID_SURFACE", what = name, text = name .. " can't be made here: " .. why} end
  local machine, unfit = g.machine(r.category, name)
  if not machine and unfit and unfit.why == "surface" then
    o.blockers[#o.blockers + 1] = {code = "NO_VALID_SURFACE", what = unfit.name, text = "no machine for " .. r.category ..
      " recipes works here: " .. unfit.name .. " can't, " .. tostring(unfit.text)}
  elseif not machine and unfit and unfit.why == "fuel" then
    o.blockers[#o.blockers + 1] = {code = "NO_FUEL", what = unfit.name, text = "no machine for " .. r.category ..
      " recipes can run here: nothing obtainable here fuels the " .. unfit.name}
  elseif not machine and unfit and unfit.why == "steam" then
    o.blockers[#o.blockers + 1] = {code = "UNKNOWN_CAPABILITY", what = unfit.name, text = "no machine for " .. r.category ..
      " recipes can be built into a goal yet: the " .. unfit.name .. " runs on steam piped to it (a boiler, water and pipes), which goals don't build"}
  elseif not machine and unfit then
    -- (Machines make the category, but none has a fluid box for each of the recipe's fluids.)
    o.blockers[#o.blockers + 1] = {code = "NO_FLUID_INPUT", what = name, text = "no machine for " .. r.category ..
      " recipes takes the fluids " .. name .. " uses (" .. unfit.name .. " has no fluid box for them)"}
  elseif not machine then
    o.blockers[#o.blockers + 1] = {code = "UNKNOWN_CAPABILITY", what = r.category, text = "no machine makes " .. r.category .. " recipes"}
  elseif machine.no_fuel then
    local nf = machine.no_fuel
    local why_fuel = nf.name .. " needs " .. (#nf.categories > 0 and table.concat(nf.categories, " or ") or "its") ..
      " fuel; none obtainable here yet"
    -- Fuel another planet has: the owner is asked for it (NEEDS_IMPORT, `fuel`: kept as an import whatever
    -- the item it fuels is, see imported), else it stays NO_FUEL.
    local fuel = g.fuel_import and g.fuel_import(nf)
    o.blockers[#o.blockers + 1] = fuel and {code = "NEEDS_IMPORT", what = fuel.item, item = fuel.item, planets = fuel.planets,
      fuel = nf.name, per_machine = fuel.per_machine, why = why_fuel, hint = fuel.hint, text = "needs " .. fuel.item}
      or {code = "NO_FUEL", what = nf.name, text = why_fuel .. (g.fuel_hint and g.fuel_hint(nf) or ""),
        plan = g.fuel_plan and g.fuel_plan(nf) or nil}
  elseif not machine.unlocked and machine.item then
    merge(o, unlock_item(ctx, machine.item))
  end
  -- (A recipe's score only grows as its ingredients are merged in: one already no better than the best is passed over before them. The
  -- same one is chosen, ties too; an item with hundreds of recipes - a big pack's crushing and matter recipes - isn't walked through for
  -- each.)
  if best and not better(o, best) then return nil end
  return o, r
end

-- An ingredient's result merged into the frame's candidate, which is dropped once it can't beat the best.
local function take(f, result)
  merge(f.o, result)
  if f.best and not better(f.o, f.best) then
    f.o, f.ci = nil, f.ci + 1
  else
    f.ii = f.ii + 1
  end
end

-- The frame's candidates are all weighed: its node's result, memoized, and the frame popped.
local function close(m, f)
  local ctx, item, key = m.ctx, f.item, f.key
  local fluid = f.kind == "fluid"
  local best = f.best
  -- (A tile of the fluid with no pump for it: that blocker, unless a recipe does better.)
  if f.pump and (not best or better(f.pump, best)) then best = f.pump end
  if not best then
    -- (A fluid a resource gives, with no well of it within reach of home: that is said, apart from a fluid nothing here makes.)
    local wells = fluid and ctx.g.wells and ctx.g.wells(item)
    best = wells and {research = {}, blockers = {{code = "NO_WELL", what = item, text = "no " .. wells .. " well within reach of home gives " .. item ..
        " (no recipe or " .. item .. " tiles do either)"}}, size = 0}
      or {research = {}, blockers = {{code = "NO_SOURCE", what = item, text = fluid and
      ("no recipe, resource or " .. item .. " tiles near home give " .. item) or ("no recipe or resource makes " .. item)}}, size = 0}
  end
  best.alternatives = #f.candidates > 1 and f.candidates or nil
  -- (Also after a cycle: whether an item is an import doesn't depend on the way it was reached. Never a fluid.)
  if not fluid then best = imported(ctx, item, f.depth, best) end
  m.stack[key] = nil
  -- (Meeting itself again is settled here: only what is further up still counts.)
  if best.cycle and best.cycle[key] then
    best = copies.shallow(best)
    best.cycle = copies.shallow(best.cycle)
    best.cycle[key] = nil
  end
  if not (best.cycle and next(best.cycle)) then
    best.cycle = nil
    ctx.memo[key] = best
  else
    ctx.cyclic[key] = best
  end
  m.frames[#m.frames] = nil
  return best
end

-- One step of the search: begin a candidate, take an ingredient, or end a node. `m.result` is set when the root's node ends.
local function step(m)
  local f = m.frames[#m.frames]
  if f.o then
    local i = f.r.ingredients[f.ii]
    if not i then
      f.best, f.o, f.ci = f.o, nil, f.ci + 1
    else
      local result = enter(m, i.name, f.depth + 1, i.type)
      if result then take(f, result) end
    end
  elseif f.ci <= #f.candidates then
    local o, r = weigh(m.ctx, f.candidates[f.ci], f.item, f.best)
    if o then f.o, f.r, f.ii = o, r, 1 else f.ci = f.ci + 1 end
  else
    local result = close(m, f)
    local parent = m.frames[#m.frames]
    if parent then take(parent, result) else m.result = result end
  end
end

-- The best way to get `item`, asked with nothing above it.
local function root(ctx, item, kind)
  local m = {ctx = ctx, frames = {}, stack = {}}
  m.result = enter(m, item, 0, kind)
  while not m.result do step(m) end
  return m.result
end

-- (The recursive search the machine replaced, kept for one commit to compare them.)
local function recursive(ctx, item, stack, depth, kind)
  local g = ctx.g
  local fluid = kind == "fluid"
  local key = fluid and ("fluid:" .. item) or item
  if ctx.memo[key] then return ctx.memo[key] end
  local held = ctx.cyclic[key]
  if held and not stack[key] then
    local all = true
    for k in pairs(held.cycle) do if not stack[k] then all = false; break end end
    if all then return held end
  end
  if not fluid and ctx.supplied[item] then return {supplied = true, research = {}, blockers = {}, size = 0} end
  local source = g.source(item, kind)
  if source then
    local o = {source = source, research = {}, blockers = {}, size = 0}
    ctx.memo[key] = o
    return o
  end
  local pump = fluid and pumped(ctx, item) or nil
  if pump and not pump.blockers[1] then
    ctx.memo[key] = pump
    return pump
  end
  if stack[key] then
    return {research = {}, blockers = {{code = "CYCLE", what = item, text = item .. " is needed to make itself"}}, size = 0, cycle = {[key] = true}}
  end
  if depth > MAX_DEPTH then
    return {research = {}, blockers = {{code = "TOO_DEEP", what = item, text = item .. " is too many steps away"}}, size = 0}
  end
  ctx.calls = (ctx.calls or 0) + 1
  if ctx.calls > CHOOSE_MAX then
    return {research = {}, blockers = {{code = "TOO_COMPLEX", what = item, text = "too many ways to make " .. item ..
      " to weigh them all (the recipes of the mods here loop into each other)"}}, size = 0}
  end
  stack[key] = true
  local best
  local candidates = ctx.only and ctx.only[item] and {ctx.only[item]} or g.producers(item, kind)
  for _, name in ipairs(candidates) do
    local r = g.recipe(name)
    local o = {recipe = name, research = {}, research_seen = {}, blockers = {}, size = 1, renamed = name ~= item}
    local unlock = not g.enabled(name) and unlock_research(g, name)
    -- (What it surely costs, its own research: one already no better than the best is passed over before anything is merged.)
    local least = unlock and {blockers = unlock.blockers, research = unlock.research, renamed = o.renamed, size = 1}
      or {blockers = g.enabled(name) and {} or {false}, research = {}, renamed = o.renamed, size = 1}
    if best and not better(least, best) then goto next_candidate end
    if not g.enabled(name) then
      if unlock then
        merge(o, {research = unlock.research, blockers = unlock.blockers})
      else
        o.blockers[#o.blockers + 1] = {code = "RECIPE_LOCKED", what = name, text = "no research left unlocks the recipe " .. name}
      end
    end
    local ok, why = g.surface_ok(name)
    if not ok then o.blockers[#o.blockers + 1] = {code = "NO_VALID_SURFACE", what = name, text = name .. " can't be made here: " .. why} end
    local machine, unfit = g.machine(r.category, name)
    if not machine and unfit and unfit.why == "surface" then
      o.blockers[#o.blockers + 1] = {code = "NO_VALID_SURFACE", what = unfit.name, text = "no machine for " .. r.category ..
        " recipes works here: " .. unfit.name .. " can't, " .. tostring(unfit.text)}
    elseif not machine and unfit and unfit.why == "fuel" then
      o.blockers[#o.blockers + 1] = {code = "NO_FUEL", what = unfit.name, text = "no machine for " .. r.category ..
        " recipes can run here: nothing obtainable here fuels the " .. unfit.name}
    elseif not machine and unfit and unfit.why == "steam" then
      o.blockers[#o.blockers + 1] = {code = "UNKNOWN_CAPABILITY", what = unfit.name, text = "no machine for " .. r.category ..
        " recipes can be built into a goal yet: the " .. unfit.name .. " runs on steam piped to it (a boiler, water and pipes), which goals don't build"}
    elseif not machine and unfit then
      -- (Machines make the category, but none has a fluid box for each of the recipe's fluids.)
      o.blockers[#o.blockers + 1] = {code = "NO_FLUID_INPUT", what = name, text = "no machine for " .. r.category ..
        " recipes takes the fluids " .. name .. " uses (" .. unfit.name .. " has no fluid box for them)"}
    elseif not machine then
      o.blockers[#o.blockers + 1] = {code = "UNKNOWN_CAPABILITY", what = r.category, text = "no machine makes " .. r.category .. " recipes"}
    elseif machine.no_fuel then
      local nf = machine.no_fuel
      local why = nf.name .. " needs " .. (#nf.categories > 0 and table.concat(nf.categories, " or ") or "its") ..
        " fuel; none obtainable here yet"
      -- Fuel another planet has: the owner is asked for it (NEEDS_IMPORT, `fuel`: kept as an import whatever
      -- the item it fuels is, see imported), else it stays NO_FUEL.
      local fuel = g.fuel_import and g.fuel_import(nf)
      o.blockers[#o.blockers + 1] = fuel and {code = "NEEDS_IMPORT", what = fuel.item, item = fuel.item, planets = fuel.planets,
        fuel = nf.name, per_machine = fuel.per_machine, why = why, hint = fuel.hint, text = "needs " .. fuel.item}
        or {code = "NO_FUEL", what = nf.name, text = why .. (g.fuel_hint and g.fuel_hint(nf) or ""),
          plan = g.fuel_plan and g.fuel_plan(nf) or nil}
    elseif not machine.unlocked and machine.item then
      merge(o, unlock_item(ctx, machine.item))
    end
    -- (A recipe's score only grows as its ingredients are merged in: one already no better than the best is passed over before them.
    -- The same one is chosen, ties too; an item with hundreds of recipes - a big pack's crushing and matter recipes - isn't walked through for each.)
    local passed = best and not better(o, best)
    for _, i in ipairs(passed and {} or r.ingredients) do
      merge(o, recursive(ctx, i.name, stack, depth + 1, i.type))
      if best and not better(o, best) then passed = true; break end
    end
    if not passed then best = o end
    ::next_candidate::
  end
  stack[key] = nil
  -- (A tile of the fluid with no pump for it: that blocker, unless a recipe does better.)
  if pump and (not best or better(pump, best)) then best = pump end
  if not best then
    -- (A fluid a resource gives, with no well of it within reach of home: that is said, apart from a fluid nothing here makes.)
    local wells = fluid and ctx.g.wells and ctx.g.wells(item)
    best = wells and {research = {}, blockers = {{code = "NO_WELL", what = item, text = "no " .. wells .. " well within reach of home gives " .. item ..
        " (no recipe or " .. item .. " tiles do either)"}}, size = 0}
      or {research = {}, blockers = {{code = "NO_SOURCE", what = item, text = fluid and
      ("no recipe, resource or " .. item .. " tiles near home give " .. item) or ("no recipe or resource makes " .. item)}}, size = 0}
  end
  best.alternatives = #candidates > 1 and candidates or nil
  -- (Also after a cycle: whether an item is an import doesn't depend on the way it was reached. Never a fluid.)
  if not fluid then best = imported(ctx, item, depth, best) end
  -- (Meeting itself again is settled here: only what is further up still counts.)
  if best.cycle and best.cycle[key] then
    best = copies.shallow(best)
    best.cycle = copies.shallow(best.cycle)
    best.cycle[key] = nil
  end
  if not (best.cycle and next(best.cycle)) then
    best.cycle = nil
    ctx.memo[key] = best
  else
    ctx.cyclic[key] = best
  end
  return best
end

local function recursive_root(ctx, item, kind) return recursive(ctx, item, {}, 0, kind) end

M.append_unique, M.unlock_research, M.unlock_item, M.root, M.recursive_root = append_unique, unlock_research, unlock_item, root, recursive_root

return M
