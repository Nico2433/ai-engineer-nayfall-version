# Multi-engineer

Status: done (steps 1-6 in 0.2.42, step 7 per-engineer models in 0.2.44); the protocol is now 8 ([../protocol-8.md](../protocol-8.md), not the 7 named in places below). Open: the visual checks listed under steps 5 and 7 (the window's picker and drop-downs, the desktop rows), checked only by the fakes so far. Module names in step 4 are `engineer-core/src/{game,runner,inference}.rs` and `ai-engineer/src/{supervisor,session}.rs`.

> Historical: Bun and TypeScript were removed on 2026-12-07; `bun` commands and `*.ts` files named here no longer exist. Current commands: `cargo xtask` (see CLAUDE.md).

Status: implemented in 0.2.42, steps 1-6 (2026-12-05); what is left is the visual checks at the end. Owner decisions: [decisions.md](../decisions.md) "Several engineers per owner; shared chat for shared engineers" (2026-11-30) and "The Rust app is the only app" (2026-12-04). Roadmap row: Multi-engineer.

**Scope change (2026-12-04):** the Bun app is frozen. This plan targets the mod and the Rust app only (engineer-core, ai-engineer, desktop). Where the original plan below says "both apps" or names Bun files (`app/src/main.ts`, `runner.ts`, `agent.ts`, `app/test/*`), read Rust only; the TS code stays only as far as the test harness (`scripts/test-*.ts`) and the eval need it. Protocol 7 refuses the Bun app (protocol 6) with the existing clear mismatch message. TS↔Rust prompt/tool parity tests are frozen or removed: Rust is the source of truth.

One app per owner, one persistent identity and conversation per engineer, one selected engineer per viewer. Assignment grants use of an engineer; it does not transfer ownership, change the paying app, or consume the guest's cap. A player can use an assigned engineer and host their own at the same time. Ship one active model per app; per-engineer model choice is a separate follow-up.

Already done in 0.2.40: `mod/scripts/ui/gui.lua:522-564` stores one conversation and fans it out to viewers with speaker names; `gui.lua:720-725` discards the old private guest logs. Re-key this shared chat; no second chat system.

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
- **GUI and commands.** Picker rows `owner · #n · name` with stable id tags. `/ai list|select <id>|create [name]|remove <id> confirm|assign <id> <player>|unassign <id> <player>` through the GUI's handlers. Existing commands address the selection; `/ai model` stays app-wide ("all my engineers"). Only owners manage, clear, toggle autonomy (stop: anyone who may use it, since 0.2.80), edit queues/goals or pick a model; guests chat and view shared tasks. Replace owner/guest guesses in `bridge.lua:85-176,200-239` and `control.lua:146-210` with explicit viewer/target checks.
- **Shared chat.** Lines stored once per id with the real speaker; "You" only for the viewer who spoke. Clear resets only this engineer's panel/history/CLI context (`bridge.lua:174-182`), not its goals or siblings; a persisted chat generation so an offline app can't miss a clear.
- **Remove.** Confirm by id; stop jobs/crafting/turns; return or spill held items (native inventory APIs, queued craft ingredients included); no respawn; release planner entries, reservations, callbacks, grants, cameras, selections. Built machines stay. Removing the last engineer keeps the pairing. Player deletion removes their roster and pairing and revokes their grants.

## 3. Independent work in one base

One job and task queue per engineer (`jobs.lua:2805-2854`, `tasks.lua:133`), priority corpse → tasks → autopilot (`control.lua:136-144`). One goal ledger per engineer; cross-references, planning tokens, repair callbacks, measurements and exemptions keyed by `(engineer_id, goal_id)`. Use-the-base on: force-wide eligible outputs with reserves and live checks (`base_supply.lua:403-445`), never double-credited; off: a sibling's private stock isn't yours. Reservations cover every engineer on the surface, including published unbuilt plans (goal cells, ore fields, bus corridors, farms, outposts, fluid parts, underground lanes; `goals.lua:1130-1143,1413,1486`, `autopilot.lua:3317,3639-3662`); validate against the current revision and native placement checks right before publishing. **One tick budget**, not one per engineer: deterministic round-robin of bounded expensive slices by ready engineer then goal; extend the saved queue and the 24-unit total (`util.lua:368-405`, `fluid_line.lua:2828`, `outpost.lua:1079`). State in `storage`; ticks, never wall time.

## 4. Protocol 7 and the Rust app

Bump `mod/scripts/net/bridge.lua:25-26` and `rust/crates/engineer-core/src/game.rs:10-11,142-153` (the frozen Bun app keeps 6 and is refused). Refuse mismatches both ways via `hello`; require protocol/pairing generation on later calls. App scope: hello, pair, owned roster/revision, model catalog/request/ack, options. Engineer scope: `poll`, `tool`, `world`, `tips`, `say`, `status`, `log` and test ops carry an explicit id. One bridge resolver: owner from the app, generation check, `rec.owner == owner`, then dispatch; fail before side effects. Per-engineer bounded event streams (migrated cursors kept; overflow signalled).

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

## Step 7: a model per engineer (implemented in 0.2.44)

Owner decision 2026-12-05 ([decisions.md](../decisions.md) "A model per engineer"), protocol 8 (a protocol 7 app is refused), `/ai model default` and `/ai model all` kept. Implemented in 0.2.44 as designed below, with these settled details: an engineer without a model of its own **follows the default** (a new default switches such engineers at their turn boundaries, so an app with no customised engineer behaves exactly as before; an engineer with its own model keeps it), the default is saved at once (no engineer's turn is needed), the mod's `rec.model.active` is nil for followers, a saved model that can no longer be made starts the engineer on the default with a log line, console choices are not kept across a reconnect (the game's are, in the mod). Names below are those of the code (`supervisor.rs` `SharedSwitcher`/`HostSwitch`, `bridge.choose_model`, `roster.lua`).

### Today (one model per app)
Mod: `storage.models[app]` (catalog, `active`, `pending`), `bridge.choose_model/pick_model` for `/ai model` and the window's drop-downs, the poll's `model_request` until acknowledged. Rust: one `SharedSwitcher` for the whole app (`hold` every runner, drain, prepare once, stage every history, commit once, all-or-none); the profile is saved in `config.json` as the active one.

### Model (mod)
- **Storage.** The app keeps what it offers: `storage.models[app]` = the catalog (public `{name, label, provider}` only) and `default` (what a new engineer starts with). Each engineer has `rec.model = {active = name, pending = name|nil, request = n}`. `active` is what its host confirmed, `pending` what the owner asked for and the host has not acknowledged. Nil `active` means "the app's default", resolved by the app, so a catalog change never leaves a dangling name in a save.
- **Who may change it.** Only the engineer's owner (`rec.owner == player.index`, rechecked right before the change, like clear). Guests see nothing of models. The window's provider and model drop-downs are filled from the app's catalog and act on the **displayed** engineer (tags carry its id; a stale window changes nothing, the same rule as every control); they show that engineer's `active` and its `pending`.
- **Commands.** `/ai model` lists the catalog marking the selected own engineer's model; `/ai model <name>` sets it for the **selected** own engineer (a selected assigned engineer is refused: owner only). `/ai model default <name>` sets the owner's default for engineers made later (the window has no control for it; the app's Model & keys page does). `/ai model all <name>` is the old behaviour (every own engineer), kept for habit and for the console.
- **New engineers** copy the owner's default at creation (`roster.create` writes `rec.model.active = default`, no pending).
- **Handlers.** `bridge.choose_model(player, name, id)` and `pick_model` take the engineer id (default: `util.owned_selected`); both end in one `M.request_model(id, name)` which sets `pending` and bumps `request`, emits an event for the host, and refuses an unknown name or an engineer that is not the player's.

### Protocol 8 (or 7 + a minor revision; see "Compatibility")
- **Roster** (app scope) carries, per engineer: `model_active`, `model_pending`, `model_request` (the counter), plus the app-level `default_model`. The old top-level `model_request` goes away (a request is always about an engineer).
- **Request/ack per engineer id.** The host sees `pending` in the roster, switches that one engineer and answers with the existing `models` op extended with `engineer`, `request` and `active`/`error`; the mod clears `pending` only when `request` matches (a late ack of an older request is ignored, as for the pairing generation). An error is shown to the owner as that engineer's chat/log line and `pending` is cleared.
- **Catalog and default** keep their app-scope op (`models`): the app publishes the catalog and says which name is its default; a changed default only affects engineers created afterwards.
- **Admission.** The same `admit` rules: the call names the engineer, the owner's pairing and the save. A request for another owner's engineer is `Not your engineer`.

### Rust
- **Per-host profile and switcher.** The `SharedSwitcher` becomes a `Profiles` service plus one `EngineerSwitcher` per host: each host holds its own `Backend` (api, settings, cli), switches at its own turn boundary (`hold` only that runner), prepares only its own backend, hands over only **its** history (the same summary handoff per history), and commits its own choice. The all-or-none, app-wide commit disappears; what stays atomic is one engineer's switch (stage, commit, or put its history back and tell the owner).
- **Queues.** `QueueSet` is already keyed by endpoint and shared: engineers on the same local server still share one fair slot queue; two engineers on different endpoints run in parallel; hosted APIs are not gated. The gate is applied per host when its backend changes (`QueueSet::gate`), so a switch moves a host from one queue to another without touching the others.
- **Saved state.** `config.json` keeps the **default** profile (the app's, used for new engineers and for engineers with no choice). Each engineer's choice lives with its conversation state (`<key>.state`, `"model": name`), so it survives restarts and follows the engineer's key (save, owner, id). The mod's `active` is a mirror for the window; on disagreement at connect the mod's `pending` wins, else the saved state, else the default.
- **Supervisor.** `reconcile` reads each roster entry's `model_*`; a host is created with its engineer's model (falling back to the default if that name is no longer in the catalog, with a log line and a pending-free correction sent to the mod). Per-engineer logs already carry `#n name (id n):`; a switch line names the engineer.
- **Desktop.** Each engineer row shows its model (`#2 Beta (id 12) · busy · local-qwen3`). Model & keys sets the **default** and offers a per-engineer override (a drop-down per row that sends the same request as `/ai model`), with the pending one shown beside it. Credentials stay per backend (one key per provider), so two engineers on Claude share one key and its spend limits; the cost shown is per engineer.
- **Console.** `model` lists the catalog with the default marked and each engineer's current one; `model <name>` sets the default; `model set --engineer <id|#n> <name>` sets one engineer (`#n` is the owner's number, as in `/ai`); `model set --all <name>` every engineer. Output never prints keys or addresses.

### Migration
- Saves and apps from before this step have one app-wide model and no `rec.model`. At the first roster after the upgrade the mod treats every engineer's missing `model` as "the default", and the app's current profile **becomes the default**, so every existing engineer keeps running on exactly the model it had. The app writes each engineer's `model` into its state file the first time it hosts it; nothing is switched, so no handoff happens on upgrade.
- An old app (protocol 7 without per-engineer fields) talking to the new mod: it ignores the extra roster fields and keeps switching all engineers through the old op; the mod maps that old request to `default` plus every own engineer's `pending` (the behaviour of today). A new app with an old mod sees no `model_*` fields and falls back to one shared model (it logs that per-engineer models need the newer mod). Decide at implementation whether this is protocol 8 (clean refusal both ways) or a 7 minor revision; the former is simpler to test.

### Tests
- **Mod (`scripts/test-roster.ts` additions or `test-models.ts`):** `/ai model <name>` addresses the selected own engineer only; a guest or an assigned selection is refused; `model default`; a new engineer copies the default; a pending request is cleared only by the matching `request`; a stale ack is ignored; unknown names and another owner's engineer are refused; removing an engineer drops its model record; the roster of each app lists only its own engineers' models; migration from a one-model save (fixture) gives every engineer the default and switches nothing.
- **Rust (`supervisor_tests`, fake mod):** two hosts with different models (profiles in `Profiles`), each request goes through its own backend; switching one hands over only its history and leaves the other's turn, hold and history untouched; two on one endpoint share the queue, two on different endpoints run together; a failed commit puts back only that engineer's history; a model removed from the catalog falls back to the default with a log line; a late ack after the pairing or the save changed is dropped; the saved state restores each engineer's model after a restart; the console's `--engineer` accepts `id` and `#n` and refuses another owner's.
- **Desktop:** the rows show each model; the override sends one request; the default changes only new engineers.
- **Gates as before:** `bun run check`, cargo workspace tests (`-j 2`), `test:multi-engineer`, `test:engineer-ids`, `test:roster`, `test:migration` (with the one-model fixture) and `test:game` one at a time under the lock; visual checks (drop-downs follow the displayed engineer, pending shown beside it, the desktop override) listed for @pilot.

### Order of work
1. After `rust-fixes` merges: rebase this branch on main, then decide protocol 8 vs minor revision.
2. Mod storage, handlers and commands with the roster fields and the per-engineer ack, tested with the harness's `Game` and fake models.
3. Rust per-host switcher and supervisor reconcile with the fake v8 bridge; then desktop rows and console.
4. Migration fixture and the release gate.

### Step 7 visual checks left for the owner / @pilot

- The window's provider and model drop-downs follow the engineer the picker shows (own model, else the default); the "-> model" beside them appears only for that engineer; picking one switches that engineer alone at its next turn boundary.
- A guest window (assigned engineer) shows no model controls; `/ai model x` with such an engineer selected says whose it is.
- Desktop, status page: each engineer row ends with its model (and "(default)" when it follows the default); Model & keys: the default pickers on top, then one drop-down per engineer ("Follow the default" and every available model), "-> name" while it switches.
- A switch while two engineers share one local server: the one whose turn runs finishes first, then switches; the other's turns are not interrupted.
