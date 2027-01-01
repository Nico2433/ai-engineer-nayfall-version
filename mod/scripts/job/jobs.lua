-- Long-running engineer work (walking, mining, building, transfers), advanced every tick.
-- Each engineer runs at most one job; starting a new one replaces the old. When a job ends
-- the helper app is told through an event, so the AI never has to poll.
-- This file is the facade: the engine (start/cancel/resume/describe/finish/tick) and the kinds registry. Its table is
-- job/jobs_shared.lua's `facade`, which the parts (job/jobs_*.lua) and the kinds (job/kind_*.lua) fill in as they load, so a
-- hook other files set on it (on_placed, place_guard, ...) is read through it at call time.
-- Same modules, same order as before the split (load order matters for modules that stub each other).
require("scripts.core.util")
require("scripts.core.where")
require("scripts.core.containers")
require("scripts.crew.engineer")
require("scripts.crew.triggers")
require("scripts.ui.gui")
require("scripts.knowledge.sources")
require("scripts.knowledge.reach")
require("scripts.compat.loader")
require("scripts.knowledge.imports")
require("scripts.crew.memory")
require("scripts.crew.marks")

local shared = require("scripts.job.jobs_shared")
local crafts = require("scripts.crew.crafts")
local sorted = require("scripts.core.sorted")
local M = shared.facade
local kinds = shared.kinds
local state = shared.state
local util = require("scripts.core.util")
local words = require("scripts.words.init")
local geometry = require("scripts.core.geometry")
local gone = require("scripts.core.gone")
local chain = require("scripts.core.job_chain")
local shut_in = require("scripts.job.shut_in")
local engineer = require("scripts.crew.engineer")
local churn = require("scripts.knowledge.churn")

-- Parts, in dependency order (each requires what it uses; none requires this file).
require("scripts.job.jobs_walking")
require("scripts.job.jobs_find")
require("scripts.job.jobs_policy")
require("scripts.job.jobs_gather")
require("scripts.job.jobs_machines")
require("scripts.job.jobs_supply")
require("scripts.job.jobs_own_stock")
require("scripts.job.jobs_place_spot")
require("scripts.job.jobs_ghost_rules")
require("scripts.job.jobs_chests")
require("scripts.job.jobs_group")
require("scripts.job.jobs_making")
require("scripts.job.jobs_break")

