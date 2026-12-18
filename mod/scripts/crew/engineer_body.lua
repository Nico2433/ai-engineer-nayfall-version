-- The engineer's identity and body: lookups by id and owner, spawn, respawn, labels, halt and leaving a vehicle.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local enemies = require("scripts.core.enemies")
local gui = require("scripts.ui.gui")
local kit = require("scripts.crew.engineer_kit")
local M = {}

-- Identity (docs/plans/multi-engineer.md): `storage.engineers[id] = rec`, with `rec.id` (immutable, save-local, never
-- recycled, `storage.next_engineer` the next one) and `rec.owner` (the player index it belongs to; 0 is the player-less
-- test owner) distinct. Everything an engineer has of its own (job, goals, queue, chat, pings, keep-busy, milestones,
-- events) is kept under its id; what belongs to a player or an app (pairing, models, options, windows) under the owner.
-- A `unit_number` is not an id (a respawn replaces the entity). Lookups, rosters and authorization live here; never
-- replace `rec.owner` by `rec.id` or the other way round outside these.

-- The record of engineer `id`, with or without a body.
function M.rec(id)
  return id ~= nil and storage.engineers[id] or nil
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

-- Whether `player` may use `rec` (talk to it, hand it things): the map settings' policy (util.may_talk, by owner).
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

-- Name labels are drawn only for the owner: above its head and on the map.
function M.decorate(rec)
  local player = locate.owner_player(rec)
  if not (rec and rec.entity and rec.entity.valid and player) then return end
  for _, key in ipairs({"label", "marker", "marker_name"}) do
    if rec[key] and rec[key].valid then rec[key].destroy() end
  end
  local e = rec.entity
  rec.label = rendering.draw_text{text = rec.name, surface = e.surface, target = {entity = e, offset = {0, -2.6}},
    color = player.color, players = {player}, alignment = "center", scale = 1.1}
  -- On the map: an icon on the engineer, with the name to its right like a player's. Both keep their
  -- screen size at any zoom, so the leading spaces keep the name clear of the icon.
  local chart = {surface = e.surface, target = e, color = player.color, players = {player}, render_mode = "chart",
    scale_with_zoom = true, scale = 1.1, vertical_alignment = "middle", use_rich_text = true}
  chart.text, chart.alignment = "[img=entity/character]", "center"
  rec.marker = rendering.draw_text(chart)
  chart.text, chart.alignment = "    " .. rec.name, "left"
  rec.marker_name = rendering.draw_text(chart)
end


-- Start armed like a player: a pistol and two magazines (skipped if it already has a gun).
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

