-- Farms: goals.lua's farm goals (goal.farm), built and kept here. An agricultural tower the force can use is
-- placed where most of its cells can be planted (the plant's planting tiles, free of buildings and plants,
-- out of other goals' and towers' areas), warm where machines freeze (a heat source, or a compat pack that
-- heats our builds there), with an inserter taking its harvest into a chest beside it (logistics, allowed in
-- its area) and, for an electric tower, a pole line from the network. Then the tower is kept fuelled and
-- seeded: from the engineer, starter chests near home (taken from, as the owner asked for the farm), seeds the
-- plant gives back into the chest, or made. Seeds that don't come back run out: that's said once ("no more
-- <seed>: <how to get more>"), never a self-running line. The harvest stays in the chest (the build order's
-- gathering takes from it). Status is read from the world (evaluate), like goals.lua's.
--
-- Prototypes and the map only; every list is sorted or scanned in a fixed order, so every peer chooses alike.
local util = require("scripts.util")
local goals = require("scripts.goals")
local reach = require("scripts.reach")
local site = require("scripts.site")
local compat = require("scripts.compat.loader")
local M = {}

local EVAL_TICKS = 120
-- Sites: a grid around home this far (any tile), or this far for a plant's planting tiles.
local GRID_SEARCH, TILE_SEARCH = 48, 256
-- One search stays bounded within its tick: candidates at most (each a couple of cheap checks: keep-out areas,
-- buildable, warm), of those tried at most (an inserter and chest beside it), sites scored at most (each counts
-- its cells), and power lines tried at most for an electric tower.
local MAX_CANDIDATES, MAX_TRIED, MAX_SITES, MAX_LINES = 1200, 300, 40, 5
-- The tower's fuel is topped up to FUEL_FILL once under FUEL_LOW; seeds once under SEED_LOW, SEED_BATCH at most.
local FUEL_LOW, FUEL_FILL = 1, 5
local SEED_LOW, SEED_BATCH = 2, 50
-- A burner inserter's fuel, put in when it has none.
local INSERTER_FUEL = 5
-- Seeds made by hand at a time, when the seed is makeable.
local SEED_MAKE = 10
local MAKE_CHECK = 1800

local function find(surface, item, p)
  local e = prototypes.item[item] and prototypes.item[item].place_result
  return e and surface.find_entities_filtered{name = e.name, position = p, radius = 0.6}[1] or nil
end

-- The farm's tower at p: only the tower bound to it (F.unit, F.force): the standing one a farm was added on,
-- or the one the engineer built for it (M.placed). Any other there (rebuilt, a replacement of the same kind,
-- another force's, one the engineer didn't build) gives nil, true: the goal is blocked, never carried over
-- with its harvest count. Older farms, from before towers were bound (no F.bind), bind the one there once,
-- only when it's the engineer's own build (`rec`: in rec.built, the engineer's force): any other is a foreign
-- or replacement tower, so the goal blocks until it's added again on that tower (the goal tool's x, y).
local function tower_of(surface, F, p, rec)
  local t = find(surface, F.tower, p)
  if not t then return nil end
  if F.unit then
    if t.unit_number ~= F.unit or (F.force and t.force.name ~= F.force) then return nil, true end
    return t
  end
  if F.bind then return nil, true end
  if not (rec and rec.entity and rec.entity.valid and t.force == rec.entity.force and (rec.built or {})[t.unit_number] == t) then
    return nil, true
  end
  F.unit, F.force = t.unit_number, t.force.name
  return t
end

M.tower_of = tower_of -- (tests)

-- jobs' place (jobs.on_placed, set by control.lua): a tower the engineer built for one of its farm goals, at
-- the goal's tower spot, is bound to it (unit number and force), harvest counted from zero.
function M.placed(rec, entity)
  if not (entity and entity.valid and entity.unit_number) then return end
  local p = entity.position
  for _, goal in ipairs(goals.list(rec.id)) do
    local F = goal.farm
    local at = F and F.site and F.site.tower
    if at and F.bind and not F.unit and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name
      and entity.name == F.entity and math.abs(at.x - p.x) < 0.6 and math.abs(at.y - p.y) < 0.6 then
      F.unit, F.force, F.harvested = entity.unit_number, entity.force.name, 0
    end
  end
