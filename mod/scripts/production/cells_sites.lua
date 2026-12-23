-- Sites around the columns: keep-out areas, pole lines, anchors, the bus lane and science lanes.
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local poles = require("scripts.knowledge.poles")
local handcraft = require("scripts.core.handcraft")
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local power = require("scripts.knowledge.power")
local bus = require("scripts.production.bus")
local site = require("scripts.production.site")

local P = {}

function P.init(M, shared)
  local CELL_STEP = shared.CELL_STEP
  local LONG = shared.LONG
  local POLE = shared.POLE
  local TOWER_REACH = shared.TOWER_REACH
  local box = shared.box
  local clear = shared.clear
  local column = shared.column
  local network_poles = shared.network_poles
  local pole_before = shared.pole_before
  local off = shared.off
  local overlaps = shared.overlaps
  local settle = shared.settle
  local toward = shared.toward
  local wire_reach = shared.wire_reach

  -- What the other engineers on `rec`'s surface have reserved but not built: their power plant's room and what keep-busy
  -- planned (`planned(state, without_bus)`: autopilot's planned_areas: science unit, ore plan, bus), in engineer id order.
  -- Planning, publishing and parking storage of every engineer keep out of all of it.
  -- A claim belongs to the surface it was made on and stays while the plan does: a dead engineer's plan (no body: the surface
  -- it died on) still reserves, and `without_bus` (this engineer's own column going on its own bus) never takes away another
  -- engineer's bus.
  function M.sibling_areas(rec, without_bus, planned)
    local out, name = {}, rec.entity.surface.name
    for _, id in ipairs(util.engineer_order()) do
      local other = storage.engineers[id]
      local os = other ~= rec and other.auto
      -- (Each plan carries the surface it was made on; one from an older save has the body's, or the one it died on.)
      local where = other.entity and other.entity.valid and other.entity.surface.name or other.died_on
      if os then
        local plant = os.plant
        if plant and plant.room and (plant.surface or where) == name then out[#out + 1] = power.growth_area(plant) end
        for _, box in ipairs(planned and planned(os, false, name, where) or {}) do out[#out + 1] = box end
      end
    end
    return out
  end

  local function keep_out(rec, s, h, without_bus, near)
    local out = {}
    if s.plant and s.plant.room then out[#out + 1] = power.growth_area(s.plant) end
    -- (Goals' columns and lines, and farms' planting areas.)
    -- (Every owner's, on this surface: their goals' buildings are in the way whoever asked for them. With `near` (a box): only
    -- those that reach it, from the chunk index.)
    for _, box in ipairs(near and goals.areas_near(rec.entity.surface.name, near) or goals.areas_on(rec.entity.surface.name)) do out[#out + 1] = box end
    -- (Keep-busy's planned science units and smelting area.)
    for _, box in ipairs(h and h.planned_areas and h.planned_areas(s, without_bus) or {}) do out[#out + 1] = box end
    -- (And every other engineer's on this surface: their power plant's room and planned areas are in the way as much as ours.)
    for _, box in ipairs(M.sibling_areas(rec, without_bus, h and h.planned_areas)) do out[#out + 1] = box end
    -- (Agricultural towers' planting areas, any force's: a building there stops the tower planting.)
    local e = rec.entity
    if near then
      -- (Towers round the area only: a tower's planting area reaches a few tiles past it.)
      local cx, cy = (near.left_top.x + near.right_bottom.x) / 2, (near.left_top.y + near.right_bottom.y) / 2
      local reach = math.max(near.right_bottom.x - near.left_top.x, near.right_bottom.y - near.left_top.y) / 2 * 1.5 + 24
      for _, box in ipairs(site.tower_areas(e.surface, {x = cx, y = cy}, reach)) do out[#out + 1] = box end
    else
      for _, box in ipairs(site.tower_areas(e.surface, s.home or e.position, TOWER_REACH)) do out[#out + 1] = box end
    end
    return out
  end

  M.keep_out = keep_out

  -- The lanes of other goals' underground pipes (fluid_line.step keeps new pairs off them).
  M.fluid_lanes = function(surface, near) return goals.lanes_on(surface, nil, near) end

  M.fluid_claims = function(surface, near) return goals.fluid_claims(surface, nil, near) end

  -- A number that moves when any goal's reserved layout on the surface does (a row's final check starts again when it moves).
  M.layout_rev = function(surface) return goals.layout_rev(surface) end

  M.layout_ready = function(surface, clock) return goals.layout_ready(surface, false, clock) end

  -- A pole line (knowledge/poles.lua), of the small pole unless `pole` names another.
  local function pole_line(e, from, to, wire, avoid, pole) return poles.line(e, from, to, wire, avoid, pole or POLE) end

  M.network_poles, M.pole_line, M.wire_reach = network_poles, pole_line, wire_reach

  -- The powered network's poles nearest `near` (at most `keep`), as network_poles finds them but a slice a call, its state a
  -- plain table `holder[field]` (kept in the caller's goal, so a save goes on from it): the
  -- networks of the power sources first, then the 400x400 round `near` in 16 squares, one a call, the nearest kept (nearest
  -- first, ties by x, y, unit number). The positions, or false while it goes on. (No filter finds "poles of a powered network":
  -- each pole's network is asked, so the area is read in parts.)
  function M.anchors_step(rec, holder, field, near, keep)
    local e = rec.entity
    local N = holder[field]
    if not N then
      holder[field] = {nets = {}, si = 0, i = 0, best = {}}
      return false
    end
    if N.si < 16 then
      -- (The power sources, like goals.power_sources but in 16 squares of 128 round `near`, one a call.)
      local cx, cy = N.si % 4, math.floor(N.si / 4)
      N.si = N.si + 1
      local x0, y0 = near.x - 256 + cx * 128, near.y - 256 + cy * 128
      for _, source in ipairs(e.surface.find_entities_filtered{area = {{x0, y0}, {x0 + 128, y0 + 128}}, force = e.force,
          type = {"generator", "solar-panel", "electric-energy-interface", "burner-generator"}}) do
        local id = source.electric_network_id
        if id then N.nets[id] = true end
      end
      return false
    end
    if N.i >= 16 then
      local from = {}
      for i, b in ipairs(N.best) do from[i] = {x = b.x, y = b.y} end
      holder[field] = nil
      return from
    end
    local cx, cy = N.i % 4, math.floor(N.i / 4)
    N.i = N.i + 1
    local x0, y0 = near.x - 200 + cx * 100, near.y - 200 + cy * 100
    for _, pole in ipairs(e.surface.find_entities_filtered{type = "electric-pole", force = e.force, area = {{x0, y0}, {x0 + 100, y0 + 100}}}) do
      local id = pole.electric_network_id
      if id and N.nets[id] then
        local p = pole.position
        local d = util.distance(p, near)
        local un = pole.unit_number or 0
        local dup = false
        for _, b in ipairs(N.best) do if b.un == un then dup = true end end
        if d <= 200 and not dup then
          local at, mine = #N.best + 1, {d = d, x = p.x, y = p.y, un = un}
          for i, b in ipairs(N.best) do
            if pole_before(mine, b) then at = i; break end
          end
          if at <= keep then
            table.insert(N.best, at, mine)
            if #N.best > keep then table.remove(N.best) end
          end
        end
      end
    end
    return false
  end

  local function key(p) return math.floor(p.x) .. "," .. math.floor(p.y) end

  -- A column on the main bus (bus.lua), in the first free slot where it and its bus parts fit: a feeder belt
  -- runs down its west side with an inserter from it into each assembler, so plates come by belt. Nil when
  -- there's no bus yet (no ore lines, or no splitters researched) or no slot fits.
  local function can_long(force)
    local r = handcraft.enabled_for(force, LONG)
    return r ~= nil and r.enabled
  end

  -- Whether the goal's own kit can build the long inserter a parts belt needs (a burner kit's own long one, else the vanilla one) now: a column is
  -- scored and laid out only with what its kit can really put up.
  local function can_long_kit(force, goal_kit)
    local name = (goal_kit or goals.VANILLA_KIT).long
    local r = name and handcraft.enabled_for(force, name)
    return r ~= nil and r.enabled == true
  end

  -- The science belt's lane for a column making `product` in slot k: science packs the labs use go up to
  -- the labs on the bus, one kind per lane. The south lane first; the north lane's way round is in the
  -- third lab's place for slot 0. Nil when it isn't a pack, or no lane is free.
  local LAB_PACKS = {["automation-science-pack"] = true, ["logistic-science-pack"] = true, ["military-science-pack"] = true}

  local function science_lane(s, product, k, force)
    local r = type(product) == "string" and prototypes.recipe[product]
    local pack = r and r.main_product and r.main_product.name
    local lab = handcraft.enabled_for(force, "lab")
    if not (pack and LAB_PACKS[pack] and can_long(force) and lab and lab.enabled) then return nil end
    local used = {}
    for p, lane in pairs(s.science_lanes or {}) do
      if p == pack then return nil end
      used[lane] = true
    end
    if not used.south then return "south", pack end
    if not used.north and k >= 1 then return "north", pack end
  end

  local function on_bus(rec, s, recipes, product, machines, h)
    local e = rec.entity
    local surface, force = e.surface, e.force
    local g = bus.geometry(s.ore_plan)
    if not g then return nil end
    for _, item in ipairs(bus.ITEMS) do
      if not handcraft.enabled_for(force, item) then return nil end
    end
    local avoid = keep_out(rec, s, h, true)
    local base, old = bus.base(g)
    -- Where the plate belts used to end (an inserter and chest): cleared before the bus is built.
    local skip = {}
    for _, o in ipairs(old) do skip[key(o.inserter)], skip[key(o.chest)] = true, true end
    s.bus_slots = s.bus_slots or {}
    local taken = {}
    for k in pairs(s.bus_slots) do taken[tonumber(k)] = true end
    local wire = wire_reach() - 0.5
    -- A science column tries every slot with its way up to the labs first, then without (packs into a
    -- chest): a slot without a lane (slot 0 once the south lane is taken) would leave it never reaching the
    -- labs, and the build order's red science never retired.
    for pass = 1, 2 do
    for k = 0, bus.SLOTS - 1 do
      local science, pack = science_lane(s, product, k, force)
      local lanes = pass == 1 and {science} or {false}
      for _, lane in ipairs(not taken[k] and lanes or {}) do
        local A = bus.feeder_x(g, k)
        local o = bus.tile(g, A + 3, 10)
        local c = column(o, recipes, product, machines, g.m, 4.5, 1.5)
        settle(c, lane ~= false, can_long(force))
        local places = bus.slot(g, k, taken, 10 + CELL_STEP * (#recipes - 1) + 1)
        for _, pl in ipairs(base) do places[#places + 1] = pl end
        for _, pl in ipairs(bus.power(g, k)) do places[#places + 1] = pl end
        if lane and #c.outputs > 0 then
          -- Up to the labs: a riser from the bottom product cell, and the labs with the science belt.
          local riser, x = bus.riser(g, k, lane, 10 + CELL_STEP * (c.outputs[#c.outputs].cell - 1))
          for _, pl in ipairs(riser) do places[#places + 1] = pl end
          local head = math.max(s.science_head or 0, x + 1)
          for _, pl in ipairs(bus.labs(g, head)) do places[#places + 1] = pl end
          c.science = {lane = lane, pack = pack, head = head}
        end
        local fits = clear(e, c.area, avoid)
        local tiles = {c.area}
        for _, pl in ipairs(fits and places or {}) do
          local name, p = prototypes.item[pl[1]].place_result.name, pl[2].position
          if not (skip[key(p)] or util.standing(surface, force, name, p) or util.can_build(surface, force, name, p, pl[2].direction or 0)) then
            fits = false
            break
          end
          -- (Its whole footprint: a lab's, not just its middle tile, or a pole line can run through its edge.)
          local proto = prototypes.entity[name]
          -- (The longer side both ways: a splitter turns with the frame.)
          local half = math.max(proto.tile_width or 1, proto.tile_height or 1) / 2
          tiles[#tiles + 1] = box(p.x - half, p.y - half, p.x + half, p.y + half)
        end
        if fits then
          c.feeds, c.west = {}, {}
          for i, cell in ipairs(c.cells) do
            local proto = machines[i] and prototypes.entity[machines[i]]
            if proto and proto.type == "assembling-machine" and proto.tile_width == 3 then
              c.feeds[#c.feeds + 1] = {position = off(c, cell, -2, 0), direction = toward(c, 1, 0)}
            end
            c.west[i] = off(c, cell, -2, 2)
          end
          -- Pole lines to the taps' poles and the column, from the network or a pole planned before.
          for _, a in ipairs(avoid) do tiles[#tiles + 1] = a end
          local known = {}
          for _, p in ipairs(network_poles(e, o)) do known[#known + 1] = p.position end
          local targets = {}
          for _, pl in ipairs(places) do
            if pl[1] == POLE and not util.standing(surface, e.force, POLE, pl[2].position) then targets[#targets + 1] = pl[2].position end
          end
          targets[#targets + 1] = c.west[1]
          for _, b in ipairs(bus.corridor(g)) do tiles[#tiles + 1] = b end
          c.line = {}
          local usable = poles.usable(e, rec)
          -- The target nearest a pole first, so later ones can start from it.
          while fits and #targets > 0 do
            local from, to, at, d
            for t, target in ipairs(targets) do
              for _, p in ipairs(known) do
                local pd = util.distance(p, target)
                if not d or pd < d then from, to, at, d = p, target, t, pd end
              end
            end
            table.remove(targets, at or 1)
            local line, item
            if from then line, item = poles.way(e, usable, POLE, from, nil, to, tiles) end
            if not line then
              fits = false
              break
            end
            for _, p in ipairs(line) do
              if item ~= POLE then p.item = item end
              c.line[#c.line + 1] = p
              known[#known + 1] = p
            end
            known[#known + 1] = to
          end
          if fits then
            c.bus = {slot = k, places = places}
            return c
          end
        end
      end
    end
    end
  end

  shared.can_long_kit = can_long_kit
  shared.keep_out = keep_out
  shared.key = key
  shared.on_bus = on_bus
  shared.pole_line = pole_line
end

return P
