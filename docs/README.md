# Project docs

Working documentation for this fork of AI Engineer. The current architecture is described in the codemaps, starting at [`../codemap.md`](../codemap.md); these pages cover where the project is going.

| Page | What it covers |
|---|---|
| [decisions.md](decisions.md) | Decisions already made and why, so they are not reopened by accident. |
| [roadmap.md](roadmap.md) | New tools, improvements and optimizations, with their status checked against the code. |
| [minimal-relay.md](minimal-relay.md) | Target design: the mod owns the logic, the helper becomes a thin relay. Migration steps (1-2 done, 3-6 not started). |
| [protocol-8.md](protocol-8.md) | The mod/app protocol 8: app and engineer scopes, admission errors, roster, bounded events, a model per engineer. |
| [performance.md](performance.md) | Rules for keeping Lua work from costing UPS, and how the harness checks timing. |
| [release.md](release.md) | Building, signing and publishing the Rust bundles and how the updater verifies them. No release is published yet and the update key is unset. |
| [coding-clis.md](coding-clis.md) | Playing through Claude Code, Codex or OpenCode: flags, private homes, what is checked. |
| [plans/](plans/) | One plan per feature, each with a status line at the top: [multi-engineer](plans/multi-engineer.md) (done), [fluids](plans/fluids.md) (done) and [fluids-complex](plans/fluids-complex.md) (partial), [outposts](plans/outposts.md) (commit 5 open), [belt-lines](plans/belt-lines.md), [planet-profile](plans/planet-profile.md), [planet-only-context](plans/planet-only-context.md), [keep-busy-anywhere](plans/keep-busy-anywhere.md), [use-the-base](plans/use-the-base.md), [model-picker](plans/model-picker.md), [tool-filtering](plans/tool-filtering.md) (done), [api-audit](plans/api-audit.md) (open list), [rust-app](plans/rust-app.md) (done, release open). |
| [plans/harness-rust.md](plans/harness-rust.md) | The finished move of the test harness to `cargo xtask`; its ledger, test inventory and spikes ([ledger](plans/harness-rust-ledger.md), [tests](plans/rust-app-tests.md), [spikes](plans/rust-app-spikes.md)) are historical. |
| [research/](research/) | [combat-mods.md](research/combat-mods.md) (what the game loads for the combat mods used in tests, with the dump's JSON) and [planet-starts.md](research/planet-starts.md) (first hour on each test planet). |
| [design/rust-app/](design/rust-app/README.md) | The three desktop-window designs; A with C's wizard and B's tray was built. |
| [log/](log/) | The day log kept by the orchestrator (2026-11-29). |

Code maps: [../codemap.md](../codemap.md) (architecture), [../mod/codemap.md](../mod/codemap.md), [../mod/scripts/codemap.md](../mod/scripts/codemap.md) and [../rust/codemap.md](../rust/codemap.md).

Update the page that a change touches in the same commit as the change.
