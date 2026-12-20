# Decisions

Newest first. Each entry says what was decided, why, and what would make us revisit it. Entries that a later one replaced are marked **superseded** and kept as history.

**The app today:** a Rust helper (`rust/`: a console program and an eframe/egui desktop window sharing `engineer-core`) that relays between Factorio's RCON and the model; the mod (`mod/`) holds the game logic and the tool catalog. Tests run with `cargo xtask` against a real headless Factorio. Bun and TypeScript are gone.

## 2026-12-19: Long conversations are shortened for local models by batches and a factual summary

**Decision (owner).** For local and OpenAI-compatible models the conversation file stays complete and append-only; what is sent is derived (`engineer-core/src/compaction.rs`): the live turns start at the owner's second-to-last request (as before: small models redo an old request seen as a live turn and copy their own talk-only replies, CLAUDE.md "Local models"); everything before is one summary block (`handoff.rs`, built from the messages, never by a model: requests as past, replies, finished, what failed and why, repeats counted "(x3)"); in what is sent, an older world snapshot (`[What you see now]`, `[Memory]`, the results of `observe` and `inventory`) a newer one replaced is one short line, tool pairs and failure reasons untouched. `Compaction {cut, slim}` is saved beside the messages and moves only in batches (past 75% of the room, down to 40%), so the bytes already sent stay put and llama.cpp's prefix cache keeps working. The Claude API keeps its server-side compaction (signed thinking is never edited). Coding CLIs keep their own sessions: Claude Code and Codex compact themselves; OpenCode's own auto-compaction needs a model limit, which the driver's local provider doesn't give it, and the driver doesn't read usage, so nothing is added there (see the report of 0.2.80).

**Why.** The old window moved on every owner request and, once full, on every turn, and dropped the rest silently.

**Revisit** if the Qwen eval shows the summary or the wider window changing behaviour, or when the driver reads each CLI's usage.

## 2026-12-18: One owner for combat choices (`combat/arms.lua`)

**Decision.** Which ammo a gun, a turret or a vehicle's gun takes, and which turret or wall is placed, are decided in `combat/arms.lua` and nowhere else. A caller states a context (the enemies, where it fires from, what it holds, what is loaded, the weapon) and reads the answer: `arms.pick` (ammo: valued by `threat.value_vs` when the weapon is named, by the hit against the enemies otherwise; area ammo is never chosen nor kept while something of ours is in its blast; what is loaded stays unless another is worth 15% more), `arms.supply` (held, hand-craftable, researched), `arms.in_chests`, `arms.item_for` (the turret to place). Arm, the kit's `fill_guns`, the kit's role pick, the turret upkeep, fortify, clear's plans and the vehicles all go through it.

**Where the old copies differed, the player-right one won.** The vehicle's ammo was valued against no enemies (`drive` passed none) and its chest fetch took the first ammo that fitted: both now value against the enemies near the vehicle, like arm. The kit's fill chose with no enemies when the slot already held the ammo no-enemy damage liked, so arm and the fill could disagree: both read the same enemies. Loaded area ammo that would hit own buildings was kept by the keep-what-is-loaded rule in arm; it is no longer kept. Craftable ammo was ranked by raw damage, held ammo by the enemies: both by the enemies. An area gun's `dps` used the plain best ammo's damage with the area ammo's multiplier: it uses the ammo it will fire.

**Revisit if** a caller needs a valuation `pick` can't express (it takes `score`, `filter` and `tier` for the ones so far).

## 2026-12-18: The game's own actions first; one owner for every helper

**Decision (owner).** The engineer does what a player's character does through the same API actions (walking state and the pathfinder, mining state, `begin_crafting`, build checks, shooting state, `use_capsule`, native stack transfers). A scripted shortcut is kept only where no API action exists for a script character or where it is measurably better, with a comment saying which and a result that says it was done by script. Code is reused, not copied: one module owns each helper, type list and selection rule (`mod/scripts/core/` for the shared ones), and two differing copies are resolved to one behaviour. The restructure that applies this is docs/plans/mod-structure.md.

**Revisit if** an API action proves unreliable for a character with no player (then the shortcut and the reason go in the code).

## 2026-12-17: Chests the owner points at are always sources

