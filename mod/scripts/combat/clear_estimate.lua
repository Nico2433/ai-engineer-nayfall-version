-- Clear plans: the estimates and the turret, vehicle, foot, siege and atomic plans, and the route's threat.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local gunproto = require("scripts.core.gun_proto")
local handcraft = require("scripts.core.handcraft")
local util = require("scripts.core.util")
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")
local supply_given = require("scripts.job.supply_given")
local supply = require("scripts.job.supply")
local threat = require("scripts.knowledge.threat")
local compat = require("scripts.compat.loader")
local defense = require("scripts.combat.defense")
local arms = require("scripts.knowledge.arms")
require("scripts.combat.vehicle")
local M = require("scripts.combat.clear_shared")
local clear_scan = require("scripts.combat.clear_scan")
local clear_edge = require("scripts.combat.clear_edge")
local standoff = clear_edge.standoff
local LINK = clear_scan.LINK
local MARGIN = clear_scan.MARGIN
local TURRET_CAP = clear_scan.TURRET_CAP
local alive = clear_scan.alive
local craftable = clear_scan.craftable
local dash = clear_scan.dash
local fight = clear_scan.fight
local foes = clear_scan.foes
local healing = clear_scan.healing
local keeping_up = clear_scan.keeping_up
local positions = clear_scan.positions
local foot_cost, shield_of, walk_seconds = clear_scan.foot_cost, clear_scan.shield_of, clear_scan.walk_seconds
local turret_need = require("scripts.combat.turret_need")
local siege_positions = require("scripts.combat.clear_siege_spot").positions
local reach_of = clear_scan.reach_of
local targets = clear_scan.targets
local worm_range = clear_scan.worm_range

-- The turret creep plan for a group, or nil and why not.
-- What a group is expected to bring, for weighing turrets and their ammo: its members and what the nests spawn, by family; the turrets
-- are put facing the nest, so their arcs count as facing the threat.
-- How far apart creeping turrets stand: close, unless the enemies splash (then a splash diameter between centers, within what the rows allow).
function M.gap_for(expect)
  local splash = threat.splash(expect.enemies)
  -- (Spacing them for the splash was measured to lose turrets, as in fortify: the gap stays close; the splash is reported.)
  return 2.2 + 0 * splash
