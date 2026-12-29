-- Obtain, the procedure: an order's fetch. It walks what supply.where says (the long way: supply_decide.long), an action a line, and decides nothing:
-- not the order of the places, not the share at a maker, not how long. A round that brings it all is `take` and `collect` jobs, one a line; its own
-- makers and what was given are gone round by jobs_own_stock.collected; the force's one an errand. What it is at is in `job.obtain`; the job walks,
-- and its kind ticks it. Nothing of a plan outlives a cut (`planned`, job/jobs CLOCKS): a resumed job plans anew.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local choice = require("scripts.knowledge.supply_choice")
local job_chain = require("scripts.core.job_chain")
local crafts = require("scripts.crew.crafts")
local engineer = require("scripts.crew.engineer")
local base_supply = require("scripts.job.base_supply")
local supply = require("scripts.job.supply")
local chest_spare = require("scripts.job.chest_spare")
local sorted = require("scripts.core.sorted")
local jobs_supply = require("scripts.job.jobs_supply")
local jobs_own_stock = require("scripts.job.jobs_own_stock")
local jobs_policy = require("scripts.job.jobs_policy")
local kind_steps = require("scripts.job.kind_steps")
local shared = require("scripts.job.jobs_shared")
local jobs = shared.facade

local ASKS = 8 -- times a round that came short is asked for again

local O = {}

local function set(unit)
  return unit and {[unit] = true} or {}
end

local function row(rec, ask)
  return jobs.big_order(rec, ask.item, ask.need, ask.drills_ready) and "order_big" or "order"
end

-- The player whose order it is, when that is its owner: nil for a guest's.
local function by(rec)
  return jobs_policy.owners_order(rec) and rec.owner or nil
end

-- Whether there is anything to fetch or coming, for `ask` {item, need, exclude (a unit number never taken from), drills_ready, piece (one piece to
-- place: what the engineer builds by itself was gathered beforehand in one trip, so it goes for no piece of it)}.
function O.some(rec, ask)
  if crafts.pending(rec, ask.item) then return true end
  if ask.piece and jobs_policy.by_itself(rec) then return false end
  if not base_supply.ready(rec) then return true end
  return supply.where(rec, {item = ask.item, need = ask.need, row = row(rec, ask), exclude = ask.exclude, long = true, first = true, by = by(rec)}).any
end

-- `job` fetches `ask.need` more of `ask.item` than it holds now: tick it (O.tick) until it says it is over.
function O.start(rec, job, ask)
  job.obtain = {by = by(rec), item = ask.item, target = rec.entity.get_item_count(ask.item) + ask.need, exclude = ask.exclude, row = row(rec, ask),
    since = game.tick, out = set(ask.exclude), visited = set(ask.exclude), been = set(ask.exclude), asks = 0, trips = 0, taken = 0, base_taken = 0, receipts = {},
    chests = {}, emptied = {}, kits = {}}
end

