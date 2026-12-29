-- Job part, take over a group (core/group.lua): round the line's machines, and round again, until the count is in hand.
local containers = require("scripts.core.containers")
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local group = require("scripts.core.group")
local smelter = require("scripts.core.smelter")
local engineer = require("scripts.crew.engineer")
local ledger = require("scripts.knowledge.goals_ledger")
local base_supply = require("scripts.job.base_supply")
local may_name = require("scripts.job.jobs_chests").may_name
local jobs_supply = require("scripts.job.jobs_supply")
local marks = require("scripts.crew.marks")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_machines = require("scripts.job.jobs_machines")
local crafts = require("scripts.crew.crafts")
local takeable = jobs_machines.takeable
local function over(job, m) return math.max(0, takeable(m, job.item) - job.floor) end

local P = {}

local SEED_RADIUS = 8 -- tiles from the point to a line's nearest machine
local PINGED = 0.6 -- a point this close to a ping of the request is that ping
local PER_MACHINE = 5 -- a round starts once there is this much a machine (or all that is still wanted)
local LOOK = 30 -- ticks between looks while waiting
local ROUNDS = 30 * 60 -- ticks after the last round began at which what is there is collected, however little

-- Whether (x, y) is on a building or chest with an inventory the engineer could take from, or on a belt.
local function exact(e, x, y)
  local found = e.surface.find_entities_filtered{area = {{x - 0.35, y - 0.35}, {x + 0.35, y + 0.35}}}
  for _, c in ipairs(found) do
    if c.type == "transport-belt" or ((c.force == e.force or c.force.name == "neutral") and c.type ~= "character"
        and c.type ~= "resource" and c.get_max_inventory_index() > 0) then return true end
  end
  return false
end

local function pinged(rec, x, y)
  for _, p in ipairs(marks.current(rec.id)) do
    if p.by ~= "message" and p.surface == rec.entity.surface.name and util.distance(p, {x = x, y = y}) <= PINGED then return true end
  end
  return false
end

