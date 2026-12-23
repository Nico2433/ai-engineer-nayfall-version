# One owner per rule

The owner's rule (2026-12-23): every engine (search, planning, routes, combat, building, crafting, transfers, and what they stand on) lives in one place, so that a change or an optimization is made once. This is what five read-only audits of 0.2.80 (`306cd792`) and 0.2.81 (`6dbfe097`) found written more than once. "Seen" means read again in the code by the planner; nothing here was reproduced in a game yet, so each step starts with a failing case where a player could notice.

## A. Small, on `next-081`

| Rule | Owner | Also written in | What goes wrong |
|---|---|---|---|
| A machine's recipe, read (seen) | `core/group.lua` `recipe_of` | `goals_supply`, `bus_budget` | Same today; must stay so |
| What a drill digs (seen) | one function beside `group.product` | `group_read`, `index`, `goals_supply` | The first two count one product, no chance |
| A spidertron's own aim, kept and put back (seen) | `defense_vehicle` | `clear_fleet` | Two engineers, or defense and `clear` at once: the owner's setting could be put back wrong |
| Science pack order (seen) | one list | `goals_graph`, `plan`, `cells_labs` | `plan` skips military (it is the road to the rocket: said so, not another list) |
| Recipe by the item's own name (roadmap) | `core/handcraft` (`enabled_for`, `named`) | `engineer_kit`, `plan`, `salvage` (which technology unlocks) and lists of names | Left: they take names, not items, or were not checked one by one |
| Stock here, far chests included | `supply` | `outside.have` leaves tier 4 out | A goal could ask for an import that stands in a far chest. Check first: a finite far stock may be left out on purpose |
| Caches dropped when mods change (seen) | `events_boot` | `storage.outside`, `storage.readings` aren't in it | A reading under way with prototypes that are gone |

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

## Looked alike and stay apart

- Walking and driving routes; the reach of an enemy, a safe distance and a danger radius.
- Free ground to stand on and to build on (`find_non_colliding_position`).
- Product to recipe for hand smelting, input to recipe for a furnace that stands.
- The timers of goals (wait, retry, plan again, forget) and keep-busy's set-aside clocks.
- `outpost_search`'s inserter rate: the owner's number times its own share.
- `engineer.defend` and a combat job's aim: `jobs.tick` runs `defend` first, and a fighting stage writes `shooting_state` itself every tick, so the job's choice is the one applied. `defend` fires only while a stage writes none (driving, walking there). Read from the code; `hold_gun` is for the gun in hand too.
- `defense_arm.armor_value`: with damage expected it is `threat.armor_saves`; its own sum is for when there is none to weigh against, which `threat` has no answer for.
- A kit chest: supply on its own leaves it for arming, an order of the owner's (`allowed_chests`) may take from it.
- A ping near a chest names it, another engineer's only by a ping on it (or its group): a spot on the ground or the bus says nothing of their chests. A mark for a direct pickup is on the chest, and names it.
