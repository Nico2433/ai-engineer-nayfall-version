-- Job part, job kind place (validation and placing a building).
local words = require("scripts.words.init")
local shared = require("scripts.job.jobs_shared")
local kinds = shared.kinds
local crafts = require("scripts.crew.crafts")
local handcraft = require("scripts.core.handcraft")
local M = shared.facade
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local core_labs = require("scripts.core.labs")
local smelter = require("scripts.core.smelter")
local core_proto = require("scripts.core.proto")
local build_site = require("scripts.job.build_site")
local fuel_facts = require("scripts.knowledge.fuel")
local ledger = require("scripts.knowledge.goals_ledger")
local ground = require("scripts.job.ground")
local site = require("scripts.knowledge.site")
local jobs_walking = require("scripts.job.jobs_walking")
local jobs_find = require("scripts.job.jobs_find")
local put_down = require("scripts.job.put_down")
local jobs_place_spot = require("scripts.job.jobs_place_spot")
local CONTAINERS, check_drill_spot, chest_item, container_at_drill, drill_output_note, furnace_input_note, own_drill, snapped, tile_of = jobs_place_spot.CONTAINERS, jobs_place_spot.check_drill_spot, jobs_place_spot.chest_item, jobs_place_spot.container_at_drill, jobs_place_spot.drill_output_note, jobs_place_spot.furnace_input_note, jobs_place_spot.own_drill, jobs_place_spot.snapped, jobs_place_spot.tile_of
local jobs_policy = require("scripts.job.jobs_policy")
local craft_one, by_build_order, by_itself = jobs_policy.craft_one, jobs_policy.by_build_order, jobs_policy.by_itself
local jobs_gather = require("scripts.job.jobs_gather")
local obtain = require("scripts.job.obtain")
local feed = require("scripts.job.feed")
local by_type = require("scripts.core.built")
local gathered, start_gathering = jobs_gather.gathered, jobs_gather.start_gathering

local P = {}

