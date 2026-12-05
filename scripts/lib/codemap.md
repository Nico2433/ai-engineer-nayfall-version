# Map of `scripts/lib/`

TypeScript the real-game tests (`scripts/test-*.ts`) and the eval (`scripts/eval-planets.ts`) still need. It is what remained of the Bun helper app after the app was deleted (docs/decisions.md 2026-12-05); it is **frozen**: no new features, the Rust app is the only app and the source of truth for prompts and tools. When the harness moves to Rust (the owner's option 2) this folder goes.

| File | Responsibility |
| --- | --- |
| `game.ts` | The typed `/aie` JSON adapter (`Game`), `HARNESS_PROTOCOL` (the protocol the harness speaks, naming the engineer scope itself), `Poll`, `ToolResult`, `ModelsPayload`. Used by almost every `scripts/test-*.ts`. |
| `rcon.ts` | Source RCON client; `scripts/factorio.ts` uses it. |
| `tools.ts` | `Catalog` built from the mod's `tools` op, and input validation. |
| `tips.ts` | The `tips` op's reply parsing and text caps (`game.ts` and `test:planets`). |
| `agent.ts`, `runner.ts` | The prompt builders, history and tool loop, and the poll/turn loop; run by `test:game` (fake model) and `eval:planets` (the owner's local model). `agent.ts` reads the prompts' Markdown from `rust/crates/engineer-core/src/prompts/`. |
| `config.ts`, `credentials.ts` | Settings and OS-credential-store reading; `eval:planets` loads the owner's local-model settings read-only. |
| `cli/` | The coding-CLI driver (`backends`, `driver`, `mcp`, `proc`, `resolve`) that `agent.ts` and `config.ts` import. |
| `types.ts` | `AgentSettings`, `Backend`, `PublicProfile`, `PublicChoice`: the shapes of the deleted profile switching that `runner.ts` still names. |
| `test/` | Unit tests (`bun test scripts/lib`, in `bun run check`): agent, runner (state, final, resume), tools, tips, config, credentials, cli, handoff, protocol, mod-settings, mod-calls (every `M.x(` call in the mod's Lua has a definition). Helpers: `fakes.ts` (`FakeAPI`, `FakeGame`), `tool-catalog.ts` (a copy of `mod/scripts/catalog.lua`; `test:game` fails if they differ), `fake-cli.ts`. |
