-- The seed loop of a farm: its seed machine, stock, release and adding the loop.
-- Part of farm (facade): this file's functions are installed on the facade table by init(M, shared).

local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local goals = require("scripts.production.goals")
local reach = require("scripts.knowledge.reach")
local site = require("scripts.knowledge.site")
local ledger = require("scripts.knowledge.goals_ledger")
local machine_off = require("scripts.production.machine_off")

local P = {}

function P.init(M, shared)
  local find = shared.find
  local inserter_dir = shared.inserter_dir
  local overlaps_any = shared.overlaps_any
  local warm = shared.warm

  ---------------------------------------------------------------------------
  -- The seed loop (F.loop), on a standing tower the owner pointed at: part of the harvest goes to a burner
  -- assembler that makes the seed, which goes back into the same tower; every burner has the world's fuel brought
  -- by an inserter from a chest the engineer keeps stocked. Positions are for a 3x3 tower and assembler with
  -- one-tile inserters, from the tower's center, assembler east; tried in the four rotations.

  -- Seeds ahead (in the tower, the assembler and the arm back) before the wood arm is switched off.
  local SEED_STOCK = 2

  -- Seeds put in by hand, only to start a loop with nothing growing and no seed on the way.
  local LOOP_PRIME = 2

  local PEAT_LOW, PEAT_FILL = 5, 15

  -- A farm on a standing tower without a loop is asked again this often (and after research, M.research_changed).
  local LOOP_RECHECK = 5 * 60 * 60

  -- The loop's part with this role, standing.
  local function part_at(surface, L, role, force)
    for _, p in ipairs(L.parts) do
      if p.role == role then return find(surface, p.item, p.position, force) end
    end
  end

  -- The assembler for the seed: a 3x3 burner one that crafts it, burns `fuel` and can be had.
  local function seed_machine(e, rctx, recipe, fuel, held)
    local names = sorted.keys(prototypes.get_entity_filtered{{filter = "type", type = "assembling-machine"}})
    for _, name in ipairs(names) do
      local p = prototypes.entity[name]
      local burner = reach.burner(p)
      local item = p.items_to_place_this and p.items_to_place_this[1]
      if item and burner and burner.fuel_categories and reach.burns(burner, fuel) and p.tile_width == 3 and p.tile_height == 3
          and util.crafted_by(recipe, p.crafting_categories) and reach.surface_ok(p, e.surface) then
        local r = handcraft.enabled_for(e.force, item.name)
        if held(item.name) or (r and r.enabled and reach.makeable(rctx, item.name)) then return item.name, name end
      end
    end
  end

  -- The seed loop for the standing `tower`, with the harvest inserter and chest already there (`reused`) or new
  -- ones opposite the assembler: loop, harvest {inserter, dir, chest}, cells left. Nil when this farm has no loop
  -- to close (no recipe from the harvest), or nil, nil, nil, why when it has one that can't be built.
  local function seed_loop(rec, goal, tower, reused)
    local F, e = goal.farm, rec.entity
    local surface, force = e.surface, e.force
    local recipe = handcraft.enabled_for(force, F.seed)
    if F.self_seeding or not (F.fuel and recipe) then return nil end
    local ing, out = recipe.ingredients, recipe.products
    if #ing ~= 1 or ing[1].type ~= "item" or ing[1].name ~= goal.item then return nil end
    if #out ~= 1 or out[1].type ~= "item" or out[1].name ~= F.seed or not out[1].amount then return nil end
    local function no(why) return nil, nil, nil, why end
    local fuel = goals.fuel_item(surface, force)
    local ins = prototypes.item[F.inserter].place_result
    if (ins.filter_count or 0) == 0 then return no("the " .. F.inserter .. " can't be filtered") end
    local burner = reach.burner(ins)
    local drop, pick = ins.inserter_drop_position, ins.inserter_pickup_position
    local function reach_of(v) return math.max(math.abs(v.x or v[1]), math.abs(v.y or v[2])) end
    if tower.prototype.tile_width ~= 3 or not (burner and burner.fuel_categories and reach.burns(burner, fuel))
        or not reach.burns(reach.burner(tower.prototype) or {}, fuel) or reach_of(drop) > 1.5 or reach_of(pick) > 1.5 then
      return no("it needs a 3x3 tower and a one-tile burner inserter that both burn " .. fuel)
    end
    local home = F.home or e.position
    local supplies = goals.farm_supplies(e, home)
    local machine, entity = seed_machine(e, reach.context(force, surface, home), recipe, fuel,
      function(name) return supplies.held[name] or supplies.chest[name] end)
    if not machine then return no("no burner assembler for " .. F.seed .. " can be had here") end
    local t = tower.position
    local chest = prototypes.item[F.chest].place_result.name
    local g = tower.prototype.growth_grid_tile_size or 3
    local _, _, centers = site.plantable(surface, tower.name, t, {plant = F.plant})
    for k = 0, 3 do
      local function turn(x, y)
        for _ = 1, k do x, y = -y, x end
        return x, y
      end
      local function at(x, y)
        x, y = turn(x, y)
        return {x = t.x + x, y = t.y + y}
      end
      local parts, boxes, ok = {}, {}, true
      local function add(role, item, name, p, dir, more)
        local half = prototypes.entity[name].tile_width / 2
        local box = geometry.box_around(p, half)
        if overlaps_any(box, boxes) or not util.can_build(surface, force, name, p, dir, nil, site.FARM_ADJACENT, tower.unit_number)
            or not warm(surface, name, p, dir) then
          ok = false
          return
        end
        boxes[#boxes + 1] = box
        local part = more or {}
        part.role, part.item, part.position, part.dir = role, item, p, dir
        parts[#parts + 1] = part
      end
      local function arm(role, p, vx, vy, filter)
        add(role, F.inserter, ins.name, p, inserter_dir(ins.name, vx, vy), {filter = filter})
      end
      -- A fuel chest and the arm bringing from it to the burner at `to`, from (vx, vy) of it (unturned).
      local function feeder(role, to, vx, vy)
        add(role .. "-chest", F.chest, chest, {x = to.x + 2 * vx, y = to.y + 2 * vy}, 0, {fuel = true})
        arm(role, {x = to.x + vx, y = to.y + vy}, -vx, -vy, fuel)
      end
      local harvest
      if reused then
        harvest = {inserter = reused.inserter, chest = reused.chest}
        for _, p in ipairs({reused.inserter, reused.chest}) do
          boxes[#boxes + 1] = geometry.box_around(p, 0.5)
        end
      else
        harvest = {inserter = at(-2, 0), chest = at(-3, 0)}
        local vx, vy = turn(-1, 0)
        harvest.dir = inserter_dir(ins.name, vx, vy)
        add("harvest-chest", F.chest, chest, harvest.chest, 0, {harvest = true})
        add("harvest", F.inserter, ins.name, harvest.inserter, harvest.dir, {harvest = true, filter = goal.item})
      end
      add("assembler", machine, entity, at(4, 0), 0, {recipe = recipe.name})
      local ex, ey = turn(1, 0)
      arm("wood", at(2, -1), ex, ey, goal.item)
      arm("seed", at(2, 1), -ex, -ey, F.seed)
      -- (Each burner's feeder: the tower, the assembler and the two arms between them.)
      local nx, ny = turn(0, -1)
      feeder("fuel-tower", {x = t.x + nx, y = t.y + ny}, nx, ny)
      local a = at(4, 0)
      feeder("fuel-assembler", {x = a.x + nx, y = a.y + ny}, nx, ny)
      feeder("fuel-wood", at(2, -1), nx, ny)
      feeder("fuel-seed", at(2, 1), -nx, -ny)
      -- (And the harvest inserter's, on its first free side.)
      local standing = reused and find(surface, F.inserter, reused.inserter, F.force)
      if ok and (not reused or (standing and standing.burner)) then
        local served = false
        for _, v in ipairs({{0, -1}, {0, 1}, {-1, 0}, {1, 0}}) do
          if not served then
            local vx, vy = turn(v[1], v[2])
            local n = #parts
            feeder("fuel-harvest", harvest.inserter, vx, vy)
            served = ok
            if not ok then
              while #parts > n do parts[#parts], boxes[#boxes] = nil, nil end
              ok = true
            end
          end
        end
        ok = served
      end
      if ok then
        local cells = 0
        for _, c in ipairs(centers) do
          local cell = geometry.box(c.x - g / 2 + 0.01, c.y - g / 2 + 0.01, c.x + g / 2 - 0.01, c.y + g / 2 - 0.01)
          if not overlaps_any(cell, boxes) then cells = cells + 1 end
        end
        if cells > 0 then
          -- (primed: seeds not from this loop, those already in the tower and those put in later, M.inserted.)
          local input = tower.get_inventory(defines.inventory.agricultural_tower_input)
          return {parts = parts, fuel = fuel, input = goal.item, need = ing[1].amount, yield = out[1].amount,
            crafted = 0, returned = 0, planted = 0, primed = input and input.get_item_count(F.seed) or 0}, harvest, cells
        end
      end
    end
    return no("no room around the tower for the assembler, its arms and fuel chests with a cell left to plant")
  end

  -- Seeds already on the way back to (or in) the tower.
  local function seed_stock(surface, F, tower)
    local L = F.loop
    local input = tower.get_inventory(defines.inventory.agricultural_tower_input)
    local n = input and input.get_item_count(F.seed) or 0
    local asm = part_at(surface, L, "assembler", F.force)
    if asm then
      n = n + asm.get_output_inventory().get_item_count(F.seed) + math.floor(asm.get_item_count(L.input) / L.need) * L.yield
        + (asm.is_crafting() and L.yield or 0)
    end
    local arm = part_at(surface, L, "seed", F.force)
    local held = arm and arm.held_stack
    if held and held.valid_for_read and held.name == F.seed then n = n + held.count end
    return n
  end

  -- The harvest's way out: the export arm (a reused inserter or the loop's own).
  local function export_arm(surface, F)
    return F.site and F.site.inserter and find(surface, F.inserter, F.site.inserter, F.force)
  end

  -- The assembler makes no more seeds than the tower can use soon (the rest of the wood is for export): the wood
  -- arm is switched off once the seeds ahead cover the free cells (at least SEED_STOCK). While the tower still
  -- has free cells no seed covers, the export arm waits, so the harvest fills the tower first (a 2-seed start
  -- filled 7 of 17 cells in 30 min while sharing). Where seeds can't keep up with growth (a big tower, a fast plant) free
  -- cells stay: the export arm also works while the tower holds a stack of the harvest. Asked at each planting and harvest,
  -- and by evaluate.
  local function cap(surface, F, tower, owner, goal)
    if not F.loop.built then return end
    local stock = seed_stock(surface, F, tower)
    local free = math.max(0, (F.site and F.site.cells or 0) - surface.count_entities_filtered{name = F.plant, area = F.area})
    local arm = part_at(surface, F.loop, "wood", F.force)
    local function off(entity, yes)
      if yes then machine_off.hold(owner, entity, "seeds", goal) else machine_off.free(entity) end
    end
    if arm then off(arm, stock >= math.max(SEED_STOCK, free)) end
    local out = export_arm(surface, F)
    if out then
      local held = tower.get_inventory(defines.inventory.agricultural_tower_output)
      off(out, stock < free and held.get_item_count(F.loop.input) < prototypes.item[F.loop.input].stack_size)
    end
  end

  -- A farm that is paused, blocked, cancelled or has lost its tower leaves its wood arm working (the arm is found
  -- by its own spot, tower or not).
  function M.release(goal)
    local F = goal.farm
    -- (A goal let go holds no site search: blocked or paused; cancelled: goals_index.)
    if F then F.search = nil end
    local surface = F and F.loop and game.surfaces[goal.surface]
    local arm = surface and part_at(surface, F.loop, "wood", F.force)
    if arm then machine_off.free(arm) end
    local out = surface and export_arm(surface, F)
    if out then machine_off.free(out) end
  end

  -- Whether a tower with nothing growing and no seed or wood on the way needs seeds put in by hand.
  local function loop_starved(surface, F, tower)
    local output = tower.get_inventory(defines.inventory.agricultural_tower_output)
    return seed_stock(surface, F, tower) == 0 and not (output and output.get_item_count(F.loop.input) >= F.loop.need)
      and surface.count_entities_filtered{name = F.plant, area = F.area, limit = 1} == 0
  end

  -- A farm sited before its loop could be planned (an older save, the seed recipe researched later): once its
  -- harvest inserter and chest stand, they're kept and the loop is added around them. The goal is ACTIVE again
  -- until a crafted seed is back (evaluate).
  local function add_loop(rec, goal, h, tower)
    local F, S = goal.farm, goal.farm.site
    if F.loop or not (F.at and S.existing) or (F.loop_at and game.tick < F.loop_at) then return end
    local surface = rec.entity.surface
    if not (find(surface, F.inserter, S.inserter, F.force) and find(surface, F.chest, S.chest, F.force)) then return end
    F.loop_at = game.tick + LOOP_RECHECK
    local loop, _, cells, no_loop = seed_loop(rec, goal, tower, {inserter = S.inserter, chest = S.chest})
    F.loop, F.no_loop = loop, no_loop
    if not loop then return end
    S.cells = cells
    if goal.status == "COMPLETE" then goals.take_up(rec.id, goal) goal.finished = nil end
    goal.evaluated = nil
    h.tell(rec, "Adding a seed loop to the " .. goal.item .. " farm at " .. serpent.line(util.pos(S.tower)) ..
      ": a burner assembler makes " .. F.seed .. " from part of the " .. goal.item .. " and returns it to this tower; I keep its " ..
      loop.fuel .. " chests stocked. " .. cells .. " of " .. S.total .. " cells are left to plant.")
  end

  -- control.lua's on_research_finished: what a loop needs may be there now.
  function M.research_changed(force)
    for goal in ledger.each(nil, true) do
      local F = goal.farm
      if F and F.at and F.force == force.name then F.loop_at = nil end
    end
  end

  shared.LOOP_PRIME = LOOP_PRIME
  shared.LOOP_RECHECK = LOOP_RECHECK
  shared.PEAT_FILL = PEAT_FILL
  shared.PEAT_LOW = PEAT_LOW
  shared.add_loop = add_loop
  shared.cap = cap
  shared.loop_starved = loop_starved
  shared.part_at = part_at
  shared.seed_loop = seed_loop
end

return P
