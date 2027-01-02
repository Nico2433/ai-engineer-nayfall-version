# Performance in the mod

The mod's Lua runs inside the game tick, on every machine of a multiplayer game. The app's speed doesn't matter to the game.

## Rules

- **Budget work per tick.** Spread long work over ticks with a queue in `storage` and a fixed amount per call. Site searches share turns and planning units across engineers (`util.turn`, `util.take` in `core/budget.lua`); there is [no single budget for all work](decisions.md#project).
- **No wide scans on hot paths.** `surface.find_entities_filtered` over a large area belongs in a one-off job step, not in a per-tick handler. Cache results in `storage` and update them from build/mine/death events.
- **Guard what the game calls.** Register through `core/guard.lua`, and give `guard.call` a function and its arguments, never a closure made for the call. Measured over 1,000,000 calls of an empty function (2026-12-26): 18 ns direct, 43 ns under `pcall`, 76 ns guarded (`xpcall` with the traceback), so some 2 µs a tick for the calls of `on_tick`.
- **Filter events.** Pass event filters to `script.on_event` (as `on_entity_died` already does) instead of filtering in Lua.
- **Cheap polls.** `poll` runs every 500 ms of wall time over RCON. It must read prepared data, not compute it. Format event text when the event is emitted, not when it is polled.
- **Stable strings for the model.** `tools` returns the catalog built at mod load. The app builds the prompt from fixed text and world facts. Keep both stable so the provider can reuse its prompt cache.
- **Deterministic.** Use `game.create_random_generator`, not `math.random`. Never base decisions on `pairs` order (use `util.engineer_order()` for engineers). Keep state in `storage`. Local caches may hold prototype data across ticks, but recompute changing facts within the tick, as `knowledge/site.lua` does for cold surfaces. A module local never remembers what was done or shown (a joining player has none): GUI state goes on the element (`ui/gui_tasks.lua`'s `tags`). `test join` compares a peer that just loaded with one that had been playing, at save points with work under way.
- **Pure memos in module locals.** What only the prototypes and a call's own inputs decide may be cached in a module local, keyed by every input it reads (`imports.native`, `origins`, the technologies' static facts in `world_profile`): cold or warm, on every peer, the same answer. The big once-per-load ones are filled a slice a tick after a load (`knowledge/warm.lua`; prototype tables built by `core/staged.lua`), which only reads; whatever is still missing when needed is built then.
- **Facts read in steps.** `milestones.tick` calls `world.frontier_step` for keep-busy's research choices (state in `storage.milestones[id].job`). It starts a new job when research or the place changes or the choice is about to expire. Meanwhile it uses what still holds of the old facts. It waits `WARM_TICKS` after a new game or mod change for the prototype tables to warm up. A change of goals alone reuses the facts.
- **Goal planning.** `knowledge/tech.lua` reuses prerequisite checks across recipes in a plan. Walking the tree again for each recipe once took 16 seconds on a large mod pack. `audit/plan_walks` counts technology reads, not seconds. `production/goals_planning.lua` spreads work over ticks for keep-busy, replanning, supply goals and bus blocks. A player's ordinary column can still be planned in one call.
- **Garbage collector.** Leave it as the game sets it; `check-mod` refuses `collectgarbage` in the mod. Up to 0.2.79 `control.lua` set the generational mode: the game steps the collector every tick, and in that mode a step is a whole pass over the mod's memory (20.7 ms a tick with 150,000 small tables, 0.04 in the default mode), which held the owner's modded save at 45 UPS. The game shows it as *Lua garbage incremental* in F4's `show-time-usage`, not under the mod's own line. Keep code free of `__gc` and `collectgarbage("count")` (desync risks).

## Measuring

- In game: `F4` → `show-time-usage` shows per-mod script time each tick.
- `/measured-command <lua>` times a single command.
- Compare UPS on the same save before and after a change; record the numbers in the pull request.
- A change to the tool catalog or a prompt makes the provider's prompt cache miss once, on the first request after the update.

## Slow ticks left (2026-12-25)

Measured on a copy of a late modded world (live, over 6 ms) and a Space Age one (over 10 ms), the same 36,000 ticks, quiet core, the mod's `on_tick` only. The other handlers never took 6 ms and were under 0.1% of the mod's time (no bridge or remote calls in these runs). Runs of one tree differ by up to a quarter in how many ticks are over the line, so compare what a function takes, not the tick counts.

**Mended** since that table: which machine kinds the frontier may use is asked once a job (slow ticks holding a frontier step 87 to 51-64); getting a build's items lists each item's recipes once and asks for a hand machine's recipe only where it could smelt (`get_items` 640-490 to 400 ms over the ten minutes); a frontier job that has facts to serve meanwhile makes one map search a call over the technologies.

**Left**, with what it would take:

| What | Measured | What it would take |
|---|---|---|
| The first frontier job after a load or in a new game (live) | Its technologies' step: 15 of 39 calls over 6 ms, worst 31-34. About 80% is cold map searches, 3 a call at 2-3 ms. | One search a call: 104 calls, 3-8 over 6 ms, but the engineer waits about 1.1 s longer for its first choice. Not taken: the warm-up may not get later. |
| The rest of a build decision (`cells_build.build`, live) | `get_items` still about 7 ms a call (worst 29-62); the rest of those ticks is over 6 ms without it. | Spreading one decision over several ticks. |
| Several goals decided in one tick (SA) | 4 goals' `evaluate` and `feed`, about 11 of a 26 ms tick. Nothing is asked twice in an amount that matters. | Fewer goals a decision: each would be looked at less often. |
| The build order's survey (SA) | 2-3 ms over 384 entities, 132 of them inserters. Reading each inserter's ends once saved 0.1-0.2 ms (not kept). | Keeping what only the layout decides until something is built or mined (a new owner), or surveying over several ticks. |
| `claims.keep_out` (both) | 3-5 ms a call on live with no box to return: agricultural towers are searched for 512 tiles round (3.4-4.6 ms a search, 0.3-0.4 at 200). Its copies of other goals' boxes cost nothing measurable. | A list of towers kept from build and mine events instead of the search. |
| The first question about a smelted item that needs a machine and fuel (live, gold plate) | 37-54 ms once: `fuel_for` asks cold map searches for each fuel (34-39 ms of it). Sulfur went from 4 to 0.35 ms. | `smelt_recipe` answering over several ticks, as the site searches do. |
| `kit.step_all`, `defense.arm` (live) | About 17 slow ticks, worst 46. | Not looked into. |
| `pollution.manage` to `enemies.near` (live) | About 8 slow ticks, worst 16. | Not looked into. |
| `boiler_feed` to `power_sources` (SA) | 11% of the slow ticks' time, under 1 tick brought under 10 ms without it. | Not looked into. |
| `base_supply.far` (live) | 2 ticks, worst 190. | Measure again with the current pickup rules (`job/supply.lua`, `knowledge/supply_choice.lua`). |
| Adding a goal once its plan is there (live, 70 goals) | `goals.add` 18 ms in the middle, 7 of 70 over 50, worst 75-199 between runs (plans of up to 1,029 recipes). It was 203 and 696 with the whole search in it. | The goal's plan is resolved three times over there (the graph, its parts, its supply); taking the job's finished plan instead of its choices. |
| A plan's search over ticks (live, 70 plans) | 38 of 40,884 slices over 10 ms, worst 35; not the same ones from run to run. A plan comes 710 ticks after it is asked for in the middle, 1,205 at most. | Nothing named: mostly one cold map search or the garbage collector. |
| A plan's last slices (live) | 9 of 360 over 10 ms; worst 79-142, the first plan after a load (`wood-science-pack`), then 22. | Not looked into: the first one fills what is read once a load. |
| A goal planned in one go: asked by a player with no main bus near, with a recipe named, or when no block makes it (`block_goal.column`) (live) | 54 of 70 over 100 ms, 159 in the middle, worst 587 (`steam-science-pack`), then 305. The ask itself, with a main bus near, only hangs the goal: 30-51 ms in the middle, worst 100-143 (seven runs). | The goal tool answering that the plan is being worked out, and the goal following some seconds later. |

### Searches for a spot (2026-12-25)

Keep-busy's searches for a spot go through `look` (`auto/autopilot_layout.lua`): 300 questions a decision, the next decision goes on. Worst call before (one run) and after (each call's best of three runs, quiet core), in scenes made for it (a 20 wide lake between the network and 41x41 coal; ground with no free tile, 1,600 poles): electric pair 944-3,466 to 12 ms, belt drill 1,359-1,430 to 13, radar 2,914 to 9, burner pair 119 to 13, stash 85 to 6, `lines.place` 72 to 16.5. Questions are counted in `audit` (`sea_spots`, `full_spots`), not milliseconds.

