-- Live verification of a line: reaches, port and outlet state, safe parts, restoring parts.
-- Part of fluid_line (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local kits = require("scripts.production.goal_kit")

local P = {}

function P.init(M, shared)
  local FLUID_TYPES = shared.FLUID_TYPES
  local box_ids = shared.box_ids
  local connections = shared.connections
  local entity_of = shared.entity_of
  local find = shared.find
  local foreign_endpoint = shared.foreign_endpoint
  local is_ours = shared.is_ours
  local part_spot = shared.part_spot
  local ug_proto = shared.ug_proto

  M.LOW_SAMPLES = 3 -- verdicts in a row a well's yield is under the line's need before it is said

  -- A fluid-starved machine is said so only after this long (a pump and pipes fill up after a rebuild).
  M.STARVED_GRACE = 600

  local STARVED = {}

  for _, n in ipairs({"fluid_ingredient_shortage", "no_input_fluid", "low_input_fluid"}) do
    if defines.entity_status[n] then STARVED[defines.entity_status[n]] = true end
  end

  local ITEM_STARVED = {}

  for _, n in ipairs({"item_ingredient_shortage", "no_ingredients"}) do
    if defines.entity_status[n] then ITEM_STARVED[defines.entity_status[n]] = true end
  end

  -- The fluid segment id of a pipe's fluid box (the game's own: get_fluid_segment_id), nil when it has none.
  local function seg_of(ent, index)
    local ok, id = pcall(ent.get_fluid_segment_id, index or 1)
    return ok and id or nil
  end

  -- Whether `from` and `to` (a pump and a machine, say) are fed from one fluid network: the pipes each one's connections
  -- touch (get_fluid_box_pipe_connections) are in a common fluid segment. Machines and pumps have no segment of their own,
  -- so their pipes' are compared; nothing is walked by hand.
  function M.reaches(from, to)
    local function segments(ent)
      local out = {}
      for i = 1, 16 do
        local ok, conns = pcall(ent.get_fluid_box_pipe_connections, i)
        if not ok then break end
        for _, c in ipairs(conns or {}) do
          if c.target and c.target.valid then
            local id = seg_of(c.target, c.target_fluidbox_index)
            if id then out[id] = true end
          end
        end
      end
      return out
    end
    local a, b = segments(from), segments(to)
    for id in pairs(a) do if b[id] then return true end end
    return false
  end

  -- How the machine's planned input stands (2.1: get_fluid_box_pipe_connections, then the pipes' get_fluid_segment_id),
  -- whatever the boxes hold: "ok" (its box F.box has a connection at the planned port, a pipe stands there and is in the
  -- same fluid segment as the pipe the pump feeds), "wrong" (the pump's segment reaches another box of the machine: the
  -- pipe was run to the wrong port, and the box that takes the fluid is not fed), "open" (the box has the port, nothing
  -- connects there), "split" (a pipe is there but isn't in the pump's segment), "port" (the box has no connection at that
  -- tile: the machine isn't turned as planned), or nil when the API isn't there (the caller falls back to `reaches`).
  -- (A fluid segment is the pipes' own: machines and pumps have none, so the pipes at both ends are compared; a segment
  -- the game hasn't made yet, a tick after building, is walked through the pipes' neighbours instead, up to the pipe at
  -- that connection: never to the machine by another box.)
  function M.port_state(F, pump, m, pbox)
    local live = F.live or F.box
    local ok, conns = pcall(m.get_fluid_box_pipe_connections, live)
    if not (ok and conns) then return nil end
    local here
    for _, c in ipairs(conns) do
      local tp = c.target_position
      if tp and math.abs(tp.x - F.port.x) < 0.75 and math.abs(tp.y - F.port.y) < 0.75 then here = c end
    end
    if not here then return "port" end
    local okp, pconns = pcall(pump.get_fluid_box_pipe_connections, pbox or 1)
    local feed
    for _, c in ipairs(okp and pconns or {}) do
      if not feed and c.target and c.target.valid then feed = c end
    end
    local function fed(c)
      if not (c.target and c.target.valid) then return false end
      if not feed then return false end
      local a, b = seg_of(c.target, c.target_fluidbox_index), seg_of(feed.target, feed.target_fluidbox_index)
      return a ~= nil and a == b
    end
    if pbox then
      -- (A link: no other port of the machine this feeds is on the same pipes either.)
      for i = 1, 16 do
        local okd, mine = pcall(m.get_fluid_box_pipe_connections, i)
        if not okd then break end
        if i ~= live then
          for _, c in ipairs(mine or {}) do
            if fed(c) then return "shared" end
          end
        end
      end
      -- (And the upstream machine's other boxes must not be on the same pipes: the net is alone between the two ports.)
      for i = 1, 16 do
        local okc, others = pcall(pump.get_fluid_box_pipe_connections, i)
        if not okc then break end
        if i ~= pbox then
          for _, c in ipairs(others or {}) do
            if fed(c) then return "shared" end
          end
        end
      end
    end
    if fed(here) then return "ok" end
    -- (Another box of the machine fed from the pump: the pipe went to the wrong port.)
    for i = 1, 16 do
      local okc, others = pcall(m.get_fluid_box_pipe_connections, i)
      if not okc then break end
      if i ~= live then
        for _, c in ipairs(others or {}) do
          if fed(c) then return "wrong" end
        end
      end
    end
    if not (here.target and here.target.valid) then return "open" end
    return "split"
  end

  -- The fluid box 1 of a tank: what is in it of `fluid` and how much it holds (the prototype's volume; 2.1 has no LuaEntity.fluidbox).
  local function tank_level(tank, fluid)
    local volume
    for _, read in ipairs({function() return tank.prototype.fluid_capacity end, function() return tank.prototype.fluidbox_prototypes[1].volume end,
        function() return tank.get_fluid_capacity and tank.get_fluid_capacity(1) end}) do
      local ok, v = pcall(read)
      if ok and type(v) == "number" and v > 0 then volume = v break end
    end
    return tank.get_fluid_count(fluid), volume
  end

  M.tank_level = tank_level

  -- Whether the tank can't take another craft's worth (a tenth of its volume is left at most).
  function M.tank_full(F, tank)
    local n, volume = tank_level(tank, F.outlet.fluid)
    return volume ~= nil and volume - n < math.max(1, volume * 0.001)
  end

  -- How the tank stands on the machine's port for the fluid it makes: "ok" (the machine's live output box connects to it, and its
  -- other connections have nothing on them), "shared" (something besides the machine is connected to the tank), "open" (the box's
  -- connection goes nowhere or to something else), "port" (the box has no connection at the planned tile) or nil (no API).
  function M.outlet_state(F, m, tank)
    local ok, conns = pcall(m.get_fluid_box_pipe_connections, F.outlet.live)
    if not (ok and conns) then return nil end
    local linked
    for _, c in ipairs(conns) do
      if c.target and c.target.valid and c.target == tank then linked = true end
    end
    if not linked then
      local any = false
      for _, c in ipairs(conns) do if c.target_position then any = true end end
      return any and "open" or "port"
    end
    local okt, tconns = pcall(tank.get_fluid_box_pipe_connections, 1)
    for _, c in ipairs(okt and tconns or {}) do
      if c.target and c.target.valid and c.target ~= m then return "shared", c.target end
    end
    return "ok"
  end

  -- The parts in the order a sweep looks at them: {entity name, spot, is a pipe, "output " (the label's prefix)}.
  local function parts_of(b, F)
    local pipe = prototypes.item[F.pipe].place_result.name
    -- (A graph net's parts: its own pump if it has one, its pipes and pairs; the machine it feeds is looked at in its own slot.)
    local parts = F.net_only and (F.own_pump and {{F.pump.entity, F.pump.position}} or {}) or {{F.pump.entity, F.pump.position}, {F.machine.entity, F.machine.position}}
    for _, p in ipairs(F.pipes) do parts[#parts + 1] = {pipe, p, true} end
    for _, g in ipairs(F.grounds or {}) do
      parts[#parts + 1] = {F.ground.entity, g.a, false, "underground ", g}
      parts[#parts + 1] = {F.ground.entity, g.b, false, "underground ", g}
    end
    if F.net_only then return parts end
    if F.outlet then parts[#parts + 1] = {F.outlet.entity, F.outlet.position, false, "outlet "} end
    parts[#parts + 1] = {entity_of(kits.of(b).chest), F.chest, false, "output "}
    parts[#parts + 1] = {entity_of(F.inserter.item), F.inserter.position, false, "output "}
    for _, inp in ipairs(F.inputs or {}) do
      parts[#parts + 1] = {entity_of(kits.of(b).chest), inp.chest, false, "input "}
      parts[#parts + 1] = {entity_of(inp.inserter.item), inp.inserter.position, false, "input "}
    end
    if F.pole then parts[#parts + 1] = {entity_of(kits.of(b).pole), F.pole} end
    if F.pump_pole then parts[#parts + 1] = {entity_of(kits.of(b).pole), F.pump_pole} end
    for _, p in ipairs(F.pump_line or {}) do parts[#parts + 1] = {entity_of(p.item or kits.of(b).pole), p} end
    for _, p in ipairs(F.line or {}) do parts[#parts + 1] = {entity_of(p.item or kits.of(b).pole), p} end
    return parts
  end

  -- Parts looked at per diagnose call (a sweep over a long line takes a few evaluations; the first, or one asked
  -- for in full, is done at once).
  M.PART_SLICE = 16

  -- Whether `ent` is an endpoint of this line's own underground pairs.
  local function own_ground(F, ent)
    local p = ent.position
    for _, g in ipairs(F.grounds or {}) do
      for _, spot in ipairs({g.a, g.b}) do
        if ent.name == F.ground.entity and math.floor(p.x) == math.floor(spot.x) and math.floor(p.y) == math.floor(spot.y) then
          -- (An end standing at a spot of the line is the line's only when it is the one bound there: another's at the same spot, a
          -- mate that was replaced, is foreign. A block with no bindings, an old one, trusts the spot.)
          if not F.units then return true end
          local bound = F.units[M.part_key(ent.name, spot)]
          return bound ~= nil and (bound == 0 or bound == ent.unit_number)
        end
      end
    end
    return false
  end

  -- `all`: the fluid records of every slot of the line (an end of another slot's pair is the line's own too).
  local function lane_foreign(surface, F, g, all, except)
    return foreign_endpoint(surface, function(ent)
      if except and ent == except then return true end
      for _, f in ipairs(all or {F}) do if own_ground(f, ent) then return true end end
      return false
    end, ug_proto(F.ground.entity), g)
  end


  -- A fluid entity standing on a tile where `name` at `p` (direction `dir`, 0-3) would connect (any box) that isn't a part of the
  -- line `root` (any slot's): the entity, or nil.
  local function foreign_at_ports(surface, root, name, p, dir)
    for _, i in ipairs(box_ids(name)) do
      for _, c in ipairs(connections(name, i, p, dir)) do
        -- (The connection's tile as an area: an entity whose body covers it, a tank's, has its center elsewhere.)
        for _, ent in ipairs(surface.find_entities_filtered{area = {{c.target.x - 0.45, c.target.y - 0.45}, {c.target.x + 0.45, c.target.y + 0.45}}, type = FLUID_TYPES}) do
          local mine = false
          for _, sb in ipairs(M.slot_blocks(root)) do if is_ours(sb.fluid, kits.of(sb), ent) then mine = true end end
          if not mine then return ent end
        end
      end
    end
    return nil
  end

  -- Whether the part `name` at `p` (kind "pipe", "ground" (with `gi`, the pair's index) or any other) may be put there now:
  -- nothing the owner removed (F.removed, either end of a pair), no other entity of its name standing there, an
  -- underground end not while a compatible endpoint of someone else is on its line, a surface pipe not beside a fluid
  -- entity that isn't the line's own bound part (it would join another network). Said again right before the engineer
  -- creates the entity (jobs' place guard), as well as when the places are made. Second result: why not. The entities
  -- beside a pipe are listed and each asked whether it is ours: another network's pipe has our pipe's name, so no name filter,
  -- limit or invert can say "foreign" by itself.
  function M.safe_part(surface, force, b, kind, name, p, gi, slot)
    -- (The slot's own block: its pipes, pairs and parts; what is the line's own is any slot's.)
    local root = b
    local all = M.fluids(root)
    if slot and slot > 1 and b.row and b.row[slot - 1] then b = b.row[slot - 1] end
    local F = b.fluid
    local k = M.part_key(name, p)
    local present, foreign = find(surface, name, p, force, F)
    if present then return true end
    if F.removed and F.removed[k] then return false, "the owner removed it" end
    if foreign then return false, "another " .. name .. " that isn't the line's stands there" end
    -- A pipe and a pipe-to-ground replace each other when one is put on the other (fast replace): whatever fluid entity stands at the
    -- spot, of another name, is never destroyed by putting this part there.
    if kind == "pipe" or kind == "ground" then
      -- (The part's own box, a little under a tile: an offshore pump beside the tile has a box wider than its tile that a half-tile area would touch.)
      for _, ent in ipairs(surface.find_entities_filtered{area = {{p.x - 0.3, p.y - 0.3}, {p.x + 0.3, p.y + 0.3}}, type = FLUID_TYPES}) do
        return false, "a " .. ent.name .. " that isn't this part stands at its spot at " .. serpent.line(util.pos(ent.position))
      end
    end
    if kind == "ground" then
      local g = F.grounds and F.grounds[gi]
      if not g then return false, "its pair is gone from the plan" end
      if F.removed and (F.removed[M.part_key(F.ground.entity, g.a)] or F.removed[M.part_key(F.ground.entity, g.b)]) then
        return false, "the owner removed its mate"
      end
      local other = lane_foreign(surface, F, g, all)
      if other then return false, "a " .. other.name .. " of someone else stands in its lane at " .. serpent.line(util.pos(other.position)) end
      -- (Its mate: the one standing there must be the line's own, bound by unit number: a pair put back never pairs with another.)
      local mate = (math.abs(p.x - g.a.x) < 0.6 and math.abs(p.y - g.a.y) < 0.6) and g.b or g.a
      local present_mate, foreign_mate = find(surface, F.ground.entity, mate, force, F)
      if foreign_mate and not present_mate then return false, "its mate's spot holds a " .. F.ground.entity .. " that isn't the line's" end
      -- (Its surface side: the normal connection opens onto a tile; a fluid entity of another network there joins the end at once.)
      local is_a = math.abs(p.x - g.a.x) < 0.6 and math.abs(p.y - g.a.y) < 0.6
      local bad = foreign_at_ports(surface, root, F.ground.entity, p, is_a and g.dir_a or g.dir_b)
      if bad then return false, "a " .. bad.name .. " of another network stands at its surface connection at " .. serpent.line(util.pos(bad.position)) end
    elseif kind == "pipe" then
      for _, ent in ipairs(surface.find_entities_filtered{area = {{p.x - 1.4, p.y - 1.4}, {p.x + 1.4, p.y + 1.4}}, type = FLUID_TYPES}) do
        local mine = false
        for _, sb in ipairs(M.slot_blocks(root)) do if is_ours(sb.fluid, kits.of(sb), ent) then mine = true end end
        if not mine then return false, "a " .. ent.name .. " of another network stands beside it at " .. serpent.line(util.pos(ent.position)) end
      end
    else
      -- A machine or the pump put back: the tiles its live connections open onto (every box) hold no fluid entity of another network
      -- (it would join it the moment the part stands).
      local function near(q) return q and math.abs(q.x - p.x) < 0.6 and math.abs(q.y - p.y) < 0.6 end
      local dir
      if name == F.machine.entity and near(F.machine.position) then dir = F.machine.direction
      elseif name == F.pump.entity and near(F.pump.position) then dir = F.pump.direction
      elseif F.outlet and name == F.outlet.entity and near(F.outlet.position) then dir = F.outlet.direction end
      if dir then
        local bad = foreign_at_ports(surface, root, name, p, dir)
        if bad then return false, "a " .. bad.name .. " of another network stands at its connection at " .. serpent.line(util.pos(bad.position)) end
      end
    end
    return true
  end

  -- A fluid entity that isn't the line's own and that `entity` is connected to (the game's own pipe connections, every box), or nil.
  function M.foreign_connection(b, entity)
    for i = 1, 16 do
      local ok, conns = pcall(entity.get_fluid_box_pipe_connections, i)
      if not ok then break end
      for _, c in ipairs(conns or {}) do
        if c.target and c.target.valid then
          local mine = false
          for _, sb in ipairs(M.slot_blocks(b)) do if is_ours(sb.fluid, kits.of(sb), c.target) then mine = true end end
          if not mine then return c.target end
        end
      end
    end
    return nil
  end

  -- A part a player built by hand (on_built_entity) at a spot of this line: bound to it, and the owner's removal there cleared,
  -- when it stands as planned (direction) and is safe as the engineer's own would be: a pipe with no other network's beside it,
  -- a pair's end with no foreign endpoint on its line and no foreign entity in its mate's spot, a machine or pump with nothing
  -- foreign on its connections. True when it was bound. The same item put back where a part was mined or lost is that part.
  function M.restored(b, entity)
    if not (entity and entity.valid) then return false end
    local surface = entity.surface
    local all = M.fluids(b)
    for _, sb in ipairs(M.slot_blocks(b)) do
      local F, kit = sb.fluid, kits.of(sb)
      local q = F.units and part_spot(F, kit, entity)
      if q then
        local k = M.part_key(entity.name, q)
        if F.units[k] == entity.unit_number then return false end
        local dir = math.floor(entity.direction / 4) % 4
        local planned
        if entity.name == F.machine.entity and math.abs(F.machine.position.x - q.x) < 0.6 and math.abs(F.machine.position.y - q.y) < 0.6 then planned = F.machine.direction end
        if entity.name == F.pump.entity and math.abs(F.pump.position.x - q.x) < 0.6 and math.abs(F.pump.position.y - q.y) < 0.6 then planned = F.pump.direction end
        if entity.name == entity_of(F.inserter.item) and math.abs(F.inserter.position.x - q.x) < 0.6 and math.abs(F.inserter.position.y - q.y) < 0.6 then planned = F.inserter.direction end
        if F.outlet and entity.name == F.outlet.entity and math.abs(F.outlet.position.x - q.x) < 0.6 and math.abs(F.outlet.position.y - q.y) < 0.6 then planned = F.outlet.direction end
        for _, g in ipairs(F.grounds or {}) do
          if entity.name == F.ground.entity then
            if math.abs(g.a.x - q.x) < 0.6 and math.abs(g.a.y - q.y) < 0.6 then planned = g.dir_a end
            if math.abs(g.b.x - q.x) < 0.6 and math.abs(g.b.y - q.y) < 0.6 then planned = g.dir_b end
          end
        end
        local safe = planned == nil or planned == dir
        if safe and entity.name == prototypes.item[F.pipe].place_result.name then
          for _, ent in ipairs(surface.find_entities_filtered{area = {{q.x - 1.4, q.y - 1.4}, {q.x + 1.4, q.y + 1.4}}, type = FLUID_TYPES}) do
            -- (A neighbour must be the line's own, bound by unit number, as the engineer's own repair asks: the owner builds outward
            -- from what is bound, one part at a time, and each is bound as it is built. Another's entity at a spot of the line isn't.)
            local mine = ent == entity
            for _, sb2 in ipairs(M.slot_blocks(b)) do if not mine and is_ours(sb2.fluid, kits.of(sb2), ent) then mine = true end end
            if not mine then safe = false end
          end
        elseif safe and F.ground and entity.name == F.ground.entity then
          for _, g in ipairs(F.grounds or {}) do
            if (math.abs(g.a.x - q.x) < 0.6 and math.abs(g.a.y - q.y) < 0.6) or (math.abs(g.b.x - q.x) < 0.6 and math.abs(g.b.y - q.y) < 0.6) then
              if lane_foreign(surface, F, g, all, entity) then safe = false end
            end
          end
          -- (And the tile its surface side opens onto.)
          if safe and foreign_at_ports(surface, b, entity.name, q, planned or dir) then safe = false end
        elseif safe and (entity.name == F.machine.entity or entity.name == F.pump.entity or (F.outlet and entity.name == F.outlet.entity)) then
          if foreign_at_ports(surface, b, entity.name, q, planned or dir) then safe = false end
        end
        -- (And what the entity is really connected to now, from the game's own connections: something of another network on any of them.)
        if safe and M.foreign_connection(b, entity) then safe = false end
        if safe then
          F.units[k] = entity.unit_number or 0
          if F.removed then F.removed[k] = nil end
          return true
        end
      end
    end
    return false
  end

  -- The entity at the far end of an endpoint's underground connection, or nil.
  local function mate_of(ent, index)
    -- (The underground neighbour of a pipe-to-ground, from the entity's own neighbours API: our ends' surface side is
    -- always a pipe, so the neighbour that is itself a pipe-to-ground is what it is paired with.)
    local ok, list = pcall(ent.get_fluid_box_neighbours, index)
    for _, r in ipairs(ok and list or {}) do
      if r.entity.valid and r.entity.type == "pipe-to-ground" then return r.entity end
    end
    return nil
  end

  shared.ITEM_STARVED = ITEM_STARVED
  shared.STARVED = STARVED
  shared.lane_foreign = lane_foreign
  shared.mate_of = mate_of
  shared.parts_of = parts_of
  shared.tank_level = tank_level
end

return P
