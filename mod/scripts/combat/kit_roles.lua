-- Kit roles: prototype scans for guns, capsules and robots and the guns' ammo fill. (Which gun has which role is combat/gear's; which is in hand, crew/shot's.)
-- (A part of scripts.combat.kit: same module table, see kit.lua.)
local barred = require("scripts.core.barred")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local threat = require("scripts.knowledge.threat")
local arms = require("scripts.knowledge.arms")
local defense = require("scripts.combat.defense")
local H = defense.h
local M = require("scripts.combat.kit_shared")
local proto = require("scripts.core.proto")
local gear = require("scripts.combat.gear")
local shot = require("scripts.crew.shot")
local wear = require("scripts.combat.wear")

local pick = handcraft.pick
local sorted_items = proto.item_names
local cache = {}
local function roboport_items()
  cache.roboport = cache.roboport or sorted_items(function(it) local q = it.place_as_equipment_result return q and q.type == "roboport-equipment" end)
  return cache.roboport
end
local function robot_items()
  cache.robot = cache.robot or sorted_items(function(it) local q = it.place_result return q and q.type == "construction-robot" end)
  return barred.of(cache.robot)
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
    cache.thrown = {} -- (of every capsule there is: what is barred is left out as it is read)
    for n in pairs(prototypes.get_item_filtered{{filter = "type", type = "capsule"}}) do if threat.capsule(n) then cache.thrown[#cache.thrown + 1] = n end end
    table.sort(cache.thrown)
  end
  return barred.of(cache.thrown)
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
  return barred.of(cache.heal)
end
-- `read`: a table of the caller's for many kinds weighed in one go: what is round it is read once for them.
local function thrown_score(n, e, read)
  local t = threat.capsule(n)
  local ctx
  if t.robots and e then
    ctx = read and read.robots or threat.robot_context(e)
    if read then read.robots = ctx end
  end
  local sum = (t.robots and threat.robot_worth(t, ctx) or 0) + (t.sticker and 30 or 0)
  for _, h in ipairs(t.info.hits) do sum = sum + h.amount * h.count end
  for _, d in ipairs(t.info.dot) do sum = sum + d.amount * 5 end
  return sum
end
-- The same with the role of each, as the last arming loaded it (combat/wear): a gun it didn't put there, or one not armed yet, has
-- none to tell.
local function slot_roles(e)
  local list = shot.slots(e)
  local kept = storage.worn_roles and storage.worn_roles[e.unit_number] or {}
  for _, s in ipairs(list) do
    local w = kept[s.slot]
    s.role = w and w.gun == s.gun and w.role or "not weighed yet"
    -- (An empty slot of the area gun: its ammo stays in the pack beside our buildings. Plain rounds put in since: it isn't that now.)
    if not s.ammo then s.area = s.role == "area" elseif s.role == "area" and not s.area then s.role = "not weighed yet" end
  end
  return list
end
M.slot_roles = slot_roles
-- What goes into which slot is combat/wear's; the kit's names stay for whoever calls them.
M.hold = wear.hold
M.unload_bombs = wear.unload_bombs
-- (What it holds, to the number a slot takes, against those of the place armed for.)
local function fill_ammo(rec, e, t)
  local foes = defense.foes(rec)
  wear.fill_ammo(rec, e, (t or defense.kit.targets(rec)).ammo, foes)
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
-- A gun it lacks for a role is made (the arming itself puts guns into slots: defense.arm). `order`: the arguments of an order, which
-- pays as arm does for its main gun (what a goal saves too, behind a craft under way); nil: its own pass, from spare materials only.
local function make_gun(rec, e, order)
  return wear.make_gun(rec, e, defense.foes(rec), function(name)
    if order then return H.can_craft(e, name) and H.craft(rec, name, 1, order.quiet) > 0 end
    return H.can_craft(e, name) and H.surplus_ok(rec, name) and H.craft(rec, name, 1, true, "kit") > 0
  end, order ~= nil)
end
M.make_gun = make_gun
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
return {ROBOTS_MAX = ROBOTS_MAX, fill_ammo = fill_ammo, make_gun = make_gun, heal_names = heal_names, is_kit = is_kit, pick = pick, roboport_items = roboport_items, robot_items = robot_items, roboport_score = roboport_score, robot_limit = robot_limit, robot_score = robot_score, slot_roles = slot_roles, thrown_score = thrown_score, usable_capsules = usable_capsules}
