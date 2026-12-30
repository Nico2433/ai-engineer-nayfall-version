# Flows, for developers

The paths of [how the engineer works](../how-it-works.md), with the file and the function behind each box. The colors and shapes are the ones explained there.

Each page starts with where the job kinds, tools and goal kinds come in. Then come its diagrams, each with a table: the box, its file and function, and the test case that walks it.

- Files of the mod are written from [`mod/scripts/`](../../mod/scripts/codemap.md), files of the app from `rust/crates/`.
- Cases are `suite/case` of [the game suites](../../rust/crates/xtask/src/suites/), or a Rust test by file and name. A box no case walks says "no case" and is named again under its table: its arrows were read in the code, and nobody has run them.
- Every arrow was read in the code. A case shows that its box is reached; it need not take every arrow out of it.
- `check` and `check-mod` hold the pages to the code: a function that moved or was renamed fails with the page, the line and the file it is in now. They can't tell whether an arrow is still true, so a change of behavior corrects its page.

"Kinds" are the job kinds registered as `kinds.*`; "Goals" are the kinds in `knowledge/goal_kinds.lua`, and a goal of none of them is plain.

| Page | What it covers | Kinds | Tools | Goals |
|---|---|---|---|---|
| [`request.md`](request.md) | A message from the chat to the app and back; whose rights it has; what refuses a tool call; tools that only read or note | | observe, find, marks, recipes, items, inventory, plan, memory, remind_me, cheat_items, run_lua | |
| [`jobs.md`](jobs.md) | A job starting, being cut, set aside, going on, ending; the queue | | stop, queue | |
| [`moving.md`](moving.md) | Walking, following, vehicles, finding a way and getting unstuck | walk, come, follow, drive, ride | walk_to, come_to_me, follow_me, drive | |
| [`supply.md`](supply.md) | Where an item comes from: the engine every order, build and goal shares | supply, collect, order_supply | | |
| [`items.md`](items.md) | Handing over, filling, taking, picking up | give, insert, take, pickup | give, insert, take, pick_up | |
| [`crafting.md`](crafting.md) | Hand crafts, fetching what they lack, smelting | craft, fetch_craft | craft | |
| [`mining.md`](mining.md) | Digging by hand; drills on a patch | mine | mine, mine_patch | |
| [`building.md`](building.md) | Placing, ghosts, blueprints, lists of steps, taking down | place, ghosts, steps, unmark | place, build_ghosts, blueprint, deconstruct, steps | |
| [`goals.md`](goals.md) | A goal planned, sited, built, fed, measured, blocked and tried again | | goal | plain |
| [`goal-kinds.md`](goal-kinds.md) | What each special goal does instead | | | farm, outpost, recycle, products, line, fluid |
| [`bus-block.md`](bus-block.md) | A block on a bus: reading, budget, shape, site, building, taps, measuring | | | hung |
| [`site-search.md`](site-search.md) | Finding ground, a bit each tick, and what keeps others off it | | | |
| [`research.md`](research.md) | Research asked for, needed by a goal, or chosen by autopilot; filling labs | | research | |
| [`autopilot.md`](autopilot.md) | One decision from start to end, on Nauvis and elsewhere | | | |
| [`upkeep.md`](upkeep.md) | Refuelling, reloading turrets, rebuilding, storage, keep-fed orders | upkeep | | |
| [`fighting.md`](fighting.md) | Being hit, sheltering, going out for the base, clearing nests | evade, clear, shelter | clear | |
| [`arming.md`](arming.md) | Guns, armor and kit; turrets and walls; artillery; repairs | arm, equip, kit, made, door, volley, arty, fortify_fire, repair | defense, fortify | |
| [`death.md`](death.md) | Dying, coming back, fetching the body | recover | recover_corpse | |
| [`travel.md`](travel.md) | Rockets, ships, landing, the gear left behind | travel | travel | |
| [`saves.md`](saves.md) | A new map, loading, a changed mod, a player joining, the app connecting | | | |
