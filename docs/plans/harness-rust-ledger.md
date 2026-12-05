# Parity ledger: the Factorio harness, eval and repo tools in Rust

Companion of [harness-rust.md](harness-rust.md). One row per thing the TypeScript tooling does; a row is closed only when the Rust command ran the same scenario under the same lock and the result was compared (see "Per-suite parity" in the plan). Nothing is "passed" here unless it ran.

- **Pinned revision for baselines:** `f0cf384` (main, mod and app 0.2.44; `scripts/` unchanged since). Bun 1.4.5 comparison run (package.json pins @types/bun 1.3.6), Factorio 2.1.25 (Steam flatpak, `FACTORIO_BINARY` discovered), the planet mods of the owner's mods folder (read only: their zips are symlinked into the scratch folder, nothing is installed into it).
- **Run rules (both versions):** one at a time under `flock /tmp/claude-1000/factorio-tests.lock`; Factorio under `systemd-run --user --scope -q -p MemoryMax=4G` + `nice -n 19` (Bun runs wrapped by hand; `cargo xtask` wraps the game itself and takes the same lock itself, or honours `FACTORIO_TESTS_LOCK_HELD=1` when an outer `flock` already holds it); builds `-j 2`, `cargo test -- --test-threads=1`, cargo steps `MemoryMax=2G`, `MemorySwapMax=0`.
- **Status words:** `passed` / `failed` / `blocked` / `not run (pending)`. "Paired" means TS then Rust in this order on the same host. Wall times are informative, not limits.

## 1. Commands

| Old command (package.json or file) | Rust command | State |
|---|---|---|
| `bun run check` = `check:version` + `typecheck` + `bun test scripts/lib` | `cargo xtask check` = version script + `cargo fmt --all -- --check` + `cargo check --workspace --all-targets --locked` + `cargo test --workspace --locked -- --test-threads=1` (`check-version` alone: `cargo xtask check-version`) | **ported** (commit 2). `typecheck` and the 15 Bun unit files are not part of it: they stay with `bun run check` until commit 6/7 |
| `bun run test:<suite>` (26 aliases) + `scripts/test-soak.ts` (no alias) | `cargo xtask test <suite>` / `cargo xtask list` | table of 27 registered (commit 1); `startup`, `route`, `stash` ported (commit 2); the rest answer `not ported yet — use bun run test:<suite>` and exit 1 (never a pass) |
| `bun scripts/diag-base.ts` / `diag-lines.ts` / `diag-red.ts` / `diag-spot.ts <save> …` (no alias) | `cargo xtask diag <base\|lines\|red\|spot> <save> …` | registered; not ported (commit 4) |
| `bun run smoke:rust` (`scripts/smoke-app.ts`) | `cargo xtask smoke-app` | registered; not ported (commit 6) |
| `bun run eval:planets` (`scripts/eval-planets.ts`) | `cargo xtask eval planets` | registered; not ported (commit 6) |
| `bun run mod:package` (`scripts/package-mod.ts`) | `cargo xtask mod package` | **ported**: writes `dist/ai-engineer_<version>.zip` from `engineer-core`'s embedded zip (no second packager) after verifying its members and bytes against `mod/` + `LICENSE` and its `info.json` version. The TS packager's check against `package.json` goes with that file |
| `bun run mod:install` (`scripts/install-mod.ts`) | `ai-engineer mod install` (exists, `engineer-core/src/modinstall.rs`) | already in Rust; no xtask command and no harness use (a test world gets the zip staged in a scratch mods folder) |

`cargo xtask check` ran green on this tree under the limits (version script, fmt, `cargo check --workspace --all-targets --locked` 41 s, `cargo test --workspace --locked -- --test-threads=1` 136 s; the flaky `cli_proc` timeout test is made deterministic in 77476f8).

Env selectors and options keep their names when a suite is ported (`PLANET`, `CASE`, `SPEED`, `MINUTES`, `WALL`, `WATCH_SPEED`, `FACTORIO_BINARY`, `FACTORIO_MODS`, `TEST_ENGINEER_ID`, …). New: `XTASK_NO_LIMITS=1` (no systemd scope; for hosts without a user systemd), `XTASK_NO_FAILURE_SAVE=1`, `FACTORIO_TESTS_LOCK` (path), `FACTORIO_TESTS_LOCK_HELD=1`.

