-- A farm's tower and its machines' layout: finds, tower_of, placed parts and the places around a tower.
-- Part of farm (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local layout = require("scripts.core.layout")
local goals = require("scripts.production.goals")
local site = require("scripts.knowledge.site")
local goal_parts = require("scripts.knowledge.parts")
local by_type = require("scripts.core.built")

local P = {}

function P.init(M, shared)
  local EVAL_TICKS = 120

  -- Sites: a grid around home this far (any tile), or this far for a plant's planting tiles.
  local GRID_SEARCH, TILE_SEARCH = 48, 256

  -- One search stays bounded within its tick: candidates at most (each a couple of cheap checks: keep-out areas,
  -- buildable, warm), of those tried at most (an inserter and chest beside it), sites scored at most (each counts
  -- its cells), and power lines tried at most for an electric tower.
  local MAX_CANDIDATES, MAX_TRIED, MAX_SITES, MAX_LINES = 1200, 300, 40, 5

  -- The tower's fuel is topped up to FUEL_FILL once under FUEL_LOW; seeds once under SEED_LOW, SEED_BATCH at most.
  local FUEL_LOW, FUEL_FILL = 1, util.PRIME_FUEL

  local SEED_LOW, SEED_BATCH = 2, 50

  -- A burner inserter's fuel, put in when it has none.
  local INSERTER_FUEL = util.PRIME_FUEL

  -- Seeds made by hand at a time, when the seed is makeable.
  local SEED_MAKE = 10

  local MAKE_CHECK = 1800

  -- A farm's part at p, of `force` (nil: whoever's, as the tower is looked for: another's there is told apart).
  local function find(surface, item, p, force)
    local e = prototypes.item[item] and prototypes.item[item].place_result
    -- (Or what a player put there in its place: an upgrade leaves it the farm's.)
    return e and goal_parts.stands_at(surface, force, e.name, p) or nil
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
    if not (rec and rec.entity and rec.entity.valid and t.force == rec.entity.force and by_type.own(rec, t.unit_number)) then
      return nil, true
    end
    F.unit, F.force = t.unit_number, t.force.name
    return t
  end

  M.tower_of = tower_of -- (tests)

  local function set_filter(entity, item)
    if entity.use_filters and entity.get_filter(1) then return end
    entity.use_filters = true
    entity.inserter_filter_mode = "whitelist"
    entity.set_filter(1, item)
  end

  -- jobs' place (jobs.on_placed, set by control.lua): a tower the engineer built for one of its farm goals, at
  -- the goal's tower spot, is bound to it (unit number and force), harvest counted from zero.
  function M.placed(rec, entity)
    if not (entity and entity.valid and entity.unit_number) then return end
    local p = entity.position
    for _, goal in ipairs(goals.list(rec.id)) do
      local F = goal.farm
      local at = F and F.site and F.site.tower
      if F and F.loop and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name then
        for _, part in ipairs(F.loop.parts) do
          if part.filter and math.abs(part.position.x - p.x) < 0.1 and math.abs(part.position.y - p.y) < 0.1
            and entity.type == "inserter" then set_filter(entity, part.filter) end
        end
      end
      -- (Its harvest chest too: the only one the engineer carries byproducts out of, farm_run.lua.)
      local cp = F and F.site and F.site.chest
      local chest = cp and prototypes.item[F.chest].place_result
      if chest and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name and entity.type == chest.type
          and math.abs(cp.x - p.x) < 0.6 and math.abs(cp.y - p.y) < 0.6 then
        F.chest_unit = entity.unit_number
      end
      if at and F.bind and not F.unit and goal.status ~= "CANCELLED" and goal.surface == entity.surface.name
        and entity.name == F.entity and math.abs(at.x - p.x) < 0.6 and math.abs(at.y - p.y) < 0.6 then
        F.unit, F.force, F.harvested = entity.unit_number, entity.force.name, 0
      end
    end
  end

  -- The direction (0-3) whose inserter drops toward (vx, vy), as cells.lua's.
  local inserter_dir = layout.inserter_toward

  local warm = site.stays_warm

  local function cell_of(t, g, p)
    return {math.floor((p.x - t.x) / g + 0.5), math.floor((p.y - t.y) / g + 0.5)}
  end

  -- The inserter, chest (and pole) beside a tower at t: on the first side (east, west, south, north; middle,
  -- then either side) where they can be built and stay warm. Nil when none fits.
  local SIDES = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}}

  local function parts_layout(e, F, t, half)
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
        if util.can_place_cold(surface, force, ins, ip, dir) and util.can_place_cold(surface, force, chest, cp, 0, nil, site.FARM_ADJACENT)
            and warm(surface, ins, ip, dir) and warm(surface, chest, cp, 0) then
          local pp
          for _, q in ipairs(pole and {k + 1, k - 1} or {}) do
            if not pp and q >= -1 and q <= 1 then
              local c = {x = t.x + v[1] * out + u[1] * q, y = t.y + v[2] * out + u[2] * q}
              if util.can_place_cold(surface, force, pole, c, 0) and warm(surface, pole, c, 0) then pp = c end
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

  shared.EVAL_TICKS = EVAL_TICKS
  shared.FUEL_FILL = FUEL_FILL
  shared.FUEL_LOW = FUEL_LOW
  shared.GRID_SEARCH = GRID_SEARCH
  shared.INSERTER_FUEL = INSERTER_FUEL
  shared.MAKE_CHECK = MAKE_CHECK
  shared.MAX_CANDIDATES = MAX_CANDIDATES
  shared.MAX_LINES = MAX_LINES
  shared.MAX_SITES = MAX_SITES
  shared.MAX_TRIED = MAX_TRIED
  shared.SEED_BATCH = SEED_BATCH
  shared.SEED_LOW = SEED_LOW
  shared.SEED_MAKE = SEED_MAKE
  shared.TILE_SEARCH = TILE_SEARCH
  shared.cell_of = cell_of
  shared.find = find
  shared.inserter_dir = inserter_dir
  shared.parts_layout = parts_layout
  shared.overlaps_any = overlaps_any
  shared.set_filter = set_filter
  shared.tower_of = tower_of
  shared.warm = warm
end

return P
