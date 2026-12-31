-- Clear job: the last stages (drive, combat, leave, hunt), the `clear` job kind, the sizer and the tool.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local arms = require("scripts.knowledge.arms")
local geometry = require("scripts.core.geometry")
local words = require("scripts.words.init")
local marks = require("scripts.crew.marks")
local enemies = require("scripts.core.enemies")
local turret_filter = require("scripts.core.turret_filter")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local vehicle = require("scripts.combat.vehicle")
local route = require("scripts.crew.vehicle_route")
local H = defense.h
local M = require("scripts.combat.clear_shared")
local clear_estimate = require("scripts.combat.clear_estimate")
local clear_edge = require("scripts.combat.clear_edge")
local clear_scan = require("scripts.combat.clear_scan")
local engineer = require("scripts.crew.engineer")
local motion = require("scripts.crew.motion")
local clear_stages = require("scripts.combat.clear_stages")
local clear_walk = require("scripts.combat.clear_walk")
local volley = require("scripts.combat.defense_volley")
local turret_need = require("scripts.combat.turret_need")
local containers = require("scripts.core.containers")
local gunproto = require("scripts.core.gun_proto")
local remote = require("scripts.combat.vehicle_remote")
local fleet = require("scripts.combat.clear_fleet")
local clear_late = require("scripts.combat.clear_late")
local ROAMER_SEEN = clear_estimate.ROAMER_SEEN
local choose = clear_estimate.choose
local describe_units = clear_estimate.describe_units
local match = require("scripts.combat.match")
local retarget = clear_estimate.retarget
local board_load = clear_estimate.board_load
local roamers = clear_estimate.roamers
local fired_at = clear_estimate.fired_at
local standoff = clear_edge.standoff
local BASE_RADIUS = clear_scan.BASE_RADIUS
local CHEST_ROUNDS = clear_scan.CHEST_ROUNDS
local GROUP_TICKS = clear_scan.GROUP_TICKS
local POINT_RADIUS = clear_scan.POINT_RADIUS
local SCAN = clear_scan.SCAN
local KIT_TURRETS = clear_scan.KIT_TURRETS
local alive = clear_scan.alive
local counts = clear_scan.counts
local fight = clear_scan.fight
local foes = clear_scan.foes
local groups = clear_scan.groups
local home = clear_scan.home
local targets = clear_scan.targets
local worm_range = clear_scan.worm_range
local aim = clear_stages.aim
local nearest_left = clear_stages.nearest_left
local cease = clear_stages.cease
local hurt = clear_stages.hurt
local shoot = clear_stages.shoot
local HUNT_RADIUS = clear_walk.HUNT_RADIUS
local HUNT_TICKS = clear_walk.HUNT_TICKS
local away = clear_walk.away
local finish = clear_walk.finish
local loose = clear_walk.loose
local next_stage = clear_walk.next_stage
local walk = clear_walk.walk
local count_dead = clear_walk.count_dead
local clear_vehicle = require("scripts.combat.clear_vehicle")
local stages = clear_walk.stages

local function ceased(force)
  return "our side holds a cease-fire with the " .. force .. " force, so neither my gun nor our turrets fire at it. " ..
    "Whoever set the cease-fire (a mod, a scenario, an admin) lifts it"
end

