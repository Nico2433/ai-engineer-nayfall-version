-- The block on a bus (docs/plans/bus-blocks.md, section 3), pure: a spine running away from the bus, a column of machines on
-- each side. The head holds the part makers (block_columns.lua), belt a brings the bus's items down, belt c takes parts on to
-- the final machines (and, on its other lane, what those take straight off the bus; with no part it carries only that, and
-- there is no head), the product leaves on the outer belts. A third part (S2) leaves the head on an outer belt and comes in
-- below it as belt d, the second parts belt. Items of the bus that belt c has no lane for come down the outer side on belt d
-- too. Three or four of them with no part made here come on two parts belts straight off the bus. Block frame: x along the bus's flow, y away from it; the nearest line is y = 0.
-- Entities are as block_check.lua reads them.
--
-- M.start(spec) -> a search (plain data, so it can live in the save), M.step(search) -> true when done, with search.block or
-- search.why; each step a small part of one arrangement: its drawing, a few of its poles, a part of its check. M.plan(spec) runs it whole -> block, or nil, why and the first block the check refused.
-- spec = {goal, plan (block_rates), left = {item = items/s}, rate (asked, or nil), inserters (block_facts.inserters), lane
-- (items/s of the block's belts' lane), machines = {name = {w, h}}, pole = {name, w, h, supply, wire}}.
-- The block: {goal, rate, limit, entities, sources, branches = {{item, x}}, w, h, instead_of}.
local core_rates = require("scripts.core.rates")
local sorted = require("scripts.core.sorted")
local rates = require("scripts.production.block_rates")
local check = require("scripts.production.block_check")
local columns = require("scripts.production.block_columns")
local poles = require("scripts.production.block_poles")

local M = {}

local N, E, S, W = 0, 1, 2, 3
local HEAD = 3 -- the first machine row: the branches come down row 1 and turn in row 2

