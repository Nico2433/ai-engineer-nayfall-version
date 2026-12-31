-- Defense equipment grids (armor and vehicles): the power model, the layout planner, grid fill and refuel, `equipment`, and equipment
-- inserted into a vehicle's grid.
-- (A part of scripts.combat.defense: same module table, see defense.lua.)
local barred = require("scripts.core.barred")
local util = require("scripts.core.util")
local gunproto = require("scripts.core.gun_proto")
local jobs = require("scripts.job.jobs")
local route = require("scripts.crew.vehicle_route")
local sorted = require("scripts.core.sorted")
local threat = require("scripts.knowledge.threat")
local M = require("scripts.combat.defense_shared")
local proto = require("scripts.core.proto")
local grids = require("scripts.core.grid")
local quality_name, item_of, refuel, take_to, put_from = grids.quality_name, grids.item_of, grids.refuel, grids.take_to, grids.put_from

-- What each equipment type does for the plan. Belt immunity and night vision don't stack: one of each at most.
local KINDS = {["solar-panel-equipment"] = "power", ["generator-equipment"] = "power", ["battery-equipment"] = "battery",
  ["energy-shield-equipment"] = "shield", ["active-defense-equipment"] = "weapon", ["movement-bonus-equipment"] = "movement",
  ["roboport-equipment"] = "roboport", ["belt-immunity-equipment"] = "belt", ["night-vision-equipment"] = "vision",
  ["inventory-bonus-equipment"] = "inventory"}
local MAX_OF = {roboport = 1, belt = 1, vision = 1, inventory = 2, movement = 3, battery = 4}
local CONSUMERS = {"roboport", "movement", "shield", "weapon", "belt", "vision", "inventory"}
local EXTRAS = {"shield", "weapon", "movement"}
local SHIELD_SHARE = 0.1   -- of a shield's recharge flow, averaged over a fight
local HEADROOM = 1.1       -- generation over the sustained draw
local BURST_SECONDS = 10   -- how long batteries carry what bursts past the generation
local LAYOUT_TRIES = 400   -- positions backed out of before a set of equipment counts as not fitting
local function cells_of(eq)
  local shape = eq.shape
  return shape and (shape.width * shape.height) or 1
end
local function read(eq, field)
  local ok, v = pcall(function() return eq[field] end)
  if ok then return v end
  return nil
