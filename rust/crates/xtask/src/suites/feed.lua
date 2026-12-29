-- FEED's working out, a case a row: facts and the answer in one line. No scene, no ticks. (Run by suites/feed.rs.)
local D = mod("feed_decide")
local out, n = {}, 0

local function said(f)
  local a = D.may(f)
  if a == true then return "yes" end
  return a.no .. (a.accepted and (" " .. a.accepted) or "") .. (a.held and (" " .. a.n .. " " .. a.held) or "")
    .. (a.slots and (" " .. a.used .. "/" .. a.slots) or "")
end
local function is(name, got, want)
  n = n + 1
  if got ~= want then out[#out + 1] = name .. ": " .. got .. ", not " .. want end
end

-- 1. The drill's rule. A burner drill that the world's fuel burns in, and a modded one that burns other things (`own` of them).
local function drill(item, more)
  local f = {type = "mining-drill", item = item, fuel = true, world = "coal"}
  for k, v in pairs(more or {}) do f[k] = v end
  return said(f)
end
local modded = {world = "peat", other = true, own = "cube", burns = true}
is("a drill and wood", drill("wood"), "drill coal")
is("a drill and coal", drill("coal"), "yes")
is("coal where the world's fuel is another", drill("coal", {world = "peat"}), "yes")
is("a drill and the world's fuel", drill("peat", {world = "peat"}), "yes")
is("a drill and another fuel", drill("solid-fuel"), "drill coal")
is("a drill and what is no fuel", drill("iron-plate", {fuel = false}), "yes")
is("a modded burner drill and its own fuel", drill("cube", {world = "peat", other = true, own = "cube", burns = false}), "yes")
is("and another its burner takes", drill("pellet", modded), "yes")
is("and wood in that one", drill("wood", modded), "drill cube")
is("and wood when it is that drill's own fuel", drill("wood", {world = "peat", other = true, own = "wood", burns = true}), "yes")
is("and one its burner doesn't take", drill("pellet", {world = "peat", other = true, burns = false}), "drill peat")
is("a furnace and wood", said({type = "furnace", item = "wood", fuel = true, burns = true}), "yes")

-- 2. The other codes.
is("a furnace and what nothing is made of there", said({type = "furnace", item = "iron-gear-wheel"}), "takes")
is("and what something is", said({type = "furnace", item = "iron-ore", made = true}), "yes")
is("a furnace and a fuel it burns", said({type = "furnace", item = "coal", fuel = true, burns = true}), "yes")
is("a furnace and a module it has a slot for", said({type = "furnace", item = "speed-module", module = true}), "yes")
is("an inserter whose slot holds another fuel", said({type = "inserter", item = "wood", fuel = true, slot = false, held = "coal", n = 4}), "slot 4 coal")
is("an inserter and what is no fuel of its", said({type = "inserter", item = "iron-plate", slot = false}), "slot")
is("an inserter whose slot takes it", said({type = "inserter", item = "coal", fuel = true, slot = true}), "yes")
is("a chest with no slot left", said({type = "container", item = "coal", used = 16, slots = 16, room = false}), "full 16/16")
is("a chest with slots none of which takes it", said({type = "container", item = "coal", used = 3, slots = 16, room = false}), "full 3/16")
is("a chest with room", said({type = "container", item = "coal", used = 3, slots = 16, room = true}), "yes")
is("everything into a farm's fuel chest", said({type = "container", fuel_chest = true}), "role")
is("everything into another chest", said({type = "container", fuel_chest = false}), "yes")

-- 3. No count given.
local function wants(type, slot, held) return tostring(D.wants({type = type, slot = slot, held = held})) end
is("a drill with no count", wants("mining-drill", true, 3), "7")
is("a drill that holds ten", wants("mining-drill", true, 10), "0")
is("a drill that holds more", wants("mining-drill", true, 25), "0")
is("a burner inserter", wants("inserter", true, 0), "10")
is("a tower", wants("agricultural-tower", true, 0), "10")
is("a drill whose slot takes none of it", wants("mining-drill", false, 0), "nil")
is("an assembler with no count: what is held", wants("assembling-machine", true, 0), "nil")

rcon.print(#out == 0 and ("ok " .. n .. " rows") or table.concat(out, "; "))
