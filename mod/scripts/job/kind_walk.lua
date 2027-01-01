-- Job part, job kinds walk, follow and come.
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local engineer = require("scripts.crew.engineer")
local jobs_walking = require("scripts.job.jobs_walking")
local approach, check_safe, walk_radius = jobs_walking.approach, jobs_walking.check_safe, jobs_walking.walk_radius
local check_spot = jobs_walking.check_spot
local jobs_policy = require("scripts.job.jobs_policy")
local person, person_arg, engineer_key = jobs_policy.person, jobs_policy.person_arg, jobs_policy.engineer_key

local locate = require("scripts.core.where")
local struck = require("scripts.knowledge.struck")
local calm = require("scripts.knowledge.calm")

local P = {}

local function head_for(rec, job, at)
  local target = {x = at.x, y = at.y}
  if job.order then
    local spot, warning = check_safe(rec, target, true)
    target, job.warning, job.set_out = spot, warning, util.pos(rec.entity.position)
  else check_spot(rec, target) end
  job.target, job.radius = target, at.near or walk_radius(rec.entity.surface, target) -- (`near`: a step aside)
  job.describe = "walking to " .. geometry.short_text(target)
end

local kind_walk = {
  start = function(rec, args)
    -- (To a base not yet read over: the engineer stands those ticks. `since`: a base found before it was asked for.)
    if args.base then
      return {since = game.tick, describe = "walking to the base", order = args.external, named = true}
    end
    local job = {order = args.external, named = args.named}
    head_for(rec, job, args)
    return job
  end,
  tick = function(rec, job)
    if not job.target then
      job.since = job.since or game.tick -- (a job set aside loses it: waited for anew)
      -- (A walk's tick runs as whoever ordered it, a list's later step too.)
      local base, reading = locate.base(rec, (util.asking(rec)), job.since)
      if reading then return end
      if not base then util.fail(locate.no_base(rec.entity)) end
      head_for(rec, job, base)
    end
    -- (`loose`, for a walk inside another job: no definite "no path" ends it, it heads straight and the stuck handling decides.)
    local radius = job.radius or 1.5 -- (a walk saved by a version that noted none)
    if approach(rec, job, job.target, radius, not job.loose) then
      local at = rec.entity.position
      return {position = util.pos(at),
        note = util.distance(at, job.target) > radius + 4 and job.walk.goal and locate.short_of(job.target, at) or nil}
    end
  end,
}

-- Following: it settles FOLLOW_GAP tiles from the target on the side it came from (within FOLLOW_SLACK), asks for a new path only once the
-- target is more than FOLLOW_MOVED from where it was heading, and says once, after FOLLOW_TELL ticks, that the target is out of reach (dead
-- and waiting to respawn, offline, on another surface); it gives up after FOLLOW_GIVE_UP.
local FOLLOW_GAP, FOLLOW_SLACK, FOLLOW_MOVED = 2.5, 1.5, 4
local FOLLOW_TELL, FOLLOW_GIVE_UP = 600, 36000

-- Whether following `key` ends up at `rec`: an engineer following an engineer that follows it (any chain) would only go round in circles.
local function loops(rec, key)
  local seen, id = {[rec.id] = true}, engineer_key(key)
  while id do
    if seen[id] then return true end
    seen[id] = true
    local job = (storage.engineers[id] or {}).job
    id = job and job.kind == "follow" and engineer_key(job.player) or nil
  end
  return false
end

-- Where to stand beside `position`: FOLLOW_GAP tiles off it toward `from` (so behind it, as it came), on ground the character fits.
local function behind(surface, name, position, from)
  local dx, dy = from.x - position.x, from.y - position.y
  local d = math.sqrt(dx * dx + dy * dy)
  if d < 0.01 then dx, dy, d = 1, 0, 1 end
  local spot = {x = position.x + dx / d * FOLLOW_GAP, y = position.y + dy / d * FOLLOW_GAP}
  return surface.find_non_colliding_position(name, spot, FOLLOW_GAP + 1, 0.5) or {x = position.x, y = position.y}
end

-- jobs_policy.person, with why they can't be reached in words.
local function whom(rec, key)
  local character, label, why, elsewhere = person(rec, key)
  return character, label, why and words.say(why), elsewhere
end

