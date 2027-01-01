-- Clear job stages of the siege (support turrets, target filters) and the atomic plan.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local words = require("scripts.words.init")
local shots = require("scripts.crew.shot")
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local turret_filter = require("scripts.core.turret_filter")
local jobs = require("scripts.job.jobs")
local claims = require("scripts.production.claims")
local arms = require("scripts.knowledge.arms")
local geometry = require("scripts.core.geometry")
local crafts = require("scripts.crew.crafts")
local build_site = require("scripts.job.build_site")
local fight_turret = require("scripts.combat.fight_turret")
local threat = require("scripts.knowledge.threat")
local gunproto = require("scripts.core.gun_proto")
local engineer = require("scripts.crew.engineer")
local motion = require("scripts.crew.motion")
local defense = require("scripts.combat.defense")
local match = require("scripts.combat.match")
local calm = require("scripts.knowledge.calm")
local walkable = require("scripts.core.walkable")
local H = defense.h
local M = require("scripts.combat.clear_shared")
local clear_estimate = require("scripts.combat.clear_estimate")
local clear_scan = require("scripts.combat.clear_scan")
local clear_stages = require("scripts.combat.clear_stages")
local clear_walk = require("scripts.combat.clear_walk")
local run_speed = clear_estimate.run_speed
local siege_positions = clear_estimate.siege_positions
local alive = clear_scan.alive
local reach_of = clear_scan.reach_of
local cease = clear_stages.cease
local hurt = clear_stages.hurt
local finish = clear_walk.finish
local ground = clear_walk.ground
local next_stage = clear_walk.next_stage
local place = clear_walk.place
local stages = clear_walk.stages
local standing = clear_walk.standing
local siege_spot = require("scripts.combat.clear_siege_spot")
local leap = require("scripts.combat.clear_siege_leap")
local support_spot, safe_names = siege_spot.support_spot, siege_spot.safe_names
local walk = clear_walk.walk

local ON_IT = 12         -- a unit this near during a siege is kept off with the other gun, and so is one that reaches it from farther
local REACHERS = 32      -- tiles looked over for those
local function reaches(proto)
  local ok, ap = pcall(function() return gunproto.attack(proto) end)
  return ok and ap and ap.range or 0
end
local CLOSE_TILES = 8    -- short of the gun's reach by no more than this, it walks the rest itself
local CLOSE_TICKS = 300  -- and no longer than this without a target
local LEAP_CLOSE = 10    -- and of a siege by leaps no nearer the target than this past its turrets' stand
-- How far round it is looked for who is coming, on the way in and laid short of the stand. 40: past what a biter or spitter
-- notices it from (30), with ten tiles to spare - with nothing on the move nearer, nothing has it in sight.
local QUIET_TILES = 40

