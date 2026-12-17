# Parity ledger: the Factorio harness, eval and repo tools in Rust

Status: historical. The migration these pages tracked is finished (Bun and TypeScript removed 2026-12-07); the body is kept as written and is not updated. Current structure: [rust/codemap.md](../../rust/codemap.md); current commands: `rust/tools/xtask.sh list`.

> History: the migration is complete and Bun/TypeScript were removed on 2026-12-07. The `bun` commands, `scripts/*.ts` files and "pending" notes below describe the state when each entry was written; current commands are `cargo xtask` (see `cargo xtask list`).

Companion of [harness-rust.md](harness-rust.md). One row per thing the TypeScript tooling does; a row is closed only when the Rust command ran the same scenario under the same lock and the result was compared (see "Per-suite parity" in the plan). Nothing is "passed" here unless it ran.

- **Pinned revision for baselines:** `f0cf384` (main, mod and app 0.2.44; `scripts/` unchanged since). Bun 1.4.5 comparison run (package.json pins @types/bun 1.3.6), Factorio 2.1.25 (Steam flatpak, `FACTORIO_BINARY` discovered), the planet mods of the owner's mods folder (read only: their zips are symlinked into the scratch folder, nothing is installed into it).
- **Run rules (both versions):** one at a time under `flock /tmp/claude-1000/factorio-tests.lock`; Factorio under `systemd-run --user --scope -q -p MemoryMax=4G` + `nice -n 19` (Bun runs wrapped by hand with `flock`; `cargo xtask` is never wrapped in an outer `flock`: it takes the same lock itself, re-executes itself inside a 2G/no-swap/nice-19 scope and starts the game in its own 4G scope. Limits are enforced or the run is an error; `XTASK_NO_LIMITS=1` is the explicit opt-out); builds `-j 2`, `cargo test -- --test-threads=1`, cargo steps `MemoryMax=2G`, `MemorySwapMax=0`.
- **Status words:** `passed` / `failed` / `blocked` / `not run (pending)`. "Paired" means TS then Rust in this order on the same host. Wall times are informative, not limits.

## 1. Commands

| Old command (package.json or file) | Rust command | State |
|---|---|---|
| `bun run check` = `check:version` + `typecheck` + `bun test scripts/lib` | `cargo xtask check` = version script + `cargo fmt --all -- --check` + `cargo check --workspace --all-targets --locked` + `cargo test --workspace --locked -- --test-threads=1` (`check-version` alone: `cargo xtask check-version`) | **ported** (commit 2). `typecheck` and the 15 Bun unit files are not part of it: they stay with `bun run check` until commit 6/7 |
| `bun run test:<suite>` (26 aliases) + `scripts/test-soak.ts` (no alias) | `cargo xtask test <suite>` / `cargo xtask list` | table of 27 registered (commit 1); `startup`, `route`, `stash` ported (commit 2); `planets` ported-pending-parity (compiled, never run live); the rest answer `not ported yet — use bun run test:<suite>` and exit 1 (never a pass) |
| `bun scripts/diag-base.ts` / `diag-lines.ts` / `diag-red.ts` / `diag-spot.ts <save> …` (no alias) | `cargo xtask diag <base\|lines\|red\|spot> <save> …` | **ported** (commit 4): `base`, `lines`, `red`, `spot`, each on a copy of the save |
| `bun run smoke:rust` (`scripts/smoke-app.ts`) | `cargo xtask smoke-app` | **passed (paired 2026-12-07, SMOKE_FAKE_MODEL=1, both ok)**: see "`outposts` and `smoke-app`" below |
| `bun run eval:planets` (`scripts/eval-planets.ts`) | `cargo xtask eval planets` | **ported** (Rust-app mode only; same 8 scenarios, log and table as `AIE_APP=rust bun run eval:planets` on 2026-12-07; model results vary run to run; section 3, `eval planets`) |
| `bun run mod:package` (`scripts/package-mod.ts`) | `cargo xtask mod package` | **ported**: writes `dist/ai-engineer-nayfall_<version>.zip` from `engineer-core`'s embedded zip (no second packager) after verifying its members and bytes against `mod/` + `LICENSE` and its `info.json` version. The TS packager's check against `package.json` goes with that file |
| `bun run mod:install` (`scripts/install-mod.ts`) | `ai-engineer mod install` (exists, `engineer-core/src/modinstall.rs`) | already in Rust; no xtask command and no harness use (a test world gets the zip staged in a scratch mods folder) |

`cargo xtask check` ran green on this tree under the limits, twice (commit 2: 41 s check, 136 s tests; after the review fixes and commit 3: 106 s in all, including the xtask lifecycle tests; the flaky `cli_proc` timeout test is made deterministic in 77476f8).

Env selectors and options keep their names when a suite is ported (`PLANET`, `CASE`, `SPEED`, `MINUTES`, `WALL`, `WATCH_SPEED`, `FACTORIO_BINARY`, `FACTORIO_MODS`, `TEST_ENGINEER_ID`, …). New: `XTASK_NO_LIMITS=1` (explicit opt-out of the systemd scopes), `XTASK_NO_FAILURE_SAVE=1`, `FACTORIO_TESTS_LOCK` (path), `XTASK_BREAK=<case id>[,…]` together with `XTASK_BREAK_OK=1` (turns the named cases' expectations around, to see a failure reported under its own label; a bare `XTASK_BREAK` is refused so an exported value can't fail later runs). `FACTORIO_TESTS_LOCK_HELD` is gone: one locking layer.

## 2. Suites (27, 11,422 lines at 0.2.44)

Columns: lines of the TS file, servers started in it (a case-per-server suite starts one per case), fixed ports (the harness moves to the next free pair when taken), env selectors read, fixtures and extra mods, TS `assert` calls / `until` waits, Rust state, baseline on the pinned revision. Prerequisite for all: a Factorio binary; `any-planet-start` and `fulgora-extended-1` (with their dependencies) in the mods folder for `startup`; the planet mods for `planets`, `planet-goals`, `outposts`, `fluid-lines`. Per-case lists, assertion groups and timeouts of an unported suite are filled in when it is ported (its commit), from the TS file it replaces: the counts here are the checklist's size.

