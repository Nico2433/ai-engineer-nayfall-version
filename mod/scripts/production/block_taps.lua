-- A block's connection to its bus (block_build.lua calls it): the taps laid by the engineer, all in one tick or none, left as
-- they are where somebody already laid them, and taken out again when the goal is cancelled.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local bus_read = require("scripts.production.bus_read")
local bus_taps = require("scripts.production.bus_taps")
local block_parts = require("scripts.production.block_parts")
local gui = require("scripts.ui.gui")
local jobs = require("scripts.job.jobs")
local build_site = require("scripts.job.build_site")
local block_site = require("scripts.production.block_site")
local belts = require("scripts.knowledge.belts")

local T = {}
local blocked, doing, goal_of -- (block_build's, given by init)
function T.init(hooks) blocked, doing, goal_of = hooks.blocked, hooks.doing, hooks.goal_of end

local TRIES, item_of, ordered, start_job = block_parts.TRIES, block_parts.item_of, block_parts.ordered, block_parts.start_job
local BELTS = {"transport-belt", "underground-belt", "splitter"}
local UPSTREAM = 200 -- belts walked back from where a branch joins
local E, S = 1, 2 -- directions of the drawing

-- Where the branch that comes down column `x` of the drawing joins the block's own belt (block_shape.lua: down from row 1,
-- along a turn, then down again): the map point of that tile.
local function joins(b, x)
  local belts = {}
  for _, e in ipairs(b.block.entities) do
    if e.kind == "belt" then belts[e.x .. "," .. e.y] = e end
  end
  local i, j, turned = x, 1, false
  while belts[i .. "," .. j] do
    local e = belts[i .. "," .. j]
    if e.dir == S then
      if turned then return (block_site.place_of(b.site, e)) end
      j = j + 1
    else
      turned, i = true, i + (e.dir == E and 1 or -1)
    end
  end
end

