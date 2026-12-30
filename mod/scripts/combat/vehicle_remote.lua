-- The remote's drive: a vehicle nobody sits in is sent to a point, what a player does from the map. Which vehicles: those whose prototype
-- says `allow_remote_driving` (util.remote_driving; the engine doesn't expose it at runtime). A spidertron walks by its
-- `autopilot_destination`; a car or tank is steered by `riding_state` along a path for its own box (vehicle_route.lua: the very same
-- path-following, braking near own buildings and stuck checks as from the seat; an empty car moves like a driven one, tested).
-- What the engine does NOT allow (tested, `CASE=remote-engine`): `shooting_state` of a car or tank with nobody in it fails ("Entity is
-- not character") and its guns don't fire by themselves, so nothing is attacked by remote; trains stay out.
-- A part of vehicle.lua.
local util = require("scripts.core.util")
local words = require("scripts.words.init")
local locate = require("scripts.core.where")
local sorted = require("scripts.core.sorted")
local danger = require("scripts.knowledge.danger")
local route = require("scripts.crew.vehicle_route")
local compat = require("scripts.compat.loader")
local memory = require("scripts.crew.memory")
local motion = require("scripts.crew.motion")
local M = {}

local EVERY, STUCK = 120, 5      -- a spidertron's progress is looked at every 120 ticks; this many looks without moving is stuck
local AHEAD = 100            -- tiles of the way looked at for enemies while it goes
local DANGER_EVERY = 600         -- ticks between looks at what stands on the rest of the way
local SPACING = 6            -- tiles between the spots of spidertrons sent together (one destination piles them up: docs/plans)
local ON_SPOT = 1.5          -- how near its own spot one of a group counts as there (they end about 1 tile off)

-- What a player has for a spidertron without a recipe: the remote (a shortcut that gives it, once its technology is researched). The
-- technology that still locks it for this force, or nil when it is free to have.
local function remote_locked(force)
  local ok, shortcuts = pcall(function() return prototypes.shortcut end)
  if not (ok and shortcuts) then return nil end
  local names = sorted.keys(shortcuts)
  for _, name in ipairs(names) do
    local sc = shortcuts[name]
    local oki, item = pcall(function() return sc.item_to_spawn end)
    local iname = oki and item and (type(item) == "string" and item or item.name) or nil
    local proto = iname and prototypes.item[iname]
    if proto and proto.type == "spidertron-remote" then
      local okt, tech = pcall(function() return sc.technology_to_unlock end)
      local tname = okt and tech and (type(tech) == "string" and tech or tech.name) or nil
      -- (The runtime doesn't tell `unavailable_until_unlocked`: a remote's shortcut that names a technology waits for it, as the base one does.)
      if tname and force.technologies[tname] and not force.technologies[tname].researched then return tname end
      return nil
    end
  end
  return nil
end

local function burning(v)
  local ok, left = pcall(function() return v.burner and v.burner.remaining_burning_fuel end)
  return ok and (left or 0) > 0
end

-- Why `v` can't be sent by remote now, or nil. The second result is true when the engineer could still get in and drive it itself:
-- the vehicle has no remote driving or no fuel (it fuels it from what it carries). Someone inside, another force or another surface
-- are no one's to fix by getting in.
function M.refusal(rec, v)
  local e = rec.entity
  if v.force.index ~= e.force.index then return "it isn't one of yours (it is the " .. v.force.name .. " force's)", false end
  if v.surface ~= e.surface then return "it is on " .. v.surface.name .. " and you are on " .. e.surface.name, false end
  local who = route.occupant(v)
  if who then
    return (who == e and "I am" or (route.who(who) .. " sits")) .. " in it: a remote only moves an empty one", false
  end
  local busy = route.taken(rec, v)
  if busy then return busy, false end
  if not util.remote_driving(v) then
    return "a player can't drive it from the map (its prototype doesn't allow remote driving): call drive without remote and I get in", true
  end
  local fuel = v.get_fuel_inventory()
  if fuel and fuel.is_empty() and not burning(v) then
    return "it has no fuel and nobody is there to put any in", true
  end
  return nil
end

-- The job's fields for sending `v` to `target`; fails, saying why, when it can't be sent (a refusal above, the remote's technology
-- still missing for a spidertron, enemies' reach somewhere on the way).
function M.start(rec, v, target)
  local why = M.refusal(rec, v)
  if why then util.fail("The " .. route.name(v) .. " at " .. serpent.line(util.pos(v.position)) .. " can't be sent by remote: " .. why) end
  if v.type == "spider-vehicle" then
    local locked = remote_locked(rec.entity.force)
    if locked then util.fail("A player has the spidertron remote free once " .. locked .. " is researched; it isn't, so no remote exists to call the " .. route.name(v) .. " with") end
  end
  local a = danger.assess_route(v.surface, v.position, target, v.force, true)
  if a.level == "deadly" then
    util.fail("Not sending the " .. route.name(v) .. " by remote: the way to " .. serpent.line(util.pos(target)) .. " is too dangerous (" ..
      danger.describe(a) .. (a.at and (" near " .. serpent.line(a.at)) or "") .. ") and nobody is in it to fight or flee")
  end
  v = compat.boarding(v)
  return {target = target, vehicle = v, remote = true, leave = false, stage = "remote",
    describe = "calling the " .. route.name(v) .. " to " .. serpent.line({target.x, target.y}) .. " by remote (nobody in it)"}
end

---------------------------------------------------------------------------
-- Several spidertrons at once, as a player with the remote and several selected: by entity type, never by name, nobody boarding.

-- Whether a tool call means a group rather than one vehicle.
function M.is_group(args) return args.vehicles ~= nil or args.selected == true or args.all == true end

M.locked, M.given = remote_locked, memory.given

-- The spots round `target` for `n` of them: a ring with neighbours SPACING apart, the same on every peer.
function M.spots(target, n)
  local r = n > 1 and SPACING / (2 * math.sin(math.pi / n)) or 0
  local out = {}
  for i = 1, n do
    local a = 2 * math.pi * (i - 1) / n
    out[i] = {x = target.x + r * math.cos(a), y = target.y + r * math.sin(a)}
  end
  return out
end

-- Which ones are meant, and which are left out and why. Named (the name the owner gave one, or its label in the game) or selected
-- with the asker's remote is the owner's word for those; `all` (of `vehicle`'s kind, default spidertrons) takes only the ones somebody
-- gave this engineer. One given to another engineer and not to this one is theirs.
function M.gather(rec, args)
  local e = rec.entity
  local given, theirs = {}, {}
  for _, v in ipairs(memory.given(rec)) do given[v.entity.unit_number] = v.label end
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    if other ~= rec then
      for _, v in ipairs(memory.given(other)) do theirs[v.entity.unit_number] = other.name or "another engineer" end
    end
  end
  local chosen, left, seen = {}, {}, {}
  local function leave(v, why) left[#left + 1] = {vehicle = given[v.unit_number] or v.entity_label or route.name(v), at = util.pos(v.position), why = why} end
  local function consider(v, named)
    local unit = v.unit_number
    if seen[unit] then return end
    seen[unit] = true
    if v.type ~= "spider-vehicle" then leave(v, "only spidertrons can be sent together")
    elseif v.force ~= e.force or v.surface ~= e.surface then leave(v, "it is another force's or on another surface")
    elseif theirs[unit] and not given[unit] then leave(v, "it is " .. theirs[unit] .. "'s: they were given it")
    elseif not (named or given[unit]) then leave(v, "nobody gave it to me (memory action vehicle, or name or select it)")
    else chosen[#chosen + 1] = v end
  end
  local here = e.surface.find_entities_filtered{force = e.force, type = "spider-vehicle"}
  table.sort(here, function(a, b) return a.unit_number < b.unit_number end)
  for _, name in ipairs(args.vehicles or {}) do
    local key, found = tostring(name):lower(), false
    for _, v in ipairs(memory.given(rec)) do
      if v.label:lower() == key then consider(v.entity, true) found = true end
    end
    if not found then
      for _, v in ipairs(here) do
        if v.entity_label and v.entity_label:lower() == key then consider(v, true) found = true end
      end
    end
    if not found then left[#left + 1] = {vehicle = name, why = {code = "remote_unknown_name"}} end
  end
  if args.selected then
    local asker = util.asking(rec)
    local selection = asker and asker.spidertron_remote_selection
    if not (selection and #selection > 0) then
      util.fail("I see no spidertrons selected: whoever asks must hold a spidertron remote with them selected (or name them)")
    end
    for _, v in ipairs(selection) do consider(v, true) end
  end
  if args.all then
    local kind = args.vehicle or "spidertron"
    for _, v in ipairs(here) do
      if kind == "spidertron" or route.is_kind(v, kind) then consider(v, false) end
    end
  end
  table.sort(chosen, function(a, b) return a.unit_number < b.unit_number end)
  return chosen, left
end

local function reasons(list)
  local out = {}
  for _, l in ipairs(list) do out[#out + 1] = l.vehicle .. ": " .. l.why end
  return table.concat(out, "; ")
end

-- The job's fields for sending the group to `target`: each to its own spot. One that can't be sent is left out, saying why.
function M.start_group(rec, args, target)
  local locked = remote_locked(rec.entity.force)
  if locked then util.fail("A player has the spidertron remote free once " .. locked .. " is researched; it isn't, so no remote exists to send several with") end
  local list, left = M.gather(rec, args)
  local ready = {}
  for _, v in ipairs(list) do
    local why = M.refusal(rec, v)
    if not why then
      local a = danger.assess_route(v.surface, v.position, target, v.force, true)
      if a.level == "deadly" then why = {code = "remote_way_deadly", danger = danger.describe(a)} end
    end
    if why then left[#left + 1] = {vehicle = v.entity_label or route.name(v), at = util.pos(v.position), why = why}
    else ready[#ready + 1] = v end
  end
  for _, l in ipairs(left) do l.why = words.say(l.why) end
  if #ready == 0 then
    -- (`all` with no spidertron to look at leaves nothing out, so there is no reason of one vehicle's to give.)
    local each = reasons(left)
    if each == "" then
      each = words.say(args.vehicle and args.vehicle ~= "spidertron" and {code = "remote_only_spidertrons"} or {code = "remote_no_spidertron"})
    end
    util.fail("None can be sent. " .. each)
  end
  local names = {}
  for _, v in ipairs(memory.given(rec)) do names[v.entity.unit_number] = v.label end
  local members, spots = {}, M.spots(target, #ready)
  for i, v in ipairs(ready) do
    members[i] = {vehicle = v, target = spots[i], remote = true, arrive = ON_SPOT,
      name = names[v.unit_number] or v.entity_label or (route.name(v) .. " " .. i)}
  end
  return {members = members, target = target, left_out = left, remote = true, leave = false, stage = "remote",
    describe = "sending " .. #members .. " spidertron(s) to " .. serpent.line({target.x, target.y}) .. " by remote"}
end

-- One tick of the group: each makes its own trip; the job ends when every one has arrived or given up, saying which and why.
function M.tick_group(rec, job)
  local going = false
  for _, m in ipairs(job.members) do
    if not m.ended then
      if not m.vehicle.valid then
        m.ended, m.why = true, {code = "remote_gone"}
      else
        local ok, result = pcall(M.tick, rec, m, m.vehicle)
        if not ok then util.unexpected("remote vehicle", result) end
        if not ok then
          M.release(m) -- (it stops where it is: nobody looks after it from here on)
          m.ended, m.why = true, util.words(result)
        elseif result then
          m.ended = true
        end
      end
      going = going or not m.ended
    end
  end
  if going then return nil end
  local arrived, not_arrived = {}, {}
  for _, m in ipairs(job.members) do
    if m.why then not_arrived[#not_arrived + 1] = {vehicle = m.name, why = words.say(m.why)}
    else arrived[#arrived + 1] = {vehicle = m.name, position = util.pos(m.vehicle.position)} end
  end
  if #arrived == 0 then util.fail("None arrived. " .. reasons(not_arrived)) end
  return {arrived = arrived, not_arrived = #not_arrived > 0 and not_arrived or nil,
    left_out = #job.left_out > 0 and job.left_out or nil, by = "remote (nobody in them)"}
end

-- Stops the vehicle a remote job left going (the job ended: done, failed, stopped or replaced). A car keeps its last `riding_state`.
function M.release(job)
  for _, m in ipairs(job.members or {}) do
    if not m.ended then M.release(m) end
  end
  local v = job.vehicle
  if not (v and v.valid and (job.remote or job.stage == "call")) then return end
  motion.stop(v)
end

-- The point on the straight way from `from` to `to` at most AHEAD tiles on.
function M.ahead(from, to)
  local d = util.distance(from, to)
  if d <= AHEAD then return to end
  return {x = from.x + (to.x - from.x) * AHEAD / d, y = from.y + (to.y - from.y) * AHEAD / d}
end

-- One tick of the remote's trip to `target` (the job's own, or the engineer's place while the vehicle is called to it): nil while it
-- goes, the result when it has arrived, a failure - truthfully - when someone sits in it, it has no fuel left, enemies stand on the
-- way, it can't get on (water, cliffs: no progress for a spidertron's five looks, a car's own stuck checks) or it is gone.
function M.tick(rec, job, v, target)
  target = target or job.target
  local e = rec.entity
  local who = route.occupant(v)
  if who and who ~= e then
    M.release(job)
    util.fail("Someone (" .. route.who(who) .. ") got into the " .. route.name(v) .. ": it stopped at " .. serpent.line(util.pos(v.position)))
  end
  local d = util.distance(v.position, target)
  if d <= (job.arrive or route.ARRIVE) then
    if not motion.stopped(v) then return nil end
    return {arrived = true, goal_moved = job.goal_moved, short = job.point and locate.short_of(job.point, v.position) or nil, vehicle = route.name(v), position = util.pos(v.position), by = "remote (nobody in it" .. (v.type == "spider-vehicle" and ", no remote item needed" or "") .. ")"}
  end
  local fuel = v.get_fuel_inventory()
  if fuel and fuel.is_empty() and not burning(v) then
    M.release(job)
    util.fail("The " .. route.name(v) .. " ran out of fuel at " .. serpent.line(util.pos(v.position)) .. ", " .. math.floor(d) .. " tiles from " .. serpent.line(util.pos(target)))
  end
  job.looked = job.looked or game.tick
  if game.tick - job.looked >= DANGER_EVERY then
    job.looked = game.tick
    -- (Only the next AHEAD tiles: the whole way was judged at the start; what is far off is judged when it comes near.)
    local a = danger.assess_route(v.surface, v.position, M.ahead(v.position, target), v.force, true)
    if a.level == "deadly" then
      M.release(job)
      util.fail("The " .. route.name(v) .. " stopped at " .. serpent.line(util.pos(v.position)) .. ": the rest of the way is too dangerous (" .. danger.describe(a) .. ")")
    end
  end
  if v.type ~= "spider-vehicle" then
    local ok, err = pcall(route.follow, rec, job, v, target)
    if not ok then
      M.release(job)
      error(err, 0)
    end
    return nil
  end
  motion.keep(v, target)
  if game.tick - (job.checked or game.tick) >= EVERY then
    job.checked = game.tick
    if job.last and util.distance(job.last, v.position) < 1 then job.stuck = (job.stuck or 0) + 1 else job.stuck = 0 end
    job.last = {x = v.position.x, y = v.position.y}
    if job.stuck >= STUCK then
      motion.stop(v)
      util.fail("The " .. route.name(v) .. " is stuck at " .. serpent.line(util.pos(v.position)) .. ", " .. math.floor(d) .. " tiles from " .. serpent.line(util.pos(target)) ..
        " (water, cliffs or something in the way): it didn't get on for " .. math.floor(STUCK * EVERY / 60) .. " seconds")
    end
  end
  job.checked = job.checked or game.tick
  return nil
end

-- The state of a trip that starts again toward another point (the call that brings a vehicle to the engineer, then the ride).
function M.reset(job)
  job.current, job.checked, job.stuck, job.last, job.looked, job.obstacle, job.reverse_until = nil, nil, nil, nil, nil, nil, nil
end

return M
