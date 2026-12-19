# Map of `mod/`

## Responsibility and boundaries

Implements the Factorio side of AI Engineer: second characters (several per owner), associated with a player, that execute tasks received from the companion Rust app over RCON, and own the game logic (tool catalog, jobs, goals, autopilot, defense, memory). The conversation with the model lives outside the mod; this directory maintains game state, actions, autopilot, and the owner's interface. Protocol: [docs/protocol-8.md](../docs/protocol-8.md).

## Entry points and manifest

- `info.json`: identifier `ai-engineer-nayfall`, title `AI Engineer (Nayfall version)`, author `Nayfall, based on AI Engineer by Xvv`, incompatible with the original (`! ai-engineer`), `factorio_version: "2.1"`, dependencies `base >= 2.0.0` plus the optional `? obsidiax` and `? lignumis` (mods with compat support: they load before ours when present and change nothing when absent). The version (`0.2.76` at this commit) is the project's only version source; `rust/tools/sync-version.sh` copies it into the Rust workspace.
- `control.lua`: runtime entry point (thin): sets the generational collector, requires `util`, `engineer`, `jobs`, `gui`, `bridge`, `autopilot`, `goals`, `director`, `corpse`, `tasks`, `tools`, `world`, the compat loader, `marks`, `roster`, `base_supply`, `farm`, `outpost`, `defense`, `chart`, `storm`, `memory` and `replace` in that order (the load order), then the `scripts/events/` parts. Each event is registered in exactly one part (a later `script.on_event` for the same event replaces the earlier).
- `scripts/events/`: `events_boot` (storage set-up, `on_init`, `on_configuration_changed`), `events_commands` (`/aie`, `/ai`, `/ai-pair`, `/ai-cam`, `/ai-timelapse`, the toggle key and shortcut), `events_ticks` (`on_tick` and every `on_nth_tick`), `events_wiring` (jobs' hook fields, `on_object_destroyed`, the tower events, path results), `events_gui` (window events, joining and leaving players), `events_combat` (`on_entity_died`, `on_entity_damaged`, `on_post_entity_died`), `events_build` (build, mine, rotate and destroy events that feed goals), `events_world` (setting changes, research, surfaces, forces, the owner dying).
- `settings.lua`: the map settings (below).
- `data.lua`: the shortcut-bar button and the `ai-engineer-toggle` key (Ctrl+Shift+E, rebindable) that open and close the chat window, and the window's own sprites (`graphics/`: `size.png`, `log-lines.png`, `tasks.png`, `shortcut-x24/x56.png`).
- `data-final-fixes.lua`: copies the game's Tips and Tricks into a `mod-data` prototype (`ai-engineer-tips`) for `scripts/ui/tips.lua`; final fixes so tips other mods add are included.
- `thumbnail.png`: mod image.
- `locale/en/locale.cfg`: localized text, currently only English.
- `changelog.txt`: release history (latest entry 0.2.75, 17. 12. 2026).

## Persistent state and lifecycle

`init_storage()` preserves existing values using `or` and initializes the tables listed in [scripts/codemap.md](scripts/codemap.md) (`apps`, `pairing`, `engineers` by id, `events`/`seq`, `chat_log`, `status`, `keep_busy`, `options`, `cams`, `timelapses`, `session`, goals, world caches, ...). `session` is the game identity built from the first surface's seed and the tick, in hexadecimal; the app separates conversations by it.

`script.on_init` initializes storage and sets `storage.schema` (`engineer.SCHEMA`, 2: engineers keyed by id). `script.on_configuration_changed` initializes storage and runs, in order, `bridge.migrate_models`, `engineer.migrate` (the one-time migration from the 0.2.40 owner-keyed layout), `gui.migrate`, `goals.migrate`, `world.reset`, then gives each engineer its starting kit and equipment again. This file does not register `on_load`.

During pairing, `bridge.pair` consumes a pending code, removes the owner's previous associations, registers the app, creates the first engineer if missing, and opens the chat. Codes expire after 36,000 ticks; without a code only an admin alone in the game takes the one waiting app, five wrong codes lock a player for the window (`pair_code`); `/ai-unpair [player]` and the `unpair` op call `release`/`unbind` (engineers stay). When an engineer dies, its job/crafting references are canceled, the surface where it died is saved, and an event is emitted; its inventory remains in the corpse (`corpse.lua`). Every 120 ticks a respawn is attempted if the owner is connected, in any controller.

## Event registration (`scripts/events/`)

| Registration | Delegation or effect |
| --- | --- |
| `on_tick` | `jobs.tick`, `gui.tick`, `director.tick`, `compat.tick`, `base_supply.tick`, in that order, then the periodic jobs below: `events_ticks.SLOTS`, each run when `(tick + offset) % period == 0`; the offsets (0, 10, 20, 5) put them on different residues mod 30, so no tick runs two (`CASE=slots` in `test defense`). |
| slot 30 (offset 0) | `chart.tick`, `corpse.tick`, `tasks.tick`, then `autopilot.tick` (autonomous work when appropriate). |
| slot 90 (offset 10) | `memory.tick`, `replace.tick`. |
| slot `defense.UPKEEP_TICKS` (150, offset 5) | The defense upkeep (ammo, `kit`, `storm`). |
| slot 120 (offset 20) | Checks for engineers without a valid entity, respawns them, emits `engineer_respawned`. |
| `on_script_path_request_finished` | `jobs.path_finished`. |
| `on_object_destroyed` | `memory.destroyed` (a remembered chest or vehicle). |
| `on_tower_mined_plant` / `on_tower_planted_seed` | `farm.tower_mined` / `farm.tower_planted`: a farm's harvest and seeds. |
| `on_runtime_mod_setting_changed` | Drops `base_supply`'s cache when it is switched off; rebuilds every window when access or the engineer cap changes. |
| `on_pre_player_left_game` | `director.player_left`. |
| `on_player_joined_game`, display resolution/scale changes | `gui.refresh` / `gui.refit`. |
| `on_player_removed` | `gui.player_removed`, `marks.player_removed`, `bridge.player_removed`, and keep-busy's cached milestones of the player's engineers. |
| `on_lua_shortcut`, `ai-engineer-toggle` | `bridge.toggle_window`. |
| `on_gui_click`, `on_gui_hover` / `on_gui_leave`, `on_gui_checked_state_changed`, `on_gui_selection_state_changed`, `on_gui_confirmed` | The window: only the current window of the displayed engineer acts (`gui.is_ours`, `gui.displayed`, `util.may_use`); autopilot checkbox, picker and model lists, Enter in `aie_message` through `bridge.player_says`. |
| `on_console_chat` | `marks.record`: pings in chat. |
| `on_entity_died` (filtered to characters, drills, furnaces, assemblers, poles, boilers, generators, offshore pumps, labs, inserters, containers, belts, pipes, ammo turrets) | Enemy attacks to `autopilot.attacked` and `defense.note_attack`; engineer deaths emit `engineer_died`. |
| `on_entity_damaged` (same types plus cars and spider vehicles, and any impact; leaves at once unless the damaged thing's force is one an engineer belongs to) | `defense.vehicle_hit` (impact), then for a hostile attacker: `jobs.grab_corpse` and `defense.engineer_hit` (the engineer), `defense.ride_hit` (its vehicle), `defense.note_attack` (anything else); lightning on a character: `storm.struck`. |
| `on_built_entity`, robot/script built and revive (`goals.outlet_event` does nothing while no goal on the surface has a fluid line) | `goals.part_rebuilt` (a player restoring a fluid-line part), `goals.bump` (an agricultural tower) and `goals.outlet_event`. |
| `on_player_mined_entity`, `on_robot_mined_entity` | `compat.removed`, `goals.part_removed`, `goals.outlet_event`, `outpost.part_mined`. `script_raised_destroy` and player rotate/flip: `goals.outlet_event`. |
| `on_post_entity_died` (characters) | `corpse.post_died`. |
| `on_research_finished` / `on_research_reversed` | `research_finished` is emitted for valid engineers of the force, including when a script completes it (reported on the next turn, without waking it); world caches go stale. |
| `on_surface_deleted` / `on_surface_cleared`, `on_forces_merged`, `on_force_reset` | `world` and milestone caches and fuel caches are dropped. |
| `on_player_died` | If the player has an engineer, emits `owner_died` with the available cause. |

## Commands and message flow

| Command | Behavior |
| --- | --- |
| `/aie <json>` | Console/RCON-only channel: rejects calls with `player_index`, parses JSON with `pcall`, passes the request to `bridge.handle`, returns JSON through `rcon.print`. |
| `/ai <message>` | Passes the text to `bridge.player_says` (a quick message: the reply comes in the game chat); errors are returned to the player. `/ai help`, `stop`, `clear`, `autopilot`, `name`, `model`, `world`, `supply`, `list`, `select`, `create`, `remove`, `assign`, `unassign` are handled there. |
| `/ai` alone | Does not open the window: it says how to talk (`/ai <message>`) and where the window is (the AI Engineer shortcut-bar button or Ctrl+Shift+E). |
| `/ai-pair <code>` | Accepts a numeric code optionally surrounded by spaces and calls `bridge.pair`; no code only for an admin alone in the game with one app waiting. |
| `/ai-unpair [player]` | The player's own app; an admin may name another player (`bridge.unpair`). |
| `/ai-cam [zoom]` | `director.cam_command`: follows the selected engineer with a spectator camera; repeating without zoom restores the player. Zoom is clamped to 0.1–4. |
| `/ai-timelapse [follow\|wide\|both] [seconds] [wide zoom]` | `director.timelapse_command`: captures while following, from a fixed point, or both; repeating while active stops it. Saves under `script-output/ai-engineer-timelapse/<session>-<tick>/`. |

Chat and command input share `bridge.player_says`: it trims whitespace, ignores empty input, and limits messages to 2,000 bytes. `stop` cancels the current work, pauses goals, and disables autopilot; `clear` cancels the work, clears the panel, and emits `reset` for a new conversation, without deleting structures. `autopilot`, `busy` and `keep busy` toggle autonomous mode. Normal messages are displayed in the GUI and queued as events through `util.emit`; `marks.annotate` adds `[gps]` pings, and the app adds the `[Memory]` index to each turn.

The association is per owner. Map settings decide who else may send messages to the nearest engineer on their surface (`util.may_use`/`util.may_talk`: owner only, whitelist or everyone, plus a blacklist; an assigned player may use that engineer whatever the setting); those requests include the sender's name. The rules are the same for every model.

## Settings and defaults

All are `runtime-global` (admins change them in game); each is read live, `ai-engineer-` prefix omitted below.

| Name | Default | Usage |
| --- | --- | --- |
| `teleport-when-stuck` (bool) | `true` | `jobs.lua` allows teleportation when it cannot resolve movement on a route that exists (never a jump to another island). |
| `access` (string) | `owner` | Who may talk to engineers: owner only, whitelist or everyone (`util.may_talk`). |
| `whitelist`, `blacklist` (string) | empty | Player names; the blacklist wins over everything but ownership. |
| `max-per-player` (int 1–8) | 3 | Engineers an owner may have (`roster.cap`); lowering it removes nobody. |
| `allow-cheats` (bool) | `false` | Cheat tools need this and the app's `cheats` option. |
| `respect-pollution` (bool) | `true` | Turns the pollution watch (`pollution.lua`) on or off. |
| `use-force-production` (bool) | `false` | `base_supply.lua`: engineers take from the force's automated production within 64 tiles; off, only from their own storage and machines (and chests the owner points at, `jobs.allowed_chests`). |
| `chart-around-engineers` (bool) | `true` | `chart.lua`: engineers chart the map round themselves like a player's character. |

Autopilot is considered disabled if `storage.keep_busy[engineer id]` is not exactly `true`; its checkbox and commands modify per-engineer state, not a global setting.

## GUI and runtime modules

`scripts/ui/gui.lua` builds the private, movable `aie_panel` on `player.gui.screen` (`LAYOUT = 16`: older saved panels are rebuilt). It includes the engineer picker, a status indicator, estimated cost when present in the app's status, an Autopilot checkbox, the model lists, size (Small 520/220, Medium 640/340 default, Large 820/520, shrunk to the screen), log-lines and follow switches, new chat (two clicks), close, history, input, Send and Stop; guests get a read-only window of the shared chat.

- Keeps at most 100 entries and truncates log notes to 300 characters.
- Checks indicators every 15 ticks: red for attack/combat/death, yellow when thinking, green when working, and blue when idle.
- Delays scrolling until the engine lays out the lines; hovering over the log holds it for up to 600 ticks.

`engineer` manages identity, the character and its equipment; `jobs` executes tasks and resolves paths; `autopilot` maintains autonomous activity between requests; `director` manages the camera and captures. `bridge` connects those capabilities and the tools in `scripts/tool/tools.lua` to RCON requests. `util.emit` is the shared entry point for message and game-event notifications. Every module, one line each, is in [scripts/codemap.md](scripts/codemap.md).

## Locale and history

`locale/en/locale.cfg` contains the mod and setting names and descriptions, `[command-help]`, `[ai-engineer]` (help, usage, notices) and `[ai-engineer-roster]`. `control.lua` references keys for help text and the `not-paired` notice; many GUI strings and module errors are still written directly in English.

`changelog.txt` records, newest first, the changes of each version from 0.1.2 (first public beta) to 0.2.75, dated; the application's own changes are described there too and don't imply new Factorio settings.
