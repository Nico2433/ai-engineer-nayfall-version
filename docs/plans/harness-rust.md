# Move the Factorio harness to Rust

Status: **complete** (2026-12-07). Every suite, the diagnostics, smoke, eval, checks and mod packaging run with `cargo xtask`; Bun, TypeScript and the root `scripts/` were removed (docs/decisions.md 2026-12-07). Paired runs are in [harness-rust-ledger.md](harness-rust-ledger.md). The rest of this page is the plan as written: its `bun` commands and `*.ts` files are history. Owner decisions: the Bun app is deleted (2026-12-05); the remaining TypeScript/Bun tooling moves to Rust so Bun is no longer needed.

**Decision:** one developer-only `xtask` crate in the Rust workspace. Port the tests and diagnostics, not the deleted app: use `engineer-core` for the game protocol, model clients, agent, runner, startup settings and mod zip. Bun stays as the comparison implementation until parity is shown. No player-facing protocol or mod change.

Inventory at 0.2.44: 27 `test-*.ts` suites (11,422 lines), four `diag-*.ts`, one smoke, one eval, two mod commands, 15 Bun unit-test files. `test-soak.ts` and the diagnostics have no package alias; `package.json` alone is not the coverage inventory.

## Commands

From `rust/`, a Cargo alias in `.cargo/config.toml` for `run --locked -p xtask --`; `rust/crates/xtask` in the workspace. xtask depends on engineer-core, never the reverse; release bundles don't contain it.

| Command | Responsibility |
|---|---|
| `cargo xtask check` / `check-version` | Fast non-interactive checks; no Factorio, model, credentials or personal mods folder. |
| `cargo xtask list` / `test <suite>` | Names matching the old aliases, plus `soak`; prerequisites and selectors listed; existing case/planet/env filters kept. |
| `cargo xtask diag <base\|lines\|red\|spot> <save> …` | On a copy of the save; same coordinates, radius and output. |
| `cargo xtask smoke-app` / `eval planets` | Explicit opt-in app smoke and model eval, outside `check`. |
| `cargo xtask mod package` / `ai-engineer mod install` | The embedded zip to `dist/ai-engineer-nayfall_<version>.zip`, or installed; reuse `engineer-core/src/modinstall.rs`, no second packager. |

xtask holds `server.rs`, `planet.rs`, a small case-helper module, `suites/<name>.rs`, `diag/`, `eval/`; a static command table; plain Rust functions and assertions, no scenario DSL.

## Harness first, corpus second

- **Server lifecycle** as `scripts/factorio.ts`: binary discovery, isolated write/mod folders, copied save or seed 424242, DLC and required mods, startup settings verified in the running game, loopback-only game and RCON ports, random password, readiness deadline, bounded log tail. Use `engineer-core` `modsettings.rs`, `rcon.rs`, `game.rs`. Stage the embedded zip for ordinary suites; keep explicit historical mod-folder/version overrides. Never the personal installer for a test world.
- **Watching and teardown:** spectator join, speed restore, watcher-adjusted waits, failure-save capture; explicit close-and-wait with guards for startup errors, panic and interruption; stop watcher and children before removing folders or releasing the lock. Tests: failed creation, occupied ports, wrong startup value, timeout, interruption, repeated start/stop; no orphans, held ports or changed source save.
- **Helpers:** `lua`, mod-context `lua`, `lua_json`, `tool`, `until(label, deadline, predicate)`, `keep_save`, case-labelled assertions. Raw RCON vs `/sc` vs `/sc __ai-engineer-nayfall__` kept distinct. Lua copied verbatim (raw strings or `.lua` fixtures via `include_str!`); same return types, truthiness, units, poll cadence, error assertions and timing budgets. `RconGame` for app-facing tests; real wire and save/load checks stay real.
- **Resources:** the shared lock `/tmp/claude-1000/factorio-tests.lock` (OS-backed flock) across worktrees, Bun baseline runs, Rust suites, smoke, diag and eval, held from before map creation to child reap; never both versions at once. Limits outside Cargo: builds `-j 2`, serial tests, `MemoryMax=2G`, `MemorySwapMax=0`; Factorio runs under the 4G game budget, low priority, wall timeout. Timing suites on an idle host.

## Commits and effort (focused days for one contributor, excluding waits)

