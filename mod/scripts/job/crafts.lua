-- The engineer's hand-crafting queue: the only module that calls begin_crafting / cancel_crafting (`check` refuses them elsewhere).
-- `rec.crafts` (nil = empty) = {held = {by, tick}}: set by `stop crafting`; while held the automatic kinds (kit, upkeep, autopilot)
-- are refused, a request (the owner's or the AI's own craft/build order) is not. A new owner message or the autopilot being
-- switched on resumes. `by`: request | kit | upkeep | autopilot | care.
-- Survival crafts (care: armor, storm: lightning rod) stay allowed while held: the owner will decide whether `stop` covers them.
local triggers = require("scripts.job.triggers")
local M = {}

local AUTOMATIC = {kit = true, upkeep = true, autopilot = true}

-- {by, tick} while automatic crafting is stopped, else nil.
function M.held(rec)
  return rec.crafts and rec.crafts.held or nil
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
    if next(rec.crafts) == nil then rec.crafts = nil end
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

-- The recipe's item ingredients for `n` crafts, from the prototype.
local function ingredients(recipe, n)
  local out
  local proto = prototypes.recipe[recipe]
  for _, i in ipairs(proto and proto.ingredients or {}) do
    if i.type == "item" then
      out = out or {}
      out[i.name] = (out[i.name] or 0) + i.amount * n
    end
  end
  return out
end

-- Queues `count` of `recipe` quietly (the callers keep their own triggers.update around it). Returns how many were
-- queued; 0 when an automatic kind is refused: crafting was stopped, or the batch's ingredients are reserved for a request.
-- A request craft lets go of the request's whole reservation.
function M.start(rec, recipe, count, by)
  if AUTOMATIC[by] then
    if M.held(rec) then return 0 end
    if by ~= "upkeep" and live(rec) then -- (upkeep is survival, like care: turrets are low, reservations don't hold it back)
      for item, n in pairs(ingredients(recipe, count) or {}) do
        if M.free(rec, item) < n then return 0 end
      end
    end
  end
  local started = rec.entity.begin_crafting{recipe = recipe, count = count, silent = true}
  if by == "request" and started > 0 and live(rec) then M.release(rec, "request") end -- (the whole reservation: the raw materials behind the recipe were set aside too)
  return started
end

-- Cancels queue entry `index`, or every entry (last first) for "all". Returns how many
-- entries were cancelled; an entry that can't be (its ingredients have no room back) stays.
function M.cancel(rec, index)
  local e = rec.entity
  local cancelled = 0
  -- (No body: its queue went with it, and nothing of it counts as crafted.)
  if not (e and e.valid) then rec.queued = nil return 0 end
  triggers.update(rec) -- (crafts finished so far count; the cancelled ones must not)
  if index == "all" then
    for _ = 1, 500 do
      local before = e.crafting_queue_size
      if before == 0 then break end
      e.cancel_crafting{index = before, count = e.crafting_queue[before].count}
      if e.crafting_queue_size >= before then break end
      cancelled = cancelled + 1
    end
  elseif e.crafting_queue[index] then
    e.cancel_crafting{index = index, count = e.crafting_queue[index].count}
    cancelled = 1
  end
  triggers.reset(rec)
  return cancelled
end

-- `stop crafting`: the queue emptied and automatic crafting held until resume. Returns how many entries were cancelled.
function M.stop(rec, by)
  local cancelled = M.cancel(rec, "all")
  rec.crafts = rec.crafts or {}
  rec.crafts.reserved = nil -- (stopped: what was set aside for the request is let go)
  rec.crafts.held = {by = by or "request", tick = game.tick}
  return cancelled
end

-- A new owner request or the autopilot switched on: automatic crafting may go on.
function M.resume(rec)
  if not rec.crafts then return end
  rec.crafts.held = nil
  if next(rec.crafts) == nil then rec.crafts = nil end
end

return M
