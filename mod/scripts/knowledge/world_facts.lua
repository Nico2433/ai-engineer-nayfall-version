-- World facts: the prototype indexes, the static facts of a surface (what its map generation places), the resources, tile fluids,
-- nature and fuels around a center, and the research frontier. Everything the profile, the texts and the caches are made from.
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local core_names = require("scripts.core.names")
local core_proto = require("scripts.core.proto")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local imports = require("scripts.knowledge.imports")
local site = require("scripts.production.site")
local F = {}
local NATURE_MAX, IMPORTS_MAX, MATERIALS_MAX, RESEARCH_MAX, FUELS_MAX, KIND_MAX, PLANTING_MAX = 8, 5, 12, 5, 8, 8, 3
local START_MAX = 2
local PLANTING_CHARS = 340 -- the planting clause's cap in the status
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

local sorted_keys = sorted.keys

local function cap(list, n)
  local out = {}
  for i = 1, math.min(#list, n) do out[i] = list[i] end
  return out
end

local function plain(key) return key:sub(1, 2) == "f:" and key:sub(3) or key end

local names_of = core_names.names_of

-- Prototype-only lookups, built once per load in sorted order (the stated exception to "no state outside
-- storage", like reach.lua's): machine items by kind, fluid tiles by fluid, natural entities
-- with map generation, and per crafting category the usable recipes making an item.
local P
local B -- the build in progress: {P, stage, names, at}
-- The build's stages, each over a sorted name list: `list` makes it, `each(P, name)` handles one name.
local STAGES = {
  {list = function() return sorted_keys(prototypes.item) end, each = function(out, name)
    local it = prototypes.item[name]
    local e = it.place_result
    if not it.hidden then
      if e and KIND_OF[e.type] then
        out.machines[#out.machines + 1] = {item = name, entity = e.name, kind = KIND_OF[e.type],
          categories = (e.type == "assembling-machine" or e.type == "furnace") and sorted_keys(e.crafting_categories or NONE) or nil}
      end
    end
  end},
  -- For the source summary: made[item] (a usable recipe that isn't recycling makes it), recycles[item] (a
  -- visible recycling recipe takes it), plants (plant entities grown from a seed item), linked[location] (the
  -- technologies unlocking a space location) and mined_by[entity] (technologies a mine trigger of which names it).
  {list = function() return sorted_keys(prototypes.recipe) end, each = function(out, name)
    local r = prototypes.recipe[name]
    local recycling = util.crafted_by(r, RECYCLING) ~= nil
    if recycling and not r.hidden then
      -- (Only one turning it into something else: a recipe recycling an item into itself gives nothing new.)
      for _, i in ipairs(r.ingredients) do
        for _, p in ipairs(r.products) do
          if p.name ~= i.name then out.recycles[i.name] = true; break end
        end
      end
    end
    if plan.usable(r) then
      local item = false
      for _, p in ipairs(r.products) do
        if p.type == "item" then
          item = true
          if not recycling then out.made[p.name] = true end
        end
      end
      if item then
        for _, c in ipairs(util.categories(r)) do
          local list = out.crafts[c] or {}
          list[#list + 1] = r
          out.crafts[c] = list
        end
      end
    end
  end},
  {list = function() return sorted_keys(prototypes.item) end, each = function(out, name)
    local plant = prototypes.item[name].plant_result
    if plant then out.plants[plant.name] = true end
  end},
  {list = function() return sorted_keys(prototypes.technology) end, each = function(out, name)
    local t = prototypes.technology[name]
    for _, e in ipairs(t.effects or NONE) do
      if e.type == "unlock-space-location" and e.space_location then
        local list = out.linked[e.space_location] or {}
        list[#list + 1] = name
        out.linked[e.space_location] = list
      end
    end
    local tr = t.research_trigger
    if tr and tr.type == "mine-entity" then
      for _, e in ipairs(tr.entities or (tr.entity and {tr.entity}) or NONE) do
        local entity = type(e) == "table" and e.name or e
        local list = out.mined_by[entity] or {}
        list[#list + 1] = name
        out.mined_by[entity] = list
      end
    end
  end},
}
-- One slice of the build (`budget` names; all when nil): whether it's complete. Each stage reads prototypes only.
local function protos_step(budget)
  if P then return true end
  if not imports.protos_step(budget) then return false end
  if not B then
    B = {P = {machines = {}, fluid_tiles = core_proto.fluid_tiles(), natural = imports.protos().natural, crafts = {},
      made = {}, recycles = {}, plants = {}, linked = {}, mined_by = {}}, stage = 1}
  end
  local left = budget
  while B.stage <= #STAGES do
    local stage = STAGES[B.stage]
    B.names = B.names or stage.list()
    B.at = B.at or 1
    local last = left and math.min(#B.names, B.at + left - 1) or #B.names
    local n = last - B.at + 1
    while B.at <= last do
      stage.each(B.P, B.names[B.at])
      B.at = B.at + 1
    end
    if B.at <= #B.names then return false end
    B.stage, B.names, B.at = B.stage + 1, nil, nil
    if left then left = left - n; if left <= 0 and B.stage <= #STAGES then return false end end
  end
  P, B = B.P, nil
  return true
end
local function protos()
  while not protos_step() do end
  return P
end

local placed = imports.placed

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
        -- (`ore`: it gives one item and nothing else, the shape an ore-only chest takes.)
        local one_item = #e.gives == 1 and not tostring(e.gives[1]):find("^f:")
        res[#res + 1] = {name = e.name, gives = gives, category = e.category, needs_fluid = e.needs_fluid, ore = one_item}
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
  -- Plants grown from a seed that belong to this surface: its map generation places them, a tile its map
  -- generation places is one they may be planted on (and the surface's conditions suit them: Lignumis's
  -- planted trees aren't its wild ones), or a mine trigger names them in a technology needing the one that
  -- unlocks this planet (Obsidiax's starter rock plants, placed by its script). Prototypes only.
  local planet = surface.planet and surface.planet.name
  local link = {}
  for _, t in ipairs(planet and protos().linked[planet] or NONE) do link[t] = true end
  local planted = {}
  for _, name in ipairs(sorted_keys(protos().plants)) do
    local proto = prototypes.entity[name]
    local ok = placed(mgs, name)
    if not ok and tiles and reach.surface_ok(proto, surface) then
      local spec = get(proto, "autoplace_specification")
      for _, r in ipairs(spec and spec.tile_restriction or NONE) do
        if r.first and tiles[r.first] then ok = true; break end
      end
    end
    for _, tech in ipairs(not ok and protos().mined_by[name] or NONE) do
      for pre in pairs(prototypes.technology[tech].prerequisites) do
        if link[pre] then ok = true end
      end
    end
    local props = ok and proto.mineable_properties
    if props and props.minable then
      local gives = {}
      for _, p in ipairs(props.products or NONE) do
        if p.type == "item" then gives[#gives + 1] = p.name end
      end
      table.sort(gives)
      planted[#planted + 1] = {name = name, gives = gives}
    end
  end
  -- `scripted`: map generation places no resource or natural entity at all (Obsidiax: its rock plants come
  -- from a script).
  -- `freezing`: where the planet requires heating, the buildings that freeze away from heat (heating_energy).
  -- Only the planet's own are named (built from recipes of technologies after the one unlocking it: Obsidiax's
  -- foundry and turbine, not vanilla's assemblers), by name; `cold` says whether anything freezes here.
  local freezing = site.freezing(surface, function(e) return reach.surface_ok(e, surface) end)
  local cold = #freezing > 0
  if #freezing > 0 then
    local memo, own = {}, {}
    local function after(t)
      if memo[t.name] == nil then
        memo[t.name] = link[t.name] or false
        if not memo[t.name] then
          for _, pre in pairs(t.prerequisites) do
            if after(pre) then memo[t.name] = true; break end
          end
        end
      end
      return memo[t.name]
    end
    for _, name in ipairs(next(link) and sorted_keys(prototypes.technology) or NONE) do
      local t = prototypes.technology[name]
      if not link[name] and after(t) then
        for _, fx in ipairs(t.effects or NONE) do
          local r = fx.type == "unlock-recipe" and prototypes.recipe[fx.recipe]
          for _, p in ipairs(r and r.products or NONE) do
            local it = p.type == "item" and prototypes.item[p.name]
            if it and it.place_result then own[it.place_result.name] = true end
          end
        end
      end
    end
    local first = {}
    for _, n in ipairs(freezing) do
      if own[n] then first[#first + 1] = n end
    end
    freezing = first
  end
  -- `start`: the research by mining that arrival alone makes ready (every prerequisite unlocks this planet:
  -- obsidiax-welcome, Fulgora's recycling). A small model built and fuelled machines instead.
  local start = {}
  for _, name in ipairs(next(link) and sorted_keys(prototypes.technology) or NONE) do
    local t = prototypes.technology[name]
    local tr = t.research_trigger
    if #start < START_MAX and tr and tr.type == "mine-entity" and not t.hidden and next(t.prerequisites) then
      local direct = true
      for pre in pairs(t.prerequisites) do if not link[pre] then direct = false end end
      if direct then
        local names, grown = names_of(tr.entities or tr.entity), false
        for _, n in ipairs(names) do
          if prototypes.entity[n] and prototypes.entity[n].type == "plant" then grown = true end
        end
        if #names > 0 then start[#start + 1] = {tech = name, mine = names, plant = grown or nil} end
      end
    end
  end
  -- `patches`: an ore patch a drill can mine without a fluid is placed here (what mine_patch needs: the app offers the
  -- tool only where it is).
  local patches = false
  for _, r in ipairs(res) do
    if not r.needs_fluid and r.ore and #reach.drills(r.category) > 0 then patches = true end
  end
  return {resources = res, nature = nature, fluids = fluids, spoils = spoils(items), planted = planted, scripted = not any,
    cold = cold or nil, freezing = #freezing > 0 and freezing or nil, patches = patches,
    start = #start > 0 and start or nil,
    -- Ids of the tools that can't do anything here (the app doesn't offer them to a local model); missing: unknown.
    unavailable_tools = (not patches) and {"mine_patch"} or nil}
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


-- Whether keep-busy's build order (written for vanilla) can run here: what it needs.
local VANILLA = {resources = {"iron-ore", "copper-ore", "coal", "stone"}, items = {"burner-mining-drill", "stone-furnace"}}

F.NATURE_MAX = NATURE_MAX
F.IMPORTS_MAX = IMPORTS_MAX
F.MATERIALS_MAX = MATERIALS_MAX
F.RESEARCH_MAX = RESEARCH_MAX
F.FUELS_MAX = FUELS_MAX
F.KIND_MAX = KIND_MAX
F.PLANTING_MAX = PLANTING_MAX
F.START_MAX = START_MAX
F.PLANTING_CHARS = PLANTING_CHARS
F.SCAN_LIMIT = SCAN_LIMIT
F.WALK_DEPTH = WALK_DEPTH
F.NONE = NONE
F.KINDS = KINDS
F.VANILLA = VANILLA
F.get = get
F.sorted_keys = sorted_keys
F.cap = cap
F.plain = plain
F.names_of = names_of
F.protos = protos
F.protos_step = protos_step
F.placed = placed
F.ticks_text = ticks_text
F.spoils = spoils
F.static_facts = static_facts
F.resources = resources
F.fluids_near = fluids_near
F.nature = nature
F.fuels = fuels
F.frontier = frontier

return F
