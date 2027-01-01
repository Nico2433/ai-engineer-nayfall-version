-- The engineer is a normal character entity (not a player) owned by one player.
require("scripts.core.util")
require("scripts.core.where")
require("scripts.core.enemies")
require("scripts.ui.gui")
require("scripts.knowledge.plan")
require("scripts.knowledge.reach")
require("scripts.knowledge.imports")
require("scripts.knowledge.world")
local body = require("scripts.crew.engineer_body")
local kit = require("scripts.crew.engineer_kit")
local reflex = require("scripts.crew.engineer_reflex")
local shot = require("scripts.crew.shot")
local care = require("scripts.crew.engineer_care")
local migrate = require("scripts.crew.engineer_migrate")
local M = {}

M.rec = body.rec
M.get = body.get
M.offers_cheats = body.offers_cheats
M.owned = body.owned
M.id_of = body.id_of
M.first_of = body.first_of
M.owner_of = body.owner_of
M.selected = body.selected
M.ids = body.ids
M.require = body.require
M.decorate = body.decorate
M.arm = body.arm
M.allocate = body.allocate
M.spawn_at = body.spawn_at
M.set_color = body.set_color
M.create = body.create
M.spawn = body.spawn
M.safe_respawn_spot = body.safe_respawn_spot
M.respawn = body.respawn
M.respawn_dead = body.respawn_dead
M.halt = body.halt
M.mine = body.mine
M.leave_vehicle = body.leave_vehicle
M.may_get_out = body.may_get_out
M.give_kit = kit.give_kit
M.vehicle_range = reflex.vehicle_range
M.sight, M.defend, M.hold_line = reflex.sight, reflex.defend, reflex.hold_line
M.running, M.aim, M.lock, M.unlock, M.locked, M.reserved = reflex.running, reflex.aim, reflex.lock, reflex.unlock, reflex.locked, reflex.reserved
M.shoot_guard, M.select_gun, M.engage, M.choose, M.guarded = shot.clear_to_fire, shot.select, shot.engage, shot.choose, shot.guarded
M.may_shoot, M.struck, M.forget_gone = shot.may_shoot, shot.struck, shot.forget_gone
M.SCAN_EVERY = shot.SCAN_EVERY
M.care = care.care
M.SCHEMA = migrate.SCHEMA
M.tag_plans = migrate.tag_plans
M.migrate = migrate.migrate

reflex.init(M)
shot.init(M)
care.init(M)

return M
