-- Job part: the one place every building the engineer puts down by script goes through (place, ghosts' fast replace, fortify's and
-- clear's turrets and walls, the storm's rod, a vehicle's turrets). The API has no build action for a character (build_from_cursor is
-- LuaPlayer's), so create_entity stands in; what a player's build also does is done here, once: the held stack's quality and stored
-- values go into the entity and the same quality comes out of the inventory, then M.registered (the game credits none of its hooks
-- for a script's build).
local util = require("scripts.core.util")
local parts = require("scripts.knowledge.parts")
local access = require("scripts.core.access")
local triggers = require("scripts.crew.triggers")
local compat = require("scripts.compat.loader")
local shared = require("scripts.job.jobs_shared")
local by_type = require("scripts.core.built")
local geometry = require("scripts.core.geometry")

local M = {}

-- The stack the engineer would build from: a normal one first (what get_item_count counts), else any quality it holds.
function M.held_stack(e, name, quality, back)
  local inv = e.get_main_inventory()
  if not inv then return nil end
  if quality then return inv.find_item_stack({name = name, quality = quality}) end
  -- (A lost part goes back as it was: the best held of the qualities up to `back`.)
  local best, q = nil, back and prototypes.quality.normal
  while q do
    best = inv.find_item_stack({name = name, quality = q.name}) or best
    q = q.name ~= back and q.next or nil
  end
  if best then return best end
  local normal = inv.find_item_stack({name = name, quality = "normal"})
  if normal then return normal end
  for i = 1, #inv do
    local st = inv[i]
    if st.valid_for_read and st.name == name then return st end
  end
end

-- What of the fast-replace group of `spec`'s entity stands on the ground it would take: create_entity makes the new one on top of it
-- (only a belt is replaced by itself). `quality`: the new one's. Returns nil (nothing there), else what it may take the place of
-- ({name, direction, worse}), or nil and why not. It must be the force's own and stand exactly there (a splitter: over belts too).
-- Then `opts.asked` (somebody named it for this spot) is enough, as for `mine`. A planner's own placement also needs `opts.rec`
-- free to work what another player placed (util.may_work), and, unless the plan says it replaces (`opts.fast_replace`), the same
-- name or a lower tier of the same type, never a better one.
local function in_place(surface, spec, quality, opts)
  local proto = prototypes.entity[spec.name]
  local group = proto.fast_replaceable_group
  if not group then return nil end
  local at = spec.position
  local x, y = at.x or at[1], at.y or at[2]
  local found
  local area = geometry.footprint(proto, {x = x, y = y}, util.direction_index(spec.direction or defines.direction.north), 0.1)
  for _, o in ipairs(surface.find_entities_filtered{area = area}) do
    local old = o.prototype
    if o.type ~= "entity-ghost" and old.fast_replaceable_group == group then
      local same = math.abs(o.position.x - x) < 0.1 and math.abs(o.position.y - y) < 0.1
        and old.tile_width == proto.tile_width and old.tile_height == proto.tile_height
      -- (A bus row laid through a slot before that slot was taken: the belt goes on through the splitter.)
      local splitter_over = proto.type == "splitter" and o.type == "transport-belt"
      local worse = o.type == proto.type and util.rank(proto, quality) < util.rank(old, o.quality.name)
      local why = o.force ~= spec.force and {code = "not_ours"}
        or not (same or splitter_over) and {code = "in_the_way_of", name = spec.name}
      if not (why or opts.asked) then
        local user = o.last_user
        if user and not (opts.rec and util.may_work(opts.rec, o)) then why = {code = "players_own", player = user.name}
        elseif not opts.fast_replace then why = util.why_kept(o, proto, quality)
        end
      end
      if why then return nil, {code = "stands_there", name = o.name, at = {x = o.position.x, y = o.position.y}, because = why} end
      found = found or {name = o.name, direction = o.direction}
      found.worse = found.worse or worse
    end
  end
  return found
end
M.in_place = in_place

-- The items on the ground in `where` (find_entities_filtered's position and radius, or area).
local function lying(surface, where)
  where.type = "item-entity"
  return surface.find_entities_filtered(where)
end
-- Lays a ghost of `spec` (create_entity's table, its `name` what the ghost stands for), for the hand to build on or for the
-- robots. (Whole layouts are laid by their planners, each with its line in check's engines.txt.)
function M.ghost(surface, spec)
  spec.inner_name, spec.name = spec.name, "entity-ghost"
  local ghost = surface.create_entity(spec)
  if ghost then parts.mark_ghost(ghost) end
  return ghost
end

-- Builds on `ghost` as a player's hand does (its recipe, filters and limits come with it; what lay there goes to the pack):
-- the game's three answers, the first nil when it can't stand there. `raise`: publish the revive.
-- A mod can swap what was just built for another entity on the build event (the mortar mod does with a turret that faces a
-- diagonal): what stands on the spot that didn't (`was`), of the same force and had from the same item (what places it, or
-- what mining it gives), is what was built.
local function on_spot(surface, force, position) return surface.find_entities_filtered{position = position, force = force} end
local function had_from(proto, item)
  for _, s in ipairs(proto.items_to_place_this or {}) do if s.name == item then return true end end
  for _, p in ipairs(proto.mineable_properties.products or {}) do if p.name == item then return true end end
  return false
end
M.had_from = had_from
local function successor(surface, force, position, item, was)
  for _, o in ipairs(on_spot(surface, force, position)) do
    local before = o.type == "entity-ghost"
    for _, w in ipairs(was) do before = before or w == o end
    if not before and had_from(o.prototype, item) then return o end
  end
end

function M.revive(e, ghost, raise)
  local surface, force, position = ghost.surface, ghost.force, ghost.position
  local items = raise and ghost.ghost_prototype.items_to_place_this
  local was = items and on_spot(surface, force, position)
  local collided, entity, proxy = ghost.revive{raise_revive = raise, overflow = e.get_main_inventory()}
  if was and collided and not (entity and entity.valid) then entity = successor(surface, force, position, items[1].name, was) or entity end
  return collided, entity, proxy
end

-- A lost part's ghost, of the quality the hand holds (a player who builds on it gets its settings too): one of `spec`'s name,
-- on its spot and facing its way, that `rec` may build; one of another quality is laid again in `quality`. Nil: none such.
local function ghost_of(e, spec, rec, quality)
  local x, y = spec.position.x or spec.position[1], spec.position.y or spec.position[2]
  local facing = spec.direction or defines.direction.north
  for _, ghost in ipairs(e.surface.find_entities_filtered{name = "entity-ghost", ghost_name = spec.name, position = spec.position, force = spec.force}) do
    if math.abs(ghost.position.x - x) < 0.01 and math.abs(ghost.position.y - y) < 0.01 and ghost.direction == facing
        and (ghost.ghost_type ~= "underground-belt" or ghost.belt_to_ground_type == spec.type)
        and access.ghost_allowed(rec, ghost) then
      if ghost.quality.name ~= quality then
        local mine = M.ghost(e.surface, {name = spec.name, quality = quality, position = ghost.position, direction = facing,
          type = spec.type, force = spec.force})
        if not mine then return nil end
        mine.copy_settings(ghost)
        ghost.destroy()
        ghost = mine
      end
      return ghost
    end
  end
end

-- Creates `spec` (create_entity's table, name/position/...) from the item `item` (default spec.name) the engineer holds. Returns the
-- entity and the quality used, or nil, nil and why not. `opts.quality`: only from a stack of that quality. `opts.back`: a lost part's quality, to be given back (held_stack). `opts.fast_replace`: replaces what is there, its item to the engineer (never spilled).
-- Never two of one fast-replace group on a spot: what stands there is replaced (third result nil, fourth what it was) or the call
-- refused (in_place, which takes `opts.asked`, `opts.rec` and `opts.fast_replace`). `opts.keep_direction`: no direction was asked, the old one's stays.
function M.create(e, spec, item, opts)
  opts = opts or {}
  spec.force = spec.force or e.force
  local kept = util.kept_out(e.surface, spec.force, spec.name, spec.position)
  if kept then return nil, nil, kept end
  local stack = M.held_stack(e, item or spec.name, opts.quality, opts.back)
  if stack then spec.item, spec.quality = stack, stack.quality.name end
  local old, why = in_place(e.surface, spec, stack and stack.quality.name or "normal", opts)
  if why then
    spec.item = nil
    return nil, nil, why
  end
  if opts.fast_replace then spec.fast_replace, spec.character, spec.spill = true, e, false
  elseif old then
    -- (What doesn't fit the pack lies on the ground: with spill false the game deletes it.)
    spec.fast_replace, spec.character = true, e
    if opts.keep_direction then spec.direction = old.direction end
  end
  if opts.back and not old then
    local used = stack and stack.quality.name or "normal"
    local ghost = ghost_of(e, spec, opts.rec, used)
    local _, revived
    if ghost then _, revived = M.revive(e, ghost, spec.raise_built and true or false) end
    if revived then
      spec.item = nil
      -- (A mod may have taken it as it was revived.)
      if not revived.valid then return nil, nil, {code = "mod_took_it"} end
      return revived, used
    end
  end
  local lay = lying(e.surface, {position = spec.position, radius = 3})
  local was = spec.raise_built and on_spot(e.surface, spec.force, spec.position)
  local placed = e.surface.create_entity(spec)
  -- (`item` is only a source of stored values; the entity doesn't keep the stack.)
  spec.item = nil
  if was and not (placed and placed.valid) then placed = successor(e.surface, spec.force, spec.position, item or spec.name, was) end
  if not (placed and placed.valid) then
    -- (Taken by a mod as it was built: its copy on the ground goes, the pack still holds ours - `finish` never ran.)
    -- (Compared with `==`: each search hands out new objects, so none is found again as a table's key.)
    local taken
    for _, o in ipairs(lying(e.surface, {position = spec.position, radius = 3})) do
      local before = o.stack.name ~= (item or spec.name)
      for _, was in ipairs(lay) do before = before or was == o end
      if not before then taken = o.destroy() end
    end
    return nil, nil, taken and {code = "mod_took_it"} or nil
  end
  -- (What lay under it goes to the pack, as under a player's build; a full pack leaves it.)
  for _, o in ipairs(lying(e.surface, {area = placed.bounding_box})) do e.mine_entity(o, false) end
  return placed, stack and stack.quality.name or "normal", nil, placed and old
end

-- A building of the engineer's came to exist (placed, or a ghost revived): its own build list, and every hook of a build.
function M.registered(rec, entity)
  if entity.unit_number then
    by_type.add(rec, entity)
  end
  -- (A farm's tower is bound to its goal: farm.placed, set as on_placed by control.lua.)
  if shared.facade.on_placed then shared.facade.on_placed(rec, entity) end
  compat.built(entity)
  triggers.built(rec, entity)
end

-- What follows a successful create: the item used up (at its quality) and M.registered.
function M.finish(rec, placed, item, quality)
  local e = rec.entity
  e.remove_item({name = item or placed.name, count = 1, quality = quality or "normal"})
  M.registered(rec, placed)
end

-- The whole thing for a plain building: created at quality, settled
-- (util.settled: the entity the game really made), finished. Returns the entity or nil. `opts.item`: the item when it differs from the
-- entity's name; `opts.no_raise`: no build event (the caller publishes it).
function M.place(rec, spec, opts)
  opts = opts or {}
  local e = rec.entity
  -- (The caller has checked the spot the way it needs: util.can_build lets a thing the game clears or steps over count as free, which
  -- can_place_entity alone, with the character standing there, refuses; create_entity is the final word.)
  if opts.no_raise then spec.raise_built = nil else spec.raise_built = true end
  opts.rec = rec
  local item = opts.item or spec.name
  local placed, quality = M.create(e, spec, item, opts)
  if not placed then return nil end
  placed = util.settled(placed, e.surface, e.force, spec.name, spec.position) or placed
  M.finish(rec, placed, item, quality)
  return placed
end

return M
