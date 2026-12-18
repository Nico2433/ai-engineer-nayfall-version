# Mod structure: folders, modules, shared helpers

Status: in progress (2026-12-18). Audits behind it: `.slim/deepwork/mod-restructure/audit-{A..E}.md` (gitignored working notes).

## Why

`mod/scripts/` is 48 files and 48k lines in one folder; five files are over 2,700 lines (autopilot 6,381, fluid_line 4,429, goals 4,271, jobs 3,593, defense 2,749). Helpers are re-implemented across files (`inserter_toward` 7 times, `overlaps`/`box` 8, container type lists 14, roaming-enemy type lists 9, the home position inline 23 times, the owner-player lookup 20), and combat chooses ammo in four places with different rules (the idle ammo flip-flop the owner saw).

## Rules (hard)

- No change to game behaviour in the move and split steps; behaviour changes (performance, determinism tie-breaks, bug fixes) are separate commits with their own tests.
- `storage` keeps every key and shape (lists in the audits, section 7). New parts never get their own `storage.<x>` tables. No `on_load` state changes. GUI element names `aie_*` and tags stay.
- RCON protocol 8, op names, test op names and tool names unchanged.
- Multiplayer determinism: no new `pairs()`-ordered decisions; prototype-only caches stay module-local and rebuildable.
- No require cycles. Parts never require their facade. Cross-part calls that would cycle go through a registry looked up at call time (as `jobs.kinds` does now).
- Unique file basenames across `mod/scripts/**` (the harness finds modules by basename; a check enforces it).
- Files aim at <= ~800 lines; one responsibility each.
- One require form: `require("scripts.<dir>.<name>")` (a file required under two spellings loads twice and its hook fields split).
- Parts sit next to their facade with flat names (`combat/defense.lua` + `combat/defense_arm.lua`), never in a folder named like the facade.
- Facades re-export by assignment (`M.start = engine.start`), not wrappers (keeps `debug.getinfo` depth in `jobs.log`). A field written from outside (hooks such as `jobs.on_*`, `engineer.wear_best`, `util.tower_ok`; test overrides such as `roster.spill`, `capsule.lead_damage`) is read through the facade table at call time; parts get the facade with `part.init(M)` or a shared hooks table.
- A top-level local that is reassigned (luac `SETUPVAL`) is never copied into two parts: it moves to a shared context table or its users stay together. Weak caches stay in one part with their builder.
- Require order in `control.lua` and inside each facade stays as today; job kinds register explicitly in today's order. `require` only at load time (test ops stay top-level, gated when called).

## Layout

```
mod/scripts/
  core/        util facade parts: geometry (distance, box, overlaps, snap, tile_center, facing), proto (item_for, entity_of, inserter_toward, sorted names, safe reads), inventory (moves, contents), containers (chest type sets), enemies (roaming/hostile type sets), events (emit, engineer_order), access, names, budget, labs, copy; frame
  engineer/    engineer (identity, body, kit, reflex, care, migrate), roster, removal, memory, marks, corpse, chart
  job/         jobs facade (engine + kinds registry) + parts (walking, find, policy, gather, machines, supply, own_stock, place_spot, ghost_rules, chests, making) + job/kind/* (walk, recover, mine, place, pickup, insert, give, craft, take, ghosts, steps); tasks; triggers
  net/         bridge facade + app, models, chat, ops, test_ops; catalog
  tool/        tools facade (dispatch) + common, observe, advice, recipes, research, goal, action, combat, cheat
  ui/          gui facade + window, chat_log, tasks_panel, models_panel; director; tips
  knowledge/   plan (recipes, progression), reach, sources, imports, world (+ world_text), power
  production/  goals facade + goal_graph, goal_index, goal_capabilities, goal_farms, goal_create, goal_measure, goal_lifecycle, goal_view; cells facade + cell_geometry, cell_build, cell_feed, research_cells, cell_upkeep; fluid facade (fluid_line) + pipe_geometry, fluid_search, fluid_place, fluid_verify; lines, belt_line, bus, site, farm, outpost, salvage, base_supply
  autopilot/   autopilot facade + survey, acquire, build_order, steam, ore_lines, routes, keep_defended, upkeep, ap_layout; milestones, unlock, pollution, stash, replace
  combat/      defense facade + equipment, arm, fortify, turret_upkeep, attack, reaction, fire_guard, vehicle_hits, vehicle_weapons, artillery, defense_status; arms (the one gun/ammo/turret selector); clear facade + clear_scan, clear_estimate, clear_job; kit facade + kit_roles, kit_stock; threat facade + effects, damage, capsule_math; capsule, vehicle, storm, danger
  compat/      loader, obsidiax (unchanged)
mod/control.lua  requires + mod/scripts/events/{boot, commands, ticks, gui_events, combat_events, build_events, world_events, wiring}
```

