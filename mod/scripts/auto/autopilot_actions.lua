-- The jobs keep-busy starts: insert/take items, walk (the round), mine and fetch coal; each says what it is for.

local steps_job = require("scripts.core.steps")
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local how_near = require("scripts.knowledge.calm")
local power = require("scripts.knowledge.power")
local ap_core = require("scripts.auto.autopilot_core")
local ap_survey = require("scripts.auto.autopilot_survey")
local state = ap_core.state
local tell = ap_core.tell
local base_supply = require("scripts.job.base_supply")
local supply = require("scripts.job.supply")
local sources = require("scripts.knowledge.sources")
local jobs = require("scripts.job.jobs")
local fuel = ap_survey.fuel
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- Actions: a job for jobs.start, with what it's for

local function xy(entity) return entity.position.x, entity.position.y end

local function insert(entity, item, count)
  local x, y = xy(entity)
  return {pos = entity.position, step = {action = "insert", item = item, count = count, x = x, y = y}}
end
local function take(entity, item, count)
  local x, y = xy(entity)
  return {pos = entity.position, step = {action = "take", item = item, count = count, x = x, y = y}}
end

-- Whether a visit to what stands at `entity.position` may be made, and when not the sentence that says why (none for a gun): not
-- where the walk is sure death (knowledge/calm). Asked once for
-- those of `places` (lists of what a round may go to) in one 32-tile square, of the walk to their middle, and only where a visit is
-- wanted. (Of what a round may go to, not of its stops: the fuel round asks before it has chosen them, to share out its fuel.)
-- That answer is the planning pass's: every round planned in it takes it, whoever's middle it was asked of (a round comes back
-- empty when its walks are death, and the next is planned at once). What is left is asked again the next pass; said once while it
-- lasts (again only after LEFT_SAID with nothing left). Nor to one that kept refusing, or that a gun keeps it from.
local LEFT_SAID = 5 * 60 * 60
-- The pass under way: what calm.walk said of a square (true, or the sentence). `planning` makes the table and drops it on the way
-- out, so nothing is kept between two askings; a round planned outside a pass has its own.
local pass = {}
local function planning(fn, ...) return util.during(pass, "walked", pass.walked or {}, fn, ...) end
local function visits_to(rec, places)
  local function square(p) return math.floor(p.x / 32) .. ":" .. math.floor(p.y / 32) end
  local middles, walked = nil, pass.walked or {}
  return function(entity)
    local at = entity.position
    local rests = ap_core.stop_rests(rec, at.x, at.y)
    if rests or enemies.left_out(rec, at.x, at.y) then return false, rests end
    if not middles then
      middles = {}
      for _, list in ipairs(places) do
        for _, x in ipairs(list) do
          local p = x.position
          local m = middles[square(p)] or {x = 0, y = 0, n = 0}
          m.x, m.y, m.n = m.x + p.x, m.y + p.y, m.n + 1
          middles[square(p)] = m
        end
      end
    end
    local key = square(at)
    local whose = rec.id .. ":" .. rec.entity.surface.index .. ":" .. key -- (no key of the save)
    local said = walked[whose]
    if said == nil then
      local m = middles[key]
      local spot = m and {x = m.x / m.n, y = m.y / m.n} or at
      local level, v = how_near.walk(rec.entity, spot)
      said = true
      if level == "death" then
        said = "I leave the machines near " .. serpent.line(util.pos(spot)) .. " alone: walking there is sure death (" ..
          (v.units + v.guns + v.unknown) .. " enemies). I go back once it's safe."
        local s = state(rec)
        if game.tick - (s.left_for_death or -LEFT_SAID) >= LEFT_SAID then tell(rec, said) end
        s.left_for_death = game.tick
      end
      walked[whose] = said
    end
    if said == true then return true end
    return false, said
  end
end

