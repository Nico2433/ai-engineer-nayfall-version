-- Sites around the columns: keep-out areas, pole lines, anchors, the bus lane and science lanes.
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local poles = require("scripts.knowledge.poles")
local handcraft = require("scripts.core.handcraft")
local plan = require("scripts.knowledge.plan")
local util = require("scripts.core.util")
local parts = require("scripts.production.parts")
local labs = require("scripts.core.labs")
local goals = require("scripts.production.goals")
local bus = require("scripts.production.bus")
local claims = require("scripts.production.claims")
local kits = require("scripts.production.goal_kit")

local P = {}

function P.init(M, shared)
  local CELL_STEP = shared.CELL_STEP
  local LONG = shared.LONG
  local POLE = shared.POLE
  local box = shared.box
  local clear = shared.clear
  local column = shared.column
  local network_poles = shared.network_poles
  local off = shared.off
  local overlaps = shared.overlaps
  local settle = shared.settle
  local toward = shared.toward
  local wire_reach = shared.wire_reach

  -- What a column's or line's search keeps out of (production/claims.lua). `without_bus`: the column goes on its own bus.
  local function keep_out(rec, s, h, without_bus, near) return claims.site_keep_out(rec, {without_bus = without_bus, near = near}) end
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

  -- A column all placed but off the network (a pole its line hung from was taken up since it was planned: the ore lines' belts go where
  -- such poles stood) gets poles from the network to its line's first. True when its line has them now, to be placed like the rest.
  -- Tried again after RELINK: what took the pole may take this one's too.
  local RELINK = 36000
  function M.relink(rec, h, b)
    if not b.poles[1] or b.relinked and game.tick - b.relinked < RELINK then return false end
    b.relinked = game.tick
    local e, to = rec.entity, (b.line or {})[1] or b.poles[1]
    local avoid, default = keep_out(rec, h.state(rec), h), b.kit and b.kit.pole or POLE
    for i, from in ipairs(network_poles(e, to)) do
      if i > 5 then break end
      local line, item = poles.way(e, poles.usable(e, rec), default, util.pos(from.position), to, avoid, nil, true)
      if line and #line > 0 then
        for j, at in ipairs(line) do
          at.item = item ~= default and item or nil
          table.insert(b.line, j, at)
        end
        return true
      end
    end
    return false
  end

  -- poles.network_step, its answer as positions (at most `keep`): false while it goes on.
  function M.anchors_step(rec, holder, field, near, keep)
    local found = poles.network_step(rec.entity, holder, field, near, keep)
    if not found then return false end
    local from = {}
    for i, b in ipairs(found) do from[i] = {x = b.x, y = b.y} end
    return from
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
    local name = (goal_kit or kits.VANILLA).long
    local r = name and handcraft.enabled_for(force, name)
    return r ~= nil and r.enabled == true
  end

  -- The science belt's lane for a column making `product` in slot k: science packs the labs use go up to
  -- the labs on the bus, one kind per lane. The south lane first; the north lane's way round is in the
  -- third lab's place for slot 0. Nil when the bus's lab doesn't take it, or no lane is free.
  local function science_lane(s, product, k, force)
    local r = type(product) == "string" and prototypes.recipe[product]
    local pack = r and r.main_product and r.main_product.name
    local lab, built = handcraft.enabled_for(force, "lab"), prototypes.entity["lab"]
    if not (pack and lab and lab.enabled and built and plan.fits_column(built) and labs.takes_item(built, pack) and can_long(force)) then return nil end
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
          local dir = pl[2].direction or 0
          if not (skip[key(p)] or parts.stands_at(surface, force, name, p, dir) or util.can_build(surface, force, name, p, dir)) then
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
            if pl[1] == POLE and not parts.stands_at(surface, e.force, POLE, pl[2].position) then targets[#targets + 1] = pl[2].position end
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
            if from then line, item = poles.way(e, usable, POLE, from, to, tiles) end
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
