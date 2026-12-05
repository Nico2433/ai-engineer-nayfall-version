# AI Engineer 0.1.4 architecture

[Back to the user guide and local verification](../README.md)

```text
Player → /ai or chat panel → bridge.lua → game events
                                            ↑ polled over RCON
                                  Rust app (rcon → runner → agent) ↔ Ollama / Claude
                                     ↓ tool request                ↑ result
Factorio: /aie → bridge.handle → tools.run → immediate query or job in jobs.lua
                                                  ↓
                                             Factorio world
                                                  ↑
              autopilot.lua → goals / cells / bus / power → construction jobs
```

There are two independent clocks. Factorio calls `jobs.tick` every simulation tick and `autopilot.tick` every 30 ticks. The helper waits 500 ms between `Runner.tick` iterations; a slow model can take much longer to reply without stopping the simulation. `poll` reports whether the model is thinking, and Lua gives the turn time to finish before scheduling autonomous work. An engineer has one main job at a time; `steps` queues a sequence without replacing the previous job at every step.

## Several engineers (0.2.42)

An owner has up to `ai-engineer-max-per-player` engineers (`storage.engineers[id]`, ids never reused; [`roster.lua`](mod/scripts/roster.lua) creates, removes, assigns and selects them; `util.may_use` is the access policy). The Rust app drives them all: [`supervisor.rs`](rust/crates/ai-engineer/src/supervisor.rs) keeps one host (runner, agent, conversation and saved state per save, owner and id) for each id of the mod's roster, with one inference queue per local model server and an app-wide model switch, over protocol 7 ([docs/protocol-7.md](docs/protocol-7.md): app scope and engineer scope, every call checked by `bridge.admit`). The desktop window lists each engineer's state (idle, busy, waiting for the model). The Bun app was deleted; a TypeScript harness (`scripts/lib/`, protocol 6/7 via `HARNESS_PROTOCOL`) stays only for the game tests and the eval, until it moves to Rust. Plan, gates and visual checks: [docs/plans/multi-engineer.md](docs/plans/multi-engineer.md).

## Protocol between the two processes

The Rust host (`engineer_core::game`) and the test harness's [`scripts/lib/game.ts`](scripts/lib/game.ts) wrap `{op, app, ...}` as JSON in `/aie`. [`control.lua`](mod/control.lua) rejects the command if it came from a player, decodes the request, and returns the result of [`bridge.handle`](mod/scripts/bridge.lua) over RCON. The pairing code identifies the owner **after** the connection to the server is established. RCON authentication is separate.

