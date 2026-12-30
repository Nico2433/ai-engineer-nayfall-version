-- Whether a block works and at what rate (docs/plans/bus-blocks.md, section 7), pure: the block and its facts are plain tables.
--
-- block = {goal = item, entities = {...}, sources = {{x, y, item, rate, lane}} (belt tiles a line feeds from outside; lane: that one only),
-- both_lanes (a standing block: an item on both lanes of a belt is taken off both)}. Entities
-- are on tiles, x,y the top left one, dir 0 north, 1 east, 2 south, 3 west:
--   {kind = "machine", x, y, w, h, step (block_facts.step), item}    {kind = "inserter", x, y, dir, fact (block_facts.inserter)}
--   {kind = "belt", x, y, dir, lane (items/s), type = "input"|"output" (underground), reach}
--   {kind = "splitter", x, y, dir}                                  {kind = "chest", x, y}
--   {kind = "loader", x, y, w, h, dir (the way its items go), input (belt into a building), fact = {rate (a lane), stack}}
--   {kind = "pole", x, y, w, h, supply, wire}
-- M.check(block) -> {rate (items/s of the goal), limit = {what, x, y, capacity}}, or {errors = {...}} when it can't work.
-- The same in pieces, for a running game: state = M.start(block), then M.step(state) until true; state.result. The state is
-- plain data, so it can wait in the save.
local geometry = require("scripts.core.geometry")
local sorted = require("scripts.core.sorted")
local rates = require("scripts.production.block_rates")
local pole_rules = require("scripts.knowledge.poles")

local M = {}

local PATHS = 3 -- ways along the belts found a step
local LAID = 40 -- entities' lanes linked a step

local DX, DY = {[0] = 0, 1, 0, -1}, {[0] = -1, 0, 1, 0}

local function key(x, y) return x .. "," .. y end
local function at_text(e) return "(" .. e.x .. "," .. e.y .. ")" end

