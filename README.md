# AI Engineer

> Fork of [jhacc/ai-engineer](https://github.com/jhacc/ai-engineer), the original project by its authors, under the MIT license (see [LICENSE](LICENSE)). This fork is moving the logic into the mod and turning the helper into a minimal relay; see [docs/](docs/README.md).

A second engineer for Factorio 2.0+ that plays alongside you. Talk to it in game ("mine some iron and build a furnace") and it walks, mines, crafts and builds like a player, using only what's in its own inventory (or you can enable cheats).

It runs on a **free AI model on your own computer** (through [Ollama](https://ollama.com)), or on **Claude** with your own Anthropic API key.

It has two parts:

- **The mod** (`ai-engineer`), installed like any Factorio mod.
- **The helper app**, which runs on your computer while you play and connects the game to the AI model. Mods can't reach the internet or other programs, so this small app does it for the game.

### Is the helper app safe?

All of its code is in this repository ([`rust/`](rust/)), under the MIT license. The release downloads are built from it by `rust/tools/package.sh` (see [docs/release.md](docs/release.md)); if you'd rather not run a downloaded file, install Rust, clone this repo and run `cargo build --release -p ai-engineer` in `rust/`. Developers check changes from `rust/` with `cargo xtask check` (no Factorio needed) and `cargo xtask test <suite>` (real headless Factorio; `cargo xtask list` names them).

What it does on your computer:

- **Connects to** Factorio over RCON (`127.0.0.1:27015` unless you change it), and to the model you chose: Ollama on your own computer (`localhost:11434`) or Anthropic's API. Nothing else: no analytics, tracking or auto-updates.
- **Writes** its settings and saved conversations to its own folder (`%APPDATA%\ai-engineer` on Windows, `~/Library/Application Support/ai-engineer` on a Mac). Your API keys and RCON password are kept in your system's credential store, not in that folder (see [Keys and passwords](#keys-and-passwords)); a key is only sent to the service it's for.
- **Changes Factorio's `config.ini`** only if you say yes, to turn on RCON with a random password. It saves a backup next to it first (`config.ini.ai-engineer-backup`).
- Holds local port `47613` (on `127.0.0.1`, unreachable from other computers) so a second copy of the app knows one is already running.

It isn't code-signed because signing certificates cost a yearly fee, which is why Windows and macOS warn about it. Each release lists the SHA-256 checksum of every download (also attached as `SHA256SUMS.txt`). To check yours, run `Get-FileHash ai-engineer.exe` in PowerShell (it prints the checksum in capitals), or `shasum -a 256 ai-engineer-mac-arm64.zip` in a Mac Terminal, and compare.

If you turn on cheats, the engineer can run Lua commands in your game. These run inside Factorio and can change your save (keep a backup), but can't run programs on your computer.

## Setup

1. **Install the mod** from the Factorio mod portal (in game: Mods → Install → search "AI Engineer").
2. **Download the helper app** from the [releases page](https://github.com/jhacc/ai-engineer/releases): `ai-engineer.exe` on Windows, or on a Mac `ai-engineer-mac-arm64.zip` (M1 or newer) or `ai-engineer-mac-intel.zip`. The app isn't signed: on Windows click "More info" → "Run anyway" if SmartScreen appears; on a Mac unzip it, then right-click `ai-engineer` → Open → Open (or System Settings → Privacy & Security → "Open Anyway").
3. **Choose your AI**: set up a [local model](#option-a-a-free-local-model-ollama) or a [Claude API key](#option-b-claude) (below).
4. **Run the helper app** and answer its questions. It can turn on Factorio's RCON setting for you (close Factorio first). Each time you start it, it goes through the settings again with your last answers filled in, so press Enter to keep each one.
5. In Factorio, **host a multiplayer game**. It can be private, with just you. Single-player games don't open RCON, which the app needs.
6. The app shows a code. Type `/ai-pair <code>` in the game chat. Your engineer appears next to you.

**Friends joining your game** need exactly the same mod, byte for byte, or Factorio refuses with "mod contents differ despite matching versions". If you installed from the mod portal, they should too. If you built the mod from this repo, `cargo xtask mod package` (in `rust/`) writes `dist/ai-engineer_<version>.zip` and `ai-engineer mod install` installs the same mod and removes any other copy; send that zip to every player (they put it in their mods folder in place of any other `ai-engineer` folder or zip). Bump the version in `mod/info.json` (then run `rust/tools/sync-version.sh`) whenever you share a new build.

### Option A: a free local model (Ollama)

The engineer can use a free model running on your own computer, with no account and no costs. Local models play worse than Claude: expect more mistakes and forgotten tasks. A graphics card (GPU) makes them much faster; without one, every action is slow.

1. **Install Ollama.** Download it from [ollama.com/download](https://ollama.com/download) and run the installer (on a Mac, move Ollama to Applications and open it). Ollama then runs in the background: look for its llama icon in the system tray (Windows) or menu bar (Mac). It starts by itself when you log in.
2. **Download a model.** Open a terminal (Windows: PowerShell, from the Start menu; Mac: Terminal) and run one of:
   - `ollama pull qwen3:4b-instruct`: fast, acts in a few seconds, but makes more mistakes.
   - `ollama pull qwen3:4b`: thinks before every action, so it makes far fewer mistakes, but each action takes longer (about 35 seconds on a laptop RTX 4070).

   Each is about a 2.5 GB download. The model shares your graphics card's memory with Factorio, so pick one that leaves room for the game: about 2.5 GB for 4B models like these, 5 GB for 8B ones (`qwen3:8b`). Run `ollama list` to see what you've downloaded.
3. **Raise the context length to at least 16K.** This is how much of the conversation the model can keep in mind. Ollama's default of 4K is too small, and the engineer forgets what it's doing. Either:
   - open the Ollama app's **Settings** and drag **Context length** to 16K (or more if your graphics card has the memory), or
   - set the `OLLAMA_CONTEXT_LENGTH` environment variable, then quit Ollama (right-click its icon → Quit) and open it again. Windows: run `setx OLLAMA_CONTEXT_LENGTH 16384` in PowerShell. Mac: run `launchctl setenv OLLAMA_CONTEXT_LENGTH 16384` in Terminal.

   Optional: setting `OLLAMA_FLASH_ATTENTION=1` and `OLLAMA_KV_CACHE_TYPE=q8_0` the same way roughly halves the memory that context takes.
4. **In the helper app**, choose the local model option. Press Enter to keep Ollama's usual address, pick your model from the list, enter the context length you set, and choose whether it may think before acting (`qwen3:4b` always thinks; `qwen3:4b-instruct` never does).

Older parts of the conversation are left out once it no longer fits in the context length. You can switch to Claude, or back, while the app runs (see [Switching models](#switching-models)), or by starting it with `--setup`; the settings for every model you set up are kept.

**llama.cpp works too:** start `llama-server` with `--jinja` (for tool calls) and `-c 16384` or more, and give the app its address (e.g. `http://127.0.0.1:8080`) instead of Ollama's.

**Strata and Radiance:** with `strata-qwen4` serving on `127.0.0.1:8095` or Radiance serving on `127.0.0.1:8000`, refresh **Model & keys** to see their models alongside llama.cpp under **Local server**. The app lists what each running server advertises, including models it loads on demand. On a different port or a server that requires a key, add it as a Local server with its base address (without `/v1`). The selection is also available in the console and in `/ai model`.

**Local gateways:** in **Model & keys → Local server**, enter the address and key, then click **Load models** to pick an advertised model before saving. **Automatic** detects the server API when you save; choose **Messages** or **Chat Completions** manually if detection is inconclusive. You can also type a model name. The terminal's `--setup` lists available models and suggests the detected API. Chat Completions keeps the same local settings, including the map's permission for cheats, and sends the thinking preference to compatible chat templates. For Cachy Updater's shared API, use `http://127.0.0.1:8080` and the gateway key; `local-model` follows the gateway's default.

### Option B: Claude

Claude plays much better than a small local model, but usage is billed to your own Anthropic account.

1. Get an Anthropic API key at [console.anthropic.com](https://console.anthropic.com/settings/keys). Creating the key in its own workspace with a spend limit keeps costs predictable.
2. In the helper app, choose Claude, paste your key, and pick a model. Haiku is the cheapest (about 1/20th of Sonnet), but less capable.

### Option C: any OpenAI-compatible API

OpenAI, OpenRouter, or your own server (llama.cpp's `llama-server` with `--jinja`, vLLM, LM Studio). In the helper app, choose option 3 and give the API's address including `/v1` (e.g. `https://api.openai.com/v1`, `http://127.0.0.1:8080/v1`), its key (none for your own server), the model and its context length. With a key, every response is billed to it and automatic turns are limited per message, as with Claude; the app doesn't estimate the cost.

### Option D: use a coding CLI (Claude Code, Codex, OpenCode)

If you already pay for Claude Code, Codex or OpenCode, your engineer can play through it with **no API key in this app**. In the helper app, choose option 4 (Claude Code), 5 (Codex) or 6 (OpenCode), and optionally a model (OpenCode needs one, as `provider/model`; `opencode models` lists them). Log in with Claude Code or Codex themselves first (`claude`, `codex login`). **OpenCode needs no account**: it's free and open source. `--setup` offers (1) one of OpenCode's free models, with no login (the list is what `opencode models` shows without one; free models are rate-limited, and when one hits its limit the engineer says "OpenCode's free model is rate-limited; pick another model with --setup"), (2) a model on a local OpenAI-compatible server (llama-server, Ollama, LM Studio, vLLM: its address up to `/v1` and the model name; if the server wants a key, it's the key you gave for the local model at the same address, kept in the credential store and handed to OpenCode in an environment variable, never written in a config), or (3) signing in to a provider (`opencode auth login`, optional). OpenCode always runs with a database and home of its own for this app in the app's data folder: your own OpenCode database also holds your integrations and remote configuration, so it's never used or copied. Running `--setup` again adds another CLI next to the models you already have, and `model <name>` / `/ai model` switch between them (`model claude-code`, `model codex`, `model opencode`; give a profile a model by editing `cliProfiles` in `config.json`).

**Refused unless it's what was tested.** When a CLI is chosen the app resolves its absolute path (that program is the one run from then on) and asks it for its version: Claude Code 2.x, Codex 0.17x and OpenCode 2.4.x were tested; an older or unreadable version is refused, a newer one is used with a warning in the log. If the machine has administrator policy files for the CLI (`/etc/claude-code/managed-settings.json`, `/etc/codex`, `/etc/opencode`, and their macOS/Windows equivalents), which the CLI reads whatever its home is and the app can't remove, the CLI is **refused** unless its profile in `config.json` has `"allowManagedPolicy": true` (setup asks).

**What the app does.** It serves the game's tools to the CLI over a local connection (`127.0.0.1`, a random port, a random password made for each run) that exists only while the app runs. Each turn it starts the CLI headless with per-run flags, with:

- a **private home for each conversation and CLI** (mode 0700, under `cli/conv/<conversation>/<cli>/` in the app's data folder, with the CLI's working folder next to it): `HOME` and the `XDG_*` folders point into it, so the CLI doesn't read your `CLAUDE.md`/`AGENTS.md`, skills, plugins, hooks, settings, other MCP servers or `~/.agents`. It is kept between turns, which is what lets the CLI's own session resume (the second turn really continues the first, with no summary), and it is deleted when you clear the chat. It holds the conversation as the CLI keeps it (your messages, the game's data, the tool results), so treat that folder like the app's own saved conversations. Only the CLI's login is linked into it (a symlink, so a token it refreshes is written back to the real file): Claude Code's `~/.claude/.credentials.json` and Codex's `auth.json`; if a login is in your desktop keyring instead, the session's `DBUS_SESSION_BUS_ADDRESS` and `XDG_RUNTIME_DIR` are passed too. The working folder is checked: if it or any folder above it holds `AGENTS.md`, `CLAUDE.md`, `.mcp.json`, `.claude/`, `.codex/` or `.opencode/` (in your own home only the files count), the turn isn't started.
- an **allowlist environment**: `PATH`, locale, terminal, proxy and certificate variables, the private home, and the run's password. None of your other variables (API keys, tokens, `SSH_AUTH_SOCK`...) reach the CLI.
- the CLI's own tools turned off, leaving the game's. The flags (checked against each CLI's `--help`, its config schema and real runs):
  - **Claude Code**: `-p --output-format stream-json --tools "" --strict-mcp-config --mcp-config <private file> --allowedTools mcp__factorio --disallowedTools <built-ins> --permission-mode dontAsk --permission-prompts none --setting-sources "" --disable-slash-commands --system-prompt <engineer> --system-prompt-snapshot off`, session with `--session-id`/`--resume`, `CLAUDE_CONFIG_DIR` in the private home.
  - **Codex**: `exec [resume <session>] --json --ignore-user-config --ignore-rules --skip-git-repo-check -` with `CODEX_HOME` in the private home and `-c` for a read-only sandbox, `approval_policy="never"`, only the `factorio` MCP server, `features.shell_tool/unified_exec/view_image/image_generation/plugins/apps/hooks/memories/sleep_tool/goals=false`, `agents.enabled=false`, `skills.include_instructions=false`, `skills.bundled.enabled=false`, `tools.experimental_request_user_input.enabled=false`, `web_search="disabled"`, the engineer prompt as `model_instructions_file`, and a `model_catalog_json` copy of Codex's model list without its built-in `apply_patch` tool (it isn't a switch: the app makes the copy from `codex debug models`).
  - **OpenCode**: `run --standalone --agent engineer --format json --archived [--session <id>]` with the turn on stdin, a private home, `OPENCODE_DB` pointing at the app-owned database, `OPENCODE_DISABLE_PROJECT_CONFIG=1`, and a static config (`OPENCODE_CONFIG_CONTENT`, which OpenCode expands for `{file:…}`/`{env:…}`, so nothing from the game or the conversation is ever put in it: for a local server it holds only the address and model id from setup) whose only agent denies every action except `factorio_*`; the engineer prompt is the body of an agent file, which OpenCode reads as plain text.
- every child in its own process group, killed on Stop, when the app exits, crashes or is interrupted, after 10 minutes, and (Linux, macOS) by a small watchdog if the app is killed outright, which also removes the run's temporary folder (the one holding its MCP config and prompt). A new app start removes temporary folders an earlier, killed run left. On Windows the process tree is ended with `taskkill` on Stop and exit, but there is no watchdog and no Job Object: if the app is killed outright, a running CLI finishes its turn before it ends (not tried on Windows or macOS).

**What is checked.** The Rust tests (`rust/crates/engineer-core/tests/cli*.rs`) run stand-in programs, and (with the earlier TypeScript app) a script ran each installed CLI for real behind a fake game and checked: (a) its effective tool inventory is the game's tools only (Claude Code's own init account; Codex's `codex debug prompt-input` with the run's exact flags, plus what its code tool sees; for OpenCode what the model lists, since it has no inventory command), (b) a shell command that writes a file does not run, (c) a canary file in your real home can't be read, (d) a world note containing `{file:<canary>}` and `{env:HOME}` doesn't leak the canary, (e) b and c again in the resumed session, and real continuity: the second turn recalls something only the first turn's tool result held, without the summary path. (OpenCode runs with a free model and no login, and again through your local server when it answers and its key can be read.) If a CLI ever offers or uses a tool that isn't the game's, or Codex calls an MCP server that isn't the game's, the app stops it and fails the turn ("alarm"), and the engineer says only that its CLI backend failed; the details (redacted, bounded) are in the app's log, never in the game's chat.

**What you should still know.** Codex keeps its JavaScript code tool (`exec`/`wait`), which can't be switched off: it runs in an embedded V8 with no files, network, processes or imports, sees only the game's tools (plus its clock and MCP-resource helpers), and is allowed and used for game calls (they appear as the game's MCP calls); the alarm covers non-game MCP items and anything that isn't an MCP call or a message. A coding CLI isn't metered by the app (no cost shown) but your subscription's quota is, so automatic turns are limited per message like a paid API; cheats are never offered to it; each turn starts a program, so it's slower than the API. Tested on Linux with Claude Code 2.1.332, Codex 0.172.0 and OpenCode 2.4.2 (OpenCode's free models were used with no login; through a local server needs its key, which isn't readable by a test that doesn't have it in its environment). A different version may add tools the flags above don't know: the opt-in `AIE_REAL_CLI=claude-code|codex cargo test -p engineer-core --test cli_real -- --ignored --test-threads=1` checks that a shell command is still refused.

### Starting the app automatically (Linux)

The game can't start the app (mods can't run programs). Run it in the background from login (a systemd user service or your desktop's autostart; the desktop app also has a *start with the OS* setting): it waits for you to host a game and reconnects by itself. In game, the host pairs with just `/ai-pair`.

## Playing

- `/ai <message>`, or the chat window (`/ai` on its own opens it), talks to your engineer.
- `/ai stop`, or the Stop button, stops whatever it's doing.
- `/ai clear`, or the trash button in the chat window, starts a new chat. Your engineer stops and forgets the earlier conversation, but nothing in your game changes. Every request resends the whole conversation, so starting fresh when you switch tasks keeps a local model quick and Claude's costs down.
- It reports back when its jobs finish. Its replies appear in the chat window, visible only to you.

### Autopilot

Tick **Autopilot** in the chat window (or type `/ai autopilot`) and your engineer builds the early game by itself between your requests. The mod runs these steps on its own, with no AI requests, so they cost nothing and work with any model:

1. Burner drills and furnaces for iron and copper, coal drill loops, and a stone drill into a chest.
2. Growth to 10 iron and 2 copper drill/furnace pairs, plus a ring of four coal drills.
3. Steam power, piped inland to a spot with room to add more boilers and engines.
4. A lab on a line of poles, kept out of the power plant's area.
5. Red science for automation, then an assembler that makes red science for logistics and electric mining drills.
6. A belt that brings coal from two electric drills to the boiler.

7. Then it works through the tech tree. It automates the next science pack (green science first) as a goal (see below), and researches whatever the science it makes can pay for, cheapest first. It also swaps the burner drills for electric drills, and adds boilers and steam engines when power runs short.

While it waits, it collects wood for poles and crafts iron gear wheels, up to 100. Your requests always come first. With Claude, once there's nothing left it can build on its own, the AI takes over. A local model isn't woken for that: small models improvise badly, so autopilot just keeps the base running and tells you what it's blocked on.

### Automating things

Ask your engineer to automate something ("automate electronic circuits", "set up gear production") and it sets a goal. The mod works out from the game's own recipes and tech tree what that takes: the research, the machines and how many of them. Then the engineer does the research, builds the assemblers next to your power network, and keeps them fed with plates from your furnaces. A goal only counts as done once the machines have really made enough for a whole minute. Like the build order, this runs in the mod with no AI requests, so it works the same with a small local model. It works whether autopilot is on or off. Saying stop pauses it.

For now it builds assemblers and furnaces (steel, stone bricks) that it feeds and fuels by hand, which covers red, green and military science. Anything that needs fluids or oil is reported as blocked, with the reason.

Your engineer only listens to you. Other players can't talk to it or see its replies, and nothing they type is ever sent to Claude under your key. With a local model, the app can let every player talk to it instead.

### Filming your engineer

- `/ai-cam` follows your engineer with the camera. You switch to spectator mode while your character waits where you left it (it can't be hurt meanwhile). Scroll to zoom, or type `/ai-cam 0.6`. Type `/ai-cam` again to go back to your character.
- The chat window also shows what the helper app prints in its terminal (the actions it takes, how long its turns take, the cost) as small grey lines, so viewers can follow along.
- If your engineer dies, it goes back for its corpse (everything it carried) by itself once it respawns, when the way there is safe. If the corpse lies by nests or worms it tells you and leaves it; tell it to arm itself and try anyway if you want.
- The list button in the chat window's title bar shows what your engineer is doing, its task queue (ask it for a list of work and it queues it) and its goals, with buttons to reorder, pause, resume and cancel them.
- `/ai help`, or the **?** button in the chat window, lists every command and what the map settings allow right now.
- `/ai name <name>` gives your engineer a name (shown above it, on the map and in chat; it answers to it from its next turn).
- `/ai list`, `/ai select <id>`, `/ai create "name"`, `/ai remove <id> confirm`, `/ai assign <id> <player>` and `/ai unassign <id> <player>` manage several engineers (up to the map setting *Engineers per player*, default 3). The chat window's picker (owner · #n · name) does the same; a player you assign an engineer to can chat with it and watch it, even with access set to Owner only, but stop, clear, autopilot, its name and the model stay yours. Removing an engineer returns what it carries to you; what it built stays.
- `/ai model` lists the models your app can use and `/ai model <name>` switches the selected engineer to one (see [Switching models](#switching-models)). Each engineer can have its own model: `/ai model default <name>` sets the one new engineers (and those without a model of their own) use, `/ai model all <name>` every engineer of yours.
- `/ai-timelapse` saves a screenshot following your engineer every 3 seconds, with your screen's windows (keep the chat window open). `/ai-timelapse wide` takes a wide shot centered where you're standing instead, and `/ai-timelapse both` takes both. A number sets the seconds between frames, and a second one the wide shot's zoom: `/ai-timelapse both 5 0.2`. Type it again to stop. Frames are JPEGs of a few hundred KB each. The screenshots go into `%APPDATA%\Factorio\script-output\ai-engineer-timelapse` (on a Mac, `~/Library/Application Support/factorio/script-output/ai-engineer-timelapse`), always at midday so night doesn't flicker. To turn them into a video, use ffmpeg (the game prints the command when you stop).

Map settings (Settings → Mod settings → Map; admins can change them during the game, and they apply at once):

- **Teleport the engineer when it's stuck** (on). When a path can't be found, the engineer jumps to its destination instead of giving up.
- **Who can talk to engineers** (owner only), **Whitelist**, **Blacklist**: besides each engineer's owner, the whitelisted players, or everyone; names separated by commas or spaces, and the blacklist always wins. The same for every model; with Claude, other players' messages are paid from your API key.
- **Allow cheats** (off): cheats also need the app to offer them (a local model with cheats on in setup), and only work on the owner's requests.
- **Keep pollution away from nests** (on): with autopilot on, pause drills and hold back new buildings so the pollution cloud doesn't reach enemy nests.

The app asks its questions only the first time. To change your model, key, connection or your engineer's sense of humor, start it with `--setup`, or edit its `config.json` (the app prints where it is; it holds no keys or passwords). Humor goes from 0 (all business) to 3 (jokes, puns and banter); the default, 2, is a good-humored companion for being stranded on an alien planet together. It never jokes instead of working.

### Switching models

Every model you've set up stays available: the Claude models (once you've given a Claude key) and each local or OpenAI-compatible model you chose in setup (running `--setup` again and choosing another one adds it, without forgetting the earlier ones or their keys). In the app's window, type `model` to list them (the active one marked `*`) and `model <name>` to switch, for example `model claude-sonnet` or `model local-qwen3-4b`. In game, the owner can do the same with `/ai model` (the list) and `/ai model <name>`, or pick a model in the list in the chat window's title bar (the one being switched to is shown beside it). Only the player who paired the app can switch it: other players are refused and never see the list. The switch happens once your engineer's current turn ends; your messages, Stop and the chat keep working meanwhile. The choice is saved in `config.json` (still without keys), so the app starts with it next time. If the new model's key can't be read, the switch is refused and the old model stays.

Your engineer keeps one conversation. When the new model can't read the old conversation as it is (Claude and local models store it differently), it gets a short summary instead: who asked for what, what was said and what got finished. It's kept small so a local model with a 32K context still has room to work.

### Cheats and reasoning effort, per model

Every model you set up has its own settings, asked in `--setup` and kept in `config.json` (no secrets):

- **Cheats** (off by default, for every kind of model: Claude, local, OpenAI-compatible, Claude Code, Codex, OpenCode): `cheat_items` puts any item in the engineer's inventory and `run_lua` **runs any Lua in your game**, so it can do anything the game's scripts can. They are offered only while the map setting "Allow cheats" is on and only for your own requests (other players' requests never get them; the mod refuses them too). For a coding CLI the cheat tools are on the local connection only in turns where they're allowed (so the CLI sees them only then); leaving them off for a coding CLI is recommended.
- **Reasoning effort**, where the backend has one: Claude (low/medium/high, as before), OpenAI-compatible servers (`reasoning_effort`, sent only when you set it; `think` stays for servers that only toggle reasoning), local models (`think` on/off), Claude Code (`--effort`), Codex (`model_reasoning_effort`) and OpenCode (it has no flag: the effort is added to the model as a variant, `provider/model#effort`, which only some models define; OpenCode refuses a model without it). The `model` list shows only name and model, never these settings.

### Keys and passwords

Your API keys (Anthropic, an OpenAI-compatible API, a local server that wants one) and the RCON password are kept in your system's credential store: the Windows Credential Manager, the macOS Keychain, or on Linux the Secret Service (GNOME Keyring, KWallet). `config.json` only notes where each one comes from and which server it's for, never their values. A key belongs to its server: change a server's address and you're asked for its key again (an old key, or an environment variable, is never sent to a new address unless you confirm it). Server addresses can't carry a password or a `?` part; give the key when asked. Claude's key is only ever sent to `api.anthropic.com`.

- **Changing or removing a key:** start the app with `--setup`. At each key question, Enter keeps the saved one (it's never shown), `-` removes it (where a backend can do without), and typing a new one replaces it. A removed key stays removed, even if its environment variable is set. If the new settings can't be saved completely, nothing is changed: the old settings and keys stay as they were.
- **Updating from an older version:** keys and the password still in `config.json` are moved into the credential store on the first start, then removed from the file. If something goes wrong (the store gives back something else, or `config.json` can't be rewritten), the file is left as it was and the app says why; it tries again at the next start.
- **No credential store** (a server without a desktop session, a locked keyring): the app says so. The store gets 10 seconds to answer (a locked keyring may ask you to unlock it); set `AI_ENGINEER_NO_KEYRING=1` to never use it. You can give a key in an environment variable instead (`AI_ENGINEER_ANTHROPIC_API_KEY`, `AI_ENGINEER_OPENAI_API_KEY`, `AI_ENGINEER_LOCAL_API_KEY`, `AI_ENGINEER_RCON_PASSWORD`; the credential store is read first). A variable is used on its own only for that backend's default address (Claude, `http://localhost:11434`, `https://api.openai.com/v1`, `127.0.0.1:27015`); for any other address, setup asks you to confirm it once, and from then on it's used only for that address (Enter keeps using it and stores nothing), or let setup save it in `credentials.json` next to `config.json`, which is **not encrypted** (on Linux and macOS only your user can read it; on Windows it isn't limited to your user). Setup asks before doing that. Keys moved from an older `config.json` go there by themselves on Linux and macOS and move into the store once it works; on Windows they stay in `config.json` until the store works. If the store and `credentials.json` disagree, the app says so instead of picking one. A key the settings say is saved but that can't be read stops the app with a message, rather than running without it.

## License

[MIT](LICENSE) © Xvv
