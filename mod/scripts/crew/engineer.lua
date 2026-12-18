-- The engineer is a normal character entity (not a player) owned by one player.
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local threat = require("scripts.combat.threat")
local triggers = require("scripts.job.triggers")
local gui = require("scripts.ui.gui")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")
local world = require("scripts.knowledge.world")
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
  local owner = dead and dead.owner > 0 and game.get_player(dead.owner) or nil
  if owner and owner.connected then
    util.fail("Your engineer died and comes back at the starting area in a moment: try again in a few seconds")
  end
  util.fail("Your engineer isn't in the world right now (it respawns when you're online)")
end

-- Name labels are drawn only for the owner: above its head and on the map.
function M.decorate(rec)
  local player = rec and rec.owner > 0 and game.get_player(rec.owner) or nil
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

-- The starting kit, chosen from the engineer's surface, force and home (the force's spawn; prototypes and the map only,
-- never the app), deterministic (candidates by name):
-- - a drill: one the force has a recipe for, that works here, burns a fuel obtainable here (reach.fuel_for),
--   over a resource near home of its categories needing no fluid;
-- - a furnace: likewise, with an enabled smelting recipe of its categories that works here from makeable inputs;
-- - a seed: on a world with a native plant (map generation places it, or it grows near home) that static facts
--   tie to the surface (world.lua `planted`), its seed;
-- - with a machine in the kit, one wood where it's obtainable and a kit machine burns it (Nauvis) or an enabled
--   recipe uses it (Lignumis's lumber); no other fuel (one piece of the world's fuel changes nothing).
-- Nothing a starter chest near home already holds (any neutral-force container within 64 tiles: starter chests
-- have no common name; Obsidiax's failed engineer holds seeds and a foundry): drill, furnace and wood are
-- skipped when one holds them, and a chest with any seed of a planted plant means no seed. Nauvis: a burner drill, a stone furnace and a wood, as always.
-- No plates (freeplay's 8 iron plates are the player's head start, not the engineer's). Guns are left to arm().
local function sorted_items(want)
  local out = {}
  for name, it in pairs(prototypes.item) do
    local e = it.place_result
    if not it.hidden and want(it, e) then out[#out + 1] = name end
  end
  table.sort(out)
  return out
end

local function machine_ok(ctx, item)
  local e = prototypes.item[item].place_result
  return plan.have_recipe_for(ctx.plan, item) and reach.surface_ok(e, ctx.surface)
    and reach.fuel_for(e, ctx.surface, ctx.force, ctx.center, ctx) ~= nil
end

function M.kit(surface, force, center)
  center = util.pos(center)
  local ctx = reach.context(force, surface, center)
  local held = {}
  for _, c in ipairs(surface.find_entities_filtered{position = center, radius = 64, type = "container", force = "neutral"}) do
    local inv = c.get_inventory(defines.inventory.chest)
    for _, s in ipairs(inv and inv.get_contents() or {}) do held[s.name] = true end
  end
  local kit, machines = {}, {}
  local resources = {}
  for name, r in pairs(prototypes.get_entity_filtered{{filter = "type", type = "resource"}}) do
    local props = r.mineable_properties
    if props and props.minable and not props.required_fluid then resources[#resources + 1] = name end
  end
  table.sort(resources)
  for _, item in ipairs(sorted_items(function(_, e) return e and e.type == "mining-drill" end)) do
    local cats = prototypes.item[item].place_result.resource_categories or {}
    if not held[item] and machine_ok(ctx, item) then
      for _, r in ipairs(resources) do
        if cats[prototypes.entity[r].resource_category] and reach.present(ctx, r) then
          kit[#kit + 1], machines[#machines + 1] = item, item
          break
        end
      end
      if #machines > 0 then break end
    end
  end
  local recipes = {}
  for name in pairs(prototypes.recipe) do recipes[#recipes + 1] = name end
  table.sort(recipes)
  for _, item in ipairs(sorted_items(function(_, e) return e and e.type == "furnace" end)) do
    local cats = prototypes.item[item].place_result.crafting_categories or {}
    local found = false
    if not held[item] and machine_ok(ctx, item) then
      for _, name in ipairs(recipes) do
        local r, fr = prototypes.recipe[name], force.recipes[name]
        if fr and fr.enabled and util.crafted_by(r, cats) and reach.surface_ok(r, surface) then
          local all = #r.ingredients > 0
          for _, i in ipairs(r.ingredients) do
            if i.type ~= "item" or not reach.makeable(ctx, i.name) then all = false; break end
          end
          if all then found = true; break end
        end
      end
    end
    if found then kit[#kit + 1], machines[#machines + 1] = item, item; break end
  end
  -- A native seed, unless a starter chest holds seeds already.
  local planted = world.static(surface, center).planted or {}
  local chest_seeds = false
  local seeds = {}
  for _, p in ipairs(planted) do
    for _, s in ipairs(sorted_items(function(it) return it.plant_result and it.plant_result.name == p.name end)) do
      if held[s] then chest_seeds = true end
      if imports.placed(surface.map_gen_settings, p.name) or reach.present(ctx, p.name) then seeds[#seeds + 1] = s end
    end
  end
  if not chest_seeds and seeds[1] then kit[#kit + 1] = seeds[1] end
  -- One fuel for the kit's machines.
  if #machines > 0 then
    local burners = {}
    for _, m in ipairs(machines) do burners[#burners + 1] = reach.burner(prototypes.item[m].place_result) end
    local wood = false
    for _, b in ipairs(burners) do if prototypes.item["wood"] and reach.burns(b, "wood") then wood = true end end
    -- (Or an enabled recipe uses it: Lignumis's lumber, for its first research; without that wood its
    -- wood-science goal ran about 2.5 game minutes slower.)
    -- That recipe works here and is crafted by hand or makes something makeable here.
    local character = prototypes.entity.character
    local hand = character and character.crafting_categories or {}
    for _, name in ipairs(wood and {} or recipes) do
      local r, fr = prototypes.recipe[name], force.recipes[name]
      if fr and fr.enabled and plan.usable(r) and reach.surface_ok(r, surface) then
        local uses = false
        for _, i in ipairs(r.ingredients) do if i.name == "wood" then uses = true end end
        if uses then
          local ok = util.crafted_by(r, hand) ~= nil
          for _, p in ipairs(ok and {} or r.products) do
            if p.type == "item" and reach.makeable(ctx, p.name) then ok = true; break end
          end
          wood = ok
        end
      end
      if wood then break end
    end
    if wood and not held.wood and prototypes.item["wood"] and reach.makeable(ctx, "wood") then kit[#kit + 1] = "wood" end
  end
  return kit
end

-- Whether the 7x7 chunks around `center` are generated (asking for them when not).
local function chunks_ready(surface, center)
  local cx, cy = math.floor(center.x / 32), math.floor(center.y / 32)
  for dx = -3, 3 do
    for dy = -3, 3 do
      if not surface.is_chunk_generated({cx + dx, cy + dy}) then
        surface.request_to_generate_chunks(center, 3)
        return false
      end
    end
  end
  return true
end

-- Once per engineer, chosen around the force's spawn on the engineer's surface (home), not where it first
-- stands beside its owner. While the land there isn't generated yet it waits (care() asks again every 15
-- ticks), so a fresh map doesn't get a smaller kit forever.
function M.give_kit(rec)
  local e = rec.entity
  if rec.kit_given or not (e and e.valid) then return end
  local center = e.force.get_spawn_position(e.surface)
  if not chunks_ready(e.surface, center) then return end
  rec.kit_given = true
  for _, name in ipairs(M.kit(e.surface, e.force, center)) do e.insert{name = name, count = 1} end
end

-- A character without a player never shoots by itself: aim at the nearest biter within gun range.
-- Nests and worms are left alone (shooting them with a pistol only starts a fight it can't win).
-- The farthest reach of a vehicle's guns that have ammo (0 when none): its indexed guns against the ammo slot of the same index.
function M.vehicle_range(v)
  local inv = v.get_inventory(defines.inventory.car_ammo) or v.get_inventory(defines.inventory.spider_ammo)
  local guns = v.prototype.indexed_guns
  if not (inv and guns) then return 0, nil end
  local best, ammo_name = 0, nil
  for i = 1, #inv do
    local gun, slot = guns[i], inv[i]
    if gun and slot.valid_for_read then
      local range = gun.attack_parameters.range or 0
      if range > best then best, ammo_name = range, slot.name end
    end
  end
  return best, ammo_name
end

function M.defend(rec)
  local e = rec.entity
  -- Driving a vehicle with ammo in its guns: the driver's shooting state fires them (tested for a tank; a spidertron also
  -- targets by itself). Nothing for it to do with the character's own guns.
  local v = e.vehicle
  if v and v.valid then
    local range, ammo_name = M.vehicle_range(v)
    local target
    if range > 0 then
      local best_d
      for _, enemy in ipairs(e.surface.find_entities_filtered{position = v.position, radius = range, type = {"unit", "spider-unit", "segmented-unit"}}) do
        local d = util.distance(v.position, enemy.position)
        if enemy.force ~= e.force and e.force.is_enemy(enemy.force) and (not best_d or d < best_d) then target, best_d = enemy, d end
      end
      if target and M.shoot_guard and not M.shoot_guard(rec, ammo_name, target.position) then target = nil end
    end
    if target then
      e.shooting_state = {state = defines.shooting.shooting_enemies, position = target.position}
      rec.shooting = true
    elseif rec.shooting then
      e.shooting_state = {state = defines.shooting.not_shooting}
      rec.shooting = nil
    end
    return
  end
  -- (capsule.lua: grenades, poison, slowdown and combat robots thrown at what is near.)
  if M.use_capsules then M.use_capsules(rec) end
  -- (kit.lua picks which of the three guns is in hand for the nearest enemy.)
  if M.select_gun then M.select_gun(rec) end
  local index = e.selected_gun_index
  local gun = index and e.get_inventory(defines.inventory.character_guns)[index]
  local ammo = index and e.get_inventory(defines.inventory.character_ammo)[index]
  local target
  if gun and gun.valid_for_read and ammo and ammo.valid_for_read then
    local range = gun.prototype.attack_parameters.range
    local best_d
    -- Anything mobile of a force that is an enemy of ours (the biters' force, a mod's natives): by type, not by force name.
    -- (Worms too while it is being attacked: nests and worms are left alone otherwise.)
    local types = {"unit", "spider-unit", "segmented-unit"}
    if rec.job and rec.job.kind == "evade" then types[#types + 1] = "turret" end
    for _, enemy in ipairs(e.surface.find_entities_filtered{position = e.position, radius = range, type = types}) do
      local d = util.distance(e.position, enemy.position)
      if enemy.force ~= e.force and e.force.is_enemy(enemy.force) and (not best_d or d < best_d) then target, best_d = enemy, d end
    end
    -- The priority target (kit.engage) when the gun in hand is the one picked for it and reaches it.
    local eng = rec.engage
    if eng and eng.slot == index and eng.target and eng.target.valid and game.tick - (eng.seen or eng.tick) < 60
        and util.distance(e.position, eng.target.position) <= range then
      target = eng.target
    end
    -- (Area weapons stay quiet with its own buildings in their blast: set by defense.lua.)
    if target and M.shoot_guard and not M.shoot_guard(rec, ammo.name, target.position) then target = nil end
  end
  if target then
    e.shooting_state = {state = defines.shooting.shooting_enemies, position = target.position}
    rec.shooting, rec.aim = true, {x = target.position.x, y = target.position.y}
  elseif rec.shooting then
    e.shooting_state = {state = defines.shooting.not_shooting}
    rec.shooting, rec.aim = nil, nil
  end
end

-- Looking after itself like a player early on, keep-busy on or off (jobs.tick calls this every 15 ticks):
-- light armor crafted as soon as it has the plates while idle, and worn; a couple of fish caught whenever
-- it passes within reach of them; and a fish eaten when its health is low.
local FISH_KEEP = 2
local FISH_HEAL = 80 -- what raw-fish's capsule heals
local FISH_COOLDOWN = 30 -- ticks between fish, as for a player
function M.care(rec)
  M.give_kit(rec) -- (only while it's still waiting for its land to be generated)
  local e = rec.entity
  if M.wear_best and not rec.job then M.wear_best(rec) end -- (defense.lua: better armor handed over)
  local armor = e.get_inventory(defines.inventory.character_armor)
  if armor and armor.is_empty() and prototypes.item["light-armor"] then
    if e.get_item_count("light-armor") > 0 then
      local stack = e.get_main_inventory().find_item_stack("light-armor")
      if stack and armor[1].transfer_stack(stack) then
        local player = rec.owner > 0 and game.get_player(rec.owner)
        if player and player.connected then gui.note(rec.id, "Put on light armor.") end
      end
    elseif not rec.job and not rec.crafting and e.crafting_queue_size == 0 and not (rec.defense and rec.defense.low) then
      -- (Not while its turrets are short of ammo: defense.lua's upkeep needs the same plates for magazines, ammo first.)
      local recipe = e.force.recipes["light-armor"]
      if recipe and recipe.enabled and e.get_craftable_count("light-armor") > 0 then
        -- Queued quietly (not rec.crafting): its end doesn't wake the AI.
        triggers.update(rec)
        e.begin_crafting{recipe = "light-armor", count = 1, silent = true}
        triggers.update(rec)
      end
    end
  end
  -- Healing: whatever the game says heals (threat.heal: a use-on-self capsule's negative damage), worn when health is low (half; sooner
  -- in a fight). A script character can't use a capsule from a cursor (that is LuaPlayer's), so the item is consumed and the health
  -- added by script: the same as this always did for fish.
  local threshold = (rec.job and rec.job.kind == "evade") and 0.6 or 0.5
  if e.health < e.max_health * threshold and game.tick >= (rec.ate_at or 0) + FISH_COOLDOWN then
    for _, h in ipairs(threat.heal_items()) do
      if e.get_item_count(h.name) > 0 then
        e.remove_item{name = h.name, count = 1}
        e.health = math.min(e.max_health, e.health + h.heal)
        rec.ate_at = game.tick
        rec.healed = {item = h.name, amount = h.heal, tick = game.tick}
        break
      end
    end
  end
  local fish = e.get_item_count("raw-fish")
  if fish < FISH_KEEP then
    local near = e.surface.find_entities_filtered{type = "fish", position = e.position, radius = e.reach_distance, limit = 1}[1]
    if near then e.mine_entity(near) end
  end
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
  M.give_kit(rec)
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

-- Saves: `storage.schema` 2 is this layout (one record per engineer under its own id, `rec.number`, events addressed by
-- engineer). 0.2.40 and earlier kept the record, and everything else an engineer has, under its owner's player index.
M.SCHEMA = 2

-- The tables whose keys are engineer ids (goals' ledgers, task queues, milestones, pings, chat, keep-busy, the AI's turns, status).
local BY_ENGINEER = {"goals", "tasks", "milestones", "pings", "chat_log", "keep_busy", "ai_turn", "status"}

-- Plans made before they carried their surface get it: the one their engineer's body stands on, or died on.
function M.tag_plans()
  for _, rec in pairs(storage.engineers) do
    local name = rec.entity and rec.entity.valid and rec.entity.surface.name or rec.died_on
    local s = rec.auto
    if s and name then
      for _, plan in ipairs({s.plant or false, s.science_spot or false, s.ore_plan or false}) do
        if plan and plan.surface == nil then plan.surface = name end
      end
    end
  end
end

-- The one-time migration (on_configuration_changed, before the GUI and goal migrations), deterministic and idempotent: run
-- twice it changes nothing. The old owner key of an engineer becomes its id (the test owner 0 too), so everything keyed by
-- it (ledgers, queues, milestones, pings, chat, in-flight jobs and paths, planner turns, event cursors) already stands under
-- the right id; ids to come start above every key in use. Records stay the same tables (the pathfinder's requests and jobs
-- refer to them). Derived caches are the caller's to drop.
function M.migrate()
  local top = 0
  -- (An engineer that was there before ids is the one-engineer app's: its conversation, if the app kept one for this save, is the
  -- first engineer's to adopt: `legacy`, told in the roster.)
  local from_old = storage.schema == nil
  for key, rec in pairs(storage.engineers) do
    if from_old and rec.legacy == nil then rec.legacy = true end
    rec.id = rec.id or key
    rec.owner = rec.owner or key
    if rec.id ~= key then util.fail("Engineer " .. tostring(key) .. " is stored under another id: " .. tostring(rec.id)) end
    top = math.max(top, rec.id)
  end
  -- (An id is never given again: not one whose leftovers a ledger or a chat still holds.)
  for _, name in ipairs(BY_ENGINEER) do
    for key in pairs(storage[name] or {}) do
      if type(key) == "number" then top = math.max(top, key) end
    end
  end
  storage.next_engineer = math.max(storage.next_engineer or 1, top + 1)
  -- Display numbers: #1 is the owner's first.
  local seen = {}
  for _, id in ipairs(M.ids()) do
    local rec = storage.engineers[id]
    seen[rec.owner] = (seen[rec.owner] or 0) + 1
    rec.number = rec.number or seen[rec.owner]
  end
  -- Events are addressed by engineer (what the app reads); an event of an owner without one is nobody's.
  local events = storage.events or {}
  for i = #events, 1, -1 do
    local ev = events[i]
    if ev.engineer == nil then
      local rec = ev.owner ~= nil and storage.engineers[ev.owner]
      if rec and rec.owner == ev.owner then ev.engineer = rec.id else table.remove(events, i) end
    end
  end
  -- Cameras and timelapses follow an engineer, not an owner.
  for _, key in ipairs({"cams", "timelapses"}) do
    for _, c in pairs(storage[key] or {}) do
      if c.engineer == nil and c.owner ~= nil then c.engineer = util.first_engineer(c.owner) end
      c.owner = nil
    end
  end
  M.tag_plans()
  storage.schema = M.SCHEMA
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
