-- Job part, job kind steps (a list of steps run in turn).
local shared = require("scripts.job.jobs_shared")
local crafts = require("scripts.crew.crafts")
local M = shared.facade
local kinds = shared.kinds
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local chest_spare = require("scripts.job.chest_spare")
local geometry = require("scripts.core.geometry")
local locate = require("scripts.core.where")
local engineer = require("scripts.crew.engineer")
local gui = require("scripts.ui.gui")
local catalog = require("scripts.core.catalog")
local base_supply = require("scripts.job.base_supply")

local P = {}

-- The tool names a step may use are catalog.STEP_ACTIONS (the one list); a job kind keeps its stored name where it differs.
local KIND_NAMES = {walk_to = "walk", pick_up = "pickup"}
local STEP_KINDS = {}
for _, action in ipairs(catalog.STEP_ACTIONS) do STEP_KINDS[action] = KIND_NAMES[action] or action end
M.STEP_ACTIONS = STEP_KINDS
-- "craft" and "collect" come from give's and insert's plans (make_steps), "ride" and "equip" from arm's.
local OWN_STEPS = {craft = true, collect = true, equip = true, ride = true, made = true}

local STEP_TICKS = crafts.PATIENCE -- a step that got nowhere for this long is stuck somewhere: end it, saying where

-- What a step is at, for the walk and the marks the watchdog reads: a step's own fetch (job/obtain) keeps them on `obtain`, or on the
-- take it runs.
local function at_work(cur)
  local o = cur and cur.obtain
  return o and (o.current or o) or cur
end

-- Whether the step got somewhere since the last look: something came into the pack or left it, or its walk is nearer than it has been.
local function advanced(rec, job)
  local e, cur = rec.entity, at_work(job.current)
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

-- Whether what `job` is at (`current`, the `index`th) has got nowhere for STEP_TICKS: looked at every tick.
function P.stalled(rec, job)
  local on = game.tick % 30 == 0 and advanced(rec, job)
  if job.watched ~= job.index or on then
    job.watched, job.watched_since = job.index, game.tick
  elseif job.current and job.current.own_limit then
    -- (It ends itself: take round a group of machines.)
    job.watched_since = game.tick
  elseif crafts.moving(rec) then
    -- (Whatever the step: one that waits on the hand-crafting queue is not stuck while the queue advances.)
    job.watched_since = game.tick
  elseif job.current and at_work(job.current).progress_at and game.tick - at_work(job.current).progress_at < 600 then
    -- Waiting on a machine that keeps finishing items (40 plates take a stone furnace over 2 minutes).
    job.watched_since = game.tick
  else
    return game.tick - job.watched_since > STEP_TICKS
  end
  return false
end

local function text_of(result) return type(result) == "table" and result.message or tostring(result) end

local function step_failure(job, result, describe)
  local message = text_of(result)
  local current = describe or job.current and job.current.describe or job.steps[math.max(job.index, 1)].action
  local done = job.index - 1
  util.fail("Step " .. job.index .. " of " .. #job.steps .. " failed (" .. current .. "): " .. message ..
    (done > 0 and (". The " .. (done == 1 and "first step is" or ("first " .. done .. " steps are")) .. " done" ..
      (job.low and (", but " .. table.concat(job.low, "; ")) or "") .. ".") or ""), util.walk_no(result))
end

-- How many of its item a finished take or collect brought, else nil.
local function brought(job, result)
  return job.current.kind == "collect" and result.collected or job.current.kind == "take" and result.taken and result.taken[1] and result.taken[1].count or nil
end

