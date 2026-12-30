-- Getting anything else, by hand: hand machines and furnaces, hand smelting from sources and the obtain step (acquire's last resort).

local locate = require("scripts.core.where")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local crafts_queue = require("scripts.crew.crafts")
local jobs = require("scripts.job.jobs")
local smelter = require("scripts.core.smelter")
local feed = require("scripts.job.feed")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local power = require("scripts.knowledge.power")
local goals = require("scripts.production.goals")
local cells = require("scripts.production.cells")
local ap_core = require("scripts.auto.autopilot_core")
local ap_survey = require("scripts.auto.autopilot_survey")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local compat = require("scripts.compat.loader")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_place = require("scripts.auto.autopilot_place")
local ap_helpers = require("scripts.auto.autopilot_helpers")
local ap_sources = require("scripts.auto.autopilot_sources")
local by_type = require("scripts.core.built")
local claims = require("scripts.production.claims")
local FURNACE = ap_core.FURNACE
local NORTH = ap_core.NORTH
local state = ap_core.state
local tell = ap_core.tell
local fuel = ap_survey.fuel
local take = ap_actions.take
local round = ap_actions.round
local can_place = ap_layout.can_place
local owner_clear = ap_layout.owner_clear
local offsets = ap_layout.offsets
local REACH = 20 -- tiles: how far offsets() reaches each way
local get_items = ap_acquire.get_items
local H = ap_helpers.H
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- The machine the engineer smelts `recipe` in by hand (hand_smelt): the stone furnace where it takes it, else a burner
-- machine making its category that works here, can be had (its recipe enabled) and has a fuel here (Obsidiax's
-- foundry for the bacteria that give plates and cubes). Nil when there's none.
function P.hand_machine(rec, recipe)
  local e = rec.entity
  local furnace = prototypes.entity[FURNACE]
  if furnace and util.crafted_by(recipe, furnace.crafting_categories) then return FURNACE end
  -- (Kept for the tick, as belt_makeable: asked for each recipe of an item many times in a decision.)
  if M.machine_tick ~= game.tick then M.machine_tick, M.machine_cache = game.tick, {} end
  local key = rec.id .. "|" .. e.force.index .. "|" .. e.surface.index .. "|" .. recipe.name -- (no key of the save)
  if M.machine_cache[key] ~= nil then return M.machine_cache[key] or nil end
  local found = false
  -- (Items in and out only: a fluid recipe isn't something to feed by hand.)
  local plain = true
  for _, x in ipairs(recipe.products) do plain = plain and x.type == "item" end
  for _, x in ipairs(recipe.ingredients) do plain = plain and x.type == "item" end
  -- (The prototypes' own tests first: the force's recipe for a machine is asked only of one that could smelt this.)
  for _, name in ipairs(plain and M.burner_machines() or {}) do
    local p = prototypes.entity[name]
    if not found and util.crafted_by(recipe, p.crafting_categories) then
      local item = p.items_to_place_this and p.items_to_place_this[1]
      local r = item and handcraft.enabled_for(e.force, item.name)
      if r and r.enabled and M.reach.surface_ok(p, e.surface) and M.reach.fuel_for(p, e.surface, e.force, M.search_center(rec)) then
        found = name
      end
    end
  end
  M.machine_cache[key] = found
  return found or nil
end

-- Whether `entity` is a machine of ours smelting by hand (hand_smelt).
function P.is_hand_machine(rec, entity)
  for _, at in pairs(state(rec).hand_spots or {}) do
    if math.abs(at.x - entity.position.x) < 0.6 and math.abs(at.y - entity.position.y) < 0.6 then return true end
  end
  return false
end

-- The machines (assembling machines and furnaces, by name) a hand machine may be.
function P.machine_list()
  if not M.machine_names then
    M.machine_names = {}
    for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = {"assembling-machine", "furnace"}}})) do
      M.machine_names[#M.machine_names + 1] = name
    end
    table.sort(M.machine_names)
  end
  return M.machine_names
end

-- Of those, the ones that burn fuel and aren't hidden (from the prototypes alone, so worked out once).
function P.burner_machines()
  if not M.burner_names then
    M.burner_names = {}
    for _, name in ipairs(M.machine_list()) do
      local p = prototypes.entity[name]
      if not p.hidden and M.reach.burner(p) then M.burner_names[#M.burner_names + 1] = name end
    end
  end
  return M.burner_names
end

-- The same from the prototypes alone (any recipe, enabled or not): some recipe giving `item` is crafted by a burner machine that burns it.
function P.hand_made_static(item)
  M.static_made = M.static_made or {}
  if M.static_made[item] ~= nil then return M.static_made[item] end
  local found = false
  for _, name in ipairs(M.sources.smelted_by(item)) do
    local r = prototypes.recipe[name]
    for _, mname in ipairs(r and not r.hidden and M.machine_list() or {}) do
      local p = prototypes.entity[mname]
      local b = M.reach.burner(p)
      if b and not p.hidden and M.reach.burns(b, item) and util.crafted_by(r, p.crafting_categories) then found = true end
    end
  end
  M.static_made[item] = found
  return found
end

-- Whether `item` (a fuel) is only made by a hand machine that burns it (Obsidiax's cubes from the foundry's bacteria recipes).
function P.hand_made(rec, item)
  for _, name in ipairs(M.sources.smelted_by(item)) do
    local r = rec.entity.force.recipes[name]
    local machine = r and r.enabled and M.hand_machine(rec, r.prototype)
    local proto = machine and machine ~= FURNACE and prototypes.entity[machine]
    if proto and M.reach.burns(M.reach.burner(proto), item) then return true end
  end
  return false
end

-- The entity types whose prototypes burn fuel (not the character's): from the prototypes alone.
local burner_types
local function fuel_types()
  if not burner_types then
    local seen = {}
    for _, p in pairs(prototypes.entity) do
      if p.burner_prototype and p.type ~= "character" then seen[p.type] = true end
    end
    burner_types = sorted.keys(seen)
  end
  return burner_types
end

-- The engineer's own burner (rec.built) holding the most of fuel `item` in its fuel slots, other than the hand machines: where the cubes a
-- model put into a tower or a foundry by hand are taken back from. entity, count; nil when none holds any.
function P.reclaimable(rec, item)
  local best, most
  for _, t in ipairs(fuel_types()) do -- (the unit number breaks ties: the order of these doesn't matter)
    for _, entity in pairs(by_type.of(rec, t)) do
      if entity.valid and not M.is_hand_machine(rec, entity) then
        local fi = entity.get_fuel_inventory()
        local n = fi and fi.get_item_count(item) or 0
        if n > 0 and (not best or n > most or (n == most and entity.unit_number < best.unit_number)) then best, most = entity, n end
      end
    end
  end
  return best, most
end

-- Where `item` sits in fuel slots of the force's machines that aren't the engineer's own (a player's, left alone): " (it sits in ...)" or "".
function P.fuel_sitting(rec, item)
  local e, out = rec.entity, {}
  for _, entity in ipairs(e.surface.find_entities_filtered{position = M.search_center(rec), radius = 200, force = e.force, type = fuel_types()}) do
    local fi = entity.get_fuel_inventory()
    if fi and fi.get_item_count(item) > 0 and not by_type.own(rec, entity.unit_number) then
      out[#out + 1] = fi.get_item_count(item) .. " in the " .. entity.name .. " at " .. math.floor(entity.position.x) .. "," .. math.floor(entity.position.y)
    end
    if #out >= 3 then break end
  end
  return #out > 0 and (" (" .. item .. " sits in machines that aren't the engineer's own, left alone: " .. table.concat(out, ", ") .. ")") or ""
end

-- The fuel `proto` (a hand-fed machine) is started with, that doesn't wait on the machine itself: one its burner takes
-- that is held or in a starter chest, else one got another way (mined, or smelted in a machine other than this one: Obsidiax's cubes
-- come out of the foundry that burns them, so they never are). Nil and the text of the cycle when there's none (kept in `rec.fuel_cycle`).
-- Kept for the tick.
function P.machine_fuel(rec, proto)
  local e = rec.entity
  if M.fuel_tick ~= game.tick then M.fuel_tick, M.fuel_cache, M.fuel_busy = game.tick, {}, {} end
  local key = rec.id .. "|" .. e.force.index .. "|" .. proto.name
  local hit = M.fuel_cache[key]
  if hit ~= nil then return hit[1], hit[2] end
  -- (Asked again inside itself, through the smelting of a fuel: that is the cycle.)
  if M.fuel_busy[key] then return nil, "cycle" end
  M.fuel_busy[key] = true
  local burner = M.reach.burner(proto)
  local sup = goals.farm_supplies(e, M.search_center(rec))
  local found
  for _, f in ipairs(M.reach.fuels()) do
    if not found and M.reach.burns(burner, f.name) and ((sup.held[f.name] or 0) > 0 or (sup.chest[f.name] or 0) > 0) then found = f.name end
  end
  -- (Cubes a model put into a machine of ours by hand are taken back from it: hand_smelt does it.)
  for _, f in ipairs(found and {} or M.reach.fuels()) do
    if not found and M.reach.burns(burner, f.name) and M.reclaimable(rec, f.name) then found = f.name end
  end
  found = found or goals.outside and goals.outside.brought_fuel(rec, proto)
  local cyclic
  for _, f in ipairs(found and {} or M.reach.fuels()) do
    if not found and M.reach.burns(burner, f.name) then
      if M.minable_near(rec, f.name) then
        found = f.name
      else
        -- (Asked while this machine is being looked at, its own recipes are passed over: what is left is another way, or none.)
        if M.smelt_recipe(rec, f.name, 1) then
          found = f.name
        else
          for _, name in ipairs(M.sources.smelted_by(f.name)) do
            local r = e.force.recipes[name]
            if r and r.enabled and M.hand_machine(rec, r.prototype) == proto.name then cyclic = cyclic or f.name end
          end
        end
      end
    end
  end
  M.fuel_busy[key] = nil
  local why
  if not found and cyclic then
    why = "the " .. proto.name .. " burns only " .. cyclic .. " (nothing else it takes can be had here), and " .. cyclic ..
      " comes out of smelting in the same " .. proto.name .. ": it needs " .. M.FUEL_START .. " " .. cyclic ..
      " once, from your starter chest or your owner" .. M.fuel_sitting(rec, cyclic) .. " (cycle)"
    rec.fuel_cycle = {item = cyclic, text = why, tick = game.tick}
  end
  M.fuel_cache[key] = {found, why}
  return found, why
end
P.FUEL_START = 2 -- (what a first batch of a hand machine takes)

-- Whether a hand machine `name` of ours stands with fuel in it (hand_spots): it needs no first fuel.
function P.running_machine(rec, name)
  local e = rec.entity
  for _, at in pairs(state(rec).hand_spots or {}) do
    local m = util.standing(e.surface, e.force, name, at, 0.5)
    local fi = m and m.get_fuel_inventory()
    if fi and not fi.is_empty() then return true end
  end
  return false
end

-- An enabled recipe `item` is smelted with by hand, from one ingredient the engineer can come by (recipes by name): the
-- stone furnace's, or one a burner machine takes (hand_machine) that gives more of `item` for the ingredient (Obsidiax's
-- bacteria: 1-3 plates in a furnace, 1-10 and cubes in the foundry). With `any`, failing that the first enabled one: its
-- output may be waiting in a furnace.
function P.smelt_recipe(rec, item, depth, any)
  local force = rec.entity.force
  local first, best, best_yield, best_standing
  for _, name in ipairs(M.sources.smelted_by(item)) do
    local r = force.recipes[name]
    local machine = r and r.enabled and not r.hidden and M.hand_machine(rec, r.prototype)
    -- (A machine that burns what its own recipes give needs another fuel for the first batch, or one standing already with fuel in it;
    -- else the stone furnace's recipe, if there is one, is what is smelted.)
    if machine and machine ~= FURNACE and not M.running_machine(rec, machine) and not M.machine_fuel(rec, prototypes.entity[machine]) then
      machine = nil
    end
    if machine then
      if M.obtainable(rec, r.ingredients[1].name, (depth or 0) + 1) then
        local yield = M.makes(r, item) / r.ingredients[1].amount
        -- (The same yield: the recipe a machine of ours is set to already, so it isn't switched back and forth.)
        local standing = machine ~= FURNACE and (state(rec).hand_spots or {})[name] ~= nil
        if not best or yield > best_yield + 1e-9 or (standing and yield > best_yield - 1e-9 and not best_standing) then
          best, best_yield, best_standing = r, yield, standing
        end
      end
      first = first or r
    end
  end
  return best or (any and first) or nil
end

-- How many `item` one craft of `recipe` makes.
function P.makes(recipe, item)
  local n = 0
  for _, p in ipairs(recipe.products) do
    if p.name == item then n = n + M.sources.amount(p) end
  end
  return n > 0 and n or 1
end

-- How many `plate` the furnaces will still make with `recipe`: the craft under way, and its ingredient in
-- the input of a furnace that is smelting it or idle (a furnace busy with another recipe doesn't count;
-- nor does an output slot: iron plates in an iron furnace aren't steel on its way).
function P.smelting(w, plate, recipe)
  local ore, per = recipe.ingredients[1].name, recipe.ingredients[1].amount
  local makes, n = M.makes(recipe, plate), 0
  for _, furnace in ipairs(w.furnaces) do
    local current = furnace.is_crafting() and furnace.get_recipe()
    if not current or current.name == recipe.name then
      local input = furnace.get_inventory(defines.inventory.crafter_input)
      n = n + math.floor((input and input.get_item_count(ore) or 0) / per) * makes
      if current then n = n + makes end
    end
  end
  return n
end

-- A furnace holding nothing but `recipe`'s ingredient and `plate` (one smelting something else is left alone).
function P.free_for(furnace, recipe, plate)
  local input = furnace.get_inventory(defines.inventory.crafter_input)
  for _, it in ipairs(input and input.get_contents() or {}) do
    if it.name ~= recipe.ingredients[1].name then return false end
  end
  -- (Its outputs: the plates, and what else the recipe makes beside them, Obsidiax's cubes.)
  local products = {[plate] = true}
  for _, p in ipairs(recipe.products) do products[p.name] = true end
  for _, it in ipairs(furnace.get_output_inventory().get_contents()) do
    if not products[it.name] then return false end
  end
  return true
end

-- A spot near home for a building `name` fed by hand (a furnace, a burner lab): off resources, out of goals' blocks and planned
-- areas, a tile's margin round it; odd sizes centered on a tile.
local function hand_spot(rec, name)
  local s, e = state(rec), rec.entity
  local home = locate.home(rec)
  local avoid = cells.keep_out(rec, s, H)
  local proto = prototypes.entity[name]
  local odd = proto and proto.tile_width % 2 == 1 and 0.5 or 0
  local half = proto and math.ceil(proto.tile_width / 2) + 1 or 2
  -- (Where machines freeze (Obsidiax), the first spot that stays warm: round home, the nearest liquid of each kind (lava shores, which
  -- its compat pack heats) and heat source, as a column's (cells.find_column). Heat is only looked for with a heat source within reach
  -- of the spots, as before, else the first spot.)
  local cold = proto and M.site.needs_heat(e.surface, proto)
  -- (No heat source within reach of any ring below, and no pack heating here: nothing can be warm.)
  if cold and not M.site.heat_reaches(e.surface, geometry.box_around(home, 256 + REACH + half + 1)) then return nil end
  local anchors, liquids_due = {home}, cold
  local function add_liquids()
    liquids_due = false
    local near = power.nearest_fluids(e.surface, home, 256)
    for _, label in ipairs(sorted.keys(near)) do anchors[#anchors + 1] = near[label].position end
  end
  if cold then
    -- (A shore only warms where a pack heats it: elsewhere the liquids, a long search, are asked last, when nothing else has room.)
    if compat.may_heat(e.surface) then add_liquids() end
    local heat = M.site.nearest_heat(e.surface, home, 64)
    if heat then anchors[#anchors + 1] = heat.position end
  end
  -- (A cold machine with no warm spot at all isn't put where it would freeze, unless a heat source is near enough to build on.)
  local fallback = not cold or M.site.nearest_heat(e.surface, home, 24) ~= nil
  local first
  local i = 0
  while true do
    i = i + 1
    if not anchors[i] and liquids_due then add_liquids() end
    local anchor = anchors[i]
    if not anchor then break end
    local hx, hy = math.floor(anchor.x + 0.5), math.floor(anchor.y + 0.5)
    -- (A ring no heat reaches has no warm spot: looked through only for the fallback.)
    local heated = not cold or M.site.heat_reaches(e.surface, geometry.box_around({x = hx, y = hy}, REACH + half + 1))
    local ring = (heated or (fallback and not first)) and offsets() or {}
    -- (Of all that is claimed on the surface only what lies about this ring.)
    local taken = claims.round(avoid, geometry.box_around({x = hx, y = hy}, REACH + half + 1))
    for _, o in ipairs(ring) do
      local p = {x = hx + o[1] + odd, y = hy + o[2] + odd}
      local area = geometry.box_around(p, half)
      -- (With the fallback settled only a warm spot can still win: asked first, it costs least.)
      local warm = cold and M.site.stays_warm(e.surface, name, p, 0)
      local clear = (not cold or warm or (fallback and not first)) and not s.skip[p.x .. "," .. p.y] and claims.free(taken, area)
      if clear and e.surface.count_entities_filtered{area = area, type = "resource", limit = 1} == 0
          and util.can_place_cold(e.surface, e.force, name, p, NORTH) and owner_clear(e.surface, e.force, p) then
        -- (A spot that doesn't stay warm is the fallback `first` below, not a refused one.)
        if not cold or warm then return p end
        first = first or p
      end
    end
  end
  if fallback then return first end
end
-- (It asks about towers and heat at every spot of a wide ring: once an area, site.scanning.)
function P.hand_spot(rec, name) return M.site.scanning(hand_spot, rec, name) end

-- A burner lab `name` (cells.lab_for chose it: it takes the research's packs) near home, without poles,
-- fueled with the world's fuel where it burns that, else its own (reach.fuel_for). Planned once (kept
-- while it's gathered for). Nil, why and true when it can't be built.
function P.burner_lab(rec, w, name)
  local s, e = state(rec), rec.entity
  local proto = prototypes.entity[name]
  local item = proto.items_to_place_this and proto.items_to_place_this[1]
  if not item then return nil, name .. " can't be placed", true end
  -- (Only a burner lab needs fuel; a heat or void one is warmed or needs nothing: its spot is what matters, hand_spot.)
  local fuel_item
  if util.energy_kind(proto) == "burner" then
    fuel_item = goals.work_fuel(e, util.PRIME_FUEL)
    if not M.reach.burns(proto.burner_prototype, fuel_item) then
      fuel_item = M.reach.fuel_for(proto, e.surface, e.force, M.search_center(rec))
    end
    if not fuel_item then return nil, name .. " needs fuel; none obtainable here", true end
  end
  -- (A lab standing on the spot counts only when it's the engineer's own: someone else's is left alone.)
  local spot = s.burner_lab
  local there = spot and spot.name == name and util.standing(e.surface, nil, name, {spot.x, spot.y}, 0.5)
  local own = there and by_type.own(rec, there.unit_number)
  if not (spot and spot.name == name and (own or (not there and can_place(e.surface, e.force, name, spot, NORTH)))) then
    local p = M.hand_spot(rec, name)
    if not p then return nil, "there's no room near home for a " .. name, true end
    spot = {x = p.x, y = p.y, name = name}
    s.burner_lab = spot
  end
  local how, steps, why = ap_place.stage(rec, w, {label = "lab", places = {{item.name, {position = {x = spot.x, y = spot.y}}}}, extra = fuel_item and {{fuel_item, util.PRIME_FUEL}} or nil, works = not rec.deciding_goal and s.works or nil, row = "try", as_stands = true})
  if how == "wait" then return steps, why end
  if how == "done" and steps.out then return nil, steps.out end
  if fuel_item then steps[#steps + 1] = {action = "insert", item = fuel_item, count = util.PRIME_FUEL, x = spot.x, y = spot.y} end
  return {kind = "steps", describe = "building a " .. name .. " near home", args = {steps = steps}}
end
H.burner_lab = M.burner_lab
-- (salvage.lua's.)
H.mine_near, H.minable_near = ap_sources.mine_near, ap_sources.minable_near
H.fuel_item = function(e) return goals.fuel_item(e.surface, e.force) end
H.keep_out = function(rec) return cells.keep_out(rec, state(rec), H) end
H.search_center = ap_sources.search_center
H.smelt_recipe = M.smelt_recipe
-- (goals.can_have's: whether the engineer can get all of `bill`, counting what it holds at every level, ore cooking included.)
H.gathers = function(rec, bill)
  return not jobs.bill_lacks(rec, bill, function(name) return goals.outside.in_machines(rec, name) end)
end
H.hand_machine = M.hand_machine
H.hand_spot = M.hand_spot
-- (A goal's prerequisite steps, salvage.lua's: the same executor keep-busy's trigger steps use.)
H.unlock_advance = function(rec, w, tech, h) return M.unlock.advance(rec, w, tech, h) end

-- (get_items calls acquire, which may come back here for an ingredient: at most a few deep in a tick.)
function P.nested(rec, fn, key)
  local s = state(rec)
  if s.nest_tick ~= game.tick then s.nest_tick, s.nest, s.nest_stack = game.tick, 0, {} end
  -- (`key`: what this level gets; the same one asked again inside itself is a cycle, said as that and not nested further.)
  if key and s.nest_stack[key] then
    local c = rec.fuel_cycle
    -- (Said as a cycle only when it is the fuel's: the text of a real cycle carries "(cycle)" and may block the goal; this one only stops the nesting.)
    return nil, (c and c.tick == game.tick and c.text) or ("getting " .. key .. " needs " .. key .. " itself; waiting"), true
  end
  if s.nest >= 4 then return nil, "can't work out how to get it", true end
  s.nest = s.nest + 1
  if key then s.nest_stack[key] = true end
  local action, waiting, busy = fn()
  if key then s.nest_stack[key] = nil end
  s.nest = s.nest - 1
  return action, waiting, busy
end

-- `short` more `plate` smelted by `recipe` in a machine fed by hand near home (hand_machine: the stone furnace, or Obsidiax's
-- foundry set to the bacteria recipe, where it stays warm): the one used before while it's free, else a new one. Its ingredient,
-- fuel and the machine are gathered first (get_items), what a starter chest holds of the machine and a fuel nothing here makes
-- yet (the first cubes) taken from there.
function P.hand_smelt(rec, w, plate, short, recipe)
  local s, e = state(rec), rec.entity
  local ore, per = recipe.ingredients[1].name, recipe.ingredients[1].amount
  local count = math.min(select(2, handcraft.ore_for(recipe, plate, short)), 50)
  -- Only a farm's chest gives the ore (no wild plant near): what is there now, one batch, smelted at once: the bacteria turn to stone in 5
  -- minutes. Nothing there yet: waited for, said.
  -- (Also the wild plants: the red-science goal smelted them all before the seed goal's line was up, and then nothing gave plates for it.)
  if #goals.farms_of(rec, ore) > 0 and M.seed_pending(rec) then
    return nil, "waiting for the goal making the " .. ore .. " farm's seeds to be built: the " .. ore .. " is kept for it"
  end
  if not M.minable_near(rec, ore) and #goals.farms_of(rec, ore) > 0 then
    local avail = crafts_queue.free(rec, ore) + goals.farm_stock(rec, ore)
    if avail < per then
      -- (Plates to come while the farms give: ten minutes without a harvest and nobody's are held back for them.)
      local reaped = 0
      for _, farm in ipairs(goals.farms_of(rec, ore)) do reaped = reaped + (farm.farm.harvested or 0) end
      local coming = ap_acquire.still_coming(rec, "harvest:" .. ore, reaped, 36000)
      return nil, "waiting for " .. ore .. " in the harvest chest of its farm goal (the farm is automated; the engineer carries one batch at a time to smelt it at once)",
        coming and {code = "smelting", item = plate} or nil
    end
    count = math.min(count, math.floor(avail / per) * per)
  end
  local machine = M.hand_machine(rec, recipe.prototype) or FURNACE
  local proto = prototypes.entity[machine]
  local by_recipe = machine ~= FURNACE
  local item = proto.items_to_place_this[1].name
  local fuel_item, cycle
  if by_recipe then
    fuel_item, cycle = M.machine_fuel(rec, proto)
    -- (One of ours standing with fuel in it is refuelled from what comes out of it: the cubes held.)
    if not fuel_item and M.running_machine(rec, machine) then
      fuel_item = goals.burner_fuel(proto, e.surface, e.force, M.search_center(rec))
    end
  else
    fuel_item = goals.work_fuel(e, 5)
  end
  if not fuel_item then return nil, cycle or ("nothing here fuels the " .. machine .. " to smelt " .. plate) end
  -- (Only the engineer's own machine at that spot: someone else may have built there since.)
  local function standing(at)
    local m = at and util.standing(e.surface, e.force, machine, at, 0.5)
    return m and by_type.own(rec, m.unit_number) and m or nil
  end
  local at = by_recipe and (s.hand_spots or {})[recipe.name] or s.hand_furnace
  local furnace = standing(at)
  if furnace and not M.free_for(furnace, recipe, plate) then furnace = nil end
  -- A machine of ours standing empty and set to another recipe is switched to this one instead of a second made (the first one
  -- needed the plates this one is for); what it still holds is taken out first.
  local switch
  if by_recipe and not furnace then
    local others = {}
    for name in pairs(s.hand_spots or {}) do
      if name ~= recipe.name then others[#others + 1] = name end
    end
    table.sort(others)
    for _, name in ipairs(others) do
      local m = not switch and standing(s.hand_spots[name])
      if m and not m.is_crafting() and m.get_inventory(defines.inventory.crafter_input).is_empty() then
        if not m.get_output_inventory().is_empty() then
          return round(rec, {take(m)}, "emptying the " .. machine .. " for " .. plate)
        end
        furnace, switch = m, name
      end
    end
  end
  -- One of ours standing for another recipe but busy (crafting, or holding what it is to make): that batch is waited for, not a second
  -- machine made, which would ask for the very plates this smelting is for.
  if by_recipe and not furnace then
    for name in pairs(s.hand_spots or {}) do
      if standing(s.hand_spots[name]) then
        return nil, "waiting for the " .. machine .. " to finish the " .. name .. " it is smelting before it does " .. plate
      end
    end
  end
  local spot = furnace and furnace.position or M.hand_spot(rec, machine)
  if not spot then return nil, "there's no " .. (by_recipe and "warm " or "") .. "room near home for a " .. machine .. " to smelt " .. plate end
  -- (What this batch burns. A recipe machine's fuel it makes itself, and the first are few: two at most.)
  local lit = feed.batch(proto, recipe.prototype, math.ceil(count / per), fuel_item)
  if by_recipe then lit = math.min(lit, 2) end
  local add_fuel = math.max(0, lit - (furnace and fuel(furnace) or 0))
  -- (Too little of another fuel in its slot: taken back, or ours doesn't go in.)
  local fuel_out = furnace and add_fuel > 0 and feed.fuel_out(furnace, fuel_item)
  if fuel_out then add_fuel = lit end
  local list = {{ore, count}}
  if add_fuel > 0 then list[#list + 1] = {fuel_item, add_fuel} end
  if not furnace then list[#list + 1] = {item, 1} end
  local steps = {}
  -- (What a starter chest has of those is taken there: nothing else makes a machine's first fuel.)
  local from_chest = {}
  for _, l in ipairs(by_recipe and list or {}) do
    if l[1] ~= ore then from_chest[#from_chest + 1] = {l[1], math.max(0, l[2] - e.get_item_count(l[1]))} end
  end
  local takes, got = goals.starter_takes(rec.entity, M.search_center(rec), from_chest)
  for _, st in ipairs(takes) do steps[#steps + 1] = st end
  -- Still short of the fuel to start with, and a machine of ours holds some (put there by hand): taken back from the fullest, said.
  local short_fuel = by_recipe and add_fuel > 0 and add_fuel - e.get_item_count(fuel_item) - (got[fuel_item] or 0) or 0
  if short_fuel > 0 then
    local holder, n = M.reclaimable(rec, fuel_item)
    if holder then
      n = math.min(n, short_fuel)
      steps[#steps + 1] = {action = "take", item = fuel_item, count = n, x = holder.position.x, y = holder.position.y}
      got[fuel_item] = (got[fuel_item] or 0) + n
      tell(rec, "Taking " .. n .. " " .. fuel_item .. " back out of the " .. holder.name .. " at " .. math.floor(holder.position.x) .. "," ..
        math.floor(holder.position.y) .. " to start the " .. machine .. ": nothing else makes the first ones.")
    end
  end
  local rest = {}
  for _, l in ipairs(list) do
    local n = l[2] - (got[l[1]] or 0)
    if n > 0 then rest[#rest + 1] = {l[1], n} end
  end
  local action, waiting, busy = M.nested(rec, function() return get_items(rec, w, rest, "smelting " .. plate) end, "smelt:" .. plate)
  if busy then return action, waiting end
  if by_recipe then
    s.hand_spots = s.hand_spots or {}
    if switch then s.hand_spots[switch] = nil end
    s.hand_spots[recipe.name] = {x = spot.x, y = spot.y}
  else
    s.hand_furnace = {x = spot.x, y = spot.y}
  end
  if not furnace then steps[#steps + 1] = {action = "place", item = item, x = spot.x, y = spot.y, recipe = by_recipe and recipe.name or nil} end
  if fuel_out then steps[#steps + 1] = fuel_out end
  if add_fuel > 0 then steps[#steps + 1] = {action = "insert", item = fuel_item, count = add_fuel, x = spot.x, y = spot.y} end
  steps[#steps + 1] = {action = "insert", item = ore, count = count, x = spot.x, y = spot.y,
    recipe = (switch or smelter.by_recipe(proto)) and recipe.name or nil}
  return {kind = "steps", describe = "smelting " .. plate .. " from " .. ore .. " by hand" .. (by_recipe and (" in the " .. machine) or ""),
    spot = not furnace and spot or nil, args = {steps = steps}}
end

-- `count` of `item` mined by hand nearby, or let spoil from something the engineer holds or can get: only
-- what isn't already spoiling in its inventory (every precursor, every stack) is mined or gathered, of the
-- first precursor by name more of which can be gathered, then it waits. Nil when nothing works. What spoils
-- into what is the prototypes' spoil_result (reach.spoils_into): under Gleba Reborn bacteria spoil into
-- spoilage, so it never waits on them for ore.
function P.obtain(rec, w, item, count)
  local e = rec.entity
  local held, why = 0, nil
  for _, from in ipairs(M.reach.spoils_into(item)) do
    local n = e.get_item_count(from)
    if n > 0 then held, why = held + n, why or ("waiting for " .. from .. " to spoil into " .. item) end
  end
  if held >= count then return nil, why end
  if M.minable_near(rec, item) then
    local from = M.from_drills(rec, w, item, count - held)
    if from then return from end
    -- (An owned drill into a chest that works makes it: waited for, never mined beside; a recurring ask gets one.)
    if M.outlet_productive(rec, item) then return nil, "waiting for " .. item .. " from the drill" end
    local outlet, looking = M.recurring_outlet(rec, w, item)
    if outlet or looking then return outlet, looking end
    return M.mine_near(rec, item, count - held)
  end
  for _, from in ipairs(M.reach.spoils_into(item)) do
    if M.obtainable(rec, from, 1, true) then
      local want = e.get_item_count(from) + count - held
      local action, waiting, busy = M.nested(rec, function()
        return get_items(rec, w, {{from, want}}, "getting " .. from .. " to spoil") end)
      if busy then return action, waiting end
      return nil, "waiting for " .. from .. " to spoil into " .. item
    end
  end
  if held > 0 then return nil, why end
end

function P.init(facade) M = facade end
return P
