-- Clear job stages: pick, guard, prepare, approach, wait, reload, recover, board, advance, fight.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local words = require("scripts.words.init")
local shots = require("scripts.crew.shot")
local enemies = require("scripts.core.enemies")
local how_near = require("scripts.knowledge.calm")
local arms = require("scripts.knowledge.arms")
local sorted = require("scripts.core.sorted")
local jobs = require("scripts.job.jobs")
local route = require("scripts.crew.vehicle_route")
local crafts = require("scripts.crew.crafts")
local engineer = require("scripts.crew.engineer")
local motion = require("scripts.crew.motion")
local defense = require("scripts.combat.defense")
local H = defense.h
local clear_estimate = require("scripts.combat.clear_estimate")
local clear_scan = require("scripts.combat.clear_scan")
local supply = require("scripts.job.supply")
local fight_turret = require("scripts.combat.fight_turret")
local clear_walk = require("scripts.combat.clear_walk")
local volley = require("scripts.combat.defense_volley")
local gunproto = require("scripts.core.gun_proto")
local clear_shared = require("scripts.combat.clear_shared")
local handcraft = require("scripts.core.handcraft")
local obtain = require("scripts.job.obtain")
local choose = clear_estimate.choose
local board_load = clear_estimate.board_load
local CALM = clear_scan.CALM
local GROUP_TICKS = clear_scan.GROUP_TICKS
local NO_PROGRESS = clear_scan.NO_PROGRESS
local alive = clear_scan.alive
local positions = clear_scan.positions
local reach_of = clear_scan.reach_of
local away = clear_walk.away
local finish = clear_walk.finish
local ground = clear_walk.ground
local flee_spot = clear_walk.flee_spot
local move = clear_walk.move
local next_stage = clear_walk.next_stage
local place = clear_walk.place
local settle = clear_walk.settle
local stages = clear_walk.stages
local standing = clear_walk.standing
local stock = clear_walk.stock
local walk = clear_walk.walk

