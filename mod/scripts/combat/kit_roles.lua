-- Kit roles: prototype scans for guns, capsules and robots, select, engage and the guns' ammo fill. (Which gun has which role is combat/gear's.)
-- (A part of scripts.combat.kit: same module table, see kit.lua.)
local util = require("scripts.core.util")
local job_chain = require("scripts.core.job_chain")
local crafts = require("scripts.crew.crafts")
local handcraft = require("scripts.core.handcraft")
local enemies = require("scripts.core.enemies")
local engineer = require("scripts.crew.engineer")
local arms_line = require("scripts.knowledge.arms_line")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local defense = require("scripts.combat.defense")
local H = defense.h
local M = require("scripts.combat.kit_shared")
local proto = require("scripts.core.proto")
local gunproto = require("scripts.core.gun_proto")
local gear = require("scripts.combat.gear")

local pick = handcraft.pick
local sorted_items = proto.item_names
local cache = {}
local function roboport_items()
  cache.roboport = cache.roboport or sorted_items(function(it) local q = it.place_as_equipment_result return q and q.type == "roboport-equipment" end)
  return cache.roboport
end
local function robot_items()
  cache.robot = cache.robot or sorted_items(function(it) local q = it.place_result return q and q.type == "construction-robot" end)
  return cache.robot
end
-- What a construction robot is worth beside a personal roboport (repairing and building near it), from its prototype: how fast it
-- flies and what it carries, counted only as far as one charge takes it (energy over the cost of a tile: moving plus the standing
-- drain over the time a tile takes); its health breaks a tie. Any mod's robot is read the same way; names never decide.
local function robot_score(name)
  local p = prototypes.item[name].place_result
  if not p then return 0 end
  local function get(f) local ok, v = pcall(function() return p[f] end) return ok and tonumber(v) or nil end
  local speed = get("speed") or 0.05
  local per_tile = (get("energy_per_move") or 0) + (get("energy_per_tick") or 0) / math.max(speed, 1e-3)
  local reach = (get("max_energy") and per_tile > 0) and get("max_energy") / per_tile or 60
  return speed * 60 * (1 + 0.5 * math.max((get("max_payload_size") or 1) - 1, 0)) * math.min(reach / 60, 1) + (p.get_max_health() or 0) * 1e-6
end
-- The robots a roboport equipment (a prototype) keeps: its robot limit.
local function robot_limit(equipment)
  local ok, lp = pcall(function() return equipment.logistic_parameters end)
  return ok and lp and lp.robot_limit or 0
end
-- What a roboport item is worth: the robots it keeps over the radius it works in (the same figure the grid plan ranks by).
local function roboport_score(name)
  local eq = prototypes.item[name].place_as_equipment_result
  local ok, lp = pcall(function() return eq and eq.logistic_parameters end)
  return defense.roboport_worth(ok and lp or {})
