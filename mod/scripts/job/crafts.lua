-- The engineer's one queue for hand-crafting: the only module that touches the game's crafting queue (`check` refuses it elsewhere;
-- the pure rules are core/handcraft.lua). Callers `order` a craft and ask `busy`, `pending`, `waiting` or `queued`.
-- One order at a time is in the game's queue; the rest wait in `rec.crafts.list`, the higher priority first, then by arrival.
-- `rec.crafts` (nil = empty) = {list = {{id, recipe, count, by, quiet}}, now = {id, by, quiet, count}, tell = a `crafting_done`
-- is owed, held = {by, tick}, reserved}. `rec.crafting`: a craft that isn't the autopilot's own runs, or a request waits (the
-- autopilot and its refuel trips stand back; background orders still waiting don't hold them).
-- held: set by `stop crafting`; while held the automatic kinds (kit, upkeep, autopilot) are refused, a request (the owner's or
-- the AI's own craft/build order) is not. A new owner message or the autopilot being switched on resumes.
-- Survival crafts (care: armor, storm: lightning rod) stay allowed while held: the owner will decide whether `stop` covers them.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local triggers = require("scripts.job.triggers")
local M = {}

local AUTOMATIC = {kit = true, upkeep = true, autopilot = true}
local PRIORITY = {care = 5, upkeep = 4, request = 3, autopilot = 2, kit = 1}
local URGENT = PRIORITY.upkeep -- (this and above interrupt a lower craft that runs)

-- {by, tick} while automatic crafting is stopped, else nil.
function M.held(rec)
  return rec.crafts and rec.crafts.held or nil
end

local function tidy(rec)
  local c = rec.crafts
  if not c then return end
  if c.list and #c.list == 0 then c.list = nil end
  if next(c) == nil then rec.crafts = nil end
end

-- Reservations: `rec.crafts.reserved = {[task] = {expires = tick, items = {[item] = n}}}`. A request's take reserves what it fetched
-- (task "request": one request at a time) so the automatic crafts (kit, upkeep, autopilot) don't spend it before the request's craft runs.
local TTL = 3 * 60 * 60 -- (a few minutes)

local function live(rec)
  local r = rec.crafts and rec.crafts.reserved
  if not r then return nil end
  for task, v in pairs(r) do
    if v.expires <= game.tick then r[task] = nil end
  end
  if next(r) == nil then
    rec.crafts.reserved = nil
    tidy(rec)
    return nil
  end
  return r
end

-- Sets `items` ({[item] = n}) aside for `task`, adding to what it holds; the TTL restarts.
function M.reserve(rec, task, items)
  rec.crafts = rec.crafts or {}
  local r = rec.crafts.reserved or {}
  rec.crafts.reserved = r
  local v = r[task] or {items = {}}
  r[task] = v
  for item, n in pairs(items) do v.items[item] = (v.items[item] or 0) + n end
  v.expires = game.tick + TTL
end

-- Drops `task`'s reservation, or with `items` ({[item] = n}) only that much of it.
function M.release(rec, task, items)
  local r = live(rec)
  local v = r and r[task]
  if not v then return end
  if items then
    for item, n in pairs(items) do
      local left = (v.items[item] or 0) - n
      v.items[item] = left > 0 and left or nil
    end
    if next(v.items) == nil then r[task] = nil end
  else
    r[task] = nil
  end
  live(rec)
end

-- How many of `item` the engineer holds that no other task has reserved (`task`'s own reservation counts as free to it).
function M.free(rec, item, task)
  local held = rec.entity.get_item_count(item)
  for t, v in pairs(live(rec) or {}) do
    if t ~= task then held = held - (v.items[item] or 0) end
  end
  return held
end

-- Whether an automatic kind may not craft this: crafting was stopped, or the batch's ingredients are reserved for a request.
local function refused(rec, recipe, count, by)
  if not AUTOMATIC[by] then return false end
  if M.held(rec) then return true end
  -- (upkeep is survival, like care: turrets are low, reservations don't hold it back)
  if by ~= "upkeep" and live(rec) then
    for _, i in ipairs(prototypes.recipe[recipe].ingredients) do
      if i.type == "item" and M.free(rec, i.name) < i.amount * count then return true end
    end
  end
  return false
end

-- The game's queue as {recipe = crafts left}: what triggers.lua counts finished crafts from.
local function counts(e)
  local out = {}
  if e.crafting_queue_size > 0 then
    for _, q in ipairs(e.crafting_queue) do out[q.recipe] = (out[q.recipe] or 0) + q.count end
  end
  return out
end

local function credit(rec)
  triggers.update(rec, counts(rec.entity))
end

local function new_id()
  storage.craft_order = (storage.craft_order or 0) + 1
  return storage.craft_order
end

-- A queue with no order behind it (a save from before): one request, told at its end if it would have been.
local function settle(rec)
  if rec.entity.crafting_queue_size == 0 then
    if rec.crafts then rec.crafts.now = nil end
  elseif not (rec.crafts and rec.crafts.now) then
    local quiet = not (rec.crafting and not rec.crafting_quiet)
    rec.crafts = rec.crafts or {}
    rec.crafts.now = {id = new_id(), by = "request", quiet = quiet or nil}
    if not quiet then rec.crafts.tell = true end
    rec.crafting_quiet = nil
  end
end

local function sync(rec)
  local c, any = rec.crafts, false
  if c and c.now and c.now.by ~= "autopilot" and rec.entity.crafting_queue_size > 0 then any = true end
  for _, o in ipairs(c and c.list or {}) do
    if o.by == "request" then any = true end
  end
  rec.crafting = any
end

-- Hands `order` to the game. Returns how many crafts it took (fewer when ingredients are short, 0 when refused).
local function start(rec, order)
  if refused(rec, order.recipe, order.count, order.by) then return 0 end
  credit(rec)
  local started = rec.entity.begin_crafting{recipe = order.recipe, count = order.count, silent = true}
  credit(rec)
  -- (The whole reservation: the raw materials behind the recipe were set aside too.)
  if order.by == "request" and started > 0 and live(rec) then M.release(rec, "request") end
  return started
end

-- Starts the next order when the game's queue is empty. One that can't make anything any more ends here.
local function advance(rec)
  settle(rec)
  local c = rec.crafts
  while c and c.list and #c.list > 0 and rec.entity.crafting_queue_size == 0 do
    local best = 1
    for i = 2, #c.list do
      if PRIORITY[c.list[i].by] > PRIORITY[c.list[best].by] then best = i end
    end
    local order = table.remove(c.list, best)
    local started = start(rec, order)
    -- (Releasing a reservation may have dropped the empty table.)
    if started > 0 then
      rec.crafts = rec.crafts or {}
      rec.crafts.now = {id = order.id, by = order.by, quiet = order.quiet, count = started}
    end
    c = rec.crafts
  end
end

-- Cancelling gives the ingredients back, and with no room the game spills them on the ground (probed): {[item] = n} that the
-- queue would give back (what every entry still needs, less what its intermediate entries have still to make). Worked out
-- here: the API only says it by cancelling.
local function owed(e)
  local out = {}
  if e.crafting_queue_size == 0 then return out end
  for _, q in ipairs(e.crafting_queue) do
    local recipe = prototypes.recipe[q.recipe]
    for _, i in ipairs(recipe.ingredients) do
      if i.type == "item" then out[i.name] = (out[i.name] or 0) + i.amount * q.count end
    end
    if q.prerequisite then
      for _, p in ipairs(recipe.products) do
        if p.type == "item" and out[p.name] then out[p.name] = out[p.name] - handcraft.makes(recipe, p.name) * q.count end
      end
    end
  end
  for name, n in pairs(out) do
    out[name] = n > 0 and math.ceil(n) or nil
  end
  return out
end

local function room(e)
  local main = e.get_main_inventory()
  local empty = main.count_empty_stacks()
  local slots = 0
  for name, n in pairs(owed(e)) do
    local size = prototypes.item[name].stack_size
    local partial = math.max(0, main.get_insertable_count(name) - empty * size)
    slots = slots + math.ceil(math.max(0, n - partial) / size)
  end
  return slots <= empty
end

-- Whether an order `by` would interrupt what runs now.
local function preempts(rec, by)
  settle(rec)
  local e = rec.entity
  local now = rec.crafts and rec.crafts.now
  return e.crafting_queue_size > 0 and PRIORITY[by] >= URGENT and PRIORITY[by] > PRIORITY[now.by] and room(e)
end

-- How many crafts of `recipe` an order `by` could start now, up to `want`: what is held, and for an urgent one also what
-- the running craft would give back. (get_craftable_count only answers for what is held now; cancelling first to ask it
-- would throw away the running craft's progress when the answer is none.)
function M.available(rec, recipe, by, want)
  local e = rec.entity
  if not handcraft.can(e, recipe) then return 0 end
  local n = handcraft.count(e, recipe)
  want = want or 1
  if n >= want or not preempts(rec, by) then return n end
  local back = owed(e)
  local function makeable(times)
    local avail, list = {}, {}
    for name, k in pairs(back) do avail[name] = e.get_item_count(name) + k end
    for _, i in ipairs(prototypes.recipe[recipe].ingredients) do
      if i.type == "item" then list[#list + 1] = {i.name, i.amount * times} end
    end
    return next(handcraft.expand(e, list, {avail = avail}).raw) == nil
  end
  local low, high = n, want
  while low < high do
    local mid = math.ceil((low + high) / 2)
    if makeable(mid) then low = mid else high = mid - 1 end
  end
  return low
end

-- Empties the game's queue (the waiting orders stay). Returns how many entries were cancelled.
local function cancel_entries(rec, index)
  local e = rec.entity
  local cancelled = 0
  -- (No body: its queue went with it, and nothing of it counts as crafted.)
  if not (e and e.valid) then rec.queued = nil return 0 end
  credit(rec) -- (crafts finished so far count; the cancelled ones must not)
  if index then
    if e.crafting_queue_size > 0 and e.crafting_queue[index] then
      e.cancel_crafting{index = index, count = e.crafting_queue[index].count}
      cancelled = 1
    end
  else
    for _ = 1, 500 do
      local before = e.crafting_queue_size
      if before == 0 then break end
      e.cancel_crafting{index = before, count = e.crafting_queue[before].count}
      if e.crafting_queue_size >= before then break end
      cancelled = cancelled + 1
    end
  end
  triggers.reset(rec, counts(e))
  return cancelled
end

-- Takes what runs off the game's queue, back to the front of the waiting ones with what is left of it.
local function interrupt(rec)
  local e, c = rec.entity, rec.crafts
  local left = {}
  for _, q in ipairs(e.crafting_queue) do
    if not q.prerequisite then left[#left + 1] = {recipe = q.recipe, count = q.count} end
  end
  local now = c.now
  cancel_entries(rec)
  c.list = c.list or {}
  for i, o in ipairs(left) do
    table.insert(c.list, i, {id = i == 1 and now.id or new_id(), recipe = o.recipe, count = o.count, by = now.by, quiet = now.quiet})
  end
  c.now = nil
end

-- Asks for `count` crafts of `recipe`. `by`: care > upkeep > request > autopilot > kit. `quiet`: its end doesn't wake the AI.
-- Returns the order's id and how many crafts were started or queued (nil, 0 when refused). The same recipe and `by` still
-- waiting is one order, topped up.
function M.order(rec, args)
  local e, recipe, count, by = rec.entity, args.recipe, args.count or 1, args.by
  if count <= 0 or not handcraft.can(e, recipe) or refused(rec, recipe, count, by) then return nil, 0 end
  advance(rec)
  if preempts(rec, by) and M.available(rec, recipe, by, 1) > 0 then interrupt(rec) end
  rec.crafts = rec.crafts or {}
  local c = rec.crafts
  c.list = c.list or {}
  local order
  for _, o in ipairs(c.list) do
    if o.recipe == recipe and o.by == by then order = o break end
  end
  if order then
    order.count = order.count + count
    order.quiet = order.quiet and args.quiet or nil
  else
    order = {id = new_id(), recipe = recipe, count = count, by = by, quiet = args.quiet or nil}
    c.list[#c.list + 1] = order
  end
  local id, quiet = order.id, order.quiet
  advance(rec)
  c = rec.crafts
  local started = 0
  if c and c.now and c.now.id == id then
    started = c.now.count
  elseif M.waiting(rec, id) then
    started = count
  end
  if started > 0 and not quiet then
    rec.crafts = rec.crafts or {}
    rec.crafts.tell = true
  end
  sync(rec)
  tidy(rec)
  if started == 0 then return nil, 0 end
  return id, started
end

-- Once a tick (jobs.tick): credits finished crafts, starts the next order, says when the told ones are done.
function M.tick(rec)
  local e = rec.entity
  if not (rec.queued or rec.crafting or rec.crafts or e.crafting_queue_size > 0) then return end
  if rec.queued or e.crafting_queue_size > 0 then credit(rec) end
  advance(rec)
  sync(rec)
  local c = rec.crafts
  if c and c.tell then
    local loud = c.now and not c.now.quiet
    for _, o in ipairs(c.list or {}) do loud = loud or not o.quiet end
    if not loud then
      c.tell = nil
      util.emit(rec.id, "crafting_done", {inventory = util.contents(e.get_main_inventory()), unlocked = rec.unlocked})
      rec.unlocked = nil
    end
  end
  tidy(rec)
end

-- Whether anything runs or waits.
function M.busy(rec)
  return rec.entity.crafting_queue_size > 0 or (rec.crafts and rec.crafts.list and #rec.crafts.list > 0) or false
end

-- Entries running and orders waiting.
function M.size(rec)
  return rec.entity.crafting_queue_size + #(rec.crafts and rec.crafts.list or {})
end

-- Whether order `id` still runs or waits.
function M.waiting(rec, id)
  local c = rec.crafts
  if not c then return false end
  if c.now and c.now.id == id and rec.entity.crafting_queue_size > 0 then return true end
  for _, o in ipairs(c.list or {}) do
    if o.id == id then return true end
  end
  return false
end

-- How many of `item` are coming.
function M.queued(rec, item)
  local n = 0
  local function add(recipe, count)
    local proto = prototypes.recipe[recipe]
    if proto then n = n + count * handcraft.makes(proto, item) end
  end
  for recipe, count in pairs(counts(rec.entity)) do add(recipe, count) end
  for _, o in ipairs(rec.crafts and rec.crafts.list or {}) do add(o.recipe, o.count) end
  return n
end

-- Whether `item` is in the game's queue now.
function M.running(rec, item)
  for recipe in pairs(counts(rec.entity)) do
    local proto = prototypes.recipe[recipe]
    if proto and handcraft.makes(proto, item) > 0 then return true end
  end
  return false
end

-- Whether `item` is on its way.
function M.pending(rec, item)
  return M.queued(rec, item) > 0
end

-- The one "the engineer is idle" test: no job, order in hand, vehicle or crafting.
function M.free_hands(rec)
  return not (rec.job or rec.starter or rec.held_order or rec.entity.vehicle or M.busy(rec))
end

-- Cancels queue entry `index` of the game's queue, or everything for "all", the waiting orders too. Returns how many entries
-- and orders were cancelled. With no room the ingredients spill on the ground.
function M.cancel(rec, index)
  local cancelled = cancel_entries(rec, index ~= "all" and index or nil)
  local c = rec.crafts
  if index == "all" and c then
    cancelled = cancelled + #(c.list or {})
    c.list, c.now = nil, nil
  end
  sync(rec)
  tidy(rec)
  return cancelled
end

-- `stop crafting`: the queue emptied and automatic crafting held until resume. Returns how many entries were cancelled.
function M.stop(rec, by)
  local cancelled = M.cancel(rec, "all")
  rec.crafts = rec.crafts or {}
  rec.crafts.reserved, rec.crafts.tell = nil, nil -- (stopped: what was set aside for the request is let go)
  rec.crafts.held = {by = by or "request", tick = game.tick}
  return cancelled
end

-- A new owner request or the autopilot switched on: automatic crafting may go on.
function M.resume(rec)
  if not rec.crafts then return end
  rec.crafts.held = nil
  tidy(rec)
end

-- The character is gone (death, a new body, a platform trip): its queue went with it, the waiting orders go too.
function M.reset(rec)
  if rec.crafts then
    rec.crafts.list, rec.crafts.now, rec.crafts.tell = nil, nil, nil
    tidy(rec)
  end
  rec.crafting, rec.queued = false, nil
end

return M
