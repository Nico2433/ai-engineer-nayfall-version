-- Kit stock: targets that grow with research, the kit chests, stowing and swapping, the fetch plan, summary and the tick.
-- (A part of scripts.combat.kit: same module table, see kit.lua.)
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local enemies = require("scripts.core.enemies")
local containers = require("scripts.core.containers")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local arms = require("scripts.combat.arms")
local storm = require("scripts.combat.storm")
local memory = require("scripts.crew.memory")
local jobs_chests = require("scripts.job.jobs_chests")
local H = defense.h
local M = require("scripts.combat.kit_shared")
local kit_roles = require("scripts.combat.kit_roles")
local fill_guns = kit_roles.fill_guns
local heal_names = kit_roles.heal_names
local is_kit = kit_roles.is_kit
local pick = kit_roles.pick
local roboport_items = kit_roles.roboport_items
local robot_items = kit_roles.robot_items
local robot_limit = kit_roles.robot_limit
local roboport_score = kit_roles.roboport_score
local robot_score = kit_roles.robot_score
local roles = kit_roles.roles
local slot_roles = kit_roles.slot_roles
local thrown_score = kit_roles.thrown_score
local usable_capsules = kit_roles.usable_capsules

local ROBOTS_MAX = kit_roles.ROBOTS_MAX
local PERIOD = 300 -- ticks between passes while idle
local function progress(rec)
  rec.defense = rec.defense or {}
  local d = rec.defense
  d.kit = d.kit or {}
  local k = d.kit
  if not k.p_tick or game.tick - k.p_tick > 18000 then
    local total, done = 0, 0
    for _, t in pairs(rec.entity.force.technologies) do
      if t.enabled and not t.prototype.hidden then
        total = total + 1
        if t.researched then done = done + 1 end
      end
    end
    k.p, k.p_tick = total > 0 and done / total or 0, game.tick
  end
  return k.p
end
function M.targets(rec)
  local p = progress(rec)
  return {ammo = math.floor(10 + 30 * p), packs = 3 + math.floor(7 * p), robots = 4 + math.floor(12 * p), capsules = 3 + math.floor(7 * p),
    heals = 2 + math.floor(4 * p), turrets = 1 + math.floor(3 * p), turret_ammo = H.AMMO_START, crafts = p > 0.5 and 2 or 1}
end
-- A chest the owner pinged and arm took its gear from, when no kit chest is remembered: it becomes the kit chest (the gear is kept there),
-- so after a respawn, with no ping this request, arm still finds it. Returns a sentence for the owner, or nil.
function M.remember_kit_chest(rec, wants)
  if memory.chest(rec, "kit") then return nil end
  local by, at, best, best_n = {}, {}, nil, 0
  for _, w in ipairs(wants) do by[w.unit] = (by[w.unit] or 0) + 1; at[w.unit] = {x = w.x, y = w.y} end
  -- Most wants, then the lowest unit number (pairs order must not decide it).
  for unit, n in pairs(by) do if n > best_n or (n == best_n and best and unit < best) then best, best_n = unit, n end end
  local chest
  if best then
    for _, c in ipairs(rec.entity.surface.find_entities_filtered{position = at[best], radius = 0.6, type = containers.CHEST_TYPES}) do
      if c.unit_number == best then chest = c end
    end
  end
  if not (chest and chest.valid) then return nil end
  memory.designate(rec, chest, "kit")
  return "I took the gear from the chest at " .. serpent.line(util.pos(chest.position)) .. " and remembered it as my kit chest (tell me if it isn't)"
