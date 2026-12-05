# Multi-engineer

Status: implemented in 0.2.42, steps 1-6 (2026-12-05); what is left is the visual checks at the end. Owner decisions: [decisions.md](../decisions.md) "Several engineers per owner; shared chat for shared engineers" (2026-11-30) and "The Rust app is the only app" (2026-12-04). Roadmap row: Multi-engineer.

**Scope change (2026-12-04):** the Bun app is frozen. This plan targets the mod and the Rust app only (engineer-core, ai-engineer, desktop). Where the original plan below says "both apps" or names Bun files (`app/src/main.ts`, `runner.ts`, `agent.ts`, `app/test/*`), read Rust only; the TS code stays only as far as the test harness (`scripts/test-*.ts`) and the eval need it. Protocol 7 refuses the Bun app (protocol 6) with the existing clear mismatch message. TS↔Rust prompt/tool parity tests are frozen or removed: Rust is the source of truth.

One app per owner, one persistent identity and conversation per engineer, one selected engineer per viewer. Assignment grants use of an engineer; it does not transfer ownership, change the paying app, or consume the guest's cap. A player can use an assigned engineer and host their own at the same time. Ship one active model per app; per-engineer model choice is a separate follow-up.

Already done in 0.2.40: `mod/scripts/gui.lua:522-564` stores one conversation and fans it out to viewers with speaker names; `gui.lua:720-725` discards the old private guest logs. Re-key this shared chat; no second chat system.

## 1. Identity, ownership and selection

| Scope | State |
|---|---|
| Engineer | Immutable save-local `id`; immutable `owner` player index; display number/name; entity, job, crafting, inventory, corpse, reminder, task queue, goals, keep-busy, autopilot, build log, milestones, pings, chat, status, model-turn heartbeat, event stream. `unit_number` is not the id (respawn replaces the entity). |
| Owner/app | Ordered roster of owned ids, next display number, pairing generation, app options, model catalog and active/pending model. `storage.apps[app] = owner` stays. Guests get no pairing. |
| Viewer | Selected accessible engineer id, window preferences, camera, timelapse. Windows, clear confirmations and camera targets refer to an id. |
| World | Force research, buildings, space, surface reservations, shared planning budget. Caches keyed by engineer id where the answer depends on its stock, home or buildings. |

`storage.engineers[id] = rec` with `rec.id` and `rec.owner` distinct. Ids are monotonic, never recycled. Each owner's first engineer is display #1. Centralize lookup, roster, selection and authorization; never globally replace `rec.owner` with `rec.id`.

**Migration.** Storage schema version and a one-time deterministic `on_configuration_changed` migration before the GUI/goal migrations (`mod/control.lua:20-55`). The old owner key becomes the first engineer's id (including test owner 0); new ids above the migrated maximum. Preserve records, entities, in-flight tasks/paths/crafting (`jobs.lua:33-38`), goal ids and event cursors; convert event addresses and planner keys; invalidate derived caches only. Running the migration twice changes nothing. Audit: `tasks.lua:22-26`, `goals.lua:1088-1093,1498-1500`, `milestones.lua:175-189`, `marks.lua:65-92,146-148`, `world.lua:864,1210-1214`, `gui.lua:485-493,727-734`, death/respawn/research/task refresh in `control.lua:228-255,289-300,327-347`. Test with an id numerically equal to an unrelated player index.

## 2. Lifecycle, access and controls

- **Create and pair.** First pairing creates #1; re-pairing drives the existing roster. Runtime-global setting `ai-engineer-max-per-player` (default 3, 1-8), checked in the creation service. Dead/offline engineers count; assignments don't; lowering the cap deletes nobody. Separate create from respawn (`engineer.lua:276-302`).
- **Assign and revoke.** Grants by `(engineer_id, player_index)`. Owner always allowed; blacklist denies; an explicit assignment permits its player even in owner-only mode (documented in the setting text); otherwise the existing whitelist/everyone policy (`util.lua:43-55`). Recheck access on reads, sends, clicks, broadcasts and settings, including open windows.
- **GUI and commands.** Picker rows `owner · #n · name` with stable id tags. `/ai list|select <id>|create [name]|remove <id> confirm|assign <id> <player>|unassign <id> <player>` through the GUI's handlers. Existing commands address the selection; `/ai model` stays app-wide ("all my engineers"). Only owners manage, clear, stop, toggle autonomy, edit queues/goals or pick a model; guests chat and view shared tasks. Replace owner/guest guesses in `bridge.lua:85-176,200-239` and `control.lua:146-210` with explicit viewer/target checks.
- **Shared chat.** Lines stored once per id with the real speaker; "You" only for the viewer who spoke. Clear resets only this engineer's panel/history/CLI context (`bridge.lua:174-182`), not its goals or siblings; a persisted chat generation so an offline app can't miss a clear.
- **Remove.** Confirm by id; stop jobs/crafting/turns; return or spill held items (native inventory APIs, queued craft ingredients included); no respawn; release planner entries, reservations, callbacks, grants, cameras, selections. Built machines stay. Removing the last engineer keeps the pairing. Player deletion removes their roster and pairing and revokes their grants.

