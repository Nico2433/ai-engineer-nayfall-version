# Roadmap

The owner's aim: a small local model that plays like another player, on any planet and mod pack, alone or in a group. Perfect autopilot's automation first, then reuse it in the agent's tools (owner, 2026-12-20).

Open work after 0.2.80. **0.3.0 is item 0 and nothing else** (owner, 2026-12-27); the rest waits for the versions after it. Items are open unless marked otherwise. Reports from earlier builds and timings from individual saves are leads to reproduce, not results of the final tests. See [decisions](decisions.md), [coverage](coverage.md), the [changelog](../mod/changelog.txt) and the [release review](release.md#before-the-final-tests-of-every-release).

## Next

- **One engine for "is it safe to go there"** (after 0.3.0). Two decide it now. `knowledge/danger` `assess`: a spot near a nest or worm by reach plus a margin, roaming units, recent deaths; "risky" near a quiet nest; used for the mod's own walks, ghosts and drives. `knowledge/calm` `walk`: what a walk on foot would cost against health and arms; "risky" for any enemy met; refuses only sure death, never a walk away; used for orders and every trip to a corpse. Also `defense_arm` and `kit_fetch` still keep their own 60 tiles. Two gaps to close with it, seen in one long run (`w606`, two deaths at minute 33):
  - Its own takes walk on with biters arriving. `job/kind_take.lua` asks `check_safe` only for an order from outside (`args.external`); a take of the mod's own walks with the guns-only checks (`refuse_guns`, `way_round`), and `calm.turns` runs only for ordered walks (`job.set_out`). So a trip that upkeep checked at its start isn't looked at again on the way, and after an evade the same errand goes on unasked.
  - The first death was no errand: the engineer stood idle 10 tiles from a raid of 33.
  - An order to walk judges the straight line, not the path it walks: round a lake a worm the line misses has it under fire. Only the trip to a corpse judges worms and turrets along its path (`calm.turns`).
  - Whether a worm or turret reaches the path walked is answered in four places, each with its own margin: `knowledge/calm_walk`, `combat/clear_walk` `path_threat`, `knowledge/danger` `way_round` and `core/enemies` `gun_over`.

0. **Procedure by procedure to the [architecture](architecture.md#moving-to-it)** (owner, 2026-12-26), before the rest. The first is getting an item ("obtain") with its engine for "where is it to be had"; then arming, building, feeding, repairing, clearing and the corpse trip. `job/supply.lua` gets the last word on where, how much, and whether to wait at a machine, make it or go; permission (`base_supply.may_take`) and the facts (`knowledge/index`) are its parts. An order's own round (`job/jobs_own_stock.lua`), the ghosts' direct search and the separate sums of stock ask it. The pack first, then near, then the whole surface.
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
- **Recipe furnaces.** With `RECIPE_FURNACES=1`, 20 of 62 jobs are red because the scenes make furnaces by script with no recipe or look them up by type. Set the recipes there, so that a real fault can't hide behind one.
- **Landfill by robots.** Where robots lay the landfill and the engineer places the building on it, the building can still be skipped (`job/kind_ghosts.lua`).
- **A herd close in front.** Enemies within about 10 to 20 tiles ahead, with the spot past them, count as already on the engineer: it warns and goes. Ask "not ahead" of units within reach too (`knowledge/calm_walk.lua`).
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
- **Wait limits.** Check hand smelting when ore sits in a stalled furnace and the sorting cell waiting for a powered recycler. Cover the frozen and unconnected answers of `core/smelter.lua`.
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
- **Its own car as a source.** What lies in the trunk of a car, spidertron or wagon it built is only said ("take it from there first"), never planned (`job/jobs_own_stock.lua` `OWN_TYPES`). When obtaining is rebuilt, let it be fetched: a vehicle moves, so where it stands is read each time, and the ammo and fuel the vehicle itself is armed from stay in it.
- **Upkeep past a raid.** With 300 enemy units on all three ways to its furnaces, deciding which visits are safe took 11 ms in one tick (`auto/autopilot_upkeep.lua` `visits_to`, 2026-12-27). Ask one group a pass, or keep the answer some seconds.
- **Bitten on the way back for a siege's turrets.** A siege that runs short of rounds walks back for its turrets in its own `recover` stage; a hit there is still answered as "fighting" (`jobs_break.may_break`), so it doesn't react until it is back. In the 1944 replay it never fell under 222 health. Read in the code, no case.
- **A goal's plan in one tick.** With the owner's mods in a new world (2026-12-27, medians of three) a plan for `electronic-circuit` took 247 ms in one tick, and the worst tick of the warming 33.5 ms (`imports.from_map`, once a load). Slice the plan and answer that it is being planned (the answer's wording is the owner's to settle).
- **Cold hand sources.** On a copy of the owner's save with their mods (2026-12-27), tick +293 after a load took 120 to 200 ms: the first autopilot decision made about 130 wide searches at once (`outside.brought_fuel` → `reach.fuel_for` → `sources.present`, 92 of 119 ms in a profiled run). The save was written before 0.2.80, which had dropped those answers by age. A copy saved again by 0.2.80 keeps them, and +293 is no longer among its 8 worst ticks (all of those 27 ms or more). So it is paid once, on the first load of an older save; by the code, a new surface or home still asks everything in one tick (not measured). Spreading it takes a search budget on the autopilot's decision (`sources.cold_budget`, `M.YIELD`) that goes on next tick. The list in `knowledge/warm` can't carry it: each peer runs it at its own pace, so it mustn't write `storage`.

## Combat

- **Neighbouring guarded places** each ask for the same nests' raid: in eight three-hour runs at minute 180, 48 turrets a world against 17 before, up to 52 at one base, and 4 × 6 turrets for one raid of 62. Try one raid shared by the places within a turret's reach of each other, judged by paired raids, not by the long runs ([measurements](plans/guard-turrets.md)).
- **Guards, smaller gaps.** Say there is no turret when nothing leads to one; one radius for "this engineer's"; don't wait for a nearer engineer that can make none; keep a place's middle from moving off its turrets; put lasers and flame turrets back too; take in ordered rings on other planets; say "waits for plates" once; walk the places less (`places.due`, `list`); check that a siege's own turrets lost near home aren't put back beside the nest.
- **Fortify makes what it lacks.** Of the base's stock `fortify` takes turrets, rounds and walls that lie ready; walls it would have to make of the base's bricks are left out and named as missing (owner's save, 2026-12-28: 6,000 bricks in chests, no walls). Have it gather and craft them first, as a clear does (`plan_gather`).
- **Cease-fire.** Check shelter when our guns won't fire, `fortify` and its advice, and a cease-fire set during a clear. Check hostile tanks and spidertrons with drivers or remotes as well as fixed guns.
- **Other forces' guns.** Check arrival on uncharted ground and routes past 13 guns over 72 tiles. The short row in `defense/gpast` and `defense/gring` doesn't prove either.
- **Lightning.** Hold long automatic supply and upkeep walks at night without a rod or cover. Keep player requests and a goal's own work separate from those trips.
- **Turret ammo.** Check upgrade trips in a closed fort, a turret already low on ammo and partly used magazines in the kit, arm bill and fight estimate. Feed turrets by belt or inserter.
- **Choosing a fight.** Recheck 14 biters nine tiles apart, a nearby clear with only three coal, and conflicting advice to clear a stomper. Don't wait for a tank that can't be made when a car would do.
- **Vehicle setup.** Get a tank or spidertron from a chest, place it, fit the grid, load and fuel it for `clear`. Test water-only vehicles and forward-only guns.
- **Tank routes.** Avoid close passes by nests and friendly buildings. Penalizing headings near nests lost the fight; looking a turning circle ahead doubled fight time (both tried and dropped).
- **Remote fire** (blocked on the game API). Empty cars and tanks can't shoot by remote (`defense/remote-engine`). Check what a waiting group of spidertrons can reach.
- **Artillery.** Allow for shooting speed research, overlapping blasts, shells from guns farther than the nearest one and shells in flight. Compare one, two and four guns on the 40-nest scene (`CASE=artyhold VA=gun`); running artillery trains remains separate.
- **Corpse trip, bitten a few steps short.** On `nest-1954` a first bite 14 to 17 tiles short turns it back with no corpse (4 of 6 plays). Holding the reaction off while `knowledge/calm` doesn't call going on sure death brings the corpse in (6 of 6, three times over), but getting out afterwards isn't solved and it dies about once in six: retreating, it is boxed in beside the corpse (2 of 6); putting turrets down, still 1 of 6 and once down to 18 health. Also `calm.walk` hardly counts biters already at its back (25 big ones: not sure death). Parked on branch `corpse-nearly`, with `defense/calmnear`. Needs the way out planned as part of the trip, then those six plays with no death.
- **After shelling.** Check `outmatched` before leaving cover to hunt survivors (one death to 17 small biters in about 50 runs). Extra guard ammo gave no gain over 36 comparisons; more turrets helped.
- **Fortifications.** Continue turret creep with spares after losing all deployed turrets. Spread large plans across ticks (radius 40, three layers, clutter: about 31 ms). Check clears beyond Nauvis, Lignumis and Gleba.
- **Better equipment** (design only). An explicit `defense arm` upgrade should plan the best attainable kit, fetch before crafting, respect reservations, keep fitted gear and report cost, time and shortages. Don't substitute an equipment recommendation for installation. Measure the value of a second personal roboport and its charging demand.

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

## Tests

- **Local model alone.** Repeat first-pack milestones on Obsidiax (one of two runs) and Fulgora (not reached), then reach the second pack and a rocket. Trace the owner's Lignumis burner-drill failure on the original mod set: the `opening` fixture didn't reproduce it.
- **Obsidiax.** Recheck `planets/replan` (two of four runs blocked on coal or copper on 2026-12-21) and the test engineer's starting inventory.
- Check host-load sensitivity in `fluid-lines` and `defense` (`CASE=vehammo VA=wide-tank` and `CASE=fights`), and cover far-stock advice outside blocked goals.