-- The line a take of `args.item` at (args.x, args.y) means, with its product; nil when it means the one building there.
-- `args.group` says it either way; else only a call from outside, at a ping or at no building, means the line.
function M.line_at(rec, args)
  local e = rec.entity
  if args.group == false or not (args.item and args.x and args.y) then return nil end
  local shown = pinged(rec, args.x, args.y)
  local asked = args.group == true
  if not asked and not (args.external and (shown or not exact(e, args.x, args.y))) then return nil end
  -- (The machines it may take from by itself, or the line the owner pointed at, theirs to give: never a farm goal's seed loop, nor
  -- another engineer's.)
  local refused, look = nil, {}
  local function accept(c)
    if shown then return not ledger.fuel_chest(c) and not jobs_supply.siblings(rec, c) end
    local ok = base_supply.may_take(rec, c, nil, look)
    refused = refused or not ok and c or nil
    return ok
  end
  local seed = group.nearest(e.surface, {x = args.x, y = args.y}, SEED_RADIUS, {force = e.force, type = group.MACHINE_TYPES},
    function(c) return group.gives(c, args.item) and accept(c) end)
  if not seed then
    if asked and refused then util.fail("I may not take from the line there: " .. base_supply.left_alone(rec, refused, look)) end
    return nil
  end
  local list = group.machines(seed, accept)
  if #list < 2 and not asked then return nil end
  return list, shown and 0 or base_supply.FLOOR.machine, shown and "asked" or nil
end

local NEAR = 48 -- tiles round the line within which a chest of the same item is worth saying

-- "3940 iron-plate in 3 chests, the nearest at (-3.5, 66.5), 29 tiles away: faster" (with what would let it take there, when it may not
-- by itself), when chests near the line cover
-- the whole order and the line has not got it ready; else nil.
local function chest_hint(rec, job)
  if not job.count then return nil end
  local ready = 0
  for _, m in ipairs(job.group) do ready = ready + over(job, m) end
  if ready >= job.count then return nil end
  local e = rec.entity
  local res = base_supply.reservations(e.surface)
  local total, chests, nearest, nd = 0, 0, nil, nil
  for _, c in ipairs(e.surface.find_entities_filtered{type = containers.CHEST_TYPES, force = e.force,
      position = job.group[1].position, radius = NEAR}) do
    local n = c.get_item_count(job.item)
    if n > 0 and may_name(rec, c, res) then
      total, chests = total + n, chests + 1
      local d = util.distance(c.position, e.position)
      if not nd or d < nd then nearest, nd = c, d end
    end
  end
  if total < job.count then return nil end
  return total .. " " .. job.item .. " in " .. chests .. (chests == 1 and " chest" or " chests, the nearest") .. " at " ..
    geometry.short_text(nearest.position) .. ", " .. math.floor(nd) .. " tiles away: faster" .. (base_supply.may_take(rec, nearest) and "" or ", once your owner pings it")
end

-- `floor`: what is left in each machine; `as`: base_supply.may_take's.
function M.group_job(rec, args, list, floor, as)
  local name = list[1].name
  local job = {group = list, floor = floor, as = as, name = name, item = args.item, count = args.count, got = 0, visited = {}, progress_at = game.tick,
    round_at = game.tick,
    label = #list .. " " .. name, own_limit = true, describe = "collecting " .. args.item .. " from " .. #list .. " " .. name,
    on_purpose = not (args.tag or args.passing) or nil}
  job.hint = chest_hint(rec, job)
  return job
end

-- "18 no_ingredients, 2 no_fuel": what the machines say of themselves.
local function states(list)
  local counts, names = {}, {}
  for _, m in ipairs(list) do
    local s = util.status_name(m.status) or "unknown"
    if not counts[s] then counts[s] = 0; names[#names + 1] = s end
    counts[s] = counts[s] + 1
  end
  table.sort(names)
  for i, s in ipairs(names) do names[i] = counts[s] .. " " .. s end
  return table.concat(names, ", ")
end

local function done(rec, job, why)
  if job.got == 0 then util.fail("Nothing to take (" .. job.item .. ") from the " .. job.label .. ": " .. why) end
  local visited = 0
  for _ in pairs(job.visited) do visited = visited + 1 end
  if job.on_purpose then
    rec.defense = rec.defense or {}
    rec.defense.taken = rec.defense.taken or {}
    rec.defense.taken[job.item] = game.tick
    crafts.took(rec, {[job.item] = job.got})
  end
  local short = job.count and job.got < job.count
  return {taken = {{name = job.item, count = job.got}}, from = job.label, machines_visited = visited,
    you_now_have = rec.entity.get_item_count(job.item),
    note = short and ("Took " .. job.got .. " of " .. job.count .. " " .. job.item .. ", then stopped: " .. why ..
      (job.hint and (". " .. job.hint) or "")) or nil}
end

-- Takes from every machine of the line in reach; why it ends there, when one gave nothing of what it holds.
local function take_near(rec, job)
  local e = rec.entity
  for _, m in ipairs(job.group) do
    if job.count and job.got >= job.count then break end
    local ready = over(job, m)
    if ready > 0 and e.can_reach_entity(m) then
      local n, why = base_supply.take_out(rec, m, job.item, math.min(ready, job.count and (job.count - job.got) or ready), nil, job.as)
      if n == 0 then return why or "your inventory is full" end
      job.got, job.progress_at = job.got + n, game.tick
      job.visited[m.unit_number] = true
      if job.round then job.round[m.unit_number] = true end
    end
  end
end

-- Whether another engineer's take from a line is on its way to `m`: one walk there is enough.
local function claimed(rec, m)
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    local j = other ~= rec and other.job
    if j then j = j.current or j end
    if j and j.group and j.target == m then return true end
  end
  return false
end

function M.group_tick(rec, job)
  local e = rec.entity
  for i = #job.group, 1, -1 do
    if not job.group[i].valid then table.remove(job.group, i) end
  end
  if #job.group == 0 then return done(rec, job, "the machines are gone") end
  if job.target and not job.target.valid then job.target, job.walk = nil, nil end
  if job.target then
    if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
    if job.round then job.round[job.target.unit_number] = true end
    job.target, job.walk, job.look_at = nil, nil, nil
    local ended = take_near(rec, job)
    if ended then return done(rec, job, ended) end
  end
  if job.count and job.got >= job.count then return done(rec, job) end
  if job.look_at and game.tick < job.look_at then return nil end
  local ready, made, nearest, nd = 0, 0, nil, nil
  for _, m in ipairs(job.group) do
    local n = claimed(rec, m) and 0 or over(job, m)
    ready, made = ready + n, made + m.products_finished
    if n > 0 and not (job.round and job.round[m.unit_number]) then
      local d = util.distance(e.position, m.position)
      if not nd or d < nd then nearest, nd = m, d end
    end
  end
  if made ~= job.made then job.made, job.progress_at = made, game.tick end
  if job.round then
    if nearest then job.target = nearest return nil end
    job.round = nil
    if not job.count then return done(rec, job, "nothing more is ready") end
  end
  local idle = game.tick - job.progress_at
  -- (A line backed up onto a belt holds one or two a machine for good, with one or another always crafting.)
  if ready > 0 and (not job.count or ready >= math.min(job.count - job.got, #job.group * PER_MACHINE)
      or game.tick - job.round_at >= ROUNDS) then
    job.round, job.round_at = {}, game.tick
    return nil
  end
  -- (The same five minutes as a machine waited on by insert: smelter.LIMIT.)
  if not job.count or idle >= smelter.LIMIT then
    return done(rec, job, (job.count and "they made nothing for 5 minutes" or "nothing is ready") .. " (" .. states(job.group) .. ")")
  end
  job.look_at = game.tick + LOOK
  job.describe = "waiting for " .. job.item .. " from " .. job.label .. " (" .. job.got .. " of " .. job.count .. " so far)"
  engineer.halt(rec)
  return nil
end

return P
