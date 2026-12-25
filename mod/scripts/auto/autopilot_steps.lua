-- The build order's tables: the starting base and its growth, the power/lab/science/coal-belt steps, the research order and the item names they use.

local P = {}

-- The starting base, in order. Counts are drills, except rings (whole rings of four).
local BASE = {
  {kind = "pair", ore = "iron-ore", target = 1, label = "iron drill and furnace"},
  {kind = "loop", ore = "coal", target = 2, label = "coal loop"},
  {kind = "pair", ore = "copper-ore", target = 1, label = "copper drill and furnace"},
  {kind = "chest", ore = "stone", target = 1, label = "stone drill and chest"},
}
-- Then grow toward these, adding to whichever is furthest behind (in this order on ties). The ring grows
-- from the first loop's pair (grow_ring), or replaces it, so there are four coal drills. With no room for a
-- ring of four on the coal, more coal loops instead.
local GROWTH = {
  {kind = "pair", ore = "iron-ore", target = 10, label = "iron drill and furnace"},
  {kind = "ring", ore = "coal", target = 1, label = "ring of four coal drills"},
  {kind = "pair", ore = "copper-ore", target = 2, label = "copper drill and furnace"},
  {kind = "loop", ore = "coal", target = 6, label = "coal loop", without = "ring:coal"},
}
local STEAM = {count = "steam", label = "steam power plant"}
local POWERED_LAB = {count = "lab", label = "lab on steam power"}
local SCIENCE = {count = "science", label = "red science assembler feeding the lab"}
local SCIENCE_GEARS = {count = "science_gears", label = "gear assembler feeding the red science assembler"}
-- Researched in the lab, in order (prerequisites first). The science assembler goes up once the first is done.
local RESEARCH = {"automation", "logistics", "electric-mining-drill"}
local ASSEMBLER, INSERTER = "assembling-machine-1", "inserter"
local EDRILL, BELT = "electric-mining-drill", "transport-belt"
-- After the research: coal comes to the boiler by belt, so the plant needs no refueling by hand.
local COAL_BELT = {count = "coal_belt", label = "coal belt from electric drills to the boiler"}

P.BASE = BASE
P.GROWTH = GROWTH
P.STEAM = STEAM
P.POWERED_LAB = POWERED_LAB
P.SCIENCE = SCIENCE
P.SCIENCE_GEARS = SCIENCE_GEARS
P.RESEARCH = RESEARCH
P.INSERTER = INSERTER
P.ASSEMBLER = ASSEMBLER
P.EDRILL = EDRILL
P.BELT = BELT
P.COAL_BELT = COAL_BELT
-- Every prototype the fixed opening is written with. Its code asks the game about them by name, which raises on one the game
-- hasn't got: where a mod pack lacks any, the opening isn't taken (autopilot_routes).
local ITEMS = {"iron-ore", "copper-ore", "coal", "stone", "wood", "iron-plate", "copper-plate", "iron-gear-wheel", "automation-science-pack"}
local BUILT = {"burner-mining-drill", "stone-furnace", "wooden-chest", "small-electric-pole", "lab", "offshore-pump", "boiler",
  "steam-engine", "pipe", ASSEMBLER, INSERTER, EDRILL, BELT, "underground-belt", "splitter", "long-handed-inserter", "radar"}

local lacks -- (from prototypes: once per load; false: nothing)
function P.lacking_prototype()
  if lacks == nil then
    lacks = false
    for _, name in ipairs(ITEMS) do if not prototypes.item[name] then lacks = lacks or name end end
    for _, name in ipairs(BUILT) do if not (prototypes.item[name] and prototypes.entity[name]) then lacks = lacks or name end end
    for _, name in ipairs(RESEARCH) do if not prototypes.technology[name] then lacks = lacks or name end end
    if not prototypes.fluid.water then lacks = lacks or "water" end
  end
  return lacks or nil
end

return P