end
local function expect_of(e, group, reach_first)
  local list = {}
  for _, f in ipairs(foes(e, group)) do list[#list + 1] = threat.entry(f.proto, f.n, f.health / f.n) end
  return {enemies = list, bearing = true, reach_first = reach_first}
end
-- Electric turrets (lasers, tesla) held, in the chests the engineer may take from, or makeable, that reach past `reach` - said when an ammo
-- turret is out-ranged, since they need a power supply at the nest and the engineer carries none that far ("nothing portable").
local function electric_note(rec, reach)
  local e = rec.entity
  local names = arms.electric_turret_items()
  local have = {}
  for _, st in ipairs((supply_given.holdings(jobs.allowed_chests(rec, nil, nil, true)))) do have[st.name] = true end
  local out = {}
  for _, n in ipairs(names) do
    local ok, ap = pcall(function() return gunproto.attack(prototypes.item[n].place_result) end)
    local recipe = handcraft.enabled_for(e.force, n)
    if ok and ap and (ap.range or 0) > reach and (e.get_item_count(n) > 0 or have[n] or (recipe and recipe.enabled)) then
      out[#out + 1] = n .. " (reach " .. math.floor(ap.range) .. ")"
    end
  end
  if #out == 0 then return "" end
  return "; " .. table.concat(out, ", ") .. " would out-reach it, but electric turrets need a power supply on the spot and I carry none that far (a pole line or portable power to the nest first)"
end
-- ", 22 x (30 wanted, 8 held or makeable)" when `have` is under `need`, with x added to `short` ({item, total}); else "".
-- (`turrets`: it is for turrets, so what is to be held in all counts the gun's part on top: util.turret_total.)
local function lacking(e, short, item, need, have, turrets)
  if have >= need then return "" end
  short[#short + 1] = {item, turrets and util.turret_total(e, item, need) or need}
  short.missing = (short.missing or 0) + need - have
  return ", " .. (need - have) .. " " .. item .. " (" .. need .. " wanted, " .. have .. " held or makeable from the pack)"
end
local function turret_plan(rec, group)
  local e = rec.entity
  local held = function(n) return util.turret_spare(e, n) end
  local expect = expect_of(e, group, true)
  local turret, turret_why = arms.item_for(e.force, "ammo-turret", held, e, nil, expect)
  if not turret then return nil, "no gun turret can be made yet" end
  local proto = prototypes.item[turret].place_result
  local cats = arms.categories(gunproto.attack(proto))
  -- (Ammo by what it does against the enemies expected, as the turret was chosen: ten held, else hand-craftable, else any held, else researched.)
  -- (The kind is chosen by all that is held, the gun's part too; how many there are for turrets is counted without it.)
  local ammo = arms.supply{e = e, cats = cats, force = e.force, ap = gunproto.attack(proto), enemies = expect.enemies, turret = proto.name,
    full = 10, recipe = true}
  if not ammo then return nil, "no ammo for " .. turret .. " can be made yet" end
  local ap = gunproto.attack(proto)
  -- Out-ranged by a worm, trade damage for reach when an ammo held reaches past it: the range an ammo gives is the turret's times its
  -- range modifier.
  local reach_note
  local worm_reach = 0
  for _, t in ipairs(group) do worm_reach = math.max(worm_reach, worm_range(t)) end
  local function range_of(a) return arms.range_with(ap, a) end
  if worm_reach > range_of(ammo) then
    local far, far_r
    -- (The held ammo, ten or more, with the longest reach that is no area ammo.)
    far = arms.pick{holder = util.for_turrets(e), cats = cats, least = 10, filter = function(n) return threat.blast(n) == 0 end, score = range_of}
    far_r = far and range_of(far)
    if far and far_r <= range_of(ammo) then far, far_r = nil, nil end
    if far then
      reach_note = ammo .. " reaches " .. math.floor(range_of(ammo)) .. ", " .. far .. " " .. math.floor(far_r) .. " (past the " .. math.floor(worm_reach) .. " of the worms)"
      ammo = far
    end
  end
  ap = setmetatable({range = range_of(ammo)}, {__index = ap})
  if compat.keep_out() >= ap.range then
    return nil, "this map's mods don't let me build within " .. compat.keep_out() .. " tiles of a nest, and " .. turret ..
      " reaches " .. math.floor(ap.range) .. ": no assault with turrets"
  end
  if (ap.min_range or 0) > ap.range - 8 then
    return nil, turret .. " can't hit closer than " .. math.floor(ap.min_range) .. " tiles: no good against a nest it has to creep up on"
  end
  local stats = threat.shot_stats(e.force, ap, ammo, proto.name)
  local need, resisted = turret_need.need(e, group, foes(e, group), proto, ammo, stats)
  if not need then return nil, resisted .. " resists " .. ammo .. ": better ammo is needed" end
  local n, magazines, seconds = need.n, need.magazines, need.seconds
  local _, stand, _, _, depth = positions(e, group, ap.range)
  local cost, health = dash(e, group, stand, depth)
  if cost > (health or 0) * 0.5 and depth > 0 then
    local worst, r = nil, 0
    for _, t in ipairs(group) do if worm_range(t) > r then worst, r = t, worm_range(t) end end
    return nil, "the " .. worst.name .. " out-ranges " .. turret .. " (" .. math.floor(r) .. " against " .. math.floor(ap.range) ..
      " tiles) and no side lets me place turrets without standing in its reach for too long (about " .. math.floor(cost) ..
      " damage): artillery, a tank or a spidertron, or much better armor" .. electric_note(rec, r)
  end
  local turrets, rounds = held(turret) + craftable(e, turret), held(ammo) + craftable(e, ammo)
  if n > TURRET_CAP then
    return nil, "too strong for " .. turret .. " with " .. ammo .. " (it would take " .. n .. " at once, over " .. TURRET_CAP ..
      "): better ammo, or artillery"
  end
  if turrets < n or rounds < magazines then
    local short = {}
    local why = lacking(e, short, turret, n, turrets) .. lacking(e, short, ammo, magazines, rounds, true)
    short.way, short.said = turret .. " turrets", "short " .. why:sub(3)
    return nil, short.said, short
  end
  return {turret = turret, proto = proto.name, ammo = ammo, n = n, each = math.ceil(magazines / n), range = ap.range, why = reach_note,
    seconds = seconds, cost = cost, depth = depth, choice = turret_why, gap = M.gap_for(expect), splash = threat.splash(expect.enemies)}
end
local clear_vehicle = require("scripts.combat.clear_vehicle")
local retarget, vehicle_plan, board_load = clear_vehicle.retarget, clear_vehicle.vehicle_plan, clear_vehicle.board_load
local fleet_guns, wreck_limit = clear_vehicle.fleet_guns, clear_vehicle.wreck_limit
-- On foot (what it wears, carries and can eat against what the group does to it), judged by the estimate and not by a rule on the
-- worms' size: one target at a time from the group's edge (the nearest to where it stands, then the nearest to that one: along the
-- edge), each shot from `range - 3` outside it, only the worms whose reach covers that spot hurting it meanwhile, plus the closing
-- in under a worm that out-ranges the gun, and what the nests send (units: half their bites land before they die). Area ammo
-- (explosive rockets) counts when the spot is beyond its blast and margin; the other gun takes over when something comes close.
-- `explicit`: the owner asked for it on foot - then it goes unless the estimate is hopeless (more than it can take), else only when
-- the damage stays under 60% of what it can take. `tune.foot_fudge` (2.5): measured fights (defense vehammo foot-*) against the prediction - lone medium and big worms cost
-- 2.0-2.3 times the ideal-shooting figure, every other set-up less.
-- `threat.unit_dps(proto, resist, true)` with no factor is no replacement. Predicted with the factor / with that figure / taken:
-- medium worm 211 / 310 (refused) / 196; the same with a shield 230 / 296 / 42; big worm with a shield 703 / 2477 / refused.
local TUNE = clear_vehicle.tune -- (one table with the vehicle plan's: wreck_limit)
TUNE.foot_fudge = 2.5 -- (the test sets 1.0 to measure the model alone; `vehammo` foot-*)
local function past(gun, slot, stats)
  return "the " .. slot.name .. " of the " .. gun.name .. " flies past anything nearer than " .. math.floor(stats.dead) .. " tiles: no gun against what bites"
end
local function foot_plan(rec, group, explicit)
  local e = rec.entity
  local list = alive(group)
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local shield = shield_of(e)
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local best, why = nil, "on foot: no loaded gun"
  local units = {}
  for _, f in ipairs(foes(e, list)) do if f.proto.type == "unit" then units[#units + 1] = f end end
  -- (Which of its guns takes over from an area one when something comes close: any loaded one that blasts nothing.)
  local alt
  for i = 1, #guns do
    if guns[i].valid_for_read and slots[i].valid_for_read and threat.blast(slots[i].name) == 0 then alt = alt or i end
  end
  for i = 1, #guns do
    local gun, slot = guns[i], slots[i]
    local blast = (gun.valid_for_read and slot.valid_for_read) and threat.blast(slot.name) or 0
    local ap = gun.valid_for_read and gunproto.attack(gun.prototype)
    local reach = (ap and slot.valid_for_read) and arms.range_with(ap, slot.name) or 0
    -- (8 tiles: the atomic plan's kind, BIG_BLAST below; not a bomb's line, threat.BOMB_BLAST.)
    if gun.valid_for_read and slot.valid_for_read and blast > 8 then
      why = "on foot: " .. slot.name .. " blasts " .. math.floor(blast) .. " tiles: the atomic rocket's own plan fires it, not a fight on foot"
    elseif gun.valid_for_read and slot.valid_for_read and blast > 0 and reach - 3 < blast + arms.BLAST_MARGIN then
      why = "on foot: " .. slot.name .. "'s blast (" .. math.floor(blast) .. " tiles and " .. arms.BLAST_MARGIN .. " of margin) reaches the spot " .. gun.name ..
        " shoots from (" .. math.floor(reach - 3) .. " tiles from the target)"
    elseif gun.valid_for_read and slot.valid_for_read then
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local stand_d = reach - 3
      local pos, left, total, worms_cost, worms_raw, bad = {x = e.position.x, y = e.position.y}, {}, 0, 0, 0, nil
      if stats.dead and #units > 0 then bad = past(gun, slot, stats) end
      local covered = 0
      for _, t in ipairs(list) do left[#left + 1] = t end
      -- (A group of hundreds: the per-prototype figures are worked out once, and the count stops as soon as the worms alone are more
      -- than it could take with every healing item it holds - the verdict is the same, the rest of the sum would only be longer.)
      local memo = {}
      local function figures(proto)
        local f = memo[proto.name]
        if not f then
          local secs, res = fight({{proto = proto, n = 1}}, slot.name, rate, mult, resist, true)
          local _, raw = fight({{proto = proto, n = 1}}, slot.name, rate, mult, {}, true)
          f = {secs = secs, res = res, raw = raw}
          memo[proto.name] = f
        end
        return f
      end
      local ceiling = (e.health + healing(e, 1e6)) * (explicit and 1 or 0.6 / MARGIN)
      local stopped
      while #left > 0 and not bad and not stopped do
        local k, kd = 1, nil
        for j, t in ipairs(left) do
          local d = util.distance(pos, t.position)
          if not kd or d < kd then k, kd = j, d end
        end
        local t = table.remove(left, k)
        local own = figures(t.prototype)
        local secs, mine, mine_raw = own.secs and own.secs * t.health / t.prototype.get_max_health(), own.res, own.raw
        if not secs then bad = mine .. " resists " .. slot.name
        else
          -- Where it stands for this one: stand_d out from it on the side it came from.
          local dx, dy = pos.x - t.position.x, pos.y - t.position.y
          local len = math.max(math.sqrt(dx * dx + dy * dy), 0.1)
          local stand = {x = t.position.x + dx / len * math.min(stand_d, len), y = t.position.y + dy / len * math.min(stand_d, len)}
          local dps, dps_raw, depth = 0, 0, 0
          for _, w in ipairs(left) do
            if w.type == "turret" and util.distance(stand, w.position) <= worm_range(w) + 1 then
              local wf = figures(w.prototype)
              dps, dps_raw = dps + (wf.res or 0), dps_raw + (wf.raw or 0)
              depth = math.max(depth, worm_range(w) - util.distance(stand, w.position))
              covered = covered + 1
            end
          end
          -- (The one it shoots at, if it is a worm that reaches the spot, and the way in under whoever out-ranges the gun.)
          if t.type == "turret" and worm_range(t) >= stand_d - 1 then
            dps, dps_raw = dps + (mine or 0), dps_raw + (mine_raw or 0)
            depth = math.max(depth, worm_range(t) - stand_d)
          end
          local exposed = secs + walk_seconds(e, math.max(depth, 0))
          worms_cost, worms_raw = worms_cost + dps * exposed, worms_raw + dps_raw * exposed
          total = total + secs
          local so_far, taken = foot_cost(shield, worms_cost * TUNE.foot_fudge, worms_raw * TUNE.foot_fudge)
          if so_far - taken > ceiling then stopped = true end
        end
        pos = {x = t.position.x, y = t.position.y}
      end
      local useconds, uincoming, ublasts, uraw = 0, 0, 0, 0
      if #units > 0 and not bad then
        useconds, uincoming, ublasts = fight(units, slot.name, rate, mult, resist, true)
        -- (No time: the rounds can't hurt one of them, named in its place.)
        if not useconds then bad = uincoming .. " resists " .. slot.name
        else
          local _, raw = fight(units, slot.name, rate, mult, {}, true)
          uraw = raw or 0
        end
      end
      if bad then why = "on foot: " .. bad
      else
        local seconds = total
        local busy = keeping_up(e, list, slot.name, rate, mult)
        seconds = seconds / math.max(1 - busy, 0.01)
        -- (On foot it shoots what comes before it bites: half their deaths happen by it.)
        local resisted = worms_cost + (uincoming or 0) * seconds / 2 + (ublasts or 0) / 2
        local raw = worms_raw + uraw * seconds / 2 + (ublasts or 0) / 2
        local cost, absorbed = foot_cost(shield, resisted * TUNE.foot_fudge, raw * TUNE.foot_fudge)
        local healed = healing(e, seconds)
        local budget = e.health + shield + healed
        local rounds = e.get_item_count(slot.name) * math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        local numbers = string.format("about %d damage over %.0f s (%d worm reaches over the spot, units %.0f a second) against %d health, %d shield and %d healing",
          math.floor(cost), seconds, covered, uincoming or 0, math.floor(e.health), math.floor(shield), math.floor(healed))
        if stopped then numbers = numbers .. string.format(" (counted only %d of %d targets: already over)", #list - #left, #list) end
        local health = e.health + healed
        local limit = absorbed + (explicit and health or health * 0.6 / MARGIN)
        if busy >= 0.7 then why = "on foot: the nests spawn faster than " .. gun.name .. " kills"
        elseif cost > limit then
          why = "on foot: " .. numbers .. (explicit and ": more than it can take. " or " (not asked for on foot, so under 60% of what it can take): ") ..
            string.format("what would make it possible: %d more health, shield or healing (better armor or shields), or a gun that reaches past the worms (mine reaches %d tiles)",
              math.ceil(cost - limit), math.floor(reach))
        -- (The rounds are for what the nests send as well. The damage above counts their time apart: the factor on it was measured so.)
        elseif rounds < threat.rounds_for(slot.name, (seconds + useconds) * rate * 1.5) then why = "on foot: not enough " .. slot.name
        elseif not best or cost < best.expected then
          best = {gun = i, range = reach, ammo = slot.name, seconds = seconds, blast = blast, alt = blast > 0 and alt or nil, expected = cost, budget = budget,
            estimate = {method = "on foot", gun = gun.name, ammo = slot.name, expected_damage = math.floor(cost), seconds = math.floor(seconds), budget = math.floor(budget), numbers = numbers}}
        end
      end
    end
  end
  return best, why
end
local function loaded_artillery(e, group)
  local reach = {}
  for _, a in ipairs(defense.artillery_of(e)) do
    if a.get_item_count() > 0 then
      local _, manual = defense.ranges(a)
      for _, t in ipairs(group) do
        if util.distance(a.position, t.position) <= manual then reach[#reach + 1] = a break end
      end
    end
  end
  return reach[1] ~= nil
end
-- A nest or worm not in the group whose reach covers the spidertron's way there (it walks straight).
local function in_the_way(e, group)
  local from, to = e.position, group[1].position
  for _, t in ipairs(group) do if util.distance(from, t.position) < util.distance(from, to) then to = t.position end end
  local len = geometry.distance(from, to)
  local mine = {}
  for _, t in ipairs(group) do mine[t.unit_number] = true end
  for _, t in ipairs(targets(e, geometry.toward(from, to, len / 2), len / 2 + 50)) do
    if not mine[t.unit_number] then
      local p = t.position
      local along, off = geometry.along(from, to, p)
      local ok, ap = pcall(function() return gunproto.attack(t.prototype) end)
      -- (Short of the last stretch, where the group's own neighbours stand.)
      if along > 0 and along < len - LINK and off < math.max(ok and ap and ap.range or 0, 16) + 4 then
        return t
      end
    end
  end
end

-- How to take a group: {method, ...} or nil and why each way fails.
---------------------------------------------------------------------------
-- Enemies that roam: units, spider units and segmented units belong to no nest group, so nothing above counts them, and one big one
-- on the way killed an engineer that had planned 9 turrets for the nest it was going to.
local ROAMER_SEEN = 45   -- tiles from a point of the route that roaming enemies are looked for
-- The hostile mobile things within `radius` of `at`.
local function roamers(e, at, radius)
  return enemies.near(e.surface, e.force, at, radius, enemies.ROAMING_TYPES)
end
-- Of `list`, what our guns and turrets will fire at: a force our side holds a cease-fire with is hostile (it attacks us) but they
-- leave it alone. Second, the first force spared.
local function fired_at(e, list)
  local out, spared = {}, nil
  for _, t in ipairs(list) do
    if e.force.is_enemy(t.force) then out[#out + 1] = t else spared = spared or t.force.name end
  end
  return out, spared
end
-- Whether the engineer on foot comes through meeting `units` (nothing spawns more): nil when it does, else why not. The guns it has
-- loaded against their resistances, what they deal to its armor, over the time it takes, against its health, shield and healing.
local function outmatched(rec, units)
  local e = rec.entity
  if #units == 0 or e.vehicle then return nil end
  local by, list = {}, {}
  for _, u in ipairs(units) do
    local f = by[u.name]
    if not f then f = {proto = u.prototype, n = 0}; by[u.name] = f; list[#list + 1] = f end
    f.n = f.n + 1
  end
  -- (What it can't tell the harm of, it doesn't come through.)
  for _, f in ipairs(list) do
    local unread = threat.bite(f.proto).unread
    if unread then return "the harm of " .. f.proto.name .. " can't be read: " .. unread end
  end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local shield = shield_of(e)
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local why, short = "no loaded gun against them", nil
  for i = 1, #guns do
    local gun, slot = guns[i], slots[i]
    if gun.valid_for_read and slot.valid_for_read and threat.blast(slot.name) == 0 then
      local ap = gunproto.attack(gun.prototype)
      local stats = threat.shot_stats(e.force, ap, slot.name)
      local rate, mult = stats.rate, stats.mult
      local seconds, incoming, blasts = fight(list, slot.name, rate, mult, resist, true)
      if stats.dead then why = past(gun, slot, stats)
      elseif seconds then
        local _, raw = fight(list, slot.name, rate, mult, {}, true)
        -- (No factor here: the 2.5 is the worms'. Measured on groups hunted in the open, this already overstates about threefold.)
        local cost, absorbed = foot_cost(shield, incoming * seconds / 2 + blasts / 2, raw * seconds / 2 + blasts / 2)
        local budget = e.health + shield + healing(e, seconds)
        local rounds = e.get_item_count(slot.name) * math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        local needed = math.ceil(threat.rounds_for(slot.name, seconds * rate * 1.5))
        local survives = (cost - absorbed) * MARGIN <= (budget - shield) * 0.6
        if survives and rounds >= needed then return nil end
        local damage = "about " .. math.floor(cost) .. " damage against " .. math.floor(budget) .. " health, shield and healing with " .. gun.name
        -- (Counted in rounds, said in magazines.)
        local size = math.max(prototypes.item[slot.name].magazine_size or 1, 1)
        local ammo = "not the rounds for them: " .. e.get_item_count(slot.name) .. " magazines of " .. slot.name .. " and about " ..
          math.ceil(needed / size) .. " needed"
        if survives then short = ammo
        else why = damage .. (rounds < needed and ("; and " .. ammo) or "") end
      else why = incoming .. " resists " .. slot.name end
    end
  end
  return short or why
end
-- Tiles from one unit to the next within which they stand together and are met as one crowd. Chosen, not read from the game (a
-- unit's prototype has no call radius): a standing crowd's units are a few tiles apart, hunts were won against groups 15 and more apart.
local TOGETHER = 10
-- Whether the engineer comes through each crowd in `units`, met one at a time (the units of a whole radius don't come at once):
-- nil when it does, else why not and the crowd it is.
local function outmatched_crowd(rec, units)
  local cells, taken = {}, {}
  local function cell(x, y) return x .. "," .. y end
  for i, u in ipairs(units) do
    local k = cell(math.floor(u.position.x / TOGETHER), math.floor(u.position.y / TOGETHER))
    cells[k] = cells[k] or {}
    table.insert(cells[k], i)
  end
  for first, unit in ipairs(units) do
    if not taken[first] then
      taken[first] = true
      local crowd, at = {unit}, 1
      while crowd[at] do
        local p = crowd[at].position
        local x, y = math.floor(p.x / TOGETHER), math.floor(p.y / TOGETHER)
        for dx = -1, 1 do
          for dy = -1, 1 do
            for _, i in ipairs(cells[cell(x + dx, y + dy)] or {}) do
              local q = units[i].position
              if not taken[i] and (p.x - q.x) ^ 2 + (p.y - q.y) ^ 2 <= TOGETHER ^ 2 then
                taken[i] = true
                crowd[#crowd + 1] = units[i]
              end
            end
          end
        end
        at = at + 1
      end
      local why = outmatched(rec, crowd)
      if why then return why, crowd end
    end
  end
end
-- (defense's stance: whether a crowd is one it comes through, on its feet.)
defense.comes_through = function(rec, units) return not rec.entity.vehicle and outmatched(rec, units) == nil end
local function describe_units(units)
  local by, names = {}, {}
  for _, u in ipairs(units) do
    if not by[u.name] then by[u.name] = 0; names[#names + 1] = u.name end
    by[u.name] = by[u.name] + 1
  end
  table.sort(names)
  for i, n in ipairs(names) do names[i] = by[n] .. " " .. n end
  return table.concat(names, ", ")
end
-- The straight way from the engineer to `to`, roaming enemies within ROAMER_SEEN of it, group by group along it: why it isn't
-- safe on foot, or nil.
local function route_threat(rec, to, ignore)
  local e = rec.entity
  if e.vehicle then return nil end
  local from = e.position
  local d = util.distance(from, to)
  local steps = math.max(math.ceil(d / 25), 1)
  local seen = {}
  for i = 0, steps do
    local p = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
    local near = {}
    for _, u in ipairs(roamers(e, p, ROAMER_SEEN)) do
      -- (What stands at the nest itself is part of the nest's own estimate.)
      if not seen[u.unit_number] and util.distance(u.position, to) > 40 and not (ignore and ignore(u)) then
        seen[u.unit_number] = true
        near[#near + 1] = u
      end
    end
    local why = outmatched(rec, near)
    if why then
      return "on foot, " .. describe_units(near) .. " roam near the way (about " .. serpent.line(util.pos(near[1].position)) .. "): " .. why
    end
  end
  return nil
end
-- A siege (the group is too strong, or out-ranges the turrets, to assault): a fortified position just outside every reach of the group
-- (turrets and walls in front, support turrets behind with target filters), and the engineer shooting from it with the gun that out-ranges
-- the worms - range times its ammo's range modifier - worms first, then the nests that feed the waves, the position moving up as they fall.
-- Where the siege stands for `group`: {first (the nearest member), stand, at (turrets), safe, depth (stand's distance to first)}.
-- The gun with the longest effective range, of those loaded or loadable from the pack: {gun slot, ammo, range, rate, mult, name}.
-- None of them reaching `need`: also a gun with no rounds, with those it could have (in the stores or researched: `dry`), which the
-- plan then lacks and `clear` makes.
local function long_gun(rec, need, enemies_expected)
  local e = rec.entity
  local guns, slots, best = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo), nil
  local function take(i, gun, ap, ammo, dry)
    local range = arms.range_with(ap, ammo)
    if best and range <= best.range or dry and range < need then return end
    local stats = threat.shot_stats(e.force, ap, ammo)
    best = {gun = i, ammo = ammo, range = range, rate = stats.rate, mult = stats.mult, name = gun.name, dry = dry}
  end
  local without = {}
  for i = 1, #guns do
    local gun = guns[i]
    if gun.valid_for_read then
      local ap = gunproto.attack(gun.prototype)
      local ammo = slots[i].valid_for_read and slots[i].name or arms.pick{holder = e, cats = arms.categories(ap), least = 10}
      if not ammo then without[#without + 1] = {i, gun, ap}
      elseif threat.blast(ammo) == 0 then take(i, gun, ap, ammo) end
    end
  end
  if best and best.range >= need then return best end
  local stock = {get_item_count = function(name)
    local source = supply.find(rec, name, "normal", 1, {row = "any"})
    return e.get_item_count(name) + (source and source.avail or 0)
  end}
  for _, w in ipairs(without) do
    local ammo = arms.supply{e = e, holder = stock, cats = arms.categories(w[3]), force = e.force, ap = w[3], enemies = enemies_expected,
      full = 10, recipe = true, filter = function(name) return threat.blast(name) == 0 end}
    if ammo then take(w[1], w[2], w[3], ammo, true) end
  end
  return best
end
-- Turrets of the pack that reach as far as the gun (mortars, artillery pieces of a turret kind), with ammo to match: they take the targets
-- the siege names and nothing else.
local function support_plan(e, reach, front)
  local best
  for _, st in ipairs(e.get_main_inventory().get_contents()) do
    local ok, placed = pcall(function() return prototypes.item[st.name].place_result end)
    if ok and placed and placed.type == "ammo-turret" and placed.name ~= front then
      local ap = gunproto.attack(placed)
      local ammo = arms.pick{holder = util.for_turrets(e), cats = arms.categories(ap), least = 4}
      local range = ap and ammo and arms.range_with(ap, ammo)
      if range and range >= reach * 0.8 and (not best or range > best.range) then
        best = {item = st.name, proto = placed.name, ammo = ammo, range = range, n = math.min(st.count, 3),
          each = math.max(math.min(math.floor(util.turret_spare(e, ammo) / math.min(st.count, 3)), 20), 1)}
      end
    end
  end
  return best
end
-- The siege plan, or nil and why not. `waves`: the front turrets are sized for what the nests send over the whole siege.
-- Rounds over the whole shots: the units in the line take theirs (counted on two sieges of 6 and 8 nests: 21 of 78 rounds and
-- 25 of 138 hit only a unit; 1 / (1 - 0.27) = 1.37).
local SIEGE_SPARE = 1.4
local SIEGE_UNITS = 2 -- with fewer rounds than this times the shots it says it may end short: up to half go to biters in the way (210 did 108 shots)
-- Whole shots, target by target, by what each has left; nil and the one it can't hurt.
local function siege_shots(group, ammo, rate, mult)
  local shots = 0
  for _, t in ipairs(group) do
    local secs, why = fight({{proto = t.prototype, n = 1, health = t.health}}, ammo, rate, mult, {})
    if not secs then return nil, why end
    shots = shots + math.ceil(secs * rate - 0.001)
  end
  return shots
end
-- What it says when `mags` magazines, all it carries as it sets off, leave no room for biters in the way; nil: room enough.
local function may_end_short(plan, mags)
  local have = mags * math.max(prototypes.item[plan.ammo].magazine_size or 1, 1)
  return have < threat.rounds_for(plan.ammo, plan.shots * SIEGE_UNITS) + plan.blocked and ("I have " .. have .. " rounds for about " .. plan.shots ..
    " shots, and biters in the way may take half: I may end short of the last nest") or nil
end
-- "1 nest and 2 worms left at {x = .., y = ..}": what of `left` a siege couldn't finish.
local function siege_left(left)
  local nests, worms, nest = 0, 0, nil
  for _, t in ipairs(left) do
    if t.type == "unit-spawner" then nests, nest = nests + 1, nest or t else worms = worms + 1 end
  end
  local function some(n, what) return n .. " " .. what .. (n == 1 and "" or "s") end
  return some(nests, "nest") .. " and " .. some(worms, "worm") .. " left at " .. serpent.line(util.pos((nest or left[1]).position))
end
-- What a siege that ran out of rounds with `left` standing says: how many more, and what is left where.
local function siege_short(e, plan, left)
  local shots = plan.rate and siege_shots(left, plan.ammo, plan.rate, plan.mult)
  if not shots then return nil end
  local size = math.max(prototypes.item[plan.ammo].magazine_size or 1, 1)
  local more = math.ceil(threat.rounds_for(plan.ammo, shots * SIEGE_SPARE) / size) - e.get_item_count(plan.ammo)
  return "I ran out of " .. plan.ammo .. ": " .. siege_left(left) ..
    ", about " .. shots .. " shots, so I need " .. math.max(more, 1) .. " more " .. plan.ammo
end
local function siege_plan(rec, group)
  local e = rec.entity
  local pos = siege_positions(e, group, {range = 0}) -- (the shallowest way round: what the gun has to reach at least)
  local gun = long_gun(rec, pos.depth + 1, expect_of(e, group).enemies)
  if not gun then return nil, "siege: no loaded gun" end
  local worst = 0
  for _, t in ipairs(group) do worst = math.max(worst, reach_of(t)) end
  if gun.range < pos.depth + 1 then
    return nil, "siege: " .. gun.name .. " reaches " .. math.floor(gun.range) .. " tiles, the position out of every reach is " .. math.floor(pos.depth) ..
      " from the nest (the longest reach there is " .. math.floor(worst) .. ")" ..
      (compat.keep_out() > 0 and "; this map's mods don't let me build within " .. compat.keep_out() .. " tiles of a nest" or "")
  end
  local list = foes(e, group)
  local shots, cant = siege_shots(group, gun.ammo, gun.rate, gun.mult)
  if not shots then return nil, "siege: " .. gun.name .. " can't hurt a " .. tostring(cant) end
  local seconds = shots / gun.rate * 1.3
  -- Front turrets for the waves: the units the nests send over the siege (the units present now, the ones a spawn cooldown a nest brings,
  -- each by its damage and health), the same arithmetic as the assault's.
  local short, own = {}, ""
  local held = function(n) return util.turret_spare(e, n) end
  local expect = expect_of(e, group)
  local turret, turret_why = arms.item_for(e.force, "ammo-turret", held, e, nil, expect)
  local front
  if turret then
    local proto = prototypes.item[turret].place_result
    local ammo = arms.supply{e = e, cats = arms.categories(gunproto.attack(proto)), force = e.force, ap = gunproto.attack(proto),
      enemies = expect.enemies, turret = proto.name, full = 10}
    if ammo then
      local ap = gunproto.attack(proto)
      local stats = threat.shot_stats(e.force, ap, ammo, proto.name)
      local units = {}
      for _, f in ipairs(list) do if f.proto.type == "unit" then units[#units + 1] = f end end
      -- (The nests keep sending for the whole siege: a turret's rounds cover what arrives in it. Units it can't hurt: three, as a wall.)
      local need = turret_need.need(e, group, units, proto, ammo, stats, seconds)
      local n, magazines = need and need.n or turret_need.SIEGE_FRONT, need and need.magazines or turret_need.SIEGE_FRONT * 10
      if n > TURRET_CAP then return nil, "siege: the waves would take " .. n .. " " .. turret .. " (over " .. TURRET_CAP .. ")" end
      local have_t, have_a = held(turret) + craftable(e, turret), held(ammo) + craftable(e, ammo)
      own = own .. lacking(e, short, turret, n, have_t) .. lacking(e, short, ammo, magazines, have_a, true)
      front = {turret = turret, proto = proto.name, ammo = ammo, n = n, each = math.ceil(magazines / n), range = arms.range_with(ap, ammo), choice = turret_why, gap = M.gap_for(expect)}
    end
  end
  if not front then return nil, "siege: no turret to hold the waves can be made yet" end
  -- (Asked from where it will be laid: what is in the gun's way there is broken with rounds and seconds of its own.)
  local spot = siege_positions(e, group, {proto = front.proto, ammo = gun.ammo, gun = gun.name, range = gun.range})
  if not (spot and spot.reached) then
    return nil, "siege: no turret can stand on the ground at " .. math.floor(pos.depth) .. " tiles from the nest, whichever side"
  end
  local rounds = threat.rounds_for(gun.ammo, shots * SIEGE_SPARE) + spot.blocked
  seconds = seconds + spot.blocked / gun.rate
  -- (The loaded magazines are in this count. What is short is said with the turrets' shortfall, all at once.)
  local mags = math.ceil(rounds / math.max(prototypes.item[gun.ammo].magazine_size or 1, 1))
  own = lacking(e, short, gun.ammo, mags, e.get_item_count(gun.ammo) + craftable(e, gun.ammo)) .. own
  if own ~= "" then
    short.way, short.said, short.dry = "the " .. gun.name .. " in a siege", "short " .. own:sub(3), gun.dry
    return nil, "siege with " .. gun.name .. ": " .. short.said, short
  end
  local support = support_plan(e, gun.range, front.turret)
  local result = {shots = shots, blocked = spot.blocked, rate = gun.rate, mult = gun.mult, gun = gun.gun, ammo = gun.ammo, range = gun.range, gun_name = gun.name, turret = front.turret, proto = front.proto, tammo = front.ammo,
    n = front.n, each = front.each, mags = mags, support = support, choice = front.choice, gap = front.gap, seconds = seconds, rounds = rounds, reach = worst, depth = spot.depth}
  result.may_end_short = may_end_short(result, math.max(e.get_item_count(gun.ammo), mags)) -- (it makes up to `mags`: siege_prepare)
  return result
end
-- An atomic rocket, for a cluster nothing else here beats: allowed counting the engineer's own legs. It fires at the point that kills the
-- most spawners (worms next) and runs the tick it fires: the rocket takes a while to land, and what the engineer puts between itself and
-- the impact in that time has to pass the blast's radius with a margin (and a safety factor on the speed). Not with an own building or
-- vehicle inside the blast and its margin, nor with no way to run, nor a swarm outside the blast that would run it down.
local BIG_BLAST = 8          -- an ammo whose blast over what is its own is wider than this is this kind
-- (Not threat.BOMB_BLAST: this is which ammo an atomic plan fires, and which blast a clear on foot leaves to it.)
local BLAST_MARGIN = 6
-- What of ours (or a friend's, or another player's at peace) an atomic blast of `radius` at `at` would reach, said; nil: nothing.
-- (Players and engineers are people: never in it. The engineer's own combat robots may be: they follow it, not the impact.)
local function in_blast(e, at, radius)
  local o = arms.own_near(e, at, radius + BLAST_MARGIN, nil, "combat-robot")
  if o then
    return "atomic rocket: my " .. (o.type == "character" and "character (a player or another engineer)" or arms.named(e, o)) .. " at " ..
      serpent.line(util.pos(o.position)) .. " is inside the blast (" .. math.floor(radius) .. " tiles) and its margin"
  end
end
local ESCAPE_FACTOR = 1.3
local REACTION = 8           -- ticks before the legs carry it (the shot itself, turning)
-- How fast the engineer runs, tiles a tick: the game's own figure, which counts the research, the exoskeletons the grid runs, the ground
-- and stickers (LuaControl.character_running_speed).
local function run_speed(e) return e.character_running_speed end
local function atomic_plan(rec, group)
  local e = rec.entity
  if e.vehicle then return nil, "atomic rocket: not from a vehicle" end
  local guns = e.get_inventory(defines.inventory.character_guns)
  local gun, ammo, quality, radius, range
  local held = e.get_main_inventory().get_contents()
  local slots = e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #slots do if slots[i].valid_for_read then held[#held + 1] = {name = slots[i].name, quality = slots[i].quality.name, count = slots[i].count} end end
  -- Not in the pack: the chests it may take from (jobs.allowed_chests) - fetched only if this plan is the one chosen.
  local from_chest
  for _, st in ipairs((supply_given.holdings(jobs.allowed_chests(rec, nil, nil, true)))) do
    if prototypes.item[st.name].type == "ammo" and (threat.blast(st.name) or 0) > BIG_BLAST then held[#held + 1] = st end
  end
  for _, st in ipairs(held) do
    local item = prototypes.item[st.name]
    local own = item.type == "ammo" and threat.blast(st.name) or 0
    if own and own > BIG_BLAST and not (ammo and own >= radius) then
      -- (Of the launchers that take it, the one that reaches farthest; the first on a tie. Not the last one found.)
      local pick, pick_range = arms.launcher(guns, st.name)
      if pick then gun, ammo, quality, radius, from_chest, range = pick, st.name, st.quality, own, st.chest, pick_range end
    end
  end
  if not ammo then return nil, "atomic rocket: none held, or no launcher for it" end
  local alive_group = alive(group)
  local info = threat.ammo(ammo)
  local mult = threat.shot_stats(e.force, gunproto.attack(guns[gun].prototype), ammo).mult
  local best
  for _, c in ipairs(alive_group) do
    local score, spawners, worms = 0, 0, 0
    for _, t in ipairs(alive_group) do
      if util.distance(c.position, t.position) <= radius and threat.per_shot(info, threat.resistances(t.prototype), mult) >= t.health then
        if t.type == "unit-spawner" then score, spawners = score + 10, spawners + 1 else score, worms = score + 3, worms + 1 end
      end
    end
    if not best or score > best.score or (score == best.score and util.distance(e.position, c.position) < util.distance(e.position, best.at)) then
      best = {score = score, spawners = spawners, worms = worms, at = {x = c.position.x, y = c.position.y}}
    end
  end
  if not best or best.spawners + best.worms < 2 then return nil, "atomic rocket: no point where it kills at least two nests or worms" end
  -- Nothing of its own near the blast (asked again in the tick it fires: clear_siege).
  local blocked = in_blast(e, best.at, radius)
  if blocked then return nil, blocked end
  local fire_d = math.max(range - 1.5, 5)
  local fire = geometry.toward(best.at, e.position, fire_d)
  local flight = threat.flight(ammo)
  if not flight then return nil, "atomic rocket: how " .. ammo .. " flies can't be read" end
  local ticks = threat.flight_ticks(flight, fire_d)
  local speed = run_speed(e)
  local need = radius + BLAST_MARGIN - fire_d
  local gain = speed * math.max(ticks - REACTION, 0)
  if need > 0 and gain < need * ESCAPE_FACTOR then
    local wanted = need * ESCAPE_FACTOR / math.max(ticks - REACTION, 1)
    return nil, string.format("atomic rocket: from %d tiles (the launcher's reach) it lands in %.1f s and I run %.1f tiles in that time; the blast reaches %d tiles (+%d margin, x%.1f safety): " ..
      "short by %.1f tiles, I would need to run %.2f tiles a second instead of %.2f (exoskeletons, or a vehicle)", math.floor(fire_d), ticks / 60, gain,
      math.floor(radius), BLAST_MARGIN, ESCAPE_FACTOR, need * ESCAPE_FACTOR - gain, wanted * 60, speed * 60)
  end
  -- The way out: straight back, free ground.
  local out = geometry.toward(best.at, e.position, math.max(radius + BLAST_MARGIN + 12, fire_d + 10))
  local free = e.surface.find_non_colliding_position("character", out, 8, 1)
  if not free or util.distance(free, out) > 6 then return nil, "atomic rocket: no free way to run from the impact" end
  -- A swarm outside the blast that outruns the engineer would catch it on the way.
  for _, u in ipairs(enemies.near(e.surface, e.force, best.at, radius + 60, enemies.ROAMING_TYPES)) do
    local ok, sp = pcall(function() return u.prototype.speed end)
    if util.distance(u.position, best.at) > radius and ok and sp and sp > speed then
      return nil, "atomic rocket: " .. u.name .. "s outside the blast are faster than me (" .. string.format("%.2f", sp * 60) .. " against " .. string.format("%.2f", speed * 60) .. " tiles a second)"
    end
  end
  return {gun = gun, ammo = ammo, quality = quality, range = range, radius = radius, from_chest = from_chest, impact = best.at, fire = fire, escape = free, flight_ticks = ticks, gain = gain, need = need,
    spawners = best.spawners, worms = best.worms, n = 0, each = 0}
end
local function choose(rec, job, group)
  local why = {}
  -- A vehicle named (clear's `vehicle`): it is the way, or the job says why not.
  if job.vehicle_only then
    local plan, no = vehicle_plan(rec, group, job.vehicle_only)
    if plan then plan.method = plan.vehicle.type == "spider-vehicle" and "spidertron" or "vehicle"; return plan end
    return nil, "with the " .. job.vehicle_only .. ": " .. no .. ". Your owner named the " .. job.vehicle_only .. ": tell them this is why it cannot, and do not use another vehicle or way unasked"
  end
  -- (Getting there on foot: turrets and the gun both walk it. A vehicle drives past, or fights.)
  -- Asked to go on foot (`clear` on_foot): that way or the numbers of why not.
  if job.foot_only then
    local plan, no = foot_plan(rec, group, true)
    if plan then plan.method = "on foot"; return plan end
    return nil, no
  end
  local blocked = route_threat(rec, group[1].position)
  if not job.no_artillery and loaded_artillery(rec.entity, group) then return {method = "artillery"} end
  why[#why + 1] = job.artillery_why or "no loaded artillery in range"
  local plan, no, lacks = turret_plan(rec, group)
  local turret_no = no
  -- Assault or siege: the siege when the assault can't be done, would put someone inside a worm's reach (a dash in to place turrets) or
  -- takes a crowd of turrets; the estimate of both goes with the plan.
  local siege, siege_no, siege_lacks = siege_plan(rec, group)
  -- (The map's ban on building near nests is said once: by the assault's reason, which carries it whole.)
  if siege_no and turret_no and turret_no:find("don't let me build") then
    siege_no = siege_no:gsub("; this map's mods don't let me build within %d+ tiles of a nest", "")
  end
  if siege then
    local assault = plan and (plan.n .. " " .. plan.turret .. ", about " .. math.floor(plan.seconds) .. " s" ..
      ((plan.cost or 0) > 0 and (", standing in a worm's reach for a dash worth about " .. math.floor(plan.cost) .. " damage") or ", no reach crossed")) or
      ("not possible (" .. no .. ")")
    local sieging = siege.gun_name .. " (" .. math.floor(siege.range) .. " tiles) from " .. math.floor(siege.depth) .. " tiles, about " ..
      math.floor(siege.seconds) .. " s and " .. math.floor(siege.rounds) .. " shots, " .. siege.n .. " " .. siege.turret ..
      " for the waves" .. (siege.support and (" and " .. siege.support.n .. " " .. siege.support.item .. " in support") or "") .. ", nothing inside any reach"
    local pick_siege = not plan or blocked or (plan.cost or 0) > 0 or plan.n > 6
    siege.estimate = {assault = assault, siege = sieging,
      chosen = pick_siege and "siege" or "assault",
      why = pick_siege and (not plan and "the assault can't be done" or blocked and "the way to the assault's spot is not safe" or
        (plan.cost or 0) > 0 and "the assault stands in a worm's reach, the siege never does" or "the assault needs " .. plan.n .. " turrets at once") or
        "the assault crosses no reach and needs few turrets: it's quicker"}
    if pick_siege then siege.method = "siege"; return siege end
    if plan and not blocked then plan.method = "turrets"; plan.estimate = siege.estimate; return plan end
  end
  if siege_no then why[#why + 1] = siege_no end
  if plan and not blocked then plan.method = "turrets"; return plan end
  why[#why + 1] = plan and blocked or no
  local other = in_the_way(rec.entity, group)
  if other then
    why[#why + 1] = "the " .. other.name .. " at " .. serpent.line(util.pos(other.position)) .. " is on a vehicle's straight way: clear it first"
  else
    plan, no = vehicle_plan(rec, group)
    if plan then plan.method = plan.vehicle.type == "spider-vehicle" and "spidertron" or "vehicle"; return plan end
    why[#why + 1] = no
  end
  plan, no = foot_plan(rec, group, false)
  if plan and not blocked then plan.method = "on foot"; return plan end
  why[#why + 1] = plan and blocked or no
  -- The last resort: an atomic rocket, when the legs allow it.
  local atomic, atomic_no
  if job.no_atomic then atomic_no = "atomic rocket: " .. job.no_atomic
  else atomic, atomic_no = atomic_plan(rec, group) end
  if atomic and not blocked then atomic.method = "atomic"; atomic.others = table.concat(why, "; "); return atomic end
  why[#why + 1] = atomic and blocked or atomic_no
  -- (The plan nearest to possible, one that only wants things, is said first: what `clear` then fetches and makes.)
  local nearest, said = lacks, turret_no
  if siege_lacks and (not nearest or siege_lacks.missing < nearest.missing) then nearest, said = siege_lacks, siege_no end
  if nearest then
    for i = #why, 1, -1 do if why[i] == said then table.remove(why, i) end end
    table.insert(why, 1, "with " .. nearest.way .. (nearest.dry and " I could, but I have no rounds for it: " or " I can, ") .. nearest.said)
  end
  return nil, table.concat(why, "; "), nearest
end

---------------------------------------------------------------------------
-- The job

return {siege_shots = siege_shots, may_end_short = may_end_short, siege_short = siege_short, siege_left = siege_left, in_blast = in_blast, fleet_guns = fleet_guns, wreck_limit = wreck_limit, tune = TUNE, ROAMER_SEEN = ROAMER_SEEN, fired_at = fired_at, choose = choose, retarget = retarget, board_load = board_load, describe_units = describe_units, outmatched = outmatched, outmatched_crowd = outmatched_crowd, roamers = roamers, run_speed = run_speed, siege_positions = siege_positions, standoff = standoff}
