-- Clear job: finishing, walking under threat (detours), placing and moving the turrets.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local util = require("scripts.core.util")
local arms = require("scripts.knowledge.arms")
local enemies = require("scripts.core.enemies")
local turret_filter = require("scripts.core.turret_filter")
local geometry = require("scripts.core.geometry")
local walkable = require("scripts.core.walkable")
local locate = require("scripts.core.where")
local build_site = require("scripts.job.build_site")
local fight_turret = require("scripts.combat.fight_turret")
local engineer = require("scripts.crew.engineer")
local flight = require("scripts.knowledge.refuge")
local motion = require("scripts.crew.motion")
local jobs = require("scripts.job.jobs")
local gui = require("scripts.ui.gui")
local defense = require("scripts.combat.defense")
local H = defense.h
local how_near = require("scripts.knowledge.calm")
local M = require("scripts.combat.clear_shared")
local clear_scan = require("scripts.combat.clear_scan")
local clear_late = require("scripts.combat.clear_late")
local built = require("scripts.core.built")
local words = require("scripts.words.init")
local route = require("scripts.crew.vehicle_route")
local alive = clear_scan.alive
local counts = clear_scan.counts
local targets = clear_scan.targets

-- The magazines it has left for the group it is shooting at itself (on foot or from a car or tank).
local function stock(rec, job)
  local v = job.plan.vehicle
  return defense.carried(rec, v, job.plan.ammo)