## 3. Independent work in one base

One job and task queue per engineer (`jobs.lua:2805-2854`, `tasks.lua:133`), priority corpse → tasks → autopilot (`control.lua:136-144`). One goal ledger per engineer; cross-references, planning tokens, repair callbacks, measurements and exemptions keyed by `(engineer_id, goal_id)`. Use-the-base on: force-wide eligible outputs with reserves and live checks (`base_supply.lua:403-445`), never double-credited; off: a sibling's private stock isn't yours. Reservations cover every engineer on the surface, including published unbuilt plans (goal cells, ore fields, bus corridors, farms, outposts, fluid parts, underground lanes; `goals.lua:1130-1143,1413,1486`, `autopilot.lua:3317,3639-3662`); validate against the current revision and native placement checks right before publishing. **One tick budget**, not one per engineer: deterministic round-robin of bounded expensive slices by ready engineer then goal; extend the saved queue and the 24-unit total (`util.lua:368-405`, `fluid_line.lua:2828`, `outpost.lua:1079`). State in `storage`; ticks, never wall time.

## 4. Protocol 7 and the Rust app

Bump `mod/scripts/bridge.lua:25-26` and `rust/crates/engineer-core/src/game.rs:10-11,142-153` (the frozen Bun app keeps 6 and is refused). Refuse mismatches both ways via `hello`; require protocol/pairing generation on later calls. App scope: hello, pair, owned roster/revision, model catalog/request/ack, options. Engineer scope: `poll`, `tool`, `world`, `tips`, `say`, `status`, `log` and test ops carry an explicit id. One bridge resolver: owner from the app, generation check, `rec.owner == owner`, then dispatch; fail before side effects. Per-engineer bounded event streams (migrated cursors kept; overflow signalled).

Rust host: one RCON connection, pairing loop, profile selector and roster supervisor; per id a scoped game client, agent, runner, cursors, limits, world prompt, history and CLI session (`ai-engineer/src/session.rs:210-308`, `engineer-core/src/runner.rs:483-511,1493`). Persisted state under `(save session, owner, engineer id)`; migrated #1 adopts the old history once when provenance is known. Abort and reject stale results on re-pair, removal, clear or save rewind. **One fair cancellable inference queue per local endpoint, one in-flight llama-server request by default**, FIFO, slot released per model request; hosted APIs keep rate limits and spend limits. A model switch drains, hands off each history, commits once. Desktop/console: engineer id/name in activity, errors and logs; per-engineer busy/waiting (`host.rs`, `events.rs`, desktop `worker.rs`, `model.rs`, `ui.rs`).

## 5. Commits and gates

1. Characterize 0.2.40: old-save fixture (two owners, active job/queue, goals, shared chat, pairing, outstanding path/planning work), protocol fixtures, one-engineer regressions.
2. Identity and migration, still one engineer per owner (temporary v6 adapter). Gate: fixture migration, repeated configuration change, no duplicate kit, path completion, death/respawn, task/goal continuity.
3. Multi-engineer-safe work behind test setup: separate ledgers/attribution, spatial publication races, then fair scheduling (own commit). New `test:multi-engineer` (two siblings, same local goal id, overlapping builds, non-overlapping sites, own outputs, stopping one leaves the other running); extend tasks, goals, lines-race, outposts, fluid-lines (neighbours, combined, desync), use-the-base; save/load mid-race; profiler bounds.
4. Rust host supervisor against a fake v7 bridge (two-id fixtures: interleaved turns, one local inference slot, removal while queued/in flight, stale replies, save rewind, legacy history, app-wide model switch), then land Lua dispatch and the Rust client together. Both mismatch directions; foreign-id refusal on reads and writes.
5. Management, assignments and picker: setting, commands, GUI, help/locales, desktop status. Tests: cap, lowering cap, delete-last/recreate, two owners, assigned guest without an app, guest who also hosts, revoke/blacklist with an open window, two viewers, owner-only clear.
6. Release gate: `bun run check`, Rust tests (limited -j), affected game suites one at a time, a real GUI/desktop smoke (@pilot). Update codemaps, protocol/storage docs, settings, release notes, roadmap.


## Step 5: visual checks left for the owner / @pilot

The window can't be opened headless; `test:roster` drives the same handlers (`roster.command`, `roster.gui_action`) through test ops. Still to look at in a real game:

- The picker row under the title bar: drop-down rows read `owner · #n · name`, selection follows the chosen id (not position) after creating, removing or reordering; the row is hidden for a single engineer of a non-owner.
- `+` / `-` / player field / `assign` / `unassign` fit at the three window sizes; the player field is wide enough for a name; `-` needs two clicks within 3 s (message says so).
- A guest window (assigned engineer): no autopilot, cost, stop, clear or models; chat and tasks view read-only; a revoke or a blacklist closes it at the next look.
- Two viewers of one engineer see each other's lines by name; the owner's window follows `/ai select` and rebuilds with the other engineer's chat.
- Removing the selected engineer: the window falls back to the owner's first; the drop-down loses its row.
- Desktop status page: with two or more engineers a row per engineer (`#n name (id n)`, state colour, what it is doing); "waiting for the model" appears for the one in line.
