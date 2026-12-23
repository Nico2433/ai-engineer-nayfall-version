# One owner per rule

The owner's rule (2026-12-23): every engine (search, planning, routes, combat, building, crafting, transfers, and what they stand on) lives in one place, so that a change or an optimization is made once. This is what five read-only audits of 0.2.80 (`306cd792`) and 0.2.81 (`6dbfe097`) found written more than once. "Seen" means read again in the code by the planner; nothing here was reproduced in a game yet, so each step starts with a failing case where a player could notice.

## A. Small, on `next-081`

| Rule | Owner | Also written in | What goes wrong |
|---|---|---|---|
| Who is hostile (seen) | `core/enemies.lua` | `defense_attack`, `defense_arm`, `defense_vehicle`, `defense_expect`, `defense_artillery` ask the engine | Nobody is seen under a one-sided cease-fire |
| What a craft gives (seen) | one function in `core` | `handcraft`, `plan`, `reach`, `goals_graph`, `jobs_making`, `kind_ghosts` | Recipes with a chance (Lignumis, Obsidiax) counted wrong |
| Roaming enemy types | `enemies.ROAMING_TYPES` | `engineer_reflex`, `clear_walk`, `clear_estimate`, `defense_vehicle` | `clear_estimate` leaves out `segmented-unit` |
| Who aims in a combat job | the job | `engineer_reflex.defend` every 15 ticks | The choice of `clear` written over |
| Which chest may be taken from | `jobs_chests.allowed_chests` | `supply_given`, `supply.nearest` | A kit chest, a sibling's build chest: two answers |
| Whether a site is free | `util.can_place_cold`, `util.can_build` | `stash`, `jobs_making`, `defense_artillery` | No room said where trees would be cleared |
| A machine's recipe, set | `core/smelter.lua` | `kind_insert` | Set on somebody else's machine |
| A machine's recipe, read (seen) | `core/group.lua` `recipe_of` | `goals_supply`, `bus_budget` | Same today; must stay so |
| What a drill digs (seen) | one function beside `group.product` | `group_read`, `index`, `goals_supply` | The first two count one product, no chance |
| What a machine's status means (seen) | one module | `index`, `group_judge`, `bus_budget` | A mined-out drill is "idle" to one and "mined out" to another |
| A spidertron's own aim, kept and put back (seen) | `defense_vehicle` | `clear_fleet` | Two engineers, or defense and `clear` at once: the owner's setting could be put back wrong |
| Science pack order (seen) | one list | `goals_graph`, `plan`, `cells_labs` | `plan` skips military (it is the road to the rocket: said so, not another list) |
| Which recipe for an item (seen) | `goals_rank` | `plan.recipe_for` | The `plan` tool names a recipe the goal doesn't use |
| Recipe by the item's own name | `handcraft.recipe_for`, `reach` | about 25 places | An item made by another recipe "can't be made" |
| A goal's status (seen) | `goals_lifecycle` | `outside`, `outpost_search`, `goals_create`, `goals_farms`, `cells_upkeep`, `farm_loop` | Taken up again or cancelled to be planned anew, each its own way: a pause, a notice or a claim forgotten |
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

## Looked alike and stay apart

- Walking and driving routes; the reach of an enemy, a safe distance and a danger radius.
- Free ground to stand on and to build on (`find_non_colliding_position`).
- Product to recipe for hand smelting, input to recipe for a furnace that stands.
- The timers of goals (wait, retry, plan again, forget) and keep-busy's set-aside clocks.
- `outpost_search`'s inserter rate: the owner's number times its own share.