end
-- Rounds gone from the job's turrets (fired, or lost with one), each kind by its name (`ammo_by`), as they are seen to go: whoever puts some
-- in (its reload, the fight's top-up, a player) is never taken for firing in reverse. Every tick: a few inventories, no search.
local function spend(job, name, n)
  job.ammo_used, job.ammo_by = job.ammo_used + n, job.ammo_by or {}
  job.ammo_by[name] = (job.ammo_by[name] or 0) + n
end
local function tally(job)
  local seen = job.seen or {}
  job.seen = seen
  for _, t in ipairs(job.turrets or {}) do
    if t.valid and not seen[t.unit_number] then seen[t.unit_number] = {t = t, n = 0} end
  end
  for unit, s in pairs(seen) do
    local inv = s.t.valid and arms.ammo_inventory(s.t)
    local n = inv and inv.get_item_count() or 0
    if n < s.n then spend(job, s.name or "rounds", s.n - n) end
    if n > s.n and inv[1].valid_for_read then s.name = inv[1].name end
    s.n = n
    if not s.t.valid then seen[unit] = nil end
  end
end
local function settle(rec, job)
  if job.turrets then tally(job) end
  local fired = job.rounds and job.rounds - stock(rec, job) or 0
  if fired > 0 then spend(job, job.plan.ammo or "rounds", fired) end
  job.rounds = nil
end
-- Loose enemy units (of any force that is an enemy's) near `center`.
local function loose(e, center, radius)
  return enemies.near(e.surface, e.force, center, radius, enemies.ROAMING_TYPES)
end
local HUNT_RADIUS = 80        -- from the site, how far loose units are looked for
local HUNT_TICKS = 4 * 60 * 60
-- The job that hunts the `n` loose units near `center` (`clear`'s own, and a sally's).
local function hunt_job(center, n)
  return {groups = {}, all = {}, total = 0, spawners = 0, stage = "hunt", methods = {["on foot"] = true}, placed = 0, recovered = 0,
    lost = 0, ammo_used = 0, flares = 0, since = game.tick, hunt_from = center,
    describe = "hunting " .. n .. " enemy units near " .. serpent.line(util.pos(center))}
end
-- The loose units a hunt has had in sight (`job.met`, by unit number): one gone is dead, one only out of sight isn't.
local function count_dead(job)
  for unit, u in pairs(job.met or {}) do
    if not u.valid then job.killed, job.met[unit] = (job.killed or 0) + 1, nil end
  end
end
-- The one line said as it sets off, on every way of clearing and once a job: with what, against what, how, and the risk if any.
-- Kept as `job.set_off` (the reply and `job_done` carry it) and put in the owner's chat.
local function announce(rec, job, plan, group)
  if job.set_off then return job.set_off end
  local e = rec.entity
  local function rounds(item, n)
    return n * math.max(prototypes.item[item].magazine_size or 1, 1) .. " rounds of " .. item
  end
  local function gun(i)
    local g, a = e.get_inventory(defines.inventory.character_guns)[i], e.get_inventory(defines.inventory.character_ammo)[i]
    if not (g and g.valid_for_read) then return "no gun" end
    return g.name .. (a.valid_for_read and (" (" .. rounds(a.name, e.get_item_count(a.name)) .. ")") or "")
  end
  local m, how, risk = plan.method, nil, nil
  if m == "siege" then
    how = "a siege from outside every reach: " .. plan.gun_name .. " (" .. rounds(plan.ammo, math.max(e.get_item_count(plan.ammo), plan.mags)) ..
      ") behind " .. plan.n .. " " .. plan.turret
    risk = plan.may_end_short
  elseif m == "turrets" then
    how = "an assault: " .. plan.n .. " " .. plan.turret .. " with " .. plan.each .. " " .. plan.ammo .. " each"
    if (plan.cost or 0) > 0 then risk = "a dash into a worm's reach, about " .. math.floor(plan.cost) .. " damage" end
  elseif m == "on foot" then
    how = "on foot with " .. gun(plan.gun or e.selected_gun_index)
    if plan.expected then risk = "about " .. math.floor(plan.expected) .. " damage against " .. math.floor(plan.budget) .. " health" end
  elseif m == "vehicle" or m == "spidertron" then
    how = "driving the " .. plan.vehicle.name .. (plan.ammo and (" with " .. plan.ammo) or "")
  elseif m == "spidertrons" then
    how = #plan.members .. " spidertrons sent ahead, me watching"
    risk = "about " .. math.floor(plan.damage) .. " damage if one takes it all"
  elseif m == "artillery" then how = "artillery from here"
  elseif m == "atomic" then
    how = "an atomic rocket, then running"
    risk = "the blast is " .. math.floor(plan.radius) .. " tiles wide"
  else how = "hunting them on foot with " .. gun(e.selected_gun_index or 1) end
  local against
  if group then
    local nests, worms = 0, 0
    for _, t in ipairs(alive(group)) do
      if t.type == "unit-spawner" then nests = nests + 1 else worms = worms + 1 end
    end
    against = nests .. " nests and " .. worms .. " worms at " .. geometry.short_text(util.pos(alive(group)[1].position))
  else against = "the loose units there" end
  if plan.may_die then risk = (risk and (risk .. "; ") or "") .. words.say(plan.may_die) end
  job.set_off = "Setting off against " .. against .. ": " .. how .. "." .. (risk and (" Risk: " .. risk .. ".") or "")
  gui.tell(rec, job.set_off)
  return job.set_off
end
-- (clear_fleet.lua fills these in: what each of its spidertrons lost, as a list and as words.)
local fleets = {}
local function report(rec, job, stopped)
  local nests, worms = 0, 0
  for _, g in ipairs(job.groups) do
    local n, w = counts(alive(g))
    nests, worms = nests + n, worms + w
  end
  -- (What is left is what really stands there, listed or not.)
  local more_nests, more_worms = 0, 0
  if rec.entity and rec.entity.valid then more_nests, more_worms = counts(clear_late.unlisted(rec.entity, job)) end
  local standing = {}
  for _, t in ipairs(job.turrets or {}) do if t.valid then standing[#standing + 1] = util.pos(t.position) end end
  return {set_off = job.set_off, nests_destroyed = job.spawners - nests + (job.felled_nests or 0),
    worms_destroyed = job.total - job.spawners - worms + (job.felled_worms or 0), nests_left = nests + more_nests, worms_left = worms + more_worms,
    methods = job.methods, estimate = job.estimate, atomic = job.atomic,
    spidertrons = job.fleet and fleets.report(job) or nil, left_out = job.left_out,
    siege = job.siege and {gun = job.plan and job.plan.gun_name, targets_in_order = job.siege.order, walls = (job.siege.walls or 0) > 0 and words.say({code = "siege_walls", n = job.siege.walls, item = job.siege.wall}) or nil,
      support_turrets = job.siege.support and #job.siege.support, position_moves = job.siege.moves,
      units_that_came_near = job.siege.near},
    turrets_placed = job.placed, turrets_recovered = job.recovered, turrets_lost = job.lost,
    by_script = (job.placed > 0 or job.recovered > 0) and "turrets put down and picked up at once by script (no build or mining time)" or nil,
    ammo_used = job.ammo_by or job.ammo_used, reloaded = job.reloaded, reload_gave_up = job.reload_gave_up, reload_why = job.reload_why, artillery_shells_aimed = job.flares, turrets_still_standing = #standing > 0 and standing or nil,
    ammo_swaps = job.ammo_swaps, ammo_swapped_because = job.ammo_notes,
    stopped = stopped, left_vehicle = job.left_vehicle, survivors = job.survivors, armed = job.armed,
    units_killed = job.killed, units_left = job.units_left, followed = job.followed, fled_to = job.fled_to,
    left_behind = #standing > 0 and (#standing .. " of my turrets, loaded, stay at " .. geometry.short_text(standing[1]) .. " (all listed) - I couldn't get to them: say so and I fetch them; their ammo is theirs") or nil,
    defending_there = #standing == 0 and "nothing: the spot is left undefended (fortify holds it)" or nil,
    note = job.flares > 0 and (job.survivors and ("Survivors came after the shelling: I " ..
      (job.survivors.turrets_put_down > 0 and "put turrets down round me and picked them up after" or "kept away from them") ..
      "; fortify (urgent) if more reach the base.") or "Shelling draws the biters that are left to the guns: none reached me.") or nil}
end
-- It can't meet what comes: the clear is over, and the engineer gets away on top of it (`defense.fall_back`); back, it goes for the
-- turrets (stages.over). Said at once: the report comes only then.
local function fall_back(rec, job, why)
  settle(rec, job)
  turret_filter.off(job)
  job.over, job.over_why, job.stage, job.current = true, "falling back: " .. why, "over", nil
  local n = 0
  for _, t in ipairs(job.turrets or {}) do if t.valid then n = n + 1 end end
  util.emit(rec.id, "goal_note", {goal = job.describe, item = "clear", result = "I'm falling back: " .. why .. ". The clear is over" ..
    (n > 0 and ("; once I'm away and it's safe I go back for my " .. n .. " turrets, or say where they stay") or "")})
  defense.fall_back(rec, why)
end
local function finish(rec, job, stopped)
  settle(rec, job)
  -- (Its turrets first: every way of ending with some standing picks them up, once, and reports after (stages.over).)
  if not job.over then
    for _, t in ipairs(job.turrets or {}) do
      if t.valid then
        job.over, job.over_why, job.stage, job.current = true, stopped, "over", nil
        return nil
      end
    end
  end
  stopped = job.over_why or stopped
  -- (A reaction that puts turrets down right after it takes them back: defense_reaction.)
  rec.clear_ended = game.tick
  count_dead(job)
  -- (A sally says what it did itself, once: its end is otherwise quiet, as a fight that resumes what was set aside is.)
  local place = job.sally and storage.sally and storage.sally[job.sally]
  if place then place.done = game.tick end
  if job.sally then
    util.emit(rec.id, "job_done", {job = job.describe,
      result = {units_killed = job.killed or 0, units_left = job.units_left, stopped = stopped, then_back_to = job.aside and job.aside.describe}})
  end
  -- (A siege short of rounds: what is left and how many more, then its turrets, with why any stays.)
  if job.siege and job.siege.short then
    local n = 0
    for _, t in ipairs(job.turrets or {}) do if t.valid then n = n + 1 end end
    stopped = words.say(job.siege.short) .. ". " .. (n == 0 and "My turrets are taken back" or (n .. " of my turrets stay there: I couldn't get to them"))
  end
  turret_filter.off(job)
  -- (Its turrets went on while it got away: with nothing left standing it wasn't stopped.)
  if job.over and job.total > 0 and #alive(job.all) == 0 then stopped = nil end
  -- (A hunt has no nests to count: what it killed is what it got done.)
  if stopped and job.total == #alive(job.all) and job.placed == 0 and job.flares == 0 and (job.killed or 0) == 0 then util.fail("Not cleared: " .. stopped .. (job.fleet and fleets.words(job) or "")) end
  return report(rec, job, stopped)
end
-- An error out of a clear's tick (no way on foot, stuck, a fault of ours) is an end like any other: with turrets of its own standing
-- it goes for them as after every end (`finish`; already over, it reports them), and the vehicle it left on the way in is said.
local function failed(rec, job, err)
  if type(err) == "table" and err.pending then error(err, 0) end
  local v, message = job.plan and job.plan.vehicle, util.words(err)
  if not (v and v.valid and (job.stage == "drive" or job.stage == "combat" or job.stage == "leave")) then v = nil end
  if v then job.left_vehicle = job.left_vehicle or {vehicle = route.name(v), at = util.pos(v.position), why = message, health = math.floor(v.health)} end
  for _, t in ipairs(job.turrets or {}) do
    if t.valid then
      util.unexpected("clear", err, rec.id)
      job.detour = nil
      return finish(rec, job, message)
    end
  end
  if not v then error(err, 0) end
  local said = words.say({code = "veh_stays", vehicle = route.name(v), at = geometry.short_text(util.pos(v.position))})
  if type(err) == "table" and err.expected then
    err.message = message .. ". " .. said
    error(err, 0)
  end
  error(message .. ". " .. said, 0)
end
-- The group it dashes at, which a clear's walk may pass (the estimate counted it), as calm's `but`.
local function own_group(job, dashing)
  local mine = {}
  for _, t in ipairs(dashing and job.group or {}) do if t.valid then mine[t.unit_number] = true end end
  return mine
end
-- Why not to take the path the engineer is about to walk, or nil, and what is in the way (knowledge/calm.may, a clear).
local function path_threat(rec, job, path, dashing)
  local points = {rec.entity.position}
  for _, waypoint in ipairs(path) do points[#points + 1] = waypoint.position end
  local t = how_near.may(rec.entity, points[#points], "clear", {path = points, but = own_group(job, dashing)}).thing
  if t then return "the way there passes within reach of the " .. t.name .. " at " .. serpent.line(util.pos(t.position)) .. ": clear it first", t end
end
-- A waypoint that takes the way to `to` round the nests and worms in it (knowledge/calm.round, a clear: its own group, `dashing` in at
-- it, is left out); nil: none (then the way is refused as before). The pathfinder only avoids terrain, so this is what routes it round a
-- worm's circle.
local function detour_via(rec, job, to, dashing)
  return how_near.round(rec.entity, to, "clear", {but = own_group(job, dashing)})
end
M.detour_via = detour_via
M.path_threat = path_threat
local DETOURS = 6
local walk_raw, flee_spot
-- Where each of its turrets was put: one put up again there (by robots from the ghost it left, a script, a hand) is its own.
local function post(job, t, item, support)
  job.posts = job.posts or {}
  job.posts[#job.posts + 1] = {t = t, x = t.position.x, y = t.position.y, item = item, support = support}
end
-- The job's turrets back into the pack; `near`: only those in its hands' reach.
-- `only`: of these of its turrets, the rest left standing.
local function pick_up(rec, job, near, only)
  job.seen = nil -- (what comes back to the pack with a turret wasn't fired; one that can't be picked up is watched again)
  local asked, rest = job.turrets, {}
  if only then
    asked = {}
    local wanted = {}
    for _, t in ipairs(only) do if t.valid then wanted[t.unit_number] = true end end
    for _, t in ipairs(job.turrets) do
      if t.valid and wanted[t.unit_number] then asked[#asked + 1] = t else rest[#rest + 1] = t end
    end
  end
  local took, kept = fight_turret.take_up(rec, asked, near)
  for _, at in ipairs(took) do
    job.recovered = job.recovered + 1
    -- (Taken back on purpose: what stands there later is another's.)
    for i = #(job.posts or {}), 1, -1 do
      if job.posts[i].x == at.x and job.posts[i].y == at.y then table.remove(job.posts, i) end
    end
  end
  for _, t in ipairs(rest) do kept[#kept + 1] = t end
  job.turrets = kept -- (one taken back is off the list: what goes invalid on it was lost)
  return #took
end
-- Takes back what its hands reach of a siege's `stand` ({at, turrets}); true when that is done with: its last turret in the
-- pack, or one that twice can't be had from beside it (the end's report names it). Else `stand.at` is where to stand next.
local function fetch_stand(rec, job, stand)
  tally(job)
  local took = pick_up(rec, job, true, stand.turrets)
  local left = {}
  for _, t in ipairs(stand.turrets) do if t.valid then left[#left + 1] = t end end
  stand.turrets = left
  if not left[1] then return true end
  stand.missed = took == 0 and (stand.missed or 0) + 1 or 0
  if stand.missed >= 2 then return true end
  stand.at = {x = left[1].position.x, y = left[1].position.y}
  return false
end
-- Whether it has a way out of where it stands: then a doubt of being shut in (`job.shut`) is none, and nothing is taken back for it.
local function unshut(rec, job)
  if job.shut and walkable.flood(walkable.survey(rec.entity)).out then job.shut = nil end
end
-- Walks (under `current`: where jobs.path_finished looks for a job's walk): true when there; false and why when no safe way exists. The
-- path the pathfinder gave is checked (`check`); one through a reach is taken round it by a waypoint (detour_via), and only refused
-- when there is no way round.
local function walk(rec, job, to, check, dashing, radius, loose)
  -- (A siege's straight step (clear_siege) can end shut in between its own turrets: before it walks anywhere else it takes back
  -- those in its hands' reach. While the siege fires those hold the waves off: only when there is no way out of where it
  -- stands, asked as a walk begins.)
  if job.shut and (job.stage ~= "siege_fire" or not job.current and not walkable.flood(walkable.survey(rec.entity)).out) then
    job.shut = nil
    tally(job)
    if pick_up(rec, job, true) > 0 and job.stage == "siege_fire" then job.siege.took = true end
  end
  -- (A walk to a spot the job never set - the safe one of a hunt - goes to one found now, kept for the job.)
  if not to then to = flee_spot(rec); job.safe = job.safe or to end
  local d = job.detour
  if d and util.distance(d.to, to) > 2 then d, job.detour = nil, nil end
  if d then
    if util.distance(rec.entity.position, d.via) < 4 then
      job.detour, job.current = nil, nil
      engineer.halt(rec)
      return false
    end
    local ok, why = walk_raw(rec, job, d.via, check, dashing, 3, loose)
    if ok then job.detour = nil; return false end
    if not why then return false end
    job.detour = nil
    return false, why
  end
  local ok, why, blocker = walk_raw(rec, job, to, check, dashing, radius, loose)
  if why and (job.detours or 0) < DETOURS then
    local via = detour_via(rec, job, to, dashing)
    if via then
      job.detours = (job.detours or 0) + 1
      job.detour = {via = via, to = {x = to.x, y = to.y}}
      job.current = nil
      return false
    end
  end
  -- A nest or worm in the way that is not part of the job: the job takes it first (when the estimate allows), from the outside in,
  -- instead of refusing and leaving the owner to clear the blocker, whose own way is blocked by this one.
  if why and blocker and M.adopt and M.adopt(rec, job, blocker) then return false end
  if why and blocker and job.blocker_why then why = why .. " - and it can't be taken first: " .. words.say(job.blocker_why) end
  return ok, why
end
-- (The plain walk under it.)
function walk_raw(rec, job, to, check, dashing, radius, loose)
  local sub = job.current
  if not sub or util.distance(sub.target, to) > 2 then sub = {target = {x = to.x, y = to.y}, radius = radius or 2, loose = loose, urgent = job.urgent}; job.current = sub end
  if jobs.kinds.walk.tick(rec, sub) then job.current = nil; engineer.halt(rec); return true end
  local path = sub.walk and sub.walk.path
  if check and path and sub.checked ~= path then
    sub.checked = path
    local why, blocker = path_threat(rec, job, path, dashing)
    if why then job.current = nil; engineer.halt(rec); return false, why, blocker end
  end
  return false
end
local function ground(e, p)
  return e.surface.find_non_colliding_position("character", p, 12, 0.5) or p
end
local away = geometry.toward
-- A spot to flee to when the job has none (a hunt of loose units has no nest group to take a side of): knowledge/refuge's.
function flee_spot(rec)
  return ground(rec.entity, flight.back(rec.entity, nil, locate.home_or_spawn(rec)))
end
-- Where a turret put down in a fight goes, near `ideal`: free, buildable (not a farm's ground, not frozen), not burning and on no
-- body. Where the spot itself is in a cloud a dying unit left or on burning ground (the turret would stand in it the whole fight),
-- the nearest ground outside it: a few tiles to each side. nil: none. `facing`: as util.off_bodies'.
local function turret_spot(e, name, ideal, facing)
  for _, o in ipairs({{0, 0}, {5, 0}, {-5, 0}, {0, 5}, {0, -5}, {7, 7}, {-7, 7}, {7, -7}, {-7, -7}}) do
    local p = e.surface.find_non_colliding_position(name, {x = ideal.x + o[1], y = ideal.y + o[2]}, 4, 0.5, true)
    local at = p and fight_turret.fits(e, name, p, facing)
    if at then return at end
  end
end
-- (Whose ground isn't asked: the clear picks these turrets up again, and seconds matter in a fight.)
local TAKEN = "a mod on this map removes the turrets as soon as I put them down there"
local function place(rec, job, plan)
  local e = rec.entity
  local at, toward = job.at, job.first
  local ux, uy = toward.x - at.x, toward.y - at.y
  local len = math.max(math.sqrt(ux * ux + uy * uy), 0.1)
  ux, uy = ux / len, uy / len
  local before = job.turrets or {} -- (still its own: a reaction's, or some it couldn't pick up)
  job.turrets = {}
  -- (Two rows, no wider than six: the ends of a wider front come into the side worms' reach. More than twelve: more rows.)
  local per_row = math.min(math.ceil(plan.n / 2), 6)
  for i = 0, plan.n - 1 do
    if e.get_item_count(plan.turret) == 0 then break end
    local gap = plan.gap or 2.2
    local side, row = (i % per_row - (per_row - 1) / 2) * gap, math.floor(i / per_row) * -gap
    local ideal = {x = at.x - uy * side + ux * row, y = at.y + ux * side + uy * row}
    local function facing(p) return util.facing(prototypes.entity[plan.proto], toward.x - p.x, toward.y - p.y) end
    local spot = turret_spot(e, plan.proto, ideal, facing)
    if spot then
      -- (Facing what it is to shoot: a turret with a narrow arc can't turn round.)
      -- (The nearest of the 4, 8 or 16 directions the turret's prototype can face: a mod's diagonal turrets.)
      local t, why = fight_turret.put(rec, {item = plan.turret, name = plan.proto, at = spot, direction = facing(spot), ammo = plan.ammo,
        each = plan.each, told = job})
      -- (Another mod took it: no other spot is tried for that.)
      if why == "taken" then job.taken = true break end
      if t then
        job.turrets[#job.turrets + 1] = t
        job.placed = job.placed + 1
        post(job, t, plan.turret)
      end
    end
  end
  local made = #job.turrets
  for _, t in ipairs(before) do if t.valid then job.turrets[#job.turrets + 1] = t end end
  return made
end
local function standing(job)
  local out = {}
  for _, t in ipairs(job.turrets or {}) do if t.valid then out[#out + 1] = t end end
  job.lost = job.lost + #(job.turrets or {}) - #out
  job.turrets = out
  return out
end
local function next_stage(job, stage) job.stage, job.current = stage, nil end
-- A blocker that is already on the job's list: its group is taken next, when it isn't the one being fought. True when moved.
local function move_up(rec, job, t)
  for _, m in ipairs(alive(job.group or {})) do if m == t then return false end end
  for i, g in ipairs(job.groups) do
    for _, m in ipairs(alive(g)) do
      if m == t then
        table.insert(job.groups, 1, table.remove(job.groups, i))
        job.current, job.detour = nil, nil
        engineer.halt(rec)
        next_stage(job, "pick")
        return true
      end
    end
  end
  return false
end
-- A fallen turret of the job's that stands again is loaded, counted and taken back like the rest: on the engineer's build
-- list, where its top-ups look, and on the job's.
local function retake(rec, job)
  if game.tick % 30 ~= 0 then return end
  local e = rec.entity
  for _, p in ipairs(job.posts or {}) do
    if not p.t.valid then
      for _, t in ipairs(e.surface.find_entities_filtered{position = {x = p.x, y = p.y}, force = e.force}) do
        local listed = false
        for _, o in ipairs(job.turrets) do listed = listed or o == t end
        if not listed and t.position.x == p.x and t.position.y == p.y and build_site.had_from(t.prototype, p.item) then
          -- (One was destroyed and this is another: the fallen one off the list, counted as lost, and one more put down.)
          standing(job)
          job.placed = job.placed + 1
          job.turrets[#job.turrets + 1] = t
          if p.support and job.siege and job.siege.support then job.siege.support[#job.siege.support + 1] = t end
          built.add(rec, t)
          p.t = t
          break
        end
      end
    end
  end
end
-- Biters come, or acid burns under it: strafe like the evade reaction does (defense.kite), but never deeper into a nest's or
-- worm's reach. Returns the direction, or nil to go on with what it was doing.
local function dodge(rec, job)
  local e = rec.entity
  local units = {}
  for _, u in ipairs(defense.hostile_near(e, 14)) do if enemies.moves(u.type) then units[#units + 1] = u end end
  local fires = H.hazards(e, job.pool_reach)
  if #units == 0 and H.burning(fires, e.position) == 0 then return nil end
  rec.defense = rec.defense or {}
  local direction
  if #units > 0 then direction = defense.kite(rec, units)
  elseif job.safe then direction = H.step_toward(e, job.safe.x - e.position.x, job.safe.y - e.position.y, fires) end
  if not direction then return nil end
  local a = direction / 16 * 2 * math.pi
  local ahead = {x = e.position.x + math.sin(a) * 6, y = e.position.y - math.cos(a) * 6}
  for _, t in ipairs(targets(e, e.position, 60)) do
    local d = util.distance(ahead, t.position)
    if d < how_near.reach(t) and d < util.distance(e.position, t.position) then return nil end
  end
  return direction
end
local function move(rec, job)
  if game.tick % 5 == 0 then job.dodge = dodge(rec, job) end
  if job.dodge then
    job.current, job.walked_off = nil, nil
    motion.step(rec, job.dodge)
    job.dodged = (job.dodged or 0) + 1
    return true
  end
end
-- The stages of a clear that are its fight: a hit there is part of the plan, and the stage sees to its health itself. In any other a
-- bite has it react like any engineer, and the clear goes on after. (An enemy only in reach doesn't: near a nest its units are in reach
-- on the way in by plan, and a reaction would put down the turrets the plan counts on. The reflex shoots them. `muster` and
-- `siege_muster`, the walk to the safe spot, count too: after a retreat from there an assault went in on a roused nest and lost its turrets.)
local CLEAR_FIGHT = {guard = true, muster = true, approach = true, wait = true, reload = true, advance = true, fight = true, flee = true, hunt = true,
  siege_muster = true, siege_approach = true, siege_fire = true, atomic_go = true, atomic_fire = true, atomic_flee = true}

-- Where the clear `job` stands in its fight, asked by whoever wants the engineer (job/jobs_break): "watching" (spidertrons sent
-- ahead), "over" (only its turrets are left to fetch), "fighting" (one of those stages, or in a vehicle's seat; going back for turrets
-- under a worm of the group is as much the plan as the way in was) or "between".
local function fighting(rec, job)
  if job.fleet then return "watching" end
  if job.over then return "over" end
  if rec.entity.vehicle or CLEAR_FIGHT[job.stage] then return "fighting" end
  if job.stage == "recover" then
    local at = job.stand or rec.entity.position
    for _, t in ipairs(job.group or {}) do
      if t.valid and enemies.is_gun(t.type) and util.distance(t.position, at) <= enemies.reach(t, 2) then return "fighting" end
    end
  end
  return "between"
end
local stages = {}

return {fetch_stand = fetch_stand, unshut = unshut, post = post, retake = retake, announce = announce, fighting = fighting, fall_back = fall_back, TAKEN = TAKEN, count_dead = count_dead, fleets = fleets, HUNT_RADIUS = HUNT_RADIUS, flee_spot = flee_spot, HUNT_TICKS = HUNT_TICKS, away = away, failed = failed, finish = finish, ground = ground, hunt_job = hunt_job, loose = loose, move = move, move_up = move_up, next_stage = next_stage, pick_up = pick_up, place = place, settle = settle, stages = stages, standing = standing, stock = stock, tally = tally, turret_spot = turret_spot, walk = walk}
