-- Kit fetch: the chests arm may take from and the plan of what it takes (`fetch_plan`), which chests it visits (memory.take_order).
-- (A part of scripts.combat.kit: same module table, see kit.lua.)
local enemies = require("scripts.core.enemies")
local jobs = require("scripts.job.jobs")
local threat = require("scripts.combat.threat")
local defense = require("scripts.combat.defense")
local arms = require("scripts.combat.arms")
local memory = require("scripts.crew.memory")
local H = defense.h
local M = require("scripts.combat.kit_shared")
local kit_roles = require("scripts.combat.kit_roles")
local heal_names = kit_roles.heal_names
local robot_items = kit_roles.robot_items
local robot_limit = kit_roles.robot_limit
local robot_score = kit_roles.robot_score
local roles = kit_roles.roles
local thrown_score = kit_roles.thrown_score
local usable_capsules = kit_roles.usable_capsules
local ROBOTS_MAX = kit_roles.ROBOTS_MAX
-- The chests arm may take from: the remembered kit chests first (the gear is kept there, wherever they are), then jobs.allowed_chests (the
-- owner's role chests and every container within a few tiles of a spot pinged in this request: the several chests at one ping all count).
local function chests_near(rec)
  local out, seen = {}, {}
  local function add(c)
    if c and c.valid and c.unit_number and not seen[c.unit_number] then seen[c.unit_number] = true; out[#out + 1] = c end
  end
  for _, c in ipairs(memory.chests(rec, "kit")) do add(c) end
  for _, c in ipairs(jobs.allowed_chests(rec, nil, nil, true)) do add(c) end
  return out
end
M.chests_near = chests_near
-- The chests remembered as the kit chest (the whole group), for the turret upkeep to take ammo from when the pack is short.
function M.kit_chests(rec)
  return memory.chests(rec, "kit")
end
-- What `arm` takes from the chests for its loadout: {item, count, x, y, unit} per chest, in walking order. The best armor, the
-- equipment its grid plan wants, a gun and a couple of stacks of ammo per role, and the kit's stock (turrets, ammo, repairs...).
-- `more`: {turrets, turret_ammo} a job wants beyond the standing stock (`clear`).
function M.fetch_plan(rec, more)
  local e = rec.entity
  local main = e.get_main_inventory()
  local chests = chests_near(rec)
  local total = {}
  for _, c in ipairs(chests) do
    for _, s in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do
      if H.quality_name(s.quality) == "normal" then total[s.name] = (total[s.name] or 0) + s.count end
    end
  end
  if not next(total) then return {} end
  local function stock(name) return total[name] or 0 end
  local function has(name) return e.get_item_count(name) > 0 or stock(name) > 0 end
  local want, order = {}, {}
  -- (What fits in the pack: its empty slots, less a few kept free, each item taking the slots its count needs; the first things asked for
  -- - armor, grid, guns - get the room, a long list of supplies for a job gets what is left.)
  local free = 0
  for i = 1, #main do if not main[i].valid_for_read then free = free + 1 end end
  local slots_left, slots_of = math.max(free - 4, 0), {}
  local function need(name, count)
    count = math.min(count, stock(name))
    local stack = math.max(prototypes.item[name].stack_size or 1, 1)
    local slots = math.ceil(math.max(count, 0) / stack)
    local extra = slots - (slots_of[name] or 0)
    if extra > slots_left then
      count = ((slots_of[name] or 0) + slots_left) * stack
      slots = (slots_of[name] or 0) + slots_left
      extra = slots_left
    end
    if count <= (want[name] or 0) then return end
    slots_left, slots_of[name] = slots_left - math.max(extra, 0), math.max(slots, slots_of[name] or 0)
    if not want[name] then order[#order + 1] = name end
    want[name] = count
  end

  -- Armor, then what its grid should hold.
  -- Armed for where the enemies are, not where it stands: the enemy-side ping of this request, the nest it is sent to... (defense.arm_target).
  local at = defense.arm_target(rec)
  local seen = threat.enemies(e.surface, e.force, at, 150)
  M.note_priority(e, seen)
  -- (A nest there: turrets and their ammo come along, what the clear that will follow needs.)
  if not more and #enemies.near(e.surface, e.force, at, 60, enemies.BASE_TYPES) > 0 then
    more = {turrets = 12, turret_ammo = 10, sizer = defense.job_sizer and defense.job_sizer(rec, at) or nil}
  end
  local sizer = more and more.sizer
  local sized = {}   -- what was fetched for the job, and why (reported)
  -- (The guns' ammo first: it gets the room in the pack before the grid's equipment and the supplies do.)
  -- A gun of each role and its ammo.
  local r = roles(e, has, function(n) return e.get_item_count(n) + stock(n) end)
  for _, key in ipairs(M.ROLE_KEYS) do
    local info = r[key]
    if info then
      if e.get_item_count(info.name) == 0 then need(info.name, 1) end
      need(info.ammo, 2 * prototypes.item[info.ammo].stack_size - e.get_item_count(info.ammo))
      -- A job's gun ammo covers the enemies' health (after what they resist) with a margin, not two stacks: said below.
      if sizer and not info.area and (info == r.general or info == r.priority) then
        local items, seconds = sizer.gun(info.name, info.ammo)
        if items and items > e.get_item_count(info.ammo) then
          local before = want[info.ammo] or 0
          need(info.ammo, items - e.get_item_count(info.ammo))
          if (want[info.ammo] or 0) > before then
            sized[#sized + 1] = info.ammo .. " x" .. want[info.ammo] .. " for the " .. info.name .. ": " .. math.floor(sizer.health) ..
              " health of nests, worms and what they send takes about " .. math.floor(seconds) .. " s of fire, " .. items .. " magazines with margin"
          end
        end
      end
    end
  end

  local incoming = threat.incoming(seen)
  local worn = e.get_inventory(defines.inventory.character_armor)[1]
  local armor = worn.valid_for_read and worn.name or nil
  local best = armor and H.armor_value(armor, incoming) or -1
  for _, a in ipairs(arms.items_of_type("armor")) do
    if has(a) and H.armor_value(a, incoming) > best then armor, best = a, H.armor_value(a, incoming) end
  end
  if armor and e.get_item_count(armor) == 0 then need(armor, 1) end
  local grid = armor and prototypes.item[armor].equipment_grid
  local roboport, port_limit = false, 0
  local armor_used, armor_within = {}, {}
  local robots_have = H.robots_in(main)
  for _, name in ipairs(robot_items()) do robots_have = robots_have + stock(name) end
  local function can_burn(categories)
    for name, n in pairs(total) do
      local it = prototypes.item[name]
      local ok, cats = pcall(function() return it.fuel_categories end)
      local burns = false
      for k, v in pairs(ok and cats or {}) do burns = burns or categories[type(k) == "string" and k or v] == true end
      if n > 0 and burns and (it.fuel_value or 0) > 0 then return name end
    end
    return H.fuel_for(main, categories)
  end
  local function remote_ok(name) local r = H.remote_for(name) return r ~= nil and has(r) end
  if grid then
    local width, height = grid.width, grid.height
    local fixed, pool, within = {}, {}, {}
    if worn.valid_for_read and worn.grid then
      if worn.name == armor then width, height = worn.grid.width, worn.grid.height end
      for _, q in ipairs(worn.grid.equipment) do
        if not H.KINDS[q.type] then
          if worn.name == armor then fixed[#fixed + 1] = q end
        else
          local item = q.prototype.take_result and q.prototype.take_result.name or q.name
          within[item] = (within[item] or 0) + 1
          H.pool_add(pool, item, H.quality_name(q.quality), 1)
        end
      end
    end
    for _, s in ipairs(main.get_contents()) do H.pool_add(pool, s.name, H.quality_name(s.quality), s.count) end
    for name, n in pairs(total) do H.pool_add(pool, name, "normal", n) end
    local used = {}
    local robots = robots_have
    for _, p in ipairs(H.plan_grid(width, height, grid.equipment_categories, fixed, pool, robots, function(c) return can_burn(c) ~= nil end, remote_ok)) do
      used[p.c.item] = (used[p.c.item] or 0) + 1
      -- (An on-demand weapon needs its remote in the pack.)
      local remote = H.remote_for(p.c.eq)
      if remote and e.get_item_count(remote) == 0 then need(remote, 1) end
      if p.c.fuel then
        local fuel = can_burn(p.c.fuel)
        if fuel and e.get_item_count(fuel) < 20 then need(fuel, 20 - e.get_item_count(fuel)) end
      end
      if p.c.kind == "roboport" then roboport, port_limit = true, port_limit + robot_limit(prototypes.equipment[p.c.eq]) end
    end
    local names = {}
    for name in pairs(used) do names[#names + 1] = name end
    table.sort(names)
    for _, name in ipairs(names) do need(name, used[name] - (within[name] or 0) - main.get_item_count(name)) end
    armor_used, armor_within = used, within
  end

  -- The vehicle the loadout includes (vehicle.lua's search: the nearest free one of the force with an equipment grid): its grid is planned by
  -- the same planner as the armor's, round what is fitted (never taken out), from what is left of the pack and the chests after the armor's
  -- plan; its guns get the ammo they fire. `out.vehicle` says where it stands, so arm walks there.
  local vehicle = defense.arm_vehicle and defense.arm_vehicle(e)
  local vehicle_info
  if vehicle then
    local g = vehicle.grid
    local fixed, pool, avail, vused = {}, {}, {}, {}
    for _, q in ipairs(g.equipment) do fixed[#fixed + 1] = q end
    for _, st in ipairs(main.get_contents()) do if H.quality_name(st.quality) == "normal" then avail[st.name] = (avail[st.name] or 0) + st.count end end
    for name, n in pairs(total) do avail[name] = (avail[name] or 0) + n end
    local names = {}
    for name in pairs(avail) do names[#names + 1] = name end
    table.sort(names)
    for _, name in ipairs(names) do H.pool_add(pool, name, "normal", math.max(avail[name] - math.max((armor_used[name] or 0) - (armor_within[name] or 0), 0), 0)) end
    for _, p in ipairs(H.plan_grid(g.width, g.height, g.prototype.equipment_categories, fixed, pool, robots_have, function(c) return can_burn(c) ~= nil end, remote_ok)) do
      vused[p.c.item] = (vused[p.c.item] or 0) + 1
      local remote = H.remote_for(p.c.eq)
      if remote and e.get_item_count(remote) == 0 then need(remote, 1) end
    end
    local vnames = {}
    for name in pairs(vused) do vnames[#vnames + 1] = name end
    table.sort(vnames)
    for _, name in ipairs(vnames) do need(name, vused[name] + math.max((armor_used[name] or 0) - (armor_within[name] or 0), 0) - main.get_item_count(name)) end
    -- (Fuel for a burner one with none; ammo for each gun that takes some.)
    local fuel = vehicle.get_fuel_inventory()
    if fuel and fuel.is_empty() then
      local okb, burner = pcall(function() return vehicle.prototype.burner_prototype end)
      local cats = okb and burner and burner.fuel_categories
      if cats then
        local set = {}
        for k, c in pairs(cats) do set[type(k) == "string" and k or c] = true end
        local f = can_burn(set)
        if f and e.get_item_count(f) < 20 then need(f, 20 - e.get_item_count(f)) end
      end
    end
    local okg, guns = pcall(function() return vehicle.prototype.indexed_guns end)
    -- Per ammo, summed over the guns (each gun is filled with its own 20): the direct kind for each gun, and where a gun fires both an area and
    -- a direct kind (by the prototypes) the area kind as well, sized by the group when there is one (the trunk holds the reserve).
    local vwant, vsized = {}, nil
    local function held_v(n) return e.get_item_count(n) + stock(n) end
    local ng = 0
    for _, g in ipairs(okg and guns or {}) do ng = ng + 1 end
    for _, gun in ipairs(okg and guns or {}) do
      local cats = arms.categories(gun.attack_parameters)
      -- (Ammo with no blast first: what an area one may do near the vehicle is fill_vehicle's and tune_vehicle_ammo's to judge, from what is held.)
      local ammo = arms.pick{holder = {get_item_count = held_v}, cats = cats,
        force = e.force, enemies = {}, e = e, at = vehicle.position, ignore = vehicle, filter = function(n) return threat.blast(n) == 0 end}
      if ammo then
        vwant[ammo] = (vwant[ammo] or 0) + 20
        local area = arms.pick{holder = {get_item_count = held_v}, cats = cats, force = e.force, enemies = sizer and sizer.expect and sizer.expect.enemies or {}, e = e,
          filter = function(n) return threat.blast(n) > 0 and not threat.too_big(n) end}
        if area then
          local okz, items = false, nil
          if sizer then okz, items = pcall(sizer.gun, gun.name, area) end
          local per_gun = math.max(40, okz and items and math.min(math.ceil(items / math.max(ng, 1)), 400) or 0)
          vwant[area] = (vwant[area] or 0) + per_gun
          vsized = vsized or {}
          vsized[#vsized + 1] = area .. " x" .. per_gun .. " and " .. ammo .. " x20 for the " .. gun.name .. ": area ammo for the dense group, plain as the reserve for what comes close"
        end
      end
    end
    local vnames_ammo = {}
    for name in pairs(vwant) do vnames_ammo[#vnames_ammo + 1] = name end
    table.sort(vnames_ammo)
    -- (What its trunk holds counts as held: the guns are fed from it first.)
    for _, name in ipairs(vnames_ammo) do
      local have = defense.held_for and defense.held_for(rec, vehicle, name) or e.get_item_count(name)
      if have < vwant[name] then need(name, vwant[name] - have) end
    end
    if vsized then for _, line in ipairs(vsized) do sized[#sized + 1] = line end end
    vehicle_info = {entity = vehicle, x = vehicle.position.x, y = vehicle.position.y, name = vehicle.name,
      grid = #vnames > 0 and vnames or nil}
  end

  -- The kit's stock.
  local t = M.targets(rec)
  if more then t.turrets, t.turret_ammo = more.turrets, more.turret_ammo end
  local function top(names, score, target)
    local pick_name, key
    for _, n in ipairs(names) do
      local k = has(n) and (score and score(n) or 0)
      if k and (not key or k > key) then pick_name, key = n, k end
    end
    if pick_name then need(pick_name, target - e.get_item_count(pick_name)) end
    return pick_name
  end
  -- The turrets first: a job's size is theirs (how many, the rounds each takes, the damage they will take: what repair packs are for).
  -- (Weighed against the enemies of the job when there is one - the nests' worms and units - not against what is near the engineer.)
  local turret = arms.item_for(e.force, "ammo-turret", function(n) return e.get_item_count(n) + stock(n) end, e, sizer and at or nil, sizer and sizer.expect or nil)
  local turret_ammo
  local size
  if turret and has(turret) then
    local tproto = prototypes.item[turret].place_result
    -- (Ammo for the turret by what it does against the enemies the job expects, else by its damage.)
    turret_ammo = arms.pick{holder = {get_item_count = function(n) return e.get_item_count(n) + stock(n) end}, cats = arms.categories(tproto.attack_parameters),
      force = e.force, ap = tproto.attack_parameters, turret = tproto.name, enemies = sizer and sizer.expect and sizer.expect.enemies or {}, e = e, at = e.position}
    size = sizer and turret_ammo and sizer.turrets(prototypes.item[turret].place_result, turret_ammo) or nil
    if size then
      t.turrets, t.turret_ammo = size.turrets, size.each
      sized[#sized + 1] = turret .. " x" .. size.turrets .. " with " .. turret_ammo .. " x" .. size.each .. " each: the waves of " .. sizer.units ..
        " units and " .. math.floor(sizer.health) .. " health in " .. sizer.groups .. " group(s), rounds with margin"
    end
    need(turret, t.turrets - e.get_item_count(turret))
    if turret_ammo and (more or not want[turret_ammo]) then need(turret_ammo, t.turrets * t.turret_ammo - e.get_item_count(turret_ammo)) end
  end
  local pack = top(arms.items_of_type("repair-tool"), function(n) return prototypes.item[n].speed or 0 end, t.packs)
  if sizer and pack then
    local packs = sizer.packs(pack, size and size.turrets or t.turrets, size and size.damage or 0)
    if packs > t.packs then
      local before = want[pack] or 0
      need(pack, packs - e.get_item_count(pack))
      if (want[pack] or 0) > before then sized[#sized + 1] = pack .. " x" .. want[pack] .. ": " .. packs .. " for " .. (size and size.turrets or t.turrets) .. " turrets and the damage they are expected to take" end
    end
  end
  top(heal_names(), function(n) return threat.heal(n) end, t.heals)
  local capsule = top(usable_capsules(e), function(n) return thrown_score(n, e) end, t.capsules)
  if sizer and capsule and sizer.capsules > t.capsules then
    local before = want[capsule] or 0
    need(capsule, sizer.capsules - e.get_item_count(capsule))
    if (want[capsule] or 0) > before then sized[#sized + 1] = capsule .. " x" .. want[capsule] .. ": about one for every 3 of the " .. sizer.units .. " units" end
  end
  if roboport then
    -- (As many as the fitted roboports keep, at most two stacks; the best the chests hold by what a robot does.)
    local robot = top(robot_items(), robot_score, math.max(t.robots, math.min(port_limit, ROBOTS_MAX)))
    if sizer and robot and sizer.robots > t.robots then
      local before = want[robot] or 0
      need(robot, sizer.robots - e.get_item_count(robot))
      if (want[robot] or 0) > before then sized[#sized + 1] = robot .. " x" .. want[robot] .. ": to repair what the fight breaks" end
    end
  end

  local out = {}
  -- (Fewest stops: the chest that gives the most kinds of what is wanted first, the nearest among equals; the others only for the rest.)
  for _, c in ipairs(memory.take_order(rec, chests, want)) do
    for _, name in ipairs(order) do
      local n = math.min(want[name], c.get_item_count({name = name, quality = "normal"}))
      if n > 0 then
        out[#out + 1] = {item = name, count = n, x = c.position.x, y = c.position.y, unit = c.unit_number}
        want[name] = want[name] - n
      end
    end
  end
  out.sized = #sized > 0 and sized or nil
  out.vehicle = vehicle_info
  out.guns_considered = r.considered
  return out
end
-- The vehicles that are only ITEMS at hand - in the pack, or in a chest arm may take from (chests_near) - as lines saying where, and the way to
-- use them: place it beside me, then arm fits its grid and guns, and drive/clear use it. Empty when there is none.
function M.vehicle_items_at_hand(rec)
  local e = rec.entity
  local chests = chests_near(rec)
  local out = {}
  for _, v in ipairs(arms.vehicle_items()) do
    local held = e.get_item_count(v.item)
    local where = {}
    for _, c in ipairs(chests) do
      local n = c.get_item_count({name = v.item, quality = "normal"})
      if n > 0 then where[#where + 1] = n .. " in the " .. c.name .. " at (" .. string.format("%g,%g", c.position.x, c.position.y) .. ")" end
    end
    if held > 0 or #where > 0 then
      out[#out + 1] = v.item .. ": " .. (held > 0 and (held .. " in my pack") or table.concat(where, ", ")) ..
        " - not placed, so it is no vehicle yet: take it and `place` it beside me (steps take, place), then drive or clear with vehicle \"" .. v.item .. "\""
    end
  end
  return out
end
