-- World profile: what a surface offers and what the force can make from it (the decision walk over recipes and technologies), the
-- research frontier as data for keep-busy, and the profile itself (static part + dynamic part around home).
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local plan = require("scripts.knowledge.plan")
local reach = require("scripts.knowledge.reach")
local sources = require("scripts.knowledge.sources")
local staged = require("scripts.core.staged")
local imports = require("scripts.knowledge.imports")
local F = require("scripts.knowledge.world_facts")
local NATURE_MAX, IMPORTS_MAX, MATERIALS_MAX, RESEARCH_MAX, KIND_MAX, PLANTING_MAX, WALK_DEPTH, NONE, KINDS, VANILLA, get, sorted_keys, cap, plain, names_of, protos, placed, static_facts, resources, fluids_near, nature, fuels, frontier =
  F.NATURE_MAX, F.IMPORTS_MAX, F.MATERIALS_MAX, F.RESEARCH_MAX, F.KIND_MAX, F.PLANTING_MAX, F.WALK_DEPTH, F.NONE, F.KINDS, F.VANILLA, F.get, F.sorted_keys, F.cap, F.plain, F.names_of, F.protos, F.placed, F.static_facts, F.resources, F.fluids_near, F.nature, F.fuels, F.frontier
local M = {}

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
-- packs; triggers 0) of a tier-2 technology it leads to with every unresearched technology on the way. `usable[tech]`: a tier-2 one that unlocks
-- something whose ingredients can be had here now (a late pack a mod leaves open from the start isn't: it waits behind the first one).
local TIER_DEPTH, TIER_NODES = 8, 80
-- Whether what `recipe` takes can all be had here now: unlocking it is of use at once.
local function makeable_from(rctx, recipe)
  for _, i in ipairs(recipe.ingredients) do
    if i.type == "fluid" then
      if not reach.fluid_makeable(rctx, i.name) then return false end
    elseif not reach.makeable(rctx, i.name) then return false end
  end
  return true
end
-- What progress_tiers reads of the technologies that never changes (prototypes only, so the same on every
-- peer, cold or warm): `names` (sorted), and per technology `skip` (hidden, or unlocks a space location),
-- `trigger`, `prereqs` (sorted names) and `unlocks` ({recipe, item}: each item a recipe it unlocks makes that
-- is a lab input, a lab or a machine of a kind). Built in slices (`budget` technologies a call; every one when
-- nil): returns whether it's complete. Module state: a pure memo of prototypes, like protos().
local TS
local function tech_static(budget)
  if TS and TS.done then return true end
  if not TS then
    -- (The first call only sets up: with a budget it ends there, so that is a call of its own.)
    TS = {names = staged.names("technology"), at = 1, tech = {}, kind_of = {}, lab_items = {}, pack_items = {}}
    for _, m in ipairs(protos().machines) do
      TS.kind_of[m.item] = m.kind
      if m.kind == "labs" then TS.lab_items[m.item] = true end
    end
    for _, e in pairs(prototypes.get_entity_filtered{{filter = "type", type = "lab"}}) do
      for _, input in ipairs(e.lab_inputs or NONE) do TS.pack_items[input] = true end
    end
    if budget then return false end
  end
  -- (The budget counts effects: a few technologies unlock thousands of recipes, so one can take several
  -- calls, `TS.cur` holding where it is.)
  local used = 0
  while TS.at <= #TS.names and not (budget and used >= budget) do
    local name = TS.names[TS.at]
    local proto = prototypes.technology[name]
    local cur = TS.cur
    if not cur then
      -- (`effects` makes a table each read, thousands long for a few: read once, `travel`'s check with it.)
      cur = {effects = proto.effects or NONE, i = 1, unlocks = {}, travels = false}
      TS.cur, used = cur, used + 3
    end
    while cur.i <= #cur.effects and not (budget and used >= budget) do
      local effect = cur.effects[cur.i]
      cur.i, used = cur.i + 1, used + 1
      if effect.type == "unlock-space-location" then cur.travels = true end
      local r = effect.type == "unlock-recipe" and prototypes.recipe[effect.recipe]
      for _, p in ipairs(r and r.products or NONE) do
        if p.type == "item" and (TS.kind_of[p.name] or TS.pack_items[p.name] or TS.lab_items[p.name]) then
          cur.unlocks[#cur.unlocks + 1] = {recipe = r, item = p.name}
        end
      end
    end
    if cur.i <= #cur.effects then break end
    TS.tech[name] = {skip = (proto.hidden or cur.travels) and true or false, trigger = proto.research_trigger ~= nil,
      prereqs = sorted_keys(proto.prerequisites), unlocks = cur.unlocks}
    TS.cur, TS.at = nil, TS.at + 1
  end
  TS.done = TS.at > #TS.names
  return TS.done
end

-- What the force's state says of the technologies, read once each per call (the static part is TS's).
local function tech_state(force)
  local techs = force.technologies
  local opened, finished, costs = {}, {}, {}
  local state = {}
  function state.researched(name)
    local v = finished[name]
    if v == nil then v = techs[name].researched; finished[name] = v end
    return v
  end
  function state.open(name)
    local v = opened[name]
    if v == nil then
      v = not TS.tech[name].skip and techs[name].enabled and not state.researched(name)
      opened[name] = v
    end
    return v
  end
  function state.cost(name)
    local v = costs[name]
    if v == nil then
      local t = techs[name]
      v = TS.tech[name].trigger and 0 or t.research_unit_count * t.research_unit_energy / 60 * #t.research_unit_ingredients
      costs[name] = v
    end
    return v
  end
  return state
end

-- First half of progress_tiers, over the technologies `from` to `to` of TS.names: the tier-2 ones into `top`
-- (name -> true) and which of them are `usable`. Returns whether that was the last (the second half likewise).
local function tiers_top(force, rctx, top, usable, from, to)
  local memo = {}
  local made = machines(rctx, memo)
  tech_static()
  local kind_of, lab_items, pack_items = TS.kind_of, TS.lab_items, TS.pack_items
  local state = tech_state(force)
  for i = from, math.min(to, #TS.names) do
    local name = TS.names[i]
    local st = TS.tech[name]
    if (#st.unlocks > 0 or st.trigger) and state.open(name) then
      for _, u in ipairs(st.unlocks) do
        if not top[name] then
          local k = kind_of[u.item]
          if ((pack_items[u.item] or lab_items[u.item]) and not reach.makeable(rctx, u.item)) or (k and #made[k] == 0) then
            -- (In this order: a step out of cold searches runs its slice again, which skips what is in `top`.)
            usable[name] = usable[name] or makeable_from(rctx, u.recipe) or nil
            top[name] = true
          end
        end
      end
      -- (A trigger technology waiting on this one alone.)
      if st.trigger then
        local missing
        for _, pre_name in ipairs(st.prereqs) do
          if not state.researched(pre_name) then missing = missing == nil and pre_name or false end
        end
        if missing then top[missing] = true end
      end
    end
  end
  return to >= #TS.names
end

-- Second half: each tier-2 technology's (`tops`, sorted) walk back over its prerequisites, into `tier` and `to_goal`.
local function tiers_walk(force, tops, tier, to_goal, from, to)
  tech_static()
  local state = tech_state(force)
  for n = from, math.min(to, #tops) do
    local name = tops[n]
    if state.open(name) then
      tier[name] = 2
      -- Its unresearched prerequisites, breadth first, bounded; the path's cost is all of them and it.
      local seen, queue, list, total = {[name] = true}, {{name, 0}}, {}, state.cost(name)
      local i = 1
      while queue[i] and #list < TIER_NODES do
        local x, depth = queue[i][1], queue[i][2]
        i = i + 1
        if depth < TIER_DEPTH then
          for _, pn in ipairs(TS.tech[x].prereqs) do
            if not seen[pn] and TS.tech[pn] and not state.researched(pn) then
              seen[pn] = true
              list[#list + 1] = pn
              total = total + state.cost(pn)
              queue[#queue + 1] = {pn, depth + 1}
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
  return to >= #tops
end

-- The research frontier as data for keep-busy's selector (milestones.lua), read like the status's research
-- by doing: `triggers` (trigger_facts, each also `hidden`, `travel`, `tier` and `to_goal` (progress_tiers)
-- and, for a plant to mine with none grown near home, `ready_at`, the tick
-- the first is) and `labs`, the technologies a lab can start now: {tech, packs (sorted), units, time
-- (seconds a unit), hidden, travel, tier, to_goal, needs (sorted imports any pack waits for, or nil)}. Scans the map
-- around `center` (resources, tile fluids, nature): milestones.lua caches what it chooses from it.
-- (The tile fluids around `center`, as fluids_near names them: only which, for the frontier.)
local function fluids_here(surface, center)
  local out = {}
  for _, fluid in ipairs(sorted_keys(imports.fluids_near(surface, center))) do out[#out + 1] = {fluid = fluid} end
  return out
end

-- frontier_facts in steps, each a few tens of ms at most, so milestones.lua can spread them over ticks: what
-- one step makes is kept in `job` (plain data, `storage`) and the next goes on from it. A step returns false
-- while it isn't done (the same step runs again). Which step runs is all the job's own, so every peer does the
-- same work at the same call.
local STEPS = {}
STEPS[1] = function(job, force, surface, center) job.raw = resources(surface, center) end
STEPS[2] = function(job, force, surface, center) job.kinds = nature(surface, center) end
STEPS[3] = function(job, force, surface, center) job.fluids = fluids_here(surface, center) end
STEPS[4] = function(job, force, surface, center)
  job.here, job.fluid_near = native_here(surface, job.raw, job.kinds, job.fluids)
  job.raw, job.kinds, job.fluids = nil, nil, nil
end
-- 5, 6: what the packs and the triggers need, and what's doable.
STEPS[5] = function(job, force, surface, center)
  local rctx = reach.context(force, surface, center, {fluids = true})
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
  job.roots, job.checks, job.labs, job.pack_recipe = roots, checks, labs, pack_recipe
end
STEPS[6] = function(job, force, surface, center)
  local rctx = reach.context(force, surface, center, {fluids = true})
  local here, fluid_near, labs, pack_recipe, checks = job.here, job.fluid_near, job.labs, job.pack_recipe, job.checks
  local roots = {}
  for _, root in ipairs(job.roots) do roots[#roots + 1] = root end -- (decide sorts its own copy: a rerun starts alike)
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
  job.facts = trigger_facts(rctx, checks, decided, here, fluid_near)
  job.here, job.fluid_near, job.roots, job.checks, job.pack_recipe = nil, nil, nil, nil, nil
end
-- 7, 8: progress tiers, TOPS_SLICE technologies (then WALK_SLICE tier-2 ones' walks) a call.
local TOPS_SLICE, WALK_SLICE, RECYCLE_SLICE = 250, 60, 8
STEPS[7] = function(job, force, surface, center)
  job.top, job.usable, job.at = job.top or {}, job.usable or {}, job.at or 1
  local done = tiers_top(force, reach.context(force, surface, center, {fluids = true}), job.top, job.usable, job.at, job.at + TOPS_SLICE - 1)
  job.at = not done and job.at + TOPS_SLICE or nil
  return done
end
STEPS[8] = function(job, force)
  if not job.tops then job.tops, job.tier, job.to_goal, job.top, job.at = sorted_keys(job.top), {}, {}, nil, 1 end
  local done = tiers_walk(force, job.tops, job.tier, job.to_goal, job.at, job.at + WALK_SLICE - 1)
  job.at = job.at + WALK_SLICE
  if done then job.tops, job.at = nil, nil end
  return done
end
STEPS[9] = function(job, force, surface, center)
  local rctx = reach.context(force, surface, center, {fluids = true})
  local labs, facts, tier, to_goal, usable = job.labs, job.facts, job.tier, job.to_goal, job.usable
  -- (RECYCLE_SLICE technologies a call, the labs' first.)
  local from = job.at or 1
  local last = from + RECYCLE_SLICE - 1
  -- What only a recycler gives (no builder for one yet): said as that step, not as an import or nothing.
  for n = from, math.min(last, #labs) do
    local l = labs[n]
    l.tier, l.to_goal = tier[l.tech] or 0, to_goal[l.tech]
    local first, all = nil, true
    for _, pack in ipairs(l.packs) do
      if not reach.makeable(rctx, pack) then
        local s = reach.recycle_for(rctx, pack)
        if s then first = first or s else all = false end
      end
    end
    if all and first then l.recycle, l.needs = first, nil end
  end
  for n = math.max(from - #labs, 1), math.min(last - #labs, #facts) do
    local f = facts[n]
    if not f.ok and f.type == "craft-item" and f.item then
      f.recycle = reach.recycle_for(rctx, f.item)
      if f.recycle then f.needs = nil end
    end
    local proto = force.technologies[f.tech].prototype
    f.hidden, f.travel, f.trigger = proto.hidden or nil, travel(proto) or nil, nil
    f.tier, f.to_goal, f.usable = tier[f.tech] or 0, to_goal[f.tech], usable[f.tech]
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
  if last < #labs + #facts then
    job.at = last + 1
    return false
  end
  job.result = {triggers = facts, labs = labs}
  job.labs, job.facts, job.tier, job.to_goal, job.usable, job.at = nil, nil, nil, nil, nil, nil
end

-- The technologies' static facts, a slice a call (knowledge/warm.lua).
function M.warm(budget) return tech_static(budget and budget * 2) end

-- One step of the frontier's facts for `job` (a table kept in storage between calls, empty to start): the
-- facts when the last step is done, else nil.
-- (How many wide searches a step may make cold, when `job.sliced`: the answers are kept in storage by
-- sources.present, so a step that runs out of them is run again and finds those it asked for done.)
local COLD_SEARCHES = 3
function M.frontier_step(job, force, surface, center)
  if job.result then return job.result end
  center = util.pos(center)
  job.step = job.step or 1
  local advance = true
  if job.sliced then
    local before = sources.cold_budget
    sources.cold_budget = {left = COLD_SEARCHES}
    local ok, result = pcall(STEPS[job.step], job, force, surface, center)
    sources.cold_budget = before
    if not ok then
      if result ~= sources.YIELD then error(result, 0) end
      advance = false
    else
      advance = result ~= false
    end
  else
    advance = STEPS[job.step](job, force, surface, center) ~= false
  end
  if advance then job.step = job.step + 1 end
  return job.result
end

-- The same in one go (a new job run to its end): what the tests and a first read use.
function M.frontier_facts(force, surface, center)
  local job = {}
  local facts
  while not facts do
    facts = M.frontier_step(job, force, surface, center)
  end
  return facts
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
    if r.enabled and not r.hidden and handcraft.by_hand(r, can_craft) then hand[#hand + 1] = name end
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

return M