-- Tiles round the one asked for, nearest first.
local NEARBY = {}
for y = -10, 10 do for x = -10, 10 do NEARBY[#NEARBY + 1] = {x = x, y = y} end end
table.sort(NEARBY, function(a, b)
  local da, db = a.x * a.x + a.y * a.y, b.x * b.x + b.y * b.y
  if da ~= db then return da < db end
  if a.y ~= b.y then return a.y < b.y end
  return a.x < b.x
end)

-- The free spot nearest the one asked for that `place` itself takes (towers' planting areas, warmth), on no goal's
-- ground, a few tiles off at most; or nil.
local function free_spot(rec, job)
  local e, proto = rec.entity, prototypes.entity[job.entity]
  local dir = util.direction_index(job.direction) or 0
  for _, o in ipairs(NEARBY) do
    local at = snapped(proto, {x = job.position.x + o.x, y = job.position.y + o.y}, job.direction)
    if e.surface.can_place_entity{name = job.entity, position = at, direction = job.direction, force = e.force,
          build_check_type = defines.build_check_type.manual}
        and util.can_build(e.surface, e.force, job.entity, at, dir, nil, job.adjacent, job.own_tower)
        and not ground.reserved(rec, geometry.footprint(proto, at, dir)) then
      return at
    end
  end
end

local function reserved_words(held)
  return ". That spot is reserved by your goal " .. held.goal .. " (" .. tostring(held.item) .. "), which places and feeds its own parts: " ..
    "build elsewhere, goal status says how it goes"
end

-- What the engineer may not take or is too far off, for a refusal.
local function left_there(rec, item)
  local left = M.not_taken(rec, item, 1)
  return left and (". Not taken: " .. left) or ""
end

-- Whether the owner asked, as craft_gather's `ordered`.
local function ordered(rec) return jobs_policy.owners_order(rec) and true or false end

-- None held and none to be had: one is crafted, like a player's build would, and what the pack lacks for it is come by as `craft` does
-- (craft_gather's takes), what none holds is dug (wood for a chest, stone for a furnace). Returns what is to be dug (nil: it can be
-- crafted now, {} too: only takes first) and the takes. What the engineer builds by itself was gathered beforehand: no takes for it.
-- Fails when it can't be made.
local function to_make(rec, name)
  local e, item = rec.entity, prototypes.item[name]
  local recipe = handcraft.named(e, name)
  if not handcraft.can(e, recipe) then
    local labs = item.place_result.type == "lab" and util.makeable_labs(e.force, e.surface) or {}
    util.fail("No " .. name .. " in inventory" .. (recipe and not recipe.enabled and ", and it isn't researched yet" or "") ..
      (#labs > 0 and ("; the lab this planet can make is " .. table.concat(labs, ", ")) or "") .. left_there(rec, name))
  end
  local function look()
    if handcraft.count(e, recipe) > 0 then return true end
    if by_itself(rec) then return jobs_find.can_have(e, recipe) end
    local steps, short, _, _, partial, fetched = M.plan_fetch(rec, recipe, 1, true, ordered(rec), true, true)
    if steps then table.remove(steps) end -- (its craft: this job makes it, once all of it is in the pack)
    local takes = steps or partial or {}
    local dig = jobs_find.to_dig(e, short or {}, fetched or {})
    return dig ~= nil, dig, takes[1] and takes
  end
  local ok, dig, steps = look()
  if not ok and not by_build_order(rec) and crafts.give_way_for(rec, recipe.name, 1) then ok, dig, steps = look() end
  if not ok then
    local _, lacks = jobs_find.can_have(e, recipe)
    util.fail("No " .. name .. " in inventory, and crafting one needs " .. table.concat(lacks, ", ") .. " (see recipes)" .. left_there(rec, name))
  end
  return dig, steps
end

-- What is fetched before the rest of the job, as an insert makes what it lacks first.
local function fetch_first(rec, job, steps)
  job.making = kinds.steps.start(rec, {steps = steps, describe = "taking what's needed to place " .. job.item})
end

local function placing(item) return "placing " .. item end

-- The chest that goes in with a drill (`output = "chest"`): one held, else one fetched as the piece itself is (`fetch`), else a wooden one
-- crafted. Returns its item and, when it is fetched, a fetch of its own (job/obtain's; `fetched`: that is over).
local function drill_chest(rec, fetched)
  local e = rec.entity
  local held = chest_item(function(name) return e.get_item_count(name) > 0 end)
  if held then return held end
  local stored = not fetched and chest_item(function(name) return obtain.some(rec, {item = name, need = 1, piece = true}) end)
  if stored then
    local fetch = {item = stored, describe = "taking a " .. stored .. " for the drill's output"}
    obtain.start(rec, fetch, {item = stored, need = 1})
    return stored, fetch
  end
  if handcraft.count(e, "wooden-chest") == 0 then
    local recipe = handcraft.named(e, "wooden-chest")
    local steps = not by_itself(rec) and handcraft.can(e, recipe) and M.plan_fetch(rec, recipe, 1, true, ordered(rec), true, true)
    if not steps then
      util.fail("A chest goes with the drill, and none is held or makeable: craft or get one first" .. left_there(rec, "wooden-chest"))
    end
    return "wooden-chest", nil, steps
  end
  craft_one(rec, "wooden-chest")
  return "wooden-chest"
end

-- How a no to an order begins: what was asked for, and the tiles it takes.
local function cant_place(job)
  return "Can't place " .. job.item .. " at " .. geometry.short_text(job.position) .. ", which takes the tiles " ..
    geometry.tiles_text(geometry.footprint(prototypes.entity[job.entity], job.position, util.direction_index(job.direction) or 0, 0)) ..
    " (edge to edge)"
end

-- The no for a goal's ground (`goal`: GROUND's).
local function reserved_refusal(rec, job, goal)
  local free = free_spot(rec, job)
  return cant_place(job) .. reserved_words(goal) .. (free and (". The nearest free spot: " .. serpent.line(free)) or "")
end

-- Why one somebody asked for may not go on a goal's ground (a part of a goal is still to go there), or nil. What the engineer does by
-- itself (keep-busy's, a block's, a fight's) is no order.
local function ahead_refusal(rec, job)
  if by_itself(rec) then return nil end
  local answer = ground.at(rec, {name = job.entity, position = job.position, direction = util.direction_index(job.direction)}, "order")
  return answer.no == "goal" and reserved_refusal(rec, job, answer.goal) or nil
end

-- The game's no, in words: what stands there, and the nearest free spot.
local function blocked(rec, job, answer)
  local e = rec.entity
  local blockers, goal_note = {}, nil
  -- (Ore under it never blocks; naming it would only send the AI looking for another patch.)
  for _, t in ipairs(answer.things) do
    local other = t.entity
    blockers[#blockers + 1] = t
    -- (A small model kept putting inserters and chests on the tower of a farm goal it had just started.)
    local held = not goal_note and other.force == e.force and ground.reserved(rec, other.bounding_box)
    -- (Not told to the goal's own job: a step of it carries no `auto` of its own.)
    local auto = job.auto or (rec.job and rec.job.auto)
    if held and held.goal and not (auto and auto.goal_id == held.goal) then
      goal_note = reserved_words(held)
    end
  end
  local free = #blockers > 0 and free_spot(rec, job)
  util.fail(cant_place(job) .. "; " ..
    (#blockers > 0 and ("in the way: " .. ground.said{no = "taken", engineer = e, things = blockers}) or "terrain or water is in the way") .. (goal_note or "") ..
    (free and (". The nearest free spot: " .. serpent.line(free)) or ""))
end

-- What put_down asks of this kind: whether what it places is in hand yet (crafted on the way, see start), its last look, and how
-- it builds.
local PLACING = {}
function PLACING.held(rec, job)
  local e = rec.entity
  if e.get_item_count(job.item) == 0 then
    if crafts.awaits(rec, job, job.item) then
      if game.tick % 60 == 0 then job.describe = crafts.wait_text(rec, job.item) end
      return false
    end
    util.fail("No " .. job.item .. " in inventory")
  end
  -- (The drill's chest, when asked for, crafted on the way too.)
  if job.out_chest and e.get_item_count(job.out_chest) == 0 then
    if crafts.awaits(rec, job, job.out_chest) then return false end
    util.fail("No " .. job.out_chest .. " for the drill's output")
  end
  return true
end

function PLACING.look(rec, job)
  -- A part of a goal's fluid line (`guard`): safe to put there now? (A player may have added a foreign endpoint, or removed
  -- the part, during the walk: goals.place_guard, set as M.place_guard by control.lua.)
  if job.guard and M.place_guard then
    local safe, why = M.place_guard(rec, job.guard)
    if not safe then return "Not placing the " .. job.item .. " at " .. serpent.line(util.pos(job.position)) .. ": " .. words.say(why) end
  end
  -- A chest that went to a drill's output tile: still that drill's, on this surface, with that output free (it may have been picked up, turned
  -- or taken by someone else during the walk).
  if job.snap_drill then
    local drill = by_type.get(rec, job.snap_drill)
    local ok = drill and own_drill(rec, drill) and tile_of(drill.drop_position).x == job.position.x and tile_of(drill.drop_position).y == job.position.y
      and not util.drill_target(drill)
    if not ok then
      return "Not placed: the drill whose output tile " .. serpent.line(util.pos(job.position)) .. " this chest was snapped to changed or is gone; ask again"
    end
  end
end

function PLACING.build(rec, job)
  local e = rec.entity
  -- (With output = "chest" the drill is staged: made without its build events, published only once its chest stands too.)
  -- (Created at the held stack's quality, by the shared build_site: a script's build, there is no character build action.)
  local placed, quality, why, replaced = build_site.create(e, {name = job.entity, position = job.position, direction = job.direction,
    force = e.force, type = job.belt_type, raise_built = not job.out_chest, create_build_effect_smoke = false}, job.item,
    {rec = rec, asked = job.asked, keep_direction = job.no_direction, back = job.back})
  if why then util.fail("Not placed: " .. words.say(why)) end
  if not placed then
    -- (Allowed by the check but not created.)
    local there = {}
    for _, other in ipairs(e.surface.find_entities_filtered{position = job.position, radius = 1}) do
      if other.type ~= "resource" and other.type ~= "item-entity" then there[#there + 1] = other.name .. " at " .. serpent.line(util.pos(other.position)) end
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
      put_down.clear_at_once(e, spot, rec)
    end
    if e.get_item_count(job.out_chest) > 0 and e.surface.can_place_entity(spec)
        and not ahead_refusal(rec, {item = job.out_chest, entity = staged_proto.name, position = staged_tile, direction = defines.direction.north}) then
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
  if job.recipe and not core_proto.set_recipe(placed, job.recipe) then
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
  local world_fuel = fuel and fuel_facts.work_fuel(e, 1)
  if fuel and fuel.is_empty() and placed.type == "inserter" then
    -- A burner inserter is primed with the world's fuel when held (util.PRIME_FUEL).
    local n = prototypes.item[world_fuel] and math.min(util.PRIME_FUEL, e.get_item_count(world_fuel)) or 0
    if n > 0 then feed.put(rec, placed, world_fuel, n) end
  end
  if fuel and fuel.is_empty() then note = (note and (note .. ". ") or "") .. M.fuel_note(rec, placed, "to run") end
  -- (An artillery turret: how far it fires by itself and by hand, from its prototype and the force's research; set by defense_artillery.)
  local range = placed.type == "artillery-turret" and M.range_note and M.range_note(placed)
  if range then note = (note and (note .. ". ") or "") .. range end
  -- Where machines freeze (Obsidiax): said when no heat source reaches it.
  if not site.stays_warm(e.surface, placed.name, placed.position, util.direction_index(placed.direction) or 0) then
    note = (note and (note .. ". ") or "") .. site.cold_note(e.surface, placed.position)
  end
  if replaced then
    local said = "it replaced the " .. replaced.name .. " that stood there" .. (replaced.worse and ", a better one than this" or "")
    note = note and (note .. ". " .. said) or said
  end
  return util.by_script({placed = placed.name, position = util.pos(placed.position), recipe = recipe_set and job.recipe or nil,
    replaced = replaced and replaced.name or nil, from_base = job.from_base and job.from_base.taken > 0 and job.from_base or nil,
    leaves_without = job.leaves_without, from_kit = job.from_kit, note = note},
    "built at once by script (a character has no build action: no build time)")
end

local kind_place = {
  start = function(rec, args)
    local item = prototypes.item[args.item]
    if not item then util.fail("No item called " .. tostring(args.item) .. "." .. util.did_you_mean(args.item)) end
    if not item.place_result then util.fail("'" .. tostring(args.item) .. "' can't be placed") end
    -- (The mods' rule alone: the whole row would read the goals' ground for every job that places, the engineer's own too.)
    local barred = util.kept_out(rec.entity.surface, rec.entity.force, item.place_result.name, {x = args.x, y = args.y})
    if barred then util.fail("Not placed: " .. barred) end
    -- The same building already there: say so first (before walking all the way), so it's used, not rebuilt.
    -- (At the tile the item snaps to: with whole-number coordinates the neighbouring tile's building is not "there".)
    local existing = util.standing(rec.entity.surface, nil, item.place_result.name, snapped(item.place_result, {x = args.x, y = args.y}, util.direction_arg(args.direction)), 0.5)
    if existing then
      util.fail("A " .. existing.name .. " is already at " .. serpent.line(util.pos(existing.position)) ..
        ". Use that one (insert fuel or ingredients, take its output) or pick another spot")
    end
    -- None on hand: fetched from where one is to be had, as an insert's things are (job/obtain), else one is made.
    local e = rec.entity
    local none, to_gather, takes = e.get_item_count(args.item) == 0, nil, nil
    local fetch = none and obtain.some(rec, {item = args.item, need = 1, piece = true})
    local craft_first = none and not fetch
    if craft_first then to_gather, takes = to_make(rec, args.item) end
    if args.recipe ~= nil then
      local recipe = rec.entity.force.recipes[args.recipe]
      if item.place_result.type ~= "assembling-machine" then util.fail(args.item .. " doesn't take a recipe") end
      if not recipe then util.fail("Unknown recipe " .. tostring(args.recipe)) end
      if not recipe.enabled then util.fail(args.recipe .. " isn't researched yet") end
      local why = core_proto.recipe_refusal(item.place_result, recipe, rec.entity.surface)
      if why then util.fail(why) end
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
    local own_tower = ledger.loop_tower(rec, item.place_result.name, at)
    local adjacent = (args.farm_chest or own_tower) and site.FARM_ADJACENT or nil
    local refusal, taken = site.tower_refusal(e.surface, e.force, item.place_result.name, at, dir4, adjacent, own_tower)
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
      note = note and words.say(note)
      if problem then util.fail(problem) end
    end
    -- A drill with `output = "chest"`: the chest goes in with it, at its drop position (chosen once it stands).
    local out_chest, chest_fetch
    if args.output ~= nil then
      if args.output ~= "chest" then util.fail("output can only be \"chest\" (a chest placed with the drill, at its output)") end
      if item.place_result.type ~= "mining-drill" then util.fail("output = \"chest\" is for placing a mining drill") end
      local chest_steps
      out_chest, chest_fetch, chest_steps = drill_chest(rec)
      for _, step in ipairs(chest_steps or {}) do takes = takes or {} takes[#takes + 1] = step end
    end
    if snap_note then note = (note and (note .. ". ") or "") .. words.say(snap_note) end
    -- A lab one gap (a tile) from a lab of this force, in a row or a column: packs pass from one to the next by an inserter in the gap, so only
    -- the first needs packs put into it. Said with the spot and the direction, when no inserter is there yet.
    if item.place_result.type == "lab" then
      for _, other in ipairs(core_labs.standing(e.surface, e.force, {position = at, radius = 6})) do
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
    -- (Before anything is made or walked to for it.)
    local refused = ahead_refusal(rec, {item = args.item, entity = item.place_result.name, position = at, direction = direction,
      own_tower = own_tower, adjacent = adjacent})
    if refused then util.fail(refused) end
    if craft_first and not to_gather then craft_one(rec, args.item) end
    -- Where the game will really put it, so stepping out of the way checks the right spot.
    local job = {item = args.item, entity = item.place_result.name, position = at, recipe = args.recipe, own_tower = own_tower, adjacent = adjacent, snap_drill = snap_drill and snap_drill.unit_number or nil,
      direction = direction, no_direction = args.direction == nil, asked = args.snap or args.asked, belt_type = args.belt_type, note = note, to_gather = to_gather, guard = args.guard, back = args.back, out_chest = out_chest, chest_fetch = chest_fetch,
      describe = ((to_gather and "getting what a " .. args.item .. " needs, then placing it") or placing(args.item)) ..
        (item.place_result.type == "agricultural-tower" and note and (" (" .. note .. ")") or "")}
    if takes then fetch_first(rec, job, takes) end
    if fetch then
      obtain.start(rec, job, {item = args.item, need = args.ahead or 1})
      job.describe = "taking " .. args.item .. " from the base to place it"
    end
    return job
  end,
  tick = function(rec, job)
    local e = rec.entity
    if job.obtain then
      if not obtain.tick(rec, job) then return nil end
      job.describe = placing(job.item)
      if e.get_item_count(job.item) == 0 then
        local takes
        job.to_gather, takes = to_make(rec, job.item)
        if takes then fetch_first(rec, job, takes) end
        if not job.to_gather then craft_one(rec, job.item) end
      end
    end
    if job.making then
      if not kinds.steps.tick(rec, job.making) then return nil end
      job.making, job.walk = nil, nil
    end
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
    if job.chest_fetch then
      if not obtain.tick(rec, job.chest_fetch) then return nil end
      local chest, _, steps = drill_chest(rec, true)
      job.chest_fetch, job.out_chest = nil, chest
      if steps then
        fetch_first(rec, job, steps)
        return nil
      end
    end
    -- (A goal's build doesn't walk into a nest, one that came after its site was chosen either: asked once a step. On a nest's
    -- ground and deadly by it now: behind our turrets, or by a quiet spawner, a standing line is still put back.)
    local auto = rec.job and rec.job.auto
    if auto and auto.goal_id and not job.ground_checked then
      local nest = jobs_walking.nest_on(e, job.position)
      if nest then util.fail(nest.words, nest) end
      job.ground_checked = true
    end
    local part = {entity = job.entity, position = job.position, direction = job.direction, own_tower = job.own_tower,
      row = "order", by_itself = by_itself(rec)}
    local built, no = put_down.tick(rec, job, part, PLACING)
    if not no then return built end
    -- (A goal may have been planned there since the order began.)
    if no.code == "goal" then util.fail(reserved_refusal(rec, job, no.answer.goal)) end
    if no.code == "mod" then util.fail("Not placed: " .. no.why) end
    if no.code == "game" then blocked(rec, job, no.answer) end
    util.fail(no.why, no.walk)
  end,
}

P.kind_place = kind_place

return P
