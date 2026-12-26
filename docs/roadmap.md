# Roadmap

The owner's aim: a small local model that plays like another player, on any planet and mod pack, alone or in a group. The way there (owner, 2026-12-20): perfect autopilot's automation first, then reuse its systems and functions as the agent's tools, so what the model asks for runs on the same tested code. Checked against 0.2.80 on 2026-12-21. See [decisions](decisions.md) for settled choices and [release](release.md#before-the-final-tests-of-every-release) for the review steps.

## Done in 0.2.80 (not published yet)

Details for players: [changelog](../mod/changelog.txt).

- Rocket and pod travel, with only worn armor and guns.
- A remembered ship, temporary stops and schedule restoration.
- Home, building plans and defense sites per planet; memory lists other planets separately.
- Blueprints from inventories, chests, books and the shared and asker's libraries.
- Guest access to Stop, trips, pickups and memory, with owner notices and a filtered standing order list.
- The poll binds the asker for the turn; current and recalled pings use that asker's points only.
- Vehicle replacement and keep-fed orders recheck guest access.
- `/ai color` for the selected engineer's owner, kept across respawns.
- Several named chests per role, better gear collection and storage, and notices for lost chests.
- One `memory chest` for all the chests at a ping; saved places have a radius.
- Pings and map links identified by what's there; fewer mix-ups between supplies and targets.
- Arming fills spare gun slots and explains the choices; `pick_up` protects player chests by default.
- Self-care chooses armor from prototypes; turret upkeep limits repeat crafts of unused ammo.
- One hand-crafting queue owner; Stop holds automatic crafts until a new message or autopilot is turned on.
- `craft` can plan pickups, reserve the missing materials and craft in one job.
- `mine` reports inventory gains in `got` and skips plants in tower fields.
- Fights on foot with a survival estimate and clearer reasons for refusing a fight.
- Remote driving by vehicle prototype, not just for spidertrons.
- Vehicle ammo by range and blast risk; spidertron targeting restored after use.
- Artillery volleys for whole groups, including `clear`, with gun modes restored and retries on blocked reloads.
- A guard sized for the shelled nests and an option to fortify a loaded artillery gun.
- Turret coverage and wall thickness by expected attack, walls around obstacles and checks for gaps.
- Repairs near home after attacks; distant drives and clears held back during an attack.
- Furnace recipes set for hand feeding, drill pairs and lines, including Krastorio 2.
- Keep-busy picks a science pack it can make; labs checked by energy source.
- Milestones retry temporary skips, look past import waits and distinguish explicit cancellations from replans.
- Build sites for production lines and `resume` for goals blocked by `NO_PLACEMENT`.
- Existing farm towers use seeds suited to their cells, preferring those at hand.
- Standing orders for research packs and burner fuel around a point, even with autopilot off.
- Fuel upkeep checks own and given stock, then opt-in force production before mining.
- Drill-fed chests, tower output and chests fed from towers in the force's supply scan.
- Cold sites checked for freezing and heat before building.
- Recipe loops in big mod packs no longer freeze the game while planning a goal.
- Long conversations summarized in batches; stale observations shortened during long turns.
- Local context warnings and matching context and reply limits for OpenCode.
- Saved model settings and replaced keys picked up between turns.
- Turn stamps keep conversations in step with older and newer saves.
- Coding CLI silence logged and cut short; missing mod reported in any game language.
- Codex gets direct tools instead of JavaScript `exec` in its private model catalog.
- The app counts `blueprint build`, `defense arm` and `defense artillery` as job calls.
- Travel and cold suites, a tool catalog snapshot and tests with `RECIPE_FURNACES=1`.
- App smoke checks for re-pairing, live settings and older saves; repeatable evals and a memory tier.
- `check` verifies codemap rows and links; release scripts check the exact set of downloads.
- Plate and fuel goals raised by themselves when nobody makes what a goal needs; a ring of four drills for a fuel without by-products; green science alone from nothing in 39 game minutes (one run; it didn't finish in 180).
- What is gathered for a build is set aside; the mall's own hand crafts limited; keep-busy stops feeding its machines by hand once packs are in stock.
- Waits for busy or unpowered furnaces and recyclers have an end; the owner's blocked goals are tried again.
- Research that recycles by hand comes before what the owner is asked for (Fulgora stood still from minute 14 to 180).
- Searches, surveys, the kit's pass and the memos after a load spread out or cached.
- A one-way rocket of its own from Lignumis to the next planet (`compat/lignumis.lua`); silos that don't fly to ships are never launched as if they did, and chests automation may not touch are left alone. Pointing at a rocket is leave to take it, and it says what of its pack didn't fit.
- Flight armor isn't taken off in the air (it killed the engineer).

## Found in the owner's game on 2026-12-20 (Lignumis, 226 mods, Codex gpt-6-luna)

Still open from the app log and the owner's reports. See [Supply and crafts](plans/supply-and-crafts.md) for the steps and checks.

- (open in part) **Steam science: machines powered by a piped fluid.** Goals now build them, joined to a line of the owner's that has steam to spare or with a supply furnace of their own (not yet tried in the owner's save). Left: a boiler as the source, and upkeep and reporting. See [the plan](plans/steam-science.md). It opens nothing in Space Age, whose crafting machines don't burn fluids.
- (open) **Feeding machines.** Check why the build order let the labs and furnaces run dry. The standing order finds machines itself; the model still needs a way to list the machines covered by an order.
- (open) **Items of quality.** The owner reports trouble placing quality buildings; ask for a case. Audit counts, takes, crafts, inserts and placements by name only (`steps`, blueprints, kit and fuel too) against `build_site.create`, which keeps the held stack's quality. Test placing, storing and taking back an uncommon building.
- (open) **Supply before cutting wild trees.** Include the engineer's own tower output even with force production off. Finish moving `get_items`, kit restock and job stock searches to the same supply rules. The build order, crafts and goals ask the base's chests first since 0.2.80, far ones included. Still outside `supply.find`: `jobs_gather.lua` (what `insert`, `give` and `place` lack, it mines at once) and the `give` plans in `jobs_making.lua` (near stock only).
- (open) **Stale chest and armor advice.** At 22:09 it took packs from a lab where it remembered a chest. Replay with another model. `defense arm` checks craftable armor but still explains a shortage in terms of light armor.
- (open) **Wood darts.** Trace why the turrets didn't take the ammo (625 darts at 22:54). Check the new repeat guard and reservations against the owner's case with autopilot off. Keep the tool results needed to diagnose it.
- (open) **Mining advice.** Show which source gives the requested item and how often in `find` and `mine`. Don't suggest hand-harvesting a tower's crops in `find`.
- (open) **Craft queue controls.** Show the model the entries and who requested each, and let it cancel one. Today it sees a count and can stop the whole queue.
- (open) **Item names left in the logic** (found 2026-12-21). Choose from prototypes or explain each exception: `defense_arm` (submachine-gun, light-armor in a message), `engineer_body` and `deaths` (starting weapons), `engineer_care` (raw-fish), `engineer_kit`, `kind_insert`, `plan` and `world_text` (wood, coal, plates), `jobs_making`, `jobs_place_spot` and `jobs_policy` (furnaces, chests, starter drill), `power` (offshore pump, boiler, steam engine), `world_facts` (`VANILLA`) and `bus` (belts, poles, chests, plates). Audit `auto/` too. `core/names.lua` aliases are data for players.

