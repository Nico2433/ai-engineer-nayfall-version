# Parity ledger: the Factorio harness, eval and repo tools in Rust

Companion of [harness-rust.md](harness-rust.md). One row per thing the TypeScript tooling does; a row is closed only when the Rust command ran the same scenario under the same lock and the result was compared (see "Per-suite parity" in the plan). Nothing is "passed" here unless it ran.

- **Pinned revision for baselines:** `f0cf384` (main, mod and app 0.2.44; `scripts/` unchanged since). Bun 1.4.5 comparison run (package.json pins @types/bun 1.3.6), Factorio 2.1.25 (Steam flatpak, `FACTORIO_BINARY` discovered), the planet mods of the owner's mods folder (read only: their zips are symlinked into the scratch folder, nothing is installed into it).
- **Run rules (both versions):** one at a time under `flock /tmp/claude-1000/factorio-tests.lock`; Factorio under `systemd-run --user --scope -q -p MemoryMax=4G` + `nice -n 19` (Bun runs wrapped by hand; `cargo xtask` wraps the game itself and takes the same lock itself, or honours `FACTORIO_TESTS_LOCK_HELD=1` when an outer `flock` already holds it); builds `-j 2`, `cargo test -- --test-threads=1`, cargo steps `MemoryMax=2G`, `MemorySwapMax=0`.
- **Status words:** `passed` / `failed` / `blocked` / `not run (pending)`. "Paired" means TS then Rust in this order on the same host. Wall times are informative, not limits.

## 1. Commands

| Old command (package.json or file) | Rust command | State |
|---|---|---|
| `bun run check` = `check:version` + `typecheck` + `bun test scripts/lib` | `cargo xtask check` = version script + `cargo fmt --all -- --check` + `cargo check --workspace --all-targets --locked` + `cargo test --workspace --locked -- --test-threads=1` (`check-version` alone: `cargo xtask check-version`) | registered; ported in commit 2. `typecheck` and the 15 Bun unit files are not part of it: they stay with `bun run check` until commit 6/7 |
| `bun run test:<suite>` (26 aliases) + `scripts/test-soak.ts` (no alias) | `cargo xtask test <suite>` / `cargo xtask list` | table of 27 registered (commit 1); `startup`, `route`, `stash` are ported in commit 2; all answer `not ported yet — use bun run test:<suite>` and exit 1 (never a pass) |
| `bun scripts/diag-base.ts` / `diag-lines.ts` / `diag-red.ts` / `diag-spot.ts <save> …` (no alias) | `cargo xtask diag <base\|lines\|red\|spot> <save> …` | registered; not ported (commit 4) |
| `bun run smoke:rust` (`scripts/smoke-app.ts`) | `cargo xtask smoke-app` | registered; not ported (commit 6) |
| `bun run eval:planets` (`scripts/eval-planets.ts`) | `cargo xtask eval planets` | registered; not ported (commit 6) |
| `bun run mod:package` (`scripts/package-mod.ts`) | `cargo xtask mod package` | registered; ported in commit 2: writes `dist/ai-engineer_<version>.zip` from `engineer-core`'s embedded zip (no second packager) after verifying its members and bytes against `mod/` + `LICENSE` and its `info.json` version. The TS packager's check against `package.json` goes with that file |
| `bun run mod:install` (`scripts/install-mod.ts`) | `ai-engineer mod install` (exists, `engineer-core/src/modinstall.rs`) | already in Rust; no xtask command and no harness use (a test world gets the zip staged in a scratch mods folder) |

Env selectors and options keep their names when a suite is ported (`PLANET`, `CASE`, `SPEED`, `MINUTES`, `WALL`, `WATCH_SPEED`, `FACTORIO_BINARY`, `FACTORIO_MODS`, `TEST_ENGINEER_ID`, …). New: `XTASK_NO_LIMITS=1` (no systemd scope; for hosts without a user systemd), `XTASK_NO_FAILURE_SAVE=1`, `FACTORIO_TESTS_LOCK` (path), `FACTORIO_TESTS_LOCK_HELD=1`.

