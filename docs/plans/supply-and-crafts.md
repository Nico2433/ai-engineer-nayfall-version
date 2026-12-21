# Supply and crafts

Plan for roadmap items 6, 7, 9, 10, 11 and 13 (the owner's game of 2026-12-20), reviewed by the oracle on 2026-12-21. Removed once done; what stays goes to the codemaps and decisions.

## Shape

- The crafting-queue owner comes first and stands alone: reservations and a `stop` that sticks fix items 10, 11 and 13 without the supply index.
- "Where can I get X near here" is a thin facade over the owners that exist, not a bigger `base_supply`: tier 1 `jobs_own_stock.own_sources` (`rec.built`), tier 2 what the owner gave (memory chests of every role, chests and outputs inside a saved place), tier 3 `base_supply` (only with its map setting on, as today). `base_supply` only gains source kinds.
- A saved place is a point today (`crew/memory.lua`): tier 2 needs a radius or an area stored with it (to decide).

## Modules

- `job/crafts.lua`, the only caller of `begin_crafting` (a `check` rule refuses it elsewhere). `rec.crafts = {list = {{item, count, by, task}}, held = {by, tick}, reserved = {[task] = {[item] = n, until}}}`; `by` is `request | kit | upkeep | autopilot | care`. API: `start`, `free` (held minus other tasks' reservations), `reserve`, `release`, `list`, `cancel(index | "all")`, `stop`, `resume`. Automatic kinds are refused while held or when their ingredients aren't free. Reservations end with their task or a TTL. `stop crafting` (`tool/tools_action.lua`) moves here; recipe expansion reuses `autopilot_acquire.plan_crafts`.
- `production/supply.lua`, the facade: `find(rec, item, quality, need, opts)` -> `{tier, entity, inv, avail, x, y}` / nil / `"scanning"`, ordered by tier, distance, unit number, with today's exclusions (siblings, goal reservations, `exclude`, `no_harvest`); `available`; `withdraw` (tiers 1-2 recheck and move, tier 3 `base_supply.withdraw`). No storage of its own.
- `production/supply_given.lua`, tier 2: lists and ranks only; `jobs_chests.allowed_chests` stays the owner of what may be taken. Cached per engineer (`rec.given_view`, TTL), one bounded query per place.
- `base_supply`: split first without behaviour change (`base_supply_scan.lua`, `base_supply_view.lua`; the file is past 800 lines). New kinds: a chest a same-force drill drops into (prototype drop vector, fail closed; an inserter taking from it still rules it out); agricultural towers' output, and chests an inserter fills from a tower. Drop `storage.base_supply` on configuration change.
- Tower fields: `production/site.lua` owns the geometry (`site.tower_areas`, passed to `jobs_find.nearest` by `mine`).

## Steps

Each ships alone with `check` and the game suites green, and its own test.

1. `crafts.lua` as a pure wrapper; the seven callers routed through it. Test: the `check` rule, kit/defense/autopilot suites.
2. `stop` sticks. Test: low turret, craftable ammo, `stop crafting`, N upkeep rounds with an empty queue; `resume` crafts again.
3. Reservations: a request's `take` reserves what it fetched; kit and upkeep use `free`. Test: item 11 replayed with autopilot off (recipe picked from prototypes): the craft succeeds, the kit stock is unchanged.
4. Dart runaway: trace on a copy of the owner's save why held ammo wasn't loaded, then fix in `arms` or upkeep (a guard is on fix-081). Test: a turret that won't take the held ammo; the held count stays bounded.
5. Tower-field plants left by `mine` (done on fix-081). Test: tower with grown plants and a wild tree; mine wood; the plants stay.
6. Split `base_supply`. Test: its suite.
7. Drill-fed chests and tower output in tier 3. Tests: drill into chest found; tower -> inserter -> chest found; a chest emptied by an inserter not found.
8. `supply.lua` with tiers 1-3, used by fuel upkeep. Test (item 7): setting off, a saved place round a drill-fed fuel chest, a burner low: it takes from the chest, no mine job.
9. get_items, kit restock and job stock stages on `supply`, their own chains deleted. Tests: autopilot, kit, give/insert suites; memory before force; own before memory.
10. Later and apart: reuse and growth of existing labs and blocks (Scale and layout), querying `supply` and goal blocks.

## Risks

- Desync: order by tier, distance, unit number only; `ipairs` over memory lists.
- Saves: `rec.crafts == nil` is empty; `test reload` and `test migration`.
- Lag: more entries (towers, drills) and a drill query per chest. Measure on the owner's 226-mod save: units and cells per tick, entries per view, view rebuild ticks, frame time during keep-busy, before and after step 7.
- Combat: `stop` can starve turrets: ask the owner whether survival crafts (`care`, `storm`) are exempt; observe says "automatic crafting stopped". Reservations need a TTL.
- Autopilot: get_items' source order changes (today: memory build chest, storage, stash, goal outputs); farm `carried` accounting, `seed_pending`, fuel's "reachable" and `no_fuel_said` must keep working; tier 1-2 withdraws don't pass `base_supply`'s setting check.
