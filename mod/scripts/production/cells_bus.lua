-- A column on the main bus: the slot it gives back when cancelled before anything stands, and the smelting area's end it takes over.
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local ledger = require("scripts.knowledge.parts")
local goals = require("scripts.production.goals")
local bus = require("scripts.production.bus")

local P = {}

function P.init(M, shared)
  local CHEST = shared.CHEST
  local INSERTER = shared.INSERTER
  local CELL_STEP = shared.CELL_STEP

  -- What `rec` keeps of the bus on `surface` (by name), wherever it is now, and whether it has a body.
  local function bus_state(rec, surface)
    local e = rec.entity and rec.entity.valid and rec.entity or nil
    local here = rec.auto_at or (e and e.surface.name) or rec.died_on
    return here == surface and rec.auto or (rec.auto_by_surface or {})[surface], e
  end

  -- A science column's lane to the labs is free again.
  local function unlane(s, b)
    if not (b.science and s.science_lanes) then return end
    s.science_lanes[b.science.pack] = nil
    if not next(s.science_lanes) then s.science_head = nil end
  end

  -- A goal let go with what stands of it left on the map (a mod change): its slot stays taken, its lane doesn't, or the
  -- column planned again would get none.
  function goals.free_lane(goal, owner)
    local rec, b = (storage.engineers or {})[owner], goal.block
    if not (rec and b and b.bus) then return end
    local s = bus_state(rec, goal.surface)
    if s and s.bus_slots and s.bus_slots[tostring(b.bus.slot)] == goal.id then unlane(s, b) end
  end

  -- A bus goal cancelled before anything of it stands gives back its slot and its lane to the labs.
  local function bus_release(goal, owner)
    local rec = (storage.engineers or {})[owner]
    local b = goal.block
    if not (rec and b and b.bus and not b.placed) then return end
    -- (Counted on the goal's own surface, wherever its engineer is, and whether it has a body.)
    local s, e = bus_state(rec, goal.surface)
    local surface = game.surfaces[goal.surface]
    if not (surface and s and s.bus_slots and s.bus_slots[tostring(b.bus.slot)] == goal.id) then return end
    local force = e and e.force or goal.force
    local g = bus.geometry(s.ore_plan)
    if not g then return end
    local k = b.bus.slot
    if surface.count_entities_filtered{area = b.area, force = force, limit = 1} > 0 then return end
    local taken = {}
    for slot in pairs(s.bus_slots) do if tonumber(slot) ~= k then taken[tonumber(slot)] = true end end
    local places = bus.slot(g, k, taken, 10 + CELL_STEP * (#b.recipes - 1) + 1)
    if b.science then
      for _, pl in ipairs((bus.riser(g, k, b.science.lane, 10 + CELL_STEP * (b.outputs[#b.outputs].cell - 1)))) do places[#places + 1] = pl end
    end
    for _, pl in ipairs(places) do
      if ledger.stands_at(surface, force, prototypes.item[pl[1]].place_result.name, pl[2].position) then return end
    end
    s.bus_slots[tostring(k)] = nil
    unlane(s, b)
    goal.block = nil
  end

  goals.bus_release = bus_release

  -- The old plate belts' end, where the bus is to go: the steps that take its inserter and chest out (the chest emptied first), and the
  -- parts that put them back while the column's aren't gathered yet (taken away too early, no plates come out at all).
  local function bus_ends(rec, h)
    local s, e = h.state(rec), rec.entity
    local surface = e.surface
    local g = bus.geometry(s.ore_plan)
    local _, old = bus.base(g)
    local room, back = {}, {}
    for _, o in ipairs(old) do
      local inserter, chest = ledger.stands_at(surface, e.force, INSERTER, o.inserter), ledger.stands_at(surface, e.force, CHEST, o.chest)
      if inserter then room[#room + 1] = {action = "pick_up", x = o.inserter.x, y = o.inserter.y} end
      if chest then
        if not chest.get_inventory(defines.inventory.chest).is_empty() then room[#room + 1] = {action = "take", x = o.chest.x, y = o.chest.y} end
        room[#room + 1] = {action = "pick_up", x = o.chest.x, y = o.chest.y}
      end
      if not ledger.stands_at(surface, e.force, "transport-belt", o.inserter) then
        -- (The chest first: an inserter with nothing to drop into drops onto the ground.)
        if not chest then back[#back + 1] = {CHEST, {position = o.chest}} end
        if not inserter then back[#back + 1] = {INSERTER, {position = o.inserter, direction = bus.toward(g, 1, 0)}} end
      end
    end
    return room, back
  end

  shared.bus_ends = bus_ends
end

return P
