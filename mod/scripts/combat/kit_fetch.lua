-- Kit fetch: what arm may take, the gear chests first and then wherever job/supply.lua goes for a thing (`at_hand`), and the plan of what
-- it takes (`fetch_plan`).
-- (A part of scripts.combat.kit: same module table, see kit.lua.)
local route = require("scripts.crew.vehicle_route")
local enemies = require("scripts.core.enemies")
local sorted = require("scripts.core.sorted")
local jobs = require("scripts.job.jobs")
local containers = require("scripts.core.containers")
local by_type = require("scripts.core.built")
local jobs_chests = require("scripts.job.jobs_chests")
local supply = require("scripts.job.supply")
local supply_given = require("scripts.job.supply_given")
local threat = require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
local arms = require("scripts.knowledge.arms")
local memory = require("scripts.crew.memory")
local H = defense.h
local M = require("scripts.combat.kit_shared")
local kit_roles = require("scripts.combat.kit_roles")
local gunproto = require("scripts.core.gun_proto")
local storm = require("scripts.combat.storm")
local defense_equipment = require("scripts.combat.defense_equipment")
local gear = require("scripts.combat.gear")
local heal_names = kit_roles.heal_names
local is_kit = kit_roles.is_kit
local robot_items = kit_roles.robot_items
local robot_limit = kit_roles.robot_limit
local robot_score = kit_roles.robot_score
local thrown_score = kit_roles.thrown_score
local usable_capsules = kit_roles.usable_capsules
local ROBOTS_MAX = kit_roles.ROBOTS_MAX
-- The gear chests, which gear is taken from first and put back into: the remembered kit chests (the gear is kept there, wherever they are), then
-- jobs.allowed_chests (the owner's role chests and every container within a few tiles of a spot pinged in this request: the several chests at one
-- ping all count).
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
-- Where its gear is to be had, for one decision: the gear chests, then what supply would bring of it (nothing a chest keeps for what it feeds, nor
-- what an order had it put away). `count(name)`: how many in all; `stock` and `names`: supply's (P.stock); `looking`: the base is still being
-- looked through.
-- `part`: for who may not wait for the look: what shows so far (`looking`: not all is read). `waits`: for an order, which may wait at
-- its own machine that is making a thing: counted, and taken so.
local WAIT = 60 * 60 -- ticks from its plan on that an order waits at its own machines, for all it waits for together
function M.at_hand(rec, part, waits)
  local chests, opts = chests_near(rec), {row = "gear", exclude = {}, waits = waits and game.tick + WAIT or nil, made = {}}
  local has = supply.gear_has(rec)
  for _, c in ipairs(chests) do opts.exclude[c.unit_number] = true end
  local stock, names, looking
  if part then
    local some
    some, names, looking = supply.so_far(rec, opts)
    stock = function(name) return some(name) or 0 end
  else
    stock, names, looking = supply.count(rec, opts)
  end
  opts.part = not supply.ready(rec) or nil -- (its takes are then what shows so far)
  local function count(name)
    local n = stock(name)
    for _, chest in ipairs(chests) do n = n + has(chest, name) end
    return n
  end
  return {chests = chests, opts = opts, has = has, stock = stock, names = names, looking = looking, count = count}
