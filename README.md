# AI Engineer (Nayfall version)

A second engineer for Factorio 2.1 that plays alongside you. Tell it what you want in chat ("automate green science", "clear the nest I pinged", "arm yourself from these chests") and it walks, mines, crafts, builds and fights like a player, using only what it carries or what you let it take.

The engineer is a mod. A small app on your computer connects it to the AI model you choose: one running on your own machine, Claude, any OpenAI-compatible API, or a coding CLI you already use. The mod does the planning, building and fighting by itself, so it works with a small local model too.

It is a beta, and a fork of [AI Engineer](https://github.com/jhacc/ai-engineer) by Xvv (see [About this fork](#about-this-fork)).

## Install

1. **Download the app** from the [releases](https://github.com/Nico2433/ai-engineer-nayfall-version/releases):
   - **Linux:** `AI-Engineer-<version>-x86_64.AppImage`. Make it executable and run it.
   - **Windows:** `AI-Engineer-<version>-windows.exe`, one file, no installer. Put it in a folder of yours and double-click it. It isn't signed by Microsoft, so SmartScreen may warn you: "More info" → "Run anyway".
   - **macOS:** no build; you can try it from source.
2. **Install the mod** from the app: Settings → Factorio mod. It goes into Factorio's mods folder and is enabled; your other mods aren't touched, except that the original `ai-engineer` is disabled, because the two can't run together.
3. **Choose your model** ([Models](#models)).
4. **Let the app turn on RCON** in Factorio's `config.ini`, with Factorio closed. It keeps a backup.
5. **Host a multiplayer game** in Factorio. A private one is fine; a single-player game doesn't open RCON.
6. Type `/ai-pair <code>` with the code the app shows. Your engineer appears next to you.

**Friends who join** need the same mod, byte for byte: send them the mod zip of the release. They don't need the app to talk to your engineer. A friend who wants an engineer of their own, played by their own model, runs the app too and connects it to the host's RCON.

## Talking to it

- `/ai <message>` from the chat. The reply comes back in the chat.
- The **AI Engineer** button on the shortcut bar, or Ctrl+Shift+E, opens the window: the conversation, its tasks and goals, the engineers, the models and the Stop button.
- **Point at things:** ping the map or paste a `[gps]` link in the message. "The gear is in these chests", "clear this nest". `x,y` works too.

| Command | What it does |
|---|---|
| `/ai stop` | Stops what it is doing, its plans and its goals |
| `/ai clear` | Starts a new conversation; its memory and goals stay |
| `/ai autopilot` | Autopilot on or off |
| `/ai model [name]` | Lists your models, or switches |
| `/ai list`, `select`, `create`, `remove`, `assign`, `unassign`, `name` | Several engineers |
| `/ai supply [gps]` | Takes what the current job needs from that chest |
| `/ai world` | What this planet offers |
| `/ai help` | Every command, and the map settings in effect |
| `/ai-pair`, `/ai-unpair` | Connects and releases the app |
| `/ai-cam`, `/ai-timelapse` | Follows it with the camera; saves pictures for a video |

## What it can do

**Automate an item.** "Automate electronic circuits at 1/s". The mod plans it from the game you have loaded: research, recipes, machines, power and where it all fits. It builds it and calls it done only after measuring the rate for a minute. It makes columns of assemblers and furnaces, drill lines on belts, farms that replant themselves, recycling on Fulgora, and oil from the well to plastic, with advanced processing and cracking. If it doesn't fit, it builds what fits and says the rate. It says what is automatic and what it still carries by hand.

**Mine a patch** at the rate you ask, with a drill field fitted to its shape.

**Build a blueprint** it holds, finds in its chests, or that is in the game's library or yours. It gathers what is missing. It also builds the ghosts you place.

**Keep busy by itself** with autopilot. On Nauvis it goes from burner drills to green science; on other planets it works toward their first science pack. Past that, expect it to slow down.

**Arm itself** from the chests you point at: armor, a grid planned by its power, guns and ammo chosen against the enemies it will meet, robots, repair packs. Afterwards it puts back what it doesn't need.

**Defend a place.** Turrets chosen and placed by the threat, walls, ammo kept loaded, artillery. It notices attacks, reacts and tells you.

**Clear nests** you ping, the nearest ones, or those your pollution reaches: on foot, with turrets, artillery, a car, a tank or a spidertron. It estimates the fight first, and when it would lose it says what is missing.

**Drive** cars, tanks and spidertrons, and bring from afar any vehicle a player could drive from the map.

**Travel to other planets** by rocket and ship with a player's limits: only its armor and guns go along. It can send its own ship somewhere, and puts its schedule back.

**Survive.** It respawns and recovers its things when the way is safe, shelters from lightning, and knows what freezes on cold planets.

**Remember**, saved with your game: its chests by role (gear, building, storage, ammo), its vehicles and ship, places by name, and your standing orders ("if your tank breaks, build a new one").

Everything is read from the loaded game, so modded items, planets, enemies, turrets and vehicles work the same way. It is tested on Nauvis, Gleba, Gleba Reborn, Fulgora, Fulgora Extended, Lignumis and Obsidiax, and with several combat mods.

**What it doesn't do yet:** trains, turrets fed by belts, machines fed by piped steam, large factories that grow by themselves.

## Playing with others

- **Who may talk to your engineer** is a map setting: only you (the default), a whitelist, or everyone; plus a blacklist. `/ai assign` gives one engineer to one player.
- Whoever may talk to it may also stop it, send it on a trip, and tell it what to remember; you are told who did. If that goes wrong, take the permission away: what they ordered stops counting.
- **Only you** change its model, allow cheats, switch autopilot, clear the chat, and create or remove engineers.
- With a paid model, you pay for everybody's messages.

### Map settings

Settings → Mod settings → Map:

| Setting | Default |
|---|---|
| Who can talk to engineers, Whitelist, Blacklist | Owner only |
| Engineers per player | 3 |
| Teleport the engineer when it's stuck | On |
| Take from the force's production: it may take from your automated chests and belts. Chests you point at are always allowed | Off |
| Keep pollution away from nests, with autopilot on | On |
| Chart the map around engineers | On |
| Allow cheats: also has to be on for that model in the app, and only for your own requests | Off |

## Models

The app asks for a model the first time. You can set up several and switch with `/ai model` or in either window; each engineer can have its own. A new model gets a summary of the conversation. Every model has its own reasoning and cheats settings.

### A free model on your computer

No account and no cost, but it needs a graphics card, and it makes more mistakes than a large model. The one this mod is tested with is **Qwen3.5 9B**.

1. Install [Ollama](https://ollama.com/download) and run `ollama pull qwen3.5:9b` (a download of about 7 GB).
2. **Raise the context length to 48K or more** in Ollama's settings. It is how much the model keeps in mind. The instructions, the tools and the room for a reply take some 26K, so with less than 32K it can't play, and with 32K it forgets early. If it doesn't fit your card together with the game, use a smaller model rather than a smaller context.
3. In the app choose the local model, pick it from the list and enter the same context length.

Also works with llama.cpp (`llama-server` with `--jinja` and `-c 49152`), vLLM, LM Studio and local gateways: enter the address, and the app lists the models and detects the kind of server.

### Claude, or any OpenAI-compatible API

They play better, and are billed to your account. For Claude, paste a key from [console.anthropic.com](https://console.anthropic.com/settings/keys); in a workspace with a spend limit the cost stays predictable. For others (OpenAI, OpenRouter...), give the address including `/v1`, the key, the model and its context length. The app limits how many turns the engineer takes by itself after each message.

### A coding CLI: Claude Code, Codex, OpenCode

Plays with the CLI you already have, without a key in this app. OpenCode also has free models, without an account. The CLI's own tools are turned off; only the game's are available. Details: [docs/coding-clis.md](docs/coding-clis.md).

## Is the app safe?

All the code is in this repository ([`rust/`](rust/)), and each release lists the SHA-256 of its files.

- **It connects** to your game, to the model you chose, and to GitHub to look for updates (you can turn that off). No analytics.
- **Updates** are installed only if they carry this project's signature.
- **Keys** are kept in your system's credential store (Windows Credential Manager, macOS Keychain, GNOME Keyring or KWallet), never in the settings file or the logs. A key is only sent to the server it was given for. Without a store, use environment variables (`AI_ENGINEER_ANTHROPIC_API_KEY`, `AI_ENGINEER_OPENAI_API_KEY`, `AI_ENGINEER_LOCAL_API_KEY`, `AI_ENGINEER_RCON_PASSWORD`) or, if you accept it in setup, a private file that isn't encrypted.
- **It changes** Factorio's `config.ini` and the mods folder only when you say so.
- **With cheats on**, the model can run Lua inside your game, so it could damage the save. It can't run programs on your computer.

## The console, and starting with the system

The same file has a console: `./AI-Engineer-<version>-x86_64.AppImage cli --help`, or on Windows `start /wait "" AI-Engineer-<version>-windows.exe cli --help`. It can do what the window does.

The app can start with your system (Settings → App & updates). It waits for you to host a game and reconnects by itself.

## Building from source

```sh
cd rust
cargo build --release -p ai-engineer -p ai-engineer-desktop   # the console and the window, with the mod inside
tools/xtask.sh check                                          # format, build, unit tests (no Factorio needed)
tools/xtask.sh list                                           # the tests against a real headless Factorio
```

How it is built: [codemap.md](codemap.md). Decisions, open work and release steps: [docs/](docs/README.md).

## About this fork

[jhacc/ai-engineer](https://github.com/jhacc/ai-engineer) by Xvv introduced the idea: a second character driven by an AI, an early-game autopilot and goals for the first science packs. This fork keeps the idea and the license, and rewrote most of the rest: the app (in Rust, with a window), the logic (in the mod, read from the loaded game), and combat, memory, several engineers, other planets and travel.

The mod is called `ai-engineer-nayfall`. A save that used an earlier fork under the name `ai-engineer` keeps its map and buildings, but the engineer, its goals and its memory start again.

## License

[MIT](LICENSE). The original AI Engineer is © Xvv; this fork's changes are under the same license.
