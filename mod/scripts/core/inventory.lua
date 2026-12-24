-- Inventory contents and item moves that keep each item's state (split from util.lua).
local M = {}
local gunproto = require("scripts.core.gun_proto")

-- Magazines of its own gun that no turret gets, whatever loads turrets and in what order.
M.GUN_PART = 5

-- Loads up to `amount` of `name` from character `e` into a turret's `into`; returns how many moved. The gun's part is put aside
-- first: a slot holding that ammo, or an empty one whose gun fires it, is filled up to GUN_PART from the pack and never taken below.
function M.feed_turret(e, into, name, amount)
  local main = e.get_main_inventory()
  local guns, slots = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)
  local mine
  for i = 1, #slots do
    if slots[i].valid_for_read and slots[i].name == name then mine = slots[i] break end
  end
  if not mine then
    local category = prototypes.item[name].ammo_category.name
    for i = 1, #slots do
      local ap = not slots[i].valid_for_read and guns[i].valid_for_read and gunproto.attack(guns[i].prototype)
      for _, c in ipairs(ap and ap.ammo_categories or {}) do
        if c == category then mine = slots[i] end
      end
      if mine then break end
    end
  end
  if mine then
    local short = M.GUN_PART - (mine.valid_for_read and mine.count or 0)
    local stack = short > 0 and main.find_item_stack(name)
    if stack then mine.transfer_stack(stack, math.min(stack.count, short)) end
  end
  local kept = mine and mine.valid_for_read and math.min(mine.count, M.GUN_PART) or 0
  amount = math.min(amount, e.get_item_count(name) - kept)
  if amount <= 0 then return 0 end
  local moved = M.move_items(main, into, name, nil, amount)
  if moved < amount then moved = moved + M.move_items(slots, into, name, nil, amount - moved) end
  return moved
end

-- Inventory contents as a sorted list; nil when empty (an empty Lua table serializes as {}).
function M.contents(inventory)
  if not (inventory and inventory.valid) then return nil end
  local list = inventory.get_contents()
  if #list == 0 then return nil end
  table.sort(list, function(a, b) return a.name < b.name end)
  for _, item in ipairs(list) do if item.quality == "normal" then item.quality = nil end end
  return list
end

-- Whether an inventory is one the game throws out of (a silo's or vehicle's trash slots): it accepts what the full slot refuses.
local function throws_out(inv)
  local name = inv.name or ""
  return name:find("_trash$") ~= nil or name:find("_dump$") ~= nil
end

-- Moving items without losing what they are: never removed by name and
-- count and made again (that loses spoilage, durability, tags), and what doesn't fit stays where it was.
--
-- The inventory of `dst` an item goes into: `dst` itself when it's an inventory; a character's main one; for
-- other entities as LuaEntity.insert would choose: the fuel slot for fuel it burns, else the first inventory
-- that takes it but a crafting machine's output and trash slots.
local function target_inventory(dst, stack)
  if dst.object_name == "LuaInventory" then return dst end
  -- (A player with no character - remote view, the map editor - is itself the receiver: LuaPlayer has no `type`.)
  if dst.object_name == "LuaPlayer" then return dst.get_main_inventory() end
  if dst.type == "character" then return dst.get_main_inventory() end
  local fuel = dst.get_fuel_inventory and dst.get_fuel_inventory()
  if fuel and fuel.can_insert(stack) then return fuel end
  -- (A crafting machine's results never take anything put in; a chest's "output" is the chest itself.)
  local crafter = dst.type == "furnace" or dst.type == "assembling-machine" or dst.type == "rocket-silo"
  local out = crafter and dst.get_output_inventory()
  for i = 1, dst.get_max_inventory_index() do
    local inv = dst.get_inventory(i)
    if inv and not (out and inv.index == out.index) and not (fuel and inv.index == fuel.index) and not throws_out(inv) and inv.can_insert(stack) then
      return inv
    end
  end
end

