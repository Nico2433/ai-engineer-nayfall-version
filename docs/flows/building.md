# Building: placing, ghosts, blueprints, lists of steps, taking down

| Starts here | Box |
|---|---|
| tool `place` | `place` |
| kind `place` | `place` |
| tool `blueprint` | `paste` |
| tool `build_ghosts` | `ghosts` |
| kind `ghosts` | `hand` |
| tool `steps` | `steps` |
| kind `steps` | `steps` |
| tool `deconstruct` | `down` |
| kind `unmark` | `clear` |

## Place one building

```mermaid
flowchart TD
  place([Place a building]):::start --> can{"One to be had, and allowed at that spot?"}:::ask
  can -->|no| no([Refused, saying why]):::bad
  can -->|yes| get["Crafts one if it holds none: what the craft lacks is fetched as for craft, what is left short is dug"]:::act
  get --> down([Puts it down, below]):::start
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `place`, `can`, `no` | `job/kind_place.lua` `start`, `tick`; `knowledge/site.lua` `tower_refusal`; `job/jobs_find.lua` `can_have`, `to_dig`; `job/craft_gather.lua` `plan` | `game/place`, `game/drill`, `audit/place_stored` |
| `get` | `job/kind_place.lua` `start`, `tick`; `job/jobs_gather.lua` `start_gathering` | `game/drill` |
| `down` | `job/kind_place.lua` `tick` | `game/place` |

A drill placed with a chest at its output goes up together with the chest, or not at all. The same building in another tier standing there is replaced. A build for a goal is refused near an enemy nest.

## Putting a building down

An order and a ghost go up the same way.

```mermaid
flowchart TD
  order([An order]):::start --> walk[Walks within reach]:::act
  ghost([A ghost]):::start --> walk
  walk --> may{"May it stand there at all? A mod, a goal's ground, a tower's field"}:::ask
  may -->|no| refused([Refused, saying why]):::bad
  may -->|yes| clear[Mines trees and rocks and picks up what lies there]:::act
  clear --> stand{"In the footprint, or about to wall itself in?"}:::ask
  stand -->|yes| aside[Steps aside, or outside]:::act
  aside --> free
  stand -->|no| free{Does the game take it?}:::ask
  free -->|yes| put[Puts it up, with its recipe and quality]:::act
  free -->|"no, an order"| blocked([Fails: what is in the way, and the nearest free spot]):::bad
  free -->|"no, a ghost on ground still to come"| later[Waits for it, two minutes at most]:::act
  later --> walk
  free -->|"no, a ghost, twice"| skip([Leaves it, naming what is in the way]):::bad
  put --> done(["Says what stands; warns of no fuel or no heat"]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `order`, `ghost`, `walk` | `job/put_down.lua` `tick` | `tasks/walled-build` |
| `may`, `refused` | `job/ground.lua` `at`, `said` | `building/goalspot`, `building/groundrows` |
| `clear` | `job/put_down.lua` `tick`, `clear` | `building/heldtree`, `building/oddtree` |
| `stand`, `aside` | `job/shut_in.lua` `stand` | `building/aside`, `building/wallsin`, `building/wallbox`, `building/beltrow`, `building/edge`, `building/bigways`, `building/bigreach` |
| `free`, `blocked` | `job/kind_place.lua` `blocked`, `free_spot`; `core/geometry.lua` `in_the_way` | `tasks/tower-spot`, `tasks/big-blocker` |
| `later`, `skip` | `job/kind_ghosts.lua` `tick` | `building/lake`, `building/lakenever`, `building/lakeothers`, `building/standghost` |
| `put`, `done` | `job/build_site.lua` `create`, `finish`, `revive` | `game/place`, `full/chest` |

Once it has stepped aside it builds from there, if a side of the building is within its reach: the middle of a big one (a rocket silo, a fusion reactor) is out of reach from any spot beside it, so it can build one from further than a player could, up to some 12 tiles from its middle, more at a corner. From the middle of one too big to step out of at once, it walks out in two goes.

## A blueprint, or ghosts that stand already

```mermaid
flowchart TD
  paste([Build a blueprint]):::start --> pick{"One blueprint of that name, in its pack, a given chest or a library?"}:::ask
  pick -->|no| list([Says which there are]):::bad
  pick -->|yes| fits{Does it fit at the spot?}:::ask
  fits -->|no| no([Nothing placed: says what is in the way]):::bad
  fits -->|yes| set[Sets its ghosts, as a player pastes it]:::act
  set --> robots
  ghosts([Build the ghosts here]):::start --> robots{"Can construction robots build them all, and not told by hand?"}:::ask
  robots -->|yes| theirs([Left to them; it doesn't walk]):::good
  robots -->|no| much{More than 10 of an ore needed that nothing here makes?}:::ask
  much -->|yes| drills([Waits while it builds drills for it]):::good
  much -->|no| hand([Builds them by hand]):::start
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `paste`, `pick`, `list` | `tool/tools_blueprint.lua` `blueprint`; `job/blueprint_source.lua` `entries`, `choose` | `game/blueprint-library`, `game/blueprint-none` |
| `fits`, `no`, `set` | `job/blueprint_place.lua` `place`, `why_blocked` | `game/blueprint-blocked`, `game/blueprint-existing` |
| `ghosts`, `robots`, `theirs` | `tool/tools_action.lua` `build_ghosts`; `job/jobs_ghost_rules.lua` `robots_cover` | `game/blueprint-ghosts`, `audit/blueprint_hand` |
| `much`, `drills` | `job/kind_ghosts.lua` `ghost_preflight` | `game/ghosts` |
| `hand` | `job/kind_ghosts.lua` `start`, `tick` | `game/ghosts` |

What the robots lack is named, so somebody can bring it (`game/robots-lack`). Told to set the ghosts only, it sets them and stops, robots or not. Asked to build ghosts where none of its force stand, it refuses, saying how far it looked.

## Ghosts by hand

```mermaid
flowchart TD
  hand([Builds ghosts by hand]):::start --> next{A ghost left?}:::ask
  next -->|no| done([Says what it built, what others built, what it left and why]):::good
  next -->|"yes, but robots can do the rest now"| over([The rest is left to them]):::good
  next -->|yes| may{May it be built?}:::ask
  may -->|"no: a goal's, a stranger's, enemies near, frozen ground, a tower's field"| skip[Leaves it and notes why]:::act
  may -->|yes| held{Holds the item?}:::ask
  held -->|yes| put["Walks there, clears the spot, builds it"]:::act
  put -->|"something in the way, a second time"| skip
  held -->|no| get{Can it be had here?}:::ask
  get -->|no| skip
  get -->|"yes: fetches or makes enough for the rest too"| held
  put --> next
  skip --> next
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `hand`, `next`, `done` | `job/kind_ghosts.lua` `start`, `tick`, `ghost_result`, `count_gone` | `game/ghosts`, `tasks/ghosts-others` |
| `over` | `job/kind_ghosts.lua` `hand_over`; `job/jobs_ghost_rules.lua` `robots_share` | `tasks/ghosts-robots` |
| `may`, `skip` | `job/jobs_ghost_rules.lua` `ghost_refusal`, `ghost_reserved`; `core/access.lua` `ghost_allowed` | `game/reserved-ghosts`, `players/whose-build-ghosts` |
| `held`, `get` | `job/jobs_ghost_rules.lua` `ghost_unobtainable`; `auto/autopilot_acquire.lua` `get_items` | `game/blueprint-materials`, `far-stock/quality` |
| `put` | `job/kind_ghosts.lua` `tick`; `job/put_down.lua` `tick` | `game/ghosts`, `game/ghosts-over-water`, `game/ghosts-under-a-car` |

A ghost the game won't let it build is tried once more after the rest (somebody may stand there for a moment). One on ground still to come, such as landfill the robots have yet to lay, waits for it, two minutes at most; the others don't wait with it.

What it can't get is looked for only so many times, and then every ghost of that item is left with the one reason. A part that needs a higher quality is fetched, never made. Modules and fuel a blueprint asks for are named at the end, not put in.

## A list of steps

An order in several steps, a round of refuelling, a goal's machine or a ring of turrets is a list of steps. The first failure ends it, unless the step may be left out.

```mermaid
flowchart TD
  steps([A list of steps]):::start --> next{Another step?}:::ask
  next -->|no| done([Done, saying what each step did]):::good
  next -->|yes| craft{Is its item still being crafted?}:::ask
  craft -->|"yes: waits for it"| craft
  craft -->|no| run[Does the step]:::act
  run --> ok{Did it work?}:::ask
  ok -->|yes| next
  ok -->|"a fetch came short"| again[Looks for the rest elsewhere]:::act
  again -->|"found, or the fetch hadn't failed"| next
  again -->|"not found, and the fetch had failed"| fail
  ok -->|"no, but it may be left out"| skip[Goes past it and notes it]:::act
  skip --> next
  ok -->|"no, or 3 minutes without getting anywhere"| fail([Ends: which step, why, and what is done]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `steps`, `next`, `done` | `tool/tools_action.lua` `steps`; `job/kind_steps.lua` `start`, `tick` | `game/steps`, `game/steps-chest` |
| `craft` | `job/kind_steps.lua` `start`, `tick`; `crew/crafts.lua` `pending` | `tasks/long-craft-made` |
| `run`, `ok` | `job/kind_steps.lua` `start`, `tick`, `advanced` | `game/steps`, `tasks/long-step` |
| `again` | `job/kind_steps.lua` `came_short`, `ask_again` | `far-stock/choice` |
| `skip` | `job/kind_steps.lua` `pass_over`, `skip_step`, `left_for_guns` | `tasks/empty-take-goes-on`, `defense/fortify` |
| `fail` | `job/kind_steps.lua` `step_failure`, `fail_empty` | `game/steps`, `tasks/empty-all` |

Left out are: a take that found the machine empty, a machine that another force's guns cover, and the turrets of a ring.

A list looks again eight times at most, and waits up to ten seconds while the base is still being looked through. When a fetch only brought less and nothing more is found, the list goes on, and the step that then lacks the item says how much came.

## A goal's next trip

Every goal and keep-busy job that puts up a plan of places asks one stage for the next trip.

```mermaid
flowchart TD
  plan([A plan of places]):::start --> left{"What is missing, and not taken out by a player?"}:::ask
  left -->|nothing| done([Done]):::good
  left -->|some| ground{"Is something that stays on one of the next spots?"}:::ask
  ground -->|yes| taken([The plan is made anew, or the goal says what stands there]):::bad
  ground -->|no| got{All of the trip's parts at hand?}:::ask
  got -->|no| get[Gets them in one go]:::act
  got -->|yes| trip([A list of 20 steps at most]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `plan`, `left`, `done` | `auto/autopilot_place.lua` `stage`, `missing` | `building/stagerows` |
| `ground`, `taken` | `auto/autopilot_place.lua` `taken`; `production/goals_shared.lua` `ground_words`; `production/cells_places.lua` `plan_places` | `building/takennest`, `building/farmtaken` |
| `got`, `get`, `trip` | `auto/autopilot_place.lua` `stage` | `building/stagerows` |

A goal's plan keeps its spots from orders, a farm's tower included (`building/goalspot`, `building/farmspot`). A goal that stood goes on with its other parts and says once what stands on a spot (`building/linestood`).

Open, and the owner's to decide: a finished column with something on a lost part's spot stops and offers to move, unlike every other kind. Whether it should instead go on with its other machines isn't settled; today it stops.

A part that a bus block's job puts down is the goal's at once, so one picked up while the job goes on stays picked up (`building/blocktaken`).

## Taking down

```mermaid
flowchart TD
  down([Take down an area]):::start --> act{Mark or clear?}:::ask
  act -->|mark| mark[Marks its force's buildings; trees and rocks only when named]:::act
  mark --> chests([Done; chests that aren't its own empty ones are left and named]):::good
  act -->|clear| robots{"Can robots take down what is marked, and not told by hand?"}:::ask
  robots -->|yes| theirs([Left to them]):::good
  robots -->|no| clear([Goes to the nearest marked thing]):::start
  clear --> room{Room in the pack?}:::ask
  room -->|no| full([Stops, saying what is left]):::bad
  room -->|yes| mine[Mines it; what can't be reached or mined is noted]:::act
  mine --> more{More marked?}:::ask
  more -->|yes| clear
  more -->|no| done([Says what it took down, and what it left and why]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `down`, `act`, `mark`, `chests` | `tool/tools_deconstruct.lua` `deconstruct`; `job/kind_pickup.lua` `kept_chests` | `game/deconstruct` |
| `robots`, `theirs` | `tool/tools_deconstruct.lua` `deconstruct`; `job/jobs_ghost_rules.lua` `robots_cover` | `game/deconstruct` |
| `clear`, `more`, `done` | `job/kind_deconstruct.lua` `start`, `tick`, `next_target`, `result` | `game/deconstruct` |
| `mine` | `job/kind_deconstruct.lua` `start`, `tick` | `tasks/clear-works`, `tasks/clear-passes-over` |
| `room`, `full` | `job/kind_deconstruct.lua` `start`, `tick` | `tasks/clear-filled` |

`cancel` takes the marks off again. What an order took down counts as taken out by a player: no goal puts it back.
