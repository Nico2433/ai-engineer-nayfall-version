-- Finding water and laying out steam power by it (find water and the build order both use this).
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local poles = require("scripts.knowledge.poles")
local built = require("scripts.core.built")
local M = {}

-- What a steam plant is made of: the pump, the boiler and the engine.
M.PLANT = {"offshore-pump", "boiler", "steam-engine"}

-- Also the one owner of which power plant stands and its coal.

-- The engineer's own boilers that burn fuel, within `radius` of `position` on the surface it stands on: the ones it has to keep in
-- coal. Somebody else's, and a heat exchanger, aren't.
function M.own_boilers(rec, position, radius)
  local n = 0
  for _, b in pairs(built.of(rec, "boiler")) do
    if b.valid and b.prototype.burner_prototype and geometry.distance(b.position, position) <= radius then n = n + 1 end
  end
  return n
end

-- The boiler standing by steam engine `engine`, or nil.
function M.boiler_by(engine)
  return engine.surface.find_entities_filtered{type = "boiler", position = engine.position, radius = 6, force = engine.force}[1]
end

-- Whether any engine of `force` stands on `surface`, the engineer's or not.
function M.engines_standing(surface, force)
  return surface.count_entities_filtered{type = "generator", force = force, limit = 1} > 0
end

-- The belt piece of `force` round `position` (a coal drill) with the most coal on it, of those `may(belt)` lets, and how much.
function M.coal_on_belts(surface, force, position, may)
  local best, best_n
  for _, belt in ipairs(surface.find_entities_filtered{type = "transport-belt", force = force, position = position, radius = 12}) do
    local n = util.held(belt.get_transport_line(1), "coal") + util.held(belt.get_transport_line(2), "coal")
    if n > (best_n or 0) and may(belt) then best, best_n = belt, n end
  end
  return best, best_n
end

