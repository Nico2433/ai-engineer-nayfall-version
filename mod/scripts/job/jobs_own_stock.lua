-- Job part, own stock: what the engineer's own machines and chests hold (own_sources cache, collect job kind).
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local smelter = require("scripts.core.smelter")
local geometry = require("scripts.core.geometry")
local ledger = require("scripts.production.goals_ledger")
local base_supply = require("scripts.production.base_supply")
local memory = require("scripts.crew.memory")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_policy = require("scripts.job.jobs_policy")
local short_note = jobs_policy.short_note
local jobs_machines = require("scripts.job.jobs_machines")
local WAIT_TICKS, fed_by_drill, keep_waiting, making, take_out, takeable = jobs_machines.WAIT_TICKS, jobs_machines.fed_by_drill, jobs_machines.keep_waiting, jobs_machines.making, jobs_machines.take_out, jobs_machines.takeable
local short_input = jobs_machines.short_input
local jobs_supply = require("scripts.job.jobs_supply")
local by_type = require("scripts.core.built")
local SUPPLY_RADIUS, SUPPLY_SCAN_TICKS, owned, siblings, supply_done, supply_errand, supply_report = jobs_supply.SUPPLY_RADIUS, jobs_supply.SUPPLY_SCAN_TICKS, jobs_supply.owned, jobs_supply.siblings, jobs_supply.supply_done, jobs_supply.supply_errand, jobs_supply.supply_report

local P = {}

