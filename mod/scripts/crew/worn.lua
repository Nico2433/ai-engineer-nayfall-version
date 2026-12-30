-- What the body wears: the one hand on its gun, ammo and armor slots. It moves what it is told and decides nothing.
-- (In `crew` because gear_swap and engineer_care use it, and `crew` may not require `combat`.)
local util = require("scripts.core.util")
local job_chain = require("scripts.core.job_chain")
local arms = require("scripts.knowledge.arms")
local threat = require("scripts.knowledge.threat")

local M = {}

-- An armor or a gun changes between the pack and its slot: `from` goes into `to`, and what `to` held to where `from` was. (Off a
-- stack of several one goes, a slot taking one, and what was there to an empty stack of `main`.)
function M.exchange(main, to, from)
  if from.count == 1 then return to.swap_stack(from) end
  if to.valid_for_read then
    local free = main.find_empty_stack()
    if not (free and M.exchange(main, free, to)) then return false end
  end
  return to.transfer_stack(from, 1)
end

-- The ammo slot `slot` brought to hold `name` (of `quality`, when given), up to `count` rounds of it. What else is in it goes back
-- to the pack, or, with no room there, changes places with the new stack.
function M.load(main, slot, name, count, quality)
  local function is() return slot.valid_for_read and slot.name == name and (not quality or slot.quality.name == quality) end
  if slot.valid_for_read and not is() then util.move_stack(slot, main) end
  local held = is() and slot.count or 0
  local stack = held < count and main.find_item_stack(quality and {name = name, quality = quality} or name)
  if not stack then return end
  if slot.valid_for_read and not is() then slot.swap_stack(stack)
  else slot.transfer_stack(stack, math.min(stack.count, count - held)) end
end

-- The guns of slots `i` and `j` change places, their ammo to the pack first.
function M.change(main, guns, ammo, i, j)
  util.move_stack(ammo[i], main)
  util.move_stack(ammo[j], main)
  guns[i].swap_stack(guns[j])
end

-- The gun of slot `i` back to the pack, its ammo with it: first, for the game lets no other gun in over rounds it doesn't fire. With no
-- room for them the gun stays too.
function M.take_off(main, guns, ammo, i)
  util.move_stack(ammo[i], main)
  if not ammo[i].valid_for_read then util.move_stack(guns[i], main) end
end

-- What a running fight holds until it ends, one gun slot and its ammo, said on its job (one set aside under an evade still holds it).
function M.held(rec, i)
  local j = job_chain.find(rec, function(job) return job.holds and job.holds.slot == i end)
  return j and j.holds
end

-- A bomb in a gun slot comes out into the pack, unless a running fight holds it there (M.hold): a clear's atomic plan loads its own
-- and fires it. (The game loads one by itself when it is put into a character, and a plan called off left it in.)
function M.unload_bombs(rec)
  local e = rec.entity
  local ammo = e.get_inventory(defines.inventory.character_ammo)
  for i = 1, #ammo do
    if ammo[i].valid_for_read and threat.bomb(ammo[i].name) then
      local held = M.held(rec, i)
      if not (held and held.ammo == ammo[i].name) then arms.unload(ammo[i], e.get_main_inventory()) end
    end
  end
end

return M
