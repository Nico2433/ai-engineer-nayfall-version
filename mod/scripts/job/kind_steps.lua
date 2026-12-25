-- Job part, job kind steps (a list of steps run in turn).
local shared = require("scripts.job.jobs_shared")
local crafts = require("scripts.job.crafts")
local M = shared.facade
local kinds = shared.kinds
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local locate = require("scripts.core.where")
local engineer = require("scripts.crew.engineer")
local enemies = require("scripts.core.enemies")
local gui = require("scripts.ui.gui")
local catalog = require("scripts.net.catalog")

local P = {}

-- The tool names a step may use are catalog.STEP_ACTIONS (the one list); a job kind keeps its stored name where it differs.
local KIND_NAMES = {walk_to = "walk", pick_up = "pickup"}
local STEP_KINDS = {}
for _, action in ipairs(catalog.STEP_ACTIONS) do STEP_KINDS[action] = KIND_NAMES[action] or action end
M.STEP_ACTIONS = STEP_KINDS

local STEP_TICKS = crafts.PATIENCE -- a step that got nowhere for this long is stuck somewhere: end it, saying where

-- Whether the step got somewhere since the last look: something came into the pack or left it, or its walk is nearer than it has been.
local function advanced(rec, job)
  local e, cur = rec.entity, job.current
  local held, walk = e.get_item_count(), cur and (cur.gather or cur).walk
  local at = walk and walk.target
  local far = at and util.distance(e.position, at)
  local mark = job.mark
  if not mark or mark.held ~= held then
    job.mark = {held = held, at = at and {x = at.x, y = at.y}, far = far}
    return true
  end
  -- (A new place to walk to starts its own measure: only coming nearer counts, so a walker going to and fro gets nowhere.)
  if at and not (mark.at and mark.at.x == at.x and mark.at.y == at.y) then mark.at, mark.far = {x = at.x, y = at.y}, far
  elseif at and far < mark.far - 1 then mark.far = far return true end
  return false
end

local function step_failure(job, result)
  local message = type(result) == "table" and result.message or tostring(result)
  local current = job.current and job.current.describe or job.steps[math.max(job.index, 1)].action
  local done = job.index - 1
  util.fail("Step " .. job.index .. " of " .. #job.steps .. " failed (" .. current .. "): " .. message ..
    (done > 0 and (". The " .. (done == 1 and "first step is" or ("first " .. done .. " steps are")) .. " done.") or ""))
end

-- Whether the list takes `step`'s item from another place as well: a round over several machines.
local function in_round(steps, item, step)
  for _, s in ipairs(steps) do
    if s.action == "take" and s.item == item and (not step or s.x ~= step.x or s.y ~= step.y) then return true end
  end
  return false
end

