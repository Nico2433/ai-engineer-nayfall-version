# Roadmap

The owner's aim: a small local model that plays like another player, on any planet and mod pack, alone or in a group. Perfect autopilot's automation first, then reuse it in the agent's tools (owner, 2026-12-20).

Open work after 0.3.0. Items are open unless marked otherwise. Reports from earlier builds and timings from individual saves are leads to reproduce, not results of the final tests. See [decisions](decisions.md), [coverage](coverage.md), the [changelog](../mod/changelog.txt) and the [release review](release.md#before-the-final-tests-of-every-release).

## Next

1. **Retire Nauvis's fixed opening** (owner, 2026-12-22). Compare both routes from nothing on the same seeds: time to the first lab, red and green science, time by hand and idle, deaths with enemies on, worst tick. The general route reached 26 technologies against 30 at minute 204 in the original comparison. Trace minutes 145–215 (two technologies), including how long one build holds materials from the rest. Keep the opening until the general route does at least as well. Move what helps as general rules, not another list of steps.
2. **Its own rocket, from nothing.** Plan the silo, power or fuel, fluid inputs, parts and loading from the prototypes, including Igrys and Lignumis. With no rocket ready, `travel` should say what one costs, not start building without being asked.
3. **Modular designs that scale.** Study the owner's layouts, compare rates and reuse shapes by inputs, outputs and machines per module, not by item name. Include a branch fed from a chest where no bus stands.
4. **Outposts over a whole field.** Lay out several drill rows on merged belts or pumpjacks on a shared pipe network, as ghosts or by hand. Let `mine_patch` feed a named machine or belt.
5. **Quality in the plans.** Let a goal specify quality. Plan rates, pole reach and placement with what is available. Trace the owner's placement report and check an uncommon building through taking, placing, storing and taking back, including steps, ghosts, kit and fuel.
6. **Improve what stands.** Go from diagnosing a bottleneck to fixing it in place: change tier, quality, modules or machine size without tearing down the line. See [the design](plans/improve.md).

## Release follow-up

- **Mining near an islet.** With teleporting off, a failed last retry can leave reachable trees within 12 tiles of an unreachable one (`job/kind_mine.lua`; compare `tasks/mine-past`).
- **Placement.** `knowledge/parts.lua` → `served` accepts the planned name without checking direction; `auto/autopilot_place.lua` can skip a turned part.
- **Bus retry.** Reproduce a blocked block first requested without a point, then at the bus it found. `production/block_goal.lua` compares the new point with the original request and can cancel the old block.
- **Inserter queue.** The first 20 machines without recipes can hold up all later checks until they time out (`knowledge/parts.lua`, `free_arms`).
- **Bus warnings.** Clear `w.told` after recovery so the same shortage can be reported again (`production/block_watch.lua`).
- **Vehicle fuel.** Choose by how much of the trip the available stock covers, not just fuel kind. Check a dry car with fuel only in chests: `combat/vehicle.lua` skips the initial fetch on `enter` or a remote call.
- **Ghost quality.** A build chest feeding a machine that uses the part can withhold another quality of it from a ghost (`production/chest_spare.lua`, `job/kind_ghosts.lua`).
- **Upkeep.** Replace direct `storage.keep_busy` reads outside its owner and check recycler output separately from the furnace sweep (`auto/autopilot_acquire.lua`, `auto/autopilot_survey.lua`).
- **Early warnings.** `activity` starts after the latest session marker and misses warnings from earlier reads ([applog.rs](../rust/crates/engineer-core/src/applog.rs)).
- **Old bus labs.** New pole routes avoid the labs. Recover a save where one of the engineer's poles already occupies their site and science still travels by hand (`production/bus.lua`, `production/cells_sites.lua`).
- **Coal in storage.** Check a base living on chests of coal after the last patch is gone. The map's fuel choice doesn't count those chests; the carried-coal fallback checks the pack (`production/goals_capabilities.lua`).
- **Packs in the pack.** Don't count what the engineer carries as enough for a goal whose pack comes by the science belt (`stocked` in `production/cells_feed.lua`, `goal.block.science`). Decide who brings a pack to a lab in one function, asked once a pack and look: the two filling loops and `labs_starved` in `production/cells_labs.lua` can drift apart, and a lab whose packs lie on the belt out of its reach stays dry.
- **Science lanes.** Clearing a pack off the other lane counts the whole belt tile, so a few rightly placed packs go too (`off_lane` in `production/cells_upkeep.lua`). Lanes a player swapped on purpose would be cleared again and again. Repeat `audit/pack_lanes` in a mirrored bus.
- **Plates after a raid.** Take a drill/furnace pair down only when no line furnace with ore is stalled (`autopilot_ore_lines.lua`), so trickling coal can't swing it. Don't count an electric line furnace without power as making plates. Put a pair back only when the rebuild waits for plates, not for anything (`put_back` in `autopilot_decide.lua`). Add a case where the coal comes back.
- **Wood for the kit.** Carried wood can be burnt before the kit has set it aside, where another fuel is the planet's (`carried` in `auto/autopilot_upkeep.lua`).
- **Kit after a Stop.** Settle with the owner whether the engineer may still set out to restock its standing kit after a Stop (`kit_stock.tick`).
- **Fuel at hand.** Trees are assumed to give `wood`: read what a tree yields. Rank fuels by how easy they are to get, not only by energy (`start_fuel` in `knowledge/sources.lua`). Trace why a furnace stood empty 2,400 ticks with 30 wood in the pack just after coal became the fuel.
- **Stop wording.** Add a corpse-specific assertion for `observe` and `memory list`. Both call `stop_holds` in `tool/tools_observe.lua`; `audit/stop_held` checks only standing orders.
- **Robot timeout.** If `any_robots` finds no construction robots left on the surface or in the engineer's network, the wait for a chest to be rebuilt starts over when robots return (`job/jobs_ghost_rules.lua`, `robots_rebuild`).
- **Reload under attack.** Eight medium biters at four empty turrets 50 tiles away still killed the engineer about half the time in the reported trial. Compare the walk time with how long the empty turrets will last (`combat/reload_safety.lua`).

## Production

- (open) **A running goal can't grow to a higher rate.** Keep-busy wanting more labs' worth of a pack, or a player asking again at another rate, keeps the goal at its old rate: no second set, and no more machines.
- (open) A save whose ore lines had a plan with two parts on one spot drops that plan and lays out a new one; what stood of the old lines is left standing, unused.
- (open) **Goal cancellation on Nauvis.** The general route distinguishes explicit cancellations from replans. The vanilla science ladder still treats a cancelled pack as untried.
- (open, owner 2026-12-23) **Crafting while it builds.** A build by hand stands while the next part is crafted. Tried (358e6c08, reverted): place
  parts in hand meanwhile and queue every kind's crafts at the start. On a copy of the owner's base, two runs each, game minutes to
  tapped / complete: without 12.0, 12.3 / 17.0, 17.2; with 15.7, 12.3 / 20.6, 17.2; one run of each half, 14.4 / 19.5 and 12.8 / 17.7.
  Standing stayed about 7 minutes and walking to ghosts doubled. Next guess: wait for a piece about to be ready, and move only when
  the walk is shorter than what's left of the craft. Step lists (`kind_steps`, a goal's cells) stand the same way.
