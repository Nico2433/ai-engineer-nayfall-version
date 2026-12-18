-- What a surface can ever give, and which other planets give what it can't: from prototypes, the surface's
-- map generation and the planets' own map generation and surface properties only (any mods). Shared by
-- world.lua (the profile's imports) and goals.lua (NEEDS_IMPORT), which mustn't depend on world.lua's caches.
--
-- Module state: `P`, lookup tables built once per load from prototypes only, in sorted name order (the
-- stated exception to "no state outside storage", like reach.lua's).
local util = require("scripts.core.util")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local M = {}

local NONE = {}
local RECYCLING = {recycling = true}

-- A prototype field that may not exist for this prototype type (the API raises instead of returning nil).
local function get(object, key)
  local ok, value = pcall(function() return object[key] end)
  if ok then return value end
end
M.get = get

local function sorted_keys(t)
  local out = {}
  for k in pairs(t) do out[#out + 1] = k end
  table.sort(out)
  return out
end

-- natural: minable entities with map generation, {name, type, gives ("f:" fluids), items, category,
-- needs_fluid, hand}; minable: the same for every minable natural entity, with map generation or not
-- (Obsidiax's rock plants are placed by its script); resources[product] = resource entities giving it (an
-- item or a fluid: crude oil), by name; fluid_tiles[fluid] = tiles giving it.
local P
function M.protos()
  if P then return P end
  P = {natural = {}, minable = {}, resources = {}, fluid_tiles = {}}
  local natural = prototypes.get_entity_filtered({{filter = "type", type = {"resource", "tree", "simple-entity", "fish", "plant"}}})
  for _, name in ipairs(sorted_keys(natural)) do
    local proto = natural[name]
    local props = proto.mineable_properties
    if props and props.minable then
      local gives, items = {}, {}
      for _, p in ipairs(props.products or NONE) do
        gives[#gives + 1] = (p.type == "fluid" and "f:" or "") .. p.name
        if p.type == "item" then items[#items + 1] = p.name end
        if proto.type == "resource" then
          local list = P.resources[p.name] or {}
          if list[#list] ~= name then list[#list + 1] = name end
          P.resources[p.name] = list
        end
      end
      table.sort(items)
      local entry = {name = name, type = proto.type, gives = gives, items = items,
        category = proto.type == "resource" and proto.resource_category or nil, needs_fluid = props.required_fluid,
        hand = not props.required_fluid}
      P.minable[#P.minable + 1] = entry
      if get(proto, "autoplace_specification") then P.natural[#P.natural + 1] = entry end
    end
  end
  for _, name in ipairs(sorted_keys(prototypes.tile)) do
    local f = prototypes.tile[name].fluid
    if f then
      local list = P.fluid_tiles[f.name] or {}
      list[#list + 1] = name
      P.fluid_tiles[f.name] = list
    end
  end
  return P
end

-- Whether a map's generation settings place entity `name`: listed in its entity settings, or its autoplace
-- control is one of the map's. (Every surface treats missing names as default and every natural entity is
-- default-enabled, so that flag says nothing.)
function M.placed(mgs, name)
  local entity = mgs and mgs.autoplace_settings and mgs.autoplace_settings.entity
  if entity and entity.settings and entity.settings[name] then return true end
  local spec = get(prototypes.entity[name], "autoplace_specification")
  return spec and spec.control and mgs and mgs.autoplace_controls and mgs.autoplace_controls[spec.control] ~= nil or false
end
local placed = M.placed

-- Items and fluids ("f:" names) `surface` can ever give: what its map generation places and what's found
-- near home (`found(name)` for an entity, `found_fluids[fluid]`), through every recipe that works here,
-- spoiling and planting. Not what can be made now (that's reach): whether something missing could come
-- from here at all, or has to be brought. Recycling counts for what's found raw (mined, or from recycling
-- something raw, such as Fulgora's mined scrap: gears from scrap recycle into iron plates), not for what's
-- crafted here: every item recycles into its main recipe's ingredients, so Lignumis's own burner drill
-- would "give" iron plates.
function M.native(surface, found, found_fluids)
  local mgs = surface.map_gen_settings
  local have, raw, todo = {}, {}, {}
  local function gain(key, is_raw)
    local new = not have[key] or (is_raw and not raw[key])
    have[key] = true
    if is_raw then raw[key] = true end
    if new then todo[#todo + 1] = key end
  end
  local function key_of(x) return (x.type == "fluid" and "f:" or "") .. x.name end
  -- (Every minable natural entity: one without map generation counts when it's found near home.)
  for _, e in ipairs(M.protos().minable) do
    if placed(mgs, e.name) or found(e.name) then for _, g in ipairs(e.gives) do gain(g, true) end end
  end
  for _, f in ipairs(sorted_keys(found_fluids or NONE)) do gain("f:" .. f, true) end
  local tiles = mgs.autoplace_settings and mgs.autoplace_settings.tile and mgs.autoplace_settings.tile.settings
  for _, name in ipairs(sorted_keys(tiles or NONE)) do
    local t = prototypes.tile[name]
    if t and t.fluid then gain("f:" .. t.fluid.name, true) end
  end
  -- Horn clauses: each recipe that works here waits for all its ingredients. Recycling recipes of one
  -- ingredient, hidden or visible (Fulgora's scrap recycling), wait for it raw: scrap mined on Fulgora
  -- recycles into concrete and so iron ore, scrap crafted from Obsidiax's scrap rock bacteria doesn't.
  local waiting, uses, recycle, visible = {}, {}, {}, {}
  for _, name in ipairs(sorted_keys(prototypes.recipe)) do
    local r = prototypes.recipe[name]
    local recycling = util.crafted_by(r, RECYCLING) ~= nil
    if (recycling or plan.usable(r)) and reach.surface_ok(r, surface) then
      if recycling and (r.hidden or #r.ingredients == 1) then
        local i = r.ingredients[1]
        if i then
          local list = recycle[key_of(i)] or {}
          list[#list + 1] = name
          recycle[key_of(i)] = list
        end
      else
        visible[name] = recycling
        local key, n = {}, 0
        for _, i in ipairs(r.ingredients) do
          local k = key_of(i)
          if not key[k] then
            key[k], n = true, n + 1
            local list = uses[k] or {}
            list[#list + 1] = name
            uses[k] = list
          end
        end
        waiting[name] = n
        if n == 0 then
          for _, p in ipairs(r.products) do gain(key_of(p), recycling) end
        end
      end
    end
  end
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
  return have
end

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
function M.others(surface)
  local out = {}
  local here = surface.planet and surface.planet.name
  for _, name in ipairs(sorted_keys(game.planets)) do
    if name ~= here then
      local proto = game.planets[name].prototype
      out[#out + 1] = {name = name, proto = proto, mgs = get(proto, "map_gen_settings")}
    end
  end
  return out
end

-- The other planets `item` comes from: one whose map generation places something dropping it, or one
-- placing the sources of every item ingredient of a recipe for it that works there, or (for recipes with
-- surface conditions) one where the recipe works. `index` is plan.context's (item -> recipes).
function M.origins(item, others, index)
  local out = {}
  for _, o in ipairs(others) do
    local from = false
    for _, s in ipairs(sources.of(item)) do
      if placed(o.mgs, s.name) then from = true; break end
    end
    if not from then
      for _, r in ipairs(index[item] or NONE) do
        if planet_ok(r, o.proto) then
          local all, raw = true, 0
          for _, i in ipairs(r.ingredients) do
            if i.type == "item" then
              raw = raw + 1
              local any = false
              for _, s in ipairs(sources.of(i.name)) do
                if placed(o.mgs, s.name) then any = true; break end
              end
              if not any then all = false; break end
            end
          end
          if (raw > 0 and all) or (#(r.surface_conditions or NONE) > 0) then from = true; break end
        end
      end
    end
    if from then out[#out + 1] = o.name end
  end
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

-- A per-call checker for `surface` around `center` (goals and tools; never cached across calls):
-- chk.native(item) (this surface can ever give it: map generation, or present near home via reach) and
-- chk.elsewhere(item) (the other planets that give it, sorted).
function M.checker(force, surface, center, rctx)
  local chk = {planet = M.planet_name(surface)}
  local here, others, idx
  rctx = rctx or reach.context(force, surface, center)
  center = rctx.center
  function chk.native(item)
    if not here then
      -- Tile fluids near home, like world.lua's profile (cached in storage by sources.tiles_present).
      local fluids = {}
      local T = M.protos().fluid_tiles
      for _, fluid in ipairs(sorted_keys(T)) do
        if sources.tiles_present(surface, "tile-fluid:" .. fluid, T[fluid], center) then fluids[fluid] = true end
      end
      here = M.native(surface, function(name) return reach.present(rctx, name) end, fluids)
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
