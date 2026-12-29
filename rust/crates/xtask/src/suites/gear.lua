-- GEAR's working-out, a case a row: facts, and what the roles or a feed come to. No scene, no ticks. (Run by suites/gear.rs.)
-- The guns, the ammo and their numbers are the game's, and the fixture's (gear_fixture.lua); a row shapes them by the research bonuses
-- of a force of its own.
local D, G = mod("gear_decide"), mod("gear")
local threat = mod("threat")
local out, n = {}, 0
local function is(name, got, want)
  n = n + 1
  if got ~= want then out[#out + 1] = name .. ": " .. got .. ", not " .. want end
end

local SMG, PISTOL, SHOTGUN, ROCKET, FLAME, RAIL = "submachine-gun", "pistol", "shotgun", "rocket-launcher", "flamethrower", "railgun"
local YELLOW, RED, GREEN = "firearm-magazine", "piercing-rounds-magazine", "uranium-rounds-magazine"
local SHELL, AP_ROCKET, BOOM, RAIL_AMMO = "piercing-shotgun-shell", "rocket", "explosive-rocket", "railgun-ammo"

local force = game.forces["gear-rows"] or game.create_force("gear-rows")
-- `bonus`: {ammo category = {damage, speed}}, everything else none.
local function with(bonus)
  for _, c in ipairs({"bullet", "shotgun-shell", "rocket", "flamethrower", "railgun", "tesla", "fx-long"}) do
    local b = bonus and bonus[c] or {}
    force.set_ammo_damage_modifier(c, b[1] or 0)
    force.set_gun_speed_modifier(c, b[2] or 0)
  end
  return force
end

-- `f`: slots, worn {{gun, ammo, hidden}}, hold {gun, ...}, make {gun, ...} (makeable, not held), ammo {name = n}, sure {name = n} (held only,
-- `ammo` when not given), top (an entity name or {resist}), bonus.
local function facts(f)
  local set = function(list) local s = {} for _, x in ipairs(list or {}) do s[x] = true end return s end
  local hold, make, ammo, worn = set(f.hold), set(f.make), f.ammo or {}, {}
  for i, w in ipairs(f.worn or {}) do worn[i] = {gun = w[1], ammo = w[2], hidden = w[3]} if not w[3] then hold[w[1]] = true end end
  local top
  if type(f.top) == "string" then
    local p = prototypes.entity[f.top]
    top = {name = p.name, entry = threat.entry(p, 1, p.get_max_health())}
  elseif f.top then top = {name = "made-up", entry = {name = "made-up", resist = f.top.resist, health = 3000, weight = 1}} end
  local enemies
  for _, name in ipairs(f.enemies or {}) do
    local p = prototypes.entity[name]
    enemies = enemies or {}
    enemies[#enemies + 1] = threat.entry(p, 1, p.get_max_health())
  end
  return {slots = f.slots or 3, worn = worn, enemies = enemies, guns = mod("arms").hand_guns(), force = with(f.bonus), top = top,
    can_gun = function(g) return hold[g] or make[g] or false end, can = function(a) return (ammo[a] or 0) > 0 end,
    n = function(a) return ammo[a] or 0 end, sure = function(a) return (f.sure or ammo)[a] or 0 end, at_hand = function(g) return hold[g] or false end}
end

local function short(name) return name and name:gsub("%-rounds%-magazine", ""):gsub("%-magazine", "") end
local function said(f)
  local r, t = D.roles(facts(f)), {}
  for _, k in ipairs(G.ROLE_KEYS) do if r[k] then t[#t + 1] = k .. "=" .. r[k].name .. "(" .. short(r[k].ammo) .. ")" end end
  return table.concat(t, " "), r
end
local function note(f, gun)
  local _, r = said(f)
  for _, line in ipairs(r.notes) do if line:find(gun .. " left out", 1, true) then return (line:gsub("%d+", "N")) end end
  return "no note"
end

local LAUNCH = {rocket = {0, 2}, bullet = {1.8}}

-- 1. The general gun: damage and reach.
local plain = {hold = {SMG, PISTOL}, ammo = {[YELLOW] = 200}}
is("general by damage", said(plain), "general=submachine-gun(firearm)")
is("its note", note(plain, PISTOL), "pistol left out: submachine-gun covers its job (N against its N damage a second, reach N against N)")
local reach = {hold = {SMG, ROCKET}, bonus = LAUNCH, ammo = {[GREEN] = 100, [AP_ROCKET] = 100}}
is("a launcher with plain rockets is no gun for the bulk beside a submachine gun", said(reach),
  "general=submachine-gun(uranium) priority=rocket-launcher(rocket)")
-- (The long rifle, made to fire faster than the submachine gun so that it is no support gun.)
local LONG, LONG_MAG, FAST = "fx-long-rifle", "fx-long-magazine", {0, 10}
is("general by reach: half the reach needs more damage", said({hold = {SMG, LONG}, bonus = {bullet = {22}, ["fx-long"] = FAST},
  ammo = {[YELLOW] = 200, [LONG_MAG] = 100}}), "general=fx-long-rifle(fx-long) spare=submachine-gun(firearm)")
-- 2. Thirty rounds.
is("a gun under 30 rounds is passed over", said({hold = {SMG, ROCKET}, bonus = LAUNCH, ammo = {[GREEN] = 100, [AP_ROCKET] = 10}}),
  "general=submachine-gun(uranium) backup=rocket-launcher(rocket)")
is("ammo under 30 rounds is passed over", said({hold = {SMG}, ammo = {[GREEN] = 2, [RED] = 100}}), "general=submachine-gun(piercing)")
-- 3. A heavy gun: a shot three times heavier and slower.
is("a shot three times heavier and slower is no general gun", said({hold = {SMG, ROCKET}, ammo = {[YELLOW] = 200, [AP_ROCKET] = 100}}),
  "general=submachine-gun(firearm) priority=rocket-launcher(rocket)")
is("heavy and no slower: a general gun", said({hold = {SMG, ROCKET}, bonus = {rocket = {0, 10}}, ammo = {[YELLOW] = 200, [AP_ROCKET] = 100}}),
  "general=rocket-launcher(rocket) spare=submachine-gun(firearm)")
-- 4. The area gun, and its ammo by the blast.
is("the area gun and its ammo by the blast", said({hold = {SMG, ROCKET}, ammo = {[YELLOW] = 200, [AP_ROCKET] = 100, [BOOM] = 100}}),
  "general=submachine-gun(firearm) area=rocket-launcher(explosive-rocket)")
is("the area gun with 30 rounds first", said({hold = {ROCKET, FLAME}, ammo = {[BOOM] = 10, ["flamethrower-ammo"] = 100}}),
  "area=flamethrower(flamethrower-ammo)")
-- 5. The priority gun.
local big = {hold = {SMG, RAIL}, ammo = {[GREEN] = 100, [RAIL_AMMO] = 30}, top = "behemoth-biter"}
is("priority against a behemoth", said(big), "general=submachine-gun(uranium) priority=railgun(railgun-ammo)")
local proof = {resist = {physical = {decrease = 0, percent = 1}}}
is("priority against what the general can't hurt", said({hold = {SMG, ROCKET}, ammo = {[YELLOW] = 200, [AP_ROCKET] = 100}, top = proof}),
  "general=submachine-gun(firearm) priority=rocket-launcher(rocket)")
-- (Against the toughest, only with 30 rounds held: else the support gun that reaches farthest.)
local two = {[YELLOW] = 200, [AP_ROCKET] = 100, [LONG_MAG] = 100}
is("priority with 30 rounds held", said({hold = {SMG, ROCKET, LONG}, ammo = two, top = proof}),
  "general=submachine-gun(firearm) priority=rocket-launcher(rocket) backup=fx-long-rifle(fx-long)")
is("priority only with 30 rounds held", said({hold = {SMG, ROCKET, LONG}, ammo = two, sure = {[YELLOW] = 200, [AP_ROCKET] = 2, [LONG_MAG] = 100}, top = proof}),
  "general=submachine-gun(firearm) priority=fx-long-rifle(fx-long) backup=rocket-launcher(rocket)")
-- 6. A backup only where a slot is open.
is("up close, clearly stronger", said({hold = {SMG, LONG}, bonus = {bullet = {26}, ["fx-long"] = FAST}, ammo = {[YELLOW] = 200, [LONG_MAG] = 100}}),
  "general=fx-long-rifle(fx-long) backup=submachine-gun(firearm)")
local one = {slots = 1, hold = {SMG, ROCKET}, bonus = LAUNCH, ammo = {[GREEN] = 100, [AP_ROCKET] = 10}}
is("no backup where no slot is open", said(one), "general=submachine-gun(uranium)")
is("its note says the slots", note(one, ROCKET), "rocket-launcher left out: the gun slots are taken")
-- 7. The spare slot.
-- (Bullets made strong, so that the shotgun is no backup up close: what takes it then is the spare slot.)
local STRONG = {bullet = {4}}
is("the spare slot takes another kind of gun", said({hold = {SMG, PISTOL, SHOTGUN}, bonus = STRONG, ammo = {[YELLOW] = 200, [SHELL] = 100}}),
  "general=submachine-gun(firearm) spare=shotgun(piercing-shotgun-shell)")
is("not one of the same kind", said({hold = {SMG, PISTOL}, ammo = {[YELLOW] = 200}}), "general=submachine-gun(firearm)")
is("never one to be made", said({hold = {SMG}, make = {SHOTGUN}, bonus = STRONG, ammo = {[YELLOW] = 200, [SHELL] = 100}}), "general=submachine-gun(firearm)")
is("nor one with few rounds", said({hold = {SMG, SHOTGUN}, bonus = STRONG, ammo = {[YELLOW] = 200, [SHELL] = 2}}), "general=submachine-gun(firearm)")
-- 8. What is loaded. (The game's hand ammo of one kind is all more than 15% apart: the 15% itself is compare.lua's.)
is("loaded gives way to a clearly better one", said({worn = {{SMG, YELLOW}}, ammo = {[YELLOW] = 100, [RED] = 100}}), "general=submachine-gun(piercing)")
is("loaded and none of the better: it stays", said({worn = {{SMG, YELLOW}}, ammo = {[YELLOW] = 100}}), "general=submachine-gun(firearm)")
local CS, TESLA, NUKE, PLAIN_SHELL, TESLA_AMMO, FUEL = "combat-shotgun", "teslagun", "atomic-bomb", "shotgun-shell", "tesla-ammo", "flamethrower-ammo"
local function row(name, f, want) is(name, said(f), want) end
-- 10. Rounds are items times the magazine; pellets count half for the bulk and never make a backup when they are few.
row("ten items are enough rounds", {hold = {CS, ROCKET}, ammo = {[AP_ROCKET] = 10, [PLAIN_SHELL] = 10}},
  "general=combat-shotgun(shotgun-shell) backup=rocket-launcher(rocket)")
row("few of both: pellets count half, and few are no backup", {hold = {CS, ROCKET}, ammo = {[AP_ROCKET] = 29, [PLAIN_SHELL] = 2}},
  "general=rocket-launcher(rocket)")
-- 11. What is loaded, when it is the atomic bomb: kept while there is some, dropped when there is none.
row("a loaded bomb gives way", {worn = {{ROCKET, NUKE}}, ammo = {[NUKE] = 30, [AP_ROCKET] = 2}}, "general=rocket-launcher(rocket)")
row("a loaded bomb with none left gives way", {worn = {{ROCKET, NUKE}}, ammo = {[AP_ROCKET] = 3}}, "general=rocket-launcher(rocket)")
-- 12. Between two area guns.
row("the area gun with enough rounds over the harder one", {hold = {ROCKET, TESLA}, ammo = {[BOOM] = 29, [TESLA_AMMO] = 29}},
  "area=teslagun(tesla-ammo)")
row("then the stronger one", {hold = {FLAME}, make = {ROCKET}, ammo = {[BOOM] = 100, [FUEL] = 1, [NUKE] = 3}},
  "area=flamethrower(flamethrower-ammo)")
is("chain lightning has a width", tostring(D.area_radius(TESLA_AMMO)), "2.5")
-- 13. The priority gun, more.
row("not heavy unless ten times says so", {hold = {SHOTGUN, SMG}, ammo = {[SHELL] = 29, [GREEN] = 2}},
  "general=submachine-gun(uranium) backup=shotgun(piercing-shotgun-shell)")
row("the area gun is not the priority one too", {hold = {PISTOL, ROCKET}, ammo = {[RED] = 30, [BOOM] = 10, [AP_ROCKET] = 200}, top = "behemoth-biter"},
  "general=pistol(piercing) area=rocket-launcher(explosive-rocket)")
row("the priority gun is fed plain ammo", {hold = {FLAME, PISTOL, ROCKET}, ammo = {[BOOM] = 100, [FUEL] = 2, [RED] = 5}, top = "big-biter"},
  "general=pistol(piercing) area=flamethrower(flamethrower-ammo)")
row("a little better is not enough", {hold = {SHOTGUN, SMG}, ammo = {[PLAIN_SHELL] = 200, [GREEN] = 3},
  bonus = {bullet = {0.5, 1}, ["shotgun-shell"] = {9, 0}}, top = "big-biter"}, "general=submachine-gun(uranium) backup=shotgun(shotgun-shell)")
row("clearly better is", {hold = {CS, PISTOL}, ammo = {[SHELL] = 100, [GREEN] = 200}, top = "behemoth-biter"},
  "general=pistol(uranium) priority=combat-shotgun(piercing-shotgun-shell)")
-- No enemy known: the gun that out-reaches and out-hits.
local strong = {bullet = {4}}
row("longer and harder is the priority gun", {hold = {SMG, ROCKET}, bonus = strong, ammo = {[GREEN] = 200, [AP_ROCKET] = 100}},
  "general=submachine-gun(uranium) priority=rocket-launcher(rocket)")
row("the longer of two", {hold = {SMG, ROCKET, RAIL}, bonus = strong, ammo = {[GREEN] = 200, [AP_ROCKET] = 100, [RAIL_AMMO] = 100}},
  "general=submachine-gun(uranium) priority=railgun(railgun-ammo) spare=rocket-launcher(rocket)")
row("not one that only out-reaches", {worn = {{SHOTGUN, SHELL}}, make = {PISTOL}, hold = {ROCKET}, bonus = {bullet = {2.28, 3}},
  ammo = {[RED] = 10, [AP_ROCKET] = 3, [PLAIN_SHELL] = 100}},
  "general=pistol(piercing) backup=rocket-launcher(rocket) spare=shotgun(shotgun-shell)")
row("of pellets one is the shot: a launcher is support beside a combat shotgun", {hold = {CS, ROCKET}, bonus = {rocket = {2.28, 3}, ["shotgun-shell"] = {1, 10}},
  ammo = {[SHELL] = 29, [AP_ROCKET] = 200}}, "general=combat-shotgun(piercing-shotgun-shell) priority=rocket-launcher(rocket)")
row("the heavy gun when nothing else out-reaches", {hold = {PISTOL}, make = {CS}, ammo = {[PLAIN_SHELL] = 10, [GREEN] = 2}},
  "general=pistol(uranium) priority=combat-shotgun(shotgun-shell)")
is("long is the priority gun", ({said({hold = {PISTOL, RAIL}, ammo = {[GREEN] = 29, [RAIL_AMMO] = 100}})})[2].long.name, RAIL)
-- 14. Backup and spare, more.
local shells = {["shotgun-shell"] = {2.28, 10}}
row("a much weaker gun is no backup at range", {hold = {SHOTGUN, SMG}, bonus = shells, ammo = {[SHELL] = 10, [GREEN] = 5}},
  "general=shotgun(piercing-shotgun-shell) spare=submachine-gun(uranium)")
row("the spare is the better of two", {hold = {PISTOL, SHOTGUN, SMG}, bonus = shells, ammo = {[SHELL] = 10, [GREEN] = 5}},
  "general=shotgun(piercing-shotgun-shell) spare=submachine-gun(uranium)")
row("up close means shorter", {hold = {PISTOL, SHOTGUN}, ammo = {[PLAIN_SHELL] = 200, [GREEN] = 10}, top = "big-biter"},
  "general=pistol(uranium) spare=shotgun(shotgun-shell)")
row("the longer backup", {hold = {RAIL, ROCKET, SHOTGUN}, ammo = {[RAIL_AMMO] = 29, [AP_ROCKET] = 29, [PLAIN_SHELL] = 5}},
  "general=shotgun(shotgun-shell) backup=railgun(railgun-ammo)")
row("no spare in a full loadout", {slots = 1, hold = {CS, PISTOL}, bonus = {["shotgun-shell"] = {2.28, 3}}, ammo = {[RED] = 30, [PLAIN_SHELL] = 200}},
  "general=combat-shotgun(shotgun-shell)")
is("a gun in a hidden slot is not weighed", note({worn = {{PISTOL, YELLOW, true}}, hold = {SMG}, ammo = {[YELLOW] = 200}}, PISTOL), "no note")
-- 15. What the game's own guns can't show.
local CARBINE, M106, MAG_BLAST = "fx-carbine", "fx-106-magazine", "fx-blast-magazine"
local FXL, FXBOMB, FXHEAVY = "fx-launcher", "fx-bomb", "fx-heavy-rocket"
row("the area score: the wider over the harder", {hold = {ROCKET}, ammo = {["fx-narrow-rocket"] = 100, ["fx-wide-rocket"] = 100}},
  "area=rocket-launcher(fx-wide-rocket)")
row("a twentieth farther is no backup", {hold = {SMG, CARBINE}, ammo = {[YELLOW] = 200}}, "general=submachine-gun(firearm)")
local near = {[YELLOW] = 100, [M106] = 100}
row("with nothing loaded the better of two near ones", {hold = {SMG}, ammo = near}, "general=submachine-gun(fx-106)")
row("what is loaded stays unless another does 15% more", {worn = {{SMG, YELLOW}}, ammo = near}, "general=submachine-gun(firearm)")
row("a gun in two slots: the last one's ammo is the loaded one", {worn = {{SMG, M106}, {SMG, YELLOW}}, ammo = near},
  "general=submachine-gun(firearm)")
row("a gun with plain and blast ammo is a plain gun", {hold = {SMG}, ammo = {[YELLOW] = 100, [MAG_BLAST] = 100}},
  "general=submachine-gun(firearm) area=submachine-gun(fx-blast)")
row("a pistol with blast bullets at hand is still a plain gun", {hold = {PISTOL}, ammo = {[YELLOW] = 100, [MAG_BLAST] = 100}},
  "general=pistol(firearm) area=pistol(fx-blast)")
row("with nothing but blast ammo it is the area gun", {hold = {SMG}, ammo = {[MAG_BLAST] = 100}}, "area=submachine-gun(fx-blast)")
row("a launcher alone with both rockets is the gun for the bulk and the area gun", {hold = {ROCKET},
  ammo = {[AP_ROCKET] = 100, [BOOM] = 100}}, "general=rocket-launcher(rocket) area=rocket-launcher(explosive-rocket)")
row("a launcher's loaded bomb gives way", {worn = {{FXL, FXBOMB}}, ammo = {[FXBOMB] = 30, [FXHEAVY] = 30}}, "area=fx-launcher(fx-heavy-rocket)")
row("a rocket of 13 tiles is no bomb", {hold = {FXL}, ammo = {[FXBOMB] = 30, ["fx-13-rocket"] = 30}}, "area=fx-launcher(fx-13-rocket)")
row("a launcher with nothing but a bomb is given nothing", {hold = {FXL}, ammo = {[FXBOMB] = 30}}, "")

row("a launcher and a railgun beside a submachine gun", {hold = {SMG, ROCKET, RAIL}, ammo = {[YELLOW] = 200, [AP_ROCKET] = 100, [BOOM] = 100,
  [RAIL_AMMO] = 100}, top = "behemoth-biter"}, "general=submachine-gun(firearm) area=rocket-launcher(explosive-rocket) priority=railgun(railgun-ammo)")

-- (The area gun is chosen first, as before: so a submachine gun with blast rounds beside a plain pistol is the area gun. Named for the
-- step that weighs the gun for the bulk against the enemies.)
row("an SMG with blast rounds beside a plain pistol is the area gun", {hold = {SMG, PISTOL}, ammo = {[YELLOW] = 100, [MAG_BLAST] = 100}},
  "general=pistol(firearm) area=submachine-gun(fx-blast)")
row("the only plain gun is the gun for the bulk, though it could be the area gun", {hold = {ROCKET, FLAME},
  ammo = {[AP_ROCKET] = 100, [BOOM] = 100, ["flamethrower-ammo"] = 100}}, "general=rocket-launcher(rocket) area=flamethrower(flamethrower-ammo)")

-- 16. The roles over what a character holds are kept, and asked anew when what they hang on is other.
local body = game.surfaces[1].create_entity{name = "character", position = {0, 0}, force = with()}
local function names(r)
  local t = {}
  for _, k in ipairs(G.ROLE_KEYS) do if r[k] then t[#t + 1] = k .. "=" .. r[k].name .. "(" .. short(r[k].ammo) .. ")" end end
  return table.concat(t, " ")
end
body.insert{name = SMG}
body.insert{name = YELLOW, count = 100}
is("the roles it holds", names(G.held(body)), "general=submachine-gun(firearm)")
is("kept while nothing changes", tostring(G.held(body) == G.held(body)), "true")
body.insert{name = RED, count = 100}
is("asked anew with other ammo held", names(G.held(body)), "general=submachine-gun(piercing)")
local before = G.held(body)
force.set_ammo_damage_modifier("bullet", 1)
is("asked anew after research", tostring(G.held(body) == before), "false")
body.destroy()

-- The area gun's loaded kind with enough rounds behind it stays, though the pack's few would score higher (the hand's own load).
do
  local b = game.surfaces[1].create_entity{name = "character", position = {0, 0}, force = with()}
  b.insert{name = "fx-wide-rocket", count = 5}
  local got = G.load(b, ROCKET, {holder = b.get_main_inventory(), hand = true, e = b, at = b.position, enemies = {},
    cats = mod("arms").categories(mod("gun_proto").attack(prototypes.item[ROCKET])), loaded = "fx-narrow-rocket", slot_count = 40})
  is("enough of the loaded area kind beats a few of a better one", tostring(got), "fx-narrow-rocket")
  b.destroy()
end

-- Rounds that fly past what is near give way to weaker ones that hit it, with enough of those: in the plan and in the hand.
local PAST = "fx-past-magazine"
row("rounds that hit what is near come before stronger ones that fly past", {hold = {SMG}, ammo = {[PAST] = 100, [YELLOW] = 100}},
  "general=submachine-gun(firearm)")
row("a handful of the near ones is not enough", {hold = {SMG}, ammo = {[PAST] = 100, [YELLOW] = 2}}, "general=submachine-gun(fx-past)")
row("a rifle whose every round flies past is not the gun for the bulk beside a shotgun", {hold = {SMG, SHOTGUN},
  ammo = {[PAST] = 100, ["shotgun-shell"] = 100}}, "general=shotgun(shotgun-shell) backup=submachine-gun(fx-past)")
row("with nothing else held it keeps those rounds and the role", {hold = {SMG}, ammo = {[PAST] = 100}}, "general=submachine-gun(fx-past)")
for _, x in ipairs({{"the hand loads the near ones", 20, nil, YELLOW}, {"the hand changes to the near ones", 20, PAST, YELLOW},
    {"the hand keeps the others over a handful", 2, PAST, PAST}, {"the hand loads the others over a handful", 2, nil, PAST}}) do
  local b = game.surfaces[1].create_entity{name = "character", position = {0, 0}, force = with()}
  b.insert{name = YELLOW, count = x[2]}
  b.insert{name = PAST, count = 10}
  local function load() return tostring(G.load(b, SMG, {holder = b.get_main_inventory(), hand = true, e = b, at = b.position, enemies = {},
    cats = mod("arms").categories(mod("gun_proto").attack(prototypes.item[SMG])), loaded = x[3], slot_count = x[3] and 10 or 0})) end
  local first = load()
  is(x[1], first .. " " .. load(), x[4] .. " " .. x[4])
  b.destroy()
end

-- 17. A support gun - out-reaches a faster gun beside it and hits harder a shot - is chosen before the gun for the bulk.
row("beside rounds that fly past and a shotgun, the long rifle is no gun for the bulk", {hold = {SMG, LONG, SHOTGUN},
  ammo = {[PAST] = 100, [LONG_MAG] = 100, ["shotgun-shell"] = 100}}, "general=shotgun(shotgun-shell) priority=fx-long-rifle(fx-long) backup=submachine-gun(fx-past)")
row("a launcher and a railgun beside a submachine gun are both support", {hold = {SMG, ROCKET, RAIL}, bonus = LAUNCH,
  ammo = {[GREEN] = 100, [AP_ROCKET] = 100, [RAIL_AMMO] = 100}}, "general=submachine-gun(uranium) priority=railgun(railgun-ammo) backup=rocket-launcher(rocket)")
row("the long rifle alone is the gun for the bulk", {hold = {LONG}, ammo = {[LONG_MAG] = 100}}, "general=fx-long-rifle(fx-long)")
row("one that out-reaches and fires faster is the gun for the bulk", {hold = {PISTOL, LONG}, bonus = {["fx-long"] = {0, 4}},
  ammo = {[YELLOW] = 200, [LONG_MAG] = 100}}, "general=fx-long-rifle(fx-long) spare=pistol(firearm)")
row("the shotgun stays second beside a submachine gun", {hold = {SMG, SHOTGUN}, ammo = {[YELLOW] = 200, ["shotgun-shell"] = 100}},
  "general=submachine-gun(firearm) backup=shotgun(shotgun-shell)")
-- (The shotgun and the long rifle fire equally fast.)
row("a gun beside it that fires no slower counts too", {hold = {SMG, LONG, SHOTGUN}, ammo = {[YELLOW] = 2, [LONG_MAG] = 100, ["shotgun-shell"] = 100}},
  "general=shotgun(shotgun-shell) priority=fx-long-rifle(fx-long) backup=submachine-gun(firearm)")
row("but only with its rounds", {hold = {LONG, SHOTGUN}, ammo = {["shotgun-shell"] = 2, [LONG_MAG] = 100}},
  "general=fx-long-rifle(fx-long)")
for _, foe in ipairs({false, "small-biter", "big-biter", "behemoth-biter"}) do
  row("equally fast, the first gun doesn't change with those in mind: " .. (foe or "nobody"), {hold = {SHOTGUN, LONG},
    ammo = {["shotgun-shell"] = 100, [LONG_MAG] = 100}, top = foe or nil, enemies = foe and {foe} or nil},
    "general=shotgun(shotgun-shell) priority=fx-long-rifle(fx-long)")
end
-- 18. Against those it will meet: a shot is worth no more than what it hits has left; of pellets, each one by itself.
-- (A launcher researched to 4.4 shots a second beside a shotgun at 4.2: the faster of the two, so no support gun; and a shell's shot is
-- under three rockets, so the shotgun is not heavy.)
local meets = {hold = {SHOTGUN, ROCKET}, bonus = {rocket = {0, 3.4}, ["shotgun-shell"] = {4, 1.8}}, ammo = {[PLAIN_SHELL] = 200, [AP_ROCKET] = 100}}
is("nobody known: the launcher's shot counts whole", said(meets), "general=rocket-launcher(rocket) backup=shotgun(shotgun-shell)")
meets.enemies = {"medium-biter"}
row("against medium biters a rocket is mostly wasted", meets, "general=shotgun(shotgun-shell) backup=rocket-launcher(rocket)")
row("pellets are capped each, not the shot", {hold = {SHOTGUN, SMG}, bonus = {["shotgun-shell"] = {0, 9}}, ammo = {[PLAIN_SHELL] = 200, [GREEN] = 200},
  enemies = {"small-biter"}}, "general=shotgun(shotgun-shell) spare=submachine-gun(uranium)")

-- 19. The gun in the first slot stays unless another covers 15% more.
local TENTH, FIFTH = "fx-smg-110", "fx-smg-120"
local function holds(first, other) return {worn = {{first, YELLOW}}, hold = {other}, ammo = {[YELLOW] = 200}} end
row("with nothing in the first slot the better of two", {hold = {SMG, TENTH}, ammo = {[YELLOW] = 200}}, "general=fx-smg-110(firearm)")
row("a tenth less in the first slot stays", holds(SMG, TENTH), "general=submachine-gun(firearm)")
row("and the better one there stays too", holds(TENTH, SMG), "general=fx-smg-110(firearm)")
row("a fifth less gives way", holds(SMG, FIFTH), "general=fx-smg-120(firearm)")

-- 21. The support gun is the priority gun where it can hurt the toughest in mind; only else does the toughest-enemy rule name one. (A
-- shotgun's whole shot at one small biter is mostly wasted: the rule used to name the submachine gun.)
local three = {hold = {SMG, SHOTGUN, LONG}, ammo = {[PAST] = 100, [PLAIN_SHELL] = 200, [LONG_MAG] = 100}, top = "small-biter", enemies = {"small-biter"}}
row("against small biters the long rifle is the priority gun", three, "general=shotgun(shotgun-shell) priority=fx-long-rifle(fx-long) backup=submachine-gun(fx-past)")
row("and beside a submachine gun that hits what is near", {hold = {SMG, SHOTGUN, LONG}, ammo = {[GREEN] = 200, [PLAIN_SHELL] = 200, [LONG_MAG] = 100},
  top = "small-biter", enemies = {"small-biter"}}, "general=submachine-gun(uranium) priority=fx-long-rifle(fx-long) spare=shotgun(shotgun-shell)")

-- 9. Every gun weighed, the best first.
do
  local _, r = said(plain)
  local t = {}
  for _, c in ipairs(r.considered) do t[#t + 1] = c.gun .. ":" .. c.kept end
  is("considered, the best first", table.concat(t, " "), "submachine-gun:general pistol:left out")
end

-- The feeds: {{ammo, count}} as "ammo count, ...".
local function list(t) local o = {} for _, k in ipairs(t) do o[#o + 1] = short(k.ammo) .. " " .. k.count end return table.concat(o, ", ") end
local function count(has) return function(name) return has[name] or 0 end end
local function gun(name, ammo, area, has, least) return list(G.feed_gun(nil, {name = name, ammo = ammo, area = area}, count(has), least)) end
is("3 of the best and 400 of the next give 3 and 197", gun(SMG, GREEN, false, {[GREEN] = 3, [RED] = 400}), "uranium 3, piercing 197")
is("the area gun is made up with area ammo alone", gun(ROCKET, BOOM, true, {[BOOM] = 3, [AP_ROCKET] = 100}), "explosive-rocket 3")
is("a stack of 10 gives 30 rounds", gun(RAIL, RAIL_AMMO, false, {[RAIL_AMMO] = 100}), "railgun-ammo 30")
is("more for a job", gun(SMG, YELLOW, false, {[YELLOW] = 900}, 350), "firearm 350")
local turret = prototypes.item["gun-turret"].place_result
is("turrets: the next best makes up the rest", list(G.feed_turrets({force = game.forces.player, position = {x = 0, y = 0}}, turret, GREEN, 120,
  count({[GREEN] = 1, [RED] = 400}))), "uranium 1, piercing 119")

-- 20. The trigger: of two guns that kill it alike, the one that reaches farther, whichever slot it is in.
do
  local s = game.surfaces[1]
  local e = s.create_entity{name = "character", position = {0, 0}, force = with()}
  local function takes(first, second)
    for i, g in ipairs({first, second}) do
      e.get_inventory(defines.inventory.character_guns)[i].set_stack({name = g})
      e.get_inventory(defines.inventory.character_ammo)[i].set_stack({name = GREEN, count = 100})
    end
    local pick = mod("defense").kit.engage({entity = e})
    return pick and pick.gun or "none"
  end
  local biter = s.create_entity{name = "small-biter", position = {6, 0}, force = "enemy"}
  is("the trigger takes the one that reaches farther", takes(SMG, "fx-smg-far"), "fx-smg-far")
  is("from either slot", takes("fx-smg-far", SMG), "fx-smg-far")
  biter.destroy()
  e.destroy()
end

with()
rcon.print(#out == 0 and ("ok " .. n .. " rows") or table.concat(out, "\n"))
