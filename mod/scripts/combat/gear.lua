-- GEAR: which guns the engineer carries, in which role, with which rounds and how many.
-- This file reads the game and hands the facts to combat/gear_decide.lua, which works them out. Whoever wants the roles, or what
-- a gun or a turret is fed with, asks here.
local handcraft = require("scripts.core.handcraft")
local sorted = require("scripts.core.sorted")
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
local function facts_of(e, has, count, foes)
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
    slots = #guns, worn = worn, guns = arms.hand_guns(), force = e.force, enemies = foes,
    can_gun = function(g)
      if has then return has(g) end
      return e.get_main_inventory().get_item_count(g) > 0 or handcraft.count(e, g) > 0
    end,
    can = can,
    n = function(name)
      if count then return count(name) end
      local held = e.get_item_count(name)
      -- (Past enough rounds nobody asks how many more could be made, and asking costs: some 0.07 ms a recipe in a big pack.)
      if held * (prototypes.item[name].magazine_size or 1) >= D.ENOUGH then return held end
      return math.max(held, handcraft.count(e, name))
    end,
    sure = function(name)
      if not can(name) then return 0 end
      return count and count(name) or e.get_item_count(name)
    end,
    at_hand = function(g) return has and has(g) or e.get_item_count(g) > 0 end,
  }
end

-- The roles over the guns it has or could make (with `has(item)`: over what can be fetched): see gear_decide.roles. A view for
-- tests, whose `has` and `count` don't agree: nothing in the mod calls it.
function M.roles_by(e, has, count, foes)
  return handcraft.look(e, function()
    -- (The enemies as a list, read once: the working-out takes no function.)
    local list = foes
    if type(list) == "function" then list = list() end
    local facts = facts_of(e, has, count, list)
    local proto = priority_of(e)
    facts.top = proto and {name = proto.name, entry = entry_of(e, proto)} or nil
    return D.roles(facts)
  end)
end
-- The same for whoever asks in the mod: with `count(item)`, how many there are of each in what can be fetched; `foes`: those it is
-- armed against (defense.foes: every asker hands in the same, this file may not look about for itself).
function M.roles(e, count, foes)
  return M.roles_by(e, count and function(n) return count(n) > 0 end, count, foes)
