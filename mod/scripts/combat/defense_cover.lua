-- Defense cover: how many turrets a shape needs and where, by what they reach. Every stretch of the wall has to be under the fire of at
-- least two turrets (three, or what the wave calls for, on the attacked side) by their real reach, so the places come from the coverage and
-- not from an even spread (one at each corner of a square 38 tiles across, each fighting alone). Geometry only: a bounded greedy choice
-- (at most 48 candidate places, 90 samples of the wall, 24 turrets), no searches of the world. (A part of scripts.combat.defense used by
-- defense_fortify.)
local layout = require("scripts.combat.defense_layout")
local M = {}

M.CANDIDATES, M.SAMPLES, M.TURRETS = 48, 90, 24
local TAU = 2 * math.pi

local function away_of(shape, p)
  return math.abs(((math.atan2(p.y - shape.center.y, p.x - shape.center.x) - shape.theta + math.pi) % TAU) - math.pi)
end

-- The wall's samples at size `rw`, thinned to about M.SAMPLES: {x, y, need}. The attacked side (within 60 degrees of the threat) needs
-- `front` turrets in reach, the flanks (within 90) one fewer but at least two, the rest two.
local function samples(shape, rw, front)
  local loop = layout.wall_loop(shape, rw)
  local step = math.max(1, math.ceil(#loop / M.SAMPLES))
  local out = {}
  for i = 1, #loop, step do
    local p = loop[i]
    local a = p.away
    out[#out + 1] = {x = p.x, y = p.y, need = a <= math.pi / 3 and front or (a <= math.pi / 2 and math.max(2, front - 1) or 2)}
  end
  return out
end

-- The places for the turrets of `shape` (at size `radius`, its wall at `rw`), each reaching `reach` tiles, `front` of them in reach of the
-- attacked side, with the ones standing (`existing`: {x, y}) counted: at most `cap` new ones, in the order they matter. Returns
-- (`min_new`: at least that many new ones, the extra spread out.)
-- {chosen = points, count = how many in all (standing and new), met = whether every stretch has what it needs, short = the number of turrets-in-reach
-- still missing summed over the stretches (0 when met), samples = how many stretches were looked at}.
function M.plan(shape, radius, rw, reach, front, existing, cap, min_new)
  local samp = samples(shape, rw, front)
  local cover = {}
  for i, s in ipairs(samp) do
    local c = 0
    for _, t in ipairs(existing) do if (s.x - t.x) ^ 2 + (s.y - t.y) ^ 2 <= reach * reach then c = c + 1 end end
    cover[i] = c
  end
  local n_cand = math.max(12, math.min(M.CANDIDATES, math.ceil(2 * #samp)))
  local cands = layout.points(shape, radius, n_cand)
  -- (Which stretches each place reaches, worked out once: squared distances, no square roots.)
  local r2 = reach * reach
  for _, c in ipairs(cands) do
    c.away = away_of(shape, c)
    c.reaches = {}
    for i, s in ipairs(samp) do
      if (c.x - s.x) ^ 2 + (c.y - s.y) ^ 2 <= r2 then c.reaches[#c.reaches + 1] = i end
    end
  end
  local chosen, used = {}, {}
  cap = math.min(cap or M.TURRETS, M.TURRETS)
  while #chosen < cap do
    local best, best_gain
    for ci, c in ipairs(cands) do
      if not used[ci] then
        local gain = 0
        for _, i in ipairs(c.reaches) do
          local lack = samp[i].need - cover[i]
          if lack > 0 then gain = gain + (samp[i].need > 2 and 2 or 1) end
        end
        -- (The attacked side first among equals.)
        gain = gain - c.away * 1e-3
        if gain > 0 and (not best_gain or gain > best_gain) then best, best_gain = ci, gain end
      end
    end
    if not best then break end
    used[best] = true
    chosen[#chosen + 1] = {x = cands[best].x, y = cands[best].y}
    for _, i in ipairs(cands[best].reaches) do cover[i] = cover[i] + 1 end
  end
  local short = 0
  for i, s in ipairs(samp) do short = short + math.max(s.need - cover[i], 0) end
  -- More than coverage asks for were asked (`min_new`): the rest as far from each other as the places allow, never nearer than they are.
  while min_new and #chosen < math.min(min_new, cap) do
    local best, best_d
    for ci, c in ipairs(cands) do
      if not used[ci] then
        local d = math.huge
        for _, t in ipairs(chosen) do d = math.min(d, (c.x - t.x) ^ 2 + (c.y - t.y) ^ 2) end
        for _, t in ipairs(existing) do d = math.min(d, (c.x - t.x) ^ 2 + (c.y - t.y) ^ 2) end
        if not best_d or d > best_d then best, best_d = ci, d end
      end
    end
    if not best then break end
    used[best] = true
    chosen[#chosen + 1] = {x = cands[best].x, y = cands[best].y}
  end
  return {chosen = chosen, count = #existing + #chosen, met = short == 0, short = short, samples = #samp}
end

return M
