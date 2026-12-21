# Roadmap

The owner's aim: a small local model that plays like another player, on any planet and mod pack, alone or in a group. The way there (owner, 2026-12-20): perfect autopilot's automation first, then reuse its systems and functions as the agent's tools, so what the model asks for runs on the same tested code. Checked against 0.2.80 on 2026-12-20. See [decisions](decisions.md) for settled choices and [release](release.md#before-the-final-tests-of-every-release) for the review steps.

## Done in 0.2.80 (not published yet)

Details for players: [changelog](../mod/changelog.txt).

- Rocket and pod travel, with only worn armor and guns.
- A remembered ship, temporary stops and schedule restoration.
- Home, building plans and defense sites per planet; memory lists other planets separately.
- Blueprints from inventories, chests, books and the shared and asker's libraries.
- Guest access to Stop, trips, pickups and memory, with owner notices and a filtered standing order list.
- Several named chests per role, better gear collection and storage, and notices for lost chests.
- Pings and map links identified by what's there; fewer mix-ups between supplies and targets.
- Arming fills spare gun slots and explains the choices; `pick_up` protects player chests by default.
- Fights on foot with a survival estimate and clearer reasons for refusing a fight.
- Remote driving by vehicle prototype, not just for spidertrons.
- Vehicle ammo by range and blast risk; spidertron targeting restored after use.
- Artillery volleys for whole groups, including `clear`, with gun modes restored and retries on blocked reloads.
- A guard sized for the shelled nests and an option to fortify a loaded artillery gun.
- Turret coverage and wall thickness by expected attack, walls around obstacles and checks for gaps.
- Repairs near home after attacks; distant drives and clears held back during an attack.
- Furnace recipes set for hand feeding, drill pairs and lines, including Krastorio 2.
- Keep-busy picks a science pack it can make; labs checked by energy source.
- Cold sites checked for freezing and heat before building.
- Recipe loops in big mod packs no longer freeze the game while planning a goal.
- Long conversations summarized in batches; stale observations shortened during long turns.
- Local context warnings and matching context and reply limits for OpenCode.
- Saved model settings and replaced keys picked up between turns.
- Turn stamps keep conversations in step with older and newer saves.
- Coding CLI silence logged and cut short; missing mod reported in any game language.
- Travel and cold suites, a tool catalog snapshot and tests with `RECIPE_FURNACES=1`.
- App smoke checks for re-pairing, live settings and older saves; repeatable evals and a memory tier.
- `check` verifies codemap rows and links; release scripts check the exact set of downloads.

## Found in the owner's game on 2026-12-20 (Lignumis, 226 mods, Codex gpt-6-luna)

Evidence: the app log of that day, 19:40-20:55. Fixer lanes were started and stopped for the weekly quota; their partial diff is in `.local/partial-fixes-2026-12-20.patch` (unchecked).

