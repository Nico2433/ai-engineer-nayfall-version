-- Defense and vehicle tools: defense, fortify, drive (wraps the drive job's start), clear, recover_corpse.
local util = require("scripts.core.util")
local copies = require("scripts.core.copy")
local danger = require("scripts.combat.danger")
local jobs = require("scripts.job.jobs")
local defense = require("scripts.combat.defense")
local clear = require("scripts.combat.clear")
local vehicle = require("scripts.combat.vehicle")
local memory = require("scripts.crew.memory")
local deaths = require("scripts.crew.deaths")
local common = require("scripts.tool.tools_common")
local tools = common.tools
local number_arg = common.number_arg
-- Defense and vehicles (defense.lua, vehicle.lua).
tools.defense = function(rec, args) return defense.run(rec, args) end
tools.fortify = function(rec, args) return defense.fortify_tool(rec, args) end
-- A remembered vehicle (memory.lua) for the drive: `vehicle` may be the name the owner calls it. The job is
-- vehicle.lua's; its start is wrapped to take that very one, and to remember the one driven.
local drive_start = jobs.kinds.drive.start
jobs.kinds.drive.start = function(rec, args)
  local job = drive_start(rec, args)
  local known = args.remembered and memory.vehicle_by_id(rec, args.remembered)
  if known then
    job.vehicle = known.entity
    job.stage = rec.entity.vehicle == known.entity and "drive" or "approach"
    job.describe = "driving the " .. known.entity_name .. " to " .. serpent.line({args.x, args.y})
  end
  memory.drove(rec, job.vehicle)
  return job
end

tools.drive = function(rec, args)
  local going = args.x ~= nil or args.y ~= nil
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
  local far = math.floor(util.distance(v.position, e.position))
  local driver = v.get_driver()
  if v.surface ~= e.surface then util.fail("Your " .. known.entity_name .. " is on " .. v.surface.name .. "; you're on " .. e.surface.name) end
  if driver and driver ~= e and driver ~= v then util.fail("Someone else is driving your " .. known.entity_name) end
  -- A spidertron walks there by itself (its autopilot needs no driver), unless the engineer rides it.
  if v.type == "spider-vehicle" and e.vehicle ~= v and args.leave ~= false then
    local at = {x = args.x, y = args.y}
    local a = danger.assess(v.surface, at, e.force)
    if a.level == "deadly" then util.fail("That spot is too dangerous (" .. danger.describe(a) .. "); pick another") end
    v.autopilot_destination = at
    memory.drove(rec, v)
    return {sent = known.entity_name, to = util.pos(at), note = "It walks there by itself (no job_done comes): tell your owner it's on its way."}
  end
  if e.vehicle ~= v and far > 80 then
    util.fail("Your " .. known.entity_name .. " is at " .. serpent.line(util.pos(v.position)) .. ", " .. far .. " tiles away: walk_to it first")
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
