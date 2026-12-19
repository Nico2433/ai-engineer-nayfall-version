# AI Engineer

A second engineer for Factorio 2.1 that plays alongside you. Tell it what you want in chat ("mine some iron and build a furnace", "automate green science", "clear the nest I pinged") and it walks, mines, crafts, builds and fights like a player, using only what it carries or what you let it take.

The engineer is a mod. A small helper app on your computer connects it to the AI model you choose: a model running on your own machine, Claude, any OpenAI-compatible API, or a coding CLI you already pay for. Most of the engineer's work (automating items, building, defending) runs inside the mod without asking the model at all, so it works well even with a small local model.

## About this fork

This is a fork of [jhacc/ai-engineer](https://github.com/jhacc/ai-engineer), created by Xvv and released under the MIT license. The original (0.1.x, October 2026) introduced the idea: a scripted second character driven by an AI through RCON, a TypeScript/Bun helper app, an early-game autopilot for Nauvis, and goals that hand-feed assemblers for red, green and military science.

This fork keeps that idea and the license, and changes most of the rest:

- **The helper app is rewritten in Rust**, as a desktop window and a console program that share one core, built for Linux (an AppImage) and Windows. The Bun/TypeScript app is gone. The mod ships inside the app, so the app installs the matching mod for you.
- **The logic moved into the mod.** Goals, build orders, defense and memory run in Lua from the loaded game's prototypes, recipes and tech tree. Nothing is hard-coded to vanilla Nauvis, so the engineer works on modded planets and with modded items.
- **Planets and mod packs:** starts on Lignumis, Obsidiax, Fulgora (and Fulgora Extended), Gleba (and Gleba Reborn) are handled: farms that replant themselves, cold buildings kept warm, recyclers and sorting cells, fuel that can't be mined, items to import from other planets.
- **Production goals with belts and fluids:** drill lines on belts, pumpjacks and fluid chains (plastic, sulfuric acid), goals that shrink to fit the space they have and say the rate they really reach.
- **Defense and extermination:** arming from your chests, armor grids planned by power, turrets placed by threat, ammo upkeep, artillery, vehicles, combat that keeps distance, nest clearing (assault, turret creep, siege), corpse recovery.
- **Memory:** chests by role, named places, the engineer's vehicles, your standing orders.
- **Several engineers per player**, shared with other players if you allow it.
- **More model choices:** local servers and gateways (Ollama, llama.cpp, any Chat Completions server), OpenAI-compatible APIs, Claude Code, Codex and OpenCode, with per-model cheats and reasoning settings and switching in game.
- **Keys in your system's credential store**, never in the settings file.
- **A test harness** (`cargo xtask`) that runs every feature against a real headless Factorio, plus an evaluation suite that measures how a local model (Qwen3.5-9B) does on real tasks.

The mod is called `ai-engineer-nayfall` ("AI Engineer (Nayfall version)") so it doesn't clash with the original `ai-engineer` on the Factorio mod portal. The two can't run together: this mod declares the original incompatible, and installing it from the app disables the original in your mod list (its files stay). The helper app, its binaries (`ai-engineer`, `ai-engineer-desktop`) and its settings folder keep their names.

**A save that used the earlier fork under the old mod name `ai-engineer` loses the engineer's state** when loaded with this mod (Factorio keeps a mod's saved data under its name): the engineer is created again, goals and memory start empty. Buildings, items and the map stay.

## Install

