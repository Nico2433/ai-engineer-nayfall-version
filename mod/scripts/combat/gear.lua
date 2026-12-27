-- GEAR: which guns the engineer carries, in which role, with which rounds and how many.
-- This file reads the game and hands the facts to combat/gear_decide.lua, which works them out. Whoever wants the roles, or what
-- a gun or a turret is fed with, asks here.
local handcraft = require("scripts.core.handcraft")
local enemies = require("scripts.core.enemies")
local gunproto = require("scripts.core.gun_proto")
local arms = require("scripts.knowledge.arms")
local threat = require("scripts.knowledge.threat")
local D = require("scripts.combat.gear_decide")

local M = {}

-- The keys of what `roles` chooses, in the order the slots and the fetch take them.
M.ROLE_KEYS = {"general", "area", "priority", "backup", "spare"}

---------------------------------------------------------------------------
-- The priority enemy of the place being armed for: the toughest thing there (the most health). The loadout must hold a gun that can
-- kill it (a big unit with resistances that the guns for small ones barely scratch), read from the shot math.
local PRIORITY_TICKS = 20 * 3600
-- Remembers the toughest of `enemies` (threat.enemies entries) as the one this engineer arms against.
function M.note_priority(e, enemies)
  local top, hp
  for _, en in ipairs(enemies) do
    local proto = prototypes.entity[en.name]
    local ok, health = pcall(function() return proto.get_max_health() end)
    if ok and proto.type ~= "unit-spawner" and (not hp or health > hp) then top, hp = en.name, health end
  end
  storage.arm_priority = storage.arm_priority or {}
  storage.arm_priority[e.unit_number] = top and {name = top, tick = game.tick} or nil
end
local function priority_of(e)
  local t = storage.arm_priority and storage.arm_priority[e.unit_number]
  if t and game.tick - t.tick < PRIORITY_TICKS and prototypes.entity[t.name] then return prototypes.entity[t.name] end
end
local function entry_of(e, proto) return threat.entry(proto, 1, enemies.max_health(proto, e.surface)) end

---------------------------------------------------------------------------
-- What the working-out is handed. `has(item)`, `count(item)`: over what can be fetched, instead of what it holds or can make now.
local function facts_of(e, has, count)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local worn = {}
  for i = 1, #guns do
    if guns[i].valid_for_read then
      worn[i] = {gun = guns[i].name, hidden = guns[i].prototype.hidden, ammo = ammo[i].valid_for_read and ammo[i].name or nil}
    end
  end
  local function can(name)
    if has then return has(name) end
    return e.get_item_count(name) > 0 or handcraft.count(e, name) > 0
  end
  return {
    slots = #guns, worn = worn, guns = arms.hand_guns(), force = e.force,
    can_gun = function(g)
      if has then return has(g) end
      return e.get_main_inventory().get_item_count(g) > 0 or handcraft.count(e, g) > 0
    end,
    can = can,
    n = function(name) return count and count(name) or math.max(e.get_item_count(name), handcraft.count(e, name)) end,
    sure = function(name)
      if not can(name) then return 0 end
      return count and count(name) or e.get_item_count(name)
    end,
    at_hand = function(g) return has and has(g) or e.get_item_count(g) > 0 end,
  }
end

-- The roles over the guns it has or could make (with `has(item)`: over what can be fetched): see gear_decide.roles. A view for
-- tests, whose `has` and `count` don't agree: nothing in the mod calls it.
function M.roles_by(e, has, count)
  return handcraft.look(e, function()
    local facts = facts_of(e, has, count)
    local proto = priority_of(e)
    facts.top = proto and {name = proto.name, entry = entry_of(e, proto)} or nil
    return D.roles(facts)
  end)
end
-- The same for whoever asks in the mod: with `count(item)`, how many there are of each in what can be fetched.
function M.roles(e, count)
  return M.roles_by(e, count and function(n) return count(n) > 0 end, count)
end
-- Whether what the gun `g` would be fed with, of what it holds or can make, hits an area.
function M.hits_area(e, g) return D.gun(facts_of(e), g).area end

-- The gun of a role (`info`): two stacks of its ammo, never fewer than the rounds that count as enough (a stack of railgun ammo is 10);
-- `least`: more than that, for a job. `count`: what there is to take it from (nil: what it holds).
function M.feed_gun(e, info, count, least)
  local item = prototypes.item[info.ammo]
  local want = math.max(2 * item.stack_size, math.ceil(D.ENOUGH / math.max(item.magazine_size or 1, 1)), least or 0)
  -- (The area gun's is made up with area ammo alone: a plain rocket is no next best for a group.)
  local hits_an_area = info.area and function(name) return D.area_radius(name) > 0 end or nil
  return D.feed({cats = arms.categories(gunproto.attack(prototypes.item[info.name])), hand = true, filter = hits_an_area}, info.ammo, want,
    count or function(n) return e.get_item_count(n) end)
end
-- Turrets (entity prototype `proto`) with `want` rounds between them: `first` is the ammo picked for them, against `against` (nil: nobody).
function M.feed_turrets(e, proto, first, want, count, against)
  local ap = gunproto.attack(proto)
  return D.feed({cats = arms.categories(ap), force = e.force, ap = ap, turret = proto.name, enemies = against or {}, e = e, at = e.position},
    first, want, count or function(n) return e.get_item_count(n) end)
end

---------------------------------------------------------------------------
-- One line for arm's reasoning: the toughest enemy where it is arming for and the gun in hand that hurts it most.
function M.priority_line(e, enemies, why_there)
  local top, hp
  for _, en in ipairs(enemies) do
    local proto = prototypes.entity[en.name]
    local ok, health = pcall(function() return proto.get_max_health() end)
    if ok and proto.type ~= "unit-spawner" and (not hp or health > hp) then top, hp = proto, health end
  end
  if not top then return nil end
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local best_gun, best_ammo, best_v
  for i = 1, #guns do
    if guns[i].valid_for_read and ammo[i].valid_for_read then
      local v = arms.gun_value(e.force, guns[i].name, {entry_of(e, top)}, ammo[i].name)
      if not best_v or v > best_v then best_gun, best_ammo, best_v = guns[i].name, ammo[i].name, v end
    end
  end
  return "priority enemy " .. top.name .. " (" .. math.floor(hp) .. " health, from " .. (why_there or "the target") .. "): " ..
    (best_gun and (best_gun .. " with " .. best_ammo .. " does about " .. math.floor(best_v) .. " a second to it") or "no loaded gun to hurt it")
end

return M
