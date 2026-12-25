-- Job part: the one place every building the engineer puts down by script goes through (place, ghosts' fast replace, fortify's and
-- clear's turrets and walls, the storm's rod, a vehicle's turrets). The API has no build action for a character (build_from_cursor is
-- LuaPlayer's), so create_entity stands in; what a player's build also does is done here, once: the held stack's quality and stored
-- values go into the entity and the same quality comes out of the inventory, then M.registered (the game credits none of its hooks
-- for a script's build).
local util = require("scripts.core.util")
local triggers = require("scripts.job.triggers")
local compat = require("scripts.compat.loader")
local shared = require("scripts.job.jobs_shared")
local by_type = require("scripts.core.built")
local geometry = require("scripts.core.geometry")
local poles = require("scripts.knowledge.poles")

local M = {}

-- The stack the engineer would build from: a normal one first (what get_item_count counts), else any quality it holds.
function M.held_stack(e, name, quality)
  local inv = e.get_main_inventory()
  if not inv then return nil end
  if quality then return inv.find_item_stack({name = name, quality = quality}) end
  local normal = inv.find_item_stack({name = name, quality = "normal"})
  if normal then return normal end
  for i = 1, #inv do
    local st = inv[i]
    if st.valid_for_read and st.name == name then return st end
  end
end

-- What a building does more of than another of its fast-replace group: speed, slots, reach; 0 where there is nothing to compare.
local function rank(p, quality)
  local t = p.type
  if t == "transport-belt" or t == "underground-belt" or t == "splitter" then return p.belt_speed end
  if t == "inserter" then return p.get_inserter_rotation_speed(quality) end
  if t == "assembling-machine" or t == "furnace" then return p.get_crafting_speed(quality) end
  if t == "container" or t == "logistic-container" then return p.get_inventory_size(defines.inventory.chest, quality) end
  if t == "electric-pole" then return poles.wire_of(p.name, quality) / 1000 + poles.supply_of(p.name, quality) end
  if t == "mining-drill" then return p.mining_speed end
  return 0
end

-- What of the fast-replace group of `spec`'s entity stands on the ground it would take: create_entity makes the new one on top of it
-- (only a belt is replaced by itself). `quality`: the new one's. Returns nil (nothing there), else whether it may take the place of
-- all of them ({name, direction, worse}), or nil and why not. It may where the force's own stands exactly there (a splitter: over
-- belts too) and is no better, or `asked` (somebody named it for this spot).
local function in_place(surface, spec, quality, asked)
  local proto = prototypes.entity[spec.name]
  local group = proto.fast_replaceable_group
  if not group then return nil end
  local box, at = proto.collision_box, spec.position
  local x, y = at.x or at[1], at.y or at[2]
  local found
  local area = geometry.footprint(proto, {x = x, y = y}, util.direction_index(spec.direction or defines.direction.north), 0.1)
  for _, o in ipairs(surface.find_entities_filtered{area = area}) do
    local old = o.prototype
    if o.type ~= "entity-ghost" and old.fast_replaceable_group == group then
      local same = math.abs(o.position.x - x) < 0.1 and math.abs(o.position.y - y) < 0.1
        and old.collision_box.right_bottom.x == box.right_bottom.x and old.collision_box.right_bottom.y == box.right_bottom.y
      local worse = rank(proto, quality) < rank(old, o.quality.name)
      local why = (o.force ~= spec.force and "isn't ours")
        or (not (same or (proto.type == "splitter" and o.type == "transport-belt")) and ("is in the way of a " .. spec.name))
        or (worse and not asked and ("is better than a " .. spec.name))
      if why then return nil, "the " .. o.name .. " at " .. geometry.short_text(o.position) .. " stands there and " .. why end
      found = found or {name = o.name, direction = o.direction}
      found.worse = found.worse or worse
    end
  end
  return found
end

-- Creates `spec` (create_entity's table, name/position/...) from the item `item` (default spec.name) the engineer holds. Returns the
-- entity and the quality used, or nil, nil and why not. `opts.quality`: only from a stack of that quality. `opts.fast_replace`: replaces what is there, its item to the engineer (never spilled).
-- Never two of one fast-replace group on a spot: what stands there is replaced (third result nil, fourth what it was) or the call
-- refused (in_place). `opts.asked`: a worse one replaces too. `opts.keep_direction`: no direction was asked, the old one's stays.
function M.create(e, spec, item, opts)
  opts = opts or {}
  local stack = M.held_stack(e, item or spec.name, opts.quality)
  spec.force = spec.force or e.force
  if stack then spec.item, spec.quality = stack, stack.quality.name end
  local old, why = in_place(e.surface, spec, stack and stack.quality.name or "normal", opts.asked or opts.fast_replace)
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
  local placed = e.surface.create_entity(spec)
  -- (`item` is only a source of stored values; the entity doesn't keep the stack.)
  spec.item = nil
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
  local item = opts.item or spec.name
  local placed, quality = M.create(e, spec, item, opts)
  if not placed then return nil end
  placed = util.settled(placed, e.surface, e.force, spec.name, spec.position) or placed
  M.finish(rec, placed, item, quality)
  return placed
end

return M
