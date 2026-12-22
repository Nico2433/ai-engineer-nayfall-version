-- A column of machines powered by a piped fluid (Lignumis's steam assembler): which of them are, the pipes that carry the fluid
-- down the column, and what keeps it joined to the force's own net (pipe_net). The piped machines stand last in the column, turned
-- so their ports face up and down it: one pipe in each gap between them, and a straight run below the last to the joint.
local util = require("scripts.core.util")
local frame = require("scripts.core.frame")
local plan = require("scripts.knowledge.plan")
local pipe_net = require("scripts.production.pipe_net")

local M = {}

-- How far round home a net to join is looked for, and the longest run from the column to it.
M.REACH, M.RUN = 160, 8
-- (How often a joined column's net is read again.)
local DRY_EVERY = 3600

-- The fluid that powers machine `name`, or nil.
function M.fluid(name)
  local p = name and prototypes.entity[name]
  return p and plan.power_fluid(p) or nil
end

-- `order` (indices into the column's cells) with the piped machines last, as they were among themselves.
function M.order(order, machines)
  local out, piped = {}, {}
  for _, i in ipairs(order) do
    local list = M.fluid(machines[i]) and piped or out
    list[#list + 1] = i
  end
  for _, i in ipairs(piped) do out[#out + 1] = i end
  return out
end

-- Units a second the piped machines of `machines` take from a net of `fluid` at `temperature`; nil when it can't be told.
function M.demand(machines, fluid, temperature)
  local total = 0
  for _, name in ipairs(machines) do
    if M.fluid(name) == fluid then
      local d = pipe_net.demand(prototypes.entity[name], fluid, temperature)
      if not d then return nil end
      total = total + d
    end
  end
  return total
end

-- The pipes of column `b`: the gaps between its piped machines, then its run out to the joint (the joint last).
function M.places(b)
  local P = b.piped
  if not P then return {} end
  local out = {}
  for i = 1, #b.recipes - 1 do
    if M.fluid(b.machines[i]) and M.fluid(b.machines[i + 1]) then
      out[#out + 1] = {P.item, {position = frame.at(b.m, b.cells[i], 0, 2)}}
    end
  end
  for _, p in ipairs(P.run) do out[#out + 1] = {P.item, {position = p}} end
  return out
end

local function joint_standing(e, P)
  local at = P.run[#P.run]
  if util.standing(e.surface, e.force, prototypes.item[P.item].place_result.name, at) then return true end
  -- (A ghost: it was destroyed, not taken out.)
  return e.surface.count_entities_filtered{type = "entity-ghost", position = at, radius = 0.4} > 0
end

-- Why column `b`, once joined, must not be built on: its owner took the joint out (kept on the goal: no other is laid for it).
function M.refused(e, goal, b)
  local P = b and b.piped
  if P and P.laid and not joint_standing(e, P) then goal.no_join = true end
  if not goal.no_join then return nil end
  return "the pipe joining your line was taken out; it isn't laid again for this goal"
end

-- A joined column, looked after: returns why it can't go on when its joint was taken out (M.refused). Its net gone short is
-- said once, and once more when it is back; its machines just wait.
function M.watch(rec, goal, tell)
  local P = goal.block and goal.block.piped
  if not (P and P.laid) then return nil end
  local refused = M.refused(rec.entity, goal, goal.block)
  if refused or game.tick < (P.look_at or 0) then return refused end
  P.look_at = game.tick + DRY_EVERY
  local e = rec.entity
  local at = P.run[#P.run]
  local pipe = util.standing(e.surface, e.force, prototypes.item[P.item].place_result.name, at)
  if not pipe then return end
  local net = pipe_net.read(pipe)
  local dry = not net or net.made < net.taken
  if dry and not P.dry then
    tell(rec, "Your " .. P.fluid .. " line has run short: the " .. goal.item .. " machines wait for it. I leave your machines as they are.")
  elseif not dry and P.dry then
    tell(rec, "Your " .. P.fluid .. " line has " .. P.fluid .. " to spare again.")
  end
  P.dry = dry or nil
end

return M
