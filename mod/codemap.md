# Map of `mod/`

## Responsibility and boundaries

Implements the Factorio side of AI Engineer: a second character, associated with a player, that executes tasks received from a companion application over RCON. The conversation with the model lives outside the mod; this directory maintains game state, actions, autopilot, and the owner's interface.

## Entry points and manifest

- `info.json`: identifier `ai-engineer`, title `AI Engineer`, author `Xvv`, version `0.1.4`, `factorio_version: "2.1"`, and dependencies `base >= 2.0.0` plus the optional `? obsidiax` and `? lignumis` (mods with compat support: they load before ours when present and change nothing when absent). These version requirements are separate manifest fields.
- `control.lua`: runtime entry point; imports `util`, `engineer`, `jobs`, `gui`, `bridge`, `autopilot`, `director` and the compat loader (`scripts/compat/loader.lua`, ticked from `on_tick`) from `scripts/`. Registers commands and events and delegates their logic to those modules.
- `settings.lua`: declares this directory's only Factorio setting.
- `thumbnail.png`: mod image.
- `locale/en/locale.cfg`: available localized text, currently only in English.
- `changelog.txt`: release history.

## Persistent state and lifecycle

`init_storage()` preserves existing values using `or` and initializes:

- `seq` and `events`: sequence and events for the application.
- `apps` (application → owner), `pairing` (code → application/tick), and `engineers` (owner → character record).
- `path_requests`, `chat_log`, `status`, `keep_busy`, `options`, and `ai_turn`.
- `cams` and `timelapses`, indexed by player.
- `session`: game identity built from the first surface's seed and the tick, in hexadecimal; the application uses it to separate conversations by game.

`script.on_init` calls that initialization. `script.on_configuration_changed` also runs it and, for each existing engineer, provides the starting equipment again, arms, and decorates it; it does not replace the persistent tables. This file does not register `on_load`.

During pairing, `bridge.pair` consumes a pending code, removes the owner's previous associations, registers the application, creates the engineer if missing, and opens the chat. Codes expire after 36,000 ticks. When the engineer dies, its job/crafting references are canceled, the surface where it died is saved, and an event is emitted; its inventory remains in the corpse. Every 120 ticks, a respawn in the starting area is attempted if the owner is connected and has a character or remote controller.

## Event registration in `control.lua`

| Registration | Delegation or effect |
| --- | --- |
| `on_tick` | Runs `jobs.tick(event)`, `gui.tick()`, `director.tick(event)`, `compat.tick()` and `base_supply.tick()` (the force-production scans asked for, within their per-tick budget), in that order. |
| `on_nth_tick(30)` | `autopilot.tick`: chooses autonomous work when appropriate. |
| `on_nth_tick(120)` | Checks for engineers without a valid entity, respawns them, and emits `engineer_respawned`. |
| `on_script_path_request_finished` | `jobs.path_finished`. |
| `on_pre_player_left_game` | `director.player_left`, to clean up the player's camera/capture session. |
| `on_player_joined_game` | `gui.refresh`, rebuilding old panels if needed. |
| `on_gui_click` | Validates the element, notifies `gui.clicked`, and dispatches close, send, stop, clear, and resize actions. |
| `on_gui_hover` / `on_gui_leave` | `gui.hover`, to control log following. |
| `on_gui_checked_state_changed` | The `aie_keep_busy` checkbox calls `bridge.set_keep_busy`. |
| `on_gui_confirmed` | Enter in `aie_message` sends the text through `bridge.player_says`. |
| `on_entity_died` | Records enemy attacks with `autopilot.attacked`; recognizes engineer character deaths and emits `engineer_died`. |
| `on_research_finished` | Emits `research_finished` for valid engineers of the same force, including when research is completed by a script. It is reported on the next turn, without waking it. |
| `on_player_died` | If the player has an engineer, emits `owner_died` with the available cause. |

The `on_entity_died` subscription filters for characters, mining drills, furnaces, assembling machines, poles, boilers, generators, offshore pumps, labs, inserters, containers, belts, pipes, and ammo turrets. It only forwards an attack to `autopilot.attacked` when `event.force.name == "enemy"`.

## Commands and message flow

