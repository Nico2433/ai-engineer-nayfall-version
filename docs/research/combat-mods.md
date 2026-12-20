# Combat mods the engineer is checked against

What the running game loads for the owner's combat mods is in [combat-mods.json](combat-mods.json): turrets, ammo, vehicles, enemies, clouds, stickers and what `threat.lua` reads for each (`mod_reads`). Write it again with `FACTORIO_MODS=<mods folder> rust/tools/xtask.sh test combat-dump`. Damage is the prototype's, before research.

Mods: Toxic_biters, ArmouredBiters, Explosive_biters, Cold_biters, scattergun_turret (Modular Turrets), the aai-vehicles tanks and ironclad, planet-crucible, strategy-mortar-turret, sniper-rifle-improved.

What they teach about modded combat, all read from the prototypes today:

- **New damage types** (cold, toxic), and enemies that do damage when they die: in a blast, or with a cloud that stays.
- **Turrets with a dead zone** up to 75 tiles and narrow firing arcs (±10° to ±60°), in pairs: a long-range one with 1500 health and a longer-range one with 600. A ring needs several ranges, the tough ones in front, facing the threat.
- **Electric turrets** need a pole, and up to 4.5 MJ a shot: no power, no turret.
- **Damage over time** (fire, stickers, clouds) counts per second, not per shot.
- **Bosses** with 20,000 to 500,000 health, which do up to 400 damage in 3 tiles when they die.
- **Mortar shells fly to a position:** they can miss what moves and hurt whatever is inside the blast, own buildings and the engineer included. They have a real minimum range.
- **Guns with categories of their own** (a sniper rifle: 300 physical every 1.25 s from 63 tiles) take the long-range role.
- **The ironclad moves only on water** (read from its collision layers; no test drives it).
- **Planet Crucible** has no enemies, and its only turret's damage type depends on the lens it is loaded with. It also changes vanilla recipes by default.