end
-- Everything `held`'s answer hangs on. A count matters up to ENOUGH only (a magazine holds a round or more), so firing changes nothing.
local hand_items, hand_categories
local function hangs_on(e, enemies)
  if not hand_items then
    local items, cats = {}, {}
    for _, g in ipairs(arms.hand_guns()) do
      items[g] = true
      for c in pairs(arms.categories(gunproto.attack(prototypes.item[g]))) do cats[c] = true end
    end
    for _, a in ipairs(arms.ammo_list()) do if cats[a.category] then items[a.name] = true end end
    hand_items, hand_categories = sorted.keys(items), sorted.keys(cats)
  end
  local out = {e.force.index, e.surface.index}
  local function add(x) out[#out + 1] = x end
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #guns do
    add(guns[i].valid_for_read and guns[i].name or "-")
    add(ammo[i].valid_for_read and ammo[i].name or "-")
  end
  for _, name in ipairs(hand_items) do
    local n = e.get_item_count(name)
    if n > 0 then add(name); add(math.min(n, D.ENOUGH)) end
  end
  for _, c in ipairs(hand_categories) do add(e.force.get_ammo_damage_modifier(c)); add(e.force.get_gun_speed_modifier(c)) end
  local top = priority_of(e)
  add(top and top.name or "-")
  for _, en in ipairs(enemies or {}) do add(en.name); add(en.weight); add(en.health) end
  return table.concat(out, " ")
end
-- The roles over what it holds, as last worked out while nothing they hang on has changed: for whoever only names them. Not in
-- `storage`: what is kept here is asked for by all of the above, so a player who joins without it gets the same answer, only later.
-- (The enemies are read every time, kept answer or not: reading them may write `storage`, the same in every game.)
local last = {}
function M.held(e, foes)
  local enemies = type(foes) == "function" and foes() or foes
  local key, kept = hangs_on(e, enemies), last[e.unit_number]
  if not (kept and kept.key == key) then
    kept = {key = key, roles = M.roles(e, function(n) return e.get_item_count(n) end, enemies)}
    last[e.unit_number] = kept
  end
  return kept.roles
end

-- The gun of a role (`info`): two stacks of its ammo, never fewer than the rounds that count as enough (a stack of railgun ammo is 10);
-- `least`: more than that, for a job. `count`: what there is to take it from (nil: what it holds). `foes`: as `roles` was handed them.
function M.feed_gun(e, info, count, least, foes)
  local item = prototypes.item[info.ammo]
  local want = math.max(2 * item.stack_size, math.ceil(D.ENOUGH / math.max(item.magazine_size or 1, 1)), least or 0)
  -- (The area gun's is made up with area ammo alone, a plain rocket is no next best for a group; any other's without a blast.)
  local kind = function(name) return threat.hits_area(name) == info.area end
  return D.feed({cats = arms.categories(gunproto.attack(prototypes.item[info.name])), hand = true, filter = kind, enemies = foes}, info.ammo,
    want, count or function(n) return e.get_item_count(n) end)
end
-- What the hand loads the gun `gun` with, of what `ctx.holder` holds, by the gun's role in the plan: the area gun what its blast does to
-- a group, the priority gun its shot against the toughest, any other the most damage against `ctx.enemies` and no blast while there is
-- plain ammo. `ctx`: arms.pick's, with `slot_count`, how much of `loaded` is in the slot. Returns the name (nil: nothing to load) and
-- the area ammo kept off for its blast. `ctx.plan`: gives the plan the caller goes by (one for one arming, made before a gun is
-- moved). (The plan is only worked out when two answers differ: it costs about a millisecond.)
function M.load(e, gun, ctx)
  local loaded = ctx.loaded
  local function rounds(name, n)
    if name == loaded then n = n + (ctx.slot_count or 0) end
    return n * (prototypes.item[name].magazine_size or 1)
  end
  local ap = gunproto.attack(prototypes.item[gun])
  local function tier(name, n) return D.tier(e.force, ap, name, rounds(name, n)) end
  -- (The priority gun against the toughest is fired from afar: what flies past near counts there.)
  local function afar(name, n) return rounds(name, n) >= D.ENOUGH and 1 or 0 end
  local function of(area, score, rank)
    local c = {}
    for k, v in pairs(ctx) do c[k] = v end
    c.tier, c.score = rank or tier, score
    c.filter = function(name) return threat.hits_area(name) == area end
    return arms.pick(c)
  end
  local plain, _, _, plain_off = of(false)
  local area, _, _, area_off = of(true, D.group_score)
  -- (What is in the slot counts as one of its kind though the pack has no more: it isn't changed for the other kind for that.)
  if loaded and threat.hits_area(loaded) then area = area or (plain and loaded)
  elseif loaded then plain = plain or (area and loaded) end
  local roles
  local function is(key)
    -- (Over what it holds, as the hand has it: a gun it could only make takes no role from one in a slot.)
    roles = roles or ctx.plan and ctx.plan() or M.roles(e, function(n) return e.get_item_count(n) end, ctx.enemies)
    return roles[key] ~= nil and roles[key].name == gun
  end
  local off = area_off or plain_off
  if area and (not plain or is("area")) then return area, off end
  local top = plain and priority_of(e)
  if top then
    local one = of(false, function(name) return arms.gun_value(e.force, gun, {entry_of(e, top)}, name) end, afar)
    if one and one ~= plain and is("priority") then return one, off end
  end
  return plain, off
end
-- Turrets (entity prototype `proto`) with `want` rounds between them: `first` is the ammo picked for them, against `against` (nil: nobody).
function M.feed_turrets(e, proto, first, want, count, against)
  local ap = gunproto.attack(proto)
  return D.feed({cats = arms.categories(ap), force = e.force, ap = ap, turret = proto.name, enemies = against or {}, e = e, at = e.position},
    first, want, count or function(n) return e.get_item_count(n) end)
end

---------------------------------------------------------------------------
-- One line for arm's reasoning: the toughest enemy where it is arming for (as `note_priority` found it) and the gun in hand that hurts it
-- most.
function M.priority_line(e, why_there)
  local top = priority_of(e)
  if not top then return nil end
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local best_gun, best_ammo, best_v
  for i = 1, #guns do
    if guns[i].valid_for_read and ammo[i].valid_for_read then
      local v = arms.gun_value(e.force, guns[i].name, {entry_of(e, top)}, ammo[i].name)
      if not best_v or v > best_v then best_gun, best_ammo, best_v = guns[i].name, ammo[i].name, v end
    end
  end
  return "priority enemy " .. top.name .. " (" .. math.floor(top.get_max_health()) .. " health, from " .. (why_there or "the target") .. "): " ..
    (best_gun and (best_gun .. " with " .. best_ammo .. " does about " .. math.floor(best_v) .. " a second to it") or "no loaded gun to hurt it")
end

return M
