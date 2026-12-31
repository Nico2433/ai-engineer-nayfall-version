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
| Words (`next-words`) | what is left for files outside it: the older ping said by the tools that take (`marks.pointed`, `marks.older_text`: take, pick up, which vehicle) and the two margins (`marks.names(rec, thing, marks.VEHICLE_MARGIN or POINT_MARGIN)`); positions written by hand in `auto/`, `job/`, `production/`, `combat/`, `events/` (`geometry.short_text`) | with only an earlier ping, `take` doesn't say where it was; one place reads differently from line to line |
| What a threat is (`next-threat`) | what an enemy's attack hits for (co A1); how far a gun reaches with its ammo (co A4); rounds to kill (co A7); a turret's ammo (co A8); a turret that can defend (co A6); the better gun (co A9); radii and windows with names (co A12-15) | a medium spitter weighs less than a small biter; a tank stands closer than its shells need; laser turrets don't count as cover |
| Fights (`fight-next`) | rounds at hand (co A3, st A1); turrets a fight takes (co A5, st A5); do I come through on foot (co A2, A10); leaving a vehicle (mo A1); time in a worm's reach, faster than us (mo A2-3) | a fight taken with half the ammo; `arm` fetches 3 turrets and `clear` asks for 6 |
| Gear (`kit-next`) | how much is loaded (co A11, st A6); a vehicle's fuel (co A22, st A2-3); what I carry, in words (co A21) | a slot is filled to 40 and then to 100; the wrong fuel is brought |
| App (`next-app`) | the files over 800 lines, then: one model server, one refusal of `take all`, one list of models, one parser of sign-ins | two engineers on one local model at once; a coding CLI may empty a chest |

Settled in Words, each with its owner: what an event carries (`core/event_queue` `M.FIELDS`, held by the test `events.rs`); what an argument may be (`tool/tool_args`); where "there" is and what a ping names (`crew/marks`); a goal's news, said once (`production/goals_measure` `news`, `once`, `over`); a position in words (`core/geometry.short_text`); a player's name (`core/access.name_of`); the engineer a viewer addresses (`crew/engineer_body.selected`); science packs (`core/labs`); unmet prerequisites (`core/proto`); what each tool is (`core/catalog` `TRAITS`); vehicle types (`core/containers.is_vehicle`, its call sites in wave 2).

Settled in Doing:

