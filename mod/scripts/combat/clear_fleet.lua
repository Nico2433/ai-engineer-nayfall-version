-- Clear with several spidertrons, nobody aboard: what a player does with the remote and their own automatic targeting. The engineer
-- stays where it is. They stand on an arc outside worm reach and fire by themselves; one below HURT of its health or out of ammo is
-- sent home, the rest follow when the nests are dead. No ammo moves: they fight with what is in their slots. Each one's targeting
-- setting is switched only while the job lasts, waiting included, and put back however it ends (M.release).
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local words = require("scripts.words.init")
local spider_aim = require("scripts.core.spider_aim")
local enemies = require("scripts.core.enemies")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local shot = require("scripts.crew.shot")
local route = require("scripts.crew.vehicle_route")
local remote = require("scripts.combat.vehicle_remote")
local containers = require("scripts.core.containers")
local clear_scan = require("scripts.combat.clear_scan")
local clear_edge = require("scripts.combat.clear_edge")
local clear_walk = require("scripts.combat.clear_walk")
local gunproto = require("scripts.core.gun_proto")
local clear_estimate = require("scripts.combat.clear_estimate")
local motion = require("scripts.crew.motion")
local alive = clear_scan.alive
local worm_range = clear_scan.worm_range
local foes = clear_scan.foes
local finish = clear_walk.finish
local stages = clear_walk.stages
local fleet_guns, TUNE = clear_estimate.fleet_guns, clear_estimate.wreck_limit

local EVERY = 30             -- ticks between decisions: a spidertron walks and fires by itself
local HURT = 0.4             -- below this part of its health one goes home
local APART = 6              -- tiles between neighbours on the arc (docs/plans/spidertron-groups.md)
local LINGER = 20 * 60       -- ticks waited for the biters left once the nests are dead
local WAY_HOME = 90 * 60     -- ticks given to get back
-- (What no prototype says, measured with a vanilla one and taken on the slow side; test spider-clear CASE=9 holds the estimate to it.)
local WALK = 0.2             -- tiles a tick a spidertron walks (0.26 at full speed)
local FLIGHT = 90            -- ticks the last rocket needs to get there
local SPIT = 90              -- ticks between a worm's spits (as threat.unit_dps counts a moving body's)
local M = {}

local function switch(m, on)
  local v = m.vehicle
  if m.was == nil then m.was = spider_aim.owners(v, m) end
  if m.on ~= on then
    spider_aim.set(v, on)
    m.on = on
  end
end

local function restore(m)
  if m.was ~= nil then spider_aim.put_back(m.vehicle, m.was, m) end
  m.on, m.was = nil, nil
end

local function rounds(v)
  local inv = containers.ammo_of(v)
  return inv and inv.get_item_count() or 0
end

-- Out of the fight for `why` (nil: it is over for all): sent back to where it came from, its targeting as its owner had it.
local function send_home(m, why)
  if m.gone then return end
  m.why = m.why or why
  if m.homing then return end
  m.homing = true
  if m.vehicle.valid then
    restore(m)
    motion.send(m.vehicle, m.start)
  end
end

