-- Which gun and which ammo go into which slot now. The choice is combat/gear's, the moving is crew/worn's; whoever calls says which
-- enemies it is for and how many a slot takes.
local handcraft = require("scripts.core.handcraft")
local gunproto = require("scripts.core.gun_proto")
local arms = require("scripts.knowledge.arms")
local crafts = require("scripts.crew.crafts")
local worn = require("scripts.crew.worn")
local shot = require("scripts.crew.shot")
local gear = require("scripts.combat.gear")

local M = {}
-- (What a fight holds and a bomb left in a slot are crew/worn's to read and take out: `crew` asks them too. The names stay here.)
local held_ammo = worn.held
M.held, M.unload_bombs = worn.held, worn.unload_bombs

local function holding(e) return function(n) return e.get_item_count(n) end end

-- Slot 1 for the plan's general gun over what it holds; with no plain ammo for any gun, its area gun. Returns the gun meant for it
-- (nil: none held or in hand), the plan over what it holds - the one an arming goes by, made before a gun is moved - and a note when
-- there is no gun for the bulk. A slot a fight holds keeps its gun.
function M.first(rec, e, enemies)
  local main = e.get_main_inventory()
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local current = guns[1].valid_for_read and guns[1].name or nil
  local slot_of = {}
  for i = #guns, 1, -1 do if guns[i].valid_for_read and not held_ammo(rec, i) then slot_of[guns[i].name] = i end end
  local function holds(info) return info and (slot_of[info.name] or main.get_item_count(info.name) > 0) and info.name or nil end
  local plan = gear.roles(e, holding(e), enemies)
  local held_gun, note = holds(plan.general or plan.area), nil
  if held_gun and not plan.general then note = "no gun for the bulk: " .. held_gun .. " has only ammo with a blast" end
  if not held_gun then
    -- (Nothing it holds has ammo: the gun it can make some for, else the one in hand or in the pack.)
    local could = gear.roles(e, nil, enemies)
    held_gun = holds(could.general or could.area) or current
    for _, g in ipairs(arms.hand_guns()) do
      if not held_gun and main.get_item_count(g) > 0 then held_gun = g end
    end
  end
  if held_gun and held_gun ~= current and not held_ammo(rec, 1) then
    local from = slot_of[held_gun]
    local stack = not from and main.find_item_stack(held_gun)
    if from then
      -- (The general slot is loaded again after. No other slot is touched.)
      worn.change(main, guns, ammo, 1, from)
    elseif stack then
      -- (What is loaded comes out first: the game leaves a gun slot's gun where the new one doesn't fire what is in it.)
      arms.unload(ammo[1], main)
      worn.exchange(main, guns[1], stack)
    end
  end
  return held_gun, plan, note
end

local function is(slot, name, quality) return slot.valid_for_read and slot.name == name and (not quality or slot.quality.name == quality) end
local function load(e, i, name, count, quality)
  worn.load(e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo)[i], name, count, quality)
end

-- A fight's word for its gun: `ammo` in slot `i` until `job` ends. Loads it (the one way a fight loads a gun) and says whether it is in.
function M.hold(rec, job, i, ammo, count, quality)
  job.holds = {slot = i, ammo = ammo, quality = quality}
  load(rec.entity, i, ammo, count or 20, quality)
  return is(rec.entity.get_inventory(defines.inventory.character_ammo)[i], ammo, quality)
end
-- What slot `i`, with `gun` in it, is to be loaded with, of the pack, by the plan `plan` gives: what is in it and may not stay comes
-- out first (a bomb, area ammo with something of ours in its blast; a fight's own stays: its blast guard holds the fire). Returns the
-- name (nil: nothing to load) and the area ammo kept off.
function M.choose(e, i, gun, plan, enemies)
  local main, slot = e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo)[i]
  local kept_off = arms.unload_unsafe(e, slot, main, e.position)
  local name, off = gear.load(e, gun, {holder = main, cats = arms.categories(gunproto.attack(prototypes.item[gun])), hand = true,
    plan = plan, enemies = enemies, e = e, at = e.position, loaded = slot.valid_for_read and slot.name or nil,
    slot_count = slot.valid_for_read and slot.count or 0})
  return name, off or kept_off
end
M.load = load

