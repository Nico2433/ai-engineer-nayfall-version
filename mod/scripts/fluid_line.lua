-- Fluid lines (docs/plans/fluids.md, commits 2-3): a goal whose one recipe takes one fluid, pumped from tiles of
-- it, and makes items in one machine: an offshore pump on a real shore near home, surface pipes to the machine's
-- input port, the machine with its recipe, and an inserter taking its output into a chest (a pole and a line from
-- the network for an electric machine). Every part that freezes here is kept warm (a heat source, or a compat
-- pack: Obsidiax heats our builds within 4 tiles of lava).
--
-- The search (M.search) is bounded and deterministic: shore tiles nearest home first (ties by x, y), at most
-- MAX_PUMPS pump spots, for each the machine spots nearest the pump (ties by x, y, direction), at most MAX_ROUTES
-- pipe routes in all, each a 4-neighbour BFS over at most MAX_NODES tiles in a window round the pump. Pipes never
-- go next to an unrelated fluid entity (it would join that system), the machine's other ports, reserved areas
-- (other goals, towers' planting areas, the power plant's room) or the line's own parts. No time cut-offs.
--
-- Prototypes and the map only; it requires nothing that requires it (goals.lua and cells.lua use it).
local util = require("scripts.util")
local site = require("scripts.site")
local compat = require("scripts.compat.loader")
local M = {}

local MAX_PUMPS = 12
local MAX_SHORE_TILES = 2000
local SHORE_RADII = {16, 32, 64, 128, 256}
local MACHINE_REACH = 8 -- tiles from the pump (each way) a machine's center may be
local MAX_MACHINES = 400 -- machine spots checked per pump
local MAX_ROUTES = 40
local MAX_NODES = 1200
local WINDOW = 16 -- tiles from the pump (each way) a route may run

-- Directions 0-3 (north, east, south, west) as unit vectors; y grows southward.
local VEC = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}

local function rot(x, y, dir)
  for _ = 1, dir % 4 do x, y = -y, x end
  return x, y
end

local function key(x, y) return math.floor(x) .. "," .. math.floor(y) end
M.dir = util.direction_arg -- (0-3 to a defines.direction, for tests building a layout by script)
local function center(x, y) return {x = math.floor(x) + 0.5, y = math.floor(y) + 0.5} end

local function box(l, t, r, b) return {left_top = {x = l, y = t}, right_bottom = {x = r, y = b}} end
local function inside_any(p, list)
  for _, a in ipairs(list) do
    if p.x > a.left_top.x and p.x < a.right_bottom.x and p.y > a.left_top.y and p.y < a.right_bottom.y then return true end
  end
  return false
end
local function overlaps_any(b, list)
  for _, a in ipairs(list) do if site.overlaps(b, a) then return true end end
  return false
end

-- Whether `name` at p facing dir stays warm here: nothing freezes, a heat source reaches it, or a compat pack heats it.
local function warm(surface, name, p, dir)
  local proto = prototypes.entity[name]
  if not site.needs_heat(surface, proto) then return true end
  return site.warm(surface, name, p, dir or 0) or compat.heats(surface, name, p)
end
M.warm = warm

