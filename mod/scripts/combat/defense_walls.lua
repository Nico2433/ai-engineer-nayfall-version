-- Defense walls: the tiles of a wall that really closes a shape. A tile that can't take a wall (a chest, a land mine, a tree, one of the
-- turrets) is bridged - the line goes round it outward, or the thing itself is a part of the line when units can't pass it, or a tree is
-- cut - the layers that thicken it grow outward after it is closed, and a bounded flood fill on the shape's surroundings checks, once, that
-- nothing but the gate is open; what can't be closed is named with its position and the true reason. (A part of scripts.combat.defense,
-- used by defense_fortify: it reads the world, never builds.)
local util = require("scripts.core.util")
local threat = require("scripts.combat.threat")
local layout = require("scripts.combat.defense_layout")
local M = {}

local MAX_DETOUR, MAX_LEAKS = 4, 4
local SKIP = {unit = true, character = true, corpse = true, ["entity-ghost"] = true, resource = true, ["item-on-ground"] = true,
  ["construction-robot"] = true, ["logistic-robot"] = true, ["combat-robot"] = true, ["tile-ghost"] = true, ["highlight-box"] = true}

local DETOUR_ROOM, INDEX_LIMIT = 8, 8000 -- tiles past the outer layer a detour may reach; the most entities one plan looks at
local DX, DY = {1, -1, 0, 0}, {0, 0, 1, -1}
local function tile_of(p) return math.floor(p.x), math.floor(p.y) end
local OFFSET = 32768
local function key(x, y) return (x + OFFSET) * 65536 + (y + OFFSET) end -- (a tile within 32768 of the origin: far past any map the engineer works on)
local function unkey(k) return math.floor(k / 65536) - OFFSET, k % 65536 - OFFSET end

