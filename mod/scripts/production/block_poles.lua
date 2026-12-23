-- Electric poles over a block already drawn (block_shape.lua), pure. The pole is the caller's: {name, w, h, supply (half the
-- side of the square covered), wire}.
local M = {}

-- Adds poles to block.entities inside columns 0..width-1 and rows 1..height-1: first where one supplies the most machines and
-- inserters still without, then more where two groups are too far apart to wire. True, or nil and why.
function M.place(block, p, width, height)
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
        if i < 0 or i >= width or j < 1 or j >= height or taken[i .. "," .. j] then return false end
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
    local e = {kind = "pole", name = p.name, x = x, y = y, w = p.w, h = p.h, supply = p.supply, wire = p.wire}
    block.entities[#block.entities + 1] = e
    placed[#placed + 1] = e
  end
  -- How many of those still without a pole at each tile would supply; taken off as they are supplied.
  local score = {}
  local function count(e, by)
    local span = p.supply + p.w
    for y = math.max(1, math.floor(e.y - span)), math.min(height - 1, math.ceil(e.y + (e.h or 1) + p.supply)) do
      for x = math.max(0, math.floor(e.x - span)), math.min(width - 1, math.ceil(e.x + (e.w or 1) + p.supply)) do
        if covers(x, y, e) then
          local k = y * width + x
          score[k] = (score[k] or 0) + by
        end
      end
    end
  end
  for _, e in ipairs(wants) do count(e, 1) end
  while wants[1] do
    local best, at = 0, nil
    for k = width, height * width - 1 do
      local n = score[k]
      if n and n > best and free(k % width, math.floor(k / width)) then best, at = n, k end
    end
    if not at then return nil, "no free tile for a pole that supplies the " .. wants[1].kind .. " at (" .. wants[1].x .. "," .. wants[1].y .. ")" end
    local bx, by = at % width, math.floor(at / width)
    place(bx, by)
    local still = {}
    for _, e in ipairs(wants) do
      if covers(bx, by, e) then count(e, -1) else still[#still + 1] = e end
    end
    wants = still
  end
  if not placed[1] then return true end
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
        if near(from, {x = x, y = y}) and free(x, y) then
          local far = (x - to.x) ^ 2 + (y - to.y) ^ 2
          if not sd or far < sd then sx, sy, sd = x, y, far end
        end
      end
    end
    if not sx or sd >= d then break end
    place(sx, sy)
  end
  return nil, "the poles can't be wired together"
end

return M