- (open, 2026-12-23) **One trip for a block's parts.** Tried, not kept: what the base has for every part and the taps fetched once each,
  ahead of any one kind. On a copy of the owner's base, two runs each, game minutes to tapped / complete: without 12.1, 14.7 /
  17.2, 17.8; with 11.7, 12.3 / 16.8, 17.4; inside the spread without it (12.0 to 14.7 over five runs). About 4 minutes of
  every run are standing for hand crafts and 3 standing with nothing to craft, whatever the trips.
- (open) **Bus mall.** In `bus` it sometimes waits over 25 game minutes for gears despite the gear goal measuring 1/s. It can finish in 8 minutes. Both happened in 0.2.78 too. Find who takes the gears.
- (open, owner priority 2026-12-20) **Scale and layout.** Add furnaces and labs at bottlenecks, including on Lignumis. Share a producer across the consumers its rate covers. Seen in the owner's game: autopilot built another wood-lab (22:00) instead of feeding the labs already there; "4x the wood science" planned a whole new 7x24 block instead of adding machines to the existing one. The mod already sizes a new block by rates (`lines.lua`, `cells_build.lua`: machines from crafting speed and recipe time), but each goal builds its own: grow an existing block (more machines on the same inputs) before a new one, and size shared producers by the summed demand of their consumers (one furnace for several assemblers, as a ratio calculator would). Use the force's existing labs and machines before placing new ones.
- (open) **Belts.** Split ore and fuel onto separate belts when one lane is too slow. Let `mine_patch` feed a given machine or belt instead of a new chest.
- (open) **Fluids.** Several pumpjacks per line, tanks, startup stock, Aquilo's brine and heated wells, Fulgora's cracking and piped steam for machines on Lignumis. On Fulgora a line stands without a lightning rod: strikes take its pipes at night and the engineer puts them back (about 20 s each time); cover the line first, as the sorting cell does.
- (open) Use beacons in production layouts.
- (open, found 2026-12-24) **Guard turrets sized to the raid** ([measured](plans/guard-turrets.md))**.** Keep-busy puts one pair of turrets on each threatened side, whatever comes: one breach (28 biters against one turret, 80 against 13) was nearly all that three hours cost (88 of 91 and 95 of 106 buildings). Size each side to the raids expected there, by the pollution it makes and the nests that reach.
- (open) **Keep-busy.** Go past green science on Nauvis and the first packs elsewhere. Add planet advice for Vulcanus, Fulgora, Gleba, Aquilo and Lignumis.
- (open, owner 2026-12-22, next version) **Farms in a line.** A farm goal makes one tower with a chest. When the rate needs more, build a line that grows by a module: a tower per reach (15 tiles), supply (seeds on one lane, fuel on the other) and harvest on separate belts, a splitter per tower.
  - Seeds go back at the tower itself, never filtered at the end of the harvest belt: in the owner's gold farm the ore backed up and 54 seeds stayed behind it while two towers had none.
  - Overflow chests at the end for product and by-products. Branches cross planted cells underground (reach 4 should do for one cell if the trunk stands a tile further out: try it in game), so a tower loses one cell of 24, not two.
  - Place towers by how many cells have the plant's soil. Measured plans of the owner's wood and gold farms: `.local/runs/references/farm-line-reference.md`.
