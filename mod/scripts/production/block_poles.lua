-- Electric poles over a block already drawn (block_shape.lua), on its own grid: nothing of the game is read. The pole is the caller's: {name, w, h, supply (half the
-- side of the square covered), wire}.
local poles = require("scripts.knowledge.poles")

local M = {}

local AT_ONCE = 2 -- poles placed a step: four on a block with wings took a step past 3 ms

-- (Filled again for each question: no table a tile.)
local AT, LT, RB = {}, {}, {}
local BOX = {left_top = LT, right_bottom = RB}

local function covers(p, x, y, e)
  AT.x, AT.y = x + p.w / 2, y + p.h / 2
  LT.x, LT.y, RB.x, RB.y = e.x, e.y, e.x + (e.w or 1), e.y + (e.h or 1)
  return poles.supplies(AT, p.supply, BOX)
end

local function free(at, x, y)
  local p = at.pole
  for i = x, x + p.w - 1 do
    for j = y, y + p.h - 1 do
      if i < 0 or i >= at.width or j < 1 or j >= at.height or at.taken[i .. "," .. j] then return false end
    end
  end
  return true
end

-- Adds `by` to what a pole at each tile that supplies `e` would supply.
local function count(at, e, by)
  local p, score, width = at.pole, at.score, at.width
  local span = p.supply + p.w
  for y = math.max(1, math.floor(e.y - span)), math.min(at.height - 1, math.ceil(e.y + (e.h or 1) + p.supply)) do
    for x = math.max(0, math.floor(e.x - span)), math.min(width - 1, math.ceil(e.x + (e.w or 1) + p.supply)) do
      if covers(p, x, y, e) then
        local k = y * width + x
        score[k] = (score[k] or 0) + by
      end
    end
  end
end

local function place(at, x, y)
  local p = at.pole
  for i = x, x + p.w - 1 do
    for j = y, y + p.h - 1 do at.taken[i .. "," .. j] = true end
  end
  local e = {kind = "pole", name = p.name, x = x, y = y, w = p.w, h = p.h, supply = p.supply, wire = p.wire}
  at.block.entities[#at.block.entities + 1] = e
  at.placed[#at.placed + 1] = e
end

-- Poles for block.entities inside columns 0..width-1 and rows 1..height-1, to be stepped. Plain data.
function M.start(block, p, width, height)
  local at = {block = block, pole = p, width = width, height = height, taken = {}, placed = {}, score = {}, wants = {}, counted = 0}
  for _, e in ipairs(block.entities) do
    for x = e.x, e.x + (e.w or 1) - 1 do
      for y = e.y, e.y + (e.h or 1) - 1 do at.taken[x .. "," .. y] = true end
    end
    if e.kind == "machine" or e.kind == "inserter" then at.wants[#at.wants + 1] = e end
  end
  return at
end

local COUNTED = 40 -- entities weighed a step

-- Poles a few at a time: first where one supplies the most machines and inserters still without, then more where two groups
-- are too far apart to wire. True when done (at.why: why it failed).
function M.step(at)
  local wants, p = at.wants, at.pole
  if at.counted < #wants then
    for i = at.counted + 1, math.min(#wants, at.counted + COUNTED) do count(at, wants[i], 1) end
    at.counted = math.min(#wants, at.counted + COUNTED)
    return false
  end
  local width, height = at.width, at.height
  for _ = 1, AT_ONCE do
    if not wants[1] then break end
    local best, spot = 0, nil
    for k = width, height * width - 1 do
      local n = at.score[k]
      if n and n > best and free(at, k % width, math.floor(k / width)) then best, spot = n, k end
    end
    if not spot then
      at.why = {code = "no_pole_spot", kind = wants[1].kind, x = wants[1].x, y = wants[1].y}
      return true
    end
    local bx, by = spot % width, math.floor(spot / width)
    place(at, bx, by)
    local still = {}
    for _, e in ipairs(wants) do
      if covers(p, bx, by, e) then count(at, e, -1) else still[#still + 1] = e end
    end
    wants = still
    at.wants, at.counted = still, #still
  end
  if wants[1] then return false end
  at.why = M.wire(at)
  return true
end

-- More poles until all are wired together; nil, or why not.
function M.wire(at)
  local placed, p, width, height = at.placed, at.pole, at.width, at.height
  if not placed[1] then return nil end
  -- Wire: while a pole can't be reached from the first, one more toward it from the nearest that can.
  local reach = p.wire - 0.5
  local function near(a, b) return (a.x - b.x) ^ 2 + (a.y - b.y) ^ 2 <= reach * reach end
  for _ = 1, 32 do
    local on = {[placed[1]] = true}
    local queue, head = {placed[1]}, 1
    while queue[head] do
      for _, q in ipairs(placed) do
        if not on[q] and near(queue[head], q) then on[q] = true; queue[#queue + 1] = q end
      end
      head = head + 1
    end
    if #queue == #placed then return nil end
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
        if near(from, {x = x, y = y}) and free(at, x, y) then
          local far = (x - to.x) ^ 2 + (y - to.y) ^ 2
          if not sd or far < sd then sx, sy, sd = x, y, far end
        end
      end
    end
    if not sx or sd >= d then break end
    place(at, sx, sy)
  end
  return {code = "poles_unwired"}
end

return M
