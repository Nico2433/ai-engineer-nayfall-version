-- The engineer's hand-crafting queue: the only module that calls begin_crafting / cancel_crafting (`check` refuses them elsewhere).
-- `rec.crafts` (nil = empty) = {held = {by, tick}}: set by `stop crafting`; while held the automatic kinds (kit, upkeep, autopilot)
-- are refused, a request (the owner's or the AI's own craft/build order) is not. A new owner message or the autopilot being
-- switched on resumes. `by`: request | kit | upkeep | autopilot | care.
-- Survival crafts (care: armor, storm: lightning rod) stay allowed while held: the owner will decide whether `stop` covers them.
local M = {}

local AUTOMATIC = {kit = true, upkeep = true, autopilot = true}

-- {by, tick} while automatic crafting is stopped, else nil.
function M.held(rec)
  return rec.crafts and rec.crafts.held or nil
end

-- Queues `count` of `recipe` quietly (the callers keep their own triggers.update around it). Returns how many were
-- queued; 0 when an automatic kind is refused because crafting was stopped.
function M.start(rec, recipe, count, by)
  if AUTOMATIC[by] and M.held(rec) then return 0 end
  return rec.entity.begin_crafting{recipe = recipe, count = count, silent = true}
end

-- Cancels queue entry `index`, or every entry (last first) for "all". Returns how many
-- entries were cancelled; an entry that can't be (its ingredients have no room back) stays.
function M.cancel(rec, index)
  local e = rec.entity
  local cancelled = 0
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
  return cancelled
end

-- `stop crafting`: the queue emptied and automatic crafting held until resume. Returns how many entries were cancelled.
function M.stop(rec, by)
  local cancelled = M.cancel(rec, "all")
  rec.crafts = rec.crafts or {}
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
