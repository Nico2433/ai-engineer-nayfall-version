-- A goal's drills with no ore left under them: THE one rule for outposts and drill-fed lines. Only the game's own
-- "no minable resources" counts: a drill mining another ore, one on an infinite patch at its minimum and one paused or
-- unpowered are none of them mined out. (The ore lines' drills aren't a goal's: autopilot_ore_growth replaces them.)

local status = require("scripts.core.status")
local util = require("scripts.core.util")
local words = require("scripts.words.init")

local M = {}

local SHARE = 0.8 -- of its drills (or its rate) a goal being verified needs to pass

-- The spots of `goal`'s own drills, each with the ore it was put on.
local function spots(goal)
  local O, out = goal.outpost, {}
  local function add(list, ore, key)
    for _, p in ipairs(list or {}) do out[#out + 1] = {at = key and p[key] or p, ore = ore} end
  end
  if O then add(O.places and O.drills, O.resource) end
  local b, L = goal.block, goal.line
  if b and L then
    add(b.direct and b.direct.units, L.resource, "drill")
    add(b.belt and b.belt.drills, L.resource)
    add(b.belt and b.belt.feeder and b.belt.feeder.drills, L.fuel_resource, "position")
  end
  return out
end

-- How many of the goal's drills are mined out, of how many it has, and in words what and where (nil when none).
function M.look(surface, goal)
  local all = spots(goal)
  local dry, first = 0, nil
  for _, s in ipairs(all) do
    local d = util.standing_type(surface, nil, "mining-drill", s.at, 0.5)
    if d and status.kind(d.status) == "mined_out" then
      dry, first = dry + 1, first or s
    end
  end
  if dry == 0 then return 0, #all end
  return dry, #all, "the " .. first.ore .. " under " .. (dry == #all and ("all " .. dry) or (dry .. " of " .. #all)) ..
    " drills at (" .. math.floor(first.at.x) .. "," .. math.floor(first.at.y) .. ") is used up; ask for it again and I look for another patch"
end

-- Items a minute a line's drills that still have ore give; nil with none mined out, or no line.
function M.line_left(surface, goal)
  local L = goal.line
  if not (L and surface) then return nil end
  local dry, total = M.look(surface, goal)
  if dry == 0 then return nil end
  return L.unit_rate * L.units * (total - dry) / total
end

-- What asking again for the standing `goal` does about its ore. True: all its drills are dry, so it is let go and
-- planned anew. A text: a player asked (`asked`) and the drills with ore can't give what was asked (`want`, items a
-- minute; an outpost knows its own), so another is planned and this one stays; the text says what it still gives.
-- Nil: it stands. The engineer's own needs never plan a second one while any drill has ore.
function M.again(goal, asked, want)
  local surface = game.surfaces[goal.surface]
  if not surface then return nil end
  local dry, total = M.look(surface, goal)
  if dry == 0 then return nil end
  if dry == total then return true end
  if not asked then return nil end
  local O = goal.outpost
  local gives -- items a second
  if O then
    gives = O.expect_s * (total - dry) / total
    if O.rate_s and gives >= O.rate_s then return nil end
  else
    gives = M.line_left(surface, goal) / 60
    if gives * 60 >= want then return nil end
  end
  return "goal " .. goal.id .. " still gives about " .. string.format("%.2f", gives) .. " " .. goal.item ..
    "/s from the drills that have ore, and stays"
end

-- What the goal's evaluation does about it (`goals`: production/goals.lua; `placed`: all of it is built): its owner told
-- once, no rate from before left standing, a goal being verified blocked when what is left can't pass. Returns the text
-- (nil: nothing is mined out) and whether it blocked the goal.
function M.report(goals, rec, goal, placed)
  local dry, total, text = M.look(game.surfaces[goal.surface] or rec.entity.surface, goal)
  if dry == 0 then
    goals.over(goal, "MINED_OUT")
    if goal.ran_reason then goal.reason, goal.ran_reason = goal.ran_reason, nil end
    goal.operating = nil
    return nil
  end
  local verify = goal.tasks[#goal.tasks]
  local slow = goal.line and verify.measured and verify.measured < SHARE * goal.rate
  local cant = dry == total or (placed and (slow or (goal.outpost and (total - dry) / total < SHARE)))
  local first = goals.once(goal, "MINED_OUT")
  goal.operating = "MINED_OUT"
  verify.measured = nil
  if first then
    goal.samples = {}
    if goal.outpost then goal.outpost.measured, goal.outpost.measured_before = nil, nil end
  end
  if goal.status == "ACTIVE" and cant then
    goals.block(rec, goal, "MINED_OUT", text)
    return text, true
  end
  if goal.status == "COMPLETE" or goal.paused_from == "COMPLETE" then
    goal.ran_reason = goal.ran_reason or goal.reason
    goal.reason = words.say({code = "mined_out_reason", text = text})
  end
  if first then goals.news(rec.id, goal, "MINED_OUT: " .. text) end
  return text
end

local LOOKED = {ACTIVE = true, COMPLETE = true, PAUSED = true, PAUSED_BY_OWNER = true}

-- The slow look at every goal with drills of its own, whatever its engineer is at: paused (drills go on mining) or away
-- on another surface, nothing else looks. And keep-busy's own line with all its drills dry is let go and planned anew
-- (once: the new one has no drills yet), when its engineer is where it stood.
function M.tick(goals)
  util.each_engineer("the mined-out look", function(rec, id)
    local here = rec.entity and rec.entity.valid and rec.entity.surface.name
    for _, goal in ipairs(here and goals.list(id) or {}) do
      if LOOKED[goal.status] and (goal.outpost or (goal.line and goal.block)) then
        M.report(goals, rec, goal, (goal.outpost or goal.block).placed)
      end
      if goal.line and goal.origin == "AUTONOMOUS" and goal.operating == "MINED_OUT" and here == goal.surface
          and (goal.status == "COMPLETE" or goal.status == "BLOCKED") and (storage.keep_busy or {})[id] and M.again(goal) == true
          and goals.planned(rec, goal.item, goal.rate) then
        goals.cancel(id, goal)
        local ok, new = pcall(goals.add, rec, goal.item, goal.rate, "AUTONOMOUS")
        if ok then new.key = goal.key else util.unexpected("goal " .. goal.item, new) end
      end
    end
  end)
end

return M