-- (A put into a machine or a chest makes the last walk of them for reach's `ctx.held` old: production/outside.holdings.)
local function put_into(inv, n)
  local owner = n > 0 and inv.entity_owner
  if owner and owner.type ~= "character" then storage.put_at = game.tick end
  return n
end

-- Moves up to `amount` (nil: all) of the items in `stack` (a LuaItemStack: in an inventory, on the ground,
-- on a belt) into `dst` (a LuaInventory, or an entity or character: target_inventory picks the slot), with
-- the game's own transfers (transfer_from_stack, transfer_stack with an amount), so each item's state goes
-- with it and nothing is copied; the rest stays in `stack`. Returns how many moved.
function M.move_stack(stack, dst, amount)
  if not (stack and stack.valid and stack.valid_for_read) then return 0 end
  local n = stack.count
  local want = amount and math.min(amount, n) or n
  if want <= 0 then return 0 end
  local inv = target_inventory(dst, stack)
  if not inv then return 0 end
  local function left() return stack.valid and stack.valid_for_read and stack.count or 0 end
  if want >= n then
    inv.transfer_from_stack(stack)
    return put_into(inv, n - left())
  end
  -- (Part of it: into stacks of the same item first, then empty slots, each by transfer_stack's amount.)
  local name = stack.name
  for pass = 1, 2 do
    for i = 1, #inv do
      local moved = n - left()
      if moved >= want or left() == 0 then return put_into(inv, moved) end
      local slot = inv[i]
      local fits = pass == 1 and slot.valid_for_read and slot.name == name or (pass == 2 and not slot.valid_for_read)
      if fits then slot.transfer_stack(stack, want - moved) end
    end
  end
  return put_into(inv, n - left())
end

-- Moves up to `amount` (nil: all) of `name` at `quality` (default normal) from the inventory `src` into
-- `dst` (as move_stack), stack by stack; returns how many moved.
function M.move_items(src, dst, name, quality, amount)
  local moved, id = 0, {name = name, quality = quality or "normal"}
  for _ = 1, #src do
    if amount and moved >= amount then break end
    local stack = src.find_item_stack(id)
    if not stack then break end
    local n = M.move_stack(stack, dst, amount and (amount - moved) or nil)
    if n <= 0 then break end
    moved = moved + n
  end
  return moved
end

-- Moves up to `amount` of `name` at `quality` (default normal) off the transport line `line` into `dst` (as
-- move_stack), the items' own stacks; returns how many moved. (Taking one off makes the line's other stacks
-- read before invalid: the line is read again after each.)
function M.move_off_line(line, dst, name, quality, amount)
  quality = quality or "normal"
  local moved = 0
  for _ = 1, 64 do
    if moved >= amount then break end
    local found
    for _, it in ipairs(line.get_detailed_contents()) do
      local st = it.stack
      if st.valid_for_read and st.name == name and st.quality.name == quality then found = st break end
    end
    if not found then break end
    local n = M.move_stack(found, dst, amount - moved)
    if n <= 0 then break end
    moved = moved + n
  end
  return moved
end

-- An entity's inventories in the order things are taken from it: a machine's output first, then the rest by
-- index (as LuaEntity.remove_item reached them all); a character's main inventory, then ammo and trash.
function M.inventories(entity)
  local out, seen = {}, {}
  local function add(inv)
    if inv and not seen[inv.index] then
      seen[inv.index] = true
      out[#out + 1] = inv
    end
  end
  if entity.object_name == "LuaPlayer" then add(entity.get_main_inventory()); return out end
  if entity.type == "character" then
    for _, i in ipairs({defines.inventory.character_main, defines.inventory.character_ammo, defines.inventory.character_trash}) do
      add(entity.get_inventory(i))
    end
    return out
  end
  if entity.type == "furnace" or entity.type == "assembling-machine" then add(entity.get_output_inventory()) end
  for i = 1, entity.get_max_inventory_index() do add(entity.get_inventory(i)) end
  return out
end

-- Moves up to `amount` (nil: all) of `name` at `quality` out of `entity` (its inventories in M.inventories'
-- order) into `dst`; returns how many moved.
function M.move_from(entity, dst, name, quality, amount)
  local moved = 0
  for _, inv in ipairs(M.inventories(entity)) do
    if amount and moved >= amount then break end
    moved = moved + M.move_items(inv, dst, name, quality, amount and (amount - moved) or nil)
  end
  return moved
end

return M