-- A fetch that is over but brought less than it was for: said in its result, and by the step that then fails for want of it.
local function brought_little(job, result)
  local step, item = job.steps[job.index], job.current.item
  local got = brought(job, result)
  if not (got and item and type(step.count) == "number" and got < step.count) then return end
  local why = result.changed
  job.low = job.low or {}
  job.low[#job.low + 1] = "step " .. job.index .. " brought " .. got .. " of the " .. step.count .. " " .. item .. (why and (" (" .. why .. ")") or "")
  result.note = result.note or ("Only " .. got .. " of the " .. step.count .. " " .. item .. " asked for")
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

-- Leaves what is under way, its walk stopped, and goes on at step `n`.
local function go_to(rec, job, n)
  pass_over(rec, job)
  job.again, job.waiting, job.index = nil, nil, n - 1
end

-- A round (a list that only feeds and empties machines) keep-busy made goes on past a machine under another force's guns:
-- that one is left out, the others are served.
local function left_for_guns(rec, job, result)
  local no = util.walk_no(result)
  if not (rec.job and rec.job.auto and no and no.code == "gun") then return false end
  for _, s in ipairs(job.steps) do
    if s.action ~= "insert" and s.action ~= "take" then return false end
  end
  return true
end

-- A round that put nothing in, with nothing brought to any stop it passed over (so none is counted against a machine), is no
-- success either: it would be planned again for ever.
local function fail_unbrought(job)
  local first
  for _, s in ipairs(job.skipped) do
    if s.action == "insert" then
      if s.no ~= "none" and not s.unbrought then return end
      first = first or s
    end
  end
  if not first then return end
  for _, done in ipairs(job.done_steps) do
    if (done.result.inserted or 0) > 0 then return end
  end
  util.fail("Nothing went into any machine: " .. first.why, first.walk)
end

-- A tolerant job (defense.lua: fortify, ammo upkeep) goes on past a failing step: the step is recorded in `skipped` with
-- its reason, and so is every later step of the same `bundle` (a turret's ammo when the turret didn't go up). The job's
-- result then comes from `defense_result` (set by defense.lua), so a partly done batch says exactly what was done.
local function skip_step(rec, job, step, result)
  local message = type(result) == "table" and result.message or tostring(result)
  local at = step.from or step -- (a collect out of the force's: its first place)
  job.skipped[#job.skipped + 1] = {step = job.index, action = step.action, tag = step.tag, item = step.item,
    x = at.x, y = at.y, why = message,
    no = type(result) == "table" and result.no or nil, walk = util.walk_no(result)}
  if step.bundle then job.dead[step.bundle] = true end
  M.release(job.current) -- (a ride still calling its vehicle by remote lets it go)
  job.current = nil
end

-- A fetch planned by supply.lua (`more`) that failed, or brought less than it was for (its chest gone, emptied, upgraded or no longer allowed by
-- the time it got there): `job.again` {item, short, opts (its plan's `more`), since, why (a failure's), describe}.
local ASKS = 8 -- times one list looks again
-- What a step counts: the item, at its quality when it names one.
local function id_of(step) return step.quality and {name = step.item, quality = step.quality} or step.item end
local function came_short(rec, job, why)
  local step = job.steps[job.index]
  if not step.more then return false end
  local short = step.count - (rec.entity.get_item_count(id_of(step)) - (job.had or 0))
  if short <= 0 or not why and rec.entity.get_main_inventory().get_insertable_count(id_of(step)) == 0 then return false end
  job.tried = job.tried or {}
  for unit in pairs(step.more.exclude) do job.tried[unit] = true end -- (into a set: the order is no decision)
  job.tried[step.expect_unit or step.from.unit] = true
  job.again = {item = step.item, short = short, opts = step.more, why = why and text_of(why), reason = util.walk_no(why),
    describe = job.current and job.current.describe}
  return true
end

-- (The row a short take is asked again by. A step of an older save has the flags it was asked with.)
local function row_of(more)
  return more.row or more.max_tier == 3 and "order" or more.spare and (more.own_work and "gear" or "craft") or "any"
end
M.row_of = row_of -- (for the `obtain` suite)

-- What is still short is asked of supply.lua again from where the engineer stands now, with the takes of that item still to come, which make way for
-- the new ones. "wait" while the base is being looked through, true when the list goes on with them, false when they can't bring it all.
local function ask_again(rec, job)
  local again, n, last = job.again, job.again.short, job.index
  local function later() local s = job.steps[last + 1] return s and s.more and s.item == again.item and s.quality == again.opts.quality and s end
  while later() do n, last = n + later().count, last + 1 end
  local fresh, left, looking, _ = {}, n, nil, nil
  local opts = again.opts or again -- (a job of an older save kept its max_tier alone)
  local long = base_supply.look_over(rec)
  if (job.asks or 0) < ASKS then
    left, _, looking = M.fetch_steps(rec, again.item, n, fresh, {exclude = job.tried, row = row_of(opts), by = opts.by, made_of = opts.made_of, feeds = opts.feeds, quality = opts.quality, anyway = long, part = true})
  end
  if looking and not long then return "wait" end
  job.again = nil
  if left > 0 then return false end
  if job.low and not again.why then table.remove(job.low) end -- (what it lacked is fetched elsewhere)
  if job.low and not job.low[1] then job.low = nil end
  job.asks = (job.asks or 0) + 1
  for i = last, job.index + 1, -1 do table.remove(job.steps, i) end
  -- (Still the list's own takes: without the tag, arm's gear counted as taken on purpose and was never given back.)
  local tag, must = job.steps[job.index].tag, job.steps[job.index].must
  for i, s in ipairs(fresh) do s.tag, s.must = tag, must table.insert(job.steps, job.index + i, s) end
  return true
end

local kind_steps = {
  start = function(_, args)
    return {steps = args.steps, index = 0, results = {}, describe = args.describe or (#args.steps .. " steps"),
      tolerant = args.tolerant or nil, defense = args.defense, skipped = args.tolerant and {} or nil,
      dead = args.tolerant and {} or nil, done_steps = args.tolerant and {} or nil, got = args.tolerant and {} or nil}
  end,
  tick = function(rec, job)
    local e = rec.entity
    if P.stalled(rec, job) then
      local cur = at_work(job.current)
      local walk = cur and (cur.gather or cur).walk
      local why = "it took over 3 minutes without getting anywhere (the engineer at " .. serpent.line(util.pos(e.position)) ..
        (walk and (", walking to " .. geometry.short_text(walk.target)) or "") ..
        (crafts.busy(rec) and (", " .. crafts.size(rec) .. " crafts queued: " .. crafts.stands(rec)) or "") .. ")"
      if job.tolerant and job.current and not job.steps[job.index].must then
        -- (A tolerant job - a long ride or walk to far chests - skips what is stuck, halts, and goes on with the next step.)
        -- (Stuck with none of an insert's item held: that says `none` too, as the kind's own failures do.)
        local stuck = job.steps[job.index]
        local none = stuck.action == "insert" and e.get_item_count({name = stuck.item, quality = stuck.quality or "normal"}) == 0
        skip_step(rec, job, stuck, {message = why, no = none and "none" or nil, walk = {code = "hung"}})
        engineer.halt(rec)
      else
        step_failure(job, {message = why, walk = {code = "hung"}})
      end
    end
    if job.again then
      local again = job.again
      local how = ask_again(rec, job)
      if how == "wait" then return nil end
      if again.why and not how then
        local why = {message = again.why, walk = again.reason} -- (the reason stays data beside its words)
        if not job.tolerant or job.steps[job.index].must then step_failure(job, why, again.describe) end
        skip_step(rec, job, job.steps[job.index], why)
        return nil
      end
      job.results[#job.results + 1] = again.why and {gone_elsewhere = again.why} or nil
    end
    if not job.current then
      local step = job.steps[job.index + 1]
      -- (A tolerant job passes over the steps of a bundle that already failed.)
      while step and job.tolerant and step.bundle and job.dead[step.bundle] do
        job.index = job.index + 1
        job.skipped[#job.skipped + 1] = {step = job.index, action = step.action, tag = step.tag, item = step.item,
          x = step.x, y = step.y, unbrought = true, why = "its " .. (job.steps[step.bundle] and job.steps[step.bundle].action or "first step") .. " failed"}
        step = job.steps[job.index + 1]
      end
      if not step then
        if job.tolerant and not job.defense then fail_unbrought(job) end
        if job.tolerant and M.defense_result then return M.defense_result(rec, job) end
        local empty, note = job.empty, nil
        if empty then
          fail_empty(job)
          local where = {}
          for i, x in ipairs(empty) do where[i] = x.where end
          note = #empty .. " of the takes found nothing ready and were passed over: " .. table.concat(where, ", ", 1, math.min(#where, 4)) ..
            (#where > 4 and ", ..." or "")
        end
        local without = {}
        for _, unit in ipairs(sorted.keys(job.emptied or {})) do without[#without + 1] = job.emptied[unit] end
        return {steps_done = #job.steps, results = job.results, nothing_ready = empty and #empty or nil, note = job.note or note,
          leaves_without = without[1] and ("taking it left " .. table.concat(without, " and ") .. " without") or nil}
      end
      -- (Those only the mod's own plans have, not the steps tool.)
      local kind = STEP_KINDS[step.action] or OWN_STEPS[step.action] and step.action
      -- An item still being hand-crafted: wait for it instead of failing.
      if (kind == "place" or kind == "insert" or kind == "give") and type(step.item) == "string" and prototypes.item[step.item]
        and e.get_item_count(step.item) == 0 and crafts.pending(rec, step.item) then
        if game.tick % 60 == 0 or not job.waiting then job.waiting = crafts.wait_text(rec, step.item) end
        return nil
      end
      job.waiting = nil
      job.index = job.index + 1
      job.had = step.more and e.get_item_count(id_of(step)) or nil
      -- (What the list has still to place of it is fetched in one trip.)
      if kind == "place" then
        step.ahead = 0
        for i = job.index, #job.steps do
          if job.steps[i].action == "place" and job.steps[i].item == step.item then step.ahead = step.ahead + 1 end
        end
      end
      local ok, sub = pcall(kinds[kind].start, rec, step)
      if not ok then util.unexpected("step " .. kind, sub) end
      if not ok and type(sub) == "table" and sub.pending then error(sub, 0) end
      if not ok and step.optional or not ok and came_short(rec, job, sub) then pass_over(rec, job); return nil end
      if not ok and job.tolerant and not step.must then skip_step(rec, job, step, sub); return nil end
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
    if ok and job.current.says and not job.current.said then
      job.current.said = true
      gui.note(rec.id, "I'm " .. job.current.describe .. ".")
    end
    if not ok and type(result) == "table" and result.pending then error(result, 0) end
    if not ok and (job.steps[job.index].optional or came_short(rec, job, result) or left_for_guns(rec, job, result)) then
      pass_over(rec, job)
      return nil
    end
    if not ok and job.tolerant and not job.steps[job.index].must then
      skip_step(rec, job, job.steps[job.index], result)
      engineer.halt(rec)
      return nil
    end
    if not ok then step_failure(job, result) end
    if result then
      if job.tolerant then
        job.done_steps[#job.done_steps + 1] = {step = job.index, result = result}
        local step, got = job.steps[job.index], brought(job, result)
        if got and job.got then job.got[step.item or ""] = (job.got[step.item or ""] or 0) + got end
        -- (7.4: what the list is to bring back is written down as each step puts it there. Written ahead, a list cut short took
        -- building items it had never put in.)
        if step.lends and (result.inserted or 0) > 0 then
          M.owe(rec, step.lends, {items = {[step.item] = result.inserted},
            from = {{item = step.item, count = result.inserted, x = step.x, y = step.y}}, tick = game.tick})
        end
        came_short(rec, job)
      elseif result.nothing then
        job.empty = job.empty or {}
        job.empty[#job.empty + 1] = {item = job.current.item, where = result.nothing}
      else
        if job.current.kind == "take" and job.current.item and result.taken and result.taken[1] then
          job.took = job.took or {}
          job.took[job.current.item] = true
        end
        job.results[#job.results + 1] = result
        local done = job.steps[job.index]
        if done.leaves and done.action == "take" then
          job.emptied = job.emptied or {}
          chest_spare.emptied(job.emptied, job.current.target, done.item, done.quality)
        end
        brought_little(job, result)
        came_short(rec, job)
      end
      job.current = nil
      engineer.halt(rec)
    end
    return nil
  end,
}

kind_steps.go_to = go_to -- (also a kind of a list's own, such as an arming's)
P.kind_steps = kind_steps

return P