-- What the nearest plan lacks (`lacks`: clear_estimate's) is fetched and made first, the way `craft` does it, and the fight judged
-- again after; MAKES times a job at most, so it ends, and never with enemies on it (as `arm`: no trip with them behind). Returns what is being made; or nil, and why it can't be where that was tried.
local MAKES = 3
-- (While the base is still being looked through for it, the job waits and asks again, this long at most. Third result: it waits.)
local LOOK_TICKS, LOOK_EVERY = 60 * 60, 30
local function gather(rec, job, lacks)
  -- (The MAKES, and the sweeps, are of those that brought nothing: a nest or worm down since the last make, and they count anew.)
  local standing_now = #alive(job.all or {})
  if job.made_left and standing_now < job.made_left then job.gathered, job.swept, job.made_left = nil, nil, nil end
  if not lacks or (job.gathered or 0) >= MAKES or not jobs.may_leave(rec) or not jobs.plan_gather
    or defense.kit.chased(rec) then return nil end
  local steps, raw, scanning, told = jobs.plan_gather(rec, lacks, not job.sally, "gear") -- (a clear asked for is the owner's order: the gear chests count; all by the row the estimate counts by)
  if not steps then
    if scanning then
      job.looking = job.looking or game.tick
      if game.tick - job.looking < LOOK_TICKS then
        job.look_at = game.tick + LOOK_EVERY
        return nil, nil, true
      end
      return nil, {code = "gather_unseen"}
    end
    local none = {}
    for _, item in ipairs(sorted.keys(raw)) do none[#none + 1] = {item = item, n = raw[item]} end
    return nil, {code = "gather_short", items = none, because = told or nil}
  end
  job.looking = nil
  local wanted = {}
  for _, w in ipairs(lacks) do wanted[#wanted + 1] = (w[2] - rec.entity.get_item_count(w[1])) .. " " .. w[1] end
  local making = table.concat(wanted, ", ")
  job.gathered, job.made_left, job.kind = (job.gathered or 0) + 1, standing_now, "clear"
  jobs.start(rec, "arm", {steps = steps, defense = "arm", describe = "making " .. making .. " for the clear"}, nil, job)
  return making
end

-- The plan for `group`; or nil, why there is none, what is fetched for one, why that can't be, and whether it is still looked for. Rounds of one kind that are
-- too few and not to be had don't end it: the arming brings what there is of several kinds, so the next best is judged too.
local function judge(rec, job, group)
  job.without = nil -- (judged anew: what wasn't to be had then may be now)
  local plan, why, lacks = choose(rec, job, group)
  if plan then return plan end
  why = why and words.say(why) -- (said here: clear_job adds to it as to a text)
  local making, no, looking = gather(rec, job, lacks)
  local first = no
  while no and lacks.rounds do
    job.without = job.without or {}
    job.without[lacks.rounds] = true
    local other, _, less = choose(rec, job, group)
    if other or not less then return other, why, nil, first, nil, lacks end
    lacks = less
    making, no, looking = gather(rec, job, lacks)
  end
  return nil, why, making, first, looking, lacks
end

-- A siege carries what the kit's plan has the gun carry (`clear_job`'s sizer: rounds with margin) when the hand makes the difference
-- in little time; the warning is then of what it sets off with.
local QUICK = 60 -- seconds of crafting
local function load_up(rec, group, plan)
  local e = rec.entity
  local want = clear_shared.sizer(rec, group).gun(plan.gun_name, plan.ammo)
  local recipe = want and handcraft.enabled_for(e.force, plan.ammo)
  if not recipe then return end
  local held = e.get_item_count(plan.ammo)
  want = math.min(want, held + clear_scan.craftable(e, plan.ammo))
  local made = handcraft.sure(recipe, plan.ammo)
  if want <= math.max(held, plan.mags) or made <= 0 or handcraft.seconds(e, recipe, math.ceil((want - held) / made)) > QUICK then return end
  plan.mags = want
  plan.may_end_short = clear_estimate.may_end_short(plan, want)
end

function stages.pick(rec, job)
  job.after_recover = nil -- (a walk for turrets left half-way for a new group: its own comes after its fight)
  if job.look_at and game.tick < job.look_at then return end
  settle(rec, job)
  local group, followed
  for _, g in ipairs(job.groups) do
    local left = alive(g)
    if #left > 0 then group, followed = left, g.followed break end
  end
  if not group then
    job.stage = "hunt"
    job.since, job.current, job.hunt_from = game.tick, nil, job.site or rec.entity.position
    return
  end
  -- (What the base's chests hold is part of the choice, so it is read first where that can be waited for, by supply's one clock. With
  -- enemies on it or a turret up it goes on, and says so once.)
  if not supply.ready(rec) then
    if job.placed == 0 and not defense.kit.chased(rec) and not supply.look_over(rec) then
      job.look_at = game.tick + LOOK_EVERY
      return
    end
    if not job.unread_told then
      job.unread_told = true
      util.emit(rec.id, "goal_note", {goal = job.describe, item = "clear", result = words.say({code = "clear_unread"})})
    end
  end
  -- (Between two rounds too: a fight is not given up for a few magazines the plates are there for.)
  local plan, why, making, no, looking, lacks = judge(rec, job, group)
  if not plan then
    if making or looking then return end
    why = why and words.say(why)
    -- (What keeps it from going for them is often what is left of the round just fought: shot first, then judged again.)
    if lacks and not no and (job.swept or 0) < MAKES and defense.kit.chased(rec) then
      job.swept = (job.swept or 0) + 1
      -- (No turret is left standing loaded behind it: picked up first, and this is judged again.)
      if #standing(job) > 0 then next_stage(job, "recover") return end
      job.stage, job.since, job.current, job.hunt_from, job.after_hunt, job.hunt_seen = "hunt", game.tick, nil, rec.entity.position, "pick", nil
      job.sweep_short = why
      return
    end
    why = no and (why .. " - " .. words.say(no)) or why
    if followed == "settled" then
      why = words.say({code = "settled_left", at = util.pos(group[1].position), because = why})
    elseif followed then
      job.fled_to = {at = util.pos(group[1].position), nests = #group, why = why}
      why = words.say({code = "survivor_fled", at = util.pos(group[1].position), because = why})
    end
    return finish(rec, job, why)
  end
  if plan.method == "siege" and plan.support_unread == true then
    job.look_at = game.tick + LOOK_EVERY
    return
  end
  if plan.method == "siege" then load_up(rec, group, plan) end
  -- (Still in the seat of the last group's vehicle: another way of taking this one gets out first.)
  local seat = rec.entity.vehicle
  if seat and seat.valid and plan.vehicle ~= seat then engineer.leave_vehicle(rec) end
  job.group, job.plan, job.since, job.loaded = group, plan, game.tick, nil
  job.site = job.site or {x = group[1].position.x, y = group[1].position.y}
  job.safe, job.stand = nil, nil
  if plan.method == "on foot" or plan.method == "vehicle" then job.rounds = stock(rec, job) end
  job.methods[plan.method] = true
  clear_walk.announce(rec, job, plan, group)
  job.estimate = plan.estimate or job.estimate
  local d = util.pos(group[1].position)
  job.describe = "clearing the nests at " .. serpent.line(d) .. " with " .. plan.method
  if plan.method == "artillery" then next_stage(job, "artillery")
  elseif plan.method == "spidertron" then next_stage(job, "board")
  elseif plan.method == "vehicle" then next_stage(job, "drive")
  elseif plan.method == "on foot" then next_stage(job, "advance")
  elseif plan.method == "siege" then
    local note = plan.support_note
      or type(plan.support_unread) == "string" and words.say({code = "support_unread", item = plan.support_unread}) or nil
    if note and not job.support_told then
      job.support_told = true
      util.emit(rec.id, "goal_note", {goal = job.describe, item = "clear", result = note})
    end
    local trips = {}
    for _, list in ipairs({plan.support and plan.support.fetch or {}, plan.second or {}}) do
      for _, want in ipairs(list) do trips[#trips + 1] = want end
    end
    if trips[1] then
      job.support_fetched, job.fetching = true, trips
      job.judged_from = {x = rec.entity.position.x, y = rec.entity.position.y} -- (the side it was judged from)
      next_stage(job, "siege_fetch")
    else next_stage(job, "siege_prepare") end
  elseif plan.method == "atomic" then next_stage(job, "atomic_go")
  else next_stage(job, "prepare") end
end
-- After the shells: what is left of the nest comes for the guns and for whoever stands near. Turrets put down round the engineer
-- when they come close (and picked up once it's calm), and kept at a distance.
function stages.guard(rec, job)
  local e = rec.entity
  move(rec, job)
  if not job.dodge then motion.step(rec, nil) end
  if game.tick % 30 ~= 0 then return end
  local nearest, nd
  for _, u in ipairs(defense.hostile_near(e, 50)) do
    local d = util.distance(e.position, u.position)
    if enemies.moves(u.type) and (not nd or d < nd) then nearest, nd = u, d end
  end
  if nearest then
    job.quiet_since = game.tick
    job.survivors = job.survivors or {turrets_put_down = 0}
    if nd < 30 and not job.guard_turrets then
      job.guard_turrets = {}
      for _ = 1, 2 do
        local _, put = H.drop_turrets(rec, nearest.position, true)
        for _, t in ipairs(put) do job.guard_turrets[#job.guard_turrets + 1] = t end
      end
      table.sort(job.guard_turrets, function(a, b) return a.unit_number < b.unit_number end)
      job.survivors.turrets_put_down = #job.guard_turrets
    end
  end
  if game.tick - job.quiet_since < CALM and game.tick - job.guard_since < 3 * CALM then return end
  fight_turret.take_up(rec, job.guard_turrets or {})
  job.guard_turrets = nil
  next_stage(job, "pick")
end
-- Every loaded gun that reaches the group at once (defense_volley, as the artillery tool's own fire).
function stages.artillery(rec, job)
  local left, fired = alive(job.group), nil
  if #left > 0 then
    if not job.volley then
      local at = util.pos(left[1].position)
      local gun = volley.guns_in_reach(rec.entity, at)[1]
      job.volley = {target = at, group = volley.entries(left), flares = 0, item = gun and defense.shells_in_pack(rec, gun) or nil}
    end
    local v = job.volley
    local before = v.flares
    local ok, done = pcall(volley.step, rec, v, job)
    if not ok then util.unexpected("clear volley", done) end
    job.flares = job.flares + v.flares - before
    if not ok and type(done) == "table" and done.pending then error(done, 0) end
    if ok and not done then return end
    fired = ok and done or {targets_left = #left, ended = type(done) == "table" and done.message or tostring(done)}
  end
  if job.volley then volley.release(job.volley) end
  job.volley = nil
  if not fired or fired.targets_left == 0 then
    job.guard_since, job.quiet_since, job.safe = game.tick, game.tick, nil
    return next_stage(job, "guard")
  end
  job.no_artillery, job.artillery_why = true, {code = "artillery_left", n = fired.targets_left, because = fired.ended}
  next_stage(job, "pick")
end
function stages.prepare(rec, job)
  local e, plan = rec.entity, job.plan
  for _, want in ipairs({{plan.turret, plan.n}, {plan.ammo, plan.n * plan.each}}) do
    local short = want[2] - util.turret_spare(e, want[1])
    if short > 0 and (crafts.awaits(rec, job, want[1]) or H.craft(rec, want[1], short, true) > 0) then return end
  end
  job.at, job.stand, job.safe, job.first = nil, nil, nil, nil
  -- (Kept since `pick`, a tick ago or all the crafting: some of it may have died since.)
  job.group = alive(job.group)
  if #job.group == 0 then next_stage(job, "pick") return end
  local at, stand, safe, first = positions(e, job.group, plan.range)
  job.at, job.stand, job.safe, job.first = at, ground(e, stand), ground(e, safe), {x = first.position.x, y = first.position.y}
  next_stage(job, "muster")
end
-- Out of every reach on the side it will go in from.
function stages.muster(rec, job)
  local there, why = walk(rec, job, job.safe, true)
  if why then return finish(rec, job, why) end
  if there then next_stage(job, "approach") end
end
-- Badly hurt on the way in: back out, then say so.
-- What a retreat says: what is left, what it still had, what would do it.
local function retreat_why(rec, job)
  local e, plan = rec.entity, job.plan
  local left = job.group and alive(job.group) or {}
  local why = {code = "hurt_retreat"}
  if left[1] then
    local nests, worms = 0, 0
    for _, t in ipairs(left) do if t.type == "unit-spawner" then nests = nests + 1 else worms = worms + 1 end end
    why.nests, why.worms, why.at = nests, worms, util.pos(left[1].position)
  end
  if plan and plan.ammo then
    local size = math.max(prototypes.item[plan.ammo].magazine_size or 1, 1)
    why.ammo, why.rounds = plan.ammo, e.get_item_count(plan.ammo) * size
    why.shots = plan.method == "siege" and left[1] and clear_estimate.siege_shots(left, plan.ammo, plan.rate, plan.mult) or nil
  end
  return why
end
local function hurt(rec, job)
  local e = rec.entity
  if e.health >= e.max_health * 0.35 then return false end
  job.flee_why = retreat_why(rec, job)
  -- (A hunt of loose units has no safe spot of a nest group's: where to run is asked, as for a flight.)
  -- (`ran`: a spot asked so may be far off, home say: that flight ends as any other does.)
  job.ran = not job.safe and {started = game.tick} or nil
  job.safe = job.safe or flee_spot(rec)
  job.to_turrets = arms.defenders(e.surface, e.force, job.safe, 12, 1)[1] ~= nil or nil
  next_stage(job, "flee")
  return true
end
-- The support turrets and their rounds are fetched before the siege (clear_support named them), then the siege goes on as it was
-- planned: the fight isn't judged afresh, from wherever the trip ended. Chased, a chest emptied or the setting off: it goes on with
-- what it has (bitten: hurt's to say, as anywhere). What it took is noted as lent (kit_lent gives it back).
local function fetch_over(rec, job)
  if job.obtain and job.obtain.current then jobs.release(job.obtain.current) end
  defense.kit.lent_taken(rec)
  job.obtain, job.fetching = nil, nil
end
function stages.siege_fetch(rec, job)
  if hurt(rec, job) then return fetch_over(rec, job) end
  if defense.kit.chased(rec) then
    fetch_over(rec, job)
    return next_stage(job, "siege_prepare")
  end
  if job.obtain and not obtain.tick(rec, job) then return end
  defense.kit.lent_taken(rec) -- (which chests the last one came out of)
  local want = job.fetching and table.remove(job.fetching, 1)
  if not want then
    fetch_over(rec, job)
    return next_stage(job, "siege_prepare")
  end
  defense.kit.lend(rec, want.item, want.count, want.chests)
  obtain.start(rec, job, {item = want.item, need = want.count, row = want.row or "gear"})
end
function stages.flee(rec, job)
  engineer.running(rec, job, job.to_turrets and job.safe or nil)
  local over = job.ran and game.tick % 10 == 0 and defense.flight_over(job.ran, defense.after_it(rec.entity), game.tick)
  if over or walk(rec, job, job.safe) then
    engineer.halt(rec)
    return finish(rec, job, words.say(job.flee_why))
  end
end
function stages.approach(rec, job)
  if hurt(rec, job) then return end
  local there, why = walk(rec, job, job.stand, true, true)
  if why then return finish(rec, job, why) end
  if not there then return end
  if place(rec, job, job.plan) == 0 then return finish(rec, job, job.taken and clear_walk.TAKEN or "no turret could be placed near the nests") end
  job.progress, job.health = game.tick, nil
  next_stage(job, "wait")
end
function stages.wait(rec, job)
  local e = rec.entity
  if not move(rec, job) then
    local there = job.walked_off or walk(rec, job, job.safe)
    job.walked_off = there or nil
    if there then motion.step(rec, nil) end
  end
  if game.tick % 30 ~= 0 then return end
  local turrets = standing(job)
  if #turrets == 0 then return finish(rec, job, "all the turrets there were destroyed") end
  local health, in_range = 0, 0
  for _, t in ipairs(alive(job.group)) do
    for _, turret in ipairs(turrets) do
      if util.distance(turret.position, t.position) <= job.plan.range then
        health, in_range = health + t.health, in_range + 1
        break
      end
    end
  end
  if in_range == 0 then next_stage(job, "recover") return end
  -- (Out of rounds: picked up, loaded again and put back, a few times at most.)
  local rounds = 0
  for _, t in ipairs(turrets) do rounds = rounds + t.get_inventory(defines.inventory.turret_ammo).get_item_count() end
  if rounds == 0 then
    job.dry = (job.dry or 0) + 1
    if job.dry > 3 then job.stalled = 2 end
    next_stage(job, "recover")
    return
  end
  -- A creep turret running low while the fight goes on is reloaded from the pack.
  if game.tick >= (job.reload_at or 0) and util.turret_spare(e, job.plan.ammo) >= 5 then
    for _, t in ipairs(turrets) do
      if t.get_inventory(defines.inventory.turret_ammo).get_item_count() < math.max(3, math.floor(job.plan.each / 5)) then
        job.reload_at = game.tick + 600
        next_stage(job, "reload")
        return
      end
    end
  end
  if not job.health or health < job.health - 1 then job.health, job.progress = health, game.tick end
  if game.tick - job.progress > NO_PROGRESS then
    job.stalled = (job.stalled or 0) + 1
    next_stage(job, "recover")
  end
  -- Badly hurt while waiting: further off.
  if e.health < e.max_health * 0.4 then job.safe, job.walked_off = ground(e, away(job.first, job.safe, 70)), nil end
end
-- To the low turrets (they stand just inside range of the nest: that is where the hands go) and magazines into them, then back.
function stages.reload(rec, job)
  local e, plan = rec.entity, job.plan
  local target
  for _, t in ipairs(standing(job)) do
    if t.get_inventory(defines.inventory.turret_ammo).get_item_count() < plan.each then target = t break end
  end
  if not target or util.turret_spare(e, plan.ammo) == 0 or game.tick - (job.reload_since or game.tick) > 20 * 60 then
    job.reload_since = nil
    job.progress, job.health = game.tick, nil
    next_stage(job, "wait")
    return
  end
  job.reload_since = job.reload_since or game.tick
  if hurt(rec, job) then return end
  -- (Close enough to put rounds in, not to the turret's side: a ring of other turrets round it left no path to it. And no path to a
  -- turret to reload is no reason to end the whole job: it is left for a while.)
  local ok, there = pcall(walk, rec, job, target.position, false, false, 4, true)
  if not ok then util.unexpected("clear reload walk", there) end
  if not ok then
    job.reload_why = tostring(type(there) == "table" and there.message or there):sub(1, 120)
    job.current, job.reload_since, job.reload_at = nil, nil, game.tick + 900
    job.reload_gave_up = (job.reload_gave_up or 0) + 1
    engineer.halt(rec)
    next_stage(job, "wait")
    return
  end
  if not there then return end
  local put = defense.load_turret(rec, job, target, plan.ammo, plan.each)
  job.reloaded = (job.reloaded or 0) + put
end
-- How long a job that is over waits to fetch its turrets, and how fit it is to go for them.
local OVER_WAIT, FIT = 90 * 60, 0.7
-- (Units only: a nest or worm left standing by its turrets would hold them for good.)
local function fit_to_fetch(e) return e.health >= e.max_health * FIT and not how_near.at(e, "turret", enemies.ROAMING_TYPES) end
local TAKE_UP_WAIT = 600
function stages.recover(rec, job)
  job.walked_off = nil
  -- (Going back for the turrets of a job that is over: only while it is calm, and there is nothing to flee to from a job that ended.)
  if job.over then
    if not fit_to_fetch(rec.entity) then next_stage(job, "over") return end
  elseif hurt(rec, job) then return end
  -- (Within its hands' reach of them, not on the stand: its own turrets can stand on that very spot, and no path is no reason to
  -- leave them there.)
  -- (A siege of several stands: each is walked to, the nearest first, for what it holds.)
  local stands, at = job.siege and job.siege.stands, nil
  for i = #(stands or {}), 1, -1 do -- (one with nothing left of it isn't walked to)
    local any = false
    for _, t in ipairs(stands[i].turrets) do any = any or t.valid end
    if not any then table.remove(stands, i) end
  end
  if stands and stands[1] then
    for i, stand in ipairs(stands) do
      if not at or util.distance(rec.entity.position, stand.at) < util.distance(rec.entity.position, stands[at].at) then at = i end
    end
    job.stand = stands[at].at
  end
  local there, why = walk(rec, job, job.stand, true, true, 4, true)
  if why then return finish(rec, job, why) end
  if not there then return end
  local plan = job.plan
  -- (A siege whose nest is dead: a wave on its way is let come to the turrets while they stand, loaded, for TAKE_UP_WAIT at most - counted from when it first came for them, once for all of them, however many goes that takes.)
  if plan.method == "siege" and not job.over and not job.after_recover and job.turrets[1] then
    local e = rec.entity
    job.packing = job.packing or game.tick
    if game.tick - job.packing < TAKE_UP_WAIT and how_near.foe(e.surface, e.force, e.position, "take_up", enemies.ROAMING_TYPES, true) then return end
  end
  if at then
    if clear_walk.fetch_stand(rec, job, stands[at]) then table.remove(stands, at) end
    job.current = nil
    return
  end
  if job.siege then job.siege.stands = nil end
  clear_walk.tally(job)
  clear_walk.pick_up(rec, job)
  standing(job) -- (the ones picked up are gone from the list)
  if not job.turrets[1] then job.packing = nil end
  job.lost = job.placed - job.recovered - #job.turrets
  if (job.stalled or 0) >= 2 then return finish(rec, job, "the turrets stopped making headway with " .. plan.ammo) end
  if job.after_recover then
    local to = job.after_recover
    job.after_recover = nil
    next_stage(job, to)
    return
  end
  next_stage(job, "pick")
end
local function cease(rec)
  engineer.aim(rec, {hold = true})
  motion.step(rec, nil)
end
-- The job is ending with turrets of its own standing: once it is fit to go back and nothing is on it, they are picked up
-- (`recover`); after OVER_WAIT, or when the way is no way, the report says how many stay and where. Meanwhile it is an engineer like
-- any other: the reflex shoots, and a hit or a crowd has it react (job/jobs_break).
function stages.over(rec, job)
  local e = rec.entity
  job.over_since = job.over_since or game.tick
  if game.tick - job.over_since > OVER_WAIT then return finish(rec, job, job.over_why) end
  local turrets = standing(job)
  if #turrets == 0 then return finish(rec, job, job.over_why) end
  if not fit_to_fetch(e) then engineer.halt(rec) return end
  -- (The way there, judged once a second: one that is death is waited out like enemies near. Only that: a nest beside its turrets
  -- makes every way there "risky".)
  if game.tick % 60 ~= 0 or not how_near.may(e, turrets[1].position, "work").go then engineer.halt(rec) return end
  job.stand, job.after_recover, job.stalled = ground(e, turrets[1].position), "done", nil
  next_stage(job, "recover")
end
function stages.done(rec, job) return finish(rec, job, job.over_why) end
function stages.board(rec, job)
  local e, v = rec.entity, job.plan.vehicle
  if not v.valid then return finish(rec, job, "the spidertron is gone") end
  if e.vehicle ~= v then
    if not walk(rec, job, v.position) then return end
    local busy = route.seated(rec, v)
    if busy then return finish(rec, job, busy) end
    v = route.seat(rec, v)
    job.plan.vehicle = v
  end
  if v.get_driver() ~= e then return finish(rec, job, "couldn't get into the " .. route.name(v)) end
  board_load(rec, job)
  job.full = v.health
  job.home = job.home or util.pos(v.position)
  job.since, job.orbit, job.engaged, job.clearing = game.tick, {}, nil, nil
  next_stage(job, "combat")
end
-- The hostile things within `range` of the engineer, scanned at most every SCAN_EVERY ticks (aim runs every tick; they move a few
-- tenths of a tile in that time, and what is picked from them is measured from their live positions).
local SCAN_EVERY = engineer.SCAN_EVERY
local function nearby(e, job, range)
  local c = job.scan
  if c and c.range == range and game.tick >= c.tick and game.tick - c.tick < SCAN_EVERY then
    local out = {}
    for _, u in ipairs(c.list) do if u.valid then out[#out + 1] = u end end
    return out
  end
  local list = defense.hostile_near(e, range)
  job.scan = {tick = game.tick, range = range, list = list}
  return list
end
-- The nearest left of the group and how far: where to walk or drive.
local function nearest_left(job, from) return geometry.nearest(alive(job.group), from) end
-- What to shoot at from `from` (crew/shot, row `clear`); the one held is the job's.
local function aim(rec, job, from, range)
  local shot = engineer.choose(rec, "clear", {from = from, range = range, held = job.foe, group = alive(job.group),
    about = function() return nearby(rec.entity, job, range) end})
  job.foe = shot.held
  return shot.target
end
local function shoot(rec, target, from, range, guard)
  if target and util.distance(from, target.position) <= range then
    engineer.aim(rec, {at = target.position, guard = guard})
  else
    engineer.aim(rec, {hold = true})
  end
end
-- On foot: to just inside the gun's range (the path checked against other nests).
function stages.advance(rec, job)
  local e = rec.entity
  if hurt(rec, job) then return end
  aim(rec, job, e.position, job.plan.range) -- (so the fight's first tick has its list and target)
  local target = nearest_left(job, e.position)
  if not target then next_stage(job, "pick") return end
  job.safe = job.safe or ground(e, away(target.position, e.position, math.max(reach_of(target) + 12, util.NEST_CLEARANCE)))
  job.stand = job.stand or ground(e, away(target.position, e.position, job.plan.range - 3))
  local there, why = walk(rec, job, job.stand, true, true)
  if why then return finish(rec, job, why) end
  if there or util.distance(e.position, target.position) <= job.plan.range - 2 then
    job.since = game.tick
    next_stage(job, "fight")
  end
end
-- Shooting while kiting what comes (defense.kite), closing in again when the nest is out of range.
function stages.fight(rec, job)
  local e, plan = rec.entity, job.plan
  if hurt(rec, job) then cease(rec) return end
  local shot = aim(rec, job, e.position, plan.range)
  local target, td = nearest_left(job, e.position)
  if not target then
    cease(rec)
    job.safe, job.stand = nil, nil
    next_stage(job, "pick")
    return
  end
  if clear_scan.stalled(job, #alive(job.group), GROUP_TICKS) then cease(rec) return finish(rec, job, "I couldn't finish the nest on foot with " .. plan.ammo) end
  -- (An area gun (explosive rockets) gives way to the one that blasts nothing when something comes close; and holds fire when its blast
  -- would reach something of ours: engineer.shoot_guard.)
  local gun, range = plan.gun, plan.range
  if (plan.blast or 0) > 0 and plan.alt then
    -- (Looked for every 5 ticks, and the answer kept between: a surface search every tick for something a unit takes seconds to change.)
    if game.tick >= (job.close_at or 0) then
      job.close_at = game.tick + 5
      job.close = engineer.choose(rec, "too_close", {range = plan.blast + 6, slot = plan.gun, alt = plan.alt}).held
    end
    if job.close then
      gun = plan.alt
      local loaded = e.get_inventory(defines.inventory.character_ammo)[gun]
      range = arms.range_with(gunproto.attack(e.get_inventory(defines.inventory.character_guns)[gun].prototype), loaded.valid_for_read and loaded.name or nil)
    end
  end
  engineer.aim(rec, {slot = gun})
  if not defense.kit.hold(rec, job, plan.gun, plan.ammo) then cease(rec) return finish(rec, job, "I ran out of " .. plan.ammo) end
  if game.tick % 5 == 0 then
    local near = {}
    for _, u in ipairs(defense.hostile_near(e, 14)) do if u.type ~= "unit-spawner" then near[#near + 1] = u end end
    rec.defense = rec.defense or {}
    if #near > 0 then job.move = defense.kite(rec, near)
    elseif td > plan.range - 2 then
      job.move = H.step_toward(e, target.position.x - e.position.x, target.position.y - e.position.y)
    else job.move = nil end
  end
  motion.step(rec, job.move)
  local area = gun == plan.gun and (plan.blast or 0) > 0 and plan.ammo or nil
  if area and shot and game.tick % 5 == 0 then
    local ok, hit = true, nil
    if engineer.shoot_guard then ok, hit = engineer.shoot_guard(rec, area, shot.position) end
    if shots.waited(job, not ok) then
      cease(rec)
      return finish(rec, job, words.say({code = "blast_held", ammo = area, name = hit and hit.name, at = hit and serpent.line(util.pos(hit.position))}))
    end
  end
  shoot(rec, shot, e.position, range, area)
end


---------------------------------------------------------------------------
-- Siege stages

return {load_up = load_up, aim = aim, nearest_left = nearest_left, cease = cease, judge = judge, hurt = hurt, shoot = shoot}
