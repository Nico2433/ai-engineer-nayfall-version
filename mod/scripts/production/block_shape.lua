-- The S1 block (docs/plans/bus-blocks.md, section 3), pure: a spine running away from the bus, a column of machines on each
-- side. The head holds the part makers, one chain to a column, each machine handing to the next by an inserter between them;
-- belt a brings the bus's items down, belt c takes the parts on to the final machines, product leaves on the outer belts.
-- Block frame: x along the bus's flow, y away from it; the nearest line is y = 0. Entities are as block_check.lua reads them.
--
-- M.plan(spec) -> block, or nil, why and the first block the check refused. spec = {goal, plan (block_rates), left = {item = items/s}, rate (asked, or nil),
-- inserters (block_facts.inserters), lane (items/s of the block's belts' lane), machines = {name = {w, h}},
-- pole = {name, w, h, supply, wire}}. The block: {goal, rate, limit, entities, sources, branches = {{item, x}}, w, h}.
local sorted = require("scripts.core.sorted")
local rates = require("scripts.production.block_rates")
local check = require("scripts.production.block_check")

local M = {}

local N, E, S, W = 0, 1, 2, 3
local HEAD = 3 -- the first machine row: the branches come down row 1 and turn in row 2

-- The makers one `item` machine needs beside it, each feeding it directly: instances with their own makers. `rate` is what
-- this one machine makes.
local function node(spec, item, rate)
  local step = spec.plan.steps[item]
  local out = {item = item, step = step, rate = rate, made = {}, bus = {}}
  for _, need in ipairs(step.ins) do
    local r = rate / step.yield * need.amount
    local maker = spec.plan.steps[need.name]
    if not maker then out.bus[#out.bus + 1] = {item = need.name, rate = r}
    else
      local n = math.max(1, math.ceil(r / (maker.yield * maker.per_s) - 0.001))
      for _ = 1, n do out.made[#out.made + 1] = node(spec, need.name, r / n) end
    end
  end
  return out
end

-- A maker and what feeds it as one straight chain from itself outward, or nil when something has two makers.
local function chain(n)
  if #n.made > 1 then return nil end
  local out = {n}
  if n.made[1] then
    local rest = chain(n.made[1])
    if not rest then return nil end
    for _, x in ipairs(rest) do out[#out + 1] = x end
  end
  return out
end

-- A part's maker (which puts onto belt c) with up to two chains, as the machines of a column top to bottom; both ways up.
local function columns(root)
  if #root.made > 2 then return nil end
  local sides = {{}, {}}
  for k, m in ipairs(root.made) do
    sides[k] = chain(m)
    if not sides[k] then return nil end
  end
  local down = {}
  for k = #sides[1], 1, -1 do down[#down + 1] = sides[1][k] end
  down[#down + 1] = root
  for _, x in ipairs(sides[2]) do down[#down + 1] = x end
  local up = {}
  for k = #down, 1, -1 do up[#up + 1] = down[k] end
  root.root = true
  return {down, up}
end

local function add(block, e)
  block.entities[#block.entities + 1] = e
  return e
end

local function belt(block, spec, x, y, dir) return add(block, {kind = "belt", x = x, y = y, dir = dir, lane = spec.lane}) end

-- One or two inserters for an edge, at x in the rows of `ys` (the second in the next). The strongest kind when none covers:
-- the check then says what rate it gives.
local function inserters(block, spec, x, ys, dir, reach, need, rate_of, second_of)
  local got = rates.pick(spec.inserters, reach, need, rate_of, second_of)
  if not got then
    for _, f in ipairs(spec.inserters) do
      if f.reach == reach then got = {inserter = f, count = 1} end
    end
  end
  if not got then return false end
  for k = 1, got.count do add(block, {kind = "inserter", x = x, y = ys[k], dir = dir, fact = got.inserter}) end
  return true
end

local function machine(block, spec, x, y, n)
  local size = spec.machines[n.step.machine]
  return add(block, {kind = "machine", x = x, y = y, w = size.w, h = size.h, step = n.step, item = n.item, name = n.step.machine})
end

-- The head: the two columns, belt a down to its last taker, belt c from the first part put on it. Returns the last rows
-- of a and of c's takers-from-head, or nil, why.
local function head(block, spec, cols, w, h)
  local a_end, c_start, bottom = 2, nil, HEAD
  local take = function(f) return rates.take(f, math.huge) end
  for side, col in ipairs(cols) do
    local left = side == 1
    local spine = left and 2 + w or 5 + w -- the inserters' column beside the spine
    for k, n in ipairs(col) do
      local size = spec.machines[n.step.machine]
      local y = HEAD + (k - 1) * (h + 1)
      machine(block, spec, left and 2 + w - size.w or 6 + w, y, n)
      bottom = math.max(bottom, y + h - 1)
      local need = 0
      for _, b in ipairs(n.bus) do need = need + b.rate end
      if need > 0 then
        if not inserters(block, spec, spine, {y, y + 1}, left and E or W, left and 1 or 2, need, take, take) then
          return nil, "no inserter here reaches the input belt from the " .. (left and "left" or "right") .. " column"
        end
        a_end = math.max(a_end, y + 1)
      end
      if n.root then
        local put = function(f) return rates.put(f, spec.lane) end
        local more = function(f, one) return rates.put(f, spec.lane, one / f.stack) end
        -- (It faces its machine, away from the spine.)
        if not inserters(block, spec, spine, {y + h - 1, y + h - 2}, left and W or E, left and 2 or 1, n.rate, put, more) then
          return nil, "no inserter here reaches the parts belt from the " .. (left and "left" or "right") .. " column"
        end
        c_start = math.min(c_start or math.huge, y + h - 2)
      end
      local below = col[k + 1]
      if below then
        -- The link: from the maker to its taker, whichever is above.
        local maker_above = false
        for _, m in ipairs(below.made) do maker_above = maker_above or m == n end
        local moved = maker_above and n.rate or below.rate
        local x = (left and 2 + w - size.w or 6 + w) + math.floor(size.w / 2)
        local rate_of = function(f) return f.rate end
        if not inserters(block, spec, x, {y + h}, maker_above and N or S, 1, moved, rate_of) then return nil, "no inserter to hand parts on" end
      end
    end
  end
  return a_end, c_start, bottom
end

-- The final machines, the outer belts and the tail.
local function body(block, spec, final, count, top, w, h, c_from)
  local lx, rx = 2, 4 + w + 1
  local out_right = rx + w -- the right column's product inserters; their belt is one further
  local per = final.rate
  local need = 0
  for _, i in ipairs(final.step.ins) do need = need + per / final.step.yield * i.amount end
  local lefts, rights = math.ceil(count / 2), math.floor(count / 2)
  local take = function(f) return rates.take(f, math.huge) end
  local c_end, last = c_from, top
  local out_top = {}
  for side, n in ipairs({lefts, rights}) do
    local left = side == 1
    for k = 1, n do
      local y = top + (k - 1) * h
      machine(block, spec, left and lx or rx, y, final)
      -- (Inserters of machines above and below each other stand together, so one pole serves four.)
      local row = k % 2 == 1 and y + h - 1 or y
      local other = k % 2 == 1 and y + h - 2 or y + 1
      if not inserters(block, spec, left and lx + w or rx - 1, {row, other}, left and E or W, 1, need, take, take) then
        return nil, "no inserter takes the parts off the belt"
      end
      local ahead = per * (n - 1)
      local put = function(f) return rates.put(f, spec.lane, ahead / f.stack) end
      if not inserters(block, spec, left and 1 or out_right, {row, other}, left and E or W, 1, per, put, put) then
        return nil, "no inserter puts the product on its belt"
      end
      out_top[side] = math.min(out_top[side] or math.huge, math.min(row, other))
      c_end = math.max(c_end, row, other)
      last = math.max(last, y + h - 1)
    end
  end
  -- (A free row below belt c's end, or it would side-load its parts onto the product.)
  local tail = math.max(last + 1, c_end + 2)
  for y = out_top[1], tail do belt(block, spec, 0, y, S) end
  if rights > 0 then
    for y = out_top[2], tail - 1 do belt(block, spec, out_right + 1, y, S) end
    for x = 1, out_right + 1 do belt(block, spec, x, tail, W) end
  end
  local pull = function(f) return rates.take(f, math.huge) end
  if not inserters(block, spec, 0, {tail + 1}, N, 1, per * count, pull) then return nil, "no inserter empties the product belt" end
  add(block, {kind = "chest", x = 0, y = tail + 2})
  return c_end, tail + 2
end

-- Poles where they cover the most still without supply, then more where two groups are too far apart to wire.
local function poles(block, spec, width, height)
  local p = spec.pole
  if not p then return true end
  local taken, wants = {}, {}
  for _, e in ipairs(block.entities) do
    for x = e.x, e.x + (e.w or 1) - 1 do
      for y = e.y, e.y + (e.h or 1) - 1 do taken[x .. "," .. y] = true end
    end
    if e.kind == "machine" or e.kind == "inserter" then wants[#wants + 1] = e end
  end
  local function free(x, y)
    for i = x, x + p.w - 1 do
      for j = y, y + p.h - 1 do
        if taken[i .. "," .. j] or i < 0 or i >= width or j < 1 or j >= height then return false end
      end
    end
    return true
  end
  local function covers(x, y, e)
    local cx, cy = x + p.w / 2, y + p.h / 2
    return e.x < cx + p.supply and e.x + (e.w or 1) > cx - p.supply and e.y < cy + p.supply and e.y + (e.h or 1) > cy - p.supply
  end
  local placed = {}
  local function place(x, y)
    for i = x, x + p.w - 1 do
      for j = y, y + p.h - 1 do taken[i .. "," .. j] = true end
    end
    placed[#placed + 1] = add(block, {kind = "pole", name = p.name, x = x, y = y, w = p.w, h = p.h, supply = p.supply, wire = p.wire})
  end
  while wants[1] do
    -- How many of them a pole at each tile would supply, counted from what wants it.
    local score = {}
    for _, e in ipairs(wants) do
      local span = p.supply + p.w
      for y = math.floor(e.y - span), math.ceil(e.y + (e.h or 1) + p.supply) do
        for x = math.floor(e.x - span), math.ceil(e.x + (e.w or 1) + p.supply) do
          if x >= 0 and x < width and y >= 1 and y < height and covers(x, y, e) then
            local k = y * width + x
            score[k] = (score[k] or 0) + 1
          end
        end
      end
    end
    local best, at = 0, nil
    for k = width, height * width - 1 do
      local n = score[k]
      if n and n > best and free(k % width, math.floor(k / width)) then best, at = n, k end
    end
    if not at then return nil, "no free tile for a pole that supplies the " .. wants[1].kind .. " at (" .. wants[1].x .. "," .. wants[1].y .. ")" end
    local bx, by = at % width, math.floor(at / width)
    place(bx, by)
    for i = #wants, 1, -1 do
      if covers(bx, by, wants[i]) then table.remove(wants, i) end
    end
  end
  -- Wire: while a pole can't be reached from the first, one more toward it from the nearest that can.
  local reach = p.wire - 0.5
  local function near(a, b) return (a.x - b.x) ^ 2 + (a.y - b.y) ^ 2 <= reach * reach end
  for _ = 1, 32 do
    local on = {[placed[1]] = true}
    local queue, head_at = {placed[1]}, 1
    while queue[head_at] do
      for _, q in ipairs(placed) do
        if not on[q] and near(queue[head_at], q) then on[q] = true; queue[#queue + 1] = q end
      end
      head_at = head_at + 1
    end
    if #queue == #placed then return true end
    local from, to, d
    for _, a in ipairs(queue) do
      for _, b in ipairs(placed) do
        if not on[b] then
          local far = (a.x - b.x) ^ 2 + (a.y - b.y) ^ 2
          if not d or far < d then from, to, d = a, b, far end
        end
      end
    end
    local sx, sy, sd
    for y = 1, height - 1 do
      for x = 0, width - 1 do
        local spot = {x = x, y = y}
        if free(x, y) and near(from, spot) then
          local far = (x - to.x) ^ 2 + (y - to.y) ^ 2
          if not sd or far < sd then sx, sy, sd = x, y, far end
        end
      end
    end
    if not sx or sd >= d then return nil, "the poles can't be wired together" end
    place(sx, sy)
  end
  return nil, "the poles can't be wired together"
end

-- One arrangement drawn: the corridor, the head, the join, the body, poles.
local function draw(spec, cols, final, count)
  local w, h = 0, 0
  for _, s in pairs(spec.machines) do w, h = math.max(w, s.w), math.max(h, s.h) end
  local block = {goal = spec.goal, entities = {}, sources = {}, branches = {}}
  local width = 2 * w + 7
  local a, c = 3 + w, 4 + w
  local a_end, c_start, bottom = head(block, spec, cols, w, h)
  if not a_end then return nil, c_start end
  -- The join: with a ended, c steps over to a's column for the final machines.
  local join = math.max(bottom, a_end) + 2
  local c_end, height = body(block, spec, final, count, join + 1, w, h, join)
  if not c_end then return nil, height end
  for y = c_start, join - 1 do belt(block, spec, c, y, S) end
  belt(block, spec, c, join, W)
  for y = join, c_end do belt(block, spec, a, y, S) end
  -- The bus's items: a branch down row 1, then along row 2 into belt a, the first from the left, the second from the right.
  local wanted = {}
  for _, col in ipairs(cols) do
    for _, n in ipairs(col) do
      for _, b in ipairs(n.bus) do wanted[b.item] = true end
    end
  end
  for _, i in ipairs(final.step.ins) do
    if not spec.plan.steps[i.name] then return nil, "the final machines take " .. i.name .. " from the bus: not in this shape yet" end
  end
  local items = sorted.keys(wanted)
  if #items > 2 then return nil, #items .. " items from the bus don't fit one belt: two input belts aren't built yet" end
  for k, item in ipairs(items) do
    local x = k == 1 and a - 3 or a + 2
    belt(block, spec, x, 1, S)
    belt(block, spec, x, 2, k == 1 and E or W)
    for i = math.min(x, a) + 1, math.max(x, a) - 1 do belt(block, spec, i, 2, k == 1 and E or W) end
    block.sources[#block.sources + 1] = {x = x, y = 1, item = item, rate = spec.left[item]}
    block.branches[k] = {item = item, x = x}
  end
  if a_end >= 2 and items[1] then
    for y = 2, a_end do belt(block, spec, a, y, S) end
  end
  block.w, block.h = width, height
  local ok, why = poles(block, spec, width, height + 1)
  if not ok then return nil, why end
  return block
end

-- The block for `count` final machines: the first arrangement of its chains that passes the check at that rate (they are
-- all as long as each other: only which column a part takes and which way up it stands differ).
local function arrange(spec, count)
  local top = spec.plan.steps[spec.goal]
  local per = top.yield * top.per_s
  -- (The final machines take from belt c: each part has one maker for all of them.)
  local parts = {}
  for _, need in ipairs(top.ins) do
    local maker = spec.plan.steps[need.name]
    if maker then
      local r = count * per / top.yield * need.amount
      if r > maker.yield * maker.per_s * 1.001 then return nil, need.name .. " for " .. count .. " final machines takes more than one maker" end
      parts[#parts + 1] = node(spec, need.name, r)
    end
  end
  if #parts == 0 then return nil, "nothing of " .. spec.goal .. " is made here: not a shape of this version" end
  if #parts > 2 then return nil, spec.goal .. " takes " .. #parts .. " made parts: two parts belts aren't built yet" end
  local ways = {}
  for k, part in ipairs(parts) do
    ways[k] = columns(part)
    if not ways[k] then return nil, "the makers for " .. part.item .. " don't stand in one column: a machine would need three neighbours" end
  end
  local final = {item = spec.goal, step = top, rate = per}
  local why, draft
  -- (Either part on the left, each column either way up.)
  for order = 1, #parts do
    for first = 1, 2 do
      for second = 1, ways[2] and 2 or 1 do
        local cols = {ways[order][first], ways[2] and ways[3 - order][second] or nil}
        local block, reason = draw(spec, cols, final, count)
        if block then
          local got = check.check(block)
          draft = draft or block
          if got.errors then why = why or got.errors[1]
          elseif got.rate + 1e-6 < count * per then
            why = why or (got.limit.what .. " at (" .. got.limit.x .. "," .. got.limit.y .. ") gives " .. string.format("%.2f", got.rate) .. "/s")
          else
            block.rate, block.limit = count * per, got.limit
            return block
          end
        else why = why or reason end
      end
    end
  end
  return nil, why, draft
end

function M.plan(spec)
  local top = spec.plan.steps[spec.goal]
  local per = top.yield * top.per_s
  local rate, short = rates.rate(spec.plan, spec.left, spec.rate)
  if not rate then return nil, "the lines leave " .. string.format("%.2f", short.most) .. "/s at most: " .. short.limit end
  -- A rate that was asked for is built or refused; one that wasn't comes down until a block holds it.
  local first_why, first_draft
  for count = math.ceil(rate / per - 0.001), spec.rate and math.ceil(rate / per - 0.001) or 1, -1 do
    local block, why, draft = arrange(spec, count)
    if block then block.instead_of = first_why and {count = math.ceil(rate / per - 0.001), why = first_why} return block end
    first_why, first_draft = first_why or why, first_draft or draft
  end
  return nil, first_why, first_draft
end

return M
