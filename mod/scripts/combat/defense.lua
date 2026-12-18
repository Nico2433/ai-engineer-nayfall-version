-- Defense (the `defense` tool): arming the engineer, fortifying a spot with turrets and walls, keeping owned turrets loaded,
-- artillery modes and manual fire, and telling the app when the base is attacked.
--
-- What is automated and what isn't (said the same way in every result): turrets and walls are placed by the engineer's hands
-- (a job), ammo is carried into turrets by it (from its inventory, its own chests, or magazines it crafts) while it is idle;
-- nothing feeds a turret by belt or inserter, so a turret the engineer can't reach or has no ammo for runs dry.
require("scripts.core.util")
require("scripts.core.copy")
require("scripts.core.where")
require("scripts.core.enemies")
require("scripts.crew.engineer")
require("scripts.ui.gui")
require("scripts.job.jobs")
require("scripts.job.triggers")
require("scripts.auto.autopilot")
require("scripts.combat.threat")
require("scripts.crew.marks")
local M = require("scripts.combat.defense_shared")
local defense_ammo = require("scripts.combat.defense_ammo")
local defense_equipment = require("scripts.combat.defense_equipment")
local defense_arm = require("scripts.combat.defense_arm")
local defense_attack = require("scripts.combat.defense_attack")
local defense_reaction = require("scripts.combat.defense_reaction")
local defense_fire_guard = require("scripts.combat.defense_fire_guard")
local defense_vehicle = require("scripts.combat.defense_vehicle")
local defense_fortify = require("scripts.combat.defense_fortify")
local defense_upkeep = require("scripts.combat.defense_upkeep")
local defense_artillery = require("scripts.combat.defense_artillery")
local defense_status = require("scripts.combat.defense_status")
local AMMO_START = defense_ammo.AMMO_START
local TURRET_TYPES = defense_ammo.TURRET_TYPES
local ammo_count = defense_ammo.ammo_count
local ammo_names = defense_ammo.ammo_names
local ammo_rank = defense_ammo.ammo_rank
local best_ammo = defense_ammo.best_ammo
local can_craft = defense_ammo.can_craft
local categories_of = defense_ammo.categories_of
local craft = defense_ammo.craft
local craftable_ammo = defense_ammo.craftable_ammo
local items_of_type = defense_ammo.items_of_type
local makeable_ammo = defense_ammo.makeable_ammo
local owned = defense_ammo.owned
local surplus_ok = defense_ammo.surplus_ok
local why_not = defense_ammo.why_not
local BLAST_MARGIN = defense_arm.BLAST_MARGIN
local armor_value = defense_arm.armor_value
local choose_ammo = defense_arm.choose_ammo
local keep_loaded = defense_arm.keep_loaded
local own_near = defense_arm.own_near
local weapons_text = defense_arm.weapons_text
local KINDS = defense_equipment.KINDS
local fuel_for = defense_equipment.fuel_for
local grid_fill = defense_equipment.grid_fill
local grid_report = defense_equipment.grid_report
local grid_why = defense_equipment.grid_why
local plan_grid = defense_equipment.plan_grid
local pool_add = defense_equipment.pool_add
local quality_name = defense_equipment.quality_name
local refuel = defense_equipment.refuel
local remote_for = defense_equipment.remote_for
local robots_in = defense_equipment.robots_in
local item_for = defense_fortify.item_for
local burning = defense_reaction.burning
local drop_turrets = defense_reaction.drop_turrets
local hazards = defense_reaction.hazards
local hazards_at = defense_reaction.hazards_at
local step_toward = defense_reaction.step_toward
local reload_ammo = defense_upkeep.reload_ammo

-- What kit.lua (the standing kit) reuses from here.
M.h = {grid_why = grid_why, remote_for = remote_for, refuel = refuel, fuel_for = fuel_for, drop_turrets = drop_turrets, step_toward = step_toward, burning = burning, hazards = hazards, hazards_at = hazards_at, best_ammo = best_ammo, own_near = own_near, choose_ammo = choose_ammo, keep_loaded = keep_loaded, items_of_type = items_of_type, categories_of = categories_of, ammo_names = ammo_names,
  ammo_rank = ammo_rank, craft = craft, can_craft = can_craft, why_not = why_not, surplus_ok = surplus_ok, owned = owned,
  ammo_count = ammo_count, reload_ammo = reload_ammo, item_for = item_for, grid_fill = grid_fill, grid_report = grid_report, robots_in = robots_in, weapons_text = weapons_text,
  makeable_ammo = makeable_ammo, craftable_ammo = craftable_ammo,
  armor_value = armor_value, plan_grid = plan_grid, pool_add = pool_add, quality_name = quality_name, KINDS = KINDS, BLAST_MARGIN = BLAST_MARGIN, TURRET_TYPES = TURRET_TYPES, AMMO_START = AMMO_START}
return M