-- Ammo into every gun slot from the pack, the best by what it does to the enemies of the place armed for (arms.pick, so two writers
-- of a slot never trade a gun's ammo back and forth; `foes` reads them only when two ammos are weighed), up to `count` a slot and
-- never past what is held. Nothing is crafted or swapped: this is what a fight tops up between shots (defense_upkeep), and the last
-- step of M.others. `plan`: gives the plan of the arming this is a part of (else one over what it holds now).
function M.fill_ammo(rec, e, count, foes, plan)
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local main = e.get_main_inventory()
  local roles
  plan = plan or function() roles = roles or gear.roles(e, holding(e), foes) return roles end
  M.unload_bombs(rec)
  for i = 1, #guns do
    if guns[i].valid_for_read then
      -- (What a fight holds counts while there is some of it, in the slot or the pack.)
      local held = held_ammo(rec, i)
      if held and (is(ammo[i], held.ammo, held.quality)
          or main.find_item_stack(held.quality and {name = held.ammo, quality = held.quality} or held.ammo)) then
        load(e, i, held.ammo, count, held.quality)
      else
        local name = M.choose(e, i, guns[i].name, plan, foes)
        if name then load(e, i, name, count) end
      end
    end
  end
end

-- The guns a plan wants, each once, of those whose ammo is in hand (held, or, for one still to be made, makeable now: a gun whose
-- ammo stayed in a chest is left).
local function wanted_of(e, r)
  local want = {}
  for _, key in ipairs(gear.ROLE_KEYS) do
    local info = r[key]
    if info and (e.get_item_count(info.ammo) > 0 or handcraft.count(e, info.ammo) > 0) then
      local new = true
      for _, w in ipairs(want) do new = new and w.name ~= info.name end
      if new then want[#want + 1] = info end
    end
  end
  return want
end

-- The guns it wears, and so the only ones it orders: of the plan over what it holds or could make. Also returns that plan. Whoever
-- puts a gun on or orders one asks here: by two rules a gun was made, worn by nobody, put away and made again.
function M.wanted(e, foes)
  local r = gear.roles(e, nil, foes)
  return wanted_of(e, r), r
end

-- Whether there are rounds for gun `g`, held or makeable. Without them M.wanted never names it, so it need not be asked.
function M.fed(e, g)
  local cats = arms.categories(gunproto.attack(prototypes.item[g]))
  for _, a in ipairs(arms.ammo_list()) do
    if cats[a.category] and (e.get_item_count(a.name) > 0 or handcraft.count(e, a.name) > 0) then return true end
  end
  return false
end

-- Whether the pack holds a gun that no slot has and that there are rounds for: only then does wearing ask M.wanted (which is dear).
function M.unworn(e)
  local main, guns = e.get_main_inventory(), e.get_inventory(defines.inventory.character_guns)
  for _, g in ipairs(arms.hand_guns()) do
    if main.get_item_count(g) > 0 and guns.get_item_count(g) == 0 and M.fed(e, g) then return true end
  end
  return false
end

-- As what each gun was loaded: the word a status says, kept by the arming that had the plan (combat/kit_roles reads it).
local function note_roles(e, plan)
  local out = {}
  for _, s in ipairs(shot.slots(e)) do
    local function is(key) return plan[key] ~= nil and plan[key].name == s.gun end
    out[s.slot] = {gun = s.gun, role = is("area") and "area" or is("general") and "general" or is("priority") and "priority"
      or plan.general and s.range > plan.general.range and "long-reach backup" or "close-range backup"}
  end
  storage.worn_roles = storage.worn_roles or {}
  storage.worn_roles[e.unit_number] = out
end

-- Guns from the pack into the slots, then ammo into every slot, by `plan` (over what it holds). A slot a fight holds is left alone.
-- `wanted`: gives M.wanted's list as the arming found it before it ordered anything; nil when the pack had no gun to put on then
-- (not asked again here: what was ordered since may leave nothing to make its rounds of).
function M.others(rec, e, count, foes, plan, wanted)
  local main = e.get_main_inventory()
  local guns, ammo = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local want = wanted and wanted() or {}
  -- A gun no role wants (the pistol, once a better one fills its role) goes back to the pack, its ammo with it, when something wanted is held
  -- (the arm job puts them in the kit chest).
  -- (A gun of the same kind in a second slot is not a second role: only the first slot of a wanted gun is kept when another wanted gun waits
  -- in the pack, and a hidden one - a vehicle's gun item - is never kept in a character's slot.)
  local first_slot = {}
  for i = 1, #guns do
    if guns[i].valid_for_read and not first_slot[guns[i].name] then first_slot[guns[i].name] = i end
  end
  local function kept(i)
    for _, x in ipairs(want) do if x.name == guns[i].name and first_slot[x.name] == i then return true end end
    return false
  end
  for i = 1, #guns do
    if guns[i].valid_for_read and not held_ammo(rec, i) then
      local waiting = false
      for _, x in ipairs(want) do
        local held = main.get_item_count(x.name) > 0
        local placed = false
        for j = 1, #guns do if guns[j].valid_for_read and guns[j].name == x.name then placed = true end end
        waiting = waiting or (held and not placed)
      end
      if not kept(i) and (waiting or guns[i].prototype.hidden) then worn.take_off(main, guns, ammo, i) end
    end
  end
  for _, w in ipairs(want) do
    local equipped = false
    for i = 1, #guns do if guns[i].valid_for_read and guns[i].name == w.name then equipped = true end end
    local stack = not equipped and main.find_item_stack(w.name)
    if stack then
      -- A free slot, else the slot of a gun that isn't wanted.
      local slot
      for i = 1, #guns do if not guns[i].valid_for_read and not held_ammo(rec, i) then slot = i break end end
      if not slot then
        for i = 1, #guns do if not held_ammo(rec, i) and not kept(i) then slot = i break end end
      end
      if slot then
        arms.unload(ammo[slot], main) -- (rounds left there by a gun that is gone keep it out)
        worn.exchange(main, guns[slot], stack)
      end
    end
  end
  M.fill_ammo(rec, e, count, foes, function() return plan end)
  note_roles(e, plan)
end

-- A gun the plan over what it holds or could make wants and that it lacks: `make(gun)` orders one and says whether it did. Returns
-- the gun ordered and, when none was, that plan.
-- `ordered`: beside the main gun an order has just paid for. Only a gun whose rounds are held (an arming makes those of slot 1 alone:
-- any other stayed empty), and nothing out of what a player's waiting craft needs. The rest is the kit's, once nothing waits.
function M.make_gun(rec, e, foes, make, ordered)
  local main = e.get_main_inventory()
  local want, r = M.wanted(e, foes)
  local function may(w)
    if not ordered then return not crafts.busy(rec) end
    return not crafts.pending(rec, w.name) and e.get_item_count(w.ammo) > 0 and not crafts.ordered_away(rec, w.name, 1)
  end
  for _, w in ipairs(want) do
    if e.get_inventory(defines.inventory.character_guns).get_item_count(w.name) == 0 and not main.find_item_stack(w.name)
        and may(w) and make(w.name) then
      return w.name
    end
  end
  -- (Second: the roles it went by, for a caller that reports on them - not after a craft, which changes what the pack can make.)
  return nil, r
end

return M
