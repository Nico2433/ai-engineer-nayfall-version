# Map of `mod/scripts/`

One line per file; each file's header comment has the detail. `cargo xtask check` fails when a file here isn't listed, or a listed one doesn't exist. Around this folder: [../codemap.md](../codemap.md).

**How it fits together.** `events/` registers the game's events and calls the modules. The app's requests come in through `net/bridge.lua`, which runs a tool (`tool/`) or an op. A tool answers at once or starts a job (`job/`), one per engineer, advanced every tick. `auto/` picks the next job when the engineer is free: the owner's goals (`production/`) always, its own build order with autopilot on. `combat/` reacts to attacks and runs the fights. `knowledge/` answers what this game and planet offer, from prototypes and the map. `core/` holds what everybody shares, and `crew/` the engineers themselves.

**Facades and parts.** A large module is a facade (`goals.lua`) and parts beside it (`goals_graph.lua`) that fill in the same table. Parts never require their facade. Hooks written from outside (`jobs.on_*`, `util.tower_ok`) are read through the facade when called.

## words: the sentences, made from reasons

Data decides, words only tell (docs/architecture.md).

| File | What it does |
|---|---|
| `words/init.lua` | `say(reason, to)`: the sentence of a reason ({code, facts}, a bare code, or an old save's sentence) |
| `words/classes.lua` | Which codes (or phrases) are of a class (searching, permanent, cycle, checking), and reasons compared |
| `words/combat_words.lua` | The templates of combat/'s codes, and of what of a unit's harm can't be read |
| `words/block_wait_words.lua` | The templates of a block waiting for enemies |
| `words/core_words.lua` | The templates of core/'s codes |
| `words/crew_words.lua` | The templates of crew/'s codes |
| `words/job_words.lua` | The templates of job/'s codes |
| `words/knowledge_words.lua` | The templates of knowledge/'s codes |
| `words/pos_text.lua` | A position in words |
| `words/rate_text.lua` | A rate in words, per second |
| `words/wing_words.lua` | The templates of a block's wings |
| `words/bounded.lua` | What a bounded site search adds to its refusal (`core/layout` gives it on) |
| `words/auto_words.lua` | The templates of auto/'s codes |
| `words/production_words.lua` | The templates of production/'s codes |
| `words/goal_words.lua` | The templates of why a goal is blocked or not as asked: blocks, outposts, farms |
| `words/by_hand.lua` | How to mine by hand, offered where no outpost can be built |
| `words/line_words.lua` | The templates of a fluid line's codes: its diagnosis and layout search |

## core: shared helpers, reached through `util`

| File | What it does |
|---|---|
| `core/barred.lua` | What an engineer is told not to use (`defense arm` without), asked by whoever chooses gear |
| `core/util.lua` | The facade: re-exports everything below |
| `core/access.lua` | Who may use an engineer; `bind_speaker` at poll time, `asking` for a turn or queued task; which app is whose |
| `core/budget.lua` | The tick's planning budget and the turns that share it between engineers |
| `core/containers.lua` | Which chests give stock and take it back; a vehicle's trunk and ammo slots |
| `core/copy.lua` | Table copies |
| `core/rings.lua` | The nearest tile of a resource by growing radii, a slice a call (outposts, salvage) |
| `core/enemies.lua` | Enemy kinds, where their bases are and which units a spawner sends |
| `core/event_queue.lua` | Events for the app, and the engineers' fixed order |
| `core/feeders.lua` | Which inserters and loaders take from, or put into, a building or a patch of tiles |
| `core/frame.lua` | Turns and mirrors a layout, so it can face any way |
| `core/group.lua` | Groups found by chain: a line of machines, a row of touching chests |
| `production/index_view.lua` | What `find` says of the base: makers, stores and ghosts by group |
| `production/group_read.lua` | A standing group (by inserters and belts) as the block check reads one |
| `production/group_judge.lua` | What limits a standing group and what would lift it: check, watch, say |
| `core/geometry.lua` | Positions, directions, boxes, tiles and chunks; the nearest of a list, sorting by distance, the middle; whether something can be built there |
| `core/inventory.lua` | Inventory contents; moves that keep each item's state |
| `core/labs.lua` | The one owner of labs: the types the force can make, which stand and whose, powered or fuelled, what is in them, which take a technology's packs |
| `core/standing.lua` | The one kept look at every chest, drill and lab of a force on a surface (600 ticks, told of builds and losses) |
| `core/put_away.lua` | Ordered deposits left alone by automatic work, except in chests fed by drills, inserters or loaders |
| `core/drills.lua` | The one owner of "which drill feeds what": where a drill drops, the drills feeding a machine or chest, what drills feed round a spot, the ore under one |
| `core/layout.lua` | Which way an inserter faces; which item places which entity |
| `core/names.lua` | Natural item names, how a name is compared, and guesses for wrong ones |
| `core/handcraft.lua` | The pure rules of hand-crafting: can it, how many now, what a craft makes, which recipe, what a recipe tree takes, the ore for what is smelted |
| `core/proto.lua` | Recipe categories, machine status names, drill targets, fuel categories, item lists by prototype, which recipes make or take an item, which technologies unlock a recipe |
| `core/grid.lua` | A piece out of an equipment grid into an inventory and back, and its burners fuelled |
| `core/gone.lua` | Whether a saved name is still in the game, and where a saved table holds one that isn't |
| `core/guard.lua` | Where every event, command and remote function is registered: an error in one is said in the log and, once, to the owners in the chat, and the game goes on |
| `core/kept.lua` | Every key of `storage`: who writes it and what it is kept by; empties it when an engineer, a player, a surface or a team goes, and moves it when a surface is renamed |
| `core/job_chain.lua` | The job an engineer does and the ones waiting on it, in one walk |
| `core/steps.lua` | How many steps one `steps` job takes, and cutting a longer list |
| `core/rates.lua` | How fast things work, with the productivity that applies: what a drill or a well gives, what a craft gives with productivity, burner fuel, rounding machines up |
| `core/status.lua` | What a machine's status means, for sums over machines (`kind`) |
| `core/spider_aim.lua` | A spidertron's targeting while engineers switch it: switched here, and the owner's setting put back by the last holder; its own clock entry gives it back |
| `core/turret_filter.lua` | What a turret shoots first: a siege's target filters, put on and taken off |
| `core/gun_proto.lua` | A prototype's attack_parameters and vehicle guns, read once per load (the game builds them anew at every read) |
| `core/lightning.lua` | Where and when lightning strikes, the rods held, whether a long walk waits for dawn |
| `core/smelter.lua` | Recognizes furnaces, indexes what they smelt, sets recipes for those that need one, and says how long its work takes and why it stopped (`patience`, `stalled`, `holding`) |
| `core/staged.lua` | Once-per-load prototype tables built a slice a call |
| `core/built.lua` | The engineer's own buildings (`rec.built`, every planet's) and their groups by surface and type (`rec.built_index`): the one place that writes both. Readers get those of the surface the engineer stands on; `everywhere` gives all |
| `core/sorted.lua` | Tables in a fixed order |
| `core/where.lua` | Where an engineer works from (`home`), where the base is as whoever asks means it (`base`, read off the force's buildings and kept in `storage.bases`), and who owns it |
| `core/walkable.lua` | The ground one can walk on round a spot, flooded from its middle: whether a way leads out, where a new body may stand; a wide pocket in tiles, a share a tick |
| `core/catalog.lua` | Every tool's name, description and schema |

## crew: the engineers

| File | What it does |
|---|---|
| `crew/engineer.lua` | Facade: the engineer is a character entity owned by a player |
| `crew/engineer_body.lua` | Identity, spawn, respawn, saved body color, labels, leaving a vehicle; the hand that mines |
| `crew/motion.lua` | How a body and its vehicles move: every step, pedal and spidertron's way is written here, and every path asked (where to is chosen by who asks) |
| `crew/engineer_care.lua` | When unarmored, chooses held armor before hand-craftable armor from the prototypes; fish and healing |
| `crew/engineer_kit.lua` | The starting kit, by planet |
| `crew/engineer_migrate.lua` | Old saves: engineers get ids, and a home that is another planet's becomes one of its own planet |
| `crew/engineer_reflex.lua` | Shooting back at the nearest enemy, or beside who it follows; lets go of a held trigger when somebody of ours walks into the line |
| `crew/shot.lua` | What it fires at and with which gun: the gun in hand, the priority target; doesn't shoot when it would hit its own, nor by itself at a player who hasn't struck it; keeps the priority gun for the nests and worms of who it follows |
| `crew/roster.lua` | Selection, creation, removal, naming, assignment and `/ai color` for the selected engineer's owner |
| `crew/memory.lua` | Chests by role, vehicles, places with a radius, ship, orders, notes; `followed` checks a guest's access |
| `crew/memory_stores.lua` | Which chest takes or gives an item (arm, stow, returns) |
| `crew/memory_chests.lua` | Keep-fed orders and their shortage notes; designating a ping's whole chest group and finding chests inside saved places |
| `crew/memory_vehicles.lua` | The vehicles it remembers: given by somebody, or last driven |
| `crew/memory_text.lua` | The `[Memory]` index: orders by speaker, local entries and those on other planets |
| `crew/marks.lua` | Pings, map tags and message links; what stands at a charted point; the asker's current and recalled pings |
| `crew/deaths.lua` | Its corpses in the world; repeated deaths told once |
| `crew/corpse.lua` | Going back for them when the way is safe |
| `crew/left_pack.lua` | Its pack left in chests before a trip: which chests, and how much in them is its own |
| `crew/chart.lua` | Reveals the map around it, as a player does |
| `crew/pins.lua` | Players' pins on an engineer, put back after a trip or a death |
| `crew/by_planet.lua` | What of an engineer's record stays with the planet it leaves and what goes along: every field of `rec` and `rec.defense` is on one of its lists |
| `crew/ship.lua` | Space travel: platforms, silo, a change of surface, a ship lost with it aboard |
| `crew/vehicle_route.lua` | Steering a car or tank along a path; who sits in a vehicle, a mod's hidden driver put aside and back, entity swaps |
| `crew/news.lua` | What keep-busy keeps of an engineer (`rec.auto`) and says: its log, and a line in the owner's chat |
| `crew/gear_swap.lua` | What it wears and a craft takes (armor, a gun, a grid piece): off for the crafting, the new one or the old one back; whether it may |
| `crew/worn.lua` | What the body wears: the one hand on its gun, ammo and armor slots; it moves what it is told and decides nothing |
| `crew/crafts.lua` | The one hand-crafting queue: priorities, interruption, an automatic craft giving way to an order short of what it holds, `crafting_done` |
| `crew/stopped.lua` | What a Stop holds, and until when: the one mark and the table of what each kind of Stop holds |
| `crew/crafts_spoken.lua` | Craft reservations, build holds and what is on the way. `trip` keeps what an order took or a step gathers from routine kit and armor crafts, not from machines |
| `crew/triggers.lua` | Counts its crafting for research triggers, which the game does only for players |

## job: what it does with its hands

**One job at a time, and what waits on it.** `rec.job` is what the engineer does now. An order it can't go on with yet waits in one place: `job.aside` (under an evade, a shelter, a sally), `job.aside_upkeep` (under the reload of a turret), `job.then_job` (behind the arming or making it needs), `rec.held_order` (while a refuelling trip for it runs). `core/job_chain.lua` walks them all; `rec.starter` is an order waiting for its drills. Only `job/jobs.lua` writes `rec.job` and `rec.held_order`.

To add a job kind:

1. A file with `start(rec, args)`, which returns the job's table with a `describe`, and `tick(rec, job)`: nil while it goes on, a result table when done, `util.fail` when it can't. Register it in `jobs.lua` (`kinds.<name>`). `release(job)` if it leaves something moving.
2. Start it with `jobs.start`. Do something first: `jobs.start(rec, kind, args, nil, waiting)`; `waiting` goes on after it, or fails with it. Do something over what it is at: `jobs.over(rec, tag, job)`; end that job with `defense = "evade"` and `jobs.go_on` brings back what was under it.
3. Something set on the world (a filter, a schedule stop) goes back in `jobs.release`, or in the owner's own sweep.
4. A queued task's id is on the order itself (`job.task`), never on the arming or the evade before it. `jobs.give_task` puts it there. Every end takes care of it: done or failed (`finish`), replaced, cancelled, stopped (`jobs.stop`), the task alone cancelled (`jobs.drop_task`), the body gone (`jobs.lost`). The `tasks` suite's `chain` case tries every end on every place; add yours there when it can wait in a new way.
5. Names of items, entities or recipes it keeps go under the usual field names (`item`, `entity`, `recipe`: `core/gone.lua`), so that a job about something gone ends when its mod is removed.
6. A kind that may not be cut like any order (a fight, a trip, something at a gun) has a place in `job/jobs_break.lua`, `KINDS` (or `TAGS`, by its `defense` tag), and a row in the `tasks` suite's `cuts` case. What wants the engineer, to cut its job or to take it when it is free, asks `jobs.may_break(rec, why)` by its own name and tests nothing about who else has it; a new one gets a rule there and a place in the order at its head (`check`, row "free"). (`check`, forgotten: "asks a job whether it is ...".)
7. A field that holds a tick has a word in `jobs.lua`'s `CLOCKS`: what a cut does to it. (`check`, forgotten: "holds a tick and jobs.lua's CLOCKS doesn't say".) What the job took off a list in `rec.defense` when it began is in `job.owed`, so that a cut gives it back.

| File | What it does |
|---|---|
| `job/jobs.lua` | Facade, the only writer of `rec.job`: start, set aside, resume, finish, and every way a job ends; the registry of kinds |
| `job/jobs_shared.lua` | The tables the parts share |
| `job/jobs_policy.lua` | The hand-mining limit, notes on fuel and home |
| `job/jobs_walking.lua` | Paths, getting stuck, approaching, unsafe targets; why a walk was refused, as a code with its words |
| `job/shut_in.lua` | The engineer closed in by buildings, in a gap or in a ring whose walls are all within 64 tiles: takes one or two down, walks out, puts them back |
| `job/jobs_chests.lua` | Which chests are given to it (`allowed_chests`, `given_chests`, `given`), chest groups, `/ai supply` |
| `job/jobs_break.lua` | Who has the engineer (`may_break`): what may cut its job (danger, a reload, a sally) and what takes it when free, in one order (corpse, queue and blocks, standing orders, turrets after a loss, its own rounds); each part says when it is due (`deaths.due`, `jobs.queued`, `memory.replace_due`, `memory.keep_due`, `guard_places.due`) |
| `job/jobs_group.lua` | `take` round a line of machines until it has the count |
| `job/jobs_find.lua` | Finding what to mine, the nearest source, the entity at a spot |
| `job/jobs_gather.lua` | Mining what is missing before another job |
| `job/jobs_making.lua` | The steps to make something: raw needs, smelting, drills |
| `job/jobs_machines.lua` | What a machine makes, holds and is blocked by |
| `job/jobs_own_stock.lua` | Where every order looks for an item: its own machines and chests, the chests given to it, the force's production (`collected`, `stocked`, `kind_collect`) |
| `job/jobs_supply.lua` | Trips to take from the base's production |
| `job/look.lua` | The wait in front of an order that needs the base counted (arm, fortify, clear) |
| `combat/door.lua` | The job it waits in: then the call runs as made, by who made it |
| `job/feed.lua` | FEED: what a machine of ours takes by hand (`may`, `wants`, `put`) and whether a furnace or recycler can be fed now (`ready`, `fuel_out`); reads the game, asks `job/feed_decide` |
| `job/feed_decide.lua` | FEED's working out from facts; reads nothing of the game |
| `job/obtain.lua` | An order's fetch (give, insert, place): walks what supply says, an action a line |
| `job/working_stock.lua` | How many of a raw material it keeps on it, by its prototype: what it fills up to at a source it went to anyway, and past what `production/stash.lua` puts away |
| `job/jobs_place_spot.lua` | Where a building fits: a spot beside it for the engineer, drills, outlets |
| `job/jobs_ghost_rules.lua` | Which ghosts it may build, what construction robots can build or repair and how long to wait for them |
| `job/build_site.lua` | The only place that puts a building down, with every hook a player's build has, lays a single ghost and builds on one |
| `job/kind_walk.lua` | Walk, follow, come |
| `job/kind_mine.lua` | Hand-mining outside tower crops; `got` lists positive inventory changes by item |
| `job/kind_craft.lua` | Hand-crafting |
| `job/kind_fetch_craft.lua` | A craft short of materials while the base is being looked through |
| `job/craft_gather.lua` | What a `craft` request fetches first: missing raw materials from supply, or the ore for them and their smelting, as one steps job, reserved for the request; a craft the owner asked for also takes from the chests given for gear (the kit chest) |
| `job/supply.lua` | THE one look for an item: its own, given chests, the force's production, landing pads and far chests gathered (`plan`, `find`, `take_steps`). While the base isn't read, `count` and the takes refuse, `so_far` says only what there is, `by_index` answers planning from the index |
| `job/supply_count.lua` | The engine's counts, installed on `supply`: `count` and `so_far` for who weighs kinds, `have(rec, row)` (what a take by that row would bring), `by_index` while the base is unread |
| `job/supply_decide.lua` | The working out of supply's choice, by one table of who asks (`ROWS`): handed facts, gives the places; reads nothing of the game |
| `job/supply_goal_chests.lua` | What the goals say of their chests, for `supply`: taken from freely, held for a seed goal (`seed_pending`), or left for the owner |
| `job/supply_given.lua` | Given chests from `allowed_chests` and saved places, without the kit; a chest only a place brings is never a sibling's (`rec.given_view`) |
| `job/chest_spare.lua` | What a source chest has to spare for a build: less what a machine fed from it needs and what another engineer is about to take |
| `job/kind_place.lua` | Placing a building; with none held or stored, its ingredients come as for `craft` (`craft_gather`), what is left short is dug |
| `job/put_down.lua` | Putting down, a procedure: within reach, the spot cleared by hand, the engineer out of the way, built |
| `job/kind_pickup.lua` | Picking one up |
| `job/kind_insert.lua` | Putting items into a machine or chest |
| `job/kind_take.lua` | Taking them out |
| `job/kind_give.lua` | Bringing items to a player |
| `job/kind_steps.lua` | A list of steps in turn |
| `job/kind_ghosts.lua` | Building ghosts |
| `job/kind_recover.lua` | Fetching its corpse |
| `job/travel_ride.lua` | `travel` by a compat pack's one-way ride |
| `job/kind_travel.lua` | Stows cargo, rides a rocket to the hub, manages temporary stops and lands by pod |
| `job/blueprint_source.lua` | Blueprints it may use: held, in chests, the game's library, the asker's |
| `job/ground.lua` | GROUND: what keeps a building from standing on a spot, and its words |
| `job/ground_decide.lua` | GROUND's working-out from facts alone: what becomes of what stands there, and the no |
| `job/blueprint_place.lua` | Pastes one as ghosts; its bill and what blocks it |
| `job/tasks.lua` | The queue of jobs and who asked for each, ahead of autopilot |
| `job/base_supply.lua` | Opt-in force production: machine and tower outputs, inserter- or drill-fed chests, belt ends, burner drills in a ring, the belt by a drill while it is backed up; reservations and withdrawal |
| `job/base_supply_pads.lua` | Cargo landing pads: taken from like the base's production, a far one where it is worth the walk; the one kept look at every chest and drill of the force on a surface (`standing`) |
| `job/base_supply_scan.lua` | Its incremental scan of the map in cells, with the cache's pruning |
| `job/base_supply_view.lua` | Its per-engineer views and the queries on them (find, available, surplus), far chests and burner rings (`far`), and which walk is `worth` it |
| `job/base_supply_hand.lua` | Whether an engineer may take from a building now (`may_take`, the one answer) and the one hand that does (`take_out`, which asks it) |

## tool: what the model can call

| File | What it does |
|---|---|
| `tool/tools.lua` | Runs a tool; refuses to load if the handlers and the catalog differ |
| `tool/tool_args.lua` | Checks a call's arguments against its catalog schema before the handler, `steps` and `queue` included |
| `tool/tools_common.lua` | What the handler files share |
| `tool/tools_observe.lua` | `observe`, `find`, `marks`, `memory`, `inventory` |
| `tool/tools_recipes.lua` | `recipes`, `items`, `craft` (queue now or start a fetch-and-craft job) |
| `tool/tools_research.lua` | `research`, `plan` |
| `tool/tools_goal.lua` | `goal` (build site or existing tower, `NO_PLACEMENT` retry, explicit cancellation), `mine_patch` |
| `tool/tools_action.lua` | Walking, mining, placing, moving items, `travel`, `queue`, `steps`, `stop`, `remind_me` |
| `tool/tools_combat.lua` | `defense`, `fortify`, `clear`, `drive`, `recover_corpse` |
| `tool/tools_blueprint.lua` | `blueprint` |
| `tool/tools_deconstruct.lua` | `deconstruct` (mark or cancel deconstruction for the force's robots, leaving the chests `pick_up` would refuse; clear starts the `unmark` job) |
| `job/kind_deconstruct.lua` | job kind `unmark`: takes down what is marked for deconstruction by hand (`jobs.marked_in`) |
| `tool/tools_cheat.lua` | `cheat_items`, `run_lua` |
| `tool/tools_advice.lua` | Advice on how to get what is missing |

## net: the app's side

| File | What it does |
|---|---|
| `net/bridge.lua` | `/aie`: admits a request (protocol, pairing, ownership) and dispatches it |
| `net/bridge_app.lua` | Pairing; the protocol's number |
| `net/bridge_ops.lua` | `hello`, `roster`, `poll` (events, turn speaker and stamp), `tool`, `say` and the rest |
| `net/bridge_chat.lua` | What players type: `/ai` and its subcommands |
| `net/bridge_models.lua` | The app's models, and choosing one |
| `net/bridge_test_ops.lua` | Operations that exist only in a test world |

## knowledge: what this game offers

| File | What it does |
|---|---|
| `knowledge/plan.lua` | The `plan` tool: what to research and how many machines, from the tech tree |
| `knowledge/plan_machines.lua` | What a plan's machine choice reads of the prototypes: fluids, fluid boxes and who crafts each category, made as asked or ahead a slice a tick |
| `knowledge/belts.lua` | Following standing belts: what is ahead of and behind one, and the walk along them |
| `knowledge/tech.lua` | Which technology opens a recipe, the first to research on the way, how a trigger unlocks |
| `knowledge/poles.lua` | Which electric pole for a use (powering machines, a long way), from prototype facts and what's at hand |
| `knowledge/base_types.lua` | What a base is made of, by the game's types, read from its prototypes: what is watched for bites and losses |
| `knowledge/guard_places.lua` | The places guarded (`storage.guard`): what was lost, bitten, damaged or has the cloud at it, ordered rings, what was spent |
| `knowledge/raids.lua` | What there is of a raid: an attacker's group, what the spawners keep out, the nests of a reading that reach a spot |
| `knowledge/struck.lua` | Who hit which nest or worm and when (told by the damage event, nothing looked for): the nests and worms round what a body or its player hit lately, which says that somebody followed is attacking, and whom the engineer helps now |
| `knowledge/reach.lua` | What the force can really make where it stands |
| `knowledge/reach_salvage.lua` | What only comes out of a recycler, and the step that gives it |
| `knowledge/remnants.lua` | Remnants a character can mine (some mods give the nests' corpses products): which by the prototype, where they lie, what leaves them. No source of anything planned |
| `knowledge/turret_posts.lua` | Which turrets guard a place of ours and which stand out in the open, and which places taking some leaves bare |
| `knowledge/sources.lua` | Where items come from without a recipe: mined, planted, spoiled; what to keep first when not all fits |
| `knowledge/fuel.lua` | What burns on a world: `fuel_item`, the fuel carried to burner machines there; `work_fuel`, the one the engineer works with now; `instead`, what is held where nothing is to be had |
| `knowledge/imports.lua` | What a planet can never give, and who does |
| `knowledge/ways.lua` | How a thing is had here by recipe or recycling: the one answer for goal refusals, find and plan |
| `knowledge/power.lua` | Water, and steam power laid out beside it; which power plant stands, the engineer's own boilers, and the coal on the belt |
| `knowledge/world.lua` | Facade: the world's profile, per planet and around home |
| `knowledge/world_facts.lua` | The facts it is made from |
| `knowledge/world_profile.lua` | What can be made from them; the research frontier |
| `knowledge/warm.lua` | The once-per-load prototype memos: built while the save loads, the per-surface ones a slice a tick after |
| `knowledge/world_text.lua` | The profile in words |
| `knowledge/world_cache.lua` | Its caches, and when they go stale |
| `knowledge/site.lua` | Tower fields (`tower_areas` for mining), plantable cells and places that freeze |
| `knowledge/goals_ledger.lua` | The ledger of goals, the one reader of `storage.goals` (`list`: all of an engineer's; `here`: those of the surface it stands on, what a decision reads; `each`: every engineer's), the ground each holds and its fuel chests. Requires `core/` and `goal_kinds` alone |
| `knowledge/goal_kinds.lua` | What kind a goal is (the field its engine keeps its state in) and what each kind answers for itself: its next job, its measure, its words, its ground, the places of its plan, and where it isn't as a plain goal. Each engine adds its own; requires nothing |
| `knowledge/parts.lua` | The parts of goals and of keep-busy's own works: bound, taken out by a player, lost, and what a build leaves out (what that does to a goal: `production/goals_parts.lua`) |
| `knowledge/supply_choice.lua` | The choice among them: the cheapest round that brings it all, by what each brings and how far it is; the tiers' order only decides between about equal ones |
| `knowledge/index.lua` | What a force has on a surface, by product and item: the on-demand reading behind searches |
| `knowledge/made_here.lua` | Whether the force's machines here make an item, so a pack isn't asked to be automated again |
| `knowledge/danger.lua` | How dangerous a spot is |
| `knowledge/calm.lua` | How near an enemy has to be to matter, by what is to be done there |
| `knowledge/calm_walk.lua` | What a walk on foot would cost, by what it has on and what is seen (a part of calm) |
| `knowledge/calm_round.lua` | The way round worms and others' guns a path goes into (a part of calm) |
| `knowledge/refuge.lua` | Where to run from what is on the engineer: turrets, home or open ground |
| `knowledge/faster.lua` | Whether a unit outruns the engineer |
| `knowledge/threat.lua` | What weapons do and what enemies resist, from prototypes |
| `knowledge/threat_first.lua` | Which enemy comes first: whoever can bite already, then what it deals and how soon it is on us (part of `threat`) |
| `knowledge/arms.lua` | The one owner of which ammo, gun or turret |
| `knowledge/arms_line.lua` | What stands in a line of fire: what of ours it would hit, whether anybody of ours who moves is about, and the trees and rocks that take a flying round that doesn't pierce |
| `knowledge/milestones.lua` | What comes next on other planets; expiring skips and outstanding import requests |
| `knowledge/churn.lua` | A build that puts the same part down again and again: counted at every part placed, the job ends as failed |

## production: goals and what they build

**A goal's kind** is the field its engine keeps its state in (`goal.farm`, `goal.outpost`); a goal with none is a plain one: a recipe, its machines, a measured rate. Nobody lists kinds: what differs is asked of the kind, `goal_kinds.of(goal)`, and each answer left out is a plain goal's.

To add a goal kind (say `kiln`), with an engine of its own:

1. `knowledge/goal_kinds.lua`: `kiln` in `ORDER`, before `line` and `fluid`. Its header lists every answer. (`check`, forgotten: "goal kind `kiln` has no place in goal_kinds.lua's ORDER"; the game doesn't load either.)
2. `production/kiln.lua`, the engine: it makes the goal, `goals.add_custom(rec, {kind = "kiln", item, rate, origin, root_origin, status = "ACTIVE", created, surface, force, trace, tasks, kiln = {...}})`, and at its end says its answers, `goal_kinds.add("kiln", {...})`. `decide`, `measure`, `view` and `task` are its work and its words; `boxes`, `fuel_at` and `reserves` its ground; `holds` if it stays in the ledger once cancelled; `drop` for a search it keeps on the goal, `release` for what it must not leave stopped, `again` for a blocked one that can go on once what it lacked is there. Then the flags, each true only where it isn't as with a plain goal. (`check`, forgotten: "`kiln` is in ORDER and no engine says its answers".)
3. `control.lua` requires the engine, so that every load has it. (`check` doesn't see this one: the first goal of the kind would be taken for a plain one.)
4. This file: a line for the engine. (`check`, forgotten: the file isn't listed.)
5. What starts it: the tool, or `auto/`. (Nothing says so when forgotten: no such goal is ever made.)
6. `rust/crates/xtask/src/suites/audit/kinds.rs`: a row in each table, `ROWS` (what the flags decide), `GROUND` and `VIEW`. (Nothing says so when forgotten.)

No other file: `cells_upkeep`, `goals_measure`, `goals_view`, `goals_lifecycle`, `goals_index`, `base_supply` ask the kind. A line that names three kinds again is refused by `check` ("a list of goal kinds"). Names of items, entities and recipes in the kind's state go under the usual field names (`core/gone.lua`). A new way to feed a plain goal (as `line` and `fluid` are) is no engine of its own: it says its flags the same way, and its building and upkeep are steps in `cells_build` and `cells_upkeep`.

| File | What it does |
|---|---|
| `production/goals.lua` | Facade: goals with tasks, kept in the save, done when measured |
| `production/goals_create.lua` | Adding a goal |
| `production/goals_planning.lua` | A goal's plan looked for over ticks before the goal is added (`storage.goal_plans`), and the same for a block's recipes |
| `production/goals_graph.lua` | A goal's plan over the recipe graph: recipes, research, supplies, by-products |
| `production/goals_search.lua` | Chooses recipes and research paths, handles recipe loops |
| `production/goals_balance.lua` | Co-products of fluid recipes: each gets a consumer and the crafts are solved to balance, or the goal is refused |
| `production/goals_rank.lua` | Which of two ways to get an item the planner takes, and what needs space travel |
| `production/pipe_net.lua` | What a pipe net makes and takes of its fluid, and where one pipe can join it |
| `production/piped_column.lua` | A column of machines powered by a piped fluid, joined to the force's own net |
| `production/goals_fixture.lua` | The graph of the world, and of a test |
| `production/goals_capabilities.lua` | Power, machines, the cell kit and fuel: `burner_fuel` and `carried_fuel` for a given burner |
| `production/goal_kit.lua` | The one place a saved goal's kit is read, with the parts of goals saved without one |
| `production/goals_fluid.lua` | Fluid rows, chains and graphs of machines: their shapes, tank and refusals |
| `production/goals_farms.lua` | Farm, seed, recycling and sorting plans; at a tower, seeds that fit its cells, preferring those at hand |
| `production/goals_index.lua` | The ground goals have reserved, by chunk: boxes, fluid claims, pairs' lanes, outlets |
| `production/claims.lua` | Whose ground is this: every plan on a surface, for every search that looks for room |
| `production/mined_out.lua` | A goal's drills with no ore left: one rule, told once |
| `production/machine_off.lua` | Whether a machine of ours is switched off: who may hold it off, for what, and what ends it (pollution's drills, a farm loop's arms) |
| `production/goals_lifecycle.lua` | Blocked, waiting, retried, planned again, cancelled, paused: blocking, cancelling and pausing end the engineer's step for the goal |
| `production/goals_parts.lua` | What a goal does without a part a player took out: paused when nothing can come of it, said, taken up when every part is back |
| `production/goals_measure.lua` | Measuring sustained output for a rate goal and checking that a mall made each product |
| `production/goals_supply.lua` | What the base makes without the engineer's hands, shared between goals; what a goal is short of |
| `production/goals_shared.lua` | A part another goal already makes: what is spare of it, and the chests it comes from |
| `production/supply_goals.lua` | Raising the goal that supplies a shortage, and dropping it with its parents |
| `production/goals_view.lua` | A goal in words |
| `production/cells.lua` | Facade: a goal's column of machines |
| `production/cells_geometry.lua` | Where its machines, inserters and poles go |
| `production/cells_search.lua` | Column site search over ticks; an explicit `goal.site` takes precedence over the bus and home |
| `production/cells_sites.lua` | Pole lines, anchors, lanes to the bus |
| `production/cells_plan.lua` | Finding a goal's site, a share a call: belt line, fluid line, outpost, farm (the decision, and every tick between) |
| `production/cells_places.lua` | A goal's planned places: ground still free, what still has to go up |
| `production/cells_build.lua` | Building it |
| `production/cells_bus.lua` | A column on the main bus: its slot given back, the smelting area's end it takes over |
| `production/cells_feed.lua` | Feeding it by hand |
| `production/mall_stock.lua` | How many of each building the mall keeps made: what a build asks for, and a reserve by what one costs |
| `production/cells_labs.lua` | Labs, and science brought to them |
| `production/cells_upkeep.lua` | The goal's next job |
| `production/lines.lua` | Burner drills dropping straight into furnaces; how many are needed |
| `production/belt_line.lua` | The same for higher rates, on a belt |
| `production/bus.lua` | The main bus and its branches; `corridor` keeps pole routes off the whole layout, including the labs and science belt |
| `production/block_facts.lua` | Prototype and research facts for block planning: inserter rates and hands, lane rates, machines, recipes |
| `production/block_rates.lua` | Pure: machines per step, the default rate, what an inserter moves on each edge |
| `production/block_check.lua` | Pure: whether a block works, at what rate, and what limits it |
| `production/block_shape.lua` | Pure: the block for a goal drawn (corridor, head, final machines) and searched, one arrangement a step |
| `production/block_columns.lua` | Pure: which maker stands in which head column |
| `production/block_wings.lua` | Pure: the drawings of a block's wings set beside its own, their products led onto belt d |
| `production/block_poles.lua` | Pure: poles over a drawn block |
| `production/bus_feed.lua` | Who feeds a bus's lines and takes from them, walked over the belts, stepped |
| `production/bus_budget.lua` | What a bus's lines have left: made less taken, stepped |
| `production/block_site.lua` | Where a block stands beside its bus, stepped |
| `production/block_build.lua` | The request to the last tap: a phase a tick, in the save |
| `production/block_power.lua` | The poles that bring a block its power from a powered one |
| `production/block_parts.lua` | What a block's build gets and places: its ghosts' retries, its taps' parts, and binding what its jobs put down |
| `production/research_own.lua` | The research the engineer queues by itself: the one writer of the queue for it |
| `production/block_watch.lua` | What a block's machines make and take, and the watch over one that stands in for hand-fed machines |
| `production/block_measure.lua` | A tapped block measured over two game minutes: what it gives, what is short, what it did to blocks further up |
| `production/block_words.lua` | What a bus block says about its lines: what they have to spare, as a ceiling, and what one gave less of |
| `production/block_taps.lua` | Connecting a block to the bus, leaving the player's connections alone and trying to undo the engineer's on cancel |
| `production/block_goal.lua` | `goal add` hung from a bus: whether it is, its goal record, falling back to the column |
| `production/block_aside.lua` | A block that holds too many parts: which of them it makes in wings, else which of them on the bus would do |
| `production/block_plan.lua` | What the shape is given: the planner's recipes with the bus's lines supplied |
| `production/bus_find.lua` | The main buses near home, for a request that names no place, stepped |
| `production/bus_read.lua` | Reads a standing main bus, anyone's: lines, lanes, groups, gaps, standing taps, clear ground, tiers |
| `production/bus_meter.lua` | What each line of a read bus has to spare, measured over some ticks |
| `production/bus_taps.lua` | Plans the splitters, undergrounds and turns that take belts off a read bus |
| `production/fluid_line.lua` | Facade: pumps or wells, pipes, machines, outlets |
| `production/fluid_line_geometry.lua` | Ports, connections, underground pairs, shores |
| `production/fluid_line_search.lua` | The start of its search |
| `production/fluid_line_sites.lua` | Wells, and the sites tried |
| `production/fluid_line_routes.lua` | Pipe routes, and publishing the plan |
| `production/fluid_line_layout.lua` | Rows, branches, graphs of several machines |
| `production/fluid_line_graph.lua` | The tiles a layout's next search keeps off |
| `production/fluid_line_place.lua` | Its steps per tick, and placing it |
| `production/fluid_line_outlets.lua` | Outlets, and what is wrong with a line |
| `production/fluid_line_verify.lua` | Checking the live pipes; restoring parts |
| `production/farm.lua` | Facade: agricultural towers |
| `production/farm_site.lua` | Where a tower goes, or one that stands already |
| `production/farm_layout.lua` | The machines around it |
| `production/farm_loop.lua` | Making its own seeds |
| `production/farm_run.lua` | Keeping it supplied; counting harvests |
| `production/outside.lua` | What is there from outside: stock that may be taken, what keeps coming to a pad; goals waiting for it |
| `production/outpost.lua` | Facade: `mine_patch`, drills on a patch |
| `production/outpost_search.lua` | Sizing it and laying it out |
| `production/outpost_site.lua` | Scanning the patch and ranking places |
| `production/outpost_run.lua` | Keeping it running |
| `production/salvage.lua` | Hand-fed recycling and sorting cells fed by hand or drill on Fulgora-like planets |
| `production/salvage_sort.lua` | The sorting cell: scrap in, gears, structures and copper plates out, built and run for a recycle goal |
| `production/unlock.lua` | Research done by doing something; a wait for a locked part works on what comes first |
| `production/stash.lua` | Puts away what it doesn't use |

## auto: what it does by itself

| File | What it does |
|---|---|
| `auto/autopilot.lua` | Facade: the build order on Nauvis |
| `auto/autopilot_core.lua` | Its constants, and what failed too often set aside |
| `auto/autopilot_again.lua` | What it gave up on, tried again after a growing wait, one thing at a time |
| `auto/autopilot_helpers.lua` | Its helpers, lent to cells, stash and salvage |
| `auto/autopilot_steps.lua` | The build order as tables |
| `auto/autopilot_build_order.lua` | The next step and the next research |
| `auto/autopilot_decide.lua` | What a free engineer does, in order |
| `auto/autopilot_routes.lua` | Build order or goals by planet; milestone work while imports wait, explicit cancellations versus replans |
| `auto/autopilot_survey.lua` | What it has built, by role |
| `auto/autopilot_acquire.lua` | Getting what a step needs |
| `auto/autopilot_sources.lua` | Where to get it |
| `auto/autopilot_hand.lua` | Making it by hand as the last resort |
| `auto/autopilot_actions.lua` | The jobs it starts; the round, the one way a list of machines is walked, and whether a stop may be gone to |
| `auto/autopilot_failed.lua` | Which part of a goal can't go up: its tries, and it goes behind the others |
| `auto/autopilot_place.lua` | Placing a step's parts, and the stage: a plan's next trip |
| `auto/autopilot_stage_decide.lua` | The rows of the stage and the trip's cut, from facts alone |
| `auto/autopilot_layout.lua` | Where they fit |
| `auto/autopilot_rebuild.lua` | What enemies destroyed of keep-busy's own lines, power and labs, put back |
| `auto/autopilot_rebuild_decide.lua` | What becomes of one lost part, from facts alone: the table |
| `auto/autopilot_footprint.lua` | What a part occupies and may clear |
| `auto/autopilot_claims.lua` | Ground it has planned |
| `auto/autopilot_build.lua` | Drills with their furnaces; putting back what was destroyed |
| `auto/autopilot_upkeep.lua` | Plates and fuel: carried fuel, own and given stock, opt-in base errand, then local fuel lines or hand-mining |
| `auto/autopilot_keep.lua` | Standing orders for research packs and burner fuel around home or a point, with or without autopilot |
| `auto/autopilot_steam.lua` | The power plant and its coal |
| `auto/autopilot_coal.lua` | Coal to it by belt |
| `auto/autopilot_electric.lua` | Electric drills replacing burner ones; the load on the network |
| `auto/autopilot_ore_lines.lua` | Electric ore fields to rows of furnaces |
| `auto/autopilot_ore_growth.lua` | Growing the smelting area with demand: longer columns, more drills |
| `auto/autopilot_fields.lua` | Their fields and smelting area |
| `auto/autopilot_belts.lua` | Their belt routes |
| `auto/autopilot_science.lua` | The lab and red science |
| `auto/autopilot_defend.lua` | Puts up the turrets `combat/guards` sends it for, radar, scouting |
| `auto/pollution.lua` | How near the cloud is to nests, the spots toward them (handed to `knowledge/guard_places`), and `hold`: why nothing that pollutes is built now, asked by both routes (`held`: for one job) |
| `auto/replace.lua` | The order to replace a destroyed vehicle |

## combat

| File | What it does |
|---|---|
| `combat/ammo_upgrade.lua` | A better ammo than the one in use: what beats it, fetching and crafting it (through `job/craft_gather.lua`), swapping it into turrets, and what `craft` of a weaker one is told |
| `combat/capsule.lua` | Grenades, poison, slowdown, combat robots |
| `combat/storm.lua` | Shelter from lightning |
| `combat/kit.lua` | Facade: the gear it always carries |
| `combat/kit_shared.lua` | The kit's table |
| `combat/kit_roles.lua` | Its gun slots' roles, the fill and the grenade scans |
| `combat/gear.lua` | GEAR: which guns it carries, in which role, with which rounds and how many; reads the game and asks `gear_decide` |
| `combat/gear_decide.lua` | GEAR's working-out: the roles and the feeds from handed facts, with nothing of the game |
| `combat/wear.lua` | Which gun and which ammo go into which slot now: asks `gear`, moves through `crew/worn` |
| `combat/kit_fetch.lua` | What arm takes, and from which chests |
| `combat/kit_stock.lua` | How much of each, stowing and swapping |
| `combat/kit_lent.lua` | Gear borrowed for a job and owed back |
| `combat/own_trips.lua` | When it goes to chests by itself for its gear: idle, for its loadout (a stage of the kit's pass); stopped, bitten and out of rounds, once for rounds. The job kind `kit` |
| `combat/defense.lua` | Facade: the `defense` and `fortify` tools |
| `combat/defense_shared.lua` | Its table |
| `combat/defense_status.lua` | What the tools answer |
| `combat/defense_arm.lua` | Arming itself |
| `combat/arm.lua` | The job kind `arm`: an arming's list of steps, and how it ends |
| `combat/arm_better.lua` | What beats what is worn or held, told by `arm` |
| `combat/defense_equipment.lua` | Armor and vehicle grids, by power; equipment inserted into a vehicle's grid |
| `combat/defense_ammo.lua` | Ammo numbers and timings |
| `combat/reload_safety.lua` | Whether a walk to load a turret is one it comes back from, and the side a turret under attack is loaded from |
| `combat/defense_upkeep.lua` | Keeping turrets loaded without repeatedly crafting ammo they don't take |
| `combat/defense_layout.lua` | The shape of a fortification |
| `combat/defense_expect.lua` | The attack to expect, and how many turrets and wall layers hold it |
| `combat/defense_cover.lua` | Where the turrets go, so that every stretch of wall is covered |
| `combat/defense_walls.lua` | Walls that really close, round what is in the way |
| `combat/defense_fortify.lua` | Building it |
| `combat/defense_result.lua` | What a finished fortify or arm job reports |
| `combat/defense_artillery.lua` | Places and loads artillery, checks the guard and orders fire |
| `combat/turret_lists.lua` | The ends of the turrets' and the artillery's lists: the job kinds `upkeep`, `arty` and `fortify_fire` |
| `combat/defense_volley.lua` | Group fire for artillery and `clear`: aim, shells in flight, reload walks and mode restoration |
| `combat/defense_attack.lua` | What counts as an attack; records base attacks, marks repairs and checks trips away from the fight; a building a vehicle of ours ran into is noted |
| `combat/defense_reaction.lua` | What it does when attacked: the hits on it and its vehicle, and getting away |
| `combat/step_pick.lua` | Where a step can go: the eight directions, what burning ground and worms cost on each, and which one it takes |
| `combat/defense_vehicle.lua` | Vehicle weapons and loading |
| `combat/mend.lua` | Mending a damaged building of ours by hand: the job `repair` and the look that starts it |
| `combat/vehicle.lua` | The `drive` tool |
| `combat/vehicle_remote.lua` | Driving one with nobody in it |
| `combat/clear.lua` | Facade: the `clear` tool, nests and worms |
| `combat/clear_shared.lua` | Its table |
| `combat/clear_scan.lua` | The groups to take on |
| `combat/clear_estimate.lua` | Whether and how a group can be beaten, and whether it may die there |
| `combat/match.lua` | Whether it comes through units on foot, all at once or crowd by crowd |
| `combat/clear_siege_spot.lua` | Where a siege is laid from: the side of the nest whose ground takes turrets and has the fewest trees and rocks in the long gun's way, and the rounds to break them; the next stand of a siege by leaps; the step off fire or out of a reach; a support turret's spot |
| `combat/clear_siege_leap.lua` | A siege by leaps: when it goes on to a nearer stand and what goes along, its old turrets left standing |
| `combat/clear_support.lua` | A siege's support turrets: which kind, how many, what to fetch |
| `combat/clear_vehicle.lua` | Which vehicle and which of its guns can take a group |
| `combat/clear_stages.lua` | The fight's stages |
| `combat/clear_walk.lua` | Walking under threat; moving turrets |
| `combat/fight_turret.lua` | A turret put down in a fight: whether a spot will do (`fits`), putting it there loaded (`put`), taking turrets up again (`take_up`) |
| `combat/turret_need.lua` | How many turrets and magazines a fight takes |
| `combat/guards.lua` | The engine of who sees to an attack and with how many turrets: `decide` works out from facts (done, under way, wait, no), `next` follows it |
| `combat/guards_need.lua` | The raid to expect at a place and the turrets that hold it |
| `combat/sally.lua` | Goes by itself when something of ours is bitten and it can win, then back to its job |
| `combat/clear_edge.lua` | A vehicle's way round a group, from the outside in |
| `combat/clear_siege.lua` | Siege, and the atomic rocket |
| `combat/clear_job.lua` | The job and the tool |
| `combat/clear_fleet.lua` | `clear` with several spidertrons, nobody aboard: the arc, who goes home, targeting settings put back |
| `combat/clear_late.lua` | Nests and worms that go up on the ordered ground after the order: found, counted, taken on |

## ui, events, compat

| File | What it does |
|---|---|
| `ui/gui.lua` | Facade: the chat window |
| `ui/gui_window.lua` | Drawing and sizing it |
| `ui/gui_chat.lua` | The conversation |
| `ui/gui_tasks.lua` | The panel of tasks and goals |
| `ui/gui_models.lua` | The model lists |
| `ui/gui_state.lua` | State the parts share |
| `ui/director.lua` | `/ai-cam` and `/ai-timelapse` |
| `ui/tips.lua` | The planet's Tips and Tricks |
| `events/events_boot.lua` | `on_init`, `on_configuration_changed`, storage |
| `events/events_ticks.lua` | Every tick, and the periodic work spread between ticks |
| `events/events_commands.lua` | The commands and the window's key |
| `events/events_build.lua` | Built, mined, rotated, destroyed |
| `events/events_combat.lua` | Damage and deaths |
| `events/events_world.lua` | Settings, research, surfaces, forces |
| `events/events_gui.lua` | Clicks; players joining and leaving |
| `events/events_wiring.lua` | Hooks between modules |
| `compat/loader.lua` | Loads a planet mod's pack when that mod is active |
| `compat/aai_vehicles.lua` | AAI Programmable Vehicles: its AI is told to stand before the engineer drives or sends a vehicle |
| `compat/lignumis.lua` | Lignumis: its one-way wooden rocket, for `travel` (launch of our copy, the silo's fire and end) |
| `compat/lignumis_data.lua` | Lignumis, data stage: the hidden copy of its silo and rocket the engineer launches |
| `compat/obsidiax.lua` | Obsidiax: tips, and lava heat for what it builds |

## What is in the save (`storage`)

| Key | What it holds |
|---|---|
| `engineers[id]` | The engineer (`rec`): owner, number, entity, color, job, buildings, memory, trip, `turn_stamp` and current `auto` and `defense` state |
| `engineers[id].speaker`, `speaker_next` | Guest asking now and the next batch's speaker, if a poll took messages mid-turn |
| `engineers[id].crafts` | Waiting and running craft orders, automatic craft hold and reservations |
| `engineers[id].still` | What a Stop holds, one mark written and read by `crew/stopped.lua` alone: by whose word (`player`, `passed`, `chat`) and what was since asked for by name. Let go by a message or Autopilot |
| `engineers[id].corpse_forgotten` | No trip back to a corpse by itself after `recover_corpse forget`, until a new death |
| `engineers[id].auto_by_surface`, `defense_by_surface`, `left_by_surface` | By surface name, for the planets it left: its build order, what it remembers of fights there, and the rest of what `crew/by_planet.lua` lists as staying |
| `ship_claims` | Who has a temporary stop on each ship |
| `goals`, `tasks`, `chat_log`, `status`, `keep_busy`, `ai_turn` | By engineer id |
| `apps`, `pairing`, `app_pairing`, `models` | App owners, waiting codes, pairing generations and models |
| `engineers[id].app_cheats` | Whether the app offers this engineer cheats (its model's setting, from its last poll) |
| `events`, `seq`, `event_lost` | Recent events (at most 100 per engineer), sequence and overflow tracking |
| `cams`, `timelapses`, `session` | Filming; the game's identity for the app |
| `schema` | The layout's version (2) |

## What a free engineer does first

Every half second (`events/events_ticks.lua`): its corpse, then the queue, then a pack the kit left in a chest (`kit.back`), then autopilot, then going out for a base under attack (`sally`). With autopilot on, a turret that wants its upkeep gets its turn before the decision (`upkeep_turn`). It waits until the model has been silent for three seconds.

`autopilot_decide` takes the first of these with something to do. Those marked * only with autopilot on:

1. Keep-fed orders.
2. Fuel: a dry drill of a fuel line (`line_fuel_drill`), on Nauvis the first coal loop (`coal_first`)*, then ordinary upkeep.
3. On Nauvis*: turret ammo, turrets, the plate pairs and other parts put back, gun ammo, scouting, repairs; then room in its pack.
4. On Nauvis: old columns moved to the bus.
5. The player's goals.
6. The drills a `give` or `insert` waits for; that order is set aside until they stand.
7. Packs for the labs*, the build order or the planet's milestones*, its own goals and research*.

A production goal can have `RESEARCH`, `POWER`, `SUPPLY`, `BUILD` and `VERIFY` tasks. Rate checks require 80% of the target over five minutes (or four crafts of the slowest machine); an autonomous goal with one good minute, or slow for ten, lets the next ones start. Malls verify product kinds and recycling counts items in the output chest. The player's goals run with autopilot on or off, on the engineer's current surface.

## Changing something

- **A tool:** its schema in `core/catalog.lua` (the mod checks arguments against it), its handler in `tool/`, and the snapshot (`UPDATE_FIXTURES=1 rust/tools/xtask.sh test game`). What takes time is a job, never a wait inside the handler.
- **A new thing to automate:** knowing the recipe (`goals_graph`) and being able to build it (`goals_capabilities`, then cells, lines or fluid lines) are two different steps.
- **A layout:** keep frames, reserved ground and the layouts of old saves.
- **New state:** old saves don't have it; read it with a default. A new field of `rec` or `rec.defense` goes on a list in `crew/by_planet.lua`: does it stay with the planet the engineer leaves (a place, a reading, a thing tried there), or go along? `check` refuses one that is on neither. `rec.auto` stays as a whole.
- **Crafting:** order through `crafts.order` and ask `busy`, `pending`, `waiting` or `queued`; never read the game's queue elsewhere. `crew/crafts.lua` credits research triggers around every change of it, so cancelled crafts earn nothing.