**Decision (owner).** The map setting *Take from the force's production* stays off by default, so the engineer doesn't empty the base's automated chests and belts. Chests the owner points at for a request are usable whatever the setting: those at a ping or a position named in the message (`[gps]`, `(x, y)`, `x,y`, within 4 tiles), and the chests in the engineer's memory by role. One rule, `jobs.allowed_chests`, serves `insert`, `give`, fuel, `arm`, `clear`, vehicles and artillery shells; a chest pinged in an earlier request is a source only for arming and combat (`arm`, `clear`, the kit, vehicles, artillery shells), only when the current request has no ping of its own, only for the owner's own pings of the last five minutes ("arm from that chest", said later), never for an insert, give or fuel (a chest pinged earlier as a destination must not become a source). A ping or position names the chests within 4 tiles of it and the groups touching them, not the nearest chest within 8 (that made the base's own output chest near a named point the engineer's to take from), and `arm` says which places and chests it looked at when it found nothing to take (amended 2026-12-18).

**Revisit if** owners want a standing "my storage area" wider than memory's role chests.

## 2026-12-16: Combat choices come from the prototypes and the force's research

**Decision (owner).** Every combat choice (guns, ammo, turrets, capsules, combat robots, vehicles, the grid) is valued by one computation, `threat.shot_stats` / `threat.value_vs`: damage per hit per damage type after each enemy's flat and percent resistance, shots a second, range, area, and the force's research bonuses, against the enemies the engineer is sent at (mixed families weighted). No item, entity or mod names in the logic, so modded biters, turrets and vehicles work the same way. Loadouts are a set of roles (general, area, priority), not fixed slots.

**Honesty rule.** What a script character can't do the way a player does is done by script and said in the result: healing items consumed and health added, repair packs drained while health is restored. Where the game API gives the real action (the discharge-defense remote through `use_capsule`, artillery flares, vehicle guns firing from a scripted driver), it is used.

**Revisit if** a choice measured in game disagrees with the estimate (the tests compare kill times with it).

## 2026-12-15: One `memory` tool; a short index every turn

