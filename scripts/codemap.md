# Map of `scripts/`

## Responsibilities and requirements

TypeScript tools for installing and distributing the mod, compiling the companion application, testing Lua behavior in a real Factorio instance, and diagnosing saves. They run with **Bun**, not with Node without adaptation: they use TypeScript directly, `import.meta.dir`, and `Bun.*` APIs.

- Run the following commands from the repository root; install dependencies first with `bun install`. `package.json` declares TypeScript, Bun types, and `fflate` (ZIP), as well as the Anthropic SDK used by the application.
- Tests and diagnostics require a local Factorio executable and its data, permission to create processes/write to `.local/`, and the indicated ports to be free. The current mod manifest declares `factorio_version: "2.1"` and a dependency on `base >= 2.0.0`; use a compatible installation.
- Space Age is optional and requires its data/DLC to be available. Only `test-game.ts` and `test-goals.ts` offer the `TEST_SPACE_AGE` switch.
- These tests do not need an Anthropic key: they use deterministic actions; the agent portion of `test-game.ts` uses `FakeAPI`, not a real model call.

## Design and common flow

`factorio.ts` exports `ROOT` (the repository root), `factorioBinary()`, and `startServer({ spaceAge?, port?, save? })`. It is not a standalone test program.

1. `factorioBinary()` takes the first existing path among `FACTORIO_BINARY` and the expected Steam/Factorio locations on Windows, Steam under `$HOME` on Linux, and `/Applications/factorio.app/Contents/MacOS/factorio` on macOS. If none is found, it asks you to configure `FACTORIO_BINARY`.
2. `startServer()` creates `.local/test-server/<timestamp>/`, copies `mod/` to `mods/ai-engineer`, and generates `mod-list.json` and a configuration with isolated write data. It calculates `read-data` as `../../data` relative to the binary's directory.
3. It creates a world with seed `424242` or copies the ZIP supplied through `save`; it never loads the original file directly. It enables `base` and `ai-engineer`, and explicitly enables/disables `elevated-rails`, `quality`, and `space-age`.
4. It starts a private server on `127.0.0.1`, without LAN/public listing, user verification, or autosaving. It uses a random RCON password, RCON port `port` (default `34398`), and game port `port - 1`. It waits up to 90 seconds for a connection and retains the last 40,000 characters of output.
5. It returns `rcon`, `log()`, `keep(destination)`, and `stop()`. `keep()` requests a save, waits for the file to change, and copies the ZIP to the destination, which may be overwritten. `stop()` closes RCON, terminates the process, and deletes its temporary directory.

Consumers use `app/src/rcon` and, in many tests, `app/src/game` to send tools and collect events. `/sc` commands prepare or inspect the world; `/sc __ai-engineer__` accesses the mod's Lua state and modules. Diagnostics depend on internal structures such as `storage.engineers`, `rec.auto`, and `package.loaded`, not on a stable API.

Tests use Node assertions and normally clean up the server in `finally`; an error causes a failed exit. If startup fails before returning the server, or the process is interrupted abruptly, a process or temporary directory may remain: the helper does not guarantee cleanup in those cases.

## Complete inventory

### Installation and distribution

This reference copy contains two additional Markdown maps inside `mod/`. The installation and packaging scripts traverse that entire folder, so they would also copy those maps. To reproduce the original distribution, use the commit's version-controlled files and its `LICENSE`.

