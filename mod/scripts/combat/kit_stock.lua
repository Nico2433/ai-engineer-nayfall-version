-- Kit stock: targets that grow with research, the kit chests, stowing and swapping, the fetch plan, summary and the tick.
-- (A part of scripts.combat.kit: same module table, see kit.lua.)
local steps_job = require("scripts.core.steps")
local util = require("scripts.core.util")
local gui = require("scripts.ui.gui")
local gone = require("scripts.core.gone")
local crafts = require("scripts.crew.crafts")
local gear_swap = require("scripts.crew.gear_swap")
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
local enemies = require("scripts.core.enemies")
local containers = require("scripts.core.containers")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local arms = require("scripts.knowledge.arms")
local storm = require("scripts.combat.storm")
local memory = require("scripts.crew.memory")
local jobs_chests = require("scripts.job.jobs_chests")
local base_supply = require("scripts.job.base_supply")
local supply = require("scripts.job.supply")
local defense_equipment = require("scripts.combat.defense_equipment")
local marks = require("scripts.crew.marks")
local left_pack = require("scripts.crew.left_pack")
local H = defense.h
local M = require("scripts.combat.kit_shared")
local kit_roles = require("scripts.combat.kit_roles")
local gunproto = require("scripts.core.gun_proto")
local how_near = require("scripts.knowledge.calm")
local gear = require("scripts.combat.gear")
local stopped = require("scripts.crew.stopped")
local make_gun = kit_roles.make_gun
local heal_names = kit_roles.heal_names
local is_kit = kit_roles.is_kit
local pick = kit_roles.pick
local roboport_items = kit_roles.roboport_items
local robot_items = kit_roles.robot_items
local robot_limit = kit_roles.robot_limit
local roboport_score = kit_roles.roboport_score
local robot_score = kit_roles.robot_score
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
-- so after a respawn, with no ping this request, arm still finds it. Returns a sentence for the owner, or nil. A chest they gave a role
-- keeps it. (Its gear chests are the pinged ones and those with a role - jobs.allowed_chests -, so one without a role was pinged; what supply
-- brought from elsewhere, `step`, makes no kit chest.)
function M.remember_kit_chest(rec, wants)
  if memory.chest(rec, "kit") then return nil end
  local by, at, best, best_n = {}, {}, nil, 0
  for _, w in ipairs(wants) do
    if not w.step then by[w.unit] = (by[w.unit] or 0) + 1; at[w.unit] = {x = w.x, y = w.y} end
  end
  -- Most wants, then the lowest unit number (pairs order must not decide it).
  for unit, n in pairs(by) do if n > best_n or (n == best_n and best and unit < best) then best, best_n = unit, n end end
  local chest
  if best then
    for _, c in ipairs(rec.entity.surface.find_entities_filtered{position = at[best], radius = 0.6, type = containers.CHEST_TYPES}) do
      if c.unit_number == best and not containers.hands_off(c) then chest = c end
    end
  end
  if not (chest and chest.valid) or memory.role_of(rec, chest) then return nil end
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
local function surplus(rec, feeds)
  local e = rec.entity
  local main = e.get_main_inventory()
  -- The ammo categories something it holds fires.
  local fired = {}
  local guns = e.get_inventory(defines.inventory.character_guns)
  for i = 1, #guns do
    if guns[i].valid_for_read then for c in pairs(arms.categories(gunproto.attack(guns[i].prototype))) do fired[c] = true end end
  end
  for _, s in ipairs(main.get_contents()) do
    local placed = prototypes.item[s.name].place_result
    local okp, ap = pcall(function() return placed and gunproto.attack(placed) end)
    if placed and okp and ap and ap.ammo_categories then for c in pairs(arms.categories(ap)) do fired[c] = true end end
  end
  -- The ammo the plan keeps: what is loaded in the guns, the best of each role's gun, what the vehicle arm equips fires, and the best for
  -- each turret held (arms.pick, the one choice): the rest of a kind a gun or turret fires - the weaker magazines left from before - goes back too.
  local keep_ammo = {}
  for name in pairs(feeds or {}) do keep_ammo[name] = true end
  do
    local slots = e.get_inventory(defines.inventory.character_ammo)
    for i = 1, #slots do if slots[i].valid_for_read then keep_ammo[slots[i].name] = true end end
    local foes = defense.foes(rec)
    local r = gear.roles(e, nil, foes)
    for _, key in ipairs(gear.ROLE_KEYS) do
      for _, k in ipairs(r[key] and r[key].ammo and gear.feed_gun(e, r[key], nil, nil, foes) or {}) do keep_ammo[k.ammo] = true end
    end
    for name in pairs(M.vehicle_ammo(rec)) do
      keep_ammo[name] = true
      fired[prototypes.item[name].ammo_category.name] = true
    end
    for _, s in ipairs(main.get_contents()) do
      local placed = prototypes.item[s.name].place_result
      local okp, ap = pcall(function() return placed and gunproto.attack(placed) end)
      if placed and okp and ap and ap.ammo_categories and placed.type == "ammo-turret" then
        local best = arms.pick{holder = e, cats = arms.categories(ap), force = e.force, ap = ap, turret = placed.name, enemies = {}, e = e, at = e.position}
        local t = M.targets(rec)
        for _, k in ipairs(gear.feed_turrets(e, placed, best, t.turrets * t.turret_ammo)) do keep_ammo[k.ammo] = true end
      end
    end
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local grid = armor.valid_for_read and armor.grid
  local best_capsule = M.best_capsule(e)
  -- Grid pieces the worn grid's free cells could still take stay (once it has the generator or robots they need), no more than that.
  local free = grid and grid.width * grid.height or 0
  for _, q in ipairs(grid and grid.equipment or {}) do free = free - q.shape.width * q.shape.height end
  local steps, lifted = {}, gear_swap.lifted(rec)
  for _, s in ipairs(main.get_contents()) do
    local it = prototypes.item[s.name]
    local back = math.min(s.count, lifted[s.name] or 0)
    if back > 0 then lifted[s.name] = lifted[s.name] - back end
    local drop, count = false, s.count - back
    if it.type == "gun" or it.type == "armor" then drop = true
    elseif it.place_as_equipment_result then
      local eq = it.place_as_equipment_result
      if grid and defense_equipment.KINDS[eq.type] and defense_equipment.has_room(grid, eq) then
        local cells = eq.shape.width * eq.shape.height
        local keep = math.min(count, math.floor(free / cells))
        free, count = free - keep * cells, count - keep
      end
      drop = count > 0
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
    if drop and count > 0 and not taken_on_purpose(rec, s.name) then
      local quality = H.quality_name(s.quality)
      steps[#steps + 1] = {item = s.name, count = count, quality = quality ~= "normal" and quality or nil}
    end
  end
  return steps
end
function M.surplus(rec, feeds) return handcraft.look(rec.entity, surplus, rec, feeds) end
-- Where the pack's spare gear goes, as steps: {{item, count}} through memory.store_plan over the tiers (`args.kit`: the kit chests first),
-- the owner's storage chests, the chests at a ping, else (none of those exist) the nearest chests of its own. Returns the steps, what no
-- chest took, and who took it ("the kit chest", ...).
local function put_away(rec, items, tiers, tag)
  local placed, left = memory.store_plan(rec, tiers, items)
  local steps = {}
  for _, p in ipairs(placed) do
    if #steps < steps_job.MAX then
      steps[#steps + 1] = {action = "insert", item = p.item, count = p.count, quality = p.quality, x = p.chest.position.x, y = p.chest.position.y,
        tag = tag, bundle = #steps + 1}
    end
  end
  return steps, left
end
function M.stow(rec, args)
  local e = rec.entity
  local first = args.first and args.first[1] and args.first -- (what was borrowed: the chest it came from before any)
  local tiers, why = {first or nil}, {first and "the chest I borrowed it from" or nil}
  -- (`args.kit`: the idle give-back of what is beyond the loadout goes to the kit chests first.)
  if args.kit and #memory.chests(rec, "kit") > 0 then tiers[#tiers + 1], why[#why + 1] = memory.chests(rec, "kit"), "the kit chest" end
  if #memory.chests(rec, "storage") > 0 then tiers[#tiers + 1], why[#why + 1] = memory.chests(rec, "storage"), "your storage chest" end
  local allowed = jobs.allowed_chests(rec, nil, nil, true)
  if #allowed > 0 then tiers[#tiers + 1], why[#why + 1] = allowed, "the chest you pointed at" end
  if #tiers == (first and 1 or 0) then
    local near = e.surface.find_entities_filtered{position = e.position, radius = 40, force = e.force, type = containers.CHEST_TYPES}
    table.sort(near, function(a, b) return util.distance(a.position, e.position) < util.distance(b.position, e.position) end)
    local res = base_supply.reservations(e.surface)
    for i = #near, 1, -1 do if not jobs_chests.may_name(rec, near[i], res) then table.remove(near, i) end end
    if near[1] then tiers[#tiers + 1], why[#why + 1] = near, "the nearest chest of yours" end
  end
  if #tiers == 0 then if args.first then return {} end util.fail("No chest to store things in: none designated as storage, none pinged and none of yours within 40 tiles") end
  local items = {}
  for _, s in ipairs(args.items or M.surplus(rec)) do items[#items + 1] = {item = s.item, count = s.count, quality = s.quality} end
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
  local said = {}; for i, st in ipairs(steps) do if i <= 6 then said[#said + 1] = st.item .. " x" .. st.count end end
  local into = why[1]
  local started = jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = args.kit and "kit" or nil,
    describe = (first and "putting back what I borrowed, into " or args.kit and "putting the gear beyond my loadout back in " or "storing what I don't need in ") .. into .. " at " ..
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
-- After combat, once it is quiet and the engineer idle: the gear past the loadout (M.hoard: not the stock it keeps, nor what an order
-- names or it was told to take) goes into the `kit` chest and the building items it put away come out again.
local function swap_back(rec, e)
  local d = rec.defense
  local swapped = d.swapped
  if not swapped or game.tick - swapped.tick < 1800 or stopped.holds(rec, "kit") then return false end
  if not jobs.may_break(rec, "kit_pass") then return false end
  if how_near.at(e, "gear") then return false end
  d.swapped = nil
  local steps = {}
  local kit = memory.chests(rec, "kit")
  if #kit > 0 then
    for _, p in ipairs(memory.store_plan(rec, {kit}, M.hoard(rec))) do
      steps[#steps + 1] = {action = "insert", item = p.item, count = p.count, quality = p.quality, x = p.chest.position.x, y = p.chest.position.y, tag = "swap"}
    end
  end
  -- (Taken back from the chests each was put into, as recorded; a save from before records only the totals: the first build chest.)
  for _, from in ipairs(swapped.from or {}) do
    steps[#steps + 1] = {action = "take", item = from.item, count = from.count, x = from.x, y = from.y, tag = "swap", owes = from}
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
  rec.job.owed = {swapped = swapped}
  return true
end
-- The raw materials an emergency craft needs: the leaves (items nothing in hand can make) of the recipes of the turret, its
-- ammo, a repair pack and a wall, times `crafts`. Walked through enabled hand recipes, deepest 6.
local function leaves(e, items, crafts)
  local list = {}
  for _, name in ipairs(items) do list[#list + 1] = {name, crafts} end
  return handcraft.expand(e, list, {fresh = true, depth = 6}).raw
end
-- The kit as it stands against its targets: one entry per thing, what is held, the target, and where it can come from.
local function read_stock(rec, e)
  local t = M.targets(rec)
  local main = e.get_main_inventory()
  local k = {t = t}
  local function entry(name, want) return {item = name, have = name and e.get_item_count(name) or 0, want = want} end
  k.packs = entry(pick(e, arms.items_of_type("repair-tool"), function(n) return prototypes.item[n].speed or 0 end), t.packs)
  k.heals = entry(pick(e, heal_names(), function(n) return threat.heal(n) end), t.heals)
  local read = {}
  k.capsules = entry(pick(e, usable_capsules(e), function(n) return thrown_score(n, e, read) end), t.capsules)
  k.turret = entry(arms.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) end, e), t.turrets)
  k.roboport = entry(pick(e, roboport_items(), roboport_score), 1)
  -- Where lightning strikes, a couple of rods to put up beside itself (storm.lua).
  k.rods = entry(storm.kit_rod(e), storm.KIT_RODS)
  -- (The best robot there is to be had by what it does, not the one already held: held ones count only as available.)
  do
    local best, best_score
    for _, n in ipairs(robot_items()) do
      local recipe = handcraft.enabled_for(e.force, n)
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
  local ammo_name = turret_proto and arms.supply{e = e, holder = main, cats = arms.categories(gunproto.attack(turret_proto)), force = e.force,
    ap = gunproto.attack(turret_proto), turret = turret_proto.name, enemies = {}, at = e.position, recipe = true} or nil -- (held, else what can be made now, else what has a recipe)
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
local function inventory(rec, e) return handcraft.look(e, read_stock, rec, e) end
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
-- Takes what the stock lacks, and the raw materials it is made of, from where supply finds them, quietly. (Not out of the gear chests: what
-- lies there is for arming; and nothing far off: a long walk is an order's.)
local RESTOCKED = {rods = true, packs = true, turret = true, heals = true, capsules = true, turret_ammo = true} -- (robots go with a roboport, fitted by arm)
local function restock(rec, k)
  if stopped.holds(rec, "kit") then return false end
  local steps, unread = {}, false
  local function add(x)
    if x.have >= x.want then return end
    -- (Not read yet: the pass ends here, nothing made and nothing rested, and the next one looks again.)
    if unread or not supply.look_over(rec) then unread = true return end
    local n = #steps
    supply.take_steps(rec, x.item, x.want - x.have, steps, {row = "gear_near"})
    for i = n + 1, #steps do steps[i].tag, steps[i].bundle = "kit", i end
  end
  for _, x in ipairs(deficits(k)) do if RESTOCKED[x.key] then add(x) end end
  for _, l in ipairs(k.leaves) do add(l) end
  if unread then return true end
  if #steps == 0 then return false end
  while #steps > 6 do table.remove(steps) end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "kit", describe = "restocking my kit"})
  return true
end
local LEFT_AGAIN = 3600 -- ticks before a pack whose chests couldn't be gone to is looked at again
-- Its own pack, left in chests here before a trip (crew/left_pack.lua): what of it the loadout and the kit's stock want (fetch_plan's say, and the
-- raw materials), it takes back before it makes or gathers any new. The rest stays where it lies.
function M.fetch_left(rec)
  local e, left = rec.entity, rec.pack_left
  if not (left and e and e.valid) or game.tick < (left.next or 0) or stopped.holds(rec, "kit") or not jobs.may_break(rec, "pack") or M.chased(rec) then return false end
  local raw, chests = {}, {}
  for _, l in ipairs(inventory(rec, e).leaves) do if l.have < l.want then raw[l.item] = l.want - l.have end end
  for _, c in ipairs(left_pack.here(rec)) do
    for item in pairs(c.items) do
      if raw[item] or is_kit(item) or storm.is_rod(item) then chests[#chests + 1] = c break end
    end
  end
  local steps, unsafe = {}, {}
  local function add(item, count, x, y, unit)
    local at = x .. "," .. y
    if unsafe[at] == nil then unsafe[at] = not how_near.may(e, {x = x, y = y}, "trip").go end
    if not unsafe[at] then steps[#steps + 1] = {action = "take", item = item, count = count, x = x, y = y, tag = "kit", expect_unit = unit, bundle = #steps + 1} end
  end
  local wants = #chests > 0 and M.fetch_plan(rec, nil, nil, chests) or {}
  for _, w in ipairs(wants) do add(w.item, w.count, w.x, w.y, w.unit) raw[w.item] = nil end
  for _, item in ipairs(sorted.keys(raw)) do
    for _, st in ipairs(jobs_chests.take_from(chests, item, raw[item], "kit")) do add(item, st.count, st.x, st.y) end
  end
  left.fresh = next(unsafe) and #steps == 0 or nil
  left.next = left.fresh and game.tick + LEFT_AGAIN or nil
  if #steps == 0 then return false end
  jobs.start(rec, "steps", {steps = steps, tolerant = true, defense = "kit", describe = "taking my gear back from the chests I left it in"})
  return true
end
-- Back where it left its pack: that first, before keep-busy decides anything.
function M.back()
  util.each_engineer("the kit's pack fetch", function(rec)
    if rec.pack_left and rec.pack_left.fresh then M.fetch_left(rec) end
  end)
end
-- Whether enemies are on the engineer (roaming units within CHASE_RADIUS; a quiet nest or worm doesn't count): a fetch or a restock toward the
-- chests then leads them to the chests, so none starts. The one test the arm/kit fetch and the vehicle lane's top-ups share.
M.CHASE_RADIUS = how_near.chase
function M.chased(rec)
  local e = rec.entity
  return e and e.valid and how_near.at(e, "chase", enemies.ROAMING_TYPES) or false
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
local function hoard(rec)
  local e = rec.entity
  local main = e.get_main_inventory()
  local t = M.targets(rec)
  local keep = {}
  local function keep_add(name, n) if name and n > 0 then keep[name] = (keep[name] or 0) + n end end
  local foes = defense.foes(rec)
  local r = gear.roles(e, nil, foes)
  for _, key in ipairs(gear.ROLE_KEYS) do
    for _, k in ipairs(r[key] and r[key].ammo and gear.feed_gun(e, r[key], nil, nil, foes) or {}) do keep_add(k.ammo, k.count) end
  end
  local turret = arms.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) end, e)
  if turret then
    keep_add(turret, t.turrets)
    local proto = prototypes.item[turret].place_result
    local ammo = proto and arms.pick{holder = e, cats = arms.categories(gunproto.attack(proto)), force = e.force, ap = gunproto.attack(proto),
      turret = proto.name, enemies = {}, e = e, at = e.position}
    for _, k in ipairs(proto and gear.feed_turrets(e, proto, ammo, t.turrets * t.turret_ammo) or {}) do keep_add(k.ammo, k.count) end
  end
  keep_add(M.best_capsule(e), t.capsules)
  for name in pairs(M.vehicle_ammo(rec)) do keep_add(name, 2 * prototypes.item[name].stack_size) end
  local out, seen = {}, {}
  for _, st in ipairs(M.surplus(rec)) do
    if not ordered(rec, st.item) then out[#out + 1] = st; seen[st.item] = seen[st.item] or not st.quality end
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
function M.hoard(rec) return handcraft.look(rec.entity, hoard, rec) end
local GIVE_BACK_IDLE = 3600      -- ticks idle before gear beyond the loadout goes back
local GIVE_BACK_ATTACK = 5 * 3600 -- ticks since the base was last attacked
local GIVE_BACK_CLEAR = 3 * 3600  -- ticks since a clear was last sent: two clears in a row keep their gear
-- Once the fighting is over (idle for a minute, no enemies within 80 tiles, the base not attacked for five, no clear sent for three), the
-- combat gear beyond the loadout goes into the kit chest in one trip, by the stow job (the put-back rule: M.surplus is its first half).
-- A chest with no room, or no chest known, is said once.
-- The first tick the give-back may look, by its own clocks (enemies near aside).
local function give_back_due(d)
  return math.max((d.busy_at or 0) + GIVE_BACK_IDLE, d.hoard_next or 0, d.last and d.last.tick + GIVE_BACK_ATTACK or 0,
    d.clear_target and d.clear_target.tick + GIVE_BACK_CLEAR or 0)
end
-- Gear it can't put away, said once: in the window, and to the model as read there.
local function kept(rec, d, line, note, items, asks)
  if d.hoard_told then return end
  d.hoard_told = game.tick
  gui.tell(rec, line, asks)
  util.emit(rec.id, "kit_gear_kept", {note = note, items = items, told_owner = true})
end
local function give_back_idle(rec, e, d)
  if game.tick < give_back_due(d) or stopped.holds(rec, "kit") or how_near.at(e, "give_back") then return false end
  d.hoard_next, d.hoard_looked = game.tick + 1800, game.tick
  local items = M.hoard(rec)
  if #items == 0 then return false end
  local kits = memory.chests(rec, "kit")
  if #kits == 0 then
    kept(rec, d, {"ai-engineer-chat.gear-no-chest"}, "Gear beyond my loadout is in my pack and no kit chest is known to put it in: tell me which chest is the kit chest.", #items, true)
    return false
  end
  -- (What the kit chests take, by the one rule that picks a chest: memory.store_plan.)
  local placed = memory.store_plan(rec, {kits}, items)
  local by = {}
  for _, p in ipairs(placed) do
    by[p.item] = by[p.item] or {}
    by[p.item][p.quality or "normal"] = (by[p.item][p.quality or "normal"] or 0) + p.count
  end
  local room = {}
  for _, st in ipairs(items) do
    local n = by[st.item] and by[st.item][st.quality or "normal"]
    if n then room[#room + 1] = {item = st.item, count = n, quality = st.quality} end
  end
  if #room == 0 then
    kept(rec, d, {"ai-engineer-chat.gear-no-room"}, "The kit chests have no room for the gear beyond my loadout; it stays in my pack.", #items)
    return false
  end
  d.hoard_told = nil
  local started = M.stow(rec, {items = room, kit = true})
  return started ~= nil
end
-- What stands against it where it would arm for (arms.pick and the armor choice go by it): the kinds, and how many of each to the nearest
-- doubling. Read every FOES_TICKS (a search of the surface), enemies coming close are seen at every look (any_hostile).
local FOES_TICKS = 900
local function foes(rec, e, d)
  local seen = d.kit_foes
  if not seen or game.tick - seen.tick >= FOES_TICKS or game.tick < seen.tick or seen.surface ~= e.surface.index then
    local parts = {}
    local at = defense.arm_target(rec, {})
    for _, en in ipairs(threat.enemies(e.surface, e.force, at, threat.ARMING)) do
      local n, step = en.weight, 0
      while n >= 1 do n, step = n / 2, step + 1 end
      parts[#parts + 1] = en.name .. step
    end
    seen = {tick = game.tick, surface = e.surface.index, text = table.concat(parts, ",")}
    d.kit_foes = seen
  end
  return seen.text
end
local function contents(parts, inventory)
  for _, st in ipairs(inventory and inventory.get_contents() or {}) do parts[#parts + 1] = st.name .. ":" .. (st.quality or "") .. ":" .. st.count end
  parts[#parts + 1] = "/"
end
local function equipment(parts, grid)
  for _, q in ipairs(grid and grid.equipment or {}) do parts[#parts + 1] = q.name .. ":" .. q.quality.name end
  parts[#parts + 1] = "/"
end
-- What a pass reads, as one string (the game's own orders: the same on every peer): the pack, trash, gun, ammo and armor slots, the armor's
-- grid, the vehicles at hand, the force's research, where it is, the enemies, attacks, the clear and the owner's ping it arms for, its chests'
-- roles and (when they were full) their room, the orders and takes that keep gear, and what decides whether it may craft.
local function signature(rec, e, d)
  local parts = {}
  for _, inv in ipairs({"character_main", "character_trash", "character_guns", "character_ammo", "character_armor"}) do
    contents(parts, e.get_inventory(defines.inventory[inv]))
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  equipment(parts, armor.valid_for_read and armor.grid)
  for _, v in ipairs(defense_equipment.vehicles_near(rec)) do
    parts[#parts + 1] = v.unit_number
    contents(parts, v.get_fuel_inventory())
    contents(parts, v.get_inventory(v.type == "car" and defines.inventory.car_ammo or defines.inventory.spider_ammo))
    equipment(parts, v.grid)
  end
  for _, role in ipairs({"kit", "storage", "build"}) do
    for _, c in ipairs(memory.chests(rec, role)) do
      parts[#parts + 1] = role .. c.unit_number
      if d.hoard_told and role == "kit" then
        local inv = c.get_inventory(defines.inventory.chest)
        parts[#parts + 1] = inv and inv.count_empty_stacks() or 0
      end
    end
  end
  for _, entry in ipairs(rec.memory and rec.memory.entries or {}) do
    if entry.kind == "order" then parts[#parts + 1] = tostring(entry.text) end
  end
  local taken = 0
  for name in pairs(d.taken or {}) do if taken_on_purpose(rec, name) then taken = taken + 1 end end
  local ping = marks.current(rec.id)[1]
  local p = e.position
  for _, v in ipairs({(storage.research_rev or {})[e.force.index] or 0, e.surface.index, math.floor(p.x / 32), math.floor(p.y / 32),
      how_near.at(e, "gear") and 1 or 0, e.is_flying and 1 or 0, foes(rec, e, d), taken, d.last and d.last.tick or 0, d.clear_target and d.clear_target.tick or 0,
      ping and (ping.x .. "," .. ping.y) or "", d.low and 1 or 0, d.short and 1 or 0,
      jobs.saving_plates and jobs.saving_plates(rec) and 1 or 0, crafts.trip(rec) and 1 or 0, stopped.holds(rec, "kit") and 1 or 0}) do
    parts[#parts + 1] = tostring(v)
  end
  return table.concat(parts, "|")
end
-- How many of what the last pass lacked the engineer's own chests hold now: more of it is worth another pass (`restock`).
local function in_own_chests(rec, lacking)
  local n = 0
  if lacking[1] then
    for _, chest in ipairs(H.owned(rec, {container = true})) do
      for _, item in ipairs(lacking) do n = n + chest.get_item_count(item) end
    end
  end
  return n
end
-- A pass that changed nothing is not repeated until something it reads changes, the give-back falls due, or (for what is read nowhere
-- above: a recipe another mod enables by script) this long has passed.
local REFRESH = 5 * 3600
-- The parts of one pass, one a tick (together they cost tens of ms with many mods). Each returns true to end the pass there.
local STAGES = {
  function(rec) M.targets(rec) end, -- (every five minutes it goes through all technologies)
  function(rec, e, d, run)
    run.hoard = d.hoard_looked
    return give_back_idle(rec, e, d)
  end,
  function(rec)
    return M.fetch_left(rec)
  end,
  function(rec)
    defense.arm(rec, {surplus = true, quiet = true, unread = true})
  end,
  function(rec, e)
    make_gun(rec, e)
  end,
  function(rec, e, d, run)
    local k = inventory(rec, e)
    if restock(rec, k) then return true end
    for _, def in ipairs(deficits(k)) do
      local name = def.item
      local recipe = handcraft.enabled_for(e.force, name)
      -- (A roboport item is fitted by arm's grid pass; robots are made only with a roboport worn or held.)
      -- (Rods keep it alive here: made as soon as they can be, the last set of materials too, but never of what is somebody else's.)
      local may = def.key == "rods" or H.surplus_ok(rec, name)
      if recipe and recipe.enabled and H.can_craft(e, name) and may then
        -- (A few at a time: a long queue would keep the kit, and the engineer's hands, busy for minutes.)
        local n = crafts.spare(rec, name, math.max(1, math.min(def.want - def.have, handcraft.count(e, name) - (def.key == "rods" and 0 or 1), 5)))
        if n > 0 and H.craft(rec, name, n, true, "kit") > 0 then return true end
      end
    end
    if not rec.job and not crafts.busy(rec) and signature(rec, e, d) == run.sig then
      local lacking = {}
      for _, x in ipairs(deficits(k)) do if RESTOCKED[x.key] then lacking[#lacking + 1] = x.item end end
      for _, l in ipairs(k.leaves) do if l.have < l.want then lacking[#lacking + 1] = l.item end end
      -- (The give-back looked at these same things and left them: only when its clocks or the enemies kept it from looking is it due again.)
      local due = d.hoard_looked == run.hoard and math.max(give_back_due(d), game.tick + 1800) or nil
      d.kit_idle = {sig = run.sig, tick = game.tick, lacking = lacking, stock = in_own_chests(rec, lacking), due = due}
    end
    return true
  end,
}
-- Runs the next part of the pass under way. Dropped when the engineer got something else to do in between (the next pass starts over).
local function step(rec)
  local d = rec.defense
  local run, e = d.kit_run, rec.entity
  run.tick = game.tick
  if not (e and e.valid) or e.unit_number ~= run.unit or e.surface.index ~= run.surface or not jobs.may_break(rec, "kit_pass") then
    d.kit_run = nil
    return
  end
  local stage = STAGES[run.stage]
  run.stage = run.stage + 1
  if not stage or stage(rec, e, d, run) then d.kit_run = nil end
end
-- Every tick: one part of one engineer's pass, when one is under way.
function M.step_all()
  util.each_engineer("the kit pass", function(rec)
    local d = rec.defense
    if d and d.kit_run and d.kit_run.tick < game.tick then
      step(rec)
      return true
    end
  end)
end
-- After a change of mods: the pass under way and what the last one lacked are made again, and what was taken or put away of things that
-- are gone is forgotten.
function M.forget_missing()
  for _, id in ipairs(util.engineer_order()) do
    local d = storage.engineers[id].defense
    if d then
      d.kit_run, d.kit_idle = nil, nil
      gone.drop_keys(d.taken)
      local swapped = d.swapped
      if swapped then
        gone.drop_keys(swapped.items)
        for i = #(swapped.from or {}), 1, -1 do
          if gone.is(swapped.from[i].item) then table.remove(swapped.from, i) end
        end
      end
    end
  end
end
-- One pass while idle: armor, grid, slot guns and ammo (defense.arm, from spare materials), the role guns, then the stock, taking
-- raw materials from chests first and crafting one missing thing from spare materials.
function M.tick(rec, e)
  local d = rec.defense or {}
  rec.defense = d
  if d.lent and M.return_lent(rec, e, d) then return end -- (a job's loan, not the kit's: whatever the setting)
  if d.kit_on == false then return end
  if swap_back(rec, e) then return end
  -- On once there is something to defend with (a turret item held or its recipe enabled), a rod to be had where lightning
  -- strikes, or once the engineer was told to defend or
  -- was attacked (defense.lua turns it on); before that the early game is left alone.
  if d.kit_on == nil then
    if not (arms.available(e.force, "ammo-turret", function(n) return e.get_item_count(n) end) or storm.kit_rod(e)) then return end
  end
  local may, waits = jobs.may_break(rec, "kit")
  if not may then
    -- (One that only waits its turn hasn't been busy.)
    if waits ~= "waits" then d.busy_at = game.tick end
    return
  end
  if d.kit_run or game.tick < (d.kit_next or 0) then return end
  d.kit_next = game.tick + PERIOD
  local sig = signature(rec, e, d)
  local idle = d.kit_idle
  if idle and idle.sig == sig and game.tick >= idle.tick and game.tick - idle.tick < REFRESH and not (idle.due and game.tick >= idle.due)
      and in_own_chests(rec, idle.lacking or {}) == idle.stock then
    return
  end
  d.kit_idle = nil
  d.kit_run = {stage = 1, sig = sig, tick = game.tick, unit = e.unit_number, surface = e.surface.index} -- (step_all, from the next tick)
end
-- One line for observe: the guns by role, and what the kit lacks.
function M.line(rec)
  local s = M.summary(rec)
  if not s then return nil end
  local guns = {}
  for _, g in ipairs(s.guns or {}) do guns[#guns + 1] = g.gun .. " (" .. g.role .. ", " .. g.ammo .. ")" end
  return {guns = #guns > 0 and guns or nil, missing = s.missing, not_yet_available = s.not_yet_available, my_pack_left_here = left_pack.text(rec)}
end

return M
