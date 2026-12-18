-- The one-time migration of saves to engineer ids (schema 2).
local util = require("scripts.core.util")
local plan = require("scripts.knowledge.plan")
local body = require("scripts.crew.engineer_body")
local M = {}

-- Saves: `storage.schema` 2 is this layout (one record per engineer under its own id, `rec.number`, events addressed by
-- engineer). 0.2.40 and earlier kept the record, and everything else an engineer has, under its owner's player index.
M.SCHEMA = 2

-- The tables whose keys are engineer ids (goals' ledgers, task queues, milestones, pings, chat, keep-busy, the AI's turns, status).
local BY_ENGINEER = {"goals", "tasks", "milestones", "pings", "chat_log", "keep_busy", "ai_turn", "status"}

-- Plans made before they carried their surface get it: the one their engineer's body stands on, or died on.
function M.tag_plans()
  for _, rec in pairs(storage.engineers) do
    local name = rec.entity and rec.entity.valid and rec.entity.surface.name or rec.died_on
    local s = rec.auto
    if s and name then
      for _, stored in ipairs({s.plant or false, s.science_spot or false, s.ore_plan or false}) do
        if stored and stored.surface == nil then stored.surface = name end
      end
    end
  end
end

-- The one-time migration (on_configuration_changed, before the GUI and goal migrations), deterministic and idempotent: run
-- twice it changes nothing. The old owner key of an engineer becomes its id (the test owner 0 too), so everything keyed by
-- it (ledgers, queues, milestones, pings, chat, in-flight jobs and paths, planner turns, event cursors) already stands under
-- the right id; ids to come start above every key in use. Records stay the same tables (the pathfinder's requests and jobs
-- refer to them). Derived caches are the caller's to drop.
function M.migrate()
  local top = 0
  -- (An engineer that was there before ids is the one-engineer app's: its conversation, if the app kept one for this save, is the
  -- first engineer's to adopt: `legacy`, told in the roster.)
  local from_old = storage.schema == nil
  for key, rec in pairs(storage.engineers) do
    if from_old and rec.legacy == nil then rec.legacy = true end
    rec.id = rec.id or key
    rec.owner = rec.owner or key
    if rec.id ~= key then util.fail("Engineer " .. tostring(key) .. " is stored under another id: " .. tostring(rec.id)) end
    top = math.max(top, rec.id)
  end
  -- (An id is never given again: not one whose leftovers a ledger or a chat still holds.)
  for _, name in ipairs(BY_ENGINEER) do
    for key in pairs(storage[name] or {}) do
      if type(key) == "number" then top = math.max(top, key) end
    end
  end
  storage.next_engineer = math.max(storage.next_engineer or 1, top + 1)
  -- Display numbers: #1 is the owner's first.
  local seen = {}
  for _, id in ipairs(body.ids()) do
    local rec = storage.engineers[id]
    seen[rec.owner] = (seen[rec.owner] or 0) + 1
    rec.number = rec.number or seen[rec.owner]
  end
  -- Events are addressed by engineer (what the app reads); an event of an owner without one is nobody's.
  local events = storage.events or {}
  for i = #events, 1, -1 do
    local ev = events[i]
    if ev.engineer == nil then
      local rec = ev.owner ~= nil and storage.engineers[ev.owner]
      if rec and rec.owner == ev.owner then ev.engineer = rec.id else table.remove(events, i) end
    end
  end
  -- Cameras and timelapses follow an engineer, not an owner.
  for _, key in ipairs({"cams", "timelapses"}) do
    for _, c in pairs(storage[key] or {}) do
      if c.engineer == nil and c.owner ~= nil then c.engineer = util.first_engineer(c.owner) end
      c.owner = nil
    end
  end
  M.tag_plans()
  storage.schema = M.SCHEMA
end

return M