1. **Download the app** for your system from this fork's [releases](https://github.com/Nico2433/ai-engineer-nayfall-version/releases):
   - **Linux:** `AI-Engineer-<version>-x86_64.AppImage` (make it executable and run it). It holds both the window and the console (`./AI-Engineer-<version>-x86_64.AppImage cli ...`).
   - **Windows:** `AI-Engineer-<version>-windows.exe`: one file, no installer. Put it in a folder of yours and double-click it: that opens the window. The same file is the console: `AI-Engineer-<version>-windows.exe cli <command>` (for example `cli --help`, `cli mod install`; from cmd.exe use `start /wait "" AI-Engineer-<version>-windows.exe cli <command>`, because a window program doesn't make cmd wait for it; PowerShell: `Start-Process -Wait -NoNewWindow`). It isn't signed by Microsoft, so SmartScreen may warn you: "More info" → "Run anyway". The Windows build is cross-compiled and checked in a test VM, not yet on many real machines.
   - **macOS:** no build is published. You can build it from source (below); it hasn't been tested there.
2. **Install the mod** from the app: Settings → Factorio mod, or `ai-engineer mod install` (with the AppImage: `./AI-Engineer-<version>-x86_64.AppImage cli mod install`; with the Windows file: `AI-Engineer-<version>-windows.exe cli mod install`). It writes the mod into Factorio's mods folder (`%APPDATA%\Factorio\mods`, `~/.factorio/mods`, or Steam's Flatpak folder), removes any other copy of `ai-engineer-nayfall`, enables it and disables the original `ai-engineer` if it was enabled (it is never deleted). Other mods are never touched. `FACTORIO_MODS` points it at another folder (a portable install, a custom `write-data`).
3. **Choose your model** in the app's setup (see [Models](#models)).
4. **Let the app turn on RCON** in Factorio's `config.ini` (close Factorio first). It saves a backup next to it.
5. In Factorio, **host a multiplayer game**. A private one is fine; single player doesn't open RCON.
6. Type `/ai-pair <code>` with the code the app shows. Your engineer appears next to you. In a game with friends, each friend types the code of *their own* app; the models used are those of the app you pair with. `/ai-unpair` lets it go (an admin may name another player).