-- The tiles a building covers at p facing dir: {x, y} tile coordinates (top-left corners).
local function footprint_tiles(name, p, dir)
  local proto = prototypes.entity[name]
  local w, h = proto.tile_width or 1, proto.tile_height or 1
  if dir == 1 or dir == 3 then w, h = h, w end
  local out = {}
  local x0, y0 = math.floor(p.x - w / 2 + 0.01), math.floor(p.y - h / 2 + 0.01)
  for x = x0, x0 + w - 1 do
    for y = y0, y0 + h - 1 do out[#out + 1] = {x, y} end
  end
  return out, w, h
end

-- The normal pipe connections of fluid box `index` of `name` at p facing dir: {{port = tile center inside the
-- building, target = the tile a connecting entity stands on, toward = 0-3}}.
local function connections(name, index, p, dir)
  local proto = prototypes.entity[name]
  local fb = (proto.fluidbox_prototypes or {})[index]
  local out = {}
  for _, c in ipairs(fb and fb.pipe_connections or {}) do
    if (c.connection_type or "normal") == "normal" and c.direction then
      local list = c.positions
      local pos = list and (list[dir + 1] or list[1])
      local px, py = pos.x or pos[1], pos.y or pos[2]
      if not (list and list[dir + 1]) then px, py = rot(px, py, dir) end
      local toward = (math.floor(c.direction / 4) + dir) % 4
      local port = {x = p.x + px, y = p.y + py}
      out[#out + 1] = {port = port, target = center(port.x + VEC[toward][1], port.y + VEC[toward][2]), toward = toward}
    end
  end
  return out
end
M.connections = connections

-- The input box (an index) of machine `name` that takes `fluid`: a box filtered to it first, else the first
-- unfiltered input box (a recipe's fluid goes into the first box that fits it).
local function input_box(name, fluid)
  local proto = prototypes.entity[name]
  local open
  for i, b in ipairs(proto.fluidbox_prototypes or {}) do
    if b.production_type == "input" or b.production_type == "input-output" then
      local f = b.filter
      local fname = f and (type(f) == "string" and f or f.name) or nil
      if fname == fluid then return i end
      if not fname and not open then open = i end
    end
  end
  return open
end
M.input_box = input_box

-- Entities with fluid boxes in `area`: the tiles they stand on and the tiles beside them (4 ways), as a set, and
-- the tiles they stand on alone (`occupied`).
local function fluid_neighbourhood(surface, area)
  local near, occupied = {}, {}
  for _, ent in ipairs(surface.find_entities_filtered{area = area}) do
    -- (2.1 has no LuaEntity.fluidbox: the prototype's boxes say it.)
    local ok, fb = pcall(function() return ent.prototype.fluidbox_prototypes end)
    if ok and fb and #fb > 0 and ent.type ~= "character" then
      local b = ent.bounding_box
      local x0, y0 = math.floor(b.left_top.x + 0.01), math.floor(b.left_top.y + 0.01)
      local x1, y1 = math.ceil(b.right_bottom.x - 0.01) - 1, math.ceil(b.right_bottom.y - 0.01) - 1
      for x = x0 - 1, x1 + 1 do
        for y = y0 - 1, y1 + 1 do
          local corner = (x < x0 or x > x1) and (y < y0 or y > y1)
          if not corner then near[x .. "," .. y] = true end
          if x >= x0 and x <= x1 and y >= y0 and y <= y1 then occupied[x .. "," .. y] = true end
        end
      end
    end
  end
  return near, occupied
end

-- A route of pipe tiles (centers) from tile S to tile T, both included, by a 4-neighbour BFS (north, east, south,
-- west in that order: the same route every time) over tiles `ok(x, y)` accepts, within `window` ({x0, y0, x1,
-- y1} tile coordinates), visiting at most `budget` tiles. Nil when there's none within that.
function M.route(S, T, ok, window, budget)
  local sx, sy, tx, ty = math.floor(S.x), math.floor(S.y), math.floor(T.x), math.floor(T.y)
  if not (ok(sx, sy) and ok(tx, ty)) then return nil end
  local prev = {[sx .. "," .. sy] = false}
  local qx, qy, head, seen = {sx}, {sy}, 1, 1
  while qx[head] do
    local x, y = qx[head], qy[head]
    head = head + 1
    if x == tx and y == ty then
      local path, k = {}, x .. "," .. y
      local cx, cy = x, y
      while true do
        table.insert(path, 1, {x = cx + 0.5, y = cy + 0.5})
        local p = prev[k]
        if not p then break end
        cx, cy = p[1], p[2]
        k = cx .. "," .. cy
      end
      return path
    end
    for d = 0, 3 do
      local nx, ny = x + VEC[d][1], y + VEC[d][2]
      local k = nx .. "," .. ny
      if prev[k] == nil and nx >= window[1] and nx <= window[3] and ny >= window[2] and ny <= window[4] then
        if seen >= budget then return nil end
        if ok(nx, ny) then
          prev[k] = {x, y}
          seen = seen + 1
          qx[#qx + 1], qy[#qy + 1] = nx, ny
        else
          prev[k] = true -- (tried: not again)
        end
      end
    end
  end
  return nil
end

-- The direction (0-3) inserter `name` faces to drop toward (vx, vy).
local function inserter_toward(name, vx, vy)
  local drop = prototypes.entity[name].inserter_drop_position
  local x, y = drop.x or drop[1], drop.y or drop[2]
  for d = 0, 3 do
    if x * vx + y * vy > 0.5 then return d end
    x, y = -y, x
  end
  return 0
end

local function entity_of(item)
  local it = prototypes.item[item]
  return it and it.place_result and it.place_result.name or item
end

-- Offshore pump spots for `fluid` near `home`: a land tile beside a tile of the fluid, the pump facing it (its
-- rotated fluid_source_offset on that tile), placeable, out of `avoid`, warm. Nearest home first (x, y, direction
-- on ties), at most MAX_PUMPS. {position, direction, output = the tile its pipe goes on}.
local function pump_spots(surface, force, o)
  local tiles = {}
  for name, t in pairs(prototypes.tile) do
    if t.fluid and t.fluid.name == o.fluid then tiles[#tiles + 1] = name end
  end
  table.sort(tiles)
  if #tiles == 0 then return {} end
  local is_fluid = {}
  for _, n in ipairs(tiles) do is_fluid[n] = true end
  local proto = prototypes.entity[o.pump]
  local ok, off = pcall(function() return proto.fluid_source_offset end)
  local ox, oy = ok and off and (off.x or off[1]) or 0, ok and off and (off.y or off[2]) or -1
  local out_conn = connections(o.pump, 1, {x = 0, y = 0}, 0)[1]
  local spots, seen, checked = {}, {}, 0
  local home = o.home
  local listed = {} -- (tiles of earlier rings: each ring sorts only its new ones)
  for _, r in ipairs(SHORE_RADII) do
    local found = surface.find_tiles_filtered{name = tiles, position = home, radius = r}
    local list = {}
    for _, t in ipairs(found) do
      local tk = t.position.x .. "," .. t.position.y
      if not listed[tk] then
        listed[tk] = true
        local p = {x = t.position.x + 0.5, y = t.position.y + 0.5}
        p.d = util.distance(p, home)
        list[#list + 1] = p
      end
    end
    table.sort(list, function(a, b)
      if a.d ~= b.d then return a.d < b.d end
      if a.x ~= b.x then return a.x < b.x end
      return a.y < b.y
    end)
    for _, t in ipairs(list) do
      if checked >= MAX_SHORE_TILES or #spots >= MAX_PUMPS then break end
      checked = checked + 1
      for d = 0, 3 do
        local q = {x = t.x - VEC[d][1], y = t.y - VEC[d][2]}
        local k = key(q.x, q.y)
        local tile = surface.get_tile(q.x, q.y)
        if not seen[k .. "/" .. d] and tile.valid and not is_fluid[tile.name] and not tile.collides_with("water_tile") then
          seen[k .. "/" .. d] = true
          -- The direction whose rotated source offset points at the fluid tile.
          for dir = 0, 3 do
            local sx, sy = rot(ox, oy, dir)
            if math.abs(q.x + sx - t.x) < 0.01 and math.abs(q.y + sy - t.y) < 0.01 and not inside_any(q, o.avoid)
                and surface.can_place_entity{name = o.pump, position = q, direction = util.direction_arg(dir), force = force,
                  build_check_type = defines.build_check_type.manual}
                and warm(surface, o.pump, q, dir) then
              local c = connections(o.pump, 1, q, dir)[1]
              if c or not out_conn then
                spots[#spots + 1] = {position = q, direction = dir, output = c and c.target, d = util.distance(q, home)}
              end
            end
          end
        end
      end
    end
    if #spots > 0 or checked >= MAX_SHORE_TILES then break end
  end
  table.sort(spots, function(a, b)
    if a.d ~= b.d then return a.d < b.d end
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    if a.position.y ~= b.position.y then return a.position.y < b.position.y end
    return a.direction < b.direction
  end)
  while #spots > MAX_PUMPS do table.remove(spots) end
  return spots
end
M.pump_spots = pump_spots

-- A layout for `o` = {home, fluid, pump (entity), machine (entity), inserter, chest, pipe (entity names), pole
-- (entity, for an electric machine), avoid (boxes), power(pole position) -> line of pole positions or nil (an
-- electric machine; asked at most once per tile), dirs (machine directions to try, default all)}. Returns {pump =
-- {position, direction}, pipes, machine = {position, direction}, box, port, inserter = {position, direction},
-- chest, pole, line, area} or nil, code (NO_FLUID_SITE / NO_POWER_LINE / NO_PIPE_ROUTE) and why.
function M.search(surface, force, o)
  o.avoid = o.avoid or {}
  local box_index = input_box(o.machine, o.fluid)
  if not box_index then
    return nil, "NO_FLUID_SITE", "the " .. o.machine .. " has no input for " .. o.fluid
  end
  local pumps = pump_spots(surface, force, o)
  if #pumps == 0 then
    return nil, "NO_FLUID_SITE", "no shore of " .. o.fluid .. " near home where a " .. o.pump .. " can be placed" ..
      (site.cold(surface) and " and stays warm" or "")
  end
  local mproto = prototypes.entity[o.machine]
  -- (machine_fits: a machine spot with its inserter, chest and power found; unpowered: one whose power line failed.)
  local routes, machine_fits, unpowered, cold = 0, false, false, false
  local can, ok_pipe = {}, {}
  local function can_build(name, p, dir)
    local k = name .. "|" .. p.x .. "," .. p.y .. "|" .. (dir or 0)
    if can[k] == nil then
      can[k] = util.can_build(surface, force, name, p, dir or 0) and not inside_any(p, o.avoid) or false
    end
    return can[k]
  end
  local warm_memo = {}
  local function warm_at(name, p, dir)
    local k = name .. "|" .. p.x .. "," .. p.y .. "|" .. (dir or 0)
    if warm_memo[k] == nil then warm_memo[k] = warm(surface, name, p, dir) end
    return warm_memo[k]
  end
  -- (A power line to a pole tile, asked once per tile in a search.)
  local power_memo = {}
  local function power_to(pp)
    local k = key(pp.x, pp.y)
    if power_memo[k] == nil then power_memo[k] = o.power and o.power(pp) or false end
    return power_memo[k] or nil
  end
  for _, pump in ipairs(pumps) do
    if routes >= MAX_ROUTES then break end
    local q = pump.position
    local S = pump.output
    local pk = key(q.x, q.y)
    local sk = S and key(S.x, S.y)
    local window = {math.floor(q.x) - WINDOW, math.floor(q.y) - WINDOW, math.floor(q.x) + WINDOW, math.floor(q.y) + WINDOW}
    local fluidy, occupied = fluid_neighbourhood(surface, {{window[1] - 2, window[2] - 2}, {window[3] + 3, window[4] + 3}})
    -- Machine spots round the pump, nearest first.
    local cands = {}
    for _, dir in ipairs(o.dirs or {0, 1, 2, 3}) do
      local w, h = mproto.tile_width or 1, mproto.tile_height or 1
      if dir == 1 or dir == 3 then w, h = h, w end
      for dx = -MACHINE_REACH, MACHINE_REACH do
        for dy = -MACHINE_REACH, MACHINE_REACH do
          local m = {x = math.floor(q.x) + dx + (w % 2 == 1 and 0.5 or 0), y = math.floor(q.y) + dy + (h % 2 == 1 and 0.5 or 0)}
          cands[#cands + 1] = {position = m, direction = dir, d = util.distance(m, q)}
        end
      end
    end
    table.sort(cands, function(a, b)
      if a.d ~= b.d then return a.d < b.d end
      if a.position.x ~= b.position.x then return a.position.x < b.position.x end
      if a.position.y ~= b.position.y then return a.position.y < b.position.y end
      return a.direction < b.direction
    end)
    local tried = 0
    for _, c in ipairs(cands) do
      if routes >= MAX_ROUTES or tried >= MAX_MACHINES then break end
      local m, dir = c.position, c.direction
      local tiles, w, h = footprint_tiles(o.machine, m, dir)
      local taken = {}
      for _, t in ipairs(tiles) do taken[t[1] .. "," .. t[2]] = true end
      if not taken[pk] and not (sk and taken[sk]) then
        tried = tried + 1
        local foot = box(m.x - w / 2, m.y - h / 2, m.x + w / 2, m.y + h / 2)
        if not overlaps_any(foot, o.avoid) and can_build(o.machine, m, dir) then
          if not warm_at(o.machine, m, dir) then
            cold = true
          else
            -- Every connection's target tile (kept free of pipes: they'd connect there); one already holding a
            -- fluid entity rules the spot out (it would join that system).
            local targets, foreign = {}, false
            for i = 1, #(mproto.fluidbox_prototypes or {}) do
              for _, oc in ipairs(connections(o.machine, i, m, dir)) do
                local k = key(oc.target.x, oc.target.y)
                targets[k] = true
                if occupied[k] then foreign = true end
              end
            end
            -- Each connection of the input box in turn (the first that works wins).
            for _, active in ipairs(foreign and {} or connections(o.machine, box_index, m, dir)) do
              if routes >= MAX_ROUTES then break end
              local T = active.target
              local tk = key(T.x, T.y)
              local others = {}
              for k in pairs(targets) do if k ~= tk then others[k] = true end end
              if not taken[tk] and tk ~= pk then
                local reserved = {[pk] = true}
                for k in pairs(taken) do reserved[k] = true end
                -- Tiles no other part may take: the machine, the pump, its output and the machine's port targets.
                local function free(k) return not (reserved[k] or others[k] or k == tk or k == sk) end
                -- The output inserter and chest on the first side that fits (south, east, west, north of the machine),
                -- with, for an electric machine, a pole beside the inserter and a line from the network whose poles
                -- keep off every planned part and stay warm.
                local parts
                for _, v4 in ipairs({2, 1, 3, 0}) do
                  local v = VEC[v4]
                  local half = (v[1] ~= 0) and w / 2 or h / 2
                  local span = (v[1] ~= 0) and h or w
                  local ks = {0}
                  for k = 1, math.floor((span - 1) / 2) do ks[#ks + 1] = -k; ks[#ks + 1] = k end
                  for _, k in ipairs(ks) do
                    if parts then break end
                    local ip = center(m.x + v[1] * (half + 0.5) + (-v[2]) * k, m.y + v[2] * (half + 0.5) + v[1] * k)
                    local cp = {x = ip.x + v[1], y = ip.y + v[2]}
                    local ik, ck = key(ip.x, ip.y), key(cp.x, cp.y)
                    local idir = inserter_toward(o.inserter, v[1], v[2])
                    if free(ik) and free(ck) and can_build(o.inserter, ip, idir) and can_build(o.chest, cp, 0)
                        and warm_at(o.inserter, ip, idir) and warm_at(o.chest, cp, 0) then
                      local pole, line = nil, nil
                      local fine = not o.pole
                      for _, side in ipairs(o.pole and {1, -1} or {}) do
                        local pp = center(ip.x + (-v[2]) * side, ip.y + v[1] * side)
                        local qk = key(pp.x, pp.y)
                        if not fine and free(qk) and qk ~= ik and qk ~= ck and can_build(o.pole, pp, 0) and warm_at(o.pole, pp, 0) then
                          local l = power_to(pp)
                          local clear = l ~= nil
                          for _, lp in ipairs(l or {}) do
                            local lk = key(lp.x, lp.y)
                            if not free(lk) or lk == ik or lk == ck or lk == qk or not warm_at(o.pole, lp, 0) then clear = false end
                          end
                          if clear then pole, line, fine = pp, l, true else unpowered = true end
                        end
                      end
                      if fine then parts = {inserter = ip, dir = idir, chest = cp, pole = pole, line = line} end
                    end
                  end
                  if parts then break end
                end
                if parts then
                  machine_fits = true
                  local block = {[key(parts.inserter.x, parts.inserter.y)] = true, [key(parts.chest.x, parts.chest.y)] = true}
                  if parts.pole then block[key(parts.pole.x, parts.pole.y)] = true end
                  for _, p in ipairs(parts.line or {}) do block[key(p.x, p.y)] = true end
                  local function pipe_ok(x, y)
                    local k = x .. "," .. y
                    if reserved[k] or block[k] or others[k] or fluidy[k] then return false end
                    if ok_pipe[k] == nil then
                      local p = {x = x + 0.5, y = y + 0.5}
                      ok_pipe[k] = can_build(o.pipe, p, 0) and warm_at(o.pipe, p, 0)
                    end
                    return ok_pipe[k]
                  end
                  routes = routes + 1
                  local path = S and M.route(S, T, pipe_ok, window, MAX_NODES)
                  if path then
                    local all = {q, parts.inserter, parts.chest}
                    for _, p in ipairs(path) do all[#all + 1] = p end
                    for _, p in ipairs(parts.line or {}) do all[#all + 1] = p end
                    if parts.pole then all[#all + 1] = parts.pole end
                    local x0, y0, x1, y1 = foot.left_top.x, foot.left_top.y, foot.right_bottom.x, foot.right_bottom.y
                    for _, p in ipairs(all) do
                      x0, y0 = math.min(x0, p.x - 0.5), math.min(y0, p.y - 0.5)
                      x1, y1 = math.max(x1, p.x + 0.5), math.max(y1, p.y + 0.5)
                    end
                    return {pump = {position = q, direction = pump.direction}, pipes = path, machine = {position = m, direction = dir},
                      box = box_index, port = T, inserter = {position = parts.inserter, direction = parts.dir}, chest = parts.chest,
                      pole = parts.pole, line = parts.line, area = box(x0, y0, x1, y1)}
                  end
                end
              end
            end
          end
        end
      end
    end
  end
  if machine_fits then
    return nil, "NO_PIPE_ROUTE", "no pipe route from a " .. o.pump .. " on the " .. o.fluid .. " shore to a " .. o.machine ..
      "'s input near it (" .. routes .. " tried; pipes keep clear of other fluid systems, the machine's other ports and reserved areas" ..
      (site.cold(surface) and ", and stay warm" or "") .. ")"
  end
  if unpowered then
    return nil, "NO_POWER_LINE", "no power line from the electric network reaches a " .. o.machine .. " by a " .. o.fluid ..
      " shore near home without crossing its own parts" .. (site.cold(surface) and " (or staying warm)" or "")
  end
  return nil, "NO_FLUID_SITE", "no room for a " .. o.machine .. " with its output inserter and chest within " .. MACHINE_REACH ..
    " tiles of a " .. o.fluid .. " shore near home" .. (cold and " (the spots found would leave it frozen: it needs heat)" or "")
end

-- The pipe entity to build with: vanilla's "pipe", else the first by item name the force has a recipe for.
local function pipe_item(force)
  if prototypes.item.pipe and prototypes.item.pipe.place_result then return "pipe" end
  local best
  for name, it in pairs(prototypes.item) do
    local e = it.place_result
    local r = force.recipes[name]
    if e and e.type == "pipe" and not it.hidden and r and r.enabled and (not best or name < best) then best = name end
  end
  return best or "pipe"
end

-- The block for a goal with `goal.fluid` (goals.lua): its layout near `home` out of `avoid`, or nil, the code and
-- why. `C` is cells.lua (power lines for an electric machine).
function M.place(rec, goal, home, avoid, C)
  local e, F, kit = rec.entity, goal.fluid, goal.kit
  local surface = e.surface
  local pipe = pipe_item(e.force)
  local o = {home = home, fluid = F.fluid, pump = F.pump_entity, machine = F.machine, inserter = entity_of(kit.inserter),
    chest = entity_of(kit.chest), pipe = entity_of(pipe), avoid = avoid}
  if kit.pole and prototypes.entity[F.machine].electric_energy_source_prototype then
    o.pole = entity_of(kit.pole)
    local wire = C.wire_reach()
    -- (The network's poles near home, found once a search; the nearest to each pole tile, ties by x, y.)
    local poles = C.network_poles(e, home)
    o.power = function(p)
      local best, bd
      for _, pole in ipairs(poles) do
        local d = util.distance(pole.position, p)
        if not bd or d < bd or (d == bd and (pole.position.x < best.position.x
            or (pole.position.x == best.position.x and pole.position.y < best.position.y))) then
          best, bd = pole, d
        end
      end
      return best and C.pole_line(e, best.position, p, wire, avoid) or nil
    end
  end
  local L, code, why = M.search(surface, e.force, o)
  if not L then return nil, code, why end
  local b = {fluid = {fluid = F.fluid, pump = {item = F.pump_item, entity = F.pump_entity, position = L.pump.position, direction = L.pump.direction},
      pipe = pipe, pipes = L.pipes, machine = {item = F.machine_item, entity = F.machine, position = L.machine.position,
      direction = L.machine.direction}, recipe = F.recipe, box = L.box, port = L.port,
      inserter = {item = kit.inserter, position = L.inserter.position, direction = L.inserter.direction}, chest = L.chest,
      pole = L.pole, line = L.line, home = {x = home.x, y = home.y}},
    cells = {L.machine.position}, machines = {F.machine}, recipes = {F.recipe},
    outputs = {{inserter = L.inserter.position, chest = L.chest}}, area = L.area, kit = kit}
  return b
end

-- What the line is made of, in the order it goes up ({item, {position, direction, recipe}}): the pump, the
-- machine with its recipe (its fluid boxes only connect once the recipe is set), the pipes, the chest, the
-- inserter (after what it takes from and drops into), the pole line and pole.
function M.places(b)
  local F = b.fluid
  local out = {}
  out[#out + 1] = {F.pump.item, {position = F.pump.position, direction = F.pump.direction}}
  out[#out + 1] = {F.machine.item, {position = F.machine.position, direction = F.machine.direction, recipe = F.recipe}}
  for _, p in ipairs(F.pipes) do out[#out + 1] = {F.pipe, {position = p}} end
  out[#out + 1] = {b.kit.chest, {position = F.chest}}
  out[#out + 1] = {F.inserter.item, {position = F.inserter.position, direction = F.inserter.direction}}
  for _, p in ipairs(F.line or {}) do out[#out + 1] = {b.kit.pole, {position = p}} end
  if F.pole then out[#out + 1] = {b.kit.pole, {position = F.pole}} end
  return out
end

local function find(surface, name, p, force)
  return surface.find_entities_filtered{name = name, position = p, radius = 0.6, force = force}[1]
end

-- The goal's machine (the one this block placed), or nil.
function M.machine(rec, goal)
  local F = goal.block and goal.block.fluid
  if not F then return nil end
  local e = rec.entity
  return find(e.surface, F.machine.entity, F.machine.position, e.force)
end

-- Whether `from`'s fluid boxes connect to `to`, following their neighbours (2.1 get_fluid_box_neighbours) through
-- pipes, at most `steps` hops.
function M.reaches(from, to, steps)
  local seen, todo = {[from.unit_number] = true}, {from}
  for _ = 1, steps do
    if #todo == 0 then return false end
    local next_list = {}
    for _, ent in ipairs(todo) do
      local okn, fb = pcall(function() return ent.prototype.fluidbox_prototypes end)
      for i = 1, math.max(1, okn and fb and #fb or 1) do
        local ok, list = pcall(ent.get_fluid_box_neighbours, i)
        for _, r in ipairs(ok and list or {}) do
          local other = r.entity
          if other == to then return true end
          if other.valid and other.unit_number and not seen[other.unit_number] and other.type == "pipe" then
            seen[other.unit_number] = true
            next_list[#next_list + 1] = other
          end
        end
      end
    end
    todo = next_list
  end
  return false
end

-- A part's key in `F.removed`: entity name and tile.
function M.part_key(name, p) return name .. "@" .. math.floor(p.x) .. "," .. math.floor(p.y) end

-- Whether `entity` (just mined by a player or a robot) is a part of line `F`; then it's recorded as the owner's
-- removal (diagnose: OWNER_REMOVED, never put back while it's gone).
function M.part_removed(F, kit, entity)
  local name, p = entity.name, entity.position
  local function same(q) return q and math.abs(q.x - p.x) < 0.6 and math.abs(q.y - p.y) < 0.6 end
  local hit = (name == F.pump.entity and same(F.pump.position)) or (name == F.machine.entity and same(F.machine.position))
    or (name == entity_of(F.inserter.item) and same(F.inserter.position)) or (name == entity_of(kit.chest) and same(F.chest))
    or (kit.pole and name == entity_of(kit.pole) and same(F.pole))
  for _, q in ipairs(F.pipes) do if not hit and name == prototypes.item[F.pipe].place_result.name and same(q) then hit = true end end
  for _, q in ipairs(F.line or {}) do if not hit and kit.pole and name == entity_of(kit.pole) and same(q) then hit = true end end
  if not hit then return false end
  F.removed = F.removed or {}
  F.removed[M.part_key(name, p)] = true
  return true
end

-- A fluid-starved machine is said so only after this long (a pump and pipes fill up after a rebuild).
M.STARVED_GRACE = 600

local STARVED = {}
for _, n in ipairs({"fluid_ingredient_shortage", "no_input_fluid", "low_input_fluid"}) do
  if defines.entity_status[n] then STARVED[defines.entity_status[n]] = true end
end

-- What a placed line lacks, or what stops it: nil when it runs (or just crafts), else a code and words.
-- Structural first (the line isn't whole: BUILD isn't complete): MISSING_PART (the pump, machine, a pipe, the
-- chest, inserter or a pole, naming which and where), WRONG_FLUID (the pump's tile gives another fluid), NO_RECIPE,
-- DISCONNECTED (the pipes don't reach the machine's input), NO_POWER (an electric machine off the network). Then
-- why a whole line doesn't make anything: FROZEN, NO_FUEL, OUTPUT_FULL (the machine's output or the chest),
-- FLUID_STARVED (its fluid input short for STARVED_GRACE ticks running; `F.starved_since` remembers when).
-- Third result: true when the code is structural.
function M.diagnose(rec, goal)
  local b = goal.block
  local F = b and b.fluid
  if not F then return "NOT_PLACED", "not laid out yet", true end
  local e = rec.entity
  local surface = e.surface
  local function at(p) return serpent.line(util.pos(p)) end
  -- Every part at its saved spot; what's missing, in this order: the pump, the machine, the pipes, the chest,
  -- the inserter, the pole and the pole line. One the owner mined (`F.removed`, M.part_removed) isn't put back:
  -- the line is down until it's back (then forgotten) or the goal is cancelled.
  local pipe = prototypes.item[F.pipe].place_result.name
  local parts = {{F.pump.entity, F.pump.position}, {F.machine.entity, F.machine.position}}
  for _, p in ipairs(F.pipes) do parts[#parts + 1] = {pipe, p, true} end
  parts[#parts + 1] = {entity_of(b.kit.chest), F.chest, false, "output "}
  parts[#parts + 1] = {entity_of(F.inserter.item), F.inserter.position, false, "output "}
  if F.pole then parts[#parts + 1] = {entity_of(b.kit.pole), F.pole} end
  for _, p in ipairs(F.line or {}) do parts[#parts + 1] = {entity_of(b.kit.pole), p} end
  local first, owners, pipes_gone = nil, nil, 0
  for _, part in ipairs(parts) do
    local k = M.part_key(part[1], part[2])
    if find(surface, part[1], part[2], e.force) then
      if F.removed then F.removed[k] = nil end
    else
      if part[3] then pipes_gone = pipes_gone + 1 end
      if F.removed and F.removed[k] then owners = owners or part
      else first = first or part end
    end
  end
  if owners then
    return "OWNER_REMOVED", "the owner removed the " .. owners[1] .. " at " .. at(owners[2]) ..
      "; the line is down until it's back or the goal is cancelled", true
  end
  if first then
    return "MISSING_PART", "the " .. (first[4] or "") .. first[1] .. " at " .. at(first[2]) .. " is missing" ..
      (first[3] and pipes_gone > 1 and (" (" .. pipes_gone .. " of the " .. #F.pipes .. " pipes)") or ""), true
  end
  local pump = find(surface, F.pump.entity, F.pump.position, e.force)
  local m = find(surface, F.machine.entity, F.machine.position, e.force)
  local ins = find(surface, entity_of(F.inserter.item), F.inserter.position, e.force)
  local src = pump.get_fluid_source_fluid()
  if src ~= F.fluid then
    return "WRONG_FLUID", "the " .. F.pump.entity .. " at " .. at(F.pump.position) .. " pumps " .. tostring(src or "nothing") .. ", not " .. F.fluid, true
  end
  local r = m.get_recipe()
  if not (r and r.name == F.recipe) then return "NO_RECIPE", "the " .. F.machine.entity .. " isn't set to " .. F.recipe, true end
  if not M.reaches(pump, m, #F.pipes + 4) then
    return "DISCONNECTED", "the pipes from the " .. F.pump.entity .. " don't reach the " .. F.machine.entity .. "'s input at " .. at(F.port), true
  end
  if F.pole and not m.is_connected_to_electric_network() then
    return "NO_POWER", "the " .. F.machine.entity .. " has no power", true
  end
  local ok, frozen = pcall(function() return m.frozen end)
  if ok and frozen then return "FROZEN", "the " .. F.machine.entity .. " is frozen: it needs heat" .. site.heat_help(surface, m.position) end
  local st = m.status
  if st == defines.entity_status.no_power or st == defines.entity_status.low_power then
    return "NO_POWER", "the " .. F.machine.entity .. " has " .. (st == defines.entity_status.low_power and "low" or "no") .. " power"
  end
  if st == defines.entity_status.no_fuel then return "NO_FUEL", "the " .. F.machine.entity .. " has no fuel" end
  local chest = find(surface, entity_of(b.kit.chest), F.chest, e.force)
  local inv = chest.get_inventory(defines.inventory.chest)
  if st == defines.entity_status.full_output or (inv and not inv.can_insert({name = goal.item, count = 1})) then
    F.starved_since = nil
    local ifuel = ins.get_fuel_inventory()
    return "OUTPUT_FULL", "the " .. F.machine.entity .. "'s output is full" ..
      ((inv and not inv.can_insert({name = goal.item, count = 1})) and (": the " .. chest.name .. " at " .. at(F.chest) .. " is full")
        or (ifuel and ifuel.is_empty() and ins.status == defines.entity_status.no_fuel) and (": the " .. ins.name .. " has no fuel") or "")
  end
  if STARVED[st] then
    F.starved_since = F.starved_since or game.tick
    if game.tick - F.starved_since >= M.STARVED_GRACE then
      return "FLUID_STARVED", "the " .. F.machine.entity .. " is short of " .. F.fluid .. " (for " ..
        math.floor((game.tick - F.starved_since) / 60) .. " s) though the pipes reach it"
    end
  else
    F.starved_since = nil
  end
  return nil
end

-- Whether the line is built and the pump feeds this machine (2.1: get_fluid_source_fluid, then the pump's
-- fluid box neighbours followed through the pipes to the machine), with its recipe set, its output inserter and
-- chest there and power for an electric machine: diagnose has no structural code. True, or false and why.
function M.built(rec, goal)
  local code, why, structural = M.diagnose(rec, goal)
  if code and structural then return false, why, code end
  return true
end

return M
