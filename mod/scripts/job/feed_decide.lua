-- FEED: what a machine of ours takes by hand.
-- The working-out, from facts that job/feed.lua read: no game, no storage, no prototypes. A case a row in the `feed` suite.
local D = {}

-- Fuel put without a count into these burners fills their slot to this much, not everything held (a tower took all the peat, and
-- nothing was left for upkeep).
local FUEL_DEFAULT = 10
local SMALL_BURNERS = {["agricultural-tower"] = true, ["mining-drill"] = true, inserter = true}

-- When a burner is low and how full it is filled, by its type. Boilers burn coal far faster than drills and furnaces (one at full
-- load takes about 27 a minute), so they're topped up sooner and fuller, or the power goes out between trips.
local BOILER = {low = 15, refuel = 30, fill = 50}
local BURNER = {low = 3, refuel = 10, fill = 20}
D.OTHER_FILL = 6 -- (a fuel of another kind: topped up to this)
D.RESERVE = 5 -- (held of a fuel only a hand machine makes, kept for it)

-- `low`: a trip is due; under `refuel` it is topped up to `fill` on the way. `top`: a trip that sets an order of the owner's aside
-- tops up whatever is under three quarters full, not only what is nearly low: one machine left just above that line was another
-- trip a little later.
function D.levels(type)
  local l = type == "boiler" and BOILER or BURNER
  return {low = l.low, refuel = l.refuel, fill = l.fill, top = math.floor(l.fill * 3 / 4)}
end

-- Which fuel a burner is to get, before the by-product and its slot. Facts: brought (what came from elsewhere for it),
-- world_burns (the world's fuel burns in it), world, world_left (how many of that may be given) and the questions asked only
-- when the answer needs them: carried() the best of the rest held, takes(name) its slot, own() what only it burns here,
-- count(name), held() the best held of that.
function D.fuel(f)
  if f.brought then return f.brought end
  if f.world_burns then
    -- (None of it left to give, but another fuel held: that before more is gathered: goals.work_fuel.)
    local other = f.world_left <= 0 and f.carried()
    if not other then return f.world end
    -- (A slot still holding another fuel burns out first: more isn't gathered with something to burn in the pack.)
    if not f.takes(other) then return nil end
    return other
  end
  local own = f.own()
  if own and f.count(own) > 0 then return own end
  return f.held() or own
end

-- The first fuel of a machine lit for one batch: what `runs` crafts of `seconds` each at `watts` take of a fuel worth `value`, at least
-- one, at most a burner's fill.
function D.batch(runs, seconds, watts, value)
  return math.max(1, math.min(BURNER.fill, math.ceil(runs * seconds * watts / value)))
end

-- The first fuel of a machine lit for one batch: what `runs` crafts of `seconds` each at `watts` take of a fuel worth `value`, at least
-- one, at most a burner's fill.
function D.batch(runs, seconds, watts, value)
  return math.max(1, math.min(BURNER.fill, math.ceil(runs * seconds * watts / value)))
end

-- How many go in, and the level it is filled to. Facts: item, world (it is the world's fuel), fill, fuel (in the slot), have (how
-- many may be given), kept (only a hand machine of ours makes it, and this is no hand machine).
function D.amount(f)
  local fill = not f.world and f.item ~= "coal" and math.min(f.fill, D.OTHER_FILL) or f.fill
  local available = f.have
  -- (RESERVE of it stays for the hand machine, which makes more; another burner is given the rest, and one empty burner one even
  -- from the reserve.)
  if f.kept then available = math.max(f.have - D.RESERVE, f.fuel < 1 and math.min(f.have, 1) or 0) end
  return math.max(0, math.min(fill - f.fuel, available)), fill
end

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
--   takes  a furnace that nothing is made of it in, nor burns it. Facts: module (a module and a slot for one), burns, made. Not
--          asked of a fuel (`as_fuel`): the slot answers that, and what is made of it is never looked up for a round.
--   slot   an inserter, or any burner asked as_fuel, whose fuel slot can't take it: with `held` and `n`, what is in it. Facts:
--          slot (it takes one), held, n.
--   full   a chest with no slot for it: with `used` and `slots`. Facts: slots, used, room (it takes one).
function D.may(f)
  if f.item == nil then
    if f.fuel_chest then return {no = "role"} end
    return true
  end
  -- (As a fuel the slot answers first: what a drill refuses is asked without it.)
  if f.as_fuel and f.slot == false then return {no = "slot", held = f.held, n = f.n} end
  local accepted = drill(f)
  if accepted then return {no = "drill", accepted = accepted} end
  if f.type == "furnace" and not (f.as_fuel or f.module or f.burns or f.made) then return {no = "takes"} end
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
