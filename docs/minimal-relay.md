# Minimal relay

Target: the mod is the product; the helper is a thin pipe between RCON and a model provider. Status (checked against the code at 0.2.75): **in progress**. Steps 1 (protocol version, now protocol 8: [protocol-8.md](protocol-8.md)) and 2 (tool catalog) are done; steps 3-6 have not been started: validation (`tools.rs`), event text and turn policy (`runner.rs`) and the prompt (`prompt.rs`, `prompts/`) are still in the app. The relay is the Rust app's `rust/crates/engineer-core` (the former TypeScript relay's modules kept their names as `.rs` files; Bun and TypeScript are gone). Features added since the plan was written put their logic in the mod and only a little text in the app: goals and keep-busy, defense and `clear`, `memory` (the mod builds the `[Memory]` index text, poll returns it, `runner.rs` adds it to the turn), map charting, `unavailable_tools` in poll.

## Why a relay is still needed

Mods cannot reach the network. The Lua sandbox has no HTTP, sockets or file reads; `helpers.send_udp`/`recv_udp` only work with the `--enable-lua-udp` launch flag and still need a local process to talk to the model. So one process outside the game stays, and it should do as little as possible.

## Split of responsibilities

| Concern | Today | Target | Notes |
|---|---|---|---|
| RCON transport | `rust/crates/engineer-core/src/rcon.rs` (also what the harness uses) | relay | Unchanged. |
| Model requests, prompt caching, compaction, retries | `agent.rs`, `anthropic.rs`, `openai.rs`, `http.rs`, `inference.rs` | relay | Needs network. The app calls the APIs with its own HTTP client (no SDK). |
| API key, provider, Ollama URL | `config.json` | relay | **Never** in mod settings: those are stored in `mod-settings.dat` and in saves, and are synced to every player in multiplayer. |
| Conversation history | `conversations/` (per save, owner and engineer id) | relay | Kept on disk: storing it in `storage` bloats saves and ships the chat to every joining player. |
| Factorio `config.ini` RCON setup | `setup.rs` | relay | Must run while the game is closed. |
| Tool catalog (names, descriptions, JSON schemas) | `catalog.lua` (done in step 2) | mod | Mod returns full schemas from the `tools` op; `tools.lua` refuses to load if its handlers differ. The `game` suite compares them with `parity_catalog()` (`rust/crates/xtask/src/suites/util.rs`). |
| Input validation | `tools.rs` (`Catalog::validate`) | mod | Not started (step 3). Handlers already check game state; add schema checks there. |
| Job/cheat classification | `catalog.lua` flags (done in step 2) | mod | Sent as `job` / `cheat` with each tool schema. |
| System prompt, tips, personality | `agent.rs`, `prompt.rs`, `prompts/` (`head.txt`, `core.md`, `nauvis.md`; the world brief and tips come from the mod's `world` and `tips` ops) | mod | Sent once on `hello`. Must stay byte-stable between calls or the cached prefix is lost. |
| Event text (`describe_event`) | `runner.rs` | mod | Poll returns ready-to-send text. |
| Turn policy (`AUTO_TURNS`, idle nudges, routine events, resume window `RESUME_TICKS`) | `runner.rs` | mod | Poll returns `wake: true/false` and the reason. The relay just obeys. (Poll carries `keep_busy_state`/`keep_busy_reason` already, but the turn decision is still the runner's.) |
| Model-output heuristics for local models (nudges) | `agent.rs` | relay, first pass | They inspect the model's text between rounds. Move later behind a `check_reply` op only if it stays cheap. |
| Cost estimate | `config.rs` (`cost_of`) | relay | Needs the provider's usage numbers. |

## Protocol changes

- `hello` returns `protocol: <int>` (done). The relay refuses to run against a different protocol number and tells the player which side to update.
- `hello` returns `prompt` (system prompt + tips + personality) and `tools` (full schemas with `job` / `cheat` flags).
- `poll` items carry `text` (already formatted for the model) and the poll result carries `wake` and `wake_reason`.
- Existing ops (`pair`, `tool`, `say`, `status`, `log`, `test_*`) keep their shape.

## Migration order

Each step ships on its own, keeps `cargo xtask check` and `cargo xtask test game` green, and leaves the game playable.

1. **Protocol version.** Add `protocol` to `hello`; relay checks it.
2. **Tool catalog to Lua.** Done (protocol 2): schemas in `mod/scripts/net/catalog.lua`, returned by `tools`; the relay's `Catalog` builds each model's tools from that. The old lists live on in the frozen `engineer-core/tests/fixtures/tools.json`.
3. **Validation to Lua.** Not started. Port `validate` and the `steps` sub-schema checks.
4. **Event text and turn policy to Lua.** Not started. Move `describeEvent`, `ROUTINE`, `AUTO_TURNS`, idle nudge timing. Relay keeps the loop but follows `wake`.
5. **Prompt to Lua.** Not started. Move `SYSTEM_PROMPT`, `tips.md`, `personality`. Update `promptFingerprint` to hash what `hello` returns.
6. **Trim the relay.** Not started. Delete dead code, shrink `setup.rs` to RCON + provider + key (it also covers CLI backends and OpenCode sign-in today).

Expected relay after step 6: `config`, `setup`, `rcon`, `game`, the provider clients and the request half of `agent`. The desktop window, updater, credential store, CLI backends and the multi-engineer supervisor stay in the app as features of their own.

## Open questions

- Local-model heuristics: keep in the relay, or move to Lua? Decide after step 4 with real numbers.
- Lua's 200-local limit in `autopilot.lua`: new modules go in new files, not there.
