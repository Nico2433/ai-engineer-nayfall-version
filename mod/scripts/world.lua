-- What the engineer's world offers, read from the loaded game (any mods) rather than assumed from vanilla,
-- per surface and around home. Worked out on request (`/ai world`, the `world` op): it walks recipes,
-- technologies and the map, so it isn't for hot paths, and goals and the autopilot never read it (they ask
-- reach.lua themselves).
--
-- The profile is split in two (docs/plans/planet-profile.md, B2):
-- - static: facts of the planet, from what the surface's map generation places (never from what's near
--   home, never counts): resources, nature, the fluids of its tiles, what its items spoil into. The same
--   whatever is researched, mined or where home is. `brief` (in the system prompt) is made from these only.
-- - dynamic: facts that change as the force researches and mines, around home: patches, tile fluids and
--   nature near home with counts, what's makeable now (machines, materials, fuels, which fluids a pump
--   gives), imports, research by doing. `status` is made from these.
-- Every list is sorted and capped by count (no time cut-offs), so the same game gives the same text.
local util = require("scripts.util")
local plan = require("scripts.plan")
local reach = require("scripts.reach")
local sources = require("scripts.sources")
local M = {}

M.BRIEF_MAX = 900
M.STATUS_MAX = 600
local NATURE_MAX, IMPORTS_MAX, MATERIALS_MAX, RESEARCH_MAX, FUELS_MAX, KIND_MAX = 8, 5, 12, 5, 8, 8
local SCAN_LIMIT = 5000 -- entities read per nature scan (one per entity type)
local WALK_DEPTH = 4
local NONE = {}
local NATURE_TYPES = {"tree", "simple-entity", "plant", "fish"}
local KINDS = {"drills", "furnaces", "assemblers", "labs", "pumps", "power"}
local KIND_OF = {["mining-drill"] = "drills", furnace = "furnaces", ["assembling-machine"] = "assemblers", lab = "labs",
  ["offshore-pump"] = "pumps", boiler = "power", generator = "power", ["burner-generator"] = "power", ["solar-panel"] = "power"}
local RECYCLING = {recycling = true}

-- A prototype field that may not exist for this prototype type (the API raises instead of returning nil).
local function get(object, key)
  local ok, value = pcall(function() return object[key] end)
  if ok then return value end
end

