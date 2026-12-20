# Decisions

What is settled today and why, by theme. Read it before reopening a choice. A decision that replaces another takes its place here; the old text is in git. Each has the date it was made; "(owner)" marks the owner's own.

## What the engineer is

- **It does what a player's character does, through the game's own actions** (owner, 2026-12-18): walking, mining, crafting, build checks, shooting, stack transfers. A scripted shortcut stays only where the API has no such action for a character without a player, or where it was measured clearly better, with a comment saying which; its result says so (`util.by_script`). Known ones: building (one builder, `job/build_site.lua`, which also runs the hooks a player's build triggers), throwing capsules (a scripted projectile, because `use_capsule` throws at any range at once), and repair packs.
- **The game's API first** (owner, 2026-12-02): engine filters, native transfers, events, fluid segments, electric networks, instead of hand-made scans and caches. When a native call and a cache compete, both are measured.
- **One owner per helper, rule and list** (owner, 2026-12-18): two copies that differ are resolved to one behaviour, the one that is right for a player.
- **General logic; what a planet mod needs goes into a pack** (2026-11-29). Everything comes from the loaded prototypes and the map. What can't be derived (tips for a mod that ships none, integration code) lives in `mod/scripts/compat/`, loads only with its mod, and that mod is an optional dependency.
- **The model only sees the planet it is on** (owner, 2026-11-29): prompt, tools, results and advice. Small models follow whatever is in front of them. Things from elsewhere appear only as imports to ask for.
- **An import is asked for, never counted as a supply.**
- **The mod owns the logic, the app relays** (2026-11-28): Lua has no network, so an outside process is unavoidable, and it stays as dumb as possible. What is still in the app: [minimal-relay.md](minimal-relay.md).
- **A small local model is the target** (owner, 2026-11-30): every feature must work with a 9B model; a bigger one just does better.

## Who may do what

- **The same access rules for every model** (2026-11-28): owner only by default, whitelist or everyone by the map setting; the blacklist always wins; an assigned player always may. With a paid model the owner pays for every message, and the setting says so.
- **Whoever may talk to the engineer may also** stop it, send it on a trip and set or forget what it remembers: chests, vehicles, places, its ship, standing orders (owner, 2026-12-19). Misuse is answered by taking the permission away, so the owner is told who did what, and every entry keeps who set it. If orders contradict, the owner's win; a guest may leave at most 3; the orders of somebody whose permission was taken are hidden, not deleted.
- **Owner only:** cheats, the model, pairing, creating, removing, naming and assigning engineers, autopilot, a new chat, and editing the queue and goals in the window. Cheats are refused while a guest's order stands.
- **Several engineers per player** (owner, 2026-11-30), capped by a map setting, all driven by one app, each with its chat, goals, memory and model. The host may assign one to another player, who needs no app; any player may instead run their own app. An engineer used by several players has one shared conversation with the speakers' names.
- **Pings and blueprints are those of whoever is asking,** never a third player's: a person doesn't know what another has in their library (owner, 2026-12-19). The game's shared blueprint shelf is for all.

## Items and trips

- **It doesn't take from the base's automated production** unless the map setting says so. Chests the owner points at (a ping, a position in the message, a chest in its memory) are always usable (owner, 2026-12-17). One rule, `jobs.allowed_chests`. A chest pinged in an earlier request is a source only for arming and fighting, and only for five minutes: a destination must not become a source.
- **A dangerous corpse is the owner's call** (2026-11-28): it fetches its corpse by itself only when nothing awake threatens the way; having died there is a warning, not a refusal.
- **Trips between planets follow a player's limits** (owner, 2026-12-19): locked in the hub during the flight, landing on a pad if there is one, arriving with worn armor, its grid and guns without ammo. It moves only the ship it was told is its own, puts its schedule back, and never picks a ship by itself.

- **A furnace is what smelts, not the type `furnace`** (2026-12-20): Krastorio 2 makes them assembling machines that take nothing until their recipe is set. `core/smelter.lua` is the only place that tells, and whoever feeds or places one has its recipe set there.

## Combat

- **Every choice comes from the prototypes and the force's research** (owner, 2026-12-16): damage per type after the enemy's resistances, rate, range, area, against the enemies it is sent at. One owner for ammo, guns, turrets and walls, `combat/arms.lua`; one for the values, `combat/threat.lua`. Loadouts are roles (general, area, priority), not slots.
- **Area ammo is never chosen nor kept while something of ours is in its blast.** What is loaded stays unless another is worth 15% more.
- **It says what is hand-placed and hand-fed.** Turrets are never called automated while nothing feeds them by belt.
- **`defense`, `fortify` and `drive` are separate tools** (2026-12-11): the first answers at once, the others are jobs. A fortification skips a place it can't build and reports it, rather than failing whole.
- **Artillery fires once the place is held** (owner, 2026-12-19): turrets first, sized by the attack the shots will bring, and it aims at whole nest groups, never at dead ones or empty ground.
- **A vehicle the owner named is never swapped for another unasked** (owner, 2026-12-19).

## Memory and conversation

- **One `memory` tool and a short index every turn** (owner, 2026-12-15): chests by role, vehicles, places, the ship, orders in full, at most 8 notes of its own that expire after 3 game hours. One tool is easier for a small model than memory spread over several.
- **Long conversations are shortened by a factual summary, never written by a model** (owner, 2026-12-19): for local and OpenAI-compatible models the file stays complete and what is sent is derived from it (`compaction.rs`, `handoff.rs`). It moves in batches, so a local server's prefix cache keeps working. Claude compacts on its own side, since signed thinking can't be edited; the coding CLIs manage their own sessions.
- **An older save is found by the turn stamp the save holds** (2026-12-20): each turn has a stamp (an integer that only grows; the first is the clock's seconds); the app sends the line's end with every `poll`, the mod keeps it per engineer in the save and answers the value it held before. Another answer is a save at another turn: the line of turns that happened follows the parents in the conversation file's turn records, every other turn is left out of every request (Claude's too), summary, handoff and CLI prompt (computed each time, so loading the newer save brings its turns back), a CLI's session is dropped and the next input says so once. `rewound.rs` decides it; the supervisor's tick rule only resets the runner's event cursors; an old mod answers no stamp and nothing is found out. Settings saved in config.json while the app runs are merged into memory (`Profiles::merge_saved`) before every prepare, commit and reload, so the app never writes over a newer Save, and every engineer whose profile changed takes them as its turn ends.
- **Tools chosen by the request: for local models only, and only if an eval shows fewer wrong calls** (owner, 2026-12-19; not built, [plan](plans/tool-groups.md)). The others have room, and a list that changes with each request would break their prompt cache.

## App

- **One Rust app: a desktop window and a console that do the same** (owner, 2026-12-02): native (egui), nothing web, with tray, start with the OS and signed updates; Linux and Windows. Its rules are in [design.md](design.md).
- **Any backend, one per engineer** (owner, 2026-11-30 and 2026-12-05): a local server, Claude, any OpenAI-compatible API, or Claude Code, Codex and OpenCode with their own tools off. Switching hands over a summary of that engineer's conversation.
- **Its own HTTP client, no provider SDK** (owner, 2026-12-03): the SDKs tried follow redirects, which could send a key to another server.
- **Keys live in the system's credential store** (owner, 2026-11-30), never in `config.json`, the map or mod settings, which every player receives.

## Project

- **The test harness is `cargo xtask` against a real headless Factorio** (owner, 2026-12-07). Test-only operations work only in a world whose first test operation came before any player joined, so the owner can join and watch one.
- **Three branches** (owner, 2026-12-20): `main` is what is published, `development` the next version, `experimental` what is being tried. Until then work went from branches of its own straight to `main`.
- **Documents live in this repository, in English** (2026-11-28).
- **Before each release:** clean-up, audit, document check, roadmap with the state of every item (owner, 2026-12-20), then the final tests ([release.md](release.md)). Nothing is published without the owner's OK; releases go through CI and wait for their approval.
