-- What the engineer's world offers, read from the loaded game (any mods) rather than assumed from vanilla,
-- per surface and around home. Worked out on request (`/ai world`, the `world` op): it walks recipes,
-- technologies and the map, so it isn't for hot paths, and goals and the autopilot never read it (they ask
-- reach.lua themselves), except keep-busy's selector off Nauvis (milestones.lua), which reads the research
-- frontier as data (`frontier_facts`) and caches what it chooses.
--
-- The profile is split in two (docs/plans/planet-profile.md, B2):
-- - static: facts of the planet, from what the surface's map generation places (never from what's near
--   home, never counts): resources, nature, the fluids of its tiles, what its items spoil into. The same
--   whatever is researched, mined or where home is. `brief` (in the system prompt) is made from these only.
-- - dynamic: facts that change as the force researches and mines, around home: patches, tile fluids and
--   nature near home with counts, what's makeable now (machines, materials, fuels, which fluids a pump
--   gives), imports, research by doing. `status` is made from these.
-- Every list is sorted and capped by count (no time cut-offs), so the same game gives the same text.
local util = require("scripts.core.util")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local imports = require("scripts.knowledge.imports")
local site = require("scripts.production.site")
local M = {}

M.BRIEF_MAX = 900
M.STATUS_MAX = 600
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