local function siege_names(job, first)
  local out, seen = {}, {}
  local function add(t) if t.valid and not seen[t.name] then seen[t.name] = true; out[#out + 1] = t.name end end
  if first then add(first) end
  for _, t in ipairs(alive(job.group)) do if t.type == "turret" then add(t) end end
  for _, t in ipairs(alive(job.group)) do add(t) end
  return out
end
-- The support turrets are told what to shoot. One with area ammo keeps that for good (it isn't listed in `filtered`, which every
-- end of the siege takes off): left standing and loaded, it must never be free to shoot anything.
local function name_support(job, e, first)
  local sup, names = job.plan.support, siege_names(job, first)
  local area = threat.blast(sup.ammo) > 0
  for _, t in ipairs(job.siege.support) do
    if t.valid then turret_filter.set({t}, safe_names(e, sup.ammo, t.position, sup.range, names), area) end
  end
  job.siege.filtered = not area and job.siege.support or nil
end
local function movers(e, range)
  local out = {}
  for _, u in ipairs(defense.hostile_near(e, range)) do
    if enemies.moves(u.type) then out[#out + 1] = u end
  end
  return out
end
-- Its own turrets right beside it shutting a way the path finder won't give (between two it can walk out, and `walkable.flood`
-- says so, yet no path is given from there; a straight step only presses into them). In quiet, the nearest one is taken up, to
-- be asked again: one at a time, so no more than opens the way. True when one was.
local BOXED = 3 -- tiles to its box: a turret farther off than this walls nobody in
local PRESSED = 30 -- ticks a straight step may go without moving the body
local function free_way(rec, job)
  local e = rec.entity
  if movers(e, QUIET_TILES)[1] then return false end
  local near, nd
  for _, t in ipairs(job.turrets or {}) do
    local d = t.valid and siege_spot.gap(e.position, t.position, t)
    if d and d <= BOXED and (not nd or d < nd) then near, nd = t, d end
  end
  if not near then return false end
  clear_walk.tally(job)
  if clear_walk.pick_up(rec, job, true, {near}) == 0 then return false end
  job.siege.took = true
  return true
end
local WALK_TRIES = 4 -- spots round a nest tried before it gives the siege up: a path request each, answered in the walk's own time
local function no_way(s)
  return "no place to lay the siege from can be walked to (" .. s.tries .. (s.tries == 1 and " spot" or " spots") .. " tried, the nearest at " ..
    serpent.line(util.pos(s.nearest)) .. "): " .. s.walk_why
end
-- To the siege's waiting spot or stand. One that can't be walked to is a bad spot, not the end: the same way round out of every
-- reach and no farther, then the other ways. True once there; else false and, when that ends the clear, its answer.
local function to_spot(rec, job, spot)
  local ok, there, why = pcall(walk, rec, job, spot, true)
  if ok then
    if why then return false, finish(rec, job, why) end
    return there
  end
  if type(there) == "table" and there.pending then error(there, 0) end
  util.unexpected("clear siege walk", there)
  local s, e = job.siege, rec.entity
  engineer.halt(rec)
  job.current, job.detour = nil, nil
  if free_way(rec, job) then return false end -- (the spot isn't to blame: no try is counted)
  s.tries = (s.tries or 0) + 1
  s.walk_why = tostring(type(there) == "table" and there.message or there)
  if not s.nearest or util.distance(e.position, spot) < util.distance(e.position, s.nearest) then s.nearest = {x = spot.x, y = spot.y} end
  s.bad = s.bad or {}
  s.bad[#s.bad + 1] = s.at
  s.again = s.way
  if s.anchor then s.anchors[s.anchor] = nil end -- (it never fired from there)
  if s.tries >= WALK_TRIES then return false, finish(rec, job, no_way(s)) end
  next_stage(job, "siege_prepare")
end
function stages.siege_prepare(rec, job)
  local e, plan = rec.entity, job.plan
  -- (With turrets already standing it isn't made a whole plan's again: what is in the pack goes ahead.)
  local turrets = job.siege and job.siege.stands and math.min(e.get_item_count(plan.turret), plan.n) or plan.n
  for _, want in ipairs({{plan.turret, turrets}, {plan.tammo, plan.n * plan.each}, {plan.ammo, plan.mags}}) do
    local short = want[2] - (want[1] == plan.tammo and util.turret_spare(e, want[1]) or e.get_item_count(want[1]))
    if short > 0 and (crafts.awaits(rec, job, want[1]) or H.craft(rec, want[1], short, true) > 0) then return end
  end
  local left = alive(job.group)
  if #left == 0 then next_stage(job, "pick") return end -- (the last fell while it picked its turrets up)
  job.siege = job.siege or {moves = 0}
  local s = job.siege
  -- (By leaps the next stand is asked from the last one, wherever it went for turrets in between.)
  local pos = siege_positions(e, left, {proto = plan.proto, bad = s.bad, ammo = plan.ammo, gun = plan.gun_name, range = plan.range, again = s.again, from = job.judged_from or s.leaps and job.stand or nil, leap = true, hold = plan.hold,
    rate = plan.rate, shots = plan.shots, rounds_spare = e.get_item_count(plan.ammo) * math.max(prototypes.item[plan.ammo].magazine_size or 1, 1) - (plan.rounds - plan.blocked)})
  s.again, s.early, job.judged_from = nil, nil, nil -- (a stand asked anew: short of the last one says nothing of it)
  if not (pos and pos.reached) then return finish(rec, job, s.tries and no_way(s) or "no turret could be placed at any spot round the nest") end
  s.way = pos.depth > pos.must and pos.way or nil
  job.siege.placed, job.siege.closing, job.siege.straight = false, nil, nil
  job.siege.anchors = job.siege.anchors or {}
  s.anchor = not job.siege.anchors[pos.first.unit_number] and pos.first.unit_number or nil
  job.siege.anchors[pos.first.unit_number] = true
  job.siege.at, job.siege.first = pos.at, {x = pos.first.position.x, y = pos.first.position.y}
  -- (Where it is going: `job.stand` and `job.at` are where its turrets are, written as they go up.)
  s.next = {stand = ground(e, pos.stand), at = pos.at, kind = "first"}
  s.leaps, s.no_leap = pos.leaps, nil
  job.safe, job.first = ground(e, pos.safe), job.siege.first
  job.siege.far = e.surface.find_non_colliding_position("character", pos.safe, 12, 0.5) and true
  next_stage(job, "siege_muster")
end
-- Walls an arc in front of the turrets (as many as the pack has), then the front turrets and the support ones behind the engineer.
local function fortify_siege(rec, job)
  local e, plan = rec.entity, job.plan
  local at, first = job.at, job.siege.first
  local ux, uy = first.x - at.x, first.y - at.y
  local len = math.max(math.sqrt(ux * ux + uy * uy), 0.1)
  ux, uy = ux / len, uy / len
  local made = place(rec, job, {n = plan.n, turret = plan.turret, proto = plan.proto, ammo = plan.tammo, each = plan.each, gap = plan.gap})
  if made == 0 then return false end
  local walls = 0
  -- (Laid short of the stand there are no walls, which stay behind, and support only where it reaches the nest from here.)
  -- (Which wall is what `fortify` would put up: arms' answer, no name of ours.)
  local item = not job.siege.early and not (job.siege.stands or {})[1] and arms.item_for(e.force, "wall", function(n) return util.held(e, n) end, e)
  if item then
    local wall = prototypes.item[item].place_result
    -- (The walls stay after the siege: not on claimed ground. Its turrets are picked up again and may stand there.)
    local claimed = claims.claimed_in(rec, geometry.box_around(at, 12))
    for k = -4, 4 do
      if util.held(e, item) == 0 then break end
      local p = {x = at.x + ux * 4.5 - uy * k * 1.0, y = at.y + uy * 4.5 + ux * k * 1.0}
      if not claimed(wall, p) and util.can_build(e.surface, e.force, wall.name, p, 0) and util.distance(p, first) > util.distance(at, first) - 6 then
        if util.off_bodies(e.surface, e.force, wall.name, p) and build_site.place(rec, {name = wall.name, position = p, force = e.force}) then walls, job.siege.wall = walls + 1, item end
      end
    end
  end
  job.siege.walls = (job.siege.walls or 0) + walls
  local still = {}
  for _, t in ipairs(job.siege.support or {}) do if t.valid then still[#still + 1] = t end end
  job.siege.support = still
  local sup = plan.support
  if sup and (not job.siege.early or util.distance(job.stand, first) <= sup.range) then
    local each = math.min(sup.each, math.max(math.floor(util.turret_spare(e, sup.ammo) / math.max(sup.n - #still, 1)), 1)) -- (what is left, shared out)
    for i = 1, sup.n - #still do
      -- (Turret and rounds together or neither: a trip cut short may have brought only the one.)
      if e.get_item_count(sup.item) == 0 or util.turret_spare(e, sup.ammo) == 0 then break end
      -- (Asked again here: the position moves up as the nests fall.)
      local spot = support_spot(e, sup, job.group, first, job.stand, i, job.siege.leaps)
      if not spot then break end -- (nor is there for the next: each tries every place)
      if spot then
        local t = fight_turret.put(rec, {item = sup.item, name = sup.proto, at = spot,
          direction = util.facing(prototypes.entity[sup.proto], ux, uy), ammo = sup.ammo, each = each, told = job})
        if t then
          job.placed = job.placed + 1
          job.turrets[#job.turrets + 1] = t
          job.siege.support[#job.siege.support + 1] = t
          clear_walk.post(job, t, sup.item, true)
        end
      end
    end
    -- (Only where a nest is within its reach from the stand: farther off none goes up behind the turrets, room or not.)
    if #job.siege.support < sup.n and not job.siege.told_room and util.distance(job.stand, first) <= sup.range
      and e.get_item_count(sup.item) > 0 and util.turret_spare(e, sup.ammo) > 0 then
      job.siege.told_room = true
      util.emit(rec.id, "goal_note", {goal = job.describe, item = "clear",
        result = words.say({code = "support_no_room", item = sup.item, laid = #job.siege.support, n = sup.n})})
    end
    -- (Named at once, not only from the first shot: the upkeep takes area ammo out of a turret that may shoot anything.)
    name_support(job, e)
  end
  job.siege.placed = true
  return true
end
-- Where it is on its way to; with none said, to where its turrets stood (laid again, or a siege saved by a version before).
local function going(job) return job.siege.next or {stand = job.stand, at = job.at, kind = "first"} end
-- The one place a stand is put up: written, the turrets put down, their rounds counted, and on to firing from there. `to`:
-- {stand, at, kind}; `kind` "here" is short of the stand it was going to. nil: nothing went down, and all is as it was.
local function stand_up(rec, job, to)
  local s = job.siege
  local stand, at, early = job.stand, job.at, s.early
  job.stand, job.at = to.stand, to.at
  if to.kind == "here" then s.early = true end
  local before = {}
  for _, t in ipairs(job.turrets or {}) do if t.valid then before[t.unit_number] = true end end
  if not fortify_siege(rec, job) then
    job.stand, job.at, s.early = stand, at, early
    return nil
  end
  -- (Its stands, oldest first: what each holds is what it goes back for. The last is where it runs to when it is hurt.)
  local turrets = {}
  for _, t in ipairs(job.turrets) do if t.valid and not before[t.unit_number] then turrets[#turrets + 1] = t end end
  s.stands = s.stands or {}
  s.stands[#s.stands + 1] = {at = {x = to.stand.x, y = to.stand.y}, turrets = turrets}
  if #s.stands > 1 then job.safe = job.stand end
  s.next, s.target, s.seen, s.out, s.closing, s.straight = nil, nil, nil, nil, nil, nil
  job.since, job.progress = game.tick, game.tick
  clear_walk.settle(rec, job) -- (the gun's magazines are counted into `ammo_used` from here: what a move before fired)
  job.rounds = clear_walk.stock(rec, job)
  next_stage(job, "siege_fire")
  return true
end
-- The units on the move that have it in sight, each by its own notice, whether it meets them on foot, and if not whether
-- turrets may go up where it stands: not within reach of a worm or another's gun (calm's "reload" row asks that). All looked for
-- every 5 ticks (match.meets measured at 0.4 to 0.7 ms with 25 to 85 units of the owner's mods round it: not every tick).
local function seen_by(rec, job)
  local s, e, out = job.siege, rec.entity, {}
  if s.seen and game.tick - s.seen.tick < 5 then
    for _, u in ipairs(s.seen.list) do if u.valid then out[#out + 1] = u end end
    return out, s.seen.met, s.seen.reached
  end
  for _, u in ipairs(movers(e, QUIET_TILES)) do
    if util.distance(u.position, e.position) <= enemies.notice(u.prototype) then out[#out + 1] = u end
  end
  local met = out[1] == nil or match.meets(rec, out, "together") == true
  local reached = not met and not siege_spot.clear_to_lay(e, e.position, s.first, job.plan.n)
  s.seen = {tick = game.tick, list = out, met = met, reached = reached}
  return out, met, reached
end
local OUT_TICKS = 3 * 60 -- a spot out of reach is walked to this long at most (15 tiles take about 100 ticks)
-- The spot out of every reach to lay the turrets from, when it stands in one; looked for at most every OUT_TICKS.
local function step_out(rec, job)
  local s, e = job.siege, rec.entity
  local c = s.out
  if not c or game.tick - c.tick >= OUT_TICKS or c.at and util.distance(c.at, e.position) < 0.5 then
    c = {tick = game.tick, at = siege_spot.step_out(e, s.seen and s.seen.list or {}, s.first, job.plan.n)}
    s.out = c
  end
  return c.at
end
-- The one owner of "somebody is coming" on the way to the stand (roamer_alarm isn't asked then: M.siege_answers).
-- Nobody has it in sight: its gun is silent - a shot from here rouses the nest with the turrets still in the pack, and a long
-- gun slows the walk. Somebody has, whom it can't meet on foot: the stand is here, the turrets go up now.
-- True when they did, or when that ends the clear (then also its answer).
local function on_the_way(rec, job)
  local s, e = job.siege, rec.entity
  local list, met, reached = seen_by(rec, job)
  if not list[1] then
    s.no_ground, s.out, s.stepping = nil, nil, nil -- (the next one that comes is stepped away from anew)
    engineer.aim(rec, {hold = true})
    return false
  end
  if met then return false end
  if reached then
    -- (In a worm's or gun's reach: out of it first, gun silent, and the turrets go up there. No such ground near, no step
    -- towards it, or too long on the way: it walks on, and the alarm may call it off.)
    local out = step_out(rec, job)
    s.stepping = s.stepping or game.tick
    local way = out and game.tick - s.stepping < OUT_TICKS and H.step_toward(e, out.x - e.position.x, out.y - e.position.y)
    if not way then s.no_ground = true return false end
    job.current, job.detour = nil, nil
    motion.step(rec, way)
    engineer.aim(rec, {hold = true})
    return true
  end
  s.stepping = nil
  local short = util.distance(e.position, going(job).stand)
  engineer.halt(rec)
  job.current, job.detour = nil, nil
  if not stand_up(rec, job, {stand = {x = e.position.x, y = e.position.y}, at = geometry.toward(e.position, s.first, 2), kind = "here"}) then
    if job.taken then return true, finish(rec, job, clear_walk.TAKEN) end
    s.no_ground = true -- (it walks on, and the alarm may call it off)
    return false
  end
  -- (Never fired from here: the same nest or worm may be taken from a stand again.)
  if s.anchor then s.anchors[s.anchor] = nil end
  if not s.told_early then
    s.told_early = true
    util.emit(rec.id, "goal_note", {goal = job.describe, item = "clear",
      result = words.say({code = "siege_early", tiles = math.floor(short)})})
  end
  return true
end
-- Whether somebody coming is answered by `on_the_way`, so roamer_alarm isn't asked: on the way to the stand, with turrets
-- enough in the pack to hold them (three, or all the plan's when it wants fewer), where they could go up. With fewer, no
-- ground for them where they were tried, or within reach of a worm or another's gun with no ground out of it near, the
-- alarm is asked and may call it off
-- while who is coming is still far (within their notice it is too late to get away).
function M.siege_answers(rec, job)
  local e = rec.entity
  return (job.stage == "siege_muster" or job.stage == "siege_approach") and not job.siege.no_ground
    and e.get_item_count(job.plan.turret) >= math.min(job.plan.n, 3)
    and (siege_spot.clear_to_lay(e, e.position, job.siege.first, job.plan.n) or step_out(rec, job) ~= nil)
end
-- The nearest of `left`, when the engineer is a few tiles short of having it in reach and outside every reach itself, else nil.
local function close_on(e, left, range, from)
  local near, nd
  for _, t in ipairs(left) do
    local d = util.distance(e.position, t.position)
    if d <= reach_of(t) + 1 then return nil end
    if not nd or d < nd then near, nd = t, d end
  end
  if not near or nd - (range - 1) > CLOSE_TILES then return nil end -- (none left: nothing to close on)
  -- (Its own group's reach isn't all there is: not where, or by where, another worm or gun reaches. Asked each tick, the
  -- straight step goes by this too.)
  local spot = geometry.toward(near.position, e.position, range - 3)
  -- (By leaps never more than LEAP_CLOSE nearer the target than its stand is - measured toward the target, so that walking
  -- round its own row costs none of it: as far toward there as that allows, if the gun reaches from it.)
  local function on(p) return util.distance(from, near.position) - util.distance(p, near.position) end
  if from and on(spot) > LEAP_CLOSE then
    local most
    for d = 0.5, util.distance(e.position, spot), 0.5 do
      local p = geometry.toward(e.position, spot, d)
      if on(p) > LEAP_CLOSE then break end
      most = p
    end
    if not most or util.distance(most, near.position) > range - 1 then return nil end
    spot = most
  end
  if calm.may(e, spot, "reload", {path = {e.position, spot}}).go then return near, spot end
end
local function no_leap(rec, job)
  job.siege.next, job.siege.no_leap, job.siege.leaps = nil, true, nil
  engineer.halt(rec)
  next_stage(job, "siege_fire")
end
-- The turrets put up where it has come to ({stand, at, kind}); none there: on to the next spot.
local function stand_at(rec, job, to)
  if not stand_up(rec, job, to) then
    if job.taken then return finish(rec, job, clear_walk.TAKEN) end
    if to.kind == "leap" then return no_leap(rec, job) end
    -- (The next spot round the nest; siege_prepare gives up when none is left.)
    job.siege.bad = job.siege.bad or {}
    job.siege.bad[#job.siege.bad + 1] = to.at
    return next_stage(job, "siege_prepare")
  end
  job.siege.early = nil
end
-- Back to the oldest stand for its turrets, the newer ones left standing.
function stages.siege_back(rec, job)
  if hurt(rec, job) then return end
  local s = job.siege
  local oldest = s.stands[1]
  local ok, there, why = pcall(walk, rec, job, oldest.at, true, true, 4, true)
  if not ok and type(there) == "table" and there.pending then error(there, 0) end
  if not ok then util.unexpected("siege back walk", there) end
  if not ok or why then return no_leap(rec, job) end
  if not there then return end
  if not clear_walk.fetch_stand(rec, job, oldest) then job.current = nil return end
  table.remove(s.stands, 1)
  job.rounds = clear_walk.stock(rec, job)
  next_stage(job, "siege_fire")
end
function stages.siege_muster(rec, job)
  local up, ended = on_the_way(rec, job)
  if up then return ended end
  local there, over = to_spot(rec, job, job.safe)
  if there then next_stage(job, "siege_approach") end
  return over
end
function stages.siege_approach(rec, job)
  if hurt(rec, job) then return end
  local up, ended = on_the_way(rec, job)
  if up then return ended end
  local to = going(job)
  if to.rest then
    local ok, done, why = pcall(walk, rec, job, to.rest, true)
    if not ok and type(done) == "table" and done.pending then error(done, 0) end
    if not ok then util.unexpected("siege rest walk", done) end
    if ok and not why and not done then return end
    if ok and done and not why then to.stand, to.at = to.rest, geometry.toward(to.rest, job.siege.first, 2) end
    to.rest, job.current = nil, nil
    return stand_at(rec, job, to)
  end
  local there, ended
  if to.kind == "leap" then
    -- (A leap that can't be walked is none: it goes on from where it is, as a siege with no leaps does.)
    local ok, done, why = pcall(walk, rec, job, to.stand, true)
    if not ok and type(done) == "table" and done.pending then error(done, 0) end
    if not ok then util.unexpected("siege leap walk", done) end
    if not ok or why then return no_leap(rec, job) end
    if not done then return end
    there = true
  else
    there, ended = to_spot(rec, job, to.stand)
  end
  if not there then return ended end
  job.siege.tries, job.siege.nearest = nil, nil
  local left, e = alive(job.group), rec.entity
  local reached = false
  for _, t in ipairs(left) do reached = reached or util.distance(e.position, t.position) <= job.plan.range - 1 end
  if not reached then
    local near, spot = close_on(e, left, job.plan.range)
    -- (Only where the turrets may go up too: else they go up here, though its gun reaches nothing yet.)
    if near and siege_spot.clear_to_lay(e, spot, near.position, job.plan.n) then
      to.rest, job.siege.next, job.current = spot, to, nil
      return
    end
  end
  return stand_at(rec, job, to)
end
local function siege_end(rec, job)
  turret_filter.off(job)
  engineer.halt(rec)
  engineer.aim(rec, {hold = true})
end
-- The way off burning ground under it, to the spot the siege's own rule gives (`clear_siege_spot.off_fire`), and with none
-- away from what is left; nil: nothing burns there.
local function off_fire(rec, job, left, range)
  local e, hold = rec.entity, job.burnt
  local fires = H.hazards_at(e.surface, e.position, siege_spot.OFF_FIRE + 2, job.pool_reach)
  local function burns(p) return H.burning(fires, p) > 0 end
  if not burns(e.position) then job.burnt = nil return nil end
  local spot = hold.spot
  -- (Asked again once it is there or that burns too; with none, not on every tick.)
  if (not spot or burns(spot) or util.distance(e.position, spot) < 0.5) and game.tick >= (hold.look_at or 0) then
    spot = siege_spot.off_fire(e, left, standing(job), range, burns)
    hold.spot, hold.look_at = spot, game.tick + 30
  end
  -- (Straight for it: weighed against the fires on the way, a step turned back.)
  if spot then return H.step_toward(e, spot.x - e.position.x, spot.y - e.position.y, {}) end
  return H.way_out(e, hold, e.position.x - left[1].position.x, e.position.y - left[1].position.y, job.pool_reach)
end
-- What comes near a siege with nothing else to fire at.
local function meet(rec, job, coming)
  motion.step(rec, job.move)
  local near = engineer.choose(rec, "siege_early", {about = coming, slot = job.plan.gun}).target
  engineer.aim(rec, {slot = job.plan.gun, at = near.position, may_cut = job.cut or ON_IT})
end
-- On to the next stand (`leap`), or what that waits for. True when that is what this tick is for.
local function go_on(rec, job, left, arm)
  local coming = movers(rec.entity, QUIET_TILES)
  if arm and coming[1] then return false end -- (its gun has targets: it fires on meanwhile)
  local to, why = leap.ready(rec, job, left, coming[1] ~= nil, arm)
  if arm and why == "wait" then return false end
  if why == "wait" then
    if coming[1] then meet(rec, job, coming) else engineer.aim(rec, {hold = true}) end
    return true
  end
  if not (to or why) then return false end
  turret_filter.off(job)
  local s = job.siege
  s.closing, s.straight, s.target, s.anchor, s.early, job.shut = nil, nil, nil, nil, nil, nil
  if why == "back" then next_stage(job, "siege_back") return true end
  s.next = {stand = ground(rec.entity, to.stand), at = to.at, kind = "leap"}
  s.first, job.first = to.first, to.first -- (the nearest left now: what the new stand is laid facing, the one before may be gone)
  next_stage(job, "siege_approach")
  return true
end
-- The position moves: its turrets stay standing and loaded behind it until the next ones are, and are fetched at the end.
-- With none to take ahead they are taken back first.
local function move_on(rec, job, left)
  local s = job.siege
  leap.lighten(rec, job, s.first)
  turret_filter.off(job)
  s.target, s.early, s.closing, s.straight = nil, nil, nil, nil
  clear_walk.unshut(rec, job) -- (shut in, the walk takes back those in its hands' reach first)
  -- (Nor with turrets and no rounds: those are in the ones standing.)
  if rec.entity.get_item_count(job.plan.turret) == 0 or util.turret_spare(rec.entity, job.plan.tammo) == 0 then
    next_stage(job, "recover")
    job.after_recover = "siege_prepare"
    return
  end
  leap.bring(rec, job, left)
  next_stage(job, "siege_prepare")
end
function stages.siege_fire(rec, job)
  local e, plan = rec.entity, job.plan
  if hurt(rec, job) then siege_end(rec, job) return end
  local left = alive(job.group)
  if clear_scan.stalled(job, #left, clear_scan.SIEGE_STALL) then siege_end(rec, job) return finish(rec, job, "the siege didn't finish the nest in time with " .. plan.gun_name) end
  if #left == 0 then
    siege_end(rec, job)
    job.stand = job.stand or e.position
    next_stage(job, "recover")
    return
  end
  if #standing(job) == 0 then
    siege_end(rec, job)
    -- (Not lost where it took them back itself to get out: they go up again, twice at most.)
    if not (job.siege.took and e.get_item_count(plan.turret) > 0) then return finish(rec, job, "the waves took every turret of the siege") end
    job.siege.took, job.siege.relaid = nil, (job.siege.relaid or 0) + 1
    if job.siege.relaid > 2 then return finish(rec, job, "I kept getting shut in between my own turrets and took them back") end
    job.siege.closing, job.siege.straight = nil, nil
    return next_stage(job, "siege_approach")
  end
  if not defense.kit.hold(rec, job, plan.gun, plan.ammo) then
    siege_end(rec, job)
    job.siege.short = e.get_item_count(plan.ammo) == 0 and clear_estimate.siege_short(e, plan, left) or nil
    if not job.siege.short then return finish(rec, job, words.say({code = "ran_out", ammo = plan.ammo})) end
    -- (Its turrets are taken back first; what it says is put together as it ends.)
    job.siege.why = {code = "ran_out", ammo = plan.ammo}
    next_stage(job, "recover")
    job.after_recover = "siege_over"
    return
  end
  if game.tick % 5 == 0 then
    local near, cut = {}, ON_IT
    for _, u in ipairs(defense.hostile_near(e, REACHERS)) do
      local d = util.distance(e.position, u.position)
      if enemies.moves(u.type) and (d <= ON_IT or d <= reaches(u.prototype) + 1) then near[#near + 1], cut = u, math.max(cut, d + 1) end
    end
    local on_it = engineer.choose(rec, "siege_off", {about = near, slot = plan.gun}).target
    job.cut, job.biter = cut, on_it and {x = on_it.position.x, y = on_it.position.y}
    rec.defense = rec.defense or {}
    -- (Kiting toward the turrets - back from the nest, never nearer to it.)
    job.move = #near > 0 and defense.kite(rec, near) or nil
    -- (Each unit once, however many looks see it.)
    job.siege.met = job.siege.met or {}
    for _, u in ipairs(near) do
      if not job.siege.met[u.unit_number] then job.siege.met[u.unit_number], job.siege.near = true, (job.siege.near or 0) + 1 end
    end
  end
  local target = engineer.choose(rec, "siege", {group = alive(job.group), ammo = plan.ammo, range = plan.range, slot = plan.gun}).target
  if game.tick % 60 == 0 then
    leap.feed(rec, job)
    -- (Support that sets the distance and reaches nothing more: on to where it does, the gun's targets or not.)
    if target and job.siege.leaps and not job.move and leap.idle(job, left) and go_on(rec, job, left, plan.hold + 1) then return end
  end
  -- (Burning ground under it and nothing near to keep off - a kite weighs the fires itself: off it, firing on what is in reach.)
  local way = job.burnt and not job.move and off_fire(rec, job, left, plan.range)
  if way then
    job.current = nil
    motion.step(rec, way)
    engineer.aim(rec, target and {slot = plan.gun, at = target.position, may_cut = ON_IT} or {hold = true})
    return
  end
  if not target and job.siege.early then
    -- (Laid short of the stand: what comes is met here. With nothing on the move near, they are taken back and it goes on.)
    local coming = movers(e, QUIET_TILES)
    if coming[1] then return meet(rec, job, coming) end
    if job.siege.leaps and go_on(rec, job, left) then return end
    siege_end(rec, job)
    return move_on(rec, job, left)
  end
  if not target then
    -- (With biters on it, it goes on keeping them off: walking back for the reach at the same time, the two cancelled each other
    -- tick by tick and it stood there being bitten.)
    if job.move then
      motion.step(rec, job.move)
      engineer.aim(rec, {slot = plan.gun, at = job.biter, may_cut = job.cut})
      return
    end
    -- (The stand as reached can be short of the gun's reach - moved off an obstacle, the walk stops short: the last tiles first.)
    local near, spot
    if (job.siege.closing or 0) < CLOSE_TICKS then near, spot = close_on(e, left, plan.range, job.siege.leaps and job.stand) end
    if near then
      job.siege.closing = (job.siege.closing or 0) + 1
      engineer.aim(rec, {hold = true})
      -- (By the path finder: a straight step goes in between its own turrets ahead of it, and no path leads out of there. Straight
      -- all the same where it finds none, its turrets standing on the very spot, or where that ended a step short. That can leave
      -- it shut in between them (`job.shut`): the next walk takes back those in reach first, clear_walk.)
      if job.siege.straight then
        local still = job.siege.still
        if not still or util.distance(still, e.position) > 0.05 then
          job.siege.still = {x = e.position.x, y = e.position.y, tick = game.tick}
        elseif game.tick - still.tick >= PRESSED then
          -- (Pressed against something: what of its own shuts the way is taken up and the path asked again, else the closing ends.)
          job.siege.still, job.siege.straight, job.current = nil, nil, nil
          if not free_way(rec, job) then job.siege.closing = CLOSE_TICKS end
          motion.step(rec, nil)
          return
        end
        job.shut = true
        local way = H.step_toward(e, near.position.x - e.position.x, near.position.y - e.position.y) -- (nil: walled in)
        motion.step(rec, way)
        return
      end
      -- (close_on has asked whether the way is within anyone's reach.)
      local ok, there = pcall(walk, rec, job, spot)
      if not ok then util.unexpected("siege close walk", there) end
      if not ok or there then
        -- (No straight step into a building of its own: what of its own shuts the way is taken up instead, and the path asked
        -- again; with none of them in reach the closing ends.)
        local blocked = walkable.crosses(e, e.position, spot)
        job.current, job.siege.still = nil, nil
        engineer.halt(rec)
        if (not ok or blocked) and free_way(rec, job) then return end
        if blocked then job.siege.closing = CLOSE_TICKS else job.siege.straight = true end
      end
      return
    end
    if job.siege.leaps and go_on(rec, job, left) then return end
    -- None in reach from here: the position moves up, outside the reaches of what is left.
    -- (Only whether some way round is within reach, and the nest or worm it is taken on: the ground and the line of fire that
    -- choose among them are asked in siege_prepare.)
    local pos = siege_positions(e, left, {range = plan.range})
    if not pos.reached then siege_end(rec, job) return finish(rec, job, "what is left of the nest can't be reached from outside its reach with " .. plan.gun_name .. ": " .. clear_estimate.siege_left(left)) end
    -- A position taken on the same nest or worm as one before is the same position: never set up twice.
    if (job.siege.anchors or {})[pos.first.unit_number] then -- (none yet: a siege saved by a version before)
      siege_end(rec, job)
      job.siege.why = {code = "siege_no_shot", gun = plan.gun_name, reach = math.floor(plan.range), because = clear_estimate.siege_left(left)}
      next_stage(job, "recover")
      job.after_recover = "siege_over"
      return
    end
    job.siege.moves = job.siege.moves + 1
    return move_on(rec, job, left)
  end
  if job.siege.closing then job.siege.closing, job.siege.straight, job.current = nil, nil, nil end -- (the walk there is over)
  if job.siege.target ~= target.unit_number then
    job.siege.target = target.unit_number
    turret_filter.off(job)
    if #job.siege.support > 0 then name_support(job, e, target) end
    job.siege.order = job.siege.order or {}
    job.siege.order[#job.siege.order + 1] = target.name
  end
  motion.step(rec, job.move)
  engineer.aim(rec, {slot = plan.gun, at = target.position, may_cut = job.cut or ON_IT})
end

function stages.siege_over(rec, job) return finish(rec, job, job.siege.why and words.say(job.siege.why)) end

---------------------------------------------------------------------------
-- The rocket put in the plan's gun slot, whatever else was there back in the pack; the slot.
local function load_rocket(rec, job, plan)
  return defense.kit.hold(rec, job, plan.gun, plan.ammo, 1, plan.quality)
end
-- The atomic rocket: to the firing place, load it, fire, run, wait for it to land.
function stages.atomic_go(rec, job)
  local e, plan = rec.entity, job.plan
  if hurt(rec, job) then return end
  -- The rocket lies somewhere: fetched now, since this is the plan chosen. (`from_chest`: a job saved before.)
  local rocket = {name = plan.ammo, quality = plan.quality}
  -- (To the end of the errand: the rocket is in the pack before its steps say they are done.)
  local fetching = job.current and job.current.kind == "steps"
  if fetching or (plan.fetch or plan.from_chest) and e.get_item_count(rocket) == 0 then
    if not fetching then
      local a = defense.supplies(rec, plan.ammo, 1, plan.quality)
      if not a.lines[1] then
        if a.state == "wait" then return end
        return finish(rec, job, "the atomic rocket is no longer where it was")
      end
      local steps = {}
      defense.supply_takes(rec, a, plan.ammo, 1, steps, "gear", plan.quality)
      job.current = jobs.kinds.steps.start(rec, {steps = steps, tolerant = true, describe = "getting " .. plan.ammo})
      job.current.kind = "steps"
      job.atomic_fetched = {from = util.pos(a.lines[1]), item = plan.ammo}
    end
    if not jobs.kinds.steps.tick(rec, job.current) then return end
    job.current = nil
    if e.get_item_count(rocket) == 0 then return finish(rec, job, "the atomic rocket couldn't be had") end
  end
  local there, why = walk(rec, job, ground(e, plan.fire), true)
  if why then return finish(rec, job, why) end
  if not there then return end
  if not load_rocket(rec, job, plan) then return finish(rec, job, "the atomic rocket couldn't be loaded") end
  job.atomic_held, job.since, job.armed_tick = e.get_item_count({name = plan.ammo, quality = plan.quality}), game.tick, game.tick
  engineer.lock(job) -- (until the rocket is away)
  next_stage(job, "atomic_fire")
end
local SHOT_WAIT = 90        -- ticks a shot that will leave has left by
local ON_ME = 15            -- enemies this near a rocket still waiting are dealt with first
-- Another loaded gun in hand and the trigger left to the reflex (crew/engineer_reflex), so the engineer defends itself while the
-- rocket waits; false when it has no other gun.
local function stand_by(rec, job, plan)
  if not engineer.locked(job) then return true end
  local other = engineer.choose(rec, "stand_by", {slot = plan.gun}).slot
  if not other then return false end
  cease(rec)
  engineer.aim(rec, {slot = other})
  engineer.unlock(job)
  return true
end
function stages.atomic_fire(rec, job)
  local e, plan = rec.entity, job.plan
  local slot = e.get_inventory(defines.inventory.character_ammo)[plan.gun]
  if game.tick - job.since > 900 then
    cease(rec)
    engineer.unlock(job)
    -- (Said as it stood, not "wasn't fired": where, how far from the impact, the gun in hand and what is nearest.)
    local gun = e.get_inventory(defines.inventory.character_guns)[plan.gun]
    local _, nearest = geometry.nearest(defense.hostile_near(e, plan.range + 5), e.position)
    local why = {code = "atomic_unfired", off = util.distance(e.position, plan.impact), reach = plan.range,
      gun = gun.valid_for_read and gun.name or nil, selected = e.selected_gun_index, wanted = plan.gun,
      slot = slot.valid_for_read and {name = slot.name, count = slot.count} or nil, nearest = nearest}
    job.no_atomic = why
    return finish(rec, job, words.say(why))
  end
  -- (Counted over all it holds: the slot alone also empties when something else moves the rocket. `atomic_count`: a job saved before.)
  local held = e.get_item_count({name = plan.ammo, quality = plan.quality})
  local fired
  if job.atomic_held then fired = held < job.atomic_held
  else fired = not (slot.valid_for_read and slot.name == plan.ammo) or slot.count < job.atomic_count end
  if fired then
    -- (Running this very tick.)
    job.fired_tick = game.tick
    job.atomic = {used = true, impact = util.pos(plan.impact), blast_radius = plan.radius, fired_from_tiles = math.floor(util.distance(e.position, plan.impact)),
      flight_seconds = plan.flight_ticks / 60, run_speed = (run_speed(e)) * 60, spawners_in_blast = plan.spawners, worms_in_blast = plan.worms,
      why = words.say({code = "atomic_chosen", because = plan.others}),
      health_before = e.health, fetched = job.atomic_fetched}
    engineer.aim(rec, {hold = true})
    motion.step(rec, H.step_toward(e, plan.escape.x - e.position.x, plan.escape.y - e.position.y))
    engineer.unlock(job)
    next_stage(job, "atomic_flee")
    return
  end
  if hurt(rec, job) then
    cease(rec)
    engineer.unlock(job)
    return
  end
  -- The blast is asked again in the tick it fires: what came into it since the plan (a walk, a fetch from a chest) is not destroyed.
  local blocked = clear_estimate.in_blast(e, plan.impact, plan.radius)
  if blocked then
    if not stand_by(rec, job, plan) then cease(rec) end
    motion.step(rec, nil)
    if shots.waited(job, true) then
      engineer.unlock(job)
      job.no_atomic = blocked
      return finish(rec, job, blocked .. ": not fired")
    end
    return
  end
  shots.waited(job, false)
  if job.armed_tick and game.tick - job.armed_tick > SHOT_WAIT and enemies.any_near(e.surface, e.force, e.position, ON_ME, enemies.ROAMING_TYPES)
      and stand_by(rec, job, plan) then
    return
  end
  load_rocket(rec, job, plan)
  engineer.lock(job)
  engineer.aim(rec, {slot = plan.gun})
  -- Within the launcher's reach of the impact (a shot aimed past it isn't fired at all: the walk can stop a tile or two short of the
  -- spot it was sent to): the last tiles are walked first, and they don't count against the wait.
  if util.distance(e.position, plan.impact) > plan.range - 0.75 and (job.closing or 0) < 600 then
    job.closing, job.since = (job.closing or 0) + 1, job.since + 1
    engineer.aim(rec, {hold = true})
    motion.step(rec, H.step_toward(e, plan.impact.x - e.position.x, plan.impact.y - e.position.y))
    return
  end
  motion.step(rec, nil)
  engineer.aim(rec, {at = plan.impact})
end
function stages.atomic_flee(rec, job)
  local e, plan = rec.entity, job.plan
  local since = game.tick - job.fired_tick
  if game.tick % 3 == 0 and since < plan.flight_ticks + 30 then
    motion.step(rec, H.step_toward(e, e.position.x - plan.impact.x, e.position.y - plan.impact.y))
  end
  if since == plan.flight_ticks then
    job.atomic.distance_at_landing = util.distance(e.position, plan.impact)
    job.atomic.margin_tiles = job.atomic.distance_at_landing - plan.radius
  end
  if since < plan.flight_ticks + 120 then return end
  motion.step(rec, nil)
  job.atomic.health_after = e.health
  job.atomic.hurt = math.max(job.atomic.health_before - e.health, 0)
  job.since = game.tick
  next_stage(job, "pick")
end
-- What a siege keeps back of its ammo, said on the job (beside `job.holds`) for whoever reserves it (engineer.reserved): false
-- for a plan that keeps nothing, nil with no plan yet (then the clear set aside under it is asked).
function M.keeps(job)
  local plan = job.plan
  if not plan then job.keeps = nil return end
  job.keeps = job.stage ~= "hunt" and not job.over and plan.method == "siege" and {ammo = plan.ammo, mags = plan.mags} or false
end

return M
