-- What to put on the bus for a block that is refused for the parts it would have to make itself (columns' and the shape's reasons, with
-- `made`): each of them is tried there, one at a time over several ticks, and only those with which a block does fit are named.
-- It answers about the shape alone: what the lines have to spare is asked when it is hung.
local block_plan = require("scripts.production.block_plan")
local block_shape = require("scripts.production.block_shape")
local poles = require("scripts.knowledge.poles")

local M = {}

-- Whether the reason `why` names parts nobody has tried yet, for a bus somebody pointed at or asked for.
function M.wanted(b, why) return not b.auto and why ~= nil and why.made ~= nil and not why.tried end

-- The search for `made`, the parts a refusal names: plain data, kept with the block.
function M.start(made) return {made = made, k = 1, good = {}} end

local function next_part(a) a.k, a.plan, a.shape = a.k + 1, nil, nil end

-- A tick of it. Nil while it goes on; then the parts that do (none: no one of them alone).
function M.step(a, b, rec)
  local e = rec.entity
  local item = a.made[a.k]
  if not item then return a.good end
  if a.shape then
    if block_shape.step(a.shape) then
      if a.shape.block then a.good[#a.good + 1] = item end
      next_part(a)
    end
    return
  end
  if not a.plan then
    local carried = {[item] = true}
    for _, l in ipairs(b.bus.lines) do
      for _, name in pairs(l.lanes) do carried[name] = true end
    end
    a.plan = block_plan.search(b.goal, carried, e.force, e.surface, b.mark, b.recipe)
    return
  end
  local found = block_plan.step(a.plan)
  if found == nil then return end
  local spec = found and block_plan.spec{item = b.goal, bus = {}, force = e.force, surface = e.surface, center = b.mark, belt = b.names.belt,
    found = found, pole = poles.facts(prototypes.entity[b.names.pole], "normal")}
  if spec then a.plan, a.shape = nil, block_shape.start(spec) else next_part(a) end
end

return M
