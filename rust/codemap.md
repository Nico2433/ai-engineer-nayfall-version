# Map of `rust/`

The app and the test harness: one Cargo workspace. Its version comes from `mod/info.json` (`tools/sync-version.sh`). One line per file; the header comments have the detail. `cargo xtask check` fails when a file of the app isn't listed here. Around it: [../codemap.md](../codemap.md).

| Crate | What it is |
|---|---|
| `engineer-core` | The library: settings, keys, the game's protocol, the agent, the model backends, updates |
| `ai-engineer` | The console program, the running session and what the window shares with it |
| `ai-engineer-desktop` | The window and the tray. On Windows it is the only file, and also the console |
| `xtask` | Checks, game tests, eval and packaging. Never released |

`tools/`: `xtask.sh` (the harness with a memory cap), `package.sh` and `appimage.sh` (packaging), `release-notes.sh` (download links and changelog), `release.sh` and `sign-release.sh` (local release and signing), `winvm.sh` (tests in a Windows VM), `sync-version.sh`.

## engineer-core

| File | What it does |
|---|---|
| `lib.rs` | The modules |
| `runner.rs` | Polls the game and decides when to start a turn; switches models |
| `runner/events.rs` | What the model is told of each event: the sentence made from its facts |
| `runner/tick.rs` | One poll: what is new in the game and whether a turn starts |
| `runner/turn.rs` | A turn: its input, what its hooks do, how it ends |
| `runner/status.rs` | The status line the game shows, and what it says the engineer is at |
| `runner/state.rs` | What is kept across restarts: queued, awaited and in-flight work |
| `runner/words.rs` | What the game's chat is told when a model didn't answer |
| `runner/pause.rs` | The wait after a turn that failed: longer each time, said once |
| `runner/models.rs` | The models as the app and the game know them: the switcher and what is published |
| `agent.rs` | The conversation's state and settings: what an agent is |
| `agent/run.rs` | One turn over an API: its tool rounds |
| `agent/answer.rs` | A person's turn never ends in silence, on either path; how each turn ended, for the log |
| `agent/cli_turn.rs` | One turn through a coding CLI, and the running of any tool call |
| `agent/request.rs` | What goes to the model; a local model's window and warm-up |
| `agent/history.rs` | The conversation on disk and across models: load, save, hand-off, switch, repair |
| `agent/words.rs` | The nudges and guards read from what was said |
| `agent/guards.rs` | The refusals both the API loop and a CLI turn give, and what they are decided on |
| `agent/blocks.rs` | Message and content block helpers |
| `agent/turns.rs` | How a turn begins (its stamp, the older save found at a poll) and the conversation the model is shown |
| `compaction.rs` | Batches older messages for a summary and shortens superseded observations mid-turn |
| `room.rs` | How much context a local model has left for the conversation, and the warning when it is too little |
| `rewound.rs` | An older save was loaded: which turns happened (the stamp the save holds), what the model is sent |
| `handoff.rs` | The factual summary of a conversation, without asking a model |
| `prompt.rs` | The system prompt, from `prompts/` and what the mod says of the planet |
| `tips.rs` | The planet's Tips and Tricks, fitted into it |
| `tools.rs` | The mod's tool catalog, call checks and `Catalog::is_job` (may start a job: `job` or a matching `job_actions` entry) and `started_job` (the result says one did) |
| `game.rs` | The `/aie` protocol: `PROTOCOL`, `RconGame` (the app's calls), `ScopedGame` (an engineer's) |
| `rcon.rs` | The RCON client |
| `api.rs` | What a model backend has to do |
| `failure.rs` | Why a model didn't answer: the kinds, how each provider's errors are read, their words |
| `anthropic.rs` | Claude, and local servers with the Messages API |
| `openai.rs` | Chat Completions servers |
| `http.rs` | The HTTP client: no redirects, and the one retry |
| `inference.rs` | One fair queue per local server |
| `catalog.rs` | Model choices, switching, live settings reload and OpenCode's local limits |
| `catalog/backend.rs` | A profile made into the backend that runs, and made active |
| `catalog/list.rs` | The models the owner can choose, saved and detected, and picking one by words |
| `catalog/live.rs` | The catalog of a running app: reload, looks, and switching |
| `profiles.rs` | Saved model names, labels and key bindings in `config.json` |
| `detect.rs` | What is installed and running on this computer |
| `detect/real.rs` | The real machine detection asks: programs, servers, keys |
| `effort.rs` | Reasoning effort: the levels each backend lists, and the one rule of what is sent |
| `opencode_model.rs` | OpenCode's model names |
| `config.rs` | `config.json` and its migrations |
| `connections.rs` | The saved game connections; `rcon` is the one in use |
| `config/check.rs` | What a saved profile must look like to be taken |
| `config/load.rs` | Loading, and moving an older version's keys out of the file |
| `config/models.rs` | The Claude models and their prices |
| `config/parse.rs` | `config.json` read into settings: defaults filled in and each key looked up |
| `config/provider.rs` | The API providers, one row each: what every surface says of them |
| `config/save.rs` | Saving: the file and the keys, all or nothing |
| `config/slots.rs` | Addresses, and which key slot a setting uses |
| `settings.rs` | The settings both programs change |
| `setup.rs` | The console's questions |
| `setup/cli.rs` | Setup's questions about the model, the provider and a coding CLI |
| `setup/keys.rs` | Setup's questions about keys |
| `setup/rcon.rs` | Factorio's RCON settings: found, asked and written |
| `setup/server.rs` | Setup's questions about a local or OpenAI-compatible server |
| `credentials.rs` | Where each key is kept |
| `store.rs` | The system's credential store |
| `memstore.rs` | One in memory, for tests |
| `secret.rs` | A key that can't be printed by accident |
| `paths.rs` | Where everything is on each system. In a test build the home is an invented one, and asking for the real data folder, PATH or credential store ends the test |
| `fsx.rs` | The only code that writes to disk: private, atomic, no links |
| `winacl.rs` | Windows permissions |
| `wire.rs` | The number and text formats of the saved conversations |
| `backend.rs` | A model ready to use, as the catalog builds it and the runner plays it |
| `applog.rs` | The log file |
| `instance.rs` | One copy of the app at a time |
| `integration.rs` | The launcher and icons on Linux |
| `modinstall.rs` | Installing the mod the app carries |
| `modinstall/aside.rs` | Set-aside copies, ones older apps left loose, and whether a file can be replaced |
| `modinstall/status.rs` | What the mods folder holds of the mod, and the words the window and console say |
| `modinstall/tests/words.rs` | Their tests: what is said, and a copy with a higher number than the app's |
| `modsettings.rs` | Factorio's `mod-settings.dat` |
| `zipwrite.rs` | The mod's zip, always the same bytes |
| `stamp.rs` | The empty migration in that zip, named after the mod's files, so every build moves what older saves keep |
| `updates.rs` | Is there a newer release |
| `updater.rs` | What an update needs of a release: its key, the download, a version's form |
| `updater_appimage.rs` | Signed updates of the AppImage and the Windows file |
| `updater_fs.rs` | What the updater trusts on disk |
| `cli/mod.rs` | Coding CLIs as the engineer ([docs/coding-clis.md](../docs/coding-clis.md)) |
| `cli/backends.rs` | Each CLI's flags |
| `cli/events.rs` | Each CLI's output: words, tools, how it ended and why |
| `cli/driver.rs` | One turn through a CLI, silence warnings and timeouts, Codex's private model catalog with direct tools |
| `cli/driver/activity.rs` | What a run is doing: the game's tools wrapped so silence can be told from work |
| `cli/driver/homes.rs` | The private homes of the coding CLIs, their logins and Codex's model catalog |
| `cli/driver/watch.rs` | Reading a CLI's output as it comes |
| `cli/driver/effort.rs` | The effort a run is given, a refused one, and how long a run may be silent |
| `cli/mcp.rs` | The game's tools, served to it |
| `cli/proc.rs` | Its processes, ended with the app |
| `cli/job_windows.rs` | The same on Windows |
| `cli/auth.rs` | `opencode auth list`: the command and its one parser |
| `cli/resolve.rs` | Which program, which version, which policies |
| `cli/owner_keys.rs` | The keys saved in the owner's OpenCode, lent to ours |