end
-- "Store what you don't need": everything in the pack that is combat gear it doesn't use now - spare guns, armor and grid equipment,
-- ammo no gun or turret it holds fires, capsules but the best kind, a remote with no equipment for it - goes into a chest in one job:
-- the owner's storage chest, else the chests at a ping (nearest), else the nearest container of its own. What is equipped, the kit's
-- stock (turrets, repair packs, healing, robots, walls, the best capsule, the best ammo its guns and turrets fire - the weaker kinds of
-- the same category go, whoever put them there: the owner's hand gives no exception) and every item that is no
-- combat gear (materials goals and building need) stay. Said: what went where.
-- The gear in the pack the plan doesn't keep: guns, armor and grid equipment, ammo nothing it holds fires, remotes with no equipment for
-- them, capsules but the best kind. {item, count} each. What is equipped, the kit's stock and the materials aren't in it.
-- The best kind of thrown capsule the engineer holds (by thrown_score; kit_roles.pick over the held ones), or nil.
function M.best_capsule(e)
  local held = {}
  for _, n in ipairs(usable_capsules(e)) do
    if e.get_item_count(n) > 0 then held[#held + 1] = n end
  end
  return pick(e, held, function(n) return thrown_score(n, e) end)
end
-- How long gear taken on purpose (a take of the model's or the owner's own, no tag) is left alone: arm and the idle give-back don't return it.
local TAKEN_KEEP = 10 * 3600
local function taken_on_purpose(rec, name)
  local at = rec.defense and rec.defense.taken and rec.defense.taken[name]
  return at ~= nil and game.tick - at < TAKEN_KEEP
end
-- The ammo in the pack that the vehicle arm equips fires, a set of names.
function M.vehicle_ammo(rec)
  local e, out = rec.entity, {}
  local vehicle = defense.arm_vehicle and defense.arm_vehicle(rec)
  for _, k in ipairs(vehicle and defense.vehicle_kinds(e, vehicle, function(n) return e.get_item_count(n) end, {}) or {}) do
    if k.area then out[k.area] = true end
    if k.direct then out[k.direct] = true end
  end
  return out
end
function M.surplus(rec)
  local e = rec.entity
  local main = e.get_main_inventory()
  -- The ammo categories something it holds fires.
  local fired = {}
  local guns = e.get_inventory(defines.inventory.character_guns)
  for i = 1, #guns do
    if guns[i].valid_for_read then for c in pairs(arms.categories(guns[i].prototype.attack_parameters)) do fired[c] = true end end
  end
  for _, s in ipairs(main.get_contents()) do
    local placed = prototypes.item[s.name].place_result
    local okp, ap = pcall(function() return placed and placed.attack_parameters end)
    if placed and okp and ap and ap.ammo_categories then for c in pairs(arms.categories(ap)) do fired[c] = true end end
  end
  -- The ammo the plan keeps: what is loaded in the guns, the best of each role's gun, what the vehicle arm equips fires, and the best for
  -- each turret held (arms.pick, the one choice): the rest of a kind a gun or turret fires - the weaker magazines left from before - goes back too.
  local keep_ammo = {}
  do
    local slots = e.get_inventory(defines.inventory.character_ammo)
    for i = 1, #slots do if slots[i].valid_for_read then keep_ammo[slots[i].name] = true end end
    local r = roles(e)
    for _, key in ipairs(M.ROLE_KEYS) do
      if r[key] and r[key].ammo then keep_ammo[r[key].ammo] = true end
    end
    for name in pairs(M.vehicle_ammo(rec)) do
      keep_ammo[name] = true
      fired[prototypes.item[name].ammo_category.name] = true
    end
    for _, s in ipairs(main.get_contents()) do
      local placed = prototypes.item[s.name].place_result
      local okp, ap = pcall(function() return placed and placed.attack_parameters end)
      if placed and okp and ap and ap.ammo_categories and placed.type == "ammo-turret" then
        local best = arms.pick{holder = e, cats = arms.categories(ap), force = e.force, ap = ap, turret = placed.name, enemies = {}, e = e, at = e.position}
        if best then keep_ammo[best] = true end
      end
    end
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local grid = armor.valid_for_read and armor.grid
  local best_capsule = M.best_capsule(e)
  local steps = {}
  for _, s in ipairs(main.get_contents()) do
    local it = prototypes.item[s.name]
    local drop = false
    if it.type == "gun" or it.type == "armor" then drop = true
    elseif it.place_as_equipment_result then drop = true
    elseif it.type == "ammo" then
      local okc, cat = pcall(function() return it.ammo_category and it.ammo_category.name end)
      drop = not (okc and cat and fired[cat] and keep_ammo[s.name])
    elseif it.type == "capsule" then
      local okc, ca = pcall(function() return it.capsule_action end)
      if okc and ca and ca.type == "equipment-remote" then
        local has = false
        for _, q in ipairs(grid and grid.equipment or {}) do if q.name == ca.equipment then has = true end end
        drop = not has
      else
        drop = s.name ~= best_capsule
      end
    end
    if drop and not taken_on_purpose(rec, s.name) then steps[#steps + 1] = {item = s.name, count = s.count} end
  end
  return steps
end
-- Where the pack's spare gear goes, as steps: {{item, count}} through memory.store_plan over the tiers (`args.kit`: the kit chests first),
-- the owner's storage chests, the chests at a ping, else (none of those exist) the nearest chests of its own. Returns the steps, what no
-- chest took, and who took it ("the kit chest", ...).
local function put_away(rec, items, tiers, tag)
  local placed, left = memory.store_plan(rec, tiers, items)
  local steps = {}
  for _, p in ipairs(placed) do
    if #steps < 20 then
      steps[#steps + 1] = {action = "insert", item = p.item, count = p.count, x = p.chest.position.x, y = p.chest.position.y, tag = tag, group = #steps + 1}
    end
  end
  return steps, left
end
function M.stow(rec, args)
  local e = rec.entity
  local tiers, why = {}, {}
  -- (`args.kit`: the idle give-back of what is beyond the loadout goes to the kit chests first.)
  if args.kit and #memory.chests(rec, "kit") > 0 then tiers[#tiers + 1], why[#why + 1] = memory.chests(rec, "kit"), "the kit chest" end
  if #memory.chests(rec, "storage") > 0 then tiers[#tiers + 1], why[#why + 1] = memory.chests(rec, "storage"), "your storage chest" end
  local allowed = jobs.allowed_chests(rec, nil, nil, true)
  if #allowed > 0 then tiers[#tiers + 1], why[#why + 1] = allowed, "the chest you pointed at" end
  if #tiers == 0 then
    local near = e.surface.find_entities_filtered{position = e.position, radius = 40, force = e.force, type = containers.CHEST_TYPES}
    table.sort(near, function(a, b) return util.distance(a.position, e.position) < util.distance(b.position, e.position) end)
    if near[1] then tiers[1], why[1] = near, "the nearest chest of yours" end
  end
  if #tiers == 0 then util.fail("No chest to store things in: none designated as storage, none pinged and none of yours within 40 tiles") end
  local items = {}
  for _, s in ipairs(args.items or M.surplus(rec)) do items[#items + 1] = {item = s.item, count = s.count} end
  local steps, left = put_away(rec, items, tiers, "stow")
  if #items == 0 then return {stowed = {}, note = "Nothing in the pack is gear I don't need: what is equipped, the kit's stock and the materials stay."} end
  local full
  if #left > 0 then
    local count = 0
    for _, list in ipairs(tiers) do count = count + #list end
    full = "All " .. count .. " chests I can use are full" .. (#steps > 0 and "; the rest of the gear stays on me" or ": nothing was stored") .. ". Ask your owner for another chest."
  end
  if #steps == 0 then
    -- (The owner's explicit call is always answered; the idle give-back says so once.)
    if args.kit then memory.full_said(rec, true, full) end
    return {stowed = {}, full = full, note = full}
  end
  if args.kit and #left == 0 then memory.full_said(rec, false) end
  local said = {}
  for i, st in ipairs(steps) do if i <= 6 then said[#said + 1] = st.item .. " x" .. st.count end end
  local into = why[1]
  local started = jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = args.kit and "kit" or nil,
    describe = (args.kit and "putting the gear beyond my loadout back in " or "storing what I don't need in ") .. into .. " at " ..
      serpent.line(util.pos({x = steps[1].x, y = steps[1].y})) ..
      (args.kit and (": " .. table.concat(said, ", ") .. (#steps > 6 and (" and " .. (#steps - 6) .. " more kinds") or "")) or "")})
  started.into = into
  started.items = #steps
  started.full = full
  started.note = "job_done says what went in. What is equipped, the kit's stock and materials stay on me."
  return started
end
-- The gear back where it came from: `origin` ({[unit] = true}, the chests arm fetched from) first, then every kit chest, then the other
-- chests at hand (chests_near). {steps, left}: insert steps per chest that takes it (a full one passes it on), what none took.
function M.give_back(rec, items, origin, tag)
  local near = M.chests_near(rec)
  local first, rest = {}, {}
  for _, c in ipairs(near) do if origin and origin[c.unit_number] then first[#first + 1] = c end end
  for _, c in ipairs(near) do if not (origin and origin[c.unit_number]) then rest[#rest + 1] = c end end
  local kit = memory.chests(rec, "kit")
  local steps, left = put_away(rec, items, {first, kit, rest}, tag)
  return steps, left
end
function M.kit_chest(rec) return memory.chest(rec, "kit") end -- (the first; the kit chests are memory.chests(rec, "kit"))
-- Before combat: the building items carried (anything placeable that isn't kit) go into the `build` chest the engineer remembers, so
-- the pack has room for the kit. {item, count, x, y} steps; nothing without such a chest.
function M.swap_steps(rec)
  local chests = memory.chests(rec, "build")
  if #chests == 0 then return {} end
  local items = {}
  for _, s in ipairs(rec.entity.get_main_inventory().get_contents()) do
    local it = prototypes.item[s.name]
    if it.place_result and not is_kit(s.name) and H.quality_name(s.quality) == "normal" then items[#items + 1] = {item = s.name, count = s.count} end
  end
  table.sort(items, function(a, b) return a.item < b.item end)
  local steps = {}
  for _, p in ipairs(memory.store_plan(rec, {chests}, items)) do
    steps[#steps + 1] = {action = "insert", item = p.item, count = p.count, x = p.chest.position.x, y = p.chest.position.y, tag = "swap"}
  end
  return steps
end
-- After combat, once it is quiet and the engineer idle: the kit carried and not worn goes back into the `kit` chest and the building
-- items it put away come out again.
local function swap_back(rec, e)
  local d = rec.defense
  local swapped = d.swapped
  if not swapped or game.tick - swapped.tick < 1800 then return false end
  if rec.job or rec.starter or rec.held_order or e.vehicle then return false end
  if #defense.hostile_near(e, 45) > 0 then return false end
  d.swapped = nil
  local steps = {}
  local kit = memory.chests(rec, "kit")
  if #kit > 0 then
    local items = {}
    for _, s in ipairs(e.get_main_inventory().get_contents()) do
      if is_kit(s.name) and H.quality_name(s.quality) == "normal" then items[#items + 1] = {item = s.name, count = s.count} end
    end
    table.sort(items, function(a, b) return a.item < b.item end)
    for _, p in ipairs(memory.store_plan(rec, {kit}, items)) do
      steps[#steps + 1] = {action = "insert", item = p.item, count = p.count, x = p.chest.position.x, y = p.chest.position.y, tag = "swap"}
    end
  end
  -- (Taken back from the chests each was put into, as recorded; a save from before records only the totals: the first build chest.)
  for _, from in ipairs(swapped.from or {}) do
    steps[#steps + 1] = {action = "take", item = from.item, count = from.count, x = from.x, y = from.y, tag = "swap"}
  end
  if not swapped.from then
    local items = sorted.keys(swapped.items)
    for _, item in ipairs(items) do
      for _, st in ipairs(jobs_chests.take_from(memory.chests(rec, "build"), item, swapped.items[item], "swap")) do steps[#steps + 1] = st end
    end
  end
  if #steps == 0 then return false end
  table.sort(steps, function(a, b) if a.action ~= b.action then return a.action == "insert" end return a.item < b.item end)
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "kit", describe = "putting the kit away and taking the building items back"})
  return true
end
-- The raw materials an emergency craft needs: the leaves (items nothing in hand can make) of the recipes of the turret, its
-- ammo, a repair pack and a wall, times `crafts`. Walked through enabled hand recipes, deepest 6.
local function leaves(e, items, crafts)
  local out = {}
  local function expand(name, qty, depth)
    local recipe = e.force.recipes[name]
    if recipe and recipe.enabled and depth < 6 and util.crafted_by(recipe, e.prototype.crafting_categories) then
      local per = 1
      for _, p in ipairs(recipe.products) do if p.name == name then per = p.amount or p.amount_max or 1 end end
      local n = math.ceil(qty / per)
      for _, ing in ipairs(recipe.ingredients) do
        if ing.type == "item" then expand(ing.name, ing.amount * n, depth + 1) end
      end
    else
      out[name] = (out[name] or 0) + qty
    end
  end
  for _, name in ipairs(items) do expand(name, crafts, 0) end
  return out
end
-- The kit as it stands against its targets: one entry per thing, what is held, the target, and where it can come from.
local function inventory(rec, e)
  local t = M.targets(rec)
  local main = e.get_main_inventory()
  local k = {t = t}
  local function entry(name, want) return {item = name, have = name and e.get_item_count(name) or 0, want = want} end
  k.packs = entry(pick(e, arms.items_of_type("repair-tool"), function(n) return prototypes.item[n].speed or 0 end), t.packs)
  k.heals = entry(pick(e, heal_names(), function(n) return threat.heal(n) end), t.heals)
  k.capsules = entry(pick(e, usable_capsules(e), function(n) return thrown_score(n, e) end), t.capsules)
  k.turret = entry(arms.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) end, e), t.turrets)
  k.roboport = entry(pick(e, roboport_items(), roboport_score), 1)
  -- Where lightning strikes, a couple of rods to put up beside itself (storm.lua).
  k.rods = entry(storm.stormy(e.surface) and pick(e, storm.rod_items()) or nil, 2)
  -- (The best robot there is to be had by what it does, not the one already held: held ones count only as available.)
  do
    local best, best_score
    for _, n in ipairs(robot_items()) do
      local recipe = e.force.recipes[n]
      if e.get_item_count(n) > 0 or (recipe and recipe.enabled) then
        local sc = robot_score(n)
        if not best_score or sc > best_score then best, best_score = n, sc end
      end
    end
    k.robots = entry(best, t.robots)
  end
  -- A roboport worn already needs no more.
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local worn_port = false
  if armor.valid_for_read and armor.grid then
    for _, q in ipairs(armor.grid.equipment) do if q.type == "roboport-equipment" then worn_port = true end end
  end
  k.worn_roboport = worn_port
  if worn_port then
    local limit = 0
    for _, q in ipairs(armor.grid.equipment) do if q.type == "roboport-equipment" then limit = limit + robot_limit(q.prototype) end end
    k.robots.want = math.max(t.robots, math.min(limit, ROBOTS_MAX))
  end
  if worn_port then k.roboport.have = 1 end
  if not worn_port and k.roboport.have == 0 then k.robots.want = 0 end
  -- Ammo for the turrets it carries: the best ammo of the turret's category.
  local turret_proto = k.turret.item and prototypes.item[k.turret.item].place_result
  local ammo_name = turret_proto and arms.supply{e = e, holder = main, cats = arms.categories(turret_proto.attack_parameters), force = e.force,
    ap = turret_proto.attack_parameters, turret = turret_proto.name, enemies = {}, at = e.position, recipe = true} or nil -- (held, else what can be made now, else what has a recipe)
  k.turret_ammo = entry(ammo_name, (k.turret.item and t.turrets or 0) * t.turret_ammo)
  -- Everything held beyond what the gun itself is to carry: crafted magazines go straight into a character's ammo slot, so
  -- counting the pack alone saw none and crafted until the plates were gone.
  if ammo_name then
    local have = e.get_item_count(ammo_name)
    local slots = e.get_inventory(defines.inventory.character_ammo)
    for i = 1, #slots do
      if slots[i].valid_for_read and slots[i].name == ammo_name then have = have - math.min(slots[i].count, t.ammo) end
    end
    k.turret_ammo.have = math.max(have, 0)
  end
  local wall = arms.item_for(e.force, "wall", function(n) return e.get_item_count(n) end, e)
  local kit_items = {}
  for _, n in ipairs({k.turret.item, ammo_name, k.packs.item, wall}) do if n then kit_items[#kit_items + 1] = n end end
  k.leaves = {}
  for name, qty in pairs(leaves(e, kit_items, t.crafts)) do
    -- (Items a recipe takes that aren't plain stock: leave those that can't be taken from a chest or made, like fluids, out.)
    if prototypes.item[name] then k.leaves[#k.leaves + 1] = {item = name, have = e.get_item_count(name), want = qty} end
  end
  table.sort(k.leaves, function(a, b) return a.item < b.item end)
  return k
end
local function deficits(k)
  local out = {}
  for _, key in ipairs({"rods", "packs", "turret", "heals", "roboport", "robots", "capsules", "turret_ammo"}) do
    local x = k[key]
    if x.item and x.have < x.want then out[#out + 1] = {key = key, item = x.item, have = x.have, want = x.want} end
  end
  return out
end
-- The state of the kit for status and observe: guns by slot and role, the stock against its target, what is missing and what
-- isn't to be had yet.
function M.summary(rec)
  local e = rec.entity
  if not (e and e.valid) then return nil end
  local k = inventory(rec, e)
  local guns = {}
  for _, s in ipairs(slot_roles(e)) do
    guns[#guns + 1] = {slot = s.slot, gun = s.gun, role = s.role, ammo = s.ammo and (s.ammo .. " x" .. s.count) or "no ammo loaded"}
  end
  local function text(x) return x.item and (x.item .. " " .. x.have .. "/" .. x.want) or nil end
  local stock, not_yet = {}, {}
  for _, pair in ipairs({{"repair packs", k.packs}, {"healing", k.heals}, {"grenades", k.capsules}, {"turrets", k.turret}, {"turret ammo", k.turret_ammo},
    {"construction robots", k.robots}, {"lightning rods", k.rods}}) do
    if pair[2].item then
      if pair[2].want > 0 then stock[#stock + 1] = pair[1] .. ": " .. text(pair[2]) end
    elseif pair[1] ~= "lightning rods" or storm.stormy(e.surface) then
      not_yet[#not_yet + 1] = pair[1]
    end
  end
  local port = k.worn_roboport and "personal roboport worn" or (k.roboport.item and (k.roboport.item .. " in the pack, not fitted") or nil)
  if not port then not_yet[#not_yet + 1] = "personal roboport" end
  local mats = {}
  for _, l in ipairs(k.leaves) do mats[#mats + 1] = l.item .. " " .. l.have .. "/" .. l.want end
  local missing = {}
  for _, d in ipairs(deficits(k)) do missing[#missing + 1] = d.item .. " " .. d.have .. "/" .. d.want end
  for _, l in ipairs(k.leaves) do if l.have < l.want then missing[#missing + 1] = l.item .. " " .. l.have .. "/" .. l.want .. " (raw material)" end end
  return {guns = #guns > 0 and guns or nil, stock = stock, roboport = port, materials = #mats > 0 and mats or nil,
    missing = #missing > 0 and missing or nil, not_yet_available = #not_yet > 0 and not_yet or nil,
    healing = rec.healed and {item = rec.healed.item, restored = rec.healed.amount, seconds_ago = math.floor((game.tick - rec.healed.tick) / 60)} or nil,
    by = "carried and crafted by hand from spare materials; nothing here is automatic production"}
end
-- Takes a missing raw material from the engineer's own chests (steps: take), quietly.
local function restock_from_chests(rec, e, k)
  local steps = {}
  local chests = H.owned(rec, {container = true})
  for _, l in ipairs(k.leaves) do
    if l.want - l.have > 0 then
      for _, st in ipairs(jobs_chests.take_from(chests, l.item, l.want - l.have, "kit")) do
        st.group = #steps + 1
        steps[#steps + 1] = st
      end
    end
  end
  if #steps == 0 then return false end
  while #steps > 6 do table.remove(steps) end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "kit", describe = "restocking my kit from my chests"})
  return true
end
-- Whether enemies are on the engineer (roaming units within 40 tiles; a quiet nest or worm doesn't count): a fetch or a restock toward the
-- chests then leads them to the chests, so none starts. The one test the arm/kit fetch and the vehicle lane's top-ups share.
function M.chased(rec)
  local e = rec.entity
  return e and e.valid and #enemies.near(e.surface, e.force, e.position, 40, enemies.ROAMING_TYPES) > 0 or false
end

-- Items the owner's standing orders name (any order text with the item's name in it): gear kept whatever the loadout says.
local function ordered(rec, name)
  for _, entry in ipairs(rec.memory and rec.memory.entries or {}) do
    if entry.kind == "order" and type(entry.text) == "string" and entry.text:lower():find(name:lower(), 1, true) then return true end
  end
  return false
end
-- The combat gear beyond the loadout's targets, as {item, count}: what surplus() says is no part of it, and what is kept but past its target - ammo
-- past two stacks for each role's gun (the best turret's ammo past what its turrets take), turrets past the target, the best capsule past
-- its target. What the vehicle in use fires, the kit's repair packs and healing, and anything an order names stay.
function M.hoard(rec)
  local e = rec.entity
  local main = e.get_main_inventory()
  local t = M.targets(rec)
  local keep = {}
  local function keep_add(name, n) if name and n > 0 then keep[name] = (keep[name] or 0) + n end end
  local r = roles(e)
  for _, key in ipairs(M.ROLE_KEYS) do
    if r[key] and r[key].ammo then keep_add(r[key].ammo, 2 * prototypes.item[r[key].ammo].stack_size) end
  end
  local turret = arms.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) end, e)
  if turret then
    keep_add(turret, t.turrets)
    local proto = prototypes.item[turret].place_result
    local ammo = proto and arms.pick{holder = e, cats = arms.categories(proto.attack_parameters), force = e.force, ap = proto.attack_parameters,
      turret = proto.name, enemies = {}, e = e, at = e.position}
    keep_add(ammo, t.turrets * t.turret_ammo)
  end
  keep_add(M.best_capsule(e), t.capsules)
  for name in pairs(M.vehicle_ammo(rec)) do keep_add(name, 2 * prototypes.item[name].stack_size) end
  local out, seen = {}, {}
  for _, st in ipairs(M.surplus(rec)) do
    if not ordered(rec, st.item) then out[#out + 1] = st; seen[st.item] = true end
  end
  for _, st in ipairs(main.get_contents()) do
    if not seen[st.name] and keep[st.name] and H.quality_name(st.quality) == "normal" and st.count > keep[st.name] and not ordered(rec, st.name)
      and not taken_on_purpose(rec, st.name) then
      out[#out + 1] = {item = st.name, count = st.count - keep[st.name]}
    end
  end
  table.sort(out, function(a, b) return a.item < b.item end)
  return out
end
local GIVE_BACK_IDLE = 3600      -- ticks idle before gear beyond the loadout goes back
local GIVE_BACK_ATTACK = 5 * 3600 -- ticks since the base was last attacked
local GIVE_BACK_CLEAR = 3 * 3600  -- ticks since a clear was last sent: two clears in a row keep their gear
-- Once the fighting is over (idle for a minute, no enemies within 80 tiles, the base not attacked for five, no clear sent for three), the
-- combat gear beyond the loadout goes into the kit chest in one trip, by the stow job (the put-back rule: M.surplus is its first half).
-- A chest with no room, or no chest known, is said once.
local function give_back_idle(rec, e, d)
  if game.tick - (d.busy_at or 0) < GIVE_BACK_IDLE or game.tick < (d.hoard_next or 0) then return false end
  if d.last and game.tick - d.last.tick < GIVE_BACK_ATTACK then return false end
  if d.clear_target and game.tick - d.clear_target.tick < GIVE_BACK_CLEAR then return false end
  if #defense.hostile_near(e, 80) > 0 then return false end
  d.hoard_next = game.tick + 1800
  local items = M.hoard(rec)
  if #items == 0 then return false end
  local kits = memory.chests(rec, "kit")
  if #kits == 0 then
    if not d.hoard_told then
      d.hoard_told = game.tick
      util.emit(rec.id, "kit_gear_kept", {note = "Gear beyond my loadout is in my pack and no kit chest is known to put it in: tell me which chest is the kit chest.",
        items = #items})
    end
    return false
  end
  -- (What the kit chests take, by the one rule that picks a chest: memory.store_plan.)
  local placed = memory.store_plan(rec, {kits}, items)
  local by = {}
  for _, p in ipairs(placed) do by[p.item] = (by[p.item] or 0) + p.count end
  local room = {}
  for _, st in ipairs(items) do if by[st.item] then room[#room + 1] = {item = st.item, count = by[st.item]} end end
  if #room == 0 then
    if not d.hoard_told then
      d.hoard_told = game.tick
      util.emit(rec.id, "kit_gear_kept", {note = "The kit chests have no room for the gear beyond my loadout; it stays in my pack.", items = #items})
    end
    return false
  end
  d.hoard_told = nil
  local started = M.stow(rec, {items = room, kit = true})
  return started ~= nil
end
local IDLE_SKIPS = 2 -- idle periods skipped while the pack is unchanged
-- What the pass reads of the engineer, as one string: the pack, the gun, ammo and armor slots, the enabled-recipe count is left to the
-- skip limit. Deterministic (the game's own contents order).
local function pack_signature(e)
  local parts = {}
  for _, st in ipairs(e.get_main_inventory().get_contents()) do parts[#parts + 1] = st.name .. ":" .. (st.quality or "") .. ":" .. st.count end
  for _, inv in ipairs({defines.inventory.character_guns, defines.inventory.character_ammo, defines.inventory.character_armor}) do
    for _, st in ipairs(e.get_inventory(inv).get_contents()) do parts[#parts + 1] = st.name .. ":" .. st.count end
  end
  return table.concat(parts, "|")
end
-- One pass while idle: armor, grid, slot guns and ammo (defense.arm, from spare materials), the role guns, then the stock, taking
-- raw materials from chests first and crafting one missing thing from spare materials.
function M.tick(rec, e)
  local d = rec.defense or {}
  rec.defense = d
  if d.kit_on == false then return end
  if swap_back(rec, e) then return end
  -- On once there is something to defend with (a turret item held or its recipe enabled), or once the engineer was told to defend or
  -- was attacked (defense.lua turns it on); before that the early game is left alone.
  if d.kit_on == nil then
    local has = arms.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) end, e)
    if not has then return end
  end
  if rec.job or rec.starter or rec.held_order or rec.crafting or e.crafting_queue_size > 0 or e.vehicle then d.busy_at = game.tick return end
  if game.tick < (d.kit_next or 0) then return end
  d.kit_next = game.tick + PERIOD
  -- A pass that changed nothing (the pack, guns, ammo and armor the same before as after) is not repeated on the same pack for
  -- IDLE_SKIPS periods: the arm, fill and stock work costs several ms and would find the same. A change of the pack runs it at once.
  local sig = pack_signature(e)
  if d.kit_idle and d.kit_idle.sig == sig and d.kit_idle.skips < IDLE_SKIPS and game.tick >= d.kit_idle.tick then
    d.kit_idle.skips = d.kit_idle.skips + 1
    return
  end
  d.kit_idle = nil
  if give_back_idle(rec, e, d) then return end
  local t = M.targets(rec)
  defense.arm(rec, {surplus = true, quiet = true})
  fill_guns(rec, e, t)
  local k = inventory(rec, e)
  if restock_from_chests(rec, e, k) then return end
  for _, def in ipairs(deficits(k)) do
    local name = def.item
    local recipe = e.force.recipes[name]
    -- (A roboport item is fitted by arm's grid pass; robots are made only with a roboport worn or held.)
    if recipe and recipe.enabled and H.can_craft(e, name) and H.surplus_ok(rec, name) then
      -- (A few at a time: a long queue would keep the kit, and the engineer's hands, busy for minutes.)
      local n = math.max(1, math.min(def.want - def.have, e.get_craftable_count(name) - 1, 5))
      if H.craft(rec, name, n, true, "kit") > 0 then return end
    end
  end
  if not rec.job and not rec.crafting and e.crafting_queue_size == 0 and pack_signature(e) == sig then
    d.kit_idle = {sig = sig, tick = game.tick, skips = 0}
  end
end
-- The standing kit is on for every engineer once a turret can be had (`kit_on = false` in rec.defense turns it off); a call to the defense
-- tools or an attack turns it on whatever the research.
function M.enable(rec)
  rec.defense = rec.defense or {}
  rec.defense.kit_on = true
end
-- One line for observe: the guns by role, and what the kit lacks.
function M.line(rec)
  local s = M.summary(rec)
  if not s then return nil end
  local guns = {}
  for _, g in ipairs(s.guns or {}) do guns[#guns + 1] = g.gun .. " (" .. g.role .. ", " .. g.ammo .. ")" end
  return {guns = #guns > 0 and guns or nil, missing = s.missing, not_yet_available = s.not_yet_available}
end

return M