local function sorted_keys(t)
  local out = {}
  for k in pairs(t) do out[#out + 1] = k end
  table.sort(out)
  return out
end

local function cap(list, n)
  local out = {}
  for i = 1, math.min(#list, n) do out[i] = list[i] end
  return out
end

local function plain(key) return key:sub(1, 2) == "f:" and key:sub(3) or key end

-- Prototype-only lookups, built once per load in sorted order (the stated exception to "no state outside
-- storage", like reach.lua's): machine items by kind, fluid tiles by fluid, natural entities
-- with map generation, and per crafting category the usable recipes making an item.
local P
local function protos()
  if P then return P end
  P = {machines = {}, fluid_tiles = {}, natural = {}, crafts = {}}
  for _, name in ipairs(sorted_keys(prototypes.item)) do
    local it = prototypes.item[name]
    local e = it.place_result
    if not it.hidden then
      if e and KIND_OF[e.type] then
        P.machines[#P.machines + 1] = {item = name, entity = e.name, kind = KIND_OF[e.type],
          categories = (e.type == "assembling-machine" or e.type == "furnace") and sorted_keys(e.crafting_categories or NONE) or nil}
      end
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
  local natural = prototypes.get_entity_filtered({{filter = "type", type = {"resource", "tree", "simple-entity", "fish", "plant"}}})
  for _, name in ipairs(sorted_keys(natural)) do
    local proto = natural[name]
    local props = proto.mineable_properties
    if props and props.minable and get(proto, "autoplace_specification") then
      local gives, items = {}, {}
      for _, p in ipairs(props.products or NONE) do
        gives[#gives + 1] = (p.type == "fluid" and "f:" or "") .. p.name
        if p.type == "item" then items[#items + 1] = p.name end
      end
      table.sort(items)
      P.natural[#P.natural + 1] = {name = name, type = proto.type, gives = gives, items = items,
        category = proto.type == "resource" and proto.resource_category or nil, needs_fluid = props.required_fluid,
        hand = not props.required_fluid}
    end
  end
  for _, name in ipairs(sorted_keys(prototypes.recipe)) do
    local r = prototypes.recipe[name]
    if plan.usable(r) then
      local item = false
      for _, p in ipairs(r.products) do if p.type == "item" then item = true; break end end
      if item then
        for _, c in ipairs(util.categories(r)) do
          local list = P.crafts[c] or {}
          list[#list + 1] = r
          P.crafts[c] = list
        end
      end
    end
  end
  return P
end

-- Whether a map's generation settings place entity `name`: listed in its entity settings, or its autoplace
-- control is one of the map's. (Every surface treats missing names as default and every natural entity is
-- default-enabled, so that flag says nothing.)
local function placed(mgs, name)
  local entity = mgs and mgs.autoplace_settings and mgs.autoplace_settings.entity
  if entity and entity.settings and entity.settings[name] then return true end
  local spec = get(prototypes.entity[name], "autoplace_specification")
  return spec and spec.control and mgs and mgs.autoplace_controls and mgs.autoplace_controls[spec.control] ~= nil or false
end

local function ticks_text(t)
  if t >= 216000 and t % 216000 == 0 then return math.floor(t / 216000) .. " h" end
  if t >= 3600 then return (math.floor(t / 360 + 0.5) / 10) .. " min" end
  return (math.floor(t / 6 + 0.5) / 10) .. " s"
end

-- What each item in `items` (and what they spoil into) spoils into, and after how long.
local function spoils(items)
  local out, seen, todo = {}, {}, sorted_keys(items)
  local i = 1
  while todo[i] do
    local name = todo[i]
    i = i + 1
    local it = not seen[name] and prototypes.item[name]
    seen[name] = true
    local to = it and it.spoil_result
    if to then
      out[#out + 1] = {item = name, to = to.name, ticks = it.get_spoil_ticks()}
      todo[#todo + 1] = to.name
    end
  end
  table.sort(out, function(a, b) return a.item < b.item end)
  return out
end

-- ---------------------------------------------------------------------------------------------------
-- Static: what the surface's map generation places, by name.

local function static_facts(surface)
  local mgs = surface.map_gen_settings
  local res, nature, items, any = {}, {}, {}, false
  for _, e in ipairs(protos().natural) do
    if placed(mgs, e.name) then
      any = true
      if e.type == "resource" then
        local gives = {}
        for _, g in ipairs(e.gives) do gives[#gives + 1] = plain(g) end
        res[#res + 1] = {name = e.name, gives = gives, category = e.category, needs_fluid = e.needs_fluid}
        for _, g in ipairs(e.items) do items[g] = true end
      elseif e.hand and #e.items > 0 then
        nature[#nature + 1] = {name = e.name, gives = e.items}
        for _, g in ipairs(e.items) do items[g] = true end
      end
    end
  end
  local by_fluid = {}
  local tiles = mgs.autoplace_settings and mgs.autoplace_settings.tile and mgs.autoplace_settings.tile.settings
  for _, name in ipairs(sorted_keys(tiles or NONE)) do
    local t = prototypes.tile[name]
    if t and t.fluid then
      local list = by_fluid[t.fluid.name] or {}
      list[#list + 1] = name
      by_fluid[t.fluid.name] = list
    end
  end
  local fluids = {}
  for _, f in ipairs(sorted_keys(by_fluid)) do fluids[#fluids + 1] = {fluid = f, tiles = by_fluid[f]} end
  -- `scripted`: map generation places no resource or natural entity at all (Obsidiax: its rock plants come
  -- from a script), so the brief claims no absences.
  return {resources = res, nature = nature, fluids = fluids, spoils = spoils(items), scripted = not any}
end

-- ---------------------------------------------------------------------------------------------------
-- Dynamic: around home.

-- Resource patches around `center` by what they give (one filtered scan).
local function resources(surface, center)
  local out = {}
  for _, e in ipairs(surface.find_entities_filtered{position = center, radius = sources.REACH, type = "resource"}) do
    local s = out[e.name]
    if not s then
      local props = e.prototype.mineable_properties
      local drops = {}
      for _, p in ipairs(props and props.products or NONE) do drops[#drops + 1] = p.name end
      s = {tiles = 0, gives = drops, category = e.prototype.resource_category,
        needs_fluid = props and props.required_fluid or nil, nearest = nil, d = math.huge}
      out[e.name] = s
    end
    s.tiles = s.tiles + 1
    local d = util.distance(e.position, center)
    if d < s.d or (d == s.d and (e.position.x < s.nearest.x or (e.position.x == s.nearest.x and e.position.y < s.nearest.y))) then
      s.d, s.nearest = d, util.pos(e.position)
    end
  end
  for _, s in pairs(out) do s.d = nil end
  return out
end

-- The fluid of each tile kind present around `center`, with tile counts: [{fluid, tiles = {name = n}, n}].
local function fluids_near(surface, center)
  local out = {}
  local T = protos().fluid_tiles
  for _, fluid in ipairs(sorted_keys(T)) do
    local names = T[fluid]
    if surface.count_tiles_filtered{name = names, position = center, radius = sources.REACH, limit = 1} > 0 then
      local entry = {fluid = fluid, tiles = {}, n = 0}
      for _, t in ipairs(names) do
        local n = surface.count_tiles_filtered{name = t, position = center, radius = sources.REACH}
        if n > 0 then entry.tiles[t] = n; entry.n = entry.n + n end
      end
      out[#out + 1] = entry
    end
  end
  return out
end

-- Hand-minable trees, rocks, ruins, plants and fish around `center`: one scan per entity type, at most
-- SCAN_LIMIT entities each, by count then name.
local function nature(surface, center)
  local by = {}
  for _, t in ipairs(NATURE_TYPES) do
    for _, e in ipairs(surface.find_entities_filtered{position = center, radius = sources.REACH, type = t, limit = SCAN_LIMIT}) do
      local s = by[e.name]
      if s == nil then
        local props = e.prototype.mineable_properties
        s = false
        if props and props.minable and not props.required_fluid then
          local gives = {}
          for _, p in ipairs(props.products or NONE) do
            if p.type == "item" then gives[#gives + 1] = p.name end
          end
          if #gives > 0 then table.sort(gives); s = {name = e.name, type = t, n = 0, gives = gives} end
        end
        by[e.name] = s
      end
      if s then s.n = s.n + 1 end
    end
  end
  local all = {}
  for _, s in pairs(by) do if s then all[#all + 1] = s end end
  table.sort(all, function(a, b) if a.n ~= b.n then return a.n > b.n end return a.name < b.name end)
  return all
end

-- Fuels obtainable here: items that burn (not buildings) and are makeable now, by MJ then name.
local function fuels(rctx)
  local out = {}
  for _, f in ipairs(reach.fuels()) do
    if reach.makeable(rctx, f.name) then
      local categories = {}
      for i, c in ipairs(f.categories) do categories[i] = c end
      table.sort(categories)
      out[#out + 1] = {name = f.name, mj = math.floor(f.value / 1e5 + 0.5) / 10, categories = categories}
    end
  end
  table.sort(out, function(a, b) if a.mj ~= b.mj then return a.mj > b.mj end return a.name < b.name end)
  return cap(out, FUELS_MAX)
end

local function names_of(x)
  if type(x) == "string" then return {x} end
  if type(x) ~= "table" then return {} end
  if x.name then return {x.name} end
  local out = {}
  for _, v in ipairs(x) do out[#out + 1] = type(v) == "table" and (v.name or v[1]) or v end
  return out
end

-- Research the force can start now (`ready`) and one step after (techs whose missing prerequisites are all
-- ready): the lab packs of both, the recipes both unlock ("next"), and the ready trigger technologies, by name.
local function frontier(force)
  local in_labs, packs, next_recipes, triggers = {}, {}, {}, {}
  local names = sorted_keys(force.technologies)
  local ready = {}
  for _, name in ipairs(names) do
    local tech = force.technologies[name]
    if tech.enabled and not tech.researched then
      local ok = true
      for _, pre in pairs(tech.prerequisites) do if not pre.researched then ok = false; break end end
      ready[name] = ok
    end
  end
  for _, name in ipairs(names) do
    local tech = force.technologies[name]
    local near = ready[name]
    if ready[name] == false then
      near = true
      for pre_name, pre in pairs(tech.prerequisites) do
        if not pre.researched and not ready[pre_name] then near = false; break end
      end
    end
    if near then
      local proto = tech.prototype
      for _, effect in ipairs(proto.effects or NONE) do
        if effect.type == "unlock-recipe" then next_recipes[effect.recipe] = true end
      end
      if not proto.research_trigger then
        for _, i in ipairs(tech.research_unit_ingredients) do packs[i.name] = true end
      end
    end
    if ready[name] then
      local trigger = tech.prototype.research_trigger
      if trigger then triggers[#triggers + 1] = {tech = name, trigger = trigger}
      else in_labs[#in_labs + 1] = name end
    end
  end
  return triggers, in_labs, sorted_keys(packs), next_recipes
end

-- Items and fluids ("f:" names) this surface can ever give: what its map generation places and what's near
-- home, through every recipe that works here, spoiling and planting. Not what can be made now (that's
-- reach): whether something missing could come from here at all, or has to be brought. Recycling counts
-- for what's found raw (mined, or from a visible recycling recipe such as Fulgora's scrap: gears from scrap
-- recycle into iron plates), not for what's crafted here: every item recycles into its main recipe's
-- ingredients, so Lignumis's own burner drill would "give" iron plates.
local function native(surface, found_entities, found_fluids)
  local mgs = surface.map_gen_settings
  local have, raw, todo = {}, {}, {}
  local function gain(key, is_raw)
    local new = not have[key] or (is_raw and not raw[key])
    have[key] = true
    if is_raw then raw[key] = true end
    if new then todo[#todo + 1] = key end
  end
  local function key_of(x) return (x.type == "fluid" and "f:" or "") .. x.name end
  for _, e in ipairs(protos().natural) do
    if found_entities[e.name] or placed(mgs, e.name) then for _, g in ipairs(e.gives) do gain(g, true) end end
  end
  for f in pairs(found_fluids) do gain("f:" .. f, true) end
  local tiles = mgs.autoplace_settings and mgs.autoplace_settings.tile and mgs.autoplace_settings.tile.settings
  for name in pairs(tiles or NONE) do
    local t = prototypes.tile[name]
    if t and t.fluid then gain("f:" .. t.fluid.name, true) end
  end
  -- Horn clauses: each recipe that works here waits for all its ingredients. Hidden recycling recipes
  -- (one ingredient) wait for it raw.
  local waiting, uses, recycle, visible = {}, {}, {}, {}
  for name, r in pairs(prototypes.recipe) do
    local recycling = util.crafted_by(r, RECYCLING) ~= nil
    if (recycling or plan.usable(r)) and reach.surface_ok(r, surface) then
      if recycling and r.hidden then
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

-- The other planets `item` comes from: one whose map generation places something dropping it, or one
-- placing the sources of every item ingredient of a recipe for it that works there, or (for recipes with
-- surface conditions) one where the recipe works.
local function origins(item, others, index)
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
local function fluid_origins(fluid, others)
  local out = {}
  for _, o in ipairs(others) do
    local from = false
    local tiles = o.mgs and o.mgs.autoplace_settings and o.mgs.autoplace_settings.tile and o.mgs.autoplace_settings.tile.settings
    for _, t in ipairs(protos().fluid_tiles[fluid] or NONE) do
      if tiles and tiles[t] then from = true; break end
    end
    if not from then
      for _, e in ipairs(protos().natural) do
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

-- The recipe to look into for `item` here: enabled first, else the first by name, among usable recipes that
-- work on the surface (and pass `allow`, when given).
local function recipe_here(rctx, item, allow)
  local best
  for _, r in ipairs(rctx.plan.index[item] or NONE) do
    if reach.surface_ok(r, rctx.surface) and (not allow or allow(r)) then
      local enabled = rctx.force.recipes[r.name].enabled
      if enabled and (not best or not best.enabled or r.name < best.r.name) then best = {r = r, enabled = true}
      elseif not enabled and (not best or (not best.enabled and r.name < best.r.name)) then best = {r = r, enabled = false} end
    end
  end
  return best and best.r
end

-- What's missing for the needed items `roots` ({item, depth}), breadth first so each item is decided once
-- at the shallowest depth it's reached: `made` (makeable now), `here` (this surface can give it later:
-- research, building), `import` (neither: named where its recipe only lacks raw things from elsewhere, iron
-- plates rather than iron ore) or `expand` (its recipe's missing refined ingredients are looked into). A
-- missing fluid ingredient is named itself ("f:" key), not the item needing it.
local function decide(rctx, roots, here)
  local index = rctx.plan.index
  local decided, queue = {}, {}
  table.sort(roots, function(a, b) if a.depth ~= b.depth then return a.depth < b.depth end return a.item < b.item end)
  for _, r in ipairs(roots) do queue[#queue + 1] = r end
  local i = 1
  while queue[i] do
    local item, depth = queue[i].item, queue[i].depth
    i = i + 1
    if not decided[item] then
      local d = {fluids = {}, children = {}}
      decided[item] = d
      if reach.makeable(rctx, item) then d.kind = "made"
      elseif here[item] then d.kind = "here"
      else
        local r = depth < WALK_DEPTH and recipe_here(rctx, item)
        if not r then d.kind = "import"
        else
          local raw = false
          for _, ing in ipairs(r.ingredients) do
            if ing.type == "fluid" then
              if not here["f:" .. ing.name] and not reach.fluid_makeable(rctx, ing.name) then d.fluids[#d.fluids + 1] = "f:" .. ing.name end
            elseif not here[ing.name] and not reach.makeable(rctx, ing.name) then
              if index[ing.name] then d.children[#d.children + 1] = ing.name else raw = true end
            end
          end
          table.sort(d.children)
          table.sort(d.fluids)
          if raw or (#d.children == 0 and #d.fluids == 0) then d.kind = "import"; d.children = {}
          else
            d.kind = "expand"
            for _, c in ipairs(d.children) do queue[#queue + 1] = {item = c, depth = depth + 1} end
          end
        end
      end
    end
  end
  return decided
end

-- The imports (item names, "f:" fluids) `item` was decided to need, through its expanded ingredients.
local function leaves(decided, item, out, seen)
  out, seen = out or {}, seen or {}
  if seen[item] then return out end
  seen[item] = true
  local d = decided[item]
  if not d then return out end
  for _, f in ipairs(d.fluids) do out[f] = true end
  if d.kind == "import" then out[item] = true
  elseif d.kind == "expand" then
    for _, c in ipairs(d.children) do leaves(decided, c, out, seen) end
  end
  return out
end

-- Whether a machine is really of its kind here: an assembler or furnace needs a usable item-producing
-- recipe of its categories that works on this surface (burner-lamp's fixed "burning" recipe doesn't count).
local function real_machine(m, surface, memo)
  if not m.categories then return true end
  local ok = memo[m.entity]
  if ok ~= nil then return ok end
  ok = false
  for _, c in ipairs(m.categories) do
    for _, r in ipairs(protos().crafts[c] or NONE) do
      if reach.surface_ok(r, surface) then ok = true; break end
    end
    if ok then break end
  end
  memo[m.entity] = ok
  return ok
end

-- Machines makeable now by kind, at most KIND_MAX each.
local function machines(rctx, memo)
  local out = {}
  for _, k in ipairs(KINDS) do out[k] = {} end
  for _, m in ipairs(protos().machines) do
    local list = out[m.kind]
    if #list < KIND_MAX and plan.have_recipe_for(rctx.plan, m.item) and real_machine(m, rctx.surface, memo)
      and reach.surface_ok(prototypes.entity[m.entity], rctx.surface) and reach.makeable(rctx, m.item) then
      list[#list + 1] = m.item
    end
  end
  return out
end

-- Whether keep-busy's build order (written for vanilla) can run here, and if not, what's missing.
local VANILLA = {resources = {"iron-ore", "copper-ore", "coal", "stone"}, items = {"burner-mining-drill", "stone-furnace"}}
local function vanilla_fits(pctx, raw)
  local missing = {}
  for _, r in ipairs(VANILLA.resources) do if not raw[r] then missing[#missing + 1] = r .. " near the start" end end
  for _, item in ipairs(VANILLA.items) do
    if not prototypes.item[item] then missing[#missing + 1] = item .. " (no such item)"
    elseif not plan.have_recipe_for(pctx, item) then missing[#missing + 1] = item .. " (not craftable yet)" end
  end
  return #missing == 0, #missing > 0 and missing or nil
end

-- The profile of `surface` for `force`, around `center` (home, the engineer, or the force's spawn), worked
-- out afresh (`static`: the cached static part, when the caller has it). M.get caches it.
function M.profile(force, surface, center, static)
  center = util.pos(center)
  static = static or static_facts(surface)
  local rctx = reach.context(force, surface, center, {fluids = true})
  local raw = resources(surface, center)
  local near_fluids = fluids_near(surface, center)
  local kinds = nature(surface, center)

  local obtained, found, found_fluids = {}, {}, {}
  for name, s in pairs(raw) do
    found[name] = true
    for _, g in ipairs(s.gives) do if prototypes.item[g] then obtained[g] = true end end
  end
  for _, s in ipairs(kinds) do
    found[s.name] = true
    for _, g in ipairs(s.gives) do obtained[g] = true end
  end
  for _, f in ipairs(near_fluids) do found_fluids[f.fluid] = true end
  local here = native(surface, found, found_fluids)
  local triggers, in_labs, packs, next_recipes = frontier(force)
  local memo = {}
  local made = machines(rctx, memo)

  -- What's needed: the packs' ingredients, the ingredients of machines of a kind with nothing makeable yet
  -- (their enabled or next recipe), and the ready trigger technologies' items.
  local roots = {}
  for _, pack in ipairs(packs) do
    local r = recipe_here(rctx, pack)
    for _, i in ipairs(r and r.ingredients or NONE) do
      if i.type == "item" then roots[#roots + 1] = {item = i.name, depth = 1} end
    end
  end
  local function soon(r) return rctx.force.recipes[r.name].enabled or next_recipes[r.name] end
  for _, m in ipairs(protos().machines) do
    if #made[m.kind] == 0 and real_machine(m, surface, memo) and reach.surface_ok(prototypes.entity[m.entity], surface)
      and not reach.makeable(rctx, m.item) then
      local r = recipe_here(rctx, m.item, soon)
      for _, i in ipairs(r and r.ingredients or NONE) do
        if i.type == "item" then roots[#roots + 1] = {item = i.name, depth = 1} end
      end
    end
  end
  local mgs = surface.map_gen_settings
  local fluid_near = {}
  for _, f in ipairs(near_fluids) do fluid_near[f.fluid] = true end
  -- Each ready trigger: kept only if doable here (or blocked only by imports, said so).
  local checks = {}
  for _, t in ipairs(triggers) do
    local tr, item, entity = t.trigger, nil, nil
    if tr.type == "craft-item" then item = names_of(tr.item)[1]
    elseif tr.type == "build-entity" then
      entity = names_of(tr.entity)[1]
      local e = entity and prototypes.entity[entity]
      local place = e and e.items_to_place_this and e.items_to_place_this[1]
      item = place and (place.name or place)
    end
    if item and prototypes.item[item] then roots[#roots + 1] = {item = item, depth = 0} end
    checks[#checks + 1] = {t = t, item = item, entity = entity}
  end
  local decided = decide(rctx, roots, here)
  local imports = {}
  local by_doing = {}
  for _, c in ipairs(checks) do
    local tr = c.t.trigger
    local ok, needs = false, nil
    if tr.type == "mine-entity" then
      for _, e in ipairs(names_of(tr.entities or tr.entity)) do
        if prototypes.entity[e] and (reach.present(rctx, e) or placed(mgs, e)) then ok = true; break end
      end
    elseif tr.type == "craft-fluid" then
      local f = names_of(tr.fluid)[1]
      ok = f and (reach.fluid_makeable(rctx, f) or fluid_near[f]) or false
      if f and not ok and not here["f:" .. f] then needs = {["f:" .. f] = true} end
    elseif c.item then
      ok = (c.entity and reach.present(rctx, c.entity)) or (decided[c.item] and decided[c.item].kind == "made") or false
      if not ok and not here[c.item] then
        needs = leaves(decided, c.item)
        if not next(needs) then needs = nil end
      end
    end
    if ok or needs then
      local text = c.t.tech .. ": " .. plan.trigger_text(tr)
      if needs then
        local list = {}
        for _, k in ipairs(sorted_keys(needs)) do list[#list + 1] = plain(k); imports[k] = true end
        text = text .. " (needs import " .. table.concat(list, ", ") .. ")"
      end
      by_doing[#by_doing + 1] = text
    end
  end
  local materials = {}
  for _, root in ipairs(roots) do
    local seen = {}
    for k in pairs(leaves(decided, root.item, {}, seen)) do imports[k] = true end
  end
  for item, d in pairs(decided) do if d.kind == "made" then materials[item] = true end end
  for item in pairs(obtained) do if reach.makeable(rctx, item) then materials[item] = true end end

  local others = {}
  local planet = surface.planet and surface.planet.name
  for _, name in ipairs(sorted_keys(game.planets)) do
    if name ~= planet then
      local proto = game.planets[name].prototype
      others[#others + 1] = {name = name, proto = proto, mgs = get(proto, "map_gen_settings")}
    end
  end
  local import_list = {}
  for _, key in ipairs(sorted_keys(imports)) do
    if #import_list >= IMPORTS_MAX then break end
    local fluid = key:sub(1, 2) == "f:"
    import_list[#import_list + 1] = {item = plain(key), fluid = fluid or nil,
      from = fluid and fluid_origins(plain(key), others) or origins(key, others, rctx.plan.index)}
  end
  local pumpable = {}
  for _, f in ipairs(near_fluids) do
    if reach.fluid_makeable(rctx, f.fluid) then pumpable[#pumpable + 1] = f.fluid end
  end
  made.materials = cap(sorted_keys(materials), MATERIALS_MAX)
  local hand = {}
  local character = prototypes.entity.character
  local can_craft = character and character.crafting_categories or {}
  for name, r in pairs(force.recipes) do
    if r.enabled and not r.hidden and util.crafted_by(r, can_craft) then hand[#hand + 1] = name end
  end
  table.sort(hand)
  local fits, missing = vanilla_fits(rctx.plan, raw)
  local dynamic = {
    resources = next(raw) and raw or nil,
    fluids = near_fluids,
    nature = cap(kinds, NATURE_MAX),
    pumpable = pumpable,
    fuels = fuels(rctx),
    makeable = made,
    imports = import_list,
    research_by_doing = cap(by_doing, RESEARCH_MAX),
    research_in_labs = #in_labs,
    science_packs_needed = packs,
    hand_craftable = #hand,
    hand_craftable_examples = cap(hand, 25),
    vanilla_build_order = fits,
    vanilla_missing = missing,
  }
  return {surface = surface.name, planet = planet, center = center, static = static, dynamic = dynamic}
end

-- Joins `parts` with spaces, skipping any that would take the text past `max` (deterministic: the same
-- parts give the same text).
local function fit(parts, max)
  local out, len = {}, 0
  for _, p in ipairs(parts) do
    if p and p ~= "" then
      local add = #p + (#out > 0 and 1 or 0)
      if len + add <= max then out[#out + 1] = p; len = len + add end
    end
  end
  return table.concat(out, " ")
end

-- Static facts only (planet, ground, tile fluids, kinds of nature, spoils), all from map generation: the
-- same text while the planet and mods are. A standard start (iron, copper, coal and stone, and water) gets
-- one short line.
function M.brief(p)
  local s = p.static
  local res, gives = {}, {}
  for _, r in ipairs(s.resources) do
    res[r.name] = r
    for _, g in ipairs(r.gives) do gives[g] = true end
  end
  local fl = {}
  for _, f in ipairs(s.fluids) do fl[f.fluid] = true end
  local standard = fl.water
  for _, r in ipairs(VANILLA.resources) do if not res[r] then standard = false end end
  local name = p.planet or p.surface
  if standard then
    local names = {}
    for _, r in ipairs(s.resources) do names[#names + 1] = r.name end
    return fit({"Planet " .. name .. ": a standard start.", "Ground: " .. table.concat(names, ", ") .. ".", "Water."}, 150)
  end
  local ground = {}
  for _, x in ipairs(s.resources) do
    local how = {}
    if x.category ~= "basic-solid" then how[#how + 1] = x.category .. ", not by hand" end
    if x.needs_fluid then how[#how + 1] = "needs " .. x.needs_fluid end
    ground[#ground + 1] = x.name .. " -> " .. table.concat(x.gives, ", ") .. (#how > 0 and (" (" .. table.concat(how, "; ") .. ")") or "")
  end
  local fluid_text = {}
  for _, f in ipairs(s.fluids) do
    fluid_text[#fluid_text + 1] = f.fluid .. " (" .. table.concat(cap(f.tiles, 3), ", ") .. (#f.tiles > 3 and ", ..." or "") .. ")"
  end
  -- Kinds giving the same things are one entry ("tree-01 and 6 more -> wood"), in name order.
  local kinds, groups, order = {}, {}, {}
  for _, k in ipairs(s.nature) do
    local what = table.concat(cap(k.gives, 6), ", ") .. (#k.gives > 6 and ", ..." or "")
    if not groups[what] then groups[what] = {}; order[#order + 1] = what end
    table.insert(groups[what], k.name)
    for _, g in ipairs(k.gives) do gives[g] = true end
  end
  for _, what in ipairs(order) do
    local names = groups[what]
    kinds[#kinds + 1] = names[1] .. (#names > 1 and (" and " .. (#names - 1) .. " more") or "") .. " -> " .. what
  end
  local spoil = {}
  for _, x in ipairs(cap(s.spoils, 6)) do spoil[#spoil + 1] = x.item .. " -> " .. x.to .. " in " .. ticks_text(x.ticks) end
  local absent = {}
  for _, ore in ipairs({"iron-ore", "copper-ore", "coal"}) do if not gives[ore] then absent[#absent + 1] = ore end end
  return fit({
    "Planet " .. name .. ", not the standard start.",
    "Ground: " .. (#ground > 0 and table.concat(ground, "; ") or "no resource patches") .. ".",
    #fluid_text > 0 and ("Tile fluids: " .. table.concat(fluid_text, "; ") .. ".") or "No fluid tiles.",
    #kinds > 0 and ("Nature (by hand): " .. table.concat(kinds, "; ") .. ".") or "",
    #spoil > 0 and ("Spoils: " .. table.concat(spoil, "; ") .. ".") or "",
    -- An absence only for what nothing map generation places drops; never on a scripted planet.
    s.scripted and "Natural sources here are placed by script; see the status for what is near."
      or (#absent > 0 and ("No " .. table.concat(absent, ", ") .. " on this planet.") or ""),
  }, M.BRIEF_MAX)
end

-- Dynamic facts (imports first, so the cap never drops them; makeable now, research by doing, fuels).
function M.status(p)
  local d = p.dynamic
  local kinds = {}
  for _, k in ipairs(KINDS) do
    local list = d.makeable[k]
    if #list > 0 then kinds[#kinds + 1] = k .. " " .. table.concat(cap(list, 4), ", ") end
  end
  local imports = {}
  for _, x in ipairs(d.imports) do
    imports[#imports + 1] = x.item .. ": not here" .. (#x.from > 0 and (" (on " .. table.concat(x.from, ", ") .. ")") or "") ..
      ": ask your owner to bring some"
  end
  local fuel = {}
  for _, f in ipairs(cap(d.fuels, 5)) do fuel[#fuel + 1] = f.name .. " " .. f.mj .. " MJ" end
  return fit({
    #imports > 0 and ("Imports: " .. table.concat(imports, "; ") .. ".") or "",
    "Makeable now: " .. (#kinds > 0 and table.concat(kinds, "; ") or "no machines") .. ".",
    #d.research_by_doing > 0 and ("Research by doing: " .. table.concat(d.research_by_doing, "; ") .. ".") or "",
    "Fuels: " .. (#fuel > 0 and table.concat(fuel, ", ") or "none makeable") .. ".",
    #d.makeable.materials > 0 and ("Materials: " .. table.concat(d.makeable.materials, ", ") .. ".") or "",
    #d.pumpable > 0 and ("Pumpable: " .. table.concat(d.pumpable, ", ") .. ".") or "",
  }, M.STATUS_MAX)
end

-- For the chat window (`/ai world`).
function M.summary(p)
  return M.brief(p) .. "\n" .. M.status(p)
end

-- ---------------------------------------------------------------------------------------------------
-- Caches (B2b), all in storage and on game ticks, so every peer has the same:
-- - storage.world_static[surface index]: the static part. Cleared when the mods change and when the surface
--   is deleted or cleared; not kept while fewer than 49 chunks (7x7) around home are generated.
-- - storage.world_dynamic[force index][surface index][center tile]: {dynamic, status, till, stale}, kept
--   DYNAMIC_TICKS (5 game minutes), stale once research finishes or is reversed (control.lua) or the
--   engineer changes surface (poll). Recomputed only inside the `world` op and /ai world (RCON and commands
--   run in a tick on every peer). Goals and the autopilot never read these.
-- - storage.world_rev[force index][surface index]: bumped when a stale mark is set and when a recomputed
--   status differs from the one before; poll returns it as `world_rev` for the engineer's force and surface.
local DYNAMIC_TICKS = 18000

local function tile_key(center) return math.floor(center.x) .. "," .. math.floor(center.y) end

local function bump(force_index, surface_index)
  storage.world_rev = storage.world_rev or {}
  local by_force = storage.world_rev[force_index] or {}
  storage.world_rev[force_index] = by_force
  by_force[surface_index] = (by_force[surface_index] or 0) + 1
end

-- The revision of `force`'s dynamic facts on `surface` (0 before anything changed).
function M.rev(force, surface)
  local by_force = storage.world_rev and storage.world_rev[force.index]
  return by_force and by_force[surface.index] or 0
end

-- Marks `force`'s cached dynamic facts stale (on `surface`, or every surface) and bumps their revision.
function M.stale(force, surface)
  local by_force = storage.world_dynamic and storage.world_dynamic[force.index] or {}
  if surface then
    for _, c in pairs(by_force[surface.index] or {}) do c.stale = true end
    bump(force.index, surface.index)
  else
    for _, by_center in pairs(by_force) do
      for _, c in pairs(by_center) do c.stale = true end
    end
    -- (Every surface, asked about yet or not: few, and the app compares the number only.)
    for _, s in pairs(game.surfaces) do bump(force.index, s.index) end
  end
end

-- Forgets a deleted or cleared surface's cached facts (every force), and bumps their revisions.
function M.forget_surface(surface_index)
  if storage.world_static then storage.world_static[surface_index] = nil end
  for fi, by_force in pairs(storage.world_dynamic or {}) do
    if by_force[surface_index] then by_force[surface_index] = nil; bump(fi, surface_index) end
  end
end

-- After the mods changed: nothing cached is trusted, and every revision moves on.
function M.reset()
  storage.world_static = {}
  storage.world_dynamic = {}
  storage.world_rev = storage.world_rev or {}
  for fi, by_force in pairs(storage.world_rev) do
    for si in pairs(by_force) do bump(fi, si) end
  end
end

-- Whether the 7x7 chunks around `center` are generated (the static part is cached only then).
local function chunks_ready(surface, center)
  local cx, cy = math.floor(center.x / 32), math.floor(center.y / 32)
  for dx = -3, 3 do
    for dy = -3, 3 do
      if not surface.is_chunk_generated({cx + dx, cy + dy}) then return false end
    end
  end
  return true
end

-- The static part for `surface`, from the cache when there.
function M.static(surface, center)
  storage.world_static = storage.world_static or {}
  local s = storage.world_static[surface.index]
  if s then return s end
  s = static_facts(surface)
  if chunks_ready(surface, center) then storage.world_static[surface.index] = s end
  return s
end

-- The profile with its status text, from the caches when they're fresh: what the world op answers.
function M.get(force, surface, center)
  center = util.pos(center)
  local static = M.static(surface, center)
  storage.world_dynamic = storage.world_dynamic or {}
  local by_force = storage.world_dynamic[force.index] or {}
  storage.world_dynamic[force.index] = by_force
  local by_center = by_force[surface.index] or {}
  by_force[surface.index] = by_center
  local key = tile_key(center)
  local c = by_center[key]
  if c and not c.stale and game.tick < c.till then
    return {surface = surface.name, planet = surface.planet and surface.planet.name or nil, center = center,
      static = static, dynamic = c.dynamic}, c.status
  end
  local p = M.profile(force, surface, center, static)
  local status = M.status(p)
  if c and c.status ~= status and not c.stale then bump(force.index, surface.index) end
  for k, old in pairs(by_center) do
    if game.tick >= old.till then by_center[k] = nil end
  end
  by_center[key] = {dynamic = p.dynamic, status = status, till = game.tick + DYNAMIC_TICKS}
  return p, status
end

return M