(Names are indicative; the split lanes may adjust a name if the basename check or a clash requires it.)

## Harness

`rust/crates/xtask` reaches modules through `package.loaded` (96 hand-written loops in 31 files, 147 `k:find("scripts.X")` tokens, 126 `mod("X")` calls). Step 1 makes `mod(n)` in `suites/util.rs` and `suites/memory.rs` match a key ending in `[./]n` exactly (and fail loudly on two matches), replaces the hand-written loops with `mod()`, and adds a `cargo xtask check` step that refuses duplicate basenames under `mod/scripts`.

## Passes

0. **Harness first** (no Lua changes): anchored `mod(n)` (`[./]n$` or `[./]n%.lua$`, fails on 0 or 2+ matches) in both preludes; every hand-written `package.loaded` loop, `k:find("scripts.`, bare `k:find("autopilot")` replaced by `mod()`; checks for leftovers, duplicate basenames, basename = folder name, non-canonical requires; a module-API snapshot (exported keys per module, from a running game) to compare facades against; a `reload` load gate (a save made by a git ref with an engineer mid-job, a goal mid-search, keep-busy on, loaded by the tree under test, 5,000 ticks, storage compared on untouched keys). Gate: `test game` on the unchanged mod.
1. **Move** (one writer): files into folders, every `require` path, `__ai-engineer-nayfall__/scripts/...` strings, the harness finder, codemaps. No code changes. Gate: luac, check, `test game`, `planets`, `defense` (combat cases), `memory`.
2. **Shared helpers** (one writer, short): `core/*` parts behind `scripts.core.util` with the same API; only copies that are identical after normalising whitespace and names are replaced (home position, owner lookup, `inserter_toward`, `entity_of`, container/enemy type lists where equal), each listed. Copies that differ (`overlaps`/`box` comparisons, `at(p)` texts the model reads) wait.
3. **Splits** (parallel, one lane per folder: combat; production (goals, cells, fluid_line); autopilot (only the seams luac shows clean: survey, ore lines, routes); job+tool+net+ui+engineer (not control.lua)), merged D, A, B, C, with the load gate after each: big files into parts behind facades that export the same API; private helpers move with their users; hook wiring kept or moved to `events/wiring.lua` without changing load order.
4. **Performance and quality** (per folder, separate commits, each with its area suite): shot stats memoized per research revision, `real_attack` closure hoisted and early outs, `keep_waiting` cached per job, tasks-view redraw skipped when unchanged, tie-breaks for `pairs()` choices, unexpected errors logged.
5. **Behaviour changes with their own tests** (owner, 2026-12-18: do them too, after pass 4; each ships only once verified): control.lua -> events/*, a registry for jobs' hook fields, the single ammo selector, staggered nth-ticks, type filters on build/damage events, GUI strings to locale, tool/kind name unification, splitting plan.lua/world.lua, the rest of autopilot; tools moved onto the game's own actions where an audit finds a scripted shortcut (CLAUDE.md rule).
6. **Verify** (after each of 4 and 5): full suites (check, game, corpse, memory, goals, planets x2, planet-goals, FACTORIO_MODS defense) and `eval planets`; oracle gate.

Release 0.2.77 ships from the newest commit whose full verification passed.