## 2. Suites (27, 11,422 lines at 0.2.44)

Columns: lines of the TS file, servers started in it (a case-per-server suite starts one per case), fixed ports (the harness moves to the next free pair when taken), env selectors read, fixtures and extra mods, TS `assert` calls / `until` waits, Rust state, baseline on the pinned revision. Prerequisite for all: a Factorio binary; `any-planet-start` and `fulgora-extended-1` (with their dependencies) in the mods folder for `startup`; the planet mods for `planets`, `planet-goals`, `outposts`, `fluid-lines`. Per-case lists, assertion groups and timeouts of an unported suite are filled in when it is ported (its commit), from the TS file it replaces: the counts here are the checklist's size.

| Suite | Lines | Servers | Ports | Env | Fixtures / mods | Asserts / waits | Rust | Baseline |
|---|---:|---:|---|---|---|---|---|---|
| `game` | 1857 | 1 | default 34398 | PERF_REPORT_ONLY, TEST_SPACE_AGE | - | 431 / 1 | bun only | not run (pending) |
| `autopilot` | 380 | 2 | default 34398 | MAX_MINUTES, SPEED, USE_BASE | - | 42 / 0 | bun only | not run (pending) |
| `goals` | 196 | 1 | 34420 | SPEED, TEST_SPACE_AGE | - | 24 / 0 | bun only | not run (pending) |
| `pollution` | 153 | 1 | 34430 | SPEED | - | 8 / 9 | bun only | not run (pending) |
| `bus` | 226 | 1 | 34430 | MAX_MINUTES, SPEED | - | 16 / 0 | bun only | not run (pending) |
| `bus-turned` | 136 | 1 | 34432 | BUS_DIR, BUS_MIRROR, MAX_MINUTES, SPEED | - | 9 / 0 | bun only | not run (pending) |
| `smelter` | 89 | 1 | 34434 | SMELTER_FRAMES | - | 7 / 0 | bun only | not run (pending) |
| `layout-dir` | 88 | 1 | 34436 | - | - | 8 / 0 | bun only | not run (pending) |
| `grow` | 160 | 1 | 34438 | - | - | 12 / 0 | bun only | not run (pending) |
| `route` | 69 | 1 | 34440 | - | - | 6 / 0 | **ported** | passed (4 s) |
| `stash` | 58 | 1 | 34450 | - | - | 2 / 0 | **ported** | passed (3 s) |
| `order` | 94 | 1 | 34460 | - | - | 9 / 0 | bun only | not run (pending) |
| `corpse` | 90 | 1 | 34440 | - | - | 13 / 4 | bun only | not run (pending) |
| `tasks` | 101 | 1 | 34460 | - | - | 17 / 8 | bun only | not run (pending) |
| `migration` | 447 | 3 | 34480, 34482, 34484 | KEEP_SAVES, MOD, OLD_REF, UPDATE_FIXTURES | fixtures/protocol-6.json | 80 / 5 | bun only | not run (pending) |
| `engineer-ids` | 239 | 2 | 34486, 34488 | - | - | 67 / 4 | bun only | not run (pending) |
| `multi-engineer` | 304 | 2 | 34490, 34492 | - | - | 54 / 7 | bun only | not run (pending) |
| `roster` | 321 | 1 | 34500 | - | - | 111 / 0 | bun only | not run (pending) |
| `models` | 158 | 1 | 34510 | - | - | 66 / 0 | bun only | not run (pending) |
| `lines` | 47 | 1 | 34490 | SPEED | - | 4 / 1 | bun only | not run (pending) |
| `lines-race` | 182 | 1 | 34446 | - | - | 21 / 0 | bun only | not run (pending) |
| `startup` | 22 | 1 | 34490 | - | -; mods any-planet-start, fulgora-extended-1 | 2 / 0 | **ported** | passed (3 s) |
| `planets` | 2152 | 2 | 34500 | PLANET | - | 303 / 4 | bun only | not run (pending) |
| `planet-goals` | 1090 | 1 | 34500 | IDLE, ITEM, MINUTES, PLANET, RATE, SPEED, WALL | - | 56 / 15 | bun only | not run (pending) |
| `outposts` | 714 | 2 | 34600, 34620 | CASE, MINUTES, PLANET, SPEED, WALL | - | 112 / 24 | bun only | not run (pending) |
| `fluid-lines` | 1989 | 4 | 34640, 34660, 34670, 34671 | BATCH_LIMIT, CASE, FIRST_BUILD, GC_MODE, MINUTES, PLANET, PLAN_DEBUG, PLAN_REPORT, SPEED, WALL | - | 240 / 44 | bun only | not run (pending) |
| `soak` | 60 | 1 | default 34398 | SOAK_MINUTES, SPEED | - | 2 / 0 | bun only | not run (pending) |

