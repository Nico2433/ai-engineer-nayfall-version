-- `goal add` hung from a standing bus (docs/plans/bus-blocks.md, section 8): whether it is, and its goal in the ledger.
-- block_build.lua drives it; the goal is where pause, stop, cancel and resume reach it and where it reports. With no place
-- named it is the only main bus near home (bus_find.lua). With no bus within NEAR tiles of the mark, or a goal no block's
-- shape can make, the goal is the usual column.
local util = require("scripts.core.util")
local where = require("scripts.core.where")
local marks = require("scripts.crew.marks")
local goals = require("scripts.production.goals")
local bus_read = require("scripts.production.bus_read")
local bus_find = require("scripts.production.bus_find")
local block_build = require("scripts.production.block_build")
local base_supply = require("scripts.production.base_supply")

local M = {}

local NEAR = 8 -- tiles from a bus's outer lines that still mean that bus

-- Whether `p` is within NEAR tiles of the bus.
local function by(bus, p)
  local i, j = bus_read.tile_of(bus, p)
  return j >= bus.lines[1].y - NEAR and j <= bus.lines[#bus.lines].y + NEAR and
    i >= bus.extent.from - NEAR and i <= bus.extent.to + NEAR
end

local function pinged(rec, bus)
  for _, p in ipairs(marks.recalled(rec)) do
    if p.surface == rec.entity.surface.name and by(bus, p) then return true end
  end
  return false
end

-- Whether a goal for `item` stands, hung or not.
local function has_goal(rec, item)
  for _, g in ipairs(goals.list(rec.id)) do
    if g.item == item and g.surface == rec.entity.surface.name and g.status ~= "CANCELLED" then return true end
  end
end

local function same_goal(rec, item)
  for _, g in ipairs(goals.list(rec.id)) do
    if g.hung and g.item == item and g.surface == rec.entity.surface.name and g.status ~= "CANCELLED" then return g end
  end
end

-- A goal for `item` hung from the bus at `at` (a position, or nil: the asker's last ping, else the bus near home, looked
-- for over some ticks), at `rate` a minute (or nil).
-- Returns the goal and whether it was there already; nil for the usual column, with why when a place was named.
function M.try(rec, item, at, rate)
  local e = rec.entity
  local there = same_goal(rec, item)
  if there then
    if there.status == "PAUSED" then there.status = there.paused_from or "ACTIVE"; there.paused_from = nil end
    if there.status ~= "BLOCKED" then return there, true end
    there.status, there.owner_cancelled = "CANCELLED", nil
    block_build.cancel(there)
  end
  if not at then
    for _, p in ipairs(marks.recalled(rec)) do
      if p.surface == e.surface.name then at = {x = p.x, y = p.y} break end
    end
  end
  if not prototypes.item[item] then return nil end
  if at then
    local bus = bus_read.read(e.surface, e.force, at)
    if not (bus and by(bus, at)) then
      return nil, nil, "no bus within " .. NEAR .. " tiles of (" .. math.floor(at.x) .. "," .. math.floor(at.y) .. ")"
    end
    if not base_supply.on() and not pinged(rec, bus) then
      util.fail("Tapping that bus takes the base's production, which the map setting ai-engineer-use-force-production has off. " ..
        "Your owner can ping the bus and ask again, or turn the setting on.")
    end
  else
    -- (Nobody pointed at a bus: none is tapped with the base's production off, and a standing goal isn't asked twice.)
    if has_goal(rec, item) or not base_supply.on() then return nil end
    if not bus_find.possible(e.surface, e.force, where.home(rec)) then
      return nil, nil, "no main bus within " .. bus_find.RADIUS .. " tiles of home"
    end
  end
  local goal = goals.add_custom(rec, {kind = "automate", item = item, rate = rate or 0, origin = "PLAYER",
    surface = e.surface.name, force = e.force.name, key = "hung:" .. item .. ":" .. e.surface.name, status = "ACTIVE",
    trace = {at and "hung from the bus at (" .. math.floor(at.x) .. "," .. math.floor(at.y) .. ")" or "no place named"},
    created = game.tick, hung = {boxes = {}, doing = at and "reading the bus" or "looking for a main bus near home", looking = not at or nil},
    tasks = {{kind = "BUILD", target = item, item = item, executor = "hung", rate = rate or 0},
      {kind = "VERIFY", target = item, rate = rate or 0}}})
  goal.hung.block = block_build.start(rec, {item = item, x = at and at.x, y = at and at.y, rate = rate and rate / 60, goal_id = goal.id})
  return goal, false
end

-- No block's shape makes it after all: the same goal, id and all, becomes the usual column, told why.
function M.column(rec, goal, why, at)
  local list = goals.list(rec.id)
  local id, created = goal.id, goal.created
  goal.status = "CANCELLED"
  goals.touch(goal, rec.id)
  goal.hung = nil
  local ok, new = pcall(goals.add, rec, goal.item, goal.rate > 0 and goal.rate or nil, "PLAYER")
  if not ok then util.unexpected("goal " .. goal.item, new) end
  if not ok then
    if not (type(new) == "table" and new.expected) then error(new, 0) end
    goal.status, goal.reason = "BLOCKED", "NO_SHAPE: " .. why
    return
  end
  for i = #list, 1, -1 do
    if list[i] == new and new ~= goal then table.remove(list, i) end
  end
  if new == goal then return end
  local status = new.status
  new.status = "CANCELLED"
  goals.touch(new, rec.id)
  for k in pairs(goal) do goal[k] = nil end
  for k, v in pairs(new) do goal[k] = v end
  goal.id, goal.created, goal.status, goal.site = id, created, status, at
  goal.trace[#goal.trace + 1] = "not hung from the bus: " .. why
  goals.touch(goal, rec.id)
  if goals.on_change then goals.on_change(rec, goal, goal.item .. " isn't hung from the bus (" .. why .. "): built the usual way") end
end

block_build.column = M.column

return M
