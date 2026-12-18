-- Electric drills replacing burner pairs: where an electric pair goes (epair_spot) and how loaded the power plant is (power_load).

local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local power = require("scripts.knowledge.power")
local cells = require("scripts.production.cells")
local ap_core = require("scripts.auto.autopilot_core")
local ap_steps = require("scripts.auto.autopilot_steps")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_claims = require("scripts.auto.autopilot_claims")
local CHEST = ap_core.CHEST
local FURNACE = ap_core.FURNACE
local POLE = ap_core.POLE
local NORTH = ap_core.NORTH
local SOUTH = ap_core.SOUTH
local state = ap_core.state
local EDRILL = ap_steps.EDRILL
local can_place = ap_layout.can_place
local owner_clear = ap_layout.owner_clear
local offsets = ap_layout.offsets
local rotate = ap_claims.rotate
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- An electric pair at p (the drill's center): the drill faces south into a furnace below it (or, for a
-- `chest` pair like the stone drill's, a chest where it drops), with a pole beside the drill.
local function epair_parts(p, kind)
  if kind == "chest" then
    local v = prototypes.entity[EDRILL].vector_to_place_result or {0, -2.3}
    local vx, vy = rotate(v, SOUTH)
    return {drill = p, chest = {x = math.floor(p.x + vx) + 0.5, y = math.floor(p.y + vy) + 0.5}, pole = {x = p.x + 2, y = p.y}}
  end
  return {drill = p, furnace = {x = p.x - 0.5, y = p.y + 2.5}, pole = {x = p.x + 2, y = p.y}}
end

-- Whether an electric pair fits at p: one kind of ore under the drill (enough of it), all three placeable.
local function epair_fits(surface, force, ore, p, kind)
  local parts = epair_parts(p, kind)
  local counts = jobs.drill_resources(surface, prototypes.entity[EDRILL], p)
  local name, n = next(counts)
  local out = parts.chest and can_place(surface, force, CHEST, parts.chest, NORTH) or (parts.furnace and can_place(surface, force, FURNACE, parts.furnace, NORTH))
  return name == ore and next(counts, name) == nil and n >= 12 and can_place(surface, force, EDRILL, p, SOUTH)
    and out and can_place(surface, force, POLE, parts.pole, NORTH)
end

-- A spot for the electric pair replacing `pair`, near it, and the poles that connect it to the network.
local function epair_spot(rec, w, pair)
  local s, e = state(rec), rec.entity
  local wire = cells.wire_reach() - 0.5
  local network = cells.network_poles(e, pair.drill.position)
  if #network == 0 then return nil end
  local avoid = M.planned_all(rec, false)
  if s.plant then avoid[#avoid + 1] = power.growth_area(s.plant) end
  local bases = util.enemy_bases(e.surface, pair.drill.position, 30 + util.NEST_CLEARANCE)
  local ax, ay = math.floor(pair.drill.position.x), math.floor(pair.drill.position.y)
  for _, o in ipairs(offsets()) do
    local p = {x = ax + o[1] + 0.5, y = ay + o[2] + 0.5}
    if not s.skip[p.x .. "," .. p.y] and not util.base_near(bases, p) and epair_fits(e.surface, e.force, pair.ore, p, pair.kind)
      and owner_clear(e.surface, e.force, p) then
      local parts = epair_parts(p, pair.kind)
      local nearest = network[1]
      for _, pole in ipairs(network) do
        if util.distance(pole.position, parts.pole) < util.distance(nearest.position, parts.pole) then nearest = pole end
      end
      local line = cells.pole_line(e, nearest.position, parts.pole, wire, avoid)
      if line then
        parts.line = line
        return parts
      end
    end
  end
end

-- How much of the steam engines' power is in use (0 to 1), or nil without engines.
local function power_load(e, home)
  local made, max = 0, 0
  for _, engine in ipairs(e.surface.find_entities_filtered{type = "generator", force = e.force, position = home, radius = 256}) do
    made = made + engine.energy_generated_last_tick
    max = max + engine.prototype.get_max_power_output()
  end
  if max == 0 then return nil end
  return made / max
end

-- More drills only while the engines have room for them (each electric drill takes 90 kW).
local MAX_LOAD = 0.6
-- The power plant grows once its engines run above this.
local GROW_LOAD = 0.75

function P.init(facade) M = facade end
P.epair_spot = epair_spot
P.power_load = power_load
P.MAX_LOAD = MAX_LOAD
P.GROW_LOAD = GROW_LOAD
return P
