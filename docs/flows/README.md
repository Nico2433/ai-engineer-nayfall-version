# Flows, for developers

The paths of [how the engineer works](../how-it-works.md), with the file and the function behind each box. The colors and shapes are the ones explained there.

Each page has a diagram and then a table: the box, its `file.lua` and `function`, and the test case that walks it. A branch no case walks says "no case" and is listed again at the end of its table.

None of these pages is written yet: this is the plan. "Kinds" are the job kinds registered as `kinds.*`; "goals" are the kinds in `production/goal_kinds.lua`.

| Page | What it covers | Kinds | Tools | Goals |
|---|---|---|---|---|
| `request.md` | A message from the chat to the app and back; whose rights it has; what refuses a tool call; tools that only read or note | | observe, find, marks, recipes, items, inventory, plan, memory, remind_me, cheat_items, run_lua | |
| `jobs.md` | A job starting, being cut, set aside, going on, ending; the queue | | stop, queue, steps | |
| `moving.md` | Walking, following, vehicles, finding a way and getting unstuck | walk, come, follow, drive, ride | walk_to, come_to_me, follow_me, drive | |
| `supply.md` | Where an item comes from: the engine every order, build and goal shares | supply, collect, order_supply | | |
| `items.md` | Handing over, filling, taking, picking up | give, insert, take, pickup | give, insert, take, pick_up | |
| `crafting.md` | Hand crafts, fetching what they lack, smelting | craft, fetch_craft | craft | |
| `mining.md` | Digging by hand; drills on a patch | mine | mine, mine_patch | |
| `building.md` | Placing, ghosts, blueprints, lists of steps, taking down | place, ghosts, steps, unmark | place, build_ghosts, blueprint, deconstruct | |
| `goals.md` | A goal planned, sited, built, fed, measured, blocked and tried again | | goal | plain |
| `goal-kinds.md` | What each special goal does instead | | | farm, outpost, recycle, products, line, fluid |
| `bus-block.md` | A block on a bus: reading, budget, shape, site, building, taps, measuring | | | hung |
| `site-search.md` | Finding ground, a bit each tick, and what keeps others off it | | | |
| `research.md` | Research asked for, needed by a goal, or chosen by autopilot; filling labs | | research | |
| `autopilot.md` | One decision from start to end, on Nauvis and elsewhere | | | |
| `upkeep.md` | Refuelling, reloading, rebuilding, storage (written last: refuelling is being changed) | | | |
| `fighting.md` | Being hit, sheltering, going out for the base, clearing nests | evade, clear, shelter | clear | |
| `arming.md` | Guns, armor and kit; turrets and walls; artillery; repairs | equip, volley, repair | defense, fortify | |
| `death.md` | Dying, coming back, fetching the body | recover | recover_corpse | |
| `travel.md` | Rockets, ships, landing, the gear left behind | travel | travel | |
| `saves.md` | A new map, loading, a changed mod, a player joining, the app connecting | | | |