end
-- Whether `eq` (an equipment prototype) goes into `grid` as it is now: a category the grid takes and free cells of its shape
-- (LuaEquipmentGrid has no such check of its own).
local function has_room(grid, eq)
  local takes = {}
  for _, c in ipairs(grid.prototype.equipment_categories) do takes[c] = true end
  local fits = false
  for _, c in ipairs(eq.equipment_categories) do fits = fits or takes[c] end
  if not fits then return false end
  local shape, cells = eq.shape, {}
  if shape.points and #shape.points > 0 then
    for _, p in ipairs(shape.points) do cells[#cells + 1] = {p.x or p[1], p.y or p[2]} end
  else
    for x = 0, shape.width - 1 do
      for y = 0, shape.height - 1 do cells[#cells + 1] = {x, y} end
    end
  end
  for x = 0, grid.width - shape.width do
    for y = 0, grid.height - shape.height do
      local free = true
      for _, c in ipairs(cells) do
        if grid.get({x + c[1], y + c[2]}) then free = false break end
      end
      if free then return true end
    end
  end
  return false
end
-- The construction robots an inventory holds (what a personal roboport has to charge).
local function robots_in(inv)
  local n = 0
  for _, s in ipairs(inv.get_contents()) do
    local placed = prototypes.item[s.name].place_result
    if placed and placed.type == "construction-robot" then n = n + s.count end
  end
  return n
end
-- The construction robots there are for a roboport to charge: the ones in `inv` and the ones its network already has (stationed in the
-- roboport or flying about: the logistic network of `grid`'s owner), so a roboport that took them all in is not taken for one with
-- nothing to do.
local function fleet(grid, inv)
  local n = robots_in(inv)
  local ok, owner = pcall(function() return grid.entity_owner end)
  if ok and owner and owner.valid then
    local okn, net = pcall(function() return owner.logistic_network end)
    if okn and net then
      local okc, c = pcall(function() return net.all_construction_robots end)
      if okc and type(c) == "number" then n = n + c end
    end
  end
  return n
end
-- What a prototype makes (`gen`, W), draws all through a fight (`use`: constant consumers, weapons at their rate of fire, a share of a
-- shield's recharge) and draws on top of that in bursts (`peak`: the rest of the recharge, the robots it really has to charge), and
-- how strong it is for its size.
local function facts(eq, robots)
  local kind = KINDS[eq.type]
  if not kind then return nil end
  local shape = eq.shape
  local f = {kind = kind, type = eq.type, w = shape and shape.width or 1, h = shape and shape.height or 1, gen = 0, use = 0, peak = 0, buffer = 0}
  local source = read(eq, "electric_energy_source_prototype")
  local flow = source and source.get_input_flow_limit() or 0
  flow = flow < 1e12 and flow * 60 or 0
  if kind == "power" then
    f.gen = (read(eq, "energy_production") or 0) * 60
    local burner = read(eq, "burner_prototype")
    f.fuel = burner and burner.fuel_categories or nil -- (a generator that burns something: it counts only while it can)
  elseif kind == "battery" then
    f.buffer = source and source.buffer_capacity or 0
  elseif kind == "shield" then
    f.use, f.peak = flow * SHIELD_SHARE, flow * (1 - SHIELD_SHARE)
  elseif kind == "roboport" then
    local lp = read(eq, "logistic_parameters") or {}
    local pads = lp.charging_station_count or 0
    if pads == 0 then pads = lp.charging_offsets and #lp.charging_offsets or 0 end
    f.peak = math.min(robots or 0, pads) * (lp.charging_energy or 0) * 60
  else
    local attack = read(eq, "attack_parameters")
    local shot = attack and attack.ammo_type and attack.ammo_type.energy_consumption
    if shot then f.use = shot * 60 / math.max(attack.cooldown or 1, 1)
      -- Equipment that fires only when told to (the discharge defense, by its remote) draws only when it is used: a burst, not a load.
      if read(eq, "automatic") == false then f.use, f.peak = 0, f.use end
    else
      local ok, used = pcall(function() return eq.get_energy_consumption() end)
      f.use = ok and used and used < 1e12 and used * 60 or 0
      -- (No draw of its own said: what it can take.)
      if f.use <= 0 then f.use = flow end
    end
    -- What a weapon is for is the damage it does (raw: before any resistance), not the power it draws: a shot's damage over its cooldown.
    local info = threat.attack(eq)
    f.dps = threat.per_shot(info, {}) * 60 / math.max(attack and attack.cooldown or 1, 1) + threat.over_time(info, {})
  end
  local worth = 0
  if kind == "power" then worth = f.gen
  elseif kind == "battery" then worth = f.buffer
  elseif kind == "shield" then worth = eq.get_shield()
  elseif kind == "movement" then worth = eq.get_movement_bonus()
  elseif kind == "roboport" then
    worth = M.roboport_worth(read(eq, "logistic_parameters") or {}, robots)
  else worth = f.use + f.peak end
  f.worth = worth / (f.w * f.h)
  return f
end
-- What a roboport (its `logistic_parameters`) is worth: the robots it keeps that there are to fill it (`robots`; nil: as many as it keeps), over
-- the radius it works in - not the power it draws. The one figure the grid plan and the kit's choice of a roboport item rank by.
function M.roboport_worth(lp, robots)
  return math.min(lp.robot_limit or 0, robots and math.max(robots, 1) or math.huge) * (1 + (lp.construction_radius or 0) / 50)
end
local function power_of(grid_equipment, robots)
  local gen, use, peak, buffer = 0, 0, 0, 0
  for _, q in ipairs(grid_equipment) do
    local f = facts(q.prototype, robots)
    if f then
      -- A burner with nothing in it makes nothing.
      local b = f.fuel and read(q, "burner")
      if b and b.inventory.is_empty() and not b.currently_burning then f.gen = 0 end
      gen, use, peak, buffer = gen + f.gen, use + f.use, peak + f.peak, buffer + f.buffer
    end
  end
  return gen, use, peak, buffer
end
-- Where each of `items` ({w, h}) goes beside what `taken` already covers, or nil: the biggest first, each at the first free place,
-- backing up when a later one finds no room.
local function layout(width, height, taken, items)
  local order, area = {}, 0
  for i, c in ipairs(items) do order[i] = i; area = area + c.w * c.h end
  for y = 0, height - 1 do
    for x = 0, width - 1 do if taken[x + y * width] then area = area + 1 end end
  end
  if area > width * height then return nil end
  table.sort(order, function(a, b)
    local p, q = items[a], items[b]
    if p.w * p.h ~= q.w * q.h then return p.w * p.h > q.w * q.h end
    if p.h ~= q.h then return p.h > q.h end
    if p.w ~= q.w then return p.w > q.w end
    return a < b
  end)
  local used, at, tries = {}, {}, 0
  for k, v in pairs(taken) do used[k] = v end
  local function mark(x, y, w, h, v)
    for i = x, x + w - 1 do
      for j = y, y + h - 1 do used[i + j * width] = v end
    end
  end
  local function free(x, y, w, h)
    for i = x, x + w - 1 do
      for j = y, y + h - 1 do if used[i + j * width] then return false end end
    end
    return true
  end
  local function place(n, from)
    local i = order[n]
    if not i then return true end
    local c = items[i]
    local after = order[n + 1] and items[order[n + 1]]
    for pos = from, width * height - 1 do
      local x, y = pos % width, math.floor(pos / width)
      if x + c.w <= width and y + c.h <= height and free(x, y, c.w, c.h) then
        mark(x, y, c.w, c.h, true)
        at[i] = {x = x, y = y}
        -- (The same shape next goes further on: swapping the two is no new layout.)
        if place(n + 1, (after and after.w == c.w and after.h == c.h) and pos + 1 or 0) then return true end
        mark(x, y, c.w, c.h, nil)
        tries = tries + 1
        if tries > LAYOUT_TRIES then return false end
      end
    end
    return false
  end
  if place(1, 0) then return at end
end
-- One packing of `pool` (candidates, each with .left) into the grid, generators tried in the order `gens`. Virtual: nothing moves.
local function pack(width, height, fixed, by_kind, gens, robots)
  local taken_cells, picked, count, have, at = {}, {}, {}, {}, {}
  local gen, use, peak = 0, 0, 0
  for _, q in ipairs(fixed) do
    for i = q.position.x, q.position.x + q.shape.width - 1 do
      for j = q.position.y, q.position.y + q.shape.height - 1 do taken_cells[i + j * width] = true end
    end
    local f = facts(q.prototype, robots)
    if f then
      gen, use, peak = gen + f.gen, use + f.use, peak + f.peak
      have[f.kind] = (have[f.kind] or 0) + 1
    end
  end
  local function add(c, sign)
    count[c] = (count[c] or 0) + sign
    have[c.kind] = (have[c.kind] or 0) + sign
    gen, use, peak = gen + sign * c.gen, use + sign * c.use, peak + sign * c.peak
  end
  local function put(c)
    if (count[c] or 0) >= (c.limit or c.count) or (have[c.kind] or 0) >= (MAX_OF[c.kind] or math.huge) then return false end
    picked[#picked + 1] = c
    local found = layout(width, height, taken_cells, picked)
    if not found then picked[#picked] = nil return false end
    at = found
    add(c, 1)
    return true
  end
  local function undo(n)
    while #picked > n do add(table.remove(picked), -1) end
    at = layout(width, height, taken_cells, picked) or at
  end
  local function one(list)
    for _, c in ipairs(list or {}) do if put(c) then return true end end
    return false
  end
  local function cover()
    while gen < use * HEADROOM do if not one(gens) then return false end end
    return true
  end
  -- Batteries for what bursts past the generation: one at least (two where the power is the sun's).
  local function buffer(only_least)
    while by_kind.battery do
      local cap = by_kind.battery[1].buffer
      local need = math.ceil(math.max(use + peak - gen, 0) * BURST_SECONDS / math.max(cap, 1))
      local least = gens[1] and gens[1].type == "solar-panel-equipment" and 2 or 1
      if (have.battery or 0) >= (only_least and least or math.max(need, least)) or not one(by_kind.battery) then return end
    end
  end
  local function solution(kinds)
    local plan, cells = {}, 0
    for i, c in ipairs(picked) do
      plan[#plan + 1] = {c = c, x = at[i].x, y = at[i].y}
      if c.kind ~= "power" and c.kind ~= "battery" then cells = cells + c.w * c.h end
    end
    return plan, {kinds = kinds, cells = cells, covered = math.min(gen, use)}
  end
  -- No power at all: no consumer and no buffer goes in.
  if gen <= 0 and not one(gens) then return solution(0) end
  -- One of each consumer, the biggest first so it still finds room.
  local first = {}
  for _, kind in ipairs(CONSUMERS) do if by_kind[kind] then first[#first + 1] = kind end end
  table.sort(first, function(a, b)
    local x, y = by_kind[a][1], by_kind[b][1]
    if x.w * x.h ~= y.w * y.h then return x.w * x.h > y.w * y.h end
    return a < b
  end)
  local kinds = 0
  for _, kind in ipairs(first) do if one(by_kind[kind]) then kinds = kinds + 1 end end
  -- (The batteries' place before small generators take every cell.)
  buffer(true)
  cover()
  buffer()
  -- More shields, lasers and movement in the room left, as long as the generators carry them.
  local open = {}
  for _, kind in ipairs(EXTRAS) do if by_kind[kind] then open[kind] = true end end
  repeat
    local grew = false
    for _, kind in ipairs(EXTRAS) do
      if open[kind] then
        local n = #picked
        if one(by_kind[kind]) and cover() then grew = true; buffer()
        else undo(n); open[kind] = nil end
      end
    end
  until not grew
  -- The holes left: small generators (solar panels).
  local small = {}
  for _, c in ipairs(gens) do if c.w * c.h <= 2 then small[#small + 1] = c end end
  while one(small) do end
  return solution(kinds)
end
-- The equipment to fit in a grid of this size from `pool` ({item, quality, eq, count}), beside `fixed` equipment staying where it
-- is: the plan ({c, x, y}) of the best generator order (most kinds of consumer, then most cells of them, then most draw covered).
-- `robots`: the construction robots there are for a roboport; with none it stays out.
-- The capsule item that fires equipment that fires only when told to (its "equipment-remote" action), by equipment name.
local remote_cache
local function remote_for(equipment_name)
  if not remote_cache then
    remote_cache = {}
    local protos, names = prototypes.get_item_filtered{{filter = "type", type = "capsule"}}, {}
    for name in pairs(protos) do names[#names + 1] = name end
    table.sort(names) -- two remotes for one equipment: the first by name, not by pairs order
    for _, name in ipairs(names) do
      local ok, ca = pcall(function() return protos[name].capsule_action end)
      if ok and ca and ca.type == "equipment-remote" and ca.equipment and not remote_cache[ca.equipment] then remote_cache[ca.equipment] = name end
    end
  end
  return remote_cache[equipment_name]
end
M.remote_for = remote_for
-- `remote_ok(equipment name)`: whether the remote that fires an on-demand weapon is at hand (else it stays out).
-- Pool entries say how many of theirs are already worn (`fitted`): those stay planned without their fuel or remote at hand.
local function plan_grid(width, height, categories, fixed, pool, robots, fuel, remote_ok)
  local accepts = {}
  for _, c in ipairs(categories) do accepts[c] = true end
  local by_kind = {}
  for _, p in ipairs(pool) do
    local eq = prototypes.equipment[p.eq]
    local f, fits = facts(eq, robots), false
    for _, cat in ipairs(eq.equipment_categories) do fits = fits or accepts[cat] end
    -- (A weapon that only fires when told to is no use to it; nor a roboport with nothing to charge.)
    local lacking = f and ((f.fuel and fuel and not fuel(f.fuel))
      or (f.kind == "weapon" and read(eq, "automatic") == false and not (remote_ok and remote_ok(eq.name))))
    -- (What is worn doesn't come off for that; only no more of it goes in.)
    p.limit = lacking and p.fitted or nil
    if lacking and not p.fitted then fits = false end
    if f and fits and not (f.kind == "roboport" and (robots or 0) == 0) then
      for k, v in pairs(f) do p[k] = v end
      by_kind[p.kind] = by_kind[p.kind] or {}
      table.insert(by_kind[p.kind], p)
    end
  end
  -- A weapon is ranked by its damage a second per cell it takes, counting the power it draws as cells of the best generator there is
  -- to carry it (a laser that draws ten times the power for three times the damage needs a reactor more, and can lose to a plain one).
  local gen_cell = 0
  for _, p in ipairs(by_kind.power or {}) do gen_cell = math.max(gen_cell, p.gen / (p.w * p.h)) end
  for _, p in ipairs(by_kind.weapon or {}) do
    if p.dps and p.dps > 0 then
      p.cells_with_power = p.w * p.h + (gen_cell > 0 and p.use / gen_cell or 0)
      p.worth = p.dps / p.cells_with_power
    end
  end
  for _, list in pairs(by_kind) do
    table.sort(list, function(a, b)
      if a.worth ~= b.worth then return a.worth > b.worth end
      if a.item ~= b.item then return a.item < b.item end
      return a.quality < b.quality
    end)
  end
  local gens = by_kind.power or {}
  local best, score
  for start = 1, math.max(#gens, 1) do
    local order = {}
    for i = 0, #gens - 1 do order[#order + 1] = gens[(start - 1 + i) % #gens + 1] end
    local plan, s = pack(width, height, fixed, by_kind, order, robots)
    if not score or s.kinds > score.kinds or (s.kinds == score.kinds and (s.cells > score.cells
        or (s.cells == score.cells and s.covered > score.covered))) then
      best, score = plan, s
    end
  end
  if best then best.by_kind = by_kind end
  return best
end
-- One short line per kind of equipment chosen, saying what was chosen and, where another kind of the same job was passed over, why.
local function grid_why(plan)
  local lines = {}
  if not (plan and plan.by_kind) then return lines end
  local count, first = {}, {}
  for _, p in ipairs(plan) do
    local k = p.c.kind
    count[k] = count[k] or {}
    count[k][p.c.item] = (count[k][p.c.item] or 0) + 1
    first[k] = first[k] or p.c
  end
  local order = sorted.keys(count)
  for _, k in ipairs(order) do
    if k ~= "power" and k ~= "battery" then
      local c = first[k]
      local n = 0
      for _, v in pairs(count[k]) do n = n + v end
      local line = k .. ": " .. c.item .. " x" .. n
      if c.dps and c.dps > 0 then line = line .. ", " .. math.floor(c.dps + 0.5) .. " damage a second and " .. math.floor(c.use / 1000 + 0.5) .. " kW while firing each" end
      for _, alt in ipairs(plan.by_kind[k] or {}) do
        if alt.item ~= c.item then
          if c.dps and alt.dps and alt.dps > 0 and alt.use > 0 and c.use > 0 then
            line = line .. "; over " .. alt.item .. " (" .. string.format("%.1f", alt.dps / c.dps) .. "x its damage for " .. string.format("%.1f", alt.use / c.use) .. "x its power)"
          else
            line = line .. "; over " .. alt.item
          end
          break
        end
      end
      lines[#lines + 1] = line
    end
  end
  return lines
end
-- Adds `count` of an equipment item to a pool (merged by name and quality); items that are no equipment are passed over.
-- `fitted`: they are worn now.
local function pool_add(pool, item, quality, count, fitted)
  local proto = prototypes.item[item]
  local eq = proto and proto.place_as_equipment_result
  if not (eq and KINDS[eq.type] and count > 0) or barred.has(item) then return end
  for _, p in ipairs(pool) do
    if p.item == item and p.quality == quality then
      p.count = p.count + count
      if fitted then p.fitted = (p.fitted or 0) + count end
      return
    end
  end
  pool[#pool + 1] = {item = item, quality = quality, eq = eq.name, count = count, fitted = fitted and count or nil}
end
-- What a grid really holds: counts by name, cells left, shield, battery and solar power (read from the grid, never assumed).
local function grid_report(grid, robots)
  if not (grid and grid.valid) then return nil end
  local by, used = {}, 0
  for _, eq in ipairs(grid.equipment) do
    by[eq.name] = (by[eq.name] or 0) + 1
    used = used + cells_of(eq.prototype)
  end
  local list = {}
  for name, n in pairs(by) do list[#list + 1] = name .. " x" .. n end
  table.sort(list)
  local solar = grid.max_solar_energy * 60 / 1000
  local gen, use, peak = power_of(grid.equipment, robots)
  return {size = grid.width .. "x" .. grid.height, equipment = #list > 0 and list or nil, free_cells = grid.width * grid.height - used,
    shield = grid.max_shield > 0 and (math.floor(grid.shield) .. "/" .. math.floor(grid.max_shield)) or nil,
    battery_kj = grid.battery_capacity > 0 and (math.floor(grid.available_in_batteries / 1000) .. "/" .. math.floor(grid.battery_capacity / 1000)) or nil,
    solar_kw = solar > 0 and (math.floor(solar * 10 + 0.5) / 10) or nil,
    generation_kw = math.floor(gen / 1000), sustained_kw = math.floor(use / 1000), burst_kw = math.floor((use + peak) / 1000)}
end
local best_fuel, fuel_for = proto.best_fuel, proto.held_fuel
-- The fuel categories of a burner vehicle (nil: none).
local function fuel_categories(v)
  local ok, b = pcall(function() return v.prototype.burner_prototype end)
  return ok and b and b.fuel_categories or nil
end
M.fuel_categories = fuel_categories
function M.fuel_in(inv) return function(categories) return fuel_for(inv, categories) ~= nil end end
M.fuel_for = fuel_for
M.best_fuel = best_fuel
M.refuel = refuel
-- The key everything about pieces is counted by: item and quality.
local function key_of(item, quality) return item .. "/" .. quality end
-- Lays the whole grid out as `plan` when what is missing didn't fit round what stays: each piece is moved to its place (grid.move keeps
-- its charge); only one that stands in another's way comes out, and gets its charge written back when it goes in again (no call of the
-- game's puts a charged piece in). Returns {[key] = how many of the plan couldn't be put}.
local function relayout(grid, inv, plan)
  local pieces = {}
  for _, q in ipairs(grid.equipment) do
    if KINDS[q.type] then
      local k = key_of(item_of(q), quality_name(q.quality))
      pieces[k] = pieces[k] or {}
      table.insert(pieces[k], q)
    end
  end
  for _, list in pairs(pieces) do table.sort(list, function(a, b) return a.energy > b.energy end) end
  local moving, placing = {}, {}
  for _, p in ipairs(plan) do
    local list = pieces[key_of(p.c.item, p.c.quality)]
    if list and #list > 0 then moving[#moving + 1] = {p = p, q = table.remove(list, 1)}
    else placing[#placing + 1] = {p = p} end
  end
  for _, k in ipairs(sorted.keys(pieces)) do
    for _, q in ipairs(pieces[k]) do take_to(grid, q, inv) end
  end
  while #moving > 0 do
    local moved = false
    for i = #moving, 1, -1 do
      local m = moving[i]
      local at = m.q.position
      if (at.x == m.p.x and at.y == m.p.y) or grid.move{equipment = m.q, position = {m.p.x, m.p.y}} then
        table.remove(moving, i)
        moved = true
      end
    end
    if not moved then
      local m = table.remove(moving)
      placing[#placing + 1] = {p = m.p, energy = m.q.energy}
      take_to(grid, m.q, inv)
    end
  end
  local failed = {}
  for _, m in ipairs(placing) do
    local p = m.p
    local q = put_from(grid, inv, p.c.item, p.c.eq, p.c.quality, {p.x, p.y})
    if q then
      if m.energy then q.energy = math.min(m.energy, q.max_energy) end
    else
      local k = key_of(p.c.item, p.c.quality)
      failed[k] = (failed[k] or 0) + 1
    end
  end
  return failed
end
-- What grid_fill plans with: the equipment staying put, the grid's own that may move, the pool of both and of `inv`'s, and the robots.
local function grid_inputs(grid, inv, keep, carry, only)
  local fixed, mine, pool = {}, {}, {}
  for _, q in ipairs(grid.equipment) do
    if keep or not KINDS[q.type] then fixed[#fixed + 1] = q
    else
      mine[#mine + 1] = q
      pool_add(pool, item_of(q), quality_name(q.quality), 1, true)
    end
  end
  local left = {}
  for name, n in pairs(only or {}) do left[name] = n end
  for _, s in ipairs(inv.get_contents()) do
    if not only then pool_add(pool, s.name, s.quality, s.count)
    elseif (left[s.name] or 0) > 0 then
      local n = math.min(s.count, left[s.name])
      left[s.name] = left[s.name] - n
      pool_add(pool, s.name, s.quality, n)
    end
  end
  for _, c in ipairs(carry and carry.pieces or {}) do
    for _, p in ipairs(pool) do
      if p.item == c.item and p.quality == c.quality then p.fitted = math.min((p.fitted or 0) + 1, p.count) end
    end
  end
  -- (The robots there are: held, in the network, carried over. A roboport already worn stays while the engineer has any robots at all
  -- or its fitted roboport had them - it is never taken out because they are all in it.)
  local robots = math.max(fleet(grid, inv), carry and carry.robots or 0)
  if robots == 0 then
    for _, p in ipairs(pool) do if p.fitted and prototypes.equipment[p.eq].type == "roboport-equipment" then robots = 1 end end
  end
  return fixed, mine, pool, robots
end
-- plan_grid of `pool` in `grid`, with the fuel and remotes `inv` holds.
local function plan_for(grid, inv, fixed, pool, robots)
  return plan_grid(grid.width, grid.height, grid.prototype.equipment_categories, fixed, pool, robots, M.fuel_in(inv),
    function(name) local r = remote_for(name) return r ~= nil and inv.get_item_count(r) > 0 end)
end
-- What a `plan` (beside `fixed`) gives of what equipment of `kind` is for, and the draw it has to carry.
local function given(kind, plan, fixed, robots)
  local total, gen, use, peak, buffer = 0, 0, 0, 0, 0
  local function add(eq)
    local f = facts(eq, robots)
    if not f then return end
    gen, use, peak, buffer = gen + f.gen, use + f.use, peak + f.peak, buffer + f.buffer
    if f.kind ~= kind then return end
    if kind == "shield" then total = total + eq.get_shield()
    elseif kind == "movement" then total = total + eq.get_movement_bonus() * 100
    elseif kind == "weapon" then total = total + f.dps
    elseif kind == "roboport" then total = total + ((read(eq, "logistic_parameters") or {}).robot_limit or 0)
    elseif kind == "inventory" or kind == "belt" or kind == "vision" then total = total + 1 end
  end
  for _, q in ipairs(fixed) do add(q.prototype) end
  for _, p in ipairs(plan) do add(prototypes.equipment[p.c.eq]) end
  -- (Power counts for what draws it, batteries for the bursts past the generation.)
  if kind == "power" then total = math.min(gen, use) / 1000
  elseif kind == "battery" then total = math.min(buffer, math.max(use + peak - gen, 0) * BURST_SECONDS) / 1000 end
  return total, gen
end
local BRINGS = {power = "+%d kW for what draws it", battery = "+%d kJ for the bursts", shield = "+%d shield HP", movement = "+%d%% speed",
  weapon = "+%d damage a second", roboport = "+%d robots", inventory = "more inventory", belt = "belt immunity", vision = "night vision"}
-- Which of `items` (equipment items, one of each to be had) the grid plan would fit beside what `grid` and `inv` hold, and gain by:
-- {{item, kind, gain, brings}, ...}. The one answer to "is it worth crafting": plan_grid's own, as grid_fill would ask it.
local function offers(grid, inv, items)
  local out = {}
  if #items == 0 then return out end
  local fixed, _, pool, robots = grid_inputs(grid, inv)
  local base = plan_for(grid, inv, fixed, pool, robots)
  local function used(plan, item)
    local n = 0
    for _, p in ipairs(plan) do if p.c.item == item then n = n + 1 end end
    return n
  end
  for _, item in ipairs(items) do
    local with = {}
    for i, p in ipairs(pool) do with[i] = {item = p.item, quality = p.quality, eq = p.eq, count = p.count, fitted = p.fitted} end
    pool_add(with, item, "normal", 1)
    local plan = plan_for(grid, inv, fixed, with, robots)
    if used(plan, item) > used(base, item) then
      local kind = KINDS[prototypes.item[item].place_as_equipment_result.type]
      local before, powered = given(kind, base, fixed, robots)
      local after, gen = given(kind, plan, fixed, robots)
      local gain, brings = after - before, nil
      -- (A grid with no power at all: its first generator is what lets anything else go in.)
      if kind == "power" and powered <= 0 then gain, brings = gen / 1000, "+%d kW, the grid has no power" end
      if gain >= 0.5 then out[#out + 1] = {item = item, kind = kind, gain = gain, brings = string.format(brings or BRINGS[kind], math.floor(gain + 0.5))} end
    end
  end
  return out
end
-- Fits `grid` to the best plan of what it holds and what `inv` holds: what the plan doesn't want comes out into `inv` (`keep`: only
-- add, what is in stays put; a vehicle's grid is the owner's). Returns the names added, the ones left out of the grid though held,
-- and the ones taken out. Items leave the inventory only when they went in.
-- Nothing goes in, so nothing comes out. `carry`: what has just come out of another grid (an armor swap): `robots` that were in its
-- network, `pieces` ({item, quality}) that were worn. `only`: {item = count}: of `inv` only
-- these items, at most that many, are put in (an `insert` of one kind of equipment into a vehicle's grid).
local function grid_fill(grid, inv, keep, carry, only)
  local fixed, mine, pool, robots = grid_inputs(grid, inv, keep, carry, only)
  local plan = plan_for(grid, inv, fixed, pool, robots)
  local before, after, names = {}, {}, {}
  for _, q in ipairs(mine) do
    local quality = quality_name(q.quality)
    local k = key_of(item_of(q), quality)
    before[k] = (before[k] or 0) + 1
    names[k] = item_of(q) .. (quality ~= "normal" and (" (" .. quality .. ")") or "")
  end
  for _, p in ipairs(plan) do
    local k = key_of(p.c.item, p.c.quality)
    after[k] = (after[k] or 0) + 1
    names[k] = p.c.item .. (p.c.quality ~= "normal" and (" (" .. p.c.quality .. ")") or "")
  end
  local adds = false
  for k, n in pairs(after) do adds = adds or n > (before[k] or 0) end
  local fitted, removed, nofit = {}, {}, {}
  if not adds then after = before
  else
    -- (Room for all of it first: nothing is dropped.)
    if #mine > 0 and inv.count_empty_stacks() < #mine then return {}, {}, {} end
    -- What stays stays where it is, with the charge it has: only the surplus comes out (the least charged first) and only what is
    -- missing goes in (put where it fits). Taking everything out and putting it back left every piece empty - exoskeletons without a
    -- charge, no movement bonus - and moved what the plan kept. If the missing pieces don't fit round the kept ones, the whole grid is
    -- laid out as planned (relayout).
    local order = {}
    for _, q in ipairs(mine) do order[#order + 1] = q end
    table.sort(order, function(a, b) return a.energy > b.energy end)
    local kept = {}
    for _, q in ipairs(order) do
      local k = key_of(item_of(q), quality_name(q.quality))
      if (kept[k] or 0) < (after[k] or 0) then kept[k] = (kept[k] or 0) + 1
      else take_to(grid, q, inv) end
    end
    local used, fits = {}, true
    for _, p in ipairs(plan) do
      local k = key_of(p.c.item, p.c.quality)
      if (used[k] or 0) < (kept[k] or 0) then used[k] = (used[k] or 0) + 1
      elseif fits then fits = put_from(grid, inv, p.c.item, p.c.eq, p.c.quality) ~= nil end
    end
    if not fits then
      for k, n in pairs(relayout(grid, inv, plan)) do after[k] = after[k] - n end
    end
    for _, k in ipairs(sorted.keys(names)) do
      local n = (after[k] or 0) - (before[k] or 0)
      if n > 0 then fitted[#fitted + 1] = names[k] .. " x" .. n
      elseif n < 0 then removed[#removed + 1] = names[k] .. " x" .. -n end
    end
  end
  for _, p in ipairs(pool) do
    if (after[key_of(p.item, p.quality)] or 0) < p.count then nofit[#nofit + 1] = p.item end
  end
  table.sort(fitted); table.sort(removed); table.sort(nofit)
  local fuelled = refuel(grid, inv)
  if #fuelled > 0 then fitted[#fitted + 1] = "fuel " .. table.concat(fuelled, ", ") end
  return fitted, nofit, removed, plan
end
-- The power note for a grid: what it makes against what it draws all the time and in bursts, and what covers those.
local function power_note(grid, robots)
  if not (grid and grid.valid) then return nil end
  local gen, use, peak, buffer = power_of(grid.equipment, robots)
  local burst = use + peak
  if burst <= 0 then return end
  if gen <= 0 then return "what draws power in the grid has no generator: it stops when the batteries are empty" end
  local function kw(v) return math.floor(v / 1000) end
  local text = "generation " .. kw(gen) .. " kW, sustained " .. kw(use) .. " kW, burst " .. kw(burst) .. " kW"
  if use > gen then text = text .. ": short even without bursts, the batteries drain"
  elseif burst > gen then text = text .. (buffer > 0 and (" covered by batteries for " .. math.floor(buffer / (burst - gen)) .. " s") or ": no battery for the bursts")
  else text = text .. " (all covered by generation)" end
  if grid.max_solar_energy * 60 >= 1 and grid.max_solar_energy * 60 >= gen - use then text = text .. "; solar panels give no power at night" end
  return text
end
local REACH = 12 -- tiles: arm serves a vehicle (guns, fuel, grid) from where the engineer stands within this, and walks to one farther
-- Vehicles of the force within REACH of the engineer that are its to get into (route.free_for).
local function vehicles_near(rec)
  local e, out = rec.entity, {}
  for _, v in ipairs(route.vehicles(e, REACH)) do
    if route.free_for(rec, v) then out[#out + 1] = v end
  end
  return out
end
-- What the engineer wears and what is in its grid (observe and arm report it from here).
function M.equipment(rec)
  local e = rec.entity
  if not (e and e.valid) then return nil end
  local armor = e.get_inventory(defines.inventory.character_armor)
  local worn = armor and armor[1]
  if not (worn and worn.valid_for_read) then return nil end
  return {armor = worn.name, grid = grid_report(worn.grid, robots_in(e.get_main_inventory()))}
end

---------------------------------------------------------------------------
-- arm

---------------------------------------------------------------------------
-- Equipment inserted into something with an equipment grid (a spidertron, a tank): the grid takes it, never the trunk.

-- Why a grid took none of `item`, from the prototypes: the categories it takes, the cells left, the power rule. `generator`: one that
-- can be crafted, to name.
local function why_unfitted(grid, item, generator)
  local eq = prototypes.item[item].place_as_equipment_result
  local accepts, kinds = {}, {}
  for _, c in ipairs(grid.prototype.equipment_categories) do accepts[c] = true; kinds[#kinds + 1] = c end
  local fits = false
  for _, c in ipairs(eq and eq.equipment_categories or {}) do fits = fits or accepts[c] end
  if not fits then
    return "this grid takes only " .. table.concat(kinds, ", ") .. " equipment; " .. item .. " is " .. table.concat(eq.equipment_categories or {}, ", ")
  end
  local used = 0
  for _, q in ipairs(grid.equipment) do used = used + q.shape.width * q.shape.height end
  local free = grid.width * grid.height - used
  local need = eq.shape.width * eq.shape.height
  if free < need then return "no room: " .. free .. " free cells of " .. grid.width * grid.height .. ", it needs " .. need end
  if KINDS[eq.type] ~= "power" and power_of(grid.equipment) <= 0 then
    return "the grid has no working generator and none held works: " .. (generator and ("craft " .. generator) or "get one") .. ", then defense arm again"
  end
  if eq.burner_prototype then return "it burns fuel and none of its kind is in the pack" end
  if not has_room(grid, eq) then
    return "no free space of its " .. eq.shape.width .. "x" .. eq.shape.height .. " shape round what is fitted"
  end
  return "the fitted generators don't carry what it draws: add a generator"
end
M.why_unfitted = why_unfitted
-- The `insert` of equipment into a target with an equipment grid (jobs' insert kind calls it): fitted by the grid plan, only added (what the
-- vehicle already has stays), and said where it went; when none fits, the reason, and the items stay in the pack.
jobs.insert_equipment = function(rec, job)
  local e, v = rec.entity, job.target
  local item = job.item
  local main = e.get_main_inventory()
  if prototypes.item[item].type == "gun" then
    local ok, guns = pcall(function() return gunproto.guns(v.prototype) end)
    local names = {}
    for _, g in ipairs(ok and guns or {}) do names[#names + 1] = g.name end
    util.fail(route.name(v) .. "'s guns are built into it (" .. (#names > 0 and table.concat(names, ", ") or "none") .. "): " .. item ..
      " can't be inserted or changed. Nothing was put in. Its ammo slots take ammo: insert the ammo, or call defense arm, which loads every gun of a vehicle near me")
  end
  local function held() -- (of every quality)
    local n = 0
    for _, s in ipairs(main.get_contents()) do if s.name == item then n = n + s.count end end
    return n
  end
  local count = math.min(job.count or held(), held())
  if count <= 0 then util.fail("No " .. item .. " in inventory") end
  local before = held()
  local fitted, nofit = grid_fill(v.grid, main, true, nil, {[item] = count})
  local put = before - held()
  -- (The plan leaves out what draws power with no generator in the grid yet; asked to put it there, it goes where it physically fits and the
  -- result says what powers it - the generators may come next.)
  local eq = prototypes.item[item].place_as_equipment_result
  local forced = 0
  for _, s in ipairs(main.get_contents()) do
    if s.name == item and eq then
      for _ = 1, math.min(s.count, count - put - forced) do
        if not put_from(v.grid, main, item, eq.name, s.quality) then break end
        forced = forced + 1
      end
    end
  end
  put = put + forced
  if put <= 0 then
    util.fail(route.name(v) .. "'s equipment grid took no " .. item .. ": " .. why_unfitted(v.grid, item) .. ". " .. item .. " stays in my pack (not put in the trunk)")
  end
  return {inserted = put, item = item, into = route.name(v) .. "'s equipment grid", fitted = #fitted > 0 and fitted or nil,
    did_not_fit = #nofit > 0 and nofit or nil, grid = grid_report(v.grid, robots_in(main)),
    note = "Put into its grid by the grid plan (what it already had fitted stays)" .. (forced > 0 and (", " .. forced .. " where it physically fits: " ..
      (power_note(v.grid, robots_in(main)) or "no power figure for it")) or "") ..
      (put < count and (". " .. (count - put) .. " did not fit - " .. why_unfitted(v.grid, item)) or "")}
end

return {fuel_categories = fuel_categories, REACH = REACH, has_room = has_room, KINDS = KINDS, fleet = fleet, fuel_for = fuel_for, grid_fill = grid_fill, offers = offers, best_fuel = best_fuel, put_from = put_from, take_to = take_to, grid_report = grid_report, grid_why = grid_why, plan_grid = plan_grid, pool_add = pool_add, power_note = power_note, power_of = power_of, quality_name = quality_name, refuel = refuel, remote_for = remote_for, robots_in = robots_in, vehicles_near = vehicles_near}
