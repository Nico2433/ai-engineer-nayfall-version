# AI Engineer architecture (0.2.76)

[Back to the user guide and local verification](README.md)

```text
Player → /ai or chat panel → bridge.lua → game events
                                            ↑ polled over RCON
                                  Rust app (rcon → supervisor → runner → agent) ↔ local server / Claude / OpenAI-compatible / coding CLI
                                     ↓ tool request                ↑ result
Factorio: /aie → bridge.handle → tools.run → immediate query or job in jobs.lua
                                                  ↓
                                             Factorio world
                                                  ↑
              autopilot.lua → goals / cells / bus / power → construction jobs
```

There are two independent clocks. Factorio calls `jobs.tick` every simulation tick and `autopilot.tick` every 30 ticks. The helper waits 500 ms between `Runner.tick` iterations; a slow model can take much longer to reply without stopping the simulation. `poll` reports whether the model is thinking, and Lua gives the turn time to finish before scheduling autonomous work. An engineer has one main job at a time; `steps` queues a sequence without replacing the previous job at every step.

## Several engineers (0.2.42)

An owner has up to `ai-engineer-max-per-player` engineers (`storage.engineers[id]`, ids never reused; [`roster.lua`](mod/scripts/crew/roster.lua) creates, removes, assigns and selects them; `util.may_use` is the access policy). The Rust app drives them all: [`supervisor.rs`](rust/crates/ai-engineer/src/supervisor.rs) keeps one host (runner, agent, conversation and saved state per save, owner and id) for each id of the mod's roster, with one inference queue per local model server and a model per engineer (the owner's default for new ones), over protocol 8 ([docs/protocol-8.md](docs/protocol-8.md): app scope and engineer scope, every call checked by `bridge.admit`). The desktop window lists each engineer's state (idle, busy, waiting for the model) and model. An app and a mod of different protocols refuse each other, naming the side to update (the former TypeScript app spoke 6). Plan, gates and visual checks: [docs/plans/multi-engineer.md](docs/plans/multi-engineer.md).

The mod owns the game logic: the tool catalog, jobs, goals and keep-busy, defense (`defense`, `fortify`, `clear`, siege and the atomic rocket as last resort, all chosen from prototypes by `threat.lua`), the engineer's memory (`memory`, chests by role, vehicles, places, orders), map charting round the engineers (`chart.lua`) and `/ai` quick messages. The app keeps RCON, model requests, conversations, credentials and `config.ini`; the remaining steps of the minimal-relay plan are in [docs/minimal-relay.md](docs/minimal-relay.md).

## Protocol between the two processes

The Rust host (`engineer_core::game`) and the test harness's [`xtask/src/game.rs`](rust/crates/xtask/src/game.rs) wrap `{op, app, ...}` as JSON in `/aie`. [`control.lua`](mod/control.lua) rejects the command if it came from a player, decodes the request, and returns the result of [`bridge.handle`](mod/scripts/net/bridge.lua) over RCON. The pairing code identifies the owner **after** the connection to the server is established. RCON authentication is separate.

