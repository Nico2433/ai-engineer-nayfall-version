# The `/aie` protocol, version 7

Over RCON, `/aie <json>` (players can't use it). `hello` reports `protocol`; each side refuses the other's version with the
mismatch message naming the side to update (the mod answers `hello` for any app; an app that sends anything but `hello`/`pair`
under another protocol gets `Protocol mismatch: ...`). The frozen Bun app speaks 6 and is refused; Rust and the test harness
(`app/src/game.ts`, `HARNESS_PROTOCOL`) speak 7.

Two scopes. Every call except `hello`, `pair` and the `test_*` ops carries `protocol`; after `hello`, `pairing` (the generation
`hello` reported: new on every pairing, so a call made under an earlier one is refused: `Stale pairing: ...`).

| Scope | Ops | Names |
|---|---|---|
| App | `hello`, `pair`, `roster`, `models`, `tools` | the app (`app`), `protocol`, `pairing` |
| Engineer | `poll`, `tool`, `world`, `tips`, `say`, `status`, `log` | the same and `engineer`: an id of the app's owner (`Not your engineer: <id>` otherwise, before the op does anything) |

- `hello`: `protocol`, `session`, `tick`, `paired`, `owner`, `owner_index`, `pairing`, `cheats_allowed`.
- `roster`: `pairing`, `revision` (moves when an engineer is added or renamed), `owner_index`, `engineers` (`id`, `number` (#1 is the owner's
  first), `name`), `session`, `tick` (an app seeing it go back, or the session change, starts every cursor again), `models_known`,
  `model_request` (`{id, name}` until the app acknowledges it in `models`), `cheats_allowed`.
- `poll`: events of that engineer after `after` (`id`, `kind`, `data`, `tick`), at most 100 kept per engineer; `overflow` is true
  when events after the cursor were dropped. An unpaired app's poll answers `{paired = false}`.
- Models are the app's: one catalog, one request, one acknowledgement (`models`), for all its engineers.
- Test ops (`test_spawn`, `test_engineer`, ...) are free of the checks; they exist only in a test world.

Ids are save-local, monotonic and never recycled; `storage.engineers[id]` with `rec.owner` the player index. The app keeps one
conversation, saved state and runner per `(save session, owner, id)`; the first engineer of a save that had one engineer adopts the
old conversation once.
