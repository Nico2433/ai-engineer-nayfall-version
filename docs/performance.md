# Performance in the mod

The mod's Lua runs inside the game tick, on every machine of a multiplayer game. The app's speed doesn't matter to the game.

## Rules

- **Budget work per tick.** Spread long work over ticks with a queue in `storage`, a fixed number of items per call, and the shared budget between engineers (`util.take`, `util.turn` in `core/budget.lua`).
- **No wide scans on hot paths.** `surface.find_entities_filtered` over a large area belongs in a one-off job step, not in a per-tick handler. Cache results in `storage` and update them from build/mine/death events.
- **Filter events.** Pass event filters to `script.on_event` (as `on_entity_died` already does) instead of filtering in Lua.
- **Cheap polls.** `poll` runs every 500 ms of wall time over RCON. It must read prepared data, not compute it. Format event text when the event is emitted, not when it is polled.
- **Stable strings for the model.** `tools` returns the catalog built at mod load. The app builds the prompt from fixed text and world facts. Keep both stable so the provider can reuse its prompt cache.
- **Deterministic.** Use `game.create_random_generator`, not `math.random`. Never base decisions on `pairs` order (use `util.engineer_order()` for engineers). Keep state in `storage`. Local caches may hold prototype data across ticks, but recompute changing facts within the tick, as `production/site.lua` does for cold surfaces. A module local never remembers what was done or shown (a joining player has none): GUI state goes on the element (`ui/gui_tasks.lua`'s `tags`). `test join` compares a peer that just loaded with one that had been playing, at save points with work under way.
- **Pure memos in module locals.** What only the prototypes and a call's own inputs decide may be cached in a module local, keyed by every input it reads (`imports.native`, `origins`, the technologies' static facts in `world_profile`): cold or warm, on every peer, the same answer. The big once-per-load ones are filled a slice a tick after a load (`knowledge/warm.lua`; prototype tables built by `core/staged.lua`), which only reads; whatever is still missing when needed is built then.
- **Facts read in steps.** `world.frontier_step` makes keep-busy's research facts a step a call (state in `storage.milestones[id].job`), one step a tick from `on_tick` (`milestones.tick`). The frontier is never read in one call: a job is asked for when research or the place moves or the choice is about to expire, and meanwhile the old facts are used (after research only what still holds; else keep-busy says it's looking). No job step runs for `WARM_TICKS` after a new game or mod change, so the prototype memos are warm; goals changing alone re-chooses from the facts held. Still slow, known: `plan` (goal planning) and the first `recipes` call of a server (about 40 ms, its looks around home).
- **Garbage collector.** Leave it as the game sets it; `check-mod` refuses `collectgarbage` in the mod. Up to 0.2.79 `control.lua` set the generational mode: the game steps the collector every tick, and in that mode a step is a whole pass over the mod's memory (20.7 ms a tick with 150,000 small tables, 0.04 in the default mode), which held the owner's modded save at 45 UPS. The game shows it as *Lua garbage incremental* in F4's `show-time-usage`, not under the mod's own line. Keep code free of `__gc` and `collectgarbage("count")` (desync risks).

## Measuring

- In game: `F4` → `show-time-usage` shows per-mod script time each tick.
- `/measured-command <lua>` times a single command.
- Compare UPS on the same save before and after a change; record the numbers in the pull request.
- A change to the tool catalog or a prompt makes the provider's prompt cache miss once, on the first request after the update.

## Timing checks in the harness

LuaProfiler measures wall time, so a preempted call reads slow. For a timing check over its limit, `rust/crates/xtask/src/timing.rs` takes up to three runs and checks each call's minimum against the same limit. Repeatable measurements run again in place. A planner changes its search state, so its case runs again on a fresh server with cold caches. Timing retries don't cover functional failures. Use `timing::best` and `timing::check` for new assertions; don't raise limits to hide noise.
