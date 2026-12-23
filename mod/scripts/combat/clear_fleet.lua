-- Clear with several spidertrons, nobody aboard: what a player does with the remote and their own automatic targeting. The engineer
-- stays where it is. They stand on an arc outside worm reach and fire by themselves; one below HURT of its health or out of ammo is
-- sent home, the rest follow when the nests are dead. No ammo moves: they fight with what is in their slots. Each one's targeting
-- setting is switched only while the job runs and put back however it ends (M.release).
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local arms = require("scripts.combat.arms")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local route = require("scripts.combat.vehicle_route")
local remote = require("scripts.combat.vehicle_remote")
local containers = require("scripts.core.containers")
local clear_scan = require("scripts.combat.clear_scan")
local clear_edge = require("scripts.combat.clear_edge")
local clear_walk = require("scripts.combat.clear_walk")
local clear_estimate = require("scripts.combat.clear_estimate")
local alive = clear_scan.alive
local worm_range = clear_scan.worm_range
local foes = clear_scan.foes
local finish = clear_walk.finish
local stages = clear_walk.stages
local fleet_plan = clear_estimate.fleet_plan

local EVERY = 30             -- ticks between decisions: a spidertron walks and fires by itself
local HURT = 0.4             -- below this part of its health one goes home
local APART = 6              -- tiles between neighbours on the arc (docs/plans/spidertron-groups.md)
local LINGER = 20 * 60       -- ticks waited for the biters left once the nests are dead
local WAY_HOME = 90 * 60     -- ticks given to get back
local M = {}

local function switch(m, on)
  local v = m.vehicle
  if m.was == nil then m.was = v.vehicle_automatic_targeting_parameters end
  if m.on ~= on then
    v.vehicle_automatic_targeting_parameters = {auto_target_without_gunner = on, auto_target_with_gunner = on}
    m.on = on
  end
end

local function restore(m)
  if m.was ~= nil and m.vehicle.valid then m.vehicle.vehicle_automatic_targeting_parameters = m.was end
  m.on, m.was = nil, nil
end

local function rounds(v)
  local inv = containers.ammo_of(v)
  return inv and inv.get_item_count() or 0
end

-- Whether its area ammo would reach something of ours, standing where it is or firing at `at`.
local function unsafe(e, m, at)
  if (m.blast or 0) == 0 then return nil end
  local reach = m.blast + arms.BLAST_MARGIN
  return arms.own_near(e, m.vehicle.position, reach + 6, m.vehicle) or (at and arms.own_near(e, at, reach, m.vehicle))
end

-- Out of the fight for `why` (nil: it is over for all): sent back to where it came from, its targeting as its owner had it.
local function send_home(m, why)
  if m.gone then return end
  m.why = m.why or why
  if m.homing then return end
  m.homing = true
  if m.vehicle.valid then
    restore(m)
    m.vehicle.autopilot_destination = m.start
  end
end

