-- The wings' drawings set beside the block's own (block_shape.lua), pure: one block. The first wing takes its product up its
-- column 0 and onto belt d; the second's goes down its own, along under both and up beside belt d. Every wing belt stays at
-- row 2 or below: row 1 is for the branches. The wings' own poles are left out: the joined drawing gets its poles at once.
local M = {}

local N, S, W = 0, 2, 3
local APART = 4 -- columns between the second wing's first branch and the last one before it, for their taps

-- `body` and `wings` ({block, ...}, two at most) as one block, with wings = {{item, x, y, rate}}: x, y the tile where a
-- wing's product meets belt d's feed. `lane` is the belts' and `left` what each line has.
function M.join(lane, left, body, wings)
  local out = {goal = body.goal, entities = {}, sources = {}, branches = {}, both_lanes = body.both_lanes, wings = {}}
  local function belt(x, y, dir) out.entities[#out.entities + 1] = {kind = "belt", x = x, y = y, dir = dir, lane = lane} end
  local function put(b, dx)
    for _, e in ipairs(b.entities) do
      if e.kind ~= "pole" then
        local c = {}
        for k, v in pairs(e) do c[k] = v end
        c.x = e.x + dx
        out.entities[#out.entities + 1] = c
      end
    end
    -- (Both halves take from the line: the check is told what it has.)
    for _, s in ipairs(b.sources) do out.sources[#out.sources + 1] = {x = s.x + dx, y = s.y, item = s.item, rate = left[s.item]} end
    for _, s in ipairs(b.branches) do out.branches[#out.branches + 1] = {item = s.item, x = s.x + dx} end
  end
  local function wing(w, x, y) out.wings[#out.wings + 1] = {item = w.goal, x = x, y = y, rate = w.rate} end

  put(body, 0)
  -- (With two, the column beside belt d is the second's product's.)
  local first, second = wings[1], wings[2]
  local x0 = body.w + (second and 1 or 0)
  put(first, x0)
  out.w, out.h = x0 + first.w, math.max(body.h, first.h)
  wing(first, x0, 2)
  if second then
    local last, nearest = 0, math.huge
    for _, s in ipairs(out.branches) do last = math.max(last, s.x) end
    for _, s in ipairs(second.branches) do nearest = math.min(nearest, s.x) end
    local at = math.max(out.w, last + APART - nearest)
    put(second, at)
    local row = math.max(first.h, second.h) + 1
    for y = second.h + 1, row - 1 do belt(at, y, S) end
    for x = body.w + 1, at do belt(x, row, W) end
    for y = 4, row do belt(body.w, y, N) end
    out.w, out.h = at + second.w, math.max(out.h, row)
    wing(second, body.w, 4)
  end
  return out
end

return M
