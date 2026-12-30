-- The standing reaction kit: what the engineer always carries to meet an attack, the best there is at the moment, topped up in
-- idle time like care() does, never at a goal's expense. Everything is derived from prototypes (ranges, areas, healing, tiers),
-- never from item names, so a modded game gets the same kit from its own items.
--
--  * armor and its equipment grid (defense.arm: the best armor, the grid filled, a personal roboport among it when one is held);
--  * three weapon roles in the gun slots, each with ammo loaded: short range, long range (the non-area guns by range) and area (a
--    gun whose best ammo hits an area: threat.lua); the area one is never the gun in hand near own buildings;
--  * repair packs (the fastest), construction robots (only with a personal roboport worn: its robots then repair and build near it,
--    tested), a few thrown capsules (grenades; capsule.lua throws them), healing items, a few turrets with ammo, and the raw
--    materials an emergency craft of turret, ammo, repair pack and wall needs.
-- Targets are small and grow with the share of technologies researched. Crafting uses spare materials only (defense.surplus_ok:
-- no goal saving plates, no turret short of ammo, and two sets held so the last stays), and what is missing, or its
-- raw materials, is first taken from where job/supply.lua finds it.
require("scripts.core.util")
require("scripts.core.enemies")
require("scripts.core.containers")
require("scripts.job.jobs")
require("scripts.crew.engineer")
require("scripts.knowledge.threat")
local defense = require("scripts.combat.defense")
require("scripts.combat.storm")
require("scripts.crew.memory")
local M = require("scripts.combat.kit_shared")
require("scripts.combat.kit_roles")
require("scripts.combat.kit_fetch")
require("scripts.combat.kit_stock")
require("scripts.combat.kit_lent")

defense.kit = M
return M
