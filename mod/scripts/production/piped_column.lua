-- A column of machines powered by a piped fluid (Lignumis's steam assembler): which of them are, the pipes that carry the fluid
-- down the column, and what keeps it joined to the force's own net (pipe_net). The piped machines stand last in the column, turned
-- so their ports face up and down it: one pipe in each gap between them, and a straight run below the last to the joint.
local handcraft = require("scripts.core.handcraft")
local util = require("scripts.core.util")
local frame = require("scripts.core.frame")
local layout = require("scripts.core.layout")
local plan = require("scripts.knowledge.plan")
local pipe_net = require("scripts.production.pipe_net")

local M = {}

-- How far round home a net to join is looked for, and the longest run from the column to it.
M.REACH, M.RUN = 160, 8
-- (How often a joined column's net is read again.)
local DRY_EVERY = 3600

-- The item of a pipe `force` can make now (the first by name), or nil.
function M.pipe_item(force)
  local best
  for name, item in pairs(prototypes.get_item_filtered{{filter = "place-result", elem_filters = {{filter = "type", type = "pipe"}}}}) do
    if not item.hidden and handcraft.enabled_for(force, name) and (not best or name < best) then best = name end
  end
  return best
end

-- The fluid that powers machine `name`, or nil.
function M.fluid(name)
  local p = name and prototypes.entity[name]
  return p and plan.power_fluid(p) or nil
end

-- The cell of a column that makes the fluid its piped machines take (its own supply), and that fluid; nil when there's none.
function M.supply_cell(recipes, machines)
  local wanted = {}
  for _, name in ipairs(machines) do
    local fluid = M.fluid(name)
    if fluid then wanted[fluid] = true end
  end
  for i, name in ipairs(recipes) do
    local r = prototypes.recipe[name]
    for _, x in ipairs(r and r.products or {}) do
      if x.type == "fluid" and wanted[x.name] then return i, x.name end
    end
  end
  return nil
end

-- `order` (indices into the column's cells) with the piped machines last, as they were among themselves, and the cell that
-- supplies them after those.
function M.order(order, recipes, machines)
  local out, piped, supply = {}, {}, {}
  local s = M.supply_cell(recipes, machines)
  for _, i in ipairs(order) do
    local list = i == s and supply or M.fluid(machines[i]) and piped or out
    list[#list + 1] = i
  end
  for _, i in ipairs(piped) do out[#out + 1] = i end
  for _, i in ipairs(supply) do out[#out + 1] = i end
  return out
end

-- Where column `b` has its supply machine `name` (cell `i`, last): turned so that its fluid output faces up the column, its
-- connection on the gap below the last piped machine. Read off the prototype's pipe connections; nil when no turn does that.
function M.supply_spot(b, i, name, fluid)
  local proto = prototypes.entity[name]
  local ux, uy = frame.vec(b.m, 0, -1)
  local want
  for k = 0, 3 do
    local x, y = frame.vec(nil, ({0, 1, 0, -1})[k + 1], ({-1, 0, 1, 0})[k + 1])
    if x == ux and y == uy then want = k end
  end
  local target = frame.at(b.m, b.cells[i - 1], 0, 2)
  for _, box in ipairs(proto and want and proto.fluidbox_prototypes or {}) do
    if box.production_type == "output" and (not box.filter or box.filter.name == fluid) then
      for _, c in ipairs(box.pipe_connections) do
        local k = (want - math.floor(c.direction / 4)) % 4
        local at = c.positions[k + 1]
        local x, y = at.x or at[1], at.y or at[2]
        return {cell = i, direction = k, position = {x = target.x - ux - x, y = target.y - uy - y}}
      end
    end
  end
  return nil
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

-- The pipes of column `b`: the gaps between its piped machines and above its supply, then its run out to a joint (the joint
-- last). With a supply, also the arm and chest (`inserter`, `chest`: the column's kit) that take what else it makes, on its west.
function M.places(b, inserter, chest)
  local P, S = b.piped, b.supply
  if not (P or S) then return {} end
  local item = P and P.item or S.pipe
  local out = {}
  for i = 1, #b.recipes - 1 do
    if M.fluid(b.machines[i]) and (M.fluid(b.machines[i + 1]) or S and S.cell == i + 1) then
      out[#out + 1] = {item, {position = frame.at(b.m, b.cells[i], 0, 2)}}
    end
  end
  for _, p in ipairs(P and P.run or {}) do out[#out + 1] = {item, {position = p}} end
  if S and S.byproduct then
    local y = 3
    out[#out + 1] = {inserter, {position = frame.at(b.m, b.cells[S.cell - 1], -2, y), direction = layout.inserter_toward(inserter, frame.vec(b.m, -1, 0))}}
    out[#out + 1] = {chest, {position = frame.at(b.m, b.cells[S.cell - 1], -3, y)}}
  end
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