-- A new character near `near` (fails when it can't be made: nothing else has changed then).
local function new_body(surface, force, near, color)
  local position = surface.find_non_colliding_position("character", {x = near.x + 2, y = near.y}, 16, 0.5) or near
  local entity = surface.create_entity{name = "character", position = position, force = force}
  if not entity then util.fail("Could not create the engineer near " .. serpent.line(util.pos(near))) end
  entity.color = color
  return entity
end

-- Gives record `rec` that body: a respawn keeps id, name, goals, queue and kit.
local function embody(rec, entity)
  rec.entity, rec.job, rec.crafting, rec.queued = entity, nil, false, nil
  kit.give_kit(rec)
  M.arm(rec)
  M.decorate(rec)
  return rec
end

-- Put `owner`'s first engineer in the world near `near`: a new body for the record the owner already has, else a
-- new record (the creation service of the roster).
function M.spawn_at(owner, surface, force, near, color, name, want_id)
  local rec = M.first_of(owner)
  if rec then return embody(rec, new_body(surface, force, near, color)) end
  return M.create(owner, surface, force, near, color, name, want_id)
end

-- A new engineer for `owner` (its next one: #n of its roster), with a new record and id. Fails, changing nothing, when the
-- body can't be made or `want_id` (tests) is taken.
function M.create(owner, surface, force, near, color, name, want_id)
  if want_id and storage.engineers[want_id] then util.fail("Engineer id " .. want_id .. " is taken") end
  local entity = new_body(surface, force, near, color)
  local used = {}
  for _, other in ipairs(util.engineer_ids(owner)) do used[storage.engineers[other].number or 0] = true end
  local number = 1
  while used[number] do number = number + 1 end
  local rec = {name = name, id = M.allocate(want_id), owner = owner, number = number}
  storage.engineers[rec.id] = rec
  util.roster_changed()
  return embody(rec, entity)
end

function M.spawn(player)
  local character = player.character
  local surface = (character and character.surface) or player.surface
  local near = (character and character.position) or player.position
  return M.spawn_at(player.index, surface, player.force, near, player.color, player.name .. "'s engineer")
end


-- After dying, the engineer comes back at the starting area (the force's spawn point) of the surface it
-- died on, like a player, never next to the owner (who may be somewhere dangerous). With enemies roaming there (a stomper walked the
-- base and killed it again at once), a safer spot: beside the force's own turrets farthest from them, else the point of a ring round the
-- spawn farthest from them. Returns the spot and, when it isn't the spawn, why.
local RESPAWN_DANGER = 35
local ENEMY_TYPES = enemies.HOSTILE_TYPES
function M.safe_respawn_spot(surface, force, spawn)
  local hostile = {}
  for _, en in ipairs(surface.find_entities_filtered{position = spawn, radius = 120, type = ENEMY_TYPES}) do
    if en.force ~= force and force.is_enemy(en.force) then hostile[#hostile + 1] = en.position end
  end
  local function room(p)
    local best
    for _, h in ipairs(hostile) do
      local d = util.distance(p, h)
      if not best or d < best then best = d end
    end
    return best or math.huge
  end
  if room(spawn) >= RESPAWN_DANGER then return spawn end
  local best, best_room, why
  for _, t in ipairs(surface.find_entities_filtered{position = spawn, radius = 120, force = force, type = {"ammo-turret", "electric-turret", "fluid-turret"}}) do
    local r = room(t.position)
    if r > RESPAWN_DANGER and (not best_room or r > best_room) then best, best_room, why = t.position, r, "beside its turret" end
  end
  if not best then
    for _, radius in ipairs({30, 60}) do
      for k = 0, 11 do
        local a = k * math.pi / 6
        local p = {x = spawn.x + radius * math.cos(a), y = spawn.y + radius * math.sin(a)}
        local r = room(p)
        if surface.can_place_entity{name = "character", position = p} and (not best_room or r > best_room) then
          best, best_room, why = p, r, "away from them"
        end
      end
    end
  end
  if not best then return spawn end
  return best, why
end

function M.respawn(player, rec)
  local surface = rec.died_on and game.surfaces[rec.died_on] or game.surfaces.nauvis or player.surface
  local spawn = player.force.get_spawn_position(surface)
  local at, why = M.safe_respawn_spot(surface, player.force, spawn)
  local out = embody(rec, new_body(surface, player.force, at, player.color))
  rec.respawn_note = why and ("Came back " .. why .. " at " .. serpent.line(util.pos(rec.entity.position)) ..
    ", not at the starting area: enemies are near it.") or nil
  return out
end

-- Every engineer without a body whose owner is connected comes back (`lookup`: game.get_player; a test passes a stand-in). Whatever the
-- player is in (character, remote view, map editor, god, spectator, cutscene): the body is made at the starting area, never by the player.
function M.respawn_dead(lookup)
  local n = 0
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    if not (rec.entity and rec.entity.valid) then
      local player = rec.owner > 0 and lookup(rec.owner) or nil
      if player and player.connected then
        M.respawn(player, rec)
        util.emit(rec.id, "engineer_respawned", {position = util.pos(rec.entity.position), note = rec.respawn_note})
        if rec.respawn_note then gui.note(rec.id, rec.respawn_note) end
        n = n + 1
      end
    end
  end
  return n
end

function M.halt(rec)
  local e = rec.entity
  if not (e and e.valid) then return end
  e.walking_state = {walking = false}
  e.mining_state = {mining = false}
  -- A car it was driving brakes (vehicle.lua's drive job steers it every tick; a job ended or stopped leaves no pedal held).
  local v = e.vehicle
  if v and v.valid and v.type == "car" then
    v.riding_state = {acceleration = defines.riding.acceleration.nothing, direction = defines.riding.direction.straight}
  end
end

-- Gets the engineer out of the vehicle it is in, if any (a walking job starts on foot).
function M.leave_vehicle(rec)
  local e = rec.entity
  local v = e and e.valid and e.vehicle
  if v and v.valid then
    if v.type == "car" then v.riding_state = {acceleration = defines.riding.acceleration.braking, direction = defines.riding.direction.straight} end
    v.set_driver(nil)
    return v
  end
end

return M
