# Minimal relay

The mod is the product; the app should be a thin pipe between RCON and a model ([decisions.md](decisions.md)). Mods can't reach the network (`helpers.send_udp` needs a launch flag and still a local process), so one program outside the game stays.

**Done:** the protocol version ([protocol-8.md](protocol-8.md)), the tool catalog in `mod/scripts/net/catalog.lua`, and every feature since then with its logic in the mod.

**Still in the app, meant for the mod.** Each step ships alone and keeps `check` and `test game` green.

| Step | What moves | From | Notes |
|---|---|---|---|
| 3 | Validation of a tool's arguments | `engineer-core/src/tools.rs` | The handlers already check the game's state |
| 4 | Event texts and when to wake the model (automatic turns, idle nudges, routine events) | `runner.rs` | `poll` would return the text and whether to wake |
| 5 | The prompt and its planet parts | `prompt.rs`, `prompts/` | Must stay byte-stable between calls, or the provider's cache is lost |

**Stays in the app:** RCON, model requests and caching, conversations (in the save they would travel to every player), keys and addresses (never in mod settings: those are saved in the map and sent to everyone), Factorio's `config.ini`, the coding CLIs, updates, the desktop window. The nudges for local models read the model's own text, so they stay too.
