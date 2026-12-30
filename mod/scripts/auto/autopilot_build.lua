-- Building drills and their furnaces and chests (build) and putting back what was destroyed (repair).

local util = require("scripts.core.util")
local danger = require("scripts.knowledge.danger")
local how_near = require("scripts.knowledge.calm")
local geometry = require("scripts.core.geometry")
local claims = require("scripts.production.claims")
local jobs = require("scripts.job.jobs")
local crafts = require("scripts.crew.crafts")
local handcraft = require("scripts.core.handcraft")
local goals = require("scripts.production.goals")
local sources = require("scripts.knowledge.sources")
local reach = require("scripts.knowledge.reach")
local ap_core = require("scripts.auto.autopilot_core")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local DRILL = ap_core.DRILL
-- The chest a drill drops into: one that can be had where the engineer stands (goals.cell_kit), not a wooden one where no wood is.
local function chest_for(rec)
  local e = rec.entity
  return goals.cell_kit(e.force, false, reach.context(e.force, e.surface, e.position), nil, goals.outside.holdings(rec)).chest
end
local FURNACE = ap_core.FURNACE
local EAST = ap_core.EAST
local NORTH = ap_core.NORTH
local SOUTH = ap_core.SOUTH
local WEST = ap_core.WEST
local MAX_FAILS = ap_core.MAX_FAILS
local state = ap_core.state
local xy = ap_actions.xy
local drill_fits = ap_layout.drill_fits
local chest_spot = ap_layout.chest_spot
local owner_clear = ap_layout.owner_clear
local RING = ap_layout.RING
local find_spot = ap_layout.find_spot
local craft = ap_acquire.craft
local get_items = ap_acquire.get_items
local P = {}

-- Building drills

-- The ring of four grown from the first loop's pair, so there are four coal drills, not six: the pair's
-- east drill turned to face down the ring, and two more drills beside the pair (below it, else above).
local function grow_ring(rec, w, goal)
  local e = rec.entity
  local pair = w.loop_pairs[1]
  if not pair or pair.ore ~= goal.ore then return end
  local a, b = pair.west.position, pair.east.position
  for _, dy in ipairs({2, -2}) do
    local turn, close = dy > 0 and SOUTH or NORTH, dy > 0 and NORTH or SOUTH
    local c, d = {x = b.x, y = b.y + dy}, {x = a.x, y = a.y + dy}
    if drill_fits(e.surface, e.force, goal.ore, c, WEST) and drill_fits(e.surface, e.force, goal.ore, d, close)
      and owner_clear(e.surface, e.force, d) then
      local action, waiting, busy = get_items(rec, w, {{DRILL, 2}, {goal.burn or "coal", 1}}, goal.label)
      if busy then return action, waiting end
      return {kind = "steps", describe = "growing the coal loop into a " .. goal.label, goal = goal, spot = a, args = {steps = {
        {action = "pick_up", x = b.x, y = b.y},
        {action = "place", item = DRILL, x = b.x, y = b.y, direction = turn},
        {action = "place", item = DRILL, x = c.x, y = c.y, direction = WEST},
        {action = "place", item = DRILL, x = d.x, y = d.y, direction = close},
        {action = "insert", item = goal.burn or "coal", count = 1, x = c.x, y = c.y},
      }}}
    end
  end
end

-- (build_electric, below, with the electric drills, is set on this module by autopilot.)

