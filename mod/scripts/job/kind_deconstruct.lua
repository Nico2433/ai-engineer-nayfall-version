-- Job part, job kind `unmark` (the `deconstruct` tool's action clear): takes down by hand what is marked for deconstruction in an area,
-- nearest first, one after the other. Each is mined like a pickup (kind_pickup's tick: walk up, mine); the items go to the inventory.
local geometry = require("scripts.core.geometry")
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local parts = require("scripts.knowledge.parts")
local turret_posts = require("scripts.knowledge.turret_posts")
local engineer = require("scripts.crew.engineer")
local pickup = require("scripts.job.kind_pickup")
local kind_pickup = pickup.kind_pickup
local kind_mine = require("scripts.job.kind_mine")

local approach = require("scripts.job.jobs_walking").approach

local P = {}

local MAX_TARGETS = 2000
local SKIP_TYPES = {character = true, ["entity-ghost"] = true, ["tile-ghost"] = true, resource = true, cliff = true, ["character-corpse"] = true}

local function key(name, p) return name .. "@" .. p.x .. "," .. p.y end

-- Whether the filters of a `deconstruct` call (`name`, `type`, `trees`, `rocks`) take `t`: one rule for mark, cancel and clear. A tree or
-- rock needs its flag, or a name or type that names it; `marked` (clear: somebody marked it already) takes it unless its flag is false.
function M.deconstruct_wanted(filter, t, marked)
  if filter.name and t.name ~= filter.name then return false end
  if filter.type and t.type ~= filter.type then return false end
  local flag
  if t.type == "tree" then flag = filter.trees
  elseif t.type == "simple-entity" and t.prototype.count_as_rock_for_filtered_deconstruction then flag = filter.rocks
  else return true end
  if filter.name or filter.type then return true end
  if marked then return flag ~= false end
  return flag == true
end

-- What is marked for deconstruction in `area` ({{x1,y1},{x2,y2}}) on the engineer's surface, of its force or the neutral one (trees, rocks),
-- nearest the engineer first (ties by position, so the order is the same on every peer). Third, the same with each one's place and key.
-- `filter`: the call's (M.deconstruct_wanted), else all of it.
function M.marked_in(rec, area, filter)
  local e = rec.entity
  local from = e.position
  local list = {}
  for _, t in ipairs(e.surface.find_entities_filtered{area = area, force = {e.force, "neutral"}, to_be_deconstructed = true}) do
    if t ~= e and not SKIP_TYPES[t.type] and t.minable and (not filter or M.deconstruct_wanted(filter, t, true)) then
      local p = t.position
      list[#list + 1] = {entity = t, d = util.distance(from, p), x = p.x, y = p.y, key = key(t.name, p)}
    end
  end
  table.sort(list, geometry.by_d)
  local out, places = {}, {}
  for i = 1, math.min(#list, MAX_TARGETS) do
    local t = list[i]
    out[i], places[i] = t.entity, {entity = t.entity, x = t.x, y = t.y, key = t.key}
  end
  return out, #list, places
end

-- The nearest target that is still marked, or nil. Chosen by the places kept with them: the game is asked about that one only, and about the
-- others only when it turns out to be gone or unmarked.
local function next_target(e, job)
  local at = e.position
  local function nearest(standing)
    local best, best_d
    for _, t in ipairs(job.targets) do
      if not job.skip[t.key] then
        local dx, dy = t.x - at.x, t.y - at.y
        local d = dx * dx + dy * dy
        if (not best_d or d < best_d) and (not standing or standing(t)) then best, best_d = t, d end
      end
    end
    return best
  end
  local function standing(t)
    if not t.entity.valid then job.skip[t.key] = true return false end
    return t.entity.to_be_deconstructed()
  end
  local best = nearest()
  if best and not standing(best) then best = nearest(standing) end
  return best
end

local function counted(map)
  local out = {}
  for name, n in pairs(map) do out[#out + 1] = {name = name, count = n} end
  table.sort(out, function(a, b) return a.name < b.name end)
  return #out > 0 and out or nil
end

local function result(rec, job)
  local left = 0
  for _, t in ipairs(job.targets) do if t.entity.valid and t.entity.to_be_deconstructed() then left = left + 1 end end
  local why = {}
  for _, s in ipairs(job.skipped) do why[s.name .. ": " .. s.why] = (why[s.name .. ": " .. s.why] or 0) + 1 end
  local skipped = {}
  for text, n in pairs(why) do skipped[#skipped + 1] = n .. " " .. text end
  table.sort(skipped)
  return {removed = counted(job.removed), total = job.total, got = kind_mine.gained(rec.entity, job), skipped = #skipped > 0 and skipped or nil,
    left = left > 0 and left or nil, left_bare = job.total > 0 and job.left_bare or nil,
    note = job.full and "The inventory is full: unload it (give or insert into a chest), then clear again for the rest." or nil}
end

-- (The target being worked on is `job.current`: path_finished looks for a walk's path request there.)
local kind_unmark = {
  start = function(rec, args)
    local _, n, targets = M.marked_in(rec, args.area, args.filter)
    if n == 0 then util.fail("Nothing is marked for deconstruction there") end
    local going = {}
    for _, t in ipairs(targets) do if t.entity.valid then going[#going + 1] = t.entity end end
    return {targets = targets, left_bare = turret_posts.left_bare(going), removed = {}, total = 0, skipped = {}, skip = {}, describe = "taking down " .. n .. " things marked for deconstruction",
      start_held = kind_mine.held(rec.entity)}
  end,
  tick = function(rec, job)
    local e = rec.entity
    -- (A job saved by an earlier version holds the things alone.)
    if job.todo then
      job.targets = {}
      for _, t in ipairs(job.todo) do
        if t.valid then job.targets[#job.targets + 1] = {entity = t, x = t.position.x, y = t.position.y, key = key(t.name, t.position)} end
      end
      job.todo = nil
    end
    local cur = job.current
    if cur then
      local target = cur.target
      if not target.valid or not target.to_be_deconstructed() then
        -- (Gone: mined by us, or by a robot; unmarked meanwhile: nothing to do.)
        if not target.valid then
          job.skip[cur.key] = true
          if pickup.got(e, cur) then
            parts.taken(cur.unit, nil, nil, true) -- (marked, and taken down on somebody's order: a goal's part is taken out)
            job.removed[cur.name] = (job.removed[cur.name] or 0) + 1
            job.total = job.total + 1
          else
            job.skipped[#job.skipped + 1] = {name = cur.name, why = pickup.GONE}
          end
        end
        job.current = nil
        e.mining_state = {mining = false}
        return nil
      end
      if e.get_main_inventory().count_empty_stacks() == 0 then
        engineer.halt(rec)
        job.full = true
        return result(rec, job)
      end
      -- (A tree or rock is mined from the closer resource reach, like kind_mine does: from a building's reach the mining never progresses.)
      if target.type == "tree" or target.type == "simple-entity" then
        local ok, there = pcall(approach, rec, cur, target.position, e.resource_reach_distance - 0.5)
        if not ok then
          util.unexpected("deconstruct: walking", there)
          job.skipped[#job.skipped + 1] = {name = cur.name, why = type(there) == "table" and there.message or tostring(there)}
          job.skip[cur.key] = true
          job.current = nil
          engineer.halt(rec)
          return nil
        end
        if not there then return nil end
        cur.since = cur.since or game.tick
        if game.tick - cur.since > util.DIG_TICKS then
          job.skipped[#job.skipped + 1] = {name = cur.name, why = "couldn't be mined"}
          job.skip[cur.key] = true
          job.current = nil
          engineer.halt(rec)
          return nil
        end
        -- Select the target itself, as kind_mine does: by position an overlapping tree can be selected instead.
        e.selected = target
        if e.selected ~= target then e.update_selected_entity(target.position) end
        pickup.mining(e, cur)
        e.mining_state = {mining = true, position = target.position}
        return nil
      end
      local ok, done = pcall(kind_pickup.tick, rec, cur)
      if not ok then util.unexpected("deconstruct pickup", done) end
      if not ok then
        job.skipped[#job.skipped + 1] = {name = cur.name, why = type(done) == "table" and done.message or tostring(done)}
        job.skip[cur.key] = true
        job.current = nil
        engineer.halt(rec)
      end
      return nil
    end
    local nxt = next_target(e, job)
    if not nxt then
      engineer.halt(rec)
      return result(rec, job)
    end
    local t = nxt.entity
    -- (Somebody's order, for what is in it too: kind_pickup asks the hand as for one asked at that spot.)
    job.current = {target = t, name = t.name, unit = t.unit_number, key = nxt.key, ordered = true, describe = "picking up " .. t.name}
    return nil
  end,
}

P.kind_unmark = kind_unmark

return P
