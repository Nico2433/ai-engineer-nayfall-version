-- The engineer's identity and body: lookups by id and owner, spawn, respawn, labels, halt and leaving a vehicle.
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local arms = require("scripts.knowledge.arms")
local locate = require("scripts.core.where")
local enemies = require("scripts.core.enemies")
local gui = require("scripts.ui.gui")
local kit = require("scripts.crew.engineer_kit")
local deaths = require("scripts.crew.deaths")
local route = require("scripts.crew.vehicle_route")
local calm = require("scripts.knowledge.calm")
local walkable = require("scripts.core.walkable")
local motion = require("scripts.crew.motion")
local words = require("scripts.words.init")
local M = {}

-- Identity: `storage.engineers[id] = rec`, with `rec.id` (immutable, save-local, never
-- recycled, `storage.next_engineer` the next one) and `rec.owner` (the player index it belongs to; 0 is the player-less
-- test owner) distinct. Everything an engineer has of its own (job, goals, queue, chat, pings, keep-busy, milestones,
-- events) is kept under its id; what belongs to a player or an app (pairing, models, options, windows) under the owner.
-- A `unit_number` is not an id (a respawn replaces the entity). Lookups, rosters and authorization live here; never
-- replace `rec.owner` by `rec.id` or the other way round outside these.

-- The record of engineer `id`, with or without a body.
function M.rec(id)
  return id ~= nil and storage.engineers[id] or nil
end

-- Whether the app offers engineer `id` cheats: the setting of the model it runs.
function M.offers_cheats(id, on)
  local rec = storage.engineers[id]
  if rec then rec.app_cheats = on or nil end
end

-- The record of engineer `id` while it is in the world.
function M.get(id)
  local rec = M.rec(id)
  if rec and rec.entity and rec.entity.valid then return rec end
  return nil
end

-- The ids of the engineers `owner` has, in creation order (ids only grow), the same on every peer.
function M.owned(owner)
  return util.engineer_ids(owner)
end

-- The id of `owner`'s first engineer (the one its app drives for now), or nil.
function M.id_of(owner)
  return util.first_engineer(owner)
end

-- `owner`'s first engineer's record, with or without a body.
function M.first_of(owner)
  return M.rec(M.id_of(owner))
end

-- The owner player index of engineer `id`, or nil.
function M.owner_of(id)
  local rec = M.rec(id)
  return rec and rec.owner or nil
end

-- Whether `player` may use `rec` (talk to it, hand it things): the map settings' policy (access.may_talk, by owner).
function M.may_use(rec, player)
  return rec ~= nil and util.may_use(rec, player)
end

-- The nearest engineer on the player's surface, not one of their own, that the map settings let them talk to
-- (its id), or nil. storage.engineers is iterated in id order, the same on every peer.
function M.talk_target(player)
  local best, best_d
  for _, id in ipairs(M.ids()) do
    local rec = storage.engineers[id]
    if rec.owner ~= player.index and util.may_use(rec, player) and rec.entity and rec.entity.valid
      and rec.entity.surface == player.surface then
      local d = util.distance(rec.entity.position, player.position)
      if not best_d or d < best_d then best, best_d = id, d end
    end
  end
  return best
end

-- The engineer a viewer addresses, and whether it is theirs: their selection while they may still use it (checked now: a
-- revoked assignment, the blacklist or the setting changing all end it), else their first, else the nearest one they may
-- talk to.
function M.selected(player)
  local sel = (storage.selected or {})[player.index]
  local rec = sel and storage.engineers[sel]
  if rec and util.may_use(rec, player) then return sel, rec.owner == player.index end
  local own = util.first_engineer(player.index)
  if own then return own, true end
  local near = M.talk_target(player)
  if near then return near, false end
  return nil, false
end

-- Every engineer's id, ascending.
function M.ids()
  local ids = {}
  for i, id in ipairs(util.engineer_order()) do ids[i] = id end
  return ids
end

function M.require(id)
  local rec = M.get(id)
  if rec then return rec end
  local dead = M.rec(id)
  local owner = dead and locate.owner_player(dead)
  if owner and owner.connected then
    util.fail("Your engineer died and comes back at the starting area in a moment: try again in a few seconds")
  end
  util.fail("Your engineer isn't in the world right now (it respawns when you're online)")
