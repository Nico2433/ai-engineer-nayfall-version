# Combat mods on the owner's install: what the game loads

Generated from the running game (Factorio's runtime API, Space Age on, default mod settings; last run 2026-12-17, mod 0.2.71) by `FACTORIO_MODS=<mods folder> cargo xtask test combat-dump`, which writes [combat-mods.json](combat-mods.json). Mods: Toxic_biters, ArmouredBiters, Explosive_biters, Cold_biters, scattergun_turret ("Modular Turrets"), the three aai-vehicles tanks and planet-crucible, plus their dependencies. Versions are in the JSON's `mods`. Damage is the prototype's, before research bonuses; "×mod" is the attack's `damage_modifier`, which multiplies it. "r3" is an area of radius 3.

New damage types: **cold** (Cold_biters), **toxic** (Toxic_biters).

## What our code mishandled (checked against the dump), and what it does now

The first version of this page (2026-12-15, mod 0.2.7x) listed eight things `mod/scripts` did not handle for these mods. All of them were worked on afterwards; the dump was regenerated on 2026-12-17 (`mods.ai-engineer` in the JSON), and `mod_reads` is what `threat.lua` returns for the same prototypes in the same game. Status by reading `mod/scripts` at 0.2.75 and `mod_reads`; none of these was reproduced in a fight except where a `defense`/`corpse`/`game` case says so.

1. **Beam damage** is read now: `threat.lua` follows `beam` (a beam ticks every `damage_interval`). `mod_reads` shows laser-turret 10 laser, tesla-turret 120 electric, `w93-plaser-turret` 10, `w93-tlaser-turret` 40 fire, `w93-beam-turret` 50 poison, `w93-beam-turret2` 12 electric, `tb_infected_laser_turret` 10, `tesla-ammo` 30 electric and the six Crucible lenses (30 laser; 20 laser plus 5 of a second type). Only `capture-robot-rocket` and the mortar ammo with no direct damage (poison bomb, slowdown, robots, hypnosis, illumination, lure) read as nothing. (The ammo table below keeps the first dump's "nothing" cells for the lenses and tesla ammo as the 2026-12-15 measurement.)
2. **Death damage** is read: `threat.lua` follows `dying_trigger_effect` and `dying_explosion`, and since 0.2.71 death clouds that hurt (a dying toxic biter's, a poison capsule's) are hazards like fire: the engineer keeps out of them while walking and kiting and `clear` sets its turrets beside them.
3. **Damage over time** is read: fire `damage_per_tick`, stickers (and how they slow) and a cloud's repeated action are counted per second on what stays in them (`dot`), not per shot. The flamethrower ammo's "2 fire" in `mod_reads` is its direct hit only.
4. **Minimum range** is read (`min_range`): `clear.lua` refuses a turret that can't hit closer than the creep distance and keeps a standoff for guns with a blast; `defense.lua` values a turret with a dead zone lower unless it faces a known threat (0.6x, and 0.5x for a narrow arc).
5. **Firing arc** is read (`turn_range`): `fortify` and `clear` face narrow-arc turrets toward the threat, the toughest in front and the fragile behind (0.2.75).
6. **Turrets that need power** only count where an electric pole of the force supplies the spot (`defense.lua`), the lens laser turret included.
7. **Resistances** differ by family and are read by the one valuation behind every combat choice (`threat.shot_stats` / `threat.value_vs`, decisions 2026-12-16), so the gun and ammo choice no longer depends on point 1 alone.
8. **Vehicles.** The three tanks are `car` with a traversing turret, so the drive code applies; the laser tank's gun is fed by `laser-cannon` battery ammo, not power. The ironclad is a water-only boat by its collision layers (see below); `vehicle.lua` requests paths with the vehicle's own collision mask, but no test drives it, so what it does on land is unverified.

Not covered by the dump: a smoke cloud's duration (not exposed for these), vehicle top speed, and what the mods' own `control.lua` scripts spawn at run time (Toxic_biters creates clouds from script).

## Planet Crucible

`planet-crucible` 1.2.17 (`planet-crucible-assets`, `rigor-module`, `PlanetsLib`, `bplib`). Its map generation places **no enemies**. It has one turret, the lens laser turret (rows below); lens ammo adds a second damage type (acid, fire, electric, poison or impact) to the laser. It also changes vanilla recipes by default (startup setting `planet-crucible-vanilla-change-amount = all`). **Planet fixture:** a `planets` suite case would be needed to test a start or the engineer there (surface `crucible`, pressure 7200, lava tiles); `any-planet-start` is an optional dependency. Not added.

## Turrets

|turret|mod|type|HP|range (min)|arc|shot every|fires|damage a hit (own attack)|
|---|---|---|---|---|---|---|---|---|
|tb_infected_gun_turret|Toxic_biters|ammo-turret|400|18 (—)|all round|6 t|bullet|from ammo ×2|
|tb_infected_laser_turret|Toxic_biters|electric-turret|1000|24 (—)|all round|40 t|laser|10 laser|
|flamethrower-turret|base|fluid-turret|1400|30 (6)|±60°|4 t|flamethrower|3 fire (r2.5), 2.1667 fire/tick|
|planet-crucible-laser-turret|planet-crucible|ammo-turret|1000|30 (—)|all round|40 t|planet-crucible-lens|from ammo ×1|
|w93-beam-turret|scattergun_turret|electric-turret|1500|30 (—)|±35°|120 t|laser|50 poison|
|w93-beam-turret2|scattergun_turret|electric-turret|600|50 (20)|±60°|40 t|beam|10 electric, 2 electric (r2.5)|
|w93-dcannon-turret|scattergun_turret|ammo-turret|1500|60 (25)|±15°|90 t|cannon-shell|from ammo ×1|
|w93-dcannon-turret2|scattergun_turret|ammo-turret|600|65 (45)|±30°|90 t|cannon-shell|from ammo ×1|
|w93-gatling-turret|scattergun_turret|ammo-turret|1500|35 (—)|±22°|3 t|bullet|from ammo ×2|
|w93-gatling-turret2|scattergun_turret|ammo-turret|600|40 (15)|±45°|3 t|bullet|from ammo ×2|
|w93-hcannon-turret|scattergun_turret|ammo-turret|1500|75 (35)|±10°|240 t|cannon-shell|from ammo ×2|
|w93-hcannon-turret2|scattergun_turret|ammo-turret|600|80 (60)|±20°|240 t|cannon-shell|from ammo ×2|
|w93-hmg-turret|scattergun_turret|ammo-turret|1500|30 (—)|±60°|10 t|bullet|from ammo ×2|
|w93-hmg-turret2|scattergun_turret|ammo-turret|600|35 (5)|±90°|10 t|bullet|from ammo ×2|
|w93-lcannon-turret|scattergun_turret|ammo-turret|1500|45 (15)|±22°|120 t|cannon-shell|from ammo ×1|
|w93-lcannon-turret2|scattergun_turret|ammo-turret|600|50 (30)|±45°|120 t|cannon-shell|from ammo ×1|
|w93-plaser-turret|scattergun_turret|electric-turret|1500|40 (5)|±30°|20 t|laser|10 laser|
|w93-plaser-turret2|scattergun_turret|electric-turret|600|45 (25)|±60°|20 t|laser|10 laser|
|w93-rocket-turret|scattergun_turret|ammo-turret|1500|90 (45)|±15°|600 t|rocket|from ammo ×1|
|w93-rocket-turret2|scattergun_turret|ammo-turret|600|95 (75)|±30°|600 t|rocket|from ammo ×1|
|w93-scattergun-turret|scattergun_turret|ammo-turret|2000|15 (0.8)|±60°|40 t|shotgun-shell|from ammo ×1|
|w93-tlaser-turret|scattergun_turret|electric-turret|1500|55 (15)|±15°|90 t|laser|40 fire, 2.1667 fire/tick|
|w93-tlaser-turret2|scattergun_turret|electric-turret|600|60 (35)|±30°|90 t|laser|40 fire, 2.1667 fire/tick|

### Power (electric turrets)

Ammo and fluid turrets otherwise need no power; electric turrets need no ammo.

|turret|drain|buffer|input limit|per shot|power while firing|
|---|---|---|---|---|---|
|tb_infected_laser_turret|24 kW|0.801 MJ|9.6 MW|in the beam (not exposed)|—|
|planet-crucible-laser-turret|48 kW|2.4 MJ|9.6 MW|1.6 MJ|2.4 MW|
|w93-beam-turret|74 kW|10 MJ|7.5 MW|4.5 MJ|2.25 MW|
|w93-beam-turret2|95 kW|5 MJ|200 MW|1 MJ|1.5 MW|
|w93-plaser-turret|60 kW|3 MJ|6 MW|0.6 MJ|1.8 MW|
|w93-plaser-turret2|60 kW|3 MJ|6 MW|0.6 MJ|1.8 MW|
|w93-tlaser-turret|50 kW|12 MJ|7 MW|3 MJ|2 MW|
|w93-tlaser-turret2|60 kW|12 MJ|7 MW|3 MJ|2 MW|

## Vehicles

|vehicle|HP|weight|consumption|braking|gun|range (min)|traverse|grid|fuel|resists (flat/%)|
|---|---|---|---|---|---|---|---|---|---|---|
|vehicle-flame-tank|2000|16000|700 kW|500 kW|flame-tank-flamethrower: flamethrower ×1.25, every 1 t|9 (3)|turret|—|chemical|acid 10/80, explosion 10/75, fire 0/100, impact 50/90, physical 10/75|
|vehicle-chaingunner|400|4000|100 kW|200 kW|vehicle-chaingunner-gun: bullet ×2, every 5 t|20 (—)|turret|—|chemical|acid 0/25, fire 0/50, impact 40/40, physical 5/25|
|vehicle-laser-tank|2000|19000|600 kW|800 kW|laser-tank-cannon: laser-cannon ×1, every 40 t|30 (—)|turret|6x8|chemical|acid 10/50, explosion 15/35, fire 15/50, impact 50/50, laser 10/99, physical 15/35|

## Ammo added by the mods

|ammo|mod|category|damage a hit|mod reads|
|---|---|---|---|---|
|planet-crucible-firearm-magazine|planet-crucible|bullet|8 physical, 8 physical (r3.25)|16 physical|
|w93-slowdown-magazine|scattergun_turret|bullet|12 physical|12 physical|
|w93-fragmentation-cannon-shell|scattergun_turret|cannon-shell|100 explosion (r1), 8 physical|100 explosion, 8 physical|
|cb-coldjet-ammo|Cold_biters|coldjet-ammo|7 cold (r4)|7 cold|
|flamejet-ammo|aai-vehicles-flame-tank|flamethrower|7 fire (r4)|7 fire|
|flamethrower-ammo|base|flamethrower|2 fire (r2.5), 2.1667 fire/tick|2 fire|
|laser-cannon-battery-focussed|aai-vehicles-laser-tank|laser-cannon|200 laser|200 laser|
|laser-cannon-battery-piercing|aai-vehicles-laser-tank|laser-cannon|160 laser|160 laser|
|planet-crucible-lens-0|planet-crucible|planet-crucible-lens|30 laser|**nothing**|
|planet-crucible-lens-1|planet-crucible|planet-crucible-lens|5 impact, 20 laser|**nothing**|
|planet-crucible-lens-2|planet-crucible|planet-crucible-lens|5 acid, 20 laser|**nothing**|
|planet-crucible-lens-3|planet-crucible|planet-crucible-lens|5 fire, 20 laser|**nothing**|
|planet-crucible-lens-4|planet-crucible|planet-crucible-lens|5 electric, 20 laser|**nothing**|
|planet-crucible-lens-5|planet-crucible|planet-crucible-lens|20 laser, 5 poison|**nothing**|
|railgun-ammo|space-age|railgun|10000 physical|10000 physical|
|capture-robot-rocket|space-age|rocket|—|**nothing**|
|planet-crucible-rocket|planet-crucible|rocket|50 explosion, 100 explosion (r6.5)|150 explosion|
|w93-turret-slowdown-rocket|scattergun_turret|rocket|200 explosion|200 explosion|
|w93-uranium-shotgun-shell|scattergun_turret|shotgun-shell|20 physical|20 physical|
|tesla-ammo|space-age|tesla|30 electric|**nothing**|

## Enemies

### Toxic_biters

|unit|HP|tiles/s|range|every|bite / spit (before ×mod)|×mod|on death|resists (flat/%)|
|---|---|---|---|---|---|---|---|---|
|small-toxic-spitter|10|11.1|13|200 t|1 acid (r1), 8 toxic (r1.5)|12|8 toxic (r1.5)|acid 0/100, electric 0/-40, laser 0/-30, poison 0/100, toxic 0/100|
|small-toxic-biter|15|12|0.5|35 t|4 physical, 4 toxic|1|8 toxic (r1.5)|acid 0/100, electric 0/-40, laser 0/-30, poison 0/100, toxic 0/100|
|medium-toxic-spitter|50|9.9|14|200 t|1 acid (r1), 8 toxic (r1.5)|24|16 toxic (r3)|acid 0/100, electric 0/-40, laser 0/-30, poison 0/100, toxic 0/100|
|medium-toxic-biter|75|11.1|1|35 t|8 physical, 8 toxic|1|16 toxic (r3)|acid 0/100, electric 0/-40, laser 0/-30, poison 0/100, toxic 0/100|
|big-toxic-spitter|200|9|15|200 t|1 acid (r1), 8 toxic (r1.5)|36|32 toxic (r4.5)|acid 0/100, electric 0/-40, laser 0/-30, poison 0/100, toxic 0/100|
|big-toxic-biter|375|10.2|1.5|35 t|15 physical, 15 toxic|1|32 toxic (r4.5)|acid 0/100, electric 0/-40, laser 0/-30, poison 0/100, toxic 0/100|
|behemoth-toxic-spitter|1500|9|16|200 t|1 acid (r1.35), 32 toxic (r4.5)|60|50 toxic (r6)|acid 0/100, electric 0/-40, laser 0/-30, poison 0/100, toxic 0/100|
|behemoth-toxic-biter|3000|10.2|1.7|50 t|100 physical, 50 physical (r1)|1|50 toxic (r6)|acid 0/100, electric 0/-40, laser 0/-30, poison 0/100, toxic 0/100|
|leviathan-toxic-spitter|40000|9|22|200 t|1 acid (r1.35), 32 toxic (r4.5)|90|80 toxic (r7.5)|acid 0/100, electric 0/-50, explosion 50/60, fire 0/50, impact 0/60, laser 0/-230, physical 12/75, poison 0/100, toxic 0/100|
|leviathan-toxic-biter|50000|12|2|35 t|50 physical, 100 physical (r3), 50 toxic|1|80 toxic (r7.5)|acid 0/100, electric 0/-50, explosion 50/60, fire 0/50, impact 0/60, laser 0/-230, physical 12/75, poison 0/100, toxic 0/100|
|mother-toxic-spitter|80000|6|24|400 t|1 acid (r1.75), 50 toxic (r6)|150|80 toxic (r7.5)|acid 0/100, electric 0/-50, explosion 50/60, fire 0/50, impact 0/60, laser 0/-230, physical 12/75, poison 0/100, toxic 0/100|

20 bosses (`maf-boss-…`): 20000–300000 HP; on death up to 50 toxic (r6); every one is in the JSON.

|worm|HP|range|every|spit|×mod|on death|
|---|---|---|---|---|---|---|
|small-toxic-worm-turret|200|25|25 t|1 acid (r1), 8 toxic (r1.5)|36|8 toxic (r1.5)|
|medium-toxic-worm-turret|400|30|25 t|1 acid (r1), 8 toxic (r1.5)|48|16 toxic (r3)|
|big-toxic-worm-turret|750|38|25 t|1 acid (r1), 8 toxic (r1.5)|72|32 toxic (r4.5)|
|behemoth-toxic-worm-turret|1000|48|25 t|1 acid (r1.35), 32 toxic (r4.5)|96|50 toxic (r6)|
|leviathan-toxic-worm-turret|1500|60|26 t|1 acid (r1.35), 32 toxic (r4.5)|60|80 toxic (r7.5)|
|mother-toxic-worm-turret|5000|70|320 t|1 acid (r1.75), 50 toxic (r6)|100|80 toxic (r7.5)|

### Explosive_biters

|unit|HP|tiles/s|range|every|bite / spit (before ×mod)|×mod|on death|resists (flat/%)|
|---|---|---|---|---|---|---|---|---|
|small-explosive-spitter|10|11.1|13|200 t|10 explosion (r1), 7.5 fire/tick|1|90 explosion (r2), 0.3333 fire/tick|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|small-explosive-biter|15|12|0.5|35 t|4 fire, 4 physical|1|90 explosion (r2), 0.3333 fire/tick|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|medium-explosive-spitter|50|9.9|14|200 t|10 explosion (r1), 7.5 fire/tick|2|140 explosion (r3), 0.3333 fire/tick|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|medium-explosive-biter|75|11.1|1|35 t|8 fire, 8 physical|1|140 explosion (r3), 0.3333 fire/tick|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|big-explosive-spitter|200|9|15|200 t|15 explosion (r1), 7.5 fire/tick|3|190 explosion (r4), 0.3333 fire/tick|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|big-explosive-biter|375|10.2|1.5|35 t|15 fire, 15 physical|1|190 explosion (r4), 0.3333 fire/tick|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|behemoth-explosive-spitter|1500|9|16|200 t|15 explosion (r1.35), 7.5 fire/tick|5|250 explosion (r5), 0.3333 fire/tick|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|behemoth-explosive-biter|3000|10.2|1.6|50 t|50 fire, 50 physical, 50 physical (r1)|1|250 explosion (r5), 0.3333 fire/tick|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|leviathan-explosive-spitter|40000|9|22|200 t|15 explosion (r1.35), 7.5 fire/tick|6.5|400 explosion (r3)|acid 15/90, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, impact 0/50, laser 0/-330, physical 12/75, poison 15/90, toxic 0/100|
|explosive-leviathan-biter|50000|12|2|35 t|50 explosion, 50 fire, 50 physical, 100 physical (r3)|1|400 explosion (r3)|acid 15/90, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, impact 0/50, laser 0/-330, physical 12/75, poison 15/90, toxic 0/100|
|mother-explosive-spitter|80000|6|24|400 t|100 explosion (r1.75), 7.5 fire/tick|8|400 explosion (r3)|acid 15/90, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, impact 0/50, laser 0/-330, physical 12/75, poison 15/90, toxic 0/100|

20 bosses (`maf-boss-…`): 30000–500000 HP; on death up to 400 explosion (r3); every one is in the JSON.

|worm|HP|range|every|spit|×mod|on death|
|---|---|---|---|---|---|---|
|small-explosive-worm-turret|200|25|100 t|10 explosion (r1), 7.5 fire/tick|3|90 explosion (r2), 0.3333 fire/tick|
|medium-explosive-worm-turret|400|30|100 t|15 explosion (r1), 7.5 fire/tick|4|140 explosion (r3), 0.3333 fire/tick|
|big-explosive-worm-turret|750|38|100 t|15 explosion (r1), 7.5 fire/tick|6|190 explosion (r4), 0.3333 fire/tick|
|behemoth-explosive-worm-turret|1000|48|100 t|15 explosion (r1.35), 7.5 fire/tick|8|250 explosion (r5), 0.3333 fire/tick|
|leviathan-explosive-worm-turret|1500|60|100 t|15 explosion (r1.35), 7.5 fire/tick|10.4|400 explosion (r3)|
|mother-explosive-worm-turret|5000|70|400 t|10 explosion (r1.35), 100 explosion (r1.75), 7.5 fire/tick|12.8|400 explosion (r3)|

### Cold_biters

|unit|HP|tiles/s|range|every|bite / spit (before ×mod)|×mod|on death|resists (flat/%)|
|---|---|---|---|---|---|---|---|---|
|small-cold-spitter|10|11.1|13|200 t|1 cold (r1), 8 cold (r3)|12|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|small-cold-biter|15|12|0.5|35 t|4 cold, 4 physical|1|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|medium-cold-spitter|50|9.9|14|200 t|1 cold (r1), 8 cold (r3)|24|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|medium-cold-biter|75|11.1|1|35 t|8 cold, 8 physical|1|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|big-cold-spitter|200|9|15|200 t|1 cold (r1), 8 cold (r3)|36|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|big-cold-biter|375|10.2|1.5|35 t|15 cold, 15 physical|1|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|behemoth-cold-spitter|1500|9|16|200 t|1 cold (r1.35), 16 cold (r6)|60|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|behemoth-cold-biter|3000|10.2|1.6|50 t|25 cold, 25 physical, 50 physical (r3)|1|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|leviathan-cold-spitter|40000|9|22|200 t|1 cold (r1.35), 16 cold (r6)|90|—|acid 0/50, electric 0/-20, explosion 50/-40, fire 0/-100, impact 0/50, laser 0/70, physical 12/75, poison 0/50, toxic 0/100|
|leviathan-cold-biter|50000|12|1.7|35 t|70 cold, 130 physical, 100 physical (r3)|1|—|acid 0/50, electric 0/-20, explosion 50/-40, fire 0/-100, impact 0/50, laser 0/70, physical 12/75, poison 0/50, toxic 0/100|
|mother-cold-spitter|80000|6|24|400 t|1 cold (r1.35), 1 cold (r1.75), 16 cold (r6)|120|—|acid 0/50, electric 0/-20, explosion 50/-40, fire 0/-100, impact 0/50, laser 0/70, physical 12/75, poison 0/50, toxic 0/100|

20 bosses (`maf-boss-…`): 30000–500000 HP; on death up to 400 cold (r3); every one is in the JSON.

|worm|HP|range|every|spit|×mod|on death|
|---|---|---|---|---|---|---|
|small-cold-worm-turret|200|25|100 t|1 cold (r1), 8 cold (r3)|36|—|
|medium-cold-worm-turret|400|30|100 t|1 cold (r1), 8 cold (r3)|48|—|
|big-cold-worm-turret|750|38|100 t|1 cold (r1), 8 cold (r3)|72|—|
|behemoth-cold-worm-turret|1000|48|100 t|1 cold (r1.35), 16 cold (r6)|96|—|
|leviathan-cold-worm-turret|1500|60|100 t|1 cold (r1.35), 16 cold (r6)|120|—|
|mother-cold-worm-turret|5000|70|400 t|1 cold (r1.75), 16 cold (r6)|150|—|

### ArmouredBiters

|unit|HP|tiles/s|range|every|bite / spit (before ×mod)|×mod|on death|resists (flat/%)|
|---|---|---|---|---|---|---|---|---|
|small-armoured-biter|50|8.4|1.2|80 t|20 physical|1|—|explosion 2/10, fire 2/10, laser 2/10, physical 1/10, toxic 0/100|
|medium-armoured-biter|200|9.6|1.5|80 t|40 physical|1|—|explosion 1/10, fire 1/10, laser 4/10, physical 4/20, toxic 0/100|
|big-armoured-biter|800|10.8|1.8|80 t|80 physical|1|—|explosion 3/15, fire 2/20, impact 0/15, laser 6/28, physical 8/20, toxic 0/100|
|behemoth-armoured-biter|6000|12|2.2|80 t|200 physical, 50 physical (r1)|1|—|explosion 12/32, fire 4/32, impact 0/32, laser 13/36, physical 12/28, toxic 0/100|
|leviathan-armoured-biter|18000|18|2.2|60 t|350 physical, 100 physical (r2)|1|—|explosion 25/39, fire 12/42, impact 0/51, laser 16/48, physical 16/36, toxic 0/100|

### Spawners

|spawner|mod|HP|spawns (evolution:weight)|on death|resists|
|---|---|---|---|---|---|
|armoured-biter-spawner|ArmouredBiters|650|small-armoured-biter 0:0.225 0.6:0; medium-armoured-biter 0.2:0 0.6:0.225 0.7:0.075; … 5 kinds|—|explosion 5/25, fire 3/60, laser 10/20, physical 4/20, toxic 0/100|
|tb_infected_radar|Toxic_biters|300|small-toxic-biter 0:0.3 0.6:0; medium-toxic-biter 0.2:0 0.6:0.3 0.7:0.1; … 11 kinds|—|explosion 5/0, fire 3/60, physical 2/15|
|tb_infected_ship|Toxic_biters|1000|small-toxic-biter 0:0.3 0.6:0; medium-toxic-biter 0.2:0 0.6:0.3 0.7:0.1; … 11 kinds|—|explosion 5/0, fire 3/60, physical 2/15|
|tb_infected_ship_boss|Toxic_biters|100000|maf-boss-toxic-biter-1 0.05:0 0.1:0.1; maf-boss-toxic-spitter-1 0.05:0 0.1:0.1; … 20 kinds|—|explosion 5/0, fire 3/60, physical 2/15|
|explosive-biter-spawner|Explosive_biters|800|small-explosive-biter 0:0.3 0.6:0; medium-explosive-biter 0.2:0 0.6:0.3 0.7:0.1; … 11 kinds|400 explosion (r3)|acid 0/100, cold 0/-100, electric 0/-40, explosion 0/100, fire 0/100, laser 0/-30, toxic 0/100|
|cb-cold-spawner|Cold_biters|800|small-cold-biter 0:0.3 0.6:0; medium-cold-biter 0.2:0 0.6:0.3 0.7:0.1; … 11 kinds|—|acid 0/100, cold 0/100, electric 0/-20, explosion 0/-40, fire 0/-100, toxic 0/100|
|toxic-biter-spawner|Toxic_biters|800|small-toxic-biter 0:0.3 0.6:0; medium-toxic-biter 0.2:0 0.6:0.3 0.7:0.1; … 11 kinds|—|acid 0/100, fire 0/-20, impact 3/20, physical 3/18, poison 0/100, toxic 0/100|

## Clouds and fires

|cloud / fire|damage|acts every|hits own side|
|---|---|---|---|
|cb-cold-splash-big|0 cold/tick|—|—|
|cb-cold-splash-small|0 cold/tick|—|—|
|cold-cloud-1|8 cold (r3)|30 t|yes|
|cold-cloud-2|16 cold (r6)|30 t|yes|
|eb-fire-splash-big|7.5 fire/tick|—|—|
|eb-fire-splash-small|7.5 fire/tick|—|—|
|tb-fire-splash-big|0 toxic/tick|—|—|
|tb-fire-splash-small|0 toxic/tick|—|—|
|tb_poison_cloud_1|8 toxic (r1.5)|4 t|yes|
|tb_poison_cloud_3|32 toxic (r4.5)|12 t|yes|
|tb_poison_cloud_4|50 toxic (r6)|16 t|yes|
|tb_poison_cloud_5|80 toxic (r7.5)|20 t|yes|
|tb_poison_die_cloud_1|8 toxic (r1.5)|4 t|yes|
|tb_poison_die_cloud_2|16 toxic (r3)|8 t|yes|
|tb_poison_die_cloud_3|32 toxic (r4.5)|12 t|yes|
|tb_poison_die_cloud_4|50 toxic (r6)|16 t|yes|
|tb_poison_die_cloud_5|80 toxic (r7.5)|20 t|yes|

## Slowing stickers

|sticker|lasts|walking speed|vehicle speed|
|---|---|---|---|
|slowdown-sticker|30 s|×0.25→0.25|×1→1|
|eb-fire-sticker|5 s|×0.5→1|×0.5→1|
|cb-cold-sticker|5 s|×0.6→1|×0.6→1|
|tb-fire-sticker|5 s|×0.5→1|×0.5→1|
|slowdown-sticker-small|5 s|×0.75→0.75|×1→1|
|slowdown-sticker-medium|10 s|×0.5→0.5|×1→1|

## Siege: mortars, the ironclad and the rifles

Added with `strategy-mortar-turret` 1.4.1 (with `aai-vehicles-ironclad` and `custom-bonus-gui`) and `sniper-rifle-improved` 2.1.0.

### Mortar turrets

All four are `ammo-turret`s: they need ammo, no power and no radar or remote; they fire at what is within their range like any ammo turret. Their shot is a **stream** that lands on the target's position (target type `position`), not a hitscan, so it can miss moving enemies and, with `force = all`, hits our own buildings and the engineer inside the blast. The minimum range is real: nothing closer than it is shot at. `threat.lua` reads min range, arc and streams (see "What our code mishandled").

|turret|type|HP|range (min–max)|arc|every|×dmg|ammo categories|
|---|---|---|---|---|---|---|---|
|mortar-turret|ammo-turret|400|10–50|±68°|10 s|×1|strategy-mortar-ammo, physical-mortar-ammo, electric-mortar-ammo, mortar-bomb|
|tilted-mortar-turret|ammo-turret|400|10–50|±68°|10 s|×1|strategy-mortar-ammo, physical-mortar-ammo, electric-mortar-ammo, mortar-bomb|
|heavy-mortar-turret|ammo-turret|1200|25–90|±54°|15 s|×1.6|strategy-mortar-ammo, physical-mortar-ammo, electric-mortar-ammo, mortar-bomb|
|tilted-heavy-mortar-turret|ammo-turret|1200|25–90|±54°|15 s|×1.6|strategy-mortar-ammo, physical-mortar-ammo, electric-mortar-ammo, mortar-bomb|

|mortar ammo|category|range ×|cooldown ×|what it does|
|---|---|---|---|---|
|mortar-bomb|mortar-bomb|1|0.3333|150 explosion r1.5 (hits own side too), 50 explosion r6.5 (hits own side too)|
|mortar-cluster-bomb|mortar-bomb|0.9|0.4|100 explosion r6.5 (hits own side too), 150 explosion r1.5 (hits own side too), 35 explosion r6.5 (hits own side too)|
|mortar-defender-robot-ammo|strategy-mortar-ammo|0.8|1.3333|no direct damage (effect only)|
|mortar-destroyer-robot-ammo|strategy-mortar-ammo|0.8|2|no direct damage (effect only)|
|mortar-distractor-robot-ammo|strategy-mortar-ammo|0.8|1.3333|no direct damage (effect only)|
|mortar-energy-ammo|electric-mortar-ammo|1|1.3333|100 electric r8|
|mortar-fire-bomb|strategy-mortar-ammo|1|1.3333|0.3333 fire r2 (hits own side too), 1.6667 fire/tick|
|mortar-heavy-ammo|physical-mortar-ammo|1.6|2|50 explosion r4, 250 physical r1.5|
|mortar-hypnosis-ammo|strategy-mortar-ammo|1|2|no direct damage (effect only)|
|mortar-illumination-ammo|strategy-mortar-ammo|1|1.6667|no direct damage (effect only)|
|mortar-light-nuclear-ammo|mortar-bomb|1|2.5|100 explosion r9 (hits own side too), 1000 explosion r3 (hits own side too), 250 explosion r6 (hits own side too)|
|mortar-lure-robot-ammo|strategy-mortar-ammo|1|1.1765|no direct damage (effect only)|
|mortar-poison-bomb|strategy-mortar-ammo|1|2|10 poison r13 (hits own side too)|
|mortar-shrapnel-ammo|physical-mortar-ammo|1|0.4|30 explosion r2.5, 8 physical|
|mortar-slowdown-ammo|strategy-mortar-ammo|1|2|no direct damage (effect only)|

Notes: the poison bomb leaves a cloud (10 poison a hit in r13, `force = all`); the fire bomb leaves fire on the ground; the energy shell stuns (`stun-sticker`) and does 100 electric in r8 to the enemy force only; the three robot shells deploy combat robots instead of damage; the light nuclear shell does up to 1000 explosion in r3, 250 in r6 and 100 in r9 to everyone.

### Ironclad

`ironclad`: a `car` (2500 HP, 80000 weight, chemical fuel, grid 6x8). Its collision layers are `ground_tile, train` with no `player` or `car`: it collides with `ground_tile`, so it is a **boat that moves on water, not on land** (inferred from the layers; not driven in the dump). Guns: `ironclad-cannon` (cannon-shell, range 30, one shot every 1.5 s) and `ironclad-mortar` (range 80, the mortar categories above, one shot every 7.7 s, ×1 damage). Resists physical 15/60, explosion 15/70, fire 15/60, impact 50/80, acid 0/70. `vehicle.lua`'s drive and clear plan for land; a water-only vehicle needs a water route.

### Sniper rifle and carbine

Both are guns in the gun slot, category `rifle-bullet` (new; `sniper-magazine-1..3`), so the engineer's three gun roles (short, long, area) can use them as long range.

|gun|range|every|×dmg|ammo category|damage a shot before ×dmg|
|---|---|---|---|---|---|
|sniper-rifle|63|1.25 s|×1.25|rifle-bullet|sniper-magazine-1: 80, sniper-magazine-2: 120, sniper-magazine-3: 240|
|carbine-rifle|45|1 s|×1|rifle-bullet|sniper-magazine-1: 80, sniper-magazine-2: 120, sniper-magazine-3: 240|

A shot of `sniper-magazine-3` through the sniper rifle is 240 × 1.25 = 300 physical before resistances, once every 1.25 s from 63 tiles; the pistol-class guns are 5–24 a bullet.