| Operation | Result or effect |
|---|---|
| `hello` | Protocol version (`protocol`), mod version, session, tick, and pairing status. The helper stops, naming the side to update, when `protocol` is missing or differs from the app's protocol constant (`game.ts` for the harness) (`bridge.lua` holds the mod's copy). |
| `pair` | Registers a six-digit code. `/ai-pair` consumes it in-game, removes the player's previous pairing, and spawns the engineer if needed. |
| `poll` | Returns the owner's events newer than the `after` cursor and build-log entries newer than `build_after`. Reports whether the engineer is alive, working, crafting, or on autopilot, and (protocol 5) `models_known` and the owner's pending `model_request`. Also passes `cheats` (whether the app offers cheat tools to the model); who else may talk is a map setting in the mod. |
| `tools` / `tool` | Returns the tool catalog (`catalog.lua`: schemas plus `job`/`cheat` flags; the relay builds the model's tools from it after pairing) or calls a tool. The result can be immediate or indicate that a job has started. A tool error is returned to the agent without implying that the connection failed. |
| `models` | Protocol 5. The app publishes its models (public `{name, label}` only, never addresses or keys), the confirmed `active` name and its own `pending` switch after pairing, after a reconnect (poll's `models_known` missing) and on change; `ack` acknowledges poll's `model_request` by id. The owner chooses with `/ai model <name>` or the window's list (`bridge.choose_model`, owner of a paired app only); one request per pairing, returned by `poll` until acknowledged, never an event or chat line. A malformed payload is refused whole (nothing changes, the request stays). hello and poll return the pairing's generation (`pairing`); an in-game choice is dropped by the app when it changes. Re-pairing drops the old pairing's model data; the player's removal unpairs their app. |
| `say`, `status`, `log` | Publish a reply or progress update, the helper's status, and a terminal line, respectively. Progress notes stay in the panel. If shared access is enabled with a local model, final replies also appear in public chat. |
| `test_spawn`, `test_message`, `test_keep_busy`, `test_plan`, `test_pair`, `test_model`, `test_player_removed` | Test operations for servers no player has joined. They let tests exercise an engineer without a player or plan against a synthetic recipe graph. |

Events include `message`, `job_done`, `job_failed`, `crafting_done`, `stop`, `reset`, `reminder`, deaths and respawns, completed research, and goal status changes. The helper distinguishes events that start a turn from those that only add context: for example, research completion is reported on a later turn. A new line in the panel does not necessarily mean a new model request.

## Ownership and storage

| Where | What it holds | What it is for |
|---|---|---|
| Factorio save: `storage` | `apps` maps the helper's ID to a player index; `engineers` holds the engineer's entity, job, and progress; `events` and `seq` keep events in order. The save also holds the panel log, options, goals, autopilot, and camera state. | Saving and loading the map preserves the world and pairing. The save is the source of truth for inventories, machines, and production. |
| Helper data directory: `config.json` | Provider, model, options, app ID, RCON address, and which credentials are saved (API keys and the RCON password are in the OS credential store, or the private `credentials.json` fallback). | Per-installation settings. On Linux, the default is `~/.config/ai-engineer/`; `XDG_CONFIG_HOME` or `AI_ENGINEER_HOME` can change it. |
| Helper data directory: `conversations/` | History and a `.state` file per mod session ID: event cursor, resume state, estimated cost, and more. | Allows the helper to reconnect and resume. `storage.session` is initialized from the map seed and game tick; a copy of an initialized save inherits that value. |
| Selected provider | Receives conversation requests, instructions, tools, and tool results included in context. | The Ollama URL is configurable and defaults to the local machine. Claude runs inference externally. RCON connects the helper to Factorio either way. |

### Closing, restarting, or loading an older save

- The Lua event queue is shared by all engineers and retains the **last 200 events**. Each app receives only its owner's events when polling. The visible chat, the model's history, and the event queue are three separate records.
- On first connecting to a session without a saved cursor, the helper starts at the end of the queue. If it has a cursor, it retrieves only newer events that are still in the queue and occurred within the last five minutes **of simulation time**.
- If you load an older save and the cursor on disk exceeds the sequence number reported by the map, the helper jumps to the end of the queue again. Factorio and the helper do not roll back the save and conversation file together. The model can therefore remember an instruction that the loaded factory has yet to carry out.

## Source map

| Directory | Responsibility |
|---|---|
| [`mod/`](mod/codemap.md) | Factorio entry point, lifecycle, player controls, and map settings. |
| [`mod/scripts/`](mod/scripts/codemap.md) | Engineer character, jobs, interface, goals, and autonomous construction. |
| [`rust/`](rust/) | The helper app (engineer-core library, console app, desktop UI); the source of truth for prompts (`engineer-core/src/prompts/`) and tools. |
| [`scripts/lib/`](scripts/lib/codemap.md) | Frozen TypeScript the test harness and eval need: `/aie` protocol client, RCON, agent/runner with fakes, their unit tests. |
| [`scripts/`](scripts/codemap.md) | Mod installer/packager, diagnostics, and tests with the real Factorio engine. |

At the root, [`package.json`](package.json) defines the harness scripts and the version, `bun.lock` pins its dependencies, and `tsconfig.json` configures type checking. [`README.md`](README.md) and [`PORTAL.md`](PORTAL.md) are the original public guides; [`CLAUDE.md`](CLAUDE.md) contains notes from different stages of development. Where they differ, refer to the code at the commit identified in the user guide. The project is distributed under the [MIT license](LICENSE).
