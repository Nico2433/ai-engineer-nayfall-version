-- Getting anything else, where it comes from: the search centre, what is minable or farmable near, drills/chests/outlets that make an item, and the fuel the engineer's own drills supply.

local util = require("scripts.core.util")
local jobs = require("scripts.job.jobs")
local handcraft = require("scripts.core.handcraft")
local goals = require("scripts.production.goals")
local sources = require("scripts.knowledge.sources")
local supply = require("scripts.production.supply")
local ap_core = require("scripts.auto.autopilot_core")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_build = require("scripts.auto.autopilot_build")
local ap_place = require("scripts.auto.autopilot_place")
local ap_helpers = require("scripts.auto.autopilot_helpers")
local DRILL = ap_core.DRILL
local CHEST = ap_core.CHEST
local state = ap_core.state
local take = ap_actions.take
local route = ap_actions.route
local mine = ap_actions.mine
local craft = ap_acquire.craft
local build = ap_build.build
local unlocked = ap_place.unlocked
local H = ap_helpers.H
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- Getting anything else (acquire's last resort), from the game's prototypes rather than names: mined by
-- hand from what drops it nearby (rocks, trees, fish, plants, ore patches the character can mine),
-- smelted in a furnace fed by hand from such things, or spoiled from them. On Lignumis: gold ore from
-- stromatolites, smelted into the gold plates its burner drill needs. (On M: this file is at Lua's limit
-- of 200 locals.)

-- Where sources are looked for: home, which the mine jobs started here search around too (M.mine_near).
function P.search_center(rec)
  return state(rec).home or rec.entity.position
end

-- Whether something the engineer can mine by hand for `item` is within sources.REACH of home (the answer
-- is kept a while in storage: sources.present).
function P.minable_near(rec, item)
  return M.sources.hand_near(rec.entity.surface, item, M.search_center(rec))
end

-- Whether a resource patch giving `ore` is within sources.REACH of home: iron and copper plates come from
-- drill and furnace pairs on it (bootstrap); without one (Gleba: ore off stromatolites) they're smelted
-- by hand from what's mined (M.hand_smelt), like any other plate.
function P.ore_patch_near(rec, ore)
  local names = {}
  for _, src in ipairs(M.sources.of(ore)) do
    if src.resource then names[#names + 1] = src.name end
  end
  return M.sources.present(rec.entity.surface, "patch:" .. ore, names, M.search_center(rec))
end

-- Whether the build order's standard start fits here (a patch of each of its ores near home): observe's base_progress previews
-- its steps only then.
function P.vanilla_here(rec)
  for _, ore in ipairs(sources.START_ORES) do
    if not M.ore_patch_near(rec, ore) then return false end
  end
  return true
end

-- What the engineer's drills have dropped of `item` into their chests (a peat drill's by-product wood), taken
-- before mining it by hand: a trip for whatever they hold (up to `count`; the rest is mined on the next
-- decision). Only chests the engineer built. Nil when they hold none.
function P.from_drills(rec, w, item, count)
  local todo, got = {}, 0
  local chests, built = {}, rec.built or {}
  for _, pair in ipairs(w.burner_pairs or {}) do
    if pair.chest then chests[#chests + 1] = pair.chest end
  end
  for _, chest in ipairs(w.mine_chests or {}) do chests[#chests + 1] = chest end
  -- (And every owned outlet of the item, burner or electric: the same records the wait reads.)
  for _, o in ipairs(M.outlets(rec, item)) do chests[#chests + 1] = o.chest end
  local counted = {}
  for _, chest in ipairs(chests) do
    local own = chest.valid and chest.unit_number and built[chest.unit_number] == chest and not counted[chest.unit_number]
    if own then counted[chest.unit_number] = true end
    local n = own and chest.get_item_count(item) or 0
    if n > 0 and got < count then
      n = math.min(n, count - got)
      todo[#todo + 1] = take(chest, item, n)
      got = got + n
    end
  end
  -- (And what their furnaces finished: bricks from a stone drill into a furnace, plates of a pair.)
  for _, pair in ipairs(w.burner_pairs or {}) do
    local f = pair.furnace
    local own = f and f.valid and f.unit_number and built[f.unit_number] == f
    local n = own and f.get_output_inventory().get_item_count(item) or 0
    if n > 0 and got < count then
      todo[#todo + 1] = take(f)
      got = got + n
    end
  end
  if got > 0 then return route(rec, todo, "collecting " .. item .. " from the drills' chests and furnaces") end
end

-- A drill of its own on the world's fuel patch (Lignumis's peat), into a chest, once the engineer runs a few burner machines on it: built primed
-- with fuel (10 of it, enough for its first run), kept running by the ordinary refueling (it is one of the burners, refueled before
-- anything is mined), and emptied by maintenance's fuel step (from_chests) before it mines fuel by hand. Only on the general route, where
-- there is no coal loop; one drill; retried at most every 30 s. Nil when it isn't due or can't be built.
-- `wanted`: asked for by what burns it (a farm's seed loop, farm.lua), whatever the route and the burner count.
P.FUEL_DRILL_BURNERS = 3
P.FUEL_DRILL_TRIES = 3
function P.fuel_drill(rec, w, wanted)
  local s, e = state(rec), rec.entity
  if not wanted and (M.route(rec) ~= "general" or #w.burners < M.FUEL_DRILL_BURNERS) then return nil end
  if game.tick < (s.fuel_drill_at or 0) then return nil end
  -- (`fuel_drill_note`: the last time it was really asked, what came of it; not overwritten while the cooldown runs.)
  s.fuel_drill_note = "asked at " .. game.tick .. " with " .. #w.burners .. " burners"
  local fuel_item = goals.fuel_item(e.surface, e.force)
  s.fuel_drill_note = "fuel " .. tostring(fuel_item)
  if not fuel_item or fuel_item == "coal" then return nil end
  if not jobs.from_patch(fuel_item, rec) then s.fuel_drill_note = "fuel " .. fuel_item .. " is not from_patch"; return nil end
  local res = M.fuel_resource(fuel_item)
  s.fuel_drill_note = "resource " .. tostring(res)
  if not res then return nil end
  -- (Done only when an outlet of its own stands: a drill feeding someone else's chest isn't one.)
  if #M.outlets(rec, res) > 0 then s.fuel_drill_tries, s.fuel_drill_repairs = nil, nil; return nil end
  if type(s.fuel_drill_repairs) ~= "table" then s.fuel_drill_repairs = {} end
  -- (Retried at most every 30 s whatever came of it; a new drill is placed at most FUEL_DRILL_TRIES times, a missing chest tried as often.)
  s.fuel_drill_at = game.tick + 1800
  -- A drill of its own already stands there without its chest (placement was cut short): the chest first, even at the cap of new drills.
  for _, u in ipairs(w.unfed) do
    if u.ore == res and u.drill.valid and (s.fuel_drill_repairs[u.drill.unit_number] or 0) < M.FUEL_DRILL_TRIES then
      local p = u.drill.drop_position
      if e.get_item_count(CHEST) == 0 then
        if handcraft.count(e, CHEST) == 0 then return nil end
        craft(rec, CHEST, 1)
      end
      -- (A budget per drill: one that can't be finished doesn't use up the next one's.)
      s.fuel_drill_repairs[u.drill.unit_number] = (s.fuel_drill_repairs[u.drill.unit_number] or 0) + 1
      return {kind = "steps", describe = "finishing the " .. fuel_item .. " drill: its chest", args = {steps = {
        {action = "place", item = CHEST, x = math.floor(p.x) + 0.5, y = math.floor(p.y) + 0.5, exact = true}}}}
    end
  end
  if (s.fuel_drill_tries or 0) >= M.FUEL_DRILL_TRIES or s.skipped["chest:" .. res] then return nil end
  local action, why = build(rec, w, {kind = "chest", ore = res, target = 1, label = fuel_item .. " drill and chest", fuel = {drill = 10, furnace = 0}})
  if not action then s.fuel_drill_note = "build gave nothing: " .. tostring(why) end
  if action then
    action.describe = "burner demand has started: " .. action.describe .. " (its own " .. fuel_item .. ")"
    s.fuel_drill_note = "built an action for " .. res
    if action.goal then s.fuel_drill_tries = (s.fuel_drill_tries or 0) + 1 end
    return action
  end
end

-- The goals' burner lines aren't fuelled by mining by hand. Where the fuel comes out alone: a ring of four drills, which keeps
-- itself going (more loops where a ring has no room), get_coal taking the load they hold (`rec.fuel_loops`: they stand).
-- Where something comes with it: drills into chests of their own, emptied and refuelled by maintenance.
-- `rec.no_fuel_mine`: why none can be built.
function P.line_fuel_drill(rec, w)
  local s, e = state(rec), rec.entity
  local fuel = goals.fuel_item(e.surface, e.force)
  local res = fuel and jobs.starter_set() and M.fuel_resource(fuel)
  local drills = res and goals.fuel_drills(rec, fuel) or 0
  local ring = res and sources.feeds_drills(res, fuel)
  local looped = ring and w.count["loop:" .. res] or 0
  rec.fuel_loops = drills > 0 and looped > 0 or nil
  local goal
  if drills > 0 and not w.count.coal_belt then
    if not ring then
      if (w.count["chest:" .. res] or 0) < drills then
        goal = {kind = "chest", ore = res, target = drills, label = fuel .. " drill and chest", burn = fuel, fuel = {drill = 10, furnace = 0}}
      end
    elseif not s.skipped["ring:" .. res] then
      local rings = math.ceil(drills / 4)
      if (w.count["ring:" .. res] or 0) < rings then
        goal = {kind = "ring", ore = res, target = rings, label = "ring of four " .. fuel .. " drills", burn = fuel}
      end
    elseif looped < drills then
      goal = {kind = "loop", ore = res, target = drills, label = fuel .. " loop", burn = fuel}
    end
  end
  if not goal then
    rec.no_fuel_mine = nil
    return nil
  end
  if s.skipped[goal.kind .. ":" .. res] and goal.kind ~= "ring" or not M.ore_patch_near(rec, fuel) or not unlocked(e.force, {DRILL}) then
    rec.no_fuel_mine = "there's no room or patch here for " .. fuel .. " drills"
    return nil
  end
  local action, why, stuck = build(rec, w, goal)
  if stuck then
    s.skipped[goal.kind .. ":" .. res] = true
    if goal.kind ~= "ring" then rec.no_fuel_mine = why end
  end
  return action
end

-- The resource that gives `fuel`: the entity a fuel drill is placed on.
function P.fuel_resource(fuel)
  local names = {}
  for _, src in ipairs(M.sources.of(fuel)) do
    if src.resource then names[#names + 1] = src.name end
  end
  return (M.sources.by_yield(fuel, names) or names)[1]
end

-- The engineer's own drill and chest giving `fuel`: the best stocked (then the oldest), or nil. Not for coal, which
-- get_coal already collects.
function P.fuel_source(rec, fuel)
  local res = fuel ~= "coal" and M.fuel_resource(fuel)
  local best, most
  for _, o in ipairs(res and M.outlets(rec, res) or {}) do
    local n = o.chest.get_item_count(fuel)
    if not best or n > most or (n == most and o.drill.unit_number < best.drill.unit_number) then best, most = o, n end
  end
  return best
end
H.fuel_drill, H.fuel_source = M.fuel_drill, M.fuel_source

-- Raw item `item` hand-mined again and again (three finished hand-mine jobs, counted by jobs.lua from each job's result): one drill into a chest
-- of its own on its patch, built once, so the next asks are collected from the chest or waited for. Not planned while its own materials are being
-- acquired (building it asks for stone, which must not plan it again): `s.outlet_planning`. Nil when it isn't recurring yet, an outlet is up, or none
-- can be built (then it is not planned again until another hand-mine finished); the caller mines then.
P.RECURRING = 3
function P.recurring_outlet(rec, w, item)
  local s, e = state(rec), rec.entity
  local due = (s.hand_mined or {})[item] and s.hand_mined[item] >= M.RECURRING and (w.count["chest:" .. item] or 0) == 0
    and #M.outlets(rec, item) == 0 and (s.outlet_fails or {})[item] ~= (s.hand_mined[item] or 0) and not s.skipped["chest:" .. item]
  -- (A patch the starter's drill mines: Lignumis's gold-patch is deep, minable only with a fluid, and `build` takes an ore's name for
  -- its resource, which "gold-ore" isn't: it failed every ten seconds, feeding never went on.)
  if due and not s.outlet_planning and M.ore_patch_near(rec, item) and jobs.from_patch(item, rec) and unlocked(e.force, {DRILL, CHEST}) then
    s.base_look_at = nil
    local action, why, cannot = util.during(s, "outlet_planning", true, build, rec, w,
      {kind = "chest", ore = item, target = 1, label = item .. " drill and chest"})
    if action then
      action.describe = "recurring " .. item .. " by hand: " .. action.describe
      return action
    end
    -- (Can't be planned: not tried again until another hand-mine finished. "Not yet", still looking or gathering, is asked again.)
    if cannot then
      s.outlet_fails = s.outlet_fails or {}
      s.outlet_fails[item] = s.hand_mined[item]
    elseif s.base_look_at == game.tick then
      return nil, why
    end
  end
  return nil
end

-- Whether `other` comes out of the ground along with fuel `item`.
local function byproduct(rec, item, other)
  local res = item == goals.fuel_item(rec.entity.surface, rec.entity.force) and M.fuel_resource(item)
  return res and sources.yield(res, other) > 0 or false
end

-- What the engineer's own buildings and the chests it was given hold of `item` (a fuel drill's chest, a drill's output, a chest inside
-- a place it remembers), taken before mining it by hand: a trip for what they hold, up to `count`, the nearest first (production/supply.lua
-- tiers 1 and 2; the force's production, tier 3, is an errand, not a take). Nil when they hold none, or fewer than `least` (default 1).
function P.from_chests(rec, w, item, count, least)
  local todo, got, used = {}, 0, {}
  while got < count and #todo < 20 do
    local src = supply.find(rec, item, "normal", count - got, {exclude = used, max_tier = 2})
    if type(src) ~= "table" then break end
    used[src.unit] = true
    local n = math.min(src.avail, count - got)
    todo[#todo + 1] = take(src.entity, item, n)
    got = got + n
    -- (What else a fuel drill dropped in its chest comes along, or the chest fills and the drill stops.)
    local inv = src.entity.type == "container" and src.entity.get_inventory(defines.inventory.chest)
    for _, other in ipairs(inv and inv.get_contents() or {}) do
      if other.name ~= item and byproduct(rec, item, other.name) then todo[#todo + 1] = take(src.entity, other.name, other.count) end
    end
  end
  if got > 0 and got >= (least or 1) then return route(rec, todo, "collecting " .. item .. " from the chests") end
end

-- A mine job for `count` of `item`, searching around the same center minable_near checked.
function P.mine_near(rec, item, count)
  return mine(item, count, "gathering " .. item, M.search_center(rec))
end

-- Whether the engineer can come by `item`: it holds some, mines it nearby, or smelts or spoils it from such.
-- With `more`, only whether more can be gathered: what it holds of `item` itself doesn't count.
function P.obtainable(rec, item, depth, more)
  depth = depth or 0
  if depth > 4 then return false end
  if (not more and rec.entity.get_item_count(item) > 0) or M.minable_near(rec, item) then return true end
  -- (A farm goal of ours giving it: its harvest chest is a source, waited for while empty.)
  if #goals.farms_of(rec, item) > 0 then return true end
  if M.smelt_recipe(rec, item, depth + 1) then return true end
  for _, from in ipairs(M.reach.spoils_into(item)) do
    if M.obtainable(rec, from, depth + 1) then return true end
  end
  return false
end

-- Whether a goal making a farm's seeds (goals.ensure_seed_goal: `for_farm`) is still building its line while the goal now being decided
-- is another one: the farm's harvest is then kept for it. The seeds are what keeps the farm going, and the plates its parts are made of
-- come out of that harvest; a science goal that carried it all off left the seed goal nothing (and the farm, no seeds).
P.SEED_LIMIT = 36000 -- (ten minutes from the seed goal's start: whatever it is doing, the other goals go on)
P.SEED_HOLD = 9000 -- (two and a half minutes of game time)
function P.seed_pending(rec)
  local d = rec.deciding_goal
  if d and d.for_farm then return false end
  local harvested = 0
  for _, g in ipairs(goals.here(rec)) do
    if g.farm and g.status ~= "CANCELLED" then harvested = harvested + (g.farm.harvested or 0) end
  end
  for _, goal in ipairs(goals.here(rec)) do
    -- (Bounded: the harvest rots to stone in its chest in five minutes, so the reservation lasts SEED_HOLD ticks from the first harvest that
    -- came while the seed goal was still unbuilt; after that the goal that can use it takes it, whatever the seed goal is doing.)
    if harvested > 0 and not goal.reserve_since then goal.reserve_since = game.tick end
    local idle = (goal.reserve_since and game.tick - goal.reserve_since > M.SEED_HOLD) or game.tick - (goal.created or game.tick) > M.SEED_LIMIT
    if goal.for_farm and goal.status == "ACTIVE" and goal ~= d and not (goal.block and goal.block.placed) and not idle then return true end
  end
  return false
end

function P.init(facade) M = facade end
return P
