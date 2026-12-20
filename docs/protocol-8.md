# The `/aie` protocol, version 8

`PROTOCOL` in `rust/crates/engineer-core/src/game.rs` and `mod/scripts/net/bridge_app.lua`, `HARNESS_PROTOCOL` in `rust/crates/xtask/src/game.rs`. It goes up only when an old app or mod couldn't work with the new one; an added op or field doesn't change it.

Over RCON, `/aie <json>` (players can't use it). `hello` reports `protocol`; each side refuses the other's version with the
mismatch message naming the side to update (the mod answers `hello` for any app; an app that sends anything but `hello`/`pair`
under another protocol gets `Protocol mismatch: ...`). Protocol 8 differs from 7 by one thing: models belong to engineers.

Two scopes. Every call except `hello`, `pair` and the `test_*` ops carries `protocol`; after `hello`, `session` (a call made for another save is refused: `Stale pairing: ...`) and `pairing` (the generation
`hello` reported: new on every pairing, so a call made under an earlier one is refused: `Stale pairing: ...`). All of it is `bridge.admit`.

| Scope | Ops | Names |
|---|---|---|
| App | `hello`, `pair`, `unpair` (0.2.79, additive: no protocol bump, an older mod answers `Unknown request`), `roster`, `models` (the catalog and the default), `tools` | the app (`app`), `protocol`, `pairing` |
| Engineer | `poll`, `tool`, `world`, `tips`, `say`, `status`, `log`, `model` | the same and `engineer`: an id of the app's owner (`Not your engineer: <id>` otherwise, before the op does anything) |

- `unpair`: releases only the requesting app's pairing (and its waiting codes); the owner's engineers stay in the world. The app's next `roster`/`poll` finds it unpaired (`Not paired` / `paired = false`) and asks for a new code by itself. Not a bump: an app without it and a mod without it work as before; the app turns the old mod's answer into a clear message.
- `hello`: `protocol`, `mod_version`, `session`, `tick`, `paired`, `owner`, `owner_online`, `owner_index`, `pairing`, `cheats_allowed`.
- `roster`: `pairing`, `revision` (moves when an engineer is added or renamed), `owner_index`, `engineers` (`id`, `number` (#1 is the owner's
  first), `name`), `session`, `tick` (an app seeing it go back, or the session change, starts every cursor again), `models_known`,
  `default_model` (the model new engineers start with), `clear_generation` per engineer (a new chat while the app was offline), `default_request` (`{id, name}`: the owner's choice of a new default, until the app
  acknowledges it in `models`), `cheats_allowed`. Each engineer entry also carries `model_active` (what its host confirmed; absent: it follows the
  default), `model_pending` (its switch in progress) and `model_request` (`{id, name}`: the owner's choice for it, until its host acknowledges it in `model`).
- `poll`: events of that engineer after `after` (`id`, `kind`, `data`, `tick`), at most 100 kept per engineer; `overflow` is true
  when events after the cursor were dropped. Besides the events it carries the engineer's state (`alive`, `busy`, `crafting`, `keep_busy`, `autopilot`, `surface`, `build_log`), `memory` (the text of the `[Memory]` index the app adds to each turn), `world_rev` (the app asks `world` again when it moves), `unavailable_tools` (ids a local model isn't offered: `recover_corpse` with no corpse record) and `cheats_allowed`. An unpaired app's poll answers `{paired = false}`. Additive: the poll may carry `turn` (a stamp of the app's conversation) which the mod keeps per engineer in the save (`rec.turn_stamp`, on its record whether or not it has a body), and its answer's `turn` is the value held BEFORE that write (nothing for an older mod, which the app then treats as "no older save found"); a save loaded from earlier answers an earlier stamp, one from before the first turn 0.
- Models: the catalog and the default are the app's (`models`: `catalog`, `default`, `pending` (its own switch of the default), `ack` of the default's request);
  each engineer's own model is its own (`model`, engineer scope: `active`, `pending`, `ack` of its request, `error` (said in its chat; the request is dropped)).
  An engineer with no `model_active` runs on the default and follows it; an owner's `/ai model <name>`, `default <name>` and `all <name>` set one engineer's,
  the default, or every engineer's. Only an engineer's owner chooses.
- Test ops (`test_spawn`, `test_engineer`, ...) are free of the checks; they exist only in a test world.

Ids are save-local, monotonic and never recycled; `storage.engineers[id]` with `rec.owner` the player index. The app keeps one
conversation, saved state and runner per `(save session, owner, id)`; the first engineer of a save that had one engineer adopts the
old conversation once.
