-- Placing a blueprint's ghosts the way a player pastes one, and the checks around it: the bill against what the engineer has, what
-- can't be had here, and, when the game refuses the whole paste, what is in the way. The ghosts are made by the game's own
-- `build_blueprint` (surface, force, position, direction, `raise_built` so the game and mods hear of them: script-raised, no
-- player, so `last_user` is nil and `jobs.ghost_allowed` lets the engineer build them); the job `ghosts` (kind_ghosts.lua) then
-- builds exactly those (`only`), fetching the materials. Nothing here writes a record or marks anything for deconstruction.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local jobs_ghost_rules = require("scripts.job.jobs_ghost_rules")
local source = require("scripts.job.blueprint_source")

local M = {}

local BLOCKERS_SHOWN = 5

-- What doesn't stand in a paste's way: nature that is chopped, the engineer, items, and ghosts.
local IGNORED = {"entity-ghost", "tile-ghost"}
for _, t in ipairs(geometry.PASSABLE) do IGNORED[#IGNORED + 1] = t end

-- What a blueprint costs against what the engineer holds and the chests it may use hold: `short` = [{item, quality, short}] (still to
-- get: crafted, mined, taken from chests or the base by the job), `cannot` = those among them nothing here can make (with why: no
-- recipe researched, an import, a quality not held). Both nil when nothing is missing.
function M.bill(rec, cost)
  local e = rec.entity
  local short, cannot = {}, {}
  local ctx
  for _, c in ipairs(cost or {}) do
    local quality = c.quality or "normal"
    local have = e.get_item_count{name = c.name, quality = quality}
    if have < c.count then
      for _, chest in ipairs(jobs.allowed_chests(rec, c.name)) do have = have + chest.get_item_count{name = c.name, quality = quality} end
    end
    if have < c.count then
      local row = {item = c.name, quality = quality ~= "normal" and quality or nil, short = c.count - have}
      short[#short + 1] = row
      local why
      if quality ~= "normal" then
        why = "needs " .. quality .. " " .. c.name .. ", and none is held"
      else
        ctx = ctx or {}
        why = jobs_ghost_rules.ghost_unobtainable(rec, c.name, row.short, ctx)
      end
      if why then cannot[#cannot + 1] = {item = c.name, quality = row.quality, short = row.short, why = why} end
    end
  end
  table.sort(short, function(a, b) return a.item < b.item end)
  table.sort(cannot, function(a, b) return a.item < b.item end)
  return #short > 0 and short or nil, #cannot > 0 and cannot or nil
end

-- A turn of `k` quarter turns clockwise (y grows southward) of an offset.
local function turn(k, x, y)
  k = k % 4
  if k == 0 then return x, y end
  if k == 1 then return -y, x end
  if k == 2 then return -x, -y end
  return y, -x
end

local function key(name, x, y) return string.format("%s@%.2f,%.2f", name, x, y) end

-- What stands where a blueprint entity should go, said briefly: an entity of its force that isn't passable nature or a ghost, else the
-- tile, else nothing.
local function in_the_way(surface, name, position, dir)
  local proto = prototypes.entity[name]
  local area = proto and geometry.footprint(proto, position, dir or 0)
  if area then
    local names = {}
    for _, o in ipairs(surface.find_entities_filtered{area = area, type = IGNORED, invert = true}) do names[o.name] = true end
    local list = {}
    for n in pairs(names) do list[#list + 1] = n end
    table.sort(list)
    if #list > 0 then return table.concat(list, ", ") end
    if surface.count_tiles_filtered{area = area, collision_mask = "water_tile"} > 0 then return "water" end
  end
  return "ground it can't stand on (" .. surface.get_tile(position.x, position.y).name .. ")"
end

-- Where a paste at `position` can land its entities: a box round the blueprint, wider by the grid when it snaps absolutely (it then lands on
-- the grid, not where asked).
local function paste_area(entry, info, position)
  local ref = entry.ref
  local margin = 3
  local absolute = ref.blueprint_absolute_snapping
  if absolute then
    local grid = ref.blueprint_snap_to_grid
    margin = margin + math.max(grid and grid.x or 0, grid and grid.y or 0, 2)
  end
  return geometry.box_around(position, math.max(info.width or 8, info.height or 8) / 2 + margin), absolute
end

-- The buildings in the paste area that pasting could change: those of a kind the blueprint holds (same name, or the same fast-replace group
-- as one of its entities). A paste over them rewrites their recipe, direction and settings, or marks an upgrade, so then nothing is pasted.
-- Returns the list (nil when none) and the text for the failure.
local function standing(surface, entry, area)
  local expected = entry.ref.get_blueprint_entities() or {}
  local names, groups = {}, {}
  for _, en in ipairs(expected) do
    names[en.name] = true
    local proto = prototypes.entity[en.name]
    if proto and proto.fast_replaceable_group then groups[proto.fast_replaceable_group] = true end
  end
  local found, by = {}, {}
  for _, o in ipairs(surface.find_entities_filtered{area = area, type = IGNORED, invert = true}) do
    local group = o.prototype.fast_replaceable_group
    if names[o.name] or (group and groups[group]) then
      found[#found + 1] = o
      by[o.name] = by[o.name] or {n = 0, at = o.position}
      by[o.name].n = by[o.name].n + 1
    end
  end
  if #found == 0 then return nil end
  local list = {}
  for name, v in pairs(by) do list[#list + 1] = {name = name, n = v.n, at = v.at} end
  table.sort(list, function(a, b) return a.name < b.name end)
  local shown = {}
  for i = 1, math.min(#list, 4) do
    shown[i] = list[i].name .. (list[i].n > 1 and (" x" .. list[i].n) or (" at " .. geometry.short_text(list[i].at)))
  end
  local text = (#found >= #expected and "looks already built there: " or ("has " .. #found .. " of its entities already standing there: ")) ..
    table.concat(shown, ", ") .. (#list > #shown and (" and " .. (#list - #shown) .. " more kinds") or "") ..
    "; pasting over them could change their recipe, direction or settings, so I didn't paste"
  return found, text
end

-- Why the game placed nothing: a forced paste (what can be built is built, and nature in the way is marked for deconstruction) is
-- made, undone at once (its ghosts destroyed, the marks it made cancelled), and read against the blueprint's own entities to name
-- the ones that don't fit and what is there. Without a fit (nothing placed even forced: the same blueprint's ghosts or buildings
-- already stand there, or all of it is blocked) it says what the place holds. Returns text and a list of blockers. Never made for an
-- absolute-snapped blueprint (it could land outside what is looked at); `standing` has already refused a place with buildings it could change.
local function why_blocked(rec, entry, info, position, direction)
  local e = rec.entity
  local surface, force = e.surface, e.force
  local ref = entry.ref
  local dir = direction and geometry.direction_arg(direction) or defines.direction.north
  local area, absolute = paste_area(entry, info, position)
  local marked = {}
  for _, o in ipairs(surface.find_entities_filtered{area = area, to_be_deconstructed = true}) do marked[o.name .. "@" .. o.position.x .. "," .. o.position.y] = true end
  local ghosts = absolute and {} or ref.build_blueprint{surface = surface, force = force, position = position, direction = dir,
    build_mode = defines.build_mode.forced}
  local placed, placed_keys = {}, {}
  for _, g in ipairs(ghosts) do
    if g.valid and g.type == "entity-ghost" then
      placed[#placed + 1] = g
      placed_keys[key(g.ghost_name, g.position.x, g.position.y)] = true
    end
  end
  local blockers
  local expected = ref.get_blueprint_entities() or {}
  if #placed > 0 and #expected > 0 then
    -- The one shift that puts the blueprint's entities where the game put its ghosts (it snaps the paste to its own grid).
    local turns = dir / 4
    local g0 = placed[1]
    local fit
    local tried = 0
    for _, en in ipairs(expected) do
      if en.name == g0.ghost_name and tried < 40 then
        tried = tried + 1
        local rx, ry = turn(turns, en.position.x, en.position.y)
        local tx, ty = g0.position.x - rx, g0.position.y - ry
        local hits = 0
        for _, other in ipairs(expected) do
          local ox, oy = turn(turns, other.position.x, other.position.y)
          if placed_keys[key(other.name, ox + tx, oy + ty)] then hits = hits + 1 end
        end
        if hits == #placed then fit = {tx, ty} break end
      end
    end
    if fit then
      blockers = {}
      for _, en in ipairs(expected) do
        local ox, oy = turn(turns, en.position.x, en.position.y)
        local at = {x = ox + fit[1], y = oy + fit[2]}
        if not placed_keys[key(en.name, at.x, at.y)] then
          blockers[#blockers + 1] = {entity = en.name, at = {x = at.x, y = at.y}, dir = (((en.direction or 0) / 4) + turns) % 4}
        end
      end
    end
  end
  for _, g in ipairs(ghosts) do if g.valid then g.destroy() end end
  for _, o in ipairs(surface.find_entities_filtered{area = area, to_be_deconstructed = true}) do
    if not marked[o.name .. "@" .. o.position.x .. "," .. o.position.y] then o.cancel_deconstruction(force) end
  end
  if blockers and #blockers > 0 then
    table.sort(blockers, function(a, b)
      if a.at.y ~= b.at.y then return a.at.y < b.at.y end
      return a.at.x < b.at.x
    end)
    local shown = {}
    for i = 1, math.min(#blockers, BLOCKERS_SHOWN) do
      local b = blockers[i]
      b.blocked_by = in_the_way(surface, b.entity, b.at, b.dir) -- (only the ones shown are looked up)
      shown[i] = b.entity .. " at " .. geometry.short_text(b.at) .. " (" .. b.blocked_by .. ")"
    end
    return "doesn't fit there: " .. #blockers .. " of its " .. #expected .. " entities can't be placed: " .. table.concat(shown, "; ") ..
      (#blockers > #shown and ("; and " .. (#blockers - #shown) .. " more") or ""), blockers
  end
  -- Nothing fitted: say what the place holds (the whole blueprint, or the same one placed already).
  local present = {}
  local box = geometry.box_around(position, math.max(info.width or 4, info.height or 4) / 2 + 1)
  for _, o in ipairs(surface.find_entities_filtered{area = box, type = IGNORED, invert = true}) do present[o.name] = (present[o.name] or 0) + 1 end
  local ghost_count = surface.count_entities_filtered{area = box, type = {"entity-ghost", "tile-ghost"}}
  local names = {}
  for n, c in pairs(present) do names[#names + 1] = n .. " x" .. c end
  table.sort(names)
  local water = surface.count_tiles_filtered{area = box, collision_mask = "water_tile"}
  local parts = {}
  if #names > 0 then parts[#parts + 1] = table.concat(names, ", ") end
  if ghost_count > 0 then parts[#parts + 1] = ghost_count .. " ghosts already there (this blueprint placed already?)" end
  if water > 0 then parts[#parts + 1] = water .. " water tiles" end
  return "can't be placed there" .. (#parts > 0 and (": the place holds " .. table.concat(parts, ", ")) or ": the ground can't take it"), {}
end

-- Places `entry` (a blueprint entry of blueprint_source) at `position`, turned `direction` (0-3: north, east, south, west) as the
-- game's own paste: returns its ghosts, or nil and why not.
function M.place(rec, entry, info, position, direction)
  local e = rec.entity
  local dir = direction and geometry.direction_arg(direction) or nil
  local area = paste_area(entry, info, position)
  local found, why = standing(e.surface, entry, area)
  if found then return nil, why, {} end
  local ghosts = entry.ref.build_blueprint{surface = e.surface, force = e.force, position = position, direction = dir, raise_built = true}
  local valid = {}
  for _, g in ipairs(ghosts) do if g.valid then valid[#valid + 1] = g end end
  if #valid > 0 then return valid end
  return nil, why_blocked(rec, entry, info, position, direction)
end

-- The ghosts counted by name, most first ("transport-belt 7"), at most `limit` kinds and the rest as one count.
local function count_by_name(ghosts, limit)
  local by = {}
  for _, g in ipairs(ghosts) do
    local n = g.type == "tile-ghost" and ("tile " .. g.ghost_name) or g.ghost_name
    by[n] = (by[n] or 0) + 1
  end
  local list = {}
  for n, c in pairs(by) do list[#list + 1] = {name = n, count = c} end
  table.sort(list, function(a, b)
    if a.count ~= b.count then return a.count > b.count end
    return a.name < b.name
  end)
  local out, rest = {}, 0
  for i, row in ipairs(list) do
    if i <= limit then out[i] = row else rest = rest + row.count end
  end
  return out, rest
end

local NOT_COVERED = "What a ghost keeps comes with it (direction, recipe, settings, tiles). Modules or fuel the blueprint asks for are " ..
  "left as item requests (items_not_delivered: insert them); upgrade and deconstruction planners in a book are not applied."

-- Places `entry` at `at` (a position), turned `direction` (0-3), and starts the ghosts job on exactly those ghosts. Fails saying what
-- blocks it when the game places nothing. `used`: where the position came from when the caller chose it (a ping, where it stands).
function M.build(rec, entry, at, direction, used)
  local info = source.info(entry)
  local short, cannot = M.bill(rec, info.cost)
  local ghosts, why = M.place(rec, entry, info, at, direction)
  if not ghosts then
    util.fail("The blueprint '" .. entry.name .. "' " .. why .. ". Nothing was placed: choose another place or direction, or ask your owner to clear what is in the way")
  end
  local ok, started = pcall(jobs.start, rec, "ghosts", {x = at.x, y = at.y, radius = 64, only = ghosts, blueprint = {name = entry.name, ghosts = #ghosts}})
  if not ok then
    if type(started) ~= "table" or not started.expected then error(started, 0) end
    util.fail(started.message .. " (The blueprint's " .. #ghosts .. " ghosts are placed at " .. geometry.short_text(at) .. ".)")
  end
  local kinds, rest = count_by_name(ghosts, 8)
  return {started = started.started, replaced = started.replaced,
    blueprint = {name = entry.name, from = entry.from, ["in"] = #entry.path > 0 and table.concat(entry.path, " / ") or nil,
      at = {x = at.x, y = at.y}, at_is = used, direction = direction, ghosts = #ghosts, kinds = kinds, more = rest > 0 and rest or nil,
      size = info.width and (info.width .. "x" .. info.height) or nil},
    missing_materials = short, cannot_be_had = cannot,
    note = (cannot and "Parts that can't be had here will be skipped and reported. " or "") .. NOT_COVERED}
end

return M
