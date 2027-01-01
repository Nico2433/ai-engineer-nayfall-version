-- Job part, walking: path requests, stuck handling, approach() and the safety check for walk targets.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local walkable = require("scripts.core.walkable")
local danger = require("scripts.knowledge.danger")
local deaths = require("scripts.crew.deaths")
local enemies = require("scripts.core.enemies")
local shut_in = require("scripts.job.shut_in")
local gui = require("scripts.ui.gui")
local locate = require("scripts.core.where")
local how_near = require("scripts.knowledge.calm")
local words = require("scripts.words.init")
local flight = require("scripts.knowledge.refuge")
local calm_round = require("scripts.knowledge.calm_round")
local arms = require("scripts.knowledge.arms")
local engineer = require("scripts.crew.engineer")
local motion = require("scripts.crew.motion")

local P = {}
local on_point -- (below: step_walk is above it)

local STUCK_TICKS = 120   -- no movement for this long counts as stuck

local REPATHS = 2         -- path requests before giving up / teleporting
local DETOURS = 4         -- points to go round worms by, a walk
local LOOK_AGAIN = 24     -- tiles walked before the way is looked at again
-- Jobs that weigh enemies on their way by their own rules: no way round is added to their walks.
local OWN_WAY = {clear = true, drive = true, evade = true}

local DRIVEN = 2 -- times one errand of the mod's own is driven off on its way before it leaves the spot for now
local SAME = 25 -- tiles: a place to turn back to this near the end of the way is that same place

-- The defence jobs its own clocks start: its own work. The others of `defense` (arm, arty, fortify) are asked for.
local OWN_CLOCK = {kit = true, repair = true, upkeep = true}
-- The defence jobs that judge their own way, or are the getting away: the one trip for rounds, the shelter, a sally.
local OWN_JUDGE = {rounds = true, shelter = true, sally = true}

