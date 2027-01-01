# Roadmap

The owner's aim: a small local model that plays like another player, on any planet and mod pack, alone or in a group. Perfect autopilot's automation first, then reuse it in the agent's tools (owner, 2026-12-20).

Open work after 0.3.0, which was the move to the [architecture](architecture.md#moving-to-it) and a clean-up, nothing else (owner, 2026-12-27). Items are open unless marked otherwise. Reports from earlier builds and timings from individual saves are leads to reproduce, not results of the final tests. See [decisions](decisions.md), [coverage](coverage.md), the [changelog](../mod/changelog.txt) and the [release review](release.md#before-the-final-tests-of-every-release).

## Next

First after 0.3.0, in this order. Most lines here and under the reviews' leftovers were read in the code, not replayed.

### Two answers made into one

Why they still stand: [decisions](decisions.md#two-answers-that-stay).

- **Is the way to a nest safe.** `knowledge/calm` lists who is on the way, `combat/match` judges them, the clear decides. The clear's alarm on the way (`combat/clear_job.lua`) asks the same, or a clear sets out and turns itself back.
- **How many turrets hold a wave.** One count, for the artillery, the clear and the guard.
- **`knowledge/calm` only measures danger.** Who decides by it (`may`, `turns`, `rest`, `outrun_back`) is another part (owner, 2026-12-31).

### What the reading of roles left

One fact, worked out in many places:

- Whether a part can be had for a plan (`production/lines`, `outpost_search`, `farm_loop`, `goals_farms`, `goals_capabilities`, `cells_geometry`): one function in `knowledge/reach`.
- Whether an item can be had here at all (`auto/autopilot_sources`, `autopilot_acquire`, `job/jobs_find`, `jobs_ghost_rules`, `production/goals_lifecycle`).
- How a thing is had: `insert`, `give`, `place` and `ghosts` each choose between fetching, digging, smelting and drills.
- Why a machine stands: several sums. `production/goals_supply` and `bus_budget` leave `low_power` out.
- Whether a box lies on a claim (`production/belt_line`, `farm_layout`, `fluid_line_geometry`, `knowledge/power`, beside `claims.free`).
- Which fuel to get, and from where (`auto/autopilot_actions`, `autopilot_upkeep`, `autopilot_sources`).
- Whether a nest holds a spot: `auto/autopilot_build` and `autopilot_rebuild` ask for a deadly one, `job/jobs_walking` doesn't.
- Which ground a rest keeps: only the layout's spot search asks, not the poles, the electric anchor or the coal mine.
- Whether mining something surely gives an item (`production/unlock`, `goals_rank`, `knowledge/sources`, `job/kind_pickup`, which knows only sure products).

A decision or a write outside its place:

- `knowledge/parts` still empties an arm's hand, tags ghosts and writes the goals' marks.
- `knowledge/milestones` chooses keep-busy's next goal.
- `knowledge/arms` takes rounds out of a gun; `knowledge/guard_places` answers by whether keep-busy is on.
- `production/outside` also shares out what comes from outside and takes goals up.
- `tool/tools_goal` picks how a blocked goal goes on by its blocker, and writes the goal's marks. The cheapest real gain here.
- `production/claims` tells, and writes `rec.defense` and `goal.ghost_ground`.
- Keep-busy's state (`rec.auto`) is read and written outside `auto/`: the ore plan and the bus want an owner of their own.
- `rec.unlock_short` is a note left on the engineer for another file.
- `auto/autopilot_survey` sets a furnace's recipe while it looks.
- `job/jobs_own_stock` holds arming's rule for when to stop waiting.
- `tool/tools_research` holds the facts its plan is made of; `tool/tools_combat` judges the way to a corpse and arms first; `tool/tools_observe` reads the kit's mark.
- `events/events_gui` decides four times who may use the window.

In the fights:

- What will come at a place is counted three ways (`combat/defense_expect`, `guards_need`, `ammo_upgrade`): a ring asked for and the guard's pair are sized for different raids.
- What a fight or a run costs is summed five times (`combat/clear_estimate`, `match`, `clear_scan`, `clear_fleet`, `knowledge/calm_walk`).
- `crew/engineer_care` picks, wears and orders armor.
- Off burning ground, a siege measures worms itself and doesn't see another player's guns.
- `combat/guards` works out itself whether a gun reaches a spot.
- Two memories of a walk left while a gun stands there, and two `gun_at` (`core/enemies`, `knowledge/calm`).
- "Was it an attack" also makes that force an enemy.
- "What would it fire at" also throws capsules and changes the gun in hand.
- How long the way round is, worked out twice (`knowledge/calm`, `knowledge/refuge`); only the refuge looks for water.
- How far a nest or worm reaches has a different margin in several files, and none says so beside the others.
- How evolved the enemy is comes from the force `enemy` in most places, from the nest's own in `clear_siege_spot`: they differ only with a mod's extra enemy force.
- Files read or write each other's marks: `autopilot_defend` and the upkeep, `ammo_upgrade` and keep-busy, `kit_on`, a sally's `done`, a clear's `placed`, and the artillery changes the kind of fortify's job.

### Gear brought up to date in one order

(Owner, 2026-12-30.) One order, an `upgrade` of `defense arm`: the best armor, guns, rounds and grid it can have from its own things and, with that setting on, the force's production. Fetched, made (the worn one used first) and put on; the grid planned as a whole; what is left out and why in one answer. Never with something hostile near; reserved items respected. Today `arm` puts on what stands ready and only tells of better gear it doesn't make. Measure the value of a second personal roboport and its charging demand.

### The stall when a goal is asked for

On `live-2318` (profiled 2026-12-31) a science pack no bus can hang took 1,102 ms for the first order after loading and 480 ms again, nearly all in `goals_search.root`: the map searches for sources (`sources.present`, 175 ms the first time), the shortfall check (`goals.supply_short`, 170), choosing recipe machines (`plan.recipe_machine`, 105, half of it the pipe nets), and over half of a later order in the search's own local functions, which the profile couldn't see. Gears took 101 ms, concrete 118. With the owner's mods in a new world an `electronic-circuit` plan took 247 ms in one tick (2026-12-27). Either spread the search over ticks and answer when it is done (the answer's wording is the owner's to settle), or first measure `goals_search`'s own functions.

### Then

- **A science pack as goals of its own for each fluid product** (after 0.3.0; the owner decides). A plan past four linked stages gets no oil laid, and the goal says so. Cut at plastic, sulfur and the like, chemical and production science fit four stages in the plain game and Space Age (planned, not built). Utility science doesn't (the lubricant line's petroleum gas has no outlet), and nothing does on `live-2318` at its own research. It needs a goal that counts on another goal's fluid-recipe output, which `share_parts` skips today.
- **Turret pairs at what stands far from any turret** (after 0.3.0, proposed; the owner decides). The guard puts one spot a threatened nest, beside the building nearest that nest, so a raid can walk to the other side of the base: on `MAP_SEED=1177` a south raid ate the west iron column, 120 tiles from any turret, about 350 things with 36 loaded turrets standing (381 lost in the play, 409 green packs against 612). Proposed: a first pair for every cluster with no turret within 40 tiles. 6 places on 1177 (4 on 90210): 12 turrets and about 960 iron and 120 copper plates, some 4% of a play's iron. In one replay, with the turrets put down at once and free at hour 2, 7 things were lost against 354 (and 52 against 488 once the same day's research mends changed how the save plays on); turrets at the raided column only moved the raid (2: 407, 4: 124, 8: 89, against 351). Measure before building it: what the pairs cost the opening (the replay starts at hour 2, and a place's first pair goes up whatever the plate share says), two engineers, and other lost plays (the build of 7c32c2bc lost 532 at the same column; pollution ignored). The save and the replay that will judge it are in `~/.cache/aie-runs/base-lost/replay/` (`replay.sh`, which says how to read it).
- **Sleepers where an assault stands** (after 0.3.0). `clear` doesn't count units idling within a turret's reach of where it stands: 35 deaths in 630 played clears.
  - Ask `knowledge/calm` one question before it sets out for each nest: walking to that spot and standing the seconds it takes to lay the turrets, does it die?
  - The answer takes the same refusal and the same insisting as any other fight. No new sum in `clear`.
  - The only shape that paid was refusing (deaths 35 to 10); it failed `defense/clear-leftover`, where 40 small biters idle at the nest after a long craft.
  - Measured (2026-12-29, `clear-3-handin.md`), won / refused / ended / died of 630: then 502/57/36/35; refusing 493/98/29/10; counted in the turret sum 501/59/38/32; a ring side 393/60/164/13; only sides with a clear straight way 403/60/152/15.
- **A walk's reach, worked out in four places** (`knowledge/calm_walk`, `path_threat` in `combat/clear_walk.lua`, `knowledge/calm_round` `way_round`, `core/enemies` `gun_over`). All keep 2 tiles past a worm's or gun's range; a change to one must be made in all.

1. **Retire Nauvis's fixed opening** (owner, 2026-12-22). Compare both routes from nothing on the same seeds: time to the first lab, red and green science, time by hand and idle, deaths with enemies on, worst tick. The general route reached 26 technologies against 30 at minute 204 in the original comparison. Trace minutes 145–215 (two technologies), including how long one build holds materials from the rest. Keep the opening until the general route does at least as well. Move what helps as general rules, not another list of steps.
2. **Its own rocket, from nothing.** Plan the silo, power or fuel, fluid inputs, parts and loading from the prototypes, including Igrys and Lignumis. With no rocket ready, `travel` should say what one costs, not start building without being asked.
3. **Modular designs that scale.** Study the owner's layouts, compare rates and reuse shapes by inputs, outputs and machines per module, not by item name. Include a branch fed from a chest where no bus stands.
4. **Outposts over a whole field.** Lay out several drill rows on merged belts or pumpjacks on a shared pipe network, as ghosts or by hand. Let `mine_patch` feed a named machine or belt.
5. **Quality in the plans.** Let a goal specify quality. Plan rates, pole reach and placement with what is available. Trace the owner's placement report and check an uncommon building through taking, placing, storing and taking back, including steps, ghosts, kit and fuel.
6. **Improve what stands.** Go from diagnosing a bottleneck to fixing it in place: change tier, quality, modules or machine size without tearing down the line. See [the design](plans/improve.md).
7. **Clear the nests the pollution reaches** (owner, 2026-12-26), with a map setting. On autopilot, go and destroy the nest whose biters come to the base instead of only guarding. The engine that sees to attacks decides (guard, hunt, clear the source, or wait and why); `clear` fights and estimates. Settle: the setting's values and default (off, ask the owner, by itself); how far; what it may spend without stopping the build; that destroying nests raises evolution by the map's own factor; nests coming back by expansion (a turret post, artillery); several engineers; and that a player's own word or a no-fighting order always counts.

## Release follow-up

- **A farm's harvest chest full of its by-product.** Obsidiax, the `iron-rock-bacteria` farm (`planets/farm-supply`'s world, run past the case's 40 minutes): the chest held 800 stone and the tower 957, no bacteria could come in, and the red-science goal waited for them.
- **Mining near an islet.** With teleporting off, a failed last retry can leave reachable trees within 12 tiles of an unreachable one (`job/kind_mine.lua`; compare `tasks/mine-past`).
- **Placement.** `knowledge/parts.lua` → `served` accepts the planned name without checking direction; `auto/autopilot_place.lua` can skip a turned part.
- **Bus retry.** Reproduce a blocked block first requested without a point, then at the bus it found. `production/block_goal.lua` compares the new point with the original request and can cancel the old block.
- **Inserter queue.** The first 20 machines without recipes can hold up all later checks until they time out (`knowledge/parts.lua`, `free_arms`).
- **Bus warnings.** Clear `w.told` after recovery so the same shortage can be reported again (`production/block_watch.lua`).
- **Vehicle fuel.** Choose by how much of the trip the available stock covers, not just fuel kind. Check a dry car with fuel only in chests: `combat/vehicle.lua` skips the initial fetch on `enter` or a remote call.
- **Other qualities.** Reading and stowing keep them apart; still normal only: arming with better ones (`combat/arm_better.lua` skips them), orders that name one, and seeds, fuel and ore of another quality (`production/goals_farms.lua`, `core/containers.lua`, `knowledge/world_profile.lua`, `production/stash.lua`).
- **Ghost quality.** A build chest feeding a machine that uses the part can withhold another quality of it from a ghost (`job/chest_spare.lua`, `job/kind_ghosts.lua`).
- **Upkeep.** Replace direct `storage.keep_busy` reads outside its owner and check recycler output separately from the furnace sweep (`auto/autopilot_acquire.lua`, `auto/autopilot_survey.lua`).
- **Early warnings.** `activity` starts after the latest session marker and misses warnings from earlier reads ([applog.rs](../rust/crates/engineer-core/src/applog.rs)).
- **Old bus labs.** New pole routes avoid the labs. Recover a save where one of the engineer's poles already occupies their site and science still travels by hand (`production/bus.lua`, `production/cells_sites.lua`).
- **Packs out of reach.** Check a dry lab when the pack is on the belt but can't reach the lab (`audit/belted_dry` covers an empty belt). Review carried stock in `production/cells_feed.lua` and share the delivery decision between the filling loops and `labs_starved` in `production/cells_labs.lua`.
- **Science lanes.** Clearing a pack off the other lane counts the whole belt tile, so a few rightly placed packs go too (`off_lane` in `production/cells_upkeep.lua`). Lanes a player swapped on purpose would be cleared again and again. Repeat `audit/pack_lanes` in a mirrored bus.
- **Plates after a raid.** Check when to remove the backup pair if coal comes back only in trickles (`lines-race/coal-cut` checks one refuel). A furnace on a grid with no generation can still count as making plates. Limit `put_back` in `auto/autopilot_decide.lua` to asking for a pair when the rebuild waits for plates.
- **Wood for the kit.** Carried wood can be burnt before the kit has set it aside, where another fuel is the planet's (`carried` in `auto/autopilot_upkeep.lua`).
- **Kit after a Stop.** Settle with the owner whether the engineer may still set out to restock its standing kit after a Stop (`kit_stock.tick`).
- **Fuel at hand.** Trees are assumed to give `wood`: read what a tree yields. One coal-giving rock near home makes coal the fuel even with no patch. Rank fuels by how easy they are to get, not only by energy (`start_fuel` in `knowledge/sources.lua`). Trace why a furnace stood empty 2,400 ticks with 30 wood in the pack just after coal became the fuel.
- **Fuel in its own machines.** A goal can say there is no fuel while the engineer's own machines hold some that hand smelting would take back (`reclaimable` in `auto/autopilot_hand.lua`): `fuel_at_hand` in `production/goals_farms.lua` counts only the pack and the starter chests. Rare, and the goal is planned again every 5 minutes. Mend it in the goals' code.
- **Stop wording.** Check the corpse hold in `observe` and `memory list` (`tool/tools_observe.lua`). `audit/stop_held` checks standing orders and `corpse/stopped-told` checks death notices, not these two views of recovery.
- **Robot timeout.** If `any_robots` finds no construction robots left on the surface or in the engineer's network, the wait for a chest to be rebuilt starts over when robots return (`job/jobs_ghost_rules.lua`, `robots_rebuild`).
- **A feeder's fuel waits for the base to be read.** With the force's production on, a belt line's feeder fuel that lies on its own belt is asked for only once the base is read, up to 10 seconds (`auto/autopilot_acquire.lua` `get_items`; the same wait for plates in its own furnaces is mended).
- **Recipe furnaces.** With `RECIPE_FURNACES=1`, 20 of 62 jobs are red because the scenes make furnaces by script with no recipe or look them up by type. Set the recipes there, so that a real fault can't hide behind one.
- **Landfill by robots.** Where robots lay the landfill and the engineer places the building on it, the building can still be skipped (`job/kind_ghosts.lua`).
- **A herd close in front.** Enemies within about 10 to 20 tiles ahead, with the spot past them, count as already on the engineer: it warns and goes. Ask "not ahead" of units within reach too (`knowledge/calm_walk.lua`).
- **Units that pass the turrets.** A siege and an assault count what worms do to the engineer, not what the nests' units do (on foot and in a vehicle they are counted). Two nests with 14 medium and big biters about, heavy armor, no shield, eight plays each: a siege with a gun of 36 tiles lost the engineer 8 times, the assault 7, a siege with a gun of 70 3; the estimate allowed all three. Since then it warns that it may die when its turrets' rounds don't hurt something there. It counts only the kind a nest sends most (`enemies.spawned`), and 3 of the 14 were big biters, which the turrets' rounds can't hurt by its own sums. Counting them alone isn't the mend: where the rounds hurt nothing, a siege lays three turrets "as a wall" (`combat/clear_estimate.lua`, `combat/turret_need.lua`).
- **Reload under attack.** Eight medium biters at four empty turrets 50 tiles away still killed the engineer about half the time in the reported trial. Compare the walk time with how long the empty turrets will last (`combat/reload_safety.lua`).

## Production

- **Scale and layout.** Grow a running line in place when the rate rises. Give a second maker of the same intermediate its own inserter onward instead of carrying its output by hand (`cell_tasks`, `links`). Size shared producers for combined demand, extend smelting at bottlenecks, and check lab use on Lignumis. Counting another goal's spare circuits isn't the same as extending that goal.
- **Belts.** Tap an arbitrary input belt near a goal, not only a recognized [main bus](main-bus.md). Split ore and fuel when one lane is too slow.
- **Bus budget: what a line really has to spare.** The figure is a ceiling today. Measured on a copy of the owner's north bus, each line drained for 40 game minutes until steady (per second):

  | Line | Said to spare | Arrives |
  |---|---|---|
  | iron plate, 4 lines | 15 each | 4.05 each |
  | copper plate, y -6 and -5 | 8.3 each | 1.65 each |
  | copper plate, y -4 | 8.3 | 4.95 |
  | copper plate, y -3 | 8.3 | 3.6 |
  | glass, 2 lines | 15 each | 3.7 each |
  | silicon | 3.1 | 2.2 |

  Cause A, the larger one: `bus_budget.lua` counts a machine standing with its output full at full speed (iron counted 60/s against 16.2, copper 33 against 11.8). Tracing drills from each line's furnaces gave the drained figures exactly. Cause B: what all sources of an item give is split evenly over its backed-up lines, although no copper furnace reaches two lines (the four iron lines do share one field of 59 drills, so there a split is right). Mending one alone isn't enough: per line without the supply limit would say 15 for copper y -4; the supply limit without per line would say 2.96 for every copper line. It needs, in `bus_feed.lua` and `bus_budget.lua`: walking the sources per line; following each full machine's input upstream (glass takes several steps: sand, crushers, stone drills); splitting a shared source between the lines it reaches; saying which line can't be traced instead of guessing high. Case: lines whose sources differ, a block sized from the budget, built, and measured within a tenth of what it said. To measure again, `~/.cache/aie-runs/bus-three/engd`: `drain_pre.lua` with `drain.lua` (the drain) and `sources.lua` (the trace back to drills), run by `north.sh` with `ASK_NOASK=1` (the drain with `ASK_SETTLE=40`).
- **Bus branches.** Reserve a side for new shared lines, choose intermediates from the recipes and consumers, and try the owner's four-belt balancer blueprints. Compare automatic blocks with hand feeding before enabling them again ([design and measurements](plans/bus-blocks.md)).
- **Placement.** Recover abandoned ore-line buildings after discarding an overlapping plan. Check relocation when a bus, drill line or fluid line loses its site. Use the asker's point consistently when a goal omits coordinates, especially at an existing farm.
- **Parts.** Check stuck inserters at drills, boilers and labs. Treat a heat exchanger on a planned boiler site as a different heat source, not a boiler to feed coal.
- **Repairs.** Avoid replanning a missing part at every decision while waiting for it (`cells_upkeep.mend`: 106 times in 14 minutes in one trial). Check blocked outposts, farms, fluid lines and bus blocks for damage. Check that a diagonal pipe that won't connect doesn't prevent repairs.
- **Goal scheduling.** Reproduce starvation behind a goal that always has work (`goals.runnable`). Tell the owner when a half-built line runs out of an unobtainable part. Check wake delays for blocked goals outside the import watch.
- **Planning.** Remove stale research and blockers when pruning a step that gives nothing. Compare local and imported recipes by cost. Check planet conditions when setting recipes for hand-fed and drill-fed machines and when explaining a refused hand craft.
- **Recipes.** Recheck Lignumis science routed through matter, Fulgoran concrete from scrap and sulfur without water. Give the player the first useful reason, leaving details in `goal status`.
- **Wait limits.** Check hand smelting when ore sits in a stalled furnace and the sorting cell waiting for a powered recycler. Cover the frozen and unconnected answers of `job/feed.lua` (`ready`).
- **Fluids.** Add a boiler as a steam source and finish the remaining [steam science checks](plans/steam-science.md) on Lignumis. Check tanks, startup stock, Aquilo brine and heated wells, Fulgora cracking and lightning protection before laying pipes.
- **Farms in a line.** Size the tower count to demand. Return seeds locally, not past a backed-up harvest belt (54 seeds stranded in the owner's farm). Separate supply and harvest, allow overflow and compare underground crossings by cells lost. Start wood farms earlier on Lignumis.
- **Fuel lines.** Where fuel comes with a by-product, try the owner's peat design: drills feeding themselves from one lane, wood to a chest at the end. Check what a drill over two ores is remembered as producing.
- **Refuelling.** Fetch enough for a round without repeated short belt pickups. Fetching first improved seed 1177 but not 90210, where belt trips rose from 88 to 127 at a median of five coal (six one-hour runs, 2026-12-25).
- **Arming's cost, late game.** One `arm` with the owner's mods: 2.6-3.2 s before each search shared one set of craftable answers, 0.45-0.8 s after with all 2234 technologies researched (24-62 ms at 159). Most of what is left asks the game how many can be crafted (410 asks of 151 recipes, about 0.65 ms each); one set of answers for the whole `arm`, dropped at every move, would leave about 0.25-0.3 s. Lower needs fewer recipes asked: a bound from the ingredients held before the game is asked (measured 2026-12-28).
- **Supply.** Replay the owner's wood and dart shortages, including 625 darts with autopilot off. Check own tower output with force production off, plates in plain chests, steel and bricks already in furnaces, and the kit and job paths against [the supply rules](plans/supply-and-crafts.md).
- **Inserters.** Prefer a suitable one already held over crafting another. Check belt stacking and power requirements across layouts. Rank higher-quality poles by their actual reach once placement can request quality.
- **Crafting while building.** Compare the walk to a ghost with the time until the next craft finishes. Placing held parts unconditionally doubled walks without cutting the seven minutes standing (`358e6c08`).
- **Trips for a block's parts.** Include crafting time when comparing pickup plans. Fetching every kind ahead took 16.8–17.4 minutes to completion against 17.2–17.8 without, within run-to-run variation (2026-12-23).
- **Mall.** Trace waits of over 25 game minutes for gears despite 1/s measured in `bus`. Size gear production for all the mall's machines or prioritize shortages; belts took most of the first machine's output in the earlier trial.
- **Autopilot.** Check explicit cancellations and science rates on the fixed opening. Give the general route useful work after its last milestone, including defense, scouting, repairs and expansion. Check later packs on each planet.
- **Gleba** (seed 4242). Trace the shore search from minute 7.9 to 16.0 and the artificial-soil trigger competing with science for spoilage (3.7 of the 11 minutes between first lab and first red pack).
- **Other layouts.** Use beacons, build heat-pipe networks, save the engineer's lines as blueprints and allow hand feeding carried ore without a drill-pair site or a spare furnace.
- **Search cost.** On a copy of the owner's save (226 mods, 2026-12-22), idle cost was 0.07 ms/tick, peak 5 ms in a game minute. Measure active keep-busy, site searches, research changes and the worst remaining ticks separately. See [performance](performance.md).
- **A small lot near by.** A chest within 100 tiles still goes by "worth the walk" (`job/base_supply_view.lua` `M.worth`): one 92 tiles off with 20 wood is refused for 16, though `docs/flows/supply.md` says every place that near counts. One rule for both when obtaining is rebuilt.
- **Too far, and nothing else gives it.** 20 plates 150 tiles off are left and named even when nothing else gives what is short. Proposed, for the owner to decide: fetch it from any distance then (its own chests, the given ones and the base's far chests alike), the way there being sure death still refused.
- **Its own car as a source.** What lies in the trunk of a car, spidertron or wagon it built is only said ("take it from there first"), never planned (`job/jobs_own_stock.lua` `OWN_TYPES`). When obtaining is rebuilt, let it be fetched: a vehicle moves, so where it stands is read each time, and the ammo and fuel the vehicle itself is armed from stay in it.
- **Upkeep past a raid.** With 300 enemy units on all three ways to its furnaces, deciding which visits are safe took 11 ms in one tick (`auto/autopilot_upkeep.lua` `visits_to`, 2026-12-27). Ask one group a pass, or keep the answer some seconds.
- **A far chest just filled.** What the force's far chests hold is read every ten seconds (`knowledge/index`, a minute old at most while a new reading is made): an order given right after filling one 200 tiles off can say the thing is missing.
- **Cold hand sources.** On a copy of the owner's save with their mods (2026-12-27), tick +293 after a load took 120 to 200 ms: the first autopilot decision made about 130 wide searches at once (`outside.brought_fuel` → `reach.fuel_for` → `sources.present`, 92 of 119 ms in a profiled run). The save was written before 0.2.80, which had dropped those answers by age. A copy saved again by 0.2.80 keeps them, and +293 is no longer among its 8 worst ticks (all of those 27 ms or more). So it is paid once, on the first load of an older save; by the code, a new surface or home still asks everything in one tick (not measured). Spreading it takes a search budget on the autopilot's decision (`sources.cold_budget`, `M.YIELD`) that goes on next tick. The list in `knowledge/warm` can't carry it: each peer runs it at its own pace, so it mustn't write `storage`.
- **Bus blocks of mixed machine sizes.** `block_shape.draw` takes one size for every machine, so a plan that would mix them (an electromagnetic plant beside assemblers) is made again with 3x3 ones at most. Drawing mixed blocks would let it use the faster maker.

### Left by the 0.3.0 reviews

- A lab round whose only source was emptied on the way ends as "2 steps failed" and is planned again (a known chance red in `autopilot`).
- A rare part 100 tiles off is put back as a normal one without saying so.
- Utility science is refused on `live-2318` with everything researched (a ring of fluid recipes, and more than four linked stages).
- A refused goal's message on the owner's mods runs to 6,300 characters; the model reads it all. Give the first reasons and how many more.
- One lab chain is kept per force, so two engineers with different labs push each other out.
- Two engineers with the same keep-fed order fill the same labs twice.
- A keep-fed order fills labs without power, a goal doesn't; the 50 packs a lab is filled to are written in two places.
- An order for 40 plates takes a stack of 100 and keeps 60.
- Ghosts are built by distance from the middle, so along a line it runs to and fro (32 furnaces in 64 tiles: 526 tiles walked).
- A farm trip is refused whole when a starter chest refuses one take; a fluid-line machine in sure death has its whole slot skipped. No case for either.
- Fishing for fuel: with no coal or wood about, Space Age burner rounds catch raw fish that take 126 minutes to spoil into fuel.
- On its first run keep-busy takes as its own every building within 128 tiles that has no last user (`auto/autopilot_survey.lua` `adopt`).
- The ring's first coal drill is picked up and put back turned; turning it in place would do.
- A lost part of a fluid line, and a block on a real bus, were never tried after the placing work.

## Combat

- **Neighbouring guarded places** each ask for the same nests' raid: in eight three-hour runs at minute 180, 48 turrets a world against 17 before, up to 52 at one base, and 4 × 6 turrets for one raid of 62. Try one raid shared by the places within a turret's reach of each other, judged by paired raids, not by the long runs ([measurements](plans/guard-turrets.md)).
- **Guards, smaller gaps.** Say there is no turret when nothing leads to one; don't wait for a nearer engineer that can make none; keep a place's middle from moving off its turrets; put lasers and flame turrets back too; take in ordered rings on other planets; walk the places less (`places.due`, `list`); check that a siege's own turrets lost near home aren't put back beside the nest.
- **A clear that fell back ends.** Fit again, it could take the next group; ask the owner first.
- **Raids of 10 to 18.** A raid that size is still walked into by the guard (new behaviour; not replayed).
- **A guard's pair on its way** isn't counted as spent, so a second place can be paid meanwhile (read in the code; no case).
- **Empty guard turrets nobody loads** hold their place: once they are abandoned (10 minutes) and there are rounds for a new pair, put one up beside them without counting the empty ones (it spends two turrets; `combat/guards.lua` `M.decide`).
- **A way refused as dangerous ends a clear** without trying its other sides (`combat/clear_siege.lua`; read, not replayed).
- **A fight's word told twice:** as it turns, and in the report after.
- **Fortify makes what it lacks.** Of the base's stock `fortify` takes turrets, rounds and walls that lie ready; walls it would have to make of the base's bricks are left out and named as missing (owner's save, 2026-12-28: 6,000 bricks in chests, no walls). Have it gather and craft them first, as a clear does (`plan_gather`).
- **Turrets nobody can load, with enemies near.** `fortify` lays them all the same when the only rounds are at a chest whose way is refused, and says so (`defense_fortify`); empty ones only get eaten. Decide whether not to lay them while enemies are within reach of the ring (proposed 2026-12-31; new behaviour, the owner decides).
- **A loading list whose way is refused is tried again at every look.** Upkeep holds a list back for its takes, not for an insert whose walk was refused: it starts, is refused within 5 ticks and starts again 7.5 s later, in silence (`defense/reloadquiet`: 17 times in 2 minutes). Have `barred` (`combat/defense_upkeep.lua`) hold it while its inserts are `still_refused`.
- **Cease-fire.** Check shelter when our guns won't fire, `fortify` and its advice, and a cease-fire set during a clear. Check hostile tanks and spidertrons with drivers or remotes as well as fixed guns.
- **Other forces' guns.** Check arrival on uncharted ground and routes past 13 guns over 72 tiles. The short row in `defense/gpast` and `defense/gring` doesn't prove either.
- **Lightning.** Hold long automatic supply and upkeep walks at night without a rod or cover. Keep player requests and a goal's own work separate from those trips. Three strikes in five seconds can kill it on its way to cover 20 tiles off: a strike takes 100 of its 250 health (`defense/stormwork`'s world on its third night).
- **Turret ammo.** Check upgrade trips in a closed fort, a turret already low on ammo and partly used magazines in the kit, arm bill and fight estimate. Feed turrets by belt or inserter.
- **Choosing a fight.** Recheck 14 biters nine tiles apart, a nearby clear with only three coal, and conflicting advice to clear a stomper. Don't wait for a tank that can't be made when a car would do.
- **Vehicle setup.** Get a tank or spidertron from a chest, place it, fit the grid, load and fuel it for `clear`. Test water-only vehicles and forward-only guns.
- **Tank routes.** Avoid close passes by nests and friendly buildings. Penalizing headings near nests lost the fight; looking a turning circle ahead doubled fight time (both tried and dropped).
- **Remote fire** (blocked on the game API). Empty cars and tanks can't shoot by remote (`defense/remote-engine`). Check what a waiting group of spidertrons can reach.
- **Artillery.** Allow for shooting speed research, overlapping blasts, shells from guns farther than the nearest one and shells in flight. Compare one, two and four guns on the 40-nest scene (`CASE=artyhold VA=gun`); running artillery trains remains separate.
- **Corpse trip, bitten a few steps short.** On `nest-1954` a first bite 14 to 17 tiles short turns it back with no corpse (4 of 6 plays). Holding the reaction off while `knowledge/calm` doesn't call going on sure death brings the corpse in (6 of 6, three times over), but getting out afterwards isn't solved and it dies about once in six: retreating, it is boxed in beside the corpse (2 of 6); putting turrets down, still 1 of 6 and once down to 18 health. Also `calm.walk` hardly counts biters already at its back (25 big ones: not sure death). Parked on branch `corpse-nearly`, with `defense/calmnear`. Needs the way out planned as part of the trip, then those six plays with no death.
- **After shelling.** Check `outmatched` before leaving cover to hunt survivors (one death to 17 small biters in about 50 runs). Extra guard ammo gave no gain over 36 comparisons; more turrets helped.
- **Fortifications.** Continue turret creep with spares after losing all deployed turrets. Spread large plans across ticks (radius 40, three layers, clutter: about 31 ms). Check clears beyond Nauvis, Lignumis and Gleba.

### Walking and danger (left by the 0.3.0 reviews)

- **In, bitten, out, in again.** On the way past firing worms to a far chest it flees, takes the job up again, three or four times, and can die. What bit it should be known when the order is taken up, and a second flight should end it, saying what is in the way.
- **The walk back for a siege's turrets crosses burning ground.** A leap asks the ground; the walk that picks the turrets up afterwards doesn't (4 health lost in a scene; `combat/clear_stages.lua`, `recover`).
- **A block whose final machine takes three parts made beside it and one from the bus.** Today three made ones, or two and what the bus brings: the owner's production science (fast belt, productivity module, blank card, uranium-238) is refused, naming what to put on the bus (2027-01-01).
- **A bus asked for with no mark is looked for within 96 tiles of home.** The owner's is 150 off, and nine pairs of belts nearer home are offered instead (2027-01-01). Look as far as the base goes, and take the one with by far the most lines.
- **Stop and go on the way to where it helps from.** The spot is worked out again every 30 ticks and shifts a little; another target is another walk, which stands still until its path is found (18 walks where 7 would do). Keeping the spot while the new one is near was tried and taken out: it walked a long way round to its end and fired less (six plays, 59% of the time down to 48%).
- **Slow to come back after helping.** 30 s after their hits were over it was 41 to 49 tiles off in 3 plays of 6: an escape counts everybody again by then. Let the care last as long as the edge.
- **A real chase while it helps.** An escape begun before a hit can take it over 100 tiles off, and it helps little that time (one play fired at their nests and worms 14% of the time).
- **A bite that barely scratches a tank.** What can bite within a second is shot first, from a vehicle's seat too: in a tank a small biter 12 tiles off comes before a behemoth at 20. Not counting a bite that does the vehicle next to nothing as one would mend it (`knowledge/threat.lua` `can_bite`, `priority`; read, not measured).
- **Idle within a worm's reach.** When a job ends and none follows, it stays where a worm reaches until the first hit, flees and goes back.
- **One finder for the way round.** `knowledge/calm_round` has a walk's search and a clear's wider one; measure the wider one for walks too.
- **Its own work keeps off ten or more units** that would hurt it, so twelve small biters are refused to a body that beats them.
- **An order walked off a worm** can stand a minute with nothing near.

### Fights and clears (left by the 0.3.0 reviews)

- A turret dropped in panic during a clear isn't marked the clear's: lost by the nest, it can call the guard there.
- After the shells, a guard turret it can't pick up is left and never said. A siege's support turret taken by a mod isn't said either.
- A siege turret left standing because the pack is full is reported as "couldn't get to them".
- A fleet clear counts nests and worms put up after the order as left, but doesn't send the spidertrons at them.
- A guest's clear opens the gear chests, as the owner's does; the owner's to decide.
- The rifle can fire at a big enemy 7 tiles off while others bite.
- A clear on foot takes its targets by what does the most harm, not worms first as a siege does.
- Helping who it follows from a vehicle's seat or with turrets, and the gun kept for the nests when it isn't helping: not done.
- `combat/clear_late` asks `is_enemy` itself where `clear_estimate.fired_at` answers the same, and `combat/clear_walk` writes the sally's `done` by hand.
- A lone spidertron's rockets are judged launcher by launcher, so a clear can refuse as too few with plenty held.
- Caught by biters while it still fetches and crafts for a siege, it falls back and the clear ends. Once on its way to the stand it lays its turrets where it stands.
- A siege's estimate of a wide group can say "from 72 tiles" where the stand was asked at 67. The figure is measured to the nest or worm nearest where the engineer set out, the stand from the nearest of all (`siege_summary`; `clear_siege_spot` `positions`; read, not replayed).

### Arming and gear (left by the 0.3.0 reviews)

- A clear with nothing to fetch fits the chosen vehicle only within 12 tiles; farther off it is driven with its grid empty.
- A clear weighs a vehicle by its plan, not the one you sit in, pinged or had it remember, unless you name it.
- "Arm yourself" beside two tanks arms neither and doesn't name them.
- It walks 250 tiles for three grenades, but neither fetches nor mentions a power armor in the same place.
- An armoury fed by an arm: it takes what lies there and leaves.
- Two engineers at one machine each count all it can make.
- Power cut while it waits at a machine: it still stands out its 60 s.
- One free stack and three launchers in one stack: it can keep the pistol.
- `fortify` and `clear` count turrets and rounds in the pack at normal quality only; loading and placing would have to carry the quality too.


## Players and memory

- **Whose request is this.** Carry the asker through messages, jobs, tasks and goals. Check overlapping turns, mixed batches, loading an older save with a pending guest message, and a silent CLI job before the owner's next turn ([plan](plans/whose-request.md)).
- **One-way rockets.** Reconcile the owner-only wording for loaded rockets with guest pings and `force` (`job/kind_travel.lua`, `job/travel_ride.lua`). Check a full hold, automatic kit crafts during boarding, making storage for overflow, and identifying the rocket rather than a chest at a ping.
- **Orders.** Say which steps were lost when a list was replaced. Check malformed item names before starting, show progress during long waits and report who asked for each craft. Allow cancellation of one craft and reordering through `queue` as in the task panel.
- **Groups.** Extend group pickup to inserting across a line and listing the machines covered by a keep-fed order. Check long-running collection to a total rather than a promise to act later.
- **Advice.** Rank buildable silos first, show held and missing materials for a requested count, and name mining yields without suggesting crops reserved for towers. Replay the stale chest, repeated research notice and incomplete two-part orders with more than one model.
- **Memory.** Offer replacement of destroyed chests. Check access to an engineer's own chest touching its kit row without closing the mall's or storage chests.
- **Commands** (owner, 2026-12-20). Exact command forms after `/ai` in game and `/` in the app; `/ai @name` for a chosen engineer, with completion or unique prefixes. Include color changes. Keep ordinary sentences starting with a command word as messages.
- **Real players** (blocked on the owner's game). Try a passenger aboard, modded platforms, following onto a ship, the next player's Lignumis launch and first arrival on Nauvis. Check personal blueprint shelves and the desktop rows alongside the in-game pickers.
- **Half-filled caches.** Some memos are set to an empty table and then filled. If the fill raises, the guard lets the game go on and the machine keeps the half. A player who joins later builds their own, so the two can differ (desync). Fill a local, then assign it. Files under `mod/scripts`: `auto/autopilot_hand`, `auto/autopilot_keep`, `combat/defense_arm`, `combat/defense_equipment`, `combat/kit_roles`, `core/labs`, `core/smelter`, `crew/engineer_care`, `job/jobs_ghost_rules`, `knowledge/arms`, `knowledge/milestones`, `knowledge/plan`, `knowledge/poles`, `knowledge/power`, `knowledge/reach`, `knowledge/site`, `knowledge/threat`, `knowledge/world_profile`, `production/salvage`, `ui/tips`. The builds done in slices (`core/labs`, `knowledge/world_profile`) need the same care for their half-done state.

## App

- **Signed update** (blocked until publication). Try 0.2.79 → 0.2.80 and restart with the new file; see [release](release.md).
- **With no app running,** an attack and a death are told by nobody.
- **The window keeps 100 lines,** which autopilot fills in hours.
- **Models.** Investigate a Responses API adapter. On a missing model, show what the server offers and suggest the closest name. Check configured context against what the server actually provides.
- **Local models.** Compare [tools by request](plans/tool-groups.md) at 32K and 65K, and a 4,096-token reply reserve against 8,192 at 32K with thinking on. Trim hand layouts in the prompt only after an eval.
- **Turn handling.** Check the one-job guard for a craft that needs a fetch, and a message waiting behind a silent [coding CLI](coding-clis.md). Check Stop against a live game and app together, including who stopped it, how and what is said without an app.
- **Diagnostics.** Show each engineer's actual model and enough of a failed tool result to trace a trip that never started. Compare installed mod contents when test zips have the same version.
- **Architecture.** Continue [minimal relay](minimal-relay.md); review remaining splits of config, setup and supervisor. A macOS build is blocked on a Mac for testing.

## Engine API still done by hand

- Check recipe yields against `get_product_amount`, hand-crafting limits against `get_hand_crafting_disabled_for_recipe`, and placement against `can_fast_replace` and `LuaSurface.ignore_surface_conditions`.
- Compare the planner's product index with recipe filters on a large pack. Review the remaining [one-owner audit](plans/one-owner.md), including recipe ranking, prototype names, repeated helpers and tests.
- Stage the autopilot survey only if real bases need it. A 3,969-building pass fell from 24.2 to 1.9 ms on a realistic mix but from 55.7 to 20 ms with mostly drills and machines. Try 100 buildings a tick, inserters first, keeping the cursor in the save and rechecking live entities.
- Offload expensive searches to the app only as a last resort, with a comparison first. Preserve the mod-only fallback, reject stale results and settle which app answers in multiplayer.

## One decider in the app

Places where the app and another part decide the same thing ([the rule](decisions.md)); read in the code, none reproduced.

- **Default model.** The settings file can name a model the app couldn't prepare: window and game show it while engineers run another. The supervisor should be the only one to commit it, and show what runs.
- **Settings file.** The window, the session and the terminal write `config.json` with no lock, so a choice or setting can go back by itself. `config/save` should lock it and apply a change to what is on disk.
- **Local server queue.** OpenCode pointed at the local server skips its queue and counts as a capable model (`inference.rs`, `endpoint_of`).
- **Retries.** Each engineer waits alone after a rate limit or a server that is down (`runner/pause.rs`). The queue of that endpoint or key should decide.
- **Permission.** The runner refuses tools on its own, on top of the mod's gate (`runner/turn.rs`). Tell the mod what only the app knows and let it decide.
- **Copied settings.** Two computers with one `config.json` both answer: the mod pairs by app id alone.

## Speed

- **A burner's level** is worked out three times a round (2 to 5 ms, `auto/autopilot_upkeep.lua`).
- **`observe`: items waiting in machines' outputs.** `waiting_output` reads every furnace and assembler within 256 tiles each call: 17 ms of about 100 on a base with 719 of them in reach. The base's index holds those outputs, but up to a minute old, so it can't give the same answer; `craft` and `tools_action` read the same way.

### Left by the 0.3.0 reviews

Dearest first. None is shown to be new in 0.3.0. Times are from `live-2318` with the owner's mods unless said.

- **Planning's ticks of 270-700 ms** with keep-busy on (searches 230 ms, a goal's own order 0.75-2 s). Profile the 700 ms one first.
- **The kit pass:** `give_back_idle` 12-16 ms (59 worst), `defense.arm` about 10 (36 worst), its hoard 11-13, stock and restock 13-22, `make_gun` 5-20. Time each on its own, then split or skip.
- **The first wide look at a big blueprint's ghosts** (`production/claims`): one tick of 97-167 ms at 12,000 ghosts, 17-33 at 2,000 (headless, loaded machine).
- **A bill** of 40 kinds costs 3.5-6.2 ms a decision, and reads each chest once for every item asked of it.
- **Making room** for a plan's part is asked at every decision (8 ms for 300 parts).
- **The base's look** with the force's production on searches the whole surface at once every 600 ticks per engineer. Measure first.
- **`power_down`** reads every building the engineer built every 300 ticks. Walk only what works by power.
- **`core/standing`** drops every surface's and force's list when one chest, drill or lab is built or lost.
- **A ghost** asks whose ground it is twice in the tick it builds.
- **Moving a pole for the power plant** with 20 or more poles picks up behind the trip.

## Code

Left by the 0.3.0 reviews; a player notices none of them today.

- `combat/defense_upkeep` reads another job's steps to learn a turret will be loaded.
- `combat/gear_decide` reads the game's `prototypes` itself.
- `job/obtain` words again what `job/jobs_supply` says.
- `check`'s prototype names rule sees only a name written straight into a call, not one in a table or a local.
- `observe` reads a player's `position`, `job/travel_ride` the `physical_` one (suspected: they differ in remote view).

## Tests

- **Local model alone.** Repeat first-pack milestones on Obsidiax (one of two runs) and Fulgora (not reached), then reach the second pack and a rocket. Trace the owner's Lignumis burner-drill failure on the original mod set: the `opening` fixture didn't reproduce it.
- **Obsidiax.** Recheck `planets/replan` (two of four runs blocked on coal or copper on 2026-12-21) and the test engineer's starting inventory.
- Check host-load sensitivity in `fluid-lines` and `defense` (`CASE=vehammo VA=wide-tank` and `CASE=fights`), and cover far-stock advice outside blocked goals.
