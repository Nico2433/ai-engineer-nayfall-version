# Map of `mod/`

The Factorio side: the engineers, their tools, goals, building, combat and memory, and the window in the game. The modules are in [scripts/codemap.md](scripts/codemap.md); how it talks to the app, in [../docs/protocol-8.md](../docs/protocol-8.md).

| File | What it is |
|---|---|
| `info.json` | Name `ai-engineer-nayfall`, incompatible with the original `ai-engineer`; optional dependencies on the planet mods it supports. The project's only version number |
| `control.lua` | Loads the modules in order, then the events. Sets Lua's generational collector, which keeps the planners' calls short |
| `settings.lua` | The map settings. Each is read when needed, so a change applies at once |
| `data.lua` | The shortcut button, the window's key (Ctrl+Shift+E) and its icons |
| `data-final-fixes.lua` | Copies into `mod-data` what the game doesn't tell a running mod: the Tips and Tricks, clouds and explosion chains, which vehicles can be driven remotely |
| `locale/en/locale.cfg` | English commands, help, window and settings labels |
| `changelog.txt` | The changes of each version, for players: short lines |

## Life of a save

- `on_init` creates `storage`; `on_configuration_changed` runs the migrations in order (models, engineer ids, window, goals, world caches). There is no `on_load`.
- `/ai-pair` joins a player to an app and creates their first engineer. Codes last ten game minutes. Five wrong attempts lock the player for the rest of the ten minutes from the first mistake. `/ai-unpair` leaves the engineers in the world.
- A dead engineer respawns while its owner is online. A death on a platform uses the planet below, falling back to Nauvis. Losing the whole ship leaves no corpse and sends the engineer back to its departure planet.

## Periodic work

`events/events_ticks.lua` runs the first row every tick. The four periodic groups run on different ticks:

| Every | What |
|---|---|
| tick | Jobs, window, camera, compat packs, the base's supplies |
| 30 ticks | Charting, corpses, the queue, autopilot |
| 90 | Memory, replacing vehicles and checking for work from keep-fed orders |
| 120 | Task views, stranded trips and lost ships, respawn, death notices |
| 150 | Ammo, kit, repairs and lightning |

An event is registered in one file only (a second registration replaces the first), with filters where the game allows them.

## What a player types

`/ai` and its subcommands are in `net/bridge_chat.lua` and `crew/roster.lua`, `/ai-cam` and `/ai-timelapse` in `ui/director.lua`. A message of at most 2000 characters becomes an event for the app, with its pings. `/aie` is the app's own channel, and refuses players.