-- Nests and worms as plain tables, each read from the game once: {entity, position, type, reach (a worm's)}. (The estimate asks
-- each of them many times over: 8 ms live at 60 of them for four spidertrons.)
local function seen(list)
  local out = {}
  for i, t in ipairs(list) do
    local kind = t.type
    out[i] = {entity = t, position = t.position, type = kind, reach = kind == "turret" and worm_range(t) or 0}
  end
  return out
end

-- Where each of `n` spidertrons stands to shoot `target` of the nests and worms `standing`, coming `from`: on an arc of its standoff,
-- APART from its neighbours, turned from the side they came from by as little as keeps every spot out of the other worms' reach.
local function spots(from, plan, standing, n, target)
  local reach = target.reach
  local r = clear_edge.standoff(plan.range, reach, plan.min)
  local base = math.atan2(from.y - target.position.y, from.x - target.position.x)
  local step = APART / r
  local best, best_covered
  for k = 0, 11 do
    local turn = (k % 2 == 1 and (k + 1) / 2 or -k / 2) * math.pi / 6
    local out, covered = {}, 0
    for i = 1, n do
      local a = base + turn + (i - (n + 1) / 2) * step
      local p = {x = target.position.x + r * math.cos(a), y = target.position.y + r * math.sin(a)}
      out[i] = p
      for _, t in ipairs(standing) do
        if t.entity ~= target.entity and t.type == "turret" and util.distance(p, t.position) <= t.reach + 2 then covered = covered + 1 end
      end
    end
    if not best_covered or covered < best_covered then best, best_covered = out, covered end
    if covered == 0 then break end
  end
  return best
end

-- The one of `standing` they take next: the nearest to where they came from.
local function next_target(from, standing)
  return (geometry.nearest(standing, from))
end

-- Ticks a straight walk from `a` to `b` spends within `reach` of `p`.
local function walking_in(a, b, p, reach)
  local length = util.distance(a, b)
  local steps = math.max(math.ceil(length / 2), 1)
  local inside = 0
  local ax, ay, dx, dy, most = a.x - p.x, a.y - p.y, b.x - a.x, b.y - a.y, reach * reach
  for i = 0, steps - 1 do
    local f = (i + 0.5) / steps
    local x, y = ax + dx * f, ay + dy * f
    if x * x + y * y <= most then inside = inside + 1 end
  end
  return inside * length / steps / WALK
end

-- The worst one of them can come out of it: the fight walked through as stages.fleet runs it (the same spots, the same order), every
-- enemy worm that reaches a spot or the way there and back - of this nest or another - spitting at that one spidertron all the while,
-- with one spit more in the air; and everything the nests send biting it too. {damage, seconds}
local function worst(rec, group, plan, from)
  local e = rec.entity
  local n = #plan.members
  local standing, ours = {}, {}
  for _, t in ipairs(alive(group)) do standing[#standing + 1] = t end
  for _, t in ipairs(standing) do ours[t.unit_number] = true end
  -- (The resistances of the one they stand for: the least protected would be the one worst hit.)
  local resists = {}
  for _, m in ipairs(plan.members) do resists[#resists + 1] = threat.resistances(m.vehicle.prototype) end
  local area = {{from.x, from.y}, {from.x, from.y}}
  for _, t in ipairs(standing) do
    area[1] = {math.min(area[1][1], t.position.x), math.min(area[1][2], t.position.y)}
    area[2] = {math.max(area[2][1], t.position.x), math.max(area[2][2], t.position.y)}
  end
  local MARGIN = 80 -- (past the farthest a worm reaches and the spots stand off)
  area = {{area[1][1] - MARGIN, area[1][2] - MARGIN}, {area[2][1] + MARGIN, area[2][2] + MARGIN}}
  local worms = {}
  local middle = {x = (area[1][1] + area[2][1]) / 2, y = (area[1][2] + area[2][2]) / 2}
  local round = math.sqrt((area[2][1] - area[1][1]) ^ 2 + (area[2][2] - area[1][2]) ^ 2) / 2
  for _, t in ipairs(enemies.near(e.surface, e.force, middle, round, {"turret"})) do
    worms[#worms + 1] = {entity = t, position = t.position, reach = worm_range(t) + 3, ticks = 0, dead = false}
  end
  -- (Each one's shots at each kind of thing there: a flat resistance bites every shot.)
  local mults = {}
  for i, m in ipairs(plan.members) do
    local guns = gunproto.guns(m.vehicle.prototype)
    local stats = threat.shot_stats(e.force, gunproto.attack(guns[1]), plan.ammo[i])
    mults[i] = stats.mult
  end
  local function volleys(t)
    local need = 1
    for i = 1, n do
      local hit = threat.per_shot(threat.ammo(plan.ammo[i]), threat.resistances(t.prototype), mults[i])
      need = math.max(need, math.ceil(t.health / math.max(hit, 1) / n))
    end
    return need
  end
  local total, here = 0, from
  local function walk(to, ticks_more)
    for _, w in ipairs(worms) do
      if not w.dead then w.ticks = w.ticks + walking_in(here, to, w.position, w.reach) end
    end
    total = total + util.distance(here, to) / WALK + ticks_more
  end
  local left = seen(standing)
  while #left > 0 do
    local target = next_target(from, left)
    local places = spots(from, plan, left, n, target)
    local middle = places[math.ceil(n / 2)]
    local fire = volleys(target.entity) / plan.rate * 60
    walk(middle, fire)
    here = middle
    for _, w in ipairs(worms) do
      if not w.dead then
        for _, p in ipairs(places) do
          if util.distance(p, w.position) <= w.reach then w.ticks = w.ticks + fire break end
        end
      end
    end
    for i = #left, 1, -1 do
      if left[i] == target then table.remove(left, i) end
    end
    for _, w in ipairs(worms) do
      if w.entity == target.entity then w.dead = true end
    end
  end
  -- (The last rockets on their way, and the way back past whatever stays.)
  for _, w in ipairs(worms) do
    if not ours[w.entity.unit_number] and w.ticks > 0 then w.ticks = w.ticks + FLIGHT end
  end
  walk(from, FLIGHT)
  local damage = 0
  local function most(dealt)
    local top = 0
    for _, resist in ipairs(resists) do top = math.max(top, dealt(resist)) end
    return top
  end
  for _, w in ipairs(worms) do
    if w.ticks > 0 then
      local proto = w.entity.prototype
      local ap = gunproto.attack(proto)
      local spit = most(function(resist) return threat.per_shot(threat.bite(proto), resist) end)
      damage = damage + spit * (1 + math.ceil(w.ticks / math.max(ap.cooldown or SPIT, SPIT)))
    end
  end
  local fighting = 0
  for _, t in ipairs(alive(group)) do fighting = fighting + volleys(t) / plan.rate end
  for _, f in ipairs(foes(e, group)) do
    if f.proto.type == "unit" then
      damage = damage + f.n * most(function(resist) return threat.unit_dps(f.proto, resist) end) * (fighting + FLIGHT / 60)
    end
  end
  return {damage = damage, seconds = total / 60}
end

-- Whether these spidertrons take `group` from `from` without wrecking one: fleet_guns' plan with what it costs, or nil and why not.
local function fleet_plan(rec, group, members, from)
  local plan, no = fleet_guns(rec, group, members)
  if not plan then return nil, no end
  local cost = worst(rec, group, plan, from)
  plan.damage = cost.damage
  if plan.damage > plan.health * TUNE.wreck_limit then
    return nil, {code = "fleet_would_wreck", damage = math.floor(plan.damage), health = math.floor(plan.health)}, plan
  end
  return plan
end

local function middle_of(members, at)
  local x, y = 0, 0
  for _, m in ipairs(members) do
    local p = at(m)
    x, y = x + p.x, y + p.y
  end
  return {x = x / #members, y = y / #members}
end

local function summary(job)
  local out = {}
  for _, m in ipairs(job.fleet) do
    local v = m.vehicle
    out[#out + 1] = v.valid and {vehicle = m.name, health = math.floor(v.health), health_lost = math.floor(m.health - v.health),
        ammo_used = math.max(m.rounds - rounds(v), 0), sent_home = m.why and words.say(m.why), position = util.pos(v.position)}
      or {vehicle = m.name, destroyed = true, sent_home = m.why and words.say(m.why)}
  end
  return out
end
clear_walk.fleets.report = summary

local function told(list)
  local parts = {}
  for _, s in ipairs(list) do
    parts[#parts + 1] = s.vehicle .. (s.destroyed and ": destroyed" or (": " .. s.health_lost .. " health lost, " .. s.ammo_used .. " ammo used")) ..
      (s.sent_home and (" (" .. s.sent_home .. ")") or "")
  end
  return table.concat(parts, "; ")
end
clear_walk.fleets.words = function(job) return ". " .. told(summary(job)) end

-- The fight is over (`why`: nil when the nests are dead): all go home, then the job ends.
local function head_home(job, why)
  job.ending, job.since = why, game.tick
  job.returning = true
  for _, m in ipairs(job.fleet) do
    if m.vehicle.valid then send_home(m) end
  end
end

-- Each of them looked at: one somebody got into is theirs, and every EVERY ticks a hurt or empty one goes home and one on its way
-- there is kept going. Those still in the fight, on the ticks it looks.
local function watch(rec, job)
  local e = rec.entity
  -- Somebody got into one: it is theirs at once - their targeting back, the way it was sent taken away - and out of this fight.
  for _, m in ipairs(job.fleet) do
    local v = m.vehicle
    local who = not m.gone and v.valid and route.occupant(v)
    if who and who ~= e then
      restore(m)
      motion.stop(v)
      m.gone, m.ended, m.why = true, true, {code = "fleet_taken", who = route.who(who)}
    end
  end
  if game.tick % EVERY ~= 0 then return end
  local fighting = {}
  for _, m in ipairs(job.fleet) do
    local v = m.vehicle
    if not m.gone and not v.valid then m.gone, m.why = true, m.why or "destroyed" end
    if not m.gone and not m.homing then
      if v.health < v.max_health * HURT then send_home(m, "below " .. math.floor(HURT * 100) .. "% health")
      elseif rounds(v) == 0 then send_home(m, "out of ammo")
      else fighting[#fighting + 1] = m end
    elseif m.homing and not job.returning and v.valid and util.distance(v.position, m.start) > 6 then
      motion.keep(v, m.start) -- (its way was taken from it)
    end
  end
  return fighting
end

local BLAST_WAIT = 5 * 60 -- its own aim kept off this long, something of ours by what it would shoot: sent home
-- The blast rule (crew/shot) for one still fighting: ours by the target it is sent against (`at`, nil: none) sends it home; ours by
-- something its own aim would shoot only keeps that aim off while it lasts.
local function aim(rec, m, at)
  local name, range = defense.widest_area(m.vehicle)
  local ok, hit = true, nil
  local function home()
    send_home(m, "its rockets would reach " .. (hit and ("your " .. hit.name .. " at " .. serpent.line(util.pos(hit.position))) or "the spidertron itself"))
  end
  if name and at then ok, hit = shot.clear_to_fire(rec, name, at, {body = m.vehicle, range = range}) end
  if not ok then return home() end
  -- (The fleet's own walk together, biters on all of them: not counted as ours round a biter, or none would ever fire.)
  if name then ok, hit = shot.aim_may_fire(rec, name, {body = m.vehicle, range = range, but = "spider-vehicle"}) end
  switch(m, ok)
  if ok then m.held = nil
  else
    m.held = m.held or game.tick
    if game.tick - m.held > BLAST_WAIT then home() end
  end
end

-- While the clear only waits (the engineer gets away from a bite) they fight on by themselves, watched all the same.
function M.waiting(rec, job)
  local at = job.engaged and job.engaged.valid and job.engaged.position
  for _, m in ipairs(watch(rec, job) or {}) do
    aim(rec, m, at or nil)
  end
end

function stages.fleet(rec, job)
  local e = rec.entity
  local fighting = watch(rec, job)
  if not fighting then return end

  if job.returning then
    local out = false
    for _, m in ipairs(job.fleet) do
      if not m.gone and m.vehicle.valid then
        if util.distance(m.vehicle.position, m.start) > 6 then
          motion.keep(m.vehicle, m.start)
          out = true
        end
      end
    end
    if out and game.tick - job.since < WAY_HOME then return end
    return finish(rec, job, job.ending)
  end
  -- (Home early: it stops being watched once it is there.)
  if #fighting == 0 then return head_home(job, "none of them can go on") end

  local left = alive(job.group)
  if #left == 0 then
    for _, group in ipairs(job.groups) do
      if #alive(group) > 0 then
        local plan, no = fleet_plan(rec, alive(group), fighting, middle_of(fighting, function(m) return m.vehicle.position end))
        if not plan then return head_home(job, "the next nest can't be taken with them: " .. words.say(no)) end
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
    local views = seen(left)
    if not (engaged and engaged.valid) then engaged = next_target(job.fleet_from, views).entity end
    job.engaged, job.standing = engaged, #fighting
    local places = spots(job.fleet_from, job.plan, views, #fighting, seen({engaged})[1])
    for i, m in ipairs(fighting) do m.spot = places[i] end
  end
  for _, m in ipairs(fighting) do
    local v = m.vehicle
    aim(rec, m, engaged.position)
    if not m.homing then
      if util.distance(v.position, m.spot) > 3 then
        motion.keep(v, m.spot)
      end
    end
  end
end

-- However the job ends (not while it only waits): nothing left walking on, every targeting setting as its owner had it.
function M.release(job)
  for _, m in ipairs(job.fleet or {}) do
    if m.vehicle.valid and not m.gone then
      restore(m)
      motion.stop(m.vehicle)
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
  for _, l in ipairs(left) do l.why = words.say(l.why) end
  local ready = {}
  for _, v in ipairs(chosen) do
    local why = remote.refusal(rec, v)
    if why then left[#left + 1] = {vehicle = v.entity_label or route.name(v), at = util.pos(v.position), why = why}
    else
      ready[#ready + 1] = v
      -- (Within reach it is loaded from the pack and its trunk, as by hand; farther off it takes what is in its slots.)
      if e.can_reach_entity(v) then defense.load_vehicle(rec, v, threat.enemies(e.surface, e.force, job.groups[1][1].position, threat.AT_VEHICLE), job.groups[1]) end
    end
  end
  local names = {}
  for _, v in ipairs(remote.given(rec)) do names[v.entity.unit_number] = v.label end
  local members = {}
  for i, v in ipairs(ready) do
    members[i] = {vehicle = v, name = names[v.unit_number] or v.entity_label or (route.name(v) .. " " .. i),
      start = util.pos(v.position), health = v.health, rounds = rounds(v)}
  end
  local from = middle_of(members, function(m) return m.start end)
  local plan, no = fleet_plan(rec, job.groups[1], members, from)
  for _, out in ipairs(plan and plan.dropped or {}) do left[#left + 1] = {vehicle = out.vehicle, why = words.say(out.why)} end
  if not plan then
    local why = {}
    for _, l in ipairs(left) do why[#why + 1] = l.vehicle .. ": " .. l.why end
    util.fail("Not started, the nearest group (at " .. serpent.line(util.pos(job.groups[1][1].position)) .. ") can't be beaten with them: " ..
      words.say(no) .. (#why > 0 and (". Left out - " .. table.concat(why, "; ")) or ""))
  end
  job.fleet_from = middle_of(plan.members, function(m) return m.start end)
  job.fleet, job.group, job.plan, job.stage, job.since = plan.members, job.groups[1], plan, "fleet", game.tick
  job.methods = {spidertrons = true}
  job.left_out = #left > 0 and left or nil
  job.describe = job.describe .. " with " .. #plan.members .. " spidertron(s), nobody aboard"
  plan.method = "spidertrons"
  local set_off = clear_walk.announce(rec, job, plan, job.group)
  local started = jobs.start(rec, "clear", job)
  started.set_off = set_off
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
