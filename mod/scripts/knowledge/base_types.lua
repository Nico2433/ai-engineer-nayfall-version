-- What a base is made of, by the game's types: a type belongs when one of its prototypes is a building a player places (by an
-- item), owns, can lose health on and isn't hidden. So a mod's loader or burner generator is in where it can be built, and a
-- hidden helper under a mod's building is not. Sorted: it becomes an event filter, the same on every machine of a game.
-- What stays out, with why:
local OUT = {
  -- Walls are heard when damaged, not when lost (events_combat has them in that filter by themselves).
  wall = true,
  -- Track runs for miles and a raid bites it in passing: each square of it would be a place with turrets.
  ["straight-rail"] = true, ["curved-rail-a"] = true, ["curved-rail-b"] = true, ["half-diagonal-rail"] = true,
  ["elevated-straight-rail"] = true, ["elevated-curved-rail-a"] = true, ["elevated-curved-rail-b"] = true,
  ["elevated-half-diagonal-rail"] = true, ["legacy-straight-rail"] = true, ["legacy-curved-rail"] = true,
  ["rail-ramp"] = true, ["rail-support"] = true, ["rail-signal"] = true, ["rail-chain-signal"] = true,
  -- Nobody mends or guards a platform: there the engineer's body is in the hub.
  ["space-platform-hub"] = true, thruster = true, ["asteroid-collector"] = true,
}

local found, types = {}, {}
for _, p in pairs(prototypes.entity) do
  if not (found[p.type] or OUT[p.type]) and p.is_building and p.is_entity_with_owner and not p.hidden
      and p.has_flag("player-creation") and p.get_max_health() > 0 and next(p.items_to_place_this or {}) then
    found[p.type] = true
    types[#types + 1] = p.type
  end
end
table.sort(types)
return types
