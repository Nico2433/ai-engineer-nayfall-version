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

**Friends who join** need the same mod, byte for byte: send them the mod zip of the release. They don't need the app to talk to your engineer. A friend who wants an engineer of their own, played by their own model, runs the app too and connects it to the host's RCON. The app keeps several games (Settings → Game connection → Add another game), each password in the credential store; pick the one to play on at the top of Settings.

## Talking to it

- `/ai <message>` from the chat. The reply comes back in the chat.
- The **AI Engineer** button on the shortcut bar, or Ctrl+Shift+E, opens the window: the conversation, its tasks and goals, the engineers, the models and the Stop button. The game uses those keys for its prototype explorer, and the mod takes them over: if you use the explorer, give it other keys in Settings > Controls.
- **Point at things:** ping the map or paste a `[gps]` link in the message. "The gear is in these chests", "clear this nest". `x,y` works too.

| Command | What it does |
|---|---|
| `/ai stop` | Cancels the job and hand crafts, pauses the task queue, goals, keep-fed orders, vehicle replacement, mending of damaged buildings, its walks to chests for its kit and automatic corpse recovery, and turns off autopilot |
| `/ai clear` | Cancels the job and starts a new conversation; its memory and goals stay |
| `/ai autopilot` | Autopilot on or off |
| `/ai model [name]` | Lists your models, or switches |
| `/ai list`, `select`, `create`, `remove`, `assign`, `unassign`, `name` | Several engineers |
| `/ai color red`, `/ai color 0 128 255` | Changes the selected engineer's color: body, name and chat (owner only). Use a name or `r g b [a]` on a scale of 0–1 or 0–255. It keeps the color after respawning |
| `/ai supply [gps=x,y,surface]`, `/ai supply off` | Directs one pickup from a plain chest for a delivery, insertion or gathering job, or cancels the pickup |
| `/ai world` | What this planet offers |
| `/ai help` | Every command, and the map settings in effect |
| `/ai-pair`, `/ai-unpair` | Connects and releases the app |
| `/ai-cam`, `/ai-timelapse` | Follows it with the camera; saves pictures for a video |

## What it can do

**Automate an item.** "Automate electronic circuits at 1/s". The mod plans research, recipes, machines, power and layout from the game you loaded. For a column of assemblers or furnaces, it checks for at least 80% of the target over five game minutes, longer for slow recipes. It also builds drill lines on belts, farms that replant themselves, recycling on Fulgora, and oil from the well to plastic, with advanced processing and cracking. It reports rate limits and says what it still carries by hand.

**Use your main bus.** Ping it and ask “Automate green science from this bus.” The engineer sizes the block from the spare output it measures and tells you if an ingredient is missing. With *Take from the force's production* on, it can also look for a bus near home. Cancelling leaves the machines in place and the engineer tries to remove the connections it built.

**Choose a site.** "Automate gears near 120,40." The engineer looks for room around those coordinates. If a goal stopped for lack of room (`NO_PLACEMENT`), try "Resume goal g1 near 150,80." For a farm, point at an existing agricultural tower to use it.

**Keep machines fed.** "Keep the labs supplied and the furnaces fueled within 30 tiles of my ping." This is a standing order, even with autopilot off. You can ask for just science packs for the current research, just fuel, or both. By default it checks within 60 tiles of home. It checks your force's labs and fuel-burning furnaces, boilers, drills, assemblers and inserters, whoever built them.

**Craft by hand.** It can fetch missing materials from its own stock, chests you give it and, if allowed, the base's production. If a ping is its only permission to use a chest, it takes just what the order needs. After `/ai stop`, standing orders, walks to chests for its kit and automatic crafting for the kit, turret upkeep and autopilot wait for a new message or for you to turn autopilot on. It can still craft armor and lightning protection for itself.

**Mine a patch** at the rate you ask, with a drill field fitted to its shape. When mining by hand it reports what it gained and skips plants in agricultural towers' fields.

**Build a blueprint.** Ask what's available, then give the name and ping the site. It reads blueprints and books in its pack, in chests it can use, in the shared library and in the library of the player asking. It pastes ghosts and builds just those, reporting what it skipped. It doesn't deliver requested modules or fuel. You can also ask it to build ghosts you placed.

**Keep busy by itself** with autopilot. On Nauvis it goes from burner drills to green science; on other planets it works toward their first science pack. Past that, expect it to slow down.

**Arm itself** from the chests you point at: armor, a grid planned by its power, guns and ammo chosen against the enemies it will meet, robots, repair packs. Afterwards it puts back what it doesn't need.

**Defend a place.** Ping the spot and ask for a fortification, with a loaded artillery turret if you like. It sizes the defenses for the expected attack, reports gaps in the walls and reloads by hand. When idle, it repairs damage near home.

**Clear nests** you ping, the nearest ones, or those your pollution reaches: on foot, with turrets, artillery, a car, a tank or a spidertron. It estimates the fight first. Guns in range can shell a whole group together. If you ask it to shell nests, it checks how to hold the gun against the counterattack before firing.