**Friends joining your game** need the same mod, byte for byte. Send them the zip from `ai-engineer mod zip <path>` (or the release's mod zip).

## Talking to it

- `/ai <message>` sends a quick message (it also shows in game chat as "you → engineer: message"); the reply comes back in game chat when the chat window is closed. `/ai` on its own just says how to use it. The **AI Engineer** button on the shortcut bar (or Ctrl+Shift+E) opens the chat window, with the log, the task and goal list, the model picker and the Stop button.
- `/ai stop` stops what it's doing, its build order and its goals.
- `/ai clear` starts a new conversation (the engineer forgets the chat; nothing in your game changes, and its memory stays).
- `/ai autopilot` turns the autopilot on or off.
- `/ai help` lists every command and the map settings in effect.
- Ping the map or paste `[gps]` links in a message to point at things: "the gear is in these chests", "clear this nest". Coordinates written as `x,y` count too.

Its replies appear in the chat window, or in game chat when the window is closed.

## What it can do

### Automate things (goals)

Ask it to automate something ("automate electronic circuits at 1/s", "set up iron plates") and the mod plans it from the loaded game: the research, the recipes, the machines and how many, power, and where they fit. It builds the line, feeds what it can't belt, and only marks the goal done once the machines have really made the rate for a whole minute. Goals run in the mod with no model requests, with autopilot on or off, and survive saves.

What it builds today: columns of assemblers and furnaces, drill lines on belts, self-running burner lines, pumpjacks and single fluid chains, farms with agricultural towers (including self-seeding ones like Lignumis' gold stromatolites), recycler cells on Fulgora. A goal that doesn't fit builds the largest column that does and says the rate it reaches. Each goal says honestly what is automated and what the engineer carries by hand.

What it doesn't do yet: advanced oil processing and cracking, several fluid inputs into one machine, piped steam machines (Lignumis' steam science), large scaled-out factories. Those goals block with the reason.

### Autopilot

With autopilot on, the engineer keeps busy between your requests, with no model requests:

- **On Nauvis** it runs a build order: burner drills and furnaces for iron, copper, coal and stone; steam power; a lab; red science in an assembler; a coal belt to the boilers; electric drills replacing burner ones; more power when it runs short. Then it automates the next science pack as a goal and researches what its science can pay for.
- **On other planets** it reads the research frontier and works toward the planet's first science pack: Lignumis' wood science, Obsidiax's red science with its rock farms and obsidian-cube fuel, Fulgora's recycling and red science from a sorting cell.

It goes furthest on Nauvis up to green science. Past that, expect it to slow down or report what it's blocked on.

### Defense and extermination

- `defense arm` gathers its own loadout from your chests (the ones you ping, and its memory's kit chest): the best armor, its equipment grid planned by sustained power with batteries for bursts and no empty cells, and three guns chosen for the threat (a general gun, an area weapon and a heavy gun for the priority enemy), with ammo picked against the enemies' resistances and your research bonuses. `defense stow` puts away what it doesn't need.
- `fortify` builds a ring of turrets (chosen for the threat, the toughest in front, narrow-arc turrets facing it) with walls, loads them with ammo sized to the attack, and keeps them loaded.
- `clear` attacks nests and worms: by a point you ping, the nearest group, or the ones your pollution reaches. It picks artillery, turret creep, a vehicle, a siege (a fortified position outside every reach, sniping worms first, support turrets filtered to the target) or, as a last resort, an atomic rocket aimed at the spawners and outrun. It hunts the survivors and refuses fights its estimate says it can't win, saying what's missing.
- In a fight it keeps moving (strafing across acid, out of poison clouds), throws grenades and slowdown capsules where the group will be, drops combat robots chosen for the threat, never fires an area weapon whose blast reaches itself or your buildings, and retreats when outmatched.
- It notices when it or your base is attacked, reacts, and tells you. It drives cars, tanks and spidertrons (modded ones too), fights from them on the move, and repairs what it bumps into.
- On planets with lightning it shelters under attractors or places its own rods.
- When it dies it respawns (also while you're in the map editor), and recovers its corpse in one grab when the way is safe.

All choices come from the game's prototypes, so modded biters, turrets, weapons and vehicles are handled the same way.

### Memory

The engineer keeps a short memory in your save:

- **Chests by role:** "this chest is yours for storage" (`kit`, `build`, `storage`, `ammo`). It stores surplus in the storage chest, builds from the build chest, and swaps its building items for its kit before a fight.
- **Places:** "this is the iron outpost". Tools accept place names; places tied to a goal follow it if it moves. `home` and `base` are always known.
- **Vehicles:** "this tank is yours", "move your tank to the iron outpost", and "if your tank breaks, build a new one".
- **Your standing orders**, shown to the model every turn. Anyone who may talk to the engineer may give one (you are told, and it shows who); the engineer's own notes are capped and expire.

Gone chests and vehicles are dropped with a note in chat.

### More

- **Several engineers** per player (map setting *Engineers per player*, default 3): `/ai list`, `/ai select`, `/ai create`, `/ai remove`, `/ai assign`, or the picker in the chat window. Other players can talk to an engineer you assign them, or to any if the map settings allow it.
- **Switching models** in game: `/ai model` lists them, `/ai model <name>` switches the selected engineer.
- `/ai name <name>` names your engineer. `/ai world` describes what the planet offers around home.
- **Filming:** `/ai-cam` follows your engineer with the camera, and `/ai-timelapse` saves screenshots for a timelapse.

`/ai-timelapse` saves a screenshot following your engineer every 3 seconds, with your screen's windows (keep the chat window open). `/ai-timelapse wide` takes a wide shot centered where you're standing instead, and `/ai-timelapse both` takes both. A number sets the seconds between frames, and a second one the wide shot's zoom: `/ai-timelapse both 5 0.2`. Type it again to stop. Frames are JPEGs of a few hundred KB each. The screenshots go into `%APPDATA%\Factorio\script-output\ai-engineer-timelapse` (on a Mac, `~/Library/Application Support/factorio/script-output/ai-engineer-timelapse`), always at midday so night doesn't flicker. To turn them into a video, use ffmpeg (the game prints the command when you stop).

### Map settings

Settings → Mod settings → Map (admins can change them during the game):

- **Teleport the engineer when it's stuck** (on).
- **Who can talk to engineers** (owner only), **Whitelist**, **Blacklist**.
- **Allow cheats** (off): also needs the app to offer them for that model, and only for the owner's requests.
- **Keep pollution away from nests** (on): with autopilot on, holds back drills and buildings so pollution doesn't reach nests.
- **Chart the map around engineers** (on): reveals the map around each engineer as a player's character would (radars aside, a script character charts nothing by itself).
- **Take from the force's production** (off): lets the engineer take from your automated chests and belts. Chests you point at in a request, or give it in its memory, are always usable.

## Models

The app asks for your model the first time; `--setup` (or the desktop window's settings) changes it later. Every model you set up stays available for switching.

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

### Option D: a coding CLI (Claude Code, Codex, OpenCode)

If you already pay for Claude Code or Codex, or use OpenCode (free, no account), the engineer can play through it with no API key in this app. The CLI runs headless with its own tools turned off and only the game's tools available, in a private home per conversation. Details, flags and what is checked: [docs/coding-clis.md](docs/coding-clis.md).

### Switching models

Every model you've set up stays available: the Claude models (once you've given a Claude key) and each local or OpenAI-compatible model you chose in setup (running `--setup` again and choosing another one adds it, without forgetting the earlier ones or their keys). In the app's window, type `model` to list them (the active one marked `*`) and `model <name>` to switch, for example `model claude-sonnet` or `model local-qwen3-4b`. In game, the owner can do the same with `/ai model` (the list) and `/ai model <name>`, or pick a model in the list in the chat window's title bar (the one being switched to is shown beside it). Only the player who paired the app can switch it: other players are refused and never see the list. The switch happens once your engineer's current turn ends; your messages, Stop and the chat keep working meanwhile. The choice is saved in `config.json` (still without keys), so the app starts with it next time. If the new model's key can't be read, the switch is refused and the old model stays.

Your engineer keeps one conversation. When the new model can't read the old conversation as it is (Claude and local models store it differently), it gets a short summary instead: who asked for what, what was said and what got finished. It's kept small so a local model with a 32K context still has room to work.

### Cheats and reasoning effort, per model

Every model you set up has its own settings, asked in `--setup` and kept in `config.json` (no secrets):

- **Cheats** (off by default, for every kind of model: Claude, local, OpenAI-compatible, Claude Code, Codex, OpenCode): `cheat_items` puts any item in the engineer's inventory and `run_lua` **runs any Lua in your game**, so it can do anything the game's scripts can. They are offered only while the map setting "Allow cheats" is on and only for your own requests (other players' requests never get them; the mod refuses them too). For a coding CLI the cheat tools are on the local connection only in turns where they're allowed (so the CLI sees them only then); leaving them off for a coding CLI is recommended.
- **Reasoning effort**, where the backend has one: Claude (low/medium/high, as before), OpenAI-compatible servers (`reasoning_effort`, sent only when you set it; `think` stays for servers that only toggle reasoning), local models (`think` on/off), Claude Code (`--effort`), Codex (`model_reasoning_effort`) and OpenCode (it has no flag: the effort is added to the model as a variant, `provider/model#effort`, which only some models define; OpenCode refuses a model without it). The `model` list shows only name and model, never these settings.

### Cheats and reasoning effort, per model

Every model has its own settings, asked in `--setup` and kept in `config.json` (no secrets): **cheats** (off by default; `cheat_items` and `run_lua`, offered only while the map setting allows them and only for your own requests) and **reasoning effort** where the backend has one.

### Keys and passwords

Your API keys (Anthropic, an OpenAI-compatible API, a local server that wants one) and the RCON password are kept in your system's credential store: the Windows Credential Manager, the macOS Keychain, or on Linux the Secret Service (GNOME Keyring, KWallet). `config.json` only notes where each one comes from and which server it's for, never their values. A key belongs to its server: change a server's address and you're asked for its key again (an old key, or an environment variable, is never sent to a new address unless you confirm it). Server addresses can't carry a password or a `?` part; give the key when asked. Claude's key is only ever sent to `api.anthropic.com`.

- **Changing or removing a key:** start the app with `--setup`. At each key question, Enter keeps the saved one (it's never shown), `-` removes it (where a backend can do without), and typing a new one replaces it. A removed key stays removed, even if its environment variable is set. If the new settings can't be saved completely, nothing is changed: the old settings and keys stay as they were.
- **Updating from an older version:** keys and the password still in `config.json` are moved into the credential store on the first start, then removed from the file. If something goes wrong (the store gives back something else, or `config.json` can't be rewritten), the file is left as it was and the app says why; it tries again at the next start.
- **No credential store** (a server without a desktop session, a locked keyring): the app says so. The store gets 10 seconds to answer (a locked keyring may ask you to unlock it); set `AI_ENGINEER_NO_KEYRING=1` to never use it. You can give a key in an environment variable instead (`AI_ENGINEER_ANTHROPIC_API_KEY`, `AI_ENGINEER_OPENAI_API_KEY`, `AI_ENGINEER_LOCAL_API_KEY`, `AI_ENGINEER_RCON_PASSWORD`; the credential store is read first). A variable is used on its own only for that backend's default address (Claude, `http://localhost:11434`, `https://api.openai.com/v1`, `127.0.0.1:27015`); for any other address, setup asks you to confirm it once, and from then on it's used only for that address (Enter keeps using it and stores nothing), or let setup save it in `credentials.json` next to `config.json`, which is **not encrypted** (on Linux and macOS only your user can read it; on Windows it isn't limited to your user). Setup asks before doing that. Keys moved from an older `config.json` go there by themselves on Linux and macOS and move into the store once it works; on Windows they stay in `config.json` until the store works. If the store and `credentials.json` disagree, the app says so instead of picking one. A key the settings say is saved but that can't be read stops the app with a message, rather than running without it.

## Is the helper app safe?

All of its code is in this repository ([`rust/`](rust/)), under the MIT license. The release files are built from it by `rust/tools/package.sh` and `rust/tools/appimage.sh` ([docs/release.md](docs/release.md)), and each release lists the SHA-256 of every file in `SHA256SUMS.txt`. It isn't code-signed.

What it does on your computer:

- **Connects to** Factorio over RCON (`127.0.0.1:27015` unless you change it) and to the model you chose. It also reads this repository's latest GitHub release to tell you about updates (Settings → App & updates; set it to off to never look). Nothing else: no analytics or tracking. An update is installed only if it's signed with the project's key; a build without a key refuses every update.
- **Writes** its settings and saved conversations to its own folder. Keys and the RCON password go to your system's credential store.
- **Changes Factorio's `config.ini`** only if you say yes (with a backup), and **writes the mod** into Factorio's mods folder only when you install it.
- Holds local port `47613` (on `127.0.0.1`) so a second copy knows one is already running.

With cheats on, the engineer can run Lua in your game: it can change your save (keep a backup) but can't run programs on your computer.

### Starting the app automatically (Linux)

The game can't start the app. Run it from login (a systemd user service, your desktop's autostart, or the desktop app's *start with the OS* setting): it waits for you to host a game and reconnects by itself. The host then pairs with `/ai-pair <code>` (the code the app shows), or with just `/ai-pair` when they are an admin alone in the game and one app waits; with other players connected the code is always needed, so nobody else can take your app. `/ai-unpair` (or the app's *Unpair* button, or `ai-engineer unpair`) lets a pairing go; the app then shows a new code by itself.

## Building from source

```sh
cd rust
cargo build --release -p ai-engineer -p ai-engineer-desktop   # console and desktop app (the mod is embedded)
cargo xtask check                                              # format, lint, unit tests (no Factorio needed)
cargo xtask list                                               # the game test suites
cargo xtask test game                                          # one suite against a real headless Factorio
```

Project docs (decisions, roadmap, protocol, release steps) are in [docs/](docs/README.md); the code is mapped in [codemap.md](codemap.md).

## License

[MIT](LICENSE). The original AI Engineer is © Xvv; this fork's changes are released under the same license.
