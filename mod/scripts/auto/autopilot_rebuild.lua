-- What enemies destroyed of keep-busy's own works (ore lines, coal belt, power plant, labs, their poles) is put back, before anything
-- new is built. knowledge/parts.lua knows what is down and who took it: what a player took out by hand stays out, and is said once.
-- Poles, the plant and what brings it coal go first, a trip at a time. A part whose spot something else of the engineer's has taken
-- meanwhile isn't tried over and over: a pole goes up beside it, anything else is left out and said. Failures count for each part by itself.

local steps_job = require("scripts.core.steps")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local goals = require("scripts.production.goals")
local decide = require("scripts.auto.autopilot_rebuild_decide")
local danger = require("scripts.knowledge.danger")
local how_near = require("scripts.knowledge.calm")
local parts = require("scripts.knowledge.parts")
local by_type = require("scripts.core.built")
local ap_core = require("scripts.auto.autopilot_core")
local ap_place = require("scripts.auto.autopilot_place")
local ap_footprint = require("scripts.auto.autopilot_footprint")
local ap_steam = require("scripts.auto.autopilot_steam")
local ap_coal = require("scripts.auto.autopilot_coal")
local ap_science = require("scripts.auto.autopilot_science")
local P = {}

local FIRST = {first = 1} -- (its parts go before what another build has set plates aside for)
local TRIP = steps_job.MAX -- parts a trip (a steps job's most)
-- Ticks the turrets' rounds wait after the last part went down or came back: long enough for plates to be smelted and crafts to end; what
-- is still down then may never be had (a player's chest on its spot, a worm over it, nothing to make it of), and rounds would wait for ever.
local HOLD = 5 * 3600
P.HOLD = HOLD -- (and as long for a guard place with no turret: autopilot_upkeep)
-- Chunks looked at a pass (danger's look there and calm's at the way cost a good millisecond each): the rest at the next.
local LOOKS = 6
local FAILS = "part:" -- (with the part's tile: its count in the state's `fails`)
-- What everything else runs on. (A belt that carried fuel goes with them, `part.fuel`, and the coal belt as planned.)
local POWER = {["electric-pole"] = true, ["offshore-pump"] = true, pipe = true, ["pipe-to-ground"] = true, boiler = true, generator = true}

-- A drill's spot with nothing left under it.
local function dry_at(surface, proto, p)
  return proto.type == "mining-drill" and next(jobs.drill_resources(surface, proto, p)) == nil
end

-- The works of a save from before they were kept: the engineer's own standing parts of what was planned. What is missing of a plan that has
-- stood whole (`whole`) is put back only where its remains (15 minutes), its ghost or a building of the engineer's own lie: nobody recorded who took the rest, so it counts as
-- taken out by a player, said once. With less than half of a line, the plant or the lab left (remains count as standing) that one was taken down,
-- or never stood: forgotten, its step's own business. (Poles on the way to them are in no plan, and a boiler row planned may never have been
-- built: of those all that stand and are no goal's. The radar and the storage chests too.)
local function adopt(rec)
  local s, e = ap_core.state(rec), rec.entity
  local works = {works = true, status = "BUILT", owner = rec.id, surface = e.surface.name, parts = {}}
  s.works = works
  local plan, coal, lab = s.ore_plan, s.coal_line, s.lab_spot
  local function remains(proto, p)
    local names = {}
    for name in pairs(proto.corpses or {}) do names[#names + 1] = name end
    return #names > 0 and e.surface.count_entities_filtered{name = names, position = p, radius = 0.6} > 0
      or e.surface.count_entities_filtered{ghost_name = proto.name, force = e.force, position = p, radius = 0.6} > 0
  end
  -- Building on a spot clears what lay there: under a building of the engineer's own, no remains say nothing.
  local function built_over(part)
    for _, t in ipairs(ap_footprint.ground(rec, part).things) do
      if by_type.own(rec, t.entity.unit_number or 0) then return true end
    end
    return false
  end
  local function take(places, whole)
    local up, down, gone, last = 0, {}, 0, nil
    local function settle()
      for _, x in ipairs(whole and up >= gone and down or {}) do parts.plan(rec.id, works, x[1], x[2]) end
      up, down, gone = 0, {}, 0
    end
    for _, pl in ipairs(places or {}) do
      local proto, p = prototypes.item[pl[1]].place_result, pl[2].position
      -- (The ore lines' plan: the smelting area, then line after line, each from its drills on.)
      if plan and places == plan.places and proto.type == "mining-drill" and last ~= proto.type then settle() end
      last = proto.type
      -- (Of its kind, not its name: a player may have put a better one there.)
      local ent = util.standing_type(e.surface, e.force, proto.type, p)
      if ent then
        up = up + 1
        if by_type.own(rec, ent.unit_number) then parts.bind(rec.id, works, ent) end
      elseif not (ap_footprint.ground(rec, {pl[1], p, pl[2].direction}).by or dry_at(e.surface, proto, p)) then
        local out = not (remains(proto, p) or built_over({pl[1], p, pl[2].direction}))
        if out then gone = gone + 1 else up = up + 1 end
        down[#down + 1] = {pl, out}
      end
    end
    settle()
  end
  take(s.plant and s.plant.boiler and ap_steam.first_places(s.plant), s.done_told)
  take(coal and ap_coal.coal_places(coal), s.done_told and not s.skipped.coal_belt)
  take(lab and ap_science.lab_places(lab), s.done_told)
  take(plan and plan.places, plan and plan.done)
  take(s.science_spot and s.science_spot.places) -- (built or not by its own count)
  local stash = {}
  for _, p in ipairs(s.stash or {}) do stash[parts.tile_key(p)] = true end
  for unit, x in pairs(by_type.here(rec)) do
    if x.valid and (POWER[x.type] or x.type == "radar" or x.type == "container" and stash[parts.tile_key(x.position)]) and not (storage.parts and storage.parts.units[unit]) then parts.bind(rec.id, works, x) end
  end
  return works
end

parts.adopt_works = function(rec)
  if rec.auto and not rec.auto.works and rec.entity and rec.entity.valid then adopt(rec) end
end

-- The tiles of what brings the plant its coal.
local function coal_tiles(s)
  local out = {}
  for _, pl in ipairs(s.coal_line and ap_coal.coal_places(s.coal_line) or {}) do out[parts.tile_key(pl[2].position)] = true end
  return out
end

-- Of `places` those the engineer holds the item of: what is there goes up without waiting for the rest.
local function held(e, places)
  local out, left = {}, {}
  for _, pl in ipairs(places) do
    local item = pl[1]
    left[item] = left[item] or e.get_item_count(item)
    if left[item] > 0 then out[#out + 1], left[item] = pl, left[item] - 1 end
  end
  return #out > 0 and out or nil
end

-- (Neither where it has turned back a while ago.)
local function way_free(rec, p)
  local may = how_near.may(rec.entity, p, "work")
  if not may.go then return false end
  return how_near.rested(rec, p, may)
end

-- Whether it may go now to the lost part at `p`, there and on the way: `looked`, this pass's answers by chunk. A no is kept with its reason
-- in the state's `no_way` till a look says yes ("stays": a nest or a worm is on it; "roams": what moves, or something on the way).
local function may_go(rec, looked, p)
  local chunk, s, e = geometry.chunk_key(p), ap_core.state(rec), rec.entity
  if looked[chunk] == nil then
    if looked.n >= LOOKS then return false end
    looked.n = looked.n + 1
    local there = danger.assess(e.surface, p, e.force)
    local why = there.level == "deadly" and there.base and "stays" or nil
    if not why then
      local free, kept = way_free(rec, p)
      why = not free and (kept and "stays" or "roams") or nil
    end
    s.no_way = s.no_way or {}
    s.no_way[chunk] = why and {tick = game.tick, why = why}
    looked[chunk] = not why
  end
  return looked[chunk]
end

-- One trip for `places` it may go to, nearest first and what failed before last; where it couldn't go comes after, the longest ago first (so
-- each has its look): the action, or nil and why it waits (nothing, when enemies are why: plates don't help).
local function trip(rec, w, places, looked)
  local no_way = ap_core.state(rec).no_way or {}
  for _, pl in ipairs(places) do pl.no = (no_way[geometry.chunk_key(pl[2].position)] or {tick = 0}).tick end
  table.sort(places, function(a, b)
    if a.no ~= b.no then return a.no < b.no end
    if a.fails ~= b.fails then return a.fails < b.fails end
    if a.d ~= b.d then return a.d < b.d end
    return a.key < b.key
  end)
  local going = {}
  for _, pl in ipairs(places) do
    if #going < TRIP and may_go(rec, looked, pl[2].position) then going[#going + 1] = pl end
  end
  places = going
  if #places == 0 then return nil end
  local how, a, b = ap_place.stage(rec, w, {label = "rebuilding", places = places, opts = FIRST, row = "try"})
  if how == "wait" then return a, b end
  return {kind = "steps", args = {steps = a}, describe = "putting back what was destroyed", info = {works = true}}
end

-- The facts of the lost part `key` that cost little, for autopilot_rebuild_decide: the base's robots have it (`robots`: theirs, by key).
local function facts(robots, key) return {robots = robots[key] ~= nil and robots[key] ~= false} end

-- Of a part of the works: left a while after MAX_FAILS (autopilot_again takes it up again).
local function works_facts(s, key, robots)
  local f = facts(robots, key)
  f.left = (s.fails and s.fails[FAILS .. key] or 0) >= ap_core.MAX_FAILS
  return f
end

-- Whether something is down that the hand will put back, of the works and of the goals that run or are hurt. Asks: changes nothing.
function P.owed(rec)
  local keep_busy = (storage.keep_busy or {})[rec.id] == true
  -- (`ask` gives a part's facts. Nothing lost and nothing put back for HOLD ticks: the rest can't be had now, and holds nothing up.)
  local function down(holder, ask)
    if game.tick - (holder.lost_at or 0) > HOLD then return false end
    local lost = parts.lost(holder)
    local robots = jobs.robots_would(rec, holder, lost)
    for _, x in ipairs(lost) do
      if decide.ANSWERS[decide.decide(ask(robots, x[1], x[2]))].owed then return true end
    end
    return false
  end
  -- (Only for what will be seen to: keep-busy off, the works are left.)
  local works = keep_busy and ap_core.on_nauvis(rec) and rec.auto and rec.auto.works
  if works and works.surface == rec.entity.surface.name and down(works, function(robots, key, part)
    local f, no = works_facts(rec.auto, key, robots), (rec.auto.no_way or {})[geometry.chunk_key(part)]
    f.danger = function() return no and no.why end
    return f
  end) then return true end
  for _, list in ipairs({goals.runnable(rec, keep_busy), goals.hurt(rec, keep_busy)}) do
    for _, goal in ipairs(list) do
      if goal.lost and down(goal, facts) then return true end
    end
  end
  return false
end

-- Nil, or the action putting back the next of what is down (and why it waits).
function P.rebuild(rec, w)
  local s, e = ap_core.state(rec), rec.entity
  local works = s.works or adopt(rec)
  if works.surface ~= e.surface.name then return nil end
  local lost = parts.lost(works)
  if #lost == 0 then s.no_way = nil return nil end
  local surface, force = e.surface, e.force
  local coal, first, moving, rest, left = coal_tiles(s), {}, {}, {}, {}
  local robots = jobs.robots_leave(rec, works, lost)
  for _, x in ipairs(lost) do
    local key, part = x[1], x[2]
    local p, item = {x = part.x, y = part.y}, prototypes.entity[part.name].items_to_place_this[1].name
    local standing = parts.stands_at(surface, force, part.name, p) -- (or a better one of its kind, whoever put it there)
    local dir = (part.dir or 0) / 4
    local f = works_facts(s, key, robots)
    f.standing = standing ~= nil
    f.dry = function() return dry_at(surface, prototypes.entity[part.name], p) end
    local stays, to
    f.ground = function()
      local answer = ap_footprint.ground(rec, {item, p, dir})
      stays = answer.by and answer.by.entity
      return stays and "stays" or answer.no and "moves" or nil
    end
    f.other = function()
      to = part.type == "electric-pole" and ap_footprint.pole_swap(e, {position = p}, {})
      return to
    end
    local answer = decide.decide(f)
    if answer == "bind" then
      parts.bind(rec.id, works, standing)
    elseif answer == "drop" then
      parts.drop(works, key)
    elseif answer == "taken" then
      parts.drop(works, key)
      left[#left + 1] = part.name .. " at " .. geometry.short_text(p) .. " (" .. stays.name .. " stands there)"
    elseif decide.ANSWERS[answer].hand then
      if to then parts.drop(works, key); p = to end
      local list = answer == "clear" and moving or (POWER[part.type] or part.fuel or coal[key]) and first or rest
      list[#list + 1] = {item, {position = p, direction = dir, recipe = part.recipe, belt_type = part.belt_type,
        back = not to and (part.quality or "normal") or nil}, d = util.distance(p, e.position), key = key,
        fails = s.fails[FAILS .. key] or 0}
      if to then parts.plan(rec.id, works, list[#list]) end
    end
  end
  if #left > 0 then ap_core.tell(rec, "Not put back, something else has the spot now: " .. table.concat(left, ", ") .. ".") end
  -- (Those with something to move first go by themselves: what that takes, a turret to spare, holds up no others.)
  local looked = {n = 0}
  local action, waiting
  for _, places in ipairs({held(e, first) or {}, held(e, rest) or {}, first, moving, rest}) do
    if #places > 0 and not action then
      local why
      action, why = trip(rec, w, places, looked)
      waiting = waiting or why
    end
  end
  return action, waiting
end

-- A trip ended (autopilot's M.finished). A failure is counted on the part it was at, which is left a while after MAX_FAILS (autopilot_again takes it up
-- again) while the rest goes on. True when that part had failed before: only different parts failing in a row say the whole trip is at fault.
function P.finished(rec, job, ok, result)
  local s = ap_core.state(rec)
  for i = ok and 1 or job.index or 1, #(job.steps or {}) do
    local step = job.steps[i]
    local key = step.action == "place" and parts.tile_key(step)
    local part = key and s.works and s.works.parts[key]
    if ok and key then
      s.fails[FAILS .. key] = nil
    elseif part and not part.unit then
      local n = (s.fails[FAILS .. key] or 0) + 1
      s.fails[FAILS .. key] = n
      if n == ap_core.MAX_FAILS then
        ap_core.tell_once(rec, FAILS .. key, "Leaving the " .. part.name .. " at " .. geometry.short_text(part) .. " that was destroyed for a while after " ..
          n .. " failed tries, the rest is put back: " .. tostring(result))
      end
      return n > 1
    end
  end
end

-- Says what a player took out of the works, once.
function P.news(rec)
  local works = ap_core.state(rec).works
  local text = works and parts.works_news(works)
  if text then ap_core.tell(rec, text:sub(1, 1):upper() .. text:sub(2) .. ".") end
end

return P
