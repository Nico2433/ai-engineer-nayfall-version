-- FEED: what a machine of ours takes by hand.
-- The working-out, from facts that job/feed.lua read: no game, no storage, no prototypes. A case a row in the `feed` suite.
local D = {}

-- Fuel put without a count into these burners fills their slot to this much, not everything held (a tower took all the peat, and
-- nothing was left for upkeep).
local FUEL_DEFAULT = 10
local SMALL_BURNERS = {["agricultural-tower"] = true, ["mining-drill"] = true, inserter = true}

-- What a drill burns instead when the item is a fuel the mod keeps out of it, else nil. A coal drill fueled with anything else can't
-- take the coal its partner mines (the loop jams), and wood is for poles: drills burn coal or the world's own fuel (Lignumis: peat).
-- Only a drill that fuel doesn't burn in (a modded burner) takes another: what reach.fuel_for finds for it, or any its burner takes
-- but wood.
-- Facts: type, item (its name), fuel (it has a fuel value), world (the world's fuel), other (the drill's burner doesn't burn that),
-- and with `other` own (what reach.fuel_for finds for the drill) and burns (its burner takes the item).
local function drill(f)
  if f.type ~= "mining-drill" or f.item == "coal" or not f.fuel or f.item == f.world then return nil end
  if f.other and (f.item == f.own or f.item ~= "wood" and f.burns) then return nil end
  return f.own or f.world
end

-- True, or {no = code, ...}. The codes go by what the machine is, so one machine gets one of them at most:
--   role   everything (no item) into a farm's own fuel chest. Facts: fuel_chest.
--   drill  with `accepted`, what the drill burns instead (above).
--   takes  a furnace that nothing is made of it in, nor burns it. Facts: module (a module and a slot for one), burns, made.
--   slot   an inserter whose fuel slot can't take it: with `held` and `n`, what is in it. Facts: slot (it takes one), held, n.
--   full   a chest with no slot for it: with `used` and `slots`. Facts: slots, used, room (it takes one).
function D.may(f)
  if f.item == nil then
    if f.fuel_chest then return {no = "role"} end
    return true
  end
  local accepted = drill(f)
  if accepted then return {no = "drill", accepted = accepted} end
  if f.type == "furnace" and not (f.module or f.burns or f.made) then return {no = "takes"} end
  if f.slot == false then return {no = "slot", held = f.held, n = f.n} end
  if f.slots and (f.slots - f.used <= 0 or not f.room) then return {no = "full", used = f.used, slots = f.slots} end
  return true
end

-- How many of the item a machine takes when no count is given, or nil: all that is held. Facts: type, slot (its fuel slot takes
-- one), held (how many of it are in there).
function D.wants(f)
  if not (SMALL_BURNERS[f.type] and f.slot) then return nil end
  return math.max(FUEL_DEFAULT - f.held, 0)
end

return D