local function add(block, e)
  block.entities[#block.entities + 1] = e
  return e
end

local function belt(block, spec, x, y, dir) return add(block, {kind = "belt", x = x, y = y, dir = dir, lane = spec.lane}) end

local function take(f) return rates.take(f, math.huge) end

-- Whether nothing stands on tile (x, y) of the drawing yet.
local function free(block, x, y)
  for _, e in ipairs(block.entities) do
    if x >= e.x and x < e.x + (e.w or 1) and y >= e.y and y < e.y + (e.h or 1) then return false end
  end
  return true
end

-- One or two inserters for an edge, at x in the free rows of `ys`. The fastest kind when none covers: the check then says
-- what rate it gives.
local function inserters(block, spec, x, ys, dir, reach, need, rate_of, second_of)
  local rows = {}
  for _, y in ipairs(ys) do
    if free(block, x, y) then rows[#rows + 1] = y end
  end
  if not rows[1] then rows = ys end -- (the check names the two on one tile)
  local got = rates.pick(spec.inserters, reach, need, rate_of, rows[2] and second_of)
  if not got then
    for _, f in ipairs(spec.inserters) do
      if f.reach == reach and (not got or rate_of(f) > rate_of(got.inserter)) then got = {inserter = f, count = 1} end
    end
  end
  if not got then return false end
  for k = 1, got.count do add(block, {kind = "inserter", x = x, y = rows[k], dir = dir, fact = got.inserter}) end
  return true
end

-- The hand-over between two machines: the gap row is as wide as they are, so of the kinds that carry it side by side the
-- cheapest; none does: the one that needs the fewest.
local function link(block, spec, x, y, w, dir, need)
  local best, most
  for _, f in ipairs(spec.inserters) do
    if f.reach == 1 then
      local n = math.min(w, math.max(1, core_rates.whole(need * 1.1 / f.rate)))
      local got = {inserter = f, count = n, cost = (f.price or 0) * n}
      if n * f.rate >= need * 1.1 - 1e-9 then
        if rates.cheaper(got, best) then best = got end
      elseif not most or f.rate > most.inserter.rate then
        most = got
      end
    end
  end
  best = best or most
  if not best then return false end
  -- (From the middle out.)
  for k = 1, best.count do
    local at = math.floor(w / 2) + (k % 2 == 0 and -math.floor(k / 2) or math.floor(k / 2))
    add(block, {kind = "inserter", x = x + at, y = y, dir = dir, fact = best.inserter})
  end
  return true
end

local function machine(block, spec, x, y, n)
  local size = spec.machines[n.step.machine]
  return add(block, {kind = "machine", x = x, y = y, w = size.w, h = size.h, step = n.step, item = n.item, name = n.step.machine})
end

-- The head: the two columns, with where belt a ends, where belt c starts, where an outer parts belt starts, and the last row
-- a machine takes. Nil and why when an inserter can't be had.
local function head(block, spec, cols, w, h, width, first)
  local at = {a_end = 2, bottom = first}
  local put = function(f) return rates.put(f, spec.lane) end
  local more = function(f, one) return rates.put(f, spec.lane, one / f.stack) end
  for side, col in ipairs(cols) do
    local left = side == 1
    local spine = left and 2 + w or 5 + w -- the inserters' column beside the spine
    for k, slot in ipairs(col) do
      local n = slot.n
      local size = spec.machines[n.step.machine]
      local x0 = left and 2 + w - size.w or 6 + w
      local y = first + (k - 1) * (h + 1)
      machine(block, spec, x0, y, n)
      at.bottom = math.max(at.bottom, y + h - 1)
      local need = 0
      for _, b in ipairs(n.bus) do need = need + b.rate end
      if need > 0 then
        if not inserters(block, spec, spine, {y, y + 1}, left and E or W, left and 1 or 2, need, take, take) then
          return nil, "no inserter here reaches the input belt from the " .. (left and "left" or "right") .. " column"
        end
        at.a_end = math.max(at.a_end, y + 1)
      end
      -- (A part's maker: it faces its machine, away from the belt it puts on.)
      if slot.put == "spine" then
        if not inserters(block, spec, spine, {y + h - 1, y + h - 2}, left and W or E, left and 2 or 1, n.rate, put, more) then
          return nil, "no inserter here reaches the parts belt from the " .. (left and "left" or "right") .. " column"
        end
        at.c_start = math.min(at.c_start or math.huge, y + h - 2)
      elseif slot.put == "outer" then
        if not inserters(block, spec, left and 1 or width - 2, {y + h - 1, y + h - 2}, left and E or W, 1, n.rate, put, more) then
          return nil, "no inserter puts " .. n.item .. " on the outer belt"
        end
        at.d_start = math.min(at.d_start or math.huge, y + h - 2)
      end
      local below = col[k + 1] and col[k + 1].n
      if below then
        -- The link: from the maker to its taker, whichever is above.
        local maker_above = false
        for _, m in ipairs(below.made) do maker_above = maker_above or m == n end
        local linked = maker_above
        for _, m in ipairs(n.made) do linked = linked or m == below end
        if linked then
          if not link(block, spec, x0, y + h, size.w, maker_above and N or S, maker_above and n.rate or below.rate) then
            return nil, "no inserter to hand parts on"
          end
        end
      end
    end
  end
  return at
end

-- The final machines from row `top`, the outer belts and the tail. `inner`: the parts belts between the columns, left to
-- right, each with the items a machine takes off it a second.
local function body(block, spec, final, count, top, w, h, inner, c_from)
  local lx, rx = 2, 3 + w + #inner + 1
  local out_right = rx + w -- the right column's product inserters; their belt is one further
  local per = final.rate
  local lefts, rights = math.ceil(count / 2), math.floor(count / 2)
  local c_end, last = c_from, top
  local out_top = {}
  -- (One final machine: one inserter of it fills the chest, with no belt for the product.)
  local direct = count == 1 and rates.pick(spec.inserters, 1, per, function(f) return f.rate end)
  for side, n in ipairs({lefts, rights}) do
    local left = side == 1
    for k = 1, n do
      local y = top + (k - 1) * h
      machine(block, spec, left and lx or rx, y, final)
      -- (Inserters of machines above and below each other stand together, so one pole serves four.)
      local row = k % 2 == 1 and y + h - 1 or y
      local other = k % 2 == 1 and y + h - 2 or y + 1
      for b, need in ipairs(inner) do
        -- (The nearer belt by an inserter, the further one by a long-handed one over it.)
        local reach = left and b or #inner + 1 - b
        local rows_of = reach == 1 and {row, other} or {other, row}
        if not inserters(block, spec, left and lx + w or rx - 1, rows_of, left and E or W, reach, need, take, #inner == 1 and take or nil) then
          return nil, "no inserter takes the parts off the belt"
        end
        c_end = math.max(c_end, rows_of[1])
      end
      if direct then
        add(block, {kind = "inserter", x = 1, y = row, dir = E, fact = direct.inserter})
        add(block, {kind = "chest", x = 0, y = row})
      else
        local ahead = per * (n - 1)
        local put = function(f) return rates.put(f, spec.lane, ahead / f.stack) end
        if not inserters(block, spec, left and 1 or out_right, {row, other}, left and E or W, 1, per, put, put) then
          return nil, "no inserter puts the product on its belt"
        end
        out_top[side] = math.min(out_top[side] or math.huge, math.min(row, other))
      end
      last = math.max(last, y + h - 1)
    end
  end
  if direct then return c_end, math.max(last, c_end) end
  -- (A free row below the parts belts' end, or they would side-load their parts onto the product.)
  local tail = math.max(last + 1, c_end + 2)
  for y = out_top[1], tail do belt(block, spec, 0, y, S) end
  if rights > 0 then
    for y = out_top[2], tail - 1 do belt(block, spec, out_right + 1, y, S) end
    for x = 1, out_right + 1 do belt(block, spec, x, tail, W) end
  end
  -- The end of the product belt, with as many inserters beside it, each into a chest, as the rate takes.
  local out
  for _, f in ipairs(spec.inserters) do
    if f.reach == 1 then
      local n = math.max(1, core_rates.whole(per * count * 1.1 / take(f)))
      local got = {inserter = f, count = n, cost = (f.price or 0) * n}
      if rates.cheaper(got, out) then out = got end
    end
  end
  if not out then return nil, "no inserter empties the product belt" end
  local fast, many = out.inserter, out.count
  for y = tail + 1, tail + many do
    belt(block, spec, 0, y, S)
    add(block, {kind = "inserter", x = 1, y = y, dir = W, fact = fast})
    add(block, {kind = "chest", x = 2, y = y})
  end
  return c_end, tail + many
end

-- The items of the bus the final machines take themselves.
local function direct(spec, final)
  local out = {}
  for _, i in ipairs(final.step.ins) do
    if not spec.plan.steps[i.name] then out[#out + 1] = i.name end
  end
  return out
end

-- What a final machine takes of each part, by item.
local function needs(final)
  local out = {}
  for _, i in ipairs(final.step.ins) do out[i.name] = final.rate / final.step.yield * i.amount end
  return out
end

-- The two parts belts of a block whose final machines take more items than one belt has lanes, all off the bus: {left
-- belt's items, right belt's}; of three, the one most is taken of has a belt to itself. Nil for any other block.
local function two_belts(spec)
  local top = spec.plan.steps[spec.goal]
  local ins = {}
  for _, i in ipairs(top.ins) do
    if spec.plan.steps[i.name] then return nil end
    ins[#ins + 1] = i
  end
  if #ins < 3 or #ins > 4 then return nil end
  table.sort(ins, function(a, b)
    if a.amount ~= b.amount then return a.amount > b.amount end
    return a.name < b.name
  end)
  if #ins == 3 then return {{ins[1].name}, {ins[2].name, ins[3].name}} end
  return {{ins[1].name, ins[4].name}, {ins[2].name, ins[3].name}}
end

-- No head: the two belts start by the bus. Each is brought together on its own outer side, so no branch crosses a belt:
-- one item turns onto it, two side-load it from both sides. Branches are four tiles apart, the room two taps take.
local function draw_two(spec, final, count, belts, w, h)
  local need = needs(final)
  local block = {goal = spec.goal, entities = {}, sources = {}, branches = {}}
  local a, c, width = 3 + w, 4 + w, 2 * w + 8
  local function branch(item, x, rows)
    for y = 1, rows do belt(block, spec, x, y, S) end
    block.sources[#block.sources + 1] = {x = x, y = 1, item = item, rate = spec.left[item]}
    block.branches[#block.branches + 1] = {item = item, x = x}
    width = math.max(width, x + 1)
  end
  local inner = {}
  for side, list in ipairs(belts) do
    -- (`out`: away from the other belt. `join`: where the two come together, row 2.)
    local column, out, inward = a, -1, E
    if side == 2 then column, out, inward = c, 1, W end
    local join = side == 1 and column - 1 or column + 2
    inner[side] = 0
    for _, item in ipairs(list) do inner[side] = inner[side] + need[item] end
    branch(list[1], join, 1)
    for x = join, column + out, -out do belt(block, spec, x, 2, inward) end
    if list[2] then
      local far = join + 4 * out
      branch(list[2], far, 2)
      for x = far, join + out, -out do belt(block, spec, x, 3, inward) end
      belt(block, spec, join, 3, N)
    end
  end
  local c_end, height = body(block, spec, final, count, 5, w, h, inner, 2)
  if not c_end then return nil, height end
  for y = 2, c_end do
    belt(block, spec, a, y, S)
    belt(block, spec, c, y, S)
  end
  block.w, block.h = width, height
  return block, height + 1
end

-- Of the items the final machines take off the bus beside made parts, those for a belt d of their own: none where belt c
-- has a lane for each and the makers leave it room, else the two most taken of.
local function apart_of(parts, bus)
  if not (parts[1] and bus[1]) then return {} end
  local makers = {}
  local function add(n)
    for _, b in ipairs(n.bus) do makers[b.item] = true end
    for _, m in ipairs(n.made) do add(m) end
  end
  for _, part in ipairs(parts) do
    for _, s in ipairs(part.stacks) do add(s.root) end
  end
  if #parts + #bus <= 2 and #sorted.keys(makers) < 2 then return {} end
  local by_need = {}
  for i, b in ipairs(bus) do by_need[i] = b end
  table.sort(by_need, function(a, b)
    if a.rate ~= b.rate then return a.rate > b.rate end
    return a.item < b.item
  end)
  local out = {}
  for i = 1, math.min(2, #by_need) do out[i] = by_need[i].item end
  return out
end

-- One arrangement drawn: the corridor, the head, the join, the body, poles.
local function draw(spec, arrangement, final, count, parts, apart)
  local w, h = 0, 0
  for _, s in pairs(spec.machines) do w, h = math.max(w, s.w), math.max(h, s.h) end
  local belts = two_belts(spec)
  if belts then return draw_two(spec, final, count, belts, w, h) end
  local block = {goal = spec.goal, entities = {}, sources = {}, branches = {}}
  local two = arrangement.third ~= nil or apart[1] ~= nil
  local width = 2 * w + (two and 8 or 7)
  local a, c = 3 + w, 4 + w
  local away, off_bus = {}, {} -- (what belt d takes, and what belt c does)
  for _, item in ipairs(apart) do away[item] = true end
  for _, item in ipairs(direct(spec, final)) do
    if not away[item] then off_bus[#off_bus + 1] = item end
  end
  -- (With a part on belt c too, the bus's item side-loads onto it a row further down: the belt needs a tile behind that
  -- point, and the tap's splitter has the first row.)
  local beside = off_bus[1] ~= nil and (arrangement.cols[1][1] or arrangement.cols[2][1]) ~= nil
  local at, why = head(block, spec, arrangement.cols, w, h, width, beside and HEAD + 1 or HEAD)
  if not at then return nil, why end

  -- What rides which parts belt: the makers on the spine put onto c, the outer one's onto d.
  local need, on_c, on_d = needs(final), 0, 0
  for _, item in ipairs(off_bus) do on_c = on_c + need[item] end
  for _, item in ipairs(apart) do on_d = on_d + need[item] end
  for _, col in ipairs(arrangement.cols) do
    local seen = {}
    for _, slot in ipairs(col) do
      if slot.put and not seen[slot.n.item] then
        seen[slot.n.item] = true
        if slot.put == "outer" then on_d = on_d + need[slot.n.item] else on_c = on_c + need[slot.n.item] end
      end
    end
  end
  -- The join, below the head: with a ended, belt d comes in from the outer side. From the right it takes the second column
  -- and c steps over to a's; from the left it takes a's column and c stays.
  local join = math.max(at.bottom, at.a_end) + 2
  local d_left = arrangement.third == 1
  local inner = not two and {on_c} or d_left and {on_d, on_c} or {on_c, on_d}
  local c_column = d_left and c or a
  local top = join + (two and 2 or 1)
  local c_end, height = body(block, spec, final, count, top, w, h, inner, join)
  if not c_end then return nil, height end
  for y = off_bus[1] and 2 or at.c_start, join - 1 do belt(block, spec, c, y, S) end
  if c_column == c then
    for y = join, c_end do belt(block, spec, c, y, S) end
  else
    belt(block, spec, c, join, W)
    for y = join, c_end do belt(block, spec, a, y, S) end
  end
  -- The bus's items: a branch down row 1, then along row 2. What the head takes goes into belt a, the first from the left,
  -- the second from the right. What the final machines take themselves side-loads onto a lane of belt c: the first from the
  -- right (the other lane is the right column's makers'), a second from the left.
  local wanted = {}
  for _, col in ipairs(arrangement.cols) do
    for _, slot in ipairs(col) do
      for _, b in ipairs(slot.n.bus) do wanted[b.item] = true end
    end
  end
  local items = sorted.keys(wanted)
  -- (The head's one belt from the bus has two lanes, and no branch of belt c's can cross it.)
  if #items > 2 or (off_bus[1] and #items + #off_bus > 2) then
    local made = {}
    for _, part in ipairs(parts) do made[#made + 1] = part.item end
    return nil, "making its parts takes " .. table.concat(items, " and ") .. " from the bus, more than a block brings them: put " ..
      columns.one_of(made) .. " on the bus"
  end
  local function branch(item, x, into, row)
    for y = 1, row - 1 do belt(block, spec, x, y, S) end
    local step = x < into and 1 or -1
    for i = x, into - step, step do belt(block, spec, i, row, step == 1 and E or W) end
    block.sources[#block.sources + 1] = {x = x, y = 1, item = item, rate = spec.left[item]}
    block.branches[#block.branches + 1] = {item = item, x = x}
  end
  for k, item in ipairs(items) do branch(item, k == 1 and a - 3 or a + 2, a, 2) end
  for k, item in ipairs(off_bus) do branch(item, k == 1 and c + 1 or a - 3, c, beside and 3 or 2) end
  if items[1] then
    for y = 2, at.a_end do belt(block, spec, a, y, S) end
  end
  -- Belt d: down the outer side from where its part's maker puts, or from the bus: one item straight down, two side-loading
  -- it from both sides, far enough from the other branches for their taps.
  if two then
    local outer, row, start = d_left and 0 or width - 1, join + 1, at.d_start
    if apart[2] then
      local near = math.max(width - 3, a + 6)
      outer, start, width = near + 2, 2, math.max(width, near + 5)
      branch(apart[1], near, outer, 2)
      branch(apart[2], near + 4, outer, 2)
    elseif apart[1] then
      start = 1
      block.sources[#block.sources + 1] = {x = outer, y = 1, item = apart[1], rate = spec.left[apart[1]]}
      block.branches[#block.branches + 1] = {item = apart[1], x = outer}
    end
    local column = d_left and a or c
    for y = start, row - 1 do belt(block, spec, outer, y, S) end
    for x = math.min(outer, column + 1), math.max(outer, column - 1) do belt(block, spec, x, row, d_left and E or W) end
    for y = row, c_end do belt(block, spec, column, y, S) end
  end
  block.w, block.h = width, height
  return block, height + 1
end

local function per_final(spec)
  local top = spec.plan.steps[spec.goal]
  return top.yield * top.per_s
end

function M.start(spec)
  local search = {spec = spec, index = 1, extra = 0}
  local rate, short = rates.rate(spec.plan, spec.left, spec.rate, spec.upto)
  if not rate then
    search.done, search.short = true, short
    search.why = short.limit == "machines" and string.format("one block makes %.2f/s at most: more machines than it takes", short.most)
      or string.format("the lines leave %.2f/s at most: %s", short.most, short.limit)
    short.lines = short.limit ~= "machines" -- (the bus's lines are what is short: planned again for what they give)
    return search
  end
  search.asked = math.ceil(rate / per_final(spec) - 0.001)
  -- (On two belts each item is counted one lane, as block_check counts it, alone on its belt too: more machines than
  -- that brings for can't be fed.)
  local belts = two_belts(spec)
  if belts then
    local top, most, thin = spec.plan.steps[spec.goal], nil, nil
    for _, i in ipairs(top.ins) do
      local n = math.floor(spec.lane / (top.per_s * i.amount) + 0.001)
      if not most or n < most then most, thin = n, i.name end
    end
    if spec.rate and search.asked > most then
      search.done, search.short = true, {limit = thin, most = most * per_final(spec)}
      search.why = string.format("one lane of %s brings %.2f/s: the block gives %.2f/s at most", thin, spec.lane, search.short.most)
      return search
    end
    search.asked = math.min(search.asked, math.max(1, most))
  end
  -- (With no maker to size it by, a block that wasn't asked for a rate takes no more than one lane of each item brings.)
  if not (spec.rate or belts) then
    local top, most = spec.plan.steps[spec.goal], nil
    for _, i in ipairs(top.ins) do
      if spec.plan.steps[i.name] then most = nil break end
      -- (One such item has both lanes of the belt, two have one each.)
      local n = math.max(1, math.floor((#top.ins == 1 and 2 or 1) * spec.lane / (top.per_s * i.amount) + 0.001))
      most = math.min(most or n, n)
    end
    if most then search.asked = math.min(search.asked, most) end
  end
  search.count = search.asked
  return search
end

-- On to one final machine fewer, keeping why the first count failed. A rate that was asked for is built or refused.
local function fewer(search, why)
  -- (At one machine what is still in the way is the reason, not what stopped a bigger block.)
  if search.count == 1 and why == search.needs_stack then search.why = why end
  -- (`why` is the first, biggest count's: what a refusal says. `last` is the next size up's: what a smaller block says.)
  search.why, search.last = search.why or why, why
  search.count, search.index, search.extra, search.dear = search.count - 1, 1, 0, nil
  search.done = search.count < 1 or search.spec.rate ~= nil
  return search.done
end

local EXTRA = 2 -- makers more than a part's least, tried when the parts belt also carries an item of the bus

-- The next arrangement of this count; then, for a block whose parts belt is shared, the same with a maker more; then on to
-- fewer final machines.
local function next_one(search, reason, all, shared)
  search.first = search.first or reason
  search.index = search.index + 1
  if search.index <= all then return false end
  if shared and search.extra < EXTRA then
    search.extra, search.index = search.extra + 1, 1
    return false
  end
  local first = search.first
  search.first = nil
  -- (The cheapest inserters can take the room or the rate a block needs: before it makes less, once more with the fewest.)
  if not search.dear then
    search.dear, search.index, search.extra, search.first = true, 1, 0, first
    return false
  end
  return fewer(search, first)
end

-- The arrangement's block checked against its rate: it is the answer, or why not and on to the next.
local function judge(search, work, got)
  local count, per = search.count, per_final(search.spec)
  local block = work.block
  if got.errors then return next_one(search, got.errors[1], work.all, work.shared) end
  if got.rate + 1e-6 < count * per then
    -- (Said to the player: no tile of the block, which means nothing to them.)
    local what = got.limit.kind == "lane" and "a belt lane inside it" or got.limit.what
    local why = string.format("%s holds it to %.2f/s", what, got.rate)
    -- (Down to one final machine and an inserter still short: said as what would make it possible.)
    if count == 1 and got.limit.kind == "inserter" then
      why = "one machine of it takes or gives more a second than an inserter you can make moves: faster inserters or " ..
        "inserter stack research would make it possible"
      search.needs_stack = why
    end
    return next_one(search, why, work.all, work.shared)
  end
  block.rate, block.limit = count * per, got.limit
  if search.why then block.instead_of = {count = search.asked, why = search.last or search.why} end
  search.done, search.block, search.why = true, block, nil
  return true
end

-- The spec as a second look at a count has it: no prices, so the fewest inserters win, the cheapest of those (they are
-- listed by price).
local function unpriced(spec)
  local out, list = {}, {}
  for k, v in pairs(spec) do out[k] = v end
  for n, f in ipairs(spec.inserters) do
    local copy = {}
    for k, v in pairs(f) do copy[k] = v end
    copy.price = 0
    list[n] = copy
  end
  out.inserters = list
  return out
end

-- A step of the search. True when it is over.
function M.step(search)
  if search.done then return true end
  local spec, count = search.spec, search.count
  local work = search.work
  if work then
    if work.poles then
      if not poles.step(work.poles) then return false end
      local why = work.poles.why
      work.poles = nil
      if why then
        search.work = nil
        return next_one(search, why, work.all, work.shared)
      end
      search.draft = search.draft or work.block
      work.check = check.start(work.block)
    elseif check.step(work.check) then
      search.work = nil
      return judge(search, work, work.check.result)
    end
    return false
  end
  local parts, bus = columns.parts(spec.plan, count, search.extra)
  if not parts then return fewer(search, bus) end
  if two_belts(spec) then
    local long = false
    for _, f in ipairs(spec.inserters) do long = long or f.reach == 2 end
    if not long then
      return fewer(search, "its items come on two belts, which takes a long-handed inserter: none can be made yet")
    end
  end
  local apart = apart_of(parts, bus)
  local shared = #bus > #apart and parts[1] ~= nil
  local all = columns.arrangements(parts, shared)
  local arrangement = all[search.index]
  local machines = count
  for _, col in ipairs(arrangement.cols) do machines = machines + #col end
  if machines > rates.MAX_MACHINES then return next_one(search, machines .. " machines are more than a block takes", #all, shared) end
  local final = {item = spec.goal, step = spec.plan.steps[spec.goal], rate = per_final(spec)}
  local block, height = draw(search.dear and unpriced(spec) or spec, arrangement, final, count, parts, apart)
  if not block then return next_one(search, height, #all, shared) end
  search.work = {block = block, all = #all, shared = shared}
  if spec.pole then search.work.poles = poles.start(block, spec.pole, block.w, height)
  else search.draft, search.work.check = search.draft or block, check.start(block) end
  return false
end

function M.plan(spec)
  local search = M.start(spec)
  while not M.step(search) do end
  if search.block then return search.block end
  return nil, search.why, search.draft
end

return M