end

-- The direction (0-3) whose inserter drops toward (vx, vy), as cells.lua's.
local function inserter_dir(name, vx, vy)
  local drop = prototypes.entity[name].inserter_drop_position
  local x, y = drop.x or drop[1], drop.y or drop[2]
  for d = 0, 3 do
    if x * vx + y * vy > 0.5 then return d end
    x, y = -y, x
  end
  return 0
end

-- Whether `name` at p stays warm: no freezing here, a heat source reaches it, or a compat pack heats it.
local function warm(surface, name, p, dir)
  local proto = prototypes.entity[name]
  if not site.needs_heat(surface, proto) then return true end
  return site.warm(surface, name, p, dir) or compat.heats(surface, name, p)
end

local function cell_of(t, g, p)
  return {math.floor((p.x - t.x) / g + 0.5), math.floor((p.y - t.y) / g + 0.5)}
end

-- The inserter, chest (and pole) beside a tower at t: on the first side (east, west, south, north; middle,
-- then either side) where they can be built and stay warm. Nil when none fits.
local SIDES = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}}
local function layout(e, F, t, half)
  local surface, force = e.surface, e.force
  local ins = prototypes.item[F.inserter].place_result.name
  local chest = prototypes.item[F.chest].place_result.name
  local pole = F.pole and prototypes.item[F.pole].place_result.name
  local out = half + 0.5
  for _, v in ipairs(SIDES) do
    local u = {-v[2], v[1]}
    for _, k in ipairs({0, -1, 1}) do
      local ip = {x = t.x + v[1] * out + u[1] * k, y = t.y + v[2] * out + u[2] * k}
      local cp = {x = ip.x + v[1], y = ip.y + v[2]}
      local dir = inserter_dir(ins, v[1], v[2])
      -- (The chest past the inserter is a farm's output chest: allowed FARM_ADJACENT out, as placing it is.)
      if util.can_build(surface, force, ins, ip, dir) and util.can_build(surface, force, chest, cp, 0, nil, site.FARM_ADJACENT)
          and warm(surface, ins, ip, dir) and warm(surface, chest, cp, 0) then
        local pp
        for _, q in ipairs(pole and {k + 1, k - 1} or {}) do
          if not pp and q >= -1 and q <= 1 then
            local c = {x = t.x + v[1] * out + u[1] * q, y = t.y + v[2] * out + u[2] * q}
            if util.can_build(surface, force, pole, c, 0) and warm(surface, pole, c, 0) then pp = c end
          end
        end
        if not pole or pp then return {inserter = ip, dir = dir, chest = cp, pole = pp} end
      end
    end
  end
end

local function overlaps_any(box, list)
  for _, k in ipairs(list) do
    if site.overlaps(box, k) then return true end
  end
  return false
end

-- Where the tower goes: candidates nearest home first (the plant's planting tiles when it names any, else a
-- grid), each buildable, out of the keep-out areas, warm, with its inserter and chest; scored by the cells it
-- can plant (none lost to its own logistics) plus the compat packs' bonus; the best wins (nearest on a tie).
function M.find_site(rec, goal, h, C)
  local F, e = goal.farm, rec.entity
  local surface, force = e.surface, e.force
  local proto = prototypes.entity[F.entity]
  local home = F.home or e.position
  local own = site.tower_box(proto, {x = 0, y = 0})
  local half_tiles = (proto.tile_width or 3) / 2
  local g = proto.growth_grid_tile_size or 3
  local keep = C.keep_out(rec, h.state(rec), h)
  local odd = (proto.tile_width or 3) % 2 == 1
  local function snap(v) return odd and (math.floor(v) + 0.5) or math.floor(v + 0.5) end
  local cands, seen = {}, {}
  local function add(x, y)
    local p = {x = snap(x), y = snap(y)}
    local k = p.x .. "," .. p.y
    if not seen[k] then seen[k] = true; cands[#cands + 1] = p end
  end
  local tiles = site.plant_tiles(F.plant)
  if tiles then
    -- Growing radii, the tiles of each sorted nearest first: the nearest MAX_CANDIDATES cells' worth, without reading
    -- every tile out to TILE_SEARCH when some are close.
    for _, r in ipairs({32, 64, 128, TILE_SEARCH}) do
      local found = surface.find_tiles_filtered{name = tiles, position = home, radius = r}
      if #found > 0 then
        local list = {}
        for _, t in ipairs(found) do list[#list + 1] = t.position end
        table.sort(list, function(a, b)
          local da, db = util.distance(a, home), util.distance(b, home)
          if da ~= db then return da < db end
          if a.x ~= b.x then return a.x < b.x end
          return a.y < b.y
        end)
        cands, seen = {}, {}
        for _, t in ipairs(list) do
          add(math.floor(t.x / g) * g + g / 2, math.floor(t.y / g) * g + g / 2)
          if #cands >= MAX_CANDIDATES then break end
        end
        if #cands >= MAX_SITES then break end
      end
    end
  else
    for x = -GRID_SEARCH, GRID_SEARCH, g do
      for y = -GRID_SEARCH, GRID_SEARCH, g do add(home.x + x, home.y + y) end
    end
  end
  table.sort(cands, function(a, b)
    local da, db = util.distance(a, home), util.distance(b, home)
    if da ~= db then return da < db end
    if a.x ~= b.x then return a.x < b.x end
    return a.y < b.y
  end)
  local scored, cold, blocked, tried = {}, false, 0, 0
  for i, t in ipairs(cands) do
    if #scored >= MAX_SITES or tried >= MAX_TRIED or i > MAX_CANDIDATES then break end
    local box = {left_top = {x = t.x + own.left_top.x, y = t.y + own.left_top.y},
      right_bottom = {x = t.x + own.right_bottom.x, y = t.y + own.right_bottom.y}}
    if not overlaps_any(box, keep) and util.can_build(surface, force, F.entity, t, 0) then
      if not warm(surface, F.entity, t, 0) then
        cold = true
      else
        tried = tried + 1
        local parts = layout(e, F, t, half_tiles)
        if parts then
          local n, total, centers = site.plantable(surface, F.entity, t, {plant = F.plant, free = true})
          -- (Cells its own logistics take.)
          local lost = {}
          for _, p in ipairs({parts.inserter, parts.chest, parts.pole}) do
            local c = cell_of(t, g, p)
            lost[c[1] .. "," .. c[2]] = true
          end
          local kept = {}
          for _, c in ipairs(centers) do
            local k = cell_of(t, g, c)
            if not lost[k[1] .. "," .. k[2]] then kept[#kept + 1] = c end
          end
          if #kept > 0 then
            local bonus = compat.site_bonus(surface, F.entity, kept)
            scored[#scored + 1] = {tower = t, parts = parts, cells = #kept, total = total, bonus = bonus, score = #kept + bonus,
              order = #scored}
          end
        else
          blocked = blocked + 1
        end
      end
    end
  end
  table.sort(scored, function(a, b)
    if a.score ~= b.score then return a.score > b.score end
    return a.order < b.order
  end)
  for i, s in ipairs(scored) do
    if i > (F.electric and MAX_LINES or 1) then break end
    local line
    if F.electric then
      local poles = C.network_poles(e, s.tower)
      line = poles[1] and C.pole_line(e, poles[1].position, s.parts.pole, C.wire_reach(), keep)
    end
    if not F.electric or line then
      -- (Wild plants of other kinds and trees in its area: the tower harvests those too, Gleba's funneltrunk and
      -- water-cane giving wood.)
      local box = site.tower_box(proto, s.tower)
      local wild, seen_wild = {}, {}
      for _, p in ipairs(surface.find_entities_filtered{type = {"plant", "tree"}, area = box}) do
        if p.name ~= F.plant and not seen_wild[p.name] then seen_wild[p.name] = true; wild[#wild + 1] = p.name end
      end
      table.sort(wild)
      return {tower = s.tower, inserter = s.parts.inserter, dir = s.parts.dir, chest = s.parts.chest, pole = s.parts.pole,
        line = line, cells = s.cells, total = s.total, bonus = s.bonus, wild = #wild > 0 and wild or nil}
    end
  end
  if #scored > 0 then
    local best = scored[1].tower
    local pole = C.network_poles(e, best)[1]
    return nil, "no power line reaches a site for the " .. F.tower .. " from the electric network (the best at " ..
      serpent.line(util.pos(best)) .. (pole and (", " .. math.floor(util.distance(pole.position, best)) .. " tiles from a powered pole")
        or ", no powered pole within 200 tiles") .. ")"
  end
  return nil, "no spot for the " .. F.tower .. " near home: none where it can be built with cells to plant" ..
    (tiles and (" (" .. F.plant .. " needs " .. table.concat(tiles, ", ") .. ")") or "") ..
    (cold and ", and the spots found would leave it frozen (it needs heat)" or "") ..
    (blocked > 0 and ", or no room beside it for an inserter and a chest" or "")
end

-- What a standing tower (and a reused chest) already hold of the product when the farm takes them over: counted
-- as seen, so only what comes after counts as harvest (stock there doesn't complete the goal).
local function baseline(F, tower, chest, item)
  local out = tower.get_inventory(defines.inventory.agricultural_tower_output)
  F.chest_base = chest and chest.get_item_count(item) or 0
  F.seen = F.chest_base + (out and out.get_item_count(item) or 0)
end

-- The site of a farm on a tower already standing (goal.farm.at, goals.add_farm_at): an inserter of the force
-- already taking from it into a chest, else a new inserter and chest on a free side, as layout places them.
function M.existing_site(rec, goal)
  local F, e = goal.farm, rec.entity
  local surface = e.surface
  local tower, replaced = tower_of(surface, F, F.at, rec)
  if not tower then
    return nil, "the " .. F.tower .. " at " .. serpent.line(F.at) .. (replaced and " was replaced by another one; add the goal again to use it" or " is gone")
  end
  local proto = tower.prototype
  local t = tower.position
  local n, total = site.plantable(surface, F.entity, t, {plant = F.plant, free = true})
  local b = tower.bounding_box
  local around = {{b.left_top.x - 1.5, b.left_top.y - 1.5}, {b.right_bottom.x + 1.5, b.right_bottom.y + 1.5}}
  local inserters = surface.find_entities_filtered{type = "inserter", force = e.force, area = around}
  table.sort(inserters, function(a, c)
    if a.position.x ~= c.position.x then return a.position.x < c.position.x end
    return a.position.y < c.position.y
  end)
  -- (By where it picks up and drops: an inserter's targets are only set once it has run.)
  local function on(p, box)
    return p.x >= box.left_top.x and p.x <= box.right_bottom.x and p.y >= box.left_top.y and p.y <= box.right_bottom.y
  end
  for _, ins in ipairs(inserters) do
    local drop = ins.drop_target or surface.find_entities_filtered{position = ins.drop_position, force = e.force,
      type = {"container", "logistic-container"}}[1]
    local ii = ins.prototype.items_to_place_this
    local ci = drop and drop.prototype.items_to_place_this
    if (ins.pickup_target == tower or on(ins.pickup_position, b)) and drop and (drop.type == "container" or drop.type == "logistic-container")
        and drop.force == e.force and ii and ii[1] and ci and ci[1] then
      F.inserter, F.chest = ii[1].name, ci[1].name
      -- (Its own fuel, not the kit inserter's; and what the chest held already isn't harvest.)
      F.inserter_fuel = ins.prototype.burner_prototype and goals.burner_fuel(ins.prototype, surface, e.force, F.home or e.position) or nil
      baseline(F, tower, drop, goal.item)
      return {tower = t, inserter = ins.position, dir = util.direction_index(ins.direction) or 0, chest = drop.position,
        cells = n, total = total, bonus = 0, existing = true, reused = true}
    end
  end
  baseline(F, tower, nil, goal.item)
  local parts = layout(e, F, t, (proto.tile_width or 3) / 2)
  if not parts then return nil, "no room beside the " .. F.tower .. " at " .. serpent.line(util.pos(t)) .. " for an inserter and a chest" end
  return {tower = t, inserter = parts.inserter, dir = parts.dir, chest = parts.chest, pole = parts.pole, cells = n, total = total,
    bonus = 0, existing = true}
end

-- Take steps from starter chests near home for `wants` ({item, count} list): {steps, got = {item = n}}.
local function starter_takes(F, e, wants)
  local steps, got = {}, {}
  local chests = e.surface.find_entities_filtered{position = F.home or e.position, radius = goals.STARTER_RADIUS,
    type = {"container", "logistic-container"}, force = "neutral"}
  table.sort(chests, function(a, b)
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    return a.position.y < b.position.y
  end)
  for _, want in ipairs(wants) do
    local item, n = want[1], want[2]
    for _, c in ipairs(chests) do
      local have = n > 0 and c.get_item_count(item) or 0
      if have > 0 then
        local k = math.min(have, n)
        steps[#steps + 1] = {action = "take", item = item, count = k, x = c.position.x, y = c.position.y}
        got[item] = (got[item] or 0) + k
        n = n - k
      end
    end
  end
  return steps, got
end

local function job(goal, steps, describe)
  return {kind = "steps", describe = describe, args = {steps = steps},
    info = {goal_id = goal.id, origin = goal.origin, label = "farm for " .. goal.item}}
end

-- Whether the seed can be made here now (asked every MAKE_CHECK ticks: a reach context costs a few ms).
local function seed_makeable(rec, F)
  if F.make_at and game.tick < F.make_at then return F.makeable end
  local e = rec.entity
  F.make_at = game.tick + MAKE_CHECK
  local r = e.force.recipes[F.seed]
  F.makeable = (r ~= nil and r.enabled or false) and reach.makeable(reach.context(e.force, e.surface, F.home or e.position), F.seed) or false
  return F.makeable
end

-- Out of seeds: said once (the owner's goals wake the AI with goal_blocked; the goal itself keeps running, its
-- plants still grow and are harvested).
local function out_of_seeds(rec, goal, h, left)
  local F = goal.farm
  if F.out_of_seeds then return end
  local how = goals.how_to_get and goals.how_to_get(rec, F.seed) or "none can be had here yet"
  F.out_of_seeds = "no more " .. F.seed .. ": " .. how ..
    (left > 0 and (" (the tower still has " .. left .. " to plant)") or "")
  h.tell(rec, "The " .. goal.item .. " farm: " .. F.out_of_seeds .. ".")
  if goal.origin == "PLAYER" then
    util.emit(rec.id, "goal_blocked", {goal = goal.id, item = goal.item, result = "seeds running out: " .. F.out_of_seeds})
  end
end

-- Keeping the tower going: fuel (a burner tower), seeds, and the inserter's fuel. A steps job, or nil and why.
local function supply(rec, w, goal, h, tower)
  local F, e = goal.farm, rec.entity
  local takes, inserts, gather = {}, {}, {}
  local tp = tower.position
  if F.fuel then
    local inv = tower.get_fuel_inventory()
    local have = inv and inv.get_item_count() or 0
    if inv and have < FUEL_LOW then
      local want = FUEL_FILL - have
      local held = e.get_item_count(F.fuel)
      local steps, got = starter_takes(F, e, held < want and {{F.fuel, want - held}} or {})
      for _, s in ipairs(steps) do takes[#takes + 1] = s end
      local n = math.min(want, held + (got[F.fuel] or 0))
      if n > 0 then inserts[#inserts + 1] = {action = "insert", item = F.fuel, count = n, x = tp.x, y = tp.y}
      else gather[#gather + 1] = {F.fuel, want} end
    end
  end
  local input = tower.get_inventory(defines.inventory.agricultural_tower_input)
  local in_tower = input and input.get_item_count(F.seed) or 0
  if in_tower < SEED_LOW then
    local held = e.get_item_count(F.seed)
    local steps, got = starter_takes(F, e, {{F.seed, SEED_BATCH - held}})
    for _, s in ipairs(steps) do takes[#takes + 1] = s end
    local n = held + (got[F.seed] or 0)
    -- (Seeds the plant gave back, in the farm's chest.)
    local chest = F.site and find(e.surface, F.chest, F.site.chest)
    local back = chest and math.min(chest.get_item_count(F.seed), SEED_BATCH - n) or 0
    if back > 0 then
      takes[#takes + 1] = {action = "take", item = F.seed, count = back, x = chest.position.x, y = chest.position.y}
      n = n + back
    end
    if n > 0 then
      inserts[#inserts + 1] = {action = "insert", item = F.seed, count = n, x = tp.x, y = tp.y}
      F.out_of_seeds = nil
    elseif seed_makeable(rec, F) then
      gather[#gather + 1] = {F.seed, SEED_MAKE}
      F.out_of_seeds = nil
    else
      out_of_seeds(rec, goal, h, in_tower)
    end
  end
  local ins = find(e.surface, F.inserter, F.site.inserter)
  local fi = ins and ins.get_fuel_inventory()
  if fi and fi.is_empty() and F.inserter_fuel and e.get_item_count(F.inserter_fuel) > 0 then
    local p = ins.position
    inserts[#inserts + 1] = {action = "insert", item = F.inserter_fuel, count = math.min(INSERTER_FUEL, e.get_item_count(F.inserter_fuel)), x = p.x, y = p.y}
  end
  if #takes + #inserts > 0 then
    for _, s in ipairs(inserts) do takes[#takes + 1] = s end
    return job(goal, takes, "keeping the " .. goal.item .. " farm fuelled and seeded")
  end
  if #gather > 0 then
    local action, waiting, busy = h.get_items(rec, w, gather, goal.item .. " farm")
    if busy then return action, waiting end
  end
  return nil, F.out_of_seeds or nil
end

-- What the farm still needs placed: {item, {position, direction}} (the pole line, the tower, the chest, the
-- inserter (after what it takes from and drops into), the tower's pole).
local function places(F)
  local S = F.site
  local out = {}
  for _, p in ipairs(S.line or {}) do out[#out + 1] = {F.pole, {position = p}} end
  out[#out + 1] = {F.tower, {position = S.tower, seed = F.seed}}
  out[#out + 1] = {F.chest, {position = S.chest, farm_chest = true, exact = true}}
  out[#out + 1] = {F.inserter, {position = S.inserter, direction = S.dir}}
  if S.pole then out[#out + 1] = {F.pole, {position = S.pole}} end
  return out
end

-- The next job for a farm goal, or nil and what it waits for. `C` is cells.lua (keep-out areas, power lines).
function M.decide(rec, w, goal, h, C)
  M.evaluate(rec, goal)
  if goal.status ~= "ACTIVE" and goal.status ~= "COMPLETE" then return nil end
  local F, e = goal.farm, rec.entity
  if not F.site then
    local s, why
    if F.at then s, why = M.existing_site(rec, goal) else s, why = M.find_site(rec, goal, h, C) end
    if not s then
      goals.block(rec, goal, "NO_PLACEMENT", why)
      return nil, why
    end
    F.site, F.area = s, site.tower_box(prototypes.entity[F.entity], s.tower)
    goals.touch(goal, rec.id)
    if s.existing then
      -- What runs by itself and what doesn't, said plainly.
      h.tell(rec, "Farming " .. goal.item .. " with the " .. F.tower .. " at " .. serpent.line(util.pos(s.tower)) .. ": " .. s.cells ..
        " of " .. s.total .. " cells can grow " .. F.seed .. ". Automated: planting, " .. (F.fuel and ("its " .. F.fuel .. ", ") or "") ..
        "seeds while there are any, and the harvest into the chest at " .. serpent.line(util.pos(s.chest)) ..
        (s.reused and " (its inserter and chest already there)" or "") .. ". Not automated yet: moving the harvest on to furnaces.")
    else
      h.tell(rec, "Farming " .. goal.item .. ": a " .. F.tower .. " at " .. serpent.line(util.pos(s.tower)) .. ", " .. s.cells ..
        " of " .. s.total .. " cells plantable" .. (s.bonus > 0 and (" (planet preference +" .. s.bonus .. ")") or "") ..
        ", the harvest into a chest; seeds: " .. (F.self_seeding and "self-seeding" or "finite") ..
        (s.wild and ("; it also harvests the wild " .. table.concat(s.wild, ", ") .. " in its area") or "") .. ".")
    end
  end
  local surface = e.surface
  local t = F.site.tower
  -- Fuel and seeds held go into the tower (steps after placing it).
  local function primed(steps)
    if F.fuel and e.get_item_count(F.fuel) > 0 then
      steps[#steps + 1] = {action = "insert", item = F.fuel, count = math.min(FUEL_FILL, e.get_item_count(F.fuel)), x = t.x, y = t.y}
    end
    if e.get_item_count(F.seed) > 0 then
      steps[#steps + 1] = {action = "insert", item = F.seed, count = math.min(SEED_BATCH, e.get_item_count(F.seed)), x = t.x, y = t.y}
    end
    return steps
  end
  local tower, replaced = tower_of(surface, F, t, rec)
  if replaced or (F.at and not tower) then
    local why = "the " .. F.tower .. " at " .. serpent.line(util.pos(t)) .. (replaced and " was replaced by another one; add the goal again to use it" or " is gone")
    goals.block(rec, goal, "NO_PLACEMENT", why)
    return nil, why
  end
  -- A standing tower is kept fuelled and seeded first: it plants while the rest is still being made.
  if tower then
    local action, why = supply(rec, w, goal, h, tower)
    if action then return action, why end
  end
  local list = places(F)
  local missing = {}
  for _, pl in ipairs(list) do
    if not find(surface, pl[1], pl[2].position) then missing[pl[1]] = (missing[pl[1]] or 0) + 1 end
  end
  if next(missing) then
    -- What starter chests hold of it (the tower in Obsidiax's) is taken from there, not made.
    -- (And the seeds and the tower's fuel, on the same trip.)
    local wants = {}
    for _, item in ipairs({F.tower, F.chest, F.inserter, F.pole}) do
      local short = item and (missing[item] or 0) - e.get_item_count(item)
      if short and short > 0 then wants[#wants + 1] = {item, short} end
    end
    if #wants > 0 then
      if e.get_item_count(F.seed) == 0 then wants[#wants + 1] = {F.seed, SEED_BATCH} end
      if F.fuel and e.get_item_count(F.fuel) == 0 then wants[#wants + 1] = {F.fuel, FUEL_FILL} end
    end
    local takes = starter_takes(F, e, wants)
    if #takes > 0 then return job(goal, takes, "taking the " .. goal.item .. " farm's parts from the starter chest") end
    -- The tower at hand goes up at once (with its seeds and fuel), before the parts still to be made.
    if not tower and e.get_item_count(F.tower) > 0 then
      return job(goal, primed({{action = "place", item = F.tower, x = t.x, y = t.y, seed = F.seed}}), "placing the " .. F.tower .. " for " .. goal.item)
    end
    local action, waiting, steps = h.place_all(rec, w, list, nil, goal.item .. " farm")
    if not steps then return action, waiting end
    if #steps > 0 then return job(goal, primed(steps), "building the " .. goal.item .. " farm") end
  end
  tower = tower or tower_of(surface, F, t, rec)
  if not tower then return nil, "waiting for the " .. F.tower end
  if F.electric and not tower.is_connected_to_electric_network() then
    return nil, "the " .. F.tower .. " has no power"
  end
  return nil, F.out_of_seeds
end

-- Harvest is counted from the game's own event (control.lua's on_tower_mined_plant, docs/plans/api-audit.md
-- item 3): what a farm goal's tower mined of the goal's item, into F.harvested (in storage, with the goal).
-- The event's buffer is only valid during the event. Items put into the chest or tower by anyone else never
-- count. Every owner's farm goals on the tower's surface, by owner and goal order, only for the tower bound
-- to the farm (F.unit and F.force: tower_of, M.placed).
function M.tower_mined(event)
  local tower, buffer = event.tower, event.buffer
  if not (tower and tower.valid and buffer and buffer.valid) then return end
  local p, name = tower.position, tower.surface.name
  local owners = {}
  for owner in pairs(storage.goals or {}) do owners[#owners + 1] = owner end
  table.sort(owners)
  for _, owner in ipairs(owners) do
    for _, goal in ipairs(storage.goals[owner].list or {}) do
      local F = goal.farm
      local at = F and F.site and F.site.tower
      if at and goal.status ~= "CANCELLED" and goal.surface == name and math.abs(at.x - p.x) < 0.6 and math.abs(at.y - p.y) < 0.6
        and F.unit == tower.unit_number and (not F.force or F.force == tower.force.name) then
        local n = buffer.get_item_count(goal.item)
        if n > 0 then F.harvested = (F.harvested or 0) + n end
      end
    end
  end
end

-- The farm's status from the world: built (tower, chest, inserter, power for an electric tower), what its
-- tower harvested (M.tower_mined) and, apart, what reached the chest (delivered: the most it has held past
-- what was there at the start), the seeds left (held, starter chests, the tower, the chest), plants growing
-- in its area. Complete once a harvest has come and some of it reached the chest.
function M.evaluate(rec, goal)
  if goal.evaluated and game.tick - goal.evaluated < EVAL_TICKS then return end
  goal.evaluated = game.tick
  local F, e = goal.farm, rec.entity
  local surface = e.surface
  local S = F.site
  local tower = S and tower_of(surface, F, S.tower, rec)
  local chest = S and find(surface, F.chest, S.chest)
  local ins = S and find(surface, F.inserter, S.inserter)
  local built = tower ~= nil and chest ~= nil and ins ~= nil and (not F.electric or tower.is_connected_to_electric_network())
  local out = tower and tower.get_inventory(defines.inventory.agricultural_tower_output)
  -- (Stock is only the delivery check: the most of it the chest itself has held past its start.)
  F.seen = (chest and chest.get_item_count(goal.item) or 0) + (out and out.get_item_count(goal.item) or 0)
  F.chest_max = math.max(F.chest_max or 0, (chest and chest.get_item_count(goal.item) or 0) - (F.chest_base or 0))
  F.harvested = F.harvested or 0
  local supplies = goals.farm_supplies(e, F.home or e.position)
  local input = tower and tower.get_inventory(defines.inventory.agricultural_tower_input)
  F.seeds_left = (supplies.held[F.seed] or 0) + (supplies.chest[F.seed] or 0) + (input and input.get_item_count(F.seed) or 0) +
    (out and out.get_item_count(F.seed) or 0) + (chest and chest.get_item_count(F.seed) or 0)
  F.growing = F.area and surface.count_entities_filtered{name = F.plant, area = F.area} or 0
  for _, t in ipairs(goal.tasks) do
    local before = t.status
    if t.kind == "BUILD" then
      t.built = built and 1 or 0
      t.status = built and "COMPLETE" or "AVAILABLE"
    elseif t.kind == "VERIFY" then
      t.measured = F.harvested
      t.status = (built and F.harvested > 0 and F.chest_max > 0) and "COMPLETE" or (built and "VERIFYING" or "BLOCKED")
    end
    if t.status ~= before then t.changed = game.tick end
  end
  if goal.status == "ACTIVE" and goal.tasks[#goal.tasks].status == "COMPLETE" then
    goals.finish(rec, goal, "COMPLETE", goal.item .. " is farmed: a " .. F.tower .. " at " .. serpent.line(util.pos(S.tower)) ..
      " plants " .. F.seed .. " and its harvest reaches the chest (" .. F.harvested .. " harvested so far); seeds: " ..
      (F.self_seeding and "self-seeding" or ("finite (" .. F.seeds_left .. " left)")))
  end
end

goals.evaluate_farm = M.evaluate

return M
