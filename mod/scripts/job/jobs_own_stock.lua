-- Job part, own stock: what the engineer's own machines and chests hold (own_sources cache, collect job kind).
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local smelter = require("scripts.core.smelter")
local geometry = require("scripts.core.geometry")
local ledger = require("scripts.knowledge.goals_ledger")
local base_supply = require("scripts.job.base_supply")
local memory = require("scripts.crew.memory")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_policy = require("scripts.job.jobs_policy")
local short_note = jobs_policy.short_note
local jobs_machines = require("scripts.job.jobs_machines")
local WAIT_TICKS, fed_by_drill, keep_waiting, making, takeable = jobs_machines.WAIT_TICKS, jobs_machines.fed_by_drill, jobs_machines.keep_waiting, jobs_machines.making, jobs_machines.takeable
local short_input = jobs_machines.short_input
local jobs_supply = require("scripts.job.jobs_supply")
local by_type = require("scripts.core.built")
local feeders = require("scripts.core.feeders")
local choice = require("scripts.knowledge.supply_choice")
local marks = require("scripts.crew.marks")
local chest_spare = require("scripts.job.chest_spare")
local how_near = require("scripts.knowledge.calm")
local enemies = require("scripts.core.enemies")
local SUPPLY_RADIUS, owned, supply_done, supply_errand, supply_report = jobs_supply.SUPPLY_RADIUS, jobs_supply.owned, jobs_supply.supply_done, jobs_supply.supply_errand, jobs_supply.supply_report

local P = {}

local OWN_TYPES = {furnace = true, ["assembling-machine"] = true, container = true, ["logistic-container"] = true}

-- Whether `m` is still one of the engineer's own sources: its own building (no chest a player marked for another engineer), valid, of its
-- force and surface, not a belt line's fuel chest nor one that asks the robots for things, and (but for chests: goals' output chests are the
-- engineer's own storage) outside goals' areas. `res`: base_supply.reservations.
local function own_ok(rec, m, res)
  local e = rec.entity
  return m.valid and owned(rec, m) and not jobs_supply.siblings(rec, m) and not base_supply.refused(rec, m) and OWN_TYPES[m.type] and m.force == e.force and m.surface == e.surface
    and not ledger.fuel_chest(m) and not containers.hands_off(m) and not containers.asks(m) and (containers.is_chest(m.type) or not base_supply.reserved(m, res))
end

-- The engineer's own sources near it (rec.built within SUPPLY_RADIUS that own_ok): one pass
-- over rec.built, kept in rec.own_view for OWN_TTL ticks while it stays where it is, so a decision reads a
-- short list. Each is checked again when it's reached. Made again once something was built: "nothing here" of a list older than
-- the chest rests the kit.
local OWN_TTL = 30