**Drive** cars, tanks and spidertrons. It can call an empty vehicle on the same planet if it supports remote driving, has fuel and has a safe route. You can also send several spidertrons together to a spot or to clear nests.

**Travel to other planets.** Once space travel is unlocked, tell it which ship is its own. It needs a ready rocket and chest space for its pack and ammo. It takes only worn armor and unloaded guns, rides in the hub and lands by pod at the landing pad or the planet's spawn. It follows the ship's schedule unless you ask it to send the ship. Then it adds a temporary stop and removes it afterwards. It won't unpause a ship. On Lignumis, the one-way wooden rocket goes to the planet set by the mods (Nauvis by default). It takes as much of the pack as fits and needs chest space for the rest.

**Survive.** It respawns and recovers its things when the way is safe, shelters from lightning, and knows what freezes on cold planets.

**Remember**, saved with your game: several named chests per role (gear, building, storage, ammo), vehicles, ship, places and standing orders ("if your tank breaks, build a new one"). Each planet has its own home and building plans.

One ping can give a role to several chests: it includes chests within 4 tiles and their touching groups. A name goes to the nearest one. It remembers up to 12 chests in all. You can also say "Remember this as peat production, radius 10." Chests in a saved place (default radius 4) can supply crafts, fuel and lab packs even with the map setting below off.

It reads items, recipes, enemies and equipment from the loaded game, including mods. It is tested on Nauvis, Gleba, Gleba Reborn, Fulgora, Fulgora Extended, Lignumis and Obsidiax, and with several combat mods.

On Lignumis it can run steam assemblers from an existing steam line or its own desiccation furnace.

**What it doesn't do yet:** trains, turrets fed by belts, large factories that grow by themselves.

## Playing with others

- **Who may talk to your engineer** is a map setting: only you (the default), a whitelist, or everyone. `/ai assign <id> <player>` also grants access under Owner only. The blacklist overrides all guest access.
- Guests share the conversation. They can stop the engineer, direct a pickup, send it on a trip and set what it remembers. You get a notice for stops, trips and memory changes.
- Guests share three standing orders per engineer. Your orders take priority. Revoking access puts that guest's orders on hold, including vehicle replacement and feeding machines. Restoring access makes them count again. A note it takes on a guest's request is marked as theirs and is set aside the same way.
- **Take turns when sharing an engineer.** If messages arrive together, the first guest's permissions apply. A guest's message can switch a turn to guest permissions immediately. Your own message won't switch it back while the turn is running.
- **Only you** choose the model, allow cheats, turn on autopilot, clear the chat, edit the queue and goals in the window, and manage engineers.
- With a paid model, you pay for everybody's messages.

### Map settings

Settings → Mod settings → Map:

| Setting | Default |
|---|---|
| Who can talk to engineers, Whitelist, Blacklist | Owner only |
| Engineers per player | 3 |
| Teleport the engineer when it's stuck | On |
| Take from the force's production: lets it use machine outputs, harvests, automatically filled chests, belt ends feeding them and cargo landing pads. It can check distant chests and look for a main bus near home. You can still give it a chest or ping a bus with this off | Off |
| Keep pollution away from nests, with autopilot on | On |
| Chart the map around engineers | On |
| Allow cheats: also has to be on for that model in the app. Only for your requests, with no active guest orders or notes. After another player has written, only when your own message asks | Off |

## Models

The app asks for a model the first time. Set up several and switch with `/ai model` or in either window. Each engineer can have its own model. The new model keeps the conversation if it can read it, or gets a summary. Changes saved in **Model & keys**, including a replacement key, apply on the next turn.

Load an older save and the model no longer sees later turns. They stay in the app's conversation file, so loading the newer save brings them back.

### A free model on your computer

No account or API bill. A graphics card helps with speed. Small models make more mistakes than large ones. The one this mod is tested with is **Qwen3.5 9B**.

1. Install [Ollama](https://ollama.com/download) and run `ollama pull qwen3.5:9b` (a download of about 7 GB).
2. **Set the context length to at least 32K, preferably 48K or more**, in Ollama's settings. With thinking on, instructions, tools and room for a reply can take about 26K. The app summarizes older messages and warns when little room remains. If the model and game don't fit together, try a smaller model rather than a shorter context.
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

## Documentation

- [How it works](docs/how-it-works.md), and [every action step by step](docs/flows/README.md)
- [Code map](codemap.md)
- [All project docs](docs/README.md), including decisions, open work and release steps

## About this fork

[jhacc/ai-engineer](https://github.com/jhacc/ai-engineer) by Xvv introduced the idea: a second character driven by an AI, an early-game autopilot and goals for the first science packs. This fork keeps the idea and the license, and rewrote most of the rest: the app (in Rust, with a window), the logic (in the mod, read from the loaded game), and combat, memory, several engineers, other planets and travel.

The mod is called `ai-engineer-nayfall`. A save that used an earlier fork under the name `ai-engineer` keeps its map and buildings, but the engineer, its goals and its memory start again.

## License

[MIT](LICENSE). The original AI Engineer is © Xvv; this fork's changes are under the same license.