-- What an electric energy interface (many mods' generators are one) can go on giving a tick: what it makes, through its output
-- limit; what its buffer holds doesn't last. Only a tertiary one, the default, is missing from a network's maximum_production,
-- which counts what tertiary sources delivered, not what they could: one in another mode is counted there already, or makes nothing.
local limits = {} -- output flow limit a tick by prototype and quality: from prototypes only, the same on every peer
local function could_give(interface)
  local mode = interface.electric_interface_mode
  if mode ~= defines.electric_interface_mode.tertiary_output and mode ~= defines.electric_interface_mode.tertiary_input_output then return 0 end
  local key = interface.name .. "|" .. interface.quality.name
  local limit = limits[key]
  if not limit then
    limit = interface.prototype.electric_energy_source_prototype.get_output_flow_limit(interface.quality)
    limits[key] = limit
  end
  return math.min(interface.power_production, limit)
end

-- How much of what `nets` can produce is drawn (0 to 1), by their own statistics of the last tick: 1 when what draws from
-- them goes short, nil when nothing produces and nothing draws (a bare line, or solar at night). `interfaces`: the electric
-- energy interfaces that may be on them. Accumulators are never spare, only what they delivered is counted, nor a need: what
-- charged them (and interfaces' buffers: the tertiary demand, served last) isn't drawn, or a solar base read full every morning.
local function load_of(nets, interfaces)
  local made, drawn, short = 0, 0, false
  for _, net in ipairs(nets) do
    local flow = net.flow_last_tick
    local can = 0
    for _, interface in ipairs(interfaces) do
      local sub = interface.electric_network
      if sub and sub.parent_network == net then can = can + could_give(interface) end
    end
    local known = flow.maximum_production
    made = made + math.max(known, known - flow.tertiary_output * flow.tertiary_output_usage + can)
    drawn = drawn + math.max(0, flow.maximum_consumption - flow.tertiary_demand * flow.tertiary_demand_usage)
    short = short or flow.maximum_consumption > 0 and flow.consumption_satisfaction < 0.99
  end
  if short then return 1 end
  if made <= 0 then return nil end
  return math.min(1, drawn / made)
end

-- The electric energy interfaces `pole_load` is to know of: those within reach of `near`, asked once for many poles.
function M.interfaces(surface, force, near)
  local filter = poles.source_filter(force, near)
  filter.type = "electric-energy-interface"
  return surface.find_entities_filtered(filter)
end

-- The same of one network: the one `pole` is on.
function M.pole_load(pole, interfaces)
  local sub = pole.electric_network
  return sub and load_of({sub.parent_network}, interfaces)
end

-- That for the networks fed near `near`: engines, solar panels and every other source count alike.
function M.load(surface, force, near)
  local nets, seen, interfaces = {}, {}, {}
  for _, source in ipairs(surface.find_entities_filtered(poles.source_filter(force, near))) do
    if source.type == "electric-energy-interface" then interfaces[#interfaces + 1] = source end
    local id = source.electric_network_id
    if id and not seen[id] then
      seen[id] = true
      local sub = source.electric_network
      local net = sub and sub.parent_network
      local known = false
      for _, other in ipairs(nets) do known = known or other == net end
      if net and not known then nets[#nets + 1] = net end
    end
  end
  return load_of(nets, interfaces)
end

-- Water-like tiles (colliding as water_tile, so they make shores) by what they hold: the tile's fluid
-- (water, lava on Obsidiax, heavy-oil on Fulgora). Built once per
-- load from prototypes only (names sorted, so every peer searches alike): `label[tile]` and `names[label]`.
-- Only "water" tiles feed a steam plant.
local liquid
local function liquids()
  if liquid then return liquid end
  liquid = {label = {}, names = {}, labels = {}}
  local all = {}
  for name, p in pairs(prototypes.tile) do
    -- (Not one that holds no fluid, empty space round a platform: nothing is drawn from it.)
    if p.collision_mask.layers["water_tile"] and p.fluid then all[#all + 1] = name end
  end
  table.sort(all)
  for _, name in ipairs(all) do
    local f = prototypes.tile[name].fluid
    local label = f.name
    liquid.label[name] = label
    if not liquid.names[label] then
      liquid.names[label] = {}
      liquid.labels[#liquid.labels + 1] = label
    end
    table.insert(liquid.names[label], name)
  end
  return liquid
end

-- The water-like tile names holding `fluid` (empty when no tile does).
function M.tiles_of(fluid) return liquids().names[fluid] or {} end

-- Water is tiles, not entities. Search outward by tile name (only tiles holding `fluid`, default "water":
-- lava collides the same way but isn't water), in rings so a big lake can't return hundreds of thousands
-- of tiles in one go; returns the nearest such tile's center. Nil at once when no tile holds it.
local WATER_RADII = {8, 16, 32, 64, 128, 192, 256, 384, 512}
function M.nearest_water(surface, from, max_radius, fluid)
  local names = M.tiles_of(fluid or "water")
  if #names == 0 then return nil end
  local counted
  for _, radius in ipairs(WATER_RADII) do
    radius = math.min(radius, max_radius)
    -- None nearby: past 64 tiles, one count first, so a world without it (Obsidiax, Fulgora) isn't
    -- scanned ring after ring.
    if radius > 64 and not counted then
      counted = true
      if surface.count_tiles_filtered{name = names, position = from, radius = max_radius, limit = 1} == 0 then return nil end
    end
    local best, best_d
    for _, tile in ipairs(surface.find_tiles_filtered{name = names, position = from, radius = radius}) do
      local p = {x = tile.position.x + 0.5, y = tile.position.y + 0.5}
      local d = util.distance(from, p)
      if not best_d or d < best_d then best, best_d = p, d end
    end
    if best or radius >= max_radius then return best, best_d end
  end
end

-- The labels of the water-like kinds some tile holds ("water", "lava", ...), sorted.
function M.labels() return liquids().labels end

-- Up to `limit` tiles of `fluid` within `radius` of `from`, one per 10x10 block, the nearest blocks first (centers): where a shore may be
-- searched for room beside the nearest tile. A bounded scan (`SHORE_SCAN` tiles at most); same answer on every peer.
local SHORE_SCAN = 6000
function M.shore_samples(surface, from, fluid, radius, limit)
  local names = M.tiles_of(fluid)
  if #names == 0 then return {} end
  local best = {}
  for _, tile in ipairs(surface.find_tiles_filtered{name = names, position = from, radius = radius, limit = SHORE_SCAN}) do
    local p = {x = tile.position.x + 0.5, y = tile.position.y + 0.5}
    local k = math.floor(p.x / 10) .. "," .. math.floor(p.y / 10)
    local d = util.distance(from, p)
    local b = best[k]
    if not b or d < b.d or (d == b.d and (p.x < b.p.x or (p.x == b.p.x and p.y < b.p.y))) then best[k] = {p = p, d = d} end
  end
  local list = {}
  for k, b in pairs(best) do list[#list + 1] = {k = k, p = b.p, d = b.d} end
  table.sort(list, function(a, b) if a.d ~= b.d then return a.d < b.d end return a.k < b.k end)
  local out = {}
  for i = 1, math.min(limit, #list) do out[i] = list[i].p end
  return out
end

-- The nearest tile of each water-like kind within `radius` (observe's): {water = {position, d}, lava = {...}}.
function M.nearest_fluids(surface, from, radius)
  local out = {}
  for _, label in ipairs(liquids().labels) do
    local p, d = M.nearest_water(surface, from, radius, label)
    if p then out[label] = {position = p, d = d} end
  end
  return out
end

-- Whether an offshore pump at `p` stands only by water (never lava): every water-like tile around it holds water.
local function pumps_water(surface, p)
  local label = liquids().label
  for _, tile in ipairs(surface.find_tiles_filtered{area = geometry.box_around(p, 1.5), collision_mask = "water_tile"}) do
    if label[tile.name] ~= "water" then return false end
  end
  return true
end

-- A land tile next to `water` (the one closest to `from`): somewhere to stand at the shore.
function M.shore_next_to(surface, water, from)
  local best, best_d
  for _, offset in ipairs({{0, -1}, {1, 0}, {0, 1}, {-1, 0}}) do
    local p = {x = water.x + offset[1], y = water.y + offset[2]}
    local tile = util.tile(surface, p.x, p.y)
    if tile and not tile.collides_with("water_tile") then
      local d = util.distance(from, p)
      if not best_d or d < best_d then best, best_d = p, d end
    end
  end
  return best
end

-- Whether `name` at p, turned `dir` (0-3), has its ground free of every box of `avoid` (nil: no boxes): the one measure of it,
-- for the shore search, the plan and the last look before it is built (two that differ plan and refuse the same spot for
-- ever). Its collision box, less a little: the offshore pump's reaches a tenth past its tiles, and the tile beside it is free.
function M.free(name, p, dir, avoid)
  local mine = geometry.footprint(prototypes.entity[name], p, dir or 0, 0.15)
  for _, a in ipairs(avoid or {}) do
    if geometry.overlaps(mine, a) then return false end
  end
  return true
end

-- Unit steps for directions 0-3 (north, east, south, west); y grows southward.
local STEP = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}

-- Where to build by the water, closest to `from`: an offshore pump (at one of `spots`: fluid_line.pump_step's, facing the
-- water), and when there's room a boiler on the pump's output and a steam engine on the boiler's steam output, which connect
-- as placed. Only water feeds a steam plant, never lava.
local function pumps_from(surface, spots, from, avoid)
  local out = {}
  for _, s in ipairs(spots) do
    if M.free("offshore-pump", s.position, s.direction, avoid) and pumps_water(surface, s.position) then
      out[#out + 1] = {position = s.position, direction = s.direction, d = util.distance(from, s.position)}
    end
  end
  table.sort(out, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    if a.position.y ~= b.position.y then return a.position.y < b.position.y end
    return a.direction < b.direction
  end)
  return out
end

function M.spot(surface, force, spots, from, avoid)
  if not prototypes.entity["offshore-pump"] then return nil end
  local pumps = pumps_from(surface, spots, from, avoid)
  local can_place = util.can_build
  if #pumps == 0 then return nil end
  local function spot(p, dir) return {position = util.pos(p), direction = dir} end
  if prototypes.entity["boiler"] and prototypes.entity["steam-engine"] then
    for _, pump in ipairs(pumps) do
      -- Pump-relative layout (checked in game for every direction): the boiler lies across the pump's
      -- output, 2 tiles back from it, and the engine continues from the boiler's steam side.
      local back, side = STEP[(pump.direction + 2) % 4], STEP[(pump.direction + 3) % 4]
      local turned = (pump.direction + 3) % 4
      local p = pump.position
      local boiler = {x = p.x + 2 * back[1] + 0.5 * side[1], y = p.y + 2 * back[2] + 0.5 * side[2]}
      local engine = {x = boiler.x + 3.5 * side[1], y = boiler.y + 3.5 * side[2]}
      if M.free("boiler", boiler, turned, avoid) and M.free("steam-engine", engine, turned, avoid) and can_place(surface, force, "boiler", boiler, turned)
          and can_place(surface, force, "steam-engine", engine, turned) then
        return {offshore_pump = spot(p, pump.direction), boiler = spot(boiler, turned), steam_engine = spot(engine, turned)}
      end
    end
  end
  return {offshore_pump = spot(pumps[1].position, pumps[1].direction)}
end

-- A power plant needs room to grow: more boiler and engine rows beside the first one.
local MAX_PIPES, ROOM_ROWS, ROOM_LENGTH, FUEL_LANE = 14, 12, 12, 3

local function bounds(corners)
  local x1, y1, x2, y2 = math.huge, math.huge, -math.huge, -math.huge
  for _, c in ipairs(corners) do
    x1, y1, x2, y2 = math.min(x1, c.x), math.min(y1, c.y), math.max(x2, c.x), math.max(y2, c.y)
  end
  return geometry.box(x1, y1, x2, y2)
end

-- Clear for building and growing: no water, cliffs, ore or buildings (trees and rocks can be cleared).
local function roomy(surface, force, box)
  local area = {{box.left_top.x, box.left_top.y}, {box.right_bottom.x, box.right_bottom.y}}
  if surface.count_tiles_filtered{area = area, collision_mask = "water_tile"} > 0 then return false end
  if surface.count_entities_filtered{area = area, type = {"cliff", "resource"}, limit = 1} > 0 then return false end
  for _, entity in ipairs(surface.find_entities_filtered{area = area, force = force}) do
    if entity.type ~= "character" then return false end
  end
  return true
end

-- Steam power with room to expand: an offshore pump, a straight pipe inland from it, and a boiler and steam
-- engine at its end where there's room for more of them; the same layout as M.spot, moved back along the
-- pipe. Falls back to the closest layout that fits without the room (M.spot's when pipes can't be used).
-- pipes is the list of pipe positions, room the area kept clear for the plant to grow into, and fuel_lane
-- the strip of it beside the boilers (away from the engines) where the coal belt and inserters go.
function M.plant(surface, force, spots, from, can_pipe, avoid)
  local base = M.spot(surface, force, spots, from, avoid)
  local fallback = base and base.boiler and
    {offshore_pump = base.offshore_pump, boiler = base.boiler, steam_engine = base.steam_engine, pipes = {}} or nil
  if not can_pipe then return fallback end
  local pumps = pumps_from(surface, spots, from, avoid)
  local can_place = util.can_build
  local function spot(p, dir) return {position = util.pos(p), direction = dir} end
  for i = 1, math.min(#pumps, 12) do
    local pump = pumps[i]
    local back, side = STEP[(pump.direction + 2) % 4], STEP[(pump.direction + 3) % 4]
    local turned = (pump.direction + 3) % 4
    local p = pump.position
    local pipes = {}
    for k = 0, MAX_PIPES do
      if k > 0 then
        local pipe = {x = p.x + k * back[1], y = p.y + k * back[2]}
        if not (M.free("pipe", pipe, 0, avoid) and can_place(surface, force, "pipe", pipe, 0)) then break end
        pipes[k] = util.pos(pipe)
      end
      local boiler = {x = p.x + (2 + k) * back[1] + 0.5 * side[1], y = p.y + (2 + k) * back[2] + 0.5 * side[2]}
      local engine = {x = boiler.x + 3.5 * side[1], y = boiler.y + 3.5 * side[2]}
      if k >= 3 and M.free("boiler", boiler, turned, avoid) and M.free("steam-engine", engine, turned, avoid) and can_place(surface, force, "boiler", boiler, turned)
          and can_place(surface, force, "steam-engine", engine, turned) then
        -- Room for more rows further back, each a boiler and two engines long, and a lane on the boilers'
        -- far side for the fuel belt and its inserters.
        local function box(from, to)
          local corners = {}
          for _, a in ipairs({-1.5, 1.5 + ROOM_ROWS}) do
            for _, c in ipairs({from, to}) do
              corners[#corners + 1] = {x = boiler.x + a * back[1] + c * side[1], y = boiler.y + a * back[2] + c * side[2]}
            end
          end
          return bounds(corners)
        end
        local room, lane = box(-1 - FUEL_LANE, 1 + ROOM_LENGTH), box(-1 - FUEL_LANE, -1)
        local clear = roomy(surface, force, room)
        for _, a in ipairs(avoid or {}) do
          if clear and geometry.overlaps(room, a) then clear = false end
        end
        if clear then
          local copy = {}
          for j = 1, k do copy[j] = pipes[j] end
          return {offshore_pump = spot(p, pump.direction), boiler = spot(boiler, turned), steam_engine = spot(engine, turned),
            pipes = copy, room = room, fuel_lane = lane}
        end
      end
    end
  end
  return fallback
end

-- The plant's room and a strip beyond it the way the plant grows (away from the water), as wide as the
-- room: nothing but power (and the poles running through) goes there, so the plant can keep growing.
local GROWTH = 24
-- `box` (the room, or its fuel lane) with that strip added.
function M.grown(plant, box)
  if not (box and plant and plant.offshore_pump) then return box end
  local back = STEP[(plant.offshore_pump.direction + 2) % 4]
  local lt, rb = box.left_top, box.right_bottom
  return bounds({lt, rb, {x = lt.x + GROWTH * back[1], y = lt.y + GROWTH * back[2]},
    {x = rb.x + GROWTH * back[1], y = rb.y + GROWTH * back[2]}})
end
function M.growth_area(plant) return M.grown(plant, plant and plant.room) end

-- The way the plant grows (a unit vector), or nil.
function M.growth_dir(plant)
  return plant and plant.offshore_pump and STEP[(plant.offshore_pump.direction + 2) % 4]
end

return M