## 2. Suites (27, 11,422 lines at 0.2.44)

Columns: lines of the TS file, servers started in it (a case-per-server suite starts one per case), fixed ports (the harness moves to the next free pair when taken), env selectors read, fixtures and extra mods, TS `assert` calls / `until` waits, Rust state, TS baseline on the pinned revision. Prerequisite for all: a Factorio binary; `any-planet-start` and `fulgora-extended-1` (with their dependencies) in the mods folder for `startup`; the planet mods for `planets`, `planet-goals`, `outposts`, `fluid-lines`. Per-case lists, assertion groups and timeouts of an unported suite are filled in when it is ported (its commit), from the TS file it replaces: the counts here are the checklist's size.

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
| `route` | 69 | 1 | 34440 | - | - | 6 / 0 | bun only (Rust: commit 2) | TS passed (4 s) |
| `stash` | 58 | 1 | 34450 | - | - | 2 / 0 | bun only (Rust: commit 2) | TS passed (3 s) |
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
| `startup` | 22 | 1 | 34490 | - | -; mods any-planet-start, fulgora-extended-1 | 2 / 0 | bun only (Rust: commit 2) | TS passed (3 s) |
| `planets` | 2152 | 2 | 34500 | PLANET | - | 303 / 4 | bun only | not run (pending) |
| `planet-goals` | 1090 | 1 | 34500 | IDLE, ITEM, MINUTES, PLANET, RATE, SPEED, WALL | - | 56 / 15 | bun only | not run (pending) |
| `outposts` | 714 | 2 | 34600, 34620 | CASE, MINUTES, PLANET, SPEED, WALL | - | 112 / 24 | bun only | not run (pending) |
| `fluid-lines` | 1989 | 4 | 34640, 34660, 34670, 34671 | BATCH_LIMIT, CASE, FIRST_BUILD, GC_MODE, MINUTES, PLANET, PLAN_DEBUG, PLAN_REPORT, SPEED, WALL | - | 240 / 44 | bun only | not run (pending) |
| `soak` | 60 | 1 | default 34398 | SOAK_MINUTES, SPEED | - | 2 / 0 | bun only | not run (pending) |

Known baseline failures/skips: none observed in the three suites run. The other 24 have no baseline yet: several are long (bus ≈ 10 min, planets and planet-goals tens of minutes, soak 30 min by default) and some are known to be intermittent (`test:autopilot`, see `test-lines-race.ts`'s header); each is recorded here with its evidence when its port starts, on an idle host, and a failure is entered as `failed`, never as a skip.

## 3. Other TS checks to reconcile (commit 6)

The 15 Bun unit files under `scripts/lib/test/` (`agent`, `cli`, `config`, `credentials`, `handoff-safety`, `handoff`, `mod-calls`, `mod-settings`, `protocol`, `resume`, `runner-final`, `runner-state`, `runner`, `tips`, `tools`), plus helpers `fake-cli.ts`, `fakes.ts`, `tool-catalog.ts`: each is linked to named Rust tests (or an added assertion) in that commit. `mod-settings.test.ts` is already mirrored by `engineer-core/tests/mod_settings.rs`. Baseline: `bun test scripts/lib` is part of `bun run check`; not rerun here.

## 4. Fixtures and artifacts

`scripts/fixtures/protocol-6.json`, `protocol-8.json` (used by `migration`, `engineer-ids`, `models`; moved, never regenerated, in commit 3; `UPDATE_FIXTURES=1` stays an explicit act). Artifacts written by the TS side: `.local/test-server/<ms>/` (removed on stop), `.local/eval/results.jsonl` and `.local/eval/<time>/` (eval), `dist/ai-engineer_<version>.zip` (mod package), `KEEP_SAVES` copies (migration), logs the callers redirect. Rust side adds `.local/failed-saves/`.