-- By whom a walk is judged on its way (knowledge/calm.turns): "trip" to a corpse, "work" of the mod's own, else "order". Nil: by the job itself
-- (OWN_WAY, OWN_JUDGE; a reload list's insert into a turret that has something to fight now, knowledge/calm.fought), or it is getting away already.
-- (Asked at every step of the walk, answered once a second: it reads the enemies round the turret.)
local function for_fight(rec, top, job)
  if not ((top.reload or top.under_attack) and job.kind == "insert" and job.target and job.target.valid) then return false end
  if not job.fought or game.tick - job.fought.tick >= 60 then
    local units, gun = how_near.fought(rec.entity, job.target)
    job.fought = {tick = game.tick, is = #units > 0 or gun ~= nil}
  end
  -- (What is left of it, the fight over, is a walk under way: turned back only as one, never refused where it stands.)
  if job.fought.is and job.walk then job.walk.judged = true end
  return job.fought.is
end
local function asker(rec, job)
  local top = rec.job or job
  if OWN_WAY[top.kind] or OWN_JUDGE[top.defense] or for_fight(rec, top, job) or job.fleeing or job.turned then return nil end
  if job.kind == "recover" then return "trip" end
  return (top.auto or top.block or OWN_CLOCK[top.defense]) and "work" or "order"
end

---------------------------------------------------------------------------
-- Its own robots: a careful player lets the personal construction robots dock before going far, or they chase it and run dry.

local ROBOT_WAIT = 15 * 60 -- longest it waits for them
local ROBOT_LOOK = 30 -- ticks between looks meanwhile: in a base's network each lists all its roboports and robots

-- The personal roboport's construction radius and whether ITS robots are out, or nil without a personal roboport. Its cell stands alone in its
-- network, or joins a base roboport network when near one: then the network's totals include the base's robots, so only deployed robots that
-- belong to its own cell count.
local function personal_robots(e)
  local ok, network = pcall(function() return e.logistic_network end)
  if not (ok and network and network.valid) then return nil end
  local cell
  for _, c in ipairs(network.cells) do
    if c.mobile and c.owner == e then cell = c break end
  end
  if not cell then return nil end
  if #network.cells <= 1 then return cell.construction_radius, network.all_construction_robots > network.available_construction_robots end
  for _, robot in ipairs(network.construction_robots) do
    if robot.valid and robot.logistic_cell == cell then return cell.construction_radius, true end
  end
  return cell.construction_radius, false
end

-- True while it should hold still: a move to `dest` (nil: unknown, counts as far) beyond the construction radius, with its robots out, for up to
-- ROBOT_WAIT. `holder` (a job) keeps the clock and says why in `describe`. The one rule for walks, vehicles and rocket trips.
local function wait_for_robots(rec, holder, dest)
  local e = rec.entity
  if holder.robots_since and game.tick < (holder.robots_look or 0) then return true end
  local radius, out = personal_robots(e)
  if not radius or (dest and util.distance(e.position, dest) <= radius) then return false end
  if out and game.tick - (holder.robots_since or game.tick) < ROBOT_WAIT then
    if not holder.robots_since then
      holder.robots_since, holder.describe_was = game.tick, holder.describe
      holder.describe = "waiting for my robots to come back"
    end
    holder.robots_look = game.tick + ROBOT_LOOK
    motion.step(rec, nil)
    return true
  end
  if holder.describe_was then holder.describe, holder.describe_was = holder.describe_was, nil end
  return false
end

---------------------------------------------------------------------------
-- Walking

-- What is walked of `walk`'s path from `from`: up to where it comes within reach of the target, which is where it would
-- stand (a furnace inside a gun's range may be fed from outside it). A leg round something is walked to its end. `first`: from that point
-- of the path, not the one it is walking to.
local function walked(from, walk, first)
  local points, last, target = {from}, from, walk.goal or walk.target
  for i = first or walk.index or 1, #walk.path do
    local p = walk.path[i].position
    if not walk.by and util.distance(p, target) <= walk.radius then
      local d = util.distance(last, target)
      local k = d > walk.radius and walk.radius / d or 1
      points[#points + 1] = {x = target.x + (last.x - target.x) * k, y = target.y + (last.y - target.y) * k}
      return points
    end
    points[#points + 1], last = p, p
  end
  return points
end

-- MOVEMENT's no. `code`: "gun" (another force's gun reaches the place or the way there), "danger" (too dangerous to be sent or
-- to build there) or "way" (no getting there on foot). `at`: the place refused. `by`: what is in the way, when one thing
-- is: {x, y, name, owner (a player's name, or nil)}. `words`: what the player and the model read; a gun's are made from its
-- facts, the other two's still come whole from who judged (calm, danger, shut_in).
local function no(code, words, where, by)
  return {code = code, words = words, at = {x = where.x, y = where.y}, by = by}
end

local function gun_words(said)
  local by, at = said.by, util.pos(said.by)
  return (by.owner and (by.owner .. "'s ") or "Enemy ") .. by.name .. " at (" .. at.x .. ", " .. at.y .. ") reaches " ..
    (said.reaches == "place" and "that place" or "the way there")
end

local function refuse(said)
  util.fail(said.words, said)
end

-- A way that still goes under another force's fixed gun (core/enemies.gun_over), once no way round is left, isn't walked: the
-- job ends here, saying whose gun and where (who asked waits for it to be gone, by the no's `by`), and `rec.guns_left` the spot, which autopilot leaves out while the gun stands.
local function refuse_guns(rec, walk)
  local e = rec.entity
  local gun, where = enemies.gun_over(e.surface, e.force, walked(e.position, walk))
  if not gun then return end
  if walk.by then where = "way" end
  local owner = gun.force.players[1]
  local said = no("gun", nil, walk.target, {x = gun.position.x, y = gun.position.y, name = gun.name, owner = owner and owner.name or nil})
  said.reaches = where
  said.words = gun_words(said)
  local key = walk.target.x .. "," .. walk.target.y
  local from = where == "way" and {x = e.position.x, y = e.position.y} or nil
  rec.guns_left = rec.guns_left or {}
  if not rec.guns_left[key] and rec.job and rec.job.auto then
    gui.note(rec.id, said.words .. ": I leave (" .. util.pos(walk.target).x .. ", " .. util.pos(walk.target).y .. ") out while it stands.")
  end
  rec.guns_left[key] = {x = gun.position.x, y = gun.position.y, from = from}
  refuse(said)
end

-- Where a path is asked from. (Pressed against water its box reaches over the shore, and the pathfinder answers "no path" to
-- everything asked from there, reachable or not: then from the nearest spot beside it that is free.)
local function path_start(e)
  local box, p = prototypes.entity.character.collision_box, e.position
  for _, x in ipairs({p.x + box.left_top.x, p.x + box.right_bottom.x}) do
    for _, y in ipairs({p.y + box.left_top.y, p.y + box.right_bottom.y}) do
      local tile = e.surface.get_tile(x, y)
      if tile.valid and tile.collides_with("player") then -- (not valid: ground the game has yet to make)
        return e.surface.find_non_colliding_position("character", p, 2, 0.1) or p
      end
    end
  end
  return p
end

local function walk_path(rec, walk)
  local e = rec.entity
  local proto = prototypes.entity.character
  -- Armor that gives flight (a mech armor, with charge in its grid): a script character in it walks over water, cliffs and buildings
  -- (tested: across a lake, where it stops at the shore without), so the route is planned with the flying collision mask.
  local mask, flying = proto.collision_mask, false
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  -- (Not again once a walk got stuck on such a path: it didn't carry it over what it planned over, a cliff line, and the ground path is the
  -- one that can be followed.)
  if armor and armor.valid_for_read and not walk.ground_only then
    local ok, flies = pcall(function() return armor.prototype.provides_flight end)
    if ok and flies and armor.grid and armor.grid.available_in_batteries > 0 and proto.flying_collision_mask then
      mask, flying = proto.flying_collision_mask, true
    end
  end
  motion.ask(rec, walk, {bounding_box = proto.collision_box, collision_mask = mask, start = flying and e.position or path_start(e),
    goal = walk.by or walk.goal or walk.target, radius = walk.by and 3 or math.max(walk.radius - 0.5, 0.5), entity_to_ignore = e})
end

-- The walk of `job` waiting for path `id`, at whatever depth: the walking job may be a steps job's current step, what a
-- give or insert makes first (`making`), what it mines (`gather`), a drill's chest that is fetched (`chest_fetch`), or a job driving inside another (clear). A missed one
-- is never asked again: the engineer stood still for good.
local function walk_waiting(job, id)
  if type(job) ~= "table" then return nil end
  if job.walk and job.walk.request == id then return job.walk end
  return walk_waiting(job.current, id) or walk_waiting(job.making, id) or walk_waiting(job.gather, id)
    or walk_waiting(job.obtain, id)
    or walk_waiting(job.chest_fetch, id)
end

function M.path_finished(event)
  local rec = motion.answered(event.id)
  local walk = rec and walk_waiting(rec.job, event.id)
  if not walk then return end
  walk.request = nil
  if event.path then
    walk.path, walk.index, walk.looked = event.path, 1, nil
    return
  elseif event.try_again_later then
    walk.retry_at = game.tick + 30
    return
  end
  -- (No way to the point round a worm: straight for the target, then, as before there was one.)
  if walk.by then
    walk.by, walk.detours = nil, DETOURS
    return
  end
  -- (No way at all: the engineer may be closed in, step_walk looks.)
  walk.blocked = true
  if walk.strict then
    -- walk_to: the pathfinder's definite "no path" fails at once (a straight leg only walked into the lava
    -- or water until stuck, then asked again). Never a teleport onto another island: teleport-when-stuck is
    -- for getting stuck on a route that exists. (Reachable routes of 200-900 tiles on Nauvis all got paths
    -- in 1-74 ticks, so a long trip isn't refused for its length.)
    walk.no_path = true
  else
    -- No path found: head straight there; stuck handling decides what happens next.
    walk.path, walk.index = {{position = walk.target}}, 1
  end
end

-- By script: a player who is stuck has no such way out. Only with the owner's setting on.
local function unstick(rec, walk)
  local e = rec.entity
  if settings.global["ai-engineer-teleport-when-stuck"].value then
    local spot = walkable.spot(e.surface, e.force, walk.target, walk.target, walk.radius + 4)
    if spot then
      -- (The job that asked for the walk says so in its result, whatever it was for: jobs.lua `finish`.)
      rec.job.teleported = (rec.job.teleported or 0) + math.floor(util.distance(e.position, spot))
      e.teleport(spot)
      motion.step(rec, nil)
      return "arrived"
    end
  end
  return "Stuck: couldn't walk to " .. serpent.line(util.pos(walk.target)) .. (walk.shut and (": " .. walk.shut) or "")
end

-- Advances a walk; returns "arrived", a failure reason, or nil while still walking.
local function step_walk(rec, walk, job)
  local e = rec.entity
  -- (Getting out first: what was taken down goes back before the walk goes on, or counts as arrived.)
  if rec.escape then
    if not shut_in.tick(rec) then walk.path, walk.no_path, walk.blocked, walk.stuck = nil, nil, nil, nil end
    return nil
  end
  -- (A walk that was stuck and is still looking whether it is shut in: no step meanwhile.)
  if walk.looking then
    local why = shut_in.start(rec)
    if why == "looking" then return nil end
    walk.looking = nil
    if why == true then
      walk.escaped, walk.repaths = true, 0
      return nil
    end
    walk.shut = why or shut_in.crowd(rec)
    return unstick(rec, walk)
  end
  if util.distance(e.position, walk.target) <= walk.radius or walk.goal and util.distance(e.position, walk.goal) <= walk.radius then
    motion.step(rec, nil)
    return "arrived"
  end
  -- walk_to looks at once. A build walk first goes on as it can, straight at it, often near enough: it looks when
  -- that has failed (below).
  if walk.blocked and walk.strict and not walk.escaped then
    walk.blocked = nil
    local why = shut_in.start(rec)
    if why == "looking" then
      walk.blocked = true
      return nil
    elseif why == true then
      walk.escaped = true
      return nil
    elseif why then
      motion.step(rec, nil)
      local t = util.pos(walk.target)
      return "No path to (" .. t.x .. "," .. t.y .. ") from here: " .. why
    end
  end
  if walk.no_path then
    motion.step(rec, nil)
    local why = shut_in.crowd(rec)
    -- (A named place: free ground round it will do, core/where.beside.)
    if not why and walk.named then
      local spot, tried = locate.beside(e.surface, "character", walk.target, e.position, walk.tried or 0)
      if spot then
        walk.goal, walk.tried, walk.no_path, walk.blocked = spot, tried, nil, nil
        return nil
      end
    end
    local t = util.pos(walk.target)
    local thing = not why and on_point(e.surface, walk.target)[1]
    return "No path to (" .. t.x .. "," .. t.y .. ") from here" .. (why and (": " .. why) or thing and
      (" (the point itself is taken by the " .. thing.name .. " there, and there is no way on foot to the ground beside it)")
      or " (no way there on foot: water, lava, cliffs or buildings in between)")
  end
  if not walk.path then
    motion.step(rec, nil)
    if not walk.request and game.tick >= (walk.retry_at or 0) and not (job and not job.urgent and wait_for_robots(rec, job, walk.target)) then walk_path(rec, walk) end
    return nil
  end
  if walk.by and util.distance(e.position, walk.by) <= 4 then
    walk.by, walk.path = nil, nil -- (round it: on to the target)
    return nil
  end
  -- (Looked at again as it goes: what it couldn't see from further off has been charted meanwhile.)
  if not walk.looked or walk.looked_at and util.distance(e.position, walk.looked_at) > LOOK_AGAIN then
    local anew = not walk.looked
    walk.looked, walk.looked_at = true, {x = e.position.x, y = e.position.y}
    local own = rec.job and OWN_WAY[rec.job.kind]
    if (walk.detours or 0) < DETOURS and not own then
      local rest = walk.path
      if (walk.index or 1) > 1 then
        rest = {}
        for i = walk.index, #walk.path do rest[#rest + 1] = walk.path[i] end
      end
      -- (The first look shares its reading with the walker's judgement; later ones read what stands now.)
      local about = anew and calm_round.of(how_near.guns_along(e, walk, function(from) return walked(e.position, walk, from) end).list) or nil
      local by = calm_round.way_round(e.surface, e.force, rest, e.position, walk.by or walk.goal or walk.target, about)
      if by then
        walk.by, walk.path, walk.detours = e.surface.find_non_colliding_position("character", by, 8, 0.5) or by, nil, (walk.detours or 0) + 1
        return nil
      end
    end
    if not own then refuse_guns(rec, walk) end
  end
  walk.index = motion.along(rec, walk.path, walk.index, 0.6, walk.goal or walk.target)
  local waypoint = walk.path[walk.index]
  walk.checked = walk.checked or game.tick
  if game.tick - walk.checked >= 30 then
    walk.checked = game.tick
    -- Stuck is no progress toward the waypoint, not only no movement: a character pressed against a wall slides along it, back and forth,
    -- moving more than 0.15 each check and never arriving (a live-test run stood 532000 ticks beside a ruin that way).
    local goal = waypoint and waypoint.position or walk.goal or walk.target
    local d = util.distance(e.position, goal)
    if walk.best_index ~= walk.index or not walk.best_d or d < walk.best_d - 0.3 then
      walk.best_index, walk.best_d, walk.best_tick = walk.index, d, game.tick
    end
    if (walk.last and util.distance(walk.last, e.position) < 0.15) or game.tick - walk.best_tick >= STUCK_TICKS then
      walk.stuck = (walk.stuck or 0) + 30
    else
      walk.stuck = 0
    end
    walk.last = {x = e.position.x, y = e.position.y}
    -- Sooner with enemies about: standing against a cliff while they come is what killed it.
    local limit = STUCK_TICKS
    if walk.stuck > 0 and how_near.at(e, "stuck", enemies.ROAMING_TYPES) then
      limit = STUCK_TICKS / 4
    end
    if walk.stuck >= limit then
      walk.ground_only = true
      walk.stuck, walk.repaths, walk.best_d = 0, (walk.repaths or 0) + 1, nil
      if walk.repaths > REPATHS then
        -- (Stuck, and the pathfinder had said no: closed in by what was built?)
        local why = walk.blocked and not walk.escaped and shut_in.start(rec)
        if why == "looking" then
          walk.looking = true
          return nil
        end
        if why == true then
          walk.escaped, walk.repaths = true, 0
          return nil
        end
        walk.shut = why or (walk.blocked and shut_in.crowd(rec)) or nil
        return unstick(rec, walk)
      end
      walk.path = nil
    end
  end
  return nil
end

-- Turning back, whoever judged it: from now the walk is to `spot` (the spot knowledge/refuge or calm gives), and the job ends there with `why`.
local function turn_back(job, spot, why)
  job.turned, job.walk = {x = spot.x, y = spot.y, why = why}, nil
end

-- Walk until within `radius` of `position`; true once there. Failures end the job.
-- `strict` (walk_to): fail when the pathfinder finds no path, instead of walking straight at it.
local function approach(rec, job, position, radius, strict)
  -- (Every walk is judged on its way: what comes into it turns it back, and it ends where it got back to; a trip the mod started by
  -- itself turns back sooner. Once the path is known and has been looked at for a way round worms and turrets: they are judged along it,
  -- and a leg round one has the target behind it. The first look comes before it has gone anywhere: then it isn't begun.)
  local who, on = asker(rec, job), job.walk
  if who and on and on.path and on.looked and on.target.x == position.x and on.target.y == position.y then
    local trip, first = who == "trip", not on.judged
    on.judged = true
    -- (Work driven off on its way, a flight having taken the body, sets out again once: a second time it leaves the spot to rest.
    -- Kept by the job: a flight drops the walk.)
    local last, ended = job.on_way, rec.last_end
    if who == "work" and last and last.x == position.x and last.y == position.y and ended and ended.kind == "evade" and ended.tick > last.tick then
      job.driven = (job.driven or 0) + 1
    end
    job.on_way = {x = position.x, y = position.y, tick = game.tick}
    if (job.driven or 0) >= DRIVEN then
      local stands = how_near.stays(how_near.may(rec.entity, position, "work").v)
      how_near.rest(rec, position, stands)
      motion.step(rec, nil)
      refuse(no("danger", words.say({code = "driven_off", n = DRIVEN}), position, stands and stands[1]))
    end
    local spot, why, gun = how_near.turns(rec.entity, position, who, trip, trip and job.quiet, function(from)
      local points = walked(rec.entity.position, on, from)
      if on.by then points[#points + 1] = position end
      return points
    end, first, on)
    -- (Turning to where it goes anyway is no turning: on its way to its own turrets it goes on.)
    if why and not first and not trip then
      spot = spot or flight.back(rec.entity, job.set_out or on.from)
      if util.distance(spot, position) <= SAME then why = nil end
    end
    if why and first and not trip then
      if who == "work" then how_near.rest(rec, position, why.stays) end
      motion.step(rec, nil)
      refuse(no("danger", words.say(why), position, why.stays and why.stays[1]))
    end
    if why then
      spot = spot or flight.back(rec.entity, job.set_out or on.from)
      -- (Left from where it is turned to: there it stands when the job is over.)
      if who == "work" then how_near.rest(rec, position, why.stays, spot) end
      turn_back(job, spot, why)
      job.turned.to = {x = position.x, y = position.y}
      job.turned.gun = gun
      job.turned.turrets = arms.defenders(rec.entity.surface, rec.entity.force, job.turned, 12, 1)[1] ~= nil or nil
    end
  end
  if job.turned then
    position, radius, strict = job.turned, 3, false
    engineer.running(rec, job, job.turned.turrets and job.turned or nil)
  end
  local walk = job.walk
  if not walk or walk.target.x ~= position.x or walk.target.y ~= position.y or walk.radius ~= radius then
    walk = {target = {x = position.x, y = position.y}, radius = radius, strict = strict or nil, named = not job.turned and job.named or nil,
      from = {x = rec.entity.position.x, y = rec.entity.position.y}}
    job.walk = walk
  end
  local result = step_walk(rec, walk, job)
  if result == "arrived" then
    -- (Said here: a reason handed to `fail` is kept as the job's `no`, which is for why it couldn't walk.)
    if job.turned then
      local stays = job.turned.why.stays
      if job.turned.to then refuse(no("danger", words.say(job.turned.why), job.turned.to, stays and stays[1])) end
      util.fail(words.say(job.turned.why))
    end
    if who == "work" then how_near.rested(rec, position, true) end
    return true
  end
  if result then refuse(no("way", result, position)) end
  return false
end

-- Refuse to send the engineer next to an enemy nest or worm: it would only get killed.
local CORPSE_NEAR = 8

-- A place the mod's own job goes to (knowledge/calm.may, work): refused where the way there, or `stay` seconds of work at it,
-- take too much of what it has, or a nest is by it.
local function check_spot(rec, position, stay, back)
  local may = how_near.may(rec.entity, position, "work", {stay = stay, back = back})
  if not may.go then
    local stands = how_near.stays(may.v)
    local said = no("danger", words.say({code = "too_dangerous", spot = serpent.line(util.pos(position)), because = how_near.sight(may.v)}), position,
      stands and stands[1])
    said.foe = may.v.nearest and may.v.nearest.name
    refuse(said)
  end
  local free, kept = how_near.rested(rec, position, may)
  if not free then
    local spot = serpent.line(util.pos(position))
    refuse(no("danger", words.say(kept and {code = "left_stands", spot = spot, by = serpent.line(util.pos(kept))} or {code = "left_rests", spot = spot}), position, kept))
  end
end

-- An order to go to `position` (knowledge/calm.may, an order): where it goes and the warning; raises when it is sure death. What the
-- player or the model asks for is one; what a job of the mod needs on the way isn't (check_spot).
local function check_safe(rec, position, short, stay, back)
  -- (Short of its own corpse is of no use: that order is refused, with what does go in for it.)
  local c = deaths.at(rec, position, CORPSE_NEAR, rec.entity.surface)
  local near = c and c.entity.surface == rec.entity.surface
  local may = how_near.may(rec.entity, position, "order", {short = short and not near, stay = stay, back = back})
  local spot, line = may.by, may.words
  if spot then
    local bare = how_near.outrun(rec.entity, position)
    return spot, bare and (line and (line .. ". " .. bare) or bare) or line
  end
  local said = no("danger", near and words.say({code = "at_own_corpse", because = line}) or line, position)
  said.foe = may.v and may.v.nearest and may.v.nearest.name
  refuse(said)
end

-- The solid things on `target`.
function on_point(surface, target)
  local out = {}
  for _, other in ipairs(surface.find_entities_filtered{position = target}) do
    if other.type ~= "character" and other.prototype.collision_mask.layers.player then out[#out + 1] = other end
  end
  return out
end

-- How close walk_to has to get: 1.5, or beside whatever solid thing covers the target. (No spot within a tile of a
-- 3x3 building's center is free, so the pathfinder said "no path" to every such building.)
local function walk_radius(surface, target)
  local radius = 1.5
  for _, other in ipairs(on_point(surface, target)) do
    if other.type ~= "cliff" then
      local box = other.bounding_box
      radius = math.max(radius, 1.5 + math.max(box.right_bottom.x - box.left_top.x, box.right_bottom.y - box.left_top.y) / 2)
    end
  end
  return radius
end

P.approach = approach
P.turn_back = turn_back

-- The no to building at `position` because a nest or worm holds the ground there (core/enemies) and would be on the engineer
-- there now (knowledge/danger), or nil.
function P.nest_on(e, position)
  local base = enemies.base_near(enemies.enemy_bases(e.surface, position, 64, e.force), position)
  if base and danger.assess(e.surface, position, e.force).base then
    local by = {x = base.position.x, y = base.position.y, name = base.name}
    return no("danger", words.say({code = "nest_too_close", name = by.name, x = math.floor(by.x), y = math.floor(by.y), spot = serpent.line(util.pos(position))}), position, by)
  end
end
P.wait_for_robots = wait_for_robots
P.check_safe, P.check_spot = check_safe, check_spot
P.walk_radius = walk_radius

return P
