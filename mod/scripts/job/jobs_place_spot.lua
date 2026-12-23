-- Job part, place spots: clearing nature, drill spot checks, drill outlet and furnace notes, drill reach, container at drill.
local shared = require("scripts.job.jobs_shared")
local handcraft = require("scripts.core.handcraft")
local M = shared.facade
local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local containers = require("scripts.core.containers")
local goals = require("scripts.production.goals")
local jobs_find = require("scripts.job.jobs_find")
local SMELTING = jobs_find.SMELTING

local P = {}

-- Half the width and height of a building about to be placed, and whether the engineer stands in its way.
-- (Not geometry.in_the_way: that is what stands there, this is whether the engineer's own body does, with half a tile to spare.)
local function in_the_way(e, job)
  local box = prototypes.entity[job.entity].collision_box
  local hx, hy = (box.right_bottom.x - box.left_top.x) / 2, (box.right_bottom.y - box.left_top.y) / 2
  if job.direction == defines.direction.east or job.direction == defines.direction.west then hx, hy = hy, hx end
  local p = job.position
  return math.abs(e.position.x - p.x) < hx + 0.5 and math.abs(e.position.y - p.y) < hy + 0.5, hx, hy
end

-- Trees and rocks (and grown plants) where a building is about to go, and picks up items lying there (into the inventory, with their state).
-- (A farm's own inserter, chest and poles stand among its crops: a plant on their spot is harvested like any other.)
local FARM_PARTS = {container = true, inserter = true, ["electric-pole"] = true}
local CLEAR_PATIENCE = 20 * 60 -- ticks of real mining of one thing before the instant mine_entity takes over

-- The next minable thing in the footprint, or nil when the spot is clear.
-- (Not geometry.in_the_way: this picks what to clear by hand, plants and items included whether or not the building collides with them.)
local function next_in_the_way(e, job, rec)
  local box = prototypes.entity[job.entity].collision_box
  local w, h = box.right_bottom.x, box.right_bottom.y
  if job.direction == defines.direction.east or job.direction == defines.direction.west then w, h = h, w end
  local p = job.position
  for _, thing in ipairs(e.surface.find_entities_filtered{area = {{p.x - w, p.y - h}, {p.x + w, p.y + h}},
      type = {"tree", "simple-entity", "item-entity", "plant"}}) do
    -- (A grown rock plant (Obsidiax's) in the way is harvested like a tree, but never a crop of one of the engineer's own farms' towers.)
    if thing.valid and thing.type == "plant" and not job.own_tower and not FARM_PARTS[prototypes.entity[job.entity].type]
        and rec and goals.in_farm_area(rec, thing.position) then
      -- (left standing)
    elseif thing.valid and thing.type == "item-entity" then
      -- (What fits, with its state; the rest stays on the ground. By script, as the game itself hands a builder what lies where it
      -- builds; `picking_state` would take everything within its reach, off belts too.)
      util.move_stack(thing.stack, e.get_main_inventory())
      if thing.valid and not thing.stack.valid_for_read then thing.destroy() end
    elseif thing.valid and thing.minable and not (job.unclearable and job.unclearable[thing.unit_number or 0]) then
      return thing
    end
  end
end

-- One tick of clearing a building's spot (`where` = {entity, position, direction} when the spot isn't the job's own), as a player does it: the character mines each tree or rock itself (mining_state on the selected
-- thing, upkept every tick like kind pickup; the game takes the mining time, gives the products to the character's inventory and raises
-- the events). Returns true while something is still being mined (call again next tick), false when the spot is clear. A thing the mining
-- doesn't finish in CLEAR_PATIENCE ticks (or out of reach) is mined at once by mine_entity, the same mining as the player's but instant.
local function clear_nature(e, job, rec, where)
  local target = job.mining
  if not (target and target.valid) then
    target = next_in_the_way(e, where or job, rec)
    job.mining, job.mining_since = target, game.tick
    if not target then return false end
  end
  if game.tick - job.mining_since > CLEAR_PATIENCE or not e.can_reach_entity(target) then
    if not e.mine_entity(target, false) then
      job.unclearable = job.unclearable or {}
      job.unclearable[target.unit_number or 0] = true
    end
    job.mining = nil
    return true
  end
  -- Select the thing itself: by position, a tree overlapping it can be selected instead (and mined).
  e.selected = target
  if e.selected ~= target then e.update_selected_entity(target.position) end
  e.mining_state = {mining = true, position = target.position}
  return true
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

-- What `drill` mines, by the ground under it.
local function mined_item(drill)
  -- mining_target stays empty until the drill has fuel, so look at the ore under it.
  local name = next(drill_resources(drill.surface, drill.prototype, drill.position))
  local ore = name and prototypes.entity[name]
  local product = ore and ore.mineable_properties.products
  return product and product[1] and product[1].name
end
-- Whether a furnace can smelt what `drill` mines (ores and stone, not coal).
local function smeltable(drill)
  local product = mined_item(drill)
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
  if util.gives_fluid(drill) then return "What it mines is a fluid: it leaves by the drill's pipe connection" end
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

-- A drill and a furnace just joined (`placed` is either): a furnace that takes nothing without a recipe is set to what the drill mines.
-- `own`: the furnace is the engineer's (smelter.unset).
function P.set_furnace(placed, own)
  if placed.type == "mining-drill" then
    local target = util.drill_target(placed)
    if target and smelter.unset(target, own) then smelter.fed_with(target, mined_item(placed)) end
  elseif smelter.unset(placed, own) then
    for _, drill in ipairs(placed.surface.find_entities_filtered{type = "mining-drill", force = placed.force, position = placed.position, radius = 4}) do
      if util.drill_target(drill) == placed and smelter.fed_with(placed, mined_item(drill)) then return end
    end
  end
end

-- For a just-placed furnace: which drill feeds it, or why a drill next to it doesn't.
local function furnace_input_note(furnace)
  local unfed = {}
  for _, drill in ipairs(furnace.surface.find_entities_filtered{type = "mining-drill", force = furnace.force,
    position = furnace.position, radius = 4}) do
    local target = util.drill_target(drill)
    if target == furnace then
      return "Fed by the " .. drill.name .. " at " .. serpent.line(util.pos(drill.position))
    elseif not target and not util.gives_fluid(drill) then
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

-- A container goes where a drill of this force drops its output, not beside it: how far from where it was asked for such a spot still takes it.
local DRILL_SNAP = 5

local CONTAINERS = containers.CHEST_SET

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
    if own_drill(rec, drill) and not util.gives_fluid(drill) then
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
  return handcraft.count(e, "wooden-chest") > 0 and "wooden-chest" or nil
end

P.CONTAINERS = CONTAINERS
P.check_drill_spot = check_drill_spot
P.chest_item = chest_item
P.clear_nature = clear_nature
P.next_in_the_way = next_in_the_way
P.clear_spot = clear_spot
P.container_at_drill = container_at_drill
P.drill_output_note = drill_output_note
P.furnace_input_note = furnace_input_note
P.in_the_way = in_the_way
P.own_drill = own_drill
P.snapped = snapped
P.tile_of = tile_of

return P