-- The steps of `visits`, nearest first from the engineer. More than a job takes: those with a `rank` are kept (1 first, then 2, as
-- they come), the nearest of the others with them.
local function walk(rec, visits)
  local todo, out, here = {table.unpack(visits)}, {}, rec.entity.position
  local room = steps_job.MAX
  for rank = 1, 2 do
    for _, visit in ipairs(todo) do
      if visit.rank == rank and room > 0 then visit.kept, room = true, room - 1 end
    end
  end
  while #todo > 0 and #out < steps_job.MAX do
    local best, best_d
    for i, visit in ipairs(todo) do
      local d = util.distance(here, visit.pos)
      if (visit.kept or room > 0) and (not best_d or d < best_d) then best, best_d = i, d end
    end
    local visit = table.remove(todo, best)
    if not visit.kept then room = room - 1 end
    out[#out + 1] = visit.step
    here = visit.pos
  end
  return out
end

-- The round: one way to walk a list of machines, as one steps job. `stops` are its visits. None is made that visits_to says no to.
-- A stop that puts something in and refuses is passed over and counted by its place (autopilot_core.tally_stops). One job's length
-- (core/steps.lua): the takes in front are kept, the stops fill what is left, the rest is for the next trip. opts:
--   first   steps that go in front as they are (supply's takes)
--   takes   visits that go in front, nearest first
--   may     visits_to's function, when the caller has asked it already (the fuel round)
-- A take in front is no stop: it must work, or the trip ends there as any job does. Nil when no stop is left or a step in front
-- can't be gone to (its insert would fetch for itself, from that very place as like as not), and why.
local function round(rec, stops, describe, opts)
  opts = opts or {}
  local places, puts = {}, false
  for i, visit in ipairs(stops) do
    places[i] = {position = visit.pos}
    puts = puts or visit.step.action == "insert"
  end
  local may = opts.may or visits_to(rec, {places})
  local function open(visits)
    local kept, why = {}, nil
    for _, visit in ipairs(visits) do
      local ok, said = may({position = visit.pos})
      if ok then kept[#kept + 1] = visit else why = why or said end
    end
    return kept, why
  end
  local takes, why = open(opts.takes or {})
  local barred = #takes < #(opts.takes or {})
  for _, step in ipairs(opts.first or {}) do
    local at = step.from or step
    if at.x then
      local ok, said = may({position = {x = at.x, y = at.y}})
      barred, why = barred or not ok, why or said
    end
  end
  if barred then return nil, why end
  local all = #stops
  stops, why = open(stops)
  if #stops == 0 and all > 0 then return nil, why end
  local steps = {table.unpack(opts.first or {})}
  for _, step in ipairs(walk(rec, takes)) do steps[#steps + 1] = step end
  for _, step in ipairs(steps) do step.must = true end
  for _, step in ipairs(walk(rec, stops)) do
    if #steps >= steps_job.MAX then break end
    steps[#steps + 1] = step
  end
  return {kind = "steps", args = {steps = steps, tolerant = puts or nil}, describe = describe}
end

-- Whether digging `count` of `name` where a mine job would (jobs.nearest) is less effort than fetching what `src` gives.
local function sooner_dug(rec, src, name, count, home)
  if not M.minable_near(rec, name) then return false end
  local surface, here = rec.entity.surface, rec.entity.position
  home = home or here
  local function trip(p) return util.distance(here, p) + util.distance(p, home) end
  local names = {table.unpack(sources.hand(name))}
  local nests = util.enemy_bases(surface, here, sources.REACH + util.NEST_CLEARANCE, rec.entity.force)
  local target = jobs.nearest(surface, names, here, nil, nil, nests, home, {item = name, count = count})
  return target ~= nil and sources.effort(target, name, count, trip(target.position)) < sources.fetch_effort(src.avail, trip(src))
end

-- What to do instead of gathering `count` of `name` by hand when the force's stock has it (supply.find past the engineer's
-- own and given chests, which the callers took from first): a supply job; nil and why while the base is being looked
-- through; nil when nothing has it. A far chest that is refused is said once in a while. `dig` (mine's {home}): a far source is
-- left when digging it is less effort for each one brought back (sources.effort, the way back counted for both).
local function from_stock(rec, name, count, dig)
  if not (rec and prototypes.item[name]) then return nil end
  local src, told = supply.find(rec, name, "normal", count, {row = "far"})
  if src == "scanning" then return nil, "looking through the base for " .. name end
  if told and base_supply.tell_due(rec, name) then tell(rec, told) end
  if not src or dig and src.tier == 4 and sooner_dug(rec, src, name, count, dig.home) then return nil end
  if src.own then
    local visit = take(src.entity, name, math.min(src.avail, count))
    visit.step.upto = supply.upto(rec, src.entity, name)
    return round(rec, {visit}, "taking " .. name .. " from a chest of mine")
  end
  local along = src.kind == "line" -- (a few at a stop: along the belt in one go)
  return {kind = "supply", args = {item = name, count = along and count or math.min(src.avail, count), trips = not along and 1 or nil,
    from = not along and {x = src.x, y = src.y, unit = src.unit} or nil}, describe = "taking " .. name .. " from the base"}
end

-- `home`: the search center (it also searches around the engineer), the one presence was checked around.
-- While what mining `name` finds is still growing (M.finished's grow_wait for the engineer being decided
-- for, M.deciding), nil and why: the decision moves on to other work.
local function mine(name, count, describe, home)
  local rec = M.deciding
  local stored, looking = from_stock(rec, name, count, {home = home})
  if stored or looking then return stored, looking end
  local wait = rec and rec.auto and rec.auto.grow_wait and rec.auto.grow_wait[name]
  if wait and game.tick < wait.till then
    return nil, "waiting for " .. wait.what .. " near home to grow (" .. math.ceil((wait.till - game.tick) / 60) .. " s)"
  end
  if wait then rec.auto.grow_wait[name] = nil end
  -- (Nothing near home gives it: the job would fail at once, the same way every time, so it isn't made at all.)
  if rec and prototypes.item[name] and not M.minable_near(rec, name) then
    local text = "no " .. name .. " within reach to mine"
    -- (A goal waiting on this is blocked on what it lacks, as for a part nothing makes: autopilot_decide's goal_work.)
    rec.unmade = {text = text, tick = game.tick}
    return nil, text
  end
  return {kind = "mine", args = {name = name, count = count, home = home and util.pos(home)}, describe = describe}
end

-- Coal from the loops (each drill keeps 5 to stay running). A trip to the loops takes all they have, since
-- refueling the base uses a lot. Coal is mined by hand only until the base is up, or when there's none at
-- all to get things going again.
-- `item`: the fuel the loops' drills hold, coal unless the world burns another (the belt and the mine are coal's).
local function get_coal(rec, w, amount, item)
  item = item or "coal"
  local todo, got = {}, 0
  -- The coal belt first: coal backs up on it by its drills (the boilers take what they need further on).
  local line = state(rec).coal_line
  if item == "coal" and w.count.coal_belt and line and line.drills then
    local e = rec.entity
    -- (Its own belts: one of the base's comes from the supply engine, by its rules: mine, below.)
    local best, best_n = power.coal_on_belts(e.surface, e.force, line.drills[1].position, function(belt) return base_supply.owned(rec, belt) end)
    if best and best_n >= 4 then
      return {kind = "steps", args = {steps = {{action = "take", item = "coal", count = math.max(amount, 50), x = best.position.x, y = best.position.y}}},
        describe = "taking coal off the coal belt"}
    end
  end
  -- The coal mine's chests first: electric drills fill them much faster than loops make spare coal.
  for _, chest in ipairs(item == "coal" and w.mine_chests or {}) do
    local n = chest.valid and (rec.built or {})[chest.unit_number] and util.held(chest, "coal") or 0 -- (one a player put by its drill is theirs)
    if n >= 10 and got < amount then
      todo[#todo + 1] = take(chest, "coal", math.min(n, amount - got + 50))
      got = got + n
    end
  end
  for _, drill in ipairs(w.loop_drills) do
    local spare = fuel(drill) - 5
    if spare >= 5 then
      todo[#todo + 1] = take(drill, item, spare)
      got = got + spare
    end
  end
  if got >= math.min(amount, 10) then return round(rec, todo, "collecting " .. item .. " from the loops") end
  if state(rec).base_done or rec.fuel_loops then
    local running = false
    for _, drill in ipairs(w.loop_drills) do
      if fuel(drill) > 0 then running = true; break end
    end
    if running then
      if got > 0 then return round(rec, todo, "collecting " .. item .. " from the loops") end
      return nil, "waiting for the " .. item .. " loops"
    end
  end
  -- (A belt line's fuel feeder, for its own burners, before mining by hand.)
  local action = M.feeder_fuel(rec, item, math.min(amount, 50))
  if action then return action end
  return mine(item, math.min(amount, 50), "mining " .. item)
end

function P.init(facade) M = facade end
P.xy = xy
P.insert = insert
P.take = take
P.round = round
P.visits_to = visits_to
P.planning = planning
P.mine = mine
P.from_stock = from_stock
P.get_coal = get_coal
return P