-- The takes of a round's lines, `n` of the item in all.
local function takes(rec, st, lines, n)
  local out = {}
  for _, line in ipairs(lines) do
    local count = math.min(line.avail, n)
    local step = supply.step(rec, line, st.item, count)
    step.passing = true -- (fetched to be put somewhere: not gear it was told to take)
    out[#out + 1], n = step, n - count
    if st.chests then st.chests[line.unit] = line.entity end
    if line.kit then st.kits[line.unit] = true end
  end
  return out
end

-- Asks where, for what is `short`, and sets out on it. False while the base is still being looked through.
local function plan(rec, st, short)
  st.steps, st.current, st.asking, st.collect, st.again, st.errand, st.walk, st.far = nil, nil, nil, nil, nil, nil, nil, nil
  if not st.after and short > 0 then
    st.since = st.since or game.tick
    local anyway = jobs_own_stock.base_ready(rec, st.since)
    local a = supply.where(rec, {item = st.item, need = short, row = st.row, exclude = st.exclude, long = true, broke = st.broke, anyway = anyway, by = st.by})
    if a.state == "wait" and (not anyway or a.lines[1]) then return false end
    if a.round then
      st.steps = takes(rec, st, a.lines, short)
    elseif a.lines[1] and a.lines[1].whose ~= "force" then
      local list = {}
      for i, line in ipairs(a.lines) do list[i], st.been[line.unit] = line.entity, true end
      st.collect, st.no_wait = list, a.lines[1].how == "take" or nil
    else
      st.after = true
    end
  end
  st.planned, st.since = game.tick, nil
  return true
end

-- A take of the round, or what it was made of, brought less than it was for (its chest gone, emptied or no longer allowed by the time it got
-- there): noted, to be asked for again. False when nothing is missing, or there is no room for it.
local function came_short(rec, st, failed)
  local step = st.steps[1]
  local short = step.count - (rec.entity.get_item_count(step.item) - (st.had or 0))
  if short <= 0 or not failed and rec.entity.get_main_inventory().get_insertable_count(step.item) == 0 then return false end
  st.out[step.expect_unit or step.from.unit] = true
  st.asking = {short = short, since = game.tick, failed = failed}
  return true
end

-- What is still short is asked of supply.where again, with the takes still to come, which make way for the new ones. "wait" while the base is
-- being looked through, true when the round goes on with them, false when no round brings it all.
local function ask_again(rec, st)
  local asking, n = st.asking, st.asking.short
  for _, step in ipairs(st.steps) do n = n + step.count end
  local long = game.tick - asking.since > jobs_supply.SUPPLY_SCAN_TICKS
  local a = st.asks < ASKS and supply.where(rec, {item = st.item, need = n, row = st.row, exclude = st.out, near = not st.far, anyway = long})
  if a and a.state == "wait" and not long then return "wait" end
  st.asking = nil
  if not a or a.state ~= "done" then return false end
  st.asks, st.steps = st.asks + 1, takes(rec, st, a.lines, n)
  return true
end

-- The place of the take that is on, kept out of what is chosen from now.
local function leave_out(st)
  local step = st.steps[1]
  st.out[step.expect_unit or step.from.unit] = true
end

local function drop(rec, st)
  table.remove(st.steps, 1)
  st.current = nil
  engineer.halt(rec)
end

-- A take that failed: the round goes on without it, what it was for asked again; with nothing to be short of, or no room, the round is off.
local function failed(rec, st, what, err)
  util.unexpected(what, err)
  if type(err) == "table" and err.pending then error(err, 0) end
  if st.current then jobs.release(st.current) end
  leave_out(st)
  if came_short(rec, st, true) then
    drop(rec, st)
  else
    st.steps, st.current, st.broke, st.planned = nil, nil, true, nil
  end
  return false
end

-- Advances the round, a job a take; true once it is over.
local function round(rec, job, st)
  if st.asking then
    local broken = st.asking.failed
    local how = ask_again(rec, st)
    if how == "wait" then return false end
    if broken and not how then
      st.steps, st.broke, st.planned = nil, true, nil
      return false
    end
  end
  if not st.current then
    local step = st.steps[1]
    if not step then
      -- (After the far round the fetch is over.)
      if st.far then st.steps, st.far, st.after = nil, nil, nil else st.steps, st.after = nil, true end
      return true
    end
    st.had = rec.entity.get_item_count(step.item)
    -- (Before it leaves for a far place it says where.)
    local at = step.from or step
    local d = util.distance(rec.entity.position, at)
    if st.far and d > choice.WALK then
      st.said = st.said or job.describe
      job.describe = "going " .. math.floor(d) .. " tiles to " .. geometry.short_text(at) .. " for " .. step.item
    end
    local ok, sub = pcall(shared.kinds[step.action].start, rec, step)
    if not ok then return failed(rec, st, "step " .. step.action, sub) end
    sub.kind, st.current, st.index = step.action, sub, (st.index or 0) + 1
  end
  -- (A take that gets nowhere is stuck somewhere: a new plan.)
  if kind_steps.stalled(rec, st) then
    jobs.release(st.current)
    leave_out(st)
    st.steps, st.current, st.broke, st.planned = nil, nil, true, nil
    engineer.halt(rec)
    return false
  end
  local ok, result = pcall(shared.kinds[st.current.kind].tick, rec, st.current)
  if not ok then return failed(rec, st, "step " .. st.current.kind, result) end
  if result then
    if result.taken then st.collected = (st.collected or 0) + (result.taken[1] and result.taken[1].count or 0) end
    st.base_taken, st.changed = st.base_taken + (result.from_base or 0), result.changed or st.changed
    for _, line in ipairs(result.receipts or {}) do st.receipts[#st.receipts + 1] = line end
    local step = st.steps[1]
    st.been[step.expect_unit or step.from.unit] = true -- (gone to, not planned: a cut on the way there forgets nothing)
    local got = rec.entity.get_item_count(step.item) - st.had
    if st.chests and got > 0 then
      local unit = step.expect_unit or step.from.unit
      chest_spare.emptied(st.emptied, st.chests[unit], step.item)
      if st.kits[unit] then st.from_kit = (st.from_kit or 0) + got end
    end
    came_short(rec, st)
    drop(rec, st)
  end
  return false
end

-- What walks or waits on job.obtain may say so (the robots it waits for): the job's sentence goes with it and comes back.
local function saying(job, st, fn, ...)
  st.describe = job.describe
  local done = fn(...)
  job.describe = st.describe
  return done
end

-- Where it has been, and what failed it: not gone to again for what is farther off.
local function been(st)
  local out = {}
  for _, set_ in ipairs({st.visited, st.out, st.been}) do
    for unit in pairs(set_) do out[unit] = true end -- (into a set: the order is no decision)
  end
  return out
end

-- Goes to the force's, a place an errand, until it has it all or supply has no other; true once it is over.
local function errands(rec, job, st)
  local e = rec.entity
  if st.errand then
    if not saying(job, st, jobs_supply.supply_done, rec, st, st.errand) then return false end
    st.trips, st.taken, st.changed = st.trips + st.errand.trips, st.errand.taken, st.errand.changed or st.changed
    st.errand = nil
  end
  local short = st.target - e.get_item_count(st.item)
  if short <= 0 then return true end
  local main = e.get_main_inventory()
  if main and main.get_insertable_count(st.item) == 0 then
    st.changed = "no room in the inventory for " .. st.item
    return true
  end
  local a = supply.where(rec, {item = st.item, need = short, row = st.row, exclude = st.visited, been = been(st), long = true, after = true, trips = st.trips, by = st.by})
  if a.state == "wait" then
    -- (Each look gets SUPPLY_SCAN_TICKS from when its scan started.)
    st.scan_from = st.scan_from or game.tick
    if game.tick - st.scan_from <= jobs_supply.SUPPLY_SCAN_TICKS then return false end
    st.changed = "the base was still being looked through"
    return true
  end
  st.scan_from = nil
  if not a.lines[1] then return true end
  -- (What is farther off comes as a round of takes.)
  if a.round then
    st.steps, st.far = takes(rec, st, a.lines, short), true
    return false
  end
  local ph = jobs_supply.supply_errand(rec, st.item, st.target, {exclude = st.exclude, one = true})
  ph.trip, ph.skip, ph.taken, ph.receipts = a.lines[1], st.visited, st.taken, st.receipts
  st.errand, st.walk = ph, nil
  return false
end

-- Nil while it goes on. True once it is over, with what the job's result says of it written on the job (`collected`: what came out of its own
-- and given places; `from_base` {taken, receipts, changed}: all that was fetched, each batch added to the last) and job.obtain gone.
function O.tick(rec, job)
  local st = job.obtain
  if st.said and not st.current then job.describe, st.said = st.said, nil end
  local short = st.target - rec.entity.get_item_count(st.item)
  -- (What it is crafting of the item is waited for first.)
  if not st.planned and short > 0 and crafts.awaits(rec, job, st.item) then
    st.words = st.words or job.describe
    if st.words == job.describe or game.tick % 60 == 0 then job.describe = crafts.wait_text(rec, st.item) end
    return nil
  end
  if st.words then job.describe, st.words, st.since = st.words, nil, game.tick end
  if not st.planned and not plan(rec, st, short) then return nil end
  if st.steps and not round(rec, job, st) then return nil end
  if st.collect then
    if not saying(job, st, jobs_own_stock.collected, rec, st, st.target) then return nil end
    st.after = true
  end
  if st.after then
    if not errands(rec, job, st) then return nil end
    st.after, st.over = nil, true
  end
  -- (Then, once the base has been looked through, the order plans only what's still short.)
  st.since = st.since or game.tick
  if not jobs_own_stock.base_ready(rec, st.since) then return nil end
  job.collected = st.collected and (job.collected or 0) + st.collected or job.collected
  job.from_base = {taken = st.taken + st.base_taken + (st.collected or 0) + (job.from_base and job.from_base.taken or 0),
    receipts = st.receipts[1] and st.receipts or nil, changed = st.changed}
  local without = {}
  for _, unit in ipairs(sorted.keys(st.emptied or {})) do without[#without + 1] = st.emptied[unit] end
  if without[1] then
    local said = "taking the " .. st.item .. " left " .. table.concat(without, " and ") .. " without"
    job.leaves_without = job.leaves_without and (job.leaves_without .. "; " .. said) or said
  end
  if st.from_kit then
    job.kit_taken = (job.kit_taken or 0) + st.from_kit
    job.from_kit = job.kit_taken .. " " .. st.item .. " from the kit chest."
  end
  job.describe = st.said or job.describe
  job.obtain, job.walk = nil, nil
  engineer.halt(rec)
  return true
end

-- A save of a version before: a job's `stock` becomes `obtain`, with no plan. It can run twice.
local function move(job)
  if type(job) ~= "table" then return end
  local s = job.stock
  -- (A number there is another thing: a clear's rounds.)
  if type(s) == "table" and s.item then
    local done, base = s.supply or {}, s.base or {}
    local receipts = {}
    for _, list in ipairs({base.receipts or {}, done.receipts or {}}) do
      for _, line in ipairs(list) do receipts[#receipts + 1] = line end
    end
    local had = s.had or job.collected or 0
    job.obtain = {item = s.item, target = s.target, exclude = s.exclude, row = job.no_wait and "order_big" or "order", since = game.tick,
      out = set(s.exclude), visited = done.skip or set(s.exclude), been = set(s.exclude), asks = 0, trips = done.trips or 0, after = s.supply and true or nil,
      taken = done.taken or 0, base_taken = base.taken or 0, receipts = receipts, changed = done.changed or base.changed,
      collected = job.collected and job.collected - had, collect_since = job.collect_since}
    job.collected = job.collected and had
    job.describe = s.words or job.describe
    job.stock, job.collect, job.again, job.no_wait, job.walk, job.gave_at, job.collect_since = nil, nil, nil, nil, nil, nil, nil
    job.wait_from, job.progress_at, job.finished, job.wait_facts, job.most = nil, nil, nil, nil, nil
  end
  move(job.current)
  move(job.making)
  move(job.chest_fetch)
end

function O.migrate()
  for _, id in ipairs(util.engineer_order()) do
    for _, job in ipairs(job_chain.jobs(storage.engineers[id])) do move(job) end
  end
end

return O