**Left**: what still looks at every spot, or a whole pole's, in one call:

| What | Worst made to happen | What it would take |
|---|---|---|
| A column's first poles beside generators no pole reaches (`cells_search.generator_poles`) | 195-249 ms once a search, 693 solar panels and no pole | A search over ticks: the poles tried are spread over all the generators, so all are asked. |
| A lab by the grid (`autopilot_science.grid_lab_spot`), one pole a decision | 52 ms a call, 40 calls (86 before the sort read each place once), 1,600 poles on full ground | Less than a pole a decision, with what it learnt of the tiles kept between. |
| A building fed by hand (`autopilot_hand.hand_spot`) | 16 ms once, 200 claims on full ground (33 before) | `look`, if it is ever seen in a real base (5 ms on live). |
| `lines.place`, its first call | 16.5 ms: finding and sorting the tiles | Reading them a call before. |
| The block's walk to the network (`block_build`), the coal line's poles (`autopilot_coal.coal_line_poles`) | Read only, not measured: some 225 questions a pole, up to about 20 and 70 poles | `poles.way`, or a budget of their own. |

## The order of a column's cells (2027-01-02)

`arrange` (`production/cells_geometry.lua`) swaps the cells of a goal's column, two at a time, while more parts pass between them by inserter. Each try was laid out as a column and settled, so one call took the cube of the cells and more, and the search for a place asks it again at every decision. It now works the score out from each cell's recipe and machine, reads the whole column only for a swap that could be better, and stops at a count of work (never a time: every peer stops at the same swap). In the plain game every column of up to 64 cells keeps the order it had; a bigger one may end with fewer links than a search without the limit finds.

