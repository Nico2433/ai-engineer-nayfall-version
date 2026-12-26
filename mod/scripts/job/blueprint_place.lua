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
local IGNORED, PASSABLE = {"entity-ghost", "tile-ghost"}, {}
for _, t in ipairs(geometry.PASSABLE) do IGNORED[#IGNORED + 1], PASSABLE[t] = t, true end

-- What a blueprint costs against what the engineer holds and the chests it may use hold: `short` = [{item, quality, short}] (still to
-- get: crafted, mined, taken from chests or the base by the job), `cannot` = those among them nothing here can make (with why: no
-- recipe researched, an import, a quality not held). Both nil when nothing is missing.
function M.bill(rec, cost)
  local e = rec.entity
  local short, cannot = {}, {}
  local ctx, chests
  for _, c in ipairs(cost or {}) do
    local quality = c.quality or "normal"
    local have = e.get_item_count{name = c.name, quality = quality}
    if have < c.count then
      chests = chests or jobs.allowed_chests(rec) -- (all of them: asked by item, a chest holding it at another quality only is left out)
      for _, chest in ipairs(chests) do have = have + chest.get_item_count{name = c.name, quality = quality} end
    end
    if have < c.count then
      local row = {item = c.name, quality = quality ~= "normal" and quality or nil, short = c.count - have}
      short[#short + 1] = row
      local why
      if quality ~= "normal" then
        why = "needs " .. quality .. " " .. c.name .. ", and none is held"
      else
        ctx = ctx or {counted = true}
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

-- What stands where a blueprint entity should go (facing `dir`, 0-3), said briefly: what it collides with that a build doesn't clear,
-- else water, else the tile.
local function in_the_way(surface, name, position, dir)
  local proto = prototypes.entity[name]
  local area = proto and geometry.footprint(proto, position, dir or 0)
  if area then
    local list = {}
    for _, o in ipairs(geometry.in_the_way(surface, proto, position, dir or 0)) do
      if not PASSABLE[o.type] then list[#list + 1] = {name = o.name, box = o.bounding_box} end
    end
    if #list > 0 then return geometry.areas(list) end
    if surface.count_tiles_filtered{area = area, collision_mask = "water_tile"} > 0 then return "water" end
  end
  local tile = util.tile(surface, position.x, position.y)
  return tile and ("ground it can't stand on (" .. tile.name .. ")") or "ground the game hasn't made yet"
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

-- Where each of the blueprint's entities lands when it is pasted at `position` turned `turns` quarter turns, worked out from the game's own
-- snapping (read off the game, tested against it): the blueprint's tile box is centred on the nearest lattice point to the position (a
-- whole tile for an even number of tiles across, a tile's middle for an odd one, counted on the turned box, ties up), the entities turned
-- about the box's centre. With straight rails in it the grid is 2 tiles, not 1 (measured: a box 1 unit across sits on the middle of the
-- 2x2 cell holding the position, an even number of units on the nearest cell corner, the box's own edges on even tiles). Returns a list
-- of {name, x, y, dir} (dir: 0-3 quarter turns), or nil for what isn't known to follow it: an absolute-snapped blueprint, any other rail
-- (curved, diagonal: bigger, offset boxes), a diagonal direction, a box off the rail grid, a modded entity with no size, and a blueprint
-- whose content once landed elsewhere (`snap_off`: per kind of content): the caller then looks at the whole area, which is safe and only
-- too careful.
-- (`M.predict_shift`: tests only, moves every prediction to make it wrong.)
local RAIL = "straight-rail"
local SNAP_OFF_MAX = 32 -- kinds of content remembered as missed; the oldest go first
-- The kind of content a blueprint is (its sorted entity names), the key of a miss.
local function content_key(expected)
  local seen, names = {}, {}
  for _, en in ipairs(expected) do
    if not seen[en.name] then seen[en.name] = true names[#names + 1] = en.name end
  end
  table.sort(names)
  return table.concat(names, ",")
end
-- The table of misses; the old whole-save flag (`true`) is dropped.
local function snap_off()
  if type(storage.blueprint_snap_off) ~= "table" then storage.blueprint_snap_off = {} end
  return storage.blueprint_snap_off
end
local function note_miss(key_of_content)
  local off = snap_off()
  off[key_of_content] = game.tick
  local n, oldest, at = 0, nil, nil
  for k, tick in pairs(off) do
    n = n + 1
    if not oldest or tick < oldest or (tick == oldest and k < at) then oldest, at = tick, k end
  end
  if n > SNAP_OFF_MAX then off[at] = nil end
end
local function predicted(entry, position, turns)
  local ref = entry.ref
  if ref.blueprint_absolute_snapping then return nil end
  local expected = ref.get_blueprint_entities() or {}
  if snap_off()[content_key(expected)] then return nil end
  local grid = 1
  for _, en in ipairs(expected) do
    local proto = prototypes.entity[en.name]
    if proto and proto.type:find("rail", 1, true) then
      if proto.type ~= RAIL then return nil end
      grid = 2
    end
    if (en.direction or 0) % 4 ~= 0 then return nil end
  end
  local tiles = ref.get_blueprint_tiles() or {}
  local x0, y0, x1, y1
  local function grow(l, t, r, b)
    x0, y0 = math.min(x0 or l, l), math.min(y0 or t, t)
    x1, y1 = math.max(x1 or r, r), math.max(y1 or b, b)
  end
  for _, en in ipairs(expected) do
    local proto = prototypes.entity[en.name]
    if not proto then return nil end
    local w, h = proto.tile_width or 1, proto.tile_height or 1
    if ((en.direction or 0) / 4) % 2 == 1 then w, h = h, w end
    grow(en.position.x - w / 2, en.position.y - h / 2, en.position.x + w / 2, en.position.y + h / 2)
  end
  for _, t in ipairs(tiles) do grow(t.position.x - 0.5, t.position.y - 0.5, t.position.x + 0.5, t.position.y + 0.5) end
  if not x0 then return nil end
  x0, y0, x1, y1 = math.floor(x0 + 0.001), math.floor(y0 + 0.001), math.ceil(x1 - 0.001), math.ceil(y1 - 0.001)
  local cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
  local w, h = x1 - x0, y1 - y0
  if turns % 2 == 1 then w, h = h, w end
  if grid == 2 and (w % 2 ~= 0 or h % 2 ~= 0 or x0 % 2 ~= 0 or y0 % 2 ~= 0) then return nil end
  -- (In units of the grid: an odd number of them is centred on the middle of the cell holding p, an even number on the nearest corner.)
  local function lattice(p, n)
    local units = n / grid
    if units % 2 == 1 then return grid * math.floor(p / grid) + grid / 2 end
    return grid * math.floor(p / grid + 0.5)
  end
  local tx, ty = lattice(position.x, w), lattice(position.y, h)
  if M.predict_shift then tx = tx + M.predict_shift end
  local out = {}
  for _, en in ipairs(expected) do
    local rx, ry = turn(turns, en.position.x - cx, en.position.y - cy)
    out[#out + 1] = {name = en.name, x = tx + rx, y = ty + ry, dir = ((((en.direction or 0) / 4) + turns) % 4)}
  end
  return out
end

-- The buildings pasting could change: those of a kind the blueprint holds (same name, or the same fast-replace group as one of its
-- entities) standing where one of its entities will land (`predicted`: each entity's own turned position, so a line of the same belts or
-- machines beside it, a tile away, is no hindrance), or, when that can't be worked out, anywhere in `area` (wide: the whole paste area).
-- A paste over them rewrites their recipe, direction and settings, or marks an upgrade, so then nothing is pasted. Returns the list (nil
-- when none) and the text for the failure.
local function standing(surface, entry, area, at)
  local expected = entry.ref.get_blueprint_entities() or {}
  local names, groups = {}, {}
  for _, en in ipairs(expected) do
    names[en.name] = true
    local proto = prototypes.entity[en.name]
    if proto and proto.fast_replaceable_group then groups[proto.fast_replaceable_group] = true end
  end
  local found, by, seen = {}, {}, {}
  local function consider(o)
    local group = o.prototype.fast_replaceable_group
    local id = o.unit_number or (o.name .. "@" .. o.position.x .. "," .. o.position.y)
    if not seen[id] and (names[o.name] or (group and groups[group])) then
      seen[id] = true
      found[#found + 1] = o
      by[o.name] = by[o.name] or {n = 0, at = o.position}
      by[o.name].n = by[o.name].n + 1
    end
  end
  if at then
    for _, q in ipairs(at) do
      local proto = prototypes.entity[q.name]
      local box = proto and geometry.footprint(proto, {x = q.x, y = q.y}, q.dir) or geometry.box_around({x = q.x, y = q.y}, 0.4)
      for _, o in ipairs(surface.find_entities_filtered{area = box, type = IGNORED, invert = true}) do consider(o) end
    end
  else
    for _, o in ipairs(surface.find_entities_filtered{area = area, type = IGNORED, invert = true}) do consider(o) end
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
  local at = predicted(entry, position, dir and dir / 4 or 0)
  local found, why = standing(e.surface, entry, area, at)
  if found then return nil, why, {} end
  local ghosts = entry.ref.build_blueprint{surface = e.surface, force = e.force, position = position, direction = dir, raise_built = true}
  local valid = {}
  for _, g in ipairs(ghosts) do if g.valid then valid[#valid + 1] = g end end
  -- (The prediction checked against what the game really made: once it is wrong, pastes of that kind of content look at the whole area.)
  if at then
    local keys = {}
    for _, q in ipairs(at) do keys[key(q.name, q.x, q.y)] = true end
    for _, g in ipairs(valid) do
      if g.type == "entity-ghost" and not keys[key(g.ghost_name, g.position.x, g.position.y)] then
        note_miss(content_key(entry.ref.get_blueprint_entities() or {}))
        break
      end
    end
  end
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

M.robots_cover = function(rec, ghosts) return jobs.robots_cover(rec, ghosts) end -- (the rule: jobs_ghost_rules.lua)

-- Places `entry` at `at` (a position), turned `direction` (0-3), and starts the ghosts job on exactly those ghosts. Fails saying what
-- blocks it when the game places nothing. `used`: where the position came from when the caller chose it (a ping, where it stands).
-- `ghosts_mode`: true leaves the ghosts for robots (no job), false always walks and builds, nil leaves them for robots only when
-- they cover every ghost and have robots free.
function M.build(rec, entry, at, direction, used, ghosts_mode)
  local info = source.info(entry)
  local short, cannot = M.bill(rec, info.cost)
  local ghosts, why = M.place(rec, entry, info, at, direction)
  if not ghosts then
    util.fail("The blueprint '" .. entry.name .. "' " .. why .. ". Nothing was placed: choose another place or direction, or ask your owner to clear what is in the way")
  end
  local kinds, rest = count_by_name(ghosts, 8)
  local shown = {name = entry.name, from = entry.from, ["in"] = #entry.path > 0 and table.concat(entry.path, " / ") or nil,
    at = {x = at.x, y = at.y}, at_is = used, direction = direction, ghosts = #ghosts, kinds = kinds, more = rest > 0 and rest or nil,
    size = info.width and (info.width .. "x" .. info.height) or nil}
  if ghosts_mode == true or (ghosts_mode == nil and M.robots_cover(rec, ghosts)) then
    return {blueprint = shown, started = false,
      note = "The " .. #ghosts .. " ghosts are placed and left for construction robots: they build them (the engineer doesn't walk or build). " ..
        "Call build_ghosts at the place to build them by hand instead. " .. NOT_COVERED}
  end
  local ok, started = pcall(jobs.start, rec, "ghosts", {x = at.x, y = at.y, radius = 64, only = ghosts, by_hand = ghosts_mode == false or nil, blueprint = {name = entry.name, ghosts = #ghosts}})
  if not ok then util.unexpected("blueprint ghosts", started) end
  if not ok then
    if type(started) ~= "table" or not started.expected then error(started, 0) end
    util.fail(started.message .. " (The blueprint's " .. #ghosts .. " ghosts are placed at " .. geometry.short_text(at) .. ".)")
  end
  return {started = started.started, replaced = started.replaced, blueprint = shown,
    missing_materials = short, cannot_be_had = cannot,
    note = (cannot and "Parts that can't be had here will be skipped and reported. " or "") .. NOT_COVERED}
end

-- One entity placed as a ghost (no item needed; a character has no action for it), after the check a hand placement makes. Returns the ghost, or nil and why not.
function M.ghost(rec, name, position, direction)
  local e = rec.entity
  local proto = prototypes.entity[name]
  if not proto or #(proto.items_to_place_this or {}) == 0 then return nil, "'" .. tostring(name) .. "' is not a building that can be placed" end
  local dir = geometry.direction_arg(direction or 0)
  if not util.can_build(e.surface, e.force, name, position, direction or 0) then
    return nil, "can't be placed at " .. geometry.short_text(position) .. ": " .. in_the_way(e.surface, name, position, geometry.direction_index(dir))
  end
  local ghost = e.surface.create_entity{name = "entity-ghost", inner_name = name, force = e.force, position = position, direction = dir,
    raise_built = true}
  if not ghost then return nil, "the game placed nothing at " .. geometry.short_text(position) end
  return ghost
end

M.predicted = predicted -- (the tests compare it with the game)
M.note_miss = note_miss

return M