end
local function thrown_items()
  if not cache.thrown then
    cache.thrown = {}
    for _, n in ipairs(arms.items_of_type("capsule")) do if threat.capsule(n) then cache.thrown[#cache.thrown + 1] = n end end
  end
  return cache.thrown
end
-- What a capsule does a second when thrown at what stands in its area (hits only: the damage ones).
local function capsule_dps(cap)
  local sum = 0
  for _, h in ipairs(cap.info.hits) do sum = sum + h.amount * h.count end
  return sum * 60 / math.max(cap.cooldown, 1)
end
local function damage_only(cap) return #cap.info.hits > 0 and not cap.sticker and not cap.robots end
-- Whether the area gun it carries, with its ammo to hand, does more than its best damage capsule: from then on damage grenades are
-- not stocked, crafted or thrown (utility capsules are).
function M.better_area(e)
  local area = gear.roles(e).area
  if not (area and area.ammo and e.get_item_count(area.ammo) + (function()
    local n, ammo, guns = 0, e.get_inventory(defines.inventory.character_ammo), e.get_inventory(defines.inventory.character_guns)
    for i = 1, #guns do if ammo[i].valid_for_read and ammo[i].name == area.ammo then n = n + ammo[i].count end end
    return n
  end)() > 0) then return false end
  local best = 0
  for _, name in ipairs(arms.items_of_type("capsule")) do
    local cap = threat.capsule(name)
    -- (Only what it has or could make now: a better grenade it can't get doesn't keep it from the launcher.)
    local at_hand = e.get_item_count(name) > 0 or handcraft.count(e, name) > 0
    if cap and at_hand and damage_only(cap) then best = math.max(best, capsule_dps(cap)) end
  end
  return area.dps > best
end
-- The capsules worth stocking: all of them until a better area gun is at hand, then the utility ones.
local function usable_capsules(e)
  local out, better = {}, M.better_area(e)
  for _, n in ipairs(thrown_items()) do
    if not (better and damage_only(threat.capsule(n))) then out[#out + 1] = n end
  end
  return out
end
local function heal_names()
  if not cache.heal then
    cache.heal = {}
    for _, h in ipairs(threat.heal_items()) do cache.heal[#cache.heal + 1] = h.name end
  end
  return cache.heal
end
local function thrown_score(n, e)
  local t = threat.capsule(n)
  local sum = (t.robots and threat.robot_worth(t, e and threat.robot_context(e) or nil) or 0) + (t.sticker and 30 or 0)
  for _, h in ipairs(t.info.hits) do sum = sum + h.amount * h.count end
  for _, d in ipairs(t.info.dot) do sum = sum + d.amount * 5 end
  return sum
end
-- What is in each gun slot, from the gun and the ammo loaded (never from a name). `area` of a gun with nothing loaded isn't said:
-- what it could fire takes counting what can be made, and whoever shoots now (select, engage) only asks about the loaded ones.
local function slots(e)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local list = {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local a = ammo[i]
      local loaded = a.valid_for_read and a.name or nil
      list[#list + 1] = {slot = i, gun = guns[i].name, range = arms.range_with(gunproto.attack(guns[i].prototype), loaded),
        area = loaded and (threat.blast(loaded) > 0 or threat.ammo(loaded).chain ~= nil), ammo = loaded, count = loaded and a.count or 0}
    end
  end
  return list
end
-- The same with the role of each.
local function slot_roles(e)
  local list = slots(e)
  handcraft.look(e, function()
    for _, s in ipairs(list) do
      if not s.ammo then s.area = gear.hits_area(e, s.gun) end
    end
  end)
  local plain = {}
  local widest = 0
  for _, s in ipairs(list) do
    if not s.area then
      plain[#plain + 1] = s
      widest = math.max(widest, s.range)
      if s.ammo then
        local st = threat.shot_stats(e.force, gunproto.attack(prototypes.item[s.gun]), s.ammo)
        s.alpha = threat.per_shot(threat.ammo(s.ammo), {}, st.mult)
        s.dps = s.alpha * st.rate
      end
    end
  end
  -- (From what is loaded, never from a name: the gun for the bulk is the one with the most sustained damage weighed by reach; the priority one
  -- out-reaches it with a heavier shot; what is left is a backup for up close.)
  local general
  for _, s in ipairs(plain) do
    local v = (s.dps or 0) * (0.5 + 0.5 * s.range / math.max(widest, 1)) * ((s.ammo and threat.ammo(s.ammo).line) and 0.5 or 1)
    s.value = v
    if not general or v > general.value then general = s end
  end
  for _, s in ipairs(list) do
    if s.area then s.role = "area"
    elseif s == general then s.role = "general"
    elseif general and s.range >= general.range * 1.3 and (s.alpha or 0) >= (general.alpha or 0) * 1.5 then s.role = "priority"
    elseif general and s.range > general.range then s.role = "long-reach backup"
    else s.role = "close-range backup" end
  end
  return list
end
M.slot_roles = slot_roles
-- Which gun is in hand: the long-range one while the nearest enemy is beyond the short one's reach, the short one when they are
-- close (cornered), the area one only for a clump of them with nothing of ours in the blast. Never the area one near own buildings.
function M.select(rec)
  local e = rec.entity
  M.unload_bombs(rec)
  local list = slots(e)
  if #list < 2 then return end
  local loaded = {}
  for _, s in ipairs(list) do if s.ammo then loaded[#loaded + 1] = s end end
  if #loaded == 0 then return end
  local widest = 0
  for _, s in ipairs(loaded) do if s.range > widest then widest = s.range end end
  local nearest, nd
  local near_count = 0
  for _, en in ipairs(enemies.near(e.surface, e.force, e.position, widest + 2, enemies.ROAMING_TYPES)) do
    local d = util.distance(e.position, en.position)
    if not nd or d < nd then nearest, nd = en, d end
  end
  local short, long, area
  for _, s in ipairs(loaded) do
    if s.area then if not (s.ammo and threat.bomb(s.ammo)) and (not area or s.range > area.range) then area = s end
    else
      if not short or s.range < short.range then short = s end
      if not long or s.range > long.range then long = s end
    end
  end
  local pick_slot
  if nearest then
    near_count = #enemies.near(e.surface, e.force, nearest.position, 6, enemies.ROAMING_TYPES)
    local blast = area and threat.blast(area.ammo) or 0
    if area and near_count >= 3 and nd <= area.range and (blast == 0 or (nd > blast + arms.BLAST_MARGIN and arms.own_near(e, nearest.position, blast + arms.BLAST_MARGIN) == nil
      and arms.own_near(e, e.position, blast + arms.BLAST_MARGIN) == nil)) then
      pick_slot = area
    else
      -- The priority target and the gun for it (M.engage); the old short/long rule when there is none.
      local eng = M.engage(rec)
      if eng then
        for _, s in ipairs(loaded) do if s.slot == eng.slot then pick_slot = s end end
      end
      if not pick_slot then
        if short and long and (nd <= short.range or long.ammo == engineer.reserved(rec)) then pick_slot = short else pick_slot = long or short end
      end
    end
  end
  -- Pellets would go through something of ours on the way: the other gun instead (the guard holds fire with no other).
  if pick_slot and nearest and engineer.shoot_guard and not engineer.shoot_guard(rec, pick_slot.ammo, nearest.position) then
    for _, s in ipairs(loaded) do
      if s ~= pick_slot and not s.area and engineer.shoot_guard(rec, s.ammo, nearest.position) then pick_slot = s break end
    end
  end
  local current = e.selected_gun_index or 1
  -- No enemy near: whatever is in hand stays, unless it is an area gun with something of ours in its blast.
  if not pick_slot then
    for _, s in ipairs(list) do
      if s.slot == current and s.area and s.ammo and arms.own_near(e, e.position, threat.blast(s.ammo) + arms.BLAST_MARGIN) then pick_slot = long or short end
    end
  end
  if pick_slot and pick_slot.slot ~= current then engineer.aim(rec, {slot = pick_slot.slot, defence = true}) end
end
engineer.select_gun = M.select
---------------------------------------------------------------------------
-- Target priority and the gun per target (what the engineer shoots first, and with which gun).
--
-- Each hostile mobile thing within reach of a loaded gun is scored (threat.priority); the biggest score is the priority target.
-- For a target every non-area gun is worth min(damage of a shot after the target's resistances, the health it has) times the shots
-- a second: a slow heavy shot is wasted on a small unit (the overkill) and is the gun for a big one; few rounds left are kept for
-- the priority target. The area gun is left to M.select's clump rule. The pick is kept unless another is clearly better, so it
-- doesn't flip from tick to tick.
local KEEP, KEEP_TICKS = threat.KEEP, threat.KEEP_TICKS
-- A heavy gun (a shot several times another's, fired slower, as combat/gear judges it) is left out for what the other one kills within this.
local HEAVY_SHOT, KILL_SECONDS = 3, 3
-- {slot, target} for the moment, or nil when no loaded gun is for anything in view. The gun may not reach its target yet: it is taken
-- in hand and waits.
function M.engage(rec)
  local e = rec.entity
  local list = slots(e)
  local guns = {}
  local widest = 0
  local held_back = engineer.reserved(rec)
  for _, s in ipairs(list) do
    if s.ammo and not s.area and s.ammo ~= held_back then
      local ap = gunproto.attack(prototypes.item[s.gun])
      s.stats = threat.shot_stats(e.force, ap, s.ammo)
      s.info = threat.ammo(s.ammo)
      guns[#guns + 1] = s
      widest = math.max(widest, s.range)
    end
  end
  if #guns == 0 then return nil end
  local held = rec.engage
  local target, best = threat.priority(enemies.near(e.surface, e.force, e.position, widest, enemies.ROAMING_TYPES), e.position, threat.worn(e), held)
  if not best then return nil end
  local tresist = threat.resistances(target.prototype)
  local hp = target.health
  local d = util.distance(e.position, target.position)
  -- What each gun is worth against it, whether or not it reaches yet.
  local function value_of(s)
    local per = threat.per_shot(s.info, tresist, s.stats.mult)
    local value = math.min(per, hp) * s.stats.rate + threat.over_time(s.info, tresist, s.stats.mult)
    -- (Rounds left: a gun nearly out is the priority target's, and loses the rest.)
    local rounds = s.count * (prototypes.item[s.ammo].magazine_size or 1)
    if rounds < 10 and target ~= best then value = value * rounds / 10 end
    return value
  end
  for _, s in ipairs(guns) do
    s.value, s.alpha = value_of(s), threat.per_shot(s.info, {}, s.stats.mult)
  end
  -- The heavy one is for what the others hurt badly, what hurts us from past their reach, or when nothing else is loaded.
  local function reaches_past(s)
    local ok, ap = pcall(function() return gunproto.attack(target.prototype) end)
    local theirs = ok and ap and ap.range or 0
    return theirs > s.range and d <= theirs + 2
  end
  local function spares(heavy)
    for _, s in ipairs(guns) do
      if s ~= heavy and heavy.alpha >= HEAVY_SHOT * s.alpha and heavy.stats.rate < s.stats.rate and hp <= s.value * KILL_SECONDS
          and not reaches_past(s) then return true end
    end
    return false
  end
  local function heavier(a, b) return a.alpha >= HEAVY_SHOT * b.alpha and a.stats.rate < b.stats.rate end
  local fit = {}
  for _, s in ipairs(guns) do
    -- (Out of reach it is only waited for when it spares a heavy shot; otherwise what reaches fires.)
    local waits = false
    for _, other in ipairs(guns) do waits = waits or (heavier(other, s) and spares(other)) end
    if not spares(s) and (s.range >= d or waits) then fit[#fit + 1] = s end
  end
  -- A gun whose round a tree or rock takes waits while another's line is clear.
  local clear = {}
  for _, s in ipairs(fit) do
    if s.value > 0 and not arms_line.blocked(rec, target, s.info) then clear[#clear + 1] = s end
  end
  if #clear > 0 then fit = clear end
  local pick
  for _, s in ipairs(fit) do
    if s.value > 0 and (not pick or s.value > pick.value) then pick = s end
  end
  if not pick then return nil end
  if held and held.slot ~= pick.slot and game.tick - held.tick < KEEP_TICKS then
    for _, s in ipairs(fit) do
      if s.slot == held.slot and s.value * KEEP >= pick.value then pick = s end
    end
  end
  if not held or held.target ~= target or held.slot ~= pick.slot then
    rec.engage = {target = target, slot = pick.slot, tick = game.tick, gun = pick.gun, ammo = pick.ammo}
  end
  rec.engage.seen = game.tick
  return rec.engage
end
-- What a running fight holds until it ends, one gun slot and its ammo, said on its job (one set aside under an evade still holds it).
local function held_ammo(rec, i)
  local j = job_chain.find(rec, function(job) return job.holds and job.holds.slot == i end)
  return j and j.holds
end
local function is(slot, name, quality) return slot.valid_for_read and slot.name == name and (not quality or slot.quality.name == quality) end
-- A slot brought to hold `name` (what else is in it back to the pack), up to `count` rounds of it.
local function load(e, i, name, count, quality)
  local main, slot = e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo)[i]
  if slot.valid_for_read and not is(slot, name, quality) then util.move_stack(slot, main) end
  if slot.valid_for_read and (not is(slot, name, quality) or slot.count >= count) then return end
  local stack = main.find_item_stack(quality and {name = name, quality = quality} or name)
  if stack then slot.transfer_stack(stack, math.min(stack.count, count - (slot.valid_for_read and slot.count or 0))) end
end
-- A fight's word for its gun: `ammo` in slot `i` until `job` ends. Loads it (the one way a fight loads a gun) and says whether it is in.
function M.hold(rec, job, i, ammo, count, quality)
  job.holds = {slot = i, ammo = ammo, quality = quality}
  load(rec.entity, i, ammo, count or 20, quality)
  return is(rec.entity.get_inventory(defines.inventory.character_ammo)[i], ammo, quality)
end
-- A bomb in a gun slot comes out into the pack, unless a running fight holds it there (M.hold): a clear's atomic plan loads its own
-- and fires it. (The game loads one by itself when it is put into a character, and a plan called off left it in.)
local function unload_bombs(rec)
  local e = rec.entity
  local ammo = e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #ammo do
    if ammo[i].valid_for_read and threat.bomb(ammo[i].name) then
      local held = held_ammo(rec, i)
      if not (held and held.ammo == ammo[i].name) then arms.unload(ammo[i], e.get_main_inventory()) end
    end
  end
end
M.unload_bombs = unload_bombs
-- Ammo into every gun slot from the pack, the best by what it does to the enemies of the place armed for (arms.pick, the very choice arm
-- makes, so the two never trade a gun's ammo back and forth; the enemies are read only when two ammos are weighed), up to `t.ammo` a slot
-- and never past what is held. Area ammo comes out with something of ours in its blast. Nothing is crafted or swapped: this is what a
-- fight tops up between shots (defense_upkeep), and the last step of fill_guns.
local function fill_ammo(rec, e, t)
  local seen
  t = t or defense.kit.targets(rec)
  local main = e.get_main_inventory()
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  unload_bombs(rec)
  for i = 1, #guns do
    if guns[i].valid_for_read then
      -- (What a fight holds counts while there is some of it, in the slot or the pack.)
      local held = held_ammo(rec, i)
      if held and (is(ammo[i], held.ammo, held.quality)
          or main.find_item_stack(held.quality and {name = held.ammo, quality = held.quality} or held.ammo)) then
        load(e, i, held.ammo, t.ammo, held.quality)
      else
        local cats = arms.categories(gunproto.attack(guns[i].prototype))
        local slot = ammo[i]
        -- (Area ammo comes out with something of ours in its blast. A fight's own stays: its blast guard holds the fire.)
        arms.unload_unsafe(e, slot, main, e.position)
        local name = arms.pick{holder = main, cats = cats, hand = true, e = e, at = e.position, loaded = slot.valid_for_read and slot.name or nil,
          enemies = function()
            seen = seen or threat.enemies(e.surface, e.force, defense.arm_target(rec), threat.ARMING)
            return seen
          end}
        if name then load(e, i, name, t.ammo) end
      end
    end
  end
end
M.fill_ammo = fill_ammo
-- The magazines of `name` the kit keeps for the engineer's own guns (its target in each that fires them: fill_ammo), and what
-- it holds toward them: 0 and nil with the kit off or no gun that fires them.
local function kept(rec, name)
  if rec.defense and rec.defense.kit_on == false then return 0 end
  local held, guns = util.gun_holds(rec.entity, name)
  if not held then return 0 end
  return M.targets(rec).ammo * guns, held
end
-- How many magazines of `name` there are for the guard's turrets (combat/guards): what is over what the kit keeps, and over the gun's
-- part (util.turret_spare) at the least.
function M.spare(rec, name)
  local keep, held = kept(rec, name)
  local n = util.turret_spare(rec.entity, name)
  if not held then return n end
  return math.max(math.min(n, held - keep), 0)
end
-- How many of `name` the engineer has to hold for the guard's turrets to get `n`: the other way round, for what has to be made or fetched.
function M.total(rec, name, n)
  local keep, held = kept(rec, name)
  local have, spare = rec.entity.get_item_count(name), M.spare(rec, name)
  if spare >= n then return have end
  return have + n - spare + math.max(keep - (held or keep), 0)
end
-- Guns into the slots for the roles that are missing and ammo into every slot (the best by damage; area ammo not near own buildings).
local function fill_guns(rec, e, t)
  t = t or defense.kit.targets(rec)
  local main = e.get_main_inventory()
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local r = gear.roles(e)
  local want = {}
  local function add(info) if info then for _, w in ipairs(want) do if w.name == info.name then return end end want[#want + 1] = info end end
  -- (A gun is kept and equipped in a role only with its ammo in hand (fetched by arm, held, or makeable now). A gun whose ammo stayed in a chest is left.)
  for _, key in ipairs(gear.ROLE_KEYS) do
    local info = r[key]
    if info and (e.get_item_count(info.ammo) > 0 or handcraft.count(e, info.ammo) > 0) then add(info) end
  end
  -- A gun no role wants (the pistol, once a better one fills its role) goes back to the pack, its ammo with it, when something wanted is held
  -- (the arm job puts them in the kit chest).
  -- (A gun of the same kind in a second slot is not a second role: only the first slot of a wanted gun is kept when another wanted gun waits
  -- in the pack, and a hidden one - a vehicle's gun item - is never kept in a character's slot.)
  local first_slot = {}
  for i = 1, #guns do
    if guns[i].valid_for_read and not first_slot[guns[i].name] then first_slot[guns[i].name] = i end
  end
  for i = 1, #guns do
    if guns[i].valid_for_read then
      local keep = false
      for _, x in ipairs(want) do if x.name == guns[i].name and first_slot[x.name] == i then keep = true end end
      local waiting = false
      for _, x in ipairs(want) do
        local held = main.get_item_count(x.name) > 0
        local placed = false
        for j = 1, #guns do if guns[j].valid_for_read and guns[j].name == x.name then placed = true end end
        waiting = waiting or (held and not placed)
      end
      if not keep and (waiting or guns[i].prototype.hidden) then
        if ammo[i].valid_for_read then util.move_stack(ammo[i], main) end
        util.move_stack(guns[i], main)
      end
    end
  end
  local crafted
  for _, w in ipairs(want) do
    local equipped = false
    for i = 1, #guns do if guns[i].valid_for_read and guns[i].name == w.name then equipped = true end end
    if not equipped then
      local stack = main.find_item_stack(w.name)
      if stack then
        -- A free slot, else the slot of a gun that isn't wanted.
        local slot
        for i = 1, #guns do if not guns[i].valid_for_read then slot = i break end end
        if not slot then
          for i = 1, #guns do
            local keep = false
            for _, x in ipairs(want) do if x.name == guns[i].name and first_slot[x.name] == i then keep = true end end
            if not keep then slot = i break end
          end
        end
        if slot then
          if guns[slot].valid_for_read then guns[slot].swap_stack(stack) else guns[slot].transfer_stack(stack, 1) end
        end
      elseif not crafted and not crafts.busy(rec) and H.can_craft(e, w.name) and H.surplus_ok(rec, w.name) and H.craft(rec, w.name, 1, true, "kit") > 0 then
        crafted = w.name
      end
    end
  end
  M.fill_ammo(rec, e, t)
  -- (Second: the roles it went by, for a caller that reports on them - not after a craft, which changes what the pack can make.)
  return crafted, not crafted and r or nil
end
M.fill_guns = fill_guns
-- The prototype memos a pass reads, built ahead a slice a call after a load (knowledge/warm.lua): the first pass would otherwise build
-- them in one tick, tens of ms with many mods. Returns whether all are built.
local function each(kind, step)
  local at = 0
  return function()
    local names = arms.items_of_type(kind)
    for i = at + 1, math.min(at + 10, #names) do step(names[i]) end
    at = at + 10
    return at >= #names
  end
end
local WARM = {
  each("ammo", function(name) threat.ammo(name) threat.blast(name) end),
  function() arms.ammo_list() return true end,
  each("capsule", function(name) threat.heal(name) threat.capsule(name) end),
  function() heal_names() thrown_items() return true end,
  function() arms.hand_guns() return true end,
  function() arms.warm_placing("ammo-turret") return true end,
  function() arms.warm_placing("wall") return true end,
  function() arms.vehicle_items() return true end,
  function() roboport_items() return true end,
  function() robot_items() return true end,
}
local warming = 1
function M.warm()
  local step = WARM[warming]
  if step and step() then warming = warming + 1 end
  return WARM[warming] == nil
end

-- Whether an item is combat kit (guns, ammo, armor, equipment, capsules, repair and healing items, turrets, walls, robots).
local function is_kit(name)
  local it = prototypes.item[name]
  if not it then return false end
  if it.type == "gun" or it.type == "ammo" or it.type == "armor" or it.type == "capsule" or it.type == "repair-tool" then return true end
  if it.place_as_equipment_result or threat.heal(name) > 0 then return true end
  local placed = it.place_result
  return placed ~= nil and (placed.type == "ammo-turret" or placed.type == "electric-turret" or placed.type == "wall" or placed.type == "gate"
    or placed.type == "construction-robot" or placed.type == "logistic-robot")
end

local ROBOTS_MAX = 100 -- the most construction robots fetched for a roboport's limit (two stacks)
return {ROBOTS_MAX = ROBOTS_MAX, fill_ammo = fill_ammo, fill_guns = fill_guns, heal_names = heal_names, is_kit = is_kit, pick = pick, roboport_items = roboport_items, robot_items = robot_items, roboport_score = roboport_score, robot_limit = robot_limit, robot_score = robot_score, slot_roles = slot_roles, thrown_score = thrown_score, usable_capsules = usable_capsules}