Milliseconds for one call, plain game:

| Cells | Goal (everything researched) | 0.2.79 | Before | After |
|---|---|---|---|---|
| 17 | 30 military science a minute | 173 | 27 | 0.6 |
| 32 | 60 military science | 2,220 | 380 | 2 |
| 50 | 10 cars | 4,000 | 775 | 6 |
| 57 | 60 chemical science | | 3,240 | 9 |
| 60 | 120 military science | 9,850 | 1,480 | 6 |
| 108 | 120 chemical science | | 23,700 | 16 |
| 146 | 300 military science | | 33,000 | 28 |
| up to 1,000 | any | | | 28 at most |

**Left**, in the decision that places a big column: asking the ground about each of its parts, `missing` (`auto/autopilot_place.lua`) and `in_the_way`: 50 and 16 ms at 292 cells, 176 and 92 at 998. While a big column looks for its place, a decision takes up to about 60 ms, `find_column` 20 to 43 of them.

## Reading where the base is (2026-12-26)

`core/where.lua` searched the whole surface for machines and grouped them in one call: what "go to base" and the look around ask. A base doesn't move, so it is now read in pieces, a few chunks a tick, and the last whole reading answers (in 0.01-0.02 ms). It is read again after 5 minutes (10 s where nothing was found). Only a walk asked for before the first reading waits for it.

Quiet core, the mod's own call timed. Before: one call. After: the worst tick's share, each tick the best of 4 runs, and the ticks a whole reading takes.

| Where | Before | After, worst tick | Ticks a reading |
|---|---|---|---|
| Owner's save and mods, nauvis (470 machines, 373 regions) | 11.7-12.5 ms | 0.43 ms | 124 (2 s) |
| The same, lignumis (112 machines, 318 regions, forest) | 10.5-11.6 ms | 0.53 ms | 98 |
| 1,000 furnaces | 6-29 ms | 0.31 ms | 45 |
| 5,000 | 34-61 ms | 0.30 ms | 148 |
| 20,000 | 133-148 ms | 0.45 ms | 574 (10 s) |
| 50,000 | 330-510 ms | 0.53 ms | 1,417 (24 s) |

In single runs on the made bases of 20,000 and more, lone ticks of up to 31 ms showed up, at another tick each run; the cause wasn't looked into. A search's cost grows with everything in its area, trees included, which is why a search weighs 10 buildings in the budget.

## Timing checks in the harness

LuaProfiler measures wall time, so a preempted call reads slow. For a timing check over its limit, `rust/crates/xtask/src/timing.rs` takes up to three runs and checks each call's minimum against the same limit. Repeatable measurements run again in place. A planner changes its search state, so its case runs again on a fresh server with cold caches. Timing retries don't cover functional failures. Use `timing::best` and `timing::check` for new assertions; don't raise limits to hide noise.

[`plan-all`](../rust/crates/xtask/src/suites/plan_all.rs) times each planning command including the round trip. Above two seconds it retries up to three times on the same server and keeps the shortest time. For the fully researched run it unlocks up to 50 technologies per command before timing the plans.
