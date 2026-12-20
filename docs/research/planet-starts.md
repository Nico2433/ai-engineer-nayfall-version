# Planet starts: research notes (2026-11-29)

Static inspection of Factorio 2.1.25, Any Planet Start (APS) 1.2.7, Lignumis 2.13.2, Obsidiax 1.0.30 (+ cr-commons 1.0.37). Not a timed playthrough. Game paths are relative to `Factorio/data/`; mod paths to the zip root. Test planets: Nauvis, Gleba, Lignumis, Obsidiax, Fulgora, plus the two rewrites Gleba Reborn and Fulgora Extended (Ribbonia 1.1.0 has no APS support). The runtime-measured sections carry their dates (2026-12-08 to 12-10, `planets` suite); statements about the engineer's code are as of those dates unless corrected here.

## 1. First hour by planet

### Nauvis: mine ore, smelt plates, then steam power
- Ground/fluids: iron, copper, coal, stone patches; trees give wood; large rocks stone, huge rocks also coal; fish. Offshore pump on water. Crude needs a pumpjack; uranium needs a fluid drill and sulfuric acid.
- Fuel/machines: coal (wood works). Burner drills, stone furnaces, then offshore pump, boiler, steam engine, poles, lab. No imports.
- Research (2.1): produce 50 iron plates -> `steam-power`; 10 copper plates -> `electronics`; after both, craft a lab -> `automation-science-pack`; `automation` needs 10 red packs in a powered lab. Production triggers, not inventory counts.
- Spoilage/enemies: with Space Age, raw fish spoils in 453,000 ticks. Pollution attracts biters/spitters; worms.
- Evidence: `base/prototypes/technology.lua:19–106,1914–1936`; `space-age/base-data-updates.lua:828–829`.

### Gleba: hand-mine metal rocks, then renewable farming
- Ground: stone is a drillable patch. Iron/copper stromatolites are hand-minable rocks (3–7 stone, 13–17 ore, 23–37 matching bacteria). Bacteria -> ore in 1 min. No iron/copper/coal/uranium patches, no crude. `yumako-tree`, `jellystem` give 50 fruit; `water-cane` wood; `funneltrunk` wood + spoilage; `slipstack` stone + spoilage.
- Fuel/fluids/machines: stone furnace on wood, fruit or spoilage (jellynut 10 MJ). Drill on stone only. Water in wetlands/lakes; steam power works. Electric agricultural tower; biochamber runs on nutrients. Mash -> copper bacteria, jelly -> iron bacteria; bioflux later. No opening imports.
- APS research: mine iron stromatolite -> `steam-power`; copper stromatolite -> `electronics`; mine a stone resource -> `landfill`; then 5 iron plates -> steel processing; 10 steel -> agriculture; mine each fruit plant -> its processing; 10 nutrients -> `biochamber`. Crafting a lab unlocks red science.
- Spoilage/enemies: fruit 60 min, mash 3, jelly 4, nutrients 5, bioflux 2 h, agricultural science 1 h. Pentapod eggs hatch a hostile wriggler after 15 min. Harvesting releases spores; wrigglers, strafers, stompers.
- Evidence: APS `planets/gleba.lua`; `space-age/prototypes/decorative/decoratives-gleba.lua:3352–3440`, `entity/plants.lua:803–2010`, `item.lua:650–863,1159–1199`, `recipe.lua:84–213`, `technology.lua:926–1105`.

### Lignumis: peat, wood and gold; electricity after escape
- Ground/fluids: stone and peat (10% wood by-product); trees; fish. `gold-stromatolite`: 1–7 gold ore, 3–9 gold bacteria, 2–10 moist remnants, 20% seed. Gold bacteria -> ore in 1 min. `gold-patch` is deep mining (not hand or burner). Water exists but no Nauvis steam opening. No iron/copper.
- Fuel/machines: peat 8 MJ (wood works). Stone furnace, gold burner drill, burner inserters; burner wood lab, burner assemblers, burner agricultural towers. Desiccation furnace: 8 moist remnants -> 200 steam (+ peat chance); steam assemblers/inserters supplement burners.
- Research/imports: craft 10 lumber -> `wood-science-pack` + wood lab. Wood pack = 1 wooden gear + 1 brick. 10 wood packs -> `burner-automation` or `tree-seeding`. Later wood + steam packs -> rocketry and escape. No opening imports; iron/copper on the second planet.
- Spoilage/enemies: science doesn't spoil by default (`lignumis-sciences-spoil`). Machinery makes noise that attracts wriggler pentapods; trees and walls reduce it. Agricultural towers need seeds and fuel (one inserter may starve fuel).
- Under APS, `scripts/init.lua:64–74` skips the standalone wreck kit.
- Evidence: Lignumis `prototypes/content/lignumis/*`, `technology.lua:62–159`, `scripts/{init,init-new}.lua`.