-- Where each of the ones still fighting stands to shoot `target`: on an arc of its standoff, APART from its neighbours, turned
-- from the side they came from by as little as keeps every spot out of the other worms' reach.
local function spots(job, list, target)
  local reach = target.type == "turret" and worm_range(target) or 0
  local r = clear_edge.standoff(job.plan.range, reach, job.plan.min)
  local from = job.fleet_from
  local base = math.atan2(from.y - target.position.y, from.x - target.position.x)
  local step = APART / r
  local best, best_covered
  for k = 0, 11 do
    local turn = (k % 2 == 1 and (k + 1) / 2 or -k / 2) * math.pi / 6
    local out, covered = {}, 0
    for i = 1, #list do
      local a = base + turn + (i - (#list + 1) / 2) * step
      local p = {x = target.position.x + r * math.cos(a), y = target.position.y + r * math.sin(a)}
      out[i] = p
      for _, t in ipairs(alive(job.group)) do
        if t ~= target and t.type == "turret" and util.distance(p, t.position) <= worm_range(t) + 2 then covered = covered + 1 end
      end
    end
    if not best_covered or covered < best_covered then best, best_covered = out, covered end
    if covered == 0 then break end
  end
  return best
end

local function summary(job)
  local out = {}
  for _, m in ipairs(job.fleet) do
    local v = m.vehicle
    out[#out + 1] = v.valid and {vehicle = m.name, health = math.floor(v.health), health_lost = math.floor(m.health - v.health),
        ammo_used = math.max(m.rounds - rounds(v), 0), sent_home = m.why, position = util.pos(v.position)}
      or {vehicle = m.name, destroyed = true, sent_home = m.why}
  end
  return out
end
clear_walk.fleets.report = summary

local function words(list)
  local parts = {}
  for _, s in ipairs(list) do
    parts[#parts + 1] = s.vehicle .. (s.destroyed and ": destroyed" or (": " .. s.health_lost .. " health lost, " .. s.ammo_used .. " ammo used")) ..
      (s.sent_home and (" (" .. s.sent_home .. ")") or "")
  end
  return table.concat(parts, "; ")
end
clear_walk.fleets.words = function(job) return ". " .. words(summary(job)) end

-- The fight is over (`why`: nil when the nests are dead): all go home, then the job ends.
local function head_home(job, why)
  job.ending, job.since = why, game.tick
  job.returning = true
  for _, m in ipairs(job.fleet) do
    if m.vehicle.valid then send_home(m) end
  end
end

function stages.fleet(rec, job)
  if game.tick % EVERY ~= 0 then return end
  local e = rec.entity
  local fighting = {}
  for _, m in ipairs(job.fleet) do
    local v = m.vehicle
    if not m.gone and not v.valid then m.gone, m.why = true, m.why or "destroyed" end
    if not m.gone and not m.homing then
      if v.health < v.max_health * HURT then send_home(m, "below " .. math.floor(HURT * 100) .. "% health")
      elseif rounds(v) == 0 then send_home(m, "out of ammo")
      else fighting[#fighting + 1] = m end
    elseif m.homing and not job.returning and v.valid and not v.autopilot_destination and util.distance(v.position, m.start) > 6 then
      v.autopilot_destination = m.start -- (the job was put aside on its way home)
    end
  end

  if job.returning then
    local out = false
    for _, m in ipairs(job.fleet) do
      if not m.gone and m.vehicle.valid then
        if util.distance(m.vehicle.position, m.start) > 6 then
          if not m.vehicle.autopilot_destination then m.vehicle.autopilot_destination = m.start end
          out = true
        end
      end
    end
    if out and game.tick - job.since < WAY_HOME then return end
    return finish(job, job.ending, rec)
  end
  -- (Home early: it stops being watched once it is there.)
  if #fighting == 0 then return head_home(job, "none of them can go on") end

  local left = alive(job.group)
  if #left == 0 then
    for _, group in ipairs(job.groups) do
      if #alive(group) > 0 then
        local plan, no = fleet_plan(rec, alive(group), fighting)
        if not plan then return head_home(job, "the next nest can't be taken with them: " .. no) end
        job.group, job.plan, job.engaged, job.linger, job.since = group, plan, nil, nil, game.tick
        for _, out in ipairs(plan.dropped) do
          for _, m in ipairs(fighting) do
            if m.name == out.vehicle then send_home(m, out.why) end
          end
        end
        return
      end
    end
    job.linger = job.linger or game.tick
    for _, m in ipairs(fighting) do
      if game.tick - job.linger < LINGER and #threat.enemies(e.surface, e.force, m.vehicle.position, 30) > 0 then return end
    end
    return head_home(job)
  end
  if game.tick - job.since > clear_scan.GROUP_TICKS * 2 then return head_home(job, "they didn't finish them") end

  local engaged = job.engaged
  if not (engaged and engaged.valid) or job.standing ~= #fighting then
    if not (engaged and engaged.valid) then
      engaged = nil
      for _, t in ipairs(left) do
        if not engaged or util.distance(job.fleet_from, t.position) < util.distance(job.fleet_from, engaged.position) then engaged = t end
      end
    end
    job.engaged, job.standing = engaged, #fighting
    local places = spots(job, fighting, engaged)
    for i, m in ipairs(fighting) do m.spot = places[i] end
  end
  for _, m in ipairs(fighting) do
    local v = m.vehicle
    local near = unsafe(e, m, engaged.position)
    if near then
      send_home(m, "its rockets would reach your " .. near.name)
    else
      switch(m, true)
      if util.distance(v.position, m.spot) > 3 then
        if not v.autopilot_destination then v.autopilot_destination = m.spot end
      end
    end
  end
end

-- However the job ends or is put aside: nothing left walking on, every targeting setting as its owner had it.
function M.release(job)
  for _, m in ipairs(job.fleet or {}) do
    if m.vehicle.valid then
      restore(m)
      m.vehicle.autopilot_destination = nil
      m.spot = nil
    end
  end
  job.standing = nil
end

-- `clear` with several: who goes, whether they beat the nearest group, and the job (`job`: clear's, its groups already found).
function M.start(rec, args, job)
  local e = rec.entity
  local locked = remote.locked(e.force)
  if locked then util.fail("A player has the spidertron remote free once " .. locked .. " is researched; it isn't, so no remote exists to send them with") end
  local chosen, left = remote.gather(rec, args)
  local ready = {}
  for _, v in ipairs(chosen) do
    local why = remote.refusal(rec, v)
    if why then left[#left + 1] = {vehicle = v.entity_label or route.name(v), at = util.pos(v.position), why = why}
    else
      ready[#ready + 1] = v
      -- (Within reach it is loaded from the pack and its trunk, as by hand; farther off it takes what is in its slots.)
      if e.can_reach_entity(v) then defense.load_vehicle(rec, v, threat.enemies(e.surface, e.force, job.groups[1][1].position, 40)) end
    end
  end
  local names = {}
  for _, v in ipairs(remote.given(rec)) do names[v.entity.unit_number] = v.label end
  local members = {}
  for i, v in ipairs(ready) do
    members[i] = {vehicle = v, name = names[v.unit_number] or v.entity_label or (route.name(v) .. " " .. i),
      start = util.pos(v.position), health = v.health, rounds = rounds(v)}
  end
  local plan, no = fleet_plan(rec, job.groups[1], members)
  for _, out in ipairs(plan and plan.dropped or {}) do left[#left + 1] = out end
  if not plan then
    local why = {}
    for _, l in ipairs(left) do why[#why + 1] = l.vehicle .. ": " .. l.why end
    util.fail("Not started, the nearest group (at " .. serpent.line(util.pos(job.groups[1][1].position)) .. ") can't be beaten with them: " ..
      no .. (#why > 0 and (". Left out - " .. table.concat(why, "; ")) or ""))
  end
  local x, y = 0, 0
  for _, m in ipairs(plan.members) do x, y = x + m.start.x, y + m.start.y end
  job.fleet_from = {x = x / #plan.members, y = y / #plan.members}
  job.fleet, job.group, job.plan, job.stage, job.since = plan.members, job.groups[1], plan, "fleet", game.tick
  job.methods = {spidertrons = true}
  job.left_out = #left > 0 and left or nil
  job.describe = job.describe .. " with " .. #plan.members .. " spidertron(s), nobody aboard"
  local started = jobs.start(rec, "clear", job)
  local who = {}
  for _, m in ipairs(plan.members) do who[#who + 1] = m.name end
  started.spidertrons, started.left_out = who, job.left_out
  started.estimate = {seconds = math.floor(plan.seconds), health_lost_if_one_takes_it_all = math.floor(plan.damage),
    against = (function()
      local list = {}
      for _, f in ipairs(foes(e, job.group)) do list[#list + 1] = f.proto.name .. " x" .. f.n end
      return list
    end)()}
  started.automation = "They fire by themselves while I watch from here; job_done says what each one lost."
  return started
end

return M
