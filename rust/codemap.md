# Map of `rust/`

The helper app and its developer tooling: a Cargo workspace (`Cargo.toml`, toolchain pinned in `rust-toolchain.toml`, `Cargo.lock` committed, version from `mod/info.json` through `tools/sync-version.sh`). Back to the [architecture map](../codemap.md).

| Crate | Role |
|---|---|
| [`engineer-core`](#engineer-core) | The library: settings, credentials, RCON and the `/aie` protocol, prompts, agent, runner, model backends, coding-CLI drivers, mod install, updater. |
| [`ai-engineer`](#ai-engineer) | The console program and what both front ends share (events, commands), the running session and the roster supervisor. |
| [`ai-engineer-desktop`](#ai-engineer-desktop) | The eframe/egui window and tray on top of the same core. |
| [`xtask`](#xtask) | Developer-only `cargo xtask` (never part of release bundles): checks, live Factorio suites, diagnostics, smoke, eval, mod package. |

`tools/`: `xtask.sh` (runs `cargo xtask` with the build capped at 2 GiB, no swap), `package.sh` (release bundles, signs manifests when `MINISIGN_KEY` is set), `appimage.sh` (the Linux AppImage), `sync-version.sh` (copies the mod's version into the workspace; `--check` only verifies), `BUNDLE-README.md` (the README inside a bundle). Release flow: [docs/release.md](../docs/release.md).

## engineer-core

`rust/crates/engineer-core/src/`. Prompts are `prompts/head.txt`, `core.md` and `nauvis.md` (planet packs); `build.rs` embeds the mod as a deterministic zip. Tests in `tests/` (with frozen fixtures in `tests/fixtures/`), plus `examples/` (spike probes).

| Module | Role |
|---|---|
| `lib.rs` | Module list of the core. |
| `agent.rs` | Prompts, persistent history, model requests and tool rounds; messages stay Anthropic-format JSON; offered tools are chosen per turn for local models (`hidden_tools_now`). |
| `compaction.rs` | What a local or OpenAI-compatible model is sent of a long conversation: the live part (from the owner's second-to-last request), `Compaction {cut, slim}` moved in batches (high-water 75% to low-water 40% of the room), superseded snapshots shortened, `window`, `plan`, the summary of what was cut. The saved messages are never edited. |
| `handoff.rs` | The one summarizer (no model asked): `handoff_entries[_with]` (requests, replies, finished, and with `Detail::Full` what failed and why, repeats counted), `summary_text` for a model switch, a CLI's fresh session and a shortened conversation. |
| `rewound.rs` | An older save of the game loaded under a running conversation: the game tick each turn began at (saved in the conversation file), the stretches that didn't happen (never sent, never summarized, kept in the file) and the paragraph that says so. |
| `room.rs` | How much of a local model's context is left for the conversation, when that is too little for a turn (`ROOM_TURN`, a fifth of the context), and the words and numbers the owner is told. |
| `runner.rs` | Connects one paired engineer to its agent: polls the game, builds each turn's input (events, `[Memory]`, world lines), runs turns, idle nudges and the resume window (`AUTO_TURNS`, `RESUME_TICKS`). |
| `game.rs` | The `/aie` protocol 8: poll items, the `Game` trait, `RconGame` (app scope) and `ScopedGame` (engineer scope), `PROTOCOL`, `protocol_mismatch`, `unpair`, `is_not_paired`, `new_pairing_code` (the one place codes are made, OS randomness). |
| `rcon.rs` | Minimal Source RCON client; the waiting line with the address tried, `RESTART_HINT` and `stale_listener` (Factorio still on 127.0.0.1 after config.ini named another own address: TCP connect only). |
| `tools.rs` | The mod's tool catalog as the app holds it and its input validation. |
| `prompt.rs` | Builders of the system prompt, the world and tips parts. |
| `tips.rs` | The planet's Tips and Tricks: parsing the mod's reply and fitting it into a prompt. |
| `api.rs` | The streamed, cancellable request every model backend implements (`MessagesApi`). |
| `anthropic.rs` | Messages API over HTTP with SSE: Claude and local Messages servers (Ollama, llama-server). |
| `openai.rs` | OpenAI-compatible Chat Completions behind the same `MessagesApi`. |
| `http.rs` | The shared HTTP client (reqwest, rustls, no redirects). |
| `inference.rs` | One fair, cancellable inference queue per local endpoint (`QueueSet`). |
| `catalog.rs` | The models the owner can choose from, `Profiles`, switching and the model handoff. |
| `profiles.rs` | Profile helpers for `config.json`: names, labels, key bindings. |
| `detect.rs` | Detects what the owner can choose without `--setup` (installed CLIs, servers' models), cached in the background. |
| `config.rs` | `config.json` (no secrets), data folders, credential bindings and migration. |
| `settings.rs` | The settings both front ends change (behaviour in `config.json`, app settings in `app-settings.json`). |
| `credentials.rs`, `store.rs` | Keys and the RCON password: OS credential store (Secret Service, Keychain, Credential Manager), else an environment variable, else a private `credentials.json`. |
| `setup.rs` | Console `--setup` and the first run, all terminal and network access through `Host`. |
| `modinstall.rs`, `modsettings.rs`, `zipwrite.rs` | Install the embedded mod zip into Factorio's mods folder; Factorio's `mod-settings.dat`; the deterministic zip writer. |
| `instance.rs` | One copy of the app per computer (a local port greeting). |
| `integration.rs` | Linux launcher entry and icons. |
| `applog.rs` | The app's log file and the recent activity read from it. |
| `updates.rs`, `updater.rs`, `updater_fs.rs`, `updater_appimage.rs` (+ `updater_tests.rs`) | Update check, signed-manifest updater with staging, switch on exit and rollback, its file-system rules, and AppImage self-update (`UPDATE_PUBLIC_KEY` is empty in the source until the owner makes the update keys, see docs/release.md). |
| `js.rs` | JavaScript string/number semantics the conversation files were written with (UTF-16 lengths, `JSON.stringify` numbers); a leftover of the former TS app. |
| `cli/` | Coding CLIs (Claude Code, Codex, OpenCode) as the engineer: `backends.rs` (flags and output parsing, locked down), `driver.rs` (one turn through a CLI), `mcp.rs` (the game's tools as a local MCP server), `proc.rs` (process groups, kill on exit), `resolve.rs` (fail-closed program, version and policy checks). |
| `spikes/` | Milestone-1 spikes kept for reference (Windows Job Object). |

## ai-engineer

`rust/crates/ai-engineer/src/`: a library plus the `ai-engineer` binary.

| Module | Role |
|---|---|
| `main.rs` | The console front end's entry: single instance, `--setup`, `--check`, subcommands, run loop. |
| `lib.rs` | Module list: the console layer and what the desktop window shares. |
| `session.rs` | The running app: connects to Factorio over RCON, pairs, polls every 500 ms, terminal commands (`model`, `model set --engineer/--all`, `default`). |
| `supervisor.rs` (+ `supervisor_tests.rs`) | The roster supervisor: one connection and pairing, and per engineer of the owner its own scope, agent, runner, saved state and model (`SharedSwitcher`, `HostSwitch`, `Supervisor::rows`). |
| `cmd.rs`, `appcmd.rs` (+ `appcmd_tests.rs`) | Non-interactive subcommands with console parity: `status`, `model`, `key`, `rcon`, `config`, behaviour settings, autostart, `update`, logs, activity, `pair`, `stop`. |
| `commands.rs` (+ `commands_tests.rs`) | What the desktop window asks of the core: the read-only `overview` and the operations that change settings, with the same validation as `--setup`. |
| `events.rs` | The one sink for what the running app tells its watcher (console print or desktop). |
| `host.rs` | Terminal and network side of console setup. |
| `opencode.rs`, `opencode_api.rs` | OpenCode inside the app: its private home and database, provider sign-in through a private `opencode serve`. |
| `updating.rs` (+ `updating_tests.rs`) | What both front ends do about updates, in one place. |

## ai-engineer-desktop

`rust/crates/ai-engineer-desktop/src/` (design: [docs/design/rust-app/](../docs/design/rust-app/README.md); dark theme, sidebar pages Status, Model & keys, Settings, Logs, a 4-step first-run wizard, a tray menu).

| Module | Role |
|---|---|
| `main.rs` | Window entry (900x600, minimum 720x480), tray and worker startup, `AIE_UI_FIXTURE` rendering. |
| `ui.rs` | The pages and the status pill; `show` draws a frame from a `ViewState` and returns `Action`s. |
| `model.rs` | `ViewState` and `Action` as plain data (no egui). |
| `worker.rs` | The core on its own thread: runs the session, does what the window asks, reports back over a channel. |
| `wizard.rs`, `openai.rs` | The first-run wizard and the OpenAI-compatible form shared with Model & keys. |
| `widgets.rs`, `theme.rs`, `icon.rs` | Cards, toggles and buttons with accessibility and focus; the dark theme; the app icon. |
| `tray.rs` | Tray menu (Show, Start/Stop, Quit): `ksni` on Linux, `tray-icon` on Windows (menu clicks and the icon's double click are read by `Tray::poll`, also while the window is closed: `tray::idle` dispatches the tray's messages). Clicks are taken where they arrive (tray handlers) and a waker forces the frame the click needs (`RedrawWindow` UPDATENOW) or arms the Quit watchdog; a minimized window is restored through the OS for a pending command (and gets a frame every 2 s so the worker's updates are read). |
| `quit.rs` | Quit's bounded end: `DEADLINE` watchdog that ends the process, `STOP_WAIT` for the core to stop turns and kill children. |
| `fixtures.rs`, `tests.rs` | Synthetic states for scripted captures; the window without a window (every fixture at both sizes, keyboard). |

## xtask

`rust/crates/xtask/src/`, run as `rust/tools/xtask.sh <command>` (alias `cargo xtask`): `check`, `check-version`, `list`, `test <suite>`, `diag <base|lines|red|spot|joblog> <save>`, `smoke-app`, `eval planets`, `mod package`, `prune`. [docs/plans/harness-rust.md](../docs/plans/harness-rust.md) is the history of the move from Bun.

| Module | Role |
|---|---|
| `main.rs`, `lib.rs`, `commands.rs` | Entry, command dispatch and the static table of the 31 suites with what each needs. |
| `check.rs` | The fast gate: version sync, fmt, check, tests, under memory caps. |
| `server.rs`, `fake.rs` | A disposable headless Factorio with this mod (binary discovery, scratch folder, mods, startup settings read back); a fake `factorio` for lifecycle tests. |
| `game.rs` | The `/aie` protocol as the harness speaks it (`HARNESS_PROTOCOL`, protocol-6 fallback for old mods). |
| `harness.rs`, `cleanup.rs`, `limits.rs`, `prune.rs` | The run wrapper, ownership of scratch folders and processes, the shared lock and resource limits, pruning `rust/target`. |
| `case.rs`, `timing.rs` | Case-labelled assertions; timing checks that repeat on a loaded host. |
| `modzip.rs`, `zipread.rs` | The embedded mod zip, its verification and packaging; a small zip reader. |
| `planets.rs` | Test worlds per kind of start (mods and startup settings) and `start_planet`. |
| `diag.rs`, `smoke.rs`, `eval.rs` | The diagnostics on a save copy; the app smoke against a test server; the opt-in planet eval with the owner's local model (tiers `quick`, `milestone`, `milestone2`). |
| `suites/` | One module (or folder) per suite: `game` (+ `game-agent`), `autopilot`, `goals`, `pollution`, `bus`, `bus_turned`, `smelter`, `layout_dir`, `grow`, `route`, `stash`, `memory`, `order`, `corpse`, `defense`, `tasks`, `migration`, `engineer_ids`, `multi_engineer`, `roster`, `models`, `lines`, `lines_race`, `startup`, `planets`, `planet_goals`, `outposts`, `fluid_lines`, `soak`, `combat_dump` (writes docs/research/combat-mods.json); `util.rs` holds the shared helpers (`parity_catalog`). |

`fixtures/` holds the frozen protocol-6 and protocol-8 characterization data; `.cargo/config.toml` defines the `xtask` alias.
