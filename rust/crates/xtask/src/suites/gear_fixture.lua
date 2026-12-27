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
local launcher = copy("gun", "rocket-launcher", "fx-launcher")
launcher.attack_parameters.ammo_category, launcher.attack_parameters.ammo_categories, launcher.attack_parameters.range = "fx-bomb", nil, 90
-- A twentieth farther than the submachine gun, and half as fast.
local carbine = copy("gun", "submachine-gun", "fx-carbine")
carbine.attack_parameters.range = carbine.attack_parameters.range * 1.05
carbine.attack_parameters.cooldown = carbine.attack_parameters.cooldown * 2
data:extend{category, launcher, carbine,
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
