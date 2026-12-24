# Decisions

What is settled today and why, by theme. Read it before reopening a choice. A decision that replaces another takes its place here; the old text is in git. Each has the date it was made; "(owner)" marks the owner's own.

## What the engineer is

- **It does what a player's character does, through the game's own actions** (owner, 2026-12-18): walking, mining, crafting, build checks, shooting, stack transfers. A scripted shortcut stays only where the API has no such action for a character without a player, or where it was measured clearly better, with a comment saying which; its result says so (`util.by_script`). Known ones: building (one builder, `job/build_site.lua`, which also runs the hooks a player's build triggers) and repair packs (`repair_state` does nothing without a player; the script restores at the pack's repair speed). Capsules are thrown with `use_capsule`, with the mod's own cooldown and range check, since the game keeps neither for a character.
- **Robots get only what they can finish** (2026-12-22): ghosts are left to construction robots when a network (busy robots count) covers them and holds their items, or a robot is already on its way; a personal roboport is judged by its owner's charge and inventory. The engineer builds what they lack and hands over the rest.
- **The game's API first** (owner, 2026-12-02): engine filters, native transfers, events, fluid segments, electric networks, instead of hand-made scans and caches. When a native call and a cache compete, both are measured.
- **One owner per helper, rule and list** (owner, 2026-12-18): two copies that differ are resolved to one behaviour, the one that is right for a player.
- **A clean-up after every test build** (owner, 2026-12-23): all of that build's work is gone through so that each engine keeps one owner; the documenter checks once more before a release ([release.md](release.md)).
- **General logic; what a planet mod needs goes into a pack** (2026-11-29). Everything comes from the loaded prototypes and the map. What can't be derived (tips for a mod that ships none, integration code) lives in `mod/scripts/compat/`, loads only with its mod, and that mod is an optional dependency.
- **Plan for the current planet** (owner, 2026-11-29). Small models follow whatever is in front of them. Keep local advice and production separate from imports, travel destinations and memory entries on other planets.
- **An import is asked for, never counted as a supply.**
- **One queue for every hand craft, the urgent first** (owner, 2026-12-21): `job/crafts.lua` orders them by survival care, turret and repair upkeep, the asked-for craft, autopilot, then the kit. Only care and upkeep interrupt a craft that runs, which carries on afterwards, and only when what the game gives back fits in the inventory (with no room it spills it on the ground). The asked-for craft goes before what waits. The rules of what can be crafted by hand are in `core/handcraft.lua`; `check` refuses the game's crafting calls elsewhere.
- **The mod owns the logic, the app relays** (2026-11-28): Lua has no network, so an outside process is unavoidable, and it stays as dumb as possible. What is still in the app: [minimal-relay.md](minimal-relay.md).
- **A small local model is the target** (owner, 2026-11-30): every feature must work with a 9B model; a bigger one just does better.
- **One adaptive system on every planet** (owner, 2026-12-22): what is planned from the game's own recipes, technologies and map prevails over any preset order. The fixed opening keep-busy follows on Nauvis comes from the original mod. Since 0.2.80 it is for a start only: in a base without the opening's own ore lines, once a technology that takes two packs is researched, or where something the opening needs can't be had, the general route runs (measured on two copies of the owner's saves over 60 game minutes: 5 technologies against none, 4 against 3). Where its lines stand the opening goes on: from nothing it did better (30 technologies against 26 at game minute 204, one run each). The opening is to be retired after 0.2.80, once the general route also does at least as well from nothing ([roadmap](roadmap.md#next-after-0280)). New work goes into the general route, never into the fixed one.
- **On most planets the simplest default is a main bus** (owner, 2026-12-23): it is what keep-busy should set up where nothing speaks against it. Where space or something else rules it out, the logistic network. Not built; [how it could choose](plans/bus-blocks.md#later-keep-busy-chooses-a-bus).
- **A branch of the bus sustains itself or adds to it** (owner, 2026-12-23): it makes its own parts from base plates, or it puts an intermediate (steel, gears) on the bus as one more line instead of each branch making its own.

## Who may do what

- **The same access rules for every model** (2026-11-28). The owner always has access. The blacklist denies anyone else, even if assigned. Assignment works even under Owner only (the default). The map can also allow a whitelist or everyone. The owner pays for all messages on a paid model.
- **Whoever may talk to the engineer may also** stop it, direct a pickup, send it on a trip and set or forget chests, vehicles, places, its ship and standing orders (owner, 2026-12-19). The owner gets notices for stops, trips and memory changes. Guests share three order slots per engineer. The owner's orders take priority. Removing access hides a guest's orders from the turn index without deleting them.
- **Stop holds automatic crafts, not survival** (owner, 2026-12-21). `/ai stop` holds kit, upkeep and autopilot crafts and standing keep-fed orders until a new message or autopilot on. Crafts that keep it alive (care: armor, healing) and the asked-for craft still run.
- **Owner only:** cheats, the model, pairing, creating, removing, naming, coloring and assigning engineers, turning autopilot on, a new chat, and editing the queue and goals in the window. Cheats are refused while a guest's order or note is active, and, once a guest has written in the conversation, in any turn without the owner's own words or with a guest's.
- **Several engineers per player** (owner, 2026-11-30), capped by a map setting, all driven by one app, each with its chat, goals, memory and model. The host may assign one to another player, who needs no app; any player may instead run their own app. An engineer used by several players has one shared conversation with the speakers' names.
- **Use the asker's pings and personal blueprint library** (owner, 2026-12-19). The [poll that takes the messages](protocol-8.md#who-is-asking) sets the asker for the turn. The shared shelf is for all. A lapsed guest gives no access to a personal library. Standing orders to feed machines or replace vehicles apply only while their author still has access.

## Items and trips

- **Taking from the base's automated production is opt-in** (owner, 2026-12-17). `jobs.allowed_chests` also allows remembered chests and those at the request's points. When there are no current points, callers that request recall can use the asker's pings from the last five game minutes. Ordinary deliveries don't: a destination must not become a source.
- **A dangerous corpse is the owner's call** (2026-11-28): it fetches its corpse by itself only when nothing awake threatens the way; having died there is a warning, not a refusal.
- **Trips between planets follow a player's limits** (owner, 2026-12-19): inside the hub during flight, landing on a pad if available, with worn armor, its grid and unloaded guns. It can board a ship named in a request but only changes the schedule of its remembered ship. See [space travel](research/space-travel.md).
- **A furnace is what smelts, not the type `furnace`** (2026-12-20): Krastorio 2 makes them assembling machines that take nothing until their recipe is set. `core/smelter.lua` is the only place that tells, and whoever feeds or places one has its recipe set there.

## Combat

- **Every choice comes from the prototypes and the force's research** (owner, 2026-12-16): damage per type after the enemy's resistances, rate, range, area, against the enemies it is sent at. One owner for ammo, guns, turrets and walls, `combat/arms.lua`; one for the values, `combat/threat.lua`. Loadouts are roles (general, area, priority), not slots.
- **Area ammo is never chosen nor kept while something of ours is in its blast.** What is loaded stays unless another is worth 15% more.
- **It says what is hand-placed and hand-fed.** Turrets are never called automated while nothing feeds them by belt.
- **`defense`, `fortify` and `drive` are separate tools** (2026-12-11). Status is immediate; fetching gear, firing a volley, fortifying and driving can start jobs. A fortification reports gaps rather than failing the whole job.
- **Guard the gun before shelling a group** (owner, 2026-12-19). `defense` sizes the guard for the counterattack unless `hold` is false. `force` can override a refusal. `clear` shares the volley logic, not the guard setup. Volleys target standing nests and worms and account for shells in flight.
- **A vehicle the owner named is never swapped for another unasked** (owner, 2026-12-19).
- **Who may cut the job the engineer is at** (2026-12-24): `jobs.may_break` in `job/jobs_break.lua` answers, nobody else. "Kept" is set aside and goes on after; a player's own words always cut, and what they cut is dropped and named.

| What wants the engineer | It leaves alone | The cut job |
|---|---|---|
| A hit on its body, an enemy in reach | a fight; it sits in a vehicle | kept |
| A hit on the vehicle it sits in | a fight, a drive | kept |
| Lightning, while hurt | a fight, the shelter, a vehicle's seat | kept |
| A turret under attack nearly dry | a fight, the shelter, a seat, the arming, another reload | kept |
| Something of ours bitten (a sally) | a fight, the shelter, a seat, a drive, a trip, the arming, a gun and the turrets round it | kept, also an order that is refuelled or waits for its drills |
| A queued step | an order, what it does for itself, an order that waits | a goal's or a block's job, decided again |
| A hung block's job | the same, another block's job, a queued step | a goal's job, decided again |
| Keep-busy, the goals, upkeep, the kit | everything | nothing |

- **A cut isn't a try** (2026-12-24): one rule, `jobs.resume`. A wait starts again, a limit doesn't count the time away, and what a job of its own had to do is still to be done, except after "stop".
- **Its own work leaves it in a vehicle** (2026-12-24): only keep-busy's and the goals' jobs, or a turret with nothing left that the seat can't reach, take it out, and not while somebody rides with it, the vehicle moves or it was told to get in or stay. What a player asks for does.

## Memory and conversation

- **One `memory` tool and a short index every turn** (owner, 2026-12-15): chests by role, vehicles, places, the ship, orders in full, at most 8 notes of its own that expire after 3 game hours. One tool is easier for a small model than memory spread over several.
- **Long conversations are shortened by a factual summary, never written by a model** (owner, 2026-12-19): for local and OpenAI-compatible models the file stays complete and what is sent is derived from it (`compaction.rs`, `handoff.rs`). It moves in batches, so a local server's prefix cache keeps working. Claude compacts on its own side, since signed thinking can't be edited; the coding CLIs manage their own sessions.
- **Follow the save, not the conversation file's last message** (2026-12-20). [Turn stamps](protocol-8.md#turn-stamps) identify which turns belong to the loaded save. A tick going backwards only resets event cursors.
- **Tools chosen by the request: for local models only, and only if an eval shows fewer wrong calls** (owner, 2026-12-19; not built, [plan](plans/tool-groups.md)). The others have room, and a list that changes with each request would break their prompt cache.

## App

- **One Rust app: a desktop window and a console that do the same** (owner, 2026-12-02): native (egui), nothing web, with tray, start with the OS and signed updates; Linux and Windows. Its rules are in [design.md](design.md).
- **Commands** (owner, 2026-12-20): `/ai <command>` in the game chat, `/<command>` in the app's chat, `/ai @name` addresses an engineer (name completed when possible), plain `/ai` the selected one.
- **Autopilot first, then the agent reuses it** (owner, 2026-12-20): automation is perfected in autopilot; the agent's tools call the same systems and functions (supply, scaling, layouts) instead of their own versions, so one fix serves both.
- **Any backend, one per engineer** (owner, 2026-11-30 and 2026-12-05): a local server, Claude, any OpenAI-compatible API, or Claude Code, Codex and OpenCode with their own tools off. Reuse compatible history on a switch; otherwise hand over a summary.
- **Apply saved model changes between turns** (2026-12-20). `Profiles::merge_saved` reads changes from disk before preparing, committing or reloading a profile. This keeps a running session from writing over newer settings.
- **Its own HTTP client, no provider SDK** (owner, 2026-12-03): the SDKs tried follow redirects, which could send a key to another server.
- **Keep keys out of `config.json`, the map and mod settings** (owner, 2026-11-30). Every player receives the map settings. Use the system credential store by default; [fallbacks](../README.md#is-the-app-safe).
- **The engineer only waits on a machine for what passes by itself** (2026-12-22): a craft under way or power that comes back. No fuel, frozen or no power connection is said; after five minutes without progress its own machine gives the input back, or the reason is said. One rule, `core/smelter.lua`.
- **Guard the side pollution reaches, instead of standing still** (2026-12-24, can be turned back): autopilot builds on while loaded turrets stand where the cloud is at a nest and nothing is being lost. What pollutes waits only while that side has no loaded turret or for five minutes after a loss, never before the opening stands. Before, one paused drill held everything back: 2,700 plates in three hours against 10,000 to 20,000 without the rule. One function for both routes, `pollution.hold`.
- **What a player takes out by hand stays out** (owner, 2026-12-23): the engineer never puts back a part of its work that a player mined. It says so once and goes on with what still works; if production stands without the part, the goal pauses until told to put it back. What enemies destroy is always rebuilt. The same for lines, columns, outposts, farms, fluid lines and blocks.
- **An old save's gaps count as taken out by hand** (owner, 2026-12-24): nobody recorded who took what was missing before the update, so autopilot puts a part of the opening back only where its remains or its ghost lie. The rest stays out, said once, and autopilot off and on brings it back. With less than half of a line, the plant or the lab left (remains and ghosts count as standing) it was taken down on purpose, or never stood: it is forgotten. Rather leave out what biters took long ago than rebuild what a player removed.

## Project

- **No common budget a tick** (2026-12-24, measured over ten minutes on three saves): the budgeted searches were the largest engine in none of the 462 ticks over 6 ms, and no turn or unit was refused; the slow ticks are work nothing limits. With a slice of a site search every tick instead of one a decision (measured the same day on two Space Age saves, an outpost and a fluid line searched over 14,400 ticks): the slices alone took a median of 0.2 ms, 0.9 at the 99th percentile, worst 5.4, over 4 ms in 1 and 6 of 13,920 ticks; the whole tick went over 4 ms on 98-128 ticks against 42-56 before, and its worst ticks were the decision's own, where no slice runs. So the background work (`index`, `group_judge`, `block_build`, `base_supply`) gets no share of the budget either. Reopen when a save shows turns refused or short, or slow ticks that only add up across budgeted engines.
- **No shared core for the stepped site searches** (2026-12-24): a caller of `site_search.lua` was to write three things (candidates, verdict, score). A draft made blocks 18 lines longer (215 to 233), and an earlier one blocks and outposts together 11: each keeps refusal wording and bookkeeping of its own. Reopen for a fourth search that needs just those three.
- **No one finder of what feeds a machine or a chest, and no one "why it stands"** (2026-12-24, read again against the 2026-12-23 reports): the readers ask different things (where an arm points, or what it has taken hold of, so an idle one counts for some and not for others, on purpose), and a shared finder would keep every verdict at its caller. The one answer that was wrong, a drill on an underground or a splitter taken for one that feeds nothing, is mended (`core/proto.drop_belt`, `test belts`). Left, read only and only with a mod's sizes: a lab's long arm or a big drill past a search radius of 4. Reopen on a wrong answer a case shows.
- **The test harness is `cargo xtask` against a real headless Factorio** (owner, 2026-12-07). Test-only operations work only in a world whose first test operation came before any player joined, so the owner can join and watch one.
- **Three branches** (owner, 2026-12-20): `main` is what is published, `development` the next version, `experimental` what is being tried. Until then work went from branches of its own straight to `main`.
- **Documents live in this repository, in English** (2026-11-28).
- **Before each release:** clean-up, audit, document check, roadmap with the state of every item (owner, 2026-12-20), then the final tests ([release.md](release.md)). Nothing is published without the owner's OK; releases go through CI and wait for their approval.