| Suite | Lines | Servers | Ports | Env | Fixtures / mods | Asserts / waits | Rust | Baseline |
|---|---:|---:|---|---|---|---|---|---|
| `game` | 1857 | 1 | default 34398 | PERF_REPORT_ONLY, TEST_SPACE_AGE | - | 431 / 1 | **ported** (whole suite as one, `game-agent` is its end) | TS passed (696 s, 697 s with `PERF_REPORT_ONLY=1`) |
| `autopilot` | 380 | 2 | default 34398 | MAX_MINUTES, SPEED, USE_BASE | - | 42 / 0 | **ported** | TS passed (206 s) |
| `goals` | 196 | 1 | 34420 | SPEED, TEST_SPACE_AGE | - | 24 / 0 | **ported** | TS passed (51 s) |
| `pollution` | 153 | 1 | 34430 | SPEED | - | 8 / 9 | **ported** | TS passed (54 s) |
| `bus` | 226 | 1 | 34430 | MAX_MINUTES, SPEED | - | 16 / 0 | **ported** | TS passed (137 s) |
| `bus-turned` | 136 | 1 | 34432 | BUS_DIR, BUS_MIRROR, MAX_MINUTES, SPEED | - | 9 / 0 | **ported** | TS passed (90 s) |
| `smelter` | 89 | 1 | 34434 | SMELTER_FRAMES | - | 7 / 0 | **ported** | TS passed (53 s) |
| `layout-dir` | 88 | 1 | 34436 | - | - | 8 / 0 | **ported** | TS passed (14 s) |
| `grow` | 160 | 1 | 34438 | - | - | 12 / 0 | **ported** | TS passed (80 s) |
| `route` | 69 | 1 | 34440 | - | - | 6 / 0 | **ported** | passed (4 s) |
| `stash` | 58 | 1 | 34450 | - | - | 2 / 0 | **ported** | passed (3 s) |
| `order` | 94 | 1 | 34460 | - | - | 9 / 0 | **ported** | TS passed (92 s) |
| `corpse` | 90 | 1 | 34440 | - | - | 13 / 4 | **ported** | TS passed (17 s) |
| `tasks` | 101 | 1 | 34460 | - | - | 17 / 8 | **ported** | TS passed (25 s) |
| `migration` | 447 | 3 | 34480, 34482, 34484 | KEEP_SAVES, MOD, OLD_REF, UPDATE_FIXTURES | rust/crates/xtask/fixtures/protocol-6.json | 80 / 5 | **ported** (+ `MOD=old`) | TS passed (45 s; `MOD=old` 42 s) |
| `engineer-ids` | 239 | 2 | 34486, 34488 | - | - | 67 / 4 | **ported** | TS passed (16 s) |
| `multi-engineer` | 304 | 2 | 34490, 34492 | - | - | 54 / 7 | **ported** | TS passed (30 s) |
| `roster` | 321 | 1 | 34500 | - | - | 111 / 0 | **ported** | TS passed (5 s) |
| `models` | 158 | 1 | 34510 | - | - | 66 / 0 | **ported** | TS passed (4 s) |
| `lines` | 47 | 1 | 34490 | SPEED | - | 4 / 1 | **ported** | TS passed (12 s) |
| `lines-race` | 182 | 1 | 34446 | - | - | 21 / 0 | **ported** | TS passed (133 s) |
| `startup` | 22 | 1 | 34490 | - | -; mods any-planet-start, fulgora-extended-1 | 2 / 0 | **ported** | passed (3 s) |
| `planets` | 2383 (0.2.54) | 1 per case + 1 (`gleba` again) | 34500 | PLANET | -; any-planet-start, gleba-reborn, lignumis, obsidiax, fulgora-extended-1 | 334 / 4 | **passed (paired 2026-12-07)** | passed: TS and Rust 7/7, 158 check lines identical but 4 world-random values |
| `planet-goals` | 1090 | 1 per run (30) | 34500 | IDLE, ITEM, MINUTES, PLANET, RATE, SPEED, WALL | planet mods | 56 / 15 | **passed for PLANET=lignumis (paired 2026-12-07)** | lignumis: TS and Rust 5/5, same final states, times within 0.4 game min; other planets not paired |
| `outposts` | 714 | 2 | 34600, 34620 | CASE, MINUTES, PLANET, SPEED, WALL | - | 112 / 24 | **passed (paired 2026-12-07)** | Rust 17/17; TS 15/17 (diagonal: one planner call 7.4 ms against 6; scrap: drill sampled unpowered after 0.97/s measured), both timing/sampling |
| `fluid-lines` | 1989 | 4 | 34640, 34660, 34670, 34671 | BATCH_LIMIT, CASE, FIRST_BUILD, GC_MODE, MINUTES, PLANET, PLAN_DEBUG, PLAN_REPORT, SPEED, WALL | - | 240 / 44 | **passed (paired 2026-12-07)** (§8) | 31 of 34 cases equal; the other 3 differ only in planner timings or one balance sample; rerun of those 3: Rust 3/3, TS failed advanced-oil-row and row-many on timing with identical data |
| `soak` | 60 | 1 | default 34398 | SOAK_MINUTES, SPEED | - | 2 / 0 | **ported** | TS passed (604 s) (`SOAK_MINUTES=10`) |

