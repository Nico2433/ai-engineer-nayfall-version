-- Defense and vehicle tools: defense, fortify, drive, clear, recover_corpse.
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local route = require("scripts.crew.vehicle_route")
local copies = require("scripts.core.copy")
local jobs = require("scripts.job.jobs")
local defense = require("scripts.combat.defense")
local clear = require("scripts.combat.clear")
local vehicle = require("scripts.combat.vehicle")
local memory = require("scripts.crew.memory")
local marks = require("scripts.crew.marks")
local deaths = require("scripts.crew.deaths")
local how_near = require("scripts.knowledge.calm")
local look = require("scripts.job.look")
require("scripts.combat.door") -- (the job an order waits in)
local common = require("scripts.tool.tools_common")
local tools = common.tools
local number_arg = common.number_arg
-- The drive tool's own door: what it was asked, as the drive job.
local function drive(rec, args)
  if args.leave and args.x == nil and args.y == nil then return vehicle.leave_now(rec) end
  if vehicle.is_group(args) and (args.x == nil or args.y == nil) then util.fail("Several together need x and y (or here true): where they should go") end
  if args.remote and (args.x == nil or args.y == nil) then util.fail("remote needs x and y (or here true: to where I stand): where the vehicle should go to") end
  -- A vehicle named and no place: get in.
  if args.x == nil and args.y == nil and not args.leave then
    local copy = copies.shallow(args)
    copy.enter = true
    return jobs.start(rec, "drive", copy)
  end
  if type(args.x) ~= "number" or type(args.y) ~= "number" then util.fail("x and y must be numbers: where to drive (or leave true alone to get out)") end
  return jobs.start(rec, "drive", args)
end
-- Defense and vehicles (defense.lua, vehicle.lua).
tools.defense = function(rec, args) return defense.run(rec, args) end
-- (A small model took the chest its owner pointed at for the things as the place to hold: told once per request, then done as called.)
tools.fortify = function(rec, args)
  local asked = (storage.msg_tick or {})[rec.id]
  local other = type(args.x) == "number" and type(args.y) == "number" and rec.place_told ~= asked and marks.other_point(rec, args)
  if other then
    rec.place_told = asked
    util.fail(string.format("Not started: %s is where your owner's chests are (I take what I need from them by myself), and they pointed at %s too. " ..
      "If that is the place, call fortify with x %g y %g; call again as you did only if they want the chests fortified", geometry.short_text(args), geometry.short_text(other), other.x, other.y))
  end
  return defense.fortify_tool(rec, args)
end
-- `vehicle` may be the name the owner calls one it remembers (memory.lua): the drive job takes that very one by its id.
tools.drive = function(rec, args)
  -- `here`: bring it to me (a point 4 tiles off, so it doesn't stand on the engineer).
  if args.here and args.x == nil and args.y == nil then
    local p = rec.entity.position
    args = copies.shallow(args)
    args.x, args.y = p.x + 4, p.y
  end
  local going = args.x ~= nil or args.y ~= nil
  if args.vehicles or args.selected or args.all then return drive(rec, args) end
  -- (Without a name it's the job's choice: the seat it's in, else the nearest.)
  local known = args.vehicle and memory.vehicle(rec, args.vehicle)
  if not known or (not going and args.leave) then return drive(rec, args) end
  -- (No place: get into it, walking there first when it stands away.)
  if going then number_arg(args, "x"); number_arg(args, "y") end
  local v, e = known.entity, rec.entity
  if v.surface ~= e.surface then util.fail("Your " .. known.entity_name .. " is on " .. v.surface.name .. "; you're on " .. e.surface.name) end
  local busy = route.seated(rec, v)
  if busy then util.fail(busy) end
  local copy = copies.shallow(args)
  copy.vehicle, copy.remembered = known.entity_name, known.id
  -- A vehicle nobody is in whose prototype allows remote driving goes there by itself (no driver needed: what a player's remote does,
  -- no item needed), as a job that ends when it arrives or fails truthfully; unless the engineer rides it (leave false) or remote is false.
  if going and vehicle.by_remote(rec, v, args) then
    copy.remote = true
  elseif e.vehicle and e.vehicle ~= v then
    vehicle.leave_now(rec)
  end
  return drive(rec, copy)
end
-- It judges the fight by what is at hand, so it waits until that can be counted. (With enemies on it, or an order waiting, it goes with
-- the pack.)
tools.clear = function(rec, args)
  local may_fetch = not (rec.starter or rec.held_order or defense.kit.chased(rec))
  return may_fetch and look.wait(rec, "clear", args, "look", "looking over the base for what clearing takes",
    "Then I judge the fight and go; job_done says what was cleared, job_failed what is missing.") or clear.tool(rec, args)
end

tools.recover_corpse = function(rec, args)
  if args.forget then
    -- Only the automatic trip is dropped (until the next death); its corpses stay known, and an explicit recover_corpse still finds every one.
    local n = #deaths.corpses(rec)
    local had = n > 0 and not rec.corpse_forgotten
    rec.corpse_forgotten = true
    return {forgotten = had, corpses_left = n,
      note = n > 0 and ("it won't go back by itself, but " .. n .. " of its own corpse" .. (n > 1 and "s" or "") .. " still stand: recover_corpse takes them") or nil}
  end
  -- (A way that isn't safe: it arms first, and the trip waits for that.)
  local e = rec.entity
  local c = deaths.ranked(deaths.corpses(rec), e.surface, e.position)[1]
  if type(args.x) == "number" and type(args.y) == "number" then c = deaths.at(rec, {x = args.x, y = args.y}, 6, e.surface) end
  if c and c.entity.surface == e.surface and how_near.way(e, c.entity.position, {back = true}) ~= "safe" then
    -- (From its chests too: after a death the pack is empty.)
    defense.arm_up(rec, {quiet = true, x = c.position.x, y = c.position.y})
  end
  return jobs.start_after(rec, "recover", {x = args.x, y = args.y})
end
