-- Long-running engineer work (walking, mining, building, transfers), advanced every tick.
-- Each engineer runs at most one job; starting a new one replaces the old. When a job ends
-- the helper app is told through an event, so the AI never has to poll.
local util = require("scripts.util")
local engineer = require("scripts.engineer")
local triggers = require("scripts.triggers")
local gui = require("scripts.gui")
local danger = require("scripts.danger")
local sources = require("scripts.sources")
local goals = require("scripts.goals") -- (for the world's fuel; goals doesn't require jobs)
local reach = require("scripts.reach")
local site = require("scripts.site")
local compat = require("scripts.compat.loader")
local imports = require("scripts.imports") -- (imports doesn't require jobs)
local base_supply = require("scripts.base_supply")
local memory = require("scripts.memory")
local marks = require("scripts.marks")
local M = {}

local STUCK_TICKS = 120   -- no movement for this long counts as stuck
local REPATHS = 2         -- path requests before giving up / teleporting
local MINE_STALL_TICKS = 90 -- no mining progress for this long: try another target
local SMELTING = {smelting = true} -- (any of a recipe's categories: util.crafted_by)

---------------------------------------------------------------------------
-- Walking

local function request_path(rec, walk)
  local e = rec.entity
  local proto = prototypes.entity.character
  walk.path, walk.index = nil, 1
  -- Armor that gives flight (a mech armor, with charge in its grid): a script character in it walks over water, cliffs and buildings
  -- (tested: across a lake, where it stops at the shore without), so the route is planned with the flying collision mask.
  local mask = proto.collision_mask
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  -- (Not again once a walk got stuck on such a path: it didn't carry it over what it planned over, a cliff line, and the ground path is the
  -- one that can be followed.)
  if armor and armor.valid_for_read and not walk.ground_only then
    local ok, flies = pcall(function() return armor.prototype.provides_flight end)
    if ok and flies and armor.grid and armor.grid.available_in_batteries > 0 and proto.flying_collision_mask then mask = proto.flying_collision_mask end
  end
  walk.request = e.surface.request_path{bounding_box = proto.collision_box, collision_mask = mask,
    start = e.position, goal = walk.target, force = e.force, radius = math.max(walk.radius - 0.5, 0.5),
    entity_to_ignore = e, can_open_gates = true, pathfind_flags = {cache = false}}
  storage.path_requests[walk.request] = rec
end

function M.path_finished(event)
  local rec = storage.path_requests[event.id]
  storage.path_requests[event.id] = nil
  -- A steps job walks inside its current step (a give making its items first runs one), and give or insert
  -- inside the mining they do first.
  local active = rec and rec.job
  if not (active and active.direct and active.direct.started) then
    if active and active.making then active = active.making end
    active = active and (active.current or active)
    -- (A job driving inside another, `clear` in a car or tank, holds its walk one level further down.)
    while active and not active.walk and (active.gather or active.current) do active = active.gather or active.current end
  end
  local walk = active and active.walk
  if not (walk and walk.request == event.id) then return end
  walk.request = nil
  if event.path then
    walk.path, walk.index = event.path, 1
  elseif event.try_again_later then
    walk.retry_at = game.tick + 30
  elseif walk.strict then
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

local function unstick(rec, walk)
  local e = rec.entity
  if settings.global["ai-engineer-teleport-when-stuck"].value then
    local spot = e.surface.find_non_colliding_position("character", walk.target, walk.radius + 4, 0.5)
    if spot then
      e.teleport(spot)
      e.walking_state = {walking = false}
      return "arrived"
    end
  end
  return "Stuck: couldn't walk to " .. serpent.line(util.pos(walk.target))
end

-- Advances a walk; returns "arrived", a failure reason, or nil while still walking.
local function step_walk(rec, walk)
  local e = rec.entity
  if util.distance(e.position, walk.target) <= walk.radius then
    e.walking_state = {walking = false}
    return "arrived"
  end
  if walk.no_path then
    e.walking_state = {walking = false}
    local t = util.pos(walk.target)
    return "No path to (" .. t.x .. "," .. t.y .. ") from here (water/lava or cliffs in the way)"
  end
  if not walk.path then
    e.walking_state = {walking = false}
    if not walk.request and game.tick >= (walk.retry_at or 0) then request_path(rec, walk) end
    return nil
  end
  local waypoint = walk.path[walk.index]
  while waypoint and util.distance(e.position, waypoint.position) < 0.6 do
    walk.index = walk.index + 1
    waypoint = walk.path[walk.index]
  end
  e.walking_state = {walking = true, direction = util.direction_to(e.position, waypoint and waypoint.position or walk.target)}
  walk.checked = walk.checked or game.tick
  if game.tick - walk.checked >= 30 then
    walk.checked = game.tick
    -- Stuck is no progress toward the waypoint, not only no movement: a character pressed against a wall slides along it, back and forth,
    -- moving more than 0.15 each check and never arriving (a live-test run stood 532000 ticks beside a ruin that way).
    local goal = waypoint and waypoint.position or walk.target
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
    if walk.stuck > 0 and e.surface.count_entities_filtered{position = e.position, radius = 30, force = "enemy", type = {"unit", "spider-unit", "segmented-unit"}, limit = 1} > 0 then
      limit = STUCK_TICKS / 4
    end
    if walk.stuck >= limit then
      walk.ground_only = true
      walk.stuck, walk.repaths, walk.best_d = 0, (walk.repaths or 0) + 1, nil
      if walk.repaths > REPATHS then return unstick(rec, walk) end
      walk.path = nil
    end
  end
  return nil
end

-- Walk until within `radius` of `position`; true once there. Failures end the job.
-- `strict` (walk_to): fail when the pathfinder finds no path, instead of walking straight at it.
local function approach(rec, job, position, radius, strict)
  local walk = job.walk
  if not walk or walk.target.x ~= position.x or walk.target.y ~= position.y or walk.radius ~= radius then
    walk = {target = {x = position.x, y = position.y}, radius = radius, strict = strict or nil}
    job.walk = walk
  end
  local result = step_walk(rec, walk)
  if result == "arrived" then return true end
  if result then util.fail(result) end
  return false
end

---------------------------------------------------------------------------
-- Finding things to mine

-- Entity names that drop `item` when mined by hand (iron-ore -> iron ore patches, wood -> trees, gold-ore
-- -> Lignumis's stromatolites, ...): resources of the character's categories without a fluid, trees, rocks,
-- fish and plants (sources.lua). Read only.
local function sources_of(item)
  return sources.hand(item)
end

-- What a player would call it: "trees" gives wood, "rocks" gives stone. Without these the AI is told
-- trees can't be mined by hand, and believes it.
local ALIASES = {tree = "wood", trees = "wood", rock = "stone", rocks = "stone"}

-- Resolve a name the AI gave: an entity name (big-rock) or an item it wants (iron-ore, wood, stone).
function M.resolve(name)
  if type(name) == "string" then name = ALIASES[name:lower()] or name end
  if prototypes.item[name] then
    local names = sources_of(name)
    if #names > 0 then return {table.unpack(names)}, name end
  end
  if prototypes.entity[name] then return {name}, nil end
  util.fail("Nothing called '" .. tostring(name) .. "' can be mined by hand. Use the item you want or an entity name " ..
    "from observe's resources or nature." .. util.did_you_mean(name))
end

-- Nearest matching entity, searching outward; `skip` holds positions to avoid, and `bases` (from
-- util.enemy_bases) rules out anything too close to an enemy nest. With `home` (where the things go
-- afterwards, or where mining started), it's the shortest trip from `from` to it and on to `home`:
-- going for each next rock nearest the engineer drifted further from the base with every one.
-- With `want` ({item, count}), it's the least effort per useful item on that trip (sources.effort) instead,
-- looking wider while something farther could still be better, up to 128 tiles once anything was found.
function M.nearest(surface, names, from, skip, max_radius, bases, home, want)
  local limit = max_radius or sources.REACH
  local best, best_d = nil, math.huge
  for _, step in ipairs({16, 48, 128, limit}) do
    local radius = want and math.min(step, limit) or step
    local function consider(entity)
      local key = entity.position.x .. "," .. entity.position.y
      -- (A plant still growing would give nothing and be gone.)
      if not (skip and skip[key]) and not (bases and util.base_near(bases, entity.position)) and not sources.growing(entity) then
        local d = util.distance(from, entity.position) + (home and util.distance(entity.position, home) or 0)
        if want then d = sources.effort(entity, want.item, want.count, d) end
        if d < best_d then best, best_d = entity, d end
      end
    end
    for _, entity in ipairs(surface.find_entities_filtered{name = names, position = from, radius = radius}) do consider(entity) end
    if home then
      for _, entity in ipairs(surface.find_entities_filtered{name = names, position = home, radius = radius}) do consider(entity) end
    end
    if want and radius == limit then break end
    if best then
      if not want or radius >= 128 then break end
      -- Anything not seen yet lies outside both search circles. Only widen for
      -- names that could still beat the incumbent (don't rescan a dense ore patch).
      local remaining = {}
      for _, name in ipairs(names) do
        if sources.effort_floor({name}, want.item, want.count, home and 2 * radius or radius) < best_d then
          remaining[#remaining + 1] = name
        end
      end
      if #remaining == 0 then break end
      names = remaining
    end
  end
  if best then return best, util.distance(from, best.position) end
  return nil
end

-- The entity whose footprint covers `position`, else the nearest one within a tile.
-- In order: a non-hidden entity covering it, a hidden one covering it, the nearest non-hidden within a tile, the
-- nearest hidden one. (A mod's helper under a building, like the heater the Obsidiax compat pack puts under our
-- builds by lava, was taken for the burner inserter above it; Obsidiax's failed engineer's chest is hidden too,
-- and a take at its spot must not hit a container beside it.)
local function entity_at(surface, position, filter)
  local function ok(entity, hidden)
    return entity.valid and entity.type ~= "character" and entity.prototype.hidden == hidden and (not filter or filter(entity))
  end
  local exact = surface.find_entities_filtered{position = position}
  for _, hidden in ipairs({false, true}) do
    for _, entity in ipairs(exact) do
      if ok(entity, hidden) then return entity end
    end
  end
  local near = surface.find_entities_filtered{position = position, radius = 1.2}
  for _, hidden in ipairs({false, true}) do
    local best, best_d
    for _, entity in ipairs(near) do
      local d = util.distance(position, entity.position)
      if ok(entity, hidden) and (not best_d or d < best_d) then best, best_d = entity, d end
    end
    if best then return best end
  end
end

---------------------------------------------------------------------------
-- Job kinds. start(rec, args) validates and returns the job; tick(rec, job) returns a result
-- table when done (or raises util.fail), nil while working.

local kinds = {}

-- Refuse to send the engineer next to an enemy nest or worm: it would only get killed.
local CORPSE_NEAR = 8
local function check_safe(rec, position)
  -- Worms by their real range, spawners with their units out, roaming enemies (danger.lua); nests and worms by a flat distance blocked
  -- a corpse 38 tiles from a quiet spawner that the owner called safe.
  local a = danger.assess(rec.entity.surface, position)
  if a.level == "deadly" then
    local c = rec.corpse
    local near = c and c.entity and c.entity.valid and c.entity.surface == rec.entity.surface and util.distance(c.entity.position, position) <= CORPSE_NEAR
    util.fail(serpent.line(util.pos(position)) .. " is too dangerous for the engineer (" .. danger.describe(a) .. ")" ..
      (near and ". That's where your corpse is: recover_corpse goes in and out for it by itself (force true if the owner asked to try)" or ""))
  end
end

-- How close walk_to has to get: 1.5, or beside whatever solid thing covers the target. (No spot within a tile of a
-- 3x3 building's center is free, so the pathfinder said "no path" to every such building.)
local function walk_radius(surface, target)
  local radius = 1.5
  for _, other in ipairs(surface.find_entities_filtered{position = target}) do
    if other.type ~= "character" and other.type ~= "cliff" and other.prototype.collision_mask.layers.player then
      local box = other.bounding_box
      radius = math.max(radius, 1.5 + math.max(box.right_bottom.x - box.left_top.x, box.right_bottom.y - box.left_top.y) / 2)
    end
  end
  return radius
end

kinds.walk = {
  start = function(rec, args)
    local target = {x = args.x, y = args.y}
    check_safe(rec, target)
    return {target = target, radius = walk_radius(rec.entity.surface, target), describe = "walking to " .. serpent.line({args.x, args.y})}
  end,
  tick = function(rec, job)
    -- (`loose`, for a walk inside another job: no definite "no path" ends it, it heads straight and the stuck handling decides.)
    if approach(rec, job, job.target, job.radius or 1.5, not job.loose) then return {position = util.pos(rec.entity.position)} end
  end,
}

-- Walk to the engineer's corpse and take everything back (mining its own corpse, like a player). `force`:
-- the owner said to try even though it's dangerous. Turns back if the way gets deadly on the way.
-- `quiet`: the mod started it by itself after a respawn; its end is told without waking the AI.
-- The engineer's own corpse, once within reach: everything in it at once (mining a character corpse by script is one tick), then
-- M.corpse_grabbed (the best armor and guns put on). The walk to it, an evade reaction or a hit must not leave it standing beside it.
-- Returns the job's result, or nil when it isn't within reach (or there is none).
function M.grab_corpse(rec)
  local c, e = rec.corpse, rec.entity
  if not (c and c.entity and c.entity.valid and e and e.valid) or c.entity.surface ~= e.surface then return nil end
  if util.distance(e.position, c.entity.position) > e.reach_distance - 0.5 then return nil end
  local before = e.get_main_inventory().get_item_count()
  if not e.mine_entity(c.entity, true) then return nil end
  rec.corpse = nil
  if M.corpse_grabbed then pcall(M.corpse_grabbed, rec) end
  return {recovered = e.get_main_inventory().get_item_count() - before, inventory = util.contents(e.get_main_inventory()), grabbed_at_once = true}
end

kinds.recover = {
  start = function(rec, args)
    local c = rec.corpse
    if not (c and c.entity and c.entity.valid) then rec.corpse = nil; util.fail("There's no corpse of the engineer to recover") end
    if c.entity.surface ~= rec.entity.surface then util.fail("The corpse is on " .. c.entity.surface.name .. ", another surface") end
    if not args.force then
      local a = danger.assess_route(rec.entity.surface, rec.entity.position, c.entity.position)
      -- (Risky is allowed: it is a grab in and out, within reach. Only a deadly way, a current threat, is refused.)
      if a.level == "deadly" then
        util.fail("Not started: the way to the corpse at " .. serpent.line(util.pos(c.entity.position)) .. " is " ..
          danger.describe(a) .. ". Your owner decides: ask them, or, if they said to try anyway, get armed first " ..
          "(turrets, ammo, armor) and call recover_corpse with force true")
      end
    end
    return {target = util.pos(c.entity.position), force = args.force or nil, quiet = args.quiet or nil,
      describe = "recovering the engineer's corpse at " .. serpent.line(util.pos(c.entity.position))}
  end,
  tick = function(rec, job)
    local c = rec.corpse
    if not (c and c.entity and c.entity.valid) then rec.corpse = nil; util.fail("The corpse is gone") end
    local e = rec.entity
    if not job.force and game.tick % 60 == 0 then
      local a = danger.assess(e.surface, e.position)
      if a.level == "deadly" then util.fail("Turned back on the way to the corpse: " .. danger.describe(a)) end
    end
    -- (Within reach is enough: grabbed and away, not walked up to and stood beside while the enemies come.)
    local got = M.grab_corpse(rec)
    if got then return got end
    if not approach(rec, job, job.target, 2) then return nil end
    got = M.grab_corpse(rec)
    if got then return got end
    local before = e.get_main_inventory().get_item_count()
    e.mine_entity(c.entity, true)
    rec.corpse = nil
    return {recovered = e.get_main_inventory().get_item_count() - before, inventory = util.contents(e.get_main_inventory())}
  end,
}

kinds.follow = {
  start = function(rec)
    return {describe = "following you", owner = rec.owner}
  end,
  tick = function(rec, job)
    local player = job.owner > 0 and game.get_player(job.owner) or nil
    local character = player and player.connected and (player.character or player)
    if not (character and character.valid and character.surface == rec.entity.surface) then
      engineer.halt(rec)
      return nil
    end
    -- Re-target only when the owner has moved away from the current goal.
    local goal = job.walk and job.walk.target
    if not goal or util.distance(goal, character.position) > 4 then goal = character.position end
    approach(rec, job, goal, 3)
    return nil
  end,
}

-- Single-ingredient smelting recipes by ingredient ({{recipe, product}, ...} by recipe name), built once per
-- load from prototypes only, in sorted order (the same on every client; enabled is read from the force per call).
local smelting_by_input
local function smelting_recipes(item)
  if not smelting_by_input then
    smelting_by_input = {}
    local names = {}
    for name in pairs(prototypes.recipe) do names[#names + 1] = name end
    table.sort(names)
    for _, name in ipairs(names) do
      local r = prototypes.recipe[name]
      local p = r.main_product
      if p and util.crafted_by(r, SMELTING) and #r.ingredients == 1 then
        local input = r.ingredients[1].name
        smelting_by_input[input] = smelting_by_input[input] or {}
        table.insert(smelting_by_input[input], {name, p.name})
      end
    end
  end
  return smelting_by_input[item]
end

-- What `item` smelts into, when a furnace takes it (iron-ore -> iron-plate).
local function smelts_into(force, item)
  for _, r in ipairs(smelting_recipes(item) or {}) do
    local recipe = force.recipes[r[1]]
    if recipe and recipe.enabled then return r[2] end
  end
end

local BITER_RADIUS = 24 -- biters this close stop a mine job
local ROAMING = {"unit", "spider-unit", "segmented-unit"}

-- A finished hand-mine: counted per item in the autopilot's record (`rec.auto.hand_mined`, what a recurring raw demand is made of), from the job's
-- own result, not from what the inventory held before and after.
local function mined_result(rec, result)
  if result.item and (result.mined or 0) > 0 and rec.auto then
    rec.auto.hand_mined = rec.auto.hand_mined or {}
    rec.auto.hand_mined[result.item] = (rec.auto.hand_mined[result.item] or 0) + 1
  end
  return result
end

kinds.mine = {
  start = function(rec, args)
    local names, item = M.resolve(args.name)
    -- (Asked for by item name: only then does the result suggest smelting it. Gold stromatolites' first drop is a
    -- remnant smelted into peat, and a model after gold was told to make peat.)
    local named = item ~= nil
    -- An entity name (big-rock) counts what it drops, like an item: "mine big-rock 20" for 20 stone once
    -- walked off to mine 20 rocks (400 stone), each further away.
    local props = not item and prototypes.entity[names[1]].mineable_properties
    local drop = props and props.products and props.products[1]
    if drop and drop.type == "item" then item = drop.name end
    -- Sources near enemy nests are left alone (found once: the search covers sources.REACH tiles around
    -- the engineer and around home, so nests are looked for around both).
    local surface, here = rec.entity.surface, util.pos(rec.entity.position)
    local home = args.home or here
    local bases = util.enemy_bases(surface, here, sources.REACH + util.NEST_CLEARANCE)
    if util.distance(home, here) > 1 then
      for _, b in ipairs(util.enemy_bases(surface, home, sources.REACH + util.NEST_CLEARANCE)) do bases[#bases + 1] = b end
    end
    local job = {names = names, item = item, named = named, wanted = args.count or 10, mined = 0, skip = {},
      bases = bases, home = home, describe = "mining " .. args.name, arg = args.name}
    -- `targets`: done after mining that many entities, whatever they drop (a mine trigger: drops vary, and
    -- some, like Fulgora's vault, drop many things).
    if args.targets then job.targets, job.wanted = true, args.targets end
    job.start_count = item and rec.entity.get_item_count(item) or 0
    -- Sources giving the item only now and then (peat's wood) are mined only when no sure one is in reach.
    if item and #names > 1 then job.first, job.rest = sources.by_yield(item, names) end
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    -- (A target counts once gone: a mined one, or one taken by something else meanwhile, which the recheck
    -- after the job sees.)
    if job.direct and M.direct_tick(rec, job, job, job.start_count + job.wanted) then return nil end
    if job.targets and job.target and not job.target.valid then job.mined, job.target = job.mined + 1, nil end
    local progress = (not job.targets and job.item) and (e.get_item_count(job.item) - job.start_count) or job.mined
    local mined = math.max(0, progress - (job.from_mark or 0))
    if progress >= job.wanted then
      engineer.halt(rec)
      -- A small model mined 250 ore and waited for a furnace to smelt it from its inventory.
      local plate = job.named and job.item and smelts_into(e.force, job.item)
      return mined_result(rec, {mined = mined, collected_from_mark = job.from_mark, item = job.item, next = plate and ("It's in your inventory, which no furnace takes from. To get " ..
        plate .. ", insert the " .. job.item .. " into a fueled furnace, then take the " .. plate ..
        " out; or call give or insert with " .. plate .. " and a count, which does all of that") or nil})
    end
    -- Biters roaming close (not just nests): stop and go back before they kill the engineer, which
    -- once died hand-mining a rock far from base.
    if job.fleeing or game.tick % 30 == 0 then
      local biter = not job.fleeing and e.surface.find_entities_filtered{position = e.position, radius = BITER_RADIUS,
        force = "enemy", type = ROAMING, limit = 1}[1]
      if biter then
        job.fleeing, job.walk, job.target = util.pos(biter.position), nil, nil
        e.mining_state = {mining = false}
      end
      if job.fleeing then
        if not approach(rec, job, job.home, 3) then return nil end
        engineer.halt(rec)
        local function at(p) return string.format("{x = %d, y = %d}", math.floor(p.x + 0.5), math.floor(p.y + 0.5)) end
        local why = "biters came within " .. BITER_RADIUS .. " tiles at " .. at(job.fleeing) ..
          ", so the engineer went back to " .. at(job.home)
        if progress > 0 then return mined_result(rec, {mined = mined, collected_from_mark = job.from_mark, item = job.item, note = "Stopped early: " .. why}) end
        util.fail("Stopped mining: " .. why)
      end
    end
    local target = job.target
    if not (target and target.valid) then
      if job.target then job.mined = job.mined + 1 end
      -- Nests, and biters out roaming now, rule out what's near them.
      local danger = {table.unpack(job.bases)}
      for _, unit in ipairs(e.surface.find_entities_filtered{position = e.position, radius = 300, force = "enemy",
          type = ROAMING, limit = 50}) do
        danger[#danger + 1] = {name = unit.name, position = unit.position}
      end
      target = nil
      -- (Asked for by item with several kinds of source, rocks and patches: yield counts, not distance alone.)
      local want = job.named and not job.targets and #job.names > 1 and {item = job.item, count = job.wanted - progress} or nil
      if job.first then
        target = M.nearest(e.surface, job.first, e.position, job.skip, nil, danger, job.home, want)
        -- (None within reach: by-products only from now on, without these wide searches again.)
        if not target then job.first = nil end
      end
      target = target or M.nearest(e.surface, job.rest or job.names, e.position, job.skip, nil, danger, job.home, want)
      job.target, job.walk, job.stalled_since, job.mining_seen = target, nil, nil, nil
      -- Still "mining" the last target, the character can't select another (after a rock it never mines
      -- again): let go for a tick first.
      e.mining_state = {mining = false}
      job.released = game.tick
      if not target then
        engineer.halt(rec)
        -- (Planning remembers sources as present for a while: it looks again next time.)
        if job.item then sources.forget(e.surface, job.item) end
        if progress > 0 then return mined_result(rec, {mined = mined, collected_from_mark = job.from_mark, item = job.item, note = "nothing left nearby"}) end
        -- Only plants still growing: say when they're ready (the build order waits that long, M.finished).
        local soon, plant = sources.grown_in(e.surface, job.names, job.home)
        if soon then
          local s = math.ceil(soon / 60)
          util.fail(plant .. " near home still growing, ready in " .. s .. " s; call remind_me(seconds=" .. math.min(s + 5, 600) ..
            ") and mine it then")
        end
        -- An item this planet never gives (Lignumis's iron ore): who can bring it.
        local away = job.item and imports.away_text(e.force, e.surface, job.home, job.item, nil, job.count)
        if away then util.fail(away) end
        util.fail("None found within " .. sources.REACH .. " tiles" ..
          (#job.bases > 0 and (" that isn't within " .. util.NEST_CLEARANCE .. " tiles of an enemy nest") or ""))
      end
    end
    if not approach(rec, job, target.position, e.resource_reach_distance - 0.5) then return nil end
    if job.released == game.tick then return nil end
    if job.item and not e.can_insert({name = job.item}) then
      engineer.halt(rec)
      util.fail("Inventory full after mining " .. progress)
    end
    -- Select the target itself: selecting by position can pick an overlapping tree instead, and then
    -- the character doesn't mine at all.
    e.selected = target
    if e.selected ~= target then e.update_selected_entity(target.position) end
    e.mining_state = {mining = true, position = target.position}
    -- Give up on a target that isn't being mined (e.g. something in the way), and try another.
    local mining = e.character_mining_progress
    if not job.stalled_since or job.progress_seen ~= progress or (job.mining_seen or 0) < mining then
      job.progress_seen, job.mining_seen, job.stalled_since = progress, mining, game.tick
    elseif game.tick - job.stalled_since > MINE_STALL_TICKS then
      job.skip[target.position.x .. "," .. target.position.y] = true
      job.target, job.walk, job.stalled_since = nil, nil, nil
      e.mining_state = {mining = false}
    end
    return nil
  end,
}

-- Half the width and height of a building about to be placed, and whether the engineer stands in its way.
local function in_the_way(e, job)
  local box = prototypes.entity[job.entity].collision_box
  local hx, hy = (box.right_bottom.x - box.left_top.x) / 2, (box.right_bottom.y - box.left_top.y) / 2
  if job.direction == defines.direction.east or job.direction == defines.direction.west then hx, hy = hy, hx end
  local p = job.position
  return math.abs(e.position.x - p.x) < hx + 0.5 and math.abs(e.position.y - p.y) < hy + 0.5, hx, hy
end

-- Mines the trees and rocks where a building is about to go, and picks up items lying there (into the
-- inventory); returns how many.
-- (A farm's own inserter, chest and poles stand among its crops: a plant on their spot is harvested like any other.)
local FARM_PARTS = {container = true, inserter = true, ["electric-pole"] = true}
local function clear_nature(e, job, rec)
  local box = prototypes.entity[job.entity].collision_box
  local w, h = box.right_bottom.x, box.right_bottom.y
  if job.direction == defines.direction.east or job.direction == defines.direction.west then w, h = h, w end
  local p = job.position
  local n = 0
  for _, thing in ipairs(e.surface.find_entities_filtered{area = {{p.x - w, p.y - h}, {p.x + w, p.y + h}},
      type = {"tree", "simple-entity", "item-entity", "plant"}}) do
    -- (A grown rock plant (Obsidiax's) in the way is harvested like a tree, but never a crop of one of the engineer's own farms' towers.)
    if thing.valid and thing.type == "plant" and not job.own_tower and not FARM_PARTS[prototypes.entity[job.entity].type]
        and rec and goals.in_farm_area(rec, thing.position) then
      -- (left standing)
    elseif thing.valid and thing.type == "item-entity" then
      -- (What fits, with its state; the rest stays on the ground.)
      local moved = util.move_stack(thing.stack, e.get_main_inventory())
      if thing.valid and not thing.stack.valid_for_read then thing.destroy() end
      if moved > 0 then n = n + 1 end
    elseif thing.valid and thing.minable and thing.mine{inventory = e.get_main_inventory(), raise_destroyed = true} then n = n + 1 end
  end
  return n
end

-- Where the engineer can stand clear of a building about to be placed, or nil if it isn't in the way.
local function clear_spot(e, job)
  local blocking, hx, hy = in_the_way(e, job)
  local p = job.position
  if not blocking then return nil end
  local reach = math.max(hx, hy) + 1.5
  local best, best_d
  for _, step in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}, {1, 1}, {1, -1}, {-1, 1}, {-1, -1}}) do
    local spot = {x = p.x + step[1] * reach, y = p.y + step[2] * reach}
    if e.surface.can_place_entity{name = "character", position = spot} then
      local d = util.distance(e.position, spot)
      if not best_d or d < best_d then best, best_d = spot, d end
    end
  end
  return best
end

-- Where the game puts a building asked for at `p`: even-sized ones snap to tile corners, odd-sized to centers.
local function snapped(proto, p, direction)
  local w, h = proto.tile_width, proto.tile_height
  if direction == defines.direction.east or direction == defines.direction.west then w, h = h, w end
  local function snap(v, size) return size % 2 == 0 and math.floor(v + 0.5) or math.floor(v) + 0.5 end
  return {x = snap(p.x, w), y = snap(p.y, h)}
end

-- Resource tiles a drill at `center` would mine, by name.
local function drill_resources(surface, proto, center)
  local r = proto.mining_drill_radius
  local counts = {}
  for _, ore in ipairs(surface.find_entities_filtered{type = "resource",
    area = {{center.x - r, center.y - r}, {center.x + r, center.y + r}}}) do
    counts[ore.name] = (counts[ore.name] or 0) + 1
  end
  return counts
end
M.drill_resources = drill_resources

-- The spot closest to `center`, within `range` tiles of `around`, where the drill covers a single resource
-- on every tile (one of `only`, when given) and can be placed. Returns the spot and the resource name.
local function full_drill_spot(e, proto, center, around, direction, range, only)
  local size = math.floor(proto.mining_drill_radius * 2 + 0.5)
  local best, best_d, best_name
  for dx = -range, range do
    for dy = -range, range do
      local p = {x = around.x + dx, y = around.y + dy}
      local d = (p.x - center.x) ^ 2 + (p.y - center.y) ^ 2
      if not best_d or d < best_d then
        local c = drill_resources(e.surface, proto, p)
        local name, n = next(c)
        if n == size * size and next(c, name) == nil and (not only or only[name]) and e.surface.can_place_entity{name = proto.name,
          position = p, direction = direction, force = e.force, build_check_type = defines.build_check_type.manual} then
          best, best_d, best_name = p, d, name
        end
      end
    end
  end
  return best, best_name
end

-- Early drills can't sort what they mine, so a drill must cover only one resource. Returns an error
-- message (with the nearest spot fully on one resource), or a note when only partly on ore.
local function check_drill_spot(e, proto, center, direction)
  local counts = drill_resources(e.surface, proto, center)
  local names = {}
  for name, n in pairs(counts) do names[#names + 1] = name end
  table.sort(names)
  local size = math.floor(proto.mining_drill_radius * 2 + 0.5)
  if #names == 0 then
    -- A plant or tree under it (or in its footprint) is no ore patch: say what it is and what to do instead.
    local r = proto.mining_drill_radius
    local living = e.surface.find_entities_filtered{type = {"plant", "tree"}, position = center, radius = r + 1, limit = 1}[1]
    if living then
      local seed
      for _, product in ipairs(living.prototype.mineable_properties.products or {}) do
        local it = product.type == "item" and prototypes.item[product.name]
        if it and it.plant_result and (not seed or product.name < seed) then seed = product.name end
      end
      util.fail("That's a " .. living.name .. ", not an ore patch: a mining drill can't use it. Harvest it with mine (name " ..
        living.name .. ")" .. (seed and (", or farm it: plant " .. seed .. " with an agricultural tower (goal " .. seed .. ")") or ""))
    end
    -- Say where the nearest ore this drill can mine is, so the next try lands on it.
    local nearest, nearest_d
    for _, ore in ipairs(e.surface.find_entities_filtered{type = "resource", position = center, radius = 32}) do
      local d = (ore.position.x - center.x) ^ 2 + (ore.position.y - center.y) ^ 2
      if proto.resource_categories[ore.prototype.resource_category] and (not nearest_d or d < nearest_d) then
        nearest, nearest_d = ore, d
      end
    end
    local best, best_name
    if nearest then best, best_name = full_drill_spot(e, proto, center, snapped(proto, nearest.position, direction), direction, 4) end
    util.fail("No ore under " .. serpent.line(util.pos(center)) .. " for " .. proto.name .. ". " ..
      (best and ("Nearest spot fully on " .. best_name .. ": " .. serpent.line(util.pos(best)))
        or nearest and ("Nearest ore: " .. nearest.name .. " at " .. serpent.line(util.pos(nearest.position)))
        or "No ore it can mine within 32 tiles; use find to locate some"))
  end
  if #names == 1 then
    local n = counts[names[1]]
    if n < size * size then return nil, "only " .. n .. " of " .. size * size .. " tiles have " .. names[1] end
    return nil
  end
  local best, best_name = full_drill_spot(e, proto, center, center, direction, 8, counts)
  local mixed = {}
  for i, name in ipairs(names) do mixed[i] = name .. " (" .. counts[name] .. " tiles)" end
  return "Not placed: a " .. proto.name .. " at " .. serpent.line(util.pos(center)) .. " would mine " .. table.concat(mixed, " and ") ..
    ", and mixed ore can't be sorted yet. " .. (best and ("Nearest spot fully on " .. best_name .. ": " .. serpent.line(util.pos(best)))
      or "No spot fully on one of them within 8 tiles; pick a spot with only one resource under the drill")
end

local FACING = {[defines.direction.north] = {0, -1}, [defines.direction.east] = {1, 0},
  [defines.direction.south] = {0, 1}, [defines.direction.west] = {-1, 0}}

-- Where a building of `proto` goes for `drill` to drop its output into it: right in front of the drill.
local function feed_spot(drill, proto)
  local v = FACING[drill.direction]
  if not v then return nil end
  local reach = drill.prototype.tile_width / 2 + proto.tile_width / 2
  return snapped(proto, {x = drill.position.x + v[1] * reach, y = drill.position.y + v[2] * reach}, defines.direction.north)
end
M.feed_spot = feed_spot

-- Whether a furnace can smelt what `drill` mines (ores and stone, not coal).
local function smeltable(drill)
  -- mining_target stays empty until the drill has fuel, so look at the ore under it.
  local name = next(drill_resources(drill.surface, drill.prototype, drill.position))
  local ore = name and prototypes.entity[name]
  local product = ore and ore.mineable_properties.products
  product = product and product[1] and product[1].name
  if not product then return false end
  for _, recipe in pairs(prototypes.get_recipe_filtered{{filter = "has-ingredient-item",
    elem_filters = {{filter = "name", name = product}}}}) do
    if util.crafted_by(recipe, SMELTING) then return true end
  end
  return false
end

local function tile_of(p) return {x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5} end

-- What a drill's output is doing now, given util.drill_target's answer: having an outlet isn't receiving.
function M.drill_outlet_state(drill, target)
  local outlet = target and target.name or "no outlet (drops on the ground)"
  local status, burner, fuel = drill.status, drill.burner, drill.get_fuel_inventory()
  if status == defines.entity_status.waiting_for_space_in_destination then
    return outlet .. "; blocked: no room for its output"
  elseif status == defines.entity_status.no_fuel or (burner and fuel and fuel.is_empty() and burner.remaining_burning_fuel <= 0) then
    return outlet .. "; not mining: unfueled"
  elseif status == defines.entity_status.low_power then
    return outlet .. "; low power (mining speed reduced)"
  elseif status == defines.entity_status.working then
    return target and ("mining towards " .. outlet) or (outlet .. "; mining")
  end
  return outlet .. "; status: " .. (util.status_name(status) or "unknown")
end

-- How a just-placed drill's output is used: what it feeds, or where a furnace or chest would catch it.
local function drill_output_note(drill)
  local target = util.drill_target(drill)
  if target then
    return "It feeds the " .. target.name .. " at " .. serpent.line(util.pos(target.position)) ..
      " (its output tile is " .. serpent.line(util.pos(tile_of(drill.drop_position))) .. "): connected, not yet seen mining (observe shows its outlet)"
  end
  local furnace = prototypes.entity["stone-furnace"]
  local spot = furnace and feed_spot(drill, furnace)
  local tile = serpent.line(util.pos(tile_of(drill.drop_position)))
  local catch = spot and (smeltable(drill) and "a stone-furnace placed at " or "a chest or another drill placed at ") ..
    serpent.line(util.pos(spot)) .. " would take it"
  -- (The exact output tile, and the easy way: a chest placed near the drill snaps onto it, and place with output = "chest" puts both in.)
  return "Its output drops on the ground at " .. serpent.line(util.pos(drill.drop_position)) .. " (tile " .. tile .. ")" ..
    (catch and ("; " .. catch) or "") .. ". To collect it, place a chest at " .. tile .. " (a chest placed within 5 tiles of the drill snaps there); " ..
    "for single-product ore or coal into a chest with fuel handled, mine_patch (resource, drills = 1) builds the drill, chest and fuel"
end

-- For a just-placed furnace: which drill feeds it, or why a drill next to it doesn't.
local function furnace_input_note(furnace)
  local unfed = {}
  for _, drill in ipairs(furnace.surface.find_entities_filtered{type = "mining-drill", force = furnace.force,
    position = furnace.position, radius = 4}) do
    local target = util.drill_target(drill)
    if target == furnace then
      return "Fed by the " .. drill.name .. " at " .. serpent.line(util.pos(drill.position))
    elseif not target then
      unfed[#unfed + 1] = drill
    end
  end
  local drill = unfed[1]
  if not drill then return nil end
  local spot = feed_spot(drill, furnace.prototype)
  return "Not fed: the " .. drill.name .. " at " .. serpent.line(util.pos(drill.position)) .. " drops its output at " ..
    serpent.line(util.pos(drill.drop_position)) .. ", outside this furnace" ..
    (spot and (". To be fed, the furnace must be at " .. serpent.line(util.pos(spot)) .. " (pick it up and place it there)") or "")
end

-- The owner's rule: no hand-mining more than this many of something that comes from an ore patch (ore,
-- coal, stone). More comes from drills: what machines and storage have, or keep-busy's early base built
-- for it first (autopilot's M.starter). Wood, and the build order's own jobs, are exempt.
local HAND_MAX = 10
M.HAND_MAX = HAND_MAX

-- The build order is starting this job (jobs.start with `auto`) or runs it (a step of its job). While a
-- job starts, rec.job is still the one it replaces, so that's decided by who starts it.
local starting_auto -- nil outside jobs.start
local function by_build_order(rec)
  if starting_auto ~= nil then return starting_auto end
  return rec.job ~= nil and rec.job.auto ~= nil
end

-- Where the engineer's things go (home), else where it stands: what's "near home" for sources.
local function home_of(rec)
  return (rec.auto and rec.auto.home) or rec.entity.position
end
M.home_of = home_of

-- What an empty burner `entity` needs, in a job's note: "It needs fuel (coal) to run" (`how` "to run") or
-- "insert coal too" (`how` "too"), naming the fuel this world gives for it (goals.burner_fuel); with none
-- here, the fuel to ask the owner for (Fulgora's stone furnace: coal from Nauvis).
function M.fuel_note(rec, entity, how)
  local e = rec.entity
  local fuel = goals.burner_fuel(entity.prototype, e.surface, e.force, home_of(rec))
  if fuel then return how == "to run" and ("It needs fuel (" .. fuel .. ") to run") or ("insert " .. fuel .. " too") end
  local ask = goals.fuel_ask(entity.prototype, e.surface, e.force, home_of(rec))
  return (how == "to run" and "It needs fuel to run, and " or "") .. "nothing here burns in it yet" ..
    (ask and ("; it " .. ask) or "")
end

-- The drill an order's starter places (autopilot's DRILL, built by M.starter), and the fuel it gets there:
-- goals.burner_fuel for it (coal on Nauvis, peat on Lignumis), nil when nothing here burns in it.
M.STARTER_DRILL = "burner-mining-drill"
function M.starter_fuel(rec)
  local e, place = rec.entity, prototypes.entity[M.STARTER_DRILL]
  return place and goals.burner_fuel(place, e.surface, e.force, home_of(rec)) or nil
end

-- Whether `item` is hand-mined from an ore patch here that the starter's drills could mine instead: exactly
-- what M.starter builds (reach.drilled_here for STARTER_DRILL: the patch near home, the drill makeable and
-- working here; and a fuel here for it), not just trees, rocks or plants. Only the sources hand-mining
-- uses count: gold from Lignumis's stromatolites isn't held to the rule by its deep patch, which only a
-- deep miner reaches; Obsidiax's stone, off rock plants with no patch anywhere, isn't either; nor is a
-- patch only an electric drill or an unfueled burner could mine (the starter couldn't build that).
local function from_patch(item, rec)
  local hand_patch = false
  -- (A by-product only by chance, on average under half what the best sure source gives, isn't a patch for this: Lignumis's
  -- wood off peat, 10% of the time, while trees give 4; sources.by_yield names the good ones.)
  local names = sources_of(item)
  for _, name in ipairs(sources.by_yield(item, names) or names) do
    if prototypes.entity[name].type == "resource" then hand_patch = true; break end
  end
  if not hand_patch then return false end
  local e = rec.entity
  return reach.drilled_here(reach.context(e.force, e.surface, home_of(rec)), item, M.STARTER_DRILL)
    and M.starter_fuel(rec) ~= nil
end
M.from_patch = from_patch

-- Whether hand-mining `count` of `item` breaks the owner's rule above.
local function too_much_by_hand(rec, item, count)
  return count > HAND_MAX and not by_build_order(rec) and from_patch(item, rec)
end
M.too_much_by_hand = too_much_by_hand

-- Short of something that can be mined by hand (wood, stone, coal, ore), place, insert and give mine it
-- first, so "put 10 wood in the chest" or "get me 10 wood" is one job. Returns whether it will.
-- `home`: where the items go (the building, the owner), so it mines what's on the way there.
local function start_gathering(rec, job, item, wanted, home)
  local short = wanted - rec.entity.get_item_count(item)
  if short > 0 and prototypes.item[item] and #sources_of(item) > 0 and not too_much_by_hand(rec, item, short) then
    job.gather = kinds.mine.start(rec, {name = item, count = short, home = home and util.pos(home)})
    return true
  end
  return false
end

-- Advances the gathering; true once it's done (or there was none). Once some items were delivered
-- (job.done), running out of sources ends the gathering (job.exhausted) instead of failing the job.
local function gathered(rec, job)
  if not job.gather then return true end
  local ok, mined = pcall(kinds.mine.tick, rec, job.gather)
  if not ok then
    if (job.done or 0) == 0 then error(mined, 0) end
    job.gather, job.exhausted, job.walk = nil, true, nil
    return true
  end
  if not mined then return false end
  job.gather, job.mined, job.walk = nil, (job.mined or 0) + (mined.mined or 0), nil
  if mined.note then job.exhausted = true end
  return true
end

-- Big inserts ("fill the chest with wood") mine and deliver in batches, so they're one job.
local INSERT_BATCH = 200

-- Said when fewer items moved than were asked for, so the AI doesn't report the full amount.
local function short_note(done, asked, item, why)
  if asked and done < asked then return "Only " .. done .. " of the " .. asked .. " " .. item .. " asked for: " .. why end
end

-- The recipe a furnace or assembler is making `item` with: crafting it now, or (a furnace just given ore
-- starts on its next update) fueled with its ore in.
local function making(machine, item)
  if not (machine.valid and (machine.type == "furnace" or machine.type == "assembling-machine")) then return nil end
  local function makes(recipe)
    for _, p in ipairs(recipe and recipe.products or {}) do
      if p.name == item then return recipe end
    end
  end
  if machine.is_crafting() then return makes(machine.get_recipe()) end
  if machine.type ~= "furnace" then return nil end
  -- Out of fuel: an empty slot with nothing burning (a single coal leaves the slot at once to burn).
  local fuel = machine.get_fuel_inventory()
  if fuel and fuel.is_empty() and not (machine.burner and machine.burner.remaining_burning_fuel > 0) then return nil end
  local input = machine.get_inventory(defines.inventory.crafter_input)
  for _, stack in ipairs(input and input.get_contents() or {}) do
    for _, r in pairs(machine.force.recipes) do
      -- (The full amount of the ingredient, not just its name: one stone left over can't start a two-stone craft.)
      if r.enabled and util.crafted_by(r, SMELTING) and r.ingredients[1] and r.ingredients[1].name == stack.name
          and stack.count >= (r.ingredients[1].amount or 1) and makes(r) then return r end
    end
  end
end

-- A furnace holding some of what `item` is smelted from, less than one craft needs ("1 stone left; insert 1 more for the
-- next brick"), or nil. The leftover isn't being worked on (`making` wants the full amount), and saying so tells what to do.
local function short_input(machine, item)
  if not (machine.valid and machine.type == "furnace" and not machine.is_crafting()) then return nil end
  local input = machine.get_inventory(defines.inventory.crafter_input)
  for _, stack in ipairs(input and input.get_contents() or {}) do
    for _, r in pairs(machine.force.recipes) do
      local ing = r.ingredients[1]
      if r.enabled and util.crafted_by(r, SMELTING) and ing and ing.name == stack.name and stack.count < (ing.amount or 1) then
        for _, p in ipairs(r.products or {}) do
          if p.name == item then
            return stack.count .. " " .. stack.name .. " left; insert " .. ((ing.amount or 1) - stack.count) .. " more for the next " .. item
          end
        end
      end
    end
  end
end

-- What fills a machine's output so the recipe making `item` can't finish ("12 peat"), or nil. Only when the
-- machine really makes `item`: an assembler's recipe, a furnace's current or previous recipe, or the smelting its
-- input is for (`making`); blocked when the output has no room for one of that recipe's products (a full
-- coproduct blocks too). A furnace that made peat from stromatolite remnants, then got gold ore, was reported
-- "still making the first one".
local function output_blocked(machine, item)
  if not (machine.valid and (machine.type == "furnace" or machine.type == "assembling-machine")) then return nil end
  local output = machine.get_output_inventory()
  if not output or output.is_empty() then return nil end
  local function makes(recipe)
    for _, p in ipairs(recipe and recipe.products or {}) do
      if p.name == item then return recipe end
    end
  end
  local recipe = makes(machine.get_recipe())
  if not recipe and machine.type == "furnace" then
    local ok, prev = pcall(function() return machine.previous_recipe end)
    local name = ok and prev and prev.name
    if type(name) ~= "string" then name = name and name.name end
    recipe = name and makes(machine.force.recipes[name])
  end
  recipe = recipe or making(machine, item)
  if not recipe then return nil end
  local full = false
  for _, p in ipairs(recipe.products) do
    if p.type == "item" and not output.can_insert({name = p.name}) then full = true end
  end
  if not full then return nil end
  local parts = {}
  for _, stack in ipairs(output.get_contents()) do parts[#parts + 1] = stack.count .. " " .. stack.name end
  return #parts > 0 and table.concat(parts, ", ") or nil
end

-- What a machine or chest holds of `item` that can be taken: a machine's output, a chest's contents.
local function takeable(m, item)
  if m.type == "container" or m.type == "logistic-container" then return m.get_item_count(item) end
  local output = m.get_output_inventory()
  return output and output.get_item_count(item) or 0
end

-- Whether a drill feeds `machine` something that ends up as `item` there: a chest filled with that ore
-- (or coal, stone), or a furnace smelting it. Counts before the first ore has arrived.
-- Whether drill `d`, which feeds `machine`, gives it something that ends up as `item` there.
local function drill_gives(machine, d, item)
  local ore = d.mining_target
  if not (ore and ore.valid) then
    ore = machine.surface.find_entities_filtered{type = "resource", position = d.position, radius = 1}[1]
  end
  local drop = ore and ore.prototype.mineable_properties.products
  local product = drop and drop[1] and drop[1].name
  return product == item or (product and machine.type == "furnace" and smelts_into(machine.force, product) == item)
end

local function fed_by_drill(machine, item)
  if machine.type ~= "furnace" and machine.type ~= "container" then return false end
  for _, d in ipairs(machine.surface.find_entities_filtered{type = "mining-drill", force = machine.force,
      position = machine.position, radius = 5}) do
    if util.drill_target(d) == machine and drill_gives(machine, d, item) then return true end
  end
  return false
end

-- A player waits at a furnace for the last plates instead of walking off with half. True while
-- `machine` is still making `item` toward `wanted` (or a drill keeps filling it) and keeps finishing
-- them (a furnace out of fuel or with a full output stops counting), for at most WAIT_TICKS.
local WAIT_TICKS = 30 * 60 * 60 -- a burner drill makes a plate every 4 s: 400 take 27 minutes
local function keep_waiting(job, machine, item, wanted)
  local ready = takeable(machine, item)
  if ready >= wanted then return false end
  if output_blocked(machine, item) then return false end
  local recipe = making(machine, item)
  if not recipe and not fed_by_drill(machine, item) then return false end
  -- Progress: crafts finishing, or more ready (a chest a drill fills).
  local mark = ready + (machine.type == "container" and 0 or machine.products_finished)
  if mark ~= job.finished then job.finished, job.progress_at = mark, game.tick end
  job.wait_from = job.wait_from or game.tick
  -- Two crafts' time without one finishing counts as stalled (at least 20 s: a burner drill's ore comes
  -- every 4 s, and the first takes a moment).
  local stall = math.max(recipe and math.ceil(recipe.energy / machine.crafting_speed * 120) + 60 or 0, 20 * 60)
  return game.tick - job.progress_at < stall and game.tick - job.wait_from < WAIT_TICKS
end

-- Moves up to `count` of `item` from a building into the engineer's inventory, each item's state kept (a
-- machine's output first, util.move_from); returns how many.
local function take_out(e, target, item, count, quality)
  if count <= 0 then return 0 end
  storage.own_rev = (storage.own_rev or 0) + 1 -- (what the own tier's kept answers say is out of date)
  return util.move_from(target, e.get_main_inventory(), item, quality, count)
end

-- How far machines and storage are looked for: the base around the engineer (drills built for an order
-- stand at the ore, maybe some way off).
local SUPPLY_RADIUS = 100

-- Using the base (base_supply.lua, with its map setting on). Every acquisition goes: what's held, then the
-- engineer's own buildings (`rec.built`: these it may wait on, like an order's drill-fed starter chest),
-- then the force's production (an errand, never waiting), then recipes, imports or drills for the rest.
local SUPPLY_TRIPS, SUPPLY_SCAN_TICKS = 10, 600

-- Whether `m` is one of the engineer's own buildings.
local function owned(rec, m)
  return m.unit_number ~= nil and (rec.built or {})[m.unit_number] == m
end

-- Whether `m` is a building of another engineer (any record's `built` but `rec`'s): its private stock, never collected as
-- the base's by this one, with using the base off or on.
local function siblings(rec, m)
  local unit = m.unit_number
  if unit == nil then return false end
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    if other ~= rec and (other.built or {})[unit] == m then return true end
  end
  return false
end

-- An errand bringing the engineer's count of `item` up to `target`, one source a trip (the nearest that
-- covers what's still short, else the fullest), looking again after each, never waiting at a machine.
-- `opts`: trips (at most that many; keep-busy: one, then it decides again), exclude (a unit number never
-- taken from: an insert's destination), ghost (the errand ends once it's gone or not allowed), plates
-- (items not taken while a goal saves plates up: build_ghosts').
local function supply_errand(rec, item, target, opts)
  opts = opts or {}
  local skip = {}
  if opts.exclude then skip[opts.exclude] = true end
  return {item = item, quality = "normal", target = target, trips = 0, max = opts.trips or SUPPLY_TRIPS, skip = skip,
    receipts = {}, taken = 0, ghost = opts.ghost, plates = opts.plates}
end

-- Advances the errand `ph` of `job` (which walks); true once it's over: enough held, nothing more to be had
-- here, the trips used up, the setting turned off, or what it's for gone. What changed is in `ph.changed`.
local function supply_done(rec, job, ph)
  local e = rec.entity
  if not base_supply.on() then
    if ph.trip then ph.changed = "using the force's production was turned off in the map settings" end
    return true
  end
  local need = ph.target - e.get_item_count(ph.item)
  if need <= 0 or ph.trips >= ph.max then return true end
  if not ph.trip then
    local src, status = base_supply.find(rec, ph.item, ph.quality, need, ph.skip)
    if status == "scanning" then
      -- (Each look gets SUPPLY_SCAN_TICKS from when its scan started.)
      ph.scan_from = ph.scan_from or game.tick
      if game.tick - ph.scan_from > SUPPLY_SCAN_TICKS then
        ph.changed = "the base was still being looked through"
        return true
      end
      return false
    end
    ph.scan_from = nil
    if not src then return true end
    ph.trip, job.walk = src, nil
  end
  local src = ph.trip
  if not (src.entity and src.entity.valid) then
    ph.trip, ph.skip[src.unit], ph.changed = nil, true, "a source was removed"
    return false
  end
  if not approach(rec, job, src.entity.position, e.reach_distance - 0.5) then return false end
  -- What the errand is for, checked again on arrival: the ghost still there and allowed, plates not saved up.
  local stop
  if ph.ghost and not (ph.ghost.valid and M.ghost_allowed(rec, ph.ghost)) then
    stop = "the ghost it was for is gone"
  elseif ph.plates and ph.plates[ph.item] and M.saving_plates and M.saving_plates(rec) then
    stop = "plates are being saved for a goal's machines"
  end
  if stop then
    ph.trip, job.walk, ph.changed = nil, nil, stop
    engineer.halt(rec)
    return true
  end
  local got, why = base_supply.withdraw(rec, src, ph.item, ph.quality, need)
  -- (One visit a source per errand: it's at its floor now, or what changed there is looked at afresh.)
  ph.trip, job.walk, ph.skip[src.unit], ph.trips = nil, nil, true, ph.trips + 1
  engineer.halt(rec)
  if got then
    ph.taken = ph.taken + got.taken
    ph.receipts[#ph.receipts + 1] = got.receipt
    local player = rec.owner > 0 and game.get_player(rec.owner)
    if player and player.connected then gui.note(rec.id, got.receipt) end
  else
    ph.changed = why
  end
  return false
end
M.supply_done = supply_done

-- What an errand reports: what it took and from where, and what changed on the way.
local function supply_report(ph)
  return {taken = ph.taken, receipts = #ph.receipts > 0 and ph.receipts or nil, changed = ph.changed}
end

-- A job of its own (keep-busy's get_items, with base_supply's choice; build_ghosts too, with `ghost` and
-- `plates`).
kinds.supply = {
  start = function(rec, args)
    if not base_supply.on() then util.fail("Taking from the force's production is off in the map settings") end
    if not prototypes.item[args.item] then util.fail("No item called " .. tostring(args.item)) end
    local target = rec.entity.get_item_count(args.item) + args.count
    return {supply = supply_errand(rec, args.item, target, {trips = args.trips, ghost = args.ghost, plates = args.plates}),
      describe = "taking " .. args.count .. " " .. args.item .. " from the base"}
  end,
  tick = function(rec, job)
    if not supply_done(rec, job, job.supply) then return nil end
    local out = supply_report(job.supply)
    out.item = job.supply.item
    return out
  end,
}

-- The engineer's force's furnaces and assemblers nearby with `item` ready or being made, chests holding
-- it (the crash site's wreck had 8 magazines), and furnaces and chests a drill feeds it to, nearest first,
-- so "give me 10 plates" collects them like a player would instead of handing over what's in hand.
-- With base_supply's setting on, only the engineer's own (`rec.built`; a machine in a goal's area isn't),
-- the "own" tier: the rest of the force's are taken from by errands, never waited on. `exclude`: a unit
-- number left out (an insert's destination).
local OWN_TYPES = {furnace = true, ["assembling-machine"] = true, container = true, ["logistic-container"] = true}

-- (base_supply on) Whether `m` is still one of the engineer's own sources: its own building, valid, of its
-- force and surface, not a belt line's fuel chest, and (but for chests: goals' output chests are the
-- engineer's own storage) outside goals' areas. `res`: base_supply.reservations.
local function own_ok(rec, m, res)
  local e = rec.entity
  return m.valid and owned(rec, m) and OWN_TYPES[m.type] and m.force == e.force and m.surface == e.surface
    and not goals.fuel_chest(m) and (m.type == "container" or m.type == "logistic-container" or not base_supply.reserved(m, res))
end

-- (base_supply on) The engineer's own sources near it (rec.built within SUPPLY_RADIUS that own_ok): one pass
-- over rec.built, kept in rec.own_view for OWN_TTL ticks while it stays where it is, so a decision reads a
-- short list. Each is checked again when it's reached.
local OWN_TTL = 30
local function own_sources(rec)
  local e = rec.entity
  local pos = e.position
  local v = rec.own_view
  if v and game.tick - v.tick < OWN_TTL and v.x == pos.x and v.y == pos.y then return v.list end
  local res = base_supply.reservations(e.surface)
  local list = {}
  -- (Where each own building stands and whether it's a source kind, read once: they don't move, so the far
  -- ones cost arithmetic only. rec.built_info follows rec.built.)
  local info, built = rec.built_info or {}, rec.built or {}
  rec.built_info = info
  for unit in pairs(info) do
    if not built[unit] then info[unit] = nil end
  end
  local r2 = SUPPLY_RADIUS * SUPPLY_RADIUS
  for unit, m in pairs(built) do
    local i = info[unit]
    if not i and m.valid then
      local p = m.position
      i = {x = p.x, y = p.y, src = OWN_TYPES[m.type] or false}
      info[unit] = i
    end
    if i and i.src and (i.x - pos.x) ^ 2 + (i.y - pos.y) ^ 2 <= r2 and m.valid and own_ok(rec, m, res) then
      list[#list + 1] = m
    end
  end
  -- Chests the owner gave the engineer to build from or store in count as its own (memory.lua).
  local have = {}
  for _, m in ipairs(list) do have[m.unit_number] = true end
  for _, role in ipairs({"build", "storage"}) do
    for _, m in ipairs(memory.chests(rec, role)) do
      if not have[m.unit_number] and util.distance(m.position, pos) <= SUPPLY_RADIUS then list[#list + 1] = m end
    end
  end
  table.sort(list, function(a, b) return a.unit_number < b.unit_number end)
  rec.own_view = {tick = game.tick, x = pos.x, y = pos.y, list = list}
  return list
end

local function machines_with(rec, item, radius, exclude)
  local e = rec.entity
  local found = {}
  radius = radius or SUPPLY_RADIUS
  if base_supply.on() then
    local pos = e.position
    own_sources(rec)
    -- (The answer per item is kept with the own view, for its 30 ticks: `making` and `fed_by_drill` look at
    -- recipes and drills, which a few hundred own buildings make costly to ask every decision. Each source is
    -- checked again when it's reached.)
    local view = rec.own_view
    view.items = view.items or {}
    local key = item .. "|" .. tostring(exclude) .. "|" .. radius
    -- (A withdrawal since drops what was kept: storage.own_rev.)
    if view.rev ~= (storage.own_rev or 0) then view.rev, view.items, view.ready = storage.own_rev or 0, {}, {} end
    local kept = view.items[key]
    if kept then
      -- (A copy: callers take entries off the list they get.)
      local list = {}
      for _, m in ipairs(kept) do if m.valid then list[#list + 1] = m end end
      return list
    end
    for _, m in ipairs(view.list) do
      if m.valid and m.unit_number ~= exclude and util.distance(m.position, pos) <= radius and memory.role_of(rec, m) ~= "kit"
        and (takeable(m, item) > 0 or making(m, item) or fed_by_drill(m, item)) then
        found[#found + 1] = m
      end
    end
    table.sort(found, function(a, b)
      local da, db = util.distance(a.position, pos), util.distance(b.position, pos)
      if da ~= db then return da < db end
      return a.unit_number < b.unit_number
    end)
    local out = {table.unpack(found, 1, math.min(#found, 5))}
    view.items[key] = {table.unpack(out)}
    return out
  end
  for _, m in ipairs(e.surface.find_entities_filtered{position = e.position, radius = radius, force = e.force,
      type = {"furnace", "assembling-machine", "container", "logistic-container"}}) do
    -- (Never a belt line's fuel chest: it's the line's.)
    if (takeable(m, item) > 0 or making(m, item) or fed_by_drill(m, item)) and not goals.fuel_chest(m)
      and not siblings(rec, m) and not (exclude and m.unit_number == exclude) and memory.role_of(rec, m) ~= "kit" then
      found[#found + 1] = m
    end
  end
  table.sort(found, function(a, b) return util.distance(a.position, e.position) < util.distance(b.position, e.position) end)
  return {table.unpack(found, 1, math.min(#found, 5))}
end

-- (base_supply on) What the engineer's own buildings hold of `item` ready to take now, within SUPPLY_RADIUS.
local function own_ready(rec, item, exclude)
  local list = own_sources(rec)
  local view = rec.own_view
  if view.rev ~= (storage.own_rev or 0) then view.rev, view.items, view.ready = storage.own_rev or 0, {}, {} end
  view.ready = view.ready or {}
  local key = item .. "|" .. tostring(exclude)
  local n = view.ready[key]
  if n then return n end
  n = 0
  for _, m in ipairs(list) do
    if m.valid and m.unit_number ~= exclude then n = n + takeable(m, item) end
  end
  view.ready[key] = n
  return n
end

-- (base_supply on) What can be had of an item past what's held: the own tier and the force's production
-- (never counting an own building twice: the shared sum leaves rec.built out), memoized for one decision;
-- `stock(name, used)` counts `used` of it as spoken for (several items planned at once share it). Nil with
-- the setting off.
local function stocked(rec, exclude)
  if not base_supply.on() then return nil end
  local built = rec.built or {}
  -- (A lookup, not stored: own buildings and the excluded unit.)
  local given = {}
  for _, role in ipairs({"build", "storage"}) do
    for _, m in ipairs(memory.chests(rec, role)) do given[m.unit_number] = true end
  end
  local skip = setmetatable({}, {__index = function(_, unit) return unit == exclude or built[unit] ~= nil or given[unit] == true end})
  local memo = {}
  return function(name, used)
    local n = memo[name]
    if n == nil then
      n = own_ready(rec, name, exclude) + base_supply.available(rec, name, "normal", skip)
    end
    if used then n = n - used end
    memo[name] = n
    return n
  end
end

-- (base_supply on) Whether the force's production around the engineer has been looked through lately: an
-- order's decisions wait for it (at most SUPPLY_SCAN_TICKS from `since`).
local function base_ready(rec, since)
  if not base_supply.on() then return true end
  return base_supply.ready(rec) or game.tick - since > SUPPLY_SCAN_TICKS
end

-- Advances collecting from job.collect until the engineer holds `target` (default job.count); true once
-- done. With several machines making it (an order's three drill-fed furnaces), it goes round them: at each
-- it waits only for that machine's share of what's still needed, takes what's ready, and comes back next
-- round to those still making it, so they all work for the order at once (for at most WAIT_TICKS in all).
-- `job.no_wait`: only what's ready. With using the base switched on meanwhile, only the engineer's own
-- buildings are still collected from (the rest is the force's, taken by errands).
local function collected(rec, job, target)
  local e = rec.entity
  target = target or job.count
  job.collect_since = job.collect_since or game.tick
  while job.collect do
    local need = target - e.get_item_count(job.item)
    if need <= 0 then break end
    if #job.collect == 0 then
      if not (job.again and #job.again > 0 and game.tick - job.collect_since < WAIT_TICKS) then break end
      job.collect, job.again = job.again, nil
    end
    local m = job.collect[1]
    -- (With using the base on, an own source is checked while walking only for being valid, the engineer's own,
    -- of its force and surface; and once there, right before taking, fully: not a fuel chest, not reserved,
    -- reservations read fresh.)
    local on = base_supply.on()
    local pointed = job.allowed and m.valid and m.unit_number and job.allowed[m.unit_number]
    local fine = m.valid and not siblings(rec, m) and (not on or pointed or (owned(rec, m) and m.force == e.force and m.surface == e.surface))
    if fine then
      if not approach(rec, job, m.position, e.reach_distance - 0.5) then return false end
      -- (Right before taking: a building that became a sibling's meanwhile isn't taken from.)
      fine = not siblings(rec, m) and (not on or pointed or own_ok(rec, m, base_supply.reservations(e.surface, true)))
    end
    if fine then
      local share = math.ceil(need / (#job.collect + (job.again and #job.again or 0)))
      if not job.no_wait and keep_waiting(job, m, job.item, share) then return false end
      job.collected = (job.collected or 0) + take_out(e, m, job.item, math.min(need, takeable(m, job.item)))
      if not job.no_wait and target > e.get_item_count(job.item) and (making(m, job.item) or fed_by_drill(m, job.item)) then
        job.again = job.again or {}
        job.again[#job.again + 1] = m
      end
    end
    table.remove(job.collect, 1)
    job.walk, job.wait_from, job.finished, job.progress_at = nil, nil, nil, nil
  end
  job.collect, job.again = nil, nil
  return true
end

-- Collecting `count` of `item` from the machines and storage that have or make it, inside a steps job
-- (give's or insert's making, for more than is hand-mined): waits on furnaces still smelting it. With
-- base_supply on: the engineer's own buildings (waiting there only with `wait`), then an errand to the
-- force's production; `exclude` is never taken from.
kinds.collect = {
  start = function(rec, args)
    local e = rec.entity
    if base_supply.on() then
      local held = e.get_item_count(args.item)
      local list = machines_with(rec, args.item, nil, args.exclude)
      return {item = args.item, count = held + args.count, wanted = args.count, held = held, exclude = args.exclude,
        collect = #list > 0 and list or nil, no_wait = not args.wait, base = true,
        describe = "collecting " .. args.count .. " " .. args.item .. " from the base"}
    end
    local list = machines_with(rec, args.item, nil, args.exclude)
    if #list == 0 then util.fail("Nothing nearby has or makes " .. args.item) end
    return {item = args.item, count = e.get_item_count(args.item) + args.count, wanted = args.count, collect = list,
      describe = "collecting " .. args.count .. " " .. args.item .. " from the base"}
  end,
  tick = function(rec, job)
    if job.base then
      if job.collect and not collected(rec, job) then return nil end
      job.supply = job.supply or supply_errand(rec, job.item, job.count, {exclude = job.exclude})
      if not supply_done(rec, job, job.supply) then return nil end
      local out = supply_report(job.supply)
      out.collected = math.max(0, rec.entity.get_item_count(job.item) - job.held)
      out.item, out.from_base, out.taken = job.item, out.taken, nil
      out.note = short_note(out.collected, job.wanted, job.item, "that's all the base had")
      return out
    end
    if not collected(rec, job) then return nil end
    local got = job.collected or 0
    return {collected = got, item = job.item, note = short_note(got, job.wanted, job.item, "that's all the base had")}
  end,
}

-- Small models write "owner" or "me" as the player to give to: that's the owner.
local OWNER_WORDS = {owner = true, ["my owner"] = true, ["your owner"] = true, me = true, you = true, player = true}
local function player_arg(rec, name)
  if type(name) ~= "string" or OWNER_WORDS[name:lower()] then return nil end
  local owner = rec.owner > 0 and game.get_player(rec.owner)
  if owner and owner.name:lower() == name:lower() then return nil end
  return name
end

-- Hand-craft one of a building, as a player's build would.
local function craft_one(rec, name)
  triggers.update(rec)
  rec.entity.begin_crafting{recipe = name, count = 1, silent = true}
  triggers.update(rec)
  -- The build order's own crafting ends quietly (no crafting_done to wake the AI), unless the AI's is queued too.
  if not rec.crafting then rec.crafting_quiet = by_build_order(rec) or nil end
  rec.crafting = true
end

-- A container goes where a drill of this force drops its output, not beside it: how far from where it was asked for such a spot still takes it.
local DRILL_SNAP = 5
local CONTAINERS = {container = true, ["logistic-container"] = true}

-- How far a drill's center can be from its output tile: the largest drill's half size plus its drop vector (and a tile for the rounding), read from the
-- prototypes once; the search for drills near a requested chest is DRILL_SNAP past it.
local drill_reach
local function max_drill_reach()
  if drill_reach then return drill_reach end
  local r = 0
  for _, proto in pairs(prototypes.get_entity_filtered({{filter = "type", type = "mining-drill"}})) do
    local v = proto.vector_to_place_result
    local vx, vy = v and (v.x or v[1]) or 0, v and (v.y or v[2]) or 0
    r = math.max(r, math.max(proto.tile_width, proto.tile_height) / 2 + math.sqrt(vx * vx + vy * vy) + 1)
  end
  drill_reach = r
  return r
end

-- Whether `drill` is the engineer's own, on its surface, still standing: only those are looked into (util.drill_target can write a drop target),
-- snapped to or reported.
local function own_drill(rec, drill)
  return drill.valid and drill.unit_number ~= nil and (rec.built or {})[drill.unit_number] == drill and drill.surface == rec.entity.surface
end

-- For a container of `proto` asked for at `p` (the coordinates as asked, not on the grid): the tile of the closest of the engineer's own unfed drills'
-- output tiles within DRILL_SNAP of it that is free (equal distances: the lowest unit number), and a sentence saying where the chest is relative to the
-- drills' outputs; the drill too. Nil when none of its own drills stands near.
local function container_at_drill(rec, proto, p)
  local e = rec.entity
  local best, nearest
  for _, drill in ipairs(e.surface.find_entities_filtered{type = "mining-drill", force = e.force, position = p, radius = DRILL_SNAP + max_drill_reach()}) do
    if own_drill(rec, drill) then
      local tile = tile_of(drill.drop_position)
      local target = util.drill_target(drill)
      local dist = util.distance(tile, p)
      local function closer(a, d) return not a or d < a.dist - 1e-6 or (math.abs(d - a.dist) <= 1e-6 and drill.unit_number < a.drill.unit_number) end
      if closer(nearest, dist) then nearest = {drill = drill, tile = tile, fed = target, dist = dist} end
      -- (Trees and rocks on the tile don't count: the place job chops them.)
      if not target and dist <= DRILL_SNAP and closer(best, dist) and util.can_build(e.surface, e.force, proto.name, tile, 0) then
        best = {drill = drill, tile = tile, dist = dist}
      end
    end
  end
  if best then
    local at = serpent.line(util.pos(best.drill.position))
    if best.dist < 0.6 then return best.tile, "the chest is at the drill's output: the " .. best.drill.name .. " at " .. at .. " drops into it", best.drill end
    return best.tile, "placed at the output of the " .. best.drill.name .. " at " .. at .. " (it drops at " .. serpent.line(util.pos(best.tile)) ..
      "), not where you asked: a chest beside a drill takes nothing", best.drill
  end
  if nearest then
    return nil, "not at any drill's output: the " .. nearest.drill.name .. " at " .. serpent.line(util.pos(nearest.drill.position)) ..
      (nearest.fed and (" already feeds the " .. nearest.fed.name) or (" drops at " .. serpent.line(util.pos(nearest.tile)) ..
        (nearest.dist > DRILL_SNAP and ", too far from here to snap to it (place the chest there)" or ", where it can't be placed")))
  end
end
M.container_at_drill = container_at_drill

-- The first container item held (a wooden chest first), else one the engineer can craft: for `place` with output = "chest".
local function chest_item(e)
  local best
  for name, item in pairs(prototypes.item) do
    local r = item.place_result
    if r and CONTAINERS[r.type] and not item.hidden and e.get_item_count(name) > 0 then
      if not best or name == "wooden-chest" or (best ~= "wooden-chest" and name < best) then best = name end
    end
  end
  if best then return best end
  return e.get_craftable_count("wooden-chest") > 0 and "wooden-chest" or nil
end

kinds.place = {
  start = function(rec, args)
    local item = prototypes.item[args.item]
    if not item then util.fail("No item called " .. tostring(args.item) .. "." .. util.did_you_mean(args.item)) end
    if not item.place_result then util.fail("'" .. tostring(args.item) .. "' can't be placed") end
    -- The same building already there: say so first (before walking all the way), so it's used, not rebuilt.
    local existing = rec.entity.surface.find_entities_filtered{name = item.place_result.name,
      position = {x = args.x, y = args.y}, radius = 0.9}[1]
    if existing then
      util.fail("A " .. existing.name .. " is already at " .. serpent.line(util.pos(existing.position)) ..
        ". Use that one (insert fuel or ingredients, take its output) or pick another spot")
    end
    -- None on hand but craftable from the inventory: craft one first, like a player's build would.
    -- Short of ingredients mined by hand (wood for a chest, stone for a furnace), it mines them first.
    local e = rec.entity
    local craft_first, to_gather = false, nil
    if e.get_item_count(args.item) == 0 then
      local recipe = e.force.recipes[args.item]
      if not (recipe and recipe.enabled and util.crafted_by(recipe, e.prototype.crafting_categories)) then
        local labs = item.place_result.type == "lab" and util.makeable_labs(e.force, e.surface) or {}
        util.fail("No " .. args.item .. " in inventory" .. (recipe and not recipe.enabled and ", and it isn't researched yet" or "") ..
          (#labs > 0 and ("; the lab this planet can make is " .. table.concat(labs, ", ")) or ""))
      end
      craft_first = true
      if e.get_craftable_count(args.item) == 0 then
        local missing, raw = {}, {}
        for _, i in ipairs(recipe.ingredients) do
          local have = e.get_item_count(i.name)
          if have < i.amount then
            missing[#missing + 1] = i.name .. " (have " .. have .. ", need " .. i.amount .. ")"
            if i.type == "item" and #sources_of(i.name) > 0 then raw[#raw + 1] = {item = i.name, count = i.amount} end
          end
        end
        if #raw < #missing then
          util.fail("No " .. args.item .. " in inventory, and crafting one needs " .. table.concat(missing, ", ") .. " (see recipes)")
        end
        to_gather = raw
      end
    end
    if args.recipe ~= nil then
      local recipe = rec.entity.force.recipes[args.recipe]
      if item.place_result.type ~= "assembling-machine" then util.fail(args.item .. " doesn't take a recipe") end
      if not recipe then util.fail("Unknown recipe " .. tostring(args.recipe)) end
      if not recipe.enabled then util.fail(args.recipe .. " isn't researched yet") end
    end
    local direction = util.direction_arg(args.direction)
    local note
    -- Inside an agricultural tower's planting area (any force's, the owner's too): anything but logistics
    -- (site.LOGISTICS, a chest next to the tower) refused before walking or clearing anything, with a spot
    -- outside it. A tower itself: how many of its cells can be planted.
    -- A chest asked for near one of the engineer's own drills (at the tool boundary only: `snap`, set by tools.place; a planner's chests pass exact):
    -- on the drill's output tile when that is free and near. The planting-area rules below are checked at that final tile.
    local snap_at, snap_note, snap_drill
    if args.snap and not args.exact and CONTAINERS[item.place_result.type] then
      snap_at, snap_note, snap_drill = container_at_drill(rec, item.place_result, {x = args.x, y = args.y})
    end
    local at, dir4 = snap_at or snapped(item.place_result, args, direction), util.direction_index(direction) or 0
    local own_tower = goals.loop_tower(rec, item.place_result.name, at)
    local refusal, taken = site.tower_refusal(e.surface, e.force, item.place_result.name, at, dir4,
      (args.farm_chest or own_tower) and site.FARM_ADJACENT or nil, own_tower)
    if refusal then util.fail(refusal) end
    -- (Logistics may stand in a planting area: said what it costs.)
    if taken > 0 then note = "this takes " .. taken .. " planting cell" .. (taken > 1 and "s" or "") .. " of an agricultural tower" end
    if item.place_result.type == "agricultural-tower" then
      -- With a known seed (the farm's, or the one kind held that it takes) only that seed's ground counts.
      local tower = item.place_result.name
      local seed = site.known_seed(e, tower, args.seed)
      local plant = seed and site.seed_plant(tower, seed)
      local n, total = site.plantable(e.surface, tower, at, plant and {plant = plant} or nil)
      if n == 0 then
        local needs = plant and site.needs(plant)
        util.fail("None of the " .. total .. " cells around " .. serpent.line(util.pos(at)) .. " can be planted" ..
          (seed and (" with " .. seed) or "") .. (needs and (" (" .. needs .. ", or the cells hold water or buildings)")
            or " (wrong ground, water or buildings in them)") .. "; place the tower where the ground around it is open" ..
          (needs and " and of that kind" or ""))
      end
      note = n .. " of " .. total .. " cells plantable" .. (seed and (" for " .. seed) or "")
    end
    if item.place_result.type == "mining-drill" then
      local problem
      problem, note = check_drill_spot(rec.entity, item.place_result, snapped(item.place_result, args, direction), direction)
      if problem then util.fail(problem) end
    end
    -- A drill with `output = "chest"`: the chest goes in with it, at its drop position (chosen once it stands). One held or makeable now.
    local out_chest
    if args.output ~= nil then
      if args.output ~= "chest" then util.fail("output can only be \"chest\" (a chest placed with the drill, at its output)") end
      if item.place_result.type ~= "mining-drill" then util.fail("output = \"chest\" is for placing a mining drill") end
      out_chest = chest_item(e)
      if not out_chest then util.fail("A chest goes with the drill, and none is held or makeable: craft or get one first") end
      if e.get_item_count(out_chest) == 0 then craft_one(rec, out_chest) end
    end
    if snap_note then note = (note and (note .. ". ") or "") .. snap_note end
    -- A lab one gap (a tile) from a lab of this force, in a row or a column: packs pass from one to the next by an inserter in the gap, so only
    -- the first needs packs put into it. Said with the spot and the direction, when no inserter is there yet.
    if item.place_result.type == "lab" then
      for _, other in ipairs(e.surface.find_entities_filtered{type = "lab", force = e.force, position = at, radius = 6}) do
        local dx, dy = at.x - other.position.x, at.y - other.position.y
        local vertical = math.abs(dx) < 0.1 and math.abs(math.abs(dy) - 4) < 0.1
        if vertical or (math.abs(dy) < 0.1 and math.abs(math.abs(dx) - 4) < 0.1) then
          local mid = {x = (at.x + other.position.x) / 2, y = (at.y + other.position.y) / 2}
          if #e.surface.find_entities_filtered{type = "inserter", position = mid, radius = 0.4} == 0 then
            local side = vertical and (dy > 0 and "north" or "south") or (dx > 0 and "west" or "east")
            local hint = "it stands one gap from the " .. other.name .. " at " .. serpent.line(util.pos(other.position)) .. ": place an inserter at " ..
              serpent.line(util.pos(mid)) .. " with direction " .. side .. " (it picks up on that side, from that lab) to pass science packs on to this one, " ..
              "and put packs only into the first lab"
            note = (note and (note .. "; ") or "") .. hint
          end
          break
        end
      end
    end
    if craft_first and not to_gather then craft_one(rec, args.item) end
    -- Where the game will really put it, so stepping out of the way checks the right spot.
    return {item = args.item, entity = item.place_result.name, position = at, recipe = args.recipe, own_tower = own_tower, snap_drill = snap_drill and snap_drill.unit_number or nil,
      direction = direction, belt_type = args.belt_type, note = note, to_gather = to_gather, guard = args.guard, out_chest = out_chest,
      describe = ((to_gather and "getting what a " .. args.item .. " needs, then placing it") or "placing " .. args.item) ..
        (item.place_result.type == "agricultural-tower" and note and (" (" .. note .. ")") or "")}
  end,
  tick = function(rec, job)
    local e = rec.entity
    if job.to_gather then
      if not gathered(rec, job) then return nil end
      local nxt = table.remove(job.to_gather, 1)
      if nxt then
        start_gathering(rec, job, nxt.item, nxt.count, job.position)
        return nil
      end
      job.to_gather = nil
      if e.get_craftable_count(job.item) == 0 then util.fail("Gathered the ingredients but still can't craft " .. job.item) end
      craft_one(rec, job.item)
    end
    if job.step_aside then
      if not approach(rec, job, job.step_aside, 0.5) then return nil end
      job.step_aside = nil
    end
    if not approach(rec, job, job.position, math.max(e.build_distance - 1, 2)) then return nil end
    -- Crafted on the way (see start): wait for it.
    if e.get_item_count(job.item) == 0 then
      if e.crafting_queue_size > 0 then return nil end
      util.fail("No " .. job.item .. " in inventory")
    end
    -- (The drill's chest, when asked for, crafted on the way too.)
    if job.out_chest and e.get_item_count(job.out_chest) == 0 then
      if e.crafting_queue_size > 0 then return nil end
      util.fail("No " .. job.out_chest .. " for the drill's output")
    end
    if job.clear_until then
      if game.tick < job.clear_until then return nil end
      job.clear_until = nil
    end
    local spec = {name = job.entity, position = job.position, direction = job.direction, force = e.force,
      build_check_type = defines.build_check_type.manual}
    if not e.surface.can_place_entity(spec) and not job.cleared then
      -- Trees and rocks in the way are chopped first (taking about as long as by hand), like a player would.
      job.cleared = true
      local n = clear_nature(e, job, rec)
      if n > 0 then
        job.clear_until = game.tick + 30 * n
        return nil
      end
    end
    if not e.surface.can_place_entity(spec) then
      -- Standing on the spot blocks placement: step to a clear spot beside it once and retry.
      local spot = not job.stepped and clear_spot(e, job)
      if spot then
        job.step_aside, job.stepped, job.walk = spot, true, nil
        return nil
      end
      local blockers = {}
      for _, other in ipairs(e.surface.find_entities_filtered{position = job.position, radius = 2}) do
        -- Ore under it never blocks; naming it would only send the AI looking for another patch.
        if other.type ~= "resource" and (other ~= e or in_the_way(e, job)) then
          local what = other == e and "you (the engineer is standing there)"
            or (other.type == "character" and other.player and ("player " .. other.player.name .. " standing there"))
            or (other.type == "item-entity" and "items on the ground") or other.name
          blockers[#blockers + 1] = what .. " at " .. serpent.line(util.pos(other.position))
        end
      end
      util.fail("Can't place " .. job.item .. " there" .. (#blockers > 0 and (": blocked by " .. table.concat(blockers, ", ", 1, math.min(#blockers, 5))) or " (terrain or water)"))
    end
    -- A part of a goal's fluid line (`guard`): safe to put there now? (A player may have added a foreign endpoint, or removed
    -- the part, during the walk: goals.place_guard, set as M.place_guard by control.lua.)
    if job.guard and M.place_guard then
      local safe, why = M.place_guard(rec, job.guard)
      if not safe then util.fail("Not placing the " .. job.item .. " at " .. serpent.line(util.pos(job.position)) .. ": " .. tostring(why)) end
    end
    -- A chest that went to a drill's output tile: still that drill's, on this surface, with that output free (it may have been picked up, turned
    -- or taken by someone else during the walk).
    if job.snap_drill then
      local drill = (rec.built or {})[job.snap_drill]
      local ok = drill and own_drill(rec, drill) and tile_of(drill.drop_position).x == job.position.x and tile_of(drill.drop_position).y == job.position.y
        and not util.drill_target(drill)
      if not ok then
        util.fail("Not placed: the drill whose output tile " .. serpent.line(util.pos(job.position)) .. " this chest was snapped to changed or is gone; ask again")
      end
    end
    -- (With output = "chest" the drill is staged: made without its build events, published only once its chest stands too.)
    local placed = e.surface.create_entity{name = job.entity, position = job.position, direction = job.direction,
      force = e.force, type = job.belt_type, raise_built = not job.out_chest, create_build_effect_smoke = false}
    if not placed then
      -- Allowed because it replaces what's there, like a splitter put into a belt (a bus row laid through
      -- a slot before that slot was taken): replaced the way a player would, the belt back in the inventory.
      local group = prototypes.entity[job.entity].fast_replaceable_group
      for _, other in ipairs(group and e.surface.find_entities_filtered{position = job.position, radius = 1, force = e.force} or {}) do
        if other.prototype.fast_replaceable_group == group then
          placed = e.surface.create_entity{name = job.entity, position = job.position, direction = job.direction,
            force = e.force, type = job.belt_type, raise_built = true, create_build_effect_smoke = false,
            fast_replace = true, character = e, spill = false}
          break
        end
      end
    end
    if not placed then
      -- (Allowed by the check but not created: usually something it could only fast-replace is there.)
      local there = {}
      for _, other in ipairs(e.surface.find_entities_filtered{position = job.position, radius = 1}) do
        if other.type ~= "resource" then there[#there + 1] = other.name .. " at " .. serpent.line(util.pos(other.position)) end
      end
      util.fail("Placing " .. job.item .. " at " .. serpent.line(util.pos(job.position)) .. " failed"
        .. (#there > 0 and (": " .. table.concat(there, ", ", 1, math.min(#there, 5)) .. " there") or ""))
    end
    placed = util.settled(placed, e.surface, e.force, job.entity, job.position) or placed
    local staged_chest, staged_tile, staged_proto
    if job.out_chest and placed.type == "mining-drill" then
      staged_tile = tile_of(placed.drop_position)
      staged_proto = prototypes.item[job.out_chest].place_result
      local spec = {name = staged_proto.name, position = staged_tile, force = e.force}
      -- (A tree or rock on the output tile is chopped, as at any building's own spot.)
      if e.get_item_count(job.out_chest) > 0 and util.can_build(e.surface, e.force, staged_proto.name, staged_tile, 0) then
        clear_nature(e, {entity = staged_proto.name, position = staged_tile}, rec)
      end
      if e.get_item_count(job.out_chest) > 0 and e.surface.can_place_entity(spec) then
        spec.raise_built = false
        staged_chest = e.surface.create_entity(spec)
      end
      if not staged_chest then
        -- Neither goes in: the drill is taken out again (it never published anything), both items stay held.
        local at_ = serpent.line(util.pos(placed.position))
        placed.destroy()
        util.fail("Not placed: the output tile " .. serpent.line(util.pos(staged_tile)) .. " of a " .. job.entity .. " at " .. at_ ..
          " is blocked (or no chest is left), so neither the drill nor its chest went in; both are still in your inventory. Clear that tile or place the drill elsewhere")
      end
      script.raise_script_built{entity = placed}
      script.raise_script_built{entity = staged_chest}
    end
    e.remove_item({name = job.item, count = 1})
    -- What the engineer built, for keep-busy's build order (the owner's buildings are left alone).
    if placed.unit_number then
      rec.built = rec.built or {}
      rec.built[placed.unit_number] = placed
    end
    -- (A farm's tower is bound to its goal: farm.placed, set as M.on_placed by control.lua.)
    if M.on_placed then M.on_placed(rec, placed) end
    -- What a mod does for a player's build but not a script's (Obsidiax's lava heating): before the heat note.
    compat.built(placed)
    -- (And what the game does for a player's build but not a script's: "build an entity" research triggers.)
    triggers.built(rec, placed)
    local note = job.note
    local recipe_set = job.recipe ~= nil
    if job.recipe and not pcall(placed.set_recipe, job.recipe) then
      note, recipe_set = "Couldn't set recipe " .. job.recipe, false
    end
    -- (An assembling machine takes its direction only once a recipe gives it fluid boxes: create_entity leaves it facing
    -- north, so the planned direction is set now, which turns the boxes' connections as the layout planned.)
    if recipe_set and job.direction and placed.direction ~= job.direction then pcall(function() placed.direction = job.direction end) end
    -- A drill placed with output = "chest": its chest (made above) is published with it.
    if staged_chest then
      e.remove_item({name = job.out_chest, count = 1})
      if staged_chest.unit_number then
        rec.built = rec.built or {}
        rec.built[staged_chest.unit_number] = staged_chest
      end
      if M.on_placed then M.on_placed(rec, staged_chest) end
      compat.built(staged_chest)
      triggers.built(rec, staged_chest)
      note = (note and (note .. ". ") or "") .. "Its " .. staged_proto.name .. " is at its output " .. serpent.line(util.pos(staged_tile)) ..
        ": what it mines will collect there once it runs (take it from the chest)"
    end
    -- Drills and furnaces only connect when the furnace is right in front of the drill: say whether they do.
    local link = (placed.type == "mining-drill" and drill_output_note(placed))
      or (placed.type == "furnace" and furnace_input_note(placed)) or nil
    if link then note = note and (note .. ". " .. link) or link end
    local fuel = placed.get_fuel_inventory()
    -- This world's fuel (coal, Lignumis's peat, ...).
    local world_fuel = fuel and goals.fuel_item(e.surface, e.force)
    if fuel and fuel.is_empty() and placed.type == "inserter" then
      -- A burner inserter is primed with the world's fuel when held (util.PRIME_FUEL).
      local n = prototypes.item[world_fuel] and math.min(util.PRIME_FUEL, e.get_item_count(world_fuel)) or 0
      if n > 0 and fuel.can_insert({name = world_fuel, count = n}) then
        util.move_from(e, fuel, world_fuel, nil, n)
      end
    end
    if fuel and fuel.is_empty() then note = (note and (note .. ". ") or "") .. M.fuel_note(rec, placed, "to run") end
    -- Where machines freeze (Obsidiax): said when no heat source reaches it.
    if site.needs_heat(e.surface, placed.prototype) and
        not site.warm(e.surface, placed.name, placed.position, util.direction_index(placed.direction) or 0) then
      note = (note and (note .. ". ") or "") .. "It needs heat here and no heat source reaches it, so it will freeze" ..
        site.heat_help(e.surface, placed.position) .. ". An ordinary furnace or boiler doesn't heat nearby buildings" ..
        (#site.heaters() == 0 and "; build a heat source such as a heating tower" or "")
    end
    return {placed = placed.name, position = util.pos(placed.position), recipe = recipe_set and job.recipe or nil, note = note}
  end,
}

local PICKUP_TICKS = 10 * 60

kinds.pickup = {
  start = function(rec, args)
    -- Not wreckage: a destroyed building's remnants are a corpse, which a character can't mine.
    local target = entity_at(rec.entity.surface, {x = args.x, y = args.y}, function(entity)
      return entity.type ~= "resource" and entity.type ~= "corpse" and entity.minable
    end)
    if not target then util.fail("Nothing to pick up at " .. serpent.line({args.x, args.y})) end
    return {target = target, name = target.name, unit = target.unit_number, describe = "picking up " .. target.name}
  end,
  tick = function(rec, job)
    local e = rec.entity
    if not job.target.valid then
      engineer.halt(rec)
      compat.removed(job.unit) -- (a mod's helper entities for it, like Obsidiax's heater)
      return {picked_up = job.name}
    end
    if job.target.type == "character-corpse" then
      -- (A character's corpse is taken whole in one tick, not mined for seconds.)
      if rec.corpse and rec.corpse.entity == job.target then
        local got = M.grab_corpse(rec)
        if got then return {picked_up = job.name, recovered = got.recovered, inventory = got.inventory} end
      end
      if approach(rec, job, job.target.position, e.reach_distance - 1) then
        local before = e.get_main_inventory().get_item_count()
        if e.mine_entity(job.target, true) then
          if M.corpse_grabbed then pcall(M.corpse_grabbed, rec) end
          return {picked_up = job.name, recovered = e.get_main_inventory().get_item_count() - before}
        end
      end
      return nil
    end
    if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
    -- Picking up takes a second or two; one that never finishes would hold up everything else.
    job.since = job.since or game.tick
    if game.tick - job.since > PICKUP_TICKS then
      -- Say what actually went wrong, so a pickup that keeps failing can be told apart from a full inventory.
      local free = e.get_main_inventory().count_empty_stacks()
      local selected = e.selected
      local why = free == 0 and "the inventory is full"
        or (selected ~= job.target and ("the engineer was selecting " .. (selected and selected.name or "nothing") .. " instead"))
        or ("mining got " .. math.floor((e.character_mining_progress or 0) * 100) .. "% of the way, with " .. free .. " empty slots")
      engineer.halt(rec)
      util.fail("Couldn't pick up " .. job.name .. ": " .. why)
    end
    -- Select the target itself: by position, a tree overlapping it can be selected instead (and mined).
    e.selected = job.target
    if e.selected ~= job.target then e.update_selected_entity(job.target.position) end
    e.mining_state = {mining = true, position = job.target.position}
    return nil
  end,
}

-- `neutral`: also the map's own containers (neutral force: Obsidiax's failed engineer, crash-site chests), for
-- take only. Never another player's force, and nothing is ever inserted into a neutral one.
local function container_at(rec, args, neutral)
  local target = entity_at(rec.entity.surface, {x = args.x, y = args.y}, function(entity)
    if entity.force == rec.entity.force then return entity.get_max_inventory_index() > 0 end
    return neutral and entity.force.name == "neutral" and (entity.type == "container" or entity.type == "logistic-container")
  end)
  if not target then util.fail("No building with an inventory at " .. serpent.line({args.x, args.y})) end
  return target
end

-- One explicit pickup for this order only. A refuelling mine measures progress from
-- its starting inventory, so a partial pickup naturally leaves only the rest to mine.
local function direct_ok(rec, chest, destination)
  local e = rec.entity
  return chest and chest.valid and chest.type == "container" and chest ~= destination
    and chest.force == e.force and chest.surface == e.surface and not siblings(rec, chest) and not goals.fuel_chest(chest)
end

-- What a marked chest can give: take_out moves normal quality only.
local function markable(chest, item)
  return chest.get_item_count{name = item, quality = "normal"}
end

function M.clear_direct(rec)
  if rec.job then rec.job.direct = nil end
  if rec.starter then rec.starter.direct = nil end
  if rec.held_order then rec.held_order.direct = nil end
end

function M.direct_supply(rec, player, x, y, surface)
  if player.index ~= rec.owner then return "Only the owner can direct a pickup." end
  if not x then M.clear_direct(rec); return "Supply pickup off." end
  local st = rec.starter
  local job = rec.held_order or rec.job
  local order = st and st.order or job
  local mine = rec.job
  mine = mine and mine.kind == "mine" and ((mine.auto and (mine.auto.held_order or mine.auto.starter_order))
      or (not st and not rec.held_order and mine.named))
    and not mine.targets and mine.item and mine or nil
  if not order or ((order.kind ~= "insert" and order.kind ~= "give" or order.auto) and order ~= mine) then
    return "No pending give, insert or counted gathering job."
  end
  local args = st and order.args or order
  local holder = st or job
  local e = rec.entity
  if not (e and e.valid and player.force == e.force and surface == e.surface.name) then
    return "Mark a chest on the engineer's surface and force."
  end
  local destination = order.kind == "insert" and job and not st and job.target or nil
  if st and order.kind == "insert" then
    local ok, target = pcall(container_at, rec, args)
    if not ok then return "The insert destination is gone." end
    destination = target
  end
  local chest = e.surface.find_entities_filtered{position = {x, y}, type = "container", force = e.force, limit = 1}[1]
  if not direct_ok(rec, chest, destination) then return "Mark a plain chest, not the destination or a protected chest." end
  if mine and markable(chest, mine.item) > 0 and mine.start_count + mine.wanted > e.get_item_count(mine.item) then
    holder.direct = nil
    holder, args = mine, mine
  elseif not args.count or markable(chest, args.item) == 0 or args.count - (args.done or 0) <= e.get_item_count(args.item) then
    return "The marked chest has nothing needed for this order."
  elseif job and not st and job.making then
    local making = job.making
    if making.results[#making.results] and making.results[#making.results].given then return "Already delivered." end
    if markable(chest, args.item) < args.count - e.get_item_count(args.item) then
      return "A make plan is already running. Mark a chest covering the remaining order, or let the plan finish."
    end
  end
  if mine and holder ~= mine then mine.direct = nil end
  holder.direct = {chest = chest, item = args.item, destination = destination, owner = player.index}
  return "One pickup of " .. args.item .. " from the marked chest for this order."
end

-- true while walking. Check the cheap conditions en route; recheck protections
-- at the actual transfer. An inaccessible or emptied source never fails the order.
function M.direct_tick(rec, job, holder, target)
  local d, e = holder.direct, rec.entity
  local chest = d.chest
  local need = target - e.get_item_count(d.item)
  -- The order this pickup serves: the starter's or the held one for their own mine, else the holder itself.
  local auto = holder.auto
  local pending = (auto and auto.starter_order and rec.starter) or (auto and auto.held_order and rec.held_order) or holder
  if pending.task and M.task_running and not M.task_running(rec, pending.task) then need = 0 end
  if need > 0 and d.owner == rec.owner and chest.valid and chest.surface == e.surface and chest.force == e.force
      and markable(chest, d.item) > 0 then
    if not d.started then
      engineer.halt(rec)
      local sub = job.making and job.making.current or job
      job.walk, sub.walk = nil, nil
      if sub.gather then sub.gather.walk = nil end
      d.started = game.tick
    end
    local ok, arrived = pcall(approach, rec, job, chest.position, e.reach_distance - 0.5, true)
    if ok and not arrived and game.tick - d.started < 3 * 60 * 60 then return true end
    local destination = d.destination
    if ok and arrived and rec.starter and rec.starter.order.kind == "insert" then
      local found, target_entity = pcall(container_at, rec, rec.starter.order.args)
      destination = found and target_entity or chest -- No destination: no withdrawal.
    end
    if ok and arrived and util.distance(e.position, chest.position) <= e.reach_distance
        and (not destination or destination.valid) and direct_ok(rec, chest, destination)
        and (not job.making or markable(chest, d.item) >= need) then
      local taken = take_out(e, chest, d.item, math.min(need, markable(chest, d.item)), "normal")
      local mine = job.kind == "mine" and job or job.gather
      if mine and taken > 0 then mine.from_mark = (mine.from_mark or 0) + taken end
    end
  end
  holder.direct, job.walk = nil, nil
  engineer.halt(rec)
  return false
end

-- Don't discard a partial nested make, or interrupt a queued craft. A full
-- pickup can replace its remaining steps before their final handover.
function M.order_pickup(rec, job)
  if job.making and rec.entity.crafting_queue_size > 0 then
    engineer.halt(rec) -- (nothing steers it this tick: it would walk on)
    return true
  end
  local remaining = job.count - (job.done or 0)
  if M.direct_tick(rec, job, job, remaining) then return true end
  if rec.entity.get_item_count(job.item) >= remaining then
    job.making, job.gather, job.collect, job.stock = nil, nil, nil, nil
  end
  return false
end

kinds.order_supply = {
  start = function() return {describe = "collecting from the marked chest for your order"} end,
  tick = function(rec, job)
    local st = rec.starter
    if st and st.direct and not M.direct_tick(rec, job, st, st.order.args.count) then
      st.supplied = rec.entity.get_item_count(st.order.args.item) >= st.order.args.count
    end
    if not st or not st.direct then return {finished = true} end
  end,
}

-- Fuel put without a count into these burners fills their slot to this much, not everything held (a tower
-- took all the peat, and nothing was left for upkeep).
local FUEL_DEFAULT = 10
local SMALL_BURNERS = {["agricultural-tower"] = true, ["mining-drill"] = true, inserter = true}

kinds.insert = {
  start = function(rec, args)
    if not prototypes.item[args.item] then util.fail("No item called " .. tostring(args.item) .. "." .. util.did_you_mean(args.item)) end
    local target = container_at(rec, args)
    -- (A goal's own chest by unit number: one put there since by someone else isn't written to.)
    if args.expect_unit and target.unit_number ~= args.expect_unit then
      util.fail("The " .. target.name .. " at " .. serpent.line({args.x, args.y}) .. " isn't the one the goal built, so nothing is put into it")
    end
    -- A coal drill fueled with anything else can't take the coal its partner mines (the loop jams), and wood
    -- is for poles: drills burn coal or the world's own fuel (goals.fuel_item; Lignumis: peat). Only a drill
    -- that fuel doesn't burn in (a modded burner) takes another: what reach.fuel_for finds for it, or any
    -- fuel its burner takes but wood.
    local world_fuel = target.type == "mining-drill" and goals.fuel_item(target.surface, target.force)
    local burner = world_fuel and reach.burner(target.prototype)
    local own = burner and burner.fuel_categories and not reach.burns(burner, world_fuel)
      and reach.fuel_for(target.prototype, target.surface, target.force) or nil
    local fits = own and (args.item == own or (args.item ~= "wood" and reach.burns(burner, args.item)))
    local accepted = own or world_fuel
    if world_fuel and args.item ~= "coal" and args.item ~= world_fuel and not fits and prototypes.item[args.item].fuel_value > 0 then
      util.fail("Fuel this drill with " .. accepted .. " only, not " .. args.item ..
        " (a drill holding it can't store what it mines, and wood is for power poles). Mine a few " .. accepted ..
        " by hand if you have none")
    end
    -- An assembling machine standing empty is set to another recipe first when asked (`recipe`: a hand-fed foundry changing from one
    -- bacteria to the next).
    if args.recipe and target.type == "assembling-machine" then
      local current = target.get_recipe()
      if (not current or current.name ~= args.recipe) and target.get_output_inventory().is_empty()
          and target.get_inventory(defines.inventory.crafter_input).is_empty() and not target.is_crafting() then
        pcall(target.set_recipe, args.recipe)
      end
    end
    local job = {target = target, item = args.item, count = args.count, describe = "putting " .. args.item .. " into " .. target.name}
    local have = rec.entity.get_item_count(args.item)
    -- With base_supply's setting on: the engineer's own buildings, then the force's production (never the
    -- building it's putting them into), then the rest is planned (M.stock_stage).
    if args.count and have < math.min(args.count, INSERT_BATCH)
        and (base_supply.on() or #M.allowed_chests(rec, args.item, target.unit_number) > 0) then
      M.stock_stage(rec, job, args.item, math.min(args.count, INSERT_BATCH), args.drills_ready, target.unit_number)
      job.plan_args = {x = args.x, y = args.y, item = args.item, count = args.count, drills_ready = args.drills_ready}
      job.describe = "taking " .. args.item .. " from the base for the " .. target.name
      return job
    end
    M.insert_plan(rec, job, args)
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    if not job.target.valid then util.fail("The building is gone") end
    if job.direct and M.order_pickup(rec, job) then return nil end
    if job.stock then
      if not M.stock_done(rec, job) then return nil end
      M.insert_plan(rec, job, job.plan_args)
      return nil
    end
    if job.making then
      if not kinds.steps.tick(rec, job.making) then return nil end
      job.making, job.walk = nil, nil
    end
    return M.insert_tick(rec, job)
  end,
}

-- Why a building takes no `item`, as a sentence to append: a chest that is full, an ammo slot that takes other ammo categories only.
function M.refusal_why(target, item)
  local inv = target.get_inventory(defines.inventory.chest)
  if inv then
    local used = 0
    for i = 1, #inv do if inv[i].valid_for_read then used = used + 1 end end
    if #inv - used <= 0 or not inv.can_insert({name = item, count = 1}) then
      return ": it is full (" .. used .. " of " .. #inv .. " slots used)"
    end
  end
  local ammo = target.get_inventory(defines.inventory.turret_ammo) or target.get_inventory(defines.inventory.artillery_turret_ammo)
    or target.get_inventory(defines.inventory.artillery_wagon_ammo)
  local category = prototypes.item[item].ammo_category
  if ammo then
    local ok, ap = pcall(function() return target.prototype.attack_parameters end)
    local cats = {}
    for _, c in ipairs(ok and ap and (ap.ammo_categories or {ap.ammo_category}) or {}) do cats[#cats + 1] = c end
    if #cats == 0 then
      -- (An artillery turret's gun isn't in its attack parameters: the shells are its ammo.)
      cats[1] = target.type:find("artillery") and "artillery-shell" or "its own"
    end
    return ": its ammo slots take " .. table.concat(cats, ", ") .. " ammo" .. (category and (", not " .. category.name) or ", and this isn't ammo")
  end
  return ""
end

-- The one source rule for what the engineer may take from containers when it needs an item (insert, give, fuel, and defense's arm fetch),
-- besides its own buildings (which the setting's own tier already covers): the chests the owner gave a role in memory (kit,
-- build, storage, ammo); and every container of the force within PING_CHEST_RADIUS of a spot the owner pinged in the current request
-- (marks.current) or, for the arming and combat callers (`recall`) when the request has none, the owner's own pings of the last five minutes (marks.recalled), whatever the setting `ai-engineer-use-force-production` says: those the owner pointed at are theirs to give. Never the
-- base's production otherwise. `item`: only those holding it; `exclude`: a unit number left out. Nearest first.
local PING_CHEST_RADIUS = 4
-- A ping or a kit chest names the whole group of chests there: the containers touching one another (flood fill from each one within
-- PING_CHEST_RADIUS of the spot), at most GROUP_MAX of them and GROUP_REACH tiles from where it starts.
M.GROUP_MAX, M.GROUP_REACH = 64, 16
local CONTAINER_TYPES = {"container", "logistic-container"}

-- The containers of `seed`'s force touching `seed`, and those touching them, nearest `seed` first (deterministic: by distance, then unit).
function M.chest_group(seed)
  if not (seed and seed.valid and seed.unit_number) then return {} end
  local surface, force, origin = seed.surface, seed.force, seed.position
  local out, seen = {seed}, {[seed.unit_number] = true}
  local head = 1
  while out[head] and #out < M.GROUP_MAX do
    local box = out[head].bounding_box
    head = head + 1
    local found = surface.find_entities_filtered{force = force, type = CONTAINER_TYPES, area = {
      left_top = {x = box.left_top.x - 0.6, y = box.left_top.y - 0.6}, right_bottom = {x = box.right_bottom.x + 0.6, y = box.right_bottom.y + 0.6}}}
    table.sort(found, function(a, b) return (a.unit_number or 0) < (b.unit_number or 0) end)
    for _, c in ipairs(found) do
      if c.unit_number and not seen[c.unit_number] and #out < M.GROUP_MAX and util.distance(c.position, origin) <= M.GROUP_REACH then
        seen[c.unit_number] = true
        out[#out + 1] = c
      end
    end
  end
  return out
end

-- The chests a spot at `pos` names: those within PING_CHEST_RADIUS of it, each with the group touching it (never a chest further off: a
-- point named in a message 6 tiles from some chest of the base's production doesn't make that chest the owner's to give).
local function chests_at(surface, force, pos)
  local near = surface.find_entities_filtered{position = pos, radius = PING_CHEST_RADIUS, force = force, type = CONTAINER_TYPES}
  table.sort(near, function(a, b)
    local da, db = util.distance(pos, a.position), util.distance(pos, b.position)
    if da ~= db then return da < db end
    return (a.unit_number or 0) < (b.unit_number or 0)
  end)
  local out = {}
  for _, c in ipairs(near) do
    for _, g in ipairs(M.chest_group(c)) do out[#out + 1] = g end
  end
  return out
end

function M.allowed_chests(rec, item, exclude, recall)
  local e = rec.entity
  local surface = e.surface
  local seen, out = {}, {}
  local function add(c)
    if c and c.valid and c.unit_number and not seen[c.unit_number] and c.unit_number ~= exclude and c.force == e.force and c.surface == surface
        and (c.type == "container" or c.type == "logistic-container") and (not item or c.get_item_count(item) > 0) and not goals.fuel_chest(c) then
      seen[c.unit_number] = true
      out[#out + 1] = c
    end
  end
  for _, role in ipairs({"kit", "build", "storage", "ammo"}) do
    for _, c in ipairs(memory.chests(rec, role)) do
      add(c)
      -- (The kit chest brings its neighbours: the gear is kept in a row of chests.)
      if role == "kit" then for _, g in ipairs(M.chest_group(c)) do add(g) end end
    end
  end
  -- The pings of this request and the owner's own of the last five minutes ("arm from that chest", said after the ping).
  local spots = marks.current(rec.id)
  -- (Only the arming and combat sourcing - arm, clear, the kit, vehicles, artillery - look back, and only when this request has no ping of its
  -- own: a chest pinged earlier as a destination ("put iron here") never becomes the source of an unrelated insert or give.)
  if recall and #spots == 0 then for _, p in ipairs(marks.recalled(rec)) do spots[#spots + 1] = p end end
  for _, p in ipairs(spots) do
    if p.surface == surface.name then
      for _, c in ipairs(chests_at(surface, e.force, {x = p.x, y = p.y})) do add(c) end
    end
  end
  table.sort(out, function(a, b)
    local da, db = util.distance(e.position, a.position), util.distance(e.position, b.position)
    if da ~= db then return da < db end
    return a.unit_number < b.unit_number
  end)
  return out
end

-- (base_supply on) An order's stock stage: what's short of `target` held is collected from the engineer's
-- own buildings (only what's ready for a big order that drills should make), then an errand to the force's
-- production; `exclude` (a unit number) is never taken from. Then, once the base has been looked through,
-- the order plans only what's still short.
function M.stock_stage(rec, job, item, target, drills_ready, exclude)
  local have = rec.entity.get_item_count(item)
  local list = base_supply.on() and machines_with(rec, item, nil, exclude) or {}
  -- (The chests the owner pointed at or gave a role, whatever the setting: M.allowed_chests.)
  local given = {}
  for _, m in ipairs(list) do given[m.unit_number] = true end
  job.allowed = {}
  for _, c in ipairs(M.allowed_chests(rec, item, exclude)) do
    job.allowed[c.unit_number] = true
    if not given[c.unit_number] then list[#list + 1] = c end
  end
  job.collect = #list > 0 and list or nil
  job.no_wait = M.big_order(rec, item, target - have, drills_ready) or nil
  job.stock = {item = item, target = target, exclude = exclude}
end

function M.stock_done(rec, job)
  local st = job.stock
  if job.collect and not collected(rec, job, st.target) then return false end
  st.supply = st.supply or supply_errand(rec, st.item, st.target, {exclude = st.exclude})
  if not supply_done(rec, job, st.supply) then return false end
  st.since = st.since or game.tick
  if not base_ready(rec, st.since) then return false end
  job.from_base = supply_report(st.supply)
  job.stock, job.walk, job.no_wait = nil, nil, nil
  engineer.halt(rec)
  return true
end

-- The rest of insert's start: what isn't held is mined, made, or waits for drills.
function M.insert_plan(rec, job, args)
  local target = job.target
  local have = rec.entity.get_item_count(args.item)
  do
    if args.count and start_gathering(rec, job, args.item, math.min(args.count, INSERT_BATCH), target.position) then
      job.describe = "getting " .. args.item .. " for the " .. target.name
    elseif args.count and have < args.count then
      -- Plates, bricks or anything hand-crafted: made as give makes them ("put 100 plates in a chest").
      local steps, why, ores = M.make_steps(rec, args.item, math.min(args.count, INSERT_BATCH), nil, args.drills_ready, target.unit_number)
      if steps then
        table.remove(steps) -- the give: these go into the building instead
        job.making = kinds.steps.start(rec, {steps = steps})
        job.making.label = "Making " .. args.count .. " " .. args.item .. " for the " .. target.name
        job.describe = "making " .. args.item .. " for the " .. target.name
      elseif ores then
        M.wait_for_drills(rec, why, ores, {kind = "insert", args = {x = args.x, y = args.y, item = args.item, count = args.count}})
      elseif have == 0 then
        util.fail("No " .. args.item .. " in inventory, and you can't make it here: " .. why)
      end
    elseif have == 0 then
      util.fail("No " .. args.item .. " in inventory")
    end
  end
end

-- Insert's delivery, once what's taken from the base and what's made are in hand.
function M.insert_tick(rec, job)
  local e = rec.entity
  do
    if not gathered(rec, job) then return nil end
    if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
    local done = job.done or 0
    local have = e.get_item_count(job.item)
    local count = math.min(job.count and (job.count - done) or have, have)
    local slot = not job.count and SMALL_BURNERS[job.target.type] and job.target.get_fuel_inventory()
    local filled = false
    if slot and count > 0 and slot.can_insert({name = job.item, count = 1}) then
      local room = math.max(FUEL_DEFAULT - slot.get_item_count(job.item), 0)
      if room == 0 then
        util.fail(job.target.name .. " already holds " .. slot.get_item_count(job.item) .. " " .. job.item .. "; give count to put more")
      end
      filled, count = count > room, math.min(count, room)
    end
    -- An inserter takes fuel only into its fuel slot: LuaEntity.insert put it in the inserter's hand, which dropped
    -- it into the chest it serves (wood in a farm's chest).
    local into = job.target.type == "inserter" and job.target.get_fuel_inventory() or job.target
    if into ~= job.target and count > 0 and not into.can_insert({name = job.item, count = 1}) then
      local held = into.get_contents()[1]
      util.fail(job.target.name .. " won't take " .. job.item .. (held and (": its fuel slot holds " .. held.name) or ": it isn't fuel it burns"))
    end
    -- (Each item as it is: its durability, spoilage and tags go with it.)
    local inserted = count > 0 and util.move_from(e, into, job.item, nil, count) or 0
    if inserted > 0 and goals.farm_inserted then goals.farm_inserted(rec, job.target, job.item, inserted) end
    -- A furnace still smelting with no room left: wait for room, as a player feeding it would (a batch of
    -- ore for one furnace can arrive before the last batch is smelted).
    if inserted > 0 or not job.progress_at then job.progress_at = game.tick end
    if inserted < count and job.target.type == "furnace" and job.target.is_crafting()
      and game.tick - job.progress_at < 30 * 60 then
      job.done = done + inserted
      return nil
    end
    -- Fuel into a burner whose fuel slot is already full of it: nothing to add, the machine has what it needs (not a failure a build
    -- order would then repeat for good).
    local fuel_slot = done + inserted == 0 and count > 0 and job.target.get_fuel_inventory()
    if fuel_slot and fuel_slot.get_item_count(job.item) > 0 and not fuel_slot.can_insert({name = job.item, count = 1}) then
      return {inserted = 0, item = job.item, into = job.target.name, full = true, from_base = job.from_base,
        note = job.target.name .. " already holds " .. fuel_slot.get_item_count(job.item) .. " " .. job.item .. ": its fuel is full"}
    end
    if done + inserted == 0 then
      util.fail(count == 0 and ("No " .. job.item .. " in inventory") or (job.target.name .. " won't accept " .. job.item .. M.refusal_why(job.target, job.item)))
    end
    job.done = done + inserted
    local full = not job.target.can_insert({name = job.item})
    -- More to go: mine the next batch and come back.
    if job.count and job.done < job.count and not full and not job.exhausted and inserted == count
      and start_gathering(rec, job, job.item, math.min(job.count - job.done, INSERT_BATCH), job.target.position) then
      job.walk = nil
      return nil
    end
    local note = short_note(job.done, job.count, job.item,
      full and "it's full" or job.exhausted and "none left nearby to mine" or "that's all you had")
    if filled then note = "That fills its fuel; you kept the rest (give count to put more)" end
    -- A burner machine given ore but no fuel just sits there.
    local fuel = job.target.get_fuel_inventory()
    if fuel and fuel.is_empty() then
      note = (note and (note .. ". ") or "") .. "It has no fuel, so it won't run: " .. M.fuel_note(rec, job.target, "too")
    else
      -- Small models set a timer to come back for the plates; take with a count already waits.
      local made = job.target.type == "furnace" and smelts_into(e.force, job.item)
      if made then
        note = (note and (note .. ". ") or "") .. "It smelts it into " .. made .. ": call take(" .. made ..
          ", count) now; it waits for the machine"
      end
    end
    return {inserted = job.done, item = job.item, into = job.target.name, mined_first = job.mined,
      now_holds = job.target.get_item_count(job.item), full = full or nil, note = note, from_base = job.from_base}
  end
end

-- Hand items to the owner, or to another player by name when the map settings let them talk to the
-- engineer: walk up to them (they may be moving) and put the items in their inventory.
-- (Also for a test's stand-in player.)
function M.present(rec, player)
  local character = player and player.connected and (player.character or player)
  if character and character.valid and character.surface == rec.entity.surface then return character end
end

local function receiver(rec, name)
  local player
  if name then
    player = util.find_player(name)
    if not player then util.fail("No player called " .. tostring(name)) end
    if not util.may_use(rec, player) then
      util.fail("You can only give items to your owner and players allowed to talk to you")
    end
  else
    player = rec.owner > 0 and game.get_player(rec.owner) or nil
  end
  -- (Who is here: their character, or, in the map editor, god, spectator or remote view where they have none, the player themself: it has
  -- a position, a surface and an insert like a character.)
  return M.present(rec, player)
end

-- The smelting recipe making `item` from something mined by hand near home (iron-plate from iron-ore), if
-- any: Obsidiax has no iron ore to smelt, so its plates aren't planned from ore.
local function smelted_from(rec, item)
  local e = rec.entity
  -- (The game's own filter: the recipes making `item`, by name for the same answer on every peer; a walk over every recipe
  -- of the force read each one's product, 3 ms.)
  local names = {}
  for name in pairs(prototypes.get_recipe_filtered{{filter = "has-product-item", elem_filters = {{filter = "name", name = item}}}}) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do
    local r = e.force.recipes[name]
    local p = r and r.prototype.main_product
    if r and r.enabled and p and p.name == item and util.crafted_by(r, SMELTING) and #r.ingredients == 1
      and reach.surface_ok(r.prototype, e.surface)
      and sources.hand_near(e.surface, r.ingredients[1].name, home_of(rec)) then return r end
  end
end

-- The raw materials (name -> count) missing to have `count` of `item`, counted as hand-crafting would use
-- them (intermediates in the inventory first), and how many times `item` itself is hand-crafted (0 when it
-- isn't: then it's one of the raw materials). With `stock` (jobs' `stocked`, base_supply on): what the
-- engineer's own buildings and the force's production hold of the item and of each intermediate is used
-- after what's held and before crafting it, partly too; the third result says how much of each
-- (name -> count) to collect.
local function raw_for(e, item, count, stock)
  local held, extra, raw, times, used = {}, {}, {}, 0, {}
  local handcraft = e.prototype.crafting_categories or {}
  local function need(name, n, top)
    if held[name] == nil then
      held[name] = e.get_item_count(name)
      extra[name] = stock and prototypes.item[name] and stock(name) or 0
    end
    local use = math.min(held[name], n)
    held[name], n = held[name] - use, n - use
    if n > 0 and extra[name] > 0 then
      local take = math.min(extra[name], n)
      extra[name], n = extra[name] - take, n - take
      used[name] = (used[name] or 0) + take
      stock(name, take)
    end
    if n <= 0 then return end
    local recipe = e.force.recipes[name]
    if recipe and recipe.enabled and util.crafted_by(recipe, handcraft) then
      local makes = recipe.products[1].amount or 1
      local t = math.ceil(n / makes)
      if top then times = t end
      for _, i in ipairs(recipe.ingredients) do need(i.name, i.amount * t) end
      held[name] = held[name] + t * makes - n
    else
      raw[name] = (raw[name] or 0) + n
    end
  end
  need(item, count, true)
  return raw, times, used
end

-- "Give me 10 iron plates" or "make me 10 magazines" with none to be had: the steps a player would take.
-- Hand-mined materials are mined; plates are smelted in furnaces of ours nearby that are free (or new ones
-- beside the engineer), two for big orders, with just the coal they burn, each plate's ore in turn fed in
-- batches as it's mined and the plates taken out as they come; then the item is hand-crafted, and a give
-- hands it over. Returns nil and why when something needed can't be mined, smelted or hand-crafted.
local SMELT_BATCH = 50 -- ore per insert: a stone furnace's input slot holds one stack of 50

-- Whether the base can supply `n` of `item`: machines and storage have that many ready, or a furnace or
-- assembler is making it, or a drill feeds a furnace or chest with it.
-- (With base_supply's setting on, what's stocked was counted already (raw_for's `stock`): only the
-- engineer's own buildings making it or fed it by a drill, like an order's starter drills, which the order
-- waits on.)
local function supplied(rec, item, n, exclude)
  local on = base_supply.on()
  local ready, busy = 0, false
  for _, m in ipairs(machines_with(rec, item, nil, exclude)) do
    ready = ready + takeable(m, item)
    busy = busy or making(m, item) ~= nil or fed_by_drill(m, item)
  end
  if on then return busy end
  return ready >= n or busy
end

-- The owner's rule: an order for more than BIG_ORDER of something gets a few drills making it, at least
-- BIG_DRILLS drill-and-furnace pairs (or drills filling chests), so it isn't one burner drill's trickle.
local BIG_ORDER, BIG_DRILLS = 50, 3

-- Furnaces and chests within SUPPLY_RADIUS that a drill feeds `item` to (one per drill pair).
local function drill_fed(e, item, fresh)
  -- (Asked several times in one decision; each asks every furnace and chest nearby whether a drill feeds it.
  -- The answer is kept 60 ticks for this engineer, surface, force and spot, so a big base costs one scan a
  -- second; `fresh`: a one-shot decision (ghost preflight) asks the game.)
  local memo
  local pos = e.position
  if not fresh then
    storage.drill_fed = storage.drill_fed or {} -- (per engineer unit number: {tick, x, y, surface, force, items})
    memo = storage.drill_fed[e.unit_number]
    if not memo or game.tick - memo.tick >= 60 or memo.x ~= pos.x or memo.y ~= pos.y
      or memo.surface ~= e.surface.index or memo.force ~= e.force.index then
      memo = {tick = game.tick, x = pos.x, y = pos.y, surface = e.surface.index, force = e.force.index, items = {}}
      storage.drill_fed[e.unit_number] = memo
      -- (Entries of engineers long gone go.)
      for unit, m in pairs(storage.drill_fed) do
        if game.tick - m.tick > 3600 then storage.drill_fed[unit] = nil end
      end
    end
    if memo.items[item] then return memo.items[item] end
  end
  -- (From the drills: one search, each asked where it drops; a furnace or chest fed by several counts once.)
  local n, seen = 0, {}
  for _, d in ipairs(e.surface.find_entities_filtered{position = e.position, radius = SUPPLY_RADIUS + 8, force = e.force, type = "mining-drill"}) do
    local m = util.drill_target(d)
    if m and m.valid and (m.type == "furnace" or m.type == "container") and not seen[m.unit_number]
      and util.distance(m.position, e.position) <= SUPPLY_RADIUS and drill_gives(m, d, item) then
      seen[m.unit_number] = true
      n = n + 1
    end
  end
  if memo then memo.items[item] = n end
  return n
end

-- Returns the steps, or nil, why and (when the base needs drills for it first) the ores to build them for.
-- `drills_ready`: the order's drills were just built for it (autopilot's M.starter), so it never asks for
-- them again: it collects from them, or ends. `exclude`: a unit number never taken from or smelted in (an
-- insert's destination). With base_supply on, what's stocked (the engineer's own buildings, the force's
-- production) of the item and its intermediates is collected first and only the rest planned.
local function make_steps(rec, item, count, player, drills_ready, exclude)
  local e = rec.entity
  local raw, times, used = raw_for(e, item, count, stocked(rec, exclude))
  local steps, smelts, missing, starter = {}, {}, {}, {}
  local names = {}
  for name in pairs(used) do names[#names + 1] = name end
  table.sort(names)
  for _, name in ipairs(names) do steps[#steps + 1] = {action = "collect", item = name, count = used[name], exclude = exclude} end
  for name, n in pairs(raw) do
    -- (Mined by hand only from what's near home: iron ore has sources on Nauvis, none on Obsidiax.)
    local minable = sources.hand_near(e.surface, name, home_of(rec))
    -- Something mined near home is mined, not smelted from something else (Lignumis's peat lies about; smelting
    -- it from stromatolite remnants took ten remnants a peat).
    local recipe = not minable and smelted_from(rec, name) or nil
    local runs = recipe and math.ceil(n / (recipe.prototype.main_product.amount or 1))
    -- What would be mined by hand for it: the ore for plates, else the item itself.
    local ore, ore_n = name, n
    if recipe then ore, ore_n = recipe.ingredients[1].name, runs * recipe.ingredients[1].amount end
    -- A big order with fewer than a few drills making it: more drills first, even if the base has some.
    local drills = n > BIG_ORDER and not by_build_order(rec) and from_patch(ore, rec) and BIG_DRILLS or 1
    local short_of_drills = drills > 1 and not drills_ready and drill_fed(e, name) < drills
    if supplied(rec, name, n, exclude) and not short_of_drills then
      steps[#steps + 1] = {action = "collect", item = name, count = n, exclude = exclude, wait = true}
    elseif (recipe or minable) and (short_of_drills or too_much_by_hand(rec, ore, ore_n)) then
      -- Plates come from a drill feeding a furnace, raw ore (or coal, stone) from a drill filling a chest.
      starter[#starter + 1] = {ore = ore, kind = recipe and "pair" or "chest", target = drills, count = ore_n}
    elseif recipe then
      smelts[#smelts + 1] = {recipe = recipe, plate = name, count = n, runs = runs}
    elseif minable then
      steps[#steps + 1] = {action = "mine", name = name, count = n}
    else
      missing[#missing + 1] = name
    end
  end
  if #missing > 0 then
    return nil, "it needs " .. table.concat(missing, ", ") .. ", which can't be mined, smelted or hand-crafted here"
  end
  if #starter > 0 then
    local names = {}
    for _, s in ipairs(starter) do names[#names + 1] = s.ore end
    -- (The drills were built for this order already: never the same drills again.)
    if drills_ready then
      return nil, "the drills built for it don't give enough " .. table.concat(names, " and ") .. " (over " .. HAND_MAX .. " would be mined by hand)"
    end
    return nil, "it takes more " .. table.concat(names, " and ") .. " than is mined by hand (over " .. HAND_MAX ..
      "), and not enough drills make it yet (a big order gets at least " .. BIG_DRILLS .. ")", starter
  end
  if #smelts > 0 then
    local plates, runs = {}, 0
    for _, s in ipairs(smelts) do
      plates[s.plate] = true
      runs = runs + s.runs
    end
    -- Hand-mining is the slow part (about 2 s an ore): a big order gets a second furnace, fed a batch at a
    -- time as the ore is mined, so the smelting keeps up instead of starting once it's all mined.
    local wanted = runs > SMELT_BATCH and 2 or 1
    local furnaces = {} -- {at, proto, stored}
    -- (Only the engineer's own furnaces outside goals' areas: another engineer's goal furnace isn't for
    -- hand-smelting, and its plates aren't taken with ours. Never the insert's destination.)
    local candidates = e.surface.find_entities_filtered{position = e.position, radius = 32, force = e.force, type = "furnace"}
    local res = base_supply.reservations(e.surface)
    local mine = {}
    for _, f in ipairs(candidates) do
      if owned(rec, f) and f.unit_number ~= exclude and not base_supply.reserved(f, res) then mine[#mine + 1] = f end
    end
    candidates = mine
    table.sort(candidates, function(a, b) return util.distance(a.position, e.position) < util.distance(b.position, e.position) end)
    for _, f in ipairs(candidates) do
      local input, output = f.get_inventory(defines.inventory.crafter_input), f.get_output_inventory()
      local free = output.is_empty()
      for _, stack in ipairs(output.get_contents()) do free = free or plates[stack.name] end
      if input.is_empty() and free and #furnaces < wanted then
        -- Fuel energy already in it: the burning item's rest and what's in its fuel slot.
        local stored = f.burner and f.burner.remaining_burning_fuel or 0
        local fuel = f.get_fuel_inventory()
        for _, stack in ipairs(fuel and fuel.get_contents() or {}) do
          stored = stored + stack.count * prototypes.item[stack.name].fuel_value
        end
        furnaces[#furnaces + 1] = {at = util.pos(f.position), proto = f.prototype, stored = stored}
      end
    end
    local name = e.get_item_count("steel-furnace") > 0 and "steel-furnace" or "stone-furnace"
    local proto = prototypes.entity[name]
    -- New ones a few tiles off (so the engineer isn't standing there), side by side.
    for dx = 3, 15, 2 do
      for _, dy in ipairs({0, 3, -3}) do
        local p = snapped(proto, {x = e.position.x + dx, y = e.position.y + dy}, defines.direction.north)
        local clear = #furnaces < wanted and e.surface.can_place_entity{name = name, position = p, force = e.force}
        for _, f in ipairs(furnaces) do
          if math.abs(f.at.x - p.x) < 2.5 and math.abs(f.at.y - p.y) < 2.5 then clear = false end
        end
        if clear then
          furnaces[#furnaces + 1] = {at = p, proto = proto, stored = 0}
          steps[#steps + 1] = {action = "place", item = name, x = p.x, y = p.y}
        end
      end
    end
    if #furnaces == 0 then return nil, "there's no room nearby for a furnace" end
    -- Just the fuel the smelting burns (a stone furnace: 288 kJ a plate, 4 MJ a coal, so 13.9 plates each),
    -- shared between the furnaces like the ore: the fuel this world gives for it (goals.burner_fuel: coal on
    -- Nauvis, peat on Lignumis), never coal where there's none.
    for _, f in ipairs(furnaces) do
      local burner = f.proto.burner_prototype
      if burner then
        local fuel = goals.burner_fuel(f.proto, e.surface, e.force, home_of(rec))
        if not fuel then
          local ask = goals.fuel_ask(f.proto, e.surface, e.force, home_of(rec))
          return nil, "nothing here burns in a " .. f.proto.name .. (ask and (": it " .. ask) or "")
        end
        local energy = 0
        for _, s in ipairs(smelts) do energy = energy + s.runs * s.recipe.energy / #furnaces end
        local per_tick = f.proto.energy_usage or f.proto.get_max_energy_usage()
        local needed = energy / f.proto.get_crafting_speed() * 60 * per_tick / (burner.effectivity or 1)
        local n = math.ceil((needed - f.stored) / prototypes.item[fuel].fuel_value)
        if n > 0 then steps[#steps + 1] = {action = "insert", x = f.at.x, y = f.at.y, item = fuel, count = n} end
      end
    end
    -- Each plate in turn (a furnace holds one kind of ore): its ore in batches across the furnaces, then
    -- each furnace's plates taken out as they come.
    for _, s in ipairs(smelts) do
      local ore = s.recipe.ingredients[1]
      local each = s.recipe.prototype.main_product.amount or 1
      local share = {}
      local left, i = s.runs, 0
      while left > 0 do
        local batch = math.min(left, SMELT_BATCH)
        local f = furnaces[i % #furnaces + 1]
        steps[#steps + 1] = {action = "insert", x = f.at.x, y = f.at.y, item = ore.name, count = batch * ore.amount}
        share[f] = (share[f] or 0) + batch
        left, i = left - batch, i + 1
      end
      local due = s.count
      for _, f in ipairs(furnaces) do
        local n = math.min(due, (share[f] or 0) * each)
        if n > 0 then steps[#steps + 1] = {action = "take", x = f.at.x, y = f.at.y, item = s.plate, count = n} end
        due = due - n
      end
    end
  end
  if times > 0 then steps[#steps + 1] = {action = "craft", recipe = item, count = times} end
  steps[#steps + 1] = {action = "give", item = item, count = count, player = player, made = true}
  return steps
end
M.make_steps = make_steps -- for test-game (give needs a player, which a headless test has none of)

-- An order (give or insert) that needs drills first: the build order builds keep-busy's early base for it
-- (autopilot's M.starter: a drill and furnace or chest per ore, fueled for the order, and a coal loop
-- for a big one), then starts the order itself. Fails, so the AI is told now and doesn't start anything
-- else meanwhile.
local function wait_for_drills(rec, why, ores, order)
  rec.starter = {ores = ores, order = order, since = game.tick}
  local parts, big = {}, false
  for _, s in ipairs(ores) do
    local n = s.target or 1
    big = big or n > 1
    parts[#parts + 1] = (n > 1 and (n .. " drills, each with a ") or "a drill and ") .. (s.kind == "pair" and "furnace" or "chest") .. ", for " .. s.ore
  end
  -- (A coal loop only where the drills burn coal: autopilot's M.starter builds one only then.)
  local loop = big and M.starter_fuel(rec) == "coal"
  -- (`pending`: from a running job's tick this ends the job as pending, not failed: M.tick.)
  error({expected = true, pending = true, message = "Not started yet: " .. why .. ". You're building the drills for it now (" ..
    table.concat(parts, ", ") .. (loop and ", and a coal loop to fuel them" or "") .. ") with no more tool calls, then you do this " ..
    order.kind .. "; you'll get its job_done. Tell your owner in a sentence what you're building (\"I'm building a drill...\", " ..
    "never that the game or anyone else builds it) and start nothing else meanwhile"}, 0)
end
M.wait_for_drills = wait_for_drills

-- Starts making the rest of a give's items as a steps job inside it; false (and job.why, and job.ores when
-- it needs drills first) when it can't.
local function start_making(rec, job)
  local steps, why, ores = make_steps(rec, job.item, job.count, job.player, job.drills_ready)
  if not steps then
    job.why, job.ores = why, ores
    return false
  end
  job.making, job.walk = kinds.steps.start(rec, {steps = steps}), nil
  job.making.label = "Making " .. job.count .. " " .. job.item
  return true
end

-- Hand-crafting inside a steps job (give's making): queued, then done once the queue is empty.
kinds.craft = {
  start = function(rec, args)
    local e = rec.entity
    -- Collecting may have come up short (the base ran dry): as many as it can, and the give says how many.
    local count = math.min(args.count, e.get_craftable_count(args.recipe))
    if count == 0 then
      util.fail("Can't hand-craft " .. args.count .. " " .. args.recipe .. " from what's in the inventory")
    end
    triggers.update(rec)
    e.begin_crafting{recipe = args.recipe, count = count, silent = true}
    triggers.update(rec)
    return {item = args.recipe, count = count, describe = "crafting " .. count .. " " .. args.recipe}
  end,
  tick = function(rec, job)
    if rec.entity.crafting_queue_size > 0 then return nil end
    return {crafted = job.count, item = job.item}
  end,
}

kinds.give = {
  start = function(rec, args)
    if not prototypes.item[args.item] then util.fail("No item called " .. tostring(args.item) .. "." .. util.did_you_mean(args.item)) end
    local player = player_arg(rec, args.player)
    local who = player or "Your owner"
    if not receiver(rec, player) then util.fail(who .. " isn't here to take it (not in the game, or on another surface)") end
    local have = rec.entity.get_item_count(args.item)
    local job = {item = args.item, count = args.count, player = player,
      describe = "giving " .. args.item .. " to " .. (player or "you")}
    -- In order: what machines and chests nearby have, mining what's mined by hand, else making it.
    job.made, job.drills_ready = args.made, args.drills_ready
    -- With base_supply's setting on: the engineer's own buildings, then the force's production (never waiting
    -- at its machines), then the rest is planned (M.stock_stage).
    if args.count and have < args.count and not args.made
        and (base_supply.on() or #M.allowed_chests(rec, args.item) > 0) then
      M.stock_stage(rec, job, args.item, args.count, args.drills_ready)
      job.plan_args = {item = args.item, count = args.count, drills_ready = args.drills_ready}
      job.describe = "taking " .. args.item .. " from the base for " .. (player or "you")
      return job
    end
    M.give_plan(rec, job, args)
    return job
  end,
  tick = function(rec, job)
    if job.direct and M.order_pickup(rec, job) then return nil end
    if job.stock then
      if not M.stock_done(rec, job) then return nil end
      job.stocked = true
      job.describe = "giving " .. job.item .. " to " .. (job.player or "you")
      if rec.entity.get_item_count(job.item) < job.count then
        M.give_plan(rec, job, job.plan_args)
        return nil
      end
    end
    return M.give_tick(rec, job)
  end,
}

-- The rest of give's start: collected, mined, made, or drills first.
function M.give_plan(rec, job, args)
  local player = job.player
  local have = rec.entity.get_item_count(args.item)
  do
    local short = args.count and have < args.count
    -- A big order of plates or ore that too few drills make: planned (drills first), not collected now.
    local e = rec.entity
    -- (Only where drills could make it here: a patch of it, or of the ore it's smelted from, near home.)
    local big = short and not args.drills_ready and not args.made and args.count - have > BIG_ORDER
      and drill_fed(e, args.item) < BIG_DRILLS
    if big then
      local r = smelted_from(rec, args.item)
      big = from_patch(r and r.ingredients[1].name or args.item, rec)
    end
    -- (After the stock stage, the engineer's own buildings have been collected from already.)
    local collect = short and not big and not job.stocked and machines_with(rec, args.item) or {}
    local to = receiver(rec, player)
    if not to then util.fail((player or "Your owner") .. " isn't here to take it (not in the game, or on another surface)") end
    if #collect > 0 then
      job.collect = collect
      job.describe = "collecting " .. args.item .. " for " .. (player or "you")
    elseif start_gathering(rec, job, args.item, args.count or (have > 0 and have or 10), to.position) then
      job.count = job.count or 10
      job.describe = "getting " .. args.item .. " for " .. (player or "you")
    elseif short and not job.made and start_making(rec, job) then
      job.describe = "making " .. args.item .. " for " .. (player or "you")
    elseif job.ores then
      wait_for_drills(rec, job.why, job.ores, {kind = "give", args = {item = args.item, count = args.count, player = player}})
    elseif have == 0 then
      -- An item this planet can't give but another does: who can bring it (tools.lua sets import_note).
      local note = M.import_note and M.import_note(rec, args.item, tonumber(args.count) or 10)
      if note then util.fail("Can't give " .. args.item .. ": " .. note) end
      util.fail("No " .. args.item .. " in inventory or nearby, and you can't make it here: " ..
        (job.why or "there's no recipe you can hand-craft"))
    end
  end
end

-- Whether `short` more of `item` is a big order too few drills make, where drills could make it (a patch of
-- it, or of the ore it's smelted from, near home): drills first, as give_plan decides.
function M.big_order(rec, item, short, drills_ready)
  if drills_ready or short <= BIG_ORDER or drill_fed(rec.entity, item) >= BIG_DRILLS then return false end
  local r = smelted_from(rec, item)
  return from_patch(r and r.ingredients[1].name or item, rec) and true or false
end

-- Give's delivery: collecting and making first, then handing it over.
function M.give_tick(rec, job)
  local e = rec.entity
  do
    if job.making then
      local done = kinds.steps.tick(rec, job.making)
      if not done then return nil end
      local result = done.results[#done.results]
      result.made_first = true
      result.from_base = job.from_base
      return result
    end
    if not gathered(rec, job) then return nil end
    if not collected(rec, job) then return nil end
    -- Collected what there was and still short: make the rest.
    if job.count and e.get_item_count(job.item) < job.count and not job.made and not job.tried_making then
      job.tried_making = true
      if start_making(rec, job) then
        job.describe = "making the rest of the " .. job.item
        return nil
      end
      if job.ores then
        wait_for_drills(rec, job.why, job.ores, {kind = "give", args = {item = job.item, count = job.count, player = job.player}})
      end
    end
    local character = receiver(rec, job.player)
    if not character then util.fail((job.player or "Your owner") .. " left before the items could be handed over") end
    -- Re-target only when the owner has moved away from the current goal, as follow_me does.
    local goal = job.walk and job.walk.target
    if not goal or util.distance(goal, character.position) > 3 then goal = character.position end
    if not approach(rec, job, goal, 3) then return nil end
    if util.distance(e.position, character.position) > e.reach_distance then return nil end
    local have = e.get_item_count(job.item)
    local count = math.min(job.count or have, have)
    if count == 0 then util.fail("No " .. job.item .. " in inventory") end
    local given = util.move_from(e, character, job.item, nil, count)
    if given == 0 then util.fail((job.player and (job.player .. "'s") or "Your owner's") .. " inventory is full") end
    return {given = given, item = job.item, mined_first = job.mined, collected_first = job.collected, from_base = job.from_base,
      note = short_note(given, job.count, job.item, given < have and "their inventory is full" or "that's all you had and all that was ready nearby")}
  end
end

-- Walk over to the owner (or a named player) and stop there, unlike follow, which never ends.
kinds.come = {
  start = function(rec, args)
    local player = player_arg(rec, args.player)
    if not receiver(rec, player) then
      util.fail((player or "Your owner") .. " isn't here (not in the game, or on another surface)")
    end
    return {player = player, describe = "coming to " .. (player or "you")}
  end,
  tick = function(rec, job)
    local character = receiver(rec, job.player)
    if not character then util.fail((job.player or "Your owner") .. " left") end
    -- Re-target only when they've moved away from the current goal, as follow does.
    local goal = job.walk and job.walk.target
    if not goal or util.distance(goal, character.position) > 3 then goal = character.position end
    if not approach(rec, job, goal, 3) then return nil end
    if util.distance(rec.entity.position, character.position) > 4 then return nil end
    return {position = util.pos(rec.entity.position)}
  end,
}

-- Up to `count` of `item` off the belts in reach (a belt tile holds 8), as much as fits; with `only`, off that
-- belt alone (a step's `belt_only`: a belt line's fuel feeder, never the belts around it).
local function take_off_belts(e, item, count, only)
  local inv = e.get_main_inventory()
  local got = 0
  for _, belt in ipairs(only and {only} or e.surface.find_entities_filtered{type = "transport-belt", position = e.position, radius = e.reach_distance - 0.5, force = e.force}) do
    for l = 1, belt.get_max_transport_line_index() do
      local line = belt.get_transport_line(l)
      local n = math.min(line.get_item_count(item), count - got)
      if n > 0 and inv.can_insert{name = item, count = n} then
        -- (The belt's own stacks, each item's state kept; what doesn't fit stays on the belt.)
        got = got + util.move_off_line(line, inv, item, nil, n)
      end
    end
    if got >= count then break end
  end
  return got
end

local CHESTS = {container = true, ["logistic-container"] = true, ["linked-container"] = true, ["infinity-container"] = true,
  ["temporary-container"] = true, ["proxy-container"] = true}

kinds.take = {
  start = function(rec, args)
    local belt = args.item and rec.entity.surface.find_entities_filtered{position = {x = args.x, y = args.y}, type = "transport-belt"}[1]
    local target = belt or container_at(rec, args, true)
    -- (A planned source by unit number: another entity put there since isn't taken from.)
    if args.expect_unit and target.unit_number ~= args.expect_unit then
      util.fail("The " .. target.name .. " at " .. serpent.line({args.x, args.y}) .. " isn't the one planned to take from")
    end
    -- (A call from outside, tools.lua: a chest is only emptied of an item when asked with all=true.)
    if args.external and args.item and not args.count and CHESTS[target.type] then
      -- (With the corrected call: small models resent theirs unchanged.)
      local example = args.action and '{"action":"take","item":"%s","count":1,"x":%s,"y":%s}' or 'take{item="%s", count=1, x=%s, y=%s}'
      util.fail("take from a chest needs count: how many " .. args.item .. " (observe shows what it holds), e.g. " ..
        string.format(example, args.item, tostring(args.x), tostring(args.y)))
    end
    return {target = target, item = args.item, count = args.count, only = belt and args.belt_only or nil, describe = "taking from " .. target.name}
  end,
  tick = function(rec, job)
    local e = rec.entity
    if not job.target.valid then util.fail("The building is gone") end
    if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
    if job.target.type == "transport-belt" then
      local got = take_off_belts(e, job.item, job.count or 50, job.only and job.target)
      -- (A feeder tile that moved on meanwhile: nothing taken, the steps go on.)
      if got == 0 and not job.only then util.fail("No " .. job.item .. " on the belts here") end
      return {taken = {{name = job.item, count = got}}, from = "belts"}
    end
    -- Asked for more than is ready: wait while the machine is still making them.
    if job.item and job.count then
      if keep_waiting(job, job.target, job.item, job.count) then
        job.describe = "waiting for " .. job.item .. " from the " .. job.target.name
        return nil
      end
    end
    local wanted = {}
    if job.item then
      wanted[1] = {name = job.item, count = math.min(job.count or math.huge, job.target.get_item_count(job.item))}
    else
      local output = job.target.get_output_inventory() or job.target.get_inventory(defines.inventory.chest)
      for _, stack in ipairs(output and output.get_contents() or {}) do wanted[#wanted + 1] = {name = stack.name, count = stack.count, quality = stack.quality} end
    end
    local taken = {}
    for _, stack in ipairs(wanted) do
      local kept = take_out(e, job.target, stack.name, stack.count, stack.quality)
      if kept > 0 then taken[#taken + 1] = {name = stack.name, count = kept} end
    end
    if #taken == 0 then
      local blocked = job.item and output_blocked(job.target, job.item)
      -- (A container says what it does hold: the model looked chest after chest for an item none had.)
      local holds = ""
      local output = job.target.get_output_inventory() or job.target.get_inventory(defines.inventory.chest)
      if output and CHESTS[job.target.type] then
        local list = {}
        for _, st in ipairs(output.get_contents()) do list[#list + 1] = st.name .. " x" .. st.count end
        table.sort(list)
        holds = #list == 0 and " (it is empty)" or (" (it holds: " .. table.concat(list, ", ", 1, math.min(#list, 12)) .. (#list > 12 and ", ..." or "") .. ")")
      end
      util.fail("Nothing to take" .. (job.item and (" (" .. job.item .. ")") or "") .. " from the " .. job.target.name .. holds ..
        (blocked and (": its output is blocked by " .. blocked .. ", so no " .. job.item .. " can come out. Take that out first " ..
          "(take with that item's name), then it goes on")
        or (job.item and making(job.target, job.item) and (" yet: it's still making the first one; take with a count (item " ..
          job.item .. ", count N) waits for N"))
        or (job.item and short_input(job.target, job.item) and ": " .. short_input(job.target, job.item) .. ", nothing is being made")
        or ". take moves items out of a building; to put items in, use insert"))
    end
    local you_have = job.item and e.get_item_count(job.item) or nil
    local blocked = job.item and output_blocked(job.target, job.item)
    local note = job.item and short_note(taken[1].count, job.count, job.item,
      blocked and ("its output is blocked by " .. blocked .. ": take that out too and it goes on") or
      making(job.target, job.item) and "the rest are still being made there, but too slowly to wait for (check its fuel); take them later" or
      job.item and short_input(job.target, job.item) or "that's all it had")
    -- Combat gear: better armor goes on at once (not inside a steps job, which may be fetching it to give away), and `arm` is named.
    local gear
    for _, t in ipairs(taken) do
      local proto = prototypes.item[t.name]
      gear = gear or proto.type == "armor" or proto.type == "gun" or proto.place_as_equipment_result ~= nil
    end
    local wearing = gear and rec.job == job and engineer.wear_best and engineer.wear_best(rec) or nil
    -- How many it holds now: a model that took 5 bricks twice told its owner it only had 5.
    return {taken = taken, from = job.target.name, you_now_have = you_have, note = note, wearing = wearing,
      hint = gear and "To equip yourself, call defense arm: it fits the grid and loads the guns (it also fetches the rest from this chest)." or nil}
  end,
}

---------------------------------------------------------------------------
-- Ghosts (the build_ghosts tool): planned buildings and tiles of the engineer's force, from a pasted
-- blueprint or a planner mod, built like a player would: the item that places each one is got (held,
-- crafted, the engineer's own chests, gathered: autopilot's get_items through M.get_items, set by
-- tools.lua), then the ghost is revived, which keeps its direction, quality and settings (recipe, filters).
-- Only ghosts placed by the owner, a player who may talk to this engineer, or no player (last_user nil: a
-- script's or planner's ghost, or one whose player was removed from the save); never in a tower's planting
-- area, a goal's area, or where it would freeze without heat: those are reported. Each ghost is checked when
-- its turn comes (at most GHOST_CHECKS a tick), so a big blueprint never stalls a tick.

local GHOST_TYPES = {"entity-ghost", "tile-ghost"}
M.GHOST_TYPES = GHOST_TYPES
local GHOST_WAIT = 2 * 60 * 60     -- waiting this long for an item with nothing to do about it: skip its ghosts
local GHOST_TICKS = 5 * 60 * 60    -- one ghost taking longer than this (getting its item, walking): its item skipped
local GHOST_MAKING = 3 * 60 * 60   -- one job getting an item (a mine, a steps trip) running longer: its item skipped
local GHOST_JOB_TICKS = 30 * 60 * 60 -- the whole job: past this it ends with what's done (the rest left)
local GHOST_TRIES = 12             -- jobs to get an item without building any ghost of it: skipped
local GHOST_RETRY = 60             -- waiting (smelting, drills): look again this many ticks later
local GHOST_CHECKS = 20            -- ghosts checked (and skipped) at most a tick

-- Whether the engineer may build `ghost` for its owner: last_user nil (a script or planner mod's ghost, or
-- a player no longer in the save), the owner, or a player allowed to talk to this engineer (util.may_talk).
function M.ghost_allowed(rec, ghost, by_player)
  local user = ghost.last_user
  if not user then return true end
  if not by_player then return util.may_use(rec, user) end
  local index = user.index
  if by_player[index] == nil then by_player[index] = not not util.may_use(rec, user) end
  return by_player[index]
end

-- The item (name, count) that places a ghost, or nil.
function M.ghost_item(ghost)
  local place = ghost.ghost_prototype.items_to_place_this
  local first = place and place[1]
  return first and first.name, first and (first.count or 1)
end

local function ghost_foot(ghost)
  local p = ghost.position
  if ghost.type == "entity-ghost" then
    return site.footprint(ghost.ghost_prototype, p, util.direction_index(ghost.direction) or 0)
  end
  return {left_top = {x = p.x - 0.45, y = p.y - 0.45}, right_bottom = {x = p.x + 0.45, y = p.y + 0.45}}
end

-- The goal reservation the ghost is in (goals.reservation), read live, or nil.
function M.ghost_reserved(rec, ghost)
  return goals.reservation(rec, rec.entity.surface.name, ghost_foot(ghost))
end

-- Why a ghost can't be built here whatever the engineer holds (owner's intent and the planet), else nil.
-- `job.safe`: check_safe per chunk.
local function ghost_refusal(rec, job, ghost)
  if not M.ghost_allowed(rec, ghost) then return "placed by a player who can't use this engineer" end
  local e, p = rec.entity, ghost.position
  if not M.ghost_item(ghost) then return "no item places it" end
  local reserved = M.ghost_reserved(rec, ghost)
  if reserved then return reserved.why end
  if ghost.type == "entity-ghost" then
    local proto, dir = ghost.ghost_prototype, util.direction_index(ghost.direction) or 0
    if site.tower_refusal(e.surface, e.force, proto.name, p, dir) then return "in an agricultural tower's planting area" end
    if site.needs_heat(e.surface, proto) and not site.warm(e.surface, proto.name, p, dir)
        and not compat.heats(e.surface, proto.name, p) then
      return "it would freeze there: no heat source reaches it"
    end
  end
  local chunk = math.floor(p.x / 32) .. "," .. math.floor(p.y / 32)
  if job.safe[chunk] == nil then job.safe[chunk] = pcall(check_safe, rec, {x = math.floor(p.x / 32) * 32 + 16, y = math.floor(p.y / 32) * 32 + 16}) end
  if not job.safe[chunk] then return "too dangerous there (enemies)" end
end

-- `n` of `item` (normal quality) can't be had here: why (an import names who can bring it), else nil.
local function ghost_unobtainable(rec, item, n, ctx)
  local note = M.import_note and M.import_note(rec, item, n)
  if note then return note end
  local e = rec.entity
  ctx.reach = ctx.reach or reach.context(e.force, e.surface, home_of(rec))
  if not reach.makeable(ctx.reach, item) then return "no " .. item .. " to be had here (not makeable or found near home)" end
end

-- The raw materials `need` ({item = count}) takes from ore patches the starter's drills could mine
-- (jobs.from_patch), as ore: {ore = {count, plate = the item smelted from it or nil}}.
-- `stock`: jobs' `stocked` (base_supply on): what's stocked of the items and their intermediates is used
-- first.
local function patch_raw(rec, need, stock)
  local e = rec.entity
  local out = {}
  for item, count in pairs(need) do
    local raw = raw_for(e, item, count, stock)
    for name, n in pairs(raw) do
      local recipe = smelted_from(rec, name)
      local ore, ore_n = name, n
      if recipe then ore, ore_n = recipe.ingredients[1].name, math.ceil(n / (recipe.prototype.main_product.amount or 1)) * recipe.ingredients[1].amount end
      if from_patch(ore, rec) then
        local o = out[ore] or {count = 0, plate = recipe and name or nil}
        o.count = o.count + ore_n
        out[ore] = o
      end
    end
  end
  return out
end

-- The ghost job's result: what was built and what was skipped, by name (and why), plus anything left.
local function ghost_result(job, left)
  local built, skipped, waiting = {}, {}, {}
  for name, n in pairs(job.built) do built[#built + 1] = {name = name, count = n} end
  table.sort(built, function(a, b) return a.name < b.name end)
  local by = {}
  for _, s in ipairs(job.skipped) do
    local k = s.name .. "\0" .. s.why
    if not by[k] then
      by[k] = {name = s.name, count = 0, why = s.why}
      skipped[#skipped + 1] = by[k]
    end
    by[k].count = by[k].count + 1
  end
  table.sort(skipped, function(a, b)
    if a.name ~= b.name then return a.name < b.name end
    return a.why < b.why
  end)
  for name, n in pairs(job.requests) do waiting[#waiting + 1] = {name = name, count = n} end
  table.sort(waiting, function(a, b) return a.name < b.name end)
  return {built = #built > 0 and built or nil, skipped = #skipped > 0 and skipped or nil,
    items_not_delivered = #waiting > 0 and waiting or nil,
    note = (#waiting > 0 and "The blueprint also asks for items (modules, fuel) in the buildings listed under items_not_delivered: insert them" or nil),
    left = left, stopped = left and ("Stopped after " .. math.floor(GHOST_JOB_TICKS / 3600) .. " minutes; " .. left .. " ghosts left: call build_ghosts again for them") or nil,
    mined_by_hand = next(job.mined) and job.mined or nil,
    nothing_built = #built == 0 or nil}
end

-- The owner's HAND_MAX rule for a ghost job: more than that of ore, coal or stone isn't hand-mined. When the
-- items missing for all these ghosts take more and nothing in the base makes it, the drills for it come first
-- (wait_for_drills, as give and insert do), then the job starts again by itself.
function M.ghost_preflight(rec, list, center, radius, name)
  local e = rec.entity
  local need, by_player = {}, {}
  local buildable = 0
  for _, g in ipairs(list) do
    -- (Ghosts known to be refused take nothing. Only the cheap checks here, over the whole list: the rest wait their turn.
    -- An entry with no `ghost` is a plain need.)
    local ghost = g.ghost
    if g.item and (not ghost or (ghost.valid and M.ghost_allowed(rec, ghost, by_player) and not M.ghost_reserved(rec, ghost))) then
      buildable = buildable + 1
      if g.quality == "normal" then need[g.item] = (need[g.item] or 0) + g.per end
    end
  end
  for item, n in pairs(need) do
    need[item] = n - e.get_item_count(item)
    if need[item] <= 0 then need[item] = nil end
  end
  local starter = {}
  -- (With base_supply on, what the engineer's own buildings and the force's production hold of the ghosts'
  -- items and their intermediates is counted first: no drills for what's stocked.)
  for ore, o in pairs(patch_raw(rec, need, stocked(rec))) do
    local made = o.plate or ore
    if too_much_by_hand(rec, ore, o.count) and not supplied(rec, made, o.count) and drill_fed(e, made, true) == 0 then
      starter[#starter + 1] = {ore = ore, kind = o.plate and "pair" or "chest", target = 1, count = o.count}
    end
  end
  table.sort(starter, function(a, b) return a.ore < b.ore end)
  if #starter > 0 then
    local order = {x = center.x, y = center.y, radius = radius, name = name, item = "ghost buildings", count = buildable}
    local names = {}
    for _, s in ipairs(starter) do names[#names + 1] = s.ore end
    wait_for_drills(rec, "the ghosts take more " .. table.concat(names, " and ") .. " than is mined by hand (over " ..
      HAND_MAX .. ")", starter, {kind = "ghosts", args = order})
  end
end

kinds.ghosts = {
  start = function(rec, args)
    local e = rec.entity
    local center = {x = tonumber(args.x) or e.position.x, y = tonumber(args.y) or e.position.y}
    local radius = math.min(math.max(tonumber(args.radius) or 32, 1), 64)
    local found = e.surface.find_entities_filtered{position = center, radius = radius, type = GHOST_TYPES, force = e.force}
    local list = {}
    for _, ghost in ipairs(found) do
      local item, per = M.ghost_item(ghost)
      if not args.name or ghost.ghost_name == args.name or item == args.name then
        list[#list + 1] = {ghost = ghost, name = ghost.ghost_name, item = item, per = per or 1, quality = ghost.quality.name,
          d = util.distance(center, ghost.position), x = ghost.position.x, y = ghost.position.y}
      end
    end
    if #list == 0 then
      util.fail("No ghosts" .. (args.name and (" of " .. args.name) or "") .. " of your force within " .. radius ..
        " tiles of " .. serpent.line(util.pos(center)))
    end
    -- Nearest the start point first, then by name and position: the same order in every game.
    table.sort(list, function(a, b)
      if a.d ~= b.d then return a.d < b.d end
      if a.name ~= b.name then return a.name < b.name end
      if a.x ~= b.x then return a.x < b.x end
      return a.y < b.y
    end)
    for _, g in ipairs(list) do g.d, g.x, g.y = nil, nil, nil end
    -- The owner's HAND_MAX rule first (M.ghost_preflight).
    local job = {todo = list, index = 1, built = {}, skipped = {}, cant = {}, tries = {}, mined = {}, requests = {},
      safe = {}, started = game.tick,
      describe = "building " .. #list .. " ghost" .. (#list == 1 and "" or "s")}
    if not args.drills_ready then
      -- (With base_supply's setting on, the force's production is looked through before drills are
      -- ordered: while that's still being scanned, the check waits for it in the job's first ticks.)
      if base_supply.on() and not base_supply.ready(rec) then
        job.preflight = {x = center.x, y = center.y, radius = radius, name = args.name}
      else
        M.ghost_preflight(rec, list, center, radius, args.name)
      end
    end
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    if job.preflight then
      local p = job.preflight
      if base_supply.on() and not base_supply.ready(rec) and game.tick - job.started < SUPPLY_SCAN_TICKS then return nil end
      job.preflight = nil
      M.ghost_preflight(rec, job.todo, {x = p.x, y = p.y}, p.radius, p.name)
    end
    if game.tick - job.started > GHOST_JOB_TICKS then
      job.making = nil
      engineer.halt(rec)
      return ghost_result(job, #job.todo - job.index + 1)
    end
    -- Getting an item (a job from get_items): run it to its end (GHOST_MAKING at most), then look again.
    if job.making then
      local g = job.todo[job.index]
      local key = g and (g.item .. "/" .. g.quality)
      local ok, done = pcall(kinds[job.making.kind].tick, rec, job.making)
      if not ok then
        if key then job.cant[key] = "couldn't get " .. g.item .. ": " .. (type(done) == "table" and done.message or tostring(done)) end
      elseif not done and game.tick - job.making_since > GHOST_MAKING then
        if key then job.cant[key] = "getting " .. g.item .. " took over " .. math.floor(GHOST_MAKING / 3600) .. " minutes" end
        done = true
      end
      if not ok or done then
        job.making, job.walk = nil, nil
        engineer.halt(rec)
      end
      return nil
    end
    if job.retry_at and game.tick < job.retry_at then return nil end
    job.retry_at = nil
    local function skip(g, why)
      job.skipped[#job.skipped + 1] = {name = g.name, why = why}
      job.index, job.walk, job.since, job.waiting_since, job.stepped, job.step_aside, job.cleared = job.index + 1, nil, nil, nil, nil, nil, nil
      job.clear_until = nil
    end
    -- The next ghost to work on, checking (and skipping) a few a tick.
    local g
    local checks = 0
    for _ = 1, GHOST_CHECKS do
      checks = checks + 1
      g = job.todo[job.index]
      if not g then
        engineer.halt(rec)
        return ghost_result(job, nil)
      end
      if not g.ghost.valid then
        -- (Built or removed by someone else meanwhile: nothing to report.)
        job.index, job.walk, job.since = job.index + 1, nil, nil
        g = nil
      elseif not g.checked then
        local why = ghost_refusal(rec, job, g.ghost)
        if why then skip(g, why); g = nil else g.checked = true end
      elseif job.cant[g.item .. "/" .. g.quality] then
        skip(g, job.cant[g.item .. "/" .. g.quality]); g = nil
      else
        -- (Reservations are asked live: a goal may have been planned there since the check.)
        local reserved = M.ghost_reserved(rec, g.ghost)
        if reserved then skip(g, reserved.why); g = nil end
      end
      if g then break end
    end
    if not g then
      engineer.halt(rec)
      return nil
    end
    local key = g.item .. "/" .. g.quality
    job.since = job.since or game.tick
    if game.tick - job.since > GHOST_TICKS then
      job.cant[key] = "took over " .. math.floor(GHOST_TICKS / 3600) .. " minutes (getting " .. g.item .. " or getting there)"
      return nil
    end
    local ghost, per = g.ghost, g.per
    local stack = {name = g.item, quality = g.quality}
    if e.get_item_count(stack) < per then
      if e.crafting_queue_size > 0 then return nil end -- (crafting it, or something it needs)
      if g.quality ~= "normal" then
        job.cant[key] = "needs " .. g.quality .. " " .. g.item .. ", and none is held"
        return nil
      end
      -- Enough for the rest of this item's buildable ghosts (a stack at most), so a belt line isn't crafted one by one.
      -- Resume at the next entry, even through long runs of unrelated items. This count is an estimate,
      -- never permission to build: each future ghost gets its own live check when its turn comes.
      local scan, stack_size = job.want_scan, prototypes.item[g.item].stack_size
      if not scan or scan.index ~= job.index then
        scan = {index = job.index, cursor = job.index + 1, want = per}
        job.want_scan = scan
      end
      while scan.cursor <= #job.todo and scan.want < stack_size do
        if checks >= GHOST_CHECKS then
          engineer.halt(rec)
          return nil
        end
        local o = job.todo[scan.cursor]
        scan.cursor, checks = scan.cursor + 1, checks + 1
        if o.item == g.item and o.quality == "normal" and o.ghost.valid and not ghost_refusal(rec, job, o.ghost) then
          scan.want = scan.want + o.per
        end
      end
      local want = math.max(per, math.min(scan.want, stack_size))
      local have = e.get_item_count(stack)
      job.ctx = job.ctx or {}
      -- (With base_supply on, a building stocked in the engineer's own buildings or the force's production
      -- is taken from there even when it can't be made here: an imported one in an output chest.)
      -- (The engineer moved since the job began: the view of the force's production is made again, and until it's done "none
      -- in the base" would be a guess, said to the model as "can't be made". The tick waits for it, as the preflight does.)
      if base_supply.on() and not base_supply.ready(rec) then
        job.scan_since = job.scan_since or game.tick
        if game.tick - job.scan_since <= SUPPLY_SCAN_TICKS then return nil end
      end
      job.scan_since = nil
      local refusal = ghost_refusal(rec, job, ghost)
      if refusal then return skip(g, refusal) end
      local stock = stocked(rec)
      local why = not (stock and stock(g.item) >= per - have) and ghost_unobtainable(rec, g.item, want - have, job.ctx) or nil
      if why then
        job.cant[key] = why
        return nil
      end
      -- Plates aren't fetched while a goal saves them up to build with (cells' saving_plates), unless what's
      -- stocked covers it.
      local patch = patch_raw(rec, {[g.item] = want - have})
      local plates = {}
      for _, o in pairs(patch) do if o.plate then plates[o.plate] = true end end
      if M.saving_plates and M.saving_plates(rec) then
        for _, o in pairs(stock and patch_raw(rec, {[g.item] = want - have}, stock) or patch) do
          if o.plate then
            job.retry_at = game.tick + GHOST_RETRY
            job.waiting_since = job.waiting_since or game.tick
            if game.tick - job.waiting_since > GHOST_WAIT then job.cant[key] = "plates are being saved for a goal's machines" end
            return nil
          end
        end
      end
      job.tries[key] = (job.tries[key] or 0) + 1
      if job.tries[key] > GHOST_TRIES then
        job.cant[key] = "couldn't get " .. g.item .. " after " .. GHOST_TRIES .. " tries"
        return nil
      end
      local ok, action, waiting = pcall(M.get_items, rec, {{g.item, want}}, "ghosts")
      if not ok then
        job.cant[key] = "couldn't get " .. g.item .. ": " .. (type(action) == "table" and action.message or tostring(action))
        return nil
      end
      -- Hand-mining from an ore patch: HAND_MAX of each at most over the whole job; the base's drills
      -- (built first when needed, see start) make the rest, so past that it waits for them.
      if action and action.kind == "mine" and patch[action.args.name] then
        local ore = action.args.name
        local allowed = HAND_MAX - (job.mined[ore] or 0)
        if allowed <= 0 then
          action, waiting = nil, "waiting for drills to make " .. ore .. " (no more than " .. HAND_MAX .. " by hand)"
        else
          action.args.count = math.min(action.args.count or allowed, allowed)
          job.mined[ore] = (job.mined[ore] or 0) + action.args.count
        end
      end
      -- An errand to the force's production stops once the ghost is gone, and takes no plates while a goal
      -- saves them (checked again on arrival).
      if action and action.kind == "supply" then action.args.ghost, action.args.plates = g.ghost, plates end
      if action then
        local started, sub = pcall(kinds[action.kind].start, rec, action.args)
        if not started then
          job.cant[key] = "couldn't get " .. g.item .. ": " .. (type(sub) == "table" and sub.message or tostring(sub))
          return nil
        end
        sub.kind = action.kind
        -- (A trip to collect from the engineer's own drills' chests is progress, not a failed try: the drills make it slowly, a trip at a time.)
        if action.kind == "steps" and tostring(action.describe or ""):find("collecting ", 1, true) then job.tries[key] = job.tries[key] - 1 end
        job.making, job.making_since, job.walk, job.waiting_since = sub, game.tick, nil, nil
        return nil
      end
      -- Crafts queued (looked at next tick), or waiting on something (smelting, drills): looked at again later.
      job.tries[key] = job.tries[key] - 1
      if e.crafting_queue_size > 0 or e.get_item_count(stack) >= per then return nil end
      job.retry_at = game.tick + GHOST_RETRY
      job.waiting_since = job.waiting_since or game.tick
      if game.tick - job.waiting_since > GHOST_WAIT then
        job.cant[key] = waiting or ("couldn't get " .. g.item)
      end
      return nil
    end
    job.waiting_since = nil
    local p = ghost.position
    if job.step_aside then
      local moved, aside = pcall(approach, rec, job, job.step_aside, 0.5)
      if moved and not aside then return nil end
      job.step_aside, job.walk = nil, nil
    end
    local ok, there = pcall(approach, rec, job, p, math.max(e.build_distance - 1, 2))
    if not ok then return skip(g, type(there) == "table" and there.message or tostring(there)) end
    if not there then return nil end
    local tile = ghost.type == "tile-ghost"
    local place = {entity = ghost.ghost_name, position = p, direction = ghost.direction}
    if not tile then
      -- Trees, rocks and items in the way first, like place; then out of the footprint if standing in it.
      if job.clear_until then
        if game.tick < job.clear_until then return nil end
        job.clear_until = nil
      end
      if not job.cleared then
        job.cleared = true
        local n = clear_nature(e, place, rec)
        if n > 0 then
          job.clear_until = game.tick + 30 * n
          return nil
        end
      end
      if not job.stepped and in_the_way(e, place) then
        job.stepped = true
        local spot = clear_spot(e, place)
        if spot then
          job.step_aside, job.walk = spot, nil
          return nil
        end
      end
    end
    local refusal = ghost_refusal(rec, job, ghost)
    if refusal then return skip(g, refusal) end
    local name = g.name
    local collided, entity, proxy = ghost.revive{raise_revive = true, overflow = e.get_main_inventory()}
    if collided == nil then return skip(g, "something is in the way") end
    e.remove_item({name = g.item, count = per, quality = g.quality})
    job.built[name] = (job.built[name] or 0) + 1
    job.tries[key] = 0
    if proxy and proxy.valid then job.requests[name] = (job.requests[name] or 0) + 1 end
    if entity and entity.valid then
      if entity.unit_number then
        rec.built = rec.built or {}
        rec.built[entity.unit_number] = entity
      end
      compat.built(entity)
      triggers.built(rec, entity)
    end
    job.index, job.walk, job.since, job.stepped, job.step_aside, job.cleared = job.index + 1, nil, nil, nil, nil, nil
    return nil
  end,
}

-- Several jobs in a row, reported as one: the AI is woken once at the end, or at the first failure.
-- Each step starts only when the one before it is done, so it sees the inventory as it is then.
M.kinds = kinds -- (tests: test:game times the ghost job's ticks)

local STEP_KINDS = {walk_to = "walk", mine = "mine", place = "place", pick_up = "pickup", insert = "insert", take = "take", give = "give"}
M.STEP_ACTIONS = STEP_KINDS

local STEP_TICKS = 3 * 60 * 60 -- a step still going after this long is stuck somewhere: end it, saying where

local function step_failure(job, result)
  local message = type(result) == "table" and result.message or tostring(result)
  local current = job.current and job.current.describe or job.steps[math.max(job.index, 1)].action
  local done = job.index - 1
  util.fail("Step " .. job.index .. " of " .. #job.steps .. " failed (" .. current .. "): " .. message ..
    (done > 0 and (". The " .. (done == 1 and "first step is" or ("first " .. done .. " steps are")) .. " done.") or ""))
end

-- A tolerant job (defense.lua: fortify, ammo upkeep) goes on past a failing step: the step is recorded in `skipped` with
-- its reason, and so is every later step of the same `group` (a turret's ammo when the turret didn't go up). The job's
-- result then comes from `defense_result` (set by defense.lua), so a partly done batch says exactly what was done.
local function skip_step(job, step, result)
  local message = type(result) == "table" and result.message or tostring(result)
  job.skipped[#job.skipped + 1] = {step = job.index, action = step.action, tag = step.tag, item = step.item,
    x = step.x, y = step.y, why = message}
  if step.group then job.dead[step.group] = true end
  job.current = nil
end

kinds.steps = {
  start = function(_, args)
    return {steps = args.steps, index = 0, results = {}, describe = args.describe or (#args.steps .. " steps"),
      tolerant = args.tolerant or nil, defense = args.defense, skipped = args.tolerant and {} or nil,
      dead = args.tolerant and {} or nil, done_steps = args.tolerant and {} or nil}
  end,
  tick = function(rec, job)
    local e = rec.entity
    if job.watched ~= job.index then
      job.watched, job.watched_since = job.index, game.tick
    elseif job.current and job.current.progress_at and game.tick - job.current.progress_at < 600 then
      -- Waiting on a machine that keeps finishing items (40 plates take a stone furnace over 2 minutes).
      job.watched_since = game.tick
    elseif game.tick - job.watched_since > STEP_TICKS then
      local walk = job.current and (job.current.gather or job.current).walk
      step_failure(job, "it took over 3 minutes (the engineer at " .. serpent.line(util.pos(e.position)) ..
        (walk and (", walking to " .. serpent.line(util.pos(walk.target))) or "") ..
        (e.crafting_queue_size > 0 and (", " .. e.crafting_queue_size .. " crafts queued") or "") .. ")")
    end
    if not job.current then
      local step = job.steps[job.index + 1]
      -- (A tolerant job passes over the steps of a group that already failed.)
      while step and job.tolerant and step.group and job.dead[step.group] do
        job.index = job.index + 1
        job.skipped[#job.skipped + 1] = {step = job.index, action = step.action, tag = step.tag, item = step.item,
          x = step.x, y = step.y, why = "its " .. (job.steps[step.group] and job.steps[step.group].action or "first step") .. " failed"}
        step = job.steps[job.index + 1]
      end
      if not step then
        if job.tolerant and M.defense_result then return M.defense_result(rec, job) end
        return {steps_done = #job.steps, results = job.results}
      end
      -- "craft" and "collect" only come from give's and insert's own plans (make_steps), not the steps tool.
      local kind = STEP_KINDS[step.action] or ((step.action == "craft" or step.action == "collect" or step.action == "equip") and step.action)
      -- An item still being hand-crafted: wait for it instead of failing.
      if (kind == "place" or kind == "insert" or kind == "give") and type(step.item) == "string" and prototypes.item[step.item]
        and e.get_item_count(step.item) == 0 and e.crafting_queue_size > 0 then return nil end
      job.index = job.index + 1
      local ok, sub = pcall(kinds[kind].start, rec, step)
      if not ok and type(sub) == "table" and sub.pending then error(sub, 0) end
      if not ok and job.tolerant then skip_step(job, step, sub); return nil end
      if not ok then step_failure(job, sub) end
      sub.kind = kind
      job.current = sub
      -- A long make (give's or insert's) says how it's going in the chat window, so it doesn't look stuck.
      local player = job.label and rec.owner > 0 and game.get_player(rec.owner)
      if player and player.connected then
        gui.note(rec.id, job.label .. ": step " .. job.index .. " of " .. #job.steps .. ", " .. sub.describe)
      end
    end
    local ok, result = pcall(kinds[job.current.kind].tick, rec, job.current)
    if not ok and type(result) == "table" and result.pending then error(result, 0) end
    if not ok and job.tolerant then
      skip_step(job, job.steps[job.index], result)
      engineer.halt(rec)
      return nil
    end
    if not ok then step_failure(job, result) end
    if result then
      if job.tolerant then
        job.done_steps[#job.done_steps + 1] = {step = job.index, result = result}
      else
        job.results[#job.results + 1] = result
      end
      job.current = nil
      engineer.halt(rec)
    end
    return nil
  end,
}

---------------------------------------------------------------------------

-- `auto`: keep-busy's build order started it (see autopilot.lua); its end doesn't wake the AI.
-- A ring of the last job changes (tick, what happened, who asked, the job's kind): a job that vanishes shows in it. Dumped by the tests.
-- What a job set on the world that must not outlive it: the target filters a siege put on its support turrets (priority_targets and
-- ignore_unprioritised_targets) - the turrets would shoot only worms and nests for good. Called wherever a job ends: done, failed,
-- cancelled, replaced, the engineer dead.
function M.release(job)
  local list = job and job.siege and job.siege.filtered
  if not list then return end
  for _, t in ipairs(list) do
    if t.valid then
      pcall(function()
        for i = #t.priority_targets, 1, -1 do t.set_priority_target(i, nil) end
        t.ignore_unprioritised_targets = false
      end)
    end
  end
  job.siege.filtered = nil
end

function M.log(rec, tag, job)
  local log = storage.job_log or {}
  storage.job_log = log
  local ok, info = pcall(debug.getinfo, 3, "Sl")
  local at = ok and info and ((info.short_src or "?"):match("([%w_]+)%.lua$") or "?") .. ":" .. tostring(info.currentline) or "?"
  log[#log + 1] = game.tick .. " " .. tag .. " " .. tostring(job and job.kind) .. " from " .. at
  if #log > 60 then table.remove(log, 1) end
end

function M.start(rec, kind, args, auto)
  starting_auto = auto ~= nil
  local ok, job = pcall(kinds[kind].start, rec, args)
  starting_auto = nil
  if not ok then error(job, 0) end
  -- Every job but the drive job is done on foot (vehicle.lua).
  if kind ~= "drive" then engineer.leave_vehicle(rec) end
  local replaced = rec.job and rec.job.describe
  M.release(rec.job)
  -- A queued task's job replaced by another (an owner's or the AI's direct job): it goes back to the queue.
  if rec.job and rec.job.task and M.on_task_interrupted then M.on_task_interrupted(rec, rec.job, false) end
  engineer.halt(rec)
  job.kind = kind
  if auto then
    job.auto = auto
    job.describe = "build order: " .. job.describe
  end
  M.log(rec, "start", job)
  rec.job = job
  return {started = job.describe, replaced = replaced}
end

-- An order waiting for its drills (rec.starter) is dropped: Stop, new chat. A queued task it carries goes back
-- to the front of its queue, the queue paused when stopped, as for a running task's job (tasks.lua).
function M.drop_starter(rec, stopped)
  local st = rec.starter
  rec.starter = nil
  M.clear_direct(rec)
  if st and st.task and M.on_task_interrupted then M.on_task_interrupted(rec, {task = st.task}, stopped) end
end

function M.cancel(rec)
  local had = rec.job and rec.job.describe
  -- Stopping a queued task's job pauses the queue (stop means stop), the task back at its front.
  if rec.job and rec.job.task and M.on_task_interrupted then M.on_task_interrupted(rec, rec.job, true) end
  M.log(rec, "cancel", rec.job)
  M.release(rec.job)
  rec.job = nil
  engineer.halt(rec)
  return had
end

-- Picks up a job that was set aside (an order, for autopilot's refueling trip): its walks start over from
-- where the engineer is now, and the trip doesn't count as a machine or step stalling.
function M.resume(rec, job)
  local seen = {}
  local function reset(t)
    if seen[t] then return end
    seen[t] = true
    t.walk = nil
    -- (Waits on the base being looked through start again too: the trip took the engineer elsewhere.)
    t.scan_from = nil
    if t.item and t.target and t.since then t.since = nil end
    if t.progress_at then t.progress_at = game.tick end
    if t.watched_since then t.watched_since = game.tick end
    for _, v in pairs(t) do
      if type(v) == "table" then reset(v) end
    end
  end
  reset(job)
  M.log(rec, "resume", job)
  engineer.halt(rec)
  rec.job = job
end

function M.describe(rec)
  local job = rec.job
  if not job then return nil end
  local d = {kind = job.kind, doing = job.describe}
  if job.kind == "steps" then
    d.doing = "step " .. math.max(job.index, 1) .. " of " .. #job.steps .. (job.current and (": " .. job.current.describe) or "")
    job = job.current or {}
  end
  if job.kind == "mine" then
    d.wanted = job.wanted
    d.done = job.item and (rec.entity.get_item_count(job.item) - job.start_count) or job.mined
  end
  return d
end

local function finish(rec, job, ok, result)
  if rec.job ~= job then return end
  M.log(rec, ok and "done" or "failed", job)
  M.release(job)
  rec.job = nil
  -- (How the last job ended, for a status or a post-mortem: kind, whether it worked, why not.)
  rec.last_end = {tick = game.tick, kind = job.kind, ok = ok, why = (not ok) and tostring(type(result) == "table" and result.message or result):sub(1, 200) or nil}
  engineer.halt(rec)
  if job.auto then
    if M.on_auto_finished then M.on_auto_finished(rec, job, ok, result) end
    return
  end
  -- defense.lua's jobs (upkeep: no word to the AI; fortify: its own record and the result it built): true when it said it all.
  if job.defense and M.on_defense_finished and M.on_defense_finished(rec, job, ok, result) then return end
  if job.quiet and M.on_quiet_finished then return M.on_quiet_finished(rec, job, ok, result) end
  if job.task and M.on_task_finished then return M.on_task_finished(rec, job, ok, result) end
  util.emit(rec.id, ok and "job_done" or "job_failed",
    {job = job.describe, result = ok and result or nil, reason = (not ok) and result or nil})
end

function M.tick()
  for _, eid in ipairs(util.engineer_order()) do
    local rec = storage.engineers[eid]
    local job, e = rec.job, rec.entity
    if e and e.valid and game.tick % 15 == 0 then
      engineer.defend(rec)
      engineer.care(rec)
    end
    if rec.fall_back and not rec.job and e and e.valid and M.on_fall_back then M.on_fall_back(rec) end
    if job and e and e.valid then
      local ok, result = pcall(kinds[job.kind].tick, rec, job)
      if not ok and type(result) == "table" and result.pending then
        -- An order handing over to its drills (wait_for_drills): pending, not failed; the drills' build order
        -- starts it again. A queued task's order stays running: its task id goes with the order (rec.starter)
        -- and finishes with the restarted order's own result (autopilot's M.start_order).
        if job.task and rec.starter then
          rec.starter.task = job.task
          job.task = nil
          if rec.job == job then M.log(rec, "pending", job) rec.job = nil end
          engineer.halt(rec)
        else
          finish(rec, job, true, {pending = result.message, started = false})
        end
      elseif not ok then
        finish(rec, job, false, type(result) == "table" and result.message or tostring(result))
      elseif result then
        finish(rec, job, true, result)
      end
    end
    if (rec.crafting or rec.queued) and e and e.valid then triggers.update(rec) end
    if rec.crafting and e and e.valid and e.crafting_queue_size == 0 then
      rec.crafting = false
      if not rec.crafting_quiet then
        util.emit(rec.id, "crafting_done", {inventory = util.contents(e.get_main_inventory()), unlocked = rec.unlocked})
        rec.unlocked = nil
      end
      rec.crafting_quiet = nil
    end
    if rec.remind and game.tick >= rec.remind.tick then
      util.emit(rec.id, "reminder", {note = rec.remind.note})
      rec.remind = nil
    end
  end
end

return M