### Obsidiax: rock plants; fresh bacteria make plates, stale bacteria make stone
- Ground: no resource patches, no spawners; land and lava. First player creation/arrival matures iron-, copper- and wood-rock plants. APS branch puts a `failed-engineer` chest at (4,10): 1 foundry, 1 agricultural tower, 6 iron seeds, 7 copper seeds, 10 pipes, 10 obsidian cubes, 6 lucky coins. Iron/copper plants: 3–7 bacteria + 3–7 stone; wood plant: wood, coal, stone.
- Fuel/spoilage: rock bacteria -> stone after 5 min. Smelt 5 fresh bacteria -> 1–3 plates in a furnace on wood/coal. Foundry and agricultural tower burn obsidian cubes only (50 MJ). After basic bacteria processing, foundry: 5 bacteria -> 1–10 plates + 5 cubes. Cubes are fuel, by-product and lab input.
- Fluids/heat: special offshore pump draws lava; seeds take 1,000 lava each. Ice from towers on frozen ground. Permanent dark, machinery can freeze. Heat pipes within ±4 tiles of lava heat to 800°C. Lab runs on heat (≥400°C).
- Research: player creation grants discovery. Mine a rock plant -> `obsidiax-welcome`; craft an Obsidiax offshore pump -> seed recipes; mine iron/copper plants -> basic bacteria processing; craft a foundry -> lab and heat pipe; 500 cubes -> steam power or foundation. No opening imports.
- Power and water, verified at runtime (2026-12-08, `test planets` fixture): no water tiles. `ice-melting` (1 ice -> 20 water, 1 s, `chemistry`) and `obsidiax-steam-waste` (100 -> 8 water) come with `obsidiax-steam-power`; on Obsidiax they run in the ice foundry (or an electric chemical plant). Boiler (chemical fuel) + steam engine or heat exchanger + `obsidiax-turbine` all pass surface conditions, but each needs that water.
- No electricity needed for red science: `obsidiax-ice-foundry` (burner, obsidian cubes; from `obsidiax-welcome`) has `crafting`, `chemistry`, `cryogenics`, `obsidiax-ice`, `obsidiax-or-hand`, so it makes gears and `automation-science-pack`. The `obsidiax-foundry` has only `metallurgy`, `obsidiax`, `smelting`. Cubes are makeable from the `*-bacteria-basic` recipes on. Both foundries freeze away from heat.
- Red science (`test planets`, cube fuel, 2026-12-09): with only the kit and `obsidiax-welcome`, the goal unlocked the cube recipes by action, smelted plates in a warm foundry from the starter chest and burned the cubes in ice foundries. It reached 0.083/s in about 12 game minutes.
- When wild iron trees run out, the goal can add a farm for iron-rock-bacteria. The engineer carries the harvest and can supply new seeds from lava in an ice foundry (`planets/midrun-exhaust`, `planets/seed-loop`).
- Evidence: Obsidiax `control.lua:300–417,526–599`, `prototypes/*`, `technology.lua:327–535`; `cr-commons/common.lua`.

### Fulgora: mine a vault, hand-recycle scrap, then a recycler for green circuits
Verified at runtime on 2.1.25 + APS 1.2.7 (`test planets`, playerless world, 2026-12-08), except where it says data.
- Ground: scrap is the only patch (hand-minable); `fulgoran-ruin-vault` near spawn; heavy-oil ocean, no water, trees or fish. Ruins, big rocks and fulgurite give parts, stone, holmium ore (data).
- Start: nothing researched. Enabled recipes include burner drill and inserter, stone furnace, belt, gear, iron stick, plates, brick, chests, `lightning-rod` and `medium-electric-pole`. The engineer gets no kit; a player gets APS's crash site items (data, `control.lua:78,174`).
- `recycling` = mine the vault: unlocks the recycler, `scrap-recycling` (categories recycling + hand-crafting) and the hidden `X-recycling` recipes (recycling only: a recycler, never by hand).
- Scrap (0.2 s) gives at most one: gear 20%, solid fuel 7%, concrete 6%, ice 5%, steel/battery/stone 4%, red circuit/cable 3%, blue circuit 2%, LDS/holmium ore 1%, else nothing.
- Recycler: 20 steel, 40 gears, 6 blue circuits, 20 concrete; 2x4, 180 kW.
- Power: `lightning-rod` (8 steel, 12 cable, 4 brick; efficiency 0.2, 500 MJ buffer, data) from the start; `accumulator` (5 batteries, 2 iron plates) comes with `battery`, but its iron plates need a recycler. Natural attractors have no buffer. Day 10800 ticks, solar 20%.
- Lightning, measured (a 180 kW recycler kept fed, 8 days): it strikes only at night. Share of the whole day running: 1 rod 6% (about 9 blue circuits a day), 2 rods 7%, 1 rod + 1 accumulator 22%, + 2 accumulators 34%.
- Recycler output: the first product drops on the ground in front, the rest stays in the machine.
- Single recycler: the engineer feeds it by hand in batches and carries products to a chest. It collects five minutes of the requested rate (1–100 items), not a sustained rate. Examples: green circuits from blue circuits, iron plates from gears.
- Sorting cell (`test planets`, `sorting-cell` and `sorting-science`): the plain inserter has five filter slots, chests have none. The first recycler drops products into a buffer chest. Filtered inserters send gears to a chest or a red-science assembler, low-density structures to a second recycler for copper plates and the rest to overflow. With simulated lightning on 2026-12-10 the cell gave 5–6 copper plates and 25–28 gears in 3.7 game minutes; the assembler made 5 packs.
- A drill can feed the input chest at a scrap patch. Otherwise the engineer brings scrap by hand. The goal reports a lower rate when lightning limits power: with two accumulators, about 0.0189 copper plates/s with a drill sharing the power, or 0.0425/s with hand delivery (`planets/sorting-drill`).
- Keep-busy does the path by itself (`salvage.lua`; one run from a fresh start, nothing granted): `electronics` at tick 15,700, `automation` at 82,400.
- Research: after the vault, 5 each of steel, concrete, battery, red circuit, blue circuit, LDS (all by hand recycling; keep-busy does them). Then `electronics` = 5 green circuits, which only a recycler gives (1 blue circuit -> 5 green; verified it credits the trigger) -> `automation-science-pack` = craft a lab (10 green, 10 gears, 4 belts; iron plates from recycled gears) -> `automation` = 10 red packs (copper plates from recycled LDS: 5 each).
- Fluids (data): offshore pumps draw heavy oil; ice -> water in a chemical plant (`automation-2` under APS). Steam power is late (50 red + 50 green). No coal, crude or uranium.
- Evidence: APS `planets/fulgora.lua`; `space-age/prototypes/recipe.lua:2116-2153`, `base-data-updates.lua:911-932`; `recycler/{data,recycling}.lua`.

