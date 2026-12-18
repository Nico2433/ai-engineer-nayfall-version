# Plan: planet profile, tips, imports and seven planet tests (2026-11-29)

Status: done (steps A1-D2, 2026-11-29 to 12-03); E (the opt-in eval) is `cargo xtask eval planets` (roadmap). The harness steps (A1-A3) are `rust/crates/xtask/src/{server,planets}.rs` and `suites/planets/` today: `scripts/*.ts` below are history, and `mod-settings.dat` is written by `engineer-core/src/modsettings.rs`. The planet facts are in [../research/planet-starts.md](../research/planet-starts.md).

Research: [../research/planet-starts.md](../research/planet-starts.md). Cases: Nauvis, Gleba, Gleba Reborn, Lignumis, Obsidiax, Fulgora, Fulgora Extended.

## Verified facts
- `rcon.print(LocalisedString)` is translated by a headless server (English); a LocalisedString nested in `helpers.table_to_json` is not.
- No runtime prototype class for tips: copy them into a `mod-data` prototype at data stage (`prototypes.mod_data`).
- `recycler` is a built-in mod in 2.1; `scripts/factorio.ts:55` `BUILT_IN` lacks it.
- `cr-commons_1.0.37.zip` is 244 MB and the harness copies mods on every start (`factorio.ts:91`).
- `util.category` (`util.lua:11-15`) returns only the first of a recipe's `categories`; Gleba Reborn uses several (`organic` added to vanilla recipes).
- `test_spawn` (`bridge.lua:328`) and the `world` op (`:341`) fall back to `surface_1` silently.

## Mods that change a planet
- **Fulgora Extended 1.0.0** (`fulgora-extended-1` + APS, `aps-planet=fulgora`, defaults): deep ocean (`oil-ocean-deep`) gives `fulgora-sludge`, shallow (`oil-ocean-shallow`) `fulgora-chemical-muck`; the `-2` ocean variants still give heavy oil (checked in game by test:planets); scrap recycling has no solid fuel or ice, adds iron plate, display panel, `scrap-decayed-uranium`, chances ×2; small/medium ruins give solid fuel, explosives, ice by hand; bigger ruins and the vault break down in stages (`remains_when_mined`); refinery and coal synthesis move to sludge under APS. No tips, no runtime script.
- **Gleba Reborn 1.3.8** (`gleba-reborn` + APS, `aps-planet=gleba`, defaults): bacteria spoil into spoilage in 5 min (not ore); `biochamber` unlocks bacteria -> ore (hand-craftable) and -> plate; `fish-breeding` by crafting 1 tree seed, `tree-seeding` by crafting 25 biochambers; egg-free biochamber; biolab burns nutrients; extra `organic` categories; fewer early enemies. Both it and APS edit Gleba techs: tests read what's loaded. No tips.