**Decision (owner's idea).** The engineer remembers chests by role (kit, build, storage, ammo), its vehicles, named places, the owner's standing orders and its own notes, in its record (`rec.memory`, per engineer, saved with the game). One `memory` tool with actions, not parameters on other tools: `marks` is read-only and about pings, and one tool is easier for a 9B model than memory spread over several. The turn input carries a short `[Memory]` index (orders in full); details come from `memory get` or from the tools that use an entry (`walk_to`/`drive`/`fortify`/`clear` take a place, `drive` takes a vehicle's name). Only the owner's own message sets orders, chests, vehicles and places (checked in the app); notes are the engineer's.

**Upkeep.** A destroyed or mined chest or vehicle is dropped with a note. A place linked to a goal follows it; an owner's place whose goal or ore is gone is only flagged. Notes are capped (8), replaced by a newer one about the same spot and expire after 3 game hours. An order with `replace` makes the engineer build a new vehicle when it's free.

**Revisit if** the index grows past what the small model follows, or chests need the same replace order (`replace.lua` is vehicles only).

## 2026-12-11: Defense is two tools and a drive tool, built on `steps`

**Decision.** `defense` (status, arm, artillery: answers at once) and `fortify` (a job: turrets, walls, ammo; `urgent` is the reaction to an attack) are separate tools, and `drive` is its own job tool. Fortify is a *tolerant* `steps` job (a failed step is skipped and reported, its group's later steps with it) rather than a new job kind; the keep-loaded upkeep and the `base_attacked` event live in `defense.lua`, not in keep-busy, so they work with autopilot off and off Nauvis.

**Why.** Putting fortify in `defense` as an action would flag the whole tool as a job (the app tells the model to end its turn after a job starts, wrong for `arm` and `artillery`); splitting keeps one rule per tool and still only three new tools for a 9B model. A strict `steps` job failed at the first blocked wall and lost the rest of a batch (the Lignumis playtest); tolerance with a reported `skipped` list is the fix, and it reuses the place/insert code. Turret spots are chosen within 1.5 tiles of the asked ring and never drift, so the requested center and radius hold (the playtest's radius-over-40 drift).

**Honesty rule.** Turrets and walls are hand-placed and ammo is carried by hand: results say so, never "automated". Nothing feeds a turret by belt.

**Revisit if** belt- or inserter-fed turret lines get an executor (then upkeep can be verified rather than assumed), or trains are wanted.

## 2026-12-07: Bun and TypeScript are removed

**Decision (owner).** The harness is `cargo xtask` (`rust/crates/xtask`): every suite, the diagnostics, app smoke, planet eval, checks and mod packaging. The root `scripts/`, `package.json`, `bun.lock` and `tsconfig.json` are gone (history is in git); `mod/info.json` is the only version source and the Rust parity fixtures stay as frozen data. Earlier entries that name Bun commands or `scripts/*.ts` are history. [Plan](plans/harness-rust.md), [ledger](plans/harness-rust-ledger.md).

## 2026-12-05: The Bun app is deleted

**Decision (owner, option 1).** The frozen Bun/TypeScript app is removed from the repository: `app/src/{main,setup,detect,profiles,openai,instance}.ts`, its tests, `bun run start/build/build:all/app:service/smoke:app`, `test:cli`/`smoke:cli`, the Rust↔TS interop tests and the TS generators of the Rust parity fixtures (`rust/tools/gen-*.ts`, `gen-test-inventory.py`). What the real-game tests and the eval need moved to `scripts/lib/` (frozen, see its codemap); the planet prompt packs moved to `rust/crates/engineer-core/src/prompts/` (Rust is the source of truth). The Rust parity fixtures (`prompt-parity.json`, `tools.json`, `traces/`) stay as frozen data. Later (option 2) the harness moves to Rust and `scripts/lib/` goes.

## 2026-12-05: A model per engineer

**Decision (owner).** Each engineer can have its own backend and model (local server, Claude API, OpenAI-compatible, Claude Code, Codex, OpenCode), chosen in the window's model drop-downs for the selected engineer, in `/ai model` and in the Rust app. A new engineer starts with its owner's default model. Requests to the same local endpoint still share one fair queue; hosted APIs keep their rate and spend limits. Switching one engineer's model hands off only its own history.

## 2026-12-04: The Rust app is the only app

**Decision (owner).** The Bun/TypeScript app is no longer developed; new features (multi-engineer first) go to the mod and the Rust app only. The TS code stayed only as far as the test harness and the eval needed it (until 2026-12-07, see below); Rust becomes the source of truth for prompts and tool descriptions, and the TS↔Rust parity tests are frozen or removed accordingly. A Bun app connecting to a mod with a newer protocol is refused with a clear message.

## 2026-12-03: Rust app calls the provider APIs directly

**Decision (owner).** The Rust app talks to Claude and OpenAI-compatible APIs with its own HTTP client (reqwest + ring, no redirects, lossless JSON, SSE decoded in-house) instead of the SDKs: neither threatflux-anthropic-sdk nor async-openai accepts a non-redirecting client, and following a redirect could send the key to another server. threatflux was dropped later too: no provider SDK is a dependency today.

## 2026-12-03: Console parity and provider SDKs for the Rust app

*The SDK half is superseded by "Rust app calls the provider APIs directly" (same day); console parity holds.*

**Decision (owner).** The Rust app's console mode does everything the desktop UI does (for environments without a UI), through the same core commands; interactive `--setup` stays and non-interactive subcommands are added. For Claude and OpenAI use the most suitable recommended Rust SDKs (official if one exists), keeping Claude's thinking signatures and unknown fields lossless; OpenAI-compatible APIs stay supported.

## 2026-12-03: Rust app UI design

**Decision (owner).** Design A (single window with a sidebar: Status, Model & keys, Settings, Logs) as the base, with C's 4-step wizard while no model is set up and C's "next step" sentences on the home screen, and B's tray menu (Show, Start/Stop, Quit). The home screen gets a collapsible "Recent activity" section with the last 5 actions, closed by default, with "See all" to Logs. No theme selector in the first version (dark theme). UI testing of the Rust app goes to @pilot (linux-native-qa, the real window on a private Xvfb display), design fixes to @designer. Mockups in docs/design/rust-app/.

## 2026-12-02: Rust app with a native desktop UI

**Decision (owner).** The helper app moves completely to Rust, with a small native desktop UI (no webview, nothing web): start/stop the app, every setting in one place (configuration from the console stays), minimize to the tray on close, optional start with the OS, auto-update, Windows and Linux. The migration must never leave the owner without a working app; local builds use limited CPU (cargo -j). Until the Rust app reaches parity the Bun app stays the shipped one (it did on 2026-12-04; the Bun app is gone since 2026-12-07). Today: an eframe/egui window with a tray icon (`ai-engineer-desktop`) and a console program (`ai-engineer`), both on `engineer-core`, shipped as a Linux AppImage and tar.gz and a Windows zip; updates are minisign-signed manifests (docs/release.md). Provider/model selection: providers are detected (installed CLIs, keyed APIs incl. OpenAI-compatible, local servers) and chosen in two dropdowns, provider then model.

## 2026-12-02: Native API first

**Decision (owner).** Use the Factorio runtime API whenever it does the job (engine filters, native transfers, events, fluid segments, electric networks, prototype filters) instead of hand-made workarounds that cost performance. A workaround is kept only where the API can't answer, with a comment saying why; when a native call and a cache compete, both are measured. Rule recorded in CLAUDE.md.

## 2026-11-30: API keys in the OS credential store

**Decision (owner).** API keys live in the OS credential store (Secret Service, macOS Keychain, Windows Credential Manager) not in config.json, which keeps only the provider and model. Keys already in config.json migrate on start and are removed from the file. Where no store exists, an environment variable or the 0600 file with a warning. Keys never reach the mod or the map. Done together with the model picker. The Bun app did this through Bun.secrets; the Rust app does it itself (Secret Service on Linux through the `secret-service` crate, the Windows Credential Manager, the macOS Keychain), with `credentials.json` (0600) as the fallback setup offers, and `AI_ENGINEER_NO_KEYRING=1` to never use the store.

## 2026-11-30: Any backend the installer wants; small local models stay the target

**Decision (owner).** Whoever installs the mod chooses freely what plays the engineer: Claude API, any OpenAI-compatible API, a local server, or a local CLI (Claude Code, Codex, OpenCode) driving the game tools over MCP with its own file/shell tools off. One backend is active at a time and the owner can switch backend and model live. Optimization still targets a small local model (Qwen3.5-9B): every feature must work for it, and bigger models are a bonus, not a requirement.

## 2026-11-30: Several engineers per owner; shared chat for shared engineers

**Decision (owner).** An owner may create and remove several engineers, each with its own chat (clearable), goals and tasks, all driven by the owner's one app. The host can assign one of its engineers to another player, who then uses it without running an app (the host's model and key play it); any player may instead host their own engineer with their own app. A map setting caps engineers per player. An engineer that several players may use keeps one shared conversation, with each speaker's name, replacing the per-guest private chat (everyone allowed to use it sees what the others asked); only its owner clears it.

## 2026-11-29: General logic first; planet-specific knowledge in optional compat packs

**Decision (owner + orchestrator).** The engineer's logic stays general: everything it knows about a planet comes from the loaded prototypes and the map (sources, recipes, fuels, planting, heating, tips). What can't be derived that way goes into a per-mod compat pack that loads only when that mod is active (`script.active_mods`): hand-written tips for a planet whose mod ships none (Obsidiax), and integration code a mod needs (Obsidiax heats only player/robot builds, so its compat pack gives our scripted builds the same heating, tied to the mod's version and tested). Each supported mod is an optional dependency in `info.json` (`? obsidiax`), which documents support and makes our mod load after it.

**Why.** Most of the work so far (Obsidiax, Lignumis, Gleba Reborn, Fulgora Extended) needed no per-mod code; the few exceptions should be isolated, switched off when the mod is absent, and easy to drop when the mod changes.

## 2026-11-29: The model only sees the planet it is on

**Decision (owner).** Everything the model receives (prompt layers, tool list, tool descriptions and results, hints, the starting kit's suggestions) speaks about the planet the engineer is on. Facts and advice that don't apply there are purged, not merely outweighed: no drill advice on a planet without resource patches, no Nauvis build order hints on Obsidiax, no tools whose actions can't work here. Things that exist only elsewhere appear only as imports to ask the owner for.

**Why.** On Obsidiax (no patches; rock plants are planted and replanted) the local model tried to place a burner mining drill: it had one in its inventory and generic advice in mind. Small models follow whatever is in front of them.

**How we'll check it.** The planet eval cases (optimization phase) record actions that can't work on that planet (a drill with no ore, walking into lava, a recipe locked by surface conditions) as failures.

## 2026-11-28: Test operations survive a watcher joining

**Decision.** Test-only operations (`test_spawn`, `test_message`, `test_keep_busy`, `test_plan`) work in a "test world": one whose first test operation came before any player joined. Before, any player having joined turned them off for good, so watching a test broke it.

**Why.** The owner wants to watch tests in person. A real game is joined by players before anything else and never becomes a test world, so it keeps the old protection; and RCON already allows any console command, so this grants nothing new.

**Revisit if** a real server ever needs test operations refused even when RCON is used before anyone joins.

## 2026-11-28: A dangerous corpse is the owner's call

*Refined 2026-12-16: "dangerous" means a threat there now (hostiles awake near the way, a worm's real reach); having died there before is a warning, not a refusal, and once within reach the corpse is taken whole in one tick.*

**Decision.** After respawning, the engineer fetches its corpse by itself only when the way is safe. When it isn't, it tells the owner once and carries on with other work; it never risks the trip on its own. The owner can tell it to arm itself and try (`recover_corpse` with `force`), or to forget it.

**Why.** A second death loses more than the corpse holds, and the owner sees the whole situation (their own turrets, an escort, how much the items matter). The engineer still saves the trip from scratch whenever it can.

**Revisit if** escorted recoveries (turrets placed by the corpse first) become reliable enough to run unattended.

## 2026-11-28: The same access rules for every model

**Decision.** Supersedes the whitelist-only rule for paid API models below. Every model, local or API (Claude, OpenAI-compatible), follows the same map settings: owner only by default, or whitelist, or everyone, plus the blacklist. The app no longer sends `whitelist_only`.

**Why.** On a private server with friends a whitelist is needless friction; the admins who pick "everyone" know who plays. The defaults stay safe (owner only), and the setting's description says that with a paid model every player's messages are billed to the owner's key.

**Revisit if** public servers start using it with Claude and keys get drained, or Anthropic's usage policy changes for multi-user apps.

## 2026-11-28: Other players: map settings, whitelist only with paid API models (superseded)

**Decision.** Who besides the owner may talk to an engineer is a map setting in the mod (owner only, whitelist, everyone; plus a blacklist that always wins), changed in game. With Claude (a paid API model) "everyone" counts as the whitelist. Cheats need both the map setting and the app offering them. App settings (provider, model, key, RCON) stay in `config.json`, asked only the first time or with `--setup`.

**Why.** The server's admins decide who plays with the engineer, and can change it without restarting anything. Anthropic's usage policy doesn't forbid other players, but the key owner answers for every request made with it and pays for it, so with Claude only people the admins named can reach it. Keys never go in map settings (saved in the map, sent to every player).

**Revisit if** a paid OpenAI-compatible provider is added (it should get `whitelist_only` too), or players ask for per-owner lists instead of one per map.

## 2026-11-28: The mod owns the logic; the helper becomes a minimal relay

**Decision.** Move everything that does not need network or disk access into the mod. Keep only RCON, model requests, and local persistence in the helper. See [minimal-relay.md](minimal-relay.md).

**Why.** Factorio's Lua sandbox has no HTTP or sockets (`helpers.send_udp` exists but needs the `--enable-lua-udp` launch flag and still requires an outside process to reach a model). An external process is unavoidable, so the goal is to make it as small and as dumb as possible: one place for game logic, one tool catalog, fewer version mismatches.

**Rejected alternative.** A mod with no model at all (deterministic command parser plus the existing autopilot). One install and no cost, but it loses free-form natural language.

**Status.** Holding: goals, keep-busy, defense, memory and the tool catalog are in the mod; the app keeps RCON, model requests, conversations, keys and `config.ini`. The relay plan's remaining steps are in [minimal-relay.md](minimal-relay.md).

## 2026-11-28: Keep the helper in TypeScript (Bun) (superseded)

**Superseded** by "Rust app with a native desktop UI" (2026-12-02) and "Bun and TypeScript are removed" (2026-12-07): the helper is a Rust app today, calling the provider APIs with its own HTTP client. Kept as history.


**Decision.** The minimal relay stays in TypeScript on Bun. No Rust rewrite.

**Why.** Rust has every building block (`rcon`, `reqwest`, `serde`, `ollama-rs`), but no official Anthropic SDK. The community crates (`clust`, `anthropic-sdk`, `misanthropy`) are pre-1.0, and hand-written API types would have to be kept current by us. The official `@anthropic-ai/sdk` tracks prompt caching, compaction, betas and new models for free, and cost per response is the main thing that decides whether players keep the mod running. The existing helper also has 54 passing unit tests.

**Cost accepted.** A Bun-compiled binary is roughly 60-100 MB and idles at roughly 40-60 MB of RAM, against roughly 5 MB for each in Rust. This does not affect game FPS or UPS: the relay is a separate process and the game only sees RCON traffic.

**Revisit if** Anthropic ships an official Rust SDK, or binary size becomes a real distribution problem.

## 2026-11-28: Documentation lives in this repository

Project docs go in `docs/` and the codemaps, in English. No external vault.

## 2026-12-18: Scripted shortcuts share one builder and one honesty marker

Building has no character action in the API, so `create_entity` stays, but in one place (`job/build_site.lua`): the held stack's quality goes in and out, and the hooks a player's build triggers (`rec.built`, `jobs.on_placed`, `compat.built`, research triggers) always run. `use_capsule(character, position)` was probed on a player-less character: it throws and heals, uses the item up, has no cooldown of its own, so healing uses it and keeps only the mod's own pause; throws stay a scripted aimed projectile, because use_capsule threw at once at any range and the slowdown case (`defense/fights`) failed. Nature in a building's way is mined by the character in real time. `power_load` keeps its generator scan: the network's `flow_last_tick` counts solar and accumulators and gives no key to the plant's network. Every result of a script-only shortcut carries `by_script` (`util.by_script`).

## 2026-12-19: Whoever may talk to the engineer may set what it remembers and send it on a trip

**Decision (owner).** One rule for everything the engineer remembers (chests, vehicles, places, the ship it travels on, standing orders) and for trips between planets (`travel`, including `fly`): whoever may talk to it (`util.may_use`: its owner, an assigned player, the whitelist or everyone by the map setting; the blacklist always wins) may do it, and may forget what the owner set. The remedy for misuse is taking the permission away, so the owner is told in one line in the game when a guest sets, changes or forgets something or sends the engineer away (`memory.told`, who and what), every entry keeps who set it (`by`; nothing for the owner's, so old saves need no migration), `memory list` and `get` show it, and an order by a guest shows his name in the index with "the owner's win if two contradict". Pings that count for "that chest" said later are those of the one who is asking (`util.asking`: owner or the guest whose message it is answering), never a third player's; when that one can't be answered any more (`lapsed`: left, not allowed, 3 minutes) nothing is set and no trip starts by itself. The app's guard is only that an order or a forget follows somebody's message in the same turn. `stop` (typed, or the window's button) is theirs too, and the owner is told. Owner only, as before: cheats, the model, pairing, creating, removing, naming and assigning engineers, autopilot, a new chat, and editing the queue and goals in the window.

**Why.** A server where friends may talk to the engineer should not need the owner for each chest or ship; a bad use is answered by revoking the permission, which the guest line and `by` make visible.

**Still true for trips.** `fly` moves only the ship remembered as the engineer's, one claim per ship, and the schedule is put back (`docs/plans/travel.md`).

## 2026-12-19: Tools chosen by the request, for local models only

**Decision (owner).** Showing only the tools a request needs (plan: `docs/plans/tool-groups.md`) is for local models; paid APIs and the coding CLIs keep the whole catalog, as with the filtering by world that already exists.

**Why.** It is the local models that have little context and lose their way among 35 tools. The others have room to spare and cache the prompt with its tools: a list that changes with each request would be read and paid again.

**Not built yet.** An eval decides whether it helps (wrong tool calls and successes, not only tokens), after 0.2.80.
