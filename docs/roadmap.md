# Roadmap

Status values: `planned`, `in progress`, `done`, `dropped`.

## Architecture

| Item | Status | Link |
|---|---|---|
| Minimal relay step 1: protocol version | done | [minimal-relay.md](minimal-relay.md) |
| Minimal relay step 2: tool catalog in the mod | done | [minimal-relay.md](minimal-relay.md) |
| Config: `config.json` as the source, map settings for access/cheats/pollution, llama.cpp in setup | done | [decisions.md](decisions.md) |
| OpenAI-compatible provider (Chat Completions) | done | `app/src/openai.ts` |
| Engineer name (`/ai name`) | done | |
| Background app: systemd user service, admin pairing without a code | done | README |
| `/ai help` and the ? button | done | |
| Modded test harness (`test:planets`, one case per start) | done | |
| Danger map and corpse recovery | done | `danger.lua`, `corpse.lua` |
| World profile (`/ai world`) for modded starts | done | `world.lua`; checked on Lignumis |
| Task queue (`tasks.lua`, `queue` tool) | done | |
| Tasks view in the chat window (owner controls) | done | Not yet seen in a real game |
| Goals and prompt from the world profile | done | [plans/planet-profile.md](plans/planet-profile.md) D1 (prompt: brief, tips, `[World]` lines) and D2 (goals: sources per surface, `NEEDS_IMPORT` with `ask_owner`, `SUPPLIED` only what this surface gives); goals ask reach and `imports.lua` themselves, not the cached profile |
| Imports: the owner brings what a planet can't make | partial | Goals, `craft` and `give` say what to ask for ("ask your owner to bring N", 10 min at the goal's rate); the engineer only asks, imports never become free items. Keep-busy off Nauvis asks once per request and reopens when the items are held (fixtures only; not yet shown end to end in a game). Not yet for the owner's own goals |
| Factory planner: `calc` tool and a Planner tab | planned | Trees first; byproducts and oil later, with fluids in goals |
| Blueprints: build from one the owner picks (the owner's library `player.blueprints`, the save's "game blueprints" shelf `game.blueprints`, a blueprint item handed over, or a pasted string; the engineer places each entity itself, checking it can make them; `cost_to_build` for the bill), and save its own lines as blueprints (`create_blueprint` into the game shelf, which is read/write, or as a string) | planned | `LuaRecord` (2.1). "My blueprints" records are read-only and may be previews (`is_preview`) until synced; only the owner's library, never other players' |
| Extermination mode: targets by pollution/base, war loadout (grid energy budget), turret creep, spidertron; pick counters from enemy resistances (weakest damage types from the enemy prototypes vs. the damage of the ammo, turrets and weapons we can make) | planned | Needs the task queue |
| Recipe index cache, after measuring a big modpack | planned | [performance.md](performance.md) |
| Faster tests: SPEED 30 for the other test scripts once each passes at it | planned | autopilot: x24 real |
| Cell parts and fuel from the world's own tech (burner goals) | done | Bricks automated on Lignumis (`test:planet-goals` lignumis stone-brick) |
| Self-running smelting lines (direct insertion) for goals | done | `lines.lua`, `test:lines` |
| More sources for makeable: minable rocks and entities, spoiling, other mod sources | planned | Lignumis's gold from rocks makes its burner drill reachable |
| Belt lines sized from the rates: one belt carrying material and fuel on separate lanes when both fit a lane, separate belts when they don't (consumption and production computed, not fixed) | planned | Owner: a single belt for both is common |
| Hand-smelt carried iron/copper ore when no drill pair can be built (stash test showed 250 ore held, none smelted) | planned | |
| Faster wood on Lignumis-like starts: wood-science goal spends ~13 game min hand-gathering distant trees (plant trees near home, or a tree farm) | planned | test:planet-goals lignumis wood-science-pack |
| Patch-fitted drill layouts (ideas from Mining Patch Planner, MIT, (c) 2021 Rimbas): electric rows fitted to the patch shape (shifted rows, gaps, two short rows), burner goal lines in four orientations and split groups, shared poles ranked by coverage with a reach check, lane-aware field growth | planned | No remote API in MPP/OOP and their tools need a player: adapt ideas, ship the MIT notice with any adapted code |
| Oil/fluid outposts (ideas from Oil Outpost Planner, MIT, (c) 2024 Coppermine): pumpjack outlet choice, pipe Steiner tree, underground conversion; beacons later | planned | With fluids in goals |
| Optional: build from the owner's MPP/OOP ghosts (owner selects, engineer builds the ghosts) | idea | |
| Outpost tools for the model: one call to mine a patch or tap an oil/fluid field at a rate; layout, routing and power are the mod's (the model never places drills/pipes one by one) | planned | Owner's decision: the mod carries the weight |
| Fluids in goals and lines: offshore pumps on any fluid tile (water, lava, ammonia...), pipes, fluid recipes (chemical plants, oil, Fulgora's/Vulcanus's/Gleba's fluid chains) | partial | docs/plans/fluids.md commits 1-5: fluids planned as fluids; one fluid pumped from its tiles into one machine making items is built, kept and verified (Obsidiax seeds from lava, Fulgora solid fuel from heavy oil). Not yet: underground pipes, mixed item/fluid feeding, shared networks, several machines or fluids, fluid products, pumpjack/refinery chains (UNKNOWN_CAPABILITY) |
| Generic bootstrap for non-vanilla starts (keep-busy off Nauvis) | partial | [plans/keep-busy-anywhere.md](plans/keep-busy-anywhere.md). Shown from a fresh start in `test:planet-goals` keep-busy phases: Lignumis to wood packs automated and verified (5.3/min) with burner-automation; Obsidiax obsidiax-welcome then rocks-iron-copper under way; Gleba and Gleba Reborn electronics and steam-power, then automation-science-pack; Fulgora and Fulgora Extended recycling, then nothing left by itself. Not yet: later packs, Obsidiax cubes |
| Shorter goal tool results (the full task list and plan repeat each other) | done | |
| World brief for the AI on modded starts | done | `world.brief`, first turn and after a new chat |
| Modular prompt per planet: core rules + generated world brief + optional planet pack | done | In the app for now (moving it into the mod is relay step 5). Lignumis: ~3.9K tokens instead of ~7K |
| Planet packs for Vulcanus, Fulgora, Gleba, Aquilo (and Lignumis) | planned | Hand-written advice per planet |
| Minimal relay migration, steps 3-6 | planned | [minimal-relay.md](minimal-relay.md) |

## New tools

None chosen yet. Add each with: what the player asks for, why existing tools can't do it, whether it is a job, and its cost in model turns.

Known gaps from the upstream docs worth considering:

- Oil and fluid production chains: the goal executor builds only one pumped fluid into one machine (docs/plans/fluids.md).

## Improvements and optimizations

None chosen yet. Measure first ([performance.md](performance.md)); record the before and after.

## Last: optimization (expected to take a while)

| Item | Status | Notes |
|---|---|---|
| Small models doing tasks and goals well: tokens, context and prompt size | planned | Today the system prompt (~7.5K tokens est.) plus tools (~5.5K) leave a 16K context no room. Ideas: a shorter prompt per world (tips.md is vanilla), compact tool results, fewer tools offered per situation, measuring with a real small model. |
| Compat packs per supported mod (optional dependencies; loaded only when the mod is active): hand-written tips (Obsidiax has none), integration code (Obsidiax heating for scripted builds), tested per version | planned | Decision 2026-11-29 |
| Planet-only context: purge from prompt, tool list, tool texts and hints whatever doesn't apply on the current planet (decision 2026-11-29); the starting kit and its advice per planet (Obsidiax got a burner drill it can't use) | planned | Measured by the planet eval: actions that can't work there count as failures |
| Natural item names in tools ("stone bricks", "iron plates" resolve to stone-brick, iron-plate instead of a Did you mean error) | planned | Eval baseline: three scenarios hit it |
| Owner's live findings 2026-11-30 (cases for the optimization tests): (1) Obsidiax lab runs on heat, but keep-busy says it needs power/poles and stalls research; (2) a foundry placed on frozen ground away from heat, frozen; (3) Lignumis keep-busy uses one furnace and one lab where players scale out to save time; (6) ratios in items per second throughout (the game's unit: belts carry N items/s per lane, machines craft per second), so sharing and scaling decisions compare like with like and shown per second too (owner: the game shows /s; goals, tasks panel, status and tool results in /s, the goal tool accepting per_second while still taking per_minute); (5) column layout per consumer: one brick furnace could feed two wood-science assemblers (one each side: the rate covers both) instead of a furnace per assembler; share a producer between consumers when its rate suffices; (4) hand-mining preferred over placing a drill that produces while the engineer does other work, so the peat reserve ran out and machines stopped (keep a fuel drill/stock early) | planned | Owner's screenshots; turn each into an eval/test case first |
| Ghosts: observe lists nearby ghosts; a build_ghosts tool builds the ghosts in an area (gathering, crafting or asking for items like place; position, direction, recipe), only ghosts of the force placed by the owner or players allowed to use that engineer, respecting tower areas, cold and reserved areas; reports what it couldn't build and why. Enables pasted blueprints and Mining Patch Planner / Oil Outpost Planner ghosts | done | Owner 2026-11-30; `jobs.lua` kind `ghosts`, observe's `ghosts`; `test:game` |
| Use the base: before mining or crafting an item, take it from automated production nearby (outputs of furnaces/assemblers, output chests, belts) of the whole force, never machine inputs, fuel or chests that feed something, leaving a reserve; a map setting | done (0.2.7, default off) | Owner 2026-11-30: whole force, as a map setting; [plan](plans/use-the-base.md); `base_supply.lua`, map setting `ai-engineer-use-force-production` (the owner picks the default: one line in `mod/settings.lua`); `test:game` |
| Model picker: the owner switches the active backend and model live (window picker, `/ai model <name>`), among every configured one (Claude API, OpenAI-compatible, local, Claude Code, Codex, OpenCode); one active at a time (per engineer once multi-engineer lands); the new model gets a summary of the conversation | done | Owner 2026-11-30: right after 0.2.4; [plan](plans/model-picker.md) commits 3-6 (profiles, handoff, switching from the app terminal, in game in 0.2.6: `/ai model`, the owner's list, protocol 5); CLI backends and per-engineer models are their own rows |
| Secure keys: API keys move from config.json to the OS credential store (Bun.secrets: Secret Service, macOS Keychain, Windows Credential Manager); config.json keeps only provider/model; existing keys migrate on start and are removed from the file; fallback where no store exists: an environment variable or the 0600 file with a warning. CLI backends need no key | done | Owner 2026-11-30: with the model picker; [plan](plans/model-picker.md) commits 1-2 |
| CLI backends: Claude Code, Codex and OpenCode as engineer backends: the app serves the game tools over a local MCP server and runs the CLI headless with a persistent session per engineer, the engineer prompt, and the CLI's own tools (files, shell, web) disabled so no player message can reach the owner's system. The MCP server lives only with the app: the app starts it (in process or as its child, local only, random port and token), hands it to each CLI run through per-run flags/env (e.g. Claude Code --mcp-config with --strict-mcp-config), never writes it into the CLI's or harness's global config (so nothing starts it on its own), excludes the owner's other MCP servers, and kills the server and every CLI child when the app exits or crashes (process group; the server also exits when its parent is gone). Players use it from the in-game chat window | done | Owner 2026-11-30; app-only (no game test): `app/src/cli/`, README "Option D", `bun run test:cli` (real runs of each CLI behind a fake game: observe called, session carried, a shell command refused). The MCP server is in-process (dies with the app), one token per run; locked down with per-run flags, a private home with only the login linked and an allowlist environment (see README "Option D" for exactly what is and isn't guaranteed; `test:cli` checks the effective tool inventory, a shell attempt, a canary read and real session continuity per CLI; OpenCode needs no login (free models, a local server, or an optional provider sign-in, all through an app-owned database/home), versions and administrator policy are refused unless tested/allowed); no `allowUnsafeTools` was needed |
| Multi-engineer: an owner creates/removes several engineers (each with its own chat, goals and tasks, one app driving them all, a picker in the window); the host can assign one of its engineers to another player (played by the host's app/model); any player can still host their own engineer with their own app; a per-player cap (map setting); a host engineer used by several players has one shared chat (replaces the per-guest private chat; speaker names shown; only the owner clears it) | planned | Owner's decisions 2026-11-30 |
| Goal: a small local model plays on its own like another player | planned | Owner's aim for this phase. Eval suite with the owner's local model (scripted owner requests per planet in throwaway worlds; success, turns, tokens, time), baseline first; then compact results, observe by differences, hints in tool results, per-mode tool sets, history trimming. Each change kept only if the eval says it helps. Bigger/API models just do better on the same system. |
| Eval suite (`bun run eval:planets`, opt-in, owner's local model) | partial | `scripts/eval-planets.ts`: 6 scenarios (Nauvis iron plates and brick automation, Lignumis bricks and iron (must ask the owner), Obsidiax start, Fulgora bricks), success read from the game, results in `.local/eval/results.jsonl`. First baseline 2026-11-30 (Qwen3.5-9B Q4, thinking on): nauvis-iron and obsidiax-start both succeeded. Not yet: the other four run for real, Gleba Reborn, several runs per scenario for variance, a give target (the test owner 0 has no character, so give fails). |
| Milestone ladder per planet, derived from prototypes: milestone k = automating the k-th distinct lab input the planet's research path needs (Nauvis red then green; Lignumis wood then steam; Obsidiax its lab consumable, the obsidian cube; Gleba/Fulgora their first packs); per-planet time limits | planned | Owner's idea (second pack per planet); generic definition so planets without classic packs still have milestones |
| Milestone tests (end of the optimization phase): the engineer, on its own with a local model, reaches each planet's first progress (its first science pack automated) and, the hardest, builds a rocket | planned | Long runs at speed, one planet at a time; each failure becomes a fix or an optimization |
| The mod's Lua: modular, reusable, maintainable | planned | `autopilot.lua` is at Lua's 200-local limit (4,600 lines); vanilla names are spread through it. Split by concern and share helpers, as the generic bootstrap needs anyway. |

## Dev environment

- Integration tests (`bun run test:game` and the `test:*` scripts) need a Factorio binary. `scripts/factorio.ts` looks in the usual Steam paths, including Steam as a Flatpak (`~/.var/app/com.valvesoftware.Steam/...`); elsewhere set `FACTORIO_BINARY`.
