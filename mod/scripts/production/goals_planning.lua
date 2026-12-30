-- A goal's plan looked for over ticks, before the goal is added: in a big pack of mods the search weighs thousands of recipes, most of a
-- second in one go. Who can ask again (keep-busy, a blocked goal planned again, a supply goal) asks M.planned until it is there; M.add then
-- finds every choice made (M.take_choices) and decides as it always does. A block's recipes (block_plan) are looked for by the same M.work_on.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).
local locate = require("scripts.core.where")
local sorted = require("scripts.core.sorted")
local search = require("scripts.production.goals_search")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")

local P = {}

-- A tick's allowance: a search step costs STEP of it and every name a research path takes in one, and one that has to look over
-- the map ends the tick.
local WORK, STEP = 800, 100
-- And how many new questions of what can be made here (reach.context's `asking`).
local ASKS = 100
-- How long a plan is looked for after it was last asked for, and kept once it is there: an engineer busy with a job asks only after it.
local KEEP_TICKS = 3600

function P.init(M, shared)
  local DEFAULT_RATE = shared.DEFAULT_RATE

  -- A search over ticks, plain data: what its graph read of the world (`pins`), what it found of the research (`paths`, `unlocked`,
  -- `item_unlocks`), the choices made (`choices`, M.resolve's) and the search under way (`machine`, goals_search's).
  function M.new_job(force, surface, center)
    return {force = force.name, surface = surface.index, center = {x = center.x, y = center.y}, pins = M.new_pins(),
      paths = {}, unlocked = {}, item_unlocks = {}, choices = {}}
  end

  -- A job's graph, kept while its table lives so the tools' caches in it are built once. It only answers from the job's pins, so a
  -- peer that loaded mid-way and builds it again gets the same answers and makes the same searches of the map.
  local graphs = setmetatable({}, {__mode = "k"})

  local function graph_of(job, any_size, dress)
    local g = graphs[job]
    if g then return g end
    g = M.game_graph(game.forces[job.force], game.surfaces[job.surface], job.center, job.at_hand, job.pins, any_size)
    g.paths, g.unlocked, g.item_unlocks, g.choices = job.paths, job.unlocked, job.item_unlocks, job.choices
    -- (A search M.resolve lacks: kept in the job and gone on with, instead of run to its end.)
    g.later = function(m)
      local c = m.ctx
      m.ctx = {memo = c.memo, cyclic = c.cyclic, supplied = c.supplied, only = c.only, allowance = c.allowance}
      job.machine = m
      error(sources.YIELD, 0)
    end
    if dress then dress(g) end
    graphs[job] = g
    return g
  end

  -- One tick of `job`: nil while it goes on, else what `finish(g)` gives (a first value that isn't nil). `finish` is begun again each
  -- time a search it lacked is done, so it must change nothing. `any_size`: game_graph's; `dress(g)`: what else the graph is asked.
  function M.work_on(job, finish, any_size, dress)
    sources.pinned = job.pins
    local ok, a, b, c = pcall(function()
      local g = graph_of(job, any_size, dress)
      -- (The first building is that tick's work. Told by the job, never by the cache: a peer that joined later builds its own
      -- and goes on in the same tick, as the others do.)
      if not job.built then job.built = true return nil end
      g.work, sources.cold_budget, sources.asks = {left = WORK}, {left = 1}, {left = ASKS}
      local m = job.machine
      if not m then
        local out = {pcall(finish, g)}
        if out[1] then return out[2], out[3], out[4] end
        if out[2] ~= sources.YIELD then error(out[2], 0) end
        return nil
      end
      m.ctx.g = g
      while g.work.left > 0 do
        g.work.left = g.work.left - STEP
        local fine, err = pcall(search.advance, m)
        if not fine then
          if err == sources.YIELD then break end
          error(err, 0)
        end
        if m.result then job.machine = nil break end
      end
      return nil
    end)
    if job.machine then job.machine.ctx.g = nil end
    sources.cold_budget, sources.asks, sources.pinned = nil, nil, nil
    if not ok then error(a, 0) end
    return a, b, c
  end

  local function key_of(rec, item, recipe)
    local e, home = rec.entity, locate.home(rec)
    return table.concat({item, recipe or "", e.surface.index, e.force.name, math.floor(home.x), math.floor(home.y)}, "|")
  end

  -- A plan is kept per item and rate: which parts other goals can spare depends on the rate, and two askers at two rates
  -- threw each other's answer away for as long as both asked. The second value is the key a new one gets.
  local function job_of(rec, item, recipe, rate)
    local key = key_of(rec, item, recipe)
    for _, job in ipairs((storage.goal_plans or {})[rec.id] or {}) do
      if job.key == key and job.rate == rate then return job end
    end
    return nil, key
  end

  -- The finished plan M.add uses: its own rate's, else any of the item's (the choices hold at any rate).
  local function done_of(rec, item, recipe, rate)
    local own = job_of(rec, item, recipe, rate)
    if own and own.done then return own end
    local key = key_of(rec, item, recipe)
    for _, job in ipairs((storage.goal_plans or {})[rec.id] or {}) do
      if job.key == key and job.done then return job end
    end
  end

  -- Whether the plan of a goal for `item` is there for M.add to use; when it isn't, it is looked for from now on (M.plan_step).
  function M.planned(rec, item, rate, recipe)
    rate = rate or DEFAULT_RATE
    local job, key = job_of(rec, item, recipe, rate)
    if not job then
      local e, home = rec.entity, locate.home(rec)
      job = M.new_job(e.force, e.surface, home)
      job.key, job.item, job.recipe, job.rate, job.at_hand = key, item, recipe, rate, M.fuel_at_hand(e, home)
      storage.goal_plans = storage.goal_plans or {}
      storage.goal_plans[rec.id] = storage.goal_plans[rec.id] or {}
      table.insert(storage.goal_plans[rec.id], job)
    end
    job.asked = game.tick
    return job.done ~= nil
  end

  -- M.add's graph `g` gets the choices of a plan that is there; what it was planned with as supplied, or nil. Once: whoever plans the
  -- item again asks the world again.
  function M.take_choices(rec, g, item, recipe, rate)
    local job = done_of(rec, item, recipe, rate or DEFAULT_RATE)
    if not job then return nil end
    local list = storage.goal_plans[rec.id]
    for i = #list, 1, -1 do if list[i] == job then table.remove(list, i) end end
    g.choices, g.paths, g.unlocked, g.item_unlocks = job.choices, job.paths, job.unlocked, job.item_unlocks
    g.rctx.memo, g.makes.memo = job.pins.reach, job.pins.made
    return job.supplied
  end

  -- What M.add asks of the graph for a new goal, once: every choice it will need, then the parts of its cells, what of it only comes out
  -- of a recycler and what its burners are fed (`job.asks`), each in ticks of their own.
  local function finish(rec, job, g)
    job.supplied = job.supplied or M.supplied_here(g, job.item ~= "mall" and job.item or nil)
    if job.item == "mall" then
      if not job.mall_planned then
        M.mall_plan(rec, g, job.supplied)
        job.mall_planned = true
        return nil
      end
      M.cell_kit(rec.entity.force, true, g.rctx, nil, function(name) return M.outside.have(rec, name) > 0 end)
      return true
    end
    local asks = job.asks
    if asks and not asks.at then
      -- (Whether each can be had here is asked of the same graph.)
      M.cell_kit(rec.entity.force, asks.electric, g.rctx, nil, function(name) return M.outside.have(rec, name) > 0 end)
      asks.at = 1
      return nil
    elseif asks then
      while asks.items[asks.at] do
        local name = asks.items[asks.at]
        if prototypes.item[name] and reach.recycle_for(g.makes, name) then break end
        asks.at = asks.at + 1
      end
      asks.items = {} -- (one there is is the answer: the rest aren't asked)
      -- (Also of the burners the graph asked M.outside about: answers reach.fuel_for keeps a while for everybody.)
      local force, surface = rec.entity.force, g.rctx.surface
      local ctx = reach.context(force, surface, job.center, {memo = asks.memo, asking = asks.asking})
      for _, names in ipairs({asks.burners, sorted.keys(job.pins.brought_fuel or {})}) do
        for _, name in ipairs(names) do reach.fuel_for(prototypes.entity[name], surface, force, job.center, ctx) end
      end
      return true
    end
    local farmed = M.farmed_items(rec)
    local function resolve(supplied) return M.resolve(g, job.item, job.rate, {recipe = job.recipe, supplied = supplied, farmed = farmed}) end
    local p = M.with_given(rec, job.item, resolve(job.supplied), job.supplied, resolve)
    asks = {items = p.blockers[1] and M.recycler_asks(p, job.item) or {job.item}, electric = false, burners = {}, memo = {}, asking = {}}
    for _, entry in ipairs(p.recipes) do
      asks.electric = asks.electric or entry.machine and shared.electric(entry.machine) or false
      local proto = entry.machine and prototypes.entity[entry.machine]
      if proto and proto.burner_prototype then asks.burners[#asks.burners + 1] = entry.machine end
    end
    job.asks = asks
    return nil
  end

  -- What is outside this surface's own (outside.lua), as the job first read it.
  local function pinned_outside(rec, job)
    return function(g)
      M.outside.on_graph(rec, g)
      g.far_note = nil -- (words for a refusal: M.add's)
      local look, fuel = g.outside, g.brought_fuel
      local seen, fuels = job.pins.outside or {}, job.pins.brought_fuel or {}
      job.pins.outside, job.pins.brought_fuel = seen, fuels
      g.outside = function(item)
        if not seen[item] then seen[item] = look(item) end
        return seen[item]
      end
      g.brought_fuel = function(proto)
        if fuels[proto.name] == nil then fuels[proto.name] = fuel(proto) or false end
        return fuels[proto.name] or nil
      end
    end
  end

  -- The plan of engineer `rec` that is looked for now, or nil; those nobody asks for any more are dropped.
  function M.plan_wanted(rec)
    local list = (storage.goal_plans or {})[rec.id]
    if not list then return nil end
    for i = #list, 1, -1 do
      if game.tick - (list[i].done or list[i].asked) > KEEP_TICKS then table.remove(list, i) end
    end
    if not list[1] then storage.goal_plans[rec.id] = nil return nil end
    for _, job in ipairs(list) do
      if not job.done and game.surfaces[job.surface] and game.forces[job.force] then return job end
    end
  end

  -- What is looked for or there for `rec` is of no use any more: the world changed.
  function M.drop_plans(rec)
    if storage.goal_plans then storage.goal_plans[rec.id] = nil end
  end

  -- One tick's share of it (autopilot.step_searches).
  function M.plan_step(rec, job)
    local ok, done = pcall(M.work_on, job, function(g) return finish(rec, job, g) end, nil, M.outside and pinned_outside(rec, job))
    -- (What raised is said by M.add, which meets it again.)
    if not ok or done then job.done = game.tick end
  end
end

return P
