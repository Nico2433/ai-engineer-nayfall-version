-- Defense and vehicle tools: defense, fortify, drive (wraps the drive job's start), clear, recover_corpse.
local geometry = require("scripts.core.geometry")
local util = require("scripts.core.util")
local route = require("scripts.combat.vehicle_route")
local copies = require("scripts.core.copy")
local jobs = require("scripts.job.jobs")
local defense = require("scripts.combat.defense")
local clear = require("scripts.combat.clear")
local vehicle = require("scripts.combat.vehicle")
local memory = require("scripts.crew.memory")
local marks = require("scripts.crew.marks")
local deaths = require("scripts.crew.deaths")
local common = require("scripts.tool.tools_common")
local tools = common.tools
local number_arg = common.number_arg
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
-- A remembered vehicle (memory.lua) for the drive: `vehicle` may be the name the owner calls it. The job is
-- vehicle.lua's; its start is wrapped to take that very one, and to remember the one driven.
local drive_start = jobs.kinds.drive.start
jobs.kinds.drive.start = function(rec, args)
  local job = drive_start(rec, args)
  local known = args.remembered and memory.vehicle_by_id(rec, args.remembered)
  if known and not job.remote then
    job.vehicle = known.entity
    job.stage = rec.entity.vehicle == known.entity and "drive" or "approach"
    job.describe = "driving the " .. known.entity_name .. " to " .. geometry.short_text(args)
  end
  if job.vehicle then memory.drove(rec, job.vehicle) end
  return job
end

tools.drive = function(rec, args)
  -- `here`: bring it to me (a point 4 tiles off, so it doesn't stand on the engineer).
  if args.here and args.x == nil and args.y == nil then
    local p = rec.entity.position
    args = copies.shallow(args)
    args.x, args.y = p.x + 4, p.y
  end
  local going = args.x ~= nil or args.y ~= nil
  if args.vehicles or args.selected or args.all then return vehicle.drive(rec, args) end
  -- (Without a name it's vehicle.lua's choice, as before: the seat it's in, else the nearest. A name alone: get in.)
  local known = args.vehicle and (going or true) and memory.vehicle(rec, args.vehicle)
  if not known or (not going and args.leave) then return vehicle.drive(rec, args) end
  if not going then
    -- A vehicle of the owner's named and no place: get into it (walking there first when it stands away).
    local copy = copies.shallow(args)
    copy.vehicle, copy.remembered = known.entity_name, known.id
    return vehicle.drive(rec, copy)
  end
  number_arg(args, "x"); number_arg(args, "y")
  local v, e = known.entity, rec.entity
  if v.surface ~= e.surface then util.fail("Your " .. known.entity_name .. " is on " .. v.surface.name .. "; you're on " .. e.surface.name) end
  local busy = route.seated(rec, v)
  if busy then util.fail(busy) end
  -- A vehicle nobody is in whose prototype allows remote driving goes there by itself (no driver needed: what a player's remote does,
  -- no item needed), as a job that ends when it arrives or fails truthfully; unless the engineer rides it (leave false) or remote is false.
  if vehicle.by_remote(rec, v, args) then
    local copy = copies.shallow(args)
    copy.vehicle, copy.remembered, copy.remote = known.entity_name, known.id, true
    return vehicle.drive(rec, copy)
  end
  if e.vehicle and e.vehicle ~= v then vehicle.leave_now(rec) end
  local copy = copies.shallow(args)
  copy.vehicle, copy.remembered = known.entity_name, known.id
  return vehicle.drive(rec, copy)
end
tools.clear = function(rec, args) return clear.tool(rec, args) end

tools.recover_corpse = function(rec, args)
  if args.forget then
    -- Only the automatic trip is dropped (until the next death); its corpses stay known, and an explicit recover_corpse still finds every one.
    local n = #deaths.corpses(rec)
    local had = n > 0 and not rec.corpse_forgotten
    rec.corpse_forgotten = true
    return {forgotten = had, corpses_left = n,
      note = n > 0 and ("it won't go back by itself, but " .. n .. " of its own corpse" .. (n > 1 and "s" or "") .. " still stand: recover_corpse takes them") or nil}
  end
  return jobs.start(rec, "recover", {force = args.force == true, x = args.x, y = args.y})
end
