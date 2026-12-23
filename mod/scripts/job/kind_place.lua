-- Job part, job kind place (validation and placing a building).
local shared = require("scripts.job.jobs_shared")
local crafts = require("scripts.job.crafts")
local handcraft = require("scripts.core.handcraft")
local M = shared.facade
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local smelter = require("scripts.core.smelter")
local build_site = require("scripts.job.build_site")
local goals = require("scripts.production.goals")
local site = require("scripts.production.site")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_find = require("scripts.job.jobs_find")
local sources_of = jobs_find.sources_of
local shut_in = require("scripts.job.shut_in")
local jobs_place_spot = require("scripts.job.jobs_place_spot")
local CONTAINERS, check_drill_spot, chest_item, clear_nature, clear_spot, container_at_drill, drill_output_note, furnace_input_note, in_the_way, own_drill, snapped, tile_of = jobs_place_spot.CONTAINERS, jobs_place_spot.check_drill_spot, jobs_place_spot.chest_item, jobs_place_spot.clear_nature, jobs_place_spot.clear_spot, jobs_place_spot.container_at_drill, jobs_place_spot.drill_output_note, jobs_place_spot.furnace_input_note, jobs_place_spot.in_the_way, jobs_place_spot.own_drill, jobs_place_spot.snapped, jobs_place_spot.tile_of
local jobs_policy = require("scripts.job.jobs_policy")
local craft_one = jobs_policy.craft_one
local jobs_gather = require("scripts.job.jobs_gather")
local gathered, start_gathering = jobs_gather.gathered, jobs_gather.start_gathering

local P = {}

