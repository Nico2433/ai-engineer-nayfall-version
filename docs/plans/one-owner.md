# One owner per rule

The owner's rule (2026-12-23): every engine (search, planning, routes, combat, building, crafting, transfers, and what they stand on) lives in one place, so that a change or an optimization is made once. This is what five read-only audits of 0.2.80 (`306cd792`) and 0.2.81 (`6dbfe097`) found written more than once. "Seen" means read again in the code by the planner; nothing here was reproduced in a game yet, so each step starts with a failing case where a player could notice.

## A. Small, on `next-081`

| Rule | Owner | Also written in | What goes wrong |
|---|---|---|---|
| Recipe by the item's own name (roadmap) | `core/handcraft` (`enabled_for`, `named`) | `engineer_kit`, `plan`, `salvage` (which technology unlocks) and lists of names | Left: they take names, not items, or were not checked one by one |

## B. Blocks on the bus, on `busn-ask`

- The ground of a block: `cells.keep_out`, not "anyone else's plans" (seen; a block could stand on the engineer's own planned ground).
- Poles of a block: `knowledge/poles.lua`, and `block_poles` only as its cover (seen).
- The block's kit: chosen like every goal's, not `small-electric-pole` and `wooden-chest` by name (seen).
- `bus_budget`: status and recipe from their owners, once A is in.

## C. Pieces of their own, one at a time

1. **Finding a place.** About 19 searches share `can_build`, the claims and little else. One stepped core (candidates in order, ground, claims, score, a bounded cost per tick); blocks first, then outposts, columns, farms, the rest as each is touched. Each search keeps its own candidates and score: those are different questions.
2. **What a layout is made of.** Inserter, long inserter, chest, pole and belt for a goal from one kit that picks the best the force has. Seven files hold a default name today.
3. **Walking a belt.** `bus_read`, `group_read`, `autopilot_ore_growth` follow belts, undergrounds and splitters each their way.
4. **Work in the background.** `index`, `group_judge`, `block_build` and `base_supply` each keep their own limit a tick and may fall on the same one. Measure the sum first, then `core/budget.lua`.
5. **The fixed opening of Nauvis** goes ([decisions](../decisions.md)); its lists, clocks and coal-only sums go with it. Two gaps first: building on while pollution nears a nest, and the slow stretch between minutes 145 and 215.
6. The rest of the roadmap's "Central systems, what is left": spare power, another player's things, mining like a player.
7. **Planning, spread over ticks** (with the roadmap's "Planning a goal late in a big pack"). Which recipe for an item: `plan` scores one step (`plan.recipe_for`), goals search and compare (`goals_rank`). `plan` now reads the standing goals' choice and says when there is none; the rest is `goals.resolve` spread over ticks, which `plan`, `goal add` and keep-busy all wait on. A search inside one tool call is out: it held the game 0.7 s on the owner's world.

## Corrections to what was said here

- Who is hostile: under our own cease-fire only the engine's nearest-enemy search misses attackers. Its count of them (`find_enemy_units`) sees them, tested.
- A goal's status: no difference a player could see was shown (a paused finished goal asked for again turned `COMPLETE` again by itself). It was a cleanup.
- A machine's status: no difference a player could see was found either. `index` lists a drill only while it has a mining target, so it never showed a mined-out one as "idle" (read from the code). `bus_budget` still reads statuses its own way: the bus lane's (section B).
- A machine's recipe: `goals_supply`, `pipe_net` and `chest_spare` now ask `group.recipe_of`. `bus_budget` still has its own: the bus lane's (section B).

## Looked alike and stay apart

- Stock here: planning (`outside.have`) leaves far chests out on purpose, a finite stock isn't a source (owner). The ask names what one holds (`supply.stocked` finds it, `outside.far_note` words it).
- `storage.outside` isn't dropped when mods change: it is what pods really brought (a measured rate needs two deliveries in 30 minutes), asked for only by the names of items that exist. `storage.readings` is dropped (not proven by a case: it takes a mod change).
- Walking and driving routes; the reach of an enemy, a safe distance and a danger radius.
- Free ground to stand on and to build on (`find_non_colliding_position`).
- Product to recipe for hand smelting, input to recipe for a furnace that stands.
- The timers of goals (wait, retry, plan again, forget) and keep-busy's set-aside clocks.
- `outpost_search`'s inserter rate: the owner's number times its own share.
- `engineer.defend` and a combat job's aim: `jobs.tick` runs `defend` first, and a fighting stage writes `shooting_state` itself every tick, so the job's choice is the one applied. `defend` fires only while a stage writes none (driving, walking there). Read from the code; `hold_gun` is for the gun in hand too.
- `defense_arm.armor_value`: with damage expected it is `threat.armor_saves`; its own sum is for when there is none to weigh against, which `threat` has no answer for.
- A kit chest: supply on its own leaves it for arming, an order of the owner's (`allowed_chests`) may take from it.
- A ping near a chest names it, another engineer's only by a ping on it (or its group): a spot on the ground or the bus says nothing of their chests. A mark for a direct pickup is on the chest, and names it.

## Ground and power (0.2.81 audit, `next-place`)

Settled, one owner each:
- **Does this pole supply that**: `knowledge/poles.lua` (`supplies`, `supplier`, `fed` for "on a powered network"). `check` refuses the supply arithmetic written elsewhere (an inflated supply distance, a supply square overlapped by hand).
- **What makes a network powered**: the list is `poles.SOURCES` (`check` refuses another), the powered poles round a point are `poles.network_step` (`poles.network` runs it to its end). A circle of 256 tiles for the sources: what every other "within 256 tiles" here means; the squares were only how the search was sliced.
- **How much power is spare**: `power.load` / `power.pole_load`, from the networks' own statistics.
- **Whose ground is this**: `production/claims.lua` (`keep_out`; `without_bus`, `without_plan`, `without_plant`, `near`), and one reading of a goal's boxes in `goals_index` (`boxes_of`). `check` refuses another list made from the goals' areas. `util.can_build` still knows none of it.
- **Where an offshore pump goes**: the fluid line's stepped shore search (`fluid_line.pump_step`: warm, off claimed ground); `power.spot` / `power.plant` lay a steam plant on its spots, `unlock` builds on them. `check` refuses another shore search.

Still to call it, in files other lanes hold: `combat/arms.lua` `M.powered` (a pole in reach plus 0.9, no size of the turret, no live network) `production/block_poles.lua` `covers`, and `production/block_build.lua` `SOURCES` (to `poles.SOURCES`). For claims: `production/block_site.lua` `rectangle` (`autopilot.claims`, goals and other engineers only: no plant, own plan or towers), and `combat/*` (fortify, turret drops, siege, walls, storm rods ask nothing).