## Found in the owner's game on 2026-12-22 (Lignumis to Nauvis, 226 mods, Codex gpt-6-luna)

All for the next version (owner). From the app's log, the conversation file and a copy of the 18:24 autosave.

- (open) **Same opening: a burner drill it could make by hand is given up after three tries.** Lignumis's drill needs lumber, wooden gears and circuit boards, all hand-crafted from wood and gold: the `place` step fails on "needs lumber (have 0, need 2)" (why the wood wasn't gathered first isn't traced), and the coal ring, the iron pair and the copper pair are skipped for good. Both go with *Retire Nauvis's fixed opening*, but must not wait for it. Not reproduced (2026-12-24): a fixture drill needing lumber, gears and boards made from wood goes up, on 0.3.0 and on the mod of the day it was reported (`acd4b008`), so no change is known to have mended it (`opening`, `waits.rs`). It takes the owner's save or mods to trace.
- (open, first, owner's idea) **A group of machines, found by chain.** Asked to "keep collecting the furnaces over there for bricks", with a ping on a line of 20 furnaces (two columns, 3 tiles apart), it added a production goal, then took from 5 furnaces, from others 50 tiles away, from the same 5 again and from 10, until the owner counted them for it: 152 bricks in five calls and two minutes, once, though told to keep going (two silos take 800). It guesses because nothing names the group: the ping said "50+ of your buildings". On 2026-12-21 it tried ghosts at radius 16, 24 and 32 the same way.
  - One helper: from the machine nearest the point, add each one like it within a few tiles of any already found, until no more are. Like it: the same kind and, for a machine, the same product. The chests of a ping are found so already (`jobs_chests`, touching ones only): one rule for both.
  - **Search like a player's Ctrl+F** (owner, 2026-12-22). In the remote view a player searches the whole surface for who makes an item and how many machines do. `find` only gives natural sources (ore, trees, rocks) and `observe` the nearest 30 machines within 64 tiles at most. `find` on an item should also list its production on the surface as groups: how many machines, of what, how many are running, where, and what waits in them; then "collect the bricks" needs no ping. The runtime API has no access to the game's own search, so the scan is ours: by force and machine type, within the call limits on a big base.
  - `take` and `insert` on the whole group in one call; a count is the total over the group, and it goes round again until it has it.
  - The ping says what is there: "20 stone-furnaces making stone-brick". The same for ghosts, machines to keep fed and the reach of a saved place.
  - A goal for something the pinged group already makes says so before building anything; the one added here went on building after the owner said the furnaces were automated.
- (fixed in 0.2.80, `254f5ede`) **It stood at one furnace until it had 500 bricks.** `take` with a count waits while the machine keeps making the item, up to 30 minutes (`jobs_machines.keep_waiting`). That suits a furnace it loaded itself. One that an inserter keeps fed never stops, and its output can't even hold 500: the steps after it never came, and the owner said "you are collecting only from 1 furnace". Wait only for what is in the machine when it arrives, or for a drill filling it, as today.
- (open) **A promised task lost behind that wait.** "Taking the 800 gold plates" was step 16 of 16; the next request replaced the list at step 6, the new list left the gold out, and it was never said (gold stayed at 229). A replaced list should tell the model which steps weren't done.
- (open) **"I'll keep gathering and let you know at 800", and nothing ran.** Told twice (18:52, 18:53), with no job behind it until the owner wrote again two minutes later. A total to reach must be a job or an order of the game's, not a promise.
- (open) **One bad step spoils the list.** Three lists ended with `{"action":"take","item":"take"}`; the steps before it ran and the rest was lost. Check every step before starting, and name the bad one.
- (open) **"Rocket silo" meant the one they can build.** It answered with the base game's (2,000 concrete); on Lignumis only the provisional one can be made. A search with several matches should put first what the force can make on this surface.
- (open) **Materials for a building.** "Collect the materials for the 2 silos" has one call already (`craft` fetches what is missing), but the model listed takes by hand. Say so in the answer of `recipes`, with what is held and what is missing for the count asked.
- (open) **"Waiting" says too little.** Its state read "step 11 of 20: waiting for stone-brick" for over two minutes, so it told the owner three times that all was going well. Say for how long and how much came: "waiting 130 s at this furnace, 5 of 500".
- (fixed in 0.2.80, `94671b02`) **Long hand-crafts are cut at three minutes.** 45 turrets need about 12 by hand; the step that crafts after fetching counts as stuck at 3 (`kind_steps`, `STEP_TICKS`), and the engineer then cancelled the queue: none made. Seen before with 100 wood science packs. A queue that advances is progress. The owner thought nothing was being crafted: show how many are done and about how long is left, and say at the start when it will take minutes (or offer a machine for it).
- (fixed in 0.2.80, `e9029523`, `0b3d23cb`) **One empty furnace ends the round.** `take` without a count failed on the first of 20 furnaces, which had none ready, and the other 19 weren't visited. In a list, empty means go on.
- (fixed in 0.2.80, `f515dd92`) **"Store all your things" went to fetch more.** The model put `count: 1000` on each of the 15 items it held, and `insert` with a count above what is held gets the rest from the base (up to 200 at a time): with 1 circuit board in hand, the first step asks for a thousand, and it walked off to hand-craft gold cable for them. `insert` needs an `all`, as `take` has: everything carried, in one job, nothing fetched, and what didn't fit named.
- (fixed in 0.2.80, `c5c9a844`) **It couldn't load the wooden rocket.** A ready one is two buildings on the same spot: the silo and, on top, the hold a player opens. `insert` took the silo below: one circuit board went in as an ingredient, the robots were refused with "it is full (1 of 1 slots)", which was its fuel slot. And the hold itself is refused as "its owner's to load by hand", even when the owner asks. Named by the owner, it is theirs to order; nothing automatic may touch it.
- (fixed in 0.2.80, `c5c9a844`, `c3bc8861`; proven on a copy of their save) **Left behind on Lignumis by a loaded rocket.** The owner and their friend flew, and left the third rocket loaded for the engineer: "ride it", "it didn't matter if it have someones things". `travel` refused four times ("someone else's items"), `force` included, and nobody can go back to empty it. A rocket the owner names is ridden with its cargo; unnamed, it says what is in it and asks.
- (fixed in 0.2.80, `c5c9a844`) **What flies is picked by name order.** With more than the hold takes, coal and gold ore went first and the turrets' darts stayed behind for good. Gear, ammo and buildings first, raw materials last.
- (open, found on a copy of their save) **It won't board when it has nowhere to leave the rest.** The hold was full of the owner's cargo and the engineer had no storage chest: "give me a chest with room". Naming the chests in the same message works ("leave what doesn't fit in the chests at (16.5,-24.5), then ride the rocket at (41.5,-15.5)"). It should make itself a chest out of what it carries, as a player would, and say where it stands.
- (open) **A ping on a ready rocket says "1 of your chests".** Say it is a rocket, ready, and how full its hold is.
- (fixed in 0.2.80, `20225990`) **It landed on Nauvis without the equipment of its armor.** Storing everything took the coal too; the grid's plan counts fuel in the pack only, so the burner generator came off though it was burning, and the roboport with it. Both went into a chest on Lignumis. What it wears stays on unless something better takes its place.
- (fixed in 0.2.80, `672e5cf2`) **Told to store everything, it went to fetch more.** The upkeep set the order aside for a refuelling trip and brought 50 peat and 200 wood into the pack it was emptying.
- (fixed in 0.2.80, `c5643436`) **It named the wrong thing in the way.** A chest by the rocket was "blocked by" another chest two tiles away; the silo's edge was the real reason, and it tried a second bad spot.
- (open, found 20:37) **Boarding with a full hold took four minutes and seven messages.** It kept crafting kit items out of what was left, so there was always something that didn't fit. While it is leaving for good, no automatic crafting; and a chest of its own for the rest (above).
- (fixed in 0.2.80, `fdbab913`) **"Equip yourself for combat" said all was done, three times.** With wood armor and a pistol on, `arm` doesn't mention light armor (40 iron plates away) nor the submachine guns the base has. It should name what is better and the call that gets it; later, fetch it by itself.
- (fixed in 0.2.80, `a270e0ef`) **Arming itself, it armed ten parked cars.** Its wood went into darts for them, with 100 peat, and the generator it was asked for couldn't be made. Only the vehicle it drives, its own, or one that is named.
- (fixed in 0.2.80, `da5fbdd7`) **"No space left" in an empty grid.** The reason given was false (it had no generator), and the roboport it had just made was put away, so it made another.
- (fixed in 0.2.80, `d68e764e`) **`craft` gives up while the base is still being looked through.** "Ask again in a moment" ends the turn with small models; it should wait the few seconds itself.
- (open, found 20:49) **Stopping at the first obstacle.** The model announced ("I'll switch once I locate it") and ended its turn, or asked, with the next step known and allowed; half of a two-part request was dropped ("store anything you don't need"). Look at the prompt with the eval, on more than one model.
- (fixed in 0.2.80, `efba563f`) **It wouldn't fight with the vehicle it was given.** AAI Programmable Vehicles keeps a hidden driver in an empty car, so it looked taken, and `clear` said no vehicle was near. It also swaps the car for another version of itself, which loses the one remembered.
- (fixed in 0.2.80, `02752757`) **The better gun got no ammo.** Its new submachine gun was in slot 2, and `arm` compares only slot 1 and the pack: all the rounds went to the pistol, three times.
- (fixed in 0.2.80, `cfdbea5b`) **Shut in by its own drill and furnace, it blamed water or cliffs.** It should name what closes it in, take one piece down, walk out and put it back; and not build itself in.
- (open, found 21:02) **`find` knows no items.** Asked where a submachine gun is, it said it can't be mined by hand; it should say which chests hold it and where it is made.
- (fixed in 0.2.80, `d7960c08`) **Green science blocked with five labs and eight steam engines standing.** A goal's research counts only what the engineer built itself, so it wanted a lab of its own and a steam engine to put it beside: "there's no steam engine". It should use the base's labs and power.
- (fixed in 0.2.80, `efba563f`) **It forgot its vehicle after a player moved it.** The other mod swaps the car when somebody gets in, and memory took it for destroyed.
- (fixed in 0.2.80, `fbdecb42`) **Green science planned with the harder circuit recipe.** The recipe that has the item's own name won over an unlocked one without wood or a second circuit board. Another recipe now wins when it takes strictly less and nothing has to be brought in; the owner can name the recipe of any part. A bus, a belt or drill line and a fluid line whose ground is taken still don't move.
- (fixed in 0.2.80, `82c9feb0`) **A belt on the planned site ended the goal.** The same machine failed three times on the same spot; it should look for another site.
- (fixed in 0.2.80, `2c0ea8ab`) **A machine that waited for its crafting was cut at three minutes.** And asked what it was waiting for, it couldn't say.
- (open, next version, found 21:32) **A goal can't take from a belt.** Asked to feed green science at 1.5 a second from the iron and copper belt beside the spot, it carries everything by hand (3.6 iron plates a second), and said it was using the belt. Goals next to a belt with what they need should tap it (splitter or inserters, the lane that has it), and by hand only small rates. Goes with the modular designs.
- (open, next version, found 21:23) **Dozens of trips for one build.** It looks through the base for poles, then belts, then gears, then poles again: 15 rounds in two minutes. Work out everything the build lacks, craft times too, and fetch it in one round.
- (fixed, found 22:30) **No chest of the base counted, so it dug ore by hand beside 800 plates.** Smart Inserters lets every inserter's ends be moved, and with such an inserter in the game the search ruled every chest out. Now inserters are looked for up to 6 tiles away and their real ends read.
- (fixed, found 22:40) **A pin put on the engineer was lost when it went to another planet.** The game drops the pin when a script moves the character to another surface, and when it dies. Pins on an engineer are remembered and put back within two seconds.
- (fixed in 0.2.80, `d7960c08`) **It fells trees with 2,400 wood in a chest.** The base's stock is looked for within 64 tiles of the engineer and the chest was 84 away. Before gathering by hand, ask the whole surface.
- (open, next version, first) **Build on the owner's bus.** The design, its numbers and the rules are in [main-bus.md](main-bus.md): read the standing lines and the space between them, tap them, hang a block for each product, and check every inserter's rate (one basic inserter held red science at two thirds).
- (fixed in 0.2.80, `035378ef`) **A refused placement doesn't say which tiles are taken.** It names the centre of each thing in the way, so the model guesses sizes. Say what the building would take, what each obstacle takes, and the nearest free spot.
- (fixed in 0.2.80, `dabcef02`) **No room for a goal in a crowded base.** Without a named spot, only the 25 poles nearest home are tried, all in the same crowded block, though there is open ground beside the outer poles.
- (open, next version, found 2026-12-23) **A building taken down and put back is a stranger to its goal.** Lines, columns, outposts and farms know their parts by unit number, and what is put back is a new one (`FOREIGN_PART`). In 0.2.80 nothing on a goal's ground is taken down to get out of a corner. One owner of "this replaced that", asked by every keeper, would lift that, and [plans/improve.md](plans/improve.md) needs it too.
- (open, next version, found 2026-12-23) **Refusing a `take` from a chest without `count` names no count.** It is refused when it is sent, inside `steps` and `queue` too; naming the count the owner asked for, if there is one, is still open: a small local model sent the same steps again and gave up (1 of 7 runs of `nauvis-hist-alias`).
- (open, next version, measured 2026-12-23) **Planning a goal late in a big pack.** On a copy of the owner's Obsidiax world (almost everything researched) one new goal of keep-busy's holds the game for about 2 seconds (`goals.resolve`, 0.7 s each, two or three a goal); on their current world 0.5. `bus-next` searches the recipes over some 300 ticks, 9 ms at worst: measure it again on that world. The same work lets `plan` choose as goals do ([plans/one-owner.md](plans/one-owner.md), C7).
- (open, next version, measured 2026-12-23) **The first search of a base of up to 2,000 buildings is read in one tick.** 16 to 24 ms on Cerys (1,674 chests), Obsidiax and Crucible of the same world, about 1 ms after it. Read it over a few ticks from about 800 (`production/index.lua`, `NOW`).
- (open, next version, found 2026-12-23) **What keep-busy says it can't do is too long.** On Lignumis with everything done the reason is 1,500 characters, one planner refusal after another. Say the nearest one, in a player's words; `goal status` keeps the rest.
- (fixed in 0.2.81) **The general route on Nauvis built on while pollution was near a nest, and the fixed one stood still over it** (28 of 60 minutes). Both ask `pollution.hold` now: building goes on while loaded turrets stand on that side and nothing is being lost, else only what doesn't pollute.
- (open, next version, found 2026-12-23) **From nothing on Nauvis the general route is behind the opening** (26 technologies against 30 at game minute 204): between minutes 145 and 215 it researched two. Find what held it before the opening is retired.
- (open, found 2026-12-23) **A `give` order takes the first recipe when the answer isn't known yet.**
- (open, next version, found 2026-12-23) **`had_here`'s first look** still costs up to 10.6 ms in one tick in a big pack (5 of 2,545 questions in an hour over 3 ms).
- (open, found 2026-12-23) **A goal fed by hand could hang from the bus.** When a main bus carries what a standing hand-fed goal takes, the goal's answer mentions the bus; moving it there is still asked for by hand (cancel, then ask at the bus).
- (open, found 2026-12-23) **With the base's production off, a goal says nothing about the bus.** The bus near home isn't looked for then, and the answer doesn't tell why the usual column was chosen.
- (open, measured 2026-12-23) **Worst ticks of 142 to 236 ms** in a late world with many mods, not yet traced to one owner. Trace them before the next release.
- (open, found 2026-12-23) **A half-used magazine counts as a full one** in the kit, the arm bill and the fight estimate.
- (open, found 2026-12-23) **Someone else's pipe diagonal to a gap stops the repair of a fluid line's own pipe.** Only pipes that would join it should.
- (open, found 2026-12-23) **The far-chest note is tested in one place of eight.** Only a blocked goal's wording has a case; keep-busy, `craft`, `give`, `mine`, `observe`, `plan` and fuel say it untested. `supply.stocked` scans every container of the surface each time one is worded: time it.
- (open, found 2026-12-23) **Stop, mod and app together.** Each half has its cases, never both against a live game. With the app closed nobody is told "Stopped.".
- (open, measured 2026-12-23) **The list of a remembered place's chests** takes 4.6 ms with 476 chests (one question on it 1.3 ms): over the 3 ms a tick may give it.
- (open, next version, from the audit of 2026-12-22) **Central systems, what is left.** Read from the code, no case reproduced yet.
  - The list of 2026-12-23, with who does what and in which order: [plans/one-owner.md](plans/one-owner.md).
  - **Spare power.** `autopilot_electric` looks at all engines near home, the lab placement at one network, and goals at nothing: on a grid at 97% the lab is refused and a goal's five machines still go on it. One `power.serves(pole)` in `knowledge/power.lua`, asked by all three. The lab placement moves out of the fixed route with it.
  - **Another player's things.** `util.may_use` in ghosts and farms, `last_user` against the engineer's owner in shut-in and vehicles. One `access.theirs`.
  - **Recipes.** `plan.recipe_for` and `goals_rank` rank separately; `plan` should ask `goals_rank`.
  - **Names outside `compat`.** `salvage.lua`, `goals_create.lua`, `goals_capabilities.lua`, `crew/roster.lua`, `clear_siege.lua`, `defense_arm.lua`, `jobs_making.lua`, `jobs_place_spot.lua`, `kind_travel.lua`.
  - **Mining like a player** is written four times, each with its own patience; `tell` three times, each with its own guard.
  - **Tests.** Helpers copied across `suites/` (`tool`, `game_minutes`, `RemoveOnDrop`, the defense world).
  - **Prompt.** `nauvis.md` still teaches hand layouts that goals and the build order do now. Trim it with an eval.
- (built on `vehicles-next`, not released) **Several spidertrons.** The plain game lets a player command several at once with the remote, modded ones too; `drive` and `clear` take several. Design and limits: [plans/spidertron-groups.md](plans/spidertron-groups.md). Several cars at once is out (owner, 2026-12-22): a player can't do it without AAI.
  - Done, read against AAI Programmable Vehicles 0.9.2 (ideas only): one target score on foot, from a seat and while clearing (`threat.priority`); a blocked goal moves to the nearest free spot. Slowing before curves and straight-path preference measured no better, so they're out. Against AAI's own routing over the same trips ours is faster and reaches a goal on water that AAI's doesn't; AAI ends nearer the goal (`test route-bench ROUTE_WHO=aai`).
- (open, after the first blocks, owner 2026-12-23) **Improve what already stands.** "Improve my red science", "more iron from this mine", "use less power there": better quality, a higher tier, a machine with productivity, modules, without tearing it down. Machines come in other sizes, so each cell of a plan may need an anchor, like a blueprint's snap point. For the engineer's own setups and the players'. Design: [plans/improve.md](plans/improve.md).
- (open, next version, owner 2026-12-23) **Inserters: hand size, bulk and stack, one owner.** `goals_capabilities.inserter_rate` counts the research bonuses; `outpost_search` has a copy that asks for a property 2.x doesn't have, so it takes a bulk inserter for a plain one and allows fewer drills than the outpost could have. Goal columns always use the plain inserter. Nothing counts items stacked on belts. One module (the facts of [plans/bus-blocks.md](plans/bus-blocks.md)) for blocks, columns, outposts and fluid lines, with the belt's own capacity as the ceiling.
- (open) **Inserters already at hand.** A plan crafts the inserter it chose even when the engineer or its chests hold others that would do (seen on the owner's save: basic ones crafted beside spare fast ones). Whoever chooses the inserter (the one owner above) should prefer one held that gives the rate, before one to craft; never one that needs power where there is none.
- (open, next version, owner 2026-12-23) **One owner for electric poles.** Every layout names the small pole or keeps its own copy of the choice (`autopilot_core`, `bus`, `cells_geometry`, `goals_capabilities.VANILLA_KIT`, `outpost_search`, `farm_layout`, `fluid_line_layout`), and the wire reach is worked out twice.
  - One module picks by use, from the prototypes of what the force can make or has: supply area inside a production block, wire reach for a long line, both for a mining or oil outpost. Mods' poles count the same way (in the owner's game: a pole with no supply area that reaches 24 tiles, and substations of up to 5x5).
  - It also owns the wire between two different poles (the shorter of the two), the pole's own size, quality, and what it costs against what is in stock.
  - Layouts ask for "cover these machines" and "join these two points" and take what comes back, so a better pole means fewer of them and tighter rows. What already stands keeps the pole it was planned with.
  - (open) Poles of better quality held aren't ranked with their own reach: `place_all` and the place job take no quality (see **Items of quality**), so that comes first.
- (open, next version, owner 2026-12-22) **Recipes by planet, imports included.** A recipe whose materials the planet lacks is already passed over (iron circuits on Nauvis, gold with basic circuits on Lignumis). Material brought from another planet is counted (what has landed, what keeps coming) and a goal blocked for it goes on once it arrives. Still missing: weighing a local recipe against an imported one.
- (open, next version, owner 2026-12-23) **Branches that add to the bus.** A branch either makes its own parts from base plates (today's block) or makes an intermediate (steel, gears) and puts it on the bus as a new line for everybody after it. Which items earn a line comes from the recipes and the takers. It needs one side of the bus kept free for new lines, so that goes in before many blocks hang from one ([plan](plans/bus-blocks.md)).
- (open, next version) **Balancers from the owner's blueprints.** For groups of four belts on the bus, use the balancer blueprints in the owner's library (the engineer can already list them) before designing one.
- (open, next version) **Circuits made twice.** With a circuit goal running, green science planned its own circuit machines instead of counting on it.
- (open) **A technology told in every reply.** "Basic radar and basic ore crushing are researched" was said in five replies running: "mention it next time you speak" stays in the conversation. Take it out once it has spoken.
- (open) **A ready one-way rocket is described as a chest.** The owner pinged it ("there you have a rocket") and the engineer read "1 of your chests" (`marks.describe` counts Lignumis's hold), so once it asked for a ship's name. A ping on it, and `observe`, should say it's a rocket ready for that planet and that `travel` takes it.
- (open) **"I'm heading to Nauvis now" with no trip.** Asked at 18:06:46 with no rocket named, it said so and stayed where it was, with no job and no event a minute later. The log keeps the tool call but not its answer, so the cause isn't known: log a tool's error in one line, and check what `travel` answers there.
- (open) **Science planned through matter.** On Lignumis, automation science was refused over `kr-wood-to-matter` and `kr-matter-to-planet-crucible-skarn`: with no iron or copper there, the plan falls to matter recipes. It should say what is missing and where it is found. The line in the log was 1,200 characters: the player needs the first reason only.
- (open) **The log's first line names the default profile's model** (qwen3.5-9b) while the engineer runs on its own (gpt-6-luna). Print each engineer's model when it is met.
- (open) **The app calls an installed mod "up to date" by its version alone.** Two test builds of 0.2.80 differ and can't play together: compare the contents, as `write_zip` does.

## Next, after 0.2.80

0. (open, owner 2026-12-22, decided) **Retire Nauvis's fixed opening.** Keep-busy there follows a list written in the original mod (`autopilot_steps`, `autopilot_build_order`, the `"vanilla"` route, the science `LADDER`); everywhere else goals and milestones plan from the game's data. One system is to remain, the adaptive one. Until then: on the opening route a pack goal stays at 10 a minute (only the general route's `reconcile_science` resizes it), so labs that take more would go short; not seen in five runs (6 a minute used).
   - The plate bus of that route (`production/bus.lua`) still builds with named inserter, chest and pole, while goals choose theirs (`goals.cell_kit`): its parts are placed by force-less geometry and a tap's inserter isn't recorded, so it goes with the route instead.
   - Measure first, from an empty start with nothing researched, on several map seeds, both routes with the same mod: game minutes to the first lab, red and green science running, share of time by hand, standing still, deaths with enemies on, worst tick.
   - Where the general route is behind, fix what it lacks as a general rule, not by copying the step. Known gaps: defense, scouting, repairs, storage chests, growing the smelting columns, more power, moving hand-fed cells onto a bus.
   - First, what is set aside for a build lapses for the others once its holder hasn't asked for about 30 s or nobody else is making it: with the general route forced on Nauvis the engineer stood on it 9% of the time (0 to 0.3% on the routes shipped).
   - Move what is good in the list into the general route one piece at a time, each with its measure, and delete the list when nothing is left that wins.
0. (open, owner 2026-12-22) **Its own rocket, from nothing.** Asked to travel with no rocket ready, or just to get one ready, the engineer makes the silo, places it, gives it power or fuel and brings what its parts take until the rocket waits. One rule for every silo, read from the prototype (its fixed recipe, `rocket_parts_required`, energy source, fluid inputs): the base game's, Igrys's glass one, Lignumis's one-way one. What it can't make becomes goals or is asked for; whose rocket it is stays clear. A goal of its own (`goal rocket`) with its own chest; `travel` without a rocket says what one costs and starts it only when asked to. A fluid ingredient (Lignumis's wood pulp) comes with the piped machines of steam science.
0. (open, owner 2026-12-22) **Modular designs that scale.** The owner is making modular production designs (iron plates, circuits...) for the adaptive system to learn from: study each, improve it where it measures better, and use it when that item is asked for.
   - A design is a template by its shape (inputs, outputs, machines a module, where modules join), not by item: the same one serves any recipe that fits it. Its length follows the rate asked for; machines, belts and inserters are the ones the force can make.
   - `belt_line`, the fuel line and the farm line are such modules along a trunk already: one shared piece.
0. (open, owner 2026-12-22) **Outposts over a whole field.** As Mining Patch Planner and P.U.M.P. do for a player: given an area, lay out all of it with the chosen structures and distribution, ore (several rows of drills on merged belts) and fluid (several pumpjacks on one pipe net), as ghosts for robots or built by hand. Today: one or two rows of drills to a chest, one pump a line.
0. (open, owner 2026-12-22) **Quality in the plans.** Rates, reach and layouts count normal quality (`goals_capabilities`), while a placed building takes the quality of the stack held, normal first. Plan with the quality of what is held or asked for, read from the prototypes; let a goal ask for a quality. Goes with *Items of quality* above.
0. (open) **Waits without an end, the two left.** Hand smelting counts the ore in a furnace nothing runs (`autopilot_hand.smelting`) as on its way; the sorting cell's wait for the lightning rod to power its recycler has no limit. Both should ask `smelter.stalled` and the five minutes of `core/smelter.lua`. No case covers its frozen and unconnected answers.
1. (open) **Tools by request for local models.** Compare the [options](plans/tool-groups.md) at 32K and 65K. Ship only if wrong calls fall.
2. (open) **Reply room.** At 32K with thinking on, compare a 4,096-token reply reserve with today's 8,192.
3. (open) **Vehicle setup for `clear`.** Take a tank or spidertron from a chest, place it, fit the grid, load and fuel it.
4. (open) **Split large app files.** `config.rs`, `setup.rs` and `supervisor.rs`.
5. (open, owner 2026-12-20, decided) **Commands.** Game chat: `/ai help`, `/ai world`... (a command word right after `/ai`). The app's chat window: `/help`, `/world`... `/ai <message>` talks to the selected engineer; `/ai @name <message>` to a given one, with Tab completion of the name if the game allows it (it completes player names and command names; check for command arguments), else a unique start of the name (`/ai @Eln`). A command typed in the game shows in the game chat like a message. A message that starts with a command word ("list what you carry") must still reach the engineer: a command is only its exact form (word count and arguments), as `roster.command` does today.
6. (open, owner 2026-12-20) **Engineer color.** Extend `/ai color` to `/ai @name color <color>` and `/color` in the app's chat when those command forms exist.
7. (open, only if a base needs it) **Staged autopilot survey.** Grouping the buildings by type (`core/built.lua`) brought a pass on 3,969 buildings from 24 to 1.9 ms on a realistic mix, and from 56 to 20 ms when nearly all are drills, furnaces and machines. If real bases get near the second, scan about 100 buildings a tick (~1.2 ms) with the unit list, a cursor and the partial result in `storage`; inserters first (belt-fed and hand-fed depend on all of them), the closing passes staged too; decide only when the scan is complete, reading fuel, contents and `.valid` again where it acts; our own builds and removals restart it; callers that can't wait use the last complete one. Not an index kept by events: belts, poles, ore depletion, recipes, wires, goal state and fuel change without one of ours. The work is in every reader of the result, which assumes the entities are valid.

   | Survey pass (ms) | before | after |
   |---|---|---|
   | realistic, 1,024 | 6.0 | 0.42 |
   | realistic, 3,969 | 24.2 | 1.9 |
   | drills and machines, 1,024 | 9.8 | 3.7 |
   | drills and machines, 3,969 | 55.7 | 20.0 |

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

## Combat

- (open, found 2026-12-25) **Under a cease-fire of ours it holds its ground and dies.** Its guns and turrets fire nothing at biters that still attack it (it doesn't use the game's "shoot selected"): three medium biters kill it, standing or going to turrets. It should flee or shelter; `stance` must ask whether its guns fire.
- (open, found 2026-12-25) **`fortify` under a cease-fire of ours** places and loads turrets that won't fire, and `base_attacked` still says to call it.
- (open, found 2026-12-25) **A cease-fire set during a clear** isn't noticed: the turrets are placed and lost.
- (open, found 2026-12-25) **Another player's armed tank or spidertron isn't seen as danger** (`car`, `spider-vehicle` aren't in `enemies.ARMED_TYPES`; only one that is armed and has a driver or a remote counts): it reads safe, and a spidertron has killed the engineer there.
- (open, found 2026-12-25) **Little coal, a near clear.** With 3 coal a clear of nests 60 tiles off is refused that was won before, and one under way turns back at the 20 s fuel reserve.
- (open, found 2026-12-25) **A loose line of biters is one crowd.** 14 biters in a line 9 tiles apart are refused (`TOGETHER`, 10 tiles); they were won before.
- (open, found 2026-12-25) **A second gun's shell isn't counted** once its flare is taken away: `fired_on` looks only as far as the nearest gun's distance to the flare.
- (open, found 2026-12-25) **Set down near another force's guns on ground nobody has seen, it walks in.** The walk's first look only counts guns on charted ground, and a body put there by the mod itself (a stuck engineer moved) hasn't charted yet: chart round it before that look.
- (open, found 2026-12-25) **A long row of guns is refused, not gone round.** 13 guns over 72 tiles: every walk past them is refused; the engineer lives but can't come home from beyond them.
- (open, found 2026-12-25) **A reload can still arrive at turrets that fell on the way.** `reload_safety.ask` counts the turrets as loaded, but they are empty during the walk: 8 medium biters at four turrets 50 tiles off, the engineer lived about half the time (one that stays home lives). The walk's time against the turrets' life is the missing sum.
- (open, found 2026-12-25) **A passenger with no driver** isn't seen as somebody in a vehicle, so a remote moves it with them in it.
- (open) **Long walks through a night of lightning.** With no rod and nothing over it, three bolts in three seconds kill. The corpse trip now waits for dawn (`lightning.waits_for_dawn`); keep-busy's other trips (fetching stock, upkeep) don't: they are steps inside many job kinds, with no one place where a job's way is known before it starts. Hold those there once jobs say where they go; never the player's asks or a goal's own work.
- (open) **Tank routes.** Tanks can come within two tiles of nests and hit friendly buildings. Plan waypoints around the group at a speed that allows the turns.
- (tried and dropped: the tank circled out of gun range and lost) Penalize headings near nests.
- (tried and dropped: safe, but fights took twice as long) Look a turning circle ahead in combat.
- (open) Spread large `fortify` plans over ticks. Radius 40 with three layers on cluttered ground took about 31 ms in one tick.
- (open) **Fast guns.** `defense_volley` offers one flare per gun every 30 ticks. Allow for higher researched shooting speeds.
- (open) **Wide blasts.** The volley already skips targets covered by shells in flight. Also aim between nests, account for overlapping blasts in the same pass and carry shells by area. Save expensive shells for large groups.
- (open) **Gun count.** It brings one gun when none reaches. Choose the fewest that finish before waves add up, using blast, damage and shooting speed. Size the guard for that time. Compare 1, 2 and 4 guns with and without research on the 40-nest scene (`CASE=artyhold VA=gun`).
- (tried and dropped: no gain over 36 A/B runs) Extra guard ammo after shelling (`SHELLING_WAVES`). More turrets helped instead.
- (open) **After shelling.** Check `outmatched` before `clear_job` sends `stages.hunt` outside turret cover. Once in about 50 runs it walked 50 tiles out and died to 17 small biters. Wait under cover or report survivors.
- (open) Continue turret creep with spares when all deployed turrets are destroyed.
- (blocked on the game API) Empty cars and tanks can't fire by remote. `shooting_state` needs a character and their guns don't fire on their own (`defense`, `CASE=remote-engine`).
- (measured, left as it is) **One `arm` a minute can cost about 5 ms in one tick** when nothing is within 150 tiles: the search for the nearest group within 800 (2.2 ms, then remembered for a minute) on top of the arming itself (3.1 ms at the minimum on the owner's game, 226 mods).
- (designed, not built) **`defense arm` with `upgrade=true`**: the best kit that can be had now (armor, guns, ammo, grid, robots, repair, healing, spare turrets), found by a small model from "upgrade your kit" or "equip yourself better"; plain `arm` stays cheap and says in one line that an upgrade exists.
  - One job: take from the chests first, then craft ingredients-first in one queue, put on, stow what was replaced; it only plans (`combat/arm_upgrade.lua`), and takes and crafts through `craft_gather` and `crafts`.
  - Takes only what the engineer may and respects what builds and goals set aside; what is unfinished stays in the pack; under attack it is set aside once and resumes.
  - Before starting, one line says what it makes and uses and how long; it asks nothing it can decide. It ends saying what changed and what is missing, and why.
  - Never a worse swap by the numbers `arm` uses; quality counts; equipment fitted in a grid is not lost when the armor changes. The grid comes from `plan_grid`.
- (open) **A second roboport.** Both robot limits and charging pads add up: fit as many as the robots kept and the grid's power call for, after measuring in game what two add. Extra generators only if something draws more than there is.
- (open) Test water-only vehicles and forward-only guns.
- (open) Feed turrets by belt or inserter. Run trains with artillery wagons, not just fire guns already in range.
- (open) Test clearing nests beyond Nauvis, Lignumis and Gleba.

## Players and memory

- (open) **Overlapping requests.** The mod keeps the turn's asker, but the app can pass a new guest message to the model in the owner's running turn. In a mixed batch the app prioritizes the owner's words while the mod uses the first guest's permissions. Match the request, permissions and points across both sides.
- (planned) **Whose request is this.** The asker travels with each request, job, task and goal instead of being worked out on both sides; it closes the lines around this one for every right, not only cheats (held by the app since 0.2.81). [Plan](plans/whose-request.md).
- (open) **Older save, waiting guest.** A save loaded while the app still holds a guest's message may not have that guest bound, so the turn can run with the owner's rights (`runner/tick.rs` `guest_waits`, `core/access.lua` `bind_speaker`).
- (open) **Silent coding CLI turn.** One that starts a job without a word leaves its input last in the conversation: a guest's counts as unanswered, and the owner's next turn has the guest's rights once (`agent.rs` `guest_unanswered`, `agent/cli_turn.rs`).
- (open, owner 2026-12-25, after 0.3.0) **The engineer reorders its own queue.** The chat window can move a task (`tasks.act`: `up`, `down`, `now`), the engineer's `queue` tool can't: asked "do that first" it has to cancel and add again. Give the tool the same actions, with the player who asked checked as for cancel.
- (open) Offer standing orders to replace destroyed chests, as for vehicles.
- (open, found 2026-12-25) **Its own chest beside its gear.** A chest an engineer built itself in the row of its kit chest stays open to the other engineers: closing it would also close its mall's and storage chests that touch the row.
- (blocked on the owner's game) Try travel with a player aboard, modded platforms and following a player onto a ship.
- (blocked on the owner's game) Lignumis's rocket with real players: a player launching their own after the engineer has used one, and a first arrival that sets Nauvis up.
- (blocked on the owner's game) Check the in-game engineer picker and model lists and the desktop engineer rows with real players.

## App

- A Responses API adapter for OpenAI's own API: `gpt-6.1-*` and `gpt-6-astra` take no tool calls over Chat Completions, and `gpt-5.x`/`gpt-6` only without reasoning.
- (done for 0.2.81, owner 2026-12-23) **A person's turn never ends in silence.** After tools with no words and nothing started (job or goal), the model is asked once more with no tool to call, else the app says one line itself; the log says how each turn ended and that it was stopped. Open: the mod's `stop` event should carry who stopped and how (`{by, via}`), which the app already logs.
- (blocked until 0.2.80 is published) Try a signed self-update from 0.2.79.
- (open) **Turn end for `craft`.** The app's one-job guard doesn't recognize a fetch-and-craft job. A craft queued directly from inventory still needs no job.
- (open) A new message still waits for a silent coding CLI's turn to end. Stop cuts it short. Review the [silence limits](coding-clis.md) in play.
- (open) Move argument checks, event texts, turn policy and the prompt to the mod as in [minimal relay](minimal-relay.md).
- (blocked on a Mac for testing) No macOS build yet.

## Engine API still done by hand

- (open) Check recipe yields against `get_product_amount` and hand-crafting limits against `get_hand_crafting_disabled_for_recipe`.
- (open) Check placement against `can_fast_replace` and `LuaSurface.ignore_surface_conditions`.
- (open) Compare `knowledge/plan.lua`'s once-per-load product index with engine recipe filters on a big mod pack.

## Tests

- (open) **Milestones with a local model alone.** First pack reached on Lignumis and Nauvis, 1 of 2 runs on Obsidiax, not on Fulgora. Then reach the second pack and a rocket.
- (open) **`planets/replan` on Obsidiax is flaky** (2026-12-21: failed 2 of 4 runs on the same code, BLOCKED on NEEDS_IMPORT coal and NO_SOURCE copper after `obsidiax-welcome`). Inspect a failed world in `.local/failed-saves/` and fix the engineer's start inventory in the test.
- (open) Check sensitivity to host load in `fluid-lines` (1.5 ms limit) and `defense` (`CASE=vehammo VA=wide-tank` and `CASE=fights`).