| Commit(s) | Deliverable and gate | Days |
|---|---|---:|
| 1. Inventory and baseline | Parity ledger (`docs/plans/harness-rust-ledger.md`): every command, case/variant, fixture, prerequisite, timeout, assertion group, artifact; baseline on a pinned revision with known failures/skips. xtask registered, command names, resource launcher. | 0.5-1 |
| 2. Lifecycle + first slice | Server, packaging, settings, RCON, watcher; `startup`, `route`, `stash` end to end; zip members and contents verified (incl. LICENSE); install only into a scratch mods folder. | 2-3 |
| 3. Highest-consequence regressions | `migration`, `engineer-ids`, `roster`, `multi-engineer`, `models`, `tasks`, fake-agent path of `game`; old-ref bootstrap, historical characterization, protocol-6/8 fixtures, forced version changes, second reload; fixture regeneration explicit, never a parity step. | 3-5 |
| 4. Base-game breadth | Rest of `game`, `goals`, `autopilot`, `pollution`, `bus`, `bus-turned`, `smelter`, `layout-dir`, `grow`, `order`, `corpse`, `lines`, `lines-race`, `soak`; rotated/mirrored frames, races, negative paths, long runs, failure saves; the four diag commands. | 4-7 |
| 5. Planet and performance matrix | `planets.ts` once, then `planets`, `planet-goals`, `outposts`, `fluid-lines` case by case; selectors, mod/DLC combos, rates, startup readbacks, save/reload, performance thresholds. | 4-7 |
| 6. App flows and eval | Reconcile the 15 Bun unit-test files with named Rust tests (add only missing assertions); smoke and eval as below. | 2-4 |
| 7. Cutover | Rust commands canonical, paired runs complete, clean checkout without Bun/Node verified, then TS and obsolete metadata removed. | 1-2 |

Total roughly 17-29 days of one person's focused work; paired evidence from commit 2 on.

## Agent, smoke and eval

1. **Deterministic agent flow:** offline, the Rust `FakeApi`, fake game and state store (`engineer-core/tests/common/fakes.rs`). The live `test-game` flow fakes only the model: scripted responses → production agent/runner → real RCON → disposable game. Map the Bun agent, runner, handoff, resume, CLI, credentials, mod-call, protocol and catalog assertions one by one.
2. **App smoke:** the real `ai-engineer` binary, isolated home, keyring off, a pty; the loopback fake HTTP model plus an opt-in real local model run; pairing, terminal and in-game switching, credential migration/permissions, secret-free output; running-app preflight (a skip is not a pass).
3. **Planet eval:** production Rust backend/runner with a harness observer and isolated conversation store (the subprocess mode can't see replies or calls). Capture calls/results, impossible actions, replies, requests, usage, tool payload sizes; keep selectors, limits, world predicates, JSONL, conversations, summary. Local backend by default; never a paid provider silently, never the owner's config, never start/stop the model server.

## Per-suite parity and deletion gate

TS commands stay runnable for at least one full comparison cycle after the last port. Per ledger row: old cases/assertions linked to Rust case ids; TS then Rust under the same lock with identical binary, mods, seed/save, settings, selectors, fresh folders; normalized state/outputs/save-reload compared (only documented volatile fields ignored; performance keeps its statistic and limit, borderline repeated on an idle host); a deliberately broken expectation fails with the right label; status passed/failed/blocked with evidence, no blessed goldens, widened timeouts or failures turned into skips.

`cargo xtask check` replaces `bun run check`: version consistency, `cargo fmt --all -- --check`, `cargo check --workspace --all-targets --locked`, `cargo test --workspace --locked -- --test-threads=1`, under the build limits. Live Factorio, real CLIs/providers, eval and soak stay out of the default gate. `mod/info.json` stays the version authority; in the deletion commit drop the package.json check from `rust/tools/sync-version.sh` and `engineer-core/tests/version_sync.rs`.

Move protocol fixtures before removing their old paths. Update README, CLAUDE.md, codemaps, release/test docs and CLI hints (`engineer-core/src/cli/resolve.rs`). Then remove the migrated TS scripts, `scripts/lib`, `package.json`, `bun.lock`, `tsconfig.json`, `node_modules/`. Never remove `mod/scripts/`, historical fixtures, saves or eval results. Last acceptance: a clean checkout without Bun, Node or `node_modules` runs the fast gate, produces the mod zip, a representative live suite and the fake-model app smoke with only the documented Rust commands.