`tests/common/fake_game.rs`: a small game over RCON and a model that answers when told, for the session's and the window's tests too.

## ai-engineer

| File | What it does |
|---|---|
| `main.rs` | Calls `console.rs` |
| `lib.rs` | The modules |
| `console.rs` | The console program |
| `cmd.rs` | `status`, `model`, `key`, `rcon`, `config` |
| `appcmd.rs` | `settings`, `autostart`, `update`, `logs`, `pair`, `stop` |
| `commands.rs` | What the window asks for |
| `games.rs` | The saved games, changed from the window or the console |
| `commands_tests/mends.rs` | Tests of `commands.rs`: the environment's key and each model's own switches |
| `commands_tests/servers_and_keys.rs` | Tests of `commands.rs`: keys, servers and the game connection saved one at a time |
| `session.rs` | Connecting, pairing and polling |
| `supervisor.rs` | One agent, conversation and model per engineer, over one connection |
| `supervisor/host.rs` | One hosted engineer: its parts, its model file and its session key |
| `supervisor/legacy.rs` | The one-engineer app's conversation, given to the engineer it belongs to |
| `supervisor/models.rs` | Which model each engineer runs: requests, saved settings and switches |
| `supervisor/publish.rs` | The model list the game shows and what a choice from it means |
| `supervisor/roster.rs` | The engineers hosted as the mod's roster says: new, gone and shut down |
| `events.rs` | What the running app says, to the console or the window |
| `host.rs` | The terminal side of setup |
| `opencode.rs` | OpenCode's private home |
| `opencode_api.rs` | Signing in to its providers |
| `updating.rs` | Updates, for both programs |

