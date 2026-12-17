# Performance in the mod

Status: current (checked at 0.2.75). The rules are followed by the mod's planners: stepped searches with a shared per-tick budget (`util.take`/`util.turn`, `storage`-held queues), prototype-only lookup tables built once per load, event filters, and prepared data for `poll`.

The relay's language does not affect the game. Lua in the mod does: every line runs inside a game tick, on every machine in a multiplayer session. Moving logic from the helper into the mod makes these rules matter more.

## Rules

- **Budget work per tick.** Spread long work over ticks with a queue in `storage` and `script.on_nth_tick`, processing a fixed number of items per call. The existing pattern: `jobs.tick` every tick, `autopilot.tick` every 30.
- **No wide scans on hot paths.** `surface.find_entities_filtered` over a large area belongs in a one-off job step, not in a per-tick handler. Cache results in `storage` and update them from build/mine/death events.
- **Filter events.** Pass event filters to `script.on_event` (as `on_entity_died` already does) instead of filtering in Lua.
- **Cheap polls.** `poll` runs every 500 ms of wall time over RCON. It must read prepared data, not compute it. Format event text when the event is emitted, not when it is polled.
- **Stable strings for the model.** Prompt and tool schemas returned on `hello` should be built once (on init/config change) and reused, both for speed and so the provider's prompt cache hits.
- **Deterministic.** No `math.random` outside `game.create_random_generator`, no iteration order assumptions over `pairs` that affect game state (loops over engineers use `util.engineer_order()`), no state outside `storage`. The stated exceptions are prototype-only lookup tables built once per load in sorted order (`reach.lua`, `imports.lua`, `sources.lua`) and weak caches keyed by live objects. Desyncs are worse than slowness.
- **Garbage collector.** `control.lua` switches this mod's Lua state to the generational collector (`collectgarbage("generational")`): with it the stepped planners' worst calls stay under the per-call limits; keep code free of `__gc` and `collectgarbage("count")` (desync risks).

## Measuring

- In game: `F4` → `show-time-usage` shows per-mod script time each tick.
- `/measured-command <lua>` times a single command.
- Compare UPS on the same save before and after a change; record the numbers in the pull request.
- **Changing the catalog or a prompt changes the cache once.** 0.2.35 moved the tool schemas' and descriptions' rates to items a second (`per_second` first in `plan`, `goal`, `mine_patch`): the provider's prompt cache misses on the first request after the update, then hits again.

## Timing checks in the harness

LuaProfiler measures wall time, so on a loaded host a preempted call reads slow. A `cargo xtask` timing check over its limit is measured again, up to three runs in all, and the same limit is held against each call's minimum over those runs (`rust/crates/xtask/src/timing.rs`): the mod's own cost shows every time, host noise doesn't. A repeatable measurement (the `game` suite's) is repeated in place; a planner's calls change its search state, so the whole case runs again on a fresh server, cold caches included. Functional failures are never run again. A new timing assertion uses `timing::best` and `timing::check`, and its limit is not raised to hide noise.