-- Nobody to go to for now: stand, wait for them, say so once; given up after FOLLOW_GIVE_UP. `doing`: "following" or "coming".
local function await(rec, job, label, why, doing)
  if not job.away then engineer.halt(rec); job.walk = nil; job.away = game.tick end
  local gone = game.tick - job.away
  if gone >= FOLLOW_GIVE_UP then util.fail((label or "Your owner") .. " " .. why .. " for " .. math.floor(gone / 3600) .. " minutes: I stopped " .. doing) end
  if gone >= FOLLOW_TELL and not job.told then
    job.told = true
    util.emit(rec.id, "follow_waiting", {job = job.describe, note = (label or "Your owner") .. " " .. why ..
      ". I wait here and go on " .. doing .. " when they're back; stop me or give me another job if you'd rather."})
  end
end

-- One leg of following, toward `goal`. A walk refused as death, or turned back and ended so, doesn't end the following: its
-- error is handed back.
local function toward(rec, job, goal)
  local ok, err = pcall(approach, rec, job, goal, FOLLOW_SLACK)
  if ok then return nil end
  local no = util.walk_no(err)
  if not (no and no.code == "danger") then error(err, 0) end
  job.walk, job.turned = nil, nil
  return err
end

local ASK_AGAIN = 90 -- ticks between asking again for a way that was death
-- Waiting for the way to open (`job.barred`): as near to `at` as is safe (calm.short_of). Whether it is, until asked again. That
-- spot is chosen on a tick after the refusal (two looks in one tick would cost a frame), and anew only once they have moved.
local function barred(rec, job, at)
  local wait = job.barred
  if not wait or game.tick >= wait.till then return false end
  local e = rec.entity
  if not wait.of or util.distance(wait.of, at) > FOLLOW_MOVED then
    wait.of, wait.spot = {x = at.x, y = at.y}, calm.short_of(e, at)
  end
  if wait.spot and util.distance(e.position, wait.spot) > FOLLOW_SLACK then
    if toward(rec, job, wait.spot) then wait.spot, wait.unsafe = nil, true end
  elseif job.walk then
    engineer.halt(rec)
    job.walk = nil
  end
  return true
end