## 2. Tips and Tricks
Title key `tips-and-tricks-item-name.<id>`, body `tips-and-tricks-item-description.<id>`.

| Planet | Tip ids | Source |
|---|---|---|
| Nauvis | none planet-specific; shared base tips (`entity-transfers`, `burner-inserter-refueling`, `electric-network`, ...) | `base/prototypes/tips-and-tricks.lua` |
| Gleba | `gleba-briefing`, `agriculture`, `spoilables`, `spoilables-result`, `spoilables-research` | `space-age/prototypes/tips-and-tricks.lua` |
| Lignumis | `lignumis-briefing`, `lignumis-burner-agriculture`, `lignumis-noise`, `lignumis-steam`, `lignumis-escaping` | Lignumis `prototypes/tips-and-tricks.lua` |
| Obsidiax | none of its own; our compat pack adds six (`ai-engineer-obsidiax-*`) | `mod/scripts/compat/obsidiax.lua` |
| Fulgora | `fulgora-briefing`, `lightning-mechanics` | `space-age/prototypes/tips-and-tricks.lua:12–50` |

## 3. Any Planet Start
Startup string setting `aps-planet`: `none` (default), `vulcanus`, `fulgora`, `gleba`; mods add more (`obsidiax` via `APS.add_choice`).

| Test | `aps-planet` | Notes |
|---|---|---|
| Nauvis | `none` | |
| Gleba | `gleba` | built in |
| Lignumis | `none` | Lignumis overrides the start (`scripts/init-new.lua:64–75`); a non-`none` value sets the escape destination. Keep Lignumis out of other fixtures. |
| Obsidiax | `obsidiax` | |
| Fulgora | `fulgora` | built in |

A non-`none` choice loads that planet's compat edits, unlocks the start location and locks Nauvis behind `planet-discovery-nauvis`. APS suppresses the freeplay intro and on the first player's creation creates the surface, moves the player and recreates the crash site.

## 4. Startup setting in a headless test
No CLI flag sets a startup mod setting. Write `mod-settings.dat` in the test's `--mod-directory` before `--create`:

```text
file = LE16(major) LE16(minor) LE16(patch) LE16(developer) 00
     + dict([("startup", dict([("aps-planet", dict([("value", str(planet))]))])),
             ("runtime-global", dict([])), ("runtime-per-user", dict([]))])
dict(pairs) = 05 00 LE32(n) + concat(text(key) + value)
str(s)      = 03 00 text(s)
text(s)     = 00 length(n) bytes      # length: U8 if < 255 else FF LE32
```
Header for 2.1.25: `02 00 01 00 19 00 0a 00 00`. No checksum. Sources: wiki.factorio.com Mod_settings_file_format, Property_tree. The harness does this in `rust/crates/xtask/src/server.rs` (encoder: `engineer-core/src/modsettings.rs`) after writing `mod-list.json`, and reads the settings back from the running game.

## 5. Reproducing starts headlessly
- `--create` fires no `on_player_created`; APS's surface move and Obsidiax's first-visit setup don't run.
- `test_spawn` in `net/bridge_test_ops.lua` fails for a missing named surface and reports the surface it used. `start_planet` (`rust/crates/xtask/src/planets.rs`) checks the planet.
- Playerless fixtures (`start_planet`): create the planet surface (`game.planets[x].create_surface()`), generate chunks. Gleba/Fulgora work this way (the starter vault on Fulgora is asserted). Lignumis creates its surface in `on_init`. Obsidiax also needs `planet-discovery-obsidiax`, the rock plants, the chest at (4,10) and the frozen dark start (`control.lua:300–417,526–559`).
- Check tile fluids and real mining products against the world profile, not just its summary.