## ai-engineer-desktop

Its design rules are in [docs/design.md](../docs/design.md).

| File | What it does |
|---|---|
| `main.rs` | The window, the tray and the worker started |
| `console_mode.rs` | `cli <args>`: the console inside the same file |
| `model.rs` | What the window shows and asks for, as data |
| `ui.rs` | The pages |
| `ui/logs.rs` | The Logs page |
| `ui/model.rs` | The Model & keys page |
| `ui/settings.rs` | The Settings page |
| `ui/games.rs` | Settings: choosing, adding and removing saved games |
| `ui/status.rs` | The Status page, and the model pickers it shares with Model & keys |
| `wizard.rs` | The first run |
| `openai.rs` | The form for an OpenAI-compatible API |
| `widgets.rs` | Cards, switches, buttons |
| `theme.rs` | Colours |
| `icon.rs` | The icon |
| `worker.rs` | The app running in its own thread |
| `worker/actions.rs` | What the window asks, done |
| `worker/opencode.rs` | OpenCode as the window shows and signs in to it |
| `worker/self_update.rs` | Looking for, downloading and describing updates |
| `tray.rs` | The tray menu |
| `quit.rs` | Ends the program even if something hangs |
| `fixtures.rs` | Made-up states for tests and captures |

## xtask

- `commands.rs` lists the suites (`tools/xtask.sh list`, with the names their selectors take: `suites/selectors.rs`); `suite_record.rs` is the release gate over the record of runs; `alias.rs` and `text_views/` are how `check`'s text rules read the mod; `suites/` runs them, including `cold`, `obtain` (supply's working out on made-up facts), `travel` and `travel-flight`. `suites/mod_catalog.json` is the tool snapshot.
- `check.rs` runs without Factorio. `counted.rs` is the list both `standing.rs` (`util.standing` outside its owners) and `goal_status.rs` (a goal's status read or set outside the goals' engine) count into (`standing.txt`, `goal_status.txt`), and `check/engines.rs`, a row for every other question and action that has an engine (the files that own it, what to ask instead; a row with no line in `engines.txt` is locked, `cargo xtask engines --write` lowers them); `check/app_engines.rs` is the same table over the app's crates (`app_engines.txt`, `app-engines --write`); `check/changes.rs` refuses a write or call that changes the game outside the engine of its row, and one with no row (`changes.txt`; `game_writes.txt` is the game's list, written by `check/game_writes.rs`); `check/one_engine.rs` holds each row to one engine with a function that has the last word (`engines_several.txt`); `kept.rs` refuses a write of a `storage` key outside its owner (`writers.txt`) and a second file that writes one field of `rec.defense` (`defense_writers.txt`, found by `lua_fields/planets.rs`); `check/one_matter.rs` refuses an engine (a row's owner) or a file of `knowledge/` that tells, starts or ends a job, orders a craft or judges a goal (`one_matter.txt`, `one-matter --write`); `check/beside.rs` refuses reading what an engine decides by beside it (`beside.txt`); `check/alike.rs` refuses a block copied with its names changed and a sum written in two files (`alike.txt`); `check/job_fields.rs` holds the names on an engineer's job that are read without knowing its kind: their type and the files that write them (`job_fields.txt`). `copies.rs` refuses an app rule written again outside its owner (a table of texts and the one file that may hold each); `size.rs` is its 800-line limit; `file_sizes.txt` lists the files still over it, which may only shrink. `twice.rs` refuses a block written twice (six counted lines in Lua, eight in Rust; tests and suites aren't looked at); `twice.txt` lists the ones that stand, which may only shrink. `names.rs` refuses a prototype name written as a text where the game is asked about it (a mod pack may not have it), outside those `names.txt` counts, which may only shrink. `defined.rs` refuses a table's function defined twice in a file, and a field two parts put on one shared table through `init` (git joins two such additions without a word and the later replaces the earlier); `defined.txt` lists what stands, which may only shrink. `layers.rs` holds three rules of how the mod's files lean on each other, each with a list that may only shrink: who may require whom (`layers.txt`, the order of the folders), which one file sets a field of another folder's module (`hooks.txt`), and that a job started outside `tool/` and `job/` says whose it is (`starts.txt`). `hands.rs` refuses taking out of a building past `base_supply.take_out`, and reading "Take from the force's production" outside the supply engine (`hands.txt`, which may only shrink). `knot.rs` refuses a ring of more than four of the core's modules that all reach each other. `check/searches.rs` names the engines that may search the world and refuses a search anywhere else in `mod/scripts` that `searches.txt` doesn't count, which may only shrink (`cargo xtask searches --write` lowers it). `docs.rs` checks codemap rows, local links and mentions of docs. `flows.rs` holds the pages of `docs/flows/` to the code: the files, functions and cases their tables name, the boxes of their diagrams, and a place for every job kind, tool and goal kind. `lua_fields.rs` is its rule for a read of a module field that nothing defines, in the mod and in the suites' Lua; `lua_fields/planets.rs` asks of every field of an engineer's record whether it stays with a planet it leaves.
- `server.rs` starts a throwaway headless server (`server/` has its mods, its process, the launch and `client.rs` with `client_driver.py`: a real game client in a `bwrap` box with a private X server, for suites that need a real player). `game.rs` speaks the protocol. `harness.rs`, `cleanup.rs` and `limits.rs` manage runs, processes, the lock and memory caps. `timing.rs` handles timing on a busy PC.
- `planets.rs` sets up planet starts. `diag.rs` looks into a copy of a save (`diag/supply.rs` times what finding items costs there). `fixtures/` holds saves and recordings of older versions.
- `smoke.rs` runs the real app against a test server. `smoke_settings.rs` sets up live settings changes and an older save.
- `eval/` has a local model play. `REPEAT` sets runs per scenario. `TIER=memory` uses long conversations from `eval/memory.rs` and isn't part of `TIER=all`.
