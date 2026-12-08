# Minimal relay

Target: the mod is the product; the helper is a thin pipe between RCON and a model provider. Status: **in progress**, steps 1 (protocol version) and 2 (tool catalog) done. The `*.ts` names below are the former TypeScript relay's; the Rust modules in `engineer-core/src/` carry the same names.

## Why a relay is still needed

Mods cannot reach the network. The Lua sandbox has no HTTP, sockets or file reads; `helpers.send_udp`/`recv_udp` only work with the `--enable-lua-udp` launch flag and still need a local process to talk to the model. So one process outside the game stays, and it should do as little as possible.

## Split of responsibilities

| Concern | Today | Target | Notes |
|---|---|---|---|
| RCON transport | `rust/crates/engineer-core/src/rcon.rs` (also what the harness uses) | relay | Unchanged. |
| Model requests, prompt caching, compaction, retries | `agent.ts` | relay | Needs network and the official SDK. |
| API key, provider, Ollama URL | `config.json` | relay | **Never** in mod settings: those are stored in `mod-settings.dat` and in saves, and are synced to every player in multiplayer. |
| Conversation history | `conversations/` | relay | Kept on disk: storing it in `storage` bloats saves and ships the chat to every joining player. |
| Factorio `config.ini` RCON setup | `setup.ts` | relay | Must run while the game is closed. |
| Tool catalog (names, descriptions, JSON schemas) | `catalog.lua` (done in step 2) | mod | Mod returns full schemas from the `tools` op; `tools.lua` refuses to load if its handlers differ. The `game` suite compares them with `parity_catalog()` (`rust/crates/xtask/src/suites/util.rs`). |
| Input validation | `tools.ts validate` | mod | Handlers already check game state; add schema checks there. |
| Job/cheat classification | `catalog.lua` flags (done in step 2) | mod | Sent as `job` / `cheat` with each tool schema. |
| System prompt, tips, personality | `agent.ts`, `prompts/` (core + planet packs, the world brief from the mod) | mod | Sent once on `hello`. Must stay byte-stable between calls or the cached prefix is lost. |
| Event text (`describeEvent`) | `runner.ts` | mod | Poll returns ready-to-send text. |
| Turn policy (`AUTO_TURNS`, idle nudges, routine events, resume window) | `runner.ts` | mod | Poll returns `wake: true/false` and the reason. The relay just obeys. |
| Model-output heuristics for local models (nudges) | `agent.ts` | relay, first pass | They inspect the model's text between rounds. Move later behind a `check_reply` op only if it stays cheap. |
| Cost estimate | `config.ts costOf` | relay | Needs the provider's usage numbers. |

## Protocol changes

- `hello` returns `protocol: <int>`. The relay refuses to run against a different protocol number and tells the player which side to update.
- `hello` returns `prompt` (system prompt + tips + personality) and `tools` (full schemas with `job` / `cheat` flags).
- `poll` items carry `text` (already formatted for the model) and the poll result carries `wake` and `wake_reason`.
- Existing ops (`pair`, `tool`, `say`, `status`, `log`, `test_*`) keep their shape.

## Migration order

Each step ships on its own, keeps `cargo xtask check` and `cargo xtask test game` green, and leaves the game playable.

1. **Protocol version.** Add `protocol` to `hello`; relay checks it.
2. **Tool catalog to Lua.** Done (protocol 2): schemas in `mod/scripts/catalog.lua`, returned by `tools`; the relay's `Catalog` builds each model's tools from that. The old lists live on in the frozen `engineer-core/tests/fixtures/tools.json`.
3. **Validation to Lua.** Port `validate` and the `steps` sub-schema checks.
4. **Event text and turn policy to Lua.** Move `describeEvent`, `ROUTINE`, `AUTO_TURNS`, idle nudge timing. Relay keeps the loop but follows `wake`.
5. **Prompt to Lua.** Move `SYSTEM_PROMPT`, `tips.md`, `personality`. Update `promptFingerprint` to hash what `hello` returns.
6. **Trim the relay.** Delete dead code, shrink `setup.ts` to RCON + provider + key.

Expected relay size after step 6: `main`, `config`, `setup`, `rcon`, `game`, and the request half of `agent` (well under half of today's ~2,100 lines).

## Open questions

- Local-model heuristics: keep in the relay, or move to Lua? Decide after step 4 with real numbers.
- Lua's 200-local limit in `autopilot.lua`: new modules go in new files, not there.
