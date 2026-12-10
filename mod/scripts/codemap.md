# Mod Lua code map

## Responsibility and architecture

This folder implements the engineer controlled by the external application: a real Factorio character, without an associated player, owned by a player. It walks, mines, crafts, builds, and transfers items through the game's APIs. Its inventories are **not** shared with machines or its owner. Except for explicitly enabled cheat tools, resources and production come from the world.

The entry point is `../control.lua`; the transport is RCON, not HTTP. The application decides which tools to invoke and presents the model's responses; the mod stores and executes jobs and automation. Three concepts should be distinguished:

| Concept | Responsibility | Changes the world |
|---|---|---|
| `plan` | Calculates research, supplies, and machines from real recipes and technologies. | No: returns advice. |
| `goal` | Records a persistent goal, its tasks, and its production check. | Yes, subsequently through `cells` and `autopilot`. |
| Job (`job`) | A physical operation, possibly composite and long-running. | Yes, advancing each tick. |

There is only one active job per engineer. Handcrafting also uses the character's crafting queue. Starting another job replaces the previous one; a tool call does not necessarily mean the operation has already finished. Manual jobs finish with events; internal autopilot jobs return to their own scheduler.

## Module inventory

| File | Role and entry points |
|---|---|
| `bridge.lua` | Application/mod protocol, pairing, messages, permissions, and options. `handle`, `player_says`, `push_message`, `pair`, `clear`, `set_keep_busy`; the app's models (`storage.models[app]`, protocol 5): `choose_model` (the one owner-only handler for `/ai model [name]` and the window's list, `model_said`), the `models` op, poll's `model_request` until acknowledged, `player_removed`. Models belong to engineers (protocol 8): `choose_model/pick_model/model_said(…, id)` (`/ai model [default|all] …`), `request_model`, the `models` (catalog, `default`) and `model` (an engineer's own) ops, `migrate_models`. Dispatches RCON operations to `tools`. |
| `catalog.lua` | The tool catalog the model sees: names, descriptions, JSON schemas and `job`/`cheat` flags, returned by the `tools` op. |
| `tools.lua` | Tool handlers; refuses to load unless they match `catalog.lua` one to one. `run(owner,name,args)` checks that the engineer exists, blocks interference with orders, and dispatches the handler. |
| `engineer.lua` | Identity and lifecycle. `storage.engineers[id]`, `rec.id` (monotonic, never recycled, `allocate`) distinct from `rec.owner` (the player index); lookups `rec`, `get`, `require`, `owned`, `ids`, `id_of`, `first_of`, `owner_of`, `may_use`, `talk_target`; `spawn_at` (a new body for the owner's first engineer, else a new record), `spawn`, `respawn` (a new body for a given record); `migrate` (the one-time, idempotent on_configuration_changed migration from 0.2.40's owner-keyed storage); `halt`; private labels, starting equipment, defense, and care. |
| `jobs.lua` | Job state machine: `start`, `cancel`, `resume`, `describe`, `tick`, `path_finished`. Resolves mineable sources and generates subjobs to gather, smelt, and deliver materials. Kind `ghosts` (the `build_ghosts` tool): builds the force's entity/tile ghosts around a point by `revive`, getting items through `M.get_items` (set by `tools.lua`: autopilot's `get_items`); `ghost_allowed`, `ghost_item`, `ghost_reserved` (`goals.reservation`, the layout index) are shared with observe; ghosts known to be refused take no items. With `base_supply` on, one acquisition order: held, own buildings (`machines_with`, `own_ready`), the force's production (kind `supply`, `supply_errand`/`supply_done`), then only the rest planned: give/insert's `stock_stage`/`stock_done` before `give_plan`/`insert_plan`, `raw_for`'s `stock` (`stocked`) and `make_steps`' collect steps, `supplied` as own machines making it, `ghost_preflight` counting stock (and waiting for a cold scan); an insert's destination excluded throughout; `drills_ready` orders never re-ask for drills; `wait_for_drills` from a running job ends it pending (`job_done` with `result.pending`); hand-smelting only in own furnaces outside goals' areas. |
| `sources.lua` | Where items come from without a recipe, from prototypes only (sorted, rebuilt identically everywhere): `of`/`hand` (entities that drop an item when mined, and which the character can hand-mine), `spoils_into`, `smelted_by` (one-ingredient recipes), `amount`. `REACH` (256) is the one search radius for planning and mine jobs; `present`/`hand_near` cache presence in `storage.sources_seen` for 30 s. Used by `jobs`, `reach` and `autopilot`. |
| `reach.lua` | What the force can really make where it stands (`makeable`, `fluid_makeable`, `context(force, surface, center, {fluids})`, `present`, `drills`, `surface_ok(proto, surface)` for recipes and machine/drill/pump/plant entities). Hand sources and earlier breakdown stages (`remains_when_mined`, fluid-free ones) near home, makeable drills (fluid ores only with `fluids`, the fluid and a fluid-input drill), seeds grown by a makeable agricultural tower, `spoil_result`, enabled recipes (any category) in a makeable machine that works on the surface, visible recycling recipes; fluids from a tile plus a makeable offshore pump (profile only). Lookup tables built once per load from prototypes only, in sorted order: the stated module-state exception. Tainted falses (depth cut, open cycle) aren't memoized, so answers don't depend on question order. Used by `lines` and `goals` (`surface_ok`). |
| `autopilot.lua` | Autonomous coordinator and starter-base construction. Inspects what has actually been built, maintains fuel, chooses jobs, plans power and mining lines, expands smelting, and services goals. `tick`, `finished`, `reset`, `active`, `describe`, `log`. |
| `plan.lua` | Informational recipe and technology-progression planner. `run`, `context`, `trigger_text`; shares recipe/machine selection logic with the goal system. |
| `goals.lua` | AND/OR planner, persistent registry, and goal evaluation. `resolve`, `game_graph`, `fixture_graph`, `add`, `add_mall`, `evaluate`, `block`, `finish`, `runnable`, `next_autonomous`, `describe`, `summary`; farms: `farm_plan` (a plant product, or a seed, with no recipe here: farmed when `reach.planting` finds the plant growing here, a seed and a tower at hand or makeable, fuel or a power network, and the inserter and chest obtainable; else NOT_MADE says what farming lacks), `farm_supplies`, `STARTER_RADIUS`; fluids: `refusals` (what the executor refuses), `fuel_at_hand` (fuels held or in a starter chest, counted for fluid recipes' burner machines), `goal.fluid` for the one shape `fluid_line.lua` builds; `how_to_get` is set by `tools.lua`. |
| `cells.lua` | Goal executor: machine columns, supply, power, research, bus connection, and relocation of previous installations. `decide`, `holding`, `move_to_bus`, `keep_researching`. Receives helpers from `autopilot` as table `h`. A farm goal's `decide` goes to `farm.lua` (with `cells` itself for `keep_out` and power lines); a fluid goal's BUILD to `fluid_line.lua` (`build_fluid`), its upkeep to `keep_fluid` (destroyed parts put back, failures retried after 10 minutes, the owner's removals left alone, the machine and burner inserter fuelled, output carried while the inserter is out). A line goal's BUILD to `build_line` (`lines.lua` direct or `belt_line.lua`); a belt line's fuel chest refilled by `keep_belt` (under 10, filled to 50 or a stack; `goal.belt_problem` while empty); belt lines are never fed by hand nor moved to the bus. |
| `farm.lua` | Farm goals (`goal.farm`, planned by `goals.farm_plan`): picks a tower site (the plant's planting tiles or a grid around home; buildable, out of `cells.keep_out`, warm by a heat source or `compat.heats`, with an inserter and chest beside it; scored by free plantable cells minus its own logistics plus `compat.site_bonus`; an electric tower also needs a pole line from the network), places tower, chest, inserter (and poles), takes parts, seeds and fuel from starter chests, keeps the tower fuelled and seeded (held, starter chest, seeds back in its chest, or made), says once "no more <seed>: <how>" (goal_blocked for the owner's goals; the goal keeps running). A farm on a tower already standing (`goal.farm.at`, from `goals.add_farm_at`, the goal tool's x, y) gets its site from `existing_site` (an own-force inserter picking up from it into a container, by pickup/drop position, else a new inserter and chest by `layout`; the stock already there is the baseline), bound to the tower's unit number (`tower_of`; a replaced tower blocks the goal) and says what's automated and what isn't (moving the harvest on). `decide`, `placed` (jobs' `on_placed`: a tower the engineer builds is bound to its goal by unit number and force) and `tower_of` (only the bound tower), `tower_mined` (control.lua's `on_tower_mined_plant`: the harvest of each farm goal's bound tower, from the event's buffer), `evaluate` (set as `goals.evaluate_farm`: built, harvest from `tower_mined`, delivery apart as `chest_max`, seeds left, plants growing; COMPLETE once harvested and delivered). A standing tower whose seed has an enabled recipe from its harvest also gets a seed loop (`F.loop`, `seed_loop`: burner assembler, filtered arms, world-fuel chests and feeders, four rotations; `keep_loop` stocks those chests from the engineer's own fuel drill's chest, building the drill if none (`autopilot`'s `fuel_source`, `fuel_drill`; `describe`'s `seed_loop.fuel`); `goals.loop_tower` lets exactly those parts stand in that tower's area; the wood arm is switched off while 2 seeds are ahead, `cap`, also from `tower_planted`; `release` on pause, cancel, any non-COMPLETE end, a missing tower and engineer removal); it is COMPLETE only once a crafted seed has returned (`describe`'s `seed_loop` stages). A standing-tower farm sited without one gets it later (`add_loop`, from `decide`: every 5 game minutes, and after research via `research_changed`), keeping its harvest arm and chest and going back to ACTIVE. |
| `fluid_line.lua` | Fluid lines (docs/plans/fluids.md commits 2-3, fluids-complex.md commits 1-2): one fluid pumped from its tiles, surface pipes (underground pairs when the surface has no route), one machine making items, an inserter and chest. Stepped: `begin`, `advance(S, ctx, work)` (stages shore, pumps, sites, plain data in `goal.fluid_search`, derived tables in the weak `RT`), `step(rec, goal, home, avoid, C)` (one goal and owner a tick through `util.turn`, `WORK` 16 units of the tick's `util.take` budget shared with sweeps and verdicts; all map answers in the state: `S.memo`, `S.pc`, `S.claims`), `search` (the same run to its end), `place`; `route(S, T, ok, window, budget, reach, jump)` (Dijkstra over buckets, jump costs), `layout_boxes` (a box per part and pipe run, the ends of pairs; lanes not claimed), `pump_spots`, `connections`, `input_box(machine, fluid, recipe)` (`plan.bind_boxes`), `box_ids`, `ground_reach`, `places(b)`, `built`, `machine`, `warm`, `dir`, `part_key`, `bound` (parts bound by unit number, `F.units`), `part_removed`, `port_state` (live check by `get_fluid_box_pipe_connections` and the pipes' fluid segment ids), `reaches(from, to)` (common fluid segment of their pipes), `claims(F)`, `start_branch`/`slot_block`/`finish_row` (a row of machines: `block.row`, `M.slots`, `M.fluids`, `M.machines`), `find_inputs` (item inputs: chest + inserter per item ingredient, `F.inputs`), `places(b, surface, force, goal, rec)` (each missing part checked alone), `diagnose(rec, goal, full)` (sliced, budgeted sweep of the parts: OWNER_REMOVED, FOREIGN_PART, LANE_BLOCKED, MISSING_PART, WRONG_FLUID, NO_RECIPE, WRONG_MATE, WRONG_PORT, DISCONNECTED, NO_POWER, FROZEN, NO_FUEL, OUTPUT_FULL, FLUID_STARVED after `STARVED_GRACE`). Requires `plan`, not what requires it (`goals`, `cells` use it). |
| `lines.lua` | Self-running smelting lines for a goal whose one recipe smelts a mined resource with burner machines. `size(spec, target)` (pure: drills and furnaces for a rate), `plan(force, surface, center, entry, rate, fuel, inserter)`: up to `DIRECT_MAX` (2) burner pairs a direct line (drill into furnace, inserter into chest; `place`, `places`, `b.direct`); more a belt line (`mode` "belt": drills, furnaces, a belt makeable now picked by lane budget, `fuel_min` from `fuel_use`: drills, furnaces and every burner inserter by the items it moves), or declined with the limit named (more than 16 drills; ore or fuel past one lane; no belt makeable now; fuel past `fuel_budget`, 3/4 of the character's hand-mining rate of the fuel, with no patch of the fuel near home). Past the budget with a fuel patch near home: `fuel_drills` (burner drills covering the whole line's fuel and their own, ×1.25), `fed` "fuel from its own <fuel> drills"; `over_budget` keeps the limit for `belt_line`'s `NO_FUEL_SITE`. One per-drill rate (`size`) for the cutoff and the size. Old records without `mode` stay direct. |
| `belt_line.lua` | Belt lines (docs/plans/belt-lines.md, first slice): one compact row, four orientations (frame.lua), nearest home first, searched over calls (`step(rec, goal, home, avoid, all)`, state in `goal.belt_search`: scan, sort, fuel scan, then 150 cheap candidates and 4 room checks or one feeder search a call; `CORNERS` 800, `TRIES` 50, drills and belt row checked first; then, with no compact row, patch-fitted rows: explicit drill slots touching the ore with 2 game hours of ore under each and nothing built on them, up to `FIT_SKIP` 4 skipped, rows the compact phase rejected left out, the best `FIT_KEEP` 40 ranked by ore amount, shorter belt, distance from home and frame, checked in full (`belt.fitted`); `all` runs the worst case, under 15 ms a call): drills on the resource (four tiles of it, no other) dropping ore on the belt's left lane, a fuel chest and inserter at its head putting fuel on the right lane, an inserter per furnace off the drill tile in front of it (the furnaces end with the drills), an output inserter and chest per furnace; every part buildable and warm (`NO_SITE`, `NO_WARM_SITE`). With fuel drills: no chest; a feeder (`feeder_shapes`/`feeder`: straight or one elbow, at most 20 tiles, sideloading into the fuel lane at the belt's second tile; drills fully on the fuel resource dropping onto it; rows with no fuel within reach of their head skipped; `NO_FUEL_SITE` after 5 rows with room), built first; `autopilot` `M.feeder_fuel` takes the line's own burners' fuel off its backed-up tiles only (`belt_only` take steps), where it would otherwise be mined by hand; feeders stay out of avoided areas. `step` (the block with `belt`, `cells`, `outputs` once found), `places(goal)`, `fuel_chest(rec, goal)`. Requires nothing that requires it. |
| `outpost.lua` | Mining outposts for the `mine_patch` tool (docs/plans/outposts.md commits 2-4): `add(rec, args)` (NO_PATCH at once), `step(rec, goal, avoid, C)` (stepped search: kit, seed, scan, flood, rank, check), `evaluate`, `decide` (build, fuel chests by watermarks), `describe`; `goals.lua` and `cells.lua` hold the hooks. Electric (poles ranked by coverage and wire reach, `cells.pole_line`) or burner (fuel lanes), one row or two shifted rows into one chest; blockers NO_PATCH, NO_POWER_OR_FUEL, NO_ROOM, RATE_LIMIT before building. |
| `bus.lua` | Generates main-bus pieces and spatial reservations: `geometry`, `base`, `slot`, `power`, `riser`, `labs`, `corridor`, `area`. Does not execute jobs itself. |
| `frame.lua` | Local coordinates for rotated or mirrored layouts: `make`, `vec`, `unvec`, `at`, `dir`, `box`. |
| `power.lua` | Water search and steam geometry: `nearest_water`, `shore_next_to`, `spot`, `plant` (both with `avoid`: fluid lines' blocks), `grown`, `growth_area`, `growth_dir`. |
| `pollution.lua` | Measures the cloud and its proximity to nests or the known boundary. `status`, `threatened`, `limited`, `scout`, `manage`, `release`, `summary`; pauses and resumes owned drills. |
| `marks.lua` | Map pings and chart tags. `record` keeps the last 5 `[gps]` links per engineer in `storage.pings[engineer id]` (public `on_console_chat` for every engineer, `/ai` and window messages only for the one addressed), only from its owner or `util.may_talk` players on its force and surface, rechecked on read; `parse` is the one strict parser; `annotate` turns a message's `[gps]` into `(x,y)` and appends the speaker's pings of the last 2 minutes; `list` is the `marks` tool (pings, the force's chart tags within 256 tiles, 10 nearest). `test_chat` (bridge, test worlds) stands in for chat. |
| `tasks.lua` | The task queue: job tool calls run one after another ahead of the build order; finished tasks ride along, failures pause the queue and wake the AI. `queue` tool; owner controls via `act` (cancel, pause, resume, clear, up, down, now). |
| `tips.lua` | The game's Tips and Tricks for a surface's planet, from the `mod-data` copy `../data-final-fixes.lua` makes: `for_surface` (change-surface or planet-unlocking research trigger, `[planet=X]` tag, simulation planet, or a dependency on one; window order), `get`, `text`, `localised` (the `tips` op's raw-printed texts, 19 parameters per level). Prototype-only cache. |
| `compat/` | Compat packs (docs/decisions.md): what a supported mod needs that prototypes and the map can't give. `loader.lua` requires a pack only when its mod is in `script.active_mods` (the same on every peer) and forwards the hooks, which do nothing with no pack: `loaded`, `tips(surface)` (merged into the `tips` op by `bridge`), `built(entity)` (from `jobs` place), `removed(unit_number)` (from `jobs` pickup and `control.lua`'s died/mined handlers), `tick` (from `control.lua`'s `on_tick`), `heats(surface, name, position)` and `site_bonus(surface, tower, cells)` (from `farm.lua`'s site choice). Packs register no events. `obsidiax.lua`: six plain English tips (the sixth: tower harvests on frozen ground also give ice), `heats` (our builds within 4 tiles of lava), `site_bonus` (plantable cells on frozen-obsidiax-tile/-foundation), for the obsidiax surface, and Obsidiax 1.0.30's lava heating for our builds (its hidden `obsidiax-heat-pipe` at 800° under a building within 4 tiles of lava, kept hot one entry a tick (recreated when the spot has none), removed with the building; `storage.compat_obsidiax`); with another Obsidiax version the heating is off and tick removes our heaters. |
| `world.lua` | World profile from the loaded game (any mods), around home: static (resources, tile fluids, spoils) and dynamic (nature, makeable machines and materials, fuels, imports, research by doing) facts, as `brief` and `status` text. On request only (`/ai world`, `world` op); goals never read it. `frontier_facts`: the research frontier as data for `milestones.lua`. |
| `unlock.lua` | The one research-trigger executor (goals' research and keep-busy): mine one mature target, craft only what's left, build at a legal spot; explicit codes for what it can't do. |
| `milestones.lua` | Keep-busy off Nauvis: `choose(snapshot)`, a pure selector of the next intent (trigger, automate a pack, research, recycle, import, idle) from `world.frontier_facts`, cached per owner/force/surface/home (`next`, `current`). |
| `salvage.lua` | Carries out the `recycle` intent: one recycler fed by hand on a pole and lightning rod near home, parts salvaged by hand, then the craft trigger or a small lab technology; nil, nil when the owner has to be asked. `goal_step` runs a `recycle` goal (goals.lua `add_recycle`, cells' `decide_goal`): the same site plus a chest under the pole, products carried into it; `goals.evaluate` counts the chest, COMPLETE at N (rate x 5 minutes, 1-100), "collected by hand-fed recycling", no measured rate. **Sorting cell** (`R.sort`, `goals.add_sorting`): a goal for copper-plate (or automation-science-pack, `R.sci`) once `electronics` gives the plain `inserter` builds instead two recyclers (scrap chest -> inserter -> recycler 1 -> buffer chest, where a recycler drops what it makes), filtered inserters (the plain inserter has 5 filter slots; chests have none) sorting the buffer (gears; low-density structure straight into recycler 2; the rest to an overflow chest) and recycler 2's buffer (copper plates; the rest to a second overflow), two poles, a rod and up to 2 accumulators; with `sci` an assembler takes the gears from the buffer and the copper from its chest into a pack chest. Scrap is mined and put into the input chest by hand; full overflow chests are emptied by the engineer. RATE_LIMIT before building from `salvage.UPTIME` (measured 6/22/34%). |
| `danger.lua` | Threat assessment of a spot or a straight route: nests and worms by prototype attack range, roaming enemies, repeated deaths. Used by `walk_to` and corpse recovery. |
| `corpse.lua` | Remembers the engineer's corpse (`on_post_entity_died`), goes back for it after respawning when the way is safe (quiet `recover` job), otherwise tells the owner once; `recover_corpse` tool for the owner's decision. |
| `base_supply.lua` | Using the base (docs/plans/use-the-base.md), behind the map setting `ai-engineer-use-force-production` (`on`; `drop` when switched off). The engineer's force's production within 64 tiles: furnace/assembler outputs, plain chests fed by an inserter from a same-force machine or belt (vetoed by any inserter picking up from them, a loader beside them, another kind of feeder; all chests fail closed when an inserter's reach can't be read from prototypes or is past 6, `reach`), terminal belt tiles unloaded into such a chest; never goals' areas, farms' harvest chests or belt lines' fuel chests (any owner; a belt tile with its chest), `reservations` (memoized per tick, with a stamp)/`reserved`. Incremental discovery from `tick`: 8-tile cells counted then listed, at most 8 cells and 12 units a tick (counts, listing, entities, inserter queries and reads, stock snapshots), cells in `storage.base_supply` with positions, inventories and stock snapshots (rescanned after 60 ticks, served up to 600; `request`, `forget`, `touch`, `prune`). Per-engineer views (`around`, `ready`, `build_views`: entries in range indexed by item, made across ticks, kept while the engineer stays, remade in the background). `find` (one pass over the item's holders by snapshot, the choice read live; nearest covering past floors, else fullest; belts last; ties by unit number), `available`, `surplus` (tool calls only), `withdraw` (full recheck, floors 5/1/1, receipt, snapshot updated), `classify`, `sources` (tests). Used by `jobs` (the acquisition order: own tier, errands, `stocked`), `autopilot` (`M.base`, `M.from_base`) and `tools`. |
| `stash.lua` | Surplus storage when space runs out. `chests` and `decide`; creates chests near home and outside reserved areas. |
| `triggers.lua` | Credits crafting by the playerless character toward technologies unlocked by crafting. `update` compares the queue; `reset` prevents cancellations from counting as production. |
| `gui.lua` | Private owner panel, conversation, notes, input, status, autopilot switch, and size. `open`, `refresh`, `toggle`, `log`, `note`, `status`, `take_input`, `tick`, `clear`; the owner layout's model list (`aie_model`, by name from its tags; pending shown beside it; never in guests' windows): `show_models`, `model_choice`, `models_of` (set by bridge). |
| `roster.lua` | An owner's engineers (step 5): the one set of handlers behind `/ai list|select|create|remove|assign|unassign` and the window's picker (`command`, `gui_action`, bound to the displayed engineer); `cap` (setting `ai-engineer-max-per-player`), `accessible`, `selected`, `picker`, `create`, `remove_engineer` (job stopped, craft ingredients and carried stacks handed back by native stack transfer or spilled and verified, records, cameras, layout index and revisions released), `assign`/`unassign` (grants by engineer and player), `player_removed`. Access is `util.may_use` (owner, blacklist, assignment, settings). Replies are locale keys `[ai-engineer-roster]`. |
| `director.lua` | Tracking camera and timelapse captures, of the selected engineer (`film_engineer`). `cam_command`, `timelapse_command`, `tick`, `player_left`, `engineer_removed` (a removed engineer's viewers are let go). Independent of the planner. |
| `util.lua` | Distances, rounded positions, directions, inventories, recipe-category compatibility, nest safety, placement, drill output targets, name suggestions, errors, and events. |

### Entry point, persistence, and clock

`control.lua` initializes `storage` both when creating a game and when changing configuration. Its main tables are:

| State | Contents |
|---|---|
| `apps`, `pairing` | Application → owner index; code → application and creation tick. |
| `engineers[id]` | Record `rec`: id, owner (player index), number (display #), entity, name, job, crafting, owned buildings, automatic state, reminder, and pending orders, among others. |
| `events`, `seq` | Event queue with a global sequence; each event is addressed to an engineer (`engineer`, its `owner` kept for the app that reads it), with type, data, and tick. |
| `path_requests` | Mapping of asynchronous path requests. |
| `keep_busy`, `ai_turn` (by engineer id), `options` (by owner) | Autonomous activation, the application's latest turn signal, and the app's `cheats` option. |
| `goals[id]` | Goal registry with a counter and stable identifiers. Created on demand. |
| `chat_log`, `status` (by engineer id) | Interface conversation and status. |
| `schema`, `next_engineer` | Storage layout version (2: engineers by id) and the next engineer id. |
| `cams`, `timelapses`, `session` | Recording and camera; game-session identifier used by the application. |

Production layouts, reservations, retries, and progress are retained in the engineer's state, especially `rec.auto`; owned entities are tracked in `rec.built`. Progress is not reconstructed by assuming a job succeeded: the world is inspected again.

* Every tick: `jobs.tick`, `gui.tick`, `director.tick`.
* Every 30 ticks: `autopilot.tick` (half a second at 60 ticks/s).
* Every 120 ticks: respawn check for dead engineers with a connected owner.
* Path completion arrives through `on_script_path_request_finished`.
* Deaths record attacks, emit notifications, and retain the surface of death. Completed research and the owner's death also generate events.

## RCON interface and player actions

The application sends `/aie <json>`. The command rejects calls with `player_index`; it parses JSON and responds through `rcon.print` with JSON. `bridge.handle` protects dispatch with `pcall`: response `{ok=true,...}` or `{ok=false,error=...}`. Domain errors are raised with `util.fail`.

| Operation `op` | Arguments besides `app` | Result / effect |
|---|---|---|
| `hello` | None. | Mod version, session, tick, pairing, and connected owner. |
| `pair` | `code`: six digits. | Registers a pairing request; the player confirms with `/ai-pair`. Expires after ten minutes of game time. |
| `poll` | `after`, `thinking`, `cheats`, `build_after`. | Owned events after `after`, sequence and engineer (with its `name`), crafting, and autopilot state; log lines after `build_after`. Updates permissions from the supplied booleans: these are not cumulative options. |
| `tool` | `name`, `args`. | Executes a tool; wraps its return value in `result`. Requires pairing. |
| `tools` | None. | Sorted tool names. |
| `say` | `text`, `progress`. | Engineer message in the panel; responses not marked as progress also go to chat. |
| `log` | `text`. | Terminal note in the interface. |
| `status` | `text`. | Updates the status displayed by the panel. |
| `test_spawn` | Optional `position`. | Creates an engineer with owner `0`, without a player. Only on a server that no player has ever joined. |
| `test_message` | `text`. | Simulates a message from owner `0`; requires test pairing and no players. |
| `test_keep_busy` | `on`. | Changes test autonomous mode with the same restrictions. |
| `test_plan` | `fixture`, `item`, `rate` (default 60), `recipe`, `supplied`. | Resolves a synthetic recipe/technology graph (typed fluid ingredients, tiles, pumps, machines' fluid boxes); only without players. Builds nothing; `refused` lists what the executor would refuse. |

Pairing maintains a single application per owner and creates the engineer if missing. Messages and events share a sequence; `poll` filters by owner. Players the map settings allow (`util.may_talk`) can direct messages to the nearest engineer on the same surface, be given items and receive its replies. It does not make them owners.

Local actions:

* `/ai` without text opens/closes the panel; with text it goes through `bridge.player_says`. Messages are limited to 2000 characters.
* `/ai-pair <code>` confirms pairing.
* `stop` and recognized variants for stopping following are processed locally; `stop` also pauses goals. Do not confuse this flow with the `stop` tool, which cancels a job/order but does not cancel all goals.
* `clear` starts a new conversation and stops the engineer; it does not reset the game or delete the factory.
* The autopilot checkbox updates `keep_busy` and reinitializes the relevant parts of the planner.
* `/ai-cam [zoom]` toggles tracking or adjusts zoom. Parks the player's body in a protected state and uses spectator mode; restores the body on exit.
* `/ai-timelapse [follow|wide|both] [seconds] [wide-view zoom]` starts captures; with no arguments while recording, or with `stop`, stops them. Defaults: 3 s, 1920×1080, JPEG quality 90; tracking centered on the engineer and a fixed wide view where the owner started. Does not require enabling the camera.

## Complete tool catalog

Item, recipe, and technology names are Factorio's internal identifiers, not their translations. In this table, “optional” does not imply that the Lua handler performs exhaustive validation: the application also validates types against its schemas. Coordinates refer to the engineer's surface. Build direction: `0` north, `1` east, `2` south, `3` west.

### Queries and immediate actions

| Tool | Arguments | Effects, return value, and limits |
|---|---|---|
| `observe` | Optional `radius` (24). | State, inventory, weapons, job, queue, goals, and automatic progress; resources, nature, buildings, threats, water, and pollution. Radius restricted to 8–64; up to 30 detailed buildings. Also summarizes building types and available products within 256 tiles, with up to five positions per available product. |
| `find` | `name`; optional `limit` (3). | Searches for resources, entities, or sources of an item; accepts mining aliases. Up to 10 results **per entity type**, radius 512 over explored/generated terrain. `name="water"` searches tiles and returns shoreline and possible power positions/directions. |
| `recipes` | `item`. | Up to five recipes producing the item: ingredients, time, amount, unlock, handcrafting, and number craftable now. |
| `items` | Optional `group` or `search`. | Without arguments lists groups; by group lists subgroups/items; searches words and aliases across name, type, and groups. Maximum 150 items; `group` takes precedence over `search`. Omits hidden items and blueprint parameters. |
| `inventory` | None. | Inventory, free/total slots, weapons, and crafting queue size. |
| `craft` | `recipe`; optional `count` (1). | Queues up to the craftable amount; does not smelt or allow non-handcrafting categories. Checks research, warns about missing ingredients and products already available in machines. `count` counts recipe executions, not necessarily final items. |
| `research` | Optional `technology`. | Without a technology queries; with one starts/adds research for the force. Requires prerequisites and rejects action-based technologies. Returns percentage progress, up to 15 laboratory options, action-based unlocks, and laboratory diagnostics. |
| `plan` | Optional `goal`, `per_minute` (10/min). | Informational plan: next action, technology path, required science, and machines/supplies. `goal` can specify a technology or item; without it follows science and silo progression. Does not queue research or jobs. |
| `goal` | `action`, `item`, `per_minute`, `recipe`, `id`. | See the goal lifecycle. Default action: `add` if `item` is present, otherwise `status`. Default normal rate: 15/min; if supplied, normalized to an integer ≥1. |
| `stop` | Optional `crafting`. | Cancels the active job, preparatory construction for an order, and a suspended order. With `crafting=true` also cancels the crafting queue, without counting cancellations as production. Returns what it stopped. |
| `remind_me` | Optional `seconds`, `note`. | One pending reminder per engineer; replaces the previous one. Default 60 s, limited to 10–600; note up to 200 characters. Later emits `reminder`. |
| `cheat_items` | `item`; optional `count` (1). | Only with `cheats` enabled by `poll`. Inserts items, minimum integer 1; reports the actual amount and fails if none fit. |
| `run_lua` | `code`. | Only with `cheats`. Executes Lua with access to game globals, `engineer`, `owner`, and captured `print`. The environment separates global assignments; **it is not a game-permission sandbox**. Up to 20 prints of 500 characters, return value serialized to depth 4 and truncated to 2000 characters. |

### Asynchronous jobs

| Tool | Arguments | Job and behavior |
|---|---|---|
| `walk_to` | `x`, `y`. | `walk`: walks to the destination, checking nest safety. |
| `follow_me` | None. | `follow`: continuously follows the owner; does not finish merely by arriving once. |
| `come_to_me` | Optional `player`. | `come`: approaches the owner or an allowed player and finishes; updates the destination if they move. |
| `mine` | `name`; optional `count` (10). | `mine`: resolves the desired entity or item; accepts `tree/trees` and `rock/rocks`. Counts what is obtained, searches for other sources if depleted, and avoids hazards. Does not allow requesting more than 10 manually mined units of an item from a resource deposit; trees/rocks requested by name are different. |
| `place` | `item`, `x`, `y`; optional `direction`, `recipe`, `belt_type`. | `place`: approaches, clears trees/rocks/loose items, moves the character aside, and places. Can craft the piece and gather supported materials if missing. Snaps to the prototype's grid. `recipe` is only for an assembling machine and must be unlocked; `belt_type` allows underground endpoints. Rejects drills that mix resources and diagnoses input/output. |
| `pick_up` | `x`, `y`. | `pickup`: picks up/mines an entity near that position; needs space and may fail or time out. It is not instant transport or relocation of buildings while preserving their state. |
| `insert` | `x`, `y`, `item`; optional `count`. | `insert`: inserts items into a building; with an amount, can gather/craft what is missing or prepare drills. Works in batches of up to 200. Without an amount uses available stock. Burner drills only accept coal as fuel through this flow. |
| `take` | `x`, `y`; optional `item`, `count`. | `take`: extracts from building inventories; without a filter takes available contents. With an item, can collect from belts near the destination. Respects capacity and returns the actual amount. |
| `give` | `item`; optional `count`, `player`. | `give`: gathers stock, waits for production, crafts/smelts or sets up mining, and approaches the recipient to deliver. Defaults to the owner; `owner`, `me`, `you`, and equivalent aliases are normalized. Other players require the corresponding permission. |
| `steps` | `steps`: list of 1–20 tables. | Sequence with `action` and its tool's arguments. Only `walk_to`, `mine`, `place`, `pick_up`, `insert`, `take`, `give`. Each step starts after the previous one and sees the updated inventory; a single final notification or first error, with step context. |

`jobs` also has internal `collect` and `craft` operations, used when producing orders; these are not additional public tools or actions accepted in `steps`.

While `rec.starter` or `rec.held_order` exists, `craft`, movement, mining, placement, pickup, transfers, and sequences are rejected: the order is preparing or resupplying itself. Queries remain possible; to change the assignment, it must be stopped first.

## Execution flows

### Jobs, navigation, and item orders

1. `bridge.tool` → `tools.run` → `jobs.start`. The job stores its type, normalized arguments, and description in `rec.job`.
2. Approaches request an asynchronous path; `path_finished` delivers its waypoints and `tick` updates movement, mining, or transfers.
3. A `give`/`insert` order first searches inventory and nearby supply: furnace/assembling-machine outputs and chests, including buildings fed by drills.
4. If material is missing, it expands handcrafting, smelting, and collection into internal operations. Manual smelting uses batches of 50 ore units; the furnace is not assumed to take ore from the character.
5. If it exceeds the manual allowance and mining capacity is missing, `wait_for_drills` retains the order in `rec.starter`. `autopilot.starter` gathers and builds what is needed even with autopilot disabled. It then restarts the order with `drills_ready`.
6. Large orders, above 50 missing units in the supported ore/plate cases, seek at least three drill-furnace or drill-chest pairs; small ones can use one per resource. Large-scale startup includes coal supply.
7. During a long delivery/insertion, every 300 ticks the job may be set aside in `rec.held_order`, a fuel trip made, and the job resumed. `jobs.resume` restarts walking and adjusts clocks so the trip is not attributed to a stall.
8. On completion, movement/mining stops and `job_done` or `job_failed` is emitted. A job with `auto` metadata calls `autopilot.finished` instead of waking the model.

Relevant limits: movement stall after 120 ticks, two path retries; mining without progress for 90 ticks switches targets. The global option `ai-engineer-teleport-when-stuck` allows teleport rescue; it is not normal movement. Steps have a three-minute limit; waiting for production has its own 30-minute limit, and building pickups, ten seconds. Supply is normally searched within radius 100.

Results can be partial because of insufficient space, depleted sources, or a full destination: read the amount and note, rather than always presenting the requested amount as delivered.

### Informational planning (`plan.lua`)

Builds an index from products to recipes, excluding hidden recipes, recycling, parameters, and barrel filling/emptying; avoids recipes that consume their own product. Prefers known recipes, then matching names and main product. Chooses machines the force can build and considers speeds/categories, avoiding circular startup dependencies when an alternative exists.

Resolves the target technology and its prerequisites, sums science along the path, and expands ingredients into per-minute rates. Presents raw materials, machines, and a contextual next action: action-based unlock, unbuilt laboratory, already active research, or technology to start. Limits depth to 15 and technology output to 25 entries. These are capacity estimates: they do not guarantee physical placement, power supply, or automatic execution.

### Persistent goals (`goals.lua` + `cells.lua`)

`goal add` requires `item` (a valid item or fluid, or `mall`) and accepts `recipe` to pin the product's recipe. An equivalent request reuses the existing goal instead of duplicating it. `status` without `id` lists goals; with `id` returns details. `pause`, `resume`, `cancel` require `id` and compatible states. Changing state stops the automatic job associated with that goal, if any; **it does not dismantle machines**.

The planner uses AND/OR search: a product can have several recipes; each recipe requires all its ingredients, research, a machine, and a compatible surface. Compares alternatives by blockers, research, name match, and size; maximum depth 12. The real graph and synthetic test graph use the same resolver.

Each goal has stable tasks:

| Task | Condition checked in the world |
|---|---|
| `RESEARCH` | Technology completed. |
| `POWER` | Power source/network available. |
| `SUPPLY` | Supply of the required resource. |
| `BUILD` | Enough machines for the recipe, with working power/fuel. |
| `VERIFY` | Measured actual production, not merely the existence of buildings. |

Main goal states: `ACTIVE`, `COMPLETE`, `BLOCKED`, `PAUSED`, `CANCELLED`; tasks add states such as `AVAILABLE` and `VERIFYING`. Evaluations are spaced 120 ticks apart. Verifying a rate observes one minute of production and requires at least 80% of the requested rate. Rebuilt-machine counters accumulate to avoid artificial regressions. The mall is verified by production of its products, not by a single global rate.

**Farms** (`farm.lua`): a goal for a plant's product (or a seed) with no recipe here becomes a farm goal when an agricultural tower can be used now (`goals.farm_plan`): one BUILD task (tower, inserter, chest, poles for an electric tower) and a VERIFY task completed by the first harvest in the chest. `fed` says "planted by a tower (<tower> at …); seeds: finite (N <seed> left)" or "self-seeding"; never a self-running line when seeds don't come back.

Where the engineer can't supply electricity (no power source near home and no water tiles for steam), the goal graph takes burner machines before electric ones (`plan.machine_for`'s `ctx.unpowered`), blocked on their fuel when nothing gives it yet (NO_FUEL names the recipe that would give it, its research and the first step: `g.fuel_hint`). A burner column on a freezing planet goes only where every part stays warm (`cells` `find_column`: also searched around the nearest liquids and heat source, in any of the 8 frames).

**A fuel nothing gives yet but a recipe makes** (Obsidiax's cubes): where `g.fuel_plan(nf)` finds the recipe giving a fuel the burner burns (the least research away; by action, or lab research when the goal already does lab research), `resolve` doesn't block on NO_FUEL: the research to every such recipe (iron and copper bacteria) goes first in the goal's list, its trace says "<machine> burns <fuel>: made by <recipe>". The plates and the fuel are then smelted by hand where that gives most: `autopilot.smelt_recipe` picks, among the enabled one-ingredient recipes, the best yield per ingredient, in the stone furnace or in a burner machine `hand_machine` finds for its category (Obsidiax's foundry: 1-10 plates and 5 cubes for 5 bacteria against the furnace's 1-3); `hand_smelt` places it where it stays warm (`hand_spot`: round home, the nearest liquids and heat; `cells.stays_warm`), takes its first fuel and machine from a starter chest (`starter_takes`), sets the recipe (an empty machine is switched to the next one by an `insert` step's `recipe`), and collects from it like a furnace (`hand_spots` in `survey`). Maintenance tops a burner up to `OTHER_FILL` of a fuel the world doesn't give from what the engineer holds, and gets it with `get_items` (smelted by hand, above) when it holds none. An ACTIVE goal with no job keeps what it waits for (`goals.note_waiting`, from `cells.decide`): `goal status` says "waiting: <what> (for N min)", and a material nothing here gives any more (`there's none within …`) for `WAIT_BLOCK_TICKS` turns it BLOCKED `NO_MATERIAL`.

The cell executor supports assembling machines without fluids and suitable single-ingredient furnaces; `fluid_line.lua` builds one more shape: the plan's only recipe taking one fluid pumped from its tiles (no item ingredients, no fluid products) in one assembling machine (`goal.fluid`; BUILD complete once the pump feeds this machine and its output inserter and chest stand; VERIFY counts this machine's `products_finished`; a rate needing more than one machine is refused). The line's pipes may go underground (pipe-to-ground pairs, `F.grounds`) and its layout is planned a slice a tick. Anything else with fluids (oil chains, recipe-made fluids, mixed feeding) is refused as `UNKNOWN_CAPABILITY` "... building that isn't supported yet". Consequently, a product/fluid recognized by the planner may be **blocked from construction**: recognizing recipes does not mean an executor exists for oil, fluids, or every mechanic from other mods. Blockers explain insufficient research, surface compatibility, machines, placement, or execution support.

A column places machines four tiles apart, poles, insertions between neighbors, and output to a chest. Reorders recipes to maximize direct connections and can dedicate a side belt to a shared component. Reserves two growth cells. Replenishes ingredients in batches of 30 crafts when below ten; carries by hand what does not arrive through inserters/belts. Mall chests are limited to two stacks.

`PLAYER` goals are serviced with autopilot **on or off**; `AUTONOMOUS` only when it is on. `COMPLETE` continues to receive supplies and repairs: it does not mean the line is abandoned. Repeated job failures can block a goal; certain autonomous execution blockers are retried every five minutes, up to three times. Re-enabling autonomous mode allows blocked goals to be reconsidered.

### Autopilot and starter base

Before choosing another job, it inspects owned buildings and their actual roles: mining pairs, coal loops, furnaces, chests, power, laboratory, science, and belts. In old saves it can adopt buildings without a known builder, but only when there is one engineer, to avoid ambiguous ownership.

General priority of `decide`:

1. Maintenance; with autonomy, also defense, exploration, and repair.
2. Free inventory space through storage, if appropriate.
3. Migrate previous columns to the bus when available.
4. Owner goals.
5. Drill preparation for a pending order.
6. With autonomy: starter base, power, laboratory, research, and science.
7. After startup: boiler feeding, power expansion, mining/smelting lines, electrical upgrades, demand-driven expansion, radar, more science, and new goals.

Startup uses drill-furnace pairs for iron/copper, drills feeding chests for stone, and coal loops. Then it assembles a pump, pipes, boiler, engine, poles, and laboratory; researches automation, logistics, and electric drills, builds red science, and connects coal to boilers by belt. Maintains existing installations while building replacements; then picks up old installations.

Automatic jobs must not compete with a model response: `poll` with events or `thinking=true` and messages mark `ai_turn`; three seconds of silence are required before choosing a new job. It also does not start another while there is a job, crafting, or an active pause. This wait does not suspend all monitoring: pollution, incremental planning, and maintenance checks can continue.

Expensive planning of fields, smelting, and routes is divided into persistent steps (`lines_work`, `lines_step`), rather than completed entirely in one tick. The belt router penalizes turns, reserves areas, and can use underground belts if researched. It only considers removing owned buildings explicitly marked removable; it tries to preserve power supply when changing poles.

Initial line configuration: four iron drills/six furnaces, two copper drills/three furnaces, and one coal drill. Expansion measures usage and saturation: extends smelting columns and fields according to demand and ore availability; does not expand indiscriminately. Electrical load guides upgrades: new-drill limit around 60%, power growth from 75%. Boilers use two engines, and space is left for later rows.

### Bus, power, and geometric reservations

`frame` represents the transformation with matrix `{a,b,c,d}`: world displacement `(a*x+b*y,c*x+d*y)`. The inverse is the transpose for rotations/reflections. This allows the eight bus orientations, with subfactories on either side; public directions remain 0–3.

In the bus's local frame, rows 5 and 7 carry plates and row 6 coal. It has eight slots of 13 tiles and reserves a depth of 28 for subfactories. Splitters draw from both plate belts; a column's feeder carries one plate type per lane. Assembling machines and inserters only take ingredients for their recipe.

`bus.geometry` derives the frame from smelting and supports legacy geometry from saves. `base` extends sources and creates chest takeoffs; `slot` adds an extension and branches without duplicating splitters from earlier slots; `power` links poles. `corridor` reservations prevent poles from obstructing belts, underground belts, and branches.

Science travels up through `riser`, crosses under the bus, and side-loads onto its belt, one pack type per lane. There are three laboratories on the other side. Previous hand-fed columns can be dismantled and rebuilt on the bus; old red science is not removed until the new setup supplies the laboratories.

`power` searches for water in rings out to 512 and distinguishes water tiles, walkable shoreline, and pump orientation. `plant` tries to move the boiler inland using up to 14 pipes and reserve growth space; if it cannot find that arrangement, it uses a closer one that fits. An additional 24-tile strip is kept clear. Trees and rocks usually count as clearable; water, ore, and buildings are not free space for plant reservations.

### Pollution, defense, and survival

`pollution` measures actual pollution in 32-tile chunks, not a predictive simulation. Considers values above 1 polluted; observes nests within 640 tiles of home and updates every 30 seconds. Maintains a base buffer of two chunks, enlarged on sparsely wooded terrain and before turrets are available. Prepares defenses two chunks before the threshold.

When pollution gets too close, it restricts polluting buildings and disables drills through `disabled_by_script`; keeps at least two iron drills and one copper drill. Prioritizes stopping stone and surplus coal. Waits two minutes before further pauses if the danger does not worsen; resuming requires five minutes of safety margin and restores one machine every three minutes. When autonomy is turned off, `release` releases paused drills. Explicit owner goals are not subject to the same autonomous-expansion veto.

Without known nests, it checks whether the cloud is approaching the revealed boundary and requests exploration; on a server without a charted map, it uses generated terrain as a reference. Radar and the engineer's charting expand knowledge.

Recorded enemy attacks near the base guide turret placement; turrets are also prepared because of pollution. Ammunition is maintained and its research can be brought forward. Navigation/mining avoids nests and worms within 40 tiles; mining is interrupted by nearby hostile units (24). The character defends itself against mobile units with weapons; it does not try to assault nests with a pistol.

`engineer` provides a burner drill, a stone furnace, and wood once; starting armament is a pistol and two magazines if a weapon is missing. Its care includes light armor, collecting up to two fish, and healing when appropriate. On death, inventory remains in the corpse; it respawns at the force's starting point on the surface where it died, never next to an endangered owner.

### Storage, interface, and observability

`stash` acts when fewer than six slots are free. Stores ore and obsolete/surplus machinery; keeps reference amounts of 100 stone, 100 wood, and 200 coal. Chests are owned, placed outside reserved areas, and have no neighboring inserters that would empty their contents. Automatic acquisition checks storage and mall chests before crafting or mining again.

The interface retains up to 100 entries; application notes are shortened to 300 characters. There are four panel sizes and log-tail tracking, temporarily suspended on mouse hover. The indicator distinguishes activity, thinking, idle, and alarm. It is not the plan's source of truth: that resides in `storage` and the world.

Important integration events: `paired`, owner messages, `job_done`, `job_failed`, `reminder`, `goal_done`/goal blockers, `engineer_died`, `engineer_respawned`, `research_finished`, `owner_died`. The application decides which ones open a turn; a research event can be presented on the next turn without waking it by itself. The automatic log retains the last 20 lines and allows incremental reading.

## Change guide

* New tool: add its schema to `catalog.lua` and its handler to `tools.lua` (the mod won't load with one missing), and record the change in `parity_catalog()` (`rust/crates/xtask/src/suites/util.rs`), which the `game` suite compares with the mod's catalog. If physical and long-running, implement a type in `jobs.lua`, rather than blocking inside the handler.
* New automation capability: distinguish recipe resolution (`goals`/`plan`) from physical execution (`cells`/`autopilot`). Adding recognition alone to the planner does not enable construction.
* Layout change: preserve frames, reserved areas, and compatibility with saved layouts; review `frame`, `bus`, `cells`, `power`, and the geometry sections of `autopilot` together.
* Crafting queue modification: call `triggers.update` before and after; when canceling, reset the snapshot.
* New persistent state: initialize compatibly with existing saves; old records may lack fields added later.
* Recipes in 2.1 have several crafting categories: decide machines and hand crafting with `util.categories`/`util.crafted_by` (any category matches) and `plan.recipe_machine`; `util.category` (the first) is for display only.