-- A leg to the edge (`held_back`'s). Turned back, any other walk goes to its turrets; this one stops where it stands: what was
-- judged is the rest of the way, not this ground. Refused or stopped, it is asked again after ASK_AGAIN (`edge.till`), as a barred
-- way is, and fires from here meanwhile; what does come to this ground is the escape's. Not where a worm or gun reaches it: there
-- it walks on, as it was turned.
local function to_edge(rec, job, edge)
  if game.tick < (edge.till or 0) then return end
  local refused = toward(rec, job, edge.spot)
  local turned = job.turned
  if turned and turned.why.code == "turned_death" and calm.may(rec.entity, rec.entity.position, "reload").go then
    job.walk, job.turned = nil, nil
    engineer.running(rec, job) -- (no turrets gone back to: nothing holds its fire)
  elseif not refused then return end
  engineer.halt(rec)
  edge.till = game.tick + ASK_AGAIN
end

local EDGE_TICKS = 30 -- the edge of what reaches the spot behind them is looked for this often
-- While who it follows attacks nests or worms (knowledge/struck) it goes no nearer than where none reaches: behind them when
-- that spot is out of reach, else as far as that on the way there. Their hits over, the edge stays until nothing reaches that spot,
-- what runs about there too (calm.short_of): they stop hitting for the biters on them, and still stand there. Whether it is held
-- back there now. In a reach itself while they attack, it walks out of it (calm.way_out).
local function held_back(rec, job, at)
  local helping = struck.helping(rec)
  if not (helping or job.edge) then return false end
  local e, edge = rec.entity, job.edge
  if not edge or game.tick - edge.tick >= EDGE_TICKS or util.distance(edge.at, at) > FOLLOW_MOVED then
    local spot = behind(e.surface, e.name, at, e.position)
    local out = calm.may(e, spot, "reload").go -- (out of the worms' reach)
    edge = {tick = game.tick, at = {x = at.x, y = at.y}, till = job.edge and job.edge.till}
    -- (Begun with it already in a reach, behind somebody who stands in one: out of it first, and it helps from there.)
    edge.out = helping and calm.way_out(e, job.edge and job.edge.out) or nil
    if edge.out then edge.spot = edge.out
    elseif not (out and helping) then edge.spot = calm.short_of(e, spot, out) or util.pos(e.position) end
    -- (Worked out from where it stands, the spot shifts a little each time, and another target is another walk, which stands
    -- still until its path is found: the one it is walking to is kept while the new one is no farther off than that.)
    local was = job.edge and job.edge.spot
    if was and edge.spot and util.distance(was, edge.spot) <= FOLLOW_SLACK then edge.spot = was end
    if out and not helping and util.distance(edge.spot, spot) <= FOLLOW_SLACK then edge = nil end
    job.edge = edge
    if not edge then return false end
  end
  if not edge.spot then return false end
  if util.distance(e.position, edge.spot) > FOLLOW_SLACK then
    to_edge(rec, job, edge)
  elseif job.walk then engineer.halt(rec) job.walk = nil end
  return true
end

local kind_follow = {
  endless = true, -- (never ends by itself: nothing may wait for it to, jobs_making's wait_for_drills)
  start = function(rec, args)
    local key = person_arg(rec, args, true)
    local character, label, why = whom(rec, key)
    if not character then util.fail((label or "Your owner") .. " " .. why) end
    if loops(rec, key) then
      util.fail(label .. " is following you (or someone who follows you): two engineers following each other would only circle. " ..
        "Walk to a place instead, or stop them first")
    end
    return {player = key, label = label, describe = "following " .. (label or "you")}
  end,
  tick = function(rec, job)
    local id = engineer_key(job.player)
    if id and not storage.engineers[id] then util.fail((job.label or "The engineer") .. " is gone (removed), so there's nobody to follow") end
    if id and loops(rec, job.player) then util.fail(job.label .. " now follows you: two engineers following each other would only circle") end
    local character, label, why = whom(rec, job.player)
    if not character then
      job.with = nil
      await(rec, job, label, why, "following")
      return nil
    end
    job.away, job.told = nil, nil
    job.with = character -- (who its own defence may help: crew/engineer_reflex)
    if job.few and not job.helping_said then
      job.helping_said = true
      util.emit(rec.id, "goal_note", {goal = job.describe, item = job.few, result = words.say({code = "few_for_nests"})})
    end
    local at = character.position
    if held_back(rec, job, at) then return nil end
    -- (Caught up: what bars the way next is told anew.)
    if util.distance(rec.entity.position, at) <= FOLLOW_GAP + FOLLOW_SLACK then job.barred = nil end
    if barred(rec, job, at) then return nil end
    local goal = job.walk and job.walk.target
    if not goal then
      if util.distance(rec.entity.position, at) <= FOLLOW_GAP + FOLLOW_SLACK then return nil end
    elseif util.distance(goal, at) > FOLLOW_MOVED then
      goal = nil
    end
    goal = goal or behind(rec.entity.surface, rec.entity.name, at, rec.entity.position)
    local refused = toward(rec, job, goal)
    if refused then
      if not job.barred then
        util.emit(rec.id, "follow_waiting", {job = job.describe, note = words.say({code = "follow_barred", who = job.label, why = refused.message})})
      end
      local wait = job.barred or {}
      if wait.unsafe then wait.of, wait.unsafe = nil, nil end
      wait.till, job.barred = game.tick + ASK_AGAIN, wait
    end
    return nil
  end,
}

-- Walk over to the owner (or a named player or engineer) and stop there, unlike follow, which never ends.
local kind_come = {
  start = function(rec, args)
    local key = person_arg(rec, args, true)
    local character, label, why = whom(rec, key)
    if not character then util.fail((label or "Your owner") .. " " .. why) end
    return {player = key, label = label, describe = "coming to " .. (label or "you")}
  end,
  tick = function(rec, job)
    local character, label, why, elsewhere = whom(rec, job.player)
    -- (On another surface, whichever of the two crossed: waited for, as following does.)
    if elsewhere then
      await(rec, job, label, why, "coming")
      return nil
    end
    if not character then util.fail((label or "Your owner") .. " " .. why) end
    job.away, job.told = nil, nil
    -- Re-target only when they've moved away from the current goal, as follow does.
    local goal = job.walk and job.walk.target
    if not goal or util.distance(goal, character.position) > 3 then goal = character.position end
    if not approach(rec, job, goal, 3) then return nil end
    if util.distance(rec.entity.position, character.position) > 4 then return nil end
    return {position = util.pos(rec.entity.position), came_to = label or "your owner"}
  end,
}

P.kind_walk = kind_walk
P.kind_follow = kind_follow
P.kind_come = kind_come

return P
