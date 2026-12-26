-- Extermination (the `clear` job): the enemy nests and worms round a point (or the ones the base's pollution reaches) are cleared
-- with what there is, in this order per group (clear_estimate.lua `choose`): artillery flares from range; turret creep (loaded
-- turrets put just inside their range, left to fire, picked up again, moved on) or a siege (a gun that outranges them, with
-- turrets beside it for the waves), whichever is safer; a spidertron, a car or tank; on foot (one nest with at most the smallest
-- worms); last an atomic rocket, for a cluster nothing else here beats. A group is only taken on when the estimate says it can be
-- beaten (enemy health and damage, read from the prototypes with their resistances, against the turrets and ammo there are); else
-- it says what is missing. Turrets are placed and loaded by the engineer's own hands.
require("scripts.core.util")
require("scripts.core.enemies")
require("scripts.crew.engineer")
require("scripts.job.jobs")
require("scripts.knowledge.threat")
require("scripts.combat.defense")
require("scripts.combat.vehicle")
require("scripts.crew.memory")
local M = require("scripts.combat.clear_shared")
require("scripts.combat.clear_scan")
require("scripts.combat.clear_edge")
require("scripts.combat.clear_estimate")
require("scripts.combat.clear_walk")
require("scripts.combat.clear_stages")
require("scripts.combat.clear_siege")
require("scripts.combat.clear_fleet")
require("scripts.combat.clear_job")
require("scripts.combat.sally")

return M
