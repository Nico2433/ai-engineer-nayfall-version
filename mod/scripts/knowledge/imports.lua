-- What a surface can ever give, and which other planets give what it can't: from prototypes, the surface's
-- map generation and the planets' own map generation and surface properties only (any mods). Shared by
-- world.lua (the profile's imports) and goals.lua (NEEDS_IMPORT), which mustn't depend on world.lua's caches.
--
-- Module state: `P`, lookup tables built once per load from prototypes only, in sorted name order (the
-- stated exception to "no state outside storage", like reach.lua's).
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local staged = require("scripts.core.staged")
local core_proto = require("scripts.core.proto")
local plan = require("scripts.knowledge.plan")
local machines = require("scripts.knowledge.plan_machines")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local M = {}

local NONE = {}
local RECYCLING = {recycling = true}

local get = core_proto.field
M.get = get

local sorted_keys = sorted.keys

-- natural: minable entities with map generation, {name, type, gives ("f:" fluids), items, category,
-- needs_fluid, hand}; minable: the same for every minable natural entity, with map generation or not
-- (Obsidiax's rock plants are placed by its script); resources[product] = resource entities giving it (an
-- item or a fluid: crude oil), by name; fluid_tiles[fluid] = tiles giving it.
local P
local PB -- the build in progress: {P, names, at, natural}
-- One slice of the build (`budget` entities; all when nil): whether it's complete. A pure memo of prototypes.
function M.protos_step(budget)
  if P then return true end
  if not PB then
    PB = {P = {natural = {}, minable = {}, resources = {}, fluid_tiles = {}}, at = 1,
      natural = prototypes.get_entity_filtered({{filter = "type", type = {"resource", "tree", "simple-entity", "fish", "plant"}}})}
    PB.names = sorted_keys(PB.natural)
  end
  local out = PB.P
  local last = budget and math.min(#PB.names, PB.at + budget - 1) or #PB.names
  while PB.at <= last do
    local name = PB.names[PB.at]
    PB.at = PB.at + 1
    local proto = PB.natural[name]
    local props = proto.mineable_properties
    if props and props.minable then
      local gives, items = {}, {}
      for _, p in ipairs(props.products or NONE) do
        gives[#gives + 1] = (p.type == "fluid" and "f:" or "") .. p.name
        if p.type == "item" then items[#items + 1] = p.name end
        if proto.type == "resource" then
          local list = out.resources[p.name] or {}
          if list[#list] ~= name then list[#list + 1] = name end
          out.resources[p.name] = list
        end
      end
      table.sort(items)
      local entry = {name = name, type = proto.type, gives = gives, items = items,
        category = proto.type == "resource" and proto.resource_category or nil, needs_fluid = props.required_fluid,
        hand = not props.required_fluid}
      out.minable[#out.minable + 1] = entry
      if get(proto, "autoplace_specification") then out.natural[#out.natural + 1] = entry end
    end
  end
  if PB.at > #PB.names then
    out.fluid_tiles = core_proto.fluid_tiles()
    P, PB = out, nil
    return true
  end
  return false
end
function M.protos()
  while not M.protos_step() do end
  return P
end

-- Whether a map's generation settings place entity `name`: listed in its entity settings, or its autoplace
-- control is one of the map's. (Every surface treats missing names as default and every natural entity is
-- default-enabled, so that flag says nothing.)
local controls = {} -- entity name -> its autoplace control (false: none): prototypes only
function M.placed(mgs, name)
  local entity = mgs and mgs.autoplace_settings and mgs.autoplace_settings.entity
  if entity and entity.settings and entity.settings[name] then return true end
  local control = controls[name]
  if control == nil then
    local spec = get(prototypes.entity[name], "autoplace_specification")
    control = spec and spec.control or false
    controls[name] = control
  end
  return control and mgs and mgs.autoplace_controls and mgs.autoplace_controls[control] ~= nil or false
end
local placed = M.placed

-- Items and fluids ("f:" names) `surface` can ever give: what its map generation places and what's found
-- near home (`found(name)` for an entity, `found_fluids[fluid]`), through every recipe that works here,
-- spoiling and planting. Not what can be made now (that's reach): whether something missing could come
-- from here at all, or has to be brought. Recycling counts for what's found raw (mined, or from recycling
-- something raw, such as Fulgora's mined scrap: gears from scrap recycle into iron plates), not for what's
-- crafted here: every item recycles into its main recipe's ingredients, so Lignumis's own burner drill
-- would "give" iron plates.
--
-- Two memos (module locals, pure functions of their key plus the prototypes, so cold or warm gives the same
-- answer on every peer): the recipe structure per surface (and its property values, which the recipes'
-- surface conditions read), and the result per everything it reads (surface, properties, what the map
-- generation and `found` place, fluids). Callers only read the returned set.
local function key_of(x) return (x.type == "fluid" and "f:" or "") .. x.name end

local function property_signature(surface)
  local parts = {surface.index}
  for _, name in ipairs(sorted_keys(prototypes.surface_property)) do
    local ok, value = pcall(surface.get_property, name)
    parts[#parts + 1] = ok and tostring(value) or "-"
  end
  return table.concat(parts, "|")
end

-- The crafting categories nothing can work in here: some machine has them, and neither a hand nor any machine that stands on
-- `surface` (a captive spawner needs Nauvis's pressure, and its eggs take no ingredient). Only machines with a surface
-- condition are asked (plan_machines.standing); sets only, so the order of the walk doesn't show.
local function barred(surface, standing)
  local shut, stands = {}, {}
  for c, list in pairs(standing.gated) do
    local open = standing.open[c]
    for _, m in ipairs(list) do
      if open then break end
      if stands[m.name] == nil then stands[m.name] = core_proto.surface_ok(m, surface) end
      open = stands[m.name]
    end
    if not open then shut[c] = true end
  end
  return shut
end

-- Whether every category of recipe `r` is in `shut` (barred).
local function no_machine(r, shut)
  for _, c in ipairs(core_proto.categories(r)) do
    if not shut[c] then return false end
  end
  return true
end

-- Horn clauses: each recipe that works here waits for all its ingredients. Recycling recipes of one
-- ingredient, hidden or visible (Fulgora's scrap recycling), wait for it raw: scrap mined on Fulgora
-- recycles into concrete and so iron ore, scrap crafted from Obsidiax's scrap rock bacteria doesn't.
local structures = {}
local building = {} -- signature -> the structure being built: {s, names, at}
-- One slice of a surface's recipe structure (`budget` recipes; all when nil): the structure when complete.
local function structure_step(surface, signature, budget)
  local s = structures[signature]
  if s then return s end
  local b = building[signature]
  if not b then
    local names = staged.names("recipe", budget)
    -- (Entities are dearer to read than recipes: no more of them a call than the warm-up's own slice.)
    local standing = names and machines.standing(budget and math.min(budget, 350))
    if not standing then return nil end
    b = {s = {waiting = {}, uses = {}, recycle = {}, visible = {}, starts = {}}, names = names, at = 1, shut = barred(surface, standing)}
    building[signature] = b
    if budget then return nil end
  end
  s = b.s
  local last = budget and math.min(#b.names, b.at + budget - 1) or #b.names
  while b.at <= last do
    local name = b.names[b.at]
    b.at = b.at + 1
    local r = prototypes.recipe[name]
    local recycling = util.crafted_by(r, RECYCLING) ~= nil
    if (recycling or plan.usable(r)) and reach.surface_ok(r, surface) and not no_machine(r, b.shut) then
      if recycling and (r.hidden or #r.ingredients == 1) then
        local i = r.ingredients[1]
        if i then
          local list = s.recycle[key_of(i)] or {}
          list[#list + 1] = name
          s.recycle[key_of(i)] = list
        end
      else
        s.visible[name] = recycling
        local key, n = {}, 0
        for _, i in ipairs(r.ingredients) do
          local k = key_of(i)
          if not key[k] then
            key[k], n = true, n + 1
            local list = s.uses[k] or {}
            list[#list + 1] = name
            s.uses[k] = list
          end
        end
        s.waiting[name] = n
        if n == 0 then
          for _, p in ipairs(r.products) do s.starts[#s.starts + 1] = {key_of(p), recycling} end
        end
      end
    end
  end
  if b.at <= #b.names then return nil end
  building[signature] = nil
  if table_size(structures) >= 32 then structures = {} end
  structures[signature] = s
  return s
end
local function structure(surface, signature) return structure_step(surface, signature) end

-- Builds `surface`'s recipe structure a slice a call, for callers that spread it (world_profile's steps):
-- whether it's complete.
function M.warm(surface, budget)
  return structure_step(surface, property_signature(surface), budget) ~= nil
end

-- The minable natural entities of `surface` that found near home would add something its map generation
-- doesn't give (M.native asks `found` about no others), by name.
function M.unplaced(surface)
  local mgs = surface.map_gen_settings
  local protos = M.protos().minable
  local here, given, out = {}, {}, {}
  for i, e in ipairs(protos) do
    if placed(mgs, e.name) then
      here[i] = true
      for _, g in ipairs(e.gives) do given[g] = true end
    end
  end
  for i, e in ipairs(protos) do
    if not here[i] then
      for _, g in ipairs(e.gives) do
        if not given[g] then out[#out + 1] = e.name; break end
      end
    end
  end
  return out, here
end

local results = {}
function M.native(surface, found, found_fluids)
  local mgs = surface.map_gen_settings
  local signature = property_signature(surface)
  -- (Every minable natural entity: one without map generation counts when it's found near home. `found` is a wide search, so it isn't
  -- asked about one that could add nothing: all it gives the placed ones already do, which leaves the set the same.)
  local entities, key = {}, {signature}
  local others, here = M.unplaced(surface)
  local asked = {}
  for _, name in ipairs(others) do asked[name] = true end
  for i, e in ipairs(M.protos().minable) do
    if here[i] or (asked[e.name] and found(e.name)) then entities[#entities + 1] = e; key[#key + 1] = e.name end
  end
  key[#key + 1] = "|"
  local fluids = sorted_keys(found_fluids or NONE)
  for _, f in ipairs(fluids) do key[#key + 1] = f end
  key[#key + 1] = "|"
  local tiles = mgs.autoplace_settings and mgs.autoplace_settings.tile and mgs.autoplace_settings.tile.settings
  local tile_fluids = {}
  for _, name in ipairs(sorted_keys(tiles or NONE)) do
    local t = prototypes.tile[name]
    if t and t.fluid then tile_fluids[#tile_fluids + 1] = t.fluid.name; key[#key + 1] = t.fluid.name end
  end
  key = table.concat(key, ",")
  local known = results[key]
  if known then return known end

  local have, raw, todo = {}, {}, {}
  local function gain(k, is_raw)
    local new = not have[k] or (is_raw and not raw[k])
    have[k] = true
    if is_raw then raw[k] = true end
    if new then todo[#todo + 1] = k end
  end
  for _, e in ipairs(entities) do for _, g in ipairs(e.gives) do gain(g, true) end end
  for _, f in ipairs(fluids) do gain("f:" .. f, true) end
  for _, f in ipairs(tile_fluids) do gain("f:" .. f, true) end
  local s = structure(surface, signature)
  local uses, recycle, visible = s.uses, s.recycle, s.visible
  local waiting = {}
  for name, n in pairs(s.waiting) do waiting[name] = n end
  for _, st in ipairs(s.starts) do gain(st[1], st[2]) end
  local counted, recycled = {}, {}
  local i = 1
  while todo[i] do
    local k = todo[i]
    i = i + 1
    local it = k:sub(1, 2) ~= "f:" and prototypes.item[k]
    if it then
      if it.spoil_result then gain(it.spoil_result.name, raw[k]) end
      local plant = it.plant_result
      local props = plant and plant.mineable_properties
      for _, p in ipairs(props and props.products or NONE) do gain(key_of(p), raw[k]) end
    end
    if not counted[k] then
      counted[k] = true
      for _, rname in ipairs(uses[k] or NONE) do
        local n = waiting[rname] - 1
        waiting[rname] = n
        if n == 0 then
          for _, p in ipairs(prototypes.recipe[rname].products) do gain(key_of(p), visible[rname]) end
        end
      end
    end
    if raw[k] and not recycled[k] then
      recycled[k] = true
      for _, rname in ipairs(recycle[k] or NONE) do
        for _, p in ipairs(prototypes.recipe[rname].products) do gain(key_of(p), true) end
      end
    end
  end
  if table_size(results) >= 64 then results = {} end
  results[key] = have
  return have
end

-- What `surface`'s map generation gives by itself: the part of M.native that needs no look around (more found
-- near home only adds to it). A memo of M.native's (knowledge/warm.lua fills it after a load).
local function nothing() return false end
function M.from_map(surface) return M.native(surface, nothing) end

-- A surface property of a planet prototype (its own value, else the property's default).
local function planet_property(planet, property)
  local props = get(planet, "surface_properties")
  local v = props and props[property]
  if v == nil then
    local p = prototypes.surface_property[property]
    v = p and p.default_value
  end
  return v
end

local function planet_ok(recipe, planet)
  for _, c in ipairs(recipe.surface_conditions or NONE) do
    local v = planet_property(planet, c.property)
    if v and ((c.min and v < c.min) or (c.max and v > c.max)) then return false end
  end
  return true
end

-- The planets other than `surface`'s, by name: {name, proto, mgs}.
local others_memo = {} -- planet name ("" elsewhere) -> the list: planet prototypes only, read only
function M.others(surface)
  local here = surface.planet and surface.planet.name
  local known = others_memo[here or ""]
  if known then return known end
  local out = {}
  for _, name in ipairs(sorted_keys(game.planets)) do
    if name ~= here then
      local proto = game.planets[name].prototype
      out[#out + 1] = {name = name, proto = proto, mgs = get(proto, "map_gen_settings")}
    end
  end
  others_memo[here or ""] = out
  return out
end

-- What planet `o` (of M.others) gives: M.from_map asked of something that answers as a surface of it would, so it is found as for
-- the planet stood on, through every recipe that works there. Prototypes only, so it holds for the load: by planet name.
local planet_gives = {}
local function stand_in(o)
  return {index = "planet:" .. o.name, name = o.name, map_gen_settings = o.mgs or {},
    get_property = function(property) return planet_property(o.proto, property) end}
end
local function gives(o)
  local known = planet_gives[o.name]
  if known then return known end
  known = M.from_map(stand_in(o))
  planet_gives[o.name] = known
  return known
end

-- Asking a planet reads every recipe, and the whole answer is one call's work when the warm-up hasn't got there yet: only where
-- planets x recipes is small (Space Age: a few thousand; a pack of 44 planets and 25000 recipes would hold the game for seconds).
-- Beyond it, the one-step look. From prototypes alone, so every player's game decides alike.
local DEEP = 100000
local function deep(others) return #others * #prototypes.recipe <= DEEP end

-- Whether planet `o` places something that drops `item`, or the sources of every item ingredient of a recipe for it that
-- works there.
local function one_step(o, item, index)
  local function dug(name)
    for _, s in ipairs(sources.of(name)) do
      if placed(o.mgs, s.name) then return true end
    end
    return false
  end
  if dug(item) then return true end
  for _, r in ipairs(index[item] or NONE) do
    if planet_ok(r, o.proto) then
      local all, raw = true, 0
      for _, i in ipairs(r.ingredients) do
        if i.type == "item" then
          raw = raw + 1
          if not dug(i.name) then all = false break end
        end
      end
      if raw > 0 and all then return true end
    end
  end
  return false
end

-- The other planets' answers for `surface`'s engineers, built ahead (warm.lua): a slice of one planet's recipes, or one
-- planet's answer, a call (never both: each is a tick's worth). Whether all are there.
local sliced = {} -- planet name -> its recipes are all read
function M.warm_others(surface, budget)
  local others = M.others(surface)
  if not deep(others) then return true end
  for _, o in ipairs(others) do
    if not planet_gives[o.name] then
      if sliced[o.name] then gives(o)
      else sliced[o.name] = M.warm(stand_in(o), budget) end
      return false
    end
  end
  return true
end

-- The other planets `item` comes from: those that give it (above). With none, for recipes with surface conditions, one where
-- such a recipe works (its parts may have to be shipped there). `index` is plan.context's (item -> recipes).
-- Kept per list of planets and item (`others` is M.others', one table a planet: prototype data only, so the
-- answer is the same every time; the lists are shared and only read).
local origin_memo = setmetatable({}, {__mode = "k"})
function M.origins(item, others, index)
  local of = origin_memo[others]
  if not of then of = {} origin_memo[others] = of end
  local known = of[item]
  if known then return known end
  local out = {}
  local all = deep(others)
  for _, o in ipairs(others) do
    if all and gives(o)[item] or not all and one_step(o, item, index) then out[#out + 1] = o.name end
  end
  if not out[1] then
    for _, o in ipairs(others) do
      for _, r in ipairs(index[item] or NONE) do
        if #(r.surface_conditions or NONE) > 0 and planet_ok(r, o.proto) then out[#out + 1] = o.name break end
      end
    end
  end
  of[item] = out
  return out
end

-- The other planets fluid `fluid` comes from: tiles giving it, or something mined for it (crude oil).
function M.fluid_origins(fluid, others)
  local out = {}
  for _, o in ipairs(others) do
    local from = false
    local tiles = o.mgs and o.mgs.autoplace_settings and o.mgs.autoplace_settings.tile and o.mgs.autoplace_settings.tile.settings
    for _, t in ipairs(M.protos().fluid_tiles[fluid] or NONE) do
      if tiles and tiles[t] then from = true; break end
    end
    if not from then
      for _, e in ipairs(M.protos().natural) do
        for _, g in ipairs(e.gives) do
          if g == "f:" .. fluid and placed(o.mgs, e.name) then from = true; break end
        end
        if from then break end
      end
    end
    if from then out[#out + 1] = o.name end
  end
  return out
end

-- The planet's name for messages (the surface's name when it isn't a planet's).
function M.planet_name(surface) return surface.planet and surface.planet.name or surface.name end

-- What an owner is asked to bring: "needs <item>, which can't be made on <planet>: ask your owner to bring
-- <count> (found on <planets>)". Goals' NEEDS_IMPORT and craft/give failures use the same words.
function M.ask_text(item, planet, count, planets)
  return "needs " .. item .. ", which can't be made on " .. planet .. ": ask your owner to bring " .. count ..
    (#planets > 0 and (" (found on " .. table.concat(planets, ", ") .. ")") or "")
end

-- For an item this surface can't give but another planet does: "X can't be made on P; ask your owner to bring
-- it (found on ...)", else nil. `chk` (M.checker, made on first use around `center`) is reused across one
-- call's items and returned. Callers use it on their failure paths only: the checker isn't cheap.
function M.away_text(force, surface, center, item, chk, count)
  if type(item) ~= "string" or not prototypes.item[item] then return nil, chk end
  chk = chk or M.checker(force, surface, center)
  local planets = chk.import(item)
  if not planets then return nil, chk end
  return item .. " can't be made on " .. chk.planet .. "; ask your owner to bring " .. (count and count > 0 and tostring(count) or "it") ..
    " (found on " .. table.concat(planets, ", ") .. ")", chk
end



-- The set of fluids some tile near `center` holds, all looked for together (sources.prime), under the keys world.lua's
-- profile asks with.
function M.fluids_near(surface, center)
  local T = M.protos().fluid_tiles
  local fluids, groups = sorted_keys(T), {}
  for i, fluid in ipairs(fluids) do groups[i] = {key = "tile-fluid:" .. fluid, names = T[fluid]} end
  sources.prime(surface, groups, center, true)
  local found = {}
  for i, fluid in ipairs(fluids) do
    if sources.tiles_present(surface, groups[i].key, T[fluid], center) then found[fluid] = true end
  end
  return found
end

-- M.native around the center of `rctx`: with the tile fluids near and the natural entities near that could add
-- something (M.native asks only about those), looked for together.
local function near_native(rctx)
  local surface = rctx.surface
  local fluids = M.fluids_near(surface, rctx.center)
  local near
  return M.native(surface, function(name)
    if not near then near = reach.present_set(rctx, M.unplaced(surface)) end
    return near[name]
  end, fluids)
end

-- A per-call checker for `surface` around `center` (goals and tools; never cached across calls):
-- chk.native(item) (this surface can ever give it: map generation, or present near home via reach) and
-- chk.elsewhere(item) (the other planets that give it, sorted).
function M.checker(force, surface, center, rctx)
  local chk = {planet = M.planet_name(surface)}
  local from_map, here, others, idx
  rctx = rctx or reach.context(force, surface, center)
  center = rctx.center
  function chk.native(item)
    if not here then
      -- (What the map generation gives needs no look around.)
      from_map = from_map or M.from_map(surface)
      if from_map[item] == true then return true end
      here = near_native(rctx)
    end
    return here[item] == true
  end
  function chk.elsewhere(item)
    others = others or M.others(surface)
    idx = idx or plan.context(force).index
    return M.origins(item, others, idx)
  end
  -- The import an item is: nil when it's makeable here now, can come from this surface at all, or comes
  -- from no other planet either; else the planets that have it.
  function chk.import(item)
    if not prototypes.item[item] or reach.makeable(rctx, item) or chk.native(item) then return nil end
    local planets = chk.elsewhere(item)
    return #planets > 0 and planets or nil
  end
  return chk
end

return M