| Command | Behavior |
| --- | --- |
| `/aie <json>` | Console/RCON-only channel: rejects calls with `player_index`, parses JSON with `pcall`, passes the request to `bridge.handle`, and returns JSON through `rcon.print`. |
| `/ai` | Toggles the window if the player has an engineer or an associated application; otherwise displays the pairing notice. |
| `/ai <message>` | Passes the text to `bridge.player_says`; errors are returned to the player. |
| `/ai-pair <code>` | Accepts a numeric code optionally surrounded by spaces and calls `bridge.pair`. |
| `/ai-cam [zoom]` | Delegates to `director.cam_command`: follows the engineer with a spectator camera; repeating without zoom restores the player. An explicit zoom adjusts an already active camera; it is clamped to 0.1–4. |
| `/ai-timelapse [follow\|wide\|both] [seconds] [wide zoom]` | Delegates to `director.timelapse_command`: captures while following the engineer, from a fixed point, or both. The default mode is `follow`; repeating while active stops it. Saves captures under `script-output/ai-engineer-timelapse/<session>-<tick>/`. |

Chat and command input share `bridge.player_says`: it trims whitespace, ignores empty input, and limits messages to 2,000 bytes (Lua's string length). `stop` cancels the current work, pauses goals, and disables autopilot; `clear` cancels the current work, clears the panel, and emits `reset` for a new conversation, without deleting structures. `autopilot`, `busy`, and `keep busy` toggle autonomous mode. Normal messages are displayed in the GUI and queued as events through `util.emit`.

The association is per owner. Map settings in `settings.lua` (admins change them in game) decide who else may send messages to the nearest engineer on their surface (`util.may_talk`: owner only, whitelist or everyone, plus a blacklist); those requests include the sender's name. The rules are the same for every model. Cheats need the `ai-engineer-allow-cheats` map setting and the app's `cheats` option; `ai-engineer-respect-pollution` turns the pollution watch off; `ai-engineer-use-force-production` (default off) lets engineers take from the force's automated production (`scripts/base_supply.lua`).

## Settings and defaults

| Name | Type / scope | Default | Usage |
| --- | --- | --- | --- |
| `ai-engineer-teleport-when-stuck` | `bool-setting`, `runtime-global`, order `a` | `true` | `scripts/jobs.lua` checks `settings.global[...] .value` to allow teleportation when it cannot resolve movement. |
| `ai-engineer-use-force-production` | `bool-setting`, `runtime-global`, order `g` | `false` | `scripts/base_supply.lua` (`on`): engineers take from the force's automated production within 64 tiles; off, only from their own storage and machines as before. |

Autopilot is considered disabled if `storage.keep_busy[engineer id]` is not exactly `true`; its checkbox and commands modify per-engineer state, not this global setting.

## GUI and runtime modules

`scripts/gui.lua` builds the private, movable `aie_panel` on `player.gui.screen`. It includes a status indicator, estimated cost when present in the status sent by the application, an Autopilot checkbox, size, new chat, and close buttons, history, input, Send, and Stop.

- Keeps at most 100 entries and truncates log notes to 300 characters.
- Offers four log width/height sizes: 400/84 (default), 520/200, 680/360, and 860/520.
- The layout version `LAYOUT = 9` allows old saved panels to be rebuilt; resizing preserves typed text.
- Checks indicators every 15 ticks: red for attack/combat/death, yellow when thinking, green when working, and blue when idle.
- Delays scrolling until the engine lays out the lines; hovering over the log holds it for up to 600 ticks.

`engineer` manages the character and its equipment; `jobs` executes tasks and resolves paths; `autopilot` maintains autonomous activity between requests; `director` manages the camera and captures. `bridge` connects those capabilities and the tools in `scripts/tools.lua` to RCON requests. `util.emit` is the shared entry point for message and game-event notifications.

## Locale and history

`locale/en/locale.cfg` contains the sections `[mod-name]`, `[mod-description]`, `[command-help]`, `[ai-engineer]`, `[mod-setting-name]`, and `[mod-setting-description]`. `control.lua` references keys for help text and the `not-paired` notice; many GUI strings and module errors are still written directly in English. The localized description mentions Claude and the companion application; the manifest uses a generic AI description.

`changelog.txt` records, dated `30. 10. 2026`:

- **0.1.4:** addition of the thumbnail.
- **0.1.3:** the application asks for all settings at each startup, using previous answers as defaults; availability for Apple Silicon and Intel Macs; the timelapse message indicates Windows and Mac folders.
- **0.1.2:** first public beta.

The application changes described in that history do not imply new Factorio settings in `settings.lua`.
