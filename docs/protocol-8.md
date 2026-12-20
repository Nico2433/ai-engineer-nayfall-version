# The `/aie` protocol, version 8

`PROTOCOL` in `rust/crates/engineer-core/src/game.rs` and `mod/scripts/net/bridge_app.lua`, `HARNESS_PROTOCOL` in `rust/crates/xtask/src/game.rs`. It goes up only when an old app or mod couldn't work with the new one; an added op or field doesn't change it.

Over RCON, `/aie <json>` (players can't use it). `hello` reports `protocol`; each side refuses the other's version with the
mismatch message naming the side to update (the mod answers `hello` for any app; an app that sends anything but `hello`/`pair`
under another protocol gets `Protocol mismatch: ...`). Protocol 8 differs from 7 by one thing: models belong to engineers.

`bridge.admit` checks `protocol` and the save's `session` except on `hello`, `pair` and `test_*`. `tools` needs nothing more. Other calls need the paired `app` and the current `pairing` generation from `hello`. A wrong session or generation gives `Stale pairing: ...`. An unpaired `poll` returns `{paired = false}`.

| Scope | Ops | Names |
|---|---|---|
| App | `hello`, `pair`, `unpair`, `roster`, `models` (the catalog and the default), `tools` | `app`, `protocol`, `session`, `pairing` as above |
| Engineer | `poll`, `tool`, `world`, `tips`, `say`, `status`, `log`, `model` | the same and `engineer`: an id of the app's owner (`Not your engineer: <id>` otherwise, before the op does anything) |

- `unpair`: releases only the requesting app's pairing (and its waiting codes); the owner's engineers stay in the world. The app's next `roster`/`poll` finds it unpaired (`Not paired` / `paired = false`) and asks for a new code by itself. Not a bump: an app without it and a mod without it work as before; the app turns the old mod's answer into a clear message.
- `hello`: `protocol`, `mod_version`, `session`, `tick`, `paired`, `owner`, `owner_online`, `owner_index`, `pairing`, `cheats_allowed`.
- `roster`: `pairing`, `revision` (moves when an engineer is added or renamed), `owner_index`, `engineers` (`id`, `number` (#1 is the owner's
  first), `name`), `session`, `tick` (an app seeing it go back, or the session change, starts every cursor again), `models_known`,
  `default_model` (the model new engineers start with), `clear_generation` per engineer (a new chat while the app was offline), `default_request` (`{id, name}`: the owner's choice of a new default, until the app
  acknowledges it in `models`), `cheats_allowed`. Each engineer entry also carries `model_active` (what its host confirmed; absent: it follows the
  default), `model_pending` (its switch in progress), `model_unavailable` (the host can't run it) and `model_request` (`{id, name}`: the owner's choice for it, until its host acknowledges it in `model`).
- `tools`: the mod's catalog, including schemas and job and cheat flags. `queue` accepts tools marked `job` except `follow_me`. `blueprint` and `defense` can start jobs but aren't marked `job`.
- `poll`: `items` are events after `after` (`id`, `kind`, `data`, `tick`), at most 100 kept per engineer. `overflow` means events after the cursor were dropped. The reply includes `clear_generation`, the [turn stamp](#turn-stamps), state (`alive`, `busy`, `crafting`, `keep_busy`, `autopilot`, `surface`, `build_log`), `memory` (the turn's `[Memory]` index) and `cheats_allowed`.
- `world_rev` in `poll` tells the app when to ask `world` again, including after a surface change. For local models, `world` can hide `mine_patch` where there are no patches and `poll` can hide `recover_corpse` when there is no corpse record, both through `unavailable_tools`.
- Models: the catalog and the default are the app's (`models`: `catalog`, `default`, `pending` (its own switch of the default), `ack` of the default's request);
  each engineer's own model is its own (`model`, engineer scope: `active`, `pending`, `unavailable`, `ack` of its request, `error` (said in its chat; the request is dropped)).
  An engineer with no `model_active` runs on the default and follows it; an owner's `/ai model <name>`, `default <name>` and `all <name>` set one engineer's,
  the default, or every engineer's. Only an engineer's owner chooses.
- Test ops (`test_spawn`, `test_engineer`, ...) are free of the checks; they exist only in a test world.

Ids are save-local, monotonic and never recycled; `storage.engineers[id]` with `rec.owner` the player index. The app keeps one
conversation, saved state and runner per `(save session, owner, id)`; the first engineer of a save that had one engineer adopts the
old conversation once.

## Turn stamps

`poll.turn` is optional. The app sends the stamp at the current end of the conversation. The mod returns the **previous** `rec.turn_stamp` before storing the new one. The stamp belongs to the engineer, not its body, so death doesn't reset it. `0` means before the first turn. A missing field, as with an older mod, tells the app nothing.

Each turn records its stamp and parent. On an unexpected reply, `rewound.rs` follows the saved turn's parents. A stamp older than all recorded turns counts as `0`. The app leaves unrelated turns out of requests, summaries and handoffs, drops the coding CLI session and tells the model once. A turn already in progress at save time stays. The file keeps the messages, so a newer save can bring its turns back.