-- What a tile is for a wall: "free" (a wall can be built), "wall" (a wall or gate of ours stands), "solid" (units can't cross it: a cliff,
-- water, a building of ours or a neighbour's), "nature" (a tree or rock: cut it), or "blocked" (something units can walk over that keeps
-- a wall off: a land mine, a belt) with the thing and its place. ctx: {surface, force, wall (entity name), unit (a unit prototype)}.
-- `ctx.claimed(p)`, optional: a wall there would be on claimed ground ("blocked", "claimed").
-- (With `ctx.index` - plan's one look at the area, entities by tile - the tile's list is read; else one find for the tile.)
function M.state(ctx, p)
  local ents = ctx.index and (ctx.index[key(tile_of(p))] or {})
    or ctx.surface.find_entities_filtered{area = {{p.x - 0.45, p.y - 0.45}, {p.x + 0.45, p.y + 0.45}}}
  local worst, why
  for _, ent in ipairs(ents) do
    if ent.valid and not SKIP[ent.type] then
      local t = ent.type
      if (t == "wall" or t == "gate") and ent.force == ctx.force then return "wall", ent end
      if t == "tree" or (t == "simple-entity" and ent.minable) then
        if not worst then worst, why = "nature", ent end
      elseif t == "cliff" or threat.collides(ctx.unit, ent.prototype) then
        return "solid", ent
      else
        worst, why = "blocked", ent
      end
    end
  end
  if ctx.claimed and ctx.claimed(p) then return "blocked", "claimed" end
  if worst then return worst, why end
  if util.can_build(ctx.surface, ctx.force, ctx.wall, p, 0) then return "free" end
  -- (Nothing standing there and still not buildable: the ground itself - water, a cliff close by - which units don't cross either.)
  return "solid"
end

-- The outward step at a loop tile: a ring's radial direction, a square's axis (both at a corner).
local function outward(shape, p)
  local dx, dy = p.x - shape.center.x, p.y - shape.center.y
  if shape.name == "square" then
    local sx = math.abs(dx) >= math.abs(dy) - 0.5 and (dx >= 0 and 1 or -1) or 0
    local sy = math.abs(dy) >= math.abs(dx) - 0.5 and (dy >= 0 and 1 or -1) or 0
    return sx, sy
  end
  local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
  return dx / len, dy / len
end
local function tile_point(x, y) return {x = math.floor(x) + 0.5, y = math.floor(y) + 0.5} end
-- The tiles from `a` to `b` (exclusive both) stepping one tile a time, diagonals allowed (the wall's tiles touch at corners: units don't pass).
local function stair(a, b)
  local out = {}
  local ax, ay = tile_of(a)
  local bx, by = tile_of(b)
  while ax ~= bx or ay ~= by do
    ax = ax + (bx > ax and 1 or (bx < ax and -1 or 0))
    ay = ay + (by > ay and 1 or (by < ay and -1 or 0))
    if ax ~= bx or ay ~= by then out[#out + 1] = tile_point(ax, ay) end
  end
  return out
end

-- Plans the wall that closes `shape` at size `rw`: {tiles = [{x, y, layer, away}] in the order to build (the line
-- first, the attacked side first, then each layer out), open = [{x, y, why}], need = how many walls the closed line takes, detours,
-- existing (own walls already in the line)}. `gate`: the loop tile left for the gate (counts as closed).
-- `layers`: how many in all; the outer ones are placed where they can be (the line is what closes).
function M.plan(ctx, shape, rw, layers, gate)
  local loop = layout.wall_loop(shape, rw)
  local n = #loop
  -- One look at the area for every tile asked below (a find per tile of a big ring is the cost of this whole plan), the entities by tile.
  local c, reach = shape.center, math.ceil(rw + layers + DETOUR_ROOM)
  local cx, cy = tile_of(c)
  ctx.index = {}
  for _, ent in ipairs(ctx.surface.find_entities_filtered{area = {{cx - reach, cy - reach}, {cx + reach + 1, cy + reach + 1}}, limit = INDEX_LIMIT}) do
    if ent.valid and not SKIP[ent.type] then
      local b = ent.bounding_box
      for x = math.floor(b.left_top.x + 0.05), math.ceil(b.right_bottom.x - 0.05) - 1 do
        for y = math.floor(b.left_top.y + 0.05), math.ceil(b.right_bottom.y - 0.05) - 1 do
          local list = ctx.index[key(x, y)]
          if not list then list = {}; ctx.index[key(x, y)] = list end
          list[#list + 1] = ent
        end
      end
    end
  end
  local states, ents = {}, {}
  for i, p in ipairs(loop) do
    if gate and p.x == gate.x and p.y == gate.y then states[i] = "gate" else states[i], ents[i] = M.state(ctx, p) end
  end
  local result = {tiles = {}, open = {}, need = 0, detours = 0, existing = 0, by_tile = {}}
  local placed = {} -- key -> true: tiles already in the line (planned or standing)
  local function put(p, layer, away)
    local x, y = tile_of(p)
    local k = key(x, y)
    if placed[k] then return end
    placed[k] = true
    result.tiles[#result.tiles + 1] = {x = p.x, y = p.y, layer = layer, away = away}
    if layer == 1 then result.need = result.need + 1 end
  end
  for i, p in ipairs(loop) do
    local s = states[i]
    local x, y = tile_of(p)
    if s == "wall" then placed[key(x, y)] = true; result.existing = result.existing + 1
    elseif s == "solid" or s == "gate" then placed[key(x, y)] = true
    end
  end
  -- Each tile in turn: free ones are walls (a tree or rock is cleared by the place step); runs of tiles that can't take one are bridged.
  local function bad(s) return s == "blocked" end
  local i = 1
  while i <= n do
    local p, s = loop[i], states[i]
    if s == "free" then
      put(p, 1, p.away)
      i = i + 1
    elseif s == "nature" then
      -- (A tree or rock in the way is cleared by the place step itself: the character mines it, as for any building.)
      put(p, 1, p.away)
      i = i + 1
    elseif bad(s) then
      local len = 0
      while i + len <= n and bad(states[i + len]) do len = len + 1 end
      local first, last = loop[i - 1] or loop[n], loop[i + len] or loop[1]
      local bridged = false
      for k = 1, MAX_DETOUR do
        local path, ok = {}, true
        local function add(t) if #path == 0 or path[#path].x ~= t.x or path[#path].y ~= t.y then path[#path + 1] = t end end
        local fx, fy = outward(shape, first)
        local prev = tile_point(first.x + fx * k, first.y + fy * k)
        for _, t in ipairs(stair(first, prev)) do add(t) end
        add(prev)
        for j = 0, len - 1 do
          local q = loop[i + j]
          local ox, oy = outward(shape, q)
          local sq = tile_point(q.x + ox * k, q.y + oy * k)
          for _, t in ipairs(stair(prev, sq)) do add(t) end
          add(sq)
          prev = sq
        end
        local lx, ly = outward(shape, last)
        local sb = tile_point(last.x + lx * k, last.y + ly * k)
        for _, t in ipairs(stair(prev, sb)) do add(t) end
        add(sb)
        for _, t in ipairs(stair(sb, last)) do add(t) end
        local free = {}
        for _, t in ipairs(path) do
          local st = M.state(ctx, t)
          if st == "free" then free[#free + 1] = t
          elseif not (st == "wall" or st == "solid") then ok = false break end
        end
        if ok and #free <= 6 * len + 12 then
          for _, t in ipairs(free) do put(t, 1, p.away) end
          result.detours = result.detours + 1
          bridged = true
          break
        end
      end
      if not bridged then
        for j = 0, len - 1 do
          local q, ent = loop[i + j], ents[i + j]
          result.open[#result.open + 1] = {x = q.x, y = q.y, why = ent == "claimed" and "that ground is planned for a goal or a building" or ent and ("a " .. ent.name .. " at " .. serpent.line(util.pos(ent.position)) ..
            " keeps a wall off and units walk over it; no way round within " .. MAX_DETOUR .. " tiles") or "the ground there can't take a wall"}
        end
      end
      i = i + len
    else
      i = i + 1
    end
  end
  -- The outer layers, where they can be built (after the line: a layer past the first thickens, never closes).
  for l = 2, layers do
    local ring = layout.wall_loop(shape, rw + (l - 1))
    for _, p in ipairs(ring) do
      if M.state(ctx, p) == "free" then put(p, l, p.away) end
    end
  end
  table.sort(result.tiles, function(a, b)
    if a.layer ~= b.layer then return a.layer < b.layer end
    if a.away ~= b.away then return a.away < b.away end
    if a.x ~= b.x then return a.x < b.x end
    return a.y < b.y
  end)
  return result
end

-- Checks, once, that the line closes: a flood fill over the shape's surroundings (one box, at most about 90 x 90 tiles) from outside, with
-- the planned walls, the walls and gates that stand, water, cliffs and the buildings units can't cross as barriers; what reaches the inside
-- is a leak. `built`: the tiles that will have a wall (the result of plan, cut to what can be had), `allowed`: the gate tile left open on
-- purpose. Returns the leaks, each {x, y} where the flood crossed the line. A line (no inside) has none to find.
function M.leaks(ctx, shape, rw, layers, built, allowed)
  if shape.name == "line" then return {} end
  local c = shape.center
  local half = math.ceil(rw + layers + 4)
  local cx, cy = tile_of(c)
  local x0, x1, y0, y1 = cx - half, cx + half, cy - half, cy + half
  local blocked = {}
  local function mark(x, y) blocked[key(x, y)] = true end
  for _, t in ipairs(built) do local x, y = tile_of(t) mark(x, y) end
  local area = {{x0, y0}, {x1 + 1, y1 + 1}}
  for _, ent in ipairs(ctx.surface.find_entities_filtered{area = area, force = ctx.force, limit = 3000}) do
    if ent.valid and not SKIP[ent.type] and (ent.type == "wall" or ent.type == "gate" or threat.collides(ctx.unit, ent.prototype)) then
      local b = ent.bounding_box
      for x = math.floor(b.left_top.x), math.ceil(b.right_bottom.x) - 1 do
        for y = math.floor(b.left_top.y), math.ceil(b.right_bottom.y) - 1 do mark(x, y) end
      end
    end
  end
  for _, cliff in ipairs(ctx.surface.find_entities_filtered{area = area, type = "cliff", limit = 500}) do
    local px, py = tile_of(cliff.position)
    for x = px - 2, px + 1 do for y = py - 2, py + 1 do mark(x, y) end end
  end
  for _, t in ipairs(ctx.surface.find_tiles_filtered{area = area, collision_mask = "water_tile", limit = 4000}) do mark(math.floor(t.position.x), math.floor(t.position.y)) end
  local function inside(x, y)
    local dx, dy = x + 0.5 - c.x, y + 0.5 - c.y
    if shape.name == "square" then return math.max(math.abs(dx), math.abs(dy)) <= rw - 1.5 end
    return math.sqrt(dx * dx + dy * dy) <= rw - 1.5
  end
  local leaks = {}
  for _ = 1, MAX_LEAKS do
    -- (Cells are queued as keys, no table per cell: this is the one fill of the plan, and the stretch of its cost that grows with the ring.)
    local parent, queue, head, found = {}, {key(x0, y0)}, 1, nil
    parent[key(x0, y0)] = false
    while queue[head] and not found do
      local cur = queue[head]
      head = head + 1
      local cx0, cy0 = unkey(cur)
      for d = 1, 4 do
        local nx, ny = cx0 + DX[d], cy0 + DY[d]
        local k = key(nx, ny)
        if nx >= x0 and nx <= x1 and ny >= y0 and ny <= y1 and parent[k] == nil and not blocked[k] then
          parent[k] = cur
          if inside(nx, ny) then found = {nx, ny} break end
          queue[#queue + 1] = k
        end
      end
    end
    if not found then break end
    -- The crossing: back from the inside cell to the first one past the line (the wall's own size).
    local cell, crossing = found, found
    while cell do
      crossing = cell
      local dx, dy = cell[1] + 0.5 - c.x, cell[2] + 0.5 - c.y
      local r = shape.name == "square" and math.max(math.abs(dx), math.abs(dy)) or math.sqrt(dx * dx + dy * dy)
      if r > rw + 0.5 then break end
      local up = parent[key(cell[1], cell[2])]
      if up then local ux, uy = unkey(up) cell = {ux, uy} else cell = nil end
    end
    local gap = {x = crossing[1] + 0.5, y = crossing[2] + 0.5}
    local ignore = allowed and math.abs(gap.x - allowed.x) <= 2 and math.abs(gap.y - allowed.y) <= 2
    if not ignore then leaks[#leaks + 1] = gap end
    -- (That opening shut for the next look, a few tiles each way along the line: the next leak found is another one.)
    for x = crossing[1] - 3, crossing[1] + 3 do for y = crossing[2] - 3, crossing[2] + 3 do
      if not inside(x, y) then mark(x, y) end
    end end
    mark(crossing[1], crossing[2])
  end
  return leaks
end

return M