Known baseline failures/skips: none observed in the 23 suites run (`game` took 696 s). The other 4 (`planets`, `planet-goals`, `outposts`, `fluid-lines`) have no baseline yet: several are long (bus ≈ 10 min, planets and planet-goals tens of minutes, soak 30 min by default) and some are known to be intermittent (`test:autopilot`, see `test-lines-race.ts`'s header); each is recorded here with its evidence when its port starts, on an idle host, and a failure is entered as `failed`, never as a skip.

## 3. Ported suites in detail

### `startup` (scripts/test-startup.ts, 22 lines) → `cargo xtask test startup`

- **Variants/cases:** one world. Mods `any-planet-start` + `fulgora-extended-1` (and what they require, resolved from each zip's `info.json`), startup setting `aps-planet=fulgora` written to `mod-settings.dat` before `--create`; DLC on because mods are given. Port 34490 (first free pair at or after it).
- **Fixtures/prerequisites:** the two zips (and their required mods) in `FACTORIO_MODS` or the default mods folder (read only, symlinked); `data/base/info.json` of the game for the settings version.
- **Assertion groups → Rust case ids:** `startup/settings` (the game reads `aps-planet` back as `fulgora`, after the harness's own read-back of every startup setting at server start); `startup/mods` (`fulgora-extended-1`, `any-planet-start`, `recycler` all in `script.active_mods`, none `nil`). Printed line `fulgora-extended-1, any-planet-start, recycler: <versions>` kept.
- **Timeouts:** server readiness 90 s (as TS); no other.
- **Artifacts:** none kept (world folder removed on stop).
- **Paired run (this host):** TS `passed` (3 s), Rust `passed` (3 s); printed versions identical (`1.0.0 1.2.7 2.1.25`).

### `route` (scripts/test-route.ts, 69 lines) → `cargo xtask test route`

- **Variants:** one world (default seed 424242, base game), flat grass 161×161 by script, a wall of 91 belts at x=0.5 with two columns of wooden chests (x=1.5, 2.5). `belt_route` from (-10,0) east to (12,0) called through the mod's Lua context twice: without and with underground belts. Port 34440.
- **Assertion groups:** `route/no-underground` (no route without undergrounds; the `why` text printed); `route/underground` (a route exists, else its `why`; exactly two `underground-belt` pieces; their `belt_type`s are `input`, `output`; the pair's x straddles the wall: first < 0.5, second > 2.5); `route/carries-ore` (the route built from the JSON the mod returned, one iron ore inserted at the start, game speed 10, polled 20 × 500 ms until a belt at (12.5,0.5) holds it).
- **Raw vs `/sc` vs mod context:** `/sc` for setup and checks, `/sc __ai-engineer-nayfall__` for `belt_route` (needs the mod's `package.loaded`), two preliminary `rcon.print("ok")` calls kept (the first Lua command only warns about achievements).
- **Timeouts:** readiness 90 s; arrival 20 × 500 ms.
- **Paired run:** TS `passed` (4 s), Rust `passed` (3 s); printed route (19 pieces, the pair at (-1.5,0.5) input and (3.5,0.5) output) byte-identical.
- **Mutation check:** the expected pair count changed to 3 fails with `[route/underground] one pair of underground belts: 2 != 3` and a failure save (`.local/failed-saves/`); the source was restored.

### `stash` (scripts/test-stash.ts, 58 lines) → `cargo xtask test stash`

- **Variants:** one world, flat grass 121×121, test engineer at (0,0) (`test_spawn`, id 0 or `TEST_ENGINEER_ID`) given 24 iron plates and ore (50 of iron/copper ore alternating) until 3 empty stacks remain; game speed 10; keep-busy on through `test_keep_busy`. Port 34450.
- **Assertion groups:** `stash/chests` (at least 3 iron chests and at least 3600 ore in them, polled once a second for up to 90 s); `stash/inventory` (at least 6 free stacks and no ore left on the engineer). Printed `before:`, `chest:` / `after:` lines kept (same key order and numbers).
- **Timeouts:** readiness 90 s; chest polling 90 × 1 s.
- **Paired run:** TS `passed` (3 s), Rust `passed` (4 s); `before: free 3, ore 3650`, `chest: n 3, ore 3650`, `after: free 77, ore 0` identical.

### `planets` (scripts/test-planets.ts, 2383 lines) → `cargo xtask test planets` — passed (paired)

- **State:** passed. Paired 2026-12-07 on main 3b1498d (mod 0.2.54): `bun run test:planets` then `cargo xtask test planets`, all 7 cases, both 7/7. The 158 printed check lines match except 4 values that depend on the generated world (water 46 vs 47 and 56 vs 55 tiles away, 2 vs 3 wood exported by the seed loop, the far/near foundry spots).
- **Cases:** `PLANET=a,b` of `nauvis`, `gleba`, `gleba-reborn`, `lignumis`, `obsidiax`, `fulgora`, `fulgora-ext` (default all), one new server each on 34500, then `gleba` again for the brief. Code in `xtask/src/suites/planets/`; the world setup is `xtask/src/planets.rs`.
- **Static comparison with the TS:** every Lua string, assertion message and pattern was matched between the two sources by script, in both directions. That says nothing about behaviour at run time.
- **Deliberate differences:** the tool catalog is compared with `suites/util.rs` `parity_catalog` (the checked-in fixture plus the live revisions, shared with `game`) instead of `TOOL_DEFS`; world notes come from the production `engineer_core::prompt::world_notes` instead of `agent.ts`; failure dumps are formatted differently (the tips dump is Rust `Debug`); a failed case also prints the server log tail and keeps its world, as every Rust suite does.

| TS check (in run order) | Rust (`suites/planets/`) | case id `planets/…` | `PLANET` |
|---|---|---|---|
| `factsLua, CHECKS (per case), has/fluids/noPatches/trigger/spoils/gives/seed/strom` | mod.rs `FACTS`, `check_facts` and the same-named helpers | `facts` | all |
| `checkKit / KIT / contents` | late.rs `check_kit`, advice.rs `kit_of`, `contents` | `kit` | all |
| `checkMilestones / MILESTONE_FIXTURES / FIRST_INTENT` | late.rs `check_milestones`, `MILESTONE_FIXTURES`, `first_intent` | `milestones` | all |
| `checkTips / TIPS` | mod.rs `check_tips`, `expected_tips` | `tips` | all |
| `checkCompat` | late.rs `check_compat` | `compat` | all |
| `checkPlaceholders` | mod.rs `check_placeholders` | `placeholders` | nauvis |
| `checkCategories` | mod.rs `check_categories` | `categories` | gleba-reborn |
| `checkMakeable / MAKEABLE` | mod.rs `check_makeable`, `makeable_of` | `makeable` | all |
| `checkWorld / SUMMARY / PLANTED` | world.rs `check_world`, `summary`, `planted` | `world` | all |
| `printNotes` | mod.rs `print_notes` (engineer-core `world_notes`) | `notes` | all |
| `checkNative` | peat.rs `check_native` | `native` | obsidiax, fulgora |
| `checkFuel` | peat.rs `check_fuel` | `fuel` | all |
| `checkNoFuel` | world.rs `check_no_fuel` | `no-fuel` | fulgora, fulgora-ext |
| `checkImports` | world.rs `check_imports` | `imports` | all |
| `checkOil` | world.rs `check_oil` | `oil` | gleba, gleba-reborn, fulgora, fulgora-ext |
| `checkBurnerPlan` | peat.rs `check_burner_plan` | `burner-plan` | lignumis |
| `checkStoneEffort` | lignumis.rs `check_stone_effort` | `stone-effort` | lignumis |
| `checkOutpostBlockers` | lignumis.rs `check_outpost_blockers` | `outpost-blockers` | lignumis |
| `checkPeatChest (incl. the drill's outlet)` | peat.rs `check_peat_chest` | `peat-chest` | lignumis |
| `checkPeatChestSafety` | peat.rs `check_peat_chest_safety` | `peat-safety` | lignumis |
| `checkSupplyChest` | lignumis.rs `check_supply_chest` | `supply` | lignumis |
| `checkRev` | peat.rs `check_rev` | `rev` | all |
| `checkModded` | peat.rs `check_modded` | `modded` | all |
| `checkUranium` | mod.rs `check_uranium` | `uranium` | nauvis |
| `checkAdvice` | advice.rs `check_advice` | `advice` | obsidiax, lignumis, fulgora, nauvis |
| `checkStarterChest` | advice.rs `check_starter_chest` | `starter-chest` | obsidiax |
| `checkLiquids` | advice.rs `check_liquids` | `liquids` | all |
| `checkPlanting` | advice.rs `check_planting` | `planting` | all |
| `checkColdBrief` | advice.rs `check_cold_brief` | `cold` | obsidiax, nauvis |
| `checkObsidiaxSite` | site.rs `check_obsidiax_site` | `site` | obsidiax |
| `checkLavaHeat` | site.rs `check_lava_heat` | `lava-heat` | obsidiax |
| `checkTowerPlanners` | late.rs `check_tower_planners` | `tower-planners` | gleba |
| `checkTowerSoil` | site.rs `check_tower_soil` | `tower-soil` | lignumis |
| `checkSeedLoop(world)` | lignumis.rs `check_seed_loop(w, false)` | `seed-loop` | lignumis |
| `checkSeedLoop(world, true)` | lignumis.rs `check_seed_loop(w, true)` | `seed-loop-late` | lignumis |
| `checkPlantHints` | late.rs `check_plant_hints` | `plant-hints` | gleba, nauvis |
| `checkBriefStable` | late.rs `check_brief_stable` | `brief-stable` | all |
| `checkNoSecondKit` | late.rs `check_no_second_kit` | `kit` | all |
| `checkSeedGoal` | site.rs `check_seed_goal` | `seed-goal` | obsidiax |
| `checkTriggerExec` | late.rs `check_trigger_exec` | `trigger-exec` | lignumis, fulgora, nauvis |
| `checkDelivery` | late.rs `check_delivery` | `delivery` | fulgora |
| `main loop, PLANET selector, the second `gleba` server, summary lines` | mod.rs `run`, `one` | `again` | all |

### Commit 3 suites (ported with paired runs; each has `XTASK_BREAK` evidence below)

Common to all: the Lua is copied verbatim (raw strings or `concat!` of the TS lines), RCON kinds kept apart (`/sc` = `lua`, `/sc __ai-engineer-nayfall__` = `mod_lua`, `/aie` through `Game`/`raw`), the helper apps' scoping is `xtask/src/game.rs` (a port of `scripts/lib/game.ts`'s request path, legacy-mod aware), polls and waits keep the TS cadence (`until` 300 ms; tasks/migration/ids drain events on every look), assertions are `check!`/`check_eq!`/`check_match!` with case ids (`<suite>/<group>`).

Migration's chat and status seeding: the **TS suite was vacuous there** — it wrote `storage.chat_log` / `storage.status` through a plain `/sc` (the scenario's storage, not the mod's), so its chat, status and `same_goals_and_chat` comparisons compared two empty tables and could not fail. The Rust port seeds them with `/sc __ai-engineer-nayfall__` and asserts in `migration/build` that the mod's storage really holds the 4 + 2 chat lines and both statuses before they are compared; it passes in both modes (current mod loading the 0.2.40 save, and `MOD=old`). The TS file is left as it was (it is deleted at the cutover); the Rust run is the stronger check.

| Suite | Rust case ids (assertion groups) | Servers / ports | Waits and budgets | Artifacts | Paired run (TS then Rust, this host, Factorio 2.1.25) |
|---|---|---|---|---|---|
| `tasks` (test-tasks.ts, 101) | `tasks/done` `order` `no-job-done` `listed` · `failure-reason` `failure-pauses` `paused-idle` · `direct-starts` `interrupted-waits` · `stop-pauses` `stopped-waits` `cancelled` `order-before-moving` `clear-works` `clear-cancels` `ids-grow` | 1 / 34460 | queue_done 60 s, failure 30 s, resume 30 s, starts 20 s, direct job 30 s, resumed walk 90 s; 2 s sleep while paused | none | passed 25 s / passed 26 s; the printed event sequence (`task_started task_done … queue_done task_started`) is identical |
| `models` (test-models.ts, 158) | `models/protocol` `before-publish` `default` `follow-default` `list-marks-default` `own` `select` `default-scope` `all-scope` `ack` `refusals` `mirror` `other-owner` `assign` `window` `new-engineer` `requests-wait` `unavailable` `repair` | 1 / 34510, apps mo-a/b/c | none | none | passed 4 s / passed 4 s |
| `engineer-ids` (test-engineer-ids.ts, 239) | `ids/identity` `who-is-who` `events` `ledgers` `pings` `models` `turns` `refusals` (7 scoped ops × 10 refusal shapes, plus roster/models/unpaired/hello) `overflow` `death` `monotonic` `refused-test-ops` `config-change` | 2 sequential servers in one session: 34486, then 34488 loading the kept save with `mod_version` 0.2.43 | queues 90 s, goals 240 s, game time 10 s, death 30 s | `.local/ids-save.zip` (removed on exit, also on failure) | passed 16 s / passed 17 s |
| `roster` (test-roster.ts, 321) | `roster/cap` `guest` `viewers` `bob` `revoke` `blacklist` `clear` `two-owners` `remove` `window` `film` `dead-removal` `player-removed` `window-send` `bound-controls` `hand-back` `failed-spill` `rescue` `revision` | 1 / 34500 | none (all synchronous test ops) | none | passed 5 s / passed 6 s |
| `multi-engineer` (test-multi-engineer.ts, 304) | `multi/setup` `ledgers` `areas` `outputs` `queues` `stop` `credit` `scans` `plan-surface` `privacy` `claims` `dead-plan` `survey` `starvation` `turns` `save` `reload` | 2 sequential servers in one session: 34490, then 34492 on the kept save | blocks 420 s, goals 420 s, queues 120 s, tasks 60 s, force production 120 s, walk after reload 120 s; the held-order survey under 10 ms | `.local/multi-save.zip` (removed on exit) | passed 30 s / passed 32 s; printed `goals`, `outputs`, `force's plates` (`a 25, b 4, left 1`) and the survey line identical (survey duration 0.403 vs 0.401 ms) |
| `migration` (test-migration.ts, 447) | `migration/build` `load` (identity, hello, events and cursors, models, fixture) `static` (same_static: the same engineers, kits, goals, tasks, chat, status, pings, apps, pairing, models, options, paths, turn queue, session) `goals-chat` `fixture` `again` | 3 sequential servers in one session: 34480 (0.2.40 folder from git), 34482 (save 1, current mod; `MOD=old` loads 0.2.40 as 0.2.41), 34484 (save 2 under 0.2.43; `MOD=old` 0.2.42) | task start 30 s, B's walk 120 s, A's queue 240 s, goals 360 s, death 30 s, corpse 90 s, research 30 s | `.local/old-mod/<ref>/mod` (git archive of `OLD_REF`, default `a05b0b3`, validated as a plain ref), `.local/migration-save-{1,2}.zip` (removed unless `KEEP_SAVES`), `.local/migration-before.json` | passed 45 s / passed 45 s; `MOD=old` passed 42 s / passed 43 s. The normalized protocol answers equal `rust/crates/xtask/fixtures/protocol-8.json` (`protocol-6.json` with `MOD=old`). Only difference: the printed `goal events:` list is grouped by app in Rust, in arrival order in TS |
| `game-agent` (the end of test-game.ts) | `game-agent/pairing` `wake` (the job_done event woke the AI: two requests, the wake-up names `job_done: mining iron-ore`) `world` (brief in the system prompt, no tips on Nauvis, `[World]` line on the first turn, the prompt unchanged) `inventory` | 1 / default 34398 | job wake-up 90 s | none | TS baseline is the whole `test:game` run: TS passed (696 s, whole suite). Rust `game-agent` passed 15 s on the same host; it differs from TS by design in two places: the model is a scripted `MessagesApi` driving the **production** `Agent`/`Runner`/`RconGame` over a second RCON connection (TS drove its own agent), and the tool catalog comes from the running mod (`tools` op), not a checked-in copy |

| `game` (test-game.ts 1–1822, one suite, one shared world, in the TS order) | `game/sprites` `hello` `spawn` `catalog` (the mod's `tools` op equals `tests/fixtures/tools.json`, and the Claude tools built from both are equal) `models` `grouped` `repair` `pings` `cheats` `items` `planner` `imports` `fluids` `oil` `pump` `rows` `fluids2` `fluid-line` `machine` `goals` `plan` `observe` `inventory` `give` `come` `drill` `find` `mine` `take` `craft` `place` `insert` `recipes` `orders` `research` `ghosts` `steam` `walk` `steps` `stop` `reminder` `enemies` `base` `base-timing` `items-state` | 1 / default 34398 (`TEST_SPACE_AGE` adds the DLC) | the TS timeouts kept (jobs 30-540 s, base trips 60-240 s); timing p95/longest asserted only while no other Factorio runs, `PERF_REPORT_ONLY=1` reports them | none | TS passed 697 s with `PERF_REPORT_ONLY=1` (without it TS failed at 679 s on `a stocked give/insert decision: 95th percentile under 1 ms (1.06681)`: the known host limit, same as the Rust p95 of 1.18 ms) / Rust passed 680 s with `PERF_REPORT_ONLY=1`. The printed lines agree (`starter output`, `handoff`, `task after the drills`, the receipts, the `ground stack`/magazine counts). The catalog-equals-TOOL_DEFS assertion lives in `game/catalog` (against the checked-in fixture), the agent flow is `game-agent` |

### Deliberately broken expectation per suite (`XTASK_BREAK`)

`XTASK_BREAK=<case>` (with `XTASK_BREAK_OK=1`) makes a passing check of that case fail with its label and "(broken on purpose)"; the run keeps the failure log and the failure save, stops the server and leaves nothing behind. Run on this host:

| Suite | `XTASK_BREAK` | Reported as |
|---|---|---|
| `startup` | `startup/settings` | exit 1: `[startup/settings] aps-planet read back: "fulgora" == "fulgora" (broken on purpose)` |
| `route` | `route/carries-ore` | exit 1: `[route/carries-ore] the ore reached the end of the belt (broken on purpose)` |
| `stash` | `stash/inventory` | exit 1: `[stash/inventory] the inventory has room again, with no ore in it (broken on purpose)` |
| `tasks` | `tasks/failure-pauses` | exit 1: `[tasks/failure-pauses] a failure pauses the queue: Bool(true) == Bool(true) (broken on purpose)` |
| `models` | `models/own` | exit 1: `[models/own] the first engineer: "A1: switching to prov-a two once its current turn ends." matches /(?i)A1: switching to prov-a two/ (broken on purpose)` |
| `engineer-ids` | `ids/identity` | exit 1: `[ids/identity] records carry their own id and owner: [Number(7), Number(3), Number(3), Number(7)] == [Number(7), Number(3), Number(3), Number(7)] (broken on purpose)` |
| `roster` | `roster/cap` | exit 1: `[roster/cap] second: "made|Anna · #2 · Two|31" matches /^made\|.*#2.*Two/ (broken on purpose)` |
| `multi-engineer` | `multi/ledgers` | exit 1: `[multi/ledgers]  (broken on purpose)` |
| `migration` | `migration/load` | exit 1: `[migration/load] schema 2, ids kept from the owner keys, display numbers #1, the allocator above every key in use: Object {"schema": Number(2), "next": Number(8), "e": Array [Object {"key": Number(0),` |
| `game-agent` | `game-agent/wake` | exit 1: `[game-agent/wake] the job_done event woke the AI: 2 == 2 (broken on purpose)` |

Value-level mutation (editing the expected number in the source) was done once, for `route` (`unders.len()` 2 → 3: `[route/underground] one pair of underground belts: 2 != 3`); the switch above is what repeats for every suite.

### Commit 4 suites (group A: everything but `game`'s body and the planet suites)

Same rules as commit 3 (Lua verbatim, kinds of RCON kept apart, `und`/`undefined` for JavaScript's undefined, case ids `<suite>/<group>`). TS baselines were run on an idle host one at a time under the lock (`lines`..`bus-turned` as one batch while Rust compiled alongside, which is why `lines-race` shows 133 s there against 41 s idle; the others are game-time paced and agree); each Rust run is idle, serial and under the lock.

| Suite | Rust case ids | Ports / waits | Paired run (TS then Rust, Factorio 2.1.25) |
|---|---|---|---|
| `lines` | `lines/goal` `drills` `no-carrying` | 34490; plates 600 s (every 2 s), `SPEED` 20 | passed 12 s / passed 14 s |
| `order` | `order/waits-for-drills` `long-order` `refuels` `armor` `fish` `eats` `fishing` | 34460; the order 600 s wall, fish 20 × 500 ms, fishing 60 × 500 ms | passed 92 s / passed 92 s |
| `corpse` | `corpse/tool-listing` `safe` `unsafe` `tool` `died-twice` | 34440; 60 s / 30 s / 60 s | passed 17 s / passed 17 s |
| `smelter` | `smelter/layout` `flow` (frames east and one turned; `SMELTER_FRAMES=all` for eight) | 34434; 25 s of game time a frame | passed 53 s / passed 53 s |
| `layout-dir` | `layout-dir/first` `second` | 34436 | passed 14 s / passed 14 s |
| `grow` | `grow/plan` `build` `jobs` `grew` `running` `dry-drill` | 34438; 12 + 40 + 15 + 3 s of game | passed 80 s / passed 80 s; the printed `built`, `after`, `last` counts agree |
| `pollution` | `pollution/clear` `prepare` `pause` `turrets` `edge` `keep-busy-off` | 34430; 1-10 game minutes a phase at `SPEED` 10 | passed 54 s / passed 54 s |
| `goals` | `goals/circuits` `built` `ledger` `pause` `military` `stone` `research-advisory` (`TEST_SPACE_AGE` honoured) | 34420; 20 / 30 game minutes, 150 × 2 s, 40 × 1 s | passed 51 s / passed 37 s |
| `lines-race` | `lines-race/clash` `replan` `keeps-out` `older-area` `sibling` `copper` | 34446; paused game, planning stepped by script | passed 133 s (loaded) / passed 41 s |
| `bus-turned` | `bus-turned/goal` `built` (`BUS_DIR`, `BUS_MIRROR`) | 34432; 25 game minutes a goal | passed 90 s / passed 72 s |
| `bus` | `bus/goal` `gears-off-bus` `built` `science` `mall` | 34430; 25 game minutes a goal; dumps every belt, splitter and machine of the bus on failure as TS does | passed 137 s / passed 137 s |
| `autopilot` | `autopilot/owner-request` `base` `coal-loop` `power` `science` `room` `research` `coal-belt` `green` `ore-lines` `bus-science` `power-growth` `turrets` `boilers` `wakes` `regressions` | default port; 15 game minutes for the base, 20 for a stall, 150 in all | passed 206 s / passed 184 s |
| `soak` | `soak/samples` `leak` | default port; `SOAK_MINUTES` 30 by default; run at 10 first (604 s / 603 s), then at the 30-minute default | passed 604 s / passed 603 s at 10 minutes; passed 1803 s (heap 3815 -> 5049 kb, entities 1445 -> 1616) / passed 1802 s (heap 3816 -> 5093 kb, entities 1460 -> 1617) at 30 |

**Diagnostics** (`cargo xtask diag base|lines|red|spot <save> …`): each runs on a copy of the save (its checksum was the same before and after), pauses the game and prints the TS commands' text. Compared on the failed `grow` world: `lines`, `red` and `spot -45 -70 6` print identical bytes; `base` differs in two live values only (an electric drill's remaining ore, 299326 vs 299327, and a furnace's input count 1 vs 2): the game runs a few ticks between RCON being ready and the pause taking effect, in both versions, so those two lines are volatile by nature and are the only ignored fields. A diagnostic has no expectations, so no `XTASK_BREAK` case.

### Deliberately broken expectation, commit 4 suites (`XTASK_BREAK`, with `XTASK_BREAK_OK=1`)

| Suite | `XTASK_BREAK` | Reported as |
|---|---|---|
| `lines` | `lines/goal` | exit 1: `[lines/goal] the goal is active: {"id":"g1","item":"iron-plate","status":"ACTIVE","origin":"player","next":"[available] build 1 stone-furnace making iron-plate (0.167/s, fed by 1 drills on the ore)","` |
| `order` | `order/long-order` | exit 1: `[order/long-order] {"id":2,"kind":"job_done","data":{"job":"making firearm-magazine for the wooden-chest","result":{"inserted":100,"item":"firearm-magazine","into":"wooden-chest","now_holds":100}},"ti` |
| `corpse` | `corpse/safe` | exit 1: `[corpse/safe] a corpse with the inventory: 1.0 == 1.0 (broken on purpose)` |
| `smelter` | `smelter/layout` | exit 1: `[smelter/layout] every part fits: {}: 0 == 0 (broken on purpose)` |
| `layout-dir` | `layout-dir/first` | exit 1: `[layout-dir/first] the ore lines were planned: null (broken on purpose)` |
| `grow` | `grow/dry-drill` | exit 1: `[grow/dry-drill] found a copper drill to run dry (broken on purpose)` |
| `pollution` | `pollution/clear` | exit 1: `[pollution/clear] no pollution reads clear: "clear: the cloud is more than 5 chunks from every nest" matches /^clear/ (broken on purpose)` |
| `goals` | `goals/circuits` | exit 1: `[goals/circuits] the circuits goal is active: String("ACTIVE") == String("ACTIVE") (broken on purpose)` |
| `lines-race` | `lines-race/clash` | exit 1: `[lines-race/clash] the finished plan is found to clash with the column reserved meanwhile: "a goal's machines went where the smelting area goes while it was planned\n" matches /goal's machines went wh` |
| `bus-turned` | `bus-turned/goal` | exit 1: `[bus-turned/goal] null: String("ACTIVE") == String("ACTIVE") (broken on purpose)` |
| `bus` | `bus/goal` | exit 1: `[bus/goal] null: String("ACTIVE") == String("ACTIVE") (broken on purpose)` |
| `autopilot` | `autopilot/base` | exit 1: `[autopilot/base] the base grew to the build order's targets (broken on purpose)` |
| `game` | `game/fluid-line` | exit 1 after 9 s: `[game/fluid-line] the route detours round the wall ({"n":15,"through":false,"boxed":true}) (broken on purpose)` |
| `soak` | `soak/samples` | exit 1: `[soak/samples] a sample a minute (4) (broken on purpose)` |

### `eval planets` (scripts/eval-planets.ts with `AIE_APP=rust`) → `cargo xtask eval planets`: ported (paired run in the table above; the notes below predate it)

- **State:** unit tests only (`eval::tests`: the app log parser on real lines, `{gps}`, the results line's keys and order, the scenario table). Never run against Factorio or a model; the paired comparison is pending.
- **Added after the port (not run yet):** `lignumis-wood-farm` now passes only once a crafted seed is back in the tower (`farm.loop.returned >= 1`), with its own 20-minute cap (`MINUTES` can only raise it). New: `nauvis-bricks-done` (stone-brick goal COMPLETE and a reply naming bricks after `woken by goal_done`), `lignumis-supply-chest` (20 peat into an empty chest, any source), `lignumis-wood-science` (wood-science-pack goal ACTIVE or COMPLETE). While a goal is ACTIVE, the wood farm and `nauvis-bricks-done` don't count as quiet. Game speed stays 1, so growth, timers and model latency keep their real relation.
- **Kept:** the 8 scenarios (messages, setup Lua, checks, `final`), `PLANET`, `SCENARIO`, `MINUTES` (15), `TURNS` (30, only reported in this mode, as in TS), `QUIET` (90), `AIE_APP_BIN`; owner settings read only with `slots = [local]`; the `/v1/models` check (5 s); a world per scenario (port 34500); the app's temporary home (`config.json` 0600, `AI_ENGINEER_NO_KEYRING=1`, provider variables removed); "Paired with" (180 × 500 ms), `test_message`, a check every 2 s; `<scenario>-app.log`, `.local/eval/results.jsonl`, the markdown table.
- **Differences:** the in-process TypeScript agent (`AIE_APP` unset) is not ported and `AIE_APP` is not read; the app binary is checked before the first world; `MINUTES`/`TURNS`/`QUIET` that aren't numbers are an error; the `/v1/models` check follows no redirect; quiet counts bytes received, so it still works once the kept log is full (200,000 bytes, TS: characters); `localApi` comes from the shared settings loader (`messages`, the default, is left out); one lock for the whole run, and a world whose start or setup fails is also kept under `.local/failed-saves/`.

### `planet-goals` (scripts/test-planet-goals.ts, 1090 lines) → `cargo xtask test planet-goals` (passed for PLANET=lignumis)

Paired 2026-12-07 with `PLANET=lignumis` (TS then Rust, main at 3b1498d): both 5/5 with the same final states (stone-brick 10 and 20/min COMPLETE, wood-science-pack 5/min ACTIVE, 6/min COMPLETE, keep-busy ACTIVE); finishing times within 0.4 game minutes. The other planets' runs are not paired yet. One world per run (`planets::start_planet`, port 34500), 30 runs in the TS order, filtered by `PLANET`, `ITEM`, `RATE`; `SPEED` 20, `MINUTES` 20 (a run's own 40/45 wins), `IDLE` 3 game minutes, `WALL` 900 s. Waits and cadences are the TS ones.

| TS | Rust (`suites/planet_goals/`) | `XTASK_BREAK` id |
|---|---|---|
| `runCase`, the run loop, per-run printout, the markdown table, env selectors | `mod.rs` (`run`, `all`, `run_case`) | `planet-goals/verdict` (the run's own `expect`) |
| `RUNS`, `KEEP_BUSY_RUNS`, `beltRun` | `cases.rs` (`runs`, `belt_run`, `keep_busy`) | |
| `Expect` closures, `plantGoal`, `farmGoal`, `pastFirst` | `cases.rs` fns over `Got` (`plant_goal`, `farm_goal`, `past_first`, …) | |
| `setup` closures, `patchFixture`, `KB_SETUP` | `cases.rs` `Setup { code, check }`, `patch_fixture`, `kb_setup` | |
| `FARM_PROBE`, `FLUID_PROBE`, `kbProbe`, `watch` closures, the `wood`/`belt`/`farmSeen` globals | `cases.rs` constants and watchers over `State` | |
| `BELT_PROBE`, `beltState`, `beltLine` (and its `fitted` block), `handMined` | `belt.rs` | `planet-goals/belt`, `planet-goals/belt-fitted` |
| `after` functions | `after.rs` `After` enum: `lignumisLine`, the farm's timed site search, `fluidUpkeep`, `manyConsumers`, `peatDrillAndScienceRate`, `blockedDedupe`, Gleba's owner goal, Fulgora's idle decision | `planet-goals/{lignumis-line,fluid-upkeep,many-consumers,peat-and-science,blocked-dedupe,owner-goal,idle-decision}` |

Differences from TS: a run that fails also ends its server as an error, so the harness prints the log tail and keeps the world in `.local/failed-saves/`; a failed assertion's text starts with its `[case id]`; the table is followed by the harness's own error exit.

## 4. Lifecycle and helpers (scripts/factorio.ts → `xtask/src/{server,cleanup,harness,limits,game,fake}.rs`)

| TS behaviour | Rust | Test |
|---|---|---|
| Binary discovery (`FACTORIO_BINARY`, Windows/Steam/flatpak/macOS paths) | `factorio_binary` | live runs |
| Isolated folder, own `config.ini`, `mods/`, `server-settings.json` | an **exclusive** `0700` folder `.local/test-server/<ms>-<pid>-<n>` (`create_dir`, never `create_dir_all` on the leaf; `.local` and `test-server` must be real directories, not links, and canonical); only that folder is ever removed (`remove_scratch` refuses a link) and removal errors are reported | `server::tests::a_scratch_folder_is_new_private_and_under_the_repository` |
| Seed 424242 or a copied save (`save`); the source save is never opened in place | same; the save is copied | `lifecycle::the_source_save_is_never_touched…` (source bytes unchanged, the kept copy is the server's saved world) |
| Mod: copied `mod/` folder; `modDir`/`modVersion` historical overrides | the **embedded zip** staged as `ai-engineer-nayfall_<version>.zip`; `mod_dir`/`mod_version` keep the folder copy for old refs (`with_version` keeps the rest of `info.json`) | `modzip` unit tests (members, bytes, LICENSE, version, a tampered zip refused); `with_version` |
| Extra mods and their required dependencies from the owner's mods folder (read only); `?`, `(?)`, `!` and prefixed dependencies skipped | `mod_zips`, `required_name`; the zips are **copied** into the scratch folder (no symlink or hard link into the owner's files) | `required_name` unit; `startup` live |
| Bounded zip reading | `zipread`: central directory ≤ 16 MB and inside the file, member sizes capped (info.json 1 MB, members 64 MB), inflate cut at the cap, lengths checked against the directory | `zipread` tests with archives that lie about sizes, and a bomb |
| Startup settings → `mod-settings.dat` before `--create`, read back in the running game | `engineer-core` `modsettings.rs`; `startup_matches`; a mismatch error carries the log tail and the run cleans up | `lifecycle::a_startup_setting_the_running_game_reports_wrongly…` (wrong value → error + nothing left; right value accepted) |
| Loopback only: `--rcon-bind 127.0.0.1:<port>`, `--bind 127.0.0.1 --port <port-1>`; first free (TCP port, UDP port-1) pair | `free_ports`; a start that dies on a taken port (**this launch's** own output says so: each launch has its own log) is retried on the next pair, up to six | `server::tests::ports_skip_a_pair…`; `lifecycle::a_taken_port_is_retried_on_the_next_pair` |
| Random RCON password | `uuid` v4; **redacted** from every log read (`Log::get/tail`, also split across chunks) and from the errors that embed it | `server::tests::the_rcon_password_never_shows_in_the_log`; `lifecycle::the_rcon_password_never_shows_in_the_retained_output` |
| Map creation | spawned under the same cleanup, with a **deadline** (`create_timeout`, default 300 s) | `lifecycle::a_failed_map_creation…`, `a_map_creation_that_hangs_is_stopped_at_its_deadline` |
| Readiness: connect every 300 ms until 90 s, fail when the child exits first | same (`boot`); error carries the redacted log | `lifecycle::a_server_that_ends_before_rcon_answers_fails_at_once`, `a_server_that_never_answers_is_stopped_at_the_readiness_deadline` |
| Log tail (last 40000 chars of stdout+stderr), 3000 shown on failure | `Log`, `tail_of` | unit (char boundary) |
| Watcher: join → spectator, game speed to `WATCH_SPEED`, test speed restored, watched time excluded from `until` | `watch_in_background`, `poll_until`'s `watched` clock | `until` with a watched clock (unit). **The join itself is not automated** (it needs a real client): check by hand with a second Factorio on `127.0.0.1:<port-1>` |
| `until(what, seconds, check, every = 300)` | `Server::until` / `until_every`, `poll_until` | unit: value, timeout label, error passthrough, watched time |
| `keep(to)` | `keep_save`: an **error** when the save wasn't written inside the wait (mtime unchanged); the copy waits until size and time have stopped changing for 2 s, goes to `<to>.partial` and is renamed only when complete (a stand-in that writes the save in two parts proves a half-written copy isn't taken); also called on every failed suite (`.local/failed-saves/<suite>-<unix>.zip`; `XTASK_NO_FAILURE_SAVE=1` disables) | `lifecycle::the_source_save_is_never_touched…` (a server that never saves → error, nothing published), `a_save_still_being_written_is_waited_for_not_copied_half_done` |
| `stop()` / teardown | **ownership from before the first spawn**: `Cleanup` takes over the `Child` handle of every process it is given (the starter doesn't keep it, so an interruption can't lose it), the background tasks (the watcher, aborted and joined) and the scratch folder. A group is only ever signalled **while its leader is unreaped** (an unreaped leader, alive or zombie, keeps the id from being reused): SIGTERM to the group, the leader waited for *without reaping it* (`waitid(WNOWAIT)`), SIGKILL to what remains (a leader that ignored TERM, descendants that outlived it), then the leader is reaped and the group is only *waited on* (`kill(-pgid, 0)`, which sends nothing) until empty. A leader already reaped is never signalled; `Drop` is a last resort under the same rule. `Cleanup::finish` does this for everything still owned and removes the folder, reporting every failure | `lifecycle::repeated_start_and_stop_leave_nothing_and_a_descendant_does_not_outlive_its_leader` (a TERM-ignoring helper, three rounds, ports free again); a mutation that removed the SIGKILL step made this test fail |
| Interruption (Ctrl-C), panic, early error | `with_session_until`/`with_server_until`: the lock first, the whole session (start, teardown and the moments between two servers included) inside one `select!` against the interruption and one `catch_unwind` boundary, a panic reported as an error; the explicit close-and-wait and every cleanup finish before the lock is dropped | `lifecycle::interruption_during_map_creation_readiness_and_the_body_leaves_nothing`, `a_panic_in_the_body_is_an_error_and_cleans_up_and_a_good_run_returns_ok` |
| `Game` scoping (`hello` → pairing/session/first engineer, protocol 8, retry once on `Stale pairing`/`Not your engineer`), test ops, `tool` | `game.rs` (one `Game` per app name over the one RCON connection); the app-facing production client (`RconGame`/`ScopedGame`) over a second connection in `game-agent` | commit 3 suites live |
| Shared lock across worktrees and Bun runs | `limits::acquire` (OS `flock`, says so when it waits; unsupported platforms are an error); **no environment bypass** | live; the lifecycle tests use their own lock file |
| Limits | the game under `systemd-run --user --scope -p MemoryMax=4G -p MemorySwapMax=0 nice -n 19`; the harness checks **the kernel's cgroup files** (`memory.max` ≤ 2G and `memory.swap.max` = 0, nearest set ancestor) and re-executes itself under a 2G/no-swap scope when they don't show it (no trusted environment flag; after the re-exec an unverifiable scope is an error, not a loop); `rust/tools/xtask.sh` is the documented entry and bounds the build too (`cargo` itself `-j 2` from the alias); cargo steps of `check` 2G. A scope that can't be started is an **error**; only `XTASK_NO_LIMITS=1` runs unbounded | live (every run shows the scoped child); the lifecycle tests also run the game stand-in in its scope |

The lifecycle tests run against `xtask __fake-factorio` (`src/fake.rs`): a stand-in that makes a "map", serves real RCON framing with the password, answers the few commands the harness sends (startup setting read-back, `game.server_save()`, `rcon.print(1)`) and can fail creation, hang, die, stay silent, report a wrong setting, refuse to save, echo the password or leave a TERM-ignoring descendant. They take about 19 s.

Parity details settled in review: JavaScript's `undefined` is told from `null` (`und`/`undefined()`), the task queue's answer must carry a task list, the production agent's system prompt must be a text block, `TEST_SPACE_AGE` is honoured, `UPDATE_FIXTURES=1` alone regenerates a fixture, `OLD_REF` is resolved to a commit id and cached by it under the session lock. Not automated, by decision: the spectator join (needs a client). Everything else in the earlier gap list is covered above.

## 5. Other TS checks to reconcile (commit 6)

The 15 Bun unit files under `scripts/lib/test/` (`agent`, `cli`, `config`, `credentials`, `handoff-safety`, `handoff`, `mod-calls`, `mod-settings`, `protocol`, `resume`, `runner-final`, `runner-state`, `runner`, `tips`, `tools`), plus helpers `fake-cli.ts`, `fakes.ts`, `tool-catalog.ts`: each is linked to named Rust tests (or an added assertion) in that commit. `mod-settings.test.ts` is already mirrored by `engineer-core/tests/mod_settings.rs`. Baseline: `bun test scripts/lib` is part of `bun run check`; not rerun here.

## 6. Fixtures and artifacts

`rust/crates/xtask/fixtures/protocol-6.json`, `protocol-8.json` (used by `migration`, `engineer-ids`, `models`; moved from `scripts/fixtures/`, never regenerated; `UPDATE_FIXTURES=1` stays an explicit act). Artifacts written by the TS side: `.local/test-server/<ms>/` (removed on stop), `.local/eval/results.jsonl` and `.local/eval/<time>/` (eval), `dist/ai-engineer-nayfall_<version>.zip` (mod package), `KEEP_SAVES` copies (migration), logs the callers redirect. Rust side adds `.local/failed-saves/`.

## 6. Commit 5 status (planet and performance matrix): stopped early, quota
- **Done on this branch:** `xtask/src/planets.rs` (scripts/planets.ts: the seven start cases with their mods and startup settings, `start_planet` on a started server, the copied Obsidiax first visit with its version guard) and `Game::tips` (the mod's `tips` op parsed with `engineer_core::tips`). They compile and are exercised by no suite yet.
- **Not ported (still `bun run test:<suite>`, answering `not ported yet` in `cargo xtask`):** `planet-goals`, `outposts`, `fluid-lines`. No TS baselines were run for them (idle-host baselines are still pending).
- **`planets`:** the old `harness-rust-wip` draft was completed against the 0.2.54 TS file; see below.
- **Intended substitution (game suite):** the catalog the mod answers is compared with the checked-in `rust/crates/engineer-core/tests/fixtures/tools.json` instead of the TS `TOOL_DEFS`; the same file is what `engineer-core`'s tests pin.

## 7. `outposts` and `smoke-app`: passed (paired)

Paired 2026-12-07 on main (mod 0.2.54). `outposts`: Rust 17/17; TS 15/17, and again on a rerun of the two: `diagonal` (the longest planner call 7.4 then 9.9 ms, limit 6) and `scrap` (sampled later, tick 8484 against 7110, when a Fulgora lightning strike had taken one of the 6 poles, so the drill read unpowered after 0.97/s was measured). Known flake for both versions: turn Fulgora's lightning off in the `scrap` fixture. `smoke-app` with `SMOKE_FAKE_MODEL=1`: both ok on every check. This supersedes section 6 for `outposts`.

### `outposts` (scripts/test-outposts.ts) → `cargo xtask test outposts` (`suites/outposts.rs`)

- **Env:** `CASE`, `PLANET` (default `nauvis,fulgora`), `SPEED` (20), `MINUTES` (30), `WALL` (900). Port 34600 per case (34620 for the reload), first free pair at or after it. `fulgora` needs `any-planet-start`.
- **Run:** one session (lock held for all cases), a fresh server per case, a failed case does not stop the rest; same `=== planet: case ===`, `passed:` / `FAILED:`, seconds and final table; exit 1 when any failed.
- **Cases (TS name = Rust fn, case id `outposts/<name>`):** `diagonal` `half` `electric` `blockers` `claims` `replaced` `output` `leak` `far` `fallback` `budget` `turnqueue` `foreignchest` `conflict` `reserve` `owner` (nauvis), `scrap` (fulgora; still `ok` with "skipped: …" when there is no scrap). The per-minute check on events is `outposts/per-second`.
- **Helpers:** `timePlanner` → `time_planner` (second longest ≤ 3 ms, longest ≤ 6), `until` → `until`/`until_stop`, `waitFor` → `wait_for`, `state`, `placesOf` → `places_of`, `fixture`, `give`, `powered`, `homeAt` → `home_at`, `startPlanet` → `planets::start_planet`.
- **Not 1:1:** a failed case also prints the server log tail and keeps its world in `.local/failed-saves/`; `turnqueue` drives the session itself (first server saved and stopped, then the second); error texts carry the case id; checks that threw a bare `TypeError` in TS on a malformed answer fail as ordinary expectations.

### `smoke-app` (scripts/smoke-app.ts, `bun run smoke:rust`) → `cargo xtask smoke-app` (`smoke.rs`)

- **Env:** `AIE_APP_BIN` / `RUST_APP_BIN`, `SMOKE_FAKE_MODEL=1`, `SMOKE_LOCAL_URL`, `SMOKE_LOCAL_KEY_FROM`. Does not build the app (`cargo build -p ai-engineer`).
- **Checks → steps:** skips (another copy on 47613, no binary; printed `SKIPPED`, exit 0 as TS) · `pairing` · `the in-game model list` · `the terminal's model list` · `a reply from the local model` · `config.json secret-free` · `credentials.json 0600`. Only fixed lines are printed.
- **Not 1:1:** takes the shared test lock and the harness limits; the fake model is a minimal loopback HTTP server in xtask; the `/v1/models` probe follows no redirects (the app's client); the binary path is single-quoted for `script -c`; the app's group gets 15 s (TS 1.5 s) after SIGTERM before SIGKILL.

## 8. `fluid-lines` (scripts/test-fluid-lines.ts) → `cargo xtask test fluid-lines`: passed (paired)

Paired 2026-12-07 on main (mod 0.2.54), all 34 cases each side: TS failed `advanced-oil` (balance: 16 of 37 samples backed up, limit 0.4), Rust failed `advanced-oil-row` (worst planner tick 4.57 ms, limit 3; same 174,955 calls and p95) and `row-many` (rebuild call 1.50 ms, limit 1.5; same counts). Rerun of the three: Rust 3/3; TS failed the two timing cases (7.44 ms; 1.69 ms) with the same data. The timing limits are sensitive to host load (load average 4 to 6 during the runs). Supersedes section 6 for this suite. Code in `xtask/src/suites/fluid_lines/`; its Lua (`lua.rs`) was extracted mechanically from the TS literals. Same selectors (`PLANET`, `CASE`, `SPEED`, `MINUTES`, `WALL`, `FIRST_BUILD`, `BATCH_LIMIT`, `GC_MODE`, `PLAN_DEBUG`, `PLAN_REPORT`), one fresh server a case (preferred port 34640, next free pair), every case run and the same result table at the end, exit 1 if any failed. Case ids (also for `XTASK_BREAK`) are `fluid-lines/<TS name>`, one per TS case, in TS order.

Differences: assertion messages carry the case id; a failed case also gets the harness's log tail and kept world; a server that fails to close fails its case (TS ignored it); the `XTASK_BREAK` unit is the whole case; the TS storage census (`&& false`, never run) is dropped; `keep` uses `keep_save` (`/server-save`); `FIELD_SETUP`'s well amount (always 0 in TS) is not a parameter; the TS `assert` on the held sample's truthiness after `until` is implied by the wait.

| TS case = Rust id suffix | Planet | What it asserts |
|---|---|---|
| `planner` | nauvis | open pond (no pipe-to-ground), dense lattice, walled solid, everything reserved; worst tick |
| `wrongbox` | nauvis | WRONG_PORT empty and filled, segment ids, right port ok |
| `saveload` | nauvis | turn queue and layout after save/load (2 servers: 34640, 34660) |
| `legacy` | nauvis | block without units/boxes/sweep |
| `reach` | nauvis | pairs at 10 not 11; router rivers 1..11 |
| `underground` | nauvis | route needs a pair, mates, WRONG_MATE, LANE_BLOCKED, MISSING_PART, OWNER_REMOVED |
| `fulgora-underground` | fulgora | Fulgora channel end to end, stolen mate, repair, owner removal |
| `desync` | nauvis | phase-2 route state equal after load (34640, 34670) |
| `gc-mode` | nauvis | generational collector taken |
| `offsets-desync` | nauvis | spot-list calls equal after load (34640, 34671) |
| `slices` | nauvis | pump mined mid-sweep; budgeted build check |
| `boxes` | nauvis | box ordinals, live fluid filters, mirrored machine |
| `neighbours` | nauvis | categories, endpoint list keys, two owners, live entities |
| `combined` | nauvis | whole tick: 3 plans + 2 diagnosed + outpost |
| `acid` | nauvis | tank outlet: shared, repair, full, gains, legacy save, event burst, port guard |
| `field` | nauvis | NO_WELL, LOW_YIELD, RATE_LIMIT, FOREIGN_WELL x2, built, decline |
| `field-reach` | nauvis | well past 256 tiles; 400 weak wells timed |
| `field-rings` | nauvis | good well beyond 65+ taken/weak ones |
| `plastic` | nauvis | chain, final stage only, EDGE_SHARED, decline |
| `advanced-oil` | nauvis | topology, 9 slots, segments, shared/repair, 5-minute balance, owner removal |
| `advanced-oil-row` | nauvis | rows of refineries and plants (its TS comment says optional, but it has no `optional` flag: runs by default in both) |
| `sulfur-far` | nauvis | long water line |
| `sulfur` | nauvis | water net beside the petroleum link |
| `concrete` | nauvis | owner suppliers, ITEM_STARVED, paced searches, unit check, NO_FUEL, INPUT_BLOCKED |
| `rate` | nauvis | per_second 0.02; both rates refused |
| `fulgora-repair` | fulgora | stale verdict, per-part repair, guard before create, foreign same-name pipe |
| `fulgora` | fulgora | goal tool end to end, parts bound |
| `row-fulgora` | fulgora | RATE_LIMIT, two plants on one header |
| `row-owners` | nauvis | two rows, branch pairs, end repair rules |
| `row-nauvis` | nauvis | branch cut/mined/rebuilt (test_built), foreign pipes, revision |
| `inserter-rate` | nauvis | whole-tick formula against the game |
| `row-many` | nauvis | chunk index, rebuild in steps, event cap, row among 30 goals |
| `row-reload` | nauvis | check restarted/reloaded mid-validation |

## 9. Timing checks under host load

The flakes of sections 7 and 8 (`outposts/diagonal`, `scrap`; `fluid-lines/advanced-oil-row`, `row-many`; `game/timing`) are handled by `xtask/src/timing.rs`, rule in [performance.md](../performance.md): a failed timing check is run again (three runs) and judged on each call's minimum; limits unchanged. Covered: outposts `time_planner` and the `budget` decision passes; fluid-lines `plan`, `combined` and both `row-many` index timings; the `game` suite's four `base.rs` profiles. A run with another call count than the one before is judged by itself. `row-many` now reports its timing limits apart from its functional checks. `PLAN_REPORT` and `BATCH_LIMIT` runs are not merged. Not covered (wide margins, no flake seen): the ghost job and belt site search 15 ms limits. The `scrap` lightning flake of section 7 is not a timing one and stays open. Unit-tested only; no Factorio suite run yet.