end

-- Name labels, seen like a player's: above its head by everyone, on the map by its force.
function M.decorate(rec)
  local player = locate.owner_player(rec)
  if not (rec and rec.entity and rec.entity.valid and player) then return end
  for _, key in ipairs({"label", "marker", "marker_name"}) do
    if rec[key] and rec[key].valid then rec[key].destroy() end
  end
  local e = rec.entity
  -- (Its own color when it has one, opaque like a player's name; else the owner's.)
  local c = rec.color
  local color = c and {r = c.r or c[1] or 1, g = c.g or c[2] or 1, b = c.b or c[3] or 1, a = 1} or player.color
  rec.label = rendering.draw_text{text = rec.name, surface = e.surface, target = {entity = e, offset = {0, -2.6}},
    color = color, alignment = "center", scale = 1.1}
  -- On the map: an icon on the engineer, with the name to its right like a player's. Both keep their
  -- screen size at any zoom, so the leading spaces keep the name clear of the icon.
  local chart = {surface = e.surface, target = e, color = color, forces = {e.force}, render_mode = "chart",
    scale_with_zoom = true, scale = 1.1, vertical_alignment = "middle", use_rich_text = true}
  chart.text, chart.alignment = "[img=entity/character]", "center"
  rec.marker = rendering.draw_text(chart)
  chart.text, chart.alignment = "    " .. rec.name, "left"
  rec.marker_name = rendering.draw_text(chart)
end


-- Start armed like a player (the game gives a player these by script too): a pistol and two magazines (skipped if it already has a gun).
function M.arm(rec)
  local e = rec.entity
  if not (e and e.valid) then return end
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  if not (guns and ammo and guns.is_empty()) then return end
  if prototypes.item["pistol"] then guns.insert{name = "pistol", count = 1} end
  if prototypes.item["firearm-magazine"] then ammo.insert{name = "firearm-magazine", count = 2} end
end

