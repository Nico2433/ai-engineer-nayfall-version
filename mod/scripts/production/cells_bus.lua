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

  -- A bus goal cancelled before anything of it stands gives back its slot and its lane to the labs.
  local function bus_release(goal, owner)
    local rec = (storage.engineers or {})[owner]
    local b = goal.block
    if not (rec and b and b.bus and not b.placed) then return end
    -- (Counted on the goal's own surface, wherever its engineer is, and whether it has a body.)
    local e = rec.entity and rec.entity.valid and rec.entity or nil
    local here = rec.auto_at or (e and e.surface.name) or rec.died_on
    local s = here == goal.surface and rec.auto or (rec.auto_by_surface or {})[goal.surface]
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
    if b.science and s.science_lanes then
      s.science_lanes[b.science.pack] = nil
      if not next(s.science_lanes) then s.science_head = nil end
    end
    goal.block = nil
  end

  goals.bus_release = bus_release

  -- Once the column's parts are gathered (`steps`, else they aren't yet): the old plate belts' end comes out, or goes back. True and
  -- what `build` gives when that is what there is to do now.
  local function bus_ends(rec, w, goal, h, steps)
    local s, e = h.state(rec), rec.entity
    local surface = e.surface
      -- The inserter and chest where the plate belts used to end come out (the chest emptied first), but
      -- only once everything is gathered: until the bus's taps are there, they're where plates come from.
      local g = bus.geometry(s.ore_plan)
      local _, old = bus.base(g)
      local room, back, need = {}, {}, {}
      for _, o in ipairs(old) do
        local inserter, chest = ledger.stands_at(surface, e.force, INSERTER, o.inserter), ledger.stands_at(surface, e.force, CHEST, o.chest)
        if inserter then room[#room + 1] = {action = "pick_up", x = o.inserter.x, y = o.inserter.y} end
        if chest then
          if not chest.get_inventory(defines.inventory.chest).is_empty() then room[#room + 1] = {action = "take", x = o.chest.x, y = o.chest.y} end
          room[#room + 1] = {action = "pick_up", x = o.chest.x, y = o.chest.y}
        end
        -- (Taken away too early, and the bus's belt not there yet: put back, or no plates come out at all.
        -- The chest first: an inserter with nothing to drop into drops onto the ground.)
        if not steps and not ledger.stands_at(surface, e.force, "transport-belt", o.inserter) then
          if not chest then
            back[#back + 1] = {action = "place", item = CHEST, x = o.chest.x, y = o.chest.y, exact = true}
            need[CHEST] = (need[CHEST] or 0) + 1
          end
          if not inserter then
            back[#back + 1] = {action = "place", item = INSERTER, x = o.inserter.x, y = o.inserter.y, direction = bus.toward(g, 1, 0)}
            need[INSERTER] = (need[INSERTER] or 0) + 1
          end
        end
      end
      if #back > 0 then
        local list = {}
        for _, item in ipairs({CHEST, INSERTER}) do if need[item] then list[#list + 1] = {item, need[item]} end end
        local get, get_why, busy = h.get_items(rec, w, list, "plate chests")
        if busy then return true, get, get_why end
        return true, {kind = "steps", describe = "putting the plate chests back at the smelting area's end until the bus is built",
          args = {steps = back}, info = {label = "main bus for " .. goal.item, partial = true}}
      end
      if steps and #room > 0 then
        return true, {kind = "steps", describe = "making room for the main bus at the smelting area's end", args = {steps = room},
          info = {label = "main bus for " .. goal.item}}
      end
    return false
  end

  shared.bus_ends = bus_ends
end

return P
