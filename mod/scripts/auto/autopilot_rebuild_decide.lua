-- What becomes of one lost part of keep-busy's works or of a goal, from facts alone: no game, no storage, no require. auto/autopilot_rebuild gathers them.
-- f: {standing = something of its name stands there, dry = function: a drill's spot with nothing left under it, robots = the base's robots have it,
-- left = given up on for a while, danger = function: "roams" (goes again) | "stays" (a nest, a worm) | nil, ground = function: "stays" | "moves" | nil,
-- other = function: a pole's other spot}. What costs is a function, asked only when it comes to it. `ground` left out: not asked (the rounds' question).
local D = {}
-- The answers in the order they are asked. hand: it goes up now. owed: the hand will put it back, now or soon (what the turrets' rounds wait for).
D.ANSWERS = { -- (auto/autopilot_rebuild acts on the name; P.owed reads `owed`)
  bind = {}, -- it stands: taken for the part
  drop = {}, -- nothing left under the drill
  robots = {},
  left = {},
  deadly = {}, -- a nest or a worm: as long as that stands
  soon = {owed = true}, -- what roams there goes again
  taken = {}, -- something else has its spot for good: dropped, said
  aside = {hand = true, owed = true}, -- a pole, beside it
  clear = {hand = true, owed = true}, -- once what is there has been moved
  hand = {hand = true, owed = true},
}
function D.decide(f)
  if f.standing then return "bind" end
  if f.dry and f.dry() then return "drop" end
  if f.robots then return "robots" end
  if f.left then return "left" end
  local danger = f.danger and f.danger()
  if danger then return danger == "roams" and "soon" or "deadly" end
  local ground = f.ground and f.ground()
  if ground == "stays" then return f.other() and "aside" or "taken" end
  return ground == "moves" and "clear" or "hand"
end
return D