-- The id of a new engineer: monotonic, never recycled (`storage.next_engineer` is the next one to give). `want` (test
-- worlds only: bridge.lua's test_spawn) asks for a particular free id.
function M.allocate(want)
  local id = want or storage.next_engineer or 1
  if storage.engineers[id] then util.fail("Engineer id " .. id .. " is taken") end
  storage.next_engineer = math.max(storage.next_engineer or 1, id + 1)
  storage.engineer_order = nil -- (made again with the new record in it)
  return id
end

-- A new character near `near`, by script (the game makes one only for a player): on ground it can walk from (core/walkable.lua),
-- and clear of the others if there is room (engineers that came back together half a tile apart stand round each other, and the
-- ones in the middle can't walk away). Nil and why when there is no ground for one: nothing has changed then.
local APART, SEARCH = 1.5, 16
local function new_body(surface, force, near, color)
  -- (Ground nobody has been to yet is made for it, as the game does for a player: a dead engineer due there would wait for good.)
  if not surface.is_chunk_generated({math.floor(near.x / 32), math.floor(near.y / 32)}) then
    surface.request_to_generate_chunks(near, 1)
    surface.force_generate_chunk_requests()
  end
  local position = walkable.spot(surface, force, near, {x = near.x + 2, y = near.y}, SEARCH, APART)
  if not position then return nil, {code = "no_ground", radius = SEARCH, near = {x = near.x or near[1], y = near.y or near[2]}} end
  local entity = surface.create_entity{name = "character", position = position, force = force}
  if not entity then return nil, {code = "not_created", near = {x = near.x or near[1], y = near.y or near[2]}} end
  entity.color = color
  return entity
end

-- The color of the engineer's body, kept in its record (`rec.color`) so every new body (respawn, a new spawn) gets it back; the
-- body in the world takes it now.
function M.set_color(rec, color)
  rec.color = color
  if rec.entity and rec.entity.valid then rec.entity.color = color end
  M.decorate(rec)
end

-- Gives record `rec` that body: a respawn keeps id, name, goals, queue and kit. What it was still at when the old body vanished without dying
-- (a script took it) ended with that body (M.lost_job: jobs.lost, set by jobs.lua), and is said.
local function embody(rec, entity)
  local dropped = M.lost_job(rec)
  if dropped then
    util.emit(rec.id, "job_failed", {job = dropped.describe, reason = "The engineer's body was taken out of the world (not killed) and the job ended with it, unfinished."})
  end
  rec.entity = entity
  kit.give_kit(rec)
  M.arm(rec)
  M.decorate(rec)
  return rec
end

-- Put `owner`'s first engineer in the world near `near`: a new body for the record the owner already has (one whose body
-- stands is left alone), else a new record (the creation service of the roster).
function M.spawn_at(owner, surface, force, near, color, name, want_id)
  local rec = M.first_of(owner)
  if rec and M.get(rec.id) then return rec end
  if rec then
    local entity, why = new_body(surface, force, near, rec.color or color)
    if not entity then util.fail(why) end
    return embody(rec, entity)
  end
  return M.create(owner, surface, force, near, color, name, want_id)
end

-- A new engineer for `owner` (its next one: #n of its roster), with a new record and id. Fails, changing nothing, when the
-- body can't be made or `want_id` (tests) is taken.
function M.create(owner, surface, force, near, color, name, want_id)
  if want_id and storage.engineers[want_id] then util.fail("Engineer id " .. want_id .. " is taken") end
  local entity, why = new_body(surface, force, near, color)
  if not entity then util.fail(why) end
  local used = {}
  for _, other in ipairs(util.engineer_ids(owner)) do used[storage.engineers[other].number or 0] = true end
  local number = 1
  while used[number] do number = number + 1 end
  local rec = {name = name, id = M.allocate(want_id), owner = owner, number = number}
  storage.engineers[rec.id] = rec
  return embody(rec, entity)
end

function M.spawn(player)
  local character = player.character
  local surface = (character and character.surface) or player.surface
  local near = (character and character.position) or player.position
  return M.spawn_at(player.index, surface, player.force, near, player.color, player.name .. "'s engineer")
end


-- After dying, the engineer comes back at the starting area (the force's spawn point) of the surface it
-- died on, like a player, never next to the owner (who may be somewhere dangerous). With enemies about (a stomper walked the
-- base and killed it again at once; a herd at the spawn killed it twenty times in two minutes), a spot really out of their reach NOW:
-- every hostile unit, worm and nest within 160 tiles keeps its own reach (a unit's vision, a worm's range, `enemies.reach`) plus a
-- margin. The spawn itself when it is clear, else the force's own turret with the most room, else the nearest ring round the spawn
-- (30, 60, 100 tiles) with a point outside every reach, else the point with the most room. Returns the spot, why when it isn't the
-- spawn, and its margin in tiles.
local RESPAWN_MARGIN = 10
local RESPAWN_SCAN = 160 -- (the 100-tile ring plus the longest vanilla reach and margin)
local RINGS = {30, 60, 100}
function M.safe_respawn_spot(surface, force, spawn)
  local hostile = {}
  for _, en in ipairs(enemies.near(surface, force, spawn, RESPAWN_SCAN)) do
    hostile[#hostile + 1] = {position = en.position, reach = enemies.reach(en, RESPAWN_MARGIN)}
  end
  -- Tiles outside the nearest enemy's reach (negative: inside one).
  local function margin(p)
    local best = math.huge
    for _, h in ipairs(hostile) do
      local m = util.distance(p, h.position) - h.reach
      if m < best then best = m end
    end
    return best
  end
  local here = margin(spawn)
  if here >= 0 then return spawn, nil, here end
  local best, best_m, why
  for _, t in ipairs(arms.defenders(surface, force, spawn, 120)) do
    local m = margin(t.position)
    if m >= 0 and (not best_m or m > best_m) then best, best_m, why = t.position, m, {code = "respawn_turret"} end
  end
  if best then return best, why, best_m end
  local fallback, fallback_m = spawn, here
  for _, radius in ipairs(RINGS) do
    for k = 0, 15 do
      local a = k * math.pi / 8
      local p = {x = spawn.x + radius * math.cos(a), y = spawn.y + radius * math.sin(a)}
      local m = margin(p)
      if surface.can_place_entity{name = "character", position = p} then
        if m >= 0 and (not best_m or m > best_m) then best, best_m, why = p, m, {code = "respawn_away"} end
        if m > fallback_m then fallback, fallback_m = p, m end
      end
    end
    if best then return best, why, best_m end
  end
  return fallback, fallback ~= spawn and {code = "respawn_room"} or nil, fallback_m
end

function M.respawn(player, rec)
  -- (Where it died; a body that went without dying - a script took it - was where `auto_at` says.)
  local gone = rec.died_on or rec.auto_at
  local surface = gone and game.surfaces[gone] or game.surfaces.nauvis or player.surface
  -- (A death on a platform - a ship's hostile eggs - brings it back on the planet the ship orbits, else nauvis: a platform has no spawn.)
  if surface and surface.platform then
    local at = surface.platform.space_location
    surface = at and game.surfaces[at.name] or game.surfaces.nauvis or player.surface
  end
  local spawn = player.force.get_spawn_position(surface)
  local at, why = M.safe_respawn_spot(surface, player.force, spawn)
  local entity, none = new_body(surface, player.force, at, rec.color or player.color)
  if not entity then return nil, none end
  local out = embody(rec, entity)
  rec.died_on = nil -- (used: the next loss says its own place)
  rec.respawn_note = why and ("Came back " .. words.say(why) .. " at " .. geometry.short_text(rec.entity.position) ..
    ", not at the starting area: enemies are near it.") or nil
  return out
end

-- Every engineer without a body whose owner is connected comes back (`lookup`: game.get_player; a test passes a stand-in). Whatever the
-- player is in (character, remote view, map editor, god, spectator, cutscene): the body is made at the starting area, never by the
-- player. A comeback in the middle of a fight (`deaths.folding`) isn't told as an event of its own: `deaths.tick` tells it all once.
function M.respawn_dead(lookup)
  local n = 0
  util.each_engineer("the comeback", function(rec)
    if not (rec.entity and rec.entity.valid) then
      local player = rec.owner > 0 and lookup(rec.owner) or nil
      if player and player.connected then
        local back, none = M.respawn(player, rec)
        if not back then
          -- (Tried again at the next pass; said once.)
          local line = words.say(none) -- (compared as words: each try's reason is a table of its own)
          if rec.respawn_note ~= line then rec.respawn_note = line gui.note(rec.id, line) end
          return
        end
        if not deaths.folding(rec) then
          -- (The line is for whoever plays with no app running; with one the AI wakes to act, and doesn't say it again.)
          if rec.respawn_note then gui.tell(rec, rec.respawn_note) end
          util.emit(rec.id, "engineer_respawned", {position = util.pos(rec.entity.position), note = rec.respawn_note,
            told_owner = rec.respawn_note and true, act = true})
        end
        n = n + 1
      end
    end
  end)
  return n
end

-- The hand that mines: `e` selects `target` and mines it, until told otherwise; without one it stops.
function M.mine(e, target)
  if not target then
    e.mining_state = {mining = false}
    return
  end
  -- (The thing itself: by position, a tree overlapping it can be selected instead, and mined.)
  e.selected = target
  if e.selected ~= target then e.update_selected_entity(target.position) end
  e.mining_state = {mining = true, position = target.position}
end

function M.halt(rec)
  local e = rec.entity
  if not (e and e.valid) then return end
  motion.step(rec, nil)
  M.mine(e)
  -- A vehicle it was driving stops (a job ended or stopped leaves no pedal held and nowhere to walk to); not one it only rides in.
  local v = e.vehicle
  if v and v.valid and v.get_driver() == e then motion.stop(v) end
end

-- Whether work nobody asked for this moment may take it out of the vehicle it sits in: never when it was told to get in and stay
-- (`rec.stay_in`, vehicle.lua), nor while somebody rides with it or the vehicle moves (they took it along). `to`: where it would
-- walk - leaving the seat is the start of a way on foot, and unasked it starts none that isn't safe (knowledge/calm).
function M.may_get_out(rec, to)
  local v = rec.entity.vehicle
  if not v then return true end
  return rec.stay_in ~= v and v.speed == 0 and not route.companion(v, rec.entity) and (not to or calm.way(rec.entity, to) == "safe")
end

-- Gets the engineer out of the vehicle it is in, if any (a walking job starts on foot).
function M.leave_vehicle(rec)
  rec.stay_in = nil
  local e = rec.entity
  if e and e.valid then return route.out(e) end
end

return M
