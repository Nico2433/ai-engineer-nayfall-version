-- The poles that bring a block its power (block_build.lua asks once its site is found).
local util = require("scripts.core.util")
local frame = require("scripts.core.frame")
local geometry = require("scripts.core.geometry")
local poles = require("scripts.knowledge.poles")
local block_site = require("scripts.production.block_site")

local POWER_FAR = 40 -- tiles to the nearest pole that a run is laid from
local POWER_TRIES = 24 -- powered poles, nearest first, a way is looked for from

-- Poles from one with a power source on its network to the block's, when none of the block's is within wire reach of such
-- a one: {{position, name}}, or nil and why, or nil, nil, true while looking. A way from one pole a call (b.run), nearest
-- pole first, kept out of what others hold.
return function(b, rec)
  local e, at = rec.entity, b.site
  local run = b.run
  if not run then
    local reach = poles.facts(prototypes.entity[b.names.pole], "normal").wire
    local ours = {}
    for _, element in ipairs(b.block.entities) do
      if element.kind == "pole" then ours[#ours + 1] = block_site.place_of(at, element) end
    end
    local area = {left_top = {x = ours[1].x, y = ours[1].y}, right_bottom = {x = ours[1].x, y = ours[1].y}}
    for _, p in ipairs(ours) do
      area.left_top = {x = math.min(area.left_top.x, p.x - POWER_FAR), y = math.min(area.left_top.y, p.y - POWER_FAR)}
      area.right_bottom = {x = math.max(area.right_bottom.x, p.x + POWER_FAR), y = math.max(area.right_bottom.y, p.y + POWER_FAR)}
    end
    local found = {}
    for _, pole in ipairs(poles.powered(e.surface, e.force, {area = area})) do
      local wire = math.min(reach, poles.facts(pole.prototype, pole.quality).wire)
      local to, best
      for _, p in ipairs(ours) do
        local d = util.distance(pole.position, p)
        if d <= wire then return {} end
        if not best or d < best then to, best = p, d end
      end
      found[#found + 1] = {from = pole.position, to = to, d = best}
    end
    if not found[1] then return nil, "NO_POWER: no powered electric pole within " .. POWER_FAR .. " tiles of the block's ground" end
    table.sort(found, function(a, c)
      if a.d ~= c.d then return a.d < c.d end
      if a.from.x ~= c.from.x then return a.from.x < c.from.x end
      return a.from.y < c.from.y
    end)
    run = {found = found, i = 0, area = area}
    b.run = run
  end
  run.i = run.i + 1
  local last = run.i > math.min(#run.found, POWER_TRIES)
  local from = run.found[last and 1 or run.i]
  -- (The run stays off what others hold, the block's own ground, where nothing of it stands yet, and the taps' spots. After
  -- the last try, once without what others hold: whether that is what is in the way.)
  local avoid = last and {} or block_site.kept(rec, b.bus, run.area)
  avoid[#avoid + 1] = frame.box(at.m, at.o, 0, 1, b.block.w, b.block.h + 1)
  for _, s in ipairs(at.taps.steps) do avoid[#avoid + 1] = geometry.box_around(s.position, 0.5) end
  local line, item = poles.way(e, poles.usable(e, rec), b.names.pole, from.from, from.to, avoid, nil, true)
  if last then
    b.run = nil
    return nil, "NO_POWER: no way for poles from " .. geometry.short_text(from.from) .. " to the block" ..
      (line and " that keeps off the ground another plan or goal holds" or ": water, cliffs or buildings in between take no pole")
  end
  if not line then return nil, nil, true end
  b.run = nil
  local out = {}
  for _, p in ipairs(line) do out[#out + 1] = {position = p, name = prototypes.item[item].place_result.name} end
  return out
end
