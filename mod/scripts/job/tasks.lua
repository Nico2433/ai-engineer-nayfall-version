-- The engineer's task queue: job tool calls (mine, place, give, steps...) queued by the AI or the owner and
-- run one after another by the mod, ahead of keep-busy's build order. Finished tasks ride along with the AI's
-- next turn; a failed task pauses the queue and wakes the AI, and so does the queue running out.
-- A direct job (the owner's or the AI's) puts the running task back at the front; stop pauses the queue.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local names = require("scripts.core.names")
local jobs = require("scripts.job.jobs")
local catalog = require("scripts.net.catalog")
local M = {}

local KEEP_FINISHED = 10 -- finished, failed and cancelled tasks kept for the list
local MAX_QUEUED = 30
local TITLE_MAX = 80

local function queue_of(id)
  storage.tasks = storage.tasks or {}
  local q = storage.tasks[id]
  if not q then
    q = {next_id = 1, list = {}}
    storage.tasks[id] = q
  end
  return q
end

local function find(q, id)
  for i, t in ipairs(q.list) do if t.id == id then return t, i end end
end

local function open(t) return t.status == "queued" or t.status == "running" end

-- Drops the oldest finished tasks beyond KEEP_FINISHED.
local function trim(q)
  local finished = 0
  for i = #q.list, 1, -1 do
    if not open(q.list[i]) then
      finished = finished + 1
      if finished > KEEP_FINISHED then table.remove(q.list, i) end
    end
  end
end

-- What a task looks like to the AI and in the chat window.
local function view(t)
  return {id = t.id, title = t.title, status = t.status, tool = t.tool, by = t.by,
    result = t.result, reason = t.reason}
end