end
-- Appends to `steps` the takes (tagged `tag`) that bring `need` of `item` out of `hand` (M.at_hand).
function M.take(rec, hand, item, need, steps, tag)
  local got = 0
  for _, c in ipairs(hand.chests) do
    local from, k = jobs_chests.take_from({c}, item, math.min(need - got, hand.has(c, item)), tag)
    for _, s in ipairs(from) do steps[#steps + 1] = s end
    got = got + k
  end
  local n = #steps
  supply.take_steps(rec, item, need - got, steps, hand.opts)
  for i = n + 1, #steps do steps[i].tag = tag end
end
-- Arming takes normal ones only: the sentence for what of a better quality it leaves in the gear chests, its own chests here and the
-- base's stock, or nil.
local TOLD = 4 -- kinds named
function M.left_better(rec)
  local e, chests, seen = rec.entity, chests_near(rec), {}
  for _, c in ipairs(chests) do seen[c.unit_number] = true end
  for _, type in ipairs(containers.CHEST_TYPES) do
    for _, c in pairs(by_type.of(rec, type)) do
      if c.valid and c.surface == e.surface and not seen[c.unit_number] then seen[c.unit_number] = true; chests[#chests + 1] = c end
    end
  end
  local out = {}
  for _, s in ipairs(supply_given.better(rec, chests, is_kit)) do out[#out + 1] = s.count .. " " .. s.quality .. " " .. s.name end
  if not out[1] then return nil end
  local more = #out > TOLD and " and more" or ""
  return table.concat(out, ", ", 1, math.min(#out, TOLD)) .. more .. " in the chests: I fetch the normal quality only"
end
-- What `arm` takes for its loadout: {item, count, x, y, unit, step (supply's own, past the gear chests)} per place, in walking order. The best armor, the
-- equipment its grid plan wants, a gun and a couple of stacks of ammo per role, and the kit's stock (turrets, ammo, repairs...).
-- `more`: {turrets, turret_ammo} a job wants beyond the standing stock (`clear`). `from`: these chests instead (crew/left_pack.lua), for the
-- standing loadout only. `away`: what is put away before anything is taken (swap_steps), its slots room too. `no_room` on the answer: what
-- the chests hold of it that the pack has no room for, as a sentence. `feeds`: every ammo it feeds a gun or a turret with, {name = true}: this
-- arming gives none of it back (M.surplus), though a job's turrets take more kinds than the standing kit keeps.
function M.fetch_plan(rec, more, named, from, away, chosen)
  local e = rec.entity
  local main = e.get_main_inventory()
  -- (With a clear behind it, it stands at no machine: docs/decisions.md, Arming. `chosen` is only ever a waiting clear's.)
  local hand = not from and M.at_hand(rec, false, not (more or chosen)) or nil
  local chests = from or hand.chests
  local total = {}
  for _, s in ipairs((supply_given.holdings(chests))) do
    if s.quality == "normal" then total[s.name] = (total[s.name] or 0) + (hand and hand.has(s.chest, s.name) or s.count) end
  end
  for _, name in ipairs(hand and sorted.keys(hand.names) or {}) do
    local n = (is_kit(name) or storm.is_rod(name) or prototypes.item[name].fuel_value > 0) and hand.stock(name) or 0
    if n > 0 then total[name] = (total[name] or 0) + n end
  end
  local function stock(name) return total[name] or 0 end
  local function has(name) return e.get_item_count(name) > 0 or stock(name) > 0 end
  local want, order = {}, {}
  -- (What fits in the pack: its empty slots, less a few kept free, each item taking the slots its count needs; the first things asked for
  -- - armor, grid, guns - get the room, a long list of supplies for a job gets what is left.)
  local free = 0
  for i = 1, #main do if not main[i].valid_for_read then free = free + 1 end end
  local function packed(name) return main.get_item_count({name = name, quality = "normal"}) end
  local gone = {}
  for _, st in ipairs(away or {}) do gone[st.item] = (gone[st.item] or 0) + st.count end
  for name, n in pairs(gone) do
    local stack = math.max(prototypes.item[name].stack_size or 1, 1)
    free = free + math.ceil(packed(name) / stack) - math.ceil(math.max(packed(name) - n, 0) / stack)
  end
  local slots_left, slots_of, short, shorted = math.max(free - 4, 0), {}, {}, {}
  local function need(name, count)
    count = math.min(count, stock(name))
    local stack = math.max(prototypes.item[name].stack_size or 1, 1)
    -- (What a stack begun in the pack still takes needs no slot.)
    local open = -packed(name) % stack
    local slots = math.ceil(math.max(count - open, 0) / stack)
    local extra = slots - (slots_of[name] or 0)
    if extra > slots_left then
      local fits = ((slots_of[name] or 0) + slots_left) * stack + open
      if not short[name] then shorted[#shorted + 1] = name end
      short[name] = math.max(short[name] or 0, count - math.max(fits, want[name] or 0))
      count = fits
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
  local seen = threat.enemies(e.surface, e.force, at, threat.ARMING)
  gear.note_priority(e, seen)
  -- (A nest there: turrets and their ammo come along, what the clear that will follow needs.)
  if not (more or from) and enemies.any_near(e.surface, e.force, at, 60, enemies.BASE_TYPES) then
    more = {turrets = 12, turret_ammo = 10, sizer = defense.job_sizer and defense.job_sizer(rec, at) or nil}
  end
  -- (A job plans on what is held too: `feeds` says what of it stays.)
  if not next(total) and not more then return {} end
  local sizer = more and more.sizer
  local sized = {}   -- what was fetched for the job, and why (reported)
  -- (The guns' ammo first: it gets the room in the pack before the grid's equipment and the supplies do.)
  -- A gun of each role and its ammo.
  local function have(n) return e.get_item_count(n) + stock(n) end
  local r = gear.roles(e, have, seen)
  local fed, feeds = {}, {}   -- what the guns take of each ammo, what is held of it included
  local function feed_gun(info, least, count)
    local grew = {}
    for _, k in ipairs(gear.feed_gun(e, info, count or have, least, seen)) do
      local before = want[k.ammo] or 0
      fed[k.ammo], feeds[k.ammo] = math.max(fed[k.ammo] or 0, k.count), true
      need(k.ammo, k.count - e.get_item_count(k.ammo))
      if (want[k.ammo] or 0) > before then grew[#grew + 1] = k.ammo .. " x" .. want[k.ammo] end
    end
    return grew
  end
  -- (What a machine is still making may not come: what lies ready is fetched as if none were, so it never ends with less than that.)
  local made = hand and hand.opts.made or {}
  local function ready(n) return have(n) - (made[n] or 0) end
  local sure = next(made) and gear.roles(e, ready, seen) or {}
  for _, key in ipairs(gear.ROLE_KEYS) do
    local info = sure[key]
    if info then
      if e.get_item_count(info.name) == 0 then need(info.name, 1) end
      feed_gun(info, nil, ready)
    end
  end
  for _, key in ipairs(gear.ROLE_KEYS) do
    local info = r[key]
    if info then
      if e.get_item_count(info.name) == 0 then need(info.name, 1) end
      feed_gun(info)
      -- A job's gun ammo covers the enemies' health (after what they resist) with a margin, not two stacks: said below.
      if sizer and not info.area and (info == r.general or info == r.priority) then
        local items, seconds = sizer.gun(info.name, info.ammo)
        local grew = items and feed_gun(info, items) or {}
        if grew[1] then
          sized[#sized + 1] = table.concat(grew, " and ") .. " for the " .. info.name .. ": " .. math.floor(sizer.health) ..
            " health of nests, worms and what they send takes about " .. math.floor(seconds) .. " s of fire, " .. items .. " magazines with margin"
        end
      end
    end
  end

  local incoming = threat.incoming(seen)
  local worn = e.get_inventory(defines.inventory.character_armor)[1]
  -- (While gear is off it for a craft, its armor and grid are left as they are: crew/gear_swap.lua puts them back.)
  local armor
  for _, count in ipairs(next(made) and {ready, have} or {have}) do -- (the best that lies ready, then the best with what is being made)
    armor = not rec.swap and worn.valid_for_read and worn.name or nil
    local best = armor and H.armor_value(armor, incoming) or -1
    for _, a in ipairs(rec.swap and {} or arms.items_of_type("armor")) do
      if count(a) > 0 and H.armor_value(a, incoming) > best then armor, best = a, H.armor_value(a, incoming) end
    end
    if armor and e.get_item_count(armor) == 0 then need(armor, 1) end
  end
  local grid = armor and prototypes.item[armor].equipment_grid
  local roboport, port_limit = false, 0
  local armor_used, armor_within = {}, {}
  local robots_have = H.robots_in(main)
  for _, name in ipairs(robot_items()) do robots_have = robots_have + stock(name) end
  -- (The best of the chests' and the pack's together: not the first that burns.)
  local function can_burn(categories)
    local names = {}
    for name, n in pairs(total) do if n > 0 then names[#names + 1] = name end end
    for _, s in ipairs(main.get_contents()) do names[#names + 1] = s.name end
    return defense_equipment.best_fuel(names, categories)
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
          H.pool_add(pool, item, H.quality_name(q.quality), 1, true)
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
    local names = sorted.keys(used)
    for _, name in ipairs(names) do need(name, used[name] - (within[name] or 0) - main.get_item_count(name)) end
    armor_used, armor_within = used, within
  end

  -- The vehicle the loadout includes (vehicle.lua's search: the nearest free one of the force with an equipment grid): its grid is planned by
  -- the same planner as the armor's, round what is fitted (never taken out), from what is left of the pack and the chests after the armor's
  -- plan; its guns get the ammo they fire. `out.vehicle` says where it stands, so arm walks there.
  local vehicle = defense.arm_vehicle and defense.arm_vehicle(rec, named, chosen)
  local vehicle_info
  -- (Fetched and walked for only with a grid to fit; a car is loaded where it stands within reach.)
  if vehicle and vehicle.grid then
    local g = vehicle.grid
    local fixed, pool, avail, vused = {}, {}, {}, {}
    for _, q in ipairs(g.equipment) do fixed[#fixed + 1] = q end
    for _, st in ipairs(main.get_contents()) do if H.quality_name(st.quality) == "normal" then avail[st.name] = (avail[st.name] or 0) + st.count end end
    for name, n in pairs(total) do avail[name] = (avail[name] or 0) + n end
    local names = sorted.keys(avail)
    for _, name in ipairs(names) do H.pool_add(pool, name, "normal", math.max(avail[name] - math.max((armor_used[name] or 0) - (armor_within[name] or 0), 0), 0)) end
    for _, p in ipairs(H.plan_grid(g.width, g.height, g.prototype.equipment_categories, fixed, pool, robots_have, function(c) return can_burn(c) ~= nil end, remote_ok)) do
      vused[p.c.item] = (vused[p.c.item] or 0) + 1
      local remote = H.remote_for(p.c.eq)
      if remote and e.get_item_count(remote) == 0 then need(remote, 1) end
    end
    local vnames = sorted.keys(vused)
    for _, name in ipairs(vnames) do need(name, vused[name] + math.max((armor_used[name] or 0) - (armor_within[name] or 0), 0) - main.get_item_count(name)) end
    -- (Fuel for a burner one short of it - under two minutes' running in reach -; ammo for each gun that takes some.)
    local fuel = vehicle.get_fuel_inventory()
    local _, left = nil, nil
    if fuel then _, left = defense.vehicle_fuel(e, vehicle, true) end
    if left and left < 120 * 60 then
      local cats = defense_equipment.fuel_categories(vehicle)
      if cats then
        local f = can_burn(cats)
        if f and e.get_item_count(f) < 20 then need(f, 20 - e.get_item_count(f)) end
      end
    end
    -- The ammo of its guns, summed by kind (defense.vehicle_kinds): twenty of the direct kind a gun, and where it fires an area kind as well that
    -- one sized by the group when there is one. All of it goes into the trunk (defense.stock_trunk), where the guns are fed from.
    local vwant, vsized = {}, {}
    for _, count in ipairs(next(made) and {ready, have} or {have}) do -- (the ready ones first, as the hand guns')
      local asked = {}
      local kinds = defense.vehicle_kinds(e, vehicle, count, sizer and sizer.expect and sizer.expect.enemies or {})
      for _, k in ipairs(kinds) do
        if k.direct then asked[k.direct] = (asked[k.direct] or 0) + 20 end
        if k.area then
          local okz, items = false, nil
          if sizer then okz, items = pcall(sizer.gun, k.gun.name, k.area) end
          local per_gun = math.max(40, okz and items and math.min(math.ceil(items / #kinds), 400) or 0)
          asked[k.area] = (asked[k.area] or 0) + per_gun
          if count == have then
            vsized[#vsized + 1] = k.area .. " x" .. per_gun .. (k.direct and (" and " .. k.direct .. " x20") or "") .. " for the " .. k.gun.name ..
              ": area ammo for the dense group, " .. (k.direct and "plain as the reserve for what comes close" or "and nothing plain at hand for what comes close")
          end
        end
      end
      for name, n in pairs(asked) do vwant[name] = math.max(vwant[name] or 0, n) end
    end
    -- (On top of what the engineer's own guns take of the same kind; what the vehicle holds counts.)
    for _, name in ipairs(sorted.keys(vwant)) do
      local spare = math.max(e.get_item_count(name) - (fed[name] or 0), 0)
      local short = vwant[name] - defense.aboard(vehicle, name) - spare
      if short > 0 then need(name, (want[name] or 0) + short) end
    end
    for _, line in ipairs(vsized) do sized[#sized + 1] = line end
    vehicle_info = {entity = vehicle, x = vehicle.position.x, y = vehicle.position.y, name = route.name(vehicle),
      grid = #vnames > 0 and vnames or nil, ammo = vwant}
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
  local turret = arms.item_for(e.force, "ammo-turret", have, e, sizer and at or nil, sizer and sizer.expect or nil)
  local turret_ammo
  local size
  if turret and has(turret) then
    local tproto = prototypes.item[turret].place_result
    -- (Ammo for the turret by what it does against the enemies the job expects, else by its damage.)
    local function best(count)
      return arms.pick{holder = {get_item_count = count}, cats = arms.categories(gunproto.attack(tproto)),
        force = e.force, ap = gunproto.attack(tproto), turret = tproto.name, enemies = sizer and sizer.expect and sizer.expect.enemies or {}, e = e, at = e.position}
    end
    turret_ammo = best(have)
    size = sizer and turret_ammo and sizer.turrets(prototypes.item[turret].place_result, turret_ammo) or nil
    if size then
      t.turrets, t.turret_ammo = size.turrets, size.each
      sized[#sized + 1] = turret .. " x" .. size.turrets .. " with " .. turret_ammo .. " x" .. size.each .. " each: the waves of " .. sizer.units ..
        " units and " .. math.floor(sizer.health) .. " health in " .. sizer.groups .. " group(s), rounds with margin"
    end
    need(turret, t.turrets - e.get_item_count(turret))
    -- (A job's turrets take theirs on top of what the guns take; standing by, the guns' stacks of a kind do for both. The ready ones
    -- first, as the hand guns'.)
    for _, count in ipairs(next(made) and {ready, have} or {have}) do
      local left = more and function(n) return count(n) - (fed[n] or 0) end or count
      local first = count == have and turret_ammo or best(count)
      for _, k in ipairs(gear.feed_turrets(e, tproto, first, t.turrets * t.turret_ammo, left, sizer and sizer.expect and sizer.expect.enemies)) do
        feeds[k.ammo] = true
        if more or not want[k.ammo] then need(k.ammo, (more and fed[k.ammo] or 0) + k.count - e.get_item_count(k.ammo)) end
      end
    end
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
  if storm.stormy(e.surface) then top(storm.rod_items(), nil, storm.KIT_RODS) end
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
      local n = math.min(want[name], hand and hand.has(c, name) or c.get_item_count({name = name, quality = "normal"}))
      if n > 0 then
        out[#out + 1] = {item = name, count = n, x = c.position.x, y = c.position.y, unit = c.unit_number}
        want[name] = want[name] - n
      end
    end
  end
  -- (Then what no gear chest has, wherever supply goes for it.)
  if hand then
    local steps = {}
    for _, name in ipairs(order) do supply.take_steps(rec, name, want[name], steps, hand.opts) end
    for _, waits in ipairs({false, true}) do -- (what it stands and waits for: last)
      for _, s in ipairs(steps) do
        if (s.wait == true) == waits then
          local at = s.from or s
          s.tag = "arm"
          out[#out + 1] = {item = s.item, count = s.count, x = at.x, y = at.y, unit = s.expect_unit or at.unit, step = s}
        end
      end
    end
    out.looking = hand.looking
  end
  out.sized = #sized > 0 and sized or nil
  out.vehicle = vehicle_info
  out.guns_considered = r.considered
  out.feeds = feeds
  local left_over = {}
  for _, name in ipairs(shorted) do if short[name] > 0 then left_over[#left_over + 1] = short[name] .. " " .. name end end
  if left_over[1] then
    out.no_room = "no room in my pack for " .. table.concat(left_over, ", ") .. ", so that stays in the chests" ..
      (#memory.chests(rec, "build") == 0 and " (a chest for building items makes room: memory chest, role build)" or "")
  end
  return out
end
-- The vehicles that are only ITEMS at hand - in the pack, or where arm may take it from (M.at_hand) - as lines saying where, and the way to
-- use them: place it beside me, then arm fits its grid and guns, and drive/clear use it. Empty when there is none.
function M.vehicle_items_at_hand(rec)
  local e = rec.entity
  local hand = M.at_hand(rec, true) -- (it lists what it sees: it never says there is none)
  local out = {}
  for _, v in ipairs(arms.vehicle_items()) do
    local held = e.get_item_count(v.item)
    local where = {}
    local function there(m, n)
      if n > 0 then where[#where + 1] = n .. " in the " .. m.name .. " at (" .. string.format("%g,%g", m.position.x, m.position.y) .. ")" end
    end
    for _, c in ipairs(hand.chests) do there(c, c.get_item_count({name = v.item, quality = "normal"})) end
    if #where == 0 and hand.stock(v.item) > 0 then
      local src = supply.find(rec, v.item, "normal", 1, hand.opts)
      if type(src) == "table" then there(src.entity, src.avail) end
    end
    if held > 0 or #where > 0 then
      out[#out + 1] = v.item .. ": " .. (held > 0 and (held .. " in my pack") or table.concat(where, ", ")) ..
        " - not placed, so it is no vehicle yet: take it and `place` it beside me (steps take, place), then drive or clear with vehicle \"" .. v.item .. "\""
    end
  end
  return out
end
