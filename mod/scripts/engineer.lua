-- The engineer is a normal character entity (not a player) owned by one player.
local util = require("scripts.util")
local triggers = require("scripts.triggers")
local gui = require("scripts.gui")
local plan = require("scripts.plan")
local reach = require("scripts.reach")
local imports = require("scripts.imports")
local world = require("scripts.world")
local M = {}

function M.get(owner)
  local rec = storage.engineers[owner]
  if rec and rec.entity and rec.entity.valid then return rec end
  return nil
end

-- The nearest engineer on the player's surface, not their own, that the map settings let them talk to
-- (its owner's index), or nil. storage.engineers is iterated the same on every peer.
function M.talk_target(player)
  local best, best_d
  for owner, rec in pairs(storage.engineers) do
    if owner ~= player.index and util.may_talk(owner, player) and rec.entity and rec.entity.valid
      and rec.entity.surface == player.surface then
      local d = util.distance(rec.entity.position, player.position)
      if not best_d or d < best_d then best, best_d = owner, d end
    end
  end
  return best
end

function M.require(owner)
  local rec = M.get(owner)
  if not rec then util.fail("Your engineer isn't in the world right now (it respawns when you're online)") end
  return rec
end

-- Name labels are drawn only for the owner: above its head and on the map.
function M.decorate(owner)
  local rec, player = storage.engineers[owner], owner > 0 and game.get_player(owner) or nil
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
function M.defend(rec)
  local e = rec.entity
  local index = e.selected_gun_index
  local gun = index and e.get_inventory(defines.inventory.character_guns)[index]
  local ammo = index and e.get_inventory(defines.inventory.character_ammo)[index]
  local target
  if gun and gun.valid_for_read and ammo and ammo.valid_for_read then
    local range = gun.prototype.attack_parameters.range
    local best_d
    for _, enemy in ipairs(e.surface.find_entities_filtered{position = e.position, radius = range, force = "enemy", type = "unit"}) do
      local d = util.distance(e.position, enemy.position)
      if not best_d or d < best_d then target, best_d = enemy, d end
    end
  end
  if target then
    e.shooting_state = {state = defines.shooting.shooting_enemies, position = target.position}
    rec.shooting = true
  elseif rec.shooting then
    e.shooting_state = {state = defines.shooting.not_shooting}
    rec.shooting = nil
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
  local armor = e.get_inventory(defines.inventory.character_armor)
  if armor and armor.is_empty() and prototypes.item["light-armor"] then
    if e.get_item_count("light-armor") > 0 then
      local stack = e.get_main_inventory().find_item_stack("light-armor")
      if stack and armor[1].transfer_stack(stack) then
        local player = rec.owner > 0 and game.get_player(rec.owner)
        if player and player.connected then gui.note(player, "Put on light armor.") end
      end
    elseif not rec.job and not rec.crafting and e.crafting_queue_size == 0 then
      local recipe = e.force.recipes["light-armor"]
      if recipe and recipe.enabled and e.get_craftable_count("light-armor") > 0 then
        -- Queued quietly (not rec.crafting): its end doesn't wake the AI.
        triggers.update(rec)
        e.begin_crafting{recipe = "light-armor", count = 1, silent = true}
        triggers.update(rec)
      end
    end
  end
  local fish = e.get_item_count("raw-fish")
  if fish > 0 and e.health < e.max_health / 2 and game.tick >= (rec.ate_at or 0) + FISH_COOLDOWN then
    e.remove_item{name = "raw-fish", count = 1}
    e.health = e.health + FISH_HEAL
    rec.ate_at = game.tick
  end
  if fish < FISH_KEEP then
    local near = e.surface.find_entities_filtered{type = "fish", position = e.position, radius = e.reach_distance, limit = 1}[1]
    if near then e.mine_entity(near) end
  end
end

-- Create the engineer for owner index `owner` near `near`.
function M.spawn_at(owner, surface, force, near, color, name)
  local position = surface.find_non_colliding_position("character", {x = near.x + 2, y = near.y}, 16, 0.5) or near
  local entity = surface.create_entity{name = "character", position = position, force = force}
  if not entity then util.fail("Could not create the engineer near " .. serpent.line(util.pos(near))) end
  entity.color = color
  local rec = storage.engineers[owner] or {name = name}
  rec.entity, rec.owner, rec.job, rec.crafting, rec.queued = entity, owner, nil, false, nil
  storage.engineers[owner] = rec
  M.give_kit(rec)
  M.arm(rec)
  M.decorate(owner)
  return rec
end

function M.spawn(player)
  local character = player.character
  local surface = (character and character.surface) or player.surface
  local near = (character and character.position) or player.position
  return M.spawn_at(player.index, surface, player.force, near, player.color, player.name .. "'s engineer")
end

-- After dying, the engineer comes back at the starting area (the force's spawn point) of the surface it
-- died on, like a player, never next to the owner (who may be somewhere dangerous).
function M.respawn(player, rec)
  local surface = rec.died_on and game.surfaces[rec.died_on] or game.surfaces.nauvis or player.surface
  return M.spawn_at(player.index, surface, player.force, player.force.get_spawn_position(surface), player.color,
    player.name .. "'s engineer")
end

function M.halt(rec)
  local e = rec.entity
  if not (e and e.valid) then return end
  e.walking_state = {walking = false}
  e.mining_state = {mining = false}
end

return M