-- What stands where the building would: whatever's collision box overlaps its own (turned with it) and can collide with it.
local function overlapping(surface, job)
  local proto = prototypes.entity[job.entity]
  local box, p = proto.collision_box, job.position
  local w, h = (box.right_bottom.x - box.left_top.x) / 2, (box.right_bottom.y - box.left_top.y) / 2
  if job.direction == defines.direction.east or job.direction == defines.direction.west then w, h = h, w end
  local layers, out = proto.collision_mask.layers, {}
  for _, other in ipairs(surface.find_entities_filtered{area = {{p.x - w, p.y - h}, {p.x + w, p.y + h}}}) do
    local b, collides = other.bounding_box, false
    for layer in pairs(other.prototype.collision_mask.layers) do collides = collides or layers[layer] end
    -- (Items on the ground are picked up first; one still there is in the way. A box only touching is not.)
    if (collides or other.type == "item-entity") and other.type ~= "entity-ghost" and other.type ~= "tile-ghost"
        and b.left_top.x < p.x + w and b.right_bottom.x > p.x - w and b.left_top.y < p.y + h and b.right_bottom.y > p.y - h then
      out[#out + 1] = other
    end
  end
  return out
end

-- The free spot nearest the one asked for, a few tiles off at most and on no goal's ground, or nil.
local function free_spot(rec, job)
  local e = rec.entity
  local found = e.surface.find_non_colliding_position(job.entity, job.position, 10, 0.5)
  if not found then return nil end
  local at = snapped(prototypes.entity[job.entity], found, job.direction)
  if not e.surface.can_place_entity{name = job.entity, position = at, direction = job.direction, force = e.force,
      build_check_type = defines.build_check_type.manual} then return nil end
  local box = prototypes.entity[job.entity].collision_box
  if goals.reservation(rec, e.surface.name, {left_top = {x = at.x + box.left_top.x, y = at.y + box.left_top.y},
      right_bottom = {x = at.x + box.right_bottom.x, y = at.y + box.right_bottom.y}}) then return nil end
  return at
end

local kind_place = {
  start = function(rec, args)
    local item = prototypes.item[args.item]
    if not item then util.fail("No item called " .. tostring(args.item) .. "." .. util.did_you_mean(args.item)) end
    if not item.place_result then util.fail("'" .. tostring(args.item) .. "' can't be placed") end
    -- The same building already there: say so first (before walking all the way), so it's used, not rebuilt.
    -- (At the tile the item snaps to: with whole-number coordinates the neighbouring tile's building is not "there".)
    local existing = rec.entity.surface.find_entities_filtered{name = item.place_result.name,
      position = snapped(item.place_result, {x = args.x, y = args.y}, util.direction_arg(args.direction)), radius = 0.5}[1]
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
      if not handcraft.can(e, recipe) then
        local labs = item.place_result.type == "lab" and util.makeable_labs(e.force, e.surface) or {}
        util.fail("No " .. args.item .. " in inventory" .. (recipe and not recipe.enabled and ", and it isn't researched yet" or "") ..
          (#labs > 0 and ("; the lab this planet can make is " .. table.concat(labs, ", ")) or ""))
      end
      craft_first = true
      if handcraft.count(e, args.item) == 0 then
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
    -- (site.lua's LOGISTICS, a chest next to the tower) refused before walking or clearing anything, with a spot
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
          if e.surface.count_entities_filtered{type = "inserter", position = mid, radius = 0.4, limit = 1} == 0 then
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
      if handcraft.count(e, job.item) == 0 then util.fail("Gathered the ingredients but still can't craft " .. job.item) end
      craft_one(rec, job.item)
    end
    if job.step_aside then
      if not approach(rec, job, job.step_aside, 0.5) then return nil end
      job.step_aside = nil
    end
    if not approach(rec, job, job.position, math.max(e.build_distance - 1, 2)) then return nil end
    -- Crafted on the way (see start): wait for it.
    if e.get_item_count(job.item) == 0 then
      if crafts.pending(rec, job.item) then
        if game.tick % 60 == 0 then job.describe = crafts.wait_text(rec, job.item) end
        return nil
      end
      util.fail("No " .. job.item .. " in inventory")
    end
    -- (The drill's chest, when asked for, crafted on the way too.)
    if job.out_chest and e.get_item_count(job.out_chest) == 0 then
      if crafts.pending(rec, job.out_chest) then return nil end
      util.fail("No " .. job.out_chest .. " for the drill's output")
    end
    local spec = {name = job.entity, position = job.position, direction = job.direction, force = e.force,
      build_check_type = defines.build_check_type.manual}
    if not e.surface.can_place_entity(spec) and not job.cleared then
      -- Trees and rocks in the way are mined first, by the character, with the time that takes (like a player would).
      if clear_nature(e, job, rec) then return nil end
      job.cleared = true
    end
    if not e.surface.can_place_entity(spec) then
      -- Standing on the spot blocks placement: step to a clear spot beside it once and retry.
      local spot = not job.stepped and clear_spot(e, job)
      if spot then
        job.step_aside, job.stepped, job.walk = spot, true, nil
        return nil
      end
      local blockers, goal_note = {}, nil
      for _, other in ipairs(overlapping(e.surface, job)) do
        -- Ore under it never blocks; naming it would only send the AI looking for another patch.
        if other.type ~= "resource" and (other ~= e or in_the_way(e, job)) then
          local what = other == e and "you (the engineer is standing there)"
            or (other.type == "character" and other.player and ("player " .. other.player.name .. " standing there"))
            or (other.type == "item-entity" and "items on the ground") or other.name
          blockers[#blockers + 1] = {name = what, box = other.bounding_box}
          -- (A small model kept putting inserters and chests on the tower of a farm goal it had just started.)
          local held = not goal_note and other.force == e.force and goals.reservation(rec, e.surface.name, other.bounding_box)
          -- (Not told to the goal's own job: a step of it carries no `auto` of its own.)
          local auto = job.auto or (rec.job and rec.job.auto)
          if held and held.goal and not (auto and auto.goal_id == held.goal) then
            goal_note = ". That spot is reserved by your goal " .. held.goal .. " (" .. tostring(held.item) .. "), which places and feeds its own parts: " ..
              "build elsewhere, goal status says how it goes"
          end
        end
      end
      local free = #blockers > 0 and free_spot(rec, job)
      local box, at = prototypes.entity[job.entity].collision_box, job.position
      local w, h = box.right_bottom.x, box.right_bottom.y
      if job.direction == defines.direction.east or job.direction == defines.direction.west then w, h = h, w end
      util.fail("Can't place " .. job.item .. " at " .. geometry.short_text(at) .. ", which takes the tiles " ..
        geometry.tiles_text(geometry.box(at.x - w, at.y - h, at.x + w, at.y + h)) .. " (edge to edge); " ..
        (#blockers > 0 and ("in the way: " .. geometry.areas(blockers)) or "terrain or water is in the way") .. (goal_note or "") ..
        (free and (". The nearest free spot: " .. serpent.line(free)) or ""))
    end
    -- A piece that would close the engineer in (the last of a ring it is building round itself): it steps outside first.
    if not job.unringed then
      job.unringed = true
      local proto = prototypes.entity[job.entity]
      local box, p = proto.collision_box, job.position
      local w, h = box.right_bottom.x, box.right_bottom.y
      if job.direction == defines.direction.east or job.direction == defines.direction.west then w, h = h, w end
      local solid = proto.collision_mask.layers.player
      local spot = solid and shut_in.would_shut(e, {left_top = {x = p.x - w, y = p.y - h}, right_bottom = {x = p.x + w, y = p.y + h}})
      if spot then
        job.step_aside, job.walk = spot, nil
        return nil
      end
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
    -- (Created at the held stack's quality, by the shared build_site: a script's build, there is no character build action.)
    local placed, quality = build_site.create(e, {name = job.entity, position = job.position, direction = job.direction,
      force = e.force, type = job.belt_type, raise_built = not job.out_chest, create_build_effect_smoke = false}, job.item)
    if not placed then
      -- Allowed because it replaces what's there, like a splitter put into a belt (a bus row laid through
      -- a slot before that slot was taken): replaced the way a player would, the belt back in the inventory.
      local group = prototypes.entity[job.entity].fast_replaceable_group
      for _, other in ipairs(group and e.surface.find_entities_filtered{position = job.position, radius = 1, force = e.force} or {}) do
        if other.prototype.fast_replaceable_group == group then
          placed, quality = build_site.create(e, {name = job.entity, position = job.position, direction = job.direction,
            force = e.force, type = job.belt_type, raise_built = true, create_build_effect_smoke = false}, job.item, {fast_replace = true})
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
    local staged_chest, staged_tile, staged_proto, staged_quality
    if job.out_chest and placed.type == "mining-drill" then
      staged_tile = tile_of(placed.drop_position)
      staged_proto = prototypes.item[job.out_chest].place_result
      local spec = {name = staged_proto.name, position = staged_tile, force = e.force}
      -- (A tree or rock on the output tile is chopped, as at any building's own spot.)
      if e.get_item_count(job.out_chest) > 0 and util.can_build(e.surface, e.force, staged_proto.name, staged_tile, 0) then
        -- (At once: the drill is already down, and its chest goes in the same tick or neither does.)
        local spot = {entity = staged_proto.name, position = staged_tile}
        local thing = jobs_place_spot.next_in_the_way(e, spot, rec)
        while thing do
          if not e.mine_entity(thing, false) then break end
          thing = jobs_place_spot.next_in_the_way(e, spot, rec)
        end
      end
      if e.get_item_count(job.out_chest) > 0 and e.surface.can_place_entity(spec) then
        spec.raise_built = false
        staged_chest, staged_quality = build_site.create(e, spec, job.out_chest)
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
    -- (The item used up, the engineer's build list (keep-busy's build order, the owner's buildings are left alone), jobs.on_placed, what a
    -- mod does for a player's build (Obsidiax's lava heating, before the heat note) and the "build an entity" research triggers.)
    build_site.finish(rec, placed, job.item, quality)
    local note = job.note
    local recipe_set = job.recipe ~= nil
    if job.recipe and not pcall(placed.set_recipe, job.recipe) then
      note, recipe_set = "Couldn't set recipe " .. job.recipe, false
    end
    if not job.recipe then jobs_place_spot.set_furnace(placed) end
    -- (An assembling machine takes its direction only once a recipe gives it fluid boxes: create_entity leaves it facing
    -- north, so the planned direction is set now, which turns the boxes' connections as the layout planned.)
    if recipe_set and job.direction and placed.direction ~= job.direction then pcall(function() placed.direction = job.direction end) end
    -- A drill placed with output = "chest": its chest (made above) is published with it.
    if staged_chest then
      build_site.finish(rec, staged_chest, job.out_chest, staged_quality)
      note = (note and (note .. ". ") or "") .. "Its " .. staged_proto.name .. " is at its output " .. serpent.line(util.pos(staged_tile)) ..
        ": what it mines will collect there once it runs (take it from the chest)"
    end
    -- Drills and furnaces only connect when the furnace is right in front of the drill: say whether they do.
    local link = (placed.type == "mining-drill" and drill_output_note(placed))
      or (smelter.is(placed) and furnace_input_note(placed)) or nil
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
    -- (An artillery turret: how far it fires by itself and by hand, from its prototype and the force's research; set by defense_artillery.)
    local range = placed.type == "artillery-turret" and M.range_note and M.range_note(placed)
    if range then note = (note and (note .. ". ") or "") .. range end
    -- Where machines freeze (Obsidiax): said when no heat source reaches it.
    if not site.stays_warm(e.surface, placed.name, placed.position, util.direction_index(placed.direction) or 0) then
      note = (note and (note .. ". ") or "") .. "It needs heat here and no heat source reaches it, so it will freeze" ..
        site.heat_help(e.surface, placed.position) .. ". An ordinary furnace or boiler doesn't heat nearby buildings" ..
        (#site.heaters() == 0 and "; build a heat source such as a heating tower" or "")
    end
    return util.by_script({placed = placed.name, position = util.pos(placed.position), recipe = recipe_set and job.recipe or nil, note = note},
      "built at once by script (a character has no build action: no build time)")
  end,
}

P.kind_place = kind_place

return P
