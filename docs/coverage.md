# What the engineer can do in 0.2.80

When a capability changes, update its row with the file and the case that checks the result; one not merged yet names its branch.

**Tested** means the named case asserts the result, not that it passed on this build or that a model will choose the right call. **Seen in game only** means confirmed on the owner's game without a matching case. **Not proven** means no assertion or play result verified here. **Partial** says where it stops; **not there** means the action isn't available.

Files are relative to [mod/scripts](../mod/scripts/codemap.md) or the crate's `src` in the [app map](../rust/codemap.md). Look up `suite/case` in the [game suites](../rust/crates/xtask/src/suites/): the part after `/` is an assertion label or function, not necessarily a selector. See the [audit names](../rust/crates/xtask/src/suites/audit/names.rs) for `ONLY`. Rust tests use the [test file](../rust/crates/engineer-core/tests/) or unit module and a searchable name prefix. Some cases need mods or an explicit selection. [Release tests](release.md) are separate from `check`.

## Opening and build order

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Finds ore, trees and rocks nearby | `observe`, `find` | `tool/tools_observe.lua` | `game/observe`, `game/find` | tested |
| Mines ore, cuts trees and breaks rocks | `mine` | `job/kind_mine.lua` | `game/mine` | tested |
| Reveals the map along its route unless switched off | Chart the map around engineers | `crew/chart.lua` | `game/chart` | tested |
| Puts a tag on the map and removes its own tags, not a player's | `marks` | `crew/marks.lua` | `game/marks-put` | tested |
| Reports getting stuck across water, or teleports and says so | Teleport when stuck | `job/jobs_walking.lua` | `game/stuck`, both settings | tested |
| Gets out when buildings close it in | Walking | `job/shut_in.lua` | `tasks/shut-out`, `tasks/shut-whole` (put back whole), `tasks/shut-walls-named`, `building/ringwide`, `building/ringplace`, `building/ringbiters` | tested |
| Names the obstacle and suggests a free spot | `place` | `job/kind_place.lua` | `tasks/big-blocker`, `tasks/areas`, `tasks/tower-spot` | tested |
| Starts Nauvis with drill/furnace pairs and a four-drill coal ring | Build order | `auto/autopilot_build.lua` | `autopilot/base`, `autopilot/coal-loop` | tested |
| Replaces the pairs with electric drills and belted smelting rows | Ore lines | `auto/autopilot_ore_lines.lua` | `autopilot/ore-lines`: plates reach chests | tested |
| Gives a replacement drill and furnace priority when a coal cut stops plate production | Rebuilding | `auto/autopilot_build_order.lua`, `auto/autopilot_acquire.lua` | `lines-race/coal-cut`: the pair gets priority over turrets; the furnace counts again once refueled | tested |
| Moves from the first red science setup to labs on a belt | Science | `auto/autopilot_science.lua` | `autopilot/science`, `autopilot/bus-science` | tested |
| Resizes an unbuilt science goal as labs are added, then plans a separate line for extra demand once the first is built | Keep-busy | `auto/autopilot_routes.lua` | `goals-rates/science-one-line`: planned rates of 42, then 168, then 168 + 84 packs/min | tested |
| Guards the side where pollution nears a nest, and holds back what pollutes while it isn't guarded | Keep pollution away from nests | `auto/pollution.lua` | `pollution/turrets`, `pollution/hold`, `pollution/lost`: turrets first, drills paused, not removed, and back once it is safe. `two-planets/drills_left`, `drills_asked`: back when the engineer leaves; never a player's | tested |
| Puts loaded turrets where biters attacked | Build order | `auto/autopilot_defend.lua` | `autopilot/turrets` | tested |
| Puts up as many turrets as the attack calls for, one engineer going, paid from a share of the iron made, and says why when it can't | Build order | `combat/guards.lua`, `knowledge/guard_places.lua` | `defense/guard`: facts in and answer out, and attacks by the game's own events; no fight is played | tested |
| Leaves the Nauvis opening for the general route past two-pack science where its ore lines don't stand, or where the opening can't be built | Keep-busy | `auto/autopilot_routes.lua` | `opening`: each case, said once | tested |
| Moves machines fed by hand onto the main bus once it can be built, on either route | Keep-busy | `production/cells_upkeep.lua` | `bus/gears-off-bus`, then on it | tested |
| Picks a local milestone elsewhere, rather than the Nauvis opening | Keep-busy | `knowledge/milestones.lua` | `planets/milestones`: first intent or wait | tested |