-- Whether the `item` branch is fed as it stands, whoever built it and by whatever way in: the belt where it joins the block's
-- own, walked back to a line of the bus with the item. Then {at = the last belt before the join, x = the tile it leaves the
-- line at, y = the line}; {at = ...} alone when something else feeds it and it holds the item. Else nil.
local function fed(surface, bus, point, dir, item)
  local head = point and surface.find_entities_filtered{type = BELTS, position = point}[1]
  if not head or head.direction ~= dir * 4 then return nil end
  local lines = {}
  for _, l in ipairs(bus.lines) do
    if l.lanes.left == item or l.lanes.right == item then lines[l.y] = true end
  end
  -- (`via`: which of the belts into the join each one was reached through.)
  local via, on = {[head.unit_number] = head}, nil
  local queue = belts.walk(head, function(e)
    -- (Every way in, what side-loads an underground exit too.)
    local back = e.belt_neighbours.inputs
    if e.type == "underground-belt" and e.belt_to_ground_type == "output" and e.underground_belt_neighbour then
      back[#back + 1] = e.underground_belt_neighbour
    end
    for _, from in ipairs(back) do via[from.unit_number] = via[from.unit_number] or (e == head and from or via[e.unit_number]) end
    return back
  end, function() return true end, function(e)
    local x, y = bus_read.tile_of(bus, e.position)
    -- (A splitter's centre is on the edge between its two rows.)
    local y_other = e.type == "splitter" and y - 1 or y
    if lines[y] or lines[y_other] then
      on = {at = via[e.unit_number].position, x = x, y = lines[y] and y or y_other}
      return "stop"
    end
  end, nil, UPSTREAM)
  if on then return on end
  if queue[2] then
    for lane = 1, 2 do
      if head.get_transport_line(lane).get_item_count(item) > 0 then return {at = queue[2].position} end
    end
  end
end

T.fed = fed -- (test belts)

-- One step of a tap plan, done by the engineer. True when what it asked for stands (or is gone).
local function apply(rec, s)
  local e = rec.entity
  local surface = e.surface
  if s.op == "remove" then
    local there = surface.find_entity(s.name, s.position)
    return there ~= nil and e.mine_entity(there, true)
  end
  local spec = {name = s.name, position = s.position, direction = s.dir * 4, type = s.type}
  if s.op == "place" then return build_site.place(rec, spec, {item = item_of(s.name)}) ~= nil end
  local old = surface.find_entity(s.old.name, s.old.position or s.position)
  if not old then return false end
  -- (A splitter doesn't give its two tiles to a belt by fast replace: taken out, the belt laid.)
  if old.type == "splitter" then
    if not e.mine_entity(old, true) then return false end
    return build_site.place(rec, spec, {item = item_of(s.name)}) ~= nil
  end
  local placed = build_site.place(rec, spec, {item = item_of(s.name), fast_replace = true})
  if placed and s.priority then placed.splitter_output_priority = s.priority end
  return placed ~= nil
end

-- Whether the ground is already as the step `s` leaves it (a step of a tap that broke off may never have been done).
local function done(surface, s)
  local there = surface.find_entity(s.name, s.position)
  if s.op == "remove" then return there == nil end
  return there ~= nil and there.direction == s.dir * 4
end

-- Takes back what b.undo holds, the last first, keeping what couldn't be. How many stay.
local function take_back(b, rec)
  local surface, left = rec.entity.surface, {}
  for i = #b.undo, 1, -1 do
    local s = b.undo[i]
    local now = s
    -- (Half done before, what it was to replace already mined: only the placing is left.)
    if s.op == "replace" and not surface.find_entity(s.old.name, s.old.position or s.position) then
      now = {op = "place", name = s.name, position = s.position, dir = s.dir}
    end
    if not block_parts.in_hole(b, s) and not done(surface, s) and not apply(rec, now) then table.insert(left, 1, s) end
  end
  b.undo = left[1] and left or nil
  return #left
end

local function stuck(n) return n .. " of the taps' steps couldn't be taken back: look at the lines at the taps" end

-- Nil when the engineer reaches all of `steps` from here. Else true with the walk there started, or false when that was tried
-- too often; and the middle of them.
local function approach(b, rec, steps)
  local e = rec.entity
  local far, x, y = 0, 0, 0
  for _, s in ipairs(steps) do
    far = math.max(far, util.distance(e.position, s.position))
    x, y = x + s.position.x, y + s.position.y
  end
  if far <= e.build_distance then return nil end
  local middle = {x = x / #steps, y = y / #steps}
  b.tries = b.tries + 1
  if b.tries > TRIES then return false, middle end
  start_job(b, rec, "walk", {x = middle.x, y = middle.y})
  return true, middle
end

-- All the taps, now. Nil, or why they aren't there (and the lines are as they were).
local function tap(b, rec, plan)
  b.undo = {}
  local why
  for _, s in ipairs(plan.steps) do
    b.undo[#b.undo + 1] = bus_taps.inverse(s)
    if not apply(rec, s) then
      why = "the " .. s.name .. " at " .. geometry.short_text(s.position) .. " couldn't be " .. s.op .. "d"
      table.remove(b.undo)
      break
    end
  end
  if not why then
    local surface = rec.entity.surface
    for _, s in ipairs(plan.steps) do
      if s.type == "input" then
        local under = surface.find_entity(s.name, s.position)
        if not (under and under.underground_belt_neighbour) then why = "a dive at " .. geometry.short_text(s.position) .. " didn't join" end
      end
    end
  end
  if why then
    local n = take_back(b, rec)
    if n > 0 then why = why .. "; " .. stuck(n) end
  end
  return why
end

function T.taps(b, rec)
  if ordered(rec) then return end
  local e = rec.entity
  local site = b.site
  -- (A tap that broke off left steps done: taken back before the lines are read.)
  if b.undo then
    local walking, middle = approach(b, rec, b.undo)
    if walking then return end
    if walking == false then return blocked(b, "the taps at " .. geometry.short_text(middle) .. " can't be reached: " .. stuck(#b.undo)) end
    local n = take_back(b, rec)
    if n > 0 then return blocked(b, "the block stands, the taps don't go in: " .. stuck(n)) end
  end
  if block_parts.awaiting(b) then return end
  -- (A branch already fed is left as it stands.)
  local lines, at, hand = {}, {}, {}
  for k, branch in ipairs(site.taps.branches) do
    local item = b.block.branches[k].item
    local by = fed(e.surface, b.bus, joins(b, b.block.branches[k].x), branch.dir, item)
    if not by then
      lines[#lines + 1], at[#at + 1] = site.lines[k], site.at[k]
    else
      hand[#hand + 1] = item
      -- (The measure looks there. Fed from elsewhere than a line: no splitter of ours or theirs to reckon with.)
      branch.at, branch.splitter, branch.y = {x = by.at.x, y = by.at.y}, by.x, by.y or branch.y
    end
  end
  if #hand > 0 and not b.hand_told then
    b.hand_told = true
    gui.note(rec.id, b.goal .. ": " .. table.concat(hand, " and ") .. " already run" .. (#hand == 1 and "s" or "") ..
      " into the block: I leave that as it is")
  end
  local plan = {steps = {}, items = {}}
  if #lines > 0 then
    -- Planned again against the ground as it is now.
    local why
    plan, why = bus_taps.plan(b.bus, {lines = lines, at = at, side = site.side == 1 and "right" or "left", depth = 1},
      bus_read.world(e.surface, e.force, b.bus))
    if not plan then return blocked(b, "the block stands, the taps don't go in: " .. why) end
  end
  if block_parts.taps_parts(b, rec, plan) then return end
  if #lines > 0 then
    -- (The items first: one waiting for them doesn't walk to and fro, using up its tries.)
    local walking, middle = approach(b, rec, plan.steps)
    if walking then return end
    if walking == false then return blocked(b, "the taps at " .. geometry.short_text(middle) .. " can't be reached" .. (b.job_error and (": " .. b.job_error) or "")) end
    local why = tap(b, rec, plan)
    if why then return blocked(b, "the block stands, the taps don't go in: " .. why) end
    block_parts.bind_taps(b, rec, plan.steps)
  end
  b.phase, b.waiting, b.finished = goal_of(b) and "measure" or "done", nil, game.tick
  doing(b, "measuring what it gives" .. (#lines == 0 and " (you connected it to the bus yourself)" or ""))
end

function T.cancel(b, rec)
  local undo = b.undo
  for _, g in ipairs(b.ghosts or {}) do
    if g.valid then g.destroy{raise_destroy = true} end
  end
  b.ghosts = nil
  -- (The building job, not the walk back to the taps.)
  if rec.job and rec.job.block == b.id and rec.job.kind == "ghosts" then jobs.cancel(rec) end
  if not undo then b.phase = "cancelled" return end
  if ordered(rec) then return end
  local walking = approach(b, rec, undo)
  if walking then return end
  if walking == false then b.phase, b.why = "cancelled", "the taps couldn't be reached to take them out" return end
  local n = take_back(b, rec)
  b.undo, b.phase = nil, "cancelled"
  if n > 0 then b.why = stuck(n) end
  gui.note(rec.id, b.goal .. ": the taps are out" .. (b.why and (", but " .. b.why) or ", the lines are whole again"))
end

return T