local function own_sources(rec)
  local e = rec.entity
  local pos = e.position
  local v = rec.own_view
  local index, added = by_type.stamp(rec)
  if v and game.tick - v.tick < OWN_TTL and v.x == pos.x and v.y == pos.y and v.index == index and v.added == added then
    for i = #v.list, 1, -1 do if not v.list[i].valid then table.remove(v.list, i) end end
    return v.list
  end
  local res = base_supply.reservations(e.surface)
  local list = {}
  -- (Where each own building stands and whether it's a source kind, read once: they don't move, so the far
  -- ones cost arithmetic only. rec.built_info follows rec.built.)
  local info = rec.built_info or {}
  rec.built_info = info
  for unit in pairs(info) do
    if not by_type.own(rec, unit) then info[unit] = nil end
  end
  local r2 = SUPPLY_RADIUS * SUPPLY_RADIUS
  local sources = {}
  for t in pairs(OWN_TYPES) do -- (into a set: the order is no decision)
    for unit, m in pairs(by_type.of(rec, t)) do sources[unit] = m end
  end
  for unit, m in pairs(sources) do -- (the list is sorted below)
    local i = info[unit]
    if not i and m.valid then
      local p = m.position
      i = {x = p.x, y = p.y, src = OWN_TYPES[m.type] or false}
      info[unit] = i
    end
    if i and i.src and (i.x - pos.x) ^ 2 + (i.y - pos.y) ^ 2 <= r2 and m.valid and own_ok(rec, m, res) then
      list[#list + 1] = m
    end
  end
  -- Chests the owner gave the engineer to build from or store in count as its own (memory.lua).
  local have = {}
  for _, m in ipairs(list) do have[m.unit_number] = true end
  for _, role in ipairs({"build", "storage"}) do
    for _, m in ipairs(memory.chests(rec, role)) do
      if not have[m.unit_number] and util.distance(m.position, pos) <= SUPPLY_RADIUS then list[#list + 1] = m end
    end
  end
  table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
  rec.own_view = {tick = game.tick, x = pos.x, y = pos.y, list = list, index = index, added = added}
  return list
end

-- What is kept with the own view for its 30 ticks, dropped when a take since made it old (storage.own_rev).
local function kept_view(rec)
  own_sources(rec)
  local view = rec.own_view
  if view.rev ~= (storage.own_rev or 0) then view.rev, view.items, view.ready = storage.own_rev or 0, {}, {} end
  return view
end

-- How many tiles farther off one of its own buildings counts than it is: choice.ARM_LAG for a machine that an arm empties, unless a point of
-- the request is on it. `held`: taken to be emptied without asking.
local function arm_lag(rec, m, held)
  if containers.is_chest(m.type) or not (held or feeders.emptied(m)) or marks.names(rec, m) then return 0 end
  return choice.ARM_LAG
end

-- What the engineer's own buildings hold of `item` ready to take now, within SUPPLY_RADIUS.
local function own_ready(rec, item, exclude)
  local view = kept_view(rec)
  local key = item .. "|" .. tostring(exclude)
  local n = view.ready[key]
  if n then return n end
  n = 0
  for _, m in ipairs(view.list) do
    if m.valid and m.unit_number ~= exclude and not base_supply.kit(rec, m) then n = n + takeable(m, item) end
  end
  view.ready[key] = n
  return n
end

-- What can be had of an item past what's held: its own buildings, the chests given to it and the force's production (each once: the
-- shared sum leaves the others out), memoized for one decision; `stock(name, used)` counts `used` of it as spoken for (several items
-- planned at once share it). `given_only`: of the chests given to it alone.
local function stocked(rec, exclude, given_only, no_kit)
  local known, given = {}, {}
  if not given_only then
    for _, m in ipairs(own_sources(rec)) do
      if m.valid and not base_supply.kit(rec, m) then known[m.unit_number] = true end
    end
  end
  for _, list in ipairs({M.given_chests(rec, nil, exclude), M.given_machines(rec, nil, exclude)}) do
    for _, c in ipairs(list) do
      if not known[c.unit_number] then given[#given + 1], known[c.unit_number] = c, true end
    end
  end
  -- (A lookup, not stored: own and given buildings and the excluded unit.)
  local skip = setmetatable({}, {__index = function(_, unit) return unit == exclude or by_type.own(rec, unit) or known[unit] == true end})
  local memo = {}
  return function(name, used)
    local n = memo[name]
    if n == nil then
      n = given_only and 0 or own_ready(rec, name, exclude) + base_supply.available(rec, name, "normal", skip)
      for _, c in ipairs(given) do
        if c.valid and not (no_kit and base_supply.kit(rec, c)) then n = n + takeable(c, name) end
      end
    end
    if used then n = n - used end
    memo[name] = n
    return n
  end
end


-- Advances collecting from job.collect until the engineer holds `target` (default job.count); true once
-- done. With several machines making it (an order's three drill-fed furnaces), it goes round them: at each
-- it waits only for that machine's share of what's still needed, takes what's ready, and comes back next
-- round to those still making it, so they all work for the order at once (for at most WAIT_TICKS in all).
-- `job.no_wait`: only what's ready. `job.gave_at`: when one of them last finished or gave some; none for DRY_TICKS and it goes round no more
-- (a drill with nothing to burn, a machine without power), so that the order gets the rest another way or says what it lacks.
local DRY_TICKS = 5 * 60 * 60
local function collected(rec, job, target)
  local e = rec.entity
  target = target or job.count
  job.collect_since, job.gave_at = job.collect_since or game.tick, job.gave_at or game.tick
  while job.collect do
    local need = target - e.get_item_count(job.item)
    if need <= 0 then break end
    if #job.collect == 0 then
      if not (job.again and #job.again > 0 and game.tick - job.collect_since < WAIT_TICKS and game.tick - job.gave_at < DRY_TICKS) then break end
      job.collect, job.again = job.again, nil
    end
    local m = job.collect[1]
    -- (Checked while walking only for standing there still; once there fully, before each look at what it makes: base_supply.may_take.)
    local fine = m.valid and m.force == e.force and m.surface == e.surface
    if fine then
      if not approach(rec, job, m.position, e.reach_distance - 0.5) then return false end
      fine = base_supply.may_take(rec, m)
    end
    if fine then
      local share = math.ceil(need / (#job.collect + (job.again and #job.again or 0)))
      -- (Arming's wait ends with enemies near, a job or a queued order behind it, or at the tick its list was planned to; it is said once: kind_steps.)
      if job.watch and not job.no_wait then
        job.no_wait = game.tick >= job.watch or rec.job.then_job ~= nil or M.queued(rec) or how_near.at(e, "chase", enemies.ROAMING_TYPES)
      end
      -- (The power gone altogether: arming doesn't stand there for it, nor come back.)
      local dead = job.watch and smelter.pace(m) <= 0
      if not job.no_wait and not dead and keep_waiting(rec, job, m, job.item, share) then
        if job.watch and not job.says then -- (the steps job says it: an engine doesn't tell)
          job.says = true
          job.describe = "waiting at the " .. m.name .. " at " .. geometry.short_text(m.position) .. " for " .. need .. " " .. job.item
        end
        return false
      end
      local ready = takeable(m, job.item)
      if job.keeps and containers.is_chest(m.type) then ready = math.min(ready, chest_spare.counter(rec)(m, job.item, true, true)) end
      local got = base_supply.take_out(rec, m, job.item, math.min(need, ready))
      job.collected = (job.collected or 0) + got
      if got > 0 then
        job.gave_at = game.tick
        chest_spare.emptied(job.emptied, m, job.item)
      end
      local short = target > e.get_item_count(job.item)
      -- (What a furnace is short of says more than its status, as in kind_take.)
      local lacks = short and short_input(m, job.item)
      local cause = short and not lacks and smelter.cause(m)
      if job.no_recipe then job.stopped = job.no_recipe
      elseif lacks or cause then job.stopped = "the " .. m.name .. " at " .. geometry.short_text(m.position) .. (lacks and (": " .. lacks) or (" " .. cause)) end
      if not job.no_wait and not dead and not job.no_recipe and target > e.get_item_count(job.item) and (making(m, job.item) or fed_by_drill(m, job.item)) then
        job.again = job.again or {}
        job.again[#job.again + 1] = m
      end
    end
    table.remove(job.collect, 1)
    job.walk, job.wait_from, job.finished, job.progress_at = nil, nil, nil, nil
  end
  job.collect, job.again, job.gave_at = nil, nil, nil
  return true
end

-- Collecting `count` of `item`, inside a steps job (give's or insert's making, for more than is hand-mined): from the engineer's own
-- buildings and the chests given to it (waiting there for what is still being made only with `wait`), then by an errand to the force's
-- production, staying for up to `comes` ticks for what its machines are making; `exclude` is never taken from.
local kind_collect = {
  start = function(rec, args)
    local held = rec.entity.get_item_count(args.quality and {name = args.item, quality = args.quality} or args.item)
    -- (`from`: a source supply.lua chose, that one and no other: what it doesn't bring, kind_steps asks for again.)
    local list = args.from and {} or M.machines_with(rec, args.item, args.exclude, args.count, args.watch ~= nil)
    -- (`no_kit`: an order that isn't the owner's. `watch`: at a machine and nowhere else: what chests give of it is planned by its row, and what
    -- they keep stays.)
    for i = (args.no_kit or args.watch) and #list or 0, 1, -1 do
      if base_supply.kit(rec, list[i]) or args.watch and (containers.is_chest(list[i].type) or feeders.emptied(list[i])) then table.remove(list, i) end
    end
    return {item = args.item, quality = args.quality, watch = args.watch, count = held + args.count, wanted = args.count, held = held, exclude = args.exclude,
      collect = #list > 0 and list or nil, no_wait = not args.wait, comes = args.comes, own_limit = args.comes and true or nil,
      supply = args.from and supply_errand(rec, args.item, held + args.count, {exclude = args.exclude, from = args.from, one = true, quality = args.quality})
        or args.watch and supply_errand(rec, args.item, held + args.count, {one = true}) or nil,
      describe = "collecting " .. args.count .. " " .. args.item .. " from the base"}
  end,
  tick = function(rec, job)
    if job.collect and not collected(rec, job) then return nil end
    job.supply = job.supply or supply_errand(rec, job.item, job.count, {exclude = job.exclude, wait = job.comes})
    if not supply_done(rec, job, job.supply) then return nil end
    local out = supply_report(job.supply)
    -- (A job begun before the two ways of collecting became one didn't keep what was held.)
    out.collected = math.max(0, rec.entity.get_item_count(job.quality and {name = job.item, quality = job.quality} or job.item) - (job.held or job.count - job.wanted))
    out.item, out.from_base, out.taken = job.item, out.taken, nil
    out.stopped = job.watch and job.stopped or nil -- (why arming's wait brought less: its short line says it)
    out.note = short_note(out.collected, job.wanted, job.item, job.stopped or "that's all the base had")
    return out
  end,
}

P.collected = collected
P.kept_view = kept_view
P.arm_lag = arm_lag
P.own_ok, P.own_sources = own_ok, own_sources -- (job/supply.lua's tier 1)
P.stocked = stocked
P.kind_collect = kind_collect

return P
