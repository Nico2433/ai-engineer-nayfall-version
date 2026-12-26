-- Which machine stands where in a block's head (block_shape.lua), pure. A part (a made ingredient of the final machines) has
-- one or more makers, each with the machines feeding it directly; those stand above and below it, so a column is a straight
-- chain. Each part leaves the head one way: onto the parts belt from the left or the right column (a lane each), or, for a
-- third part, onto the outer belt of either side. An ingredient the final machines take straight off the bus rides a lane of
local rates = require("scripts.core.rates")
-- the parts belt beside one part, or beside another such item: two lanes are all that belt has. More of them come on a
-- second parts belt (block_shape.lua).
local M = {}

local ITEMS = 4 -- two parts belts of two lanes, one item a lane

local SPARE = 2 -- makers a part may have beyond what its rate needs

-- The makers one `item` machine needs beside it, each feeding it directly: instances with their own makers. `rate` is what
-- this one machine makes.
local function node(plan, item, rate)
  local step = plan.steps[item]
  local out = {item = item, step = step, rate = rate, made = {}, bus = {}}
  for _, need in ipairs(step.ins) do
    local r = rate / step.yield * need.amount
    local maker = plan.steps[need.name]
    if not maker then out.bus[#out.bus + 1] = {item = need.name, rate = r}
    else
      local n = rates.count(r / (maker.yield * maker.per_s))
      for _ = 1, n do out.made[#out.made + 1] = node(plan, need.name, r / n) end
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

-- A root maker with up to two chains, as machines top to bottom; nil when they don't stand in one column.
local function stack(root)
  if #root.made > 2 then return nil end
  local sides = {{}, {}}
  for k, m in ipairs(root.made) do
    sides[k] = chain(m)
    if not sides[k] then return nil end
  end
  local out = {}
  for k = #sides[1], 1, -1 do out[#out + 1] = sides[1][k] end
  out[#out + 1] = root
  for _, x in ipairs(sides[2]) do out[#out + 1] = x end
  return out
end

-- "a", "a or b", "a, b or c": the parts any one of which, brought by the bus, lets a block be hung.
function M.one_of(items)
  if #items < 2 then return items[1] end
  return table.concat(items, ", ", 1, #items - 1) .. " or " .. items[#items]
end

-- The parts of `count` final machines: {{item, rate, stacks = {column of one maker}}} and what they take off the bus:
-- {{item, rate}}; or nil and why. `extra`: makers a part has beyond the least, when one maker's inserters can't keep up.
function M.parts(plan, count, extra)
  local top = plan.steps[plan.product]
  local per = top.yield * top.per_s
  local out, bus = {}, {}
  for _, need in ipairs(top.ins) do
    local maker = plan.steps[need.name]
    local rate = count * per / top.yield * need.amount
    if not maker then bus[#bus + 1] = {item = need.name, rate = rate} goto continue end
    local least = rates.count(rate / (maker.yield * maker.per_s)) + (extra or 0)
    local part
    -- (A maker too busy for its own makers to stand beside it: more of them, each doing less.)
    for n = least, least + SPARE do
      part = {item = need.name, rate = rate, stacks = {}}
      for k = 1, n do
        local root = node(plan, need.name, rate / n)
        part.stacks[k] = stack(root)
        if not part.stacks[k] then part = nil break end
        part.stacks[k].root = root
      end
      if part then break end
    end
    if not part then
      return nil, need.name .. " needs more machines feeding it than fit beside it: with " .. need.name .. " on the bus it can be hung"
    end
    out[#out + 1] = part
    ::continue::
  end
  if #bus + #out > ITEMS then
    return nil, "it takes " .. (#bus + #out) .. " items and a block carries " .. ITEMS
  end
  if #out > 3 or (bus[1] and #out > 2) then
    local made = {}
    for _, part in ipairs(out) do made[#made + 1] = part.item end
    return nil, "it takes " .. #out .. " parts made here" .. (bus[1] and " beside " .. #bus .. " from the bus" or "") ..
      ", more than a block lays: put " .. M.one_of(made) .. " on the bus"
  end
  if not (out[1] or bus[1]) then return nil, plan.product .. " takes nothing a belt brings" end
  return out, bus
end

-- The ways out, by how many parts there are: {column (1 left, 2 right), "spine" or "outer"} for each part.
local function ways(n)
  local left, right = {1, "spine"}, {2, "spine"}
  if n == 1 then return {{left}, {right}} end
  if n == 2 then return {{left, right}, {right, left}} end
  local out = {}
  for _, third in ipairs({{2, "outer"}, {1, "outer"}}) do
    local three = {left, right, third}
    for a = 1, 3 do
      for b = 1, 3 do
        if a ~= b then out[#out + 1] = {three[a], three[b], three[6 - a - b]} end
      end
    end
  end
  return out
end

-- Every arrangement of `parts`, the shortest head first: {{cols = {left, right}, third = "outer column" or nil, height}},
-- a column a list of {n (machine), put = "spine"|"outer" on a part's maker}. `shared`: the parts belt also carries an item of
-- the bus, on the lane the left column would fill: the part's makers stand on the right.
function M.arrangements(parts, shared_belt)
  if #parts == 0 then return {{cols = {{}, {}}, height = 0, at = 1}} end
  local out = {}
  for _, way in ipairs(ways(#parts)) do
    -- (Which part of a shared column stands on top: both orders.)
    for _, reversed in ipairs({false, true}) do
      local cols, third = {{}, {}}, nil
      local shared = false
      for k = 1, #parts do
        local at = reversed and #parts + 1 - k or k
        local col, put = way[at][1], way[at][2]
        if put == "outer" then third = col end
        shared = shared or cols[col][1] ~= nil
        for _, s in ipairs(parts[at].stacks) do
          for _, n in ipairs(s) do table.insert(cols[col], {n = n, put = n == s.root and put or nil}) end
        end
      end
      if (not reversed or shared) and not (shared_belt and cols[1][1]) then
        out[#out + 1] = {cols = cols, third = third, height = math.max(#cols[1], #cols[2]), at = #out + 1}
      end
    end
  end
  table.sort(out, function(a, b)
    if a.height ~= b.height then return a.height < b.height end
    return a.at < b.at
  end)
  return out
end

return M
