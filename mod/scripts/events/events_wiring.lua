-- Hook fields on jobs and the small registrations that feed other modules (split out of control.lua; one registration per event, in one file only: a later one replaces the earlier).
local guard = require("scripts.core.guard")
local jobs = require("scripts.job.jobs")
local churn = require("scripts.knowledge.churn")
local goals = require("scripts.production.goals")
local farm = require("scripts.production.farm")
local outpost = require("scripts.production.outpost")
local defense = require("scripts.combat.defense")
local memory = require("scripts.crew.memory")
local replace = require("scripts.auto.replace")
local parts = require("scripts.knowledge.parts")
local machine_off = require("scripts.production.machine_off")
local guards = require("scripts.combat.guards")

-- Farm goals count their harvest from what their tower mines, never from stock (farm.tower_mined); a tower the
-- engineer builds for one is bound to it (farm.placed).
jobs.on_placed = function(rec, entity) churn.placed(rec, entity) farm.placed(rec, entity) outpost.placed(rec, entity) goals.part_placed(rec, entity) parts.placed(rec, entity) machine_off.placed(rec, entity) replace.placed(rec, entity) guards.placed(rec, entity) end
parts.goals, goals.drop_job, goals.parts_forget = goals, jobs.drop_goal, parts.forget
parts.fluid_built, parts.fluid_taken, parts.fluid_restore = goals.part_built, goals.part_taken, goals.parts_restored
parts.fluid_adopt = goals.parts_adopt
goals.parts_restore, goals.parts_removed = parts.restore, parts.removed
jobs.place_guard = goals.place_guard
-- What the engineers remember (memory.lua): a chest or vehicle destroyed, and a little upkeep now and then.
guard.on(defines.events.on_object_destroyed, memory.destroyed)
guard.on(defines.events.on_tower_mined_plant, farm.tower_mined)
guard.on(defines.events.on_tower_planted_seed, farm.tower_planted)
guard.on(defines.events.on_script_path_request_finished, jobs.path_finished)
-- What a corpse gave back is put on at once: the best armor and guns, the grid filled.
jobs.corpse_grabbed = function(rec) defense.arm(rec, {surplus = true, quiet = true, unread = true}) end
