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

is("as fuel, a slot holding another", said({type = "boiler", item = "wood", fuel = true, as_fuel = true, slot = false, held = "coal", n = 4}), "slot 4 coal")
is("as fuel, the slot answers before the drill's rule", said({type = "mining-drill", item = "wood", fuel = true, as_fuel = true, world = "coal", slot = false}), "slot")
is("as fuel, no furnace is asked what is made of it", said({type = "furnace", item = "wood", fuel = true, as_fuel = true, slot = true}), "yes")

-- (A first fuel for one batch: ten plates in a stone furnace on coal, fifty on wood, and a poor fuel.)
is("ten plates on coal", tostring(D.batch(10, 3.2, 90000, 4000000)), "1")
is("fifty on wood", tostring(D.batch(50, 3.2, 90000, 2000000)), "8")
is("and on a poor fuel", tostring(D.batch(50, 3.2, 90000, 250000)), "20")

-- (A farm's empty tower, a fuel only a hand machine makes: it is lit however few are left, and the reserve stays.)
local got = {}
for have = 0, 8 do got[#got + 1] = D.amount({item = "cube", world = true, fill = 5, fuel = 0, have = have, kept = true}) end
is("a kept fuel into an empty tower, 0 to 8 left", table.concat(got, " "), "0 1 1 1 1 1 1 2 3")

-- 3. No count given.
local function wants(type, slot, held) return tostring(D.wants({type = type, slot = slot, held = held})) end
is("a drill with no count", wants("mining-drill", true, 3), "7")
is("a drill that holds ten", wants("mining-drill", true, 10), "0")
is("a drill that holds more", wants("mining-drill", true, 25), "0")
is("a burner inserter", wants("inserter", true, 0), "10")
is("a tower", wants("agricultural-tower", true, 0), "10")
is("a drill whose slot takes none of it", wants("mining-drill", false, 0), "nil")
is("an assembler with no count: what is held", wants("assembling-machine", true, 0), "nil")

-- 4. The hand, over a furnace and an inserter put down here, the items out of a chest that stands for the pack.
local F, s, force = mod("feed"), game.surfaces[1], game.forces.player
local made = {}
local function place(name, x)
  local m = assert(s.create_entity{name = name, position = {x, 40.5}, force = force}, name)
  made[#made + 1] = m
  return m
end
local pack, furnace, arm = place("wooden-chest", 40.5), place("stone-furnace", 44), place("burner-inserter", 48.5)
local rec = {entity = pack}
local function put(machine, item, count)
  local a = F.put(rec, machine, item, count)
  return a.inserted and ("in " .. a.inserted) or (a.no .. (a.holds and (" " .. a.holds) or ""))
end
is("put with none held", put(furnace, "coal", 5), "none")
pack.insert{name = "coal", count = 3}
is("put of 5 with 3 held", put(furnace, "coal", 5), "in 3")
furnace.get_fuel_inventory().insert{name = "coal", count = 100}
pack.insert{name = "coal", count = 3}
is("put into a full fuel slot", put(furnace, "coal", 1), "full 50")
pack.insert{name = "iron-gear-wheel", count = 3}
is("put of what it takes none of", put(furnace, "iron-gear-wheel", 1), "takes")
is("an inserter's goes to its fuel slot", put(arm, "coal", 2), "in 2")
is("and is there", tostring(arm.get_fuel_inventory().get_item_count("coal")), "2")
-- 5. An insert that sets the recipe: the modules the new one doesn't allow come out into the pack (the game deletes what is left in
-- the script's hand).
force.recipes["inserter"].enabled = true
local maker = place("assembling-machine-3", 53.5)
maker.get_module_inventory().insert{name = "productivity-module", count = 2}
local function modules() return pack.get_item_count("productivity-module") .. " in the pack, " .. maker.get_item_count("productivity-module") .. " in it" end
is("the modules are in", modules(), "0 in the pack, 2 in it")
mod("kind_insert").kind_insert.start({entity = pack, owner = 0}, {x = maker.position.x, y = maker.position.y, item = "iron-gear-wheel", count = 1, recipe = "inserter"})
is("the recipe is set", maker.get_recipe() and maker.get_recipe().name or "none", "inserter")
is("and its productivity modules are handed back", modules(), "2 in the pack, 0 in it")
for _, m in ipairs(made) do m.destroy() end

rcon.print(#out == 0 and ("ok " .. n .. " rows") or table.concat(out, "; "))
