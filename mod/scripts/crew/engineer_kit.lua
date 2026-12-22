-- The starting kit: what the engineer carries when first made, chosen from its surface and home.
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local smelter = require("scripts.core.smelter")
local sorted = require("scripts.core.sorted")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")
local world = require("scripts.knowledge.world")
local M = {}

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
  local recipes = sorted.keys(prototypes.recipe)
  for _, item in ipairs(sorted_items(function(_, e) return e and smelter.is(e) end)) do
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
          local ok = handcraft.by_hand(r, hand)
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

return M