-- The tiles an entity covers. A splitter is two tiles across its flow, x,y the first.
local function tiles(e)
  local out = {}
  if e.kind == "splitter" then
    out[1] = {e.x, e.y}
    out[2] = e.dir % 2 == 1 and {e.x, e.y + 1} or {e.x + 1, e.y}
  else
    for x = e.x, e.x + (e.w or 1) - 1 do
      for y = e.y, e.y + (e.h or 1) - 1 do out[#out + 1] = {x, y} end
    end
  end
  return out
end

local function is_belt(e) return e and (e.kind == "belt" or e.kind == "splitter") end

-- The tile an underground entrance comes up at.
local function exit_of(grid, e)
  for d = 1, e.reach + 1 do
    local o = grid[key(e.x + DX[e.dir] * d, e.y + DY[e.dir] * d)]
    if o and o.kind == "belt" and o.dir == e.dir then
      if o.type == "output" then return o end
      if o.type == "input" then return nil end
    end
  end
end

-- The lane graph of entities `first` to `last`, into next_of: node "x,y,lane" -> the nodes its items go on to.
local function lanes(block, grid, errors, next_of, first, last)
  local function node(x, y, lane) return x .. "," .. y .. "," .. lane end
  -- Whether the belt tile at x,y moves into the tile ahead of it.
  local function feeds(x, y, dir)
    local o = grid[key(x, y)]
    return is_belt(o) and o.dir == dir and o.type ~= "input"
  end
  -- From a tile's lane, out of it in the direction it faces, into what stands ahead.
  local function go(x, y, dir, lane, out)
    local tx, ty = x + DX[dir], y + DY[dir]
    local o = grid[key(tx, ty)]
    if not is_belt(o) or (o.dir - dir) % 4 == 2 then return end
    if o.dir == dir then
      if o.type ~= "output" then out[#out + 1] = node(tx, ty, lane) end
      return
    end
    if o.kind ~= "belt" or o.type then return end
    -- A belt from the side curves the one ahead when nothing else feeds it; else it loads the lane on its own side.
    local behind = feeds(tx - DX[o.dir], ty - DY[o.dir], o.dir)
    local other = feeds(tx + DX[dir], ty + DY[dir], (dir + 2) % 4)
    if not behind and not other then out[#out + 1] = node(tx, ty, lane)
    else out[#out + 1] = node(tx, ty, (o.dir - dir) % 4 == 1 and 2 or 1) end
  end
  for n = first, math.min(last, #block.entities) do
    local e = block.entities[n]
    if is_belt(e) then
      for _, t in ipairs(tiles(e)) do
        for lane = 1, 2 do
          local out = {}
          if e.type == "input" then
            local o = exit_of(grid, e)
            if o then out[1] = node(o.x, o.y, lane)
            elseif lane == 1 then errors[#errors + 1] = "the underground at " .. at_text(e) .. " never comes up" end
          elseif e.kind == "splitter" then
            -- Either half's items go out of both.
            for _, half in ipairs(tiles(e)) do go(half[1], half[2], e.dir, lane, out) end
          else go(t[1], t[2], e.dir, lane, out) end
          next_of[node(t[1], t[2], lane)] = out
        end
      end
    end
  end
end

-- The nodes from any of `starts` down to the first that `goal` accepts (breadth first): the path, or nil.
local function path(next_of, starts, goal)
  local from, queue, head = {}, {}, 1
  for _, n in ipairs(starts) do from[n] = from[n] or false; queue[#queue + 1] = n end
  while queue[head] do
    local n = queue[head]
    head = head + 1
    if goal(n) then
      local out = {}
      while n do table.insert(out, 1, n); n = from[n] end
      return out
    end
    for _, m in ipairs(next_of[n] or {}) do
      if from[m] == nil then from[m] = n; queue[#queue + 1] = m end
    end
  end
end

-- What touches what: every inserter's pickup and drop entity, and the lane it drops on.
local function ends(block, grid, errors)
  local out = {}
  for _, e in ipairs(block.entities) do
    if e.kind == "loader" then
      -- (Two arms, one a lane, from the tile behind it to the tile ahead.)
      local w, h = e.w - 1, e.h - 1
      local px = e.x + (DX[e.dir] > 0 and 0 or DX[e.dir] < 0 and w or 0) - DX[e.dir]
      local py = e.y + (DY[e.dir] > 0 and 0 or DY[e.dir] < 0 and h or 0) - DY[e.dir]
      local qx, qy = px + DX[e.dir] * (math.max(w, h) + 2), py + DY[e.dir] * (math.max(w, h) + 2)
      for lane = 1, 2 do
        local from, to = grid[key(px, py)], grid[key(qx, qy)]
        if from and to then out[#out + 1] = {e = e, from = from, to = to, pick = {px, py}, drop = {qx, qy}, lane = lane} end
      end
    elseif e.kind == "inserter" then
      -- (An inserter faces what it takes from and drops behind itself.)
      local r = e.fact.reach
      local px, py = e.x + DX[e.dir] * r, e.y + DY[e.dir] * r
      local qx, qy = e.x - DX[e.dir] * r, e.y - DY[e.dir] * r
      local ins = {e = e, from = grid[key(px, py)], to = grid[key(qx, qy)], pick = {px, py}, drop = {qx, qy}}
      if not ins.from then errors[#errors + 1] = "the inserter at " .. at_text(e) .. " takes from nothing"
      elseif not ins.to then errors[#errors + 1] = "the inserter at " .. at_text(e) .. " drops onto nothing"
      else
        -- The lane away from the inserter; one in line with the belt drops on the right.
        if is_belt(ins.to) then ins.lane = (e.dir - ins.to.dir) % 4 == 1 and 1 or 2 end
        out[#out + 1] = ins
      end
    end
  end
  return out
end

local function product(e) return e.kind == "machine" and e.item end

local function power(block, errors)
  local poles = {}
  for _, e in ipairs(block.entities) do
    if e.kind == "pole" then poles[#poles + 1] = e end
  end
  if not poles[1] then return end -- (A block checked without poles: the caller places none yet.)
  local function middle(e) return e.x + (e.w or 1) / 2, e.y + (e.h or 1) / 2 end
  for _, e in ipairs(block.entities) do
    if e.kind == "machine" or e.kind == "inserter" then
      local covered = false
      for _, p in ipairs(poles) do
        local x, y = middle(p)
        local box = geometry.box(e.x, e.y, e.x + (e.w or 1), e.y + (e.h or 1))
        if pole_rules.supplies({x = x, y = y}, p.supply, box) then
          covered = true
          break
        end
      end
      if not covered then errors[#errors + 1] = "no pole supplies the " .. e.kind .. " at " .. at_text(e) end
    end
  end
  local wired, queue, head = {[poles[1]] = true}, {poles[1]}, 1
  while queue[head] do
    local a = queue[head]
    head = head + 1
    local ax, ay = middle(a)
    for _, b in ipairs(poles) do
      local bx, by = middle(b)
      local reach = math.min(a.wire, b.wire) - 0.5
      if not wired[b] and (ax - bx) ^ 2 + (ay - by) ^ 2 <= reach * reach then wired[b] = true; queue[#queue + 1] = b end
    end
  end
  if #queue < #poles then errors[#errors + 1] = "the poles aren't all wired together" end
end

-- Whether what inserter `i` takes from holds `item`.
local function carries(c, i, item)
  if i.from.kind == "machine" then return i.from.item == item end
  local x, y = i.pick[1], i.pick[2]
  return (c.on[x .. "," .. y .. ",1"] or {})[item] or (c.on[x .. "," .. y .. ",2"] or {})[item] or false
end

-- The way `item` comes to what `i` takes from, from where it enters the belts; on `lane` only, or either.
local function upstream(c, i, item, lane)
  local goal = i.pick[1] .. "," .. i.pick[2] .. ","
  local k = goal .. item .. (lane or "")
  if not c.ways[k] then
    c.ways[k] = path(c.next_of, c.starts[item] or {}, function(n)
      if lane then return n == goal .. lane end
      return n == goal .. "1" or n == goal .. "2"
    end) or {}
  end
  return c.ways[k]
end

-- The lane nodes from `n` on.
local function downstream(c, n)
  if not c.below[n] then
    local out, seen, head = {n}, {[n] = true}, 1
    while out[head] do
      for _, m in ipairs(c.next_of[out[head]] or {}) do
        if not seen[m] then seen[m] = true; out[#out + 1] = m end
      end
      head = head + 1
    end
    c.below[n] = out
  end
  return c.below[n]
end

-- The load on everything for each item a second of the goal, and the rate at which the first thing is full. Every limit is
-- linear in the rate, so one pass says it: {rate, limit}. Appends what can't work at any rate to `errors`.
local function loads(c, errors)
  local demand, best = {}, {rate = math.huge}
  local lane_load, taken, put_load = {}, {}, {}
  local direct = {} -- what a maker hands straight to another machine
  local function limit(kind, what, e, capacity, load, item) -- (`kind`: what asks, `item`: of which; `what`: the words)
    if load > 0 and capacity / load < best.rate - 1e-9 then
      best = {rate = capacity / load, limit = {kind = kind, item = item, what = what, x = e.x, y = e.y, capacity = capacity}}
    end
  end
  for _, item in ipairs(c.order) do
    local makers = c.makers[item]
    local want = item == c.block.goal and 1 or demand[item] or 0
    for _, m in ipairs(makers) do
      local out = want / #makers
      limit("machine", "the " .. item .. " machine", m, m.step.yield * m.step.per_s, out, item)
      local crafts = out / m.step.yield
      for _, need in ipairs(m.step.ins) do
        local r = crafts * need.amount
        local feeds, total = {}, 0
        for _, i in ipairs(c.into[m] or {}) do
          if carries(c, i, need.name) then feeds[#feeds + 1] = i; total = total + i.e.fact.rate end
        end
        if not feeds[1] then
          errors[#errors + 1] = "nothing brings " .. need.name .. " to the " .. item .. " machine at " .. at_text(m)
        end
        for _, i in ipairs(feeds) do
          local share = r * i.e.fact.rate / total
          taken[i] = (taken[i] or 0) + share
          if is_belt(i.from) then
            demand[need.name] = (demand[need.name] or 0) + share
            -- (A standing belt with the item on both lanes is emptied off both: `both_lanes`. A planned block
            -- puts one thing on one lane.)
            local ways = {}
            if c.block.both_lanes then
              for lane = 1, 2 do
                local way = upstream(c, i, need.name, lane)
                if way[1] then ways[#ways + 1] = way end
              end
            end
            if not ways[1] then ways[1] = upstream(c, i, need.name) end
            for _, found in ipairs(ways) do
              for _, n in ipairs(found) do lane_load[n] = (lane_load[n] or 0) + share / #ways end
              local source = found[1] and c.sources[found[1]]
              if source then
                source.load = (source.load or 0) + share / #ways
              end
            end
          else
            demand[need.name] = (demand[need.name] or 0) + share
            direct[i.from] = (direct[i.from] or 0) + share
          end
        end
      end
      -- The maker's way out.
      local outs, total = {}, 0
      for _, i in ipairs(c.out_of[m] or {}) do
        if i.to.kind ~= "machine" then outs[#outs + 1] = i; total = total + i.e.fact.rate end
      end
      if item == c.block.goal then
        if not outs[1] then errors[#errors + 1] = "the " .. item .. " machine at " .. at_text(m) .. " has no way out" end
        for _, i in ipairs(outs) do
          local share = out * i.e.fact.rate / total
          taken[i] = (taken[i] or 0) + share
        end
      else
        -- (What isn't handed to a machine goes out.)
        for _, i in ipairs(outs) do
          taken[i] = (taken[i] or 0) + math.max(0, out - (direct[m] or 0)) * i.e.fact.rate / total
        end
      end
    end
  end
  -- What inserters put on belts, in the order they stand along them: each finds what the ones before left of its lane.
  for _, i in ipairs(c.droppers) do
    local n = i.drop[1] .. "," .. i.drop[2] .. "," .. i.lane
    local share = taken[i] or 0
    local f, lane = i.e.fact, i.to.lane or math.huge
    local other = put_load[n] or 0
    -- (Two limits: the arm, which is slower onto a lane in use, and the room the others leave on the lane.)
    if i.e.kind == "loader" then limit("loader", "the loader", i.e, f.rate, share)
    else
      limit("inserter", "the inserter", i.e, rates.put(f, lane, other > 0 and 1e-9 or 0), share)
      if other > 0 then limit("inserter", "the inserter", i.e, lane * f.stack, share + other) end
    end
    for _, m in ipairs(downstream(c, n)) do
      put_load[m] = (put_load[m] or 0) + share
      lane_load[m] = math.max(lane_load[m] or 0, put_load[m])
    end
  end
  for _, i in ipairs(c.ends) do
    if not (is_belt(i.to)) then
      local f = i.e.fact
      if i.e.kind == "loader" then limit("loader", "the loader", i.e, f.rate, taken[i] or 0)
      else limit("inserter", "the inserter", i.e, is_belt(i.from) and rates.take(f, math.huge) or f.rate, taken[i] or 0) end
    end
  end
  -- What empties the product's belt into chests, together: each takes what the ones before it left.
  local into_chests, first = 0, nil
  for _, i in ipairs(c.ends) do
    if i.to.kind == "chest" and is_belt(i.from) and carries(c, i, c.block.goal) then
      into_chests, first = into_chests + rates.take(i.e.fact, math.huge), first or i.e
    end
  end
  if first then limit("chests", "the inserters into the chests", first, into_chests, 1) end
  for _, n in ipairs(sorted.keys(lane_load)) do
    local tile = c.tile[n]
    if tile and tile.lane then limit("lane", "a belt lane", tile, tile.lane, lane_load[n]) end
  end
  for _, n in ipairs(sorted.keys(c.sources)) do
    local s = c.sources[n]
    if s.rate then limit("line", "what the " .. s.item .. " line has left", s, s.rate, s.load or 0, s.item) end
    s.load = nil
  end
  return best
end

-- What stands where, and the lane graph.
local function laid(c)
  local block, errors, grid = c.block, c.errors, {}
  for _, e in ipairs(block.entities) do
    for _, t in ipairs(tiles(e)) do
      local k = key(t[1], t[2])
      if grid[k] then errors[#errors + 1] = "two things stand on (" .. k .. ")" end
      grid[k] = e
    end
  end
  c.grid, c.next_of, c.linked = grid, {}, 0
end

local function linked(c)
  lanes(c.block, c.grid, c.errors, c.next_of, c.linked + 1, c.linked + LAID)
  c.linked = c.linked + LAID
  return c.linked >= #c.block.entities
end

local function wired(c)
  c.ends = ends(c.block, c.grid, c.errors)
  power(c.block, c.errors)
  c.into, c.out_of, c.makers, c.sources, c.tile = {}, {}, {}, {}, {}
  for _, e in ipairs(c.block.entities) do
    if product(e) then
      c.makers[e.item] = c.makers[e.item] or {}
      table.insert(c.makers[e.item], e)
    end
  end
  for n in pairs(c.next_of) do
    local x, y = n:match("^(-?%d+),(-?%d+),")
    c.tile[n] = c.grid[x .. "," .. y]
  end
end

-- Which items each lane carries, from the lines and from what's put on; the items made here, each after what takes it.
local function carried(c)
  local block, errors, on = c.block, c.errors, {}
  c.on, c.starts, c.ways, c.below = on, {}, {}, {}
  local function spread(start, item)
    local queue, head = {start}, 1
    while queue[head] do
      local n = queue[head]
      head = head + 1
      on[n] = on[n] or {}
      if not on[n][item] then
        on[n][item] = true
        for _, m in ipairs(c.next_of[n] or {}) do queue[#queue + 1] = m end
      end
    end
  end
  local function begins(n, item)
    c.starts[item] = c.starts[item] or {}
    table.insert(c.starts[item], n)
    spread(n, item)
  end
  for _, s in ipairs(block.sources) do
    for lane = s.lane or 1, s.lane or 2 do
      local n = s.x .. "," .. s.y .. "," .. lane
      if c.next_of[n] then c.sources[n] = s; begins(n, s.item)
      else errors[#errors + 1] = "no belt takes the " .. s.item .. " line at (" .. s.x .. "," .. s.y .. ")" end
    end
  end
  for _, i in ipairs(c.ends) do
    if i.from.kind == "machine" then
      c.out_of[i.from] = c.out_of[i.from] or {}
      table.insert(c.out_of[i.from], i)
    end
    if i.to.kind == "machine" then
      c.into[i.to] = c.into[i.to] or {}
      table.insert(c.into[i.to], i)
    end
    if is_belt(i.to) and product(i.from) then begins(i.drop[1] .. "," .. i.drop[2] .. "," .. i.lane, i.from.item) end
  end
  for _, n in ipairs(sorted.keys(on)) do
    local items = sorted.keys(on[n])
    if #items > 1 then
      errors[#errors + 1] = "a lane carries " .. table.concat(items, " and ") .. " at (" .. n .. ")"
      break
    end
  end
  -- The items made here, each after everything that takes it.
  local order, seen = {}, {}
  local function visit(item)
    if seen[item] or not c.makers[item] then return end
    seen[item] = true
    for _, m in ipairs(c.makers[item]) do
      for _, need in ipairs(m.step.ins) do visit(need.name) end
    end
    table.insert(order, 1, item)
  end
  visit(block.goal)
  c.order = order
  if not c.makers[block.goal] then errors[#errors + 1] = "nothing here makes " .. block.goal end
  -- The ways to find: to each belt an inserter feeds a machine from, for each item it brings there.
  c.wanted, c.droppers = {}, {}
  for _, i in ipairs(c.ends) do
    if is_belt(i.to) then c.droppers[#c.droppers + 1] = i end
    if i.to.kind == "machine" and is_belt(i.from) then
      for _, need in ipairs(i.to.step.ins) do
        if carries(c, i, need.name) then c.wanted[#c.wanted + 1] = {i, need.name} end
      end
    end
  end
  c.next_way, c.next_drop = 1, 1
end

local function drop_node(i) return i.drop[1] .. "," .. i.drop[2] .. "," .. i.lane end

-- A few more ways along the belts; true when none is left.
local function walk(c)
  local left = PATHS
  while left > 0 and c.wanted[c.next_way] do
    local w = c.wanted[c.next_way]
    if c.block.both_lanes then
      upstream(c, w[1], w[2], 1)
      upstream(c, w[1], w[2], 2)
    else upstream(c, w[1], w[2]) end
    c.next_way, left = c.next_way + 1, left - 1
  end
  while left > 0 and c.droppers[c.next_drop] do
    downstream(c, drop_node(c.droppers[c.next_drop]))
    c.next_drop, left = c.next_drop + 1, left - 1
  end
  return not (c.wanted[c.next_way] or c.droppers[c.next_drop])
end

local function order(c)
  -- Droppers on one lane in the order they stand along it: the one with more lane below it is further up.
  table.sort(c.droppers, function(a, b)
    local na, nb = #downstream(c, drop_node(a)), #downstream(c, drop_node(b))
    if na ~= nb then return na > nb end
    if a.e.x ~= b.e.x then return a.e.x < b.e.x end
    return a.e.y < b.e.y
  end)
end

-- (A stage that says false has more to do.)
local STAGES = {laid, linked, wired, carried}

function M.start(block) return {block = block, errors = {}, stage = 1} end

function M.step(c)
  if c.result then return true end
  local got
  if STAGES[c.stage] then
    if STAGES[c.stage](c) ~= false then c.stage = c.stage + 1 end
  elseif c.stage == #STAGES + 1 then
    if walk(c) then c.stage = c.stage + 1 end
  elseif c.stage == #STAGES + 2 then
    order(c)
    c.stage = c.stage + 1
  else got = loads(c, c.errors) end
  if c.errors[1] then c.result = {errors = c.errors}
  else c.result = got end
  return c.result ~= nil
end

function M.check(block)
  local c = M.start(block)
  while not M.step(c) do end
  return c.result
end

return M