## Steps (each committable)
- **A1 Harness:** `scripts/mod-settings.ts` `encodeModSettings(version, startup)` (bool 1, number 2, string 3, dict 5; version from the binary's `data/base/info.json`); `startServer({startup})` writes `mod-settings.dat` before `--create`; `recycler` in `BUILT_IN`/`mod-list.json` with Space Age; hard-link mod zips (copy fallback); read startup settings back and throw on mismatch. Unit test of the encoder in `bun run check`.
- **A2 No silent fallback:** `test_spawn` and `world` fail when a named surface is missing; `test_spawn` returns the actual surface/planet.
- **A3 Fixtures:** `scripts/planets.ts` with the seven cases (Lignumis alone, it takes over the start); `startPlanet(name)`: create surface, generate chunks (radius 8), remove enemies, case setup, spawn on land, assert planet. Fulgora: assert a `fulgoran-ruin-vault` in the generated area (fail, don't place). Obsidiax: minimal copy of its APS first visit (research `planet-discovery-obsidiax`, its two storage flags via `/sc __obsidiax__`, rock plants, `failed-engineer` chest at (4,10)); no frozen tiles or darkness; fail on a version other than 1.0.30. `scripts/test-planets.ts` (`test:planets`, `PLANET=a,b`): ground truth from the game, independent of `world.lua`.
- **B1 Shared makeable (`mod/scripts/knowledge/reach.lua`):** lookup tables built once per load, sorted (drills by resource category, machines by crafting category, offshore pumps, `remains_when_mined`, seed -> plant); `util.categories(recipe)` used in reach, `world.lua:152`, `goals.game_graph`, `plan.machine_for`, hand-craft checks; `reach.makeable` = `lines.lua:44-92` plus surface conditions (`reach.surface_ok`, moved from `goals.lua:281`), breakdown stages, seeds via a makeable agricultural tower, spoiling by `spoil_result` only, tile fluid + makeable pump (profile only). Under 20 ms per profile on Lignumis.
- **B2 Profile:** `fluids` (per tile fluid, counts, pump makeable), `nature` (top 8 near home with products), `further` (mapgen sources not near home), `spoils`, `heating`, `fuels` (by MJ with fuel category), `makeable`, `imports` (science/machine ingredients, trigger items, goal blockers not makeable here; source planet by mapgen or recipe surface conditions; "ask your owner to bring some"). Static part in `storage.world_static[surface]` (cleared on mod change/surface delete; not cached before 49 chunks); dynamic part in `storage.world_dynamic[force][surface]` with a revision, stale on research, 5 game min expiry, recomputed only by the `world` op; poll gets `world_rev`. `fuel_for(burner)` by fuel category. Autopilot spoiling wait uses `reach`. Budgets: brief 900 chars (all planets, Nauvis ~150), status 600; lists capped (nature 8, imports 5, materials 12).
- **C Tips:** `mod/data-final-fixes.lua` copies tips into `mod-data` `ai-engineer-tips` (name, order, category, indent, dependencies, tag, reduced triggers, simulation planet, locale keys); `tips.lua` `for_surface`: change-surface trigger, research unlocking the planet, `[planet=X]` tag or simulation planet, `X-` prefix, or depends on such a tip; sorted by order. Text via `rcon.print(LocalisedString)` (nested 19 per level, `{"?",...}`), `control.lua:43` prints a `localised` field raw. App strips rich text (`[item=wood]` -> wood, colors/fonts removed, `[img=a/b]` -> b), caps 400 per tip / 1,200 total. Expected counts: Nauvis 0, Gleba 5, Gleba Reborn 5, Lignumis 5, Obsidiax 0, Fulgora 2, Fulgora Extended 2.
- **D1 App (protocol 3 -> 4):** `tips()`, poll `world_rev`, `world.status`; system prompt = planet pack + "This world:" brief + "Tips for this planet:" (stable while planet/mods are); changing facts as a `[World]` line in the next turn when `status` changes (and first turn / new chat); `core.md` line on `[World]` and NEEDS_IMPORT.
- **D2 Goals:** sources per surface via `reach`; `g.elsewhere(item)`; blocker `NEEDS_IMPORT {item, planets, count}` (10 min at the goal rate); `M.SUPPLIED` only items makeable here; space-travel blockers add "or ask your owner to bring X"; same wording in `craft`/`give` failures; `goal_blocked` carries `ask_owner`.
  Done as: helpers in `mod/scripts/knowledge/imports.lua` (moved out of world.lua); an import is an item with blockers that's not makeable now, not something the surface can ever give (`native`) and found elsewhere, the highest in the chain, never the goal's own item. `SUPPLIED` also keeps an item whose source (or smelting ingredient's) this surface's map generation places: with `reach.makeable` alone, `test:goals` (ore cleared around home) planned furnaces for plates. SUPPLIED: makeable here, or a resource patch this surface's mapgen places (directly or as the input of a smelting recipe that works here); rocks, plants and ruins don't count. `native` also counts natural entities present near home (script-placed, e.g. Obsidiax).
- **E Eval (opt-in `eval:planets`):** reads config without changing it, checks `127.0.0.1:8080/v1/models`, throwaway worlds via `startPlanet`, real runner/agent/client, owner messages via the test message op; two scenarios per case (Lignumis also "10 iron plates" -> must ask the owner; Gleba Reborn "make me" must not wait on bacteria for ore); success read from the world; records success, turns, tokens, real/game time to `.local/eval/results.jsonl` + markdown; 30 min cap per scenario.

## Per-case assertions
| Case | Ground truth / profile | Tips |
|---|---|---|
| Nauvis | iron, copper, coal, stone patches; water; short brief | 0 |
| Gleba | no iron/copper patches; stromatolites give ore; bacteria -> ore (1 min); stone patch; iron plate makeable | 5 |
| Gleba Reborn | bacteria -> spoilage (5 min), `spoils` lists no ore; after `biochamber`, hand-craft bacteria -> ore in the dynamic part; biolab fuel nutrients; `organic` categories | 5 |
| Lignumis | gold from stromatolites; iron plate in imports (nauvis) | 5 |
| Obsidiax | no patches; lava; heating; rock plants give bacteria; cubes and wood among fuels; iron plate makeable | 0 |
| Fulgora | scrap patch; heavy oil; no water tile; solid fuel only after vault research | 2 |
| Fulgora Extended | sludge + muck on the two rewritten ocean tiles, heavy oil only on the `-2` variants; solid fuel and ice from ruins at once; recycling gives iron plate, no solid fuel; breakdown stages reachable | 2 |

## Decisions (orchestrator's defaults until the owner says otherwise)
1. Tips in the server's language (no `.cfg` fallback).
2. Protocol 4.
3. Changing facts as a `[World]` turn line, not in the system prompt.
4. Imports never become free items; the engineer only asks.
5. Obsidiax first visit reproduced in the test, tied to 1.0.30.
6. Budgets: brief 900, tips 1,200, status 600 chars.
7. Gleba Reborn with defaults only.

## Risks
Slow makeable on big modpacks (measure); all-categories may change Nauvis machine picks (Nauvis tests must pass unchanged); heating/freezing and pump-per-tile not modelled; Fulgora's vault/spawn only checked; APS vs Gleba Reborn tech edits; tips added after our data-final-fixes are missed.

## Revisions after critique (Claude oracle; GPT was out of quota)
Must-fix, folded into the steps:
1. B2: fuels use `fuel_categories` (list on items, table on burners); fix `world.lua:102` (`fuel_category` is nil in 2.1). Sort fuels by MJ, then name.
2. C/D1: tips reply framing: one JSON header line, then tip texts separated by `\x1e` (texts hold newlines and quotes); `game.ts` parses that explicitly, not as JSON.
3. Prompt rule: "This world:" facts override tips (vanilla `fulgora-briefing` speaks of heavy oil oceans; under Fulgora Extended most ocean gives sludge or muck).
4. Goals, `M.SUPPLIED` and the autopilot call `reach` directly with a per-call memo; the cached world facts feed only the model's text (behaviour must not depend on the app being connected).
5. Each profile field is marked static or dynamic; `nature` is dynamic (sources get mined). Cache keys: surface index + center.
6. No time-based cut-offs (desync); budgets that change behaviour are counts. Prototype-only lookup tables in a module variable are the stated exception to "no state outside storage".
7. A3: generate 8 chunks around spawn (Fulgora's vault check within 256).
8. A1: symlink mod zips first (different filesystems), then hard link, then copy.

Order and size: B1 split into (a) `util.categories` everywhere, any category matches, Nauvis suite unchanged, single-`category` test graphs still work; (b) `reach.lua`, including machines' and drills' own `surface_conditions`. B2 split into fields (no cache), caches + `world_rev`, then `fuel_for` + spoiling wait (`M.reach`, no new local). C right after A (no dependency on B); D1 needs B2 and C. Obsidiax setup only what's asserted (discovery research, two storage flags, rock plants, chest); fail, not warn, on another version.

Cut for now: E (model eval, deferred to the optimization phase), `further`, `heating`, the `X-` tip-name rule.

Smaller: strip `__CONTROL__…__` placeholders and `[fluid=]`, `[tile=]`, `[planet=]` tags; mod-settings.dat build number 0 checked by read-back; Nauvis prompt fingerprint changes once.

Commit order: A1+A2, A3, C, B1a, B1b, B2a, B2b, B2c, D1, D2.
