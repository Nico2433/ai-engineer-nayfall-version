-- The event queue for the helper app and the engineers' ids (split from util.lua).
local M = {}

-- Events kept per engineer: past this the oldest go, and the app is told (poll's overflow) when it hadn't read them.
M.EVENTS_PER_ENGINEER = 100

-- What each kind of event always carries: what the app's sentence for it names (runner/turn.rs). Every `util.emit` in the mod
-- is checked against this (engineer-core's tests/events.rs); more fields may come with it, and any kind may carry a `note`.
M.FIELDS = {
  job_done = {"job"}, job_failed = {"job", "reason"}, crafting_done = {"inventory"}, reminder = {},
  engineer_died = {"note"}, engineer_respawned = {"position"}, owner_died = {}, research_finished = {"name"},
  engineer_attacked = {"attacker", "position", "health", "max_health", "attackers", "armed"},
  base_attacked = {"position", "what", "attackers", "turrets", "turrets_loaded", "armed"},
  attack_over = {},
  defense_ammo_short = {"turrets_low", "reason"}, kit_gear_kept = {"note", "items"},
  goal_done = {"goal", "item", "result"}, goal_blocked = {"goal", "item", "result"},
  goal_note = {"goal", "item", "result"},
  keep_busy_done = {"surface", "reason"}, keep_busy_needs_owner = {"surface", "reason"},
  corpse_unsafe = {"position", "danger"}, corpse_recovered = {"recovered"}, corpse_failed = {"reason"},
  travel_waiting = {"job", "note"}, follow_waiting = {"job", "note"},
  task_started = {"id", "title"}, task_done = {"id", "title"}, task_failed = {"id", "title", "reason"}, queue_done = {"last"},
  queue_waiting = {"note"},
  message = {"text"}, stop = {"by", "how"}, paired = {}, reset = {},
}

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
