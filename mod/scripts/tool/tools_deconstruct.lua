-- Part of tools: `deconstruct` (mark things for the force's construction robots to take down, or cancel those marks; `clear` takes down by
-- hand what is marked, a job: job/kind_deconstruct.lua, unless robots cover it all). Mark and cancel are instant: they only mark;
-- the robots do the work. The engineer's force's own buildings, and trees and rocks only when asked for. A chest `pick_up` would refuse is not
-- marked either (kind_pickup.kept_chests), unless it is named or `force` says so.
local arms = require("scripts.knowledge.arms")
local turret_posts = require("scripts.knowledge.turret_posts")
local places = require("scripts.knowledge.guard_places")
local parts = require("scripts.knowledge.parts")
local containers = require("scripts.core.containers")
local common = require("scripts.tool.tools_common")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local marks = require("scripts.crew.marks")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local memory = require("scripts.crew.memory")
local kept_chests = require("scripts.job.kind_pickup").kept_chests
local tools, number_arg = common.tools, common.number_arg

local MAX_SIDE = 200 -- tiles: the widest area one call marks
local DEFAULT_RADIUS = 16
local LEFT_LISTED = 10 -- how many of the chests left standing are listed (all are counted)

-- The area asked for ({{x1,y1},{x2,y2}}): `area`, or x, y (else the asker's ping on this surface, else where the engineer stands) and radius.
local function area_of(rec, args)
  local e = rec.entity
  local a = args.area
  if a ~= nil then
    local x1, y1, x2, y2 = a.x1, a.y1, a.x2, a.y2
    return {{math.min(x1, x2), math.min(y1, y2)}, {math.max(x1, x2), math.max(y1, y2)}}
  end
  local x, y, used
  if args.x ~= nil or args.y ~= nil then
    x, y = number_arg(args, "x"), number_arg(args, "y")
  else
    local spots, older = marks.pointed(rec)
    -- (Taking things down isn't undone: an earlier ping is said, not acted on, and not swapped for where it stands.)
    if older then
      util.fail("No ping with this request, only " .. marks.older_text(spots[1]) .. ". Pass its x, y if that is meant, or " ..
        geometry.short_text(e.position) .. " for where I stand. Nothing marked")
    end
    if spots[1] then x, y, used = spots[1].x, spots[1].y, "the ping of who asked" end
    if not x then x, y, used = e.position.x, e.position.y, "where you stand" end
  end
  local r = args.radius or DEFAULT_RADIUS
  return {{x - r, y - r}, {x + r, y + r}}, used
end

tools.deconstruct = function(rec, args)
  local action = args.action or "mark"
  local who, state = util.asking(rec)
  if state == "lapsed" then util.fail("Whoever asked is no longer here or allowed to use me: nothing marked") end
  local player = who and game.get_player(who.index) or nil -- (a test player has no LuaPlayer)
  local area, used = area_of(rec, args)
  if area[2][1] - area[1][1] > MAX_SIDE or area[2][2] - area[1][2] > MAX_SIDE then
    util.fail("The area is wider than " .. MAX_SIDE .. " tiles: mark it in parts")
  end
  local e = rec.entity
  -- The owner hears what a guest had marked or taken down: it isn't undone.
  local guest = state == "guest" and who.name or nil
  local middle = geometry.short_text({x = math.floor((area[1][1] + area[2][1]) / 2), y = math.floor((area[1][2] + area[2][2]) / 2)})
  local function count(n, word) return n .. " " .. word .. (n == 1 and "" or "s") end
  local want_name, want_type = type(args.name) == "string" and args.name or nil, type(args.type) == "string" and args.type or nil
  -- (The engine raises on a name it has no prototype for.)
  if want_name and not prototypes.entity[want_name] then util.fail("No entity called " .. want_name .. "." .. util.did_you_mean(want_name)) end
  local filter = {name = want_name, type = want_type, trees = args.trees, rocks = args.rocks}
  if action == "clear" then
    if rec.starter or rec.held_order then util.fail("You're still working on an order: wait, or call stop first") end
    local found, n = jobs.marked_in(rec, area, filter)
    if n == 0 then return {started = false, marked = 0, at = used, note = (next(filter) and "Nothing marked for deconstruction there matches" or "Nothing is marked for deconstruction there") .. " (action mark marks things)"} end
    -- Robots first (jobs.robots_cover): all under the force's construction robots are left to them, unless by_hand.
    if not args.by_hand and jobs.robots_cover(rec, found) then
      return {started = false, marked = n, at = used,
        note = "All " .. n .. " marked things are under construction robots (the force's or the personal roboport's): they take them down, the engineer doesn't walk. by_hand true does it by hand."}
    end
    local started = jobs.start(rec, "unmark", {area = area, filter = filter})
    memory.told(rec, guest, "had me take down " .. count(n, "marked thing") .. " round " .. middle)
    started.at = used
    return started
  end
  local force, surface = e.force, e.surface
  local counts, total, already, turrets = {}, 0, 0, {}
  local kept = action == "mark" and not args.force and not want_name and kept_chests(rec)
  local left, left_total = {}, 0
  -- (Neutral things - every ore tile and tree of the area - are looked at only when something of theirs is asked for.)
  local neutral = (want_name or want_type or args.trees == true or args.rocks == true) and "neutral" or nil
  for _, t in ipairs(surface.find_entities_filtered{area = area, force = {force, neutral}, name = want_name, type = want_type}) do
    local kind = t.type
    local tree, rock = kind == "tree", kind == "simple-entity" and t.prototype.count_as_rock_for_filtered_deconstruction
    local nature = tree or rock
    -- (Never the engineer, any character, ghosts or other forces': trees and rocks, the one neutral thing, only when asked for.)
    local ok = t ~= e and kind ~= "character" and kind ~= "entity-ghost" and kind ~= "tile-ghost" and kind ~= "resource" and kind ~= "cliff"
    if ok and nature then
      ok = t.force.name == "neutral" and jobs.deconstruct_wanted(filter, t)
    elseif ok then
      ok = t.force == force and t.minable and not containers.stays(t)
    end
    if ok then
      if action == "mark" then
        local why = kept and containers.is_chest(kind) and not t.to_be_deconstructed() and kept(t)
        if t.to_be_deconstructed() then
          already = already + 1
        elseif why then
          left_total = left_total + 1
          if #left < LEFT_LISTED then left[#left + 1] = {name = t.name, position = util.pos(t.position), why = why} end
        elseif t.order_deconstruction(force, player) then
          parts.ordered(t)
          if arms.DEFENDER_SET[kind] then turrets[#turrets + 1] = t; places.taken(t, true) end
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
  if action == "mark" and total > 0 then
    memory.told(rec, guest, "had me mark " .. count(total, "thing") .. " for deconstruction round " .. middle ..
      (left_total > 0 and (" (" .. count(left_total, "chest") .. " left standing)") or ""))
  end
  return {action = action, total = total, by_name = list, left_bare = turret_posts.left_bare(turrets), already_marked = already > 0 and already or nil, at = used,
    left_standing = left_total > 0 and left_total or nil, left_out = left_total > 0 and left or nil,
    note = left_total > 0 and "the chests left out aren't yours to take down unasked: force true (or name them) marks them too"
      or action == "mark" and total > 0 and "marked for the construction robots: they do the work, not me" or nil,
    hint = total == 0 and left_total == 0 and "nothing matched: trees and rocks only with trees true / rocks true (or their name or type)" or nil}
end
