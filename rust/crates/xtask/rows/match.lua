-- Rows of combat/match.lua's `meets`: facts in, answer out, with no game. Run by the test `match_meets_rows` (src/rows_tests.rs)
-- in Lua 5.2 from the repository's root. The game's part (threat, gun_proto, the body and the units) is stood in for: a unit
-- says its own health, bite and resistances, a magazine its damage.
local AMMO = {mags = {damage = 5}, rockets = {damage = 100, blast = 5}}
package.loaded["scripts.core.gun_proto"] = {attack = function(p) return p.attack end}
package.loaded["scripts.knowledge.threat"] = {
  bite = function(p) return {unread = p.unread} end,
  resistances = function(p) return p.resist or 0 end,
  shield_of = function(e) return e.shield end,
  healing = function() return 0 end,
  ammo = function(name) return AMMO[name] end,
  pellets = function() return false end,
  landed = function() return 1 end,
  per_shot = function(info, resist) return math.max((info.damage or 0) - (type(resist) == "number" and resist or 0), 0) end,
  over_time = function() return 0 end,
  unit_dps = function(p) return p.dps end,
  death = function() return {radius = 0} end,
  blast = function(name) return AMMO[name].blast or 0 end,
  shot_stats = function(_, ap) return {rate = 10, mult = 1, dead = ap.dead} end,
  rounds_for = function(_, shots) return shots end,
}
package.loaded["scripts.knowledge.arms"] = {range_with = function() return 18 end}
defines = {inventory = {character_armor = 1, character_guns = 2, character_ammo = 3}}
prototypes = {item = {mags = {magazine_size = 10}, rockets = {magazine_size = 1}}}
package.path = "mod/?.lua;" .. package.path
local match = require("scripts.combat.match")
local words = require("scripts.words.init")

local function body(facts)
  local e = {health = facts.health or 250, shield = facts.shield or 0, vehicle = facts.vehicle, position = {x = 0, y = 0},
    character_running_speed = 0.15, prototype = {running_speed = 0.15}}
  local ammo = facts.ammo or "mags"
  local gun = facts.gun ~= false and {valid_for_read = true, name = "gun", prototype = {attack = {dead = facts.dead}}} or {}
  local slot = facts.gun ~= false and {valid_for_read = true, name = ammo} or {}
  local inventories = {{{}}, {gun}, {slot}}
  e.get_inventory = function(i) return inventories[i] end
  e.get_item_count = function() return facts.magazines or 100 end
  return {entity = e}
end
-- `n` biters `step` tiles apart in a row.
local function biters(n, step, proto)
  local kind = {name = "biter", type = "unit", speed = 0.15, attack = {range = 1}, dps = 10, get_max_health = function() return 75 end}
  for k, v in pairs(proto or {}) do kind[k] = v end
  local out = {}
  for i = 1, n do out[i] = {name = kind.name, prototype = kind, health = 75, position = {x = i * step, y = 0}} end
  return out
end

local failed = 0
-- `a` and `b` together.
local function with(a, b)
  for _, u in ipairs(b) do a[#a + 1] = u end
  return a
end
local function row(name, facts, units, how, meets, said, crowd)
  local got, why, too_much = match.meets(body(facts), units, how)
  why = why and words.say(why)
  local ok = got == meets and (not said or (why or ""):find(said, 1, true) ~= nil) and (not crowd or #too_much == crowd)
  if not ok then
    failed = failed + 1
    print(name .. ": " .. tostring(got) .. " " .. tostring(why) .. " " .. tostring(too_much and #too_much))
  end
end

row("nothing to meet", {}, {}, "together", true)
row("one biter", {}, biters(1, 1), "together", true)
row("thirty at once", {}, biters(30, 0.3), "together", false, "damage against", 30)
row("thirty far apart, asked together", {}, biters(30, 25), "together", false, "damage against", 30)
row("thirty far apart, met crowd by crowd", {}, biters(30, 25), "apart", true)
row("thirty in one crowd", {}, biters(30, 1), "apart", false, "damage against", 30)
-- A crowd `x` tiles off.
local function far(x, units)
  for _, u in ipairs(units) do u.position.x = u.position.x + x end
  return units
end
row("the crowd that is too much", {}, with(biters(1, 1), far(100, biters(30, 0.3))), "apart", false, "damage against", 30)
-- 35 tiles round the first one, not from one to the next.
row("two bunches 34 apart", {}, with(biters(3, 0), far(34, biters(3, 0))), "apart", false, "damage against", 6)
row("two bunches 36 apart", {}, with(biters(3, 0), far(36, biters(3, 0))), "apart", true)
-- One at a time, whole shots: none is bitten by what is dead before it arrives; run-in only up to the gun's reach.
row("one from far", {}, biters(1, 300), "together", true)
-- What bites is shot before what spits, whoever gets there first: the spitters live until the biters are dead.
local function mixed()
  return with(biters(3, 17), biters(3, 0, {name = "spitter", attack = {range = 13}, dps = 40}))
end
row("biters before spitters", {health = 1500}, mixed(), "together", false, "damage against", 6)
row("what stands", {}, biters(1, 30, {name = "worm", type = "turret", attack = {range = 24, type = "stream"}, dps = 40}), "together", true)
row("rounds it resists", {}, biters(1, 1, {resist = 5}), "together", false, "biter resists mags")
row("no gun", {gun = false}, biters(1, 1), "together", false, "no loaded gun")
row("only an area gun", {ammo = "rockets"}, biters(1, 1), "together", false, "no loaded gun")
row("too few rounds", {magazines = 1}, biters(1, 1), "together", false, "not the rounds for them")
row("a gun that shoots past them", {dead = 5}, biters(1, 1), "together", false, "flies past")
row("a bite that can't be read", {}, biters(1, 1, {unread = "why"}), "together", false, "can't be read")
row("in a vehicle", {vehicle = {}}, biters(30, 0.3), "together", true)
row("five, on a shield", {shield = 1000}, biters(5, 0.3), "together", true)
row("five, without it", {}, biters(5, 0.3), "together", false, "damage against", 5)

if failed > 0 then os.exit(1) end
