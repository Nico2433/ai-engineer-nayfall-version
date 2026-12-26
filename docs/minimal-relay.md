# Minimal relay

The mod is the product; the app should be a thin pipe between RCON and a model ([decisions.md](decisions.md)). Mods can't reach the network (`helpers.send_udp` needs a launch flag and still a local process), so one program outside the game stays.

**Done:** the [versioned protocol](protocol-8.md) and the tool catalog in `mod/scripts/core/catalog.lua`. The mod owns jobs, production, combat, travel and in-game memory.

**Still in the app, meant for the mod.** Each step ships alone and keeps `check` and `test game` green.

| Step | What moves | From | Notes |
|---|---|---|---|
| 3 | Validation of a tool's arguments | `engineer-core/src/tools.rs` | The handlers already check the game's state |
| 4 | Event texts and when to wake the model (automatic turns, idle events, routine events) | `runner.rs` | `poll` would return the text and whether to wake |
| 5 | The prompt and its planet parts | `prompt.rs`, `prompts/` | Must stay byte-stable between calls, or the provider's cache is lost |

**Stays in the app:** RCON, model requests and caching, conversation files and summaries, credentials and addresses, Factorio's `config.ini`, the coding CLIs, updates and the desktop window. Local-model nudges read the model's own text, so they stay too. The save holds the visible chat and a [turn stamp](protocol-8.md#turn-stamps), not the model's full conversation or keys.