- From an item down to its ore, stock counted (pn P14-15): the sum is `handcraft.ore_for`; what is in store and what has to be mined is `jobs_making.raw_source` (`give`, ghosts and, with `furnace_steps`, `craft`). The build order keeps its own pick of smelting recipe (hand-fed machines), with the same sum.
- A machine that stopped (pn clocks a-c): `core/smelter` - `patience` (two crafts, at least 30 s), `cause`; `job/feed` - `LIMIT` (5 min, only where ore is taken back out and for a whole line). `util.DIG_TICKS` and `util.RETRY_TICKS` are the one number each; `autopilot_steam` still writes its own five minutes (its lane's).
- Waiting for the look at the base (pn P21): `jobs_own_stock.base_ready(rec, since)`. A cleanup: the sites differed by a tick.
- Free for work (pn P20): one engine since 0.2.80, `jobs.may_break` (`job/jobs_break.lua`), asked by the claimant's name; `check` refuses a test of its own (row `free`).
- Which chests may be named (st A4, A7, A9): `jobs_chests.may_name` for a search that only names one (`supply.stocked`, the line's chest hint); `allowed_chests` without an item when the quality matters; takes in order are `containers.take_from`. `combat/arm_better.stored` still has its own filter (combat lane); `from_drills`, `get_coal` and the autopilot's fetch differ on purpose.
- A goal's output chests (pl A17, pn P11): `goals.output_spots`; `supply_for` and the gathering filter their own way (`item_sources` takes only product and harvest chests, on purpose).
- Pausing and asking again (pn P9-10): `goals.pause`, `take_up`, `cancel`. The places that reuse, take up or plan anew a goal asked again differ on purpose; an owner-paused outpost waits for a resume.

#### Rates and recipes: where each rule lives

- What a craft gives: `core/proto.average` (expected, with a productivity bonus), `core/handcraft` (`sure`, `ore_for`).
- A drill's and a well's rate, productivity of recipe and machine, a standing machine's, burner fuel, rounding machines up: `core/rates`. A standing machine's `productivity_bonus` leaves the recipe's research out (measured): use `rates.standing_bonus`. Goals that stand keep their machine counts.
- Which technology opens a recipe and the first on the way: `knowledge/tech`.
- The smelt that gives most: `sources.best_smelt`; an item's recipe: `plan.recipe_for`, `handcraft.enabled_for`; surface conditions: `core/proto.surface_ok`.
- Science packs a research takes: `core/labs.packs` and `drain`.
- What the engineer holds is a source until used up (pack, chests, machines): `outside.holdings`, given to reach as `ctx.held`.

Called since (`audit/owners.rs`): blocks (`block_facts.step` and `standing_step`, which `group_read` shares; `block_watch`, `bus_budget`: `core/rates`), `jobs_machines` (`rates.yield` with the standing bonus), `tools_recipes` (`proto.average`), `tools_advice` and `defense_ammo` (`knowledge/tech`). Struck: `block_build.look` works out no yield or bonus of its own; `jobs_making` and `kind_ghosts` already count crafts by `handcraft.sure` and `ore_for`; `defense_arm` already asks `handcraft.can`, `arms.makeable` and, for why not, `defense_ammo`.

### Wave 2: when wave 1 is joined

- **Done: the mechanical pass.** `core/geometry` owns boxes (`box`, `box_around`, `grow`, `inside`, `within`, `tiles`), tiles and chunks (`tile_center`, `tile_key`, `chunk`, `chunk_key`, `snap`), the `middle`, the `nearest` of a list and sorting by distance (`nearer`, `nearer_spot`, `by_d`), and how far a point is from a way (`to_segment`); `where.home` is home; `containers` the types of chests and vehicles; `rates.count` and `rates.whole` round up; `steps` the most a `steps` job takes; `util.standing` and `standing_type` what stands at a spot. Left apart, since the copies don't give the same answer:
  - *The nearest where two are as near:* `group.nearest`, `storm`, `supply`, `arms.own_near`, `pollution`, `rings` and the fluid lines settle it by unit number or by x and y; the loops that go over candidates they make up as they go have no list.
  - *Sorting with nothing for two as near* (`jobs_own_stock`, `jobs_making`, `kit_stock`, `lines`, `autopilot_coal`, `autopilot_ore_lines`, `tools_observe`): `nearer` is right there too, but it picks another one of the two: a change of its own.
  - *The box of a planned part:* `autopilot_footprint` takes the collision box as it is, `geometry.footprint` one that is the same on both sides (an offshore pump's isn't); `footprint_clash` takes a square of the longest side, `claims.place_box` the tiles, turned. The tiles are right; the square refuses a little more ground.
  - *Rounding up:* machines forgive a thousandth (`count`), packs, seeds and inserters only what floats add (`whole`), what comes by rocket a millionth (`outside`).
  - *Directions as numbers* (`x / len, y / len` with a floor of 0.1), and boxes and distances by numbers in the searches' inner loops: a table each time is what they avoid.
- **Done: written twice word for word.** `twice.txt` is empty and `check` (`twice.rs`) keeps it so. It finds six equal lines or more: what a join leaves written in two ways, it doesn't.
- A part someone mined (pl A16): one binding of a goal's parts, and one behaviour, [decided](../decisions.md): what a player took out is never put back unasked.
- Keeping a chest or burner fuelled (pl A15, pn P26); feeding labs (pn P18).
  - **Folded (2026-12-25).** `maintenance` asks `get_items`, which learned what the old ladder knew: the engineer's own drill chests and outputs are sources (not its other chests, nor what feeds something), a line's feeder serves any fuel. It still digs when nothing that burns is coming. One picker for "what in the pack burns in this": `core/proto.held_fuel`.
  - Still with their own list of chests, past the same gate: keep-busy's `item_sources` (the order of given, storage and goals' chests, and a harvest chest withheld) and arming's `kit_fetch` (the kit chest first, in `memory.take_order`). To ask `supply`, `find` would need those orders and the kit chest for gear.
  - Others that choose a fuel by hand. Refuse to start a machine although the pack holds its fuel: the burner lab by hand (`autopilot_hand`), a craft's furnaces (`jobs_making`, `goals.burner_fuel`). Prime an inserter with the world's fuel only, upkeep fills it later: `cells_build`, `cells_labs`, `outpost_run`, `kind_place`. `farm_run` only keeps the world's fuel out of the surplus.
- Section C below: the shared search core, one kit.

### After: the fixed opening of Nauvis

Its rules were compared one by one with the general ones (planning report). Without an equivalent: the first steam plant, power that grows with the base, coal by belt to the boilers, the radar. Those four are written for any planet first (power as a goal: what is spare, what is coming, which source this place allows), then the opening goes and with it about a dozen of the groups above (pn P15, P19, P22-23, P25, st A13-14, pl A5-6, A9).

### Kept clean

- `check` refuses a source file over about 800 lines (those still over stand in a list that only shrinks) and, where a text search can tell, a copy of an owner's rule.
- Before every test build: the search again over what changed since the last one, from the function lists of this one.

## What a threat is (`next-threat`, done)

- What an enemy's attack does: `threat.bite` (damage modifier before the resistances, the acid a spit leaves: both measured, `test defense` CASE=bites). Priority, armor and turret toughness read it. `unit_dps(proto, resist)` stays the tuned figure the fight estimates charge a body on the move; `unit_dps(proto, resist, true)` is what one who stands in it takes. Acid burns what walks, not buildings.
- How far a loaded weapon reaches: `arms.range_with`. Rounds to kill and their margin: `threat.rounds_to_kill`, `threat.KILL_MARGIN`. A turret's ammo context: `arms.turret_ctx`. A turret that can defend: `arms.can_fire`, `arms.defenders`. Which gun is better: `arms.gun_value`. An ammo's category and a turret's ammo slot: `threat.category`, `arms.ammo_inventory`. How far enemies are read: `threat.AT_VEHICLE`, `AT_TURRET`, `AROUND`, `ARMING`; `threat.MELEE_RANGE`.
- Two searches for a way round what reaches it, both `knowledge/calm`'s (`calm_round`): a clear's (`abreast`, asked by `calm.round`) stays, because a clear has been told to get there and tries every side; a walk's (`way_round`) may give up and say so. After 0.3.0: measure the wider search for walks too, then one.
- Stay apart: an attack under way (10 s), fortify's memory of one (`defense_expect.RECALL_TICKS`) and keep-busy's turrets where it was attacked (an hour); attackers counted round a building (40 tiles) and whether enemies are still near it (60); whether any enemy is left near a vehicle of a group (30); a shell that reads no damage counted as 6 tiles for friendly fire, and 3 as the least for grouping targets; the margin round an atomic rocket (6) and round any blast (`arms.BLAST_MARGIN`).

## Who may cut the job it is at (M7, done)

- One place answers, `jobs.may_break` (`job/jobs_break.lua`), for a hit, lightning, a reload, a sally, a queued step and a block; the table is in [decisions](../decisions.md#combat). Eight places asked by themselves and gave twelve different answers; `test tasks` CASE=cuts tries every kind of job against each of them and holds the twelve.
- Ending a job: `jobs.drop_where` finds it wherever it waits; `drop_task` and `drop_goal` are that. `goals_lifecycle` ends a stopped goal's step through it.
- `check` (`check/breaks.rs`) refuses a job asked for its kind or tag by name anywhere else (what stood is in `breaks.txt`, which only shrinks) and a tick kept by a job that `jobs.resume` doesn't know.
- Stay apart: whether an order is worth a refuelling trip (`autopilot_decide`: what it waits on, how much fuel is left).

## B. Blocks on the bus

- The block's kit: chosen like every goal's, not `small-electric-pole` and `wooden-chest` by name (`production/block_build.lua`; with C2).

## C. Pieces of their own, one at a time

1. **Finding a place.** About 19 searches share `can_build`, the claims and little else. One stepped core (candidates in order, ground, claims, score, a bounded cost per tick); blocks first, then outposts, columns, farms, the rest as each is touched. Each search keeps its own candidates and score: those are different questions.
2. **What a layout is made of.** Inserter, long inserter, chest, pole and belt for a goal from one kit that picks the best the force has. Seven files hold a default name today.
3. **The fixed opening of Nauvis** goes ([decisions](../decisions.md)); its lists, clocks and coal-only sums go with it. Two gaps first: building on while pollution nears a nest, and the slow stretch between minutes 145 and 215.
4. The rest of the roadmap's "Central systems, what is left": spare power, another player's things, mining like a player.
5. **Planning, spread over ticks** (with the roadmap's "Planning a goal late in a big pack"). Which recipe for an item: `plan` scores one step (`plan.recipe_for`), goals search and compare (`goals_rank`). `plan` now reads the standing goals' choice and says when there is none; the rest is `goals.resolve` spread over ticks, which `plan`, `goal add` and keep-busy all wait on. A search inside one tool call is out: it held the game 0.7 s on the owner's world.

## Corrections to what was said here

- Who is hostile: under our own cease-fire only the engine's nearest-enemy search misses attackers. Its count of them (`find_enemy_units`) sees them, tested.
- A goal's status: no difference a player could see was shown (a paused finished goal asked for again turned `COMPLETE` again by itself). It was a cleanup.
- A machine's status: no difference a player could see was found either. `index` lists a drill only while it has a mining target, so it never showed a mined-out one as "idle" (read from the code).
- A machine's recipe: asked of `group.recipe_of`.

## Looked alike and stay apart

- Stock here: planning (`outside.have`) leaves far chests out on purpose, a finite stock isn't a source (owner). The ask names what one holds (`supply.left` finds it, `outside.far_note` words it).
- `storage.outside` isn't dropped when mods change: it is what pods really brought (a measured rate needs two deliveries in 30 minutes), asked for only by the names of items that exist. `storage.readings` is dropped (not proven by a case: it takes a mod change).
- Walking and driving routes; the reach of an enemy, a safe distance and a danger radius.
- Free ground to stand on and to build on (`find_non_colliding_position`).
- Product to recipe for hand smelting, input to recipe for a furnace that stands.
- The timers of goals (wait, retry, plan again, forget) and keep-busy's set-aside clocks.
- `outpost_search`'s inserter rate: the owner's number times its own share.
- `engineer.defend` and a combat job's aim: since 0.2.80 the gun in hand and the trigger are written by `crew/engineer_reflex` alone, and jobs ask it (`check`: `shooting`, `gun-in-hand`). The reflex runs first in a tick and the job's ask stands; measured in a siege, that costs no shot (vanilla rocket launcher, 1200 ticks: 88 and 87 shots without biters in reach of the other gun, 87 and 87 with).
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
- **A goal's parts, and what a player takes out**: `knowledge/parts.lua` (bound when built, taken out, lost, put back; what a build leaves out, `parts.filter` in the stage; the pause is `production/goals_parts.lua`'s). Outposts, fluid lines and farms keep their own units for what they verify; a fluid line keeps `F.removed`, written through it. `check` refuses another such pause.
- **A goal's drills with no ore left**: `production/mined_out.lua` (outposts and drill-fed lines; told once; planned anew when asked again; a slow look covers paused goals, an engineer away and keep-busy's own all-dry line). The ore lines' own drills stay with `autopilot_ore_growth`, which replaces them.