local function names_of(x)
  if type(x) == "string" then return {x} end
  if type(x) ~= "table" then return {} end
  if x.name then return {x.name} end
  local out = {}
  for _, v in ipairs(x) do out[#out + 1] = type(v) == "table" and (v.name or v[1]) or v end
  return out
end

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
  P.natural = imports.protos().natural
  -- For the source summary: made[item] (a usable recipe that isn't recycling makes it), recycles[item] (a
  -- visible recycling recipe takes it), plants (plant entities grown from a seed item), linked[location] (the
  -- technologies unlocking a space location) and mined_by[entity] (technologies a mine trigger of which names it).
  P.made, P.recycles, P.plants, P.linked, P.mined_by = {}, {}, {}, {}, {}
  for _, name in ipairs(sorted_keys(prototypes.recipe)) do
    local r = prototypes.recipe[name]
    local recycling = util.crafted_by(r, RECYCLING) ~= nil
    if recycling and not r.hidden then
      -- (Only one turning it into something else: a recipe recycling an item into itself gives nothing new.)
      for _, i in ipairs(r.ingredients) do
        for _, p in ipairs(r.products) do
          if p.name ~= i.name then P.recycles[i.name] = true; break end
        end
      end
    end
    if plan.usable(r) then
      local item = false
      for _, p in ipairs(r.products) do
        if p.type == "item" then
          item = true
          if not recycling then P.made[p.name] = true end
        end
      end
      if item then
        for _, c in ipairs(util.categories(r)) do
          local list = P.crafts[c] or {}
          list[#list + 1] = r
          P.crafts[c] = list
        end
      end
    end
  end
  for _, name in ipairs(sorted_keys(prototypes.item)) do
    local plant = prototypes.item[name].plant_result
    if plant then P.plants[plant.name] = true end
  end
  for _, name in ipairs(sorted_keys(prototypes.technology)) do
    local t = prototypes.technology[name]
    for _, e in ipairs(t.effects or NONE) do
      if e.type == "unlock-space-location" and e.space_location then
        local list = P.linked[e.space_location] or {}
        list[#list + 1] = name
        P.linked[e.space_location] = list
      end
    end
    local tr = t.research_trigger
    if tr and tr.type == "mine-entity" then
      for _, e in ipairs(tr.entities or (tr.entity and {tr.entity}) or NONE) do
        local entity = type(e) == "table" and e.name or e
        local list = P.mined_by[entity] or {}
        list[#list + 1] = name
        P.mined_by[entity] = list
      end
    end
  end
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

local native, origins, fluid_origins = imports.native, imports.origins, imports.fluid_origins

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

-- The frontier reader (shared by the status text and keep-busy's selector, milestones.lua): each ready
-- trigger technology with the item or entity it names, the item added to `roots` (depth 0) so `decide`
-- looks into it.
local function trigger_checks(triggers, roots)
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
  return checks
end

-- The trigger checks as data, in the same order: {tech, trigger, type, target (the entity mined or built,
-- the item crafted, the fluid made), item, ok (doable here now), needs (the sorted imports it waits for,
-- "f:" fluids, or nil)}.
local function trigger_facts(rctx, checks, decided, here, fluid_near)
  local mgs = rctx.surface.map_gen_settings
  local out = {}
  for _, c in ipairs(checks) do
    local tr = c.t.trigger
    local ok, needs, target = false, nil, c.entity or c.item
    if tr.type == "mine-entity" then
      for _, e in ipairs(names_of(tr.entities or tr.entity)) do
        target = target or e
        if prototypes.entity[e] and (reach.present(rctx, e) or placed(mgs, e)) then ok, target = true, e; break end
      end
    elseif tr.type == "craft-fluid" then
      local f = names_of(tr.fluid)[1]
      target = f
      ok = f and (reach.fluid_makeable(rctx, f) or fluid_near[f]) or false
      if f and not ok and not here["f:" .. f] then needs = {["f:" .. f] = true} end
    elseif c.item then
      ok = (c.entity and reach.present(rctx, c.entity)) or (decided[c.item] and decided[c.item].kind == "made") or false
      if not ok and not here[c.item] then
        needs = leaves(decided, c.item)
        if not next(needs) then needs = nil end
      end
    end
    out[#out + 1] = {tech = c.t.tech, trigger = tr, type = tr.type, target = target, item = c.item, ok = ok,
      needs = needs and sorted_keys(needs) or nil}
  end
  return out
end

-- What the surface can give at all (imports.native from what's found near home) and the fluids of tiles near home.
local function native_here(surface, raw, kinds, near_fluids)
  local found, found_fluids = {}, {}
  for name in pairs(raw) do found[name] = true end
  for _, s in ipairs(kinds) do found[s.name] = true end
  for _, f in ipairs(near_fluids) do found_fluids[f.fluid] = true end
  return native(surface, function(name) return found[name] end, found_fluids), found_fluids
end

-- Whether a technology unlocks a space location (getting there is travel, which keep-busy never does).
local function travel(proto)
  for _, e in ipairs(proto.effects or NONE) do
    if e.type == "unlock-space-location" then return true end
  end
  return false
end

-- Progress tiers of the force's technologies, for keep-busy's choice (milestones.lua). Tier 2: an enabled,
-- unresearched technology that unlocks a recipe making a lab input or a lab not makeable here now, or a
-- building of a machine kind (world's KINDS) none of which is makeable here now, or whose research makes a
-- research-trigger technology ready (its last missing prerequisite). Tier 1: a prerequisite (transitively,
-- by a bounded walk: TIER_DEPTH levels, TIER_NODES technologies per tier-2 one) of an unresearched tier-2
-- technology. The rest (military, modifiers here) tier 0. `to_goal[tech]`: the least cost (units × time ×
-- packs; triggers 0) of a tier-2 technology it leads to with every unresearched technology on the way.
local TIER_DEPTH, TIER_NODES = 8, 80
local function progress_tiers(force, rctx)
  local memo = {}
  local made = machines(rctx, memo)
  local kind_of, lab_items, pack_items = {}, {}, {}
  for _, m in ipairs(protos().machines) do
    kind_of[m.item] = m.kind
    if m.kind == "labs" then lab_items[m.item] = true end
  end
  for _, e in pairs(prototypes.get_entity_filtered{{filter = "type", type = "lab"}}) do
    for _, input in ipairs(e.lab_inputs or NONE) do pack_items[input] = true end
  end
  local techs = force.technologies
  local names = sorted_keys(techs)
  local function open(t) return t.enabled and not t.researched and not t.prototype.hidden and not travel(t.prototype) end
  local function cost(t)
    if t.prototype.research_trigger then return 0 end
    return t.research_unit_count * t.research_unit_energy / 60 * #t.research_unit_ingredients
  end
  local tier, to_goal, top = {}, {}, {}
  for _, name in ipairs(names) do
    local t = techs[name]
    if open(t) then
      for _, effect in ipairs(t.prototype.effects or NONE) do
        local r = effect.type == "unlock-recipe" and prototypes.recipe[effect.recipe]
        for _, p in ipairs(r and r.products or NONE) do
          if p.type == "item" and not top[name] then
            local k = kind_of[p.name]
            if ((pack_items[p.name] or lab_items[p.name]) and not reach.makeable(rctx, p.name)) or (k and #made[k] == 0) then top[name] = true end
          end
        end
      end
      -- (A trigger technology waiting on this one alone.)
      if t.prototype.research_trigger then
        local missing
        for pre_name, pre in pairs(t.prerequisites) do
          if not pre.researched then missing = missing == nil and pre_name or false end
        end
        if missing then top[missing] = true end
      end
    end
  end
  for _, name in ipairs(names) do
    local t = techs[name]
    if top[name] and open(t) then
      tier[name] = 2
      -- Its unresearched prerequisites, breadth first, bounded; the path's cost is all of them and it.
      local seen, queue, list, total = {[name] = true}, {{t, 0}}, {}, cost(t)
      local i = 1
      while queue[i] and #list < TIER_NODES do
        local x, depth = queue[i][1], queue[i][2]
        i = i + 1
        if depth < TIER_DEPTH then
          local pres = sorted_keys(x.prerequisites)
          for _, pn in ipairs(pres) do
            local pre = techs[pn]
            if not seen[pn] and pre and not pre.researched then
              seen[pn] = true
              list[#list + 1] = pn
              total = total + cost(pre)
              queue[#queue + 1] = {pre, depth + 1}
            end
          end
        end
      end
      if not to_goal[name] or total < to_goal[name] then to_goal[name] = total end
      for _, pn in ipairs(list) do
        tier[pn] = math.max(tier[pn] or 0, 1)
        if not to_goal[pn] or total < to_goal[pn] then to_goal[pn] = total end
      end
    end
  end
  return tier, to_goal
end

-- The research frontier as data for keep-busy's selector (milestones.lua), read like the status's research
-- by doing: `triggers` (trigger_facts, each also `hidden`, `travel`, `tier` and `to_goal` (progress_tiers)
-- and, for a plant to mine with none grown near home, `ready_at`, the tick
-- the first is) and `labs`, the technologies a lab can start now: {tech, packs (sorted), units, time
-- (seconds a unit), hidden, travel, tier, to_goal, needs (sorted imports any pack waits for, or nil)}. Scans the map
-- around `center` (resources, tile fluids, nature): milestones.lua caches what it chooses from it.
function M.frontier_facts(force, surface, center)
  center = util.pos(center)
  local rctx = reach.context(force, surface, center, {fluids = true})
  local here, fluid_near = native_here(surface, resources(surface, center), nature(surface, center), fluids_near(surface, center))
  local triggers, in_labs = frontier(force)
  local roots = {}
  local checks = trigger_checks(triggers, roots)
  -- Packs are looked into as the status's imports are (profile): their recipe here, its item ingredients
  -- as roots at depth 1; a pack with no recipe here that the surface can't give is an import itself.
  local labs, pack_recipe = {}, {}
  for _, name in ipairs(in_labs) do
    local tech = force.technologies[name]
    local packs = {}
    for _, i in ipairs(tech.research_unit_ingredients) do
      packs[#packs + 1] = i.name
      if pack_recipe[i.name] == nil then
        pack_recipe[i.name] = recipe_here(rctx, i.name) or false
        for _, ing in ipairs(pack_recipe[i.name] and pack_recipe[i.name].ingredients or NONE) do
          if ing.type == "item" then roots[#roots + 1] = {item = ing.name, depth = 1} end
        end
      end
    end
    table.sort(packs)
    labs[#labs + 1] = {tech = name, packs = packs, units = tech.research_unit_count, time = tech.research_unit_energy / 60,
      hidden = tech.prototype.hidden or nil, travel = travel(tech.prototype) or nil}
  end
  local decided = decide(rctx, roots, here)
  for _, l in ipairs(labs) do
    local needs = {}
    for _, pack in ipairs(l.packs) do
      local r = pack_recipe[pack]
      if not r then
        if not here[pack] and not reach.makeable(rctx, pack) then needs[pack] = true end
      else
        for _, ing in ipairs(r.ingredients) do
          if ing.type == "fluid" then
            if not here["f:" .. ing.name] and not reach.fluid_makeable(rctx, ing.name) then needs["f:" .. ing.name] = true end
          else
            leaves(decided, ing.name, needs)
          end
        end
      end
    end
    if next(needs) then l.needs = sorted_keys(needs) end
  end
  local tier, to_goal = progress_tiers(force, rctx)
  for _, l in ipairs(labs) do l.tier, l.to_goal = tier[l.tech] or 0, to_goal[l.tech] end
  -- What only a recycler gives (no builder for one yet): said as that step, not as an import or nothing.
  for _, l in ipairs(labs) do
    local first, all = nil, true
    for _, pack in ipairs(l.packs) do
      if not reach.makeable(rctx, pack) then
        local s = reach.recycle_for(rctx, pack)
        if s then first = first or s else all = false end
      end
    end
    if all and first then l.recycle, l.needs = first, nil end
  end
  local facts = trigger_facts(rctx, checks, decided, here, fluid_near)
  for _, f in ipairs(facts) do
    if not f.ok and f.type == "craft-item" and f.item then
      f.recycle = reach.recycle_for(rctx, f.item)
      if f.recycle then f.needs = nil end
    end
    local proto = force.technologies[f.tech].prototype
    f.hidden, f.travel, f.trigger = proto.hidden or nil, travel(proto) or nil, nil
    f.tier, f.to_goal = tier[f.tech] or 0, to_goal[f.tech]
    -- (Plants mined while growing give nothing: wait for the first to grow when none has.)
    local proto_e = f.type == "mine-entity" and f.ok and prototypes.entity[f.target]
    if proto_e and proto_e.type == "plant" then
      local grown = false
      for _, e in ipairs(surface.find_entities_filtered{name = f.target, position = center, radius = sources.REACH}) do
        if (e.tick_grown or 0) <= game.tick then grown = true; break end
      end
      local soon = not grown and sources.grown_in(surface, {f.target}, center)
      if soon then f.ready_at = game.tick + soon end
    end
  end
  return {triggers = facts, labs = labs}
end

-- The profile of `surface` for `force`, around `center` (home, the engineer, or the force's spawn), worked
-- out afresh (`static`: the cached static part, when the caller has it; `engineer`: whose (the id) inventory
-- counts as held seeds and towers, nil for none). M.get caches it.
function M.profile(force, surface, center, static, engineer)
  center = util.pos(center)
  static = static or static_facts(surface)
  local rctx = reach.context(force, surface, center, {fluids = true})
  local raw = resources(surface, center)
  local near_fluids = fluids_near(surface, center)
  local kinds = nature(surface, center)

  local obtained = {}
  for _, s in pairs(raw) do
    for _, g in ipairs(s.gives) do if prototypes.item[g] then obtained[g] = true end end
  end
  for _, s in ipairs(kinds) do
    for _, g in ipairs(s.gives) do obtained[g] = true end
  end
  local here = native_here(surface, raw, kinds, near_fluids)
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
  local fluid_near = {}
  for _, f in ipairs(near_fluids) do fluid_near[f.fluid] = true end
  -- Each ready trigger: kept only if doable here (or blocked only by imports, said so).
  local checks = trigger_checks(triggers, roots)
  local decided = decide(rctx, roots, here)
  local needed = {}
  local by_doing = {}
  for _, c in ipairs(trigger_facts(rctx, checks, decided, here, fluid_near)) do
    if c.ok or c.needs then
      local text = c.tech .. ": " .. plan.trigger_text(c.trigger)
      if c.needs then
        local list = {}
        for _, k in ipairs(c.needs) do list[#list + 1] = plain(k); needed[k] = true end
        text = text .. " (needs import " .. table.concat(list, ", ") .. ")"
      end
      by_doing[#by_doing + 1] = text
    end
  end
  local materials = {}
  for _, root in ipairs(roots) do
    local seen = {}
    for k in pairs(leaves(decided, root.item, {}, seen)) do needed[k] = true end
  end
  for item, d in pairs(decided) do if d.kind == "made" then materials[item] = true end end
  for item in pairs(obtained) do if reach.makeable(rctx, item) then materials[item] = true end end

  local others = imports.others(surface)
  local planet = surface.planet and surface.planet.name
  local import_list = {}
  for _, key in ipairs(sorted_keys(needed)) do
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
  -- Planting (step E): for each plant static facts tie to this surface, seed -> plant -> products and whether
  -- it grows near home, the seed is at hand and a tower that takes it is usable now. Supplies: what the
  -- force's engineers here carry and starter chests near home (neutral containers within 64 tiles) hold.
  local planting = {}
  if #(static.planted or NONE) > 0 then
    local supplies = {held = {}, chest = {}}
    for _, c in ipairs(surface.find_entities_filtered{position = center, radius = 64, type = "container", force = "neutral"}) do
      local inv = c.get_inventory(defines.inventory.chest)
      for _, s in ipairs(inv and inv.get_contents() or NONE) do supplies.chest[s.name] = true end
    end
    -- (Held: only the asking engineer's, owner isolation; no engineer, nothing held.)
    local rec = engineer and storage.engineers and storage.engineers[engineer]
    local e = rec and rec.entity
    if e and e.valid and e.force == force and e.surface == surface then
      local inv = e.get_main_inventory()
      for _, s in ipairs(inv and inv.get_contents() or NONE) do supplies.held[s.name] = true end
    end
    for _, p in ipairs(static.planted) do
      if #planting >= PLANTING_MAX then break end
      planting[#planting + 1] = reach.planting(rctx, p.name, supplies, #made.power > 0)
    end
  end
  local dynamic = {
    planting = #planting > 0 and planting or nil,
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

-- "a", "a and b", "a, b and c".
local function and_list(names)
  if #names <= 1 then return names[1] or "" end
  return table.concat(names, ", ", 1, #names - 1) .. " and " .. names[#names]
end

-- What a group of entities is called: the word all their names share ("iron-stromatolite" and
-- "copper-stromatolite": stromatolites), else their names.
local function group_noun(names)
  local first = {}
  for w in names[1]:gmatch("[^-]+") do first[#first + 1] = w end
  for i = #first, 1, -1 do
    local w, all = first[i], true
    for _, n in ipairs(names) do
      local found = false
      for x in n:gmatch("[^-]+") do if x == w then found = true; break end end
      if not found then all = false; break end
    end
    if all and #w > 2 then return w .. "s" end
  end
  return and_list(cap(names, 3)) .. (#names > 3 and (" and " .. (#names - 3) .. " more") or "")
end

-- How patches are listed: ores (items named "-ore") first, by their resource's autoplace control order
-- (its own control, else the one named after it: vanilla iron, then copper), then the rest by name.
local function control_order(name, gives)
  local ore = false
  for _, g in ipairs(gives) do if g:match("%-ore$") then ore = true end end
  if not ore then return "~" end
  local spec = get(prototypes.entity[name], "autoplace_specification")
  local c = prototypes.autoplace_control[spec and spec.control or name]
  return c and c.order or "}"
end

local function yielded_by_resource(item)
  for _, s in ipairs(sources.of(item)) do if s.resource then return true end end
  return false
end

-- One sentence on how this planet's start works, from the static facts and prototypes only (never what's
-- near home, researched or carried): patches the character mines by hand, plants grown from seed that belong
-- to the surface (static_facts' `planted`: rock plants, trees for wood, crops whose yields all spoil, fruit when they're also eaten), wild nature
-- dropping ores no patch here gives (an item named "-ore" that some resource yields), and recycling of a
-- patch's item with ruins to salvage (nature dropping manufactured items). A standard start (the vanilla
-- build order's four ores and water) says so; a world matching no pattern lists its sources.
-- A static resource the character mines by hand (its categories, no fluid): a patch the summary lists.
local function hand_patch(r)
  local character = prototypes.entity.character
  local hand = character and character.resource_categories or {["basic-solid"] = true}
  return not r.needs_fluid and hand[r.category] == true
end

local function source_summary(s)
  local any_res, ordered = {}, {}
  for _, r in ipairs(s.resources) do
    for _, g in ipairs(r.gives) do any_res[g] = true end
    if hand_patch(r) then ordered[#ordered + 1] = {r = r, order = control_order(r.name, r.gives)} end
  end
  table.sort(ordered, function(a, b) if a.order ~= b.order then return a.order < b.order end return a.r.name < b.r.name end)
  local patch, in_patch = {}, {}
  for _, o in ipairs(ordered) do
    for _, g in ipairs(o.r.gives) do
      if prototypes.item[g] and not in_patch[g] then in_patch[g] = true; patch[#patch + 1] = g end
    end
  end
  local fl, res = {}, {}
  for _, f in ipairs(s.fluids) do fl[f.fluid] = true end
  for _, r in ipairs(s.resources) do res[r.name] = true end
  local standard = fl.water
  for _, r in ipairs(VANILLA.resources) do if not res[r] then standard = false end end
  if standard then return "Standard start: mine " .. and_list(patch) .. " from patches." end

  local rock, wood, fruit, crops, other, is_planted = false, false, false, false, {}, {}
  for _, p in ipairs(s.planted or NONE) do
    is_planted[p.name] = true
    local g = {}
    for _, i in ipairs(p.gives) do g[i] = true end
    if g.stone then rock = true
    elseif g.wood then wood = true
    elseif #p.gives > 0 then
      -- Crops: every yield spoils; fruit when every yield is also eaten (a capsule: Gleba's yumako, jellynut).
      local spoils_all, eaten = true, true
      for _, i in ipairs(p.gives) do
        local it = prototypes.item[i]
        if not (it and it.get_spoil_ticks() > 0) then spoils_all = false end
        -- (Eaten: it has a capsule action. Not the item's type: 2.1 reports plain items as "item", so the type no longer says.)
        local ok, action = pcall(function() return it and it.capsule_action end)
        if not (it and ((ok and action ~= nil) or it.type == "capsule")) then eaten = false end
      end
      if spoils_all and eaten then fruit = true
      elseif spoils_all then crops = true
      else other[#other + 1] = p.name end
    end
  end
  local ore_from, ores, salvage, seen_ore = {}, {}, {}, {}
  for _, k in ipairs(s.nature) do
    if not is_planted[k.name] then
      local ore, made = false, 0
      for _, g in ipairs(k.gives) do
        if g:match("%-ore$") and not any_res[g] and yielded_by_resource(g) then
          ore = true
          if not seen_ore[g] then seen_ore[g] = true; ores[#ores + 1] = g end
        elseif protos().made[g] and not yielded_by_resource(g) then made = made + 1 end
      end
      if ore then ore_from[#ore_from + 1] = k.name end
      -- (Salvage breaks down into several manufactured parts; Fulgora Extended's fulgurite gives one.)
      if made >= 2 then salvage[#salvage + 1] = k.name end
    end
  end
  local recycled = {}
  for _, g in ipairs(patch) do if protos().recycles[g] then recycled[#recycled + 1] = g end end

  if rock then
    local lead = "harvest mature rock plants for materials and grow more from seeds"
    if #patch == 0 then return "No resource patches: " .. lead .. "." end
    return "H" .. lead:sub(2) .. "; gather " .. and_list(patch) .. " from patches."
  end
  if wood then
    local rest = {}
    for _, g in ipairs(patch) do if g ~= "wood" then rest[#rest + 1] = g end end
    return "Harvest wood and grow more trees from seed" ..
      (#rest > 0 and ("; " .. and_list(rest) .. (#rest > 1 and " also come" or " also comes") .. " from patches") or "") .. "."
  end
  if fruit or crops then
    local tail = {}
    if #ore_from > 0 then tail[#tail + 1] = "starting ore from " .. group_noun(ore_from) end
    if #patch > 0 then tail[#tail + 1] = and_list(patch) .. " from patches" end
    return "Grow and harvest " .. (fruit and "fruit" or "crops") .. " from seed" .. (#tail > 0 and ("; gather " .. table.concat(tail, " and ")) or "") .. "."
  end
  if #recycled > 0 then
    return "Gather " .. and_list(patch) .. " from patches" .. (#salvage > 0 and (" and salvage " .. group_noun(salvage)) or "") ..
      "; recycling turns " .. and_list(recycled) .. " into other materials."
  end
  local parts = {}
  if #patch > 0 then parts[#parts + 1] = and_list(patch) .. " from patches" end
  if #ore_from > 0 then parts[#parts + 1] = and_list(ores) .. " from " .. group_noun(ore_from) end
  if #other > 0 then parts[#parts + 1] = group_noun(other) .. " grown from seed" end
  return #parts > 0 and ("Mapped sources: " .. table.concat(parts, "; ") .. ".") or ""
end
M.source_summary = source_summary

-- "Cold: buildings with heating needs freeze away from heat, among them a, b and c." where the planet requires heating.
local function cold_text(s)
  if not s.cold then return "" end
  local list = s.freezing or NONE
  return "Cold: buildings with heating needs freeze away from heat" ..
    (#list > 0 and (", among them " .. and_list(list)) or "") .. "."
end

-- "First research here (obsidiax-welcome): mine a grown a, b or c; …" from static_facts' `start`.
local function start_text(s)
  local out = {}
  for _, x in ipairs(s.start or NONE) do
    local n = x.mine
    local what = #n > 1 and (table.concat(n, ", ", 1, #n - 1) .. " or " .. n[#n]) or n[1]
    out[#out + 1] = "First research here (" .. x.tech .. "): mine " .. (x.plant and "a grown " or "") .. what ..
      " by hand; building or fuelling machines doesn't unlock it" ..
      (x.plant and ". None grown yet: remind_me, then mine one" or "") .. "."
  end
  return table.concat(out, " ")
end

-- Static facts only (how the planet's start works, ground, tile fluids, kinds of nature, spoils), all from
-- map generation and prototypes: the same text while the planet and mods are. A standard start gets one
-- short line.
function M.brief(p)
  local s = p.static
  local summary = source_summary(s)
  local fl = {}
  for _, f in ipairs(s.fluids) do fl[f.fluid] = true end
  if summary:find("^Standard start") then
    local more = {}
    for _, r in ipairs(s.resources) do
      if not hand_patch(r) then more[#more + 1] = r.name end
    end
    return fit({summary, #more > 0 and ("Also " .. and_list(more) .. ".") or "", fl.water and "Water." or "",
      cold_text(s)}, 160 + #cold_text(s))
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
  end
  for _, what in ipairs(order) do
    local names = groups[what]
    kinds[#kinds + 1] = names[1] .. (#names > 1 and (" and " .. (#names - 1) .. " more") or "") .. " -> " .. what
  end
  local spoil = {}
  for _, x in ipairs(cap(s.spoils, 6)) do spoil[#spoil + 1] = x.item .. " -> " .. x.to .. " in " .. ticks_text(x.ticks) end
  return fit({
    summary,
    start_text(s),
    #ground > 0 and ("Ground: " .. table.concat(ground, "; ") .. ".") or "",
    #fluid_text > 0 and ("Tile fluids: " .. table.concat(fluid_text, "; ") .. ".") or "No fluid tiles.",
    cold_text(s),
    #kinds > 0 and ("Nature (by hand): " .. table.concat(kinds, "; ") .. ".") or "",
    #spoil > 0 and ("Spoils: " .. table.concat(spoil, "; ") .. ".") or "",
  }, M.BRIEF_MAX)
end

-- The tower part of the planting clause: "agricultural-tower: not unlocked, no power".
local function tower_text(t)
  if not t then return "no tower here takes the seed" end
  local parts = {}
  if t.supplied then parts[#parts + 1] = t.supplied == "held" and "held" or "in starter chest" end
  if t.usable then
    parts[#parts + 1] = "usable" .. (t.energy == "power" and ", powered" or
      (", burns " .. t.energy .. (t.fuel_from and (" (" .. (t.fuel_from == "held" and "held" or t.fuel_from) .. ")") or "")))
  else
    if not t.supplied and not t.unlocked then parts[#parts + 1] = "not unlocked"
    elseif not t.supplied and not t.makeable then parts[#parts + 1] = "not makeable" end
    if not t.energy then parts[#parts + 1] = t.burner and "no fuel" or "no power" end
  end
  return t.item .. ": " .. table.concat(parts, ", ")
end

-- "Planting: seed -> plant -> products (seed: from; ...); tower …": what static facts say grows here, and what
-- planting it would take now. Nothing plants or replants yet (goals harvest existing plants).
local function planting_text(list)
  if not list or #list == 0 then return "" end
  local towers, same = {}, true
  for i, x in ipairs(list) do
    towers[i] = tower_text(x.tower)
    if towers[i] ~= towers[1] then same = false end
  end
  -- (Products every plant gives, like the rock plants' stone, aren't repeated: what tells them apart is left.)
  local shared = {}
  if #list > 1 then
    for _, p in ipairs(list[1].products) do shared[p] = true end
    for i = 2, #list do
      local has = {}
      for _, p in ipairs(list[i].products) do has[p] = true end
      for p in pairs(shared) do if not has[p] then shared[p] = nil end end
    end
  end
  -- Plants with the same notes share one "(…)" ("a -> b -> c, d -> e -> f (seed: starter chest)"), groups in
  -- the order of their first plant.
  local groups, by_notes = {}, {}
  for i, x in ipairs(list) do
    local notes = {"seed: " .. (x.seed_from or "none here")}
    if not x.grows then
      notes[#notes + 1] = x.tiles and ("needs " .. table.concat(cap(x.tiles, 2), ", ") .. (#x.tiles > 2 and ", ..." or "") .. " near home") or "doesn't grow here"
    end
    if not same then notes[#notes + 1] = "tower " .. towers[i] end
    local own = {}
    for _, p in ipairs(x.products) do if not shared[p] then own[#own + 1] = p end end
    if #own == 0 then own = x.products end
    local key = table.concat(notes, "; ")
    local grp = by_notes[key]
    if not grp then grp = {notes = key, chains = {}}; by_notes[key] = grp; groups[#groups + 1] = grp end
    grp.chains[#grp.chains + 1] = x.seed .. " -> " .. x.plant .. " -> " .. table.concat(cap(own, 3), " + ") .. (#own > 3 and " + ..." or "")
  end
  local items = {}
  for i, grp in ipairs(groups) do items[i] = table.concat(grp.chains, ", ") .. " (" .. grp.notes .. ")" end
  -- At most PLANTING_CHARS: plants past it are counted, never cut mid-way (the tower part always stays).
  local tail = (same and ("; tower " .. towers[1]) or "") .. "."
  local out, n = "Planting: " .. items[1], 1
  for i = 2, #items do
    if #out + 2 + #items[i] + #tail + 12 > PLANTING_CHARS then break end
    out, n = out .. "; " .. items[i], i
  end
  local more = 0
  for i = n + 1, #groups do more = more + #groups[i].chains end
  if more > 0 then out = out .. "; " .. more .. " more" end
  return out .. tail
end

-- Dynamic facts (imports first, so the cap never drops them; makeable now, research by doing, fuels, then
-- planting, capped itself, so it never pushes research by doing out).
function M.status(p)
  local d = p.dynamic
  local kinds = {}
  for _, k in ipairs(KINDS) do
    local list = d.makeable[k]
    if #list > 0 then kinds[#kinds + 1] = k .. " " .. table.concat(cap(list, 4), ", ") end
  end
  local asks = {}
  for _, x in ipairs(d.imports) do
    asks[#asks + 1] = x.item .. ": not here" .. (#x.from > 0 and (" (on " .. table.concat(x.from, ", ") .. ")") or "") ..
      ": ask your owner to bring some"
  end
  local fuel = {}
  for _, f in ipairs(cap(d.fuels, 5)) do fuel[#fuel + 1] = f.name .. " " .. f.mj .. " MJ" end
  return fit({
    #asks > 0 and ("Imports: " .. table.concat(asks, "; ") .. ".") or "",
    "Makeable now: " .. (#kinds > 0 and table.concat(kinds, "; ") or "no machines") .. ".",
    #d.research_by_doing > 0 and ("Research by doing: " .. table.concat(d.research_by_doing, "; ") .. ".") or "",
    "Fuels: " .. (#fuel > 0 and table.concat(fuel, ", ") or "none makeable") .. ".",
    planting_text(d.planting),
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
-- - storage.world_dynamic[force index][surface index][center tile "|" engineer id]: {dynamic, status, till, stale}, kept
--   DYNAMIC_TICKS (5 game minutes), stale once research finishes or is reversed (control.lua) or the
--   engineer changes surface (poll). Recomputed only inside the `world` op and /ai world (RCON and commands
--   run in a tick on every peer). Goals and the autopilot never read these.
-- - storage.world_rev[force index][surface index]: bumped when a stale mark is set and when a recomputed
--   status differs from the one before; poll returns it as `world_rev` for the engineer's force and surface.
local DYNAMIC_TICKS = 18000
local NEAR = 16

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
-- (`engineer`: the asking engineer's id, for held seeds; part of the cache key, so engineers never see each other's inventory.)
function M.get(force, surface, center, engineer)
  center = util.pos(center)
  local static = M.static(surface, center)
  storage.world_dynamic = storage.world_dynamic or {}
  local by_force = storage.world_dynamic[force.index] or {}
  storage.world_dynamic[force.index] = by_force
  local by_center = by_force[surface.index] or {}
  by_force[surface.index] = by_center
  local key = tile_key(center) .. "|" .. tostring(engineer or "-")
  local c = by_center[key]
  -- An engineer with no home asks about wherever it stands: an answer computed for a spot within NEAR tiles of it still holds
  -- (the profile reads ranges of hundreds of tiles), so walking or driving doesn't recompute it (6 ms) every call.
  if not (c and not c.stale and game.tick < c.till) then
    for _, o in pairs(by_center) do
      if not o.stale and game.tick < o.till and o.engineer == engineer and o.center and util.distance(o.center, center) <= NEAR then c = o break end
    end
  end
  if c and not c.stale and game.tick < c.till then
    return {surface = surface.name, planet = surface.planet and surface.planet.name or nil, center = c.center or center,
      static = static, dynamic = c.dynamic}, c.status
  end
  local p = M.profile(force, surface, center, static, engineer)
  local status = M.status(p)
  if c and c.status ~= status and not c.stale then bump(force.index, surface.index) end
  for k, old in pairs(by_center) do
    if game.tick >= old.till then by_center[k] = nil end
  end
  by_center[key] = {dynamic = p.dynamic, status = status, till = game.tick + DYNAMIC_TICKS, center = center, engineer = engineer}
  return p, status
end

return M