-- In a car or tank: driven (the drive job's own steering) until it is nearly in range, then it fights without stopping.
function stages.drive(rec, job)
  local e, v = rec.entity, job.plan.vehicle
  if not v.valid then return finish(rec, job, "the vehicle is gone") end
  job.home = job.home or util.pos(v.position)
  job.full = job.full or v.health
  if e.vehicle == v then board_load(rec, job) end
  aim(rec, job, v.position, job.plan.range) -- (so the fight's first tick has its list and target)
  local target, td = nearest_left(job, v.position)
  if not target then
    if e.vehicle == v then engineer.leave_vehicle(rec) end
    cease(rec)
    next_stage(job, "pick")
    return
  end
  if e.vehicle == v and td <= job.plan.range + 12 then
    job.since, job.orbit, job.engaged, job.clearing, job.current = game.tick, {}, nil, nil, nil
    next_stage(job, "combat")
    return
  end
  if not job.current then
    job.current = {vehicle = v, target = away(target.position, v.position, job.plan.range * 0.8), leave = false,
      stage = e.vehicle == v and "drive" or "approach"}
  end
  if jobs.kinds.drive.tick(rec, job.current) then job.current = nil end
end
-- Swaps the vehicle's guns between area and direct ammo for the situation; the plan follows the ammo of the gun it fires, and what was done is kept for the result.
local function tune_ammo(rec, job, v, plan, center)
  local r = defense.tune_vehicle_ammo(rec, v, center)
  if not (r and r.swapped > 0) then return end
  job.ammo_swaps = (job.ammo_swaps or 0) + r.swapped
  job.ammo_notes = job.ammo_notes or {}
  for _, n in ipairs(r.notes) do if #job.ammo_notes < 6 then job.ammo_notes[#job.ammo_notes + 1] = n end end
  local inv = containers.ammo_of(v)
  local slot = plan.gun and inv and inv[plan.gun]
  if slot and slot.valid_for_read then plan.ammo, plan.blast = slot.name, (threat.blast(slot.name)) end
end
local function circle(plan, target)
  return standoff(plan.range, target and worm_range(target) or 0, plan.min)
end
-- From a vehicle, always on the move (vehicle.orbit): round one nest or worm after another, firing; what is left of the biters
-- after the last one too. Then (or to get out of it) off to a distance before stopping.
function stages.combat(rec, job)
  local e, v, plan = rec.entity, job.plan.vehicle, job.plan
  if not (v.valid and e.vehicle == v) then return finish(rec, job, "the " .. (plan.method == "vehicle" and "vehicle" or "spidertron") .. " is gone") end
  local function leave(why)
    job.leave_why, job.since = why, game.tick
    next_stage(job, "leave")
  end
  local engaged = job.engaged
  if not (engaged and engaged.valid) then
    engaged = nil
    for _, t in ipairs(alive(job.group)) do
      if not engaged or util.distance(v.position, t.position) < util.distance(v.position, engaged.position) then engaged = t end
    end
    job.engaged = engaged
  end
  if engaged then job.center = {x = engaged.position.x, y = engaged.position.y} end
  local shot = aim(rec, job, v.position, plan.range)
  if not engaged then
    -- (Nothing left but biters: seen off from the seat, not stepped out among.)
    job.clearing = job.clearing or game.tick
    if not shot or util.distance(v.position, shot.position) > plan.range + 10 or game.tick - job.clearing > 20 * 60 then return leave() end
  end
  if v.health < job.full * 0.4 then return leave("the " .. route.name(v) .. " was getting wrecked") end
  -- (Little fuel left anywhere it can reach: out while it lasts, with none on foot at once.)
  local _, left
  if v.type == "car" and game.tick % 60 == 0 then _, left = defense.vehicle_fuel(e, v) end -- (once a second: it counts pack and trunk)
  if left then
    if left <= 0 then
      job.left_vehicle = {vehicle = route.name(v), at = util.pos(v.position), why = words.say({code = "out_of_fuel"}), health = math.floor(v.health)}
      engineer.leave_vehicle(rec)
      cease(rec)
      local why = words.say({code = "veh_ran_dry", vehicle = route.name(v)})
      return clear_walk.fall_back(rec, job, why)
    end
    if left < clear_vehicle.FUEL_RESERVE then return leave("the " .. route.name(v) .. " was running out of fuel") end
  end
  if game.tick - job.since > GROUP_TICKS then return leave("the " .. route.name(v) .. " didn't finish them") end
  if plan.gun then
    engineer.aim(rec, {slot = plan.gun, vehicle = v})
    local inv = containers.ammo_of(v)
    if not inv[plan.gun].valid_for_read then
      -- (The best safe kind of all it holds, trunk and pack, against what is there; the plan follows the ammo it ends with.)
      local ok, held = retarget(rec, job, v)
      if not ok then return leave("the " .. route.name(v) .. " ran out of " .. plan.ammo .. "; still held: " .. words.say(held)) end
      engineer.aim(rec, {slot = plan.gun, vehicle = v})
    end
  end
  -- From the outside in: the post is a spot on the outer side of the group, round from where it is (decided every 20 ticks from the
  -- living group, nothing searched); pressed by biters or hurt it backs out for a little, then comes back.
  local m = job.orbit
  if engaged and game.tick >= (m.post_at or 0) then
    m.post_at = game.tick + 20
    local mark = job.mark
    if not mark or game.tick - mark.tick > 120 then job.mark = {tick = game.tick, health = v.health}
    elseif v.health < mark.health - v.max_health * 0.12 then
      m.pressed_until, job.mark = game.tick + 150, {tick = game.tick, health = v.health}
    end
    local close = 0
    for _, u in ipairs(job.scan and job.scan.list or {}) do
      if u.valid and u.type == "unit" and util.distance(u.position, v.position) < 12 then close = close + 1 end
    end
    if close >= 3 then m.pressed_until = game.tick + 100 end
    if v.type == "spider-vehicle" then
      m.post, m.side = clear_edge.post(job.group, v.position, engaged, plan, m.side or 1, game.tick < (m.pressed_until or 0))
    else
      m.avoid = clear_edge.zones(job.group, engaged)
    end
  end
  if not engaged then m.post, m.avoid = nil, nil end
  vehicle.orbit(rec, m, v, job.center or e.position, circle(plan, engaged), v.type ~= "spider-vehicle" and game.tick < (m.pressed_until or 0))
  -- (The trigger asks the blast rule, crew/shot's: nothing of ours by the shot, nor the vehicle itself.)
  local area = (plan.blast or 0) > 0 and plan.ammo or nil
  -- (Area or direct ammo by the situation, and a spidertron's own aim off only while area ammo is loaded and something is close: defense.tune_vehicle_ammo.)
  if game.tick % 15 == 0 then tune_ammo(rec, job, v, plan, engaged and engaged.position or nil) end
  local blocked = area and shot and game.tick % 5 == 0 and clear_vehicle.blocked(rec, job, area, shot.position)
  if blocked then return leave(blocked) end
  shoot(rec, shot, v.position, plan.range, area)
end
function stages.leave(rec, job)
  local e, v, plan = rec.entity, job.plan.vehicle, job.plan
  if not (v.valid and e.vehicle == v) then return finish(rec, job, job.leave_why and words.say(job.leave_why) or "the vehicle is gone") end
  if game.tick % 15 == 0 then tune_ammo(rec, job, v, plan, nil) end
  local center = job.center or e.position
  local shot = aim(rec, job, v.position, plan.range)
  local clear_of = util.distance(v.position, center) >= math.max(plan.range, 30) + 10 or #alive(job.group) == 0
  -- (This group is done and another waits, nothing on it: it goes straight on from the seat, driving, not out and in again.)
  if not job.leave_why and #alive(job.group) == 0 and not defense.any_hostile(e, 20) then
    for _, g in ipairs(job.groups) do
      if g ~= job.group and #alive(g) > 0 then return next_stage(job, "pick") end
    end
  end
  if (not clear_of or defense.any_hostile(e, 20)) and game.tick - job.since < 15 * 60 then
    vehicle.orbit(rec, job.orbit, v, center, math.max(plan.range, 30) + 10, true)
    shoot(rec, shot, v.position, plan.range, (plan.blast or 0) > 0 and plan.ammo or nil)
    return
  end
  -- Done with this group: another one waits (taken from the seat), or the job is over and the vehicle goes home with the engineer.
  if not job.leave_why then
    for _, g in ipairs(job.groups) do
      if g ~= job.group and #alive(g) > 0 then return next_stage(job, "pick") end
    end
  end
  if job.home and not job.parked then
    local _, left
    if v.type == "car" and game.tick % 60 == 0 then _, left = defense.vehicle_fuel(e, v) end
    job.home_since = job.home_since or game.tick
    local there = util.distance(v.position, job.home) <= 20
    -- (A car or tank is there once it stands there, braked below: from full speed that takes some twenty tiles, out again when it
    -- was passing.)
    if there then job.parked = v.type == "spider-vehicle" or math.abs(v.speed) <= 0.01
    elseif left and left <= 0 then job.parked, job.abandoned = true, {code = "out_of_fuel"}
    elseif game.tick - job.home_since > 120 * 60 then job.parked, job.abandoned = true, {code = "stuck_on_way_back"}
    else
      -- (Straight at it by the same steering that circles a target: round what is in the way, never stopping, no path asked for.)
      local m = job.orbit
      m.goal, m.post = job.home, v.type == "spider-vehicle" and job.home or nil
      vehicle.orbit(rec, m, v, job.home, 30)
      return
    end
  end
  cease(rec)
  if not motion.stopped(v) then return end
  if job.abandoned then
    job.left_vehicle = {vehicle = route.name(v), at = util.pos(v.position), why = words.say(job.abandoned), health = math.floor(v.health)}
  elseif v.health < (job.full or v.health) * 0.4 then
    job.left_vehicle = {vehicle = route.name(v), at = util.pos(v.position), why = words.say({code = "wrecked_left", health = math.floor(v.health)})}
  end
  if v.get_driver() == e then engineer.leave_vehicle(rec) end
  if job.leave_why then return finish(rec, job, words.say(job.leave_why)) end
  next_stage(job, "pick")
end
-- A sally's arming, from what is held, in a tick of its own (a few ms, apart from the weighing that sent it).
function stages.sally_arm(rec, job)
  defense.arm(rec, {unread = true, quiet = true, x = job.hunt_from.x, y = job.hunt_from.y}) -- (against what bites there)
  next_stage(job, "sally_fill")
end
-- (Arming does it all: the stage stays because a save can stand in it.)
function stages.sally_fill(_, job)
  next_stage(job, "sally_go")
end
-- A sally's way there: walked (the hunt itself finds no path) until what bites is near, then hunted.
function stages.sally_go(rec, job)
  local units = loose(rec.entity, job.hunt_from, job.hunt_radius or HUNT_RADIUS)
  local near
  for _, u in ipairs(units) do near = near or util.distance(rec.entity.position, u.position) <= 20 end
  local there, why = false, nil
  if not near and #units > 0 then there, why = walk(rec, job, job.hunt_from, false, false, 12, true) end
  if why then return finish(rec, job, why) end
  if near or there or #units == 0 then
    job.current, job.since = nil, game.tick
    engineer.halt(rec)
    next_stage(job, "hunt")
  end
end
-- After the last nest: what is left of it runs loose and would found a new one, so the job isn't done until the units are dead. A
-- survivor that runs into another nest is followed there only when the same estimate says that nest can be beaten.
function stages.hunt(rec, job)
  local e = rec.entity
  local from = job.hunt_from
  -- (Looked for every fifth tick; between, the ones seen that still live. `after_hunt`: a sweep, only what keeps the engineer from
  -- going for things (as far round it as kit.chased looks), then back to that stage.)
  local units = {}
  for _, u in ipairs(game.tick % 5 ~= 0 and job.hunt_seen or {}) do if u.valid then units[#units + 1] = u end end
  if #units == 0 then
    if job.after_hunt then units = loose(e, e.position, defense.kit.CHASE_RADIUS) else units = loose(e, from, job.hunt_radius or HUNT_RADIUS) end
  end
  job.hunt_seen = units
  if job.after_hunt and #units == 0 then
    cease(rec)
    job.stage, job.after_hunt, job.units_left, job.killed, job.met, job.move, job.biting, job.hunt_seen =
      job.after_hunt, nil, nil, nil, nil, nil, nil, nil
    job.sweep_short = nil
    return
  end
  job.units_left = #units
  job.met, job.killed = job.met or {}, job.killed or 0
  for _, u in ipairs(units) do job.met[u.unit_number] = u end
  count_dead(job)
  if #units == 0 then
    cease(rec)
    local more, left = clear_late.last_look(rec, job, choose)
    if more then next_stage(job, "pick") return end
    return finish(rec, job, left)
  end
  -- A survivor beside a nest we haven't taken on: evaluate it.
  if game.tick % 60 == 0 and not job.after_hunt then
    -- (One search for all of them: the nests not taken on, each read once; then who is within 40 tiles of one.)
    local known, strange = {}, {}
    for _, g in ipairs(job.groups) do for _, m in ipairs(g) do if m.valid then known[m.unit_number] = true end end end
    for _, t in ipairs((fired_at(e, targets(e, from, HUNT_RADIUS + 40, false)))) do
      if not known[t.unit_number] then strange[#strange + 1] = {entity = t, position = t.position, reach = 40 + util.body_radius(t.prototype)} end
    end
    for _, u in ipairs(#strange > 0 and units or {}) do
      local at, fresh = u.position, {}
      for _, t in ipairs(strange) do
        if util.distance(at, t.position) <= t.reach then fresh[#fresh + 1] = t.entity end
      end
      if #fresh > 0 then
        local group = groups(fresh, u.position)[1]
        local plan, why, lacks = choose(rec, job, group)
        if plan or lacks then
          -- (Short of something for it: `pick` goes for that first, as for any group, and says it if it can't.)
          clear_late.take(job, group, true)
          next_stage(job, "pick")
          return
        end
        why = why and words.say(why)
        job.fled_to = {at = util.pos(group[1].position), nests = #group, why = why}
        cease(rec)
        return finish(rec, job, "a survivor ran to the nest at " .. serpent.line(util.pos(group[1].position)) .. " that I can't take on: " .. why)
      end
    end
  end
  if game.tick - job.since > HUNT_TICKS then cease(rec) return finish(rec, job, "units of that nest are still loose") end
  local ammo = e.get_inventory(defines.inventory.character_ammo)
  local armed = false
  for i = 1, #ammo do armed = armed or ammo[i].valid_for_read end
  if not armed then
    cease(rec)
    return finish(rec, job, "no loaded gun to hunt the " .. #units .. " units left: " .. table.concat(H.weapons_text(e) or {"no gun held"}, ", ") ..
      (job.sweep_short and ("; " .. job.sweep_short) or ""))
  end
  if hurt(rec, job) then return end
  local gun = e.selected_gun_index or 1
  local ap = e.get_inventory(defines.inventory.character_guns)[gun]
  local loaded = e.get_inventory(defines.inventory.character_ammo)[gun]
  local range = ap.valid_for_read and arms.range_with(gunproto.attack(ap.prototype), loaded.valid_for_read and loaded.name or nil) or 15
  local nearest, nd
  for _, u in ipairs(units) do
    local d = util.distance(e.position, u.position)
    if not nd or d < nd then nearest, nd = u, d end
  end
  local roaming -- (only on a look)
  if game.tick % 5 == 0 then
    -- (What is shot at may be any that roams, not only the hunted: the survivors still on their way to the guns are not, and biting
    -- they were never fired at.)
    local list = {}
    roaming = {}
    for _, u in ipairs(defense.hostile_near(e, math.max(range, 14))) do
      if enemies.is_roaming(u.type) then
        roaming[#roaming + 1] = u
        if util.distance(e.position, u.position) <= 14 then list[#list + 1] = u end
      end
    end
    rec.defense = rec.defense or {}
    if #list > 0 then job.move = defense.kite(rec, list)
    elseif nd > range - 2 and not job.holding then job.move = H.step_toward(e, nearest.position.x - e.position.x, nearest.position.y - e.position.y)
    else job.move = nil end
  end
  motion.step(rec, job.move)
  local shot = engineer.choose(rec, "hunt", {about = roaming, group = units, held = job.biting})
  job.biting = shot.held
  shoot(rec, shot.target, e.position, range)
end
-- While it walks or waits: a roaming enemy coming (outside what the nests there send, which the plan counted) that it would not come
-- through on foot ends the job at once and the engineer falls back from it (defense.lua), rather than walking on into it. Shelling from among
-- loaded turrets of ours, enough for how many come, it stays - the counterattack the shells bring is what they stand there for - until it is
-- hurt itself.
local HURT = 0.6
local function roamer_alarm(rec, job)
  local e = rec.entity
  if e.vehicle then return nil end
  local near, nests = {}, nil
  for _, u in ipairs(roamers(e, e.position, ROAMER_SEEN)) do
    if not nests then
      nests = {}
      for _, t in ipairs(job.all or {}) do if t.valid then nests[#nests + 1] = t.position end end
    end
    local at = u.position
    local theirs = job.first ~= nil and util.distance(job.first, at) < 60
    for _, p in ipairs(nests) do
      if theirs or util.distance(p, at) < 40 then theirs = true break end
    end
    if not theirs then near[#near + 1] = u end
  end
  job.holding = nil
  if #near == 0 then return nil end
  local covered = (job.stage == "artillery" or job.stage == "guard" or job.stage == "hunt" or job.stage == "siege_fire" and job.siege.early)
    and e.health > e.max_health * HURT
    and defense.loaded_turrets_near(e, e.position) >= defense.turrets_to_hold(#near)
  if covered and job.stage ~= "hunt" then return nil end
  -- (With no nest of its own, a hunt or a sally, it is judged as it set out: crowd by crowd.)
  local _, why, crowd, risk = match.meets(rec, near, #(job.all or {}) == 0 and "apart" or "together")
  -- (A hunt its owner insisted on goes on while it isn't a sure death.)
  if why and job.forced and risk <= 1 then why = nil end
  -- (Hunting from among the turrets: they aren't walked away from toward more than it can meet on foot.)
  if covered then job.holding = why and true or nil return nil end
  if why then return describe_units(crowd) .. " coming at " .. serpent.line(util.pos(crowd[1].position)) .. ", which I can't meet on foot (" .. words.say(why) .. ")" end
end
-- A job in which nothing has fallen for this long is over, whatever it is doing (a fight that makes no progress, a walk that never
-- arrives, a wait nobody ends): it says where it stood, and a vehicle is left first.
local STALL_TICKS = 10 * 60 * 60
local function stalled(rec, job)
  if game.tick % 60 ~= 0 or not job.all or job.stage == "hunt" or job.stage == "leave" then return end
  local left = #alive(job.all)
  if not job.left_count or left < job.left_count or not job.fell_at then job.left_count, job.fell_at = left, game.tick end
  if game.tick - job.fell_at <= STALL_TICKS then return end
  local why = {code = "clear_stalled", minutes = math.floor(STALL_TICKS / 3600), left = left, all = #job.all, stage = job.stage}
  local v = job.plan and job.plan.vehicle
  if v and v.valid and rec.entity.vehicle == v then
    job.leave_why, job.since = why, game.tick
    next_stage(job, "leave")
    return true
  end
  cease(rec)
  return true, finish(rec, job, words.say(why))
end
local function run(rec, job)
  local done, result
  if not job.over then done, result = stalled(rec, job) end -- (ending: stages.over has its own patience)
  if done then return result end
  -- (With spidertrons sent ahead the engineer is not on its way there.)
  -- (On the way to a siege's stand with turrets to put up, somebody coming is the siege's to answer: they go up there.)
  if game.tick % 20 == 0 and not job.fleet and not job.over and not M.siege_answers(rec, job) then
    local why = roamer_alarm(rec, job)
    if why then return clear_walk.fall_back(rec, job, why) end
  end
  if job.turrets then clear_walk.tally(job) clear_walk.retake(rec, job) end
  -- (Over and fetching its turrets: the reflex's trigger, held as in an escape - a character doesn't keep it by itself.)
  if job.over and rec.shooting and rec.aim then engineer.aim(rec, {at = rec.aim}) end
  -- (Burning ground under it: off it before the stage goes on. The siege's fire stage sees to its own.)
  if job.burnt and job.stage ~= "siege_fire" and H.step_off(rec, job, alive(job.group or {})[1]) then return end
  return stages[job.stage](rec, job)
end
jobs.kinds.clear = {
  start = function(_, args) return args end,
  release = function(job)
    if job.volley then volley.release(job.volley) end
  end,
  ended = function(job)
    if job.fleet then fleet.release(job) end
    if job.obtain and job.obtain.current then jobs.release(job.obtain.current) end
    turret_filter.off(job)
  end,
  -- (A hunt it went on by itself, a sally: what it was doing goes on, and the sally told its own end.)
  finished = function(rec, job)
    if not job.sally then return false end
    jobs.go_on(rec, job.aside)
    return true
  end,
  put_down = function(job)
    local all = {}
    for _, list in ipairs({job.turrets or {}, job.guard_turrets or {}}) do
      for _, t in ipairs(list) do all[#all + 1] = t end
    end
    return all
  end,
  waiting = function(rec, job) if job.fleet then fleet.waiting(rec, job) end end,
  -- (For the arming it waits behind: the vehicle it would fight from with what is held now, nil when it would not fight from one.)
  vehicle = function(rec, job)
    for _, group in ipairs(job.groups) do
      local left = alive(group)
      if #left > 0 then
        local ok, plan = pcall(choose, rec, job, left)
        if not ok then util.unexpected("clear plan", plan) end
        return ok and plan and plan.vehicle or nil
      end
    end
  end,
  fighting = clear_walk.fighting,
  -- (What it keeps back is said as it stands at the end of each of its ticks.)
  tick = function(rec, job)
    local done, result = run(rec, job)
    M.keeps(job)
    return done, result
  end,
}

---------------------------------------------------------------------------
-- What the job needs fetched
local GUN_MARGIN = 1.75    -- on the rounds the engineer's own gun needs for all the enemies' health, after their resistances
local PACK_MARGIN = 1.5    -- on the damage the turrets are expected to take, in repair durability
local PACKS_CAP, CAPSULES_CAP, ROBOTS_CAP = 30, 40, 20
-- The sizes of the supplies an extermination of `list` (spawners and worms) takes, from what the enemies are (their health, what they
-- resist, what the nests send) and what fires at them: `sizer.gun(gun, ammo)` the items of ammo for the engineer's own gun,
-- `sizer.turrets(turret_proto, ammo)` {turrets, each (items per turret), damage}, `sizer.packs(item, turrets, damage)`, `.capsules`, `.robots`.
-- Used by kit.fetch_plan (clear's arming, and arm when a nest is near the place it arms for). Transient: never stored.
function M.sizer(rec, list)
  local e = rec.entity
  local found = groups(list, e.position)
  local all, by = {}, {}
  local hp, units = 0, 0
  for _, g in ipairs(found) do
    for _, f in ipairs(foes(e, g)) do
      if not by[f.proto.name] then by[f.proto.name] = {proto = f.proto, n = 0, health = 0}; all[#all + 1] = by[f.proto.name] end
      by[f.proto.name].n, by[f.proto.name].health = by[f.proto.name].n + f.n, by[f.proto.name].health + f.health
      hp = hp + f.health
      if f.proto.type ~= "unit-spawner" then units = units + f.n end
    end
  end
  local entries = {}
  for _, f in ipairs(all) do entries[#entries + 1] = threat.entry(f.proto, f.n, f.health / f.n) end
  local sizer = {foes = all, health = hp, units = units, groups = #found, expect = {enemies = entries, bearing = true, reach_first = true}}
  local function mag(ammo) return math.max(prototypes.item[ammo].magazine_size or 1, 1) end
  -- The engineer's own gun: the rounds for every enemy's health, as `fight` counts them (the nests' units included).
  function sizer.gun(gun, ammo)
    local ap = gunproto.attack(prototypes.item[gun])
    local st = threat.shot_stats(e.force, ap, ammo)
    local seconds = fight(all, ammo, st.rate, st.mult, {})
    if not seconds then return nil end
    return math.ceil(threat.rounds_for(ammo, seconds * st.rate * GUN_MARGIN) / mag(ammo)), seconds
  end
  -- Turrets: as the plan that judges the fight counts them (turret_need), group by group: the most turrets any group takes, the
  -- magazines of all of them. Never fewer than a siege's front takes: which way a group is taken is only judged once it is armed.
  function sizer.turrets(proto, ammo)
    local stats = threat.shot_stats(e.force, gunproto.attack(proto), ammo, proto.name)
    local n, magazines, damage = turret_need.SIEGE_FRONT, 0, 0
    for _, g in ipairs(found) do
      local need = turret_need.need(e, g, foes(e, g), proto, ammo, stats)
      if not need then return nil end
      n = math.max(n, need.n)
      magazines = magazines + need.magazines
      damage = damage + need.incoming * need.seconds / 2
    end
    return {turrets = n, each = math.max(math.ceil(magazines / n), H.AMMO_START), damage = damage}
  end
  function sizer.packs(item, turrets, damage)
    -- (The documented accessor, LuaItemPrototype.get_durability; with none readable the damage doesn't count, only the turrets: never a
    -- guessed durability that would inflate the count.)
    local ok, durability = pcall(function() return prototypes.item[item].get_durability() end)
    if not (ok and type(durability) == "number" and durability > 0) then
      sizer.durability_unknown = true
      return math.min(math.ceil(turrets / 2), PACKS_CAP)
    end
    return math.min(math.max(math.ceil(turrets / 2), math.ceil(damage * PACK_MARGIN / durability)), PACKS_CAP)
  end
  sizer.capsules = math.min(math.ceil(units / 3), CAPSULES_CAP)
  sizer.robots = math.min(math.ceil(hp / 2000), ROBOTS_CAP)
  return sizer
end
-- (arm, for a nest near the place it arms for: kit.fetch_plan.)
defense.job_sizer = function(rec, at)
  local list = targets(rec.entity, at, 60)
  return #list > 0 and M.sizer(rec, list) or nil
end
-- (note_attack's: what to tell of a bite on `entity` - the hunt to call when the engineer comes through the enemies there with its own
-- gun, else nil. Not offered with a nest inside the hunt's radius: `clear` would go for the nest.)
local HUNT_CALL_RADIUS = 30
defense.hunt_note = function(rec, entity)
  if defense.sally and defense.sally.coming(entity) then
    return "I go and hunt them myself (job_done says how it went, then I go back to what I was doing). Fortify only if more keep coming."
  end
  local e, at = rec.entity, entity.position
  if e.vehicle or enemies.any_near(e.surface, e.force, at, HUNT_CALL_RADIUS, enemies.BASE_TYPES) then return nil end
  local units = fired_at(e, roamers(e, at, HUNT_CALL_RADIUS))
  if #units == 0 or not match.meets(rec, units, "apart") then return nil end
  -- (One answer with the sally's: it goes, or this says why it doesn't.)
  local why = defense.sally and defense.sally.why_not(rec, entity)
  local own = why and ("I don't go by myself: " .. why) or "I go by myself only if it goes on (my turrets there get a while first)"
  return string.format("I can take the %d there with my own gun. %s. Call clear (x %d, y %d, radius %d) to hunt them now (it replaces the job I'm on, " ..
    "a queued task goes back to the queue; hand-crafting goes on). Fortify (urgent true, x, y) only if more keep coming.",
    #units, own, math.floor(at.x), math.floor(at.y), HUNT_CALL_RADIUS)
end
-- Everything of one cluster round `list`: nests and worms within LINK of a member are the cluster's, inside the asked radius or not (a job
-- narrowed to a radius would else leave a neighbour out, and its own walk would be refused for passing it).
local function connected(e, list)
  local seen, out = {}, {}
  for _, t in ipairs(list) do if not seen[t.unit_number] then seen[t.unit_number] = true; out[#out + 1] = t end end
  local k = 1
  while out[k] and #out < 300 do
    for _, n in ipairs(targets(e, out[k].position, clear_scan.LINK)) do
      if not seen[n.unit_number] then seen[n.unit_number] = true; out[#out + 1] = n end
    end
    k = k + 1
  end
  return out
end
-- A blocker met on a walk: its cluster is taken first when the estimate says it can be (`clear_walk.walk` asks). True when adopted.
function M.adopt(rec, job, t)
  job.adopted = job.adopted or {}
  if not t.valid or job.adopted[t.unit_number] then return false end
  job.adopted[t.unit_number] = true
  local e = rec.entity
  local known = {}
  for _, m in ipairs(alive(job.all)) do known[m.unit_number] = true end -- (the job's own dead stay in it)
  local fresh = {}
  for _, m in ipairs((fired_at(e, connected(e, {t})))) do if not known[m.unit_number] then fresh[#fresh + 1] = m end end
  if #fresh == 0 then return false end
  local group = groups(fresh, e.position)[1]
  local ok, plan, why = pcall(choose, rec, job, group)
  if not ok then util.unexpected("clear plan", plan) end
  if not (ok and plan) then job.blocker_why = ok and why or util.words(plan) return false end
  table.insert(job.groups, 1, group)
  for _, m in ipairs(group) do job.all[#job.all + 1] = m end
  local spawners = counts(group)
  job.total, job.spawners, job.followed = job.total + #group, job.spawners + spawners, (job.followed or 0) + 1
  job.current, job.detour = nil, nil
  engineer.halt(rec)
  next_stage(job, "pick")
  return true
end
-- What the engineer carries and what it would fetch (`wants`: kit.fetch_plan's), as one string: what a refusal was made with.
local REFUSED_TICKS = 10 * 3600
local function gear_key(rec, wants)
  local e = rec.entity
  local parts = {}
  for _, st in ipairs(e.get_main_inventory().get_contents()) do parts[#parts + 1] = st.name .. "=" .. st.count end
  for _, inv in ipairs({defines.inventory.character_guns, defines.inventory.character_ammo}) do
    local list = e.get_inventory(inv)
    for i = 1, #list do if list[i].valid_for_read then parts[#parts + 1] = list[i].name .. "=" .. list[i].count end end
  end
  for _, w in ipairs(wants) do parts[#parts + 1] = "chest " .. w.item .. "=" .. w.count end
  table.sort(parts)
  return table.concat(parts, ",")
end
-- The `clear` tool.
function M.tool(rec, args)
  local e = rec.entity
  -- A vehicle named that is not there (destroyed, mined: the owner's tank was) is said before anything is fetched or started.
  if type(args.vehicle) == "string" and not remote.is_group(args) then
    local have, names = false, {}
    for _, v in ipairs(route.vehicles(e)) do
      names[#names + 1] = route.name(v) .. " at " .. serpent.line(util.pos(v.position))
      if vehicle.is_named(rec, v, args.vehicle) then have = true end
    end
    if not have then
      util.fail("No vehicle of yours called " .. args.vehicle .. " exists on this surface (it was destroyed or mined) - nothing was fetched or started. " ..
        (#names > 0 and ("Vehicles you have: " .. table.concat(names, "; ") .. ".") or "You have no car, tank or spidertron here."))
    end
  end
  local named = args.x ~= nil or args.y ~= nil
  if named and (type(args.x) ~= "number" or type(args.y) ~= "number") then util.fail("x and y must both be numbers") end
  -- (With no point it is "near the base".)
  local center = named and {x = args.x, y = args.y} or locate.base(rec, (util.asking(rec))) or home(rec)
  local radius = args.radius or (args.polluted and SCAN) or (named and POINT_RADIUS) or BASE_RADIUS
  -- No point: the nearest group to the engineer, wherever it is (a radius alone doesn't centre the search on the base).
  local list = (named or args.polluted) and targets(e, center, math.min(radius, SCAN), not named, args.polluted) or {}
  -- "The nearest nest": with no point, no radius and nothing near the base, the nearest group of nests on charted ground at any
  -- distance (it was 451 tiles away and clear said there was nothing).
  local far, spared
  if #list == 0 and not named and not args.polluted then
    local anywhere
    anywhere, spared = fired_at(e, targets(e, nil, nil, true))
    local best, best_d = geometry.nearest(anywhere, e.position)
    if best then
      center, far = best.position, math.floor(best_d)
      list = targets(e, center, 60)
    end
  end
  -- (Another force's turrets and characters are seen but never cleared: a refusal for want of targets says they stand there.)
  local function armed_there()
    local found = enemies.near(e.surface, e.force, center, math.min(radius, SCAN), enemies.ARMED_TYPES)
    if #found == 0 then return "" end
    table.sort(found, function(a, b) return a.unit_number < b.unit_number end)
    return " What stands there is another force's (" .. describe_units(found) .. " of force " .. found[1].force.name ..
      "): a player's buildings and characters are never a target of clear."
  end
  local here
  list, here = fired_at(e, list)
  spared = here or spared
  if #list == 0 and remote.is_group(args) then
    util.fail(spared and ("Not started: " .. ceased(spared)) or ("No enemy nests or worms there for them to take: nothing was sent." .. armed_there()))
  end
  if #list == 0 then
    local units, spared_units = fired_at(e, args.polluted and {} or loose(e, center, math.min(radius, SCAN)))
    if #units == 0 then
      spared = spared or spared_units
      if spared then util.fail("Not started: " .. ceased(spared)) end
      if not named and not args.polluted then
        util.fail("No enemy nests or worms on charted ground or in sight, at any distance, and no loose units near the base." .. armed_there())
      end
      -- (Another point of this request - or of the owner's recent ones - with an enemy base near: said, with how to go there, never silently taken.)
      local other = ""
      local spots = marks.current(rec.id)
      if #spots == 0 then spots = marks.recalled(rec) end
      for _, p in ipairs(spots) do
        if p.surface == e.surface.name and util.distance(p, center) > radius
          and enemies.any_near(e.surface, e.force, {x = p.x, y = p.y}, 60, enemies.BASE_TYPES) then
          other = " The enemies you were shown are at your other ping " .. geometry.short_text(p) .. ": clear x " ..
            string.format("%g", geometry.pos(p).x) .. " y " .. string.format("%g", geometry.pos(p).y) .. "."
          break
        end
      end
      util.fail("No enemy nests, worms or units " .. (args.polluted and "that your pollution reaches " or "") .. "within " .. radius .. " tiles of " ..
        geometry.short_text(center) .. "." .. other .. armed_there())
    end
    defense.arm_up(rec, {held_only = true, unread = true, x = center.x, y = center.y})
    local _, why, crowd, risk = match.meets(rec, units, "apart")
    -- (`force`: the owner, told what it expects to lose, insists. Never into a sure death.)
    if why and not (args.force == true and risk <= 1) then
      util.fail("Not started: " .. describe_units(crowd) .. " together near " .. geometry.short_text(crowd[1].position) .. ", which I can't meet on foot (" .. words.say(why) .. ")" ..
        (risk <= 1 and ". If your owner, told this, still insists: clear again with force true." or ""))
    end
    local job = clear_walk.hunt_job(center, #units)
    job.forced = why and true or nil
    local started = jobs.start(rec, "clear", job)
    started.units, started.set_off = #units, clear_walk.announce(rec, job, {}, nil)
    started.automation = "I hunt them with my own gun, kiting; job_done says how many are left."
    return started
  end
  list = fired_at(e, connected(e, list))
  local found = groups(list, e.position)
  -- (Where arm gets its threat from when it is asked for next: the nest this was sent to.)
  rec.defense = rec.defense or {}
  rec.defense.clear_target = {x = found[1][1].position.x, y = found[1][1].position.y, tick = game.tick}
  local spawners, worms = counts(list)
  local job = {groups = found, all = list, total = #list, spawners = spawners, stage = "pick", methods = {}, placed = 0, recovered = 0, lost = 0,
    ammo_used = 0, flares = 0, vehicle_only = type(args.vehicle) == "string" and args.vehicle or nil,
    foot_only = args.on_foot == true or nil}
  job.describe = "clearing " .. spawners .. " nests and " .. worms .. " worms"
  -- (The ground the order named, for the last look: the same centre, radius and filters as the list above.)
  job.ground = {x = geometry.pos(center).x, y = geometry.pos(center).y, r = far and 60 or math.min(radius, SCAN),
    charted = not named or nil, polluted = args.polluted or nil, surface = e.surface.index}
  if remote.is_group(args) then return fleet.start(rec, args, job) end
  -- The loadout first (`arm`), with turrets and their ammo from the chests near or pinged, so what is in them counts.
  -- (Sized to the job: the nests' health and what they send against gun, turrets, repair packs and capsules - kit.fetch_plan reads `sizer`.)
  -- (`vehicle`: the one the owner named, so arm rides that one to far chests: defense_status.arm_up.)
  local arm_args = {more = {turrets = KIT_TURRETS, turret_ammo = math.ceil(CHEST_ROUNDS / KIT_TURRETS), sizer = M.sizer(rec, list)}, vehicle = args.vehicle}
  -- Fetched first only for what the fight needs: when the estimate already passes with what the engineer and its vehicle hold, no trip
  -- to the chests is made for top-ups (a trip drags the wave to the base and leaves a named vehicle behind); when it fails, it goes
  -- for what is missing and judges again.
  local may_fetch = jobs.may_leave(rec) and not defense.kit.chased(rec) -- (as arm_up)
  local wants = may_fetch and defense.kit.fetch_plan(rec, arm_args.more, arm_args.vehicle) or {}
  local fetch = may_fetch and (#wants > 0 or #defense.kit.swap_steps(rec) > 0)
  -- (Chosen before anything is armed: a vehicle it would be fought from is the one the arming sees to.)
  local ok, first = pcall(choose, rec, job, found[1])
  if not ok then util.unexpected("clear plan", first) first = nil end
  if first then fetch = false end
  -- The same fight refused with the same gear a moment ago (the refusal is of the fight, not of what was missing): no trip to the chests again.
  local gear = gear_key(rec, wants)
  local refused = rec.defense and rec.defense.clear_refused
  local same_refusal = refused and refused.key == gear and game.tick - refused.tick < REFUSED_TICKS and util.distance(refused, found[1][1].position) < 40
  if fetch and same_refusal then fetch = false end
  if fetch then
    local arming = defense.arm_up(rec, arm_args)
    -- (Enemies on it: arm_up fetched nothing - no trip to the chests with them behind - and started no arm job; `rec.job` may still be the
    -- old one (an evade, a follow): only an arm job waits for this one.)
    if rec.job and jobs.arming(rec) == rec.job then
      job.kind = "clear"
      jobs.wait_behind(rec.job, job)
      return {started = job.describe .. " (arming from my chests first)", spawners = spawners, worms = worms, groups = #found,
        fetching = arming.fetching, from_chests = arming.from_chests, fetched_for_the_job = arming.fetched_for_the_job, nearest_nest_tiles = far,
        ride = arming.ride, note = "I fetch the gear first and only then judge the fight; job_done says what was cleared, job_failed what is missing."}
    end
  else
    -- (Nothing to fetch, or the estimate passes with what is carried: it equips from the pack at once - a fetch job started here would be
    -- replaced by the clear in this very tick and the gear never put on.)
    defense.arm_up(rec, {held_only = true, unread = true, vehicle = args.vehicle, chosen = first and first.vehicle})
  end
  -- (The choice made above stands for this tick, and every later one chooses again.)
  local plan, why, making, no, looking = first
  if not plan then plan, why, making, no, looking = clear_stages.judge(rec, job, found[1]) end
  if not plan then
    if making then
      return {started = job.describe .. " (making " .. making .. " first)", spawners = spawners, worms = worms, groups = #found,
        note = "I fetch and craft what the fight lacks, then judge it again; job_done says what was cleared, job_failed what is missing."}
    end
    if not looking then
      if no then why = why .. " - " .. words.say(no) end
      rec.defense = rec.defense or {}
      rec.defense.clear_refused = {key = gear_key(rec, may_fetch and defense.kit.fetch_plan(rec, arm_args.more, arm_args.vehicle) or {}), tick = game.tick, x = found[1][1].position.x, y = found[1][1].position.y}
      if same_refusal then why = {code = "same_gear", because = why} end
      util.fail("Not started, the nearest group (at " .. serpent.line(util.pos(found[1][1].position)) .. ", " .. #found[1] ..
        " nests and worms) can't be beaten with what I have: " .. words.say(why))
    end
  end
  -- (What it says as it sets off is what `pick` will: the siege's load with it.)
  if plan and plan.method == "siege" then clear_stages.load_up(rec, found[1], plan) end
  local started = jobs.start(rec, "clear", job)
  started.spawners, started.worms, started.groups = spawners, worms, #found
  if not plan then
    started.note = "I'm looking through the base for what the fight lacks, then judge it again; job_done says what was cleared, job_failed what is missing."
    return started
  end
  if far then started.nearest_nest_tiles = far end
  -- (Everything the group has to be beaten with one loadout: a nest of one family and a nest of another side by side are both named.)
  local against = {}
  for _, f in ipairs(foes(e, found[1])) do against[#against + 1] = f.proto.name .. " x" .. f.n end
  started.set_off = clear_walk.announce(rec, job, plan, found[1])
  started.first = {at = util.pos(found[1][1].position), method = plan.method, turrets = plan.n, ammo = plan.ammo,
    vehicle = plan.vehicle and route.name(plan.vehicle), why = plan.why and words.say(plan.why), may_end_short = plan.may_end_short, against = against, estimate = plan.estimate, turret_choice = plan.choice,
    spacing = plan.gap and (plan.gap > 2.3 and ("spaced " .. string.format("%.1f", plan.gap) .. " tiles apart: the enemies splash") or "tight: no splash expected") or nil}
  -- (Area ammo wished for and not held: said here, with how much more it would do against what is there.)
  if plan.vehicle and plan.vehicle.valid then
    local gap = defense.area_gap(rec, plan.vehicle, threat.enemies(e.surface, e.force, found[1][1].position, 40))
    if gap then started.area_ammo = gap end
  end
  started.automation = "I fight it myself, no automation: " .. ({turrets = "turrets placed, loaded and picked up by hand", siege = "a fortified position outside every reach; I snipe with my long gun",
    atomic = "I fire an atomic rocket from the launcher's reach and run from the blast",
    artillery = "I aim the artillery", spidertron = "I ride the spidertron", vehicle = "I drive and shoot", ["on foot"] = "with my own gun"})[plan.method] ..
    "; job_done says what was cleared and what it cost."
  return started
end

return M
