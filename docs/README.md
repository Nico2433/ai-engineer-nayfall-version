# Project docs

Working documentation for this fork of AI Engineer. The current architecture is described in the codemaps, starting at [`../codemap.md`](../codemap.md); these pages cover where the project is going.

| Page | What it covers |
|---|---|
| [decisions.md](decisions.md) | Decisions already made and why, so they are not reopened by accident. |
| [minimal-relay.md](minimal-relay.md) | Target design: the mod owns the logic, the helper becomes a thin relay. Migration steps. |
| [performance.md](performance.md) | Rules for keeping Lua work from costing UPS once more logic lives in the mod. |
| [plans/multi-engineer.md](plans/multi-engineer.md) | Several engineers per owner: identity, roster management, access, the Rust host supervisor, gates and visual checks. |
| [protocol-8.md](protocol-8.md) | The mod/app protocol 8: app and engineer scopes, admission errors, roster, bounded events, a model per engineer. |
| [release.md](release.md) | Building and publishing the Rust bundles (Bun and TypeScript were removed, see decisions.md). |
| [plans/harness-rust.md](plans/harness-rust.md) | The finished move of the test harness to `cargo xtask`, with its parity ledger. |
| [coding-clis.md](coding-clis.md) | Playing through Claude Code, Codex or OpenCode: flags, private homes, what is checked. |
| [research/combat-mods.md](research/combat-mods.md) | What the game loads for the combat mods used in tests (enemies, turrets, vehicles, weapons). |
| [roadmap.md](roadmap.md) | New tools, improvements and optimizations, with their status. |

Update the page that a change touches in the same commit as the change.
