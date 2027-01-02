# AI Engineer: working on this repo

A Factorio 2.1 mod (`mod/`, name `ai-engineer-nayfall`, a fork of AI Engineer by Xvv that can't run together with the original) and a Rust helper app (`rust/`). The app connects to the game over RCON and lets an AI model play as one or more extra engineers. The only interface in game is the chat, a window and map pings; the app has a desktop window and a console.

**The mod owns the logic, the app stays thin.** The model decides what to do; the mod plans, builds, fights and reports through the game's own rules, so a small local model can play too.

This file holds only what you must know before changing something. What each module does is in the codemaps ([codemap.md](codemap.md), [mod/codemap.md](mod/codemap.md), [mod/scripts/codemap.md](mod/scripts/codemap.md), [rust/codemap.md](rust/codemap.md)), why things are as they are in [docs/decisions.md](docs/decisions.md), what is planned in [docs/roadmap.md](docs/roadmap.md), how to release in [docs/release.md](docs/release.md). Keep it that way: no history, no measurements, no walkthroughs here.

## Owner's rules

- **The game's own API first.** Before writing a search, count, transfer, connectivity check or cache by hand, look for the runtime API that does it (`doc-html/runtime-api.json` of the installed game, its 2.1 changelog) and use it. A workaround needs a reason in a comment.
- **The engineer does what a player's character does**, through the same actions: walking state and pathfinder, mining state, `begin_crafting`, build checks, shooting state, stack transfers. Explain any scripted exception and report it (`util.by_script`); see [decisions](docs/decisions.md#what-the-engineer-is).
- **Nothing is built twice.** Look up the question in the [mod map](mod/scripts/codemap.md) and extend its owner. Who may ask belongs to `core/access.lua`; ammo, guns and turrets to `knowledge/arms.lua`; damage and blast to `knowledge/threat.lua`; placing to `job/build_site.lua`.
- **No lists of item, planet or mod names.** Everything comes from the loaded prototypes and the map, so it works in any mod pack. What can't be derived goes into an optional pack in `compat/`.
- **The engine decides, everyone else asks.** Before writing a choice (what to shoot, take, wear, burn, build, cut short), find its engine, hand it what you want and why, and follow its answer. No second decision beside it, no "last write wins", no exception at the caller: a new case is a rule of the engine. An engine does its own matter and nothing more: what it lacks it says, the procedure asks the next engine. See [decisions](docs/decisions.md#what-the-engineer-is). The layers (engine, action, procedure, knowledge) and what each may do are in [docs/architecture.md](docs/architecture.md): new code follows them.
- **Files stay around 800 lines at most.** A bigger one gets a part `<name>_<part>.lua` beside it. New files get their row in the codemap in the same commit (`check` refuses a missing one). `check` also refuses a Lua or Rust file over 800 lines; the few still over are listed with their size in `rust/crates/xtask/file_sizes.txt`, where they may only shrink. It refuses a block written twice too (six lines of Lua or eight of Rust in a row, `twice.rs`): give it one owner; the ones that stand are in `rust/crates/xtask/twice.txt`, which may only shrink.
- **How a module is split:** a facade (`goals.lua`) and parts beside it (`goals_graph.lua`) that fill in the same table. Parts never require their facade; hooks written from outside are read through it when called. The folders are layers: a file requires its own folder and those before it in `rust/crates/xtask/layers.txt`; a field set on another folder's module has one setter, in `hooks.txt`; what stands against that is listed there and only shrinks (`check`). File names are unique, and `require("scripts.<dir>.<name>")` is the only form (`check` refuses the rest).
- **Lua globals depend on the stage.** `check` and `check-mod` reject a name that is neither local nor a global of Lua or that Factorio stage. A missing `require` counts: `util` isn't a global. This check needs Lua 5.2's `luac`; without it the harness reports the skipped check locally and fails in CI.
- **Cost per tick counts.** No scan per tick, bounded work per call, long searches split over ticks with the shared budget (`core/budget.lua`). Rules in [docs/performance.md](docs/performance.md).
- **Before the final tests of every release:** clean up and split what changed, have it audited, check that every document says what the mod does today, and bring the roadmap up to date (what is done, the state of each open item); the documents and the roadmap are the `documenter` agent's job, used for nothing else. Steps in docs/release.md.
- **Branches:** `main` holds what is published. Finished and tested work for the next version goes to `development`; what is being tried out, or may be dropped, to `experimental` (or a branch of its own from there). Something moves from `experimental` to `development` once it is tested and cleaned up, and from `development` to `main` for a release.
- **Nothing is published without the owner's OK**, and never touch their saves, mods folder, running game, config or keys. Reading logs and conversations is fine.
- **Reply to the owner in Spanish.** Code, prompts, documents and commits are in English. Changelog lines are short and for players.

## What `check` refuses outside the owner

These lists in [rust/crates/xtask](rust/crates/xtask/) hold the exceptions. Each line needs a reason (not `?`). The lists only shrink: `check` refuses an unlisted use, a higher count or a stale entry. Lower the count or remove the line when you move the work home. A game write, a row or a sum that `check` can't see is still the engine's: [the decision](docs/decisions.md) is the rule, `check` only what holds of it.

| List | What to ask instead |
|---|---|
| `standing.txt` | No new `util.standing` outside `core/util.lua` and `knowledge/parts.lua`. A name alone misses upgrades. Ask `parts.stands_at` for the building, `parts.served` for whether it still needs building. |
| `goal_status.txt` | Outside `production/goals*`, don't set a goal's status or compare it with `ACTIVE` or `COMPLETE`. Ask `goals.building` or `goals.built_up`: an active goal may be under measurement already. |
| `engines.txt` | No new direct mod calls or reads outside the owners in [engines.rs](rust/crates/xtask/src/check/engines.rs). For example, `crew/crafts.lua` owns the hand queue, `production/research_own.lua` the automatic research queue, `job/jobs_ghost_rules.lua` the robots' share and `core/guard.lua` every registration of an event, command or remote function. |
| `app_engines.txt` | The same for shipped Rust, not tests: [app_engines.rs](rust/crates/xtask/src/check/app_engines.rs) names the owners, including `fsx.rs` for file writes, `http.rs` for clients, `game.rs` for game commands and `cli/proc.rs` for child processes. |
| `changes.txt` | No write or call that changes the game outside the engine of its row in [changes.rs](rust/crates/xtask/src/check/changes.rs). One with no row anywhere is refused: give it an engine, and ask that. `game_writes.txt` is what the game's API lets a script change (`cargo xtask game-writes <runtime-api.json>` after a game update). |
| `engines_several.txt` | A row names one engine, and [one_engine.rs](rust/crates/xtask/src/check/one_engine.rs) names its function with the last word. No file outside an engine requires its parts. Listed: rows with several engines or none, and the parts required from outside. |
| `one_matter.txt` | A file that owns a row of engines.rs or changes.rs, or is in `knowledge/`, doesn't tell, start or end a job, or order a craft; Knowledge doesn't pause or judge a goal ([one_matter.rs](rust/crates/xtask/src/check/one_matter.rs)): answer, and let the procedure do it. |
| `defense_writers.txt` | A field of `rec.defense` has one file that writes it ([kept.rs](rust/crates/xtask/src/kept.rs)): call a function of that one. |
| `beside.txt` | What an engine decides by (a waiting order, who built it, a Stop, enemies near) isn't read beside it ([beside.rs](rust/crates/xtask/src/check/beside.rs)): ask the engine. |
| `alike.txt` | No block copied with its names or numbers changed, no sum written in two files ([alike.rs](rust/crates/xtask/src/check/alike.rs)). |
| `job_fields.txt` | A name on an engineer's job that is read without knowing its kind has its type and the files that write it there ([job_fields.rs](rust/crates/xtask/src/check/job_fields.rs)). Before a new writer: keep the same thing under the name, or take another name. This one may grow. |

## Mod

Determinism and saves
- Every peer of a multiplayer game must compute the same: no `pairs` order in decisions (sort, or `util.engineer_order()`), no state outside `storage`; a module's locals may only cache what comes from prototypes or is recomputed within the tick.
- Migrations run in `on_configuration_changed`, deterministic and safe to run twice. Saves of the last versions must load (`test reload`, `test migration`). Every build of a changed `mod/` calls it, under the same version too: the zip carries an empty migration named after the mod's files (`engineer-core/src/stamp.rs`); running the mod from the folder does not.
- One registration per event, in its file under `events/`: a second one silently replaces the first. `require` only at the top of a file.
- An empty Lua table serializes as `{}`, not `[]`: leave empty lists out.

Engineers, players and apps
- `rec.id` is the engineer (never reused), `rec.owner` the player's index (0: no player, only in tests; guard `game.get_player`). What an engineer has is kept by its id, what a player or an app has by theirs. Never use one for the other.
- `/aie` is the app's channel and refuses players. `bridge.admit` checks protocol, pairing and ownership before anything runs.
- Check access each time with `util.may_use`. Use `util.asking` for the speaker (the queued task's asker, otherwise the speaker bound when the app took the message: a guest at once, the owner only from the next turn). Don't treat a lapsed guest as the owner. Follow the [access rules](docs/decisions.md#who-may-do-what).
- Texts players see are locale keys; texts for the model and the app are plain strings.

Items, building and production
- For chests and machines on a surface ask `core/standing.lua` (chests, drills and labs); for what makes or holds an item ask `knowledge/index.lua`. `job/jobs_chests.lua` knows the chests given to the engineer. `job/supply.lua` finds sources, `knowledge/supply_choice.lua` compares trips, `job/base_supply_hand.lua` checks permission and takes the items. `core/put_away.lua` tracks ordered deposits and `crew/crafts_spoken.lua` what a trip has set aside.
- `knowledge/goals_ledger.lua` owns the list of goals (`here` for this surface); `knowledge/goal_kinds.lua` dispatches each kind's answers. Walk suspended jobs through `core/job_chain.lua`, not just `rec.job`.
- Ask `knowledge/plan_machines.lua` which machines can run a recipe, `knowledge/poles.lua` what a pole supplies and `production/claims.lua` whose ground a plan would take. `knowledge/parts.lua` tracks what still stands, what was lost and what a player removed.
- In `production/goals_capabilities.lua`, `goals.fuel_item(surface, force)` is the map's fuel choice, not an inventory check. `goals.work_fuel(e, n)` can fall back to `n` burnable coal already carried. For a particular burner ask `goals.burner_fuel` or `goals.carried_fuel`. `auto/autopilot_upkeep.lua` checks which raw fuels in the pack can save a trip.
- Keep poles out of the whole `bus.corridor(g)` (`production/bus.lua`), even before building the bus: belts, taps, branches, every slot's machines, labs and science belt. Route wires across the gaps.
- Move stacks, never `remove_item` plus `insert`: that loses quality, spoilage, ammo left and tags (`util.move_stack`, `move_items`, `move_from`).
- A recipe has several `categories` in 2.1 (`util.categories`, `util.crafted_by`). Tool directions are 0-3, the game's are 0-15.
- Use `core/smelter.lua` to recognize furnaces and set recipes, and `util.energy_kind` to check how a machine runs.
- For player orders, hand-mine at most `HAND_MAX` from an ore patch. The build order is exempt (`job/jobs_policy.lua`). Ask the owner for what a planet lacks. `production/outside.lua` counts available stock and actual deliveries, not promises.
- Check a goal's output, not just what stands. `production/goals_measure.lua` checks a column's sustained rate, but a mall must make each product. Goals reserve their ground; check the reservation again right before building, others plan at the same time.
- Place only where `util.can_build` allows: it also looks at farms' planting areas and at warmth on freezing planets.

Combat
- Nothing is fired whose blast reaches the engineer, players or own buildings.
- A job cut by an attack is set aside (`jobs.over`) and resumed, not lost. Who may cut it is asked of `jobs.may_break` only ([table](docs/decisions.md#combat)); whoever ends one looks for it wherever it waits (`jobs.drop_where`).
- Results say what is hand-placed and hand-fed; never call it automated.

## App and models

- A change to a tool changes `core/catalog.lua` and its handler together; the tests compare with `suites/mod_catalog.json` (rewrite it with `UPDATE_FIXTURES=1 rust/tools/xtask.sh test game`). `PROTOCOL` (mod and app, now 8) goes up only when an old app or mod couldn't work with the new one.
- Every reply costs the player money or time: let one call do more rather than adding turns. An engineer has one job at a time. A result with `started` as text ends the turn and waits for the job's event (the mod says it, `tool/tools.lua`); the catalog's `job` flag only refuses a second job in one reply.
- Conversations are append-only, with one exception: loading a file, `mend` (`agent/history.rs`) takes out replies with nothing to send and renames a call id used twice, with the reasoning saved before that, because a server refuses the whole conversation over them. What is sent is derived from the saved file (`compaction.rs`, `handoff.rs`); every tool call has its result, also after a stop. Claude's thinking blocks are bound to the exact prompt and tools.
- Tool results and errors are read by small models: say what happened, whose it is and the next call to make, in one or two short sentences.
- The coding CLIs (Claude Code, Codex, OpenCode) run locked down, in private folders, with only the game's tools; see [docs/coding-clis.md](docs/coding-clis.md). Never write to the owner's own CLI configuration.
- Use `credentials.rs` for keys. Never put one in `config.json`, a log, a command line or an error message.

## Commands

Run the harness through `rust/tools/xtask.sh`, which caps memory; plain `cargo` commands run from `rust/`.

```sh
rust/tools/xtask.sh check                 # format, build, unit tests, mod rules, codemaps and links; no game needed
rust/tools/xtask.sh check-mod             # mod rules, file sizes, layers and docs, without the full check
rust/tools/xtask.sh list                  # the game suites and the variables each takes
rust/tools/xtask.sh test <suite>          # against a real headless Factorio in a throwaway world
rust/tools/xtask.sh smoke-app             # the real app against a test server
rust/tools/xtask.sh eval planets          # the owner's local model playing scripted requests; one at a time
rust/tools/xtask.sh diag joblog <save>    # look into a copy of a save (also base, lines, red, spot; supply times finding items)
rust/tools/xtask.sh mod package           # the mod zip
```

- `check` can run out of its 6 GB on a cold build: build first with `cargo test --workspace --locked --no-run -j 4` in a larger scope.
- Game suites in parallel need a lock each (`FACTORIO_TESTS_LOCK=/tmp/...`) and their own worktree. While the owner uses the PC: one at a time on the shared lock.
- Planet and combat suites read the owner's mods (`FACTORIO_MODS`), never write there. A failed suite keeps its world in `.local/failed-saves/`.
- Waits in tests count game ticks, not seconds: with the PC busy the game runs slower. Compare a doubtful failure with the last release under the same load before calling it flaky.
- `test join` is the multiplayer gate: a server that loads a save mid-game (cold module locals, as a joining player) must reach the same `storage` and world as the one that made it. Run it, with `TEST_SPACE_AGE=1` too, after adding any module local or any work spread over ticks. It has no players, so it can't see GUI code.
- The test engineer has id 0 and owner 0.
- Test builds for the owner go to `.local/test-build-<version>/`; older ones are deleted once published or replaced.
- The version is in `mod/info.json` only; `rust/tools/sync-version.sh` copies it to the app. Players in one game need the identical mod zip.
