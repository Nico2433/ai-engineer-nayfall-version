# How AI Engineer works

```text
player → /ai or the window → an event in the game
                                   ↑ the app asks every half second, over RCON
                    app: rcon → supervisor → runner → agent ↔ the model
                                   ↓ a tool call          ↑ its result
mod: /aie → net/bridge → tool/ → an answer, or a job → the game's world
                                                           ↑
                             auto/ → production/ → construction jobs
```

Two programs. The **mod** plans, builds, fights and remembers. The **app** carries messages between the game and the model, because a mod can't use the network. A slow model never stops the game, and most work (goals, autopilot, defense) needs no model at all.

| Where | What |
|---|---|
| [mod/](mod/codemap.md), [mod/scripts/](mod/scripts/codemap.md) | The mod |
| [rust/](rust/codemap.md) | The app (console and window), and the test harness `xtask` |
| [docs/](docs/README.md) | Decisions, open work, releases, the protocol |
| [How it works](docs/how-it-works.md), [flows](docs/flows/README.md) | Diagrams for players and the functions and cases behind each step |
| [README.md](README.md), [PORTAL.md](PORTAL.md) | For players |
| [CLAUDE.md](CLAUDE.md) | The rules for changing the code |

## A request, from start to end

1. A player writes "clear the nest I pinged". The mod checks that they may talk to this engineer and stores an event, with the ping.
2. The app reads it (`poll`) and builds the turn: the message, the `[Memory]` index, what changed. The mod [sets the asker](docs/protocol-8.md#who-is-asking) when the app takes the messages. `core/access.lua` applies guest permissions immediately; the owner's permissions wait until no guest message is pending and the running turn has ended.
3. The model calls `clear`. The mod either refuses with a reason or starts a job. An engineer has one job at a time. The app ends the turn on a result with `started` as text (the mod says it for every job it starts) unless a new message arrived.
4. The job runs tick by tick in the game. When it ends, its event (`job_done`, `job_failed`) wakes the model, which tells the player or goes on.
5. Between requests the mod follows standing orders, keeps the owner's goals going and, with autopilot on, works on its own goals too.

## Where things are kept

| Place | What |
|---|---|
| The save (`storage`) | Engineers, goals, memory, visible chat, pairings and each engineer's last turn stamp |
| The app's folder (`~/.config/ai-engineer` on Linux) | `config.json` without secrets, the conversations, the log |
| The system's credential store | Keys and the RCON password by default; [fallbacks](README.md#is-the-app-safe) |

The app follows the [turn stamp](docs/protocol-8.md#turn-stamps) in the loaded save. It leaves later turns out of the model's input without deleting them from the conversation file.

One app drives all the engineers of its owner, each with its own conversation and model. A friend may run another app for theirs. The mod and the app must speak the same protocol number; otherwise they say which one to update.