-- The kinds, registered explicitly in the order they always had.
kinds.walk = require("scripts.job.kind_walk").kind_walk
kinds.recover = require("scripts.job.kind_recover").kind_recover
kinds.follow = require("scripts.job.kind_walk").kind_follow
kinds.mine = require("scripts.job.kind_mine").kind_mine
kinds.supply = require("scripts.job.jobs_supply").kind_supply
kinds.collect = require("scripts.job.jobs_own_stock").kind_collect
kinds.place = require("scripts.job.kind_place").kind_place
kinds.pickup = require("scripts.job.kind_pickup").kind_pickup
kinds.order_supply = require("scripts.job.jobs_chests").kind_order_supply
M.named_hold = require("scripts.job.jobs_chests").named_hold
kinds.insert = require("scripts.job.kind_insert").kind_insert
kinds.craft = require("scripts.job.kind_craft").kind_craft
kinds.give = require("scripts.job.kind_give").kind_give
kinds.come = require("scripts.job.kind_walk").kind_come
kinds.take = require("scripts.job.kind_take").kind_take
kinds.ghosts = require("scripts.job.kind_ghosts").kind_ghosts
kinds.unmark = require("scripts.job.kind_deconstruct").kind_unmark
kinds.steps = require("scripts.job.kind_steps").kind_steps
kinds.fetch_craft = require("scripts.job.kind_fetch_craft").kind_fetch_craft
kinds.travel = require("scripts.job.kind_travel").kind_travel
M.kinds = kinds -- (tests: test:game times the ghost job's ticks)

---------------------------------------------------------------------------

-- `auto`: keep-busy's build order started it (see autopilot.lua); its end doesn't wake the AI.
-- A ring of the last job changes (tick, what happened, who asked, the job's kind): a job that vanishes shows in it. Dumped by the tests.
-- What a kind left going stops (a remote-driven car keeps its last riding_state), for the job and its `current`; nothing else is touched.
function M.stop_moving(job)
  local kind = job and job.kind and kinds[job.kind]
  if kind and kind.release then kind.release(job) end
  if job and type(job.current) == "table" and job.current.kind then M.stop_moving(job.current) end
end

-- `job` (a table with its `kind`) is done now, over what the engineer is at: that is logged under `tag`, what it left moving stopped (its
-- siege filters stay), and it waits in `job[place]` ("aside" when not said, core/job_chain.lua) until `job` ends (M.go_on).
function M.over(rec, tag, job, place)
  local under = rec.job
  M.log(rec, tag, under or job)
  if under then
    M.stop_moving(under)
    under.waits_from = game.tick
  end
  job[place or "aside"] = under
  if rec.entity and rec.entity.valid then job.on_surface = job.on_surface or rec.entity.surface.index end
  engineer.halt(rec)
  rec.job = job
  return job
end

-- `gone` and all that waits on it give their place to a newer order (nil: none): released, their tasks back in the queue.
local function drop(rec, gone)
  if not gone then return end
  for _, job in ipairs(chain.jobs({job = gone})) do
    M.release(job)
    M.give_back(rec, job)
    if job.task and M.on_task_interrupted then M.on_task_interrupted(rec, job, false) end
  end
end

-- The same, where one of `job`'s kind that stands there already gives way to it: one waits at a time. Returns that one, and what both stood over.
function M.over_again(rec, tag, job)
  local before = rec.job
  if not (before and before.kind == job.kind) then before = nil end
  if before then
    rec.job, before.aside = before.aside, nil
    drop(rec, before)
  end
  local under = rec.job
  M.over(rec, tag, job)
  return before, under
end

-- `job`, made but not started, waits behind `first` and goes on when that ends (core/job_chain.lua).
function M.wait_behind(first, job)
  job.waits_from = game.tick
  first.then_job = job
end

-- `job` makes way for what `fn` starts. A job it started has `job`'s queued task and what waited behind `job`, and ends what `job` stood
-- over, as any new job does; with none started, `job` stands as it did. Returns the new job (or nil) and `fn`'s two results (`fn` mustn't raise).
function M.hand_over(rec, job, fn)
  local behind, under = job.then_job, job.aside
  local waits = under and under.then_job
  rec.job, job.then_job = under, nil
  local ok, out = fn()
  local new = rec.job
  if new and new == under and under.then_job ~= waits then
    M.resume(rec, under) -- (an arming, and what it started waits behind that)
  elseif new == under then
    rec.job, job.then_job = job, behind
    return nil, ok, out
  end
  -- (The task is the new job's, or that of the clear that waits behind it.)
  if job.task then M.give_task(rec, job.task) end
  local last = new
  while last.then_job do last = last.then_job end
  if behind then M.wait_behind(last, behind) end
  return new, ok, out
end

-- What waited for a job that ended goes on, its queued task with it.
function M.go_on(rec, job)
  if job and rec.job == nil then M.resume(rec, job) end
end

-- The job it is at is dropped without a word, what it was for being gone; what waited under it goes on (with a body to do it).
function M.abandon(rec)
  local job = rec.job
  M.release(job)
  rec.job = nil
  if not (rec.entity and rec.entity.valid) then return end
  engineer.halt(rec)
  M.go_on(rec, job.aside)
end

-- The order it is at is held while a refuelling trip for it runs, and taken back at the trip's end (returned, when there still is one).
function M.hold_order(rec)
  rec.job.waits_from = game.tick
  rec.job, rec.held_order = nil, rec.job
end
function M.take_back(rec)
  local held = rec.held_order
  rec.held_order = nil
  if held and not rec.job then
    M.resume(rec, held)
    return held
  end
end

-- What a job holds in the world goes back wherever it ends: done, failed, cancelled, replaced, the engineer dead.
function M.release(job)
  M.stop_moving(job)
  -- (What a kind holds as long as the job lasts, waiting or not, goes back now.)
  local kind = job and job.kind and kinds[job.kind]
  if kind and kind.ended then kind.ended(job) end
end

function M.log(rec, tag, job)
  local log = storage.job_log or {}
  storage.job_log = log
  local ok, info = pcall(debug.getinfo, 3, "Sl")
  local at = ok and info and ((info.short_src or "?"):match("([%w_]+)%.lua$") or "?") .. ":" .. tostring(info.currentline) or "?"
  log[#log + 1] = game.tick .. " " .. tag .. " " .. tostring(job and job.kind) .. " from " .. at
  if #log > 60 then table.remove(log, 1) end
end

-- What it does on its own account, over or beside what it was asked.
local OWN = {evade = true, shelter = true, sally = true, upkeep = true, kit = true, repair = true}

-- The order the engineer is at, wherever it waits: not what it does for itself over it, nor the arming before it. Nil: nothing asked.
function M.asked(rec)
  return (chain.find(rec, function(job) return not (job.auto or job.quiet or job.block or OWN[job.defense] or job.then_job) end))
end

-- Things it is to see to when idle, by the name of their list in `rec.defense`: added to what is on it.
function M.owe(rec, name, what)
  rec.defense = rec.defense or {}
  local on = rec.defense[name]
  if not on then rec.defense[name] = what return end
  if on.from and what.from then
    for _, x in ipairs(what.from) do on.from[#on.from + 1] = x end
    return
  end
  for k, v in pairs(what) do if on[k] == nil then on[k] = v end end
end

-- A cut isn't a try: what a job took off such a list when it began (`job.owed`, by the list's name) is on it again, but for what its steps
-- have done (`step.owes`: the entry of `from` a step is for).
function M.give_back(rec, job)
  for name, what in pairs(job.owed or {}) do
    if what.from then
      what.from = {}
      for i = job.current and job.index or job.index + 1, #job.steps do what.from[#what.from + 1] = job.steps[i].owes end
    end
    if not what.from or what.from[1] then M.owe(rec, name, what) end
  end
end

-- A clear cut short leaves the turrets it put down standing: a Stop leaves everything as it is, and no order of the mod's goes for them.
-- They are counted as it is cut (a kind names what it put down: `put_down`), for whoever cut it to say in that tick (`M.cut_turrets`).
local function note_turrets(rec, all)
  local clearing, n, first = false, 0, nil
  for _, job in ipairs(all) do
    clearing = clearing or job.kind == "clear"
    local put = (kinds[job.kind or ""] or {}).put_down
    for _, t in ipairs(put and put(job) or {}) do
      if t.valid then n, first = n + 1, first or t end
    end
  end
  if clearing and first then rec.cut_turrets = {tick = game.tick, n = n, at = util.pos(first.position), surface = first.surface.name} end
end
-- What was cut this tick (nil: no turrets left), and the sentence that says it to the model.
function M.cut_turrets(rec)
  local cut = rec.cut_turrets
  if not (cut and cut.tick == game.tick) then return nil end
  return cut, cut.n .. " of my turrets stay by " .. geometry.short_text(cut.at) .. " with their ammo, where the clear was cut: I don't fetch them by myself."
end

-- The one way everything the engineer is at ends (the job, what waits under or behind it, the held order unless `keep_held`): what each set
-- on the world goes back, and a queued task goes back to the front of its queue, the queue paused when `stopped`.
local function end_all(rec, stopped, keep_held)
  local held = keep_held and rec.held_order or nil
  if held then rec.held_order = nil end
  local all = chain.jobs(rec)
  note_turrets(rec, all)
  for _, job in ipairs(all) do
    M.release(job)
    if not stopped then M.give_back(rec, job) end
    -- (A hung block's job that didn't run to its end: the block reads it, and doesn't count the try.)
    if job.block then rec.last_end = {tick = game.tick, kind = job.kind, ok = false, block = job.block, cut = true} end
    if job.task and M.on_task_interrupted then M.on_task_interrupted(rec, job, stopped) end
  end
  rec.job, rec.held_order = nil, held
end

-- Its body is gone (it died, a script took it, its ship was lost): all it was at ended with it. Returns the order it was asked for, to be
-- told; a queued task waits at the front of its queue, paused: what comes next is for whoever reads why.
function M.lost(rec)
  local asked = M.asked(rec)
  local down = shut_in.lost(rec)
  end_all(rec, true)
  -- (What comes next is for whoever reads why: a task waiting behind a cut order doesn't start by itself on the new body. Only its own
  -- work cut: nothing of the player's was, and the queue goes on.)
  local waiting = asked and M.on_stopped and M.on_stopped(rec)
  if asked then asked.freed, asked.queue_paused = down, waiting and true or nil end
  crafts.reset(rec) -- (the craft queue went with the body too)
  return asked
end
local engineer_body = require("scripts.crew.engineer_body")
local stopped = require("scripts.crew.stopped")
engineer_body.lost_job = M.lost

-- `whose`: a build order's own info, or {block = id}: a hung block's job, told to nobody but that block. `waiting`: a job
-- that needs this one done first (it goes on after it).
function M.start(rec, kind, args, whose, waiting)
  local block = whose and whose.block
  local auto = not block and whose or nil
  local itself = whose ~= nil or args ~= nil and args.defense ~= nil
  local job = util.during(state, "starting_itself", itself, util.during, state, "starting_auto", auto ~= nil, kinds[kind].start, rec, args)
  -- Every job but the drive job is done on foot (vehicle.lua).
  if kind ~= "drive" then engineer.leave_vehicle(rec) end
  local replaced = M.asked(rec) or rec.job
  if waiting and rec.job == waiting then rec.job, replaced = nil, nil end
  -- (All of it, a set-aside order too: a queued task goes back to the queue. An order held for the trip that starts here stays.)
  end_all(rec, false, auto ~= nil)
  engineer.halt(rec)
  job.then_job = waiting
  if waiting then waiting.waits_from = game.tick end
  job.kind, job.block, job.begun = kind, block, game.tick
  -- (An order's, read now: its ticks run as whoever gave it.)
  if not itself then job.asker = util.asker(rec) end
  job.on_surface = rec.entity.surface.index
  if auto then
    job.auto = auto
    job.describe = "build order: " .. job.describe
  end
  M.log(rec, "start", job)
  rec.job = job
  return {started = job.describe, replaced = replaced and replaced.describe, warning = job.warning}
end

-- A save from before holds as plain steps a list that now has a kind of its own: it takes the kind that says it `was` that list.
function M.migrate_lists()
  for _, id in ipairs(util.engineer_order()) do
    for _, job in ipairs(chain.jobs(storage.engineers[id])) do
      for name, kind in pairs(job.kind == "steps" and kinds or {}) do
        local was = kind.was
        if was and job.defense == was.tag and (not was.holds or job[was.holds]) then job.kind = name end
      end
    end
  end
end

-- The arming under way, wherever it waits (nil: none): what an order waits behind.
function M.arming(rec) return chain.find(rec, function(job) return job.defense == "arm" end) end
-- Whether what it is at now is a clear: what goes up meanwhile is the clear's (combat/guards.placed).
function M.clearing(rec) return rec.job ~= nil and rec.job.kind == "clear" end

-- A job asked for while `defense arm` is still fetching the loadout (a job of its own, from the chests) doesn't replace it: it waits and
-- goes on once armed (defense_fortify's finish resumes `then_job`, as `clear` does). Anything else starts at once, as `start`.
function M.start_after(rec, kind, args)
  -- (Wherever the arming waits: under an evade too.)
  local arming = M.arming(rec)
  if not arming then return M.start(rec, kind, args) end
  local ok, job = pcall(kinds[kind].start, rec, args)
  if not ok then error(job, 0) end
  job.kind, job.waits_from, job.on_surface = kind, game.tick, rec.entity.surface.index
  job.asker = util.asker(rec)
  -- (What waited behind the arming gives its place up, as to any newer order; the arming goes on.)
  local old = arming.then_job
  drop(rec, old)
  arming.then_job = job
  return {started = job.describe, warning = job.warning, after = arming.describe, replaced = old and old.describe, note = "Armed first (" .. arming.describe .. " is still running): " ..
    job.describe .. " begins once it's done. Don't repeat the order."}
end

-- An order waiting for its drills (rec.starter) is dropped: Stop, new chat. A queued task it carries goes back
-- to the front of its queue, the queue paused when stopped, as for a running task's job (tasks.lua).
function M.drop_starter(rec, stopped)
  local st = rec.starter
  rec.starter = nil
  M.clear_direct(rec)
  if st and st.task and M.on_task_interrupted then M.on_task_interrupted(rec, {task = st.task}, stopped) end
end

-- What it is at ends, with all that waits on it; stopping a queued task pauses the queue (stop means stop), the task back at its front.
-- Returns what was asked, in words.
function M.cancel(rec)
  local had = M.asked(rec) or rec.job
  M.log(rec, "cancel", rec.job)
  end_all(rec, true)
  engineer.halt(rec)
  return had and had.describe
end

-- Stop, new chat, removal: that, and an order still waiting for its drills.
-- `by`: whose word holds what it does by itself from now on (crew/stopped's). Nil: none (the model ending what is being done under the
-- autopilot, a removal, a new chat).
function M.stop(rec, by)
  if by then stopped.hold(rec, by) end
  local st, had = rec.starter, M.cancel(rec)
  if st then
    M.drop_starter(rec, true)
    if st.order then had = "building the drills for the " .. st.order.kind .. " of " .. tostring(st.order.args.item) end
  end
  -- (Stop means stop: a task waiting in the queue doesn't start either, whoever's order was running.)
  if M.on_stopped then M.on_stopped(rec) end
  return had
end

-- The first job `fn` says yes to is dropped from wherever it waits, and nothing else: an evade over it goes on, with nothing to go back to.
-- Returns it.
function M.drop_where(rec, fn)
  local function take_out(job, holder, key)
    if key == "then_job" then
      holder.then_job = nil
      -- (A clear's arming is for the clear; the one before a follow or a come was asked for by itself.)
      return job.kind == "clear" and take_out(chain.find(rec, function(j) return j == holder end))
    end
    if key == "job" then return M.cancel(rec) end
    M.release(job)
    holder[key] = nil
    local trip = key == "held_order" and rec.job
    if trip and trip.auto and trip.auto.held_order then M.cancel(rec) end
  end
  local job, holder, key = chain.find(rec, fn)
  if job then take_out(job, holder, key) end
  return job
end

-- Queued task `id` was cancelled: the order that carries it goes.
function M.drop_task(rec, id)
  if rec.starter and rec.starter.task == id then rec.starter = nil end
  M.drop_where(rec, function(job)
    if job.task ~= id then return false end
    job.task = nil
    return true
  end)
end

-- Goal `id` was cancelled, paused or changed: its own job goes, and (`steps`) one keep-busy does to get it going.
function M.drop_goal(rec, id, steps)
  return M.drop_where(rec, function(job)
    local auto = job.auto
    return auto ~= nil and (auto.goal_id == id or (steps == true and auto.for_goal == id))
  end)
end

-- Whether something the engineer is at carries queued task `id`.
function M.carries(rec, id)
  return rec.starter and rec.starter.task == id or chain.find(rec, function(j) return j.task == id end) ~= nil
end

-- Queued task `id` is the order just started: the one behind an arming, not the arming.
function M.give_task(rec, id)
  local job = rec.job
  while job.then_job do job = job.then_job end
  job.task = id
end

-- What waited behind a job that failed won't be done: its task fails, else it is named as lost.
function M.fail_waiting(rec, job, reason)
  M.release(job)
  if job.task and M.on_task_finished then M.on_task_finished(rec, job, false, reason)
  else util.emit(rec.id, "job_failed", {job = job.describe or "the job that waited", reason = reason}) end
end

-- The clocks of a job: the fields of it, and of its steps, that hold a tick something is counted from. A cut isn't a try, so none of them
-- counts the time a job waited: "again", what is being waited for is waited for anew (the field is set when it is next looked at); "now", the
-- same for one that must be there; "on", the whole of it has a limit, and the time away is not in it; "left", it holds whatever the job did
-- meanwhile (how old a look is, since when somebody is gone). `check` asks that every tick a job keeps is named here.
local CLOCKS = {
  since = "again", stalled_since = "again", waiting_since = "again", wait_from = "again",
  blocked_since = "again", hatch = "again", way_since = "again", planned = "again", reaching = "again",
  progress_at = "now", gave_at = "now", watched_since = "now", making_since = "now", mining_since = "now", aside_since = "now", going_since = "now",
  last_shot = "now",
  started = "on", began = "on", collect_since = "on", round_at = "on", under_since = "on", stood_since = "on", watch = "on",
  tick = "left", begun = "left", checked = "left", best_tick = "left", begun = "left", released = "left", away = "left", robots_since = "left", created = "left", asked = "left",
  at = "left", first = "left", last = "left", reserve_since = "left", -- (what the robots have had in hand: jobs_ghost_rules)
}
-- (A fight's are all of the second kind: the time a group, a siege or a look round may take.)
local FIGHT_CLOCKS = {progress = true, fell_at = true, guard_since = true, quiet_since = true, home_since = true, clearing = true, linger = true,
  reload_since = true}
-- (Jobs of their own, whose it is, and records of what refused: the `walk` there is why, no walk under way.)
local NOT_ITS = {aside = true, aside_upkeep = true, then_job = true, auto = true, skipped = true, unreached = true}

-- Picks up a job that was set aside: its walks start over from where the engineer is now, and its clocks don't count the time it waited.
function M.resume(rec, job)
  local seen, fight = {}, job.kind == "clear"
  local away = game.tick - (job.waits_from or game.tick)
  job.waits_from = nil
  local function reset(t)
    if seen[t] then return end
    seen[t] = true
    t.walk = nil
    for k, v in pairs(t) do
      local how = CLOCKS[k]
      if type(v) == "table" then
        if not NOT_ITS[k] then reset(v) end
      elseif type(v) ~= "number" or how == "left" then -- (no tick, or none a cut changes)
      elseif how == "on" or fight and (how or FIGHT_CLOCKS[k]) then t[k] = v + away
      elseif how then t[k] = how == "now" and game.tick or nil end
    end
  end
  reset(job)
  M.log(rec, "resume", job)
  engineer.halt(rec)
  rec.job = job
end

function M.describe(rec)
  local job = rec.job
  if not job then return nil end
  -- (`shows`: a list with a kind of its own for its end reads as the list it is.)
  local d = {kind = kinds[job.kind] and kinds[job.kind].shows or job.kind, doing = job.describe}
  if job.steps then
    -- (A step not yet started that waits for its item is the one after `index`.)
    d.doing = "step " .. math.max(job.index + (job.waiting and 1 or 0), 1) .. " of " .. #job.steps ..
      (job.current and (": " .. job.current.describe) or job.waiting and (": " .. job.waiting) or "")
    job = job.current or {}
  end
  -- (What it stands waiting for, however deep in it.)
  local at = job.obtain and job.obtain.collect and job.obtain or job
  while at.making or at.current do at = at.making or at.current end
  local m = at.wait_from and at.item and (at.collect and at.collect[1] or at.target)
  if m and m.valid then d.doing = d.doing .. ", waiting for " .. at.item .. " at the " .. m.name .. " at " .. geometry.short_text(m.position) end
  if job.kind == "mine" then
    d.wanted = job.every and "all" or job.wanted
    d.done = job.item and (rec.entity.get_item_count(job.item) - job.start_count) or job.mined
  end
  return d
end

-- A vehicle it drove destroyed `entity` of its force's: gone with the blow, so on no repair list. Kept by name and place for a job's
-- end to say.
function M.note_broke(rec, entity)
  local war = rec.defense or {}
  rec.defense = war
  war.broke = war.broke or {}
  war.broke[#war.broke + 1] = {name = entity.name, x = entity.position.x, y = entity.position.y}
end

local function end_job(rec, job, ok, result)
  local churned = churn.judge(rec, job, ok)
  if churned then ok, result, job.no = false, churned, nil end
  M.log(rec, ok and "done" or "failed", job)
  -- (A clear ended from outside its own tick, on another surface or with what it was about gone, says the turrets it leaves.)
  if not ok and job.kind == "clear" then
    note_turrets(rec, {job})
    local _, left = M.cut_turrets(rec)
    if left then result = (type(result) == "table" and result.message or tostring(result)) .. ". " .. left end
  end
  M.release(job)
  rec.job = nil
  -- (How the last job ended, for a status or a post-mortem: kind, whether it worked, why not.)
  rec.last_end = {tick = game.tick, kind = job.kind, ok = ok, block = job.block, churned = churned ~= nil or nil, why = (not ok) and tostring(type(result) == "table" and result.message or result):sub(1, 200) or nil}
  engineer.halt(rec)
  if ok and job.freed and type(result) == "table" then result.freed = job.freed end
  if ok and job.not_all_read and type(result) == "table" then result.not_all_read = job.not_all_read end
  if not ok and job.freed then result = (type(result) == "table" and result.message or tostring(result)) .. ". " .. job.freed end
  if ok and job.teleported and type(result) == "table" then
    util.by_script(result, "teleported " .. job.teleported .. " tiles when stuck (setting ai-engineer-teleport-when-stuck), not walked all the way")
  end
  if job.loose then
    local said = words.say({code = "took_loose", at = sorted.keys(job.loose)})
    if type(result) == "table" then result.from_loose_chests = said else result = tostring(result) .. ". " .. said end
  end
  if job.auto then
    if M.on_auto_finished then M.on_auto_finished(rec, job, ok, result) end
    return
  end
  -- (A hung block's: no word to the model, its goal speaks for it; the block reads `last_end` at its next step.)
  if job.block then return end
  -- A kind of its own may end quietly or with its own record: true when it said it all.
  local own = kinds[job.kind] and kinds[job.kind].finished
  if own and own(rec, job, ok, result) then
    -- (A queued one: its task goes on with what it started next (the turrets round a gun), else ends with it.)
    if job.task and rec.job and not rec.job.auto then M.give_task(rec, job.task)
    elseif job.task and M.on_task_finished then M.on_task_finished(rec, job, ok, result) end
    return
  end
  -- What a vehicle it drove destroyed, said with the end of a job that is told, arrived or not (the ends above tell the model nothing).
  local broke = rec.defense and rec.defense.broke
  if broke then
    rec.defense.broke = nil
    local said = words.say({code = "vehicle_broke", things = broke})
    if not ok then result = (type(result) == "table" and result.message or tostring(result)) .. ". " .. said
    else
      if type(result) ~= "table" then result = {done = result} end
      result.destroyed = said
    end
  end
  if job.task and M.on_task_finished then return M.on_task_finished(rec, job, ok, result) end
  util.emit(rec.id, ok and "job_done" or "job_failed",
    {job = job.describe, result = ok and result or nil, reason = (not ok) and result or nil,
      again = not ok and job.no and (job.no.code == "making" or job.no.code == "growing") or nil})
end

local function finish(rec, job, ok, result)
  if rec.job ~= job then return end
  local fine, err = util.try(end_job, rec, job, ok, result)
  if fine then
    -- (`gives_back`: what such a job stood over goes on, but for what waited behind it having taken its place.)
    if kinds[job.kind] and kinds[job.kind].gives_back then
      if job.then_job and rec.job == job.then_job then drop(rec, job.aside) else M.go_on(rec, job.aside) end
    end
    return
  end
  -- (A fault of ours in the ending: the task it was doing would stay "running" for good, with nobody told.)
  if rec.job == job then rec.job = nil end
  if job.task and M.on_task_lost then M.on_task_lost(rec, job.task, util.words(err)) end
  error(err, 0)
end
M.finish = finish

-- After a change of mods: a job that is about something gone ends with the reason, as one that failed; what it had set aside goes on.
function M.forget_missing()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local function why(name) return name .. " isn't in this game any more: the mod it came from was removed or changed" end
    for _, key in ipairs({"held_order", "starter"}) do
      local waiting = rec[key]
      local name = waiting and gone.named(waiting)
      if name then
        rec[key] = nil
        M.fail_waiting(rec, waiting, why(name))
      end
    end
    while rec.job do
      local job = rec.job
      local name = gone.named(job)
      if not name then break end
      if rec.entity and rec.entity.valid then finish(rec, job, false, why(name)) end
      if rec.job == job then rec.job = nil end
    end
  end
end

-- The one list of what goes on though the engineer isn't on the surface the job was started on: the trip itself, the walk back to
-- its corpses (kind_recover looks at theirs) and vehicles sent by remote, which drive by themselves. (Follow and come: left_behind.)
local function goes_elsewhere(job)
  return job.kind == "travel" or job.kind == "recover" or job.kind == "drive" and (job.remote or job.members) and true or false
end

-- Why a job can't go on where the engineer is now, or nil. The places and entities it holds are of the surface it was started on: a
-- death's new body, a rocket or another mod's portal may have taken the engineer off it.
local function left_behind(job, surface)
  job.on_surface = job.on_surface or surface.index -- (a job from an old save)
  if job.on_surface == surface.index or goes_elsewhere(job) then return nil end
  -- (Following or coming to somebody holds nothing of a surface: it goes on here, and waits for them if they aren't here.)
  if job.kind == "follow" or job.kind == "come" then
    job.on_surface, job.walk = surface.index, nil
    return nil
  end
  local was = game.surfaces[job.on_surface]
  return "I was " .. job.describe .. " on " .. (was and was.name or "a surface that is gone") .. " and I'm on " .. surface.name ..
    " now: nothing of it goes on from here"
end

local function tick_one(rec, eid)
  local e = rec.entity
  if e and e.valid and (game.tick + eid) % 15 == 0 then -- (by id: each engineer's searches on a tick of its own)
    -- (The reaction looks first, at what the trigger is about to fire at.)
    local seen = engineer.sight(rec)
    if M.look then M.look(rec, seen.target) end
    engineer.defend(rec, seen)
    engineer.care(rec, not M.may_break(rec, "armour")) -- (after `defend`, which may have taken it)
  end
  local job = rec.job
  -- (What an escape took down stays behind with the surface it was on: shut_in.lost leaves a ghost there.)
  if rec.escape and e and e.valid and rec.escape.surface and rec.escape.surface ~= e.surface.index then
    local said = shut_in.lost(rec)
    if job then job.freed = said end
  end
  -- (A walk stopped halfway out of a ring still puts back what it took down.)
  if not job and rec.escape and e and e.valid then shut_in.tick(rec) end
  local moved = job and e and e.valid and left_behind(job, e.surface)
  if moved then
    job.moved = true -- (autopilot's M.finished: no failure of the build order's)
    finish(rec, job, false, moved)
  elseif job and e and e.valid then
    local ok, result = util.as(rec, job.asker, kinds[job.kind].tick, rec, job)
    if not ok and type(result) == "table" and result.pending then
      -- An order handing over to its drills (wait_for_drills): pending, not failed; the drills' build order
      -- starts it again. A queued task's order stays running: its task id goes with the order (rec.starter)
      -- and finishes with the restarted order's own result (autopilot's M.start_order).
      if job.task and rec.starter then
        rec.starter.task = job.task
        job.task = nil
        if rec.job == job then M.log(rec, "pending", job) rec.job = nil end
        engineer.halt(rec)
      else
        finish(rec, job, true, {pending = result.message, started = false})
      end
    elseif not ok then
      -- (util.fail's errors are expected ends; anything else is a bug the model sees as a plain failure: the game log keeps the trace.)
      if not (type(result) == "table" and result.expected) then
        log("[ai-engineer] job " .. tostring(job.kind) .. " raised an unexpected error: " .. serpent.line(result))
      end
      job.no = util.walk_no(result) -- (only the words go on: who asks why reads this)
      finish(rec, job, false, type(result) == "table" and result.message or tostring(result))
    elseif result then
      finish(rec, job, true, result)
    end
  end
  if e and e.valid then
    -- (A job that waits may still have something of its own out in the world to look after.)
    chain.find(rec, function(waiting)
      local kind = waiting ~= rec.job and kinds[waiting.kind]
      if kind and kind.waiting then kind.waiting(rec, waiting) end
    end)
    crafts.tick(rec)
  end
  if rec.remind and game.tick >= rec.remind.tick then
    util.emit(rec.id, "reminder", {note = rec.remind.note})
    rec.remind = nil
  end
end

local function each(rec, eid)
  tick_one(rec, eid)
  engineer.hold_line(rec) -- (after the job: it has the last word on the trigger)
end
function M.tick()
  util.each_engineer("the tick", each)
end

return M