function M.list(id)
  local q = queue_of(id)
  local out = {}
  for _, t in ipairs(q.list) do out[#out + 1] = view(t) end
  return {paused = q.paused or nil, tasks = #out > 0 and out or nil}
end

-- Queue a job tool call. `by`: "ai" or "owner".
function M.add(id, tool, args, title, by)
  if not catalog.QUEUEABLE[tool] then
    util.fail("Only tools that start a job can be queued (not " .. tostring(tool) .. "; follow_me never ends)")
  end
  local q = queue_of(id)
  local queued = 0
  for _, t in ipairs(q.list) do if open(t) then queued = queued + 1 end end
  if queued >= MAX_QUEUED then util.fail("The queue is full (" .. MAX_QUEUED .. " tasks)") end
  -- Shown in the owner's window: no brackets, so it can't carry rich text.
  title = names.clean(title):sub(1, TITLE_MAX)
  if title == "" then title = tool end
  local t = {id = q.next_id, tool = tool, args = type(args) == "table" and args or {}, title = title, by = by or "ai",
    status = "queued", created = game.tick}
  -- (Coordinates of the planet it stands on now: the task is held, not run, while the engineer is on another.)
  local rec = storage.engineers[id]
  t.surface = rec and rec.entity and rec.entity.valid and rec.entity.surface.name or nil
  -- (Who asked: a trip or a memory call made when it runs is theirs, whoever has spoken since.)
  if rec then
    local p, state = util.asking(rec)
    t.asker = state == "guest" and p.index or (state == "lapsed" and -1 or nil)
  end
  q.next_id = q.next_id + 1
  q.list[#q.list + 1] = t
  M.changed(id)
  return view(t)
end

-- Owner and AI controls. `action`: cancel, pause, resume (the queue), clear (every open task),
-- up, down, now (move a task; now puts it first and starts it once the engineer is free).
function M.act(engineer_id, action, id)
  local q = queue_of(engineer_id)
  if action == "pause" then q.paused = true
  elseif action == "resume" then q.paused = nil
  elseif action == "clear" then
    for _, t in ipairs(q.list) do
      if t.status == "queued" then t.status = "cancelled" end
    end
    local rec = storage.engineers[engineer_id]
    if rec and rec.job and rec.job.task then
      local running = find(q, rec.job.task)
      if running then running.status = "cancelled" end
      rec.job.task = nil -- (cancelled above: no interruption bookkeeping)
      jobs.cancel(rec)
    end
    -- (A task whose order waits for its drills: cancelled with it.)
    if rec and rec.starter and rec.starter.task then
      local waiting = find(q, rec.starter.task)
      if waiting then waiting.status = "cancelled" end
      rec.starter = nil
    end
  else
    local t, i = find(q, tonumber(id))
    if not t then util.fail("No task " .. tostring(id)) end
    if action == "cancel" then
      if not open(t) then util.fail("Task " .. t.id .. " is already " .. t.status) end
      local rec = storage.engineers[engineer_id]
      if t.status == "running" and rec and rec.job and rec.job.task == t.id then
        rec.job.task = nil
        jobs.cancel(rec)
      elseif t.status == "running" and rec and rec.starter and rec.starter.task == t.id then
        rec.starter = nil -- (its order waiting for the drills goes with it)
      end
      t.status = "cancelled"
    elseif action == "up" or action == "down" or action == "now" then
      if t.status ~= "queued" then util.fail("Only a queued task can move") end
      table.remove(q.list, i)
      local to = action == "now" and 1 or math.max(1, math.min(#q.list + 1, i + (action == "up" and -1 or 1)))
      table.insert(q.list, to, t)
    else
      util.fail("Unknown action " .. tostring(action))
    end
  end
  trim(q)
  M.changed(engineer_id)
  return M.list(engineer_id)
end

-- Every 30 ticks, after the corpse and before keep-busy's build order: start the next task when the engineer
-- is free (or only doing build-order work, which a task replaces like any request of the owner's).
function M.tick()
  for _, eid in ipairs(util.engineer_order()) do
    local q = (storage.tasks or {})[eid]
    local rec = q and storage.engineers[eid]
    local e = rec and rec.entity
    if q and not q.paused and e and e.valid and not locate.aboard(rec) and not rec.starter and not rec.held_order and (not rec.job or rec.job.auto) then
      for _, t in ipairs(q.list) do
        if t.status == "queued" and (not t.surface or t.surface == e.surface.name) then
          local before = rec.job
          rec.task_asker = {index = t.asker}
          local ok, err = pcall(M.run_tool, eid, t.tool, t.args)
          if not ok then util.unexpected("task " .. t.tool, err) end
          rec.task_asker = nil
          if ok and rec.job and rec.job ~= before then
            t.status = "running"
            rec.job.task = t.id
            util.emit(eid, "task_started", {id = t.id, title = t.title})
          elseif not ok and type(err) == "table" and err.pending and rec.starter then
            -- Drills first (jobs' wait_for_drills): the task runs on with the order, which keeps its id and
            -- finishes it with its own result (autopilot's M.start_order).
            t.status = "running"
            rec.starter.task = t.id
            util.emit(eid, "task_started", {id = t.id, title = t.title})
          elseif ok then
            -- Finished at once (nothing to do): counts as done.
            t.status, t.result = "done", "nothing left to do"
          else
            t.status, t.reason = "failed", type(err) == "table" and err.message or tostring(err)
            q.paused = true
            util.emit(eid, "task_failed", {id = t.id, title = t.title, reason = t.reason, note = "The queue is paused."})
          end
          trim(q)
          M.changed(eid)
          break
        end
      end
    end
  end
end

-- `stop` said while the engineer is dead: the task it was on (still "running", its job gone with the body) goes back to the front,
-- and the queue pauses, so nothing of it starts after the respawn. Returns that task's title, if there was one.
function M.stopped_while_dead(id)
  local q, title = queue_of(id), nil
  for i, t in ipairs(q.list) do
    if t.status == "running" then
      t.status, title = "queued", t.title
      table.remove(q.list, i)
      table.insert(q.list, 1, t)
      break
    end
  end
  for _, t in ipairs(q.list) do
    if t.status == "queued" then q.paused = true break end
  end
  M.changed(id)
  return title
end

-- The task's job ended (jobs.lua's finish).
jobs.on_task_finished = function(rec, job, ok, result)
  local q = queue_of(rec.id)
  local t = find(q, job.task)
  if not t then return end
  if ok then
    t.status, t.result = "done", result
    util.emit(rec.id, "task_done", {id = t.id, title = t.title, result = result})
    local left = false
    for _, other in ipairs(q.list) do if other.status == "queued" then left = true; break end end
    if not left then util.emit(rec.id, "queue_done", {last = t.title}) end
  else
    t.status, t.reason = "failed", result
    q.paused = true
    util.emit(rec.id, "task_failed", {id = t.id, title = t.title, reason = result, note = "The queue is paused."})
  end
  trim(q)
  M.changed(rec.id)
end

-- Whether the task is still running (jobs.task_running, for an order restarted after its drills).
jobs.task_running = function(rec, id)
  local t = find(queue_of(rec.id), id)
  return t ~= nil and t.status == "running"
end

-- A direct job replaced the task's (back to the front of the queue), or stop cancelled it (and pauses the queue).
jobs.on_task_interrupted = function(rec, job, stopped)
  local q = queue_of(rec.id)
  local t, i = find(q, job.task)
  if not t then return end
  t.status = "queued"
  table.remove(q.list, i)
  table.insert(q.list, 1, t)
  if stopped then q.paused = true end
  M.changed(rec.id)
end

-- Set by tools.lua (which requires this file): runs a tool call for engineer `id`, as the app's `tool` op does.
M.run_tool = nil

-- Set by gui.lua: redraw the owner's task list.
M.on_changed = nil
function M.changed(id)
  if M.on_changed then M.on_changed(id) end
end

return M
