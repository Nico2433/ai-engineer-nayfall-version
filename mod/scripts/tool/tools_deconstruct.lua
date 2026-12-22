-- Part of tools: `deconstruct` (mark things for the force's construction robots to take down, or cancel those marks; `clear` takes down by
-- hand what is marked, a job: job/kind_deconstruct.lua, unless robots cover it all). Mark and cancel are instant: they only mark;
-- the robots do the work. The engineer's force's own buildings, and trees and rocks only when asked for.
local common = require("scripts.tool.tools_common")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local marks = require("scripts.crew.marks")
local jobs = require("scripts.job.jobs")
local tools, number_arg = common.tools, common.number_arg

local MAX_SIDE = 200 -- tiles: the widest area one call marks
local DEFAULT_RADIUS = 16

-- The area asked for ({{x1,y1},{x2,y2}}): `area`, or x, y (else the asker's ping on this surface, else where the engineer stands) and radius.
local function area_of(rec, args)
  local e = rec.entity
  local a = args.area
  if a ~= nil then
    if type(a) ~= "table" then util.fail("area must be {x1, y1, x2, y2}") end
    local x1, y1, x2, y2 = number_arg(a, "x1"), number_arg(a, "y1"), number_arg(a, "x2"), number_arg(a, "y2")
    return {{math.min(x1, x2), math.min(y1, y2)}, {math.max(x1, x2), math.max(y1, y2)}}
  end
  local x, y, used
  if args.x ~= nil or args.y ~= nil then
    x, y = number_arg(args, "x"), number_arg(args, "y")
  else
    for _, p in ipairs(marks.current(rec.id)) do
      if p.surface == e.surface.name then x, y, used = p.x, p.y, "your owner's ping" break end
    end
    if not x then x, y, used = e.position.x, e.position.y, "where you stand" end
  end
  local r = args.radius ~= nil and number_arg(args, "radius") or DEFAULT_RADIUS
  if r <= 0 then util.fail("radius must be above 0") end
  return {{x - r, y - r}, {x + r, y + r}}, used
end

tools.deconstruct = function(rec, args)
  local action = args.action or "mark"
  if action ~= "mark" and action ~= "cancel" and action ~= "clear" then util.fail("action must be mark, cancel or clear") end
  local who, state = util.asking(rec)
  if state == "lapsed" then util.fail("Whoever asked is no longer here or allowed to use me: nothing marked") end
  local player = who and game.get_player(who.index) or nil -- (a test player has no LuaPlayer)
  local area, used = area_of(rec, args)
  if area[2][1] - area[1][1] > MAX_SIDE or area[2][2] - area[1][2] > MAX_SIDE then
    util.fail("The area is wider than " .. MAX_SIDE .. " tiles: mark it in parts")
  end
  local e = rec.entity
  if action == "clear" then
    if rec.starter or rec.held_order then util.fail("You're still working on an order: wait, or call stop first") end
    local found, n = jobs.marked_in(rec, area)
    if n == 0 then return {started = false, marked = 0, at = used, note = "Nothing is marked for deconstruction there (action mark marks things)"} end
    -- Robots first (jobs.robots_cover): all under the force's construction robots are left to them, unless by_hand.
    if not args.by_hand and jobs.robots_cover(rec, found) then
      return {started = false, marked = n, at = used,
        note = "All " .. n .. " marked things are under construction robots (the force's or the personal roboport's): they take them down, the engineer doesn't walk. by_hand true does it by hand."}
    end
    local started = jobs.start(rec, "unmark", {area = area})
    started.at = used
    return started
  end
  local force, surface = e.force, e.surface
  local want_name, want_type = type(args.name) == "string" and args.name or nil, type(args.type) == "string" and args.type or nil
  local counts, total, already = {}, 0, 0
  for _, t in ipairs(surface.find_entities_filtered{area = area, force = {force, "neutral"}, name = want_name, type = want_type}) do
    local kind = t.type
    local tree, rock = kind == "tree", kind == "simple-entity" and t.prototype.count_as_rock_for_filtered_deconstruction
    local nature = tree or rock
    -- (Never the engineer, any character, ghosts or other forces': trees and rocks, the one neutral thing, only when asked for.)
    local ok = t ~= e and kind ~= "character" and kind ~= "entity-ghost" and kind ~= "tile-ghost" and kind ~= "resource" and kind ~= "cliff"
    if ok and nature then
      ok = t.force.name == "neutral" and (want_name ~= nil or want_type ~= nil or (tree and args.trees == true) or (rock and args.rocks == true))
    elseif ok then
      ok = t.force == force and t.minable
    end
    if ok then
      if action == "mark" then
        if t.to_be_deconstructed() then
          already = already + 1
        elseif t.order_deconstruction(force, player) then
          counts[t.name] = (counts[t.name] or 0) + 1
          total = total + 1
        end
      elseif t.to_be_deconstructed() then
        t.cancel_deconstruction(force, player)
        counts[t.name] = (counts[t.name] or 0) + 1
        total = total + 1
      end
    end
  end
  local list = {}
  for _, name in ipairs(sorted.keys(counts)) do list[#list + 1] = {name = name, count = counts[name]} end
  return {action = action, total = total, by_name = list, already_marked = already > 0 and already or nil, at = used,
    note = action == "mark" and total > 0 and "marked for the construction robots: they do the work, not me" or nil,
    hint = total == 0 and "nothing matched: trees and rocks only with trees true / rocks true (or their name or type)" or nil}
end
