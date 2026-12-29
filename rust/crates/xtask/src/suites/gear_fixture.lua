-- Prototypes the game doesn't have, for the rows of suite gear: ammo and guns that part two of the arming rules turns on.
local function copy(kind, name, new)
  local p = table.deepcopy(data.raw[kind][name])
  p.name = new
  return p
end
local function damage(amount, kind) return {type = "damage", damage = {amount = amount, type = kind}} end
local function ammo(of, name, category, effects)
  local p = copy("ammo", of, name)
  p.ammo_category = category
  p.ammo_type = {action = {type = "direct", action_delivery = {type = "instant", target_effects = effects}}}
  return p
end
local function blast(radius, amount)
  return {type = "nested-result", action = {type = "area", radius = radius,
    action_delivery = {type = "instant", target_effects = {damage(amount, "explosion")}}}}
end
local category = copy("ammo-category", "rocket", "fx-bomb")
-- A round that flies past what is near (a hit only where a tick's step ends), and hurts twice as much as a firearm magazine's.
local past = copy("projectile", "shotgun-pellet", "fx-past-projectile")
past.collision_box, past.acceleration, past.hit_at_collision_position = {{-0.5, -1}, {0.5, 1}}, -0.018, nil
past.action = {type = "direct", action_delivery = {type = "instant", target_effects = {damage(10, "physical")}}}
local slow = copy("ammo", "firearm-magazine", "fx-past-magazine")
slow.ammo_type = {target_type = "direction", action = {type = "direct",
  action_delivery = {type = "projectile", projectile = past.name, starting_speed = 1, max_range = 40}}}
local launcher = copy("gun", "rocket-launcher", "fx-launcher")
launcher.attack_parameters.ammo_category, launcher.attack_parameters.ammo_categories, launcher.attack_parameters.range = "fx-bomb", nil, 90
-- A twentieth farther than the submachine gun, and half as fast.
local carbine = copy("gun", "submachine-gun", "fx-carbine")
carbine.attack_parameters.range = carbine.attack_parameters.range * 1.05
carbine.attack_parameters.cooldown = carbine.attack_parameters.cooldown * 2
-- A long rifle with rounds of its own: it out-reaches the submachine gun twice over, its shot is several times one of theirs and a third
-- of the shells', and it fires slowly.
local long_category = copy("ammo-category", "rocket", "fx-long")
local long_rifle = copy("gun", "submachine-gun", "fx-long-rifle")
long_rifle.attack_parameters.ammo_category, long_rifle.attack_parameters.ammo_categories = "fx-long", nil
long_rifle.attack_parameters.range, long_rifle.attack_parameters.cooldown = 40, 40
data:extend{long_category, long_rifle, ammo("firearm-magazine", "fx-long-magazine", "fx-long", {damage(60, "physical")}),
}
-- Submachine guns a tenth and a fifth faster: the same in all else.
local tenth, fifth = copy("gun", "submachine-gun", "fx-smg-110"), copy("gun", "submachine-gun", "fx-smg-120")
tenth.attack_parameters.cooldown = tenth.attack_parameters.cooldown / 1.1
fifth.attack_parameters.cooldown = fifth.attack_parameters.cooldown / 1.2
data:extend{tenth, fifth}
-- A submachine gun that reaches farther: the same in all else.
local far = copy("gun", "submachine-gun", "fx-smg-far")
far.attack_parameters.range = far.attack_parameters.range * 1.4
data:extend{far}
data:extend{category, launcher, carbine, past, slow,
  ammo("firearm-magazine", "fx-106-magazine", "bullet", {damage(5.3, "physical")}),
  ammo("firearm-magazine", "fx-blast-magazine", "bullet", {blast(3, 5)}),
  -- The narrow one hits harder, the wide one reaches more of a group.
  ammo("rocket", "fx-narrow-rocket", "rocket", {blast(2, 100)}),
  ammo("rocket", "fx-wide-rocket", "rocket", {blast(3, 60)}),
  ammo("rocket", "fx-bomb", "fx-bomb", {blast(20, 500)}),
  ammo("rocket", "fx-heavy-rocket", "fx-bomb", {blast(5, 200)}),
  -- Wide, and no bomb yet (the line is at 15 tiles).
  ammo("rocket", "fx-13-rocket", "fx-bomb", {blast(13, 300)}),
}