- (open, owner 2026-12-22, next version) **A fuel line that feeds itself.** The ring of four drills is only for a resource that gives nothing but fuel: with a by-product (peat brings wood) it jams, so there each drill gets a chest. The owner's peat line does better: drills along a belt whose fuel lane feeds them, the by-product going to a chest at the end. Measured plan: `.local/runs/references/`.
- (open, 2026-12-22, next version) **Something to do off Nauvis.** With no goal or milestone left the engineer stands still, though it could extend what is running, stock up, or see to defenses, which only the Nauvis route does (`autopilot_decide`, `autopilot_routes.general`).
- (open) **Calls still over 16 ms** (2026-12-22, 226 mods). Building and diagnosing a fluid line (20-34), the first spot for a drill or furnace (13-21), the first `recipes` call (~40), `plant_note` once per load (57).
- (open, 2026-12-26) A rock that gives coal within 256 tiles makes coal the fuel though it is gone after one mining (`knowledge/sources.lua` `M.there`): in one run the engineer walked over 200 tiles from rock to rock with 40 wood in the pack.
- (open) Start a tree farm earlier on Lignumis-like starts. Gathering wood by hand takes about 13 game minutes.
- (open, 2026-12-25) **Gleba: the craft trigger for artificial soil competes with science.** One hour from the start (seed 4242): gathering its spoilage took 3.7 of the 11 minutes between the first lab (17.1) and the first red pack (28.5), and 7.4 more after it.
- (open, 2026-12-25) **Gleba: a long wait for a shore, cause unknown.** In the same hour the science goal said it was looking for a shore for the offshore pump from minute 7.9 to 16.0, while the engineer worked on research triggers. Power came at 16.5.
- (open, what is left of the owner's priority of 2026-12-20) **Search cost.** On a copy of the owner's save (226 mods, 2026-12-22) an idle engineer costs 0.07 ms a tick, 5 ms at worst in a game minute (was 45 to 80); the worst tick after a load went from 490 to 30-35 ms. Measure keep-busy at work in that game next.
- (open) **Smaller long ticks** left by the 2026-12-22 measurement, not yet fixed: the `clear` tool's estimate of every plan runs in one call (about 65 ms once per request); placing a belt line is one shot (about 25 ms once per line); assorted 5 to 16 ms calls (lab cells, `inserter_toward`, the threat cache once a load). On frozen planets a machine row's site search still reads the nearest liquid of each kind in one call (`power.nearest_fluids`, 60 to 230 ms on a loaded PC, once a search).
- (in progress, first into the next version, `refs/perf1/land` then `refs/perf1/n6b`) **The planner over several ticks.** A research that ends still stops the game for up to 2 s with those mods, and `goal add` or `plan` for 0.5 to 1.6. The first part (the search as steps, every fact it reads kept with its job) is done and green but changes nothing a player sees by itself; the rest has never run in a game, and its passes over several goals have to be thought through first.
- (open, next version, 2026-12-22) **A model the server doesn't have.** The app only passes on `400 model '...' not found`, once a turn, and the engineer does nothing. It should ask the server for its list (`/v1/models`), say in chat which names it offers and suggest the closest, and warn when the context set is larger than the one the server gives. Found with the owner's own settings: `qwen3.5-9b` at 65,536 against a server that offers `qwen35-9b` at 32,768.
- (open, 2026-12-22) **The mall fills slowly.** One gear machine behind one basic inserter (0.42 gears a second) feeds the whole parts belt, and belts, first in line, take most of it: measured on the bus test, 2 inserters and 5 assemblers in the chests four game minutes after it was built, 7 and 10 after nine. Size the gears by what the mall's machines ask for together, or fill what the engineer is short of first.
- (open, last resort, owner 2026-12-20) **Heavy searches done in the app.** Only if the two items above can't be made light enough inside the mod and still hurt the game: let the app compute a heavy search (sites, layouts, the research plan) and send back the answer through RCON, applied by the mod. It reopens [the mod owns the logic](decisions.md) and needs an A/B test first. Open questions: the mod must still work without it (fall back to the in-mod search), how much world data crosses RCON, the answer going stale while it's computed, and multiplayer (only the host's app answers; the mod applies it so every client stays in sync).
- (open) Hand-feed carried ore even when there's no site for a drill pair and no spare furnace.
- (open, found 2026-12-25) **Fulgora, two answers that disagree with scrap.** A `concrete` goal asks for calcite and lava though recycling scrap gives concrete, and `find sulfur` says the recipe sulfur "makes it here" while the goal finds no water for it.
- (open) **Imports.** Blocked goals report `ask_owner`. Give player-requested goals the same follow-up on delivery as keep-busy.
- (open) Use the request's point when `goal` omits `x,y`, rather than picking a nearby site such as the wrong farm tower.
- (open) Save the engineer's own lines as blueprints.
- (open) Add a `calc` tool and a planner tab in the window.
- (open) Build heat-pipe networks on cold planets.
- (open, found 2026-12-25) **Fights, small leftovers.** Fuel for a vehicle is chosen by kind, not by whether it is enough (one solid fuel is fetched and 100 coal beside it left), and a dry car isn't fuelled from the chests. Better rounds are never planned while a turret is low; in a closed fort the walk for them starts and stops every nine seconds. A loose line of biters nine tiles apart is weighed as one crowd. A gun's shell from farther back than the nearest gun isn't counted once its flare is gone. While a `clear` waits, its spidertrons shoot only what is in reach. A trip near a stomper is refused with advice to `clear` it by vehicle, which is refused too.
- (open, found 2026-12-25) **A better vehicle that can't be made.** The choice of a vehicle can wait for a tank there is nothing to make of, with a car at hand.
- (open, found 2026-12-25) **A drill over two ores** can be remembered under the one it gives less of.
- (open, found 2026-12-25) **A planet's conditions, two places left.** A machine fed by hand or by a drill gets its recipe set without asking whether the planet allows it (`recipe_for`; nothing of Space Age is caught by it), and a hand craft the planet forbids is refused as "missing items" instead of naming the planet.
- (open, found 2026-12-25) **A stuck arm at a drill, boiler or lab** isn't freed, only at the machines of a goal.
- (open, found 2026-12-25) **A goal that stops half-fed.** One with something standing that runs out of a part it can't get stays ACTIVE instead of BLOCKED; it says so in its status, but nothing wakes the owner.
- (open, found 2026-12-25) **A blocked goal wakes late.** It looks again every five minutes at most, so it can go on that long after what it lacked is there.
- (open, found 2026-12-25) **Leftovers of a pruned plan.** When a step that gives nothing is taken out of a plan, the research and the "blocked" reasons it brought stay in it: the search's merged result doesn't keep which step added what.
- (open) **A heat exchanger where a boiler was planned.** The plan places a boiler there and the place job refuses it (another kind of thing). Counting it as served isn't enough: the steam upkeep would then feed a heat exchanger coal; it has to be read as a source of its own.
- (open, found 2026-12-25) **A destroyed part that can't be had is planned again at every decision**, not once a minute: `mend` (`production/cells_upkeep.lua`) sets `parts_checked` only when nothing is waited for. No trips come of it, only the planning (106 times in 14 minutes).
- (open, found 2026-12-25) **Turns among goals.** One ahead in the list that always has a job (being built, or finished) goes first every time (`goals.runnable`). Seen only by calling the list directly, not in a game.
- (open, found 2026-12-25) **A blocked outpost, farm, fluid line or block on the bus isn't repaired while it is blocked.** Columns and the mall are (`goals.hurt`).

- (open, kit set 2026-12-25) With no fuel to dig, it walks 95 tiles for one coal in a chest of its own (`least` is 1 there, with no limit on the way).
- (open, kit set 2026-12-25) `maintenance` still empties a furnace whose plates go onto a belt (`collecting plates`); the sweep and `get_items` leave it.
- (open, kit set 2026-12-25) Plates in its own plain chest aren't used for gears: it says `needs iron-ore`, or fetches one gear 90 tiles off.
- (open, kit set 2026-12-25) With the force's production used, steel and bricks still come from the base first, with enough in its own furnace.
- (open, measured 2026-12-25) **Refuel rounds feed one or two burners** (2.1 and 1.9 a round; one only in 42 of 75 and 68 of 113), because `maintenance` fetches coal only when it holds none. Fetching first when it holds less than the round needs: 2.6 and 2.9 a round, machine-minutes without fuel 128/137/103 to 116/94/83 on seed 1177 but 74/79/83 to 86/72/97 on 90210, and belt trips 88 to 127 there, each bringing a median of 5 coal. It also needs a belt trip to bring more than what lies in reach. Six one-hour runs from two saves, on `dc0ff037`'s base.
- **Scale and layout.** Grow a running line in place when the rate rises. Give a second maker of the same intermediate its own inserter onward instead of carrying its output by hand (`cell_tasks`, `links`). Size shared producers for combined demand, extend smelting at bottlenecks, and check lab use on Lignumis. Counting another goal's spare circuits isn't the same as extending that goal.
- **Belts.** Tap an arbitrary input belt near a goal, not only a recognized [main bus](main-bus.md). Split ore and fuel when one lane is too slow.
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
- **Supply.** Replay the owner's wood and dart shortages, including 625 darts with autopilot off. Check own tower output with force production off, plates in plain chests, steel and bricks already in furnaces, and the kit and job paths against [the supply rules](plans/supply-and-crafts.md).
- **Inserters.** Prefer a suitable one already held over crafting another. Check belt stacking and power requirements across layouts. Rank higher-quality poles by their actual reach once placement can request quality.
- **Crafting while building** (tried and dropped, `358e6c08`). Placing held parts while crafting the rest doubled walks to ghosts without cutting the seven minutes standing. Compare the walk with time left for the next craft instead.
- **One trip for a block's parts** (tried and dropped, 2026-12-23). Fetching every kind ahead took 16.8–17.4 minutes to completion against 17.2–17.8 without, within run-to-run variation. Include crafting time in the next comparison.
- **Mall.** Trace waits of over 25 game minutes for gears despite 1/s measured in `bus`. Size gear production for all the mall's machines or prioritize shortages; belts took most of the first machine's output in the earlier trial.
- **Autopilot.** Check explicit cancellations and science rates on the fixed opening. Give the general route useful work after its last milestone, including defense, scouting, repairs and expansion. Check later packs on each planet.
- **Gleba** (seed 4242). Trace the shore search from minute 7.9 to 16.0 and the artificial-soil trigger competing with science for spoilage (3.7 of the 11 minutes between first lab and first red pack).
- **Other layouts.** Use beacons, build heat-pipe networks, save the engineer's lines as blueprints and allow hand feeding carried ore without a drill-pair site or a spare furnace.
- **Search cost.** On a copy of the owner's save (226 mods, 2026-12-22), idle cost was 0.07 ms/tick, peak 5 ms in a game minute. Measure active keep-busy, site searches, research changes and the worst remaining ticks separately. See [performance](performance.md).

## Combat

- **Guard turrets sized to the raid.** Size each threatened side by pollution and nearby nests, not a fixed pair. Two breaches accounted for 88 of 91 and 95 of 106 buildings lost in separate three-hour runs ([measurements](plans/guard-turrets.md)).
- **Cease-fire.** Check shelter when our guns won't fire, `fortify` and its advice, and a cease-fire set during a clear. Check hostile tanks and spidertrons with drivers or remotes as well as fixed guns.
- **Other forces' guns.** Check arrival on uncharted ground and routes past 13 guns over 72 tiles. The short row in `defense/gpast` and `defense/gring` doesn't prove either.
- **Lightning.** Hold long automatic supply and upkeep walks at night without a rod or cover. Keep player requests and a goal's own work separate from those trips.
- **Turret ammo.** Check upgrade trips in a closed fort, a turret already low on ammo and partly used magazines in the kit, arm bill and fight estimate. Feed turrets by belt or inserter.
- **Choosing a fight.** Recheck 14 biters nine tiles apart, a nearby clear with only three coal, and conflicting advice to clear a stomper. Don't wait for a tank that can't be made when a car would do.
- **Vehicle setup.** Get a tank or spidertron from a chest, place it, fit the grid, load and fuel it for `clear`. Test water-only vehicles and forward-only guns.
- **Tank routes.** Avoid close passes by nests and friendly buildings. Penalizing headings near nests lost the fight; looking a turning circle ahead doubled fight time (both tried and dropped).
- **Remote fire** (blocked on the game API). Empty cars and tanks can't shoot by remote (`defense/remote-engine`). Check what a waiting group of spidertrons can reach.
- **Artillery.** Allow for shooting speed research, overlapping blasts, shells from guns farther than the nearest one and shells in flight. Compare one, two and four guns on the 40-nest scene (`CASE=artyhold VA=gun`); running artillery trains remains separate.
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

## App

- **Signed update** (blocked until publication). Try 0.2.79 → 0.3.0 and restart with the new file; see [release](release.md).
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

## Tests

- **Local model alone.** Repeat first-pack milestones on Obsidiax (one of two runs) and Fulgora (not reached), then reach the second pack and a rocket. Trace the owner's Lignumis burner-drill failure on the original mod set: the `opening` fixture didn't reproduce it.
- **Obsidiax.** Recheck `planets/replan` (two of four runs blocked on coal or copper on 2026-12-21) and the test engineer's starting inventory.
- Check host-load sensitivity in `fluid-lines` and `defense` (`CASE=vehammo VA=wide-tank` and `CASE=fights`), and cover far-stock advice outside blocked goals.
