-- The engineer's task queue: job tool calls (mine, place, give, steps...) queued by the AI or the owner and
-- run one after another by the mod, ahead of keep-busy's build order. Finished tasks ride along with the AI's
-- next turn; a failed task pauses the queue and wakes the AI, and so does the queue running out.
-- A direct job (the owner's or the AI's) puts the running task back at the front; stop pauses the queue.
local util = require("scripts.core.util")
local names = require("scripts.core.names")
local jobs = require("scripts.job.jobs")
local catalog = require("scripts.core.catalog")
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

-- What a task looks like to the AI and in the chat window. (`on`: one held for the planet it was asked for on, while the engineer isn't there.)
local function view(t, here)
  return {id = t.id, title = t.title, status = t.status, tool = t.tool, by = t.by, on = here and t.surface ~= here and t.status == "queued" and t.surface or nil,
    result = t.result, reason = t.reason}
end

function M.list(id)
  local q, e = queue_of(id), (storage.engineers[id] or {}).entity
  local out, here = {}, e and e.valid and e.surface.name or nil
  for _, t in ipairs(q.list) do out[#out + 1] = view(t, here) end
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
    local rec = storage.engineers[engineer_id]
    for _, t in ipairs(q.list) do
      if open(t) then
        t.status = "cancelled"
        if rec then jobs.drop_task(rec, t.id) end
      end
    end
  else
    if (action == "cancel" or action == "up" or action == "down" or action == "now") and id == nil then
      util.fail(action .. " needs id: the task's (action list shows them)")
    end
    local t, i = find(q, tonumber(id))
    if not t then util.fail("No task " .. tostring(id)) end
    if action == "cancel" then
      if not open(t) then util.fail("Task " .. t.id .. " is already " .. t.status) end
      local rec = storage.engineers[engineer_id]
      t.status = "cancelled"
      if rec then jobs.drop_task(rec, t.id) end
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

function jobs.queue_paused(rec)
  local q = (storage.tasks or {})[rec.id]
  return q ~= nil and q.paused == true
end

-- Whether a task waits to start where the engineer is (`anywhere`: or for another planet), the queue not paused: jobs_break asks.
function jobs.queued(rec, anywhere)
  local q = (storage.tasks or {})[rec.id]
  if not q or q.paused then return false end
  for _, t in ipairs(q.list) do
    if t.status == "queued" and (anywhere or not t.surface or t.surface == rec.entity.surface.name) then return true end
  end
  return false
end

-- Every 30 ticks: start the next task when jobs_break gives the queue the engineer.
function M.tick()
  util.each_engineer("the task queue", function(_, eid)
    local q = (storage.tasks or {})[eid]
    local rec = q and storage.engineers[eid]
    local e = rec and rec.entity
    if q and e and e.valid and jobs.may_break(rec, "queue") then
      local held, here
      for _, t in ipairs(q.list) do
        if t.status == "queued" then
          if not t.surface or t.surface == e.surface.name then here = true else held = held or t end
        end
      end
      -- (Nothing to start here and something kept for another planet: said once, not left unsaid.)
      if held and not here and not rec.job and q.held_told ~= held.id then
        q.held_told = held.id
        util.emit(eid, "queue_waiting", {note = "The queued task \"" .. held.title .. "\" waits until I'm on " .. held.surface ..
          ", where it was asked for; travel there, or cancel it."})
      end
      for _, t in ipairs(q.list) do
        if t.status == "queued" and (not t.surface or t.surface == e.surface.name) then
          local before = rec.job
          rec.task_asker = {index = t.asker}
          local ok, err = util.try(M.run_tool, eid, t.tool, t.args)
          if not ok then util.unexpected("task " .. t.tool, err) end
          rec.task_asker = nil
          if ok and rec.job and rec.job ~= before then
            t.status = "running"
            jobs.give_task(rec, t.id)
            util.emit(eid, "task_started", {id = t.id, title = t.title})
          elseif not ok and type(err) == "table" and err.pending and rec.starter then
            -- Drills first (jobs' wait_for_drills): the task runs on with the order, which keeps its id and
            -- finishes it with its own result (autopilot's M.start_order).
            t.status = "running"
            rec.starter.task = t.id
            util.emit(eid, "task_started", {id = t.id, title = t.title})
          elseif ok then
            -- Answered without a job (robots build it, a corpse is forgotten): the task ends as any other does, with that answer.
            jobs.on_task_finished(rec, {task = t.id}, true, err)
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
  end)
end

-- Puts task `t` (number `i`) back at the front of the queue, to be started again.
local function put_back(q, t, i)
  t.status = "queued"
  table.remove(q.list, i)
  table.insert(q.list, 1, t)
end

-- `stop` (jobs.on_stopped, and the tool's own call for a dead engineer): the queue pauses, so no task waiting in it starts. Returns the
-- title of the one that would have, if there is one.
function M.stopped_while_dead(id)
  local q = queue_of(id)
  M.settle(id)
  for _, t in ipairs(q.list) do
    if t.status == "queued" then
      q.paused = true
      M.changed(id)
      return t.title
    end
  end
end

-- A task said to be running that nothing the engineer is at carries (a save from before 0.2.80 can have them) waits at the front again.
function M.settle(id)
  local q, rec = queue_of(id), storage.engineers[id]
  for i, t in ipairs(q.list) do
    if t.status == "running" and not (rec and jobs.carries(rec, t.id)) then
      put_back(q, t, i)
      q.paused = true
    end
  end
end

function M.migrate()
  for _, id in ipairs(util.engineer_order()) do
    -- (Until 0.2.80 the arming before a clear carried the clear's task.)
    local rec = storage.engineers[id]
    local first = rec.job and rec.job.aside or rec.job
    if first and first.task and first.then_job and first.then_job.kind == "clear" then
      first.then_job.task, first.task = first.then_job.task or first.task, nil
    end
    if (storage.tasks or {})[id] then M.settle(id) end
  end
end

-- A surface deleted or cleared: what was asked for there can't be done any more. (The queue goes on with the rest.)
function M.forget_surface(_, name)
  for _, id in ipairs(util.engineer_order()) do
    local q, ended = (storage.tasks or {})[id], false
    for _, t in ipairs(q and q.list or {}) do
      if t.surface == name and open(t) then
        jobs.drop_task(storage.engineers[id], t.id)
        t.status, t.reason, ended = "failed", name .. ", where it was to be done, isn't there any more", true
        util.emit(id, "task_failed", {id = t.id, title = t.title, reason = t.reason})
      end
    end
    if ended then
      trim(q)
      M.changed(id)
    end
  end
end

-- A removed player's queued tasks: whoever gets their index next hasn't asked for them.
function M.forget_player(index)
  for _, q in pairs(storage.tasks or {}) do
    for _, t in ipairs(q.list) do
      if t.asker == index then t.asker = -1 end
    end
  end
end

-- The task's job ended (jobs.lua's finish).
jobs.on_task_finished = function(rec, job, ok, result)
  local q = queue_of(rec.id)
  local t = find(q, job.task)
  if not (t and open(t)) then return end
  -- (Marked only once it is told: a fault before that leaves it "running", and on_task_lost says it failed.)
  if ok then
    util.emit(rec.id, "task_done", {id = t.id, title = t.title, result = result})
    t.status, t.result = "done", result
    local left = false
    for _, other in ipairs(q.list) do if other.status == "queued" then left = true; break end end
    if not left then util.emit(rec.id, "queue_done", {last = t.title}) end
  else
    q.paused = true
    util.emit(rec.id, "task_failed", {id = t.id, title = t.title, reason = result, note = "The queue is paused."})
    t.status, t.reason = "failed", result
  end
  trim(q)
  M.changed(rec.id)
end

-- The ending of task `id`'s job raised: if nobody was told how it ended, it failed.
jobs.on_task_lost = function(rec, id, why)
  local t = find(queue_of(rec.id), id)
  if t and t.status == "running" then jobs.on_task_finished(rec, {task = id}, false, "its ending went wrong: " .. why) end
end

-- Whether the task is still running (jobs.task_running, for an order restarted after its drills).
jobs.task_running = function(rec, id)
  local t = find(queue_of(rec.id), id)
  return t ~= nil and t.status == "running"
end

jobs.on_stopped = function(rec)
  return (storage.tasks or {})[rec.id] and M.stopped_while_dead(rec.id) or nil
end

-- A direct job replaced the task's (back to the front of the queue), or stop cancelled it (and pauses the queue).
jobs.on_task_interrupted = function(rec, job, stopped)
  local q = queue_of(rec.id)
  local t, i = find(q, job.task)
  if not (t and t.status == "running") then return end
  put_back(q, t, i)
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
