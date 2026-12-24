# One owner per rule

The owner's rule (2026-12-23): every engine (search, planning, routes, combat, building, crafting, transfers, and what they stand on) lives in one place, so that a change or an optimization is made once. This is what five read-only audits of 0.2.80 (`306cd792`) and 0.2.81 (`6dbfe097`) found written more than once. "Seen" means read again in the code by the planner; nothing here was reproduced in a game yet, so each step starts with a failing case where a player could notice.

## The exhaustive search (2026-12-23)

Nine parts, every function of the mod and of the app's three crates read once (4,000 or so), by the brief the owner gave: anything worked out in two places. The nine reports, each with its groups, sites, differing numbers and what stays apart, and the verdict of every function, are kept outside the repository (`.local/search-2026-12-23/`); this is what is done with them. All of it is read, not run: **a line that a player could notice starts with a case that fails on the old code**, and if it can't be made to fail, the line is a cleanup and says so.

Letters in brackets are the report's groups: `pl` placing, `re` recipes, `st` stock, `pn` planning, `wo` world, `mo` moving, `pe` people, `ap` app, `co` combat.

### Wave 1: the places that give different answers

One lane a row; no two rows own the same file.

| Lane | One owner for | What goes wrong today |
|---|---|---|
| Ground and power (`next-place`) | does this pole supply that (pl A2); what makes a network powered, and is any spare (pl A3-4, wo A2-3, pn P13); whose ground is this (pl A1, wo A1); where a pump goes (pl A7) | a drill or inserter counts as powered by a pole that doesn't reach it; solar or fusion alone is "no power"; plans over each other's ground |
| Rates and recipes (`next-rates`) | done but for the other lanes' sites: what a craft gives, productivity and fuel in blocks, the bus, jobs, tools and combat (below) | blocks drop modules and research from what a standing machine makes |
| Doing (`next-doing`) | from an item down to its ore, stock counted (pn P14-15); a machine that stopped (pn clocks a); waiting for the look at the base (pn P21); is it free for work (pn P20); a goal's output chests (pl A17, pn P11); which chests may be named (st A4, A7, A9); pausing and asking again (pn P9-10) | `craft` fails with the ore in a chest where `give` doesn't; one furnace is given up after 20 s, 30 s or 5 min |
| Words (`next-words`) | what an event carries (pe A1); what an argument may be, unknown ones dropped (pe A2); which ping "there" is and what it names (pe A3, mo A4); a goal's news (pe A4); a position in words (mo A19) | "hit you at undefined, you are unarmed"; a call may set flags of the mod's own; one ping means a chest to one tool and not to the next |
| Fighting (`fight-next`, `kit-next`) | rounds at hand (st A1); turrets for a fight (st A5); how much is loaded (st A6); leaving a vehicle (mo A1); time in a worm's reach (mo A2); faster than us (mo A3); the combat part's own | a fight taken with half the ammo; `arm` fetches 3 turrets and `clear` asks for 6 |
| App (`next-app`) | the files over 800 lines, then: one model server, one refusal of `take all`, one list of models, one parser of sign-ins | two engineers on one local model at once; a coding CLI may empty a chest |

#### Rates and recipes: where each rule lives

- What a craft gives: `core/proto.average` (expected, with a productivity bonus), `core/handcraft` (`sure`, `crafts_for`).
- A drill's and a well's rate, productivity of recipe and machine, a standing machine's, burner fuel, rounding machines up: `core/rates`. A standing machine's `productivity_bonus` leaves the recipe's research out (measured): use `rates.standing_bonus`. Goals that stand keep their machine counts.
- Which technology opens a recipe and the first on the way: `knowledge/tech`.
- The smelt that gives most: `sources.best_smelt`; an item's recipe: `plan.recipe_for`, `handcraft.enabled_for`; surface conditions: `core/proto.surface_ok`.
- Science packs a research takes: `core/labs.packs` and `drain`.

Still to call them: blocks (`block_facts`, `group_read`: `rates.yield` with `rates.standing_bonus`; `block_build.look`, `bus_budget`: the same bonus); jobs (`jobs_making`, `kind_ghosts`: `handcraft.crafts_for`; `jobs_machines`: `core/proto.average`); tools (`tools_recipes`, `tools_advice`: `proto.average`, `knowledge/tech`); combat (`defense_ammo`, `defense_arm`: `knowledge/tech`, `handcraft`).

### Wave 2: when wave 1 is joined

- **Mechanical, one lane alone, since it touches every file:** the nearest of a list, sorting by distance, middle, snapping, boxes, chunk, tile key, "home" (mo A5-A14, A18, A20), box of a planned part (pl A8), what stands at a spot (wo A13), type lists of chests and vehicles (pe A7), rounding up (re A14), at most 20 steps (pn P24). No change of behaviour, `core/geometry.lua` split if it passes the limit.
- What feeds a machine or a chest, one finder of arms, loaders and drills, each caller keeping its verdict (wo A4-A6); why a machine stands (wo A8).
- A part someone mined (pl A16): one binding of a goal's parts, and one behaviour (the owner's answer is awaited).
- Keeping a chest or burner fuelled (pl A15, pn P26); feeding labs (pn P18).
- Section C below: the shared search core, one kit, one belt walker, one budget a tick.

### After: the fixed opening of Nauvis

Its rules were compared one by one with the general ones (planning report). Without an equivalent: the first steam plant, power that grows with the base, coal by belt to the boilers, the radar. Those four are written for any planet first (power as a goal: what is spare, what is coming, which source this place allows), then the opening goes and with it about a dozen of the groups above (pn P15, P19, P22-23, P25, st A13-14, pl A5-6, A9).

### Kept clean

- `check` refuses a source file over about 800 lines (those still over stand in a list that only shrinks) and, where a text search can tell, a copy of an owner's rule.
- Before every test build: the search again over what changed since the last one, from the function lists of this one.

## B. Blocks on the bus, on `busn-ask`

- The ground of a block: the claims' owner (`next-place`), not "anyone else's plans" (seen; a block could stand on the engineer's own planned ground).
- Poles of a block: `knowledge/poles.lua`, and `block_poles` only as its cover (seen).
- The block's kit: chosen like every goal's, not `small-electric-pole` and `wooden-chest` by name (seen).
- `bus_budget`: status and recipe from their owners. `group_read` keeps a machine's own productivity (re A10).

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
