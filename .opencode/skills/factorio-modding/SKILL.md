---
name: factorio-modding
description: Write and change Factorio 2.x mods in Lua - prototypes in the data stage, runtime scripts in control.lua, storage and migrations, multiplayer-safe (desync-free) event handling, info.json, locale and changelog. Use when the project has an info.json with factorio_version, data.lua or control.lua, or the person mentions Factorio, mods, prototypes, on_tick, storage or desyncs.
---

# Factorio modding

Factorio runs mod code at two points with different rules: at game startup (settings and prototype stages) and while a save is played (control stage). Most bugs come from mixing them up or from state that differs between players.

## Before you write

1. Read `info.json`: `factorio_version` ("2.0", "2.1"...) is the major version the mod targets; the API differs between majors. Note the dependencies (`?` optional, `!` incompatible, `~` no load-order effect).
2. Never guess an API name. Check it in the official machine-readable docs for that version: download once to a temporary folder `https://lua-api.factorio.com/latest/runtime-api.json` (control stage: classes, methods, events, defines) or `.../prototype-api.json` (data stage: prototype types and properties), or `.../<version>/...` for a specific version, and search them with a short script or `grep`. The HTML pages at `https://lua-api.factorio.com/latest/` are the same content.
3. Find what the mod already has: shared helpers, the event dispatcher it uses (plain `script.on_event`, or a library), naming prefix for prototypes.

## Stages and files

| Stage | Files (run for every mod, in order) | Has | Does not have |
|---|---|---|---|
| Settings | `settings.lua`, `settings-updates.lua`, `settings-final-fixes.lua` | `data:extend` for setting prototypes | `game`, `storage` |
| Prototype | `data.lua`, `data-updates.lua`, `data-final-fixes.lua` | `data.raw`, `mods`, `settings.startup` | `game`, `storage`, `script` |
| Control | `control.lua` (own Lua state per mod) | `script`, `storage`, `game` inside events | `data` |

- Prototypes go in the data stage with `data:extend{...}`; copy an existing one with `table.deepcopy(data.raw["<type>"]["<name>"])` and change it, instead of writing every field. Change other mods' prototypes in `-updates` or `-final-fixes`, and check they exist first (`data.raw[type][name]`): another mod may have removed them.
- Guard by the right registry: science packs are `tool`, ammo, modules, capsules have their own types; `data.raw.item` does not hold them.
- User-facing text goes in `locale/<lang>/*.cfg` (`[entity-name]`, `[item-name]`, `[mod-setting-name]`...), never as literal strings in prototypes or GUIs. Localised string parameters must be strings: `tostring()` numbers.
- Graphics paths use `__mod-name__/graphics/...` (and `__base__/...` for vanilla ones).

## Control stage: the save lifecycle

1. `control.lua` runs on every load: register events (`script.on_event`, `script.on_nth_tick`), remote interfaces and commands. No `game`, and `storage` is not loaded yet.
2. `script.on_init`: new save or mod newly added. Set up `storage` here.
3. Migrations in `migrations/` run once per save (JSON first, to rename prototypes; then Lua, with `game` available).
4. `script.on_load`: every load of an existing save, including a player joining multiplayer. **Read-only**: only re-attach unregistered metatables, re-register conditional event handlers, and cache local references to `storage` data. Writing `storage` there errors; changing anything else desyncs.
5. `script.on_configuration_changed`: when any mod, game version, startup setting or prototype set changed. Fix up `storage` structures and rebuild caches for new or removed entities here.

`storage` (named `global` before 2.0) is the only state that survives save/load. It holds nil, strings, numbers, booleans, tables and Factorio LuaObjects; functions error, and metatables are dropped unless registered with `script.register_metatable`.

## Multiplayer safety (desyncs)

Every player runs the same simulation; any difference ends the game for someone.

- Keep all mutable game-relevant state in `storage`. A file-level local that changes during play (a counter, a cache that is not rebuilt identically in `on_load`) desyncs players who joined later.
- Register the same events on every peer: if a handler is registered conditionally, re-register it in `on_load` from `storage`.
- Randomness: use `game.create_random_generator()` or Factorio's deterministic `math.random`, never anything that differs per machine.
- Per-player or GUI code still runs on every peer; read the player from the event (`game.get_player(event.player_index)`), never `game.player`, which only exists for console commands.
- Do not change game state based on anything one peer has and others do not (a player's local settings, the render target, timing).

## Performance

- Prefer event filters: `script.on_event(defines.events.on_built_entity, handler, {{filter = "name", name = "my-entity"}})`, and listen to all build sources the mod cares about (`on_built_entity`, `on_robot_built_entity`, `on_space_platform_built_entity`, `script_raised_built`, `script_raised_revive`).
- Avoid heavy `on_tick` work: use `script.on_nth_tick`, spread work across ticks (process N entries per tick from a list in `storage`), and keep entity lists in `storage` instead of `find_entities_filtered` every tick.
- Check `entity.valid` before using a stored entity; track removals with `script.register_on_object_destroyed` and `on_object_destroyed`.

## Release

- `info.json`: `name`, `version` ("x.y.z"), `title`, `author`, `factorio_version` (two numbers only), `dependencies`.
- `changelog.txt` follows the strict format (a `---...` separator line, `Version:`, `Date:`, categories); a wrong format hides it on the portal.
- Bump `version` for every release; add a migration when a stored structure or a prototype name changes.

## Checking your work

- Syntax: `luac -p <files>` (or `lua -e "loadfile(...)"`) catches parse errors without the game; Factorio uses a modified Lua 5.2, so avoid 5.3+ syntax (`//`, `&`, `<<`, `goto` is fine).
- Load the game with the mod (`factorio --mod-directory <dir>` and a test save, or the in-game mod manager) and read `factorio-current.log` for data-stage errors.
- For multiplayer-sensitive changes, save and reload after the change ran (on_load must not change anything), or host a local multiplayer game and join it from a second instance.
- If the project uses the Factorio Modding Toolkit (FMTK) or LuaLS annotations, keep the `---@` annotations consistent with the API JSON.
