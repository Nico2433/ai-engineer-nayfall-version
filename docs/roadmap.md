# Roadmap

What is open, checked against the code on 2026-12-20 (0.2.80). Each open item says its state: `open`, `in progress` (and where), `blocked` (on what) or `tried and dropped`. What the coming release finished is under *Done in*, emptied once it is published; the detail is in the [changelog](../mod/changelog.txt) and the codemaps; what was decided, in [decisions.md](decisions.md). The owner's aim: a small local model that plays by itself like another player, on any planet and mod pack, alone or in a group.

Before every release: the steps of [release.md](release.md#before-the-final-tests-of-every-release).

## Done in 0.2.80 (not published yet)

- Travel by rocket and ship with a player's limits; its own ship, home and memory per planet.
- Blueprints from its pack, its chests and both libraries.
- Multiplayer: whoever may talk to it may stop it and set its chests, vehicles, places and standing orders.
- Several chests per role; any remotely drivable vehicle comes when called.
- Clear on foot when it can win; pings it understands.
- Artillery: volleys at whole nest groups, turrets and walls first (as many as the shelled nests can send), the gun fed again after a failed walk; fortified artillery.
- Fortify sized by the expected attack; repairs after an attack.
- Furnaces whose recipe must be set (Krastorio 2); keep-busy starts with the science it can make.
- Frozen planets; long conversations summarized for local models.
- Keep-busy no longer freezes the game with big mod packs (planner kept looped answers, passed over losing recipes).

## Next, after 0.2.80

1. (`open`, waits on an eval) **Tools chosen by the request**, for local models: the plan is [plans/tool-groups.md](plans/tool-groups.md). Built only if an eval at 32K and 65K of context shows fewer wrong calls.
2. (`open`) **Reply room for local models:** measure keeping 4096 tokens for the answer instead of 8192 at 32K, which leaves more for the conversation.
3. (`open`) **`clear` fits out a vehicle by itself:** takes a tank or spidertron from a chest, places it, fills grid, guns and fuel, and goes.
4. (`open`) **Split the app's largest files** (`agent.rs`, `runner.rs`, `config.rs`, `setup.rs`, `supervisor.rs`).

## Production

- (`open`, seen in 0.2.78 too) The mall on the bus sometimes doesn't finish in 25 game minutes (test `bus`; 8 when it goes well, in 0.2.78 too): it waits for iron gears while the gear goal measures 1/s. Find who takes them.
- (`open`) **Scale and layout** (owner): more furnaces and labs where one is the bottleneck, also on Lignumis; one producer shared between the consumers its rate covers, in columns, instead of a furnace per assembler.
- (`open`) **Belts:** separate belts when one lane can't carry ore or fuel (today it declines and says the limit); `mine_patch` delivering to a given machine or belt instead of a new chest.
- (`open`) **Fluids:** several pumpjacks for one line, tanks, startup stock, Aquilo's brine and heated wells, Fulgora's cracking, piped steam machines (Lignumis). Beacons.
- (`open`) **Keep-busy off Nauvis** stops after the first packs; on Nauvis, after green science. Planet advice by hand for Vulcanus, Fulgora, Gleba, Aquilo and Lignumis.
- (`open`) **Wood on Lignumis-like starts** takes about 13 game minutes by hand: a tree farm earlier.
- (`open`, reported by the owner on 2026-12-20, not looked at yet) Frame and update rate drop while keep-busy searches (for sources, sites, layouts) in the owner's 226-mod game: measure which searches cost the most per tick there, then spread or cache them.
- (`open`) **Hand-smelt ore it carries** when no drill pair can be built.
- (`open`) **Imports** for what it decides by itself; the owner's own goals don't ask yet.
- (`open`) A goal asked for at a place the owner pointed at, but called without x, y, takes the nearest one (seen with a farm's tower): the request's points could fill in.
- (`open`) **Blueprints:** save its own lines as blueprints.
- (`open`) **Planner:** a `calc` tool and a tab in the window.
- (`open`) Automatic heat-pipe networks for cold planets.

## Combat

- (`open`; two fixes tried and dropped in 0.2.80) **A tank comes too close to nests** (down to about 2 tiles in some runs) and can hit own buildings. Tried and dropped in 0.2.80: penalties on headings (it circled out of its gun's range and lost), and looking a turning circle ahead (safe, but fights twice as long, so the base paid). It steers by headings; what is missing is a route of waypoints round the group at a speed that can take the turns.
- (`open`) Planning a big `fortify` (radius 40, three layers, cluttered ground) takes about 31 ms in one tick, once per call: spread it over ticks.
- (`open`) Aimed artillery gives each gun one target every half second at most (`PASS_EVERY` in `defense_volley`): with many levels of shooting speed the gun could fire faster. Give it as many flares as it can fire in a pass.
- (`open`) Artillery with a wide blast (a mod's nuclear or antimatter shells), asked by the owner: the fewest shells that cover the most nests. Today it aims at the nest with the most others in its blast; it should also aim between nests, count what earlier shells already cover, carry shells by area and not one per nest, and keep the costly ones for big groups.
- (`open`) How many guns to put up, asked by the owner: nests keep sending biters until they fall, so a faster volley means fewer waves. Today it brings one gun, whatever the base. Reckon how long the volley lasts (shells needed, by the researched damage and the blast of the shell, over the researched shooting speed times the guns) and choose the fewest guns that end it before the waves add up: one with much shooting speed or a nuclear shell, several without. Then size the turrets for the waves of that time: too few guns on hand means more turrets, or saying so before firing. Do it with the two above (they share the sum), and measure it on the 40-nest scene (`CASE=artyhold VA=gun`) with 1, 2 and 4 guns, with and without the research.
- (`open`) After a clear by artillery it hunts the loose units on foot (`stages.hunt` in `clear_job`) without reckoning whether it can take them all together: once in about fifty runs of the 40-nest scene it walked 50 tiles out of its ring of turrets and died, without armor, to 17 small biters. Ask `outmatched` before going out, and wait among the loaded turrets, or say how many are left. (The hunt is the same as in 0.2.79.)
- (`open`; the freeze is fixed in 0.2.80, the pause is left) A goal's plan runs in one tick: with the owner's 226 mods (Krastorio 2) the first one after a research still holds the game about 2.5 s (`goals_graph` `choose`, most of it uniting research lists in `merge` and `tech_path`). Spread it over ticks like the layout searches (`advance` with a budget), or keep research as counts until the plan is chosen. Measure on a copy of that save (keep-busy after wood science on Lignumis).
- (`open`) `clear` by turret creep stops when every turret it put down is destroyed, with more in the pack.
- (`open`) Remote-driven vehicles don't use their weapons. Water-only vehicles (the ironclad) and forward-only guns are untested.
- (`open`) Turrets fed by belts or inserters; artillery wagons and trains.
- (`open`) Clearing nests beyond Nauvis, Lignumis and Gleba isn't tested.

## Players and memory

- (`open`) Who asked is told by the newest chat message, not by the turn being answered: what a guest asked right before the owner spoke may be kept as the owner's. The app would have to send the message each turn answers with every call.
- (`open`) A standing order to replace a destroyed vehicle exists; the same for chests doesn't.
- (`open`, needs the owner's game) Not tried: travelling with a real player aboard, modded platforms, following somebody onto a ship.
- (`open`, needs the owner's game) To look at in a real game: the window's engineer picker and model lists, the desktop app's engineer rows (checked by stand-ins only).

## App

- (`blocked` until 0.2.80 is published) A real self-update hasn't run yet: 0.2.79 is the first version that can, to 0.2.80.
- (`open`) A message sent while a coding CLI's turn shows nothing waits until it ends: 4 minutes of silence at most, 6 with a local server (Stop cuts it at once). The limits are estimates.
- (`open`, planned) [minimal-relay.md](minimal-relay.md): validation, event texts, turn policy and prompt are still in the app.
- (`open`, no Mac to test on) macOS: no build, never tested.

## Engine API still done by hand

From the audit of the 2.1 API: recipe yields (`get_product_amount`), recipes that can't be hand-crafted (`get_hand_crafting_disabled_for_recipe`), `can_fast_replace`, `LuaSurface.ignore_surface_conditions`, and an index of recipes by product built once per load (measure with a big mod pack first).

## Tests

- (`open`, partly reached) **Milestones:** the engineer alone with a local model reaches each planet's first science pack (passed on Lignumis and Nauvis, 1 of 2 on Obsidiax, not on Fulgora), then the second, then a rocket.
- (`open`) Several runs per eval case, to tell chance from a change.
- (`open`) Sensitive to a busy PC: `fluid-lines` (the 1.5 ms limit), `defense` `wide-tank` and `fights`.