-- A round whose takes all found nothing (or a list that found nothing at all) is no success.
local function fail_empty(job)
  for _, empty in ipairs(job.empty) do
    if not (job.took and job.took[empty.item]) then
      local first
      for _, s in ipairs(job.steps) do
        if s.action == "take" and s.item == empty.item then first = s break end
      end
      if not job.took or (first and in_round(job.steps, empty.item, first)) then
        local where = {}
        for _, other in ipairs(job.empty) do
          if other.item == empty.item then where[#where + 1] = other.where end
        end
        util.fail("Nothing to take (" .. empty.item .. "): none of the takes of it found any ready, at " ..
          table.concat(where, ", ", 1, math.min(#where, 4)) .. (#where > 4 and ", ..." or "") .. ". The other steps are done.")
      end
    end
  end
end

-- An `optional` step (a take of what a machine held when the trip was planned: an inserter or another trip may
-- have emptied it) is passed over when it fails; the steps after it do what they can, and the next decision looks again.
local function pass_over(rec, job)
  M.release(job.current)
  job.current = nil
  engineer.halt(rec)
end

-- A round (a list that only feeds and empties machines) keep-busy made goes on past a machine under another force's guns:
-- that one is left out, the others are served.
local function left_for_guns(rec, job, result)
  if not (rec.job and rec.job.auto and enemies.refused_by_gun(rec, result)) then return false end
  for _, s in ipairs(job.steps) do
    if s.action ~= "insert" and s.action ~= "take" then return false end
  end
  return true
end

-- A tolerant job (defense.lua: fortify, ammo upkeep) goes on past a failing step: the step is recorded in `skipped` with
-- its reason, and so is every later step of the same `bundle` (a turret's ammo when the turret didn't go up). The job's
-- result then comes from `defense_result` (set by defense.lua), so a partly done batch says exactly what was done.
local function skip_step(job, step, result)
  local message = type(result) == "table" and result.message or tostring(result)
  job.skipped[#job.skipped + 1] = {step = job.index, action = step.action, tag = step.tag, item = step.item,
    x = step.x, y = step.y, why = message}
  if step.bundle then job.dead[step.bundle] = true end
  M.release(job.current) -- (a ride still calling its vehicle by remote lets it go)
  job.current = nil
end

local kind_steps = {
  start = function(_, args)
    return {steps = args.steps, index = 0, results = {}, describe = args.describe or (#args.steps .. " steps"),
      tolerant = args.tolerant or nil, defense = args.defense, skipped = args.tolerant and {} or nil,
      dead = args.tolerant and {} or nil, done_steps = args.tolerant and {} or nil}
  end,
  tick = function(rec, job)
    local e = rec.entity
    local on = game.tick % 30 == 0 and advanced(rec, job)
    if job.watched ~= job.index or on then
      job.watched, job.watched_since = job.index, game.tick
    elseif job.current and job.current.own_limit then
      -- (It ends itself: take round a group of machines.)
      job.watched_since = game.tick
    elseif crafts.moving(rec) then
      -- (Whatever the step: one that waits on the hand-crafting queue is not stuck while the queue advances.)
      job.watched_since = game.tick
    elseif job.current and job.current.progress_at and game.tick - job.current.progress_at < 600 then
      -- Waiting on a machine that keeps finishing items (40 plates take a stone furnace over 2 minutes).
      job.watched_since = game.tick
    elseif game.tick - job.watched_since > STEP_TICKS then
      local walk = job.current and (job.current.gather or job.current).walk
      local why = "it took over 3 minutes without getting anywhere (the engineer at " .. serpent.line(util.pos(e.position)) ..
        (walk and (", walking to " .. geometry.short_text(walk.target)) or "") ..
        (crafts.busy(rec) and (", " .. crafts.size(rec) .. " crafts queued: " .. crafts.stands(rec)) or "") .. ")"
      if job.tolerant and job.current then
        -- (A tolerant job - a long ride or walk to far chests - skips what is stuck, halts, and goes on with the next step.)
        skip_step(job, job.steps[job.index], why)
        engineer.halt(rec)
      else
        step_failure(job, why)
      end
    end
    if not job.current then
      local step = job.steps[job.index + 1]
      -- (A tolerant job passes over the steps of a bundle that already failed.)
      while step and job.tolerant and step.bundle and job.dead[step.bundle] do
        job.index = job.index + 1
        job.skipped[#job.skipped + 1] = {step = job.index, action = step.action, tag = step.tag, item = step.item,
          x = step.x, y = step.y, why = "its " .. (job.steps[step.bundle] and job.steps[step.bundle].action or "first step") .. " failed"}
        step = job.steps[job.index + 1]
      end
      if not step then
        if job.tolerant and M.defense_result then return M.defense_result(rec, job) end
        local empty, note = job.empty, nil
        if empty then
          fail_empty(job)
          local where = {}
          for i, x in ipairs(empty) do where[i] = x.where end
          note = #empty .. " of the takes found nothing ready and were passed over: " .. table.concat(where, ", ", 1, math.min(#where, 4)) ..
            (#where > 4 and ", ..." or "")
        end
        return {steps_done = #job.steps, results = job.results, nothing_ready = empty and #empty or nil, note = job.note or note}
      end
      -- "craft" and "collect" only come from give's and insert's own plans (make_steps), not the steps tool; "ride" and "equip" from arm's.
      local kind = STEP_KINDS[step.action] or ((step.action == "craft" or step.action == "collect" or step.action == "equip" or step.action == "ride") and step.action)
      -- An item still being hand-crafted: wait for it instead of failing.
      if (kind == "place" or kind == "insert" or kind == "give") and type(step.item) == "string" and prototypes.item[step.item]
        and e.get_item_count(step.item) == 0 and crafts.pending(rec, step.item) then
        if game.tick % 60 == 0 or not job.waiting then job.waiting = crafts.wait_text(rec, step.item) end
        return nil
      end
      job.waiting = nil
      job.index = job.index + 1
      local ok, sub = pcall(kinds[kind].start, rec, step)
      if not ok then util.unexpected("step " .. kind, sub) end
      if not ok and type(sub) == "table" and sub.pending then error(sub, 0) end
      if not ok and step.optional then pass_over(rec, job); return nil end
      if not ok and job.tolerant then skip_step(job, step, sub); return nil end
      if not ok then step_failure(job, sub) end
      sub.kind, sub.listed = kind, true
      if kind == "take" and step.item then sub.round = in_round(job.steps, step.item, step) or nil end
      job.current = sub
      -- A long make (give's or insert's) says how it's going in the chat window, so it doesn't look stuck.
      local player = job.label and locate.owner_player(rec)
      if player and player.connected then
        gui.note(rec.id, job.label .. ": step " .. job.index .. " of " .. #job.steps .. ", " .. sub.describe)
      end
    end
    local ok, result = pcall(kinds[job.current.kind].tick, rec, job.current)
    if not ok then util.unexpected("step " .. job.current.kind, result) end
    if not ok and type(result) == "table" and result.pending then error(result, 0) end
    if not ok and (job.steps[job.index].optional or left_for_guns(rec, job, result)) then
      pass_over(rec, job)
      return nil
    end
    if not ok and job.tolerant then
      skip_step(job, job.steps[job.index], result)
      engineer.halt(rec)
      return nil
    end
    if not ok then step_failure(job, result) end
    if result then
      if job.tolerant then
        job.done_steps[#job.done_steps + 1] = {step = job.index, result = result}
      elseif result.nothing then
        job.empty = job.empty or {}
        job.empty[#job.empty + 1] = {item = job.current.item, where = result.nothing}
      else
        if job.current.kind == "take" and job.current.item and result.taken and result.taken[1] then
          job.took = job.took or {}
          job.took[job.current.item] = true
        end
        job.results[#job.results + 1] = result
      end
      job.current = nil
      engineer.halt(rec)
    end
    return nil
  end,
}

P.kind_steps = kind_steps

return P
