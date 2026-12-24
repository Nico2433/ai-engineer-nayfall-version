-- Finding a farm's site and recognising one that already exists.
-- Part of farm (facade): this file's functions are installed on the facade table by init(M, shared).

local electric_poles = require("scripts.knowledge.poles")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local containers = require("scripts.core.containers")
local goals = require("scripts.production.goals")
local site = require("scripts.production.site")
local compat = require("scripts.compat.loader")

local P = {}

function P.init(M, shared)
  local GRID_SEARCH = shared.GRID_SEARCH
  local LOOP_RECHECK = shared.LOOP_RECHECK
  local MAX_CANDIDATES = shared.MAX_CANDIDATES
  local MAX_LINES = shared.MAX_LINES
  local MAX_SITES = shared.MAX_SITES
  local MAX_TRIED = shared.MAX_TRIED
  local TILE_SEARCH = shared.TILE_SEARCH
  local cell_of = shared.cell_of
  local parts_layout = shared.parts_layout
  local overlaps_any = shared.overlaps_any
  local seed_loop = shared.seed_loop
  local tower_of = shared.tower_of
  local warm = shared.warm

  -- Where the tower goes: candidates nearest home first (the plant's planting tiles when it names any, else a
  -- grid), each buildable, out of the keep-out areas, warm, with its inserter and chest; scored by the cells it
  -- can plant (none lost to its own logistics) plus the compat packs' bonus; the best wins (nearest on a tie).
  -- What one turn of the site search spends: a spot asked about 1, one whose parts and cells are looked at 15.
  local SITE_WORK = 100

  -- The farm's spot near home, looked for a slice a turn (F.search, its turn and share of the tick's budget as every search): the
  -- site, or nil and why, or nil, what it is doing and true while it goes on.
  function M.find_site(rec, goal, h, C)
    local F, e = goal.farm, rec.entity
    local surface, force = e.surface, e.force
    local doing = "planning the " .. goal.item .. " farm's site"
    if not util.turn(rec.id .. ":" .. tostring(goal.id) .. ":site", nil, util.budget_left() >= util.SEARCH_UNITS) then return nil, doing, true end
    util.take(util.SEARCH_UNITS)
    local proto = prototypes.entity[F.entity]
    local S = F.search
    local home = S and S.home or F.home or util.pos(e.position)
    local own = site.tower_box(proto, {x = 0, y = 0})
    local half_tiles = (proto.tile_width or 3) / 2
    local g = proto.growth_grid_tile_size or 3
    local keep = C.keep_out(rec, h.state(rec), h)
    local tiles = site.plant_tiles(F.plant)
    if not S or S.surface ~= surface.name or game.tick - S.tick > 3600 then
      local odd = (proto.tile_width or 3) % 2 == 1
      local function snap(v) return odd and (math.floor(v) + 0.5) or math.floor(v + 0.5) end
      local cands, seen = {}, {}
      local function add(x, y)
        local p = {x = snap(x), y = snap(y)}
        local k = p.x .. "," .. p.y
        if not seen[k] then seen[k] = true; cands[#cands + 1] = p end
      end
      if tiles then
        -- Growing radii, the tiles of each sorted nearest first: the nearest MAX_CANDIDATES cells' worth, without reading
        -- every tile out to TILE_SEARCH when some are close.
        for _, r in ipairs({32, 64, 128, TILE_SEARCH}) do
          local found = surface.find_tiles_filtered{name = tiles, position = home, radius = r}
          if #found > 0 then
            -- (Each grid cell ranked by its nearest tile: one pass over the tiles, a sort of the cells only.)
            local nearest, list = {}, {}
            for _, t in ipairs(found) do
              local p = t.position
              local x, y = p.x, p.y
              local d, cx, cy = (x - home.x) ^ 2 + (y - home.y) ^ 2, math.floor(x / g), math.floor(y / g)
              local k = cx * 1000000 + cy
              local n = nearest[k]
              if not n then
                n = {d = d, x = x, y = y, cx = cx, cy = cy}
                nearest[k], list[#list + 1] = n, n
              elseif d < n.d or (d == n.d and (x < n.x or (x == n.x and y < n.y))) then
                n.d, n.x, n.y = d, x, y
              end
            end
            table.sort(list, function(a, b)
              if a.d ~= b.d then return a.d < b.d end
              if a.x ~= b.x then return a.x < b.x end
              return a.y < b.y
            end)
            cands, seen = {}, {}
            for _, c in ipairs(list) do
              add(c.cx * g + g / 2, c.cy * g + g / 2)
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
      S = {surface = surface.name, home = home, cands = cands, i = 1, scored = {}, cold = false, blocked = 0, tried = 0}
      F.search = S
    end
    S.tick = game.tick
    local cands, scored = S.cands, S.scored
    local work = SITE_WORK
    while S.i <= #cands and #scored < MAX_SITES and S.tried < MAX_TRIED and S.i <= MAX_CANDIDATES do
      if work <= 0 then return nil, doing, true end
      work = work - 1
      local t = cands[S.i]
      S.i = S.i + 1
      local box = {left_top = {x = t.x + own.left_top.x, y = t.y + own.left_top.y},
        right_bottom = {x = t.x + own.right_bottom.x, y = t.y + own.right_bottom.y}}
      if not overlaps_any(box, keep) and util.can_place_cold(surface, force, F.entity, t, 0) then
        if not warm(surface, F.entity, t, 0) then
          S.cold = true
        else
          S.tried, work = S.tried + 1, work - 15
          local parts = parts_layout(e, F, t, half_tiles)
          if parts then
            local _, total, centers = site.plantable(surface, F.entity, t, {plant = F.plant, free = true})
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
            S.blocked = S.blocked + 1
          end
        end
      end
    end
    local cold, blocked = S.cold, S.blocked
    F.search = nil
    table.sort(scored, function(a, b)
      if a.score ~= b.score then return a.score > b.score end
      return a.order < b.order
    end)
    for i, s in ipairs(scored) do
      if i > (F.electric and MAX_LINES or 1) then break end
      local line
      if F.electric then
        local poles = C.network_poles(e, s.tower)
        if poles[1] then
          local default = prototypes.item[F.pole].place_result.name
          local item
          -- (The way there keeps off the farm's own tower, inserter and chest too.)
          local avoid = {geometry.box_around(s.tower, half_tiles), geometry.box_around(s.parts.inserter, 0.5),
            geometry.box_around(s.parts.chest, 0.5), table.unpack(keep)}
          line, item = electric_poles.way(e, electric_poles.usable(e, rec), default, poles[1].position, nil, s.parts.pole, avoid, 0)
          if line and item ~= default then for _, at in ipairs(line) do at.item = item end end
        end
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
    F.loop_at = game.tick + LOOP_RECHECK -- (asked here: add_loop waits)
    local n, total = site.plantable(surface, F.entity, t, {plant = F.plant, free = true})
    local b = tower.bounding_box
    local around = {{b.left_top.x - 1.5, b.left_top.y - 1.5}, {b.right_bottom.x + 1.5, b.right_bottom.y + 1.5}}
    local inserters = surface.find_entities_filtered{type = "inserter", force = e.force, area = around}
    table.sort(inserters, function(a, c)
      if a.position.x ~= c.position.x then return a.position.x < c.position.x end
      return a.position.y < c.position.y
    end)
    -- (By where it picks up and drops: an inserter's targets are only set once it has run.)
    for _, ins in ipairs(inserters) do
      local drop = ins.drop_target or surface.find_entities_filtered{position = ins.drop_position, force = e.force,
        type = containers.CHEST_TYPES}[1]
      local ii = ins.prototype.items_to_place_this
      local ci = drop and drop.prototype.items_to_place_this
      if (ins.pickup_target == tower or geometry.inside(ins.pickup_position, b)) and drop and (containers.is_chest(drop.type))
          and drop.force == e.force and ii and ii[1] and ci and ci[1] then
        F.inserter, F.chest = ii[1].name, ci[1].name
        -- (Its own fuel, not the kit inserter's; and what the chest held already isn't harvest.)
        F.inserter_fuel = ins.prototype.burner_prototype and goals.burner_fuel(ins.prototype, surface, e.force, F.home or e.position) or nil
        baseline(F, tower, drop, goal.item)
        local loop, _, cells, no_loop = seed_loop(rec, goal, tower, {inserter = ins.position, chest = drop.position})
        F.loop, F.no_loop = loop, no_loop
        return {tower = t, inserter = ins.position, dir = util.direction_index(ins.direction) or 0, chest = drop.position,
          cells = cells or n, total = total, bonus = 0, existing = true, reused = true}
      end
    end
    baseline(F, tower, nil, goal.item)
    local loop, parts, cells, no_loop = seed_loop(rec, goal, tower)
    F.loop, F.no_loop = loop, no_loop
    n = cells or n
    parts = parts or parts_layout(e, F, t, (proto.tile_width or 3) / 2)
    if not parts then return nil, "no room beside the " .. F.tower .. " at " .. serpent.line(util.pos(t)) .. " for an inserter and a chest" end
    return {tower = t, inserter = parts.inserter, dir = parts.dir, chest = parts.chest, pole = parts.pole, cells = n, total = total,
      bonus = 0, existing = true}
  end
end

return P
