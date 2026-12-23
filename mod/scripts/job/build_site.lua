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

-- Creates `spec` (create_entity's table, name/position/...) from the item `item` (default spec.name) the engineer holds. Returns the
-- entity and the quality used, or nil. `opts.quality`: only from a stack of that quality. `opts.fast_replace`: replaces what is there, its item to the engineer (never spilled).
function M.create(e, spec, item, opts)
  opts = opts or {}
  local stack = M.held_stack(e, item or spec.name, opts.quality)
  spec.force = spec.force or e.force
  if stack then spec.item, spec.quality = stack, stack.quality.name end
  if opts.fast_replace then spec.fast_replace, spec.character, spec.spill = true, e, false end
  local placed = e.surface.create_entity(spec)
  -- (`item` is only a source of stored values; the entity doesn't keep the stack.)
  spec.item = nil
  return placed, stack and stack.quality.name or "normal"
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
