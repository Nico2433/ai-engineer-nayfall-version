-- The event queue for the helper app and the engineers' ids (split from util.lua).
local M = {}

-- The owner's roster changed (an engineer added or renamed): the revision the roster op reports moves.
function M.roster_changed()
  storage.roster_rev = (storage.roster_rev or 0) + 1
end

-- Events kept per engineer: past this the oldest go, and the app is told (poll's overflow) when it hadn't read them.
M.EVENTS_PER_ENGINEER = 100

-- Queue an event of engineer `id` for its owner's helper app (job finished, engineer died, ...): addressed by the
-- engineer, with its owner kept for the app that reads them (bridge.lua).
function M.emit(id, kind, data)
  storage.seq = storage.seq + 1
  local events = storage.events
  local rec = storage.engineers[id]
  events[#events + 1] = {id = storage.seq, engineer = id, owner = rec and rec.owner or nil, kind = kind, data = data, tick = game.tick}
  -- (Each engineer's own stream is bounded, so one that floods doesn't push another's events out.)
  local n = 0
  for i = #events, 1, -1 do
    if events[i].engineer == id then
      n = n + 1
      if n > M.EVENTS_PER_ENGINEER then
        storage.event_lost = storage.event_lost or {}
        storage.event_lost[id] = math.max(storage.event_lost[id] or 0, events[i].id)
        table.remove(events, i)
      end
    end
  end
end

-- The id of the first engineer of player index `owner` (what its app drives while there is one per owner), or nil.
function M.first_engineer(owner)
  return M.engineer_ids(owner)[1]
end

-- Every engineer's id, ascending: the one order every loop whose order can matter to the simulation uses (never `pairs`).
-- Kept in storage (`storage.engineer_order`); made again whenever it no longer matches the records (an engineer added or
-- removed, a record put there by a test), which gives the same list on every peer.
function M.engineer_order()
  local order = storage.engineer_order
  if not order or #order ~= table_size(storage.engineers) then
    order = {}
    for id in pairs(storage.engineers) do order[#order + 1] = id end
    table.sort(order)
    storage.engineer_order = order
  end
  return order
end

-- The ids of the engineers owned by player index `owner`, ascending (ids only grow: creation order).
function M.engineer_ids(owner)
  local ids = {}
  for id, rec in pairs(storage.engineers) do
    if rec.owner == owner then ids[#ids + 1] = id end
  end
  table.sort(ids)
  return ids
end

return M