Known baseline failures/skips: none observed in the three suites run. The other 24 have no baseline yet: several are long (bus ≈ 10 min, planets and planet-goals tens of minutes, soak 30 min by default) and some are known to be intermittent (`test:autopilot`, see `test-lines-race.ts`'s header); each is recorded here with its evidence when its port starts, on an idle host, and a failure is entered as `failed`, never as a skip.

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
- **Raw vs `/sc` vs mod context:** `/sc` for setup and checks, `/sc __ai-engineer__` for `belt_route` (needs the mod's `package.loaded`), two preliminary `rcon.print("ok")` calls kept (the first Lua command only warns about achievements).
- **Timeouts:** readiness 90 s; arrival 20 × 500 ms.
- **Paired run:** TS `passed` (4 s), Rust `passed` (3 s); printed route (19 pieces, the pair at (-1.5,0.5) input and (3.5,0.5) output) byte-identical.
- **Mutation check:** the expected pair count changed to 3 fails with `[route/underground] one pair of underground belts: 2 != 3` and a failure save (`.local/failed-saves/`); the source was restored.

### `stash` (scripts/test-stash.ts, 58 lines) → `cargo xtask test stash`

- **Variants:** one world, flat grass 121×121, test engineer at (0,0) (`test_spawn`, id 0 or `TEST_ENGINEER_ID`) given 24 iron plates and ore (50 of iron/copper ore alternating) until 3 empty stacks remain; game speed 10; keep-busy on through `test_keep_busy`. Port 34450.
- **Assertion groups:** `stash/chests` (at least 3 iron chests and at least 3600 ore in them, polled once a second for up to 90 s); `stash/inventory` (at least 6 free stacks and no ore left on the engineer). Printed `before:`, `chest:` / `after:` lines kept (same key order and numbers).
- **Timeouts:** readiness 90 s; chest polling 90 × 1 s.
- **Paired run:** TS `passed` (3 s), Rust `passed` (4 s, with the outer `flock` and `FACTORIO_TESTS_LOCK_HELD=1`); `before: free 3, ore 3650`, `chest: n 3, ore 3650`, `after: free 77, ore 0` identical.

## 4. Lifecycle and helpers (scripts/factorio.ts → `xtask/src/server.rs`, `harness.rs`, `limits.rs`)

| TS behaviour | Rust | Test |
|---|---|---|
| Binary discovery (`FACTORIO_BINARY`, Windows/Steam/flatpak/macOS paths) | `factorio_binary` | live runs |
| Isolated folder `.local/test-server/<ms>-<pid>`, own `config.ini`, `mods/`, `server-settings.json` | `Server::start` | unit: failed start leaves nothing (stub binary) |
| Seed 424242 or a copied save (`save`) | same; a save is copied, never opened in place | live (seed); save path unported until `migration`/`diag` |
| Mod: copied `mod/` folder; `modDir`/`modVersion` historical overrides | the **embedded zip** staged as `ai-engineer_<version>.zip` (what a player installs, LICENSE included); `mod_dir`/`mod_version` keep the folder copy for old refs (`with_version` keeps the rest of `info.json`) | `modzip` unit tests (members, bytes, LICENSE, version, a tampered zip refused); `with_version` unit test |
| DLC on with `spaceAge` or any extra mod; `mod-list.json` order | same | `startup` live |
| Extra mods and their required dependencies from zips (`modZips`; optional `?`, `(?)`, incompatible `!`, prefixed ones skipped); symlink → hard link → copy | `mod_zips`, `required_name`, `link_zip`; `zipread` reads only the central directory and `info.json` | unit (`required_name`, zip reader); `startup` live |
| Startup settings → `mod-settings.dat` before `--create`, read back in the running game | `engineer-core` `modsettings.rs`; `startup_matches`; mismatch error shows the log tail | unit (`startup_matches`); wrong-value live case is a gap (below) |
| Loopback only: RCON `--rcon-bind 127.0.0.1:<port>`, game `--bind 127.0.0.1 --port <port-1>`; first free (TCP port, UDP port-1) pair from the asked one | `free_ports` | unit: a held TCP port and a held UDP port each skip a pair |
| Random RCON password | `uuid` v4 | - |
| Readiness: connect every 300 ms until 90 s, fail when the child exits first | same, error carries the log | unit: a server that ends at once fails immediately and leaves nothing |
| Log tail (last 40000 chars of stdout+stderr), 3000 shown on failure | `pump`, `tail_of` | unit (char boundary) |
| Watcher: join → spectator (character destroyed), game speed to `WATCH_SPEED` (default 1), remembered test speed restored on leave, watched time excluded from `until` | `watch_in_background`, `poll_until`'s `watched` clock | unit (`until` with a watched clock); the join itself is not exercised (needs a real client) |
| `until(what, seconds, check, every = 300)` | `Server::until` / `until_every`, `poll_until` | unit: value, timeout label, error passthrough, watched time |
| `keep(to)` (save, wait for the file, 3 s, copy) | `keep_save`; also called on every failed suite (`.local/failed-saves/<suite>-<unix>.zip`; `XTASK_NO_FAILURE_SAVE=1` disables) | live mutation run |
| `stop()`: stop watcher, close RCON, kill child, remove folder | `Server::stop`: abort watcher, close RCON, SIGTERM to the child's **group**, SIGKILL after 15 s, wait, remove folder; `with_server` always calls it (error, panic caught with `catch_unwind`, Ctrl-C) before the lock drops | live (no orphans seen after any run); interruption not yet exercised by a test (gap) |
| Failed creation / failed start kills what started and removes the folder | `Partial` + the same cleanup | unit (stub binaries) |
| `Game` scoping (`hello` → pairing/session/first engineer, protocol 8, retry once on `Stale pairing`/`Not your engineer`), `test_spawn`, `test_keep_busy`, `tool` | `Server::tool`, `test_spawn`, `test_keep_busy` (a small port of `scripts/lib/game.ts`'s request path; `RconGame` is used by the app-facing tests of commit 3) | `stash` live; `tool` first used in commit 3 |
| Shared lock across worktrees and Bun runs | `limits::acquire` (OS `flock`, waits and says so; no-op under `FACTORIO_TESTS_LOCK_HELD=1`) | live |
| Game limits (4G, nice 19) | `limits::limited` around the game | live |

Gaps in the lifecycle tests, to close with commit 3 (they need a fake RCON server or a real wrong world): a wrong startup value read back, a readiness timeout, interruption mid-suite, repeated start/stop in one process, a source save unchanged after a run (no suite uses `save` yet).

## 5. Other TS checks to reconcile (commit 6)

The 15 Bun unit files under `scripts/lib/test/` (`agent`, `cli`, `config`, `credentials`, `handoff-safety`, `handoff`, `mod-calls`, `mod-settings`, `protocol`, `resume`, `runner-final`, `runner-state`, `runner`, `tips`, `tools`), plus helpers `fake-cli.ts`, `fakes.ts`, `tool-catalog.ts`: each is linked to named Rust tests (or an added assertion) in that commit. `mod-settings.test.ts` is already mirrored by `engineer-core/tests/mod_settings.rs`. Baseline: `bun test scripts/lib` is part of `bun run check`; not rerun here.

## 6. Fixtures and artifacts

`scripts/fixtures/protocol-6.json`, `protocol-8.json` (used by `migration`, `engineer-ids`, `models`; moved, never regenerated, in commit 3; `UPDATE_FIXTURES=1` stays an explicit act). Artifacts written by the TS side: `.local/test-server/<ms>/` (removed on stop), `.local/eval/results.jsonl` and `.local/eval/<time>/` (eval), `dist/ai-engineer_<version>.zip` (mod package), `KEEP_SAVES` copies (migration), logs the callers redirect. Rust side adds `.local/failed-saves/`.
