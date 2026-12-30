-- A block's connection to its bus (block_build.lua calls it): the taps laid by the engineer, all in one tick where one spot
-- reaches them, else in groups that each leave every line whole; left as they are where somebody already laid them, and
-- taken out again when the goal is cancelled or the laying breaks off.
local words = require("scripts.words.init")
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
local S = 2 -- directions of the drawing, and the tile ahead in each
local AHEAD = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}}

-- Where the branch that comes down column `x` of the drawing joins the block's own belt (block_shape.lua: down from row 1,
-- along turns, then down again): the map point of that tile.
local function joins(b, x)
  local belts = {}
  for _, e in ipairs(b.block.entities) do
    if e.kind == "belt" then belts[e.x .. "," .. e.y] = e end
  end
  local i, j, turned = x, 1, false
  while belts[i .. "," .. j] do
    local e = belts[i .. "," .. j]
    if e.dir ~= S then turned = true
    elseif turned then return (block_site.place_of(b.site, e)) end
    i, j = i + AHEAD[e.dir][1], j + AHEAD[e.dir][2]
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
    local back = belts.behind(e)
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

-- Where the taps left in stand, by the line they cut: what is said when the engineer can't take them out.
local function left_at(b, list)
  local out = {}
  for n = 1, math.min(#list, 3) do
    local s, items = list[n], nil
    local _, y = bus_read.tile_of(b.bus, s.position)
    for _, l in ipairs(b.bus.lines) do
      if l.y == y then items = l.lanes.left or l.lanes.right end
    end
    out[n] = s.name .. (items and (" on the " .. items .. " line") or " of a branch") .. " at " .. geometry.short_text(s.position)
  end
  return table.concat(out, ", ") .. (#list > 3 and (" and " .. (#list - 3) .. " more") or "")
end


local function within(e, steps)
  for _, s in ipairs(steps) do
    if util.distance(e.position, s.position) > e.build_distance then return false end
  end
  return true
end

-- Nil when the engineer reaches all of `steps` from here. Else true with the walk there started, or false when no spot
-- reaches them all or the walk was tried too often; and the middle of them.
local function approach(b, rec, steps)
  local e = rec.entity
  if within(e, steps) then return nil end
  local middle = bus_taps.spot(steps, e.build_distance - bus_taps.SHORT) or bus_taps.spot(steps, e.build_distance)
  if not middle then return false, geometry.middle(steps) end
  b.tries = b.tries + 1
  if b.tries > TRIES then return false, middle end
  start_job(b, rec, "walk", {x = middle.x, y = middle.y})
  return true, middle
end

-- The item the pack lacks for `steps`, or nil.
local function short(rec, steps)
  local need = {}
  for _, s in ipairs(steps) do
    if s.op ~= "remove" then
      local item = item_of(s.name)
      need[item] = (need[item] or 0) + 1
      if rec.entity.get_item_count(item) < need[item] then return item end
    end
  end
end

-- One tick's steps taken back (a whole dive, say); what can't be goes to b.stays. Nothing of it is touched without the
-- parts for all of it: a splitter mined with no belt to put there, or a dive's ends with none for between, cuts the line.
local function unit_back(b, rec, unit)
  local surface, todo = rec.entity.surface, {}
  for _, s in ipairs(unit) do
    if not block_parts.in_hole(b, s) and not done(surface, s) then todo[#todo + 1] = s end
  end
  if short(rec, todo) then
    for i = #todo, 1, -1 do table.insert(b.stays, 1, todo[i]) end
    return
  end
  for _, s in ipairs(todo) do
    local now = s
    -- (Half done before, what it was to replace already mined: only the placing is left.)
    if s.op == "replace" and not surface.find_entity(s.old.name, s.old.position or s.position) then
      now = {op = "place", name = s.name, position = s.position, dir = s.dir}
    end
    if not apply(rec, now) then table.insert(b.stays, 1, s) end
  end
end

local function stuck(b, rec, list)
  local lacks = short(rec, list)
  return #list .. " of the taps' steps couldn't be taken back: " .. left_at(b, list) ..
    (lacks and (". I have no " .. lacks .. " for it (nothing is cut meanwhile): bring some and resume") or "")
end

-- Takes back what b.undo holds, the last first, a group within reach at a time. Nil while there is more to do; then what
-- stays in: {} when the lines are as they were.
local function take_back(b, rec)
  b.stays = b.stays or {}
  if b.undo and b.undo[1] then
    local group = bus_taps.back(b.undo, rec.entity.build_distance)
    local walking = group and approach(b, rec, group)
    if walking then return end
    if walking == false or not group then
      -- (Kept: resumed, or walked to by somebody, it goes on.)
      -- (All of them: what couldn't go back earlier is still in too.)
      local all = {}
      for _, list in ipairs({b.stays, b.undo}) do
        for _, s in ipairs(list) do all[#all + 1] = s end
      end
      return all, true
    end
    local n = 1
    while group[n] do
      local unit = {}
      while group[n] and (not unit[1] or group[n].step == unit[1].step) do unit[#unit + 1], n = group[n], n + 1 end
      unit_back(b, rec, unit)
      for _ = 1, #unit do table.remove(b.undo) end
    end
    b.tries = 0
    if b.undo[1] then return end
  end
  local stays = b.stays
  b.undo, b.stays = stays[1] and stays or nil, nil
  return stays
end

-- Whether the ground takes the step `s` as it stands. `freed`: tiles an earlier step empties.
local function fits(rec, s, freed)
  local surface = rec.entity.surface
  if s.op == "place" then
    return freed[s.position.x .. "," .. s.position.y] or util.can_build(surface, rec.entity.force, s.name, s.position, s.dir)
  end
  local there = s.op == "remove" and surface.find_entity(s.name, s.position)
    or s.op == "replace" and surface.find_entity(s.old.name, s.old.position or s.position)
  return there and there.direction == (s.op == "remove" and s or s.old).dir * 4
end

-- The first of `steps` the ground no longer takes, or nil.
local function unfit(rec, steps)
  local freed = {}
  for _, s in ipairs(steps) do
    if s.op == "remove" then freed[s.position.x .. "," .. s.position.y] = true end
  end
  for _, s in ipairs(steps) do
    if not fits(rec, s, freed) then return "something changed at " .. geometry.short_text(s.position) .. " (the " .. s.name .. " doesn't go in)" end
  end
end

-- One group of steps, in this tick. Nil, or why not.
local function lay(b, rec, group)
  b.undo = b.undo or {}
  for _, s in ipairs(group) do
    b.undo[#b.undo + 1] = bus_taps.inverse(s)
    if not apply(rec, s) then
      table.remove(b.undo)
      return "the " .. s.name .. " at " .. geometry.short_text(s.position) .. " couldn't be " .. s.op .. "d"
    end
  end
end

-- Every dive of `steps` joined, or why not.
local function joined(surface, steps)
  for _, s in ipairs(steps) do
    if s.type == "input" then
      local under = surface.find_entity(s.name, s.position)
      if not (under and under.underground_belt_neighbour) then return "a dive at " .. geometry.short_text(s.position) .. " didn't join" end
    end
  end
end

-- The next group of b.laying, walked to and laid. True once the whole plan is in; else nil (more to do, or it broke off
-- and b.laying is gone: what is in gets taken back).
local function go_on(b, rec)
  local laying = b.laying
  local group = laying.groups[laying.k]
  -- (With some of it in, a walk that was stopped or failed doesn't get another: the lines go back first.)
  local last = rec.last_end
  if laying.k > 1 and laying.walked and last and last.block == b.id and last.tick >= laying.walked
      and (last.cut or not last.ok) and not within(rec.entity, group) then
    b.laying, b.tries = nil, 0
    -- (A way that is closed would have them laid and taken out for ever: counted, and then said. A Stop or a death isn't.)
    if not last.cut then
      b.rounds = (b.rounds or 0) + 1
      if b.rounds >= TRIES then
        local spot = bus_taps.spot(group, rec.entity.build_distance) or geometry.middle(group)
        b.broken = "I couldn't get to " .. geometry.short_text(spot) .. " to lay the rest of them, " .. b.rounds .. " times over" ..
          (last.why and (": " .. last.why) or "")
        return
      end
    end
    gui.note(rec.id, b.goal .. ": stopped on the way between the taps: taking out what is in first")
    return
  end
  local walking, middle = approach(b, rec, group)
  if walking ~= nil then
    if walking == false then
      b.laying = nil
      local far = not bus_taps.spot(group, rec.entity.build_distance)
      blocked(b, "the taps at " .. geometry.short_text(middle) .. " can't be reached" ..
        (b.job_error and (": " .. b.job_error) or ""), far and "TAPS_OUT_OF_REACH" or nil)
    end
    laying.walked = laying.walked or game.tick
    return
  end
  -- (Before the first: every tile of all of them; before each following one, its own again.)
  local lacks = short(rec, group)
  local why = unfit(rec, laying.k == 1 and laying.plan.steps or group) or lacks and ("I have no " .. lacks .. " left for it") or lay(b, rec, group)
  laying.k, laying.walked, b.tries = laying.k + 1, nil, 0
  if not why and laying.groups[laying.k] then return end
  why = why or joined(rec.entity.surface, laying.plan.steps)
  b.laying = nil
  if why then b.broken = why return end
  return true
end

-- Takes back what is in, and says why the taps broke off if they did. True when the lines are as they were and the taps
-- may be laid again.
local function unlay(b, rec)
  local stays, unreached = take_back(b, rec)
  if not stays then return end
  local broke = b.broken and ("the block stands, the taps don't go in: " .. b.broken) or nil
  b.broken = nil
  if unreached then return blocked(b, (broke and (broke .. "; ") or "") .. "the taps can't be reached to take them out: " .. left_at(b, stays)) end
  if stays[1] then return blocked(b, (broke or "the block stands, the taps don't go in") .. "; " .. stuck(b, rec, stays)) end
  if broke then return blocked(b, broke) end
  return true
end

-- The taps are in (or were there already): what of them is the block's to keep, and on to the measure.
local function laid(b, rec, plan, lines)
  if plan then block_parts.bind_taps(b, rec, plan.steps) end
  b.rounds = nil
  b.phase, b.waiting, b.finished = goal_of(b) and "measure" or "done", nil, game.tick
  doing(b, "measuring what it gives" .. (lines == 0 and " (you connected it to the bus yourself)" or ""))
end

-- What is left of b.laying, from here. A tap that breaks off is taken back at once.
local function lay_on(b, rec)
  local plan = b.laying.plan
  if go_on(b, rec) then return laid(b, rec, plan) end
  if b.broken then unlay(b, rec) end
end

function T.taps(b, rec)
  -- (Not run for a while, paused, dead or on another surface: what is in goes back first. A save and load leaves no gap.)
  if b.laying then
    if game.tick - b.laying.tick > 1 then b.laying, b.tries = nil, 0 else b.laying.tick = game.tick end
  end
  if ordered(rec) then return end
  local e = rec.entity
  local site = b.site
  if b.laying then return lay_on(b, rec) end
  -- (A tap that broke off left steps done: taken back before the lines are read.)
  if b.undo and not unlay(b, rec) then return end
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
    if not plan then return blocked(b, "the block stands, the taps don't go in: " .. words.say(why)) end
  end
  if block_parts.taps_parts(b, rec, plan) then return end
  if #lines == 0 then return laid(b, rec, nil, 0) end
  -- (The items first: one waiting for them doesn't walk to and fro, using up its tries.)
  local groups = bus_taps.groups(plan.steps, e.build_distance)
  if not groups then return blocked(b, "the taps can't be reached from where they would have to be laid", "TAPS_OUT_OF_REACH") end
  b.laying = {plan = plan, groups = groups, k = 1, tick = game.tick}
  return lay_on(b, rec)
end

function T.cancel(b, rec)
  b.laying, b.broken = nil, nil
  -- (The building job, not the walk back to the taps.)
  jobs.drop_where(rec, function(job) return job.block == b.id and job.kind == "ghosts" end)
  if not b.undo then b.phase = "cancelled" return end
  if ordered(rec) then return end
  local stays, unreached = take_back(b, rec)
  if not stays then return end
  b.undo, b.stays, b.phase = nil, nil, "cancelled"
  if unreached then b.why = "the taps couldn't be reached to take them out: " .. left_at(b, stays)
  elseif stays[1] then b.why = stuck(b, rec, stays) end
  gui.note(rec.id, b.goal .. (b.why and (": " .. b.why) or ": the taps are out, the lines are whole again"))
end

return T