1. (open) **Codex lock-down.** After a chat clear Codex started its own `exec`; the app's guard stopped it, but the launch must not offer it (`engineer-core/src/cli`).
2. (open) **Off-planet need stalls autopilot.** It waited for 10 xy-golden-research-data from Frozeta for golden-science-pack and did nothing else; "skip it" can't be done. A need from another planet must not block other work, and a cancelled goal must stay cancelled.
3. (open) **Build site for a goal.** `NO_PLACEMENT: no clear 7x24 area near home` with no way to name a site; `goal` x/y is read as a tower position. A blocked goal can't be resumed.
4. (open) **Tree farm plant choice.** A tower on Lignumis asked for wood looked for mushell cells; it must pick a plant the tower's cells accept.
5. (open) **`memory chest` at a ping.** A ping that covers 10 chests is refused for not being exactly on one; take the chests the ping covers.
6. (open) **Labs and furnaces run dry.** Asked four times to keep them fed, it fed them once each time; find why the build-order steps didn't keep them supplied. A request to *keep* something fed has to become a standing order (it ran once, as an `insert` or `steps`), and it has to cover all of them: at 20:36 it fed one lab, said the other "may still need packs" and fed it only when the owner said "there is another lab". Decide how "the labs" (or a ping) is resolved to every matching machine: all of the engineer's and the force's labs within reach of home or of the ping, listed by a tool so the model doesn't guess one position at a time.
7. (open) **Hand-mines peat beside a peat production.** After the owner saved their peat chests as the place "peat production" (20:51), autopilot still mined peat by hand for fuel (21:14). Likely causes, to confirm (the map setting *Take from the force's production* was on): the fuel path in `autopilot_upkeep` (`feeder_fuel`, `autopilot_sources.from_chests`, then `mine`) never asks `base_supply`, unlike `autopilot_acquire.get_items`; `from_chests` only looks at the engineer's own built chests (`rec.built`); and `base_supply` counts only chests an inserter fills, so a drill dropping straight into a chest (a usual peat production) isn't a source. Nothing in autopilot reads saved places or memory chests. Fix: the fuel path goes through the same acquisition as other items (own stock, then the force's production when the setting is on), `base_supply` counts drill-fed chests, and the chests the owner gave it (memory roles, a saved place) come before mining by hand.
8. (open) **Items of quality.** The owner reports trouble with quality items, e.g. placing quality buildings; no case in the app log yet (ask for one). Audit every path that counts, takes, crafts, inserts or places an item by name only (`get_item_count(name)`, `remove_item{name=...}`, chest takes, `steps`, blueprints, kit and fuel) against `build_site.create`, which already keeps the held stack's quality; add a game test that places, stores and takes back an uncommon building.
9. (open) **Cuts the trees of agricultural towers by hand.** In autopilot, "getting wood" (`autopilot_acquire`, `mine("wood")`) mines planted trees (type `plant`) in towers' fields, the owner's included: nothing in the mine path (`knowledge/sources.lua`, `job/kind_mine*`) leaves out a tower's cells. Same family as item 7: a tower's harvest is production. Fix: never hand-mine a plant inside any tower's field (its owner harvests it); take wood from towers' output and the chests they fill (through `base_supply` when the setting is on, and the engineer's own towers always) before cutting wild trees.
   *Plan for 6, 7, 9, 10, 11 and 13 (oracle, 2026-12-21): [plans/supply-and-crafts.md](plans/supply-and-crafts.md).* Earlier sketch: one owner answers "where can I get X near here": `base_supply`'s index, grown to three tiers taken in order: (1) the engineer's own buildings; (2) what the owner gave it, always, whatever the setting says: memory chests of every role and every chest and output inside a saved place; (3) the force's production when the setting is on. Sources added: drill-fed chests, agricultural towers' output and the chests they fill. Indexed by what they hold, not by a role per item. Every acquisition (fuel, wood, items, science) asks this one index; mining by hand only after. It stays incremental and cached (cells per tick, TTL) and is kept fresh by build and mine events, so it adds no lag.
10. (open) **"I can't" instead of trying (22:46-22:48).** Mostly the tools, partly the model: `craft` doesn't gather what's missing, so "craft wood armor" was answered "short 20 wood" (also the tower at 20:40); when the owner said "gather it", the 20 wood it took was used by autopilot ("feeding the wood-science-pack machines") before the craft: what is fetched for a request must be held for it. Also check whether `defense arm` considers every craftable armor (it said light armor isn't researched while wood armor was craftable) and why at 22:09 it took packs from a lab built where the science chest it remembered was, then asked for the chest's position instead of looking. To tell model from tools: replay the same requests with another model.
11. (open) **Fetched wood eaten before the craft, five times (22:47-22:54), autopilot off.** Each `take` of 20 wood said done (once "from":"belts"), each `craft wood-armor` then failed with the wood gone; the owner saw it crafting ammo, and `stop crafting` didn't keep it from coming back. The kit view said `wood 0/38 (raw material)` missing: likely the idle kit pass (`kit_stock`, "from spare materials") crafts its ammo stock from the wood just fetched, with autopilot off too. Fix with item 10: what is fetched for a request is held for it; the kit's idle crafting never uses materials of a running request and respects `stop`; `craft` gathers what's missing itself. Confirmed by the observe snapshots: wood 298 -> 218 -> 38 while wood-darts-magazine 496 -> 536 -> 625, with one craft always queued: its ammo stock was crafted from the fetched wood. Not the arm tool and not a kit target (the kit wants ~10 per turret, two stacks per gun): 625 darts is a runaway. Likely loop, to confirm: turret upkeep (`defense_upkeep.lua:124-158`) finds a turret low, `arms.pick` finds no held ammo it would load, `arms.craftable` says darts can be made, so it crafts 20 and comes back next round to the same answer, forever. `pick` and `craftable` must agree (one owner), and a craft that doesn't raise what `pick` sees must stop. The app didn't keep the `craft` results in the conversation file, so the exact failure text is unknown: log tool results.
12. (open) **`mine` reports one product only (23:05-23:06).** Mining gold-stromatolite answered `{"mined":10,"item":"moist-stromatolite-remnant"}` three times, so the model told the owner it got no gold; the inventory shows gold-ore 121 -> 128 and seeds too. The result must list every product gained (inventory before/after), and `find`/`mine` should say which minable gives the asked item and how often. The owner also asked to spare the plants near agricultural towers: `mine` can't exclude an area (see item 9; it should skip towers' fields by itself).
13. (open) **One owner for the crafting queue.** Seven places start hand crafts on their own (`kind_craft`, `tools_recipes`, `autopilot_acquire`, `jobs_policy`, `defense_ammo`, `storm`, `engineer_care`, which also names `light-armor`: a name list to remove); `stop crafting` empties the queue (`tools_action.lua:28`) but keeps no memory, so the turret upkeep queued darts again each round (the owner stopped it three times, 22:51-22:58). One module queues every craft with who asked (a request, the kit, turret upkeep, autopilot), reserves its materials, lets the model list the queue and cancel one item or all, and after `stop` keeps the automatic crafts off until a request or autopilot resumes them. Do it with the supply index of item 7 and the fix of item 11.
14. (open) **Item names left in the logic** (found 2026-12-21; the light-armor one is gone). Each needs a choice from prototypes or a note why it stays: `defense_arm.lua:229` submachine-gun, `:296` light-armor in a message; `engineer_body.lua:115-116` pistol and firearm-magazine at spawn; `deaths.lua:40,91` pistol; `engineer_care.lua:62` raw-fish; `engineer_kit.lua:101,111,122`, `kind_insert.lua:45,47`, `plan.lua:461`, `world_text.lua:143` wood/coal; `jobs_making.lua:227,304`, `jobs_place_spot.lua:239,349,353`, `jobs_policy.lua:48` furnaces, chests, starter drill; `plan.lua:327` plates; `power.lua` offshore-pump, boiler, steam-engine; `world_facts.lua:412` VANILLA; `bus.lua:24-36` belts, poles, chests, plates. `core/names.lua` aliases are data for players. `auto/` wasn't searched yet.

## Next, after 0.2.80

1. (open) **Tools by request for local models.** Compare the [options](plans/tool-groups.md) at 32K and 65K. Ship only if wrong calls fall.
2. (open) **Reply room.** At 32K with thinking on, compare a 4,096-token reply reserve with today's 8,192.
3. (open) **Vehicle setup for `clear`.** Take a tank or spidertron from a chest, place it, fit the grid, load and fuel it.
4. (open) **Split large app files.** More of `agent.rs`, plus `runner.rs`, `config.rs`, `setup.rs` and `supervisor.rs`.
5. (open, owner 2026-12-20, decided) **Commands.** Game chat: `/ai help`, `/ai world`... (a command word right after `/ai`). The app's chat window: `/help`, `/world`... `/ai <message>` talks to the selected engineer; `/ai @name <message>` to a given one, with Tab completion of the name if the game allows it (it completes player names and command names; check for command arguments), else a unique start of the name (`/ai @Eln`). A command typed in the game shows in the game chat like a message. A message that starts with a command word ("list what you carry") must still reach the engineer: a command is only its exact form (word count and arguments), as `roster.command` does today.
6. (open, owner 2026-12-20) **Engineer color.** `/ai color <color>` (and `/color` in the app's chat) for the selected engineer, `/ai @name color <color>` for another; the owner only. Same colors as the game's `/color` (names and `r g b [a]`). Today the body's color is set once when it is made (`engineer_body.new_body`): keep it in the engineer's record so a new body (respawn, travel) gets it back.

## Production

- (open) **Bus mall.** In `bus` it sometimes waits over 25 game minutes for gears despite the gear goal measuring 1/s. It can finish in 8 minutes. Both happened in 0.2.78 too. Find who takes the gears.
- (open, owner priority 2026-12-20) **Scale and layout.** Add furnaces and labs at bottlenecks, including on Lignumis. Share a producer across the consumers its rate covers. Seen in the owner's game: autopilot built another wood-lab (22:00) instead of feeding the labs already there; "4x the wood science" planned a whole new 7x24 block instead of adding machines to the existing one. The mod already sizes a new block by rates (`lines.lua`, `cells_build.lua`: machines from crafting speed and recipe time), but each goal builds its own: grow an existing block (more machines on the same inputs) before a new one, and size shared producers by the summed demand of their consumers (one furnace for several assemblers, as a ratio calculator would). Use the force's existing labs and machines (with item 7's supply index) before placing new ones.
- (open) **Belts.** Split ore and fuel onto separate belts when one lane is too slow. Let `mine_patch` feed a given machine or belt instead of a new chest.
- (open) **Fluids.** Several pumpjacks per line, tanks, startup stock, Aquilo's brine and heated wells, Fulgora's cracking and piped steam for machines on Lignumis.
- (open) Use beacons in production layouts.
- (open) **Keep-busy.** Go past green science on Nauvis and the first packs elsewhere. Add planet advice for Vulcanus, Fulgora, Gleba, Aquilo and Lignumis.
- (open) Start a tree farm earlier on Lignumis-like starts. Gathering wood by hand takes about 13 game minutes.
- (open, owner priority 2026-12-20, with the next item) **Search cost.** The owner feels lag while autopilot works and researches. Measure the frame and update rate drops during keep-busy in the owner's 226-mod game. Spread or cache the costly source, site and layout searches.
- (open) **First plan after research.** It can still take 2.5 s in one tick after wood science on Lignumis with those mods. Measure `goals_graph.choose`, especially `merge` and `tech_path`, on a copy of that save. Budget the work over ticks or defer merging research lists. Both are measured on a copy of the owner's save with the 226 mods linked (`verify2/.local/hang`: `run.sh`, `redeploy.sh instr` for per-line counters and long-tick logs).
- (open, last resort, owner 2026-12-20) **Heavy searches done in the app.** Only if the two items above can't be made light enough inside the mod and still hurt the game: let the app compute a heavy search (sites, layouts, the research plan) and send back the answer through RCON, applied by the mod. It reopens [the mod owns the logic](decisions.md) and needs an A/B test first. Open questions: the mod must still work without it (fall back to the in-mod search), how much world data crosses RCON, the answer going stale while it's computed, and multiplayer (only the host's app answers; the mod applies it so every client stays in sync).
- (open) Hand-feed carried ore even when there's no site for a drill pair and no spare furnace.
- (open) **Imports.** Blocked goals report `ask_owner`. Give player-requested goals the same follow-up on delivery as keep-busy.
- (open) Use the request's point when `goal` omits `x,y`, rather than picking a nearby site such as the wrong farm tower.
- (open) Save the engineer's own lines as blueprints.
- (open) Add a `calc` tool and a planner tab in the window.
- (open) Build heat-pipe networks on cold planets.

## Combat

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
- (open) Test water-only vehicles and forward-only guns.
- (open) Feed turrets by belt or inserter. Run trains with artillery wagons, not just fire guns already in range.
- (open) Test clearing nests beyond Nauvis, Lignumis and Gleba.

## Players and memory

- (open) **Who asked.** Queued tasks keep their asker. Other calls use the latest speaker, so a guest's request may count as the owner's if the owner speaks next. Tie calls to the message being answered.
- (open) Limit `marks.current` to the asker's valid pings, as `marks.recalled` already does.
- (open) Check guest access before automatic vehicle replacement. `memory.replacing` still returns pending orders hidden from the turn index.
- (open) Offer standing orders to replace destroyed chests, as for vehicles.
- (blocked on the owner's game) Try travel with a player aboard, modded platforms and following a player onto a ship.
- (blocked on the owner's game) Check the in-game engineer picker and model lists and the desktop engineer rows with real players.

## App

- (blocked until 0.2.80 is published) Try a signed self-update from 0.2.79.
- (in progress, branch fix-080: `job_actions`, `Catalog::is_job`) **Turn end for mixed tools.** `blueprint` and `defense` can start jobs without the catalog's `job` flag. The app doesn't apply its usual one-job guard to those calls.
- (open) A new message still waits for a silent coding CLI's turn to end. Stop cuts it short. Review the [silence limits](coding-clis.md) in play.
- (open) Move argument checks, event texts, turn policy and the prompt to the mod as in [minimal relay](minimal-relay.md).
- (blocked on a Mac for testing) No macOS build yet.

## Engine API still done by hand

- (open) Check recipe yields against `get_product_amount` and hand-crafting limits against `get_hand_crafting_disabled_for_recipe`.
- (open) Check placement against `can_fast_replace` and `LuaSurface.ignore_surface_conditions`.
- (open) Compare `knowledge/plan.lua`'s once-per-load product index with engine recipe filters on a big mod pack.

## Tests

- (open) **Milestones with a local model alone.** First pack reached on Lignumis and Nauvis, 1 of 2 runs on Obsidiax, not on Fulgora. Then reach the second pack and a rocket.
- (open) Check sensitivity to host load in `fluid-lines` (1.5 ms limit) and `defense` (`CASE=vehammo VA=wide-tank` and `CASE=fights`).