local function build(rec, w, goal)
  local e = rec.entity
  -- No more burner drills once the coal belt runs (electric drills are in by then), but for one in the pack that puts a lost pair back
  -- and a dry pair that is moved (`from`: it got an electric one beside it instead, again and again).
  if (goal.kind == "pair" or goal.kind == "chest") and w.count.coal_belt and not goal.from and not (goal.back and e.get_item_count(DRILL) > 0) then return P.build_electric(rec, w, goal) end
  local round = goal.kind == "loop" or goal.kind == "ring"
  if round and not reach.burns(reach.burner(prototypes.entity[DRILL]), goal.burn or goal.ore) then
    return nil, {code = "drill_no_burn", ore = goal.ore, drill = DRILL}, true
  end
  if round and not sources.feeds_drills(goal.ore, goal.burn or goal.ore) then
    return nil, {code = "ring_would_jam", ore = goal.ore}, true
  end
  if goal.kind == "ring" then
    local action, waiting = grow_ring(rec, w, goal)
    if action or waiting then return action, waiting end
  end
  -- A furnace left without its drill (or the hand-fed one from bootstrap) gets the drill behind it.
  local reuse
  if goal.kind == "pair" then
    for _, furnace in ipairs(w.orphans) do
      local p = {x = furnace.position.x, y = furnace.position.y - 2}
      if drill_fits(e.surface, e.force, goal.ore, p, SOUTH) then reuse = p; break end
    end
  end
  local p, why = reuse, nil
  if not p then
    local looking
    p, why, looking = find_spot(rec, w, goal)
    if not p then return nil, why, not looking end
  end
  -- Fuel for the drill and its furnace: goal.fuel when an order sized it (M.starter), else 5 each; this
  -- world's fuel (coal on Nauvis, Lignumis's peat). Coal loops and rings burn the coal they mine.
  local fuel = goal.fuel or {drill = util.PRIME_FUEL, furnace = util.PRIME_FUEL}
  -- (goal.burn: an order's starter, the fuel jobs.starter_fuel found for the drill.)
  local burn = goal.burn or ((goal.kind == "pair" or goal.kind == "chest") and goals.work_fuel(e, fuel.drill + fuel.furnace)) or "coal"
  local chest = goal.kind == "chest" and chest_for(rec) or nil
  local list
  -- (goal.from: a pair whose ore ran out, picked up and put here.)
  local from = goal.from
  if goal.kind == "pair" then list = {{DRILL, from and 0 or 1}, {FURNACE, (from or reuse) and 0 or 1}, {burn, fuel.drill + fuel.furnace}}
  elseif goal.kind == "loop" then list = {{DRILL, 2}, {burn, 1}}
  elseif goal.kind == "ring" then list = {{DRILL, 4}, {burn, 1}}
  else list = {{DRILL, 1}, {chest, 1}, {burn, fuel.drill}} end
  local action, waiting, busy = get_items(rec, w, list, goal.label, goal.back and {first = 2} or nil)
  if busy then return action, waiting end
  local steps = {}
  for _, x in ipairs(from and {from.drill, from.furnace} or {}) do steps[#steps + 1] = {action = "pick_up", x = x.position.x, y = x.position.y} end
  if goal.kind == "pair" then
    steps[#steps + 1] = {action = "place", item = DRILL, x = p.x, y = p.y, direction = SOUTH}
    if not reuse then steps[#steps + 1] = {action = "place", item = FURNACE, x = p.x, y = p.y + 2} end
    steps[#steps + 1] = {action = "insert", item = burn, count = fuel.drill, x = p.x, y = p.y}
    steps[#steps + 1] = {action = "insert", item = burn, count = fuel.furnace, x = p.x, y = p.y + 2}
  elseif goal.kind == "loop" then
    steps[1] = {action = "place", item = DRILL, x = p.x, y = p.y, direction = EAST}
    steps[2] = {action = "place", item = DRILL, x = p.x + 2, y = p.y, direction = WEST}
    steps[3] = {action = "insert", item = burn, count = 1, x = p.x, y = p.y}
  elseif goal.kind == "ring" then
    for _, r in ipairs(RING) do
      steps[#steps + 1] = {action = "place", item = DRILL, x = p.x + r[1], y = p.y + r[2], direction = r[3]}
    end
    steps[#steps + 1] = {action = "insert", item = burn, count = 1, x = p.x, y = p.y}
  else
    local c = chest_spot(p)
    steps[1] = {action = "place", item = DRILL, x = p.x, y = p.y, direction = SOUTH}
    steps[2] = {action = "place", item = chest, x = c.x, y = c.y, exact = true}
    steps[3] = {action = "insert", item = burn, count = fuel.drill, x = p.x, y = p.y}
  end
  return {kind = "steps", args = {steps = steps}, describe = (from and "moving a dry " or "building a ") .. goal.label, goal = goal, spot = p}
end

-- The job putting a pair back that enemies destroyed (M.pairs_back, M.pair_for), or nil: not while they are still at the spot, as what
-- autopilot_rebuild puts back (the engineer walked into the raid that had just taken them).
function P.put_back(rec, w, goal)
  local e, action = rec.entity, build(rec, w, goal)
  -- (Two questions: will it stand there - a nest or worm holds the ground - and may it go now.)
  local a = action and action.spot and danger.assess(e.surface, action.spot, e.force)
  if a and (a.level == "deadly" and a.base or not how_near.may(e, action.spot, "work").go) then
    return nil
  end
  return action
end

-- Coal drills that don't come round in a loop (a ring or loop built wrong or cut short) are picked up, so
-- the goal builds them again properly. A drill that feeds nothing else (its furnace or chest is gone, or
-- wasn't placed) gets one, or is picked up after two failed tries.
local function repair(rec, w)
  local s, e = state(rec), rec.entity
  -- Once the coal belt runs, the burner coal drills come out (less pollution, more room): coal for the
  -- furnaces comes off the belt.
  if w.count.coal_belt and #w.loop_drills > 0 and (s.fails["pick:burners"] or 0) < MAX_FAILS then
    local steps = {}
    for i = 1, math.min(#w.loop_drills, 8) do
      local x, y = xy(w.loop_drills[i])
      steps[#steps + 1] = {action = "pick_up", x = x, y = y}
    end
    return {kind = "steps", args = {steps = steps}, describe = "picking up the burner coal drills: coal comes off the coal belt now", fix = "pick:burners"}
  end
  -- A ring that couldn't grow from the first loop's pair replaces it: four coal drills, not six.
  local pair = w.loop_pairs[1]
  if pair and (w.count["ring:" .. pair.ore] or 0) > 0 then
    local a, b = pair.west.position, pair.east.position
    return {kind = "steps", describe = "picking up the first coal loop, now that the ring of four is up", args = {steps = {
      {action = "pick_up", x = a.x, y = a.y}, {action = "pick_up", x = b.x, y = b.y}}}}
  end
  -- A pickup that keeps failing (a full inventory, a drill out of reach) is given up on after a few
  -- tries, so it can't hold up everything else.
  local function can_pick(drill) return (s.fails["pick:" .. drill.unit_number] or 0) < MAX_FAILS end
  local stray
  for _, drill in ipairs(w.broken) do
    if can_pick(drill) then stray = drill; break end
  end
  if not stray then
    for _, u in ipairs(w.unfed) do
      if u.ore == "coal" and can_pick(u.drill) then stray = u.drill; break end
    end
  end
  if stray then
    local x, y = xy(stray)
    return {kind = "pickup", args = {x = x, y = y}, describe = "picking up a coal drill that isn't in a loop, to rebuild it",
      fix = "pick:" .. stray.unit_number}
  end
  for _, u in ipairs(w.unfed) do
    local drill = u.drill
    local fix = "fix:" .. drill.unit_number
    local x, y = xy(drill)
    if (s.fails[fix] or 0) >= 2 then
      if can_pick(drill) then
        return {kind = "pickup", args = {x = x, y = y}, describe = "picking up a drill that feeds nothing", fix = "pick:" .. drill.unit_number}
      end
    else
      local item, spot
      if u.ore == "stone" then
        item = chest_for(rec)
        local p = drill.drop_position
        spot = geometry.tile_center(p.x, p.y)
      else
        item, spot = FURNACE, jobs.feed_spot(drill, prototypes.entity[FURNACE])
      end
      -- What the ore lines or the lab are about to put there has the ground: they moved the old furnace out for it,
      -- so it doesn't go back and the drill comes out too.
      local taken = false
      if spot then
        local box = geometry.box_around(spot, prototypes.item[item].place_result.tile_width / 2)
        local planned = claims.planned({science_spot = s.science_spot, ore_plan = s.ore_plan, coal_line = s.coal_line,
          growing = s.growing, skipped = s.skipped}, false, e.surface.name)
        for _, a in ipairs(planned) do taken = taken or geometry.overlaps(box, a) end
      end
      if taken then
        if can_pick(drill) then
          return {kind = "pickup", args = {x = x, y = y}, describe = "picking up a drill whose ground the new layout needs",
            fix = "pick:" .. drill.unit_number}
        end
      elseif not spot then
        s.fails[fix] = 2
      elseif e.get_item_count(item) > 0 or (not crafts.busy(rec) and handcraft.count(e, item) > 0) then
        -- A steps job waits for the crafting.
        if e.get_item_count(item) == 0 then craft(rec, item, 1) end
        return {kind = "steps", args = {steps = {{action = "place", item = item, x = spot.x, y = spot.y, exact = true}}},
          describe = "fixing a drill that feeds nothing", fix = fix}
      end
      -- Can't make the missing piece yet: the goals below gather for it, so leave it for now.
    end
  end
end

P.build = build
P.repair = repair
return P
