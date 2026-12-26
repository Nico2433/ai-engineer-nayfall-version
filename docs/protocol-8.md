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
- `pair`: `code` (six digits); one waiting code an app. With `keep` the mod has the last word: a code that stands (10 minutes of game ticks) is answered in `code` and the offered one is dropped, so the app and `ai-engineer pair` show the same one, and a paired app gets `{paired = true}`. Without `keep` the offered code replaces it. Not a bump: a mod of 0.2.79 ignores `keep` and answers no `code` (the app then shows its own and renews it every 9 minutes), and its app sends none.
- `hello`: `protocol`, `mod_version`, `session`, `tick`, `paired`, `owner`, `owner_online`, `owner_index`, `pairing`, `cheats_allowed`.
- `roster`: `pairing`, `owner_index`, `engineers` (`id`, `number` (#1 is the owner's
  first), `name`), `session`, `tick` (an app seeing it go back, or the session change, starts every cursor again), `models_known`,
  `default_model` (the model new engineers start with), `clear_generation` per engineer (a new chat while the app was offline), `default_request` (`{id, name}`: the owner's choice of a new default, until the app
  acknowledges it in `models`), `cheats_allowed`. Each engineer entry also carries `model_active` (what its host confirmed; absent: it follows the
  default), `model_pending` (its switch in progress), `model_unavailable` (the host can't run it) and `model_request` (`{id, name}`: the owner's choice for it, until its host acknowledges it in `model`).
- `tools`: the mod's catalog, including schemas and job and cheat flags. `queue` accepts tools marked `job` except `follow_me`. For the app's one-job rule, `Catalog::is_job` also checks `job_actions`: `deconstruct` clear, `blueprint` build and `defense` arm or artillery. Those flags only say what may start a job: a result with `started` as text says one did, and only that ends the turn (`craft` fetching materials has neither flag and says it too).
- `poll`: `items` are events after `after` (`id`, `kind`, `data`, `tick`), at most 100 kept per engineer. The request's `cheats` is the setting of the model this engineer runs, kept for this engineer alone. `overflow` means events after the cursor were dropped. The reply includes `clear_generation`, the [turn stamp](#turn-stamps), state (`alive`, `busy`, `crafting`, `keep_busy`, `autopilot`, `surface`, `build_log`), `memory` (the turn's `[Memory]` index) and `cheats_allowed`.
- `world_rev` in `poll` tells the app when to ask `world` again, including after a surface change. For local models, `world` can hide `mine_patch` where there are no patches and `poll` can hide `recover_corpse` when there is no corpse record, both through `unavailable_tools`.
- Models: the catalog and the default are the app's (`models`: `catalog`, `default`, `pending` (its own switch of the default), `ack` of the default's request);
  each engineer's own model is its own (`model`, engineer scope: `active`, `pending`, `unavailable`, `ack` of its request, `error` (said in its chat; the request is dropped)).
  An engineer with no `model_active` runs on the default and follows it; an owner's `/ai model <name>`, `default <name>` and `all <name>` set one engineer's,
  the default, or every engineer's. Only an engineer's owner chooses.
- Test ops (`test_spawn`, `test_engineer`, ...) are free of the checks; they exist only in a test world.

Ids are save-local, monotonic and never recycled; `storage.engineers[id]` with `rec.owner` the player index. The app keeps one
conversation, saved state and runner per `(save session, owner, id)`; the first engineer of a save that had one engineer adopts the
old conversation once.

## Who is asking

The mod keeps the speaker index on each message event, not in the `poll` reply. `access.bind_speaker` binds the turn to the messages the app takes, not to the last player who typed. If a batch mixes speakers, the mod uses the first guest's permissions. With `thinking: true` the app usually passes the new message into the running turn, so a guest in that batch becomes the asker at once. An owner-only batch is held until the first poll without `thinking: true`, even if that poll has no new events: the owner's rights never come back mid-turn. Events without messages don't change the asker by themselves.

The app sends `unanswered: true` in the poll while a guest's words still wait for their answer: queued (a model switch or an unavailable model holds them), saved across a restart, or in a turn that failed or was stopped before its end, after its first calls too (the conversation's file keeps it: `guestOpen`). It ends with the first turn that gets to its end. An owner-only batch then leaves the guest bound, so the turn that holds both has the guest's rights; the binding lapses after 3 minutes as always and never turns into the owner's. It isn't `thinking`, which also holds the build order. Without the field (an older app) an owner-only batch clears the guest.

**Open mismatch:** the app gives the owner's words priority in a mixed batch, so the request the model sees as current can differ from the one whose permissions the mod uses (the guest's, the narrower). The [plan](plans/whose-request.md) closes it.

The app also holds cheats by itself, since the binding above has [holes](plans/whose-request.md): once a guest has written in a conversation (until it is cleared), a turn takes them only on the owner's own words with no guest's beside them, a guest's unfinished request included. Turns after a job and keep-busy turns take none. With no guest's words in it, nothing changes.

Queued tasks keep their own asker. `util.asking` rechecks guest access. `marks.current` and `marks.recalled` use only that asker's points; the `marks` list can still show other players' pings.

## Tool examples

These are tool inputs, not chat commands. For what to say in chat, see [What it can do](../README.md#what-it-can-do).

| Tool | Input | Effect |
|---|---|---|
| `memory` | `{"action":"chest","role":"storage","x":20,"y":8}` | Assigns the role to the group of chests at the point |
| `memory` | `{"action":"place","name":"peat production","x":20,"y":8,"radius":10}` | Remembers a supply area for chests; a new place defaults to 4 tiles |
| `memory` | `{"action":"order","keep":"both","x":20,"y":8,"radius":30}` | Keeps labs supplied with the current research packs and burners fueled. `keep` can also be `labs` or `fuel`. Without coordinates it uses home; radius defaults to 60 and is clamped to 5–100 |
| `goal` | `{"action":"add","item":"iron-gear-wheel","x":120,"y":40}` | Tries a bus at that point, otherwise starts the site search nearby. For a farm product, coordinates on a tower select it |
| `goal` | `{"action":"status","x":120,"y":40}` | Without an id, checks what limits the group there without changing it |
| `goal` | `{"action":"resume","id":"g1","x":150,"y":80}` | Retries a `NO_PLACEMENT` goal at a new site; omit both coordinates to retry without changing the site |

## Turn stamps

`poll.turn` is optional. The app sends the stamp at the current end of the conversation. The mod returns the **previous** `rec.turn_stamp` before storing the new one. The stamp belongs to the engineer, not its body, so death doesn't reset it. `0` means before the first turn. A missing field, as with an older mod, tells the app nothing.

Each turn records its stamp and parent. On an unexpected reply, `rewound.rs` follows the saved turn's parents. A stamp older than all recorded turns counts as `0`. The app leaves unrelated turns out of requests, summaries and handoffs, drops the coding CLI session and tells the model once. A turn already in progress at save time stays. The file keeps the messages, so a newer save can bring its turns back.