-- The engineer's force's furnaces and assemblers nearby with `item` ready or being made, chests holding
-- it (the crash site's wreck had 8 magazines), and furnaces and chests a drill feeds it to, nearest first,
-- so "give me 10 plates" collects them like a player would instead of handing over what's in hand.
-- With base_supply's setting on, only the engineer's own (`rec.built`; a machine in a goal's area isn't),
-- the "own" tier: the rest of the force's are taken from by errands, never waited on. `exclude`: a unit
-- number left out (an insert's destination).
local OWN_TYPE_LIST = {"furnace", "assembling-machine", "container", "logistic-container"}
local OWN_TYPES = {}
for _, t in ipairs(OWN_TYPE_LIST) do OWN_TYPES[t] = true end

-- (base_supply on) Whether `m` is still one of the engineer's own sources: its own building, valid, of its
-- force and surface, not a belt line's fuel chest, and (but for chests: goals' output chests are the
-- engineer's own storage) outside goals' areas. `res`: base_supply.reservations.
local function own_ok(rec, m, res)
  local e = rec.entity
  return m.valid and owned(rec, m) and OWN_TYPES[m.type] and m.force == e.force and m.surface == e.surface
    and not ledger.fuel_chest(m) and (containers.is_chest(m.type) or not base_supply.reserved(m, res))
end

-- (base_supply on) The engineer's own sources near it (rec.built within SUPPLY_RADIUS that own_ok): one pass
-- over rec.built, kept in rec.own_view for OWN_TTL ticks while it stays where it is, so a decision reads a
-- short list. Each is checked again when it's reached.
local OWN_TTL = 30

local function own_sources(rec)
  local e = rec.entity
  local pos = e.position
  local v = rec.own_view
  if v and game.tick - v.tick < OWN_TTL and v.x == pos.x and v.y == pos.y then
    for i = #v.list, 1, -1 do if not v.list[i].valid then table.remove(v.list, i) end end
    return v.list
  end
  local res = base_supply.reservations(e.surface)
  local list = {}
  -- (Where each own building stands and whether it's a source kind, read once: they don't move, so the far
  -- ones cost arithmetic only. rec.built_info follows rec.built.)
  local info, built = rec.built_info or {}, rec.built or {}
  rec.built_info = info
  for unit in pairs(info) do
    if not built[unit] then info[unit] = nil end
  end
  local r2 = SUPPLY_RADIUS * SUPPLY_RADIUS
  local sources = {}
  for t in pairs(OWN_TYPES) do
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
  rec.own_view = {tick = game.tick, x = pos.x, y = pos.y, list = list}
  return list
end

local function machines_with(rec, item, radius, exclude)
  local e = rec.entity
  local found = {}
  radius = radius or SUPPLY_RADIUS
  if base_supply.on() then
    local pos = e.position
    own_sources(rec)
    -- (The answer per item is kept with the own view, for its 30 ticks: `making` and `fed_by_drill` look at
    -- recipes and drills, which a few hundred own buildings make costly to ask every decision. Each source is
    -- checked again when it's reached.)
    local view = rec.own_view
    view.items = view.items or {}
    local key = item .. "|" .. tostring(exclude) .. "|" .. radius
    -- (A withdrawal since drops what was kept: storage.own_rev.)
    if view.rev ~= (storage.own_rev or 0) then view.rev, view.items, view.ready = storage.own_rev or 0, {}, {} end
    local kept = view.items[key]
    if kept then
      -- (A copy: callers take entries off the list they get.)
      local list = {}
      for _, m in ipairs(kept) do if m.valid then list[#list + 1] = m end end
      return list
    end
    for _, m in ipairs(view.list) do
      if m.valid and m.unit_number ~= exclude and util.distance(m.position, pos) <= radius and memory.role_of(rec, m) ~= "kit"
        and (takeable(m, item) > 0 or making(m, item) or fed_by_drill(m, item)) then
        found[#found + 1] = m
      end
    end
    table.sort(found, function(a, b)
      local da, db = util.distance(a.position, pos), util.distance(b.position, pos)
      if da ~= db then return da < db end
      return a.unit_number < b.unit_number
    end)
    local out = {table.unpack(found, 1, math.min(#found, 5))}
    view.items[key] = {table.unpack(out)}
    return out
  end
  for _, m in ipairs(e.surface.find_entities_filtered{position = e.position, radius = radius, force = e.force,
      type = OWN_TYPE_LIST}) do
    -- (Never a belt line's fuel chest: it's the line's.)
    if (takeable(m, item) > 0 or making(m, item) or fed_by_drill(m, item)) and not ledger.fuel_chest(m)
      and not siblings(rec, m) and not (exclude and m.unit_number == exclude) and memory.role_of(rec, m) ~= "kit" then
      found[#found + 1] = m
    end
  end
  table.sort(found, function(a, b) return util.distance(a.position, e.position) < util.distance(b.position, e.position) end)
  return {table.unpack(found, 1, math.min(#found, 5))}
end

-- (base_supply on) What the engineer's own buildings hold of `item` ready to take now, within SUPPLY_RADIUS.
local function own_ready(rec, item, exclude)
  local list = own_sources(rec)
  local view = rec.own_view
  if view.rev ~= (storage.own_rev or 0) then view.rev, view.items, view.ready = storage.own_rev or 0, {}, {} end
  view.ready = view.ready or {}
  local key = item .. "|" .. tostring(exclude)
  local n = view.ready[key]
  if n then return n end
  n = 0
  for _, m in ipairs(list) do
    if m.valid and m.unit_number ~= exclude then n = n + takeable(m, item) end
  end
  view.ready[key] = n
  return n
end

-- (base_supply on) What can be had of an item past what's held: the own tier and the force's production
-- (never counting an own building twice: the shared sum leaves rec.built out), memoized for one decision;
-- `stock(name, used)` counts `used` of it as spoken for (several items planned at once share it). Nil with
-- the setting off.
local function stocked(rec, exclude)
  if not base_supply.on() then return nil end
  local built = rec.built or {}
  -- (A lookup, not stored: own buildings and the excluded unit.)
  local given = {}
  for _, role in ipairs({"build", "storage"}) do
    for _, m in ipairs(memory.chests(rec, role)) do given[m.unit_number] = true end
  end
  local skip = setmetatable({}, {__index = function(_, unit) return unit == exclude or built[unit] ~= nil or given[unit] == true end})
  local memo = {}
  return function(name, used)
    local n = memo[name]
    if n == nil then
      n = own_ready(rec, name, exclude) + base_supply.available(rec, name, "normal", skip)
    end
    if used then n = n - used end
    memo[name] = n
    return n
  end
end

-- Whether a wait for the look at the base is over, THE one test: using the base off, the force's production around the
-- engineer looked through lately, or SUPPLY_SCAN_TICKS gone since the first ask (`since`).
local function base_ready(rec, since)
  if not base_supply.on() then return true end
  return base_supply.ready(rec) or game.tick - since > SUPPLY_SCAN_TICKS
end

-- Advances collecting from job.collect until the engineer holds `target` (default job.count); true once
-- done. With several machines making it (an order's three drill-fed furnaces), it goes round them: at each
-- it waits only for that machine's share of what's still needed, takes what's ready, and comes back next
-- round to those still making it, so they all work for the order at once (for at most WAIT_TICKS in all).
-- `job.no_wait`: only what's ready. With using the base switched on meanwhile, only the engineer's own
-- buildings are still collected from (the rest is the force's, taken by errands).
local function collected(rec, job, target)
  local e = rec.entity
  target = target or job.count
  job.collect_since = job.collect_since or game.tick
  while job.collect do
    local need = target - e.get_item_count(job.item)
    if need <= 0 then break end
    if #job.collect == 0 then
      if not (job.again and #job.again > 0 and game.tick - job.collect_since < WAIT_TICKS) then break end
      job.collect, job.again = job.again, nil
    end
    local m = job.collect[1]
    -- (With using the base on, an own source is checked while walking only for being valid, the engineer's own,
    -- of its force and surface; and once there, right before taking, fully: not a fuel chest, not reserved,
    -- reservations read fresh.)
    local on = base_supply.on()
    local pointed = job.allowed and m.valid and m.unit_number and job.allowed[m.unit_number]
    local fine = m.valid and (pointed or not siblings(rec, m)) and (not on or pointed or (owned(rec, m) and m.force == e.force and m.surface == e.surface))
    if fine then
      if not approach(rec, job, m.position, e.reach_distance - 0.5) then return false end
      -- (Right before taking: a building that became a sibling's meanwhile isn't taken from.)
      fine = (pointed or not siblings(rec, m)) and (not on or pointed or own_ok(rec, m, base_supply.reservations(e.surface, true)))
    end
    if fine then
      local share = math.ceil(need / (#job.collect + (job.again and #job.again or 0)))
      if not job.no_wait and keep_waiting(job, m, job.item, share) then return false end
      job.collected = (job.collected or 0) + take_out(e, m, job.item, math.min(need, takeable(m, job.item)))
      local short = target > e.get_item_count(job.item)
      -- (What a furnace is short of says more than its status, as in kind_take.)
      local lacks = short and short_input(m, job.item)
      local cause = short and not lacks and smelter.cause(m)
      if lacks or cause then job.stopped = "the " .. m.name .. " at " .. geometry.short_text(m.position) .. (lacks and (": " .. lacks) or (" " .. cause)) end
      if not job.no_wait and target > e.get_item_count(job.item) and (making(m, job.item) or fed_by_drill(m, job.item)) then
        job.again = job.again or {}
        job.again[#job.again + 1] = m
      end
    end
    table.remove(job.collect, 1)
    job.walk, job.wait_from, job.finished, job.progress_at = nil, nil, nil, nil
  end
  job.collect, job.again = nil, nil
  return true
end

-- Collecting `count` of `item` from the machines and storage that have or make it, inside a steps job
-- (give's or insert's making, for more than is hand-mined): waits on furnaces still smelting it. With
-- base_supply on: the engineer's own buildings (waiting there only with `wait`), then an errand to the
-- force's production; `exclude` is never taken from.
local kind_collect = {
  start = function(rec, args)
    local e = rec.entity
    if base_supply.on() then
      local held = e.get_item_count(args.item)
      local list = machines_with(rec, args.item, nil, args.exclude)
      return {item = args.item, count = held + args.count, wanted = args.count, held = held, exclude = args.exclude,
        collect = #list > 0 and list or nil, no_wait = not args.wait, base = true,
        supply = args.from and supply_errand(rec, args.item, held + args.count, {exclude = args.exclude, from = args.from}) or nil,
        describe = "collecting " .. args.count .. " " .. args.item .. " from the base"}
    end
    local list = machines_with(rec, args.item, nil, args.exclude)
    if #list == 0 then util.fail("Nothing nearby has or makes " .. args.item) end
    return {item = args.item, count = e.get_item_count(args.item) + args.count, wanted = args.count, collect = list,
      describe = "collecting " .. args.count .. " " .. args.item .. " from the base"}
  end,
  tick = function(rec, job)
    if job.base then
      if job.collect and not collected(rec, job) then return nil end
      job.supply = job.supply or supply_errand(rec, job.item, job.count, {exclude = job.exclude})
      if not supply_done(rec, job, job.supply) then return nil end
      local out = supply_report(job.supply)
      out.collected = math.max(0, rec.entity.get_item_count(job.item) - job.held)
      out.item, out.from_base, out.taken = job.item, out.taken, nil
      out.note = short_note(out.collected, job.wanted, job.item, job.stopped or "that's all the base had")
      return out
    end
    if not collected(rec, job) then return nil end
    local got = job.collected or 0
    return {collected = got, item = job.item, note = short_note(got, job.wanted, job.item, job.stopped or "that's all the base had")}
  end,
}

P.base_ready = base_ready
P.collected = collected
P.machines_with = machines_with
P.own_ok, P.own_sources = own_ok, own_sources -- (production/supply.lua's tier 1)
P.stocked = stocked
P.kind_collect = kind_collect

return P
