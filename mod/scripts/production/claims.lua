-- Whose ground is this: what is planned or reserved on a surface, built or not yet. The one list every search that looks for
-- room keeps out of. `util.can_build` knows none of it.
local locate = require("scripts.core.where")
local geometry = require("scripts.core.geometry")
local job_chain = require("scripts.core.job_chain")
local power = require("scripts.knowledge.power")
local util = require("scripts.core.util")
local goals = require("scripts.production.goals")
local bus = require("scripts.production.bus")
local site = require("scripts.knowledge.site")
local parts = require("scripts.knowledge.parts")
local ledger = require("scripts.knowledge.goals_ledger")
local copies = require("scripts.core.copy")
local enemies = require("scripts.core.enemies")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local by_type = require("scripts.core.built")

local M = {}
local overlaps = geometry.overlaps

-- How far round home an agricultural tower's planting area is kept clear.
local TOWER_REACH = 512

-- The tiles a planned part ({item, {position, direction}}) takes, turned with it (a splitter is 2x1).
function M.place_box(pl)
  local proto = prototypes.entity[prototypes.item[pl[1]].place_result.name]
  local hw, hh = (proto.tile_width or 1) / 2, (proto.tile_height or 1) / 2
  local dir = geometry.direction_arg(pl[2].direction) -- (a plan's 0-3)
  if dir == defines.direction.east or dir == defines.direction.west then hw, hh = hh, hw end
  local p = pl[2].position
  return geometry.box(p.x - hw, p.y - hh, p.x + hw, p.y + hh)
end

-- The box around a list of planned parts.
local function places_box(places)
  local box
  for _, pl in ipairs(places) do
    local b = M.place_box(pl)
    if not box then
      box = b
    else
      box.left_top.x, box.left_top.y = math.min(box.left_top.x, b.left_top.x), math.min(box.left_top.y, b.left_top.y)
      box.right_bottom.x, box.right_bottom.y = math.max(box.right_bottom.x, b.right_bottom.x), math.max(box.right_bottom.y, b.right_bottom.y)
    end
  end
  return box
end

-- A part of the ledger (knowledge/parts.lua) as a planned one.
local function part_place(part)
  return {prototypes.entity[part.name].items_to_place_this[1].name, {position = {x = part.x, y = part.y}, direction = part.dir / 4}}
end

-- The parts the build order with state `s` has planned one by one and not built yet, {item, {position, direction}}: the ore lines', the
-- coal belt's (its `places`, until it runs or is given up), what the smelting area is being grown by, and what was destroyed of its works and is to be put back.
function M.unbuilt(s, here)
  here = here or function() return true end
  local out = {}
  local plan, coal, works, growing = s.ore_plan, s.coal_line, s.works, s.growing
  for _, list in ipairs({plan and not plan.done and here(plan) and plan.places or {},
    coal and not coal.done and not (s.skipped or {}).coal_belt and here(coal) and coal.places or {},
    growing and plan and here(plan) and growing.places or {}}) do
    for _, pl in ipairs(list) do out[#out + 1] = pl end
  end
  for _, x in ipairs(works and works.lost and here(works) and parts.lost(works) or {}) do
    out[#out + 1] = part_place(x[2])
  end
  return out
end

-- The ground of what players took out of the build order's works, and of the goal being decided, on `rec`'s surface: nothing more of
-- them is planned there (docs/decisions.md: what a player takes out by hand stays out).
function M.emptied(rec)
  local out = {}
  for _, holder in pairs({works = (rec.auto or {}).works, goal = rec.deciding_goal}) do
    for _, part in pairs(holder.surface == rec.entity.surface.name and holder.parts or {}) do
      if part.removed then out[#out + 1] = M.place_box(part_place(part)) end
    end
  end
  return out
end

-- How long an unlock step of keep-busy's, which has no goal, holds its site after it last looked at it.
local HOLD = 36000

-- Whether engineer `owner`'s recycling site `spot` (`kind`: "sort" the sorting cell, "salvage" the hand-fed recycler) on
-- `surface` is in use: a goal under way builds or runs there, an unlock step did lately, or something of it stands (of any
-- tier: the engineer's own building that can be one of its parts at that part's spot, and no other goal's).
local function in_use(owner, kind, spot, surface)
  for _, goal in ipairs(goals.list(owner.id)) do
    local R = goal.recycle
    if R and goal.status == "ACTIVE" and goal.surface == surface.name then
      -- (A red science goal's cell is unlocked at the hand-fed site.)
      if kind == "sort" and R.sort or kind == "salvage" and (not R.sort or R.sci) then return true end
    end
  end
  if spot.used and game.tick - spot.used < HOLD then return true end
  local body = owner.entity
  local force = body and body.valid and body.force or nil
  for _, p in ipairs(spot.parts or {}) do
    local x = parts.stands_at(surface, force, p.name, p, nil, 0.3)
    local unit = x and x.unit_number
    if unit and by_type.own(owner, unit) and not parts.of_other_goal(unit) then return true end
  end
  return false
end

-- The ground of `owner`'s sorting cell and hand-fed recycler on `surface` while each is in use (salvage_sort.lua and
-- salvage.lua keep `box`, `parts` and `used` in the spot), added to `out`.
local function recycling(out, owner, surface)
  local s = owner.auto or {}
  for _, kind in ipairs({"sort", "salvage"}) do
    local spot = (s[kind] or {})[surface.name]
    if spot and spot.box and in_use(owner, kind, spot, surface) then out[#out + 1] = spot.box end
  end
  return out
end

-- What the build order with state `s` has planned but maybe not built: the science unit, the smelting area, and the main bus
-- with its sub-factories (unless `without_bus`: they're what's built there). Also each part still to build outside the smelting
-- area (M.unbuilt: field belts, drills, poles, the coal belt), or a goal's column can go up across a planned belt. With `surface` (a name): only the plans made on it (one without, from an older save, is on `default`).
function M.planned(s, without_bus, surface, default)
  local out = {}
  local function here(plan) return not (surface and plan) or (plan.surface or default or surface) == surface end
  if s.science_spot and s.science_spot.places and here(s.science_spot) then out[#out + 1] = places_box(s.science_spot.places) end
  if s.ore_plan and s.ore_plan.box and here(s.ore_plan) then out[#out + 1] = s.ore_plan.box end
  if s.old_lines and s.old_lines.box and here(s.old_lines) then out[#out + 1] = s.old_lines.box end
  local sb = here(s.ore_plan) and s.ore_plan and s.ore_plan.box
  for _, pl in ipairs(M.unbuilt(s, here)) do
    local p = pl[2].position
    if not (sb and geometry.within(p, sb)) then
      out[#out + 1] = M.place_box(pl)
    end
  end
  local g = not without_bus and here(s.ore_plan) and bus.geometry(s.ore_plan, true)
  if g then out[#out + 1] = bus.area(g) end
  return out
end

-- What the other engineers on `rec`'s surface have reserved but not built: their power plant's room, what keep-busy planned and
-- what their job is on its way to put up, in engineer id order. (Two of them deciding one after the other chose the same spot, the
-- first one's parts still in its pack.) A claim belongs to the surface it was made on and stays while the plan does: a dead
-- engineer's plan (no body: the surface it died on) still reserves. Another engineer's bus is always among them: `keep_out`'s
-- `without_bus` (this engineer's own column going on its own bus) is about its own only.
function M.others(rec)
  local out, name = {}, rec.entity.surface.name
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    local os = other ~= rec and other.auto
    -- (Each plan carries the surface it was made on; one from an older save has the body's, or the one it died on.)
    local where = other.entity and other.entity.valid and other.entity.surface.name or other.died_on or other.auto_at
    if os then
      local plant = os.plant
      if plant and plant.room and (plant.surface or where) == name then out[#out + 1] = power.growth_area(plant) end
      for _, box in ipairs(M.planned(os, false, name, where)) do out[#out + 1] = box end
      recycling(out, other, rec.entity.surface)
    end
    -- (Also of a job that waits under another, for a fight, a reload or its arming, and of an order held back: it goes on afterwards.)
    local theirs = other ~= rec and other.entity and other.entity.valid and where == name
    for _, job in ipairs(theirs and job_chain.jobs(other) or {}) do
      for i = math.max(job.index or 1, 1), #(job.steps or {}) do
        local step = job.steps[i]
        if step.action == "place" then out[#out + 1] = M.place_box({step.item, {position = step, direction = step.direction}}) end
      end
    end
  end
  return out
end

-- How far round home, or round the site looked at, a search sees ghosts.
local GHOST_REACH = 320

-- Whether the engineer laid `ghost`: marked so (core/util), or a block's.
local function laid_by_us(ghost)
  local tags = ghost.tags
  return tags ~= nil and (tags.aie ~= nil or tags.aie_block ~= nil)
end

-- `boxes` with those that lie in one row and touch made one, `along` "x" or "y": the same ground in far fewer of them.
local function joined(boxes, along, across)
  local rows, order = {}, {}
  for _, box in ipairs(boxes) do
    local from, to = box.left_top[along], box.right_bottom[along]
    local low, high = box.left_top[across], box.right_bottom[across]
    local key = low .. ":" .. high
    local row = rows[key]
    if not row then
      row = {low = low, high = high, starts = {}, ends = {}}
      rows[key], order[#order + 1] = row, row
    end
    local seen = row.ends[from]
    if not seen then row.starts[#row.starts + 1] = from end
    if not seen or to > seen then row.ends[from] = to end
  end
  local out = {}
  for _, row in ipairs(order) do
    table.sort(row.starts)
    local last
    for _, from in ipairs(row.starts) do
      local to = row.ends[from]
      if last and from <= last.right_bottom[along] then
        last.right_bottom[along] = math.max(last.right_bottom[along], to)
      else
        last = {left_top = {[along] = from, [across] = row.low}, right_bottom = {[along] = to, [across] = row.high}}
        out[#out + 1] = last
      end
    end
  end
  return out
end

-- The ground in `area` that a ghost of somebody else's plan takes, as boxes: a player's blueprint, what is left of a
-- player's building. (`util.can_build` passes them, as the game does: our own are built through it.)
local function ghost_ground(surface, area)
  local out, sizes, on = {}, {}, surface.name
  for _, g in ipairs(surface.find_entities_filtered{area = area, type = "entity-ghost"}) do
    local p = g.position
    if not (laid_by_us(g) or parts.on_part(on, p)) then
      local name = g.ghost_name
      local size = sizes[name]
      if not size then
        local proto = prototypes.entity[name]
        size = {proto.tile_width, proto.tile_height}
        sizes[name] = size
      end
      local w, h = size[1], size[2]
      if w ~= h and g.direction % 8 == 4 then w, h = h, w end -- (its tiles, turned with it: neighbours touch and are joined)
      out[#out + 1] = {left_top = {x = p.x - w / 2, y = p.y - h / 2}, right_bottom = {x = p.x + w / 2, y = p.y + h / 2}}
    end
  end
  return joined(joined(out, "x", "y"), "y", "x")
end

-- The same round a spot, as far as the widest search, kept as long as a search lasts: it asks every tick, and a big
-- blueprint is thousands of ghosts. So it may be some seconds old: what is about to be laid is looked at again
-- (M.ghost_in_way). Spots near each other share a look.
local KEPT, SQUARE = 600, 64
local function ghost_ground_round(surface, center)
  local middle = {x = (math.floor(center.x / SQUARE) + 0.5) * SQUARE, y = (math.floor(center.y / SQUARE) + 0.5) * SQUARE}
  local key = surface.index .. ":" .. middle.x .. "," .. middle.y
  storage.ghost_ground = storage.ghost_ground or {}
  local seen = storage.ghost_ground[key]
  if not seen or game.tick - seen.tick >= KEPT then
    for k, old in pairs(storage.ghost_ground) do
      if game.tick - old.tick >= KEPT then storage.ghost_ground[k] = nil end
    end
    seen = {tick = game.tick, boxes = ghost_ground(surface, geometry.box_around(middle, GHOST_REACH + SQUARE / 2))}
    storage.ghost_ground[key] = seen
  end
  return seen.boxes
end

-- Whether a ghost of somebody else's plan lies now where `name` is about to go, turned `direction` (0-3): the last look
-- before anything is laid. A ghost of that very thing on the very spot asks for it. Seen one: the kept looks are old.
function M.ghost_in_way(surface, name, position, direction)
  local proto = prototypes.entity[name]
  local w, h = proto.tile_width, proto.tile_height
  if (direction or 0) % 2 == 1 then w, h = h, w end
  local area = {{position.x - w / 2 + 0.1, position.y - h / 2 + 0.1}, {position.x + w / 2 - 0.1, position.y + h / 2 - 0.1}}
  for _, g in ipairs(surface.find_entities_filtered{area = area, type = "entity-ghost"}) do
    local p = g.position
    local asked_for = g.ghost_name == name and math.abs(p.x - position.x) < 0.1 and math.abs(p.y - position.y) < 0.1
    if not (asked_for or laid_by_us(g) or parts.on_part(surface.name, p)) then
      storage.ghost_ground = nil
      return true
    end
  end
  return false
end

-- A save from before the mark: the ghosts no player placed are a script's, ours among them, and are marked as they stood.
-- One look at every surface, once.
function M.mark_saved()
  for _, surface in pairs(game.surfaces) do
    for _, g in ipairs(surface.find_entities_filtered{type = "entity-ghost"}) do
      if not g.last_user then parts.mark_ghost(g) end
    end
  end
end

-- Every claim on `rec`'s surface, as boxes: every goal's ground (whoever asked for it), its own power plant's room with the
-- strip it grows into, what the build order has planned, the other engineers' plans, and agricultural towers' planting areas
-- (any force's: a building there stops the tower planting), and the ghosts of others' plans near the search (`.ghosts`:
-- there are some). `opts`: around (where it searches, for the ghosts, when not home), without_bus (its own bus: what is built there),
-- without_plan (all of its own planned areas: the one being planned), without_plant (its own plant's strip: what belongs to
-- the plant), near (a box: only the goals' and towers' claims that reach it, from the chunk index).
function M.keep_out(rec, opts)
  opts = opts or {}
  local e, s, out = rec.entity, rec.auto or {}, {}
  local surface, near = e.surface, opts.near
  -- (Copies: the boxes are goals' and plans' own tables, and a search keeps this list in `storage`, where its engineer's would then be
  -- another's too.)
  local function add(boxes)
    for _, box in ipairs(boxes) do out[#out + 1] = copies.deep(box) end
  end
  if not opts.without_plant and s.plant and s.plant.room then add({power.growth_area(s.plant)}) end
  add(near and goals.areas_near(surface.name, near) or goals.areas_on(surface.name))
  if not opts.without_plan then add(M.planned(s, opts.without_bus)) end
  add(recycling({}, rec, surface))
  add(M.others(rec))
  local ghosts = near and ghost_ground(surface, geometry.grow(near, 4)) or ghost_ground_round(surface, opts.around or locate.home(rec))
  add(ghosts) -- (the kept look's own boxes, shared: read a box of `keep_out`, never write to it)
  out.ghosts = ghosts[1] and true or nil
  if near then
    -- (Towers round the area only: a tower's planting area reaches a few tiles past it.)
    local cx, cy = (near.left_top.x + near.right_bottom.x) / 2, (near.left_top.y + near.right_bottom.y) / 2
    local reach = math.max(near.right_bottom.x - near.left_top.x, near.right_bottom.y - near.left_top.y) / 2 * 1.5 + 24
    add(site.tower_areas(surface, {x = cx, y = cy}, reach))
  else
    add(site.tower_areas(surface, locate.home(rec), TOWER_REACH))
  end
  return out
end

-- What a goal's site search keeps out of: every claim (M.keep_out) and the nests' ground (core/enemies.ground), round the site the
-- owner named, else home. Not for what defence puts down, which goes where the enemy is.
local THREAT_RADIUS = 320 -- (the widest site search, and a nest's reach past it)
function M.site_keep_out(rec, opts)
  local e, near = rec.entity, opts and opts.near
  local goal = rec.deciding_goal
  local of = goal and goal_kinds.of(goal).resource
  local from = of and select(2, of(goal))
  local center = from or goal and goal.site or rec.auto and rec.auto.home or e.position
  local radius = THREAT_RADIUS
  if near then
    center = {x = (near.left_top.x + near.right_bottom.x) / 2, y = (near.left_top.y + near.right_bottom.y) / 2}
    radius = math.ceil(math.max(near.right_bottom.x - near.left_top.x, near.right_bottom.y - near.left_top.y) * 0.75) + 64
  end
  local asked = {around = center}
  for k, v in pairs(opts or {}) do asked[k] = v end
  local out = M.keep_out(rec, asked)
  -- (For what is said when the goal's search finds no room: goals.block.)
  if goal then goal.ghost_ground = out.ghosts and game.tick or nil end
  for _, box in ipairs(enemies.ground(e.surface, e.force, center, radius)) do out[#out + 1] = copies.deep(box) end
  return out
end

-- Of `boxes`, those that reach into `area`: a search round one spot tests only these.
function M.round(boxes, area)
  local out = {}
  for _, box in ipairs(boxes) do
    if overlaps(box, area) then out[#out + 1] = box end
  end
  return out
end

-- Whether `box` is on none of `boxes`.
function M.free(boxes, box)
  for _, claim in ipairs(boxes) do
    if overlaps(claim, box) then return false end
  end
  return true
end

-- Where a part of a goal on `surface_name` was destroyed and is to go back up, as boxes: a turret goes where something was bitten, and
-- would stand right on it. (A part may lie outside its goal's ground: a belt from the bus.)
function M.waiting(surface_name)
  local out = {}
  for goal in ledger.each(surface_name) do
    for _, x in ipairs(goal.lost and goal.parts and parts.lost(goal) or {}) do
      out[#out + 1] = M.place_box(part_place(x[2]))
    end
  end
  return out
end

-- For what defence puts down on `rec`'s surface and leaves standing: a test of whether a `proto` placed at `p` would be on claimed
-- ground. `area`: where it will ask (nil: anywhere).
function M.claimed_in(rec, area)
  local boxes = M.keep_out(rec, {near = area})
  for _, box in ipairs(M.waiting(rec.entity.surface.name)) do boxes[#boxes + 1] = box end
  if area then boxes = M.round(boxes, area) end
  return function(proto, p) return not M.free(boxes, geometry.footprint(proto, p, 0)) end
end

-- There was no room outside the claims and `name` stands at `at` on claimed ground all the same: said to whoever may hear the
-- engineer, and kept for the defense status.
function M.say_taken(rec, name, at)
  rec.defense = rec.defense or {}
  rec.defense.on_planned = {tick = game.tick, what = name, at = util.pos(at)}
  util.say(rec, {"ai-engineer.on-planned-ground", prototypes.entity[name].localised_name})
end

return M