## Goals and production

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Plans circuits at a requested rate without duplicating the same goal | `goal add` | `production/goals_create.lua` | `game/goals`: 15/min becomes 0.25/s | tested |
| Makes cable and circuits with autopilot off; collects circuits in a chest | `goal` | `production/cells_build.lua` | `goals/built`, `goals/circuits` | tested |
| Smelts steel and bricks and makes military science | `goal` | `production/cells_build.lua` | `goals/military`: brick feed and packs in a chest | tested |
| Plans to carry bricks from a second furnace when only the first has an inserter to the assembler | Machine feeding | `production/cells_feed.lua` | `audit/spare_maker`: leaves 10 bricks alone, plans to move all 60 once there are enough | tested |
| Drops ore straight from burner drills into furnaces | Plate goal | `production/lines.lua` | `lines/drills`: every drill drops into its furnace; ten plates | tested |
| Shows measured output against the target, not just buildings placed | Goals panel | `production/goals_measure.lua` | `autopilot/green`: per second over five minutes | tested |
| Pauses a finished line's upkeep and resumes it without losing completion | `goal pause`, `resume` | `tool/tools_goal.lua` | `goals/pause` | tested |
| Stops what it was doing for a goal once the goal is paused, cancelled, blocked or taken over | Any of them | `production/goals_lifecycle.lua` | `goals/stop` (in `goals-fresh`) | tested |
| Asks for a supply line if growing smelting columns aren't covering a shortage | Supply goals | `production/supply_goals.lua` | `goals/supply-columns`: planning decision | tested |
| Mines to a chest and reports when it fills, even after completion | `mine_patch` | `production/outpost_run.lua` | `outposts/output`: also carries no fuel while the chest is full, and refuels once drained | tested |
| Pipes sulfuric acid into a tank and measures it there | Fluid goal | `production/fluid_line_outlets.lua` | `fluid-lines/acid` | tested |
| Makes belts, underground belts, inserters and assemblers | `goal` for `mall` | `production/bus.lua` | `bus/mall`: products made, not stock levels | tested |
| Feeds red and green packs to labs on separate lanes of its bus | Science belt | `production/bus.lua` | `bus/science` | tested |
| Rebuilds the science belt and moves stray packs from the wrong lane into a lab | Science belt | `production/bus.lua`, `production/cells_upkeep.lua` | `audit/pack_lanes`: straight join restored, no red packs left on green's lane | tested |
| Sends carried packs to a lab when both the lab and belt have run dry | Research | `production/cells_labs.lua` | `audit/belted_dry`: plans 50 green packs with the belt empty, none with one on the belt | tested |
| Reserves the bus's lab sites and science belt before routing poles | Site planning | `production/bus.lua`, `production/cells_sites.lua` | `audit/bus_poles`: corridor coverage, not recovery of an old layout | tested |
| Finds groups making or storing an item and ghosts on this surface. A new goal can mention existing production | `find`, `goal` | `production/index_view.lua`, `tool/tools_goal.lua` | `search/made`, `search/stored`, `search/ghosts`, `search/goal-notice` | tested |
| Identifies a shortage on a standing line without changing the machines | `goal status` at a point, no id | `production/group_judge.lua` | `improve`: the iron supply is cut and the answer names the input | tested |
| Taps an arbitrary belt you point at | `goal` | `production/block_goal.lua` | [Roadmap](roadmap.md#production): a recognized bus can feed a block; an arbitrary belt is not a bus | not there |
| Starts the site search at a point you give, including on retry | `goal add`, `resume` with `x,y` | `tool/tools_goal.lua` | `goals/site` (`goals-site`): built at the point, not by home; after `NO_PLACEMENT` what stands moves to the new one | tested |
| Prefers a simpler local recipe but keeps the item's own if imports are needed | Recipe choice | `production/goals_rank.lua` | `game/planner`: circuits with and without ore | tested |
| Lets you choose a component recipe before the machines stand | `goal add` | `tool/tools_goal.lua` | `audit/part`: also on a running goal | tested |
| Lists usable alternative recipes and says when the line needs hand feeding | Goal report | `production/goals_view.lua` | `game/planner`; `audit/fed` | tested |
| Moves a half-built column if its site is taken | Column placement | `production/cells_build.lua` | `audit/half`, `audit/moved`; buses, drill and fluid lines don't move | tested |
| Looks for room beside poles across the network | Site search | `production/cells_search.lua` | `audit/edge`: the inner poles crowded | tested |
| Leaves a column's part out when a player removes it; distinguishes an upgrade from a loss | Mining, deconstruction, `pick_up` | `knowledge/parts.lua`, `production/goals_parts.lua` | `parts-column`; `audit/part_taken`, `audit/part_vital`, `audit/part_upgraded` | tested |
| Leaves a removed outpost drill out | Mining | `knowledge/parts.lua` | `outposts/owner` | tested |
| Replaces a destroyed pipe but leaves one the owner removed out | Fluid upkeep | `production/fluid_line_verify.lua` | `planet-goals/fluid-upkeep` | tested |
| Recognizes removals and upgrades on farms, belt lines and fluid lines | Mining, upgrade | `knowledge/parts.lua` | `planet-goals/belt-taken` (a drill: rebuilt on resume), `planet-goals/farm-taken` (the tower: goes on when put back), `players/two-part` (who took it), `fluid-lines/upgraded`, `fluid-lines/concrete` | tested |
| Reports exhausted ore. Asked again, replaces a dry line or keeps the working drills and plans more if they fall short | `goal add`, `mine_patch` | `production/mined_out.lua` | `outposts/mined`, `outposts/mined-again`, `outposts/mined-verifying`, `lines/mined` | tested |
| Hangs a block from a main bus, taps its lines and measures it | `goal` | `production/block_build.lua` | `block-bus` on made buses. `block-owner`, on a copy of the owner's base, red science: 15 assembling-machine-2 built and tapped 14 game minutes after the request, 1.85/s over four game minutes of 1.88/s planned, goal complete. On that copy the suite first cleared ground (17 belts, a pole, an inserter) and put the base's 2587 steel in a chest given to the engineer. Green science there: not built. The mod refuses it for want of room (14 by 24 on the base as red left it, 14 by 42 after the suite's one clearing), and the suite's own look finds no free ground of that size beside the bus within the mod's reach either (`block_owner/room.rs`) | tested on made buses; red science measured on a copy of a real base |
| Plans a block with the machines and arms it can get, and waits by name for a part that runs out | `goal` | `production/block_build.lua`, `production/block_parts.lua` | `block-bus`: `no steel`, `an unfed chest`, `a few plates`, `steel in a chest`, `steel runs out`, `the getting says`, `steel smelted by hand` | tested |
| Makes one or two of a block's parts in wings beside it where one head can't bring what they take, and names the wing or the line that is short | `goal` | `production/block_aside.lua`, `production/block_wings.lua`, `production/block_watch.lua`, `production/block_measure.lua` | `block-green`: wings; `block-bus`: `a part made beside it` (built on four headings; the other sides to their ghosts; a thin line; an older save), `what to put on it`, `a wing stands still`, `one of two branches dry` | tested on made buses |


## Research

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Looks up a recipe by an everyday name such as “stone bricks” | `recipes` | `tool/tools_recipes.lua` | `game/recipes` | tested |
| Lists prerequisites, packs and machines for a technology | `plan` | `knowledge/plan.lua` | `game/plan`: logistics last, red packs in assemblers | tested |
| Explains a locked technology and unlocks red science by crafting a lab | `research`, `craft` | `tool/tools_research.lua`, `crew/triggers.lua` | `game/research` | tested |
| Keeps researching after green science | Keep-busy | `auto/autopilot_build_order.lua` | `autopilot/research`: more than four lab technologies | tested |
| Asks once for an import and moves on when work becomes possible | Milestones | `auto/autopilot_routes.lua` | `planets/delivery`, simulated blocker | tested |
| Recognizes missing imports and goes on by itself once they arrive | Player goals | `production/outside.lua` | `imports/pile`, `imports/more`, `imports/again`: a pile, more of it, and a line's supply coming back, with the timed re-plan put off | tested |
| With force production off, asks each owner about a landing pad. Asking on one planet doesn't silence the question on another | Pad access | `production/outside.lua`, `crew/news.lua` | `imports/off`, `imports/asked` (two engineers); `two-planets/said` (same item after landing) | tested |
| Leaves the pad's requested stock for an inserter unloading that item | Pad supply | `job/base_supply_pads.lua` | `imports/busy`: of 100 with 70 requested, 30 available with the inserter, 100 without | tested |
| Counts another goal's spare circuits before planning its own | Shared production | `production/goals_shared.lua` | `imports/shared`, `imports/spare`, `imports/feed`, `imports/wait` | tested |
| Uses the base's existing labs for a goal | Research for goals | `production/cells_labs.lua` | `base-labs/goal`, `base-labs/off` | tested |

## Supply and storage

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Uses the force's automated output only when enabled; leaves stock behind | Take from the force's production | `job/base_supply.lua` | `game/base`: withdrawals, reserves and switch-off | tested |
| Checks distant chests on the same surface before gathering by hand | Supply search | `job/supply.lua` | `far-stock/chest`, `far-stock/off`, `far-stock/refused` | tested |
| Finds an item wherever it may take it, whichever order asks: the pack first, a near place before a far one, and never from a place it may not take from | `craft`, `insert`, `give`, `place`, `build_ghosts`, keep-busy, the kit, `find`, `observe` | `job/supply.lua`, and the ten other searches the table names | `where-is-it/table`: 33 places by 21 askers (orders, readers, repair, shells, a vehicle's fuel, better rounds, keep-fed and five that only count), 462 cells right, 200 known faults, each a line of `suites/where_is_it.txt` (nobody takes from the ground, a belt or the car; repair, shells and vehicle fuel aren't looked for in its own chests or remembered places), and three lone scenes that only print what comes of them | partial |
| Which of the places that hold an item each asker may take from, how far it goes for it and what it leaves in a chest | every order that fetches | `job/supply_decide.lua` `ROWS` | `obtain/rows` (a case a row of facts, no scene), `obtain/old-more` (a take an older save left) | tested |
| Which guns the engineer carries, in which role, with which rounds and how many | arming, the kit, the report, the vehicle's trunk | `combat/gear.lua`, `combat/gear_decide.lua` | `gear/rows` (a case a row of facts, no scene) | tested |
| Directs one pickup for a pending order to a chest | `/ai supply` | `job/jobs_chests.lua` | `order/directed`: owner and guest accepted, stranger refused, guest access checked again at pickup (stand-in players) | tested |
| Takes only what the order needs when a ping is the only permission to use a chest | `insert`, `give` | `job/base_supply_hand.lua`, `job/supply.lua` | `order/directed`: 8 plates from a plain chest, 30 from a remembered storage chest with 22 kept in the pack | tested |
| Prefers a nearby chest to a furnace an inserter empties, but not at the cost of a long walk | Pickup route | `job/jobs_own_stock.lua`, `knowledge/supply_choice.lua` | `far-stock/choice`: chest first at 30.5, furnace first with the chest at 95.5 | tested |
| Fetches plates from a given chest and crafts in one job | `craft` | `job/craft_gather.lua` | `game/craft-gathers`: iron chest made | tested |
| Interrupts gears for urgent magazines, then finishes the gears | Hand crafting | `crew/crafts.lua` | `game/crafting-urgent`: both counts, nothing spilled | tested |
| Finishes a long fetch-and-craft order | `craft` | `job/kind_steps.lua` | `tasks/long-craft-made`: all 30 made | tested |
| Reports what a later step is waiting for while crafting advances | `steps` | `job/kind_steps.lua` | `tasks/wait-said`, `tasks/wait-placed` | tested |
| Fuels a furnace and waits for a counted batch of plates | `insert`, `take` | `job/kind_insert.lua`, `job/kind_take.lua` | `game/insert`, `game/take`: eight plates | tested |
| Collects a total across a line without emptying nearby unrelated machines | `take` | `job/jobs_group.lua` | `tasks/line-count`, `tasks/line-visited`, `tasks/line-others`: 200 bricks from 20 furnaces | tested |
| Skips an empty furnace and collects from the next one in a list | `steps` | `job/kind_steps.lua` | `tasks/empty-take-rest` | tested |
| Delivers a large order even when drills have to come first | `insert` | `job/jobs_making.lua` | `order/waits-for-drills`, `order/long-order`: 100 magazines | tested |
| Stores what it carries, names leftovers and leaves the base chest alone | `insert all` | `job/kind_insert.lua` | `tasks/store-left`, `tasks/store-only-carried` | tested |
| Plans storage in chests with matching stock first, then splits the rest where it fits | Storage roles | `crew/memory_stores.lua` | `memory/several`: destinations and leftovers | tested |
| Leaves an ordered deposit alone until the chest has none of that item. This protection doesn't apply when a drill, inserter or loader fills the chest | Automatic supply | `core/put_away.lua` | `far-stock`, `CASE=put` (everything put in by order; what the engineer put away by itself), `migration/recent`, `CASE=putmarks`; `keep-fed` → [engine.rs](../rust/crates/xtask/src/suites/keep_fed/engine.rs) `PUT`, `FILLED`, `FAR_PUT`, `AWAY_PUT`, `OLD_CHEST` | tested for ordinary and drill-fed chests |
| Uses room in an existing stack; chooses another spot if a player removes the storage chest | Automatic storage | `production/stash.lua` | `audit/stash_room`, `audit/stash_taken` | tested |
| Sets aside what an order took or a build went for, so routine kit and armor crafts don't spend it | Craft reservations | `crew/crafts_spoken.lua` | `audit/sent_for`: 45 plates stay plates; separate counts for orders and builds | tested |
| Goes on past a machine of a goal or a lab that refuses, and leaves it a while, naming it, without blocking the goal | Feeding | `auto/autopilot_actions.lua`, `auto/autopilot_core.lua` | `keep-fed`: a goal of three machines; a take that fails still ends the trip; a list longer than one job goes on next trip | tested |
| Puts by hand only what a machine takes: the drill's fuel rule, what a furnace makes nothing of, an inserter's fuel slot, a full chest, a small burner's ten | Feeding | `job/feed.lua`, `job/feed_decide.lua` | `feed`: a row a case; `keep-fed` | tested |
| Leaves what a walk to is sure death, whatever it came to feed, and says so | Feeding | `auto/autopilot_actions.lua` | `keep-fed`: a lab among spitters | tested |
| Avoids interrupting a storage trip to fetch fuel | Refuelling | `auto/autopilot_upkeep.lua` | `audit/refuel` | tested |
| Requires confirmation to mine someone else's ordinary chest | `pick_up` with `force` | `job/kind_pickup.lua` | `defense/c79-pickup`: refused with take and `force: true` as the ways out, the chest left standing; mined with `force: true` | tested |
| Returns input from its stalled recycler; reports a dry furnace | Machine feeding | `job/feed.lua` | `planets/busy-machines`: aged wait, gears returned | tested |

## Power

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Pipes steam power inland and powers a lab | Steam plant | `auto/autopilot_steam.lua` | `autopilot/power` | tested |
| Belts coal to boilers instead of carrying it | Boiler feed | `auto/autopilot_coal.lua` | `autopilot/coal-belt`, `autopilot/boilers` | tested |
| Expands to at least four connected engines with steam | Power growth | `auto/autopilot_steam.lua` | `autopilot/power-growth` | tested |
| Uses the base's grid for goal research | Lab placement | `production/cells_labs.lua` | `base-labs/own`: its own lab on the base's power | tested |
| Runs crafting machines powered by piped steam, on a line of the owner's or its own furnace's | Machine choice | `production/piped_column.lua` | `planets/steam-join`, `planets/steam-supply` (Lignumis); boiler and upkeep: [plan](plans/steam-science.md) | tested |
| Powers a lab on Nauvis with trees but no coal patches or coal-bearing rocks | Keep-busy | `production/goals_capabilities.lua`, `auto/autopilot_steam.lua` | `planets/no-coal-ore`: the lab is connected and has energy | tested |
| Switches from wood to coal when a patch is charted and back when it runs out | Fuel choice | `knowledge/sources.lua`, `knowledge/fuel.lua` | `planets/wood-base`: an uncharted patch doesn't count | tested |
| Uses the wood it carries when the world's fuel is gone for good, instead of waiting for it | Fuel choice | `knowledge/fuel.lua`, `production/goals_capabilities.lua` | `planets/coal-gone`: the rock that gave the only coal is mined out | tested |
| Coal carried or in its chests goes before wood is gathered, for drills too; coal put away by order stays | Fuel choice | `production/goals_capabilities.lua`, `auto/autopilot_upkeep.lua` | `keep-fed`: patches gone, coal in the pack, in a far chest, and in a chest it was ordered to fill | tested |
| Uses carried wood instead of fetching coal for a furnace, not a drill | Refuelling | `auto/autopilot_upkeep.lua` | `planets/wood-base`: checks the planned inserts and that rocket fuel isn't substituted | tested |
| Never offers a drill a fuel `insert` keeps out of it, on whatever map | Refuelling | `job/feed.lua` (`may`) | `feed`; `keep-fed` → [round.rs](../rust/crates/xtask/src/suites/keep_fed/round.rs) `BESIDE` | tested |
| Passes over a machine that refuses its fuel, fuels the rest, and leaves only that one a while | Refuelling | `auto/autopilot_upkeep.lua`, `auto/autopilot_core.lua` | `keep-fed` → round.rs `REFUSER`: three rounds, then one without it | tested |
| Keeps an empty boiler in a trip too long for all | Refuelling | `auto/autopilot_actions.lua` | `keep-fed` → round.rs `MANY`: 25 furnaces nearer than the boiler | tested |
| Warns when a machine placed on Aquilo is out of reach of heat | `place` | `knowledge/site.lua`, `job/kind_place.lua` | `cold/aquilo`, `cold/aquilo/place` | tested |
| Lays a heat network to reach cold sites | Site planning | `knowledge/site.lua` | [Roadmap](roadmap.md#production): needs existing heat | not there |

## Farms

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Reuses a standing tower, its inserter and chest on suitable soil | `goal` at a tower | `production/farm_site.lua` | `planets/tower-soil`: Lignumis, two suitable cells | tested |
| Doesn't count stock or a deposit in the chest as a harvest | Farm goal | `production/farm_run.lua` | `planets/tower-soil`: zero harvested | tested |
| Makes and returns tree seeds while exporting wood | Seed loop | `production/farm_loop.lua` | `planets/seed-loop` on Lignumis: all four counts positive | tested |
| Supplies another goal from a farm on Obsidiax | Farm supply | `production/goals_farms.lua` | `planets/farm-supply`: goal completes, carrying by hand | tested |
| Refuses a direct hand insert into the seed assembler | `insert` | `tool/tools_action.lua` | `planets/seed-loop`: wood refused | tested |
| Builds one tower per farm, not a row sized to the rate | Farm layout | `production/farm_layout.lua` | [Roadmap](roadmap.md#production): farms in a line | partial |

## Defense and combat

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Makes and wears light armor from plates | Self-care | `crew/engineer_care.lua` | `order/armor` | tested |
| Equips a better gun, ammunition and armor | `defense arm` | `combat/defense_arm.lua` | `defense/arm`: SMG, piercing rounds, heavy armor | tested |
| Fits power, shields, legs and a personal roboport | Armor grid | `combat/defense_equipment.lua` | `defense/loadout` on mech armor | tested |
| Carries repair packs and robots that mend a damaged wall | Standing kit | `combat/kit_stock.lua` | `defense/kit`: wall health recovers | tested |
| Keeps worn gear even without spare fuel or a remote | Standing kit | `combat/defense_equipment.lua` | `defense/c79-grid` | tested |
| Keeps spare grid parts that fit and reports a missing generator | `defense arm` | `combat/defense_equipment.lua` | `defense/c79-grid` | tested |
| Compares guns in every slot | `defense arm` | `combat/defense_arm.lua` | `defense/c79-guns`: the better gun in slot 2 | tested |
| Names better gear and where to find or make it | `defense arm` | `combat/arm_better.lua` | `defense/c79-guns`: also none when nothing beats it | tested |
| Builds a ring of loaded turrets with walls outside | `fortify` | `combat/defense_fortify.lua` | `defense/ring`: four loaded turrets | tested |
| Reloads by hand and reports a shortage | Turret upkeep | `combat/defense_upkeep.lua` | `defense/upkeep`, `defense/short` | tested |
| Fights back and finishes the interrupted walk | Attack response | `combat/defense_reaction.lua` | `defense/attacked`: biters gone, destination reached | tested |
| Clears a small nest on foot or refuses with the odds | `clear` | `combat/clear_estimate.lua` | `defense/clear`: with and without healing | tested |
| Advances with turrets and recovers most of them | `clear` | `combat/clear_stages.lua` | `defense/clear`: no nests left, at least ¾ recovered | tested |
| Sets loaded guards around an artillery gun | `defense artillery` | `combat/defense_artillery.lua` | `defense/artyhold`: at least three nearby | tested |
| Shells a group and restores the guns' modes | `defense artillery`, `clear` | `combat/defense_volley.lua` | `defense/volley` within `artyhold` | tested |
| Recovers its belongings after a safe death | Corpse recovery | `crew/corpse.lua` | `corpse/safe`: bricks back in inventory | tested |
| The player's Stop holds automatic corpse recovery. The model's `stop` does so only with autopilot off | Stop | `job/jobs.lua`, `crew/corpse.lua`, `tool/tools_action.lua` | `corpse/stopped`: before and during the walk, while dead, after a new message, autopilot or `recover_corpse` | tested |
| Walks around a short row of another force's guns and refuses a pickup under fire | Walking | `job/jobs_walking.lua`, `core/enemies.lua` | `defense/gpast`, `defense/gring`: six guns, returns unhurt | tested |
| Keeps the pins players put on it through a trip and a death | Pins | `crew/pins.lua` | `players/pins`: two real players, a trip to another surface and a death (pins added by script: in the game only a click does) | tested |

## Vehicles

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Fuels a car, drives and gets out when asked | `drive` | `combat/vehicle.lua` | `defense/car` | tested |
| Fits a tank with a reactor, shields and lasers | `defense arm` | `combat/defense_equipment.lua` | `defense/loadout`: tank grid full | tested |
| Sends an empty tank around a lake without riding it | `drive here` | `combat/vehicle_remote.lua` | `defense/remote`: arrival, no driver | tested |
| Fires an empty tank's guns remotely | `drive` | `combat/vehicle_remote.lua` | `defense/remote-engine`: no shot, no damage | not there |
| Moves a spidertron across water | `drive` | `combat/vehicle.lua` | `defense/spider`: within five tiles | tested |
| Fires rockets from a spidertron's trunk during a clear | `clear` | `combat/defense_vehicle.lua` | `defense/vehammo`, opt-in `spider-trunk` | tested |
| A Stop holds mending, and what is damaged isn't forgotten: a new message or Autopilot lets it go | Stop | `job/jobs.lua`, `job/jobs_break.lua` | `defense/stopmend` | tested |
| The model's `stop` with autopilot off holds standing orders, as the chat's does | `stop` | `job/jobs.lua`, `crew/stopped.lua`, `auto/autopilot_keep.lua` | `defense/stoporders` | tested |
| A Stop the model passed on is over once it starts the next thing; the player's own isn't | `stop`, then another call | `tool/tools.lua`, `crew/stopped.lua` | `defense/stopnext` | tested |
| After a Stop it doesn't walk to chests for its kit, and does after a message | Stop | `combat/kit_stock.lua` | `defense/stopkit` | tested |
| Each way to stop holds what its kind holds, whatever follows | Stop | `crew/stopped.lua` | `defense/stoptable` | tested |
| A save made while stopped loads holding what its stop holds | Update | `crew/stopped.lua` | `migration/recent`, `CASE=stopmarks` | tested |
| Uses repair packs after hitting friendly walls | Collision repairs | `combat/mend.lua` | `defense/hit` | tested |
| A bite on a silo, a tank, a logistic chest or another building of a base is an attack on it, and it is mended | Attack reports and repairs | `events/events_combat.lua`, `combat/mend.lua` | `defense/bittensilo` | tested |
| Equips one vehicle and remembers which one across a supply trip | `defense arm` | `combat/defense_arm.lua` | `defense/c79-vehicle`, `defense/armchests` | tested |
| Restores a hidden driver after using the seat | `drive` | `crew/vehicle_route.lua` | `vehicle-seat`: the pilot drives it again | tested |
| Tracks a named vehicle through an AAI swap | `memory vehicle` | `crew/memory_vehicles.lua` | `vehicle-seat`: still remembered, driven by its name | tested |
| Sends several spidertrons by name or as a group and lists those left out | `drive` | `combat/vehicle_remote.lua` | `spider-group`: two named, five given | tested |
| Clears nests with several spidertrons without boarding or sending ammo remotely | `clear` | `combat/clear_fleet.lua` | `spider-clear`: two nests, one worm, targeting restored | tested |

## Travel, platforms and rockets

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Boards with armor and guns; stows pack and ammo, keeping quality and spoilage | `travel` | `job/kind_travel.lua` | `travel-flight/body`: chest and hub inventories | tested |
| Looks around from the hub but can't walk or follow there | `observe`, `walk_to`, `follow_me` | `tool/tools.lua` | `travel/part_one`: platform reported, ground jobs refused | tested |
| Rides the ship's schedule and lands at the pad or spawn | `travel` | `job/kind_travel.lua` | `travel/part_two` pad, `travel-flight/body` Vulcanus spawn | tested |
| Adds a temporary destination for its ship and undoes it on Stop | `travel` with `fly` | `job/kind_travel.lua` | `travel-flight/body`: original schedule restored | tested |
| Restores home when it returns to a planet | `travel` | `crew/by_planet.lua`, `crew/ship.lua` | `travel/part_one`, `travel/part_two`: Nauvis | tested |
| Loads or empties a wooden rocket's hold when pointed at it | `insert`, `take` | `job/jobs_chests.lua` | `travel/lignumis`: unnamed refused, named accepted | tested |
| Rides a one-way wooden rocket to the configured planet with what fits; needs storage for overflow | `travel` | `job/travel_ride.lua`, `compat/lignumis.lua` | `travel/lignumis`: refusal, reload, scripted arrival on Nauvis | tested with the default destination |
| Builds and readies a rocket when none is available | `travel` | `job/kind_travel.lua` | [Roadmap](roadmap.md#next): needs a ready silo | not there |
| Travels alongside a human passenger | `travel` | `crew/ship.lua` | [Roadmap](roadmap.md#players-and-memory): engineers aboard only; no case with a real player has run (it needs a `players` client, and that suite starts without Space Age) | not proven |

## Planets and mod packs

| What the player gets | Tool or stage | File | Evidence | Status |
|---|---|---|---|---|
| Distinguishes local resources, fuels, spoilage and imports | Planet brief | `knowledge/world_profile.lua` | `planets/world`, including Gleba Reborn and Fulgora Extended | tested |
| Mines a Fulgoran vault to unlock recycling | Trigger research | `production/unlock.lua` | `planets/trigger-exec`: scrap and technology | tested |
| Recovers circuits by hand-fed recycling, not a continuous line | Fulgora goal | `production/salvage.lua` | `planets/recycler-build`: circuits in chest, no rate claim | tested |
| Shelters beside a lightning rod on Fulgora | Storm response | `combat/storm.lua` | `defense/storm`: nearby strikes, none on engineer | tested |
| Makes packs in warm ice foundries with materials provided | Obsidiax goal | `compat/obsidiax.lua` | `planets/burner-science`: packs made, none frozen | tested |
| Continues to steam and a lab after the missing gear prerequisite is met in Krastorio 2 | Nauvis opening | `auto/autopilot_steam.lua` | Ten gears on a copy of the owner's save; prerequisite needed help | seen in game only |
| Chooses a modded lens turret on power and rules it out off-grid | `fortify` | `knowledge/arms.lua` | `defense/combat` with mods: choice, not a live fight | tested |

## Multiplayer and access

| What the player gets | Tool or setting | File | Evidence | Status |
|---|---|---|---|---|
| Pairs without a code only for a lone admin and one waiting app | `/ai-pair` | `net/bridge_app.lua` | `roster` → `pairing/no-code` | tested |
| Pairs with the code its app shows: an engineer beside the player, their window, the app told; a second player gets their own | `/ai-pair` | `net/bridge_app.lua` | `players`: pairing and two owners, real clients | tested |
| Takes what a player types: in the window, after `/ai`, and a map ping pasted in chat | Window, `/ai`, chat | `events/events_gui.lua`, `net/bridge_chat.lua` | `players`: message box, `/ai` words, ping | tested |
| Opens and closes its window with the shortcut button or Ctrl+Shift+E, which opens nothing else | Shortcut, hotkey | `ui/gui.lua`, [mod/data.lua](../mod/data.lua) | `players`: hotkey | tested |
| Talks to nobody but its owner until the settings let them: whitelist, blacklist | Access settings | `core/access.lua` | `players`: access, a real guest | tested |
| Puts what it gives into the player's own inventory, the owner's or a guest's | `give` | `job/kind_give.lua` | `players`: give | tested |
| Ends a follow when the owner says "stop following me" or "stay here" | Chat | `net/bridge_chat.lua` | `players`: follow | tested |
| Can create up to three engineers by default; lowering the cap deletes none | Engineers per player | `crew/roster.lua` | `roster/cap` | tested |
| Removes an engineer without losing its buildings or queued ingredients | `/ai remove` | `crew/roster.lua` | `roster/remove`: chest stands, items on ground | tested |
| Gives an assigned guest access even under Owner only; blacklist wins | `/ai assign`, access settings | `core/access.lua` | `roster/guest`, `roster/blacklist` | tested |
| Lets a guest stop autopilot and tells the owner who did it | `/ai stop`, Stop button | `net/bridge_chat.lua`, `net/bridge_ops.lua` | `roster/guest`; `game/stop-said`: chat vs button in the event and the app's reply shown to both stand-in players | tested |
| Lets a guest send it on a trip and notifies the owner | `travel` | `job/kind_travel.lua` | `travel/part_two`: guest trip | tested |
| Recalls the asker's ping, not another player's | Request points | `crew/marks.lua` | `travel/part_two`: three speakers | tested |
| Refuses cheats while a guest's standing order or note counts | Allow cheats | `tool/tools_cheat.lua` | `travel/part_two` (order), `game/notes` (note): `cheat_items` refused | tested |
| Follows a moving engineer and keeps a gap | `follow_me` | `job/kind_walk.lua` | `roster/follow` | tested |
| Keeps a delivery addressed to the guest who asked | `give` | `job/kind_give.lua` | `roster/follow`: recipient retained, not delivery completion | tested |
| Keeps guest permissions when the owner speaks mid-turn or the app reports an unanswered guest message | Shared chat | `core/access.lua`, `net/bridge_ops.lua` | `roster/follow`: guest until the next owner turn with nothing pending. [Overlapping requests](roadmap.md#players-and-memory) still share one speaker | partial |

## Memory and orders

| What the player gets | Tool or command | File | Evidence | Status |
|---|---|---|---|---|
| Remembers several named chests per role | `memory chest` | `crew/memory.lua` | `memory/several`: lookup by name and role | tested |
| Keeps chest and vehicle references across a reload | `memory` | `crew/memory.lua` | `memory/save` | tested |
| Updates a remembered place when its production line moves | `memory place` | `crew/memory.lua` | `memory/follow`: changed outpost coordinates | tested |
| Assigns a role to a chest group or finds chests in a saved area | `memory chest`, `memory place` | `crew/memory_chests.lua` | `memory/group` (every chest round the point, a place's own radius), `far-stock/place` (a build takes from a place's chest) | tested |
| Keeps eight recent notes; old notes expire but orders stay | `memory note`, `order` | `crew/memory.lua` | `memory/cap`, `memory/expire` | tested |
| Limits guests to three orders and hides revoked orders without deleting them | `memory order` | `crew/memory.lua` | `travel/part_two`: fourth order and blacklist | tested |
| Replaces a destroyed car when supplied and keeps its name | `memory order` with `replace` | `auto/replace.lua` | `memory/replace-missing`, `memory/replace` | tested |
| Keeps a vehicle replacement pending while stopped, even with a spare car in the pack | Stop | `auto/replace.lua` | `memory/replace-held`: no job starts and the car stays in the pack | tested |
| Tops up low labs for current research or hand-fed burners, even with autopilot off | `memory order` with `keep` | `auto/autopilot_keep.lua` | suite `keep-fed`: coal to drills and furnaces, packs to labs, with autopilot off; taken back, waiting for materials, a guest's order | tested |
| Runs queued work in order and pauses on failure | `queue` | `job/tasks.lua` | `tasks/order`, `tasks/failure-pauses` | tested |
| Keeps, repeats or drops the job it is at when something else needs it, and goes on where it was | none (automatic) | `job/jobs_break.lua` | `tasks/cuts`: every kind of job against each reason | tested |
| Gives a free engineer to who comes first (corpse, queued step, standing order, its own rounds), whichever clock looks first | none (automatic) | `job/jobs_break.lua` | `tasks/cuts`: a queued order against each round, who waits for whom | tested |
| Reports which step failed and how far it got | `steps` | `job/kind_steps.lua` | `game/steps`: second placement fails | tested |
| Pauses queued work and holds automatic crafts while dead | `/ai stop` | `net/bridge_chat.lua` | `game/stop-dead`, chat and tool | tested |
| Reports what Stop holds in both views | `observe`, `memory list` | `tool/tools_observe.lua` | `audit/stop_held` checks standing orders, not the corpse wording | partial |
| After Stop, tells the owner why the engineer's things stay on the ground and explains how to resume recovery | Death notices | `crew/corpse.lua`, `crew/deaths.lua` | `corpse/stopped-told`: single death, fight summary and owner notification | tested |
| Sends the app a note after a delay | `remind_me` | `tool/tools_action.lua` | `game/reminder`: note arrives | tested |

## Blueprints and ghosts

| What the player gets | Tool | File | Evidence | Status |
|---|---|---|---|---|
| Builds a held plan with its recipe and rotates belts with the plan | `blueprint build` | `job/blueprint_place.lua` | `game/blueprint-held` | tested |
| Preserves a circuit connection between buildings | `blueprint build` | `job/blueprint_place.lua` | `game/blueprint-wires`: red wire | tested |
| Leaves a blocked site alone rather than marking a wall for removal | `blueprint build` | `job/blueprint_place.lua` | `game/blueprint-blocked` | tested |
| Uses an allowed chest or selects a plan inside a book | `blueprint list`, `build` | `job/blueprint_source.lua` | `game/blueprint-chest`, `game/blueprint-book` | tested |
| Reads the shared shelf and the asker's personal library | `blueprint list` | `job/blueprint_source.lua` | `game/blueprint-library` uses substitute records, not live player shelves | partial |
| Reports missing materials and skips what can't be built | `blueprint build` | `tool/tools_blueprint.lua` | `game/blueprint-materials` | tested |
| Leaves the whole plan or one building as ghosts | `blueprint` with `ghosts` or action `ghost` | `tool/tools_blueprint.lua` | `game/blueprint-ghosts`: ghosts present, no job | tested |
| Builds existing ghosts with their recipes, belt directions and floor tiles | `build_ghosts` | `job/kind_ghosts.lua` | `game/ghosts`: assembler, six belts and three tiles | tested |
| Builds what the robots lack and leaves them their share | `build_ghosts` | `job/jobs_ghost_rules.lua` | `game/robots-lack`: three chests standing | tested |
| Leaves lost parts and repairs to the base's robots when supplied, and takes over stalled rebuilding | Rebuilding and repair | `job/jobs_ghost_rules.lua` | `audit/robots_rebuild`, `audit/robots_enemy`, `audit/robots_goal`, `audit/robots_repair` | tested |
| Counts what the robots rebuilt as its own and respects a player removing the ghost | Rebuilding | `knowledge/parts.lua`, `auto/autopilot_defend.lua` | `audit/robots_built`, `audit/robots_turret`, `audit/robots_ghost_removed`, `audit/robots_overtaken` | tested |
| Waits for personal robots before a long walk, not a short one | `walk_to` | `job/jobs_walking.lua` | `game/robots`: wait observed, not exact timeout | tested |
| Marks and cancels deconstruction; includes trees and rocks when asked | `deconstruct` | `tool/tools_deconstruct.lua` | `game/deconstruct`: marks checked on the map | tested |
| Leaves standing, and lists, the chests `pick_up` would refuse unless named or `force`; tells the owner what a guest had marked | `deconstruct` | `job/kind_pickup.lua`, `tool/tools_deconstruct.lua` | `game/deconstruct`: whose chests | tested |
| Takes marked objects down by hand and collects the items | `deconstruct clear` | `job/kind_deconstruct.lua` | `game/deconstruct`: two chests and a tree | tested |
| Saves its own lines as new blueprints | `blueprint` | `tool/tools_blueprint.lua` | [Roadmap](roadmap.md#production): uses existing plans only | not there |

## App, models and chat

| What the player gets | Control | File | Evidence | Status |
|---|---|---|---|---|
| Enables the bundled mod and disables the original without deleting it | Settings → Factorio mod | `modinstall.rs` | Unit case `the_original_mod_is_disabled` | tested |
| Waits for Factorio to close, backs up its configuration and enables local RCON | Setup | `setup/rcon.rs` | `setup` → `turning_on_rcon_waits` | tested |
| Drops the game connection if a command times out partway through writing a packet | RCON | `rcon.rs` | `rcon` → `a_half_sent_packet_closes_the_connection` | tested on Unix |
| Requests a different model for each engineer | `/ai model` | `net/bridge_models.lua` | `models/own`: separate requests, default unchanged | tested |
| Streams replies through the Messages API used for Claude and local servers | Model profile | `anthropic.rs` | `anthropic` → `a_request_streams` with a local server | tested |
| Calls game tools through an OpenAI-compatible API or local gateway | Chat Completions | `openai.rs` | `openai` → `an_agent_on_an_openai`, `a_local_chat_completions` | tested |
| Applies a saved context change on the next request | Model settings | `supervisor.rs` | `smoke-app` → “the next request has the new reserve”, `SMOKE_FAKE_MODEL=1` | tested |
| Shortens stale observations but keeps the latest and valid tool replies | Long chats | `compaction.rs` | `compaction` → `only_the_newest_snapshot` | tested |
| Leaves later turns out after loading an older save; keeps them on disk | Conversation history | `rewound.rs` | `rewound` → `an_older_save_is_found` | tested |
| Requests Claude Code with built-in tools off | Claude Code | `cli/backends.rs` | `cli` → `claude_code_is_started` | tested |
| Requests read-only Codex with shell and web search off | Codex | `cli/backends.rs` | `cli` → `codex_is_started` | tested |
| Configures OpenCode to deny tools by default and allow the game's | OpenCode | `cli/backends.rs` | `cli` → `opencode_gets_a_static_config` | tested |
| Installs a signed download beside the old app | Update | `updater_appimage.rs` | Unit cases `a_signed_appimage_is_saved`, `a_signed_windows_exe_is_saved`, simulated downloads | tested |
| Tells a copy run from a folder to download the single file | Settings; `update` | `updating.rs` | Unit cases `a_folder_install_is_offered_no_button_only_why`, `a_folder_install_is_told_to_download_the_single_file_by_every_update_command` | tested |
| Updates from the published 0.2.79 app to 0.2.80 | Update and restart | `updater_appimage.rs` | [Roadmap](roadmap.md#app): needs the published release | not proven |
| Leaves the in-game chat window closed when given a message | `/ai` | `net/bridge_chat.lua` | `game/ai-command`: simulated player, not a reply test | tested |
| Colors the engineer's body, labels and chat | `/ai color` | `crew/roster.lua` | `roster/color`, `roster/chat-color` | tested |
| Selects an engineer and model in the game window | Chat window | `ui/gui_window.lua`, `ui/gui_models.lua` | `players/window`: the provider, model and engineer lists pressed with the mouse in a real client | tested |
| Shows each engineer's state and model in the app | Desktop engineer rows | `ui/status.rs` (desktop) | `the_status_page_shows_each_engineers_state_and_model` (the rows as drawn, no real window); where the states come from: `each_engineer_reports_idle_busy_or_waiting_for_the_model_…` | tested |

The three coding CLI cases check launch arguments or configuration, not a live session. The signed update cases use local fixtures, not a published release.

## Performance

| What the player gets | Stage | File | Evidence | Status |
|---|---|---|---|---|
| Searches a dense base a little at a time | Force supply | `job/base_supply_scan.lua` | `game/base-timing`: timed scan and lookup samples | tested |
| Builds a large batch of ghosts over multiple ticks | `build_ghosts` | `job/kind_ghosts.lua` | `game/ghosts`: 300 belts, limits on start and tick times | tested |
| Skips another idle gear check until stock changes | Standing kit | `combat/kit_stock.lua` | `defense/kit-idle`: one added plate restarts it | tested |
| Can load mid-search without changing the resulting world in the test scenes | Joining a game | `core/budget.lua` | `join` → `outpost-search`, `fluid-search`: two servers, no GUI | tested |
| Low idle cost on one large modded save | Idle work | `knowledge/warm.lua`, `combat/kit_stock.lua` | [Roadmap](roadmap.md#production): 0.07 ms/tick idle, peak 5 ms in a game minute | seen in game only |
| Reuses research checks across recipes in one plan | Goal planning | `production/goals_fixture.lua`, `knowledge/tech.lua` | `audit/plan_walks`: bounds technology reads, not elapsed time | tested |
| Spreads recipe searches over ticks for keep-busy and replanning | Goal planning | `production/goals_planning.lua` | `goals-rates/plans-over-ticks`: two engineers, same result as one call, invalidation after research and cancellation. [Player requests can still run in one call](performance.md#rules) | tested |
| Plans products of the loaded recipes before and after research, or explains why they are blocked | Recipe planning | `production/goals_graph.lua` | `plan-all`: checks input totals, errors and [time per command](performance.md#timing-checks-in-the-harness), not whether each line runs | tested |

## Gaps

1. **Keep a factory running.** Check long-term upkeep with real players revoking and restoring access.
2. **Finish an opening without help.** Follow modded prerequisites through to a ready rocket. Reaching the first pack isn't a complete planet start.
3. **Use what is already built.** Expand existing lines in place and check rates with the quality actually available.
4. **Share safely.** Try simultaneous speakers, personal blueprint shelves, the desktop window and a trip with a real passenger. The headless join comparison can't exercise those interactions.
5. **Check the large save under load.** Measure active keep-busy, research changes and site searches separately from idle time. See [performance](performance.md) and the [roadmap](roadmap.md) for the remaining work.
