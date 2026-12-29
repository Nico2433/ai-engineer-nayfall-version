-- FEED: what a machine of ours takes by hand.
-- The working-out, from facts that job/feed.lua read: no game, no storage, no prototypes. A case a row in the `feed` suite.
local D = {}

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

-- True, or {no = code, ...}. `drill`: with `accepted`, what the drill burns instead.
function D.may(f)
  local accepted = drill(f)
  if accepted then return {no = "drill", accepted = accepted} end
  return true
end

return D
