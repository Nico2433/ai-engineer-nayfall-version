-- The planner's search over a recipe graph: an item can be made by any of its recipes (OR); a recipe needs all of its ingredients, its
-- unlocking research, a machine and a surface it works on (AND). The graph is the loaded game's (game_graph) or a small made-up one for
-- tests (fixture_graph), so the search itself never touches the game.

local words = require("scripts.words.init")
local copies = require("scripts.core.copy")
local rank = require("scripts.production.goals_rank")
local sources = require("scripts.knowledge.sources")

local M = {}

local MAX_DEPTH = 12
-- How many items one plan may weigh at most. A pack of mods that recycle and crush everything into everything has cycles under nearly every item;
-- past this the plan stops with TOO_COMPLEX rather than hold the game (one plan once froze it for good).
local CHOOSE_MAX = 20000
-- A result blocked after the depth limit was met below it is weighed again when asked nearer the goal, this many steps at
-- most, and M.AGAIN times a plan: without both, a big pack's search was many times as long. Past them the first answer stands.
local NEAR_GOAL = 3
M.AGAIN = 32

local function append_unique(list, seen, items)
  for _, x in ipairs(items) do
    if not seen[x] then seen[x] = true; list[#list + 1] = x end
  end
end

-- The blocker for what technology `tech` unlocks while the game keeps that one shut (a mod opens it later).
local function not_open(what, tech)
  return {code = "NOT_OPEN", what = tech, text = what .. " is unlocked by " .. tech ..
    ", which isn't open yet: nothing can research it until the game (a mod) opens it"}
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
  local before = {}
  for i, pre in ipairs(t.prerequisites) do before[i] = tech_path(g, pre, stack) end
  -- (A search taken over ticks gives each an allowance, `g.work`: a big pack's tree takes tens of milliseconds to walk. A list is
  -- merged only once all below it are kept in g.paths, so a tick that goes on from them repeats none of it, and one merge a tick
  -- is always done.)
  if g.work and g.work.left <= 0 and g.work.done then error(sources.YIELD, 0) end
  for _, p in ipairs(before) do
    append_unique(list, seen, p.list)
    if g.work then g.work.left = g.work.left - #p.list - 1 end
    for _, b in ipairs(p.blockers) do
      local k = b.code .. ":" .. b.what
      if not listed[k] then listed[k] = true; blockers[#blockers + 1] = b end
    end
    cut = cut or p.cut
  end
  stack[name] = nil
  if g.work then g.work.left, g.work.done = g.work.left - 30, true end -- (looking it up costs too)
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
  if best then rank.far(best) end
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
  if not best then
    local later
    for _, name in ipairs(g.producers(item)) do later = later or g.shut and g.shut(name) end
    best = {research = {}, blockers = {later and not_open(item, later) or
      {code = "RECIPE_LOCKED", what = item, text = "no research left unlocks " .. item}}, size = 0}
  end
  cached = best
  g.item_unlocks[item] = cached
  return cached
end

-- (Through the module each time: a test compares against another rule.)
local function better(a, b) return rank.better(a, b) end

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
  rank.join(into, from)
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
  local there = planets and g.outside and g.outside(item)
  -- (It's here already, or keeps coming: taken as given, and weighed as brought, see goals_rank.)
  if there and (there.have > 0 or there.rate > 0) then
    return {supplied = true, outside = there, brought = 1, research = {}, blockers = {}, size = 0, leaves = {[item] = true}, leaf_n = 1}
  end
  if planets then
    planets = copies.shallow(planets) -- (as close's alternatives)
    return {source = {kind = "import", planets = planets, text = "brought by your owner (found on " .. table.concat(planets, ", ") .. ")"},
      research = {}, size = 0, import = planets, leaves = {[item] = true}, leaf_n = 1,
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
    rank.leaf(o, "fluid:" .. fluid)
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
-- every item is in a cycle. A blocked one that met the depth limit anywhere below, in a way taken or passed over (`cut`: how deep it
-- was asked), is weighed again nearer the goal (again), where there is more room. A fluid is never supplied, acquired as an item or imported: a fluid resource (crude oil) is mined, a tile of
-- it pumped, else it's made by a recipe.
--
-- The search is a machine (`m`: a frame a node being weighed, and the stack of their keys) that stops after any step. A step raises before
-- its first write to the machine or not at all.

local function key_of(item, kind) return kind == "fluid" and ("fluid:" .. item) or item end

-- Whether kept result `had`, asked for at `depth`, is to be weighed again; yes takes one of the plan's M.AGAIN.
local function again(ctx, had, depth)
  if not (had.cut and depth < had.cut and depth <= NEAR_GOAL and (ctx.calls or 0) < CHOOSE_MAX) then return false end
  local plan = ctx.allowance or ctx
  if (plan.again or 0) >= M.AGAIN then return false end
  plan.again = (plan.again or 0) + 1
  return true
end

-- Asks for a node: its result when it needs no weighing, else nil with a frame pushed for it.
local function enter(m, item, depth, kind)
  local ctx, g = m.ctx, m.ctx.g
  local fluid = kind == "fluid"
  local key = key_of(item, kind)
  local had = ctx.memo[key]
  if had then
    if not again(ctx, had, depth) then return had end
    ctx.memo[key] = nil -- (so that meeting it below is a cycle, as the first time)
  end
  local held = ctx.cyclic[key]
  if held and not m.stack[key] then
    local all = true
    for k in pairs(held.cycle) do if not m.stack[k] then all = false; break end end
    if all and not again(ctx, held, depth) then return held end
  end
  if not fluid and ctx.supplied[item] then return rank.leaf({supplied = true, research = {}, blockers = {}, size = 0}, item) end
  local source = g.source(item, kind)
  -- (Picked up by hand here: a source, but for the item asked for itself only when no enabled recipe runs without one.)
  local hand, made_by
  if source then
    local o = rank.leaf({source = source, research = {}, blockers = {}, size = 0}, key)
    o.hand = (source.kind == "chop" or source.kind == "gather" and not source.plant) and true or nil
    if o.hand and depth == 0 and not fluid then
      made_by = {}
      for _, name in ipairs(g.producers(item, kind)) do if g.enabled(name) then made_by[#made_by + 1] = name end end
      hand = made_by[1] and o
    end
    if not hand then
      ctx.memo[key] = o
      return o
    end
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
    return {research = {}, blockers = {{code = "TOO_DEEP", what = item, text = item .. " is too many steps away"}}, size = 0, cut = depth}
  end
  local candidates = ctx.only and ctx.only[item] and {ctx.only[item]} or hand and made_by or g.producers(item, kind)
  ctx.calls = (ctx.calls or 0) + 1
  if ctx.calls > CHOOSE_MAX then
    return {research = {}, blockers = {{code = "TOO_COMPLEX", what = item, text = "too many ways to make " .. item ..
      " to weigh them all (the recipes of the mods here loop into each other)"}}, size = 0}
  end
  m.stack[key] = true
  -- (The item's own recipe first: another name has to beat it, not only what is best by then.)
  local order = {}
  for _, name in ipairs(candidates) do table.insert(order, name == item and 1 or #order + 1, name) end
  -- (A copy: the frames and what comes of them may go into the save, the graph's own list is kept for the load.)
  m.frames[#m.frames + 1] = {key = key, item = item, kind = kind, depth = depth, candidates = copies.shallow(candidates), order = order, ci = 1,
    pump = pump, hand = hand}
end

-- Whether `o` beats the best of frame `f` so far, and the item's own recipe.
local function wins(f, o) return (not f.best or better(o, f.best)) and (not f.own or better(o, f.own)) end

-- Recipe `name` for frame `f`'s item before its ingredients: {recipe, research, blockers, size, renamed, plain}, or nil when it can't win.
local function weigh(ctx, name, f)
  local item = f.item
  local g = ctx.g
  local r = g.recipe(name)
  local o = {recipe = name, research = {}, research_seen = {}, blockers = {}, size = 1, renamed = name ~= item,
    plain = rank.plain(item, r.products)}
  local unlock = not g.enabled(name) and unlock_research(g, name)
  -- (What it surely costs, its own research: one already no better than the best is passed over before anything is merged.)
  local least = unlock and {blockers = unlock.blockers, research = unlock.research, far = unlock.far, far_at = unlock.far_at, renamed = o.renamed, size = 1}
    or {blockers = g.enabled(name) and {} or {false}, research = {}, renamed = o.renamed, size = 1}
  least.plain = o.plain
  if not wins(f, least) then return nil end
  if not g.enabled(name) then
    if unlock then
      merge(o, {research = unlock.research, blockers = unlock.blockers})
    else
      local later = g.shut and g.shut(name)
      o.blockers[#o.blockers + 1] = later and not_open("the recipe " .. name, later) or
        {code = "RECIPE_LOCKED", what = name, text = "no research left unlocks the recipe " .. name}
    end
  end
  local ok, why = g.surface_ok(name)
  if not ok then o.blockers[#o.blockers + 1] = {code = "NO_VALID_SURFACE", what = name, text = name .. " can't be made here: " .. words.say(why)} end
  local machine, unfit = g.machine(r.category, name)
  if not machine and unfit and unfit.why == "surface" then
    o.blockers[#o.blockers + 1] = {code = "NO_VALID_SURFACE", what = unfit.name, text = "no machine for " .. r.category ..
      " recipes works here: " .. unfit.name .. " can't, " .. tostring(unfit.text)}
  elseif not machine and unfit and unfit.why == "fuel" then
    o.blockers[#o.blockers + 1] = {code = "NO_FUEL", what = unfit.name, text = "no machine for " .. r.category ..
      " recipes can run here: nothing obtainable here fuels the " .. unfit.name}
  elseif not machine and unfit and unfit.why == "size" then
    o.blockers[#o.blockers + 1] = {code = "UNKNOWN_CAPABILITY", ours = true, what = unfit.name, text = "only the " .. unfit.name .. " makes " ..
      name .. ", and it is " .. unfit.size .. " where goals build machines up to 3x3: place one by hand, set its recipe to " .. name ..
      " and feed it"}
  elseif not machine and unfit and unfit.why == "piped" then
    local fluid = unfit.fluid or "a fluid"
    o.blockers[#o.blockers + 1] = {code = "UNKNOWN_CAPABILITY", ours = true, what = unfit.name, text = "the " .. unfit.name .. " that makes " .. name ..
      " runs on " .. fluid .. " piped to it, which goals don't build yet (" ..
      (unfit.from[1] and (fluid .. " comes from " .. table.concat(unfit.from, " or "))
        or unfit.later[1] and (fluid .. " would come from " .. table.concat(unfit.later, " or ") .. ", not researched yet")
        or ("nothing here gives " .. fluid)) .. ")" .. (unfit.short or "")}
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
      fuel = nf.name, per_machine = fuel.per_machine, why = why_fuel, text = "needs " .. fuel.item}
      or {code = "NO_FUEL", what = nf.name, text = why_fuel .. (g.fuel_hint and g.fuel_hint(nf) or ""),
        plan = g.fuel_plan and g.fuel_plan(nf) or nil}
  elseif not machine.unlocked and machine.item then
    merge(o, unlock_item(ctx, machine.item))
  end
  -- (A recipe's score only grows as its ingredients are merged in: one already no better than the best is passed over before them. The
  -- same one is chosen, ties too; an item with hundreds of recipes - a big pack's crushing and matter recipes - isn't walked through for
  -- each.)
  if not wins(f, o) then return nil end
  return o
end

-- The ingredient frame `f` is at, or nil past the last. (Asked of the graph: its facts are no part of the search, which is saved.)
local function ingredient(m, f) return m.ctx.g.recipe(f.o.recipe).ingredients[f.ii] end

-- An ingredient's result merged into the frame's candidate, which is dropped once it can't beat the best.
local function take(m, f, result)
  f.cut = f.cut or result.cut and true
  merge(f.o, result)
  -- (It needs something already being made further up, or what can only be had so: it goes round. See goals_rank.)
  if result.round or (f.o.cycle and next(f.o.cycle)) then f.o.round = true end
  if result.hand then f.o.hand = true end
  if f.hand and f.o.hand then
    f.why = f.why or {recipe = f.o.recipe, text = "it takes " .. ingredient(m, f).name .. ", which is only picked up by hand here"}
    f.o, f.ci = nil, f.ci + 1
  elseif not wins(f, f.o) then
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
  -- (Nor does one that goes round, which gives none, however little stands in its way: goals_rank.)
  if f.hand and (not best or best.round or best.blockers[1]) then
    local why = best and {recipe = best.recipe, text = best.blockers[1] and best.blockers[1].text or "it goes round"} or f.why
    best = copies.shallow(f.hand)
    best.tried = why
  elseif f.hand then
    -- (What the whole plan finds in the way, by-products and all, still sends it back to being picked up: goals_graph.)
    best = copies.shallow(best)
    best.instead = f.hand
  end
  if not best then
    -- (A fluid a resource gives, with no well of it within reach of home: that is said, apart from a fluid nothing here makes.)
    local wells = fluid and ctx.g.wells and ctx.g.wells(item)
    local seeded = not fluid and ctx.g.seeded and ctx.g.seeded(item)
    best = seeded and {research = {}, blockers = {{code = "CYCLE", what = item, text = item .. " is needed to make itself: recipe " ..
        seeded.name .. " takes " .. seeded.takes .. " and gives " .. seeded.gives .. ", so bring " .. seeded.takes .. " " .. item ..
        " to start it (a goal doesn't run such a recipe yet)"}}, size = 0}
      or wells and {research = {}, blockers = {{code = "NO_WELL", what = item, text = "no " .. wells .. " well within reach of home gives " .. item ..
        " (no recipe or " .. item .. " tiles do either)"}}, size = 0}
      or {research = {}, blockers = {{code = "NO_SOURCE", what = item, text = fluid and
      ("no recipe, resource or " .. item .. " tiles near home give " .. item) or (sources.launch_text(item) and (item .. ": " .. sources.launch_text(item)) or "no recipe or resource makes " .. item)}}, size = 0}
  end
  best.alternatives = not best.source and #f.candidates > 1 and f.candidates or nil
  -- (Also after a cycle: whether an item is an import doesn't depend on the way it was reached. Never a fluid.)
  if not fluid then best = imported(ctx, item, f.depth, best) end
  m.stack[key] = nil
  -- (Meeting itself again is settled here: only what is further up still counts.)
  if best.cycle and best.cycle[key] then
    best = copies.shallow(best)
    best.cycle = copies.shallow(best.cycle)
    best.cycle[key] = nil
  end
  if not (best.cycle and next(best.cycle)) then best.cycle = nil end
  best.cut = f.cut and best.blockers[1] and f.depth or nil
  ctx[best.cycle and "cyclic" or "memo"][key] = best
  m.frames[#m.frames] = nil
  return best
end

-- One step of the search: begin a candidate, take an ingredient, or end a node. `m.result` is set when the root's node ends.
local function step(m)
  local f = m.frames[#m.frames]
  if f.o then
    local i = ingredient(m, f)
    if not i then
      if not f.o.renamed then f.own = f.o end
      f.best, f.o, f.ci = f.o, nil, f.ci + 1
    else
      local result = enter(m, i.name, f.depth + 1, i.type)
      if result then take(m, f, result) end
    end
  elseif f.ci <= #f.order then
    local o = weigh(m.ctx, f.order[f.ci], f)
    if o then f.o, f.ii = o, 1 else f.ci = f.ci + 1 end
  else
    local result = close(m, f)
    local parent = m.frames[#m.frames]
    if parent then take(m, parent, result) else m.result = result end
  end
end

-- One step of a search its caller takes over several ticks (`m`: what `later` was given), plain data but for ctx.g, which the caller
-- sets for the call. `m.result` is there at its end. Raises sources.YIELD with `m` as it was.
M.advance = step

-- The best way to get `item`, asked with nothing above it. A graph searched over ticks (goals_planning) has `later`: it takes the search
-- and raises.
local function root(ctx, item, kind)
  local m = {ctx = ctx, frames = {}, stack = {}}
  m.result = enter(m, item, 0, kind)
  if not m.result and ctx.g.later then ctx.g.later(m) end
  while not m.result do step(m) end
  return m.result
end

M.append_unique, M.unlock_research, M.unlock_item, M.root = append_unique, unlock_research, unlock_item, root

return M