| Operation | Result or effect |
|---|---|
| `hello` | Protocol version (`protocol`, 8), mod version, session, tick, pairing status and generation. The helper stops, naming the side to update, when `protocol` is missing or differs from the app's protocol constant (`PROTOCOL` in `engineer-core/src/game.rs`, `HARNESS_PROTOCOL` for the harness) (`bridge.lua` holds the mod's copy). |
| `pair` | Registers a six-digit code (OS randomness, `engineer_core::game::new_pairing_code`; a new one replaces the app's older one). `/ai-pair` consumes it in-game, removes the player's previous pairing, and spawns the engineer if needed. |
| `unpair` | Releases this app's pairing only (and its waiting codes); the engineers stay. The running app shows a new code by itself (desktop Unpair, `ai-engineer unpair`, `/ai-unpair`). |
| `poll` | Engineer scope. Returns that engineer's events newer than the `after` cursor (at most 100 kept per engineer; `overflow`) and build-log entries newer than `build_after`. Reports whether the engineer is alive, working, crafting, or on autopilot, `unavailable_tools`, and the `[Memory]` index the app adds to the turn. Also passes `cheats` (whether the app offers cheat tools to the model); who else may talk is a map setting in the mod. |
| `roster` | App scope. The owner's engineers (id, number, name, each one's model fields), the roster `revision`, `default_model` and the owner's pending `default_request`. |
| `tools` / `tool` | Returns the tool catalog (`catalog.lua`: schemas plus `job`/`cheat` flags; the relay builds the model's tools from it after pairing) or calls a tool. The result can be immediate or indicate that a job has started. A tool error is returned to the agent without implying that the connection failed. |
| `models` / `model` | The app publishes its models (public `{name, label}` only, never addresses or keys) and its `default` with `models` (app scope), and each engineer's own with `model` (engineer scope: `active`, `pending`, `ack` of its request id, `error`), after pairing, after a reconnect and on change. The owner chooses with `/ai model <name>`, `default <name>`, `all <name>` or the window's lists (`bridge.choose_model`, owner of a paired app only); one request per engineer, returned by the roster until acknowledged, never an event or chat line. A malformed payload is refused whole. Re-pairing drops the old pairing's model data; the player's removal unpairs their app. |
| `world`, `tips` | Engineer scope. The world profile (`world.lua`: brief, status, static facts) and the planet's Tips and Tricks; the app builds the prompt's "This world" and tips parts from them. |
| `say`, `status`, `log` | Publish a reply or progress update, the helper's status, and a terminal line, respectively. Progress notes stay in the panel. If shared access is enabled with a local model, final replies also appear in public chat. |
| `test_spawn`, `test_engineer`, `test_message`, `test_chat`, `test_keep_busy`, `test_plan`, `test_pair`, `test_model`, `test_player`, `test_say`, `test_gui`, `test_view`, `test_built`, `test_player_removed` | Test operations for servers no player has joined (free of the admission checks). They let tests exercise engineers without a player, fake players and the window's handlers, or plan against a synthetic recipe graph. |

Events include `message`, `job_done`, `job_failed`, `crafting_done`, `stop`, `reset`, `reminder`, deaths and respawns, completed research, and goal status changes. The helper distinguishes events that start a turn from those that only add context: for example, research completion is reported on a later turn. A new line in the panel does not necessarily mean a new model request.

## Ownership and storage

| Where | What it holds | What it is for |
|---|---|---|
| Factorio save: `storage` | `apps` maps the helper's ID to a player index; `engineers` holds the engineer's entity, job, and progress; `events` and `seq` keep events in order. The save also holds the panel log, options, goals, autopilot, and camera state. | Saving and loading the map preserves the world and pairing. The save is the source of truth for inventories, machines, and production. |
| Helper data directory: `config.json` | Provider, model, options, app ID, RCON address, and which credentials are saved (API keys and the RCON password are in the OS credential store, or the private `credentials.json` fallback). | Per-installation settings. On Linux, the default is `~/.config/ai-engineer/`; `XDG_CONFIG_HOME` or `AI_ENGINEER_HOME` can change it. |
| Helper data directory: `conversations/` | History and a `.state` file per mod session ID: event cursor, resume state, estimated cost, and more. | Allows the helper to reconnect and resume. `storage.session` is initialized from the map seed and game tick; a copy of an initialized save inherits that value. |
| Selected provider | Receives conversation requests, instructions, tools, and tool results included in context. | The Ollama URL is configurable and defaults to the local machine. Claude runs inference externally. RCON connects the helper to Factorio either way. |

### Closing, restarting, or loading an older save

- The Lua event queue is shared by all engineers and bounded **per engineer** (`util.EVENTS_PER_ENGINEER`, 100; poll's `overflow` says when events after the cursor were dropped). Each app receives only its engineers' events when polling. The visible chat, the model's history, and the event queue are three separate records.
- On first connecting to a session without a saved cursor, the helper starts at the end of the queue. If it has a cursor, it retrieves only newer events that are still in the queue and occurred within the last five minutes **of simulation time**.
- If you load an older save and the cursor on disk exceeds the sequence number reported by the map, the helper jumps to the end of the queue again. Factorio and the helper do not roll back the save and conversation file together. The model can therefore remember an instruction that the loaded factory has yet to carry out.

## Source map

| Directory | Responsibility |
|---|---|
| [`mod/`](mod/codemap.md) | Factorio entry point, lifecycle, player controls, and map settings. |
| [`mod/scripts/`](mod/scripts/codemap.md) | Engineer character, jobs, interface, goals, and autonomous construction. |
| [`rust/`](rust/codemap.md) | The helper app: `engineer-core` library, `ai-engineer` console and `ai-engineer-desktop` (eframe) on top of it; the source of truth for prompts (`engineer-core/src/prompts/`). Module map in [`rust/codemap.md`](rust/codemap.md). |
| [`rust/crates/xtask/`](rust/codemap.md#xtask) | Developer-only `cargo xtask`: checks, tests with the real Factorio engine (31 suites), diagnostics, app smoke, planet eval and mod packaging. Run through `rust/tools/xtask.sh`. |
| [`docs/`](docs/README.md) | Decisions, the minimal-relay plan, protocol 8, release flow, roadmap, plans, research and design notes. |

[`mod/info.json`](mod/info.json) is the only version source. [`README.md`](README.md) (rewritten for this fork) and [`PORTAL.md`](PORTAL.md) are the public guides; [`CLAUDE.md`](CLAUDE.md) holds the detailed rules for the mod and the helper. Where they differ, refer to the code. The project is distributed under the [MIT license](LICENSE).
