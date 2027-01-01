-- Clear plans: the estimates and the turret, vehicle, foot, siege and atomic plans, and the route's threat.
-- (A part of scripts.combat.clear: same module table, see clear.lua.)
local barred = require("scripts.core.barred")
local gunproto = require("scripts.core.gun_proto")
local handcraft = require("scripts.core.handcraft")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local enemies = require("scripts.core.enemies")
local geometry = require("scripts.core.geometry")
local words = require("scripts.words.init")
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
local match = require("scripts.combat.match")
local past = match.past
local LINK = clear_scan.LINK
local MARGIN = clear_scan.MARGIN
local ASSAULT_CAP = clear_scan.ASSAULT_CAP
local alive = clear_scan.alive
local craftable = clear_scan.craftable
local dash = clear_scan.dash
local fight = clear_scan.fight
local foes = clear_scan.foes
local healing = clear_scan.healing
local keeping_up = clear_scan.keeping_up
local positions = clear_scan.positions
local foot_cost, shield_of = clear_scan.foot_cost, clear_scan.shield_of
local turret_need = require("scripts.combat.turret_need")
local siege_spot = require("scripts.combat.clear_siege_spot")
local siege_positions = siege_spot.positions
local clear_support = require("scripts.combat.clear_support")
local motion = require("scripts.crew.motion")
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
-- (`front`: the turrets a clear stands behind hit what comes up to them. A mortar is support: how many there are decides nothing.)
local function expect_of(e, group, reach_first)
  local list = {}
  for _, f in ipairs(foes(e, group)) do list[#list + 1] = threat.entry(f.proto, f.n, f.health / f.n) end
  return {enemies = list, bearing = true, front = true, reach_first = reach_first}
end
-- Electric turrets (lasers, tesla) held, in the chests the engineer may take from, or makeable, that reach past `reach` - said when an ammo
-- turret is out-ranged, since they need a power supply at the nest and the engineer carries none that far ("nothing portable").
local function electric_note(rec, reach)
  local e = rec.entity
  local names = barred.of(arms.electric_turret_items())
  local have = {}
  for _, st in ipairs((supply_given.holdings(jobs.allowed_chests(rec, nil, nil, true)))) do have[st.name] = true end
  local out = {}
  for _, n in ipairs(names) do
    local ok, ap = pcall(function() return gunproto.attack(prototypes.item[n].place_result) end)
    local recipe = handcraft.enabled_for(e.force, n)
    if ok and ap and (ap.range or 0) > reach and (e.get_item_count(n) > 0 or have[n] or (recipe and recipe.enabled)) then
      out[#out + 1] = {item = n, reach = math.floor(ap.range)}
    end
  end
  if #out > 0 then return {code = "electric_unpowered", turrets = out} end
end
-- Adds to `short` ({item, total}) what `have` is under `need`, and to `parts` what is said of it.
-- (`turrets`: it is for turrets, so what is to be held in all counts the gun's part on top: util.turret_total.)
local function lacking(e, short, parts, item, need, have, turrets)
  if have >= need then return end
  short[#short + 1] = {item, turrets and util.turret_total(e, item, need) or need}
  short.missing = (short.missing or 0) + need - have
  parts[#parts + 1] = {item = item, more = need - have, need = need, have = have}
end
-- `without`: kinds of rounds that were found too few and not to be had (clear_stages.judge): the next best is taken.
local function turret_plan(rec, group, without)
  local e = rec.entity
  local held = function(n) return util.turret_spare(e, n) end
  local expect = expect_of(e, group, true)
  local turret, turret_why = arms.item_for(e.force, "ammo-turret", held, e, nil, expect)
  if not turret then return nil, {code = "turret_none"} end
  local proto = prototypes.item[turret].place_result
  local cats = arms.categories(gunproto.attack(proto))
  -- (Ammo by what it does against the enemies expected, as the turret was chosen: ten held, else hand-craftable, else any held, else researched.)
  -- (The kind is chosen by all that is held, the gun's part too; how many there are for turrets is counted without it.)
  local ammo = arms.supply{e = e, cats = cats, force = e.force, ap = gunproto.attack(proto), enemies = expect.enemies, turret = proto.name,
    full = 10, recipe = true, filter = without and function(n) return not without[n] end or nil}
  if not ammo then return nil, {code = "turret_no_ammo", turret = turret} end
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
      reach_note = {code = "turret_farther_ammo", ammo = ammo, reach = math.floor(range_of(ammo)), far = far, far_reach = math.floor(far_r), worms = math.floor(worm_reach)}
      ammo = far
    end
  end
  ap = setmetatable({range = range_of(ammo)}, {__index = ap})
  if compat.keep_out() >= ap.range then
    return nil, {code = "turrets_kept_out", tiles = compat.keep_out(), turret = turret, reach = math.floor(ap.range)}, nil, true
  end
  if (ap.min_range or 0) > ap.range - 8 then
    return nil, {code = "turret_min_range", turret = turret, tiles = math.floor(ap.min_range)}
  end
  local stats = threat.shot_stats(e.force, ap, ammo, proto.name)
  local need, resisted = turret_need.need(e, group, foes(e, group), proto, ammo, stats)
  if not need then return nil, {code = "turret_resisted", by = resisted, ammo = ammo} end
  local n, magazines, seconds = need.n, need.magazines, need.seconds
  local _, stand, _, _, depth = positions(e, group, ap.range)
  local cost, health = dash(e, group, stand, depth)
  if cost > (health or 0) * 0.5 and depth > 0 then
    local worst, r = nil, 0
    for _, t in ipairs(group) do if worm_range(t) > r then worst, r = t, worm_range(t) end end
    return nil, {code = "turret_outranged", worm = worst.name, turret = turret, worm_reach = math.floor(r), reach = math.floor(ap.range),
      cost = math.floor(cost), electric = electric_note(rec, r)}
  end
  local turrets, rounds = held(turret) + craftable(e, turret), held(ammo) + craftable(e, ammo)
  if n > ASSAULT_CAP then
    return nil, {code = "turret_too_many", turret = turret, ammo = ammo, n = n, most = ASSAULT_CAP}
  end
  if turrets < n or rounds < magazines then
    local short, parts = {}, {}
    lacking(e, short, parts, turret, n, turrets)
    lacking(e, short, parts, ammo, magazines, rounds, true)
    short.way, short.said = {code = "way_turrets", turret = turret}, {code = "clear_short", parts = parts}
    short.rounds, short.range = rounds < magazines and ammo or nil, ap.range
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
local function foot_plan(rec, group, explicit)
  local e = rec.entity
  local list = alive(group)
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  local resist = armor.valid_for_read and threat.resistances(armor.prototype) or {}
  local shield = shield_of(e)
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local best, why = nil, {code = "foot_no_gun"}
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
      why = {code = "foot_atomic_ammo", ammo = slot.name, blast = math.floor(blast)}
    elseif gun.valid_for_read and slot.valid_for_read and blast > 0 and reach - 3 < blast + arms.BLAST_MARGIN then
      why = {code = "foot_blast_near", ammo = slot.name, gun = gun.name, blast = math.floor(blast), margin = arms.BLAST_MARGIN, from = math.floor(reach - 3)}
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
        if not secs then bad = {code = "resists_ammo", by = mine, ammo = slot.name}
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
          local exposed = secs + motion.walk_seconds(e, math.max(depth, 0))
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
        if not useconds then bad = {code = "resists_ammo", by = uincoming, ammo = slot.name}
        else
          local _, raw = fight(units, slot.name, rate, mult, {}, true)
          uraw = raw or 0
        end
      end
      if bad then why = {code = "on_foot", because = bad}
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
        local numbers = {code = "foot_numbers", damage = math.floor(cost), seconds = seconds, covered = covered, units = uincoming or 0,
          health = math.floor(e.health), shield = math.floor(shield), healing = math.floor(healed), counted = stopped and #list - #left or nil, of = #list}
        local health = e.health + healed
        local limit = absorbed + (explicit and health or health * 0.6 / MARGIN)
        if busy >= 0.7 then why = {code = "foot_overrun", gun = gun.name}
        elseif cost > limit then
          why = {code = "foot_too_much", numbers = numbers, asked = explicit, more = math.ceil(cost - limit), reach = math.floor(reach)}
        -- (The rounds are for what the nests send as well. The damage above counts their time apart: the factor on it was measured so.)
        elseif rounds < threat.rounds_for(slot.name, (seconds + useconds) * rate * 1.5) then why = {code = "foot_few_rounds", ammo = slot.name}
        elseif not best or cost < best.expected then
          best = {gun = i, range = reach, ammo = slot.name, seconds = seconds, blast = blast, alt = blast > 0 and alt or nil, expected = cost, budget = budget,
            estimate = {method = "on foot", gun = gun.name, ammo = slot.name, expected_damage = math.floor(cost), seconds = math.floor(seconds), budget = math.floor(budget), numbers = words.say(numbers)}}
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
-- The straight way from the engineer to `group`'s nearest member, roaming enemies within ROAMER_SEEN of it, group by group along it:
-- why it isn't safe on foot, or nil.
local function route_threat(rec, group)
  local e = rec.entity
  if e.vehicle then return nil end
  local from, to = e.position, group[1].position
  -- (What stands at any of the group's nests is part of the nests' own estimate: a chain is longer than one nest's surroundings.)
  local function own(u)
    for _, nest in ipairs(group) do
      if util.distance(u.position, nest.position) <= 40 then return true end
    end
    return false
  end
  local d = util.distance(from, to)
  local steps = math.max(math.ceil(d / 25), 1)
  local seen = {}
  for i = 0, steps do
    local p = {x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps}
    local near = {}
    for _, u in ipairs(roamers(e, p, ROAMER_SEEN)) do
      if not seen[u.unit_number] and not own(u) then
        seen[u.unit_number] = true
        near[#near + 1] = u
      end
    end
    local _, why = match.meets(rec, near, "together")
    if why then
      return {code = "roamers_near_way", units = describe_units(near), at = util.pos(near[1].position), because = why}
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
local function long_gun(rec, need, enemies_expected, by)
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
  local had = supply.have(rec, "gear", {by = by}) -- (the row and the asker clear_stages.gather takes by)
  local seen = {} -- (arms.supply asks a kind twice, at least ten and at least one)
  local stock = {get_item_count = function(name)
    seen[name] = seen[name] or had(name, 10)
    return e.get_item_count(name) + seen[name]
  end}
  for _, w in ipairs(without) do
    local ammo = arms.supply{e = e, holder = stock, cats = arms.categories(w[3]), force = e.force, ap = w[3], enemies = enemies_expected,
      full = 10, recipe = true, filter = function(name) return threat.blast(name) == 0 end}
    if ammo then take(w[1], w[2], w[3], ammo, true) end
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
  -- (Said here: clear_job puts it in its answer and clear_walk into what it says, as it is.)
  return have < threat.rounds_for(plan.ammo, plan.shots * SIEGE_UNITS) + plan.blocked and words.say({code = "may_end_short", have = have, shots = plan.shots}) or nil
end
-- "1 nest and 2 worms left at {x = .., y = ..}": what of `left` a siege couldn't finish.
local function siege_left(left)
  local nests, worms, nest = 0, 0, nil
  for _, t in ipairs(left) do
    if t.type == "unit-spawner" then nests, nest = nests + 1, nest or t else worms = worms + 1 end
  end
  -- (Said here: clear_siege joins it into its own sentence.)
  return words.say({code = "siege_left", nests = nests, worms = worms, at = util.pos((nest or left[1]).position)})
end
-- What a siege that ran out of rounds with `left` standing says: how many more, and what is left where.
local function siege_short(e, plan, left)
  local shots = plan.rate and siege_shots(left, plan.ammo, plan.rate, plan.mult)
  if not shots then return nil end
  local size = math.max(prototypes.item[plan.ammo].magazine_size or 1, 1)
  local more = math.ceil(threat.rounds_for(plan.ammo, shots * SIEGE_SPARE) / size) - e.get_item_count(plan.ammo)
  return {code = "siege_ran_short", ammo = plan.ammo, left = siege_left(left), shots = shots, more = math.max(more, 1)}
end
-- Of the supports there are (clear_support.kinds), those a stand is laid for and how far off it then is from the nearest nest:
-- the ones that reach as far as the gun (`range`), and the gun sets it (`full`); with none, the one that reaches farthest, and
-- its own reach does, the same tiles less. (One with nothing to load or none to be had stays in the list: that is said.)
local function stand_reach(found, range, full, least)
  local lay, reaching, farthest = {}, false, nil
  for _, k in ipairs(found) do
    local usable = k.ammo and k.held + k.stock > 0
    if usable and k.range >= range then reaching = true end
    if usable and k.range >= least and (not farthest or k.range > farthest.range) then farthest = k end
    if not usable then lay[#lay + 1] = k end
  end
  for _, k in ipairs(found) do
    local usable = k.ammo and k.held + k.stock > 0
    if usable and (reaching and k.range >= range or not reaching and k == farthest) then lay[#lay + 1] = k end
  end
  return lay, (reaching or not farthest) and full or farthest.range - siege_spot.LEAP_PAST
end

-- `ban_said`: the assault's reason already tells the map's ban on building near nests.
local function siege_plan(rec, group, ban_said, by, fetch, waits)
  local e = rec.entity
  local pos = siege_positions(e, group, {range = 0}) -- (the shallowest way round: what the gun has to reach at least)
  local gun = long_gun(rec, pos.depth + 1, expect_of(e, group).enemies, by)
  if not gun then return nil, {code = "siege_no_gun"} end
  local worst = 0
  for _, t in ipairs(group) do worst = math.max(worst, reach_of(t)) end
  if gun.range < pos.depth + 1 then
    return nil, {code = "siege_outranged", gun = gun.name, reach = math.floor(gun.range), depth = math.floor(pos.depth), longest = math.floor(worst),
      kept_out = not ban_said and compat.keep_out() > 0 and compat.keep_out() or nil}
  end
  local list = foes(e, group)
  local shots, cant = siege_shots(group, gun.ammo, gun.rate, gun.mult)
  if not shots then return nil, {code = "siege_cant_hurt", gun = gun.name, what = tostring(cant)} end
  local seconds = shots / gun.rate * 1.3
  -- Front turrets for the waves: the units the nests send over the siege (the units present now, the ones a spawn cooldown a nest brings,
  -- each by its damage and health), the same arithmetic as the assault's.
  local short, parts = {}, {}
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
      local have_t, have_a = held(turret) + craftable(e, turret), held(ammo) + craftable(e, ammo)
      lacking(e, short, parts, turret, n, have_t)
      lacking(e, short, parts, ammo, magazines, have_a, true)
      front = {turret = turret, proto = proto.name, ammo = ammo, n = n, each = math.ceil(magazines / n), range = arms.range_with(ap, ammo), choice = turret_why, gap = M.gap_for(expect)}
    end
  end
  if not front then return nil, {code = "siege_no_turret"} end
  -- (Asked from where it will be laid: what is in the gun's way there is broken with rounds and seconds of its own.) By leaps
  -- the stand is at the shorter of the gun's reach and the support's (`hold`), and only a support that is laid brings it in.
  local found, unread, dry = clear_support.kinds(rec, {front = front.proto, fetch = fetch, by = by})
  local full, own_shots = gun.range - siege_spot.LEAP_PAST, threat.rounds_for(gun.ammo, shots * SIEGE_SPARE)
  local lay, hold = stand_reach(found, gun.range, full, siege_spot.least_reach(group))
  local size = math.max(prototypes.item[gun.ammo].magazine_size or 1, 1)
  local cover = gunproto.attack(prototypes.entity[front.proto]).range
  local spot, result, stands, rounds, mags, why, waiting
  for _ = 1, 2 do
    spot = siege_positions(e, group, {proto = front.proto, ammo = gun.ammo, gun = gun.name, range = gun.range, rate = gun.rate, shots = shots, leap = true, hold = hold,
      rounds_spare = (e.get_item_count(gun.ammo) + craftable(e, gun.ammo)) * size - own_shots})
    stands = nil
    if not (spot and spot.reached) then
      return nil, {code = "siege_no_ground", depth = math.floor(pos.depth)}
    end
    if spot.under then return nil, siege_spot.under_gun(spot.under) end
    if not spot.leaps then lay, hold = found, full end -- (a gun with little to spare stands as ever, with any support)
    rounds = own_shots + spot.blocked
    -- (The loaded magazines are in this count. What is short is said with the turrets' shortfall, all at once.)
    mags = math.ceil(rounds / size)
    result = {shots = shots, blocked = spot.blocked, rate = gun.rate, mult = gun.mult, gun = gun.gun, ammo = gun.ammo, range = gun.range, gun_name = gun.name, turret = front.turret, proto = front.proto, tammo = front.ammo,
      n = front.n, each = front.each, mags = mags, choice = front.choice, gap = front.gap, seconds = seconds + spot.blocked / gun.rate, rounds = rounds, reach = worst, depth = spot.depth, hold = hold}
    result.may_end_short = may_end_short(result, math.max(e.get_item_count(gun.ammo), mags)) -- (it makes up to `mags`: siege_prepare)
    -- (The gun's rounds above are counted without it: a turret that dies must not leave the gun dry.)
    if spot.leaps then
      stands = siege_spot.stands_of(group, spot, math.min(gun.range, hold + siege_spot.LEAP_PAST), cover, hold)
      result.stands, result.last = #stands, util.distance(stands[#stands].first, stands[#stands].at)
    end
    result.support, result.support_note, result.support_left, result.support_unread = clear_support.support(rec, {group = group, kinds = lay, unread = unread, dry = dry,
      comes_in = hold < full, spot = spot, seconds = result.seconds, stands = stands,
      gun = {ammo = gun.ammo, rate = gun.rate, mult = gun.mult, name = gun.name, range = gun.range}, short = result.may_end_short ~= nil, fetch = fetch, waits = waits, by = by})
    waiting = waits and result.support_unread == true
    if result.support or hold >= full or waiting then break end
    -- (None is laid from nearer: the stand stays at the gun's reach, and it says why.)
    why, lay, hold = {note = result.support_note, left = result.support_left}, {}, full
  end
  if why and not result.support then
    result.support_left = why.left
    result.support_note = why.note or why.left and words.say(why.left) or nil
  end
  local own = {} -- (the gun's rounds are said first)
  lacking(e, short, own, gun.ammo, mags, e.get_item_count(gun.ammo) + craftable(e, gun.ammo))
  for _, part in ipairs(parts) do own[#own + 1] = part end
  if own[1] then
    short.way, short.said, short.dry = {code = "way_siege", gun = gun.name}, {code = "clear_short", parts = own}, gun.dry
    return nil, {code = "siege_with_short", gun = gun.name, because = short.said}, short
  end
  if result.support then result.seconds = result.seconds - result.support.saves end
  -- (A second stand's worth, so that none behind it is taken up on the way: what the pack lacks of it, from its own chests.)
  -- (Not a trip of its own while the pack has three past the first stand's: the walk back for them costs less.)
  local going = result.support and result.support.fetch or e.get_item_count(front.turret) < front.n + math.min(front.n, 3)
  if fetch and going and (result.stands or 1) > 1 then result.second = clear_support.second(rec, {front = result, spot = spot, by = by}) end
  return result
end
-- An atomic rocket, for a cluster nothing else here beats: allowed counting the engineer's own legs. It fires at the point that kills the
-- most spawners (worms next) and runs the tick it fires: the rocket takes a while to land, and what the engineer puts between itself and
-- the impact in that time has to pass the blast's radius with a margin (and a safety factor on the speed). Not with an own building or
-- vehicle inside the blast and its margin, nor with no way to run, nor a swarm outside the blast that would run it down.
local BIG_BLAST = 8          -- an ammo whose blast over what is its own is wider than this is this kind
-- (Not threat.BOMB_BLAST: this is which ammo an atomic plan fires, and which blast a clear on foot leaves to it.)
local ATOMIC_MARGIN = 6
-- What of ours (or a friend's, or another player's at peace) an atomic blast of `radius` at `at` would reach, said; nil: nothing.
-- (Players and engineers are people: never in it. The engineer's own combat robots may be: they follow it, not the impact.)
local function in_blast(e, at, radius)
  local o = arms.own_near(e, at, radius + ATOMIC_MARGIN, nil, "combat-robot")
  if o then
    -- (Said here: clear_siege joins it into its own sentence and keeps it as text.)
    return words.say({code = "atomic_own_inside", what = o.type ~= "character" and arms.named(e, o) or nil, at = util.pos(o.position),
      radius = math.floor(radius)})
  end
end
local ESCAPE_FACTOR = 1.3
local REACTION = 8           -- ticks before the legs carry it (the shot itself, turning)
-- How fast the engineer runs, tiles a tick: the game's own figure, which counts the research, the exoskeletons the grid runs, the ground
-- and stickers (LuaControl.character_running_speed).
local function run_speed(e) return e.character_running_speed end
local function atomic_plan(rec, group)
  local e = rec.entity
  if e.vehicle then return nil, {code = "atomic_in_vehicle"} end
  local guns = e.get_inventory(defines.inventory.character_guns)
  local gun, ammo, quality, radius, fetch, range
  local held = e.get_main_inventory().get_contents()
  local slots = e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #slots do if slots[i].valid_for_read then held[#held + 1] = {name = slots[i].name, quality = slots[i].quality.name, count = slots[i].count} end end
  -- Not in the pack: had where the engine says (defense.supplies) - fetched only if this plan is the one chosen.
  local carried = {}
  for _, st in ipairs(held) do carried[st.name] = true end
  for _, name in ipairs(arms.items_of_type("ammo")) do
    if not carried[name] and (threat.blast(name) or 0) > BIG_BLAST and arms.launcher(guns, name) then
      for _, q in ipairs(sorted.keys(prototypes.quality)) do
        if q ~= "quality-unknown" and defense.supplies(rec, name, 1, q).lines[1] then
          held[#held + 1] = {name = name, quality = q, fetch = true}
          break
        end
      end
    end
  end
  for _, st in ipairs(held) do
    local item = prototypes.item[st.name]
    local own = item.type == "ammo" and threat.blast(st.name) or 0
    if own and own > BIG_BLAST and not barred.has(st.name) and not (ammo and own >= radius) then
      -- (Of the launchers that take it, the one that reaches farthest; the first on a tie. Not the last one found.)
      local pick, pick_range = arms.launcher(guns, st.name)
      if pick then gun, ammo, quality, radius, fetch, range = pick, st.name, st.quality, own, st.fetch, pick_range end
    end
  end
  if not ammo then return nil, {code = "atomic_none_held"} end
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
  if not best or best.spawners + best.worms < 2 then return nil, {code = "atomic_no_point"} end
  -- Nothing of its own near the blast (asked again in the tick it fires: clear_siege).
  local blocked = in_blast(e, best.at, radius)
  if blocked then return nil, blocked end
  local fire_d = math.max(range - 1.5, 5)
  local fire = geometry.toward(best.at, e.position, fire_d)
  local flight = threat.flight(ammo)
  if not flight then return nil, {code = "atomic_flight_unread", ammo = ammo} end
  local ticks = threat.flight_ticks(flight, fire_d)
  local speed = run_speed(e)
  local need = radius + ATOMIC_MARGIN - fire_d
  local gain = speed * math.max(ticks - REACTION, 0)
  if need > 0 and gain < need * ESCAPE_FACTOR then
    local wanted = need * ESCAPE_FACTOR / math.max(ticks - REACTION, 1)
    return nil, {code = "atomic_too_slow", from = math.floor(fire_d), seconds = ticks / 60, run = gain, blast = math.floor(radius), margin = ATOMIC_MARGIN,
      safety = ESCAPE_FACTOR, short = need * ESCAPE_FACTOR - gain, wanted = wanted * 60, speed = speed * 60}
  end
  -- The way out: straight back, free ground.
  local out = geometry.toward(best.at, e.position, math.max(radius + ATOMIC_MARGIN + 12, fire_d + 10))
  local free = e.surface.find_non_colliding_position("character", out, 8, 1)
  if not free or util.distance(free, out) > 6 then return nil, {code = "atomic_no_way"} end
  -- A swarm outside the blast that outruns the engineer would catch it on the way.
  for _, u in ipairs(enemies.near(e.surface, e.force, best.at, radius + 60, enemies.ROAMING_TYPES)) do
    local ok, sp = pcall(function() return u.prototype.speed end)
    if util.distance(u.position, best.at) > radius and ok and sp and sp > speed then
      return nil, {code = "atomic_outrun", unit = u.name, theirs = sp * 60, mine = speed * 60}
    end
  end
  return {gun = gun, ammo = ammo, quality = quality, range = range, radius = radius, fetch = fetch, impact = best.at, fire = fire, escape = free, flight_ticks = ticks, gain = gain, need = need,
    spawners = best.spawners, worms = best.worms, n = 0, each = 0}
end
local function choose_way(rec, job, group)
  local reasons = {}
  -- A vehicle named (clear's `vehicle`): it is the way, or the job says why not.
  if job.vehicle_only then
    local plan, no = vehicle_plan(rec, group, job.vehicle_only)
    if plan then plan.method = plan.vehicle.type == "spider-vehicle" and "spidertron" or "vehicle"; return plan end
    return nil, {code = "vehicle_named", vehicle = job.vehicle_only, because = no}
  end
  -- (Getting there on foot: turrets and the gun both walk it. A vehicle drives past, or fights.)
  -- Asked to go on foot (`clear` on_foot): that way or the numbers of why not.
  if job.foot_only then
    local plan, no = foot_plan(rec, group, true)
    if plan then plan.method = "on foot"; return plan end
    return nil, no
  end
  local blocked = route_threat(rec, group)
  if not job.no_artillery and loaded_artillery(rec.entity, group) then return {method = "artillery"} end
  table.insert(reasons, job.artillery_why or {code = "no_artillery_in_range"})
  local plan, no, lacks, ban_said = turret_plan(rec, group, job.without)
  local gun -- (another force's, where the turrets would be laid, on every side)
  if plan or lacks then
    local range = (plan or lacks).range
    local _, _, _, first = positions(rec.entity, group, range)
    gun = siege_spot.gun_round(rec.entity, first.position, range + 5)
    if gun then plan, no, lacks = nil, siege_spot.under_gun(gun), nil end
  end
  local turret_no = no
  -- A siege first when its gun reaches past all of them by enough to go by leaps, with rounds enough: it never stands in any reach.
  -- With less to spare, or short of rounds, the assault's cost decides; the estimate of both goes with it.
  -- (The map's ban on building near nests is said once: by the assault's reason, which carries it whole.)
  local fetch = not (job.sally or job.support_fetched or defense.kit.chased(rec))
  local siege, siege_no, siege_lacks = siege_plan(rec, group, ban_said, not job.sally and rec.owner or nil,
    fetch, fetch and (job.placed or 0) == 0) -- (with a turret already up it stands by the nests: no waiting there)
  if siege then
    local assault = plan and {code = "assault_summary", n = plan.n, turret = plan.turret, seconds = math.floor(plan.seconds),
      dash = (plan.cost or 0) > 0 and math.floor(plan.cost) or nil} or {code = "assault_not_possible", because = no}
    local sieging = {code = "siege_summary", gun = siege.gun_name, reach = math.floor(siege.range), depth = math.floor(siege.depth),
      seconds = math.floor(siege.seconds), shots = math.floor(siege.rounds), n = siege.n, turret = siege.turret,
      support = siege.support and {n = siege.support.n, item = siege.support.item} or nil,
      stands = siege.stands and siege.stands > 1 and siege.stands or nil, last = siege.stands and math.floor(siege.last)}
    -- (With a short gun what the nests send is at its stand before the turrets have felled it: few small biters cost it more there
    -- than the assault, many or big ones less.)
    local far = siege.stands and not siege.may_end_short
    local pick_siege = not plan or blocked or far or (plan.cost or 0) > 0 or plan.n > 6
    local chose = not plan and {code = "assault_cant"} or blocked and {code = "assault_way_unsafe"} or far and {code = "siege_first"} or
      (plan.cost or 0) > 0 and {code = "assault_dashes"} or plan.n > 6 and {code = "assault_crowd", n = plan.n} or {code = "assault_quicker"}
    siege.estimate = {assault = words.say(assault), siege = words.say(sieging), chosen = pick_siege and "siege" or "assault", why = words.say(chose)}
    if not pick_siege then plan.method, plan.estimate = "turrets", siege.estimate return plan end
    siege.method, siege.estimate.support = "siege", siege.support_left and words.say(siege.support_left)
    return siege
  end
  -- (Every side of it is in the reach of another force's gun: it is left alone, and which gun is said. Nor on foot or in a vehicle.)
  local under = gun and no or siege_no and siege_no.code == "under_gun" and siege_no
  if under and not plan then
    local short = siege_lacks or lacks
    local first = short and {code = "with_way", way = short.way, dry = short.dry, said = short.said}
    return nil, first and {code = "reasons_joined", list = {first, under}} or under, short
  end
  if siege_no then table.insert(reasons, siege_no) end
  if plan and not blocked then plan.method = "turrets"; return plan end
  table.insert(reasons, plan and blocked or no)
  local other = in_the_way(rec.entity, group)
  if other then
    table.insert(reasons, {code = "on_vehicle_way", name = other.name, at = util.pos(other.position)})
  else
    plan, no = vehicle_plan(rec, group)
    if plan then plan.method = plan.vehicle.type == "spider-vehicle" and "spidertron" or "vehicle"; return plan end
    table.insert(reasons, no)
  end
  plan, no = foot_plan(rec, group, false)
  if plan and not blocked then plan.method = "on foot"; return plan end
  table.insert(reasons, plan and blocked or no)
  -- The last resort: an atomic rocket, when the legs allow it.
  local atomic, atomic_no
  if job.no_atomic then atomic_no = {code = "atomic_before", because = job.no_atomic}
  else atomic, atomic_no = atomic_plan(rec, group) end
  if atomic and not blocked then atomic.method = "atomic"; atomic.others = {code = "reasons_joined", list = reasons}; return atomic end
  table.insert(reasons, atomic and blocked or atomic_no)
  -- (The plan nearest to possible, one that only wants things, is said first: what `clear` then fetches and makes.)
  local nearest, said = lacks, turret_no
  if siege_lacks and (not nearest or siege_lacks.missing < nearest.missing) then nearest, said = siege_lacks, siege_no end
  if nearest then
    local rest = {{code = "with_way", way = nearest.way, dry = nearest.dry, said = nearest.said}}
    for _, one in ipairs(reasons) do if one ~= said then table.insert(rest, one) end end
    reasons = rest
  end
  return nil, {code = "reasons_joined", list = reasons}, nearest
end
-- A clear counts what worms do to the engineer, not what the nests' units do: where one standing about, or one they send, isn't
-- hurt at all by the rounds of the turrets it stands behind (the turret count's own sums), it may die.
local function unhurt(e, group, proto, ammo)
  local turret = prototypes.entity[proto]
  local stats = threat.shot_stats(e.force, gunproto.attack(turret), ammo, proto)
  local about, asked = foes(e, group), {}
  for _, t in ipairs(group) do
    for _, u in ipairs(fired_at(e, roamers(e, t.position, ROAMER_SEEN))) do about[#about + 1] = {proto = u.prototype, n = 1} end
  end
  for _, f in ipairs(about) do
    local name = f.proto.name
    if f.proto.type ~= "unit-spawner" and f.proto.type ~= "turret" and not asked[name] then
      asked[name] = true
      if not fight({{proto = f.proto, n = 1}}, ammo, stats.rate, stats.mult, threat.resistances(turret)) then return {code = "may_die", by = name, ammo = ammo} end
    end
  end
end
-- The way (choose_way), and with the two that stand behind turrets whether it may die there: said, nothing refused.
local function choose(rec, job, group)
  local found = table.pack(choose_way(rec, job, group))
  local plan = found[1]
  if plan and (plan.method == "siege" or plan.method == "turrets") then
    plan.may_die = unhurt(rec.entity, group, plan.proto, plan.tammo or plan.ammo)
    if plan.may_die and plan.estimate then plan.estimate.warning = words.say(plan.may_die) end
  end
  return table.unpack(found, 1, found.n)
end

---------------------------------------------------------------------------
-- The job

return {siege_shots = siege_shots, may_end_short = may_end_short, siege_short = siege_short, siege_left = siege_left, in_blast = in_blast, fleet_guns = fleet_guns, wreck_limit = wreck_limit, tune = TUNE, ROAMER_SEEN = ROAMER_SEEN, fired_at = fired_at, choose = choose, retarget = retarget, board_load = board_load, describe_units = describe_units, roamers = roamers, run_speed = run_speed, siege_positions = siege_positions, standoff = standoff}