| File | Invocation | Function and effects |
| --- | --- | --- |
| `test-tasks.ts` | `bun run test:tasks` | The task queue: order, quiet completion, failure pausing, interruption and resume, stop, cancel, clear. |
| `test-migration.ts` | `bun run test:migration` | The 0.2.40 save and its migration (multi-engineer step 1-2): a save is built by 0.2.40's own mod (taken from git: `OLD_REF`, default a05b0b3) with two owners (0 and 7), each with a job, goals, pings, events, a queue for the first, shared chat, models and a request, a pairing code waiting and a walk whose path request is outstanding when the paused game is saved; it is loaded by the current mod under a newer version (so on_configuration_changed runs; `MOD=old` loads it with 0.2.40 itself, which checks the characterization) and the same engineers, kits, goals, queue, chat, pings, pairing, cursors, jobs to their ends, death/respawn/research and the normalized protocol-6 answers (`fixtures/protocol-6.json`, `UPDATE_FIXTURES=1` rewrites it) are checked; saved and loaded under yet another version, nothing changes. `KEEP_SAVES=1` keeps `.local/migration-save-*.zip`. |
| `test-engineer-ids.ts` | `bun run test:engineer-ids` | Ids are not owners: owner 3's engineer is #7 and owner 7's #3 (`test_engineer`): events, task queues, goal ledgers (the same g1 in both), pings, models, the AI's turn and death each reach the right app; ids only grow; a configuration change on that save changes nothing. |
| `test-multi-engineer.ts` | `bun run test:multi-engineer` | Three engineers of owner 7 (`test_engineer`; #11 driven by the app, the others through `tools.run`): the same goal id g1 in two ledgers building side by side (areas disjoint, no building both's own, each chest its own product), independent task queues (ids, events to the right app, a paused queue leaves the sibling's), stopping one leaves the other, two engineers asking one furnace aren't both credited its plates, decision turns and the planning turn/budget rotate fairly within 24 units, a save with pending turns loads to the same. |
| `test-corpse.ts` | `bun run test:corpse` | Corpse recovery: safe trip by itself, a worm keeps it away (one notice), the tool with and without `force`, a twice-deadly spot refused. |
| `test-planets.ts` | `bun run test:planets` | One place per start (`planets.ts`: Nauvis, Gleba, Gleba Reborn, Lignumis, Obsidiax, Fulgora, Fulgora Extended, with their mods): the game's facts, `reach.makeable`, the world op, tips, fuel, imports, `world_rev`, liquids; the mod answers `hello` and keeps its catalog among each case's mods. Lignumis also: the spoiling wait, a stone-brick goal planned without power or Nauvis, and Nauvis's own profile in that modded game. The compat packs loaded per case (`checkCompat`: Obsidiax's only on Obsidiax); Obsidiax's compat tips and lava heating for the engineer's builds (`checkLavaHeat`). |
| `test-planet-goals.ts` | `bun run test:planet-goals` | One basic goal per start, run until its expectation is met. A fluid line (`fluid_line.lua`): Obsidiax iron-rock-seed (rocks-iron-copper researched, the ice foundry, pump, pipes, burner inserter and chest given; the starter chest's obsidian cubes fuel the foundry): a pump on lava, pipes, a warm foundry, seeds in the goal's own chest, BUILD and VERIFY complete, no farm goal; then its upkeep (a pipe destroyed, named, put back, output resumed; cubes past the first batch; a full chest with no rebuild; a pipe destroyed with the chest full put back; a pipe the owner removed left alone). Fulgora solid fuel from heavy oil (pinned recipe) in a chemical plant powered by an electric energy interface fixture. Belt lines (`belt_line.lua`): Nauvis fitting fixtures (a crescent with one low tile: no compact row, partly covered drills with 2 hours of ore each not relying on the low tile; a strip with gaps and a walled block: a slot skipped; each 60/min delivered, `fed` saying fitted); Nauvis iron-plate 60/min and Lignumis stone-brick 20/min (wood-logistics researched by script; peat as fuel) COMPLETE with the fuel a minute in `fed` and the site search's worst case timed, Nauvis 120/min with its own coal drills on a feeder (a coal patch made by script beside the iron: no fuel chest, every fuel drill onto the feeder, no coal mined by hand once it runs), and BLOCKED `NO_FUEL_SITE` when no coal is within the feeder's reach; then the goal's own output chests counted over a full game minute after warm-up against the rate (tolerance: furnaces + 1), ore only on one lane and fuel only on the other, every drill dropping onto the belt, no step inserting ore into the line's furnaces, the fuel chest drained, refilled and output going on (`RATE=a,b` picks runs by rate). Lignumis stone-brick also checks the self-running burner line (drills into furnaces, burner inserters, no poles), chests holding only bricks and stray peat taken out. Farms (`farm.lua`): Obsidiax iron-rock-bacteria (obsidiax-welcome researched and the ground east of home frozen by script; tower, seeds and cubes from the failed engineer's chest) and Gleba yumako (agriculture researched, an electric energy interface by the nearest yumako soil, tower, seeds and parts given). |
| `test-outposts.ts` | `bun run test:outposts` | `mine_patch` on scripted patches (Nauvis: a diagonal built as two shifted rows into one chest with an unselected block beside it untouched; 1/s vs 0.5/s on a block, 4 vs 2 burner drills, `whole`; 6 electric drills with fewer poles than drills and a powered network; blockers NO_PATCH, UNSUPPORTED, NO_ROOM, RATE_LIMIT, NO_POWER_OR_FUEL with nothing built; Fulgora scrap; claims, replaced part, output full/drain, leaking neighbour belt, |y| = 32768, electric routing fallback, budget of two goals; turn queue through save/load, replaced fuel chest, foreign drill into the chest, other owners' reservations, owner-mined part). Each planner call is timed (under 15 ms). `PLANET=`, `CASE=`. |
| `test-fluid-lines.ts` | `bun run test:fluid-lines` | The stepped fluid-line planner and the exact port and underground pipes, one fresh server per case (`PLANET`, `CASE`): the planner on an open pond, a wall lattice, walled solid and an all-reserved map (every step timed, worst under 3 ms); a pipe to the wrong box (`WRONG_PORT`); save and load mid-planning; a legacy block; pipe-to-ground reach (10, not 11); an island across water and a belt (pair, lane, `WRONG_MATE`, `LANE_BLOCKED`, `OWNER_REMOVED`); Fulgora heavy oil: solid fuel with `per_second`, and across a channel with the engineer repairing an end. |
| `install-service.ts` | `bun run app:service [binary]` | Linux only. Writes the systemd user unit `ai-engineer.service` (running the app from this tree with the current bun's real path, or a built binary) and prints how to enable, follow and remove it. Doesn't enable anything. |
| `install-mod.ts` | `bun run mod:install` | Requires the mods directory to exist. **Recursively deletes its `ai-engineer` subdirectory**, copies `mod/` there, and creates/updates `mod-list.json` to enable it while preserving the other entries. Restart Factorio afterward. Does not create a ZIP or directly modify saves. |
| `package-mod.ts` | `bun run mod:package` | Checks that the versions in `mod/info.json` and `package.json` match; traverses all files in `mod/`, adds `LICENSE`, and creates/overwrites `dist/ai-engineer_<version>.zip`, with the internal folder required by the portal. Uses `fflate`; does not install or publish the mod. |
| `package-app.ts` | `bun run build:all` | Its `compile()` function runs `bun build --compile` on `app/src/main.ts`: Windows x64 and macOS ARM64/x64. Produces `dist/ai-engineer.exe`, `dist/ai-engineer-mac-arm64.zip`, `dist/ai-engineer-mac-intel.zip`, and `dist/SHA256SUMS.txt`. The ZIPs store `ai-engineer` with executable Unix mode `0755`; it deletes the intermediate Mac binaries. Overwrites artifacts, fails if a compilation fails, and installs nothing. |

### Integration tests

Each alias is run as `bun run <alias>`; `bun scripts/<file>.ts` can also be used. All operate in disposable worlds, not in your personal installation.

| File / alias | What it checks | RCON port |
| --- | --- | --- |
| `test-game.ts` / `test:game` | Broad tool walkthrough: catalogs, observation, goals and plans (fluid fixtures; fluid line layouts on a pond made by script: a route round a wall, the nearest shore walled off, an east-facing chemical plant's off-centre input reached by the pump's pipes, another system's pipe kept apart), inventory, mining, crafting, placement, insertion, smelting, orders, research, electricity, assembling, multiple steps, reactions to enemies, and using the base (`useTheBase`: the force-production setting off by default; a player's column and decoys outside `rec.built`; nearest-covering vs nearer partial, floors, repeated trips, an idle long inserter across a chunk edge, terminal vs bus belts, another engineer's goal area, a rewired chest and the setting switched off rechecked, get_items' intermediates, `base_surplus`; an insert into a source, partial surplus with only the rest smelted in an owned furnace, intermediates, ghosts' stock vs drills, an own drill-fed starter chest and no repeated drills, the pending handoff, a belt tile with a reserved chest, saving_plates and a gone ghost at arrival, the cache dropped when off, an old-style collection once switched on; a dense chunk timed: `base_supply.tick`'s 95th percentile under 1 ms and none over 2 ms, a decision's 95th percentile under 1 ms, `has_item_inside` printed for comparison, warm around/find/surplus printed; off: the old search). `test-autopilot.ts` takes `USE_BASE=1` (the setting on). Includes `Runner` + `Agent` with a fake API for an end-to-end flow, and the model picker's protocol (owner A/B isolation, unknown names, acknowledgement, re-pair and removal cleanup). | `34398` |
| `smoke-app.ts` / `smoke:app` | The real app (`main.ts` under `script`) from a legacy config in a temporary `AI_ENGINEER_HOME` with the keyring off: pairing, one reply from the owner's local server (requests only, key never printed), `model` on the terminal and `/ai model` in game, config.json secret-free and credentials.json 0600. Real model calls, unlike the tests above. | `34398` |
| `test-autopilot.ts` / `test:autopilot` | Autonomous `keep-busy` construction from a generated map: burner base, growth, steam power, laboratory, red and green science, and research. Checks production, layout, goals, and blockers; detects stagnation lasting 20 in-game minutes. On failure, attempts to preserve `.local/autopilot-fail.zip` for diagnosis. | `34398` |
| `test-goals.ts` / `test:goals` | With `keep-busy` disabled and artificial power, plans/builds electronic circuit and military science goals; requires actual production and checks smelting. | `34420` |
| `test-pollution.ts` / `test:pollution` | Sets pollution by chunk near an inactive nest to verify defensive preparation, research/turrets, pausing and resuming mining drills, edge exploration, and reactivation when `keep-busy` is turned off. | `34430` |
| `test-bus.ts` / `test:bus` | Feeds plate belts with infinity chests; checks the transition to the bus, removal of old endpoints, supply to subfactories, gear relocation, circuits, science reaching laboratories, and mall chests. | `34430` |
| `test-bus-turned.ts` / `test:bus-turned` | Builds circuits and red/green science alongside a rotated or mirrored bus; verifies results by quantities, not fixed coordinates. | `34432` |
| `test-smelter.ts` / `test:smelter` | Isolates `smelter_layout`: collision-free placement, underground belt pairing, power supply, and plate/coal flow in different frames. | `34434` |
| `test-layout-dir.ts` / `test:layout-dir` | Plans ore lines facing a lake; requires a dry bus area and a second plan that moves away from an added nest. Does not test full construction. | `34436` |
| `test-grow.ts` / `test:grow` | Directly executes plan jobs and `grow_smelting` jobs, simulates demand by removing plates with infinity chests, and verifies furnace/mining drill expansion and replacement of a drill with depleted copper. Does not test the engineer's physical execution of those jobs. | `34438` |
| `test-route.ts` / `test:route` | Forces a crossing of a belt barrier: without underground belts there is no route; with them there is, and ore reaches the end. | `34440` |
| `test-stash.ts` / `test:stash` | Fills nearly the entire inventory with ore and checks that `keep-busy` builds an iron chest near home and stores ore there. | `34450` |
| `test-order.ts` / `test:order` | Long order for 100 magazines (400 iron plates) without prior production: construction of three drill/furnace pairs and a coal loop, resupply while waiting, and delivery. | `34460` |

Do not run programs sharing an RCON port **or its associated game port** simultaneously.

### Diagnostics on save copies

These are invoked directly, without aliases in `package.json`. They require a ZIP compatible with the mod and an existing engineer with the expected internal state. They select a record from `storage.engineers` by traversing the table, without an explicit owner selector; with multiple engineers, do not assume which one is inspected.

| File and arguments after `bun scripts/` | Output / behavior | RCON port |
| --- | --- | --- |
| `diag-base.ts <save.zip>` | Pauses the copy and displays mining drills (status and nearby ore), furnaces (status/input), ore plan, research, inventory, and selected smelting machine. | `34456` |
| `diag-lines.ts <save.zip>` | Pauses the copy, performs `survey`, generates `lines_plan`, and advances through up to 400 batches of 20 `lines_step` calls. Writes diagnostic/planning state to the copy and prints lines, candidates, obstacles, and reasons for failure. | `34450` |
| `diag-red.ts <save.zip>` | Inspects why old red science is not removed when migrating to the bus: `keep_busy`, lanes, failures, executable goals, slots, frame, observed machines, and skipped items. Pauses the copy. | `34458` |
| `diag-spot.ts <save.zip> <x> <y> [radius]` | Pauses the copy; default radius `3`. Shows nearby non-resource entities, direction and engineer ownership, frame/slots, and planned ore or goal components in that area. | `34460` |

## Environment variables and parameters

| Variable | Consumers and meaning |
| --- | --- |
| `FACTORIO_BINARY` | `factorioBinary()`: preferred path to the executable. If it does not exist, continues searching the fallback paths. |
| `HOME` | Fallback Steam executable path on Linux. |
| `FACTORIO_MODS` | `install-mod.ts`: destination mods directory; not a path to the executable. |
| `APPDATA` | Default installation destination on Windows: `%APPDATA%/Factorio/mods`; if absent, uses `homedir()/AppData/Roaming`. On macOS it uses `~/Library/Application Support/factorio/mods`; on Linux, `~/.factorio/mods`. |
| `TEST_SPACE_AGE` | `test-game.ts`, `test-goals.ts`: any nonempty string enables the DLC (including `"0"`); leave unset to disable it. |
| `SPEED` | `test-autopilot.ts`, `test-goals.ts`, `test-pollution.ts`, `test-bus.ts`, `test-bus-turned.ts`: numeric game speed; default `10`. |
| `MAX_MINUTES` | `test-autopilot.ts`: default limit of `150` in-game minutes. `test-bus.ts` and `test-bus-turned.ts`: `25`. These are not wall-clock minutes. |
| `BUS_DIR` | `test-bus-turned.ts`: `0` north, `1` east, `2` south (default), `3` west. |
| `BUS_MIRROR` | `test-bus-turned.ts`: only `"1"` enables mirroring. |
| `SMELTER_FRAMES` | `test-smelter.ts`: `"all"` tests all eight frames (four directions, with/without mirroring); by default, tests east and a rotated frame. |

Numeric values are converted with `Number()` without general range validation. Ports are not read from the environment: each consumer fixes them through the helper's `port` option.

## How to check and build

Commands documented for later use; **no repository scripts were run when writing this map**.

- `bun run typecheck`: `tsc --noEmit`; checks `app/` and `scripts/` with the strict configuration in `tsconfig.json`, without generating JavaScript.
- `bun run test`: `bun test app`; application tests, not this folder's real Factorio tests.
- `bun run check`: combines the two above; does **not** run the `test:*` integrations.
- `bun run test:game` and the other aliases in the table run each integration separately, require Factorio, and may take considerable time. Success messages and assertions determine the result; diagnostics only print information and do not replace those tests.
- `bun run build`: compiles only the application for the current platform into `dist/ai-engineer`; does not compile the scripts or package the mod.
- `bun run build:all` and `bun run mod:package`: generate the artifacts described above; do not automatically run type checks or tests.

## Effects on installation, disk, and saves

- **Only personal installer:** `install-mod.ts`. Replaces the installed development directory and enables the mod globally in the mod list. Save any local changes in that directory before using it; it does not delete other existing ZIPs/versions or save games, although the enabled mod will load when Factorio restarts.
- **Tests:** create/modify entities, resources, inventories, research, and settings in the isolated world; some use infinite power/chests and setup commands. They do not represent a normal unassisted run and must not target a personal server.
- **Diagnostics:** start a copy of the ZIP with the repository's current `mod/`, not necessarily with the same mods/version as the original save. They may fail with incompatible saves; they pause the copy, and `diag-lines.ts` modifies its planning. They do not write back to the supplied ZIP.
- **Persistence:** normal shutdown deletes the server directory. The `.local/autopilot-fail.zip` snapshot is deliberately persistent and may overwrite a previous one. `test-game.ts` also creates an `aie-e2e-*` directory in `tmpdir()` for the agent; it does not explicitly delete it.
- **Packaging:** writes to `dist/`, without touching the installation or saves. These scripts do not upload to the portal or GitHub.
