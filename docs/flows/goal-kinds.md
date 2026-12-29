# Goal kinds: what the special goals do instead

These goals are asked for and blocked like the [plain ones](goals.md). What differs is the site, the building and what counts as done. Each kind has a place in `knowledge/goal_kinds.lua`, where its engine says what it answers for itself. A farm, an outpost, a recycler and a [bus block](bus-block.md) have a `decide` and a `measure` of their own; a line, a fluid line and the mall are worked on and measured by the plain goal's code. A blocked farm, outpost or bus block is never planned anew by itself (`not_again`); a farm goes on as it stands once it can be seeded, a bus block once its missing part comes (`again`).

| Starts here | Box |
|---|---|
| goal `farm` | `farm` |
| goal `outpost` | `mine` |
| goal `line` | `line` |
| goal `products` | `mall` |
| goal `fluid` | `fluid` |
| goal `recycle` | `recycle` |

## Farm

```mermaid
flowchart TD
  farm([A goal for what a plant gives, or for its seed]):::start --> tower{Was a standing tower named?}:::ask
  tower -->|yes| fit{May it use it, and can the plant grow there?}:::ask
  fit -->|no| no([Refused with the reason]):::bad
  tower -->|no| site{Is there ground where the plant grows?}:::ask
  site -->|no| room([Blocked: no room]):::bad
  fit -->|yes| keep
  site -->|yes| keep[A standing tower first: fuel and seeds]:::act
  keep --> seeds{Seeds, or a way to them?}:::ask
  seeds -->|"none, and nothing grows"| dead([Blocked: no seed; starts again when there is one]):::bad
  seeds -->|"none, plants still growing"| said[Said once; the farm goes on]:::act
  seeds -->|yes| parts[Places what is missing: tower, inserter, chest, poles]:::act
  said --> parts
  parts --> loop[If its harvest can make the seed: a machine beside it that does]:::act
  loop --> done([Complete once a harvest has reached the chest; kept going after]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `farm`, `tower` | `production/goals_farms.lua` `farm_plan`, `add_farm`; `tool/tools_goal.lua` `tools.goal` | `planets/planting`, `planets/seed-loop` |
| `fit`, `no` | `production/goals_farms.lua` `add_farm_at` | `planets/seed-loop` |
| `site`, `room` | `production/farm_site.lua` `find_site`; `production/farm_run.lua` `site_step` | `planets/farm-supply` |
| `keep` | `production/farm_run.lua` `supply` | `planets/seed-loop` |
| `seeds`, `dead` | `production/farm_run.lua` `farm_dead`, `no_seed` | `planet-goals/empty-farm` |
| `said` | `production/farm_run.lua` `out_of_seeds` | `audit/seeds_said` |
| `parts` | `production/farm_run.lua` `decide`, `places` | `planets/seed-loop`, `planet-goals/farm-taken` |
| `loop` | `production/farm_loop.lua` `seed_loop`, `add_loop`; `production/farm_run.lua` `keep_loop` | `planets/seed-loop`, `planets/seed-loop-late` |
| `done` | `production/farm_run.lua` `evaluate`, `tower_mined` | `planets/seed-loop` |

With a seed machine the farm is complete only when a seed of its own making is back in the tower. The harvest stays in the chest: a farm never feeds furnaces by itself.

## Outpost

The tool `mine_patch` makes this goal; the [mining page](mining.md) has the tool.

```mermaid
flowchart TD
  mine([Drills on a patch: a rate, a number, or all one belt takes]):::start --> patch{A patch there that needs no fluid?}:::ask
  patch -->|no| no([Blocked, saying which]):::bad
  patch -->|yes| net{A powered network near, and electric drills to be had?}:::ask
  net -->|yes| electric[Electric drills, with a line of poles]:::act
  net -->|no| burner{A burner drill and its fuel?}:::ask
  burner -->|no| no
  burner -->|yes| lane[Burner drills, their fuel on one side of the belt]:::act
  electric --> room{"Room for one row, or for two?"}:::ask
  lane --> room
  room -->|"no poles reach it"| burner
  room -->|no| no
  room -->|yes| build[Builds drills, belt, inserter and chest]:::act
  build --> leak{Did somebody build beside it since?}:::ask
  leak -->|"yes, and it would feed or drain it"| no
  leak -->|no| rate{Does the asked rate reach the chest for a minute?}:::ask
  rate -->|"not yet: fuel chests are filled"| rate
  rate -->|yes| done([Complete; lost parts are put back, a full chest or dry ore is said once]):::good
  rate -->|"no, for want of what a player took out"| gave([Given up, saying what arrives without it]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `mine` | `tool/tools_goal.lua` `tools.mine_patch`; `production/outpost_search.lua` `add` | `outposts/electric` |
| `patch`, `no` | `production/outpost_search.lua` `add`, `product_blocker` | `outposts/blockers`, `outposts/scrap` |
| `net`, `electric` | `production/outpost_search.lua` `pick_stage`, `drill_stage` | `outposts/electric`, `outposts/bigpoles` |
| `burner`, `lane` | `production/outpost_search.lua` `drill_stage`, `to_burner` | `outposts/fallback` |
| `room` | `production/outpost_site.lua` `step`, `stage_rank`, `check` | `outposts/half`, `outposts/diagonal`, `outposts/claims` |
| `build` | `production/outpost_run.lua` `decide` | `outposts/electric` |
| `leak` | `production/outpost_site.lua` `leaks` | `outposts/leak`, `outposts/conflict` |
| `gave` | `production/outpost_run.lua` `evaluate`; `production/goals_parts.lua` `give_up_over_parts` | no case |
| `rate`, `done` | `production/outpost_run.lua` `evaluate`, `keep_fuel` | `outposts/output`, `outposts/mined`, `outposts/foreignchest` |

No case: `gave`.

## Smelting lines, and the mall

A line is a goal whose one recipe smelts something mined. Autopilot adds the mall, and `goal` with the item `mall` does too.

```mermaid
flowchart TD
  line([Ore or stone to be smelted]):::start --> patch{A patch near home, and burner drills for it?}:::ask
  patch -->|no| no([Not a line: a plain goal, or blocked with the reason]):::bad
  patch -->|yes| many{How many pairs of drill and furnace?}:::ask
  many -->|a few| pairs[Each drill drops straight into its furnace, which fills a chest]:::act
  many -->|more| belt[One belt with ore on one side and fuel on the other; furnaces along it]:::act
  belt --> fuel[Its fuel chest is kept filled, unless it has fuel drills]:::act
  mall([Every building the mall can make by now]):::start --> column[One column of machines, a chest for each building]:::act
  pairs --> rate([Complete at its measured rate]):::good
  fuel --> rate
  column --> each([Complete once one of each has come out]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `line`, `patch`, `many`, `no` | `production/lines.lua` `plan`, `size` | `lines/goal`, `planet-goals/lignumis-line` |
| `pairs` | `production/lines.lua` `place`; `production/cells_build.lua` `build_line` | `lines/drills`, `lines/no-carrying` |
| `belt` | `production/belt_line.lua` `step` | `planet-goals/belt`, `planet-goals/belt-fitted` |
| `fuel` | `production/cells_build.lua` `keep_belt` | `planet-goals/belt` |
| `mall`, `column` | `production/goals_create.lua` `add_mall`, `mall_plan` | `bus/mall` |
| `rate`, `each` | `production/goals_measure.lua` `evaluate`, `finish` | `lines/goal`, `bus/mall` |

The mall is planned from parts that can be had here, its own included; else it is blocked and says which (`audit/mall_kit`, `audit/mall_fulgora`). Who brings fuel is on the [upkeep page](upkeep.md).

## Fluid lines

```mermaid
flowchart TD
  fluid([A recipe that takes or gives a fluid]):::start --> can{Can it be joined by pipes?}:::ask
  can -->|no| no([Blocked: says what it can't do]):::bad
  can -->|yes| site{A shore or an oil field with a way for pipes?}:::ask
  site -->|"looking: a bit each tick"| site
  site -->|no| no
  site -->|yes| build[Builds pump, pipes, machines, tank, inserters and chests]:::act
  build --> whole{Is every part there?}:::ask
  whole -->|"no: destroyed"| back[Put back where it was; after three failures again in 10 minutes]:::act
  whole -->|"no: a player took it"| left([Left out, and said once]):::bad
  back --> whole
  whole -->|yes| run[Fuel, and the other ingredients carried to its chests]:::act
  run --> done([Complete at its measured rate]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `fluid`, `can`, `no` | `production/goals_fluid.lua` `executor`, `fluid_shape`, `graph_build` | `fluid-lines/planner`, `fluid-lines/plastic` |
| `site` | `production/fluid_line_place.lua` `step`; `production/cells_plan.lua` `fluid_site` | `fluid-lines/slices`, `fluid-lines/field` |
| `build` | `production/cells_build.lua` `build_fluid`; `production/fluid_line_place.lua` `places` | `fluid-lines/sulfur`, `fluid-lines/advanced-oil` |
| `whole`, `back`, `left` | `production/cells_build.lua` `keep_fluid`; `production/fluid_line_verify.lua` `init` | `fluid-lines/fulgora-repair` |
| `run` | `production/cells_build.lua` `feed_fluid_inputs`, `fluid_fuel` | `fluid-lines/concrete`, `planet-goals/fluid-upkeep` |
| `done` | `production/goals_measure.lua` `evaluate`, `finish` | `fluid-lines/rate` |

## Recycling

```mermaid
flowchart TD
  recycle([What only a recycler gives here]):::start --> plates{Copper plates out of scrap, or red science from them?}:::ask
  plates -->|no| one[One recycler, a chest and a lightning rod]:::act
  one --> feed[Fed and emptied by hand, batch after batch]:::act
  plates -->|yes| tech{Research missing for its parts?}:::ask
  tech -->|"yes, for science"| step[Researches it first, with the hand-fed recycler]:::act
  step --> tech
  tech -->|no| cell[A sorting cell: two recyclers, filtered inserters, chests]:::act
  cell --> drill{A scrap drill on a patch beside it?}:::ask
  drill -->|yes| self[Runs by itself when lightning gives power]:::act
  drill -->|no| carry[Scrap is brought by hand]:::act
  feed --> done([Complete at a count, never at a rate]):::good
  self --> done
  carry --> done
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `recycle`, `plates` | `production/goals_farms.lua` `add_recycle`, `add_sorting`; `production/salvage_sort.lua` `sort_route` | `planets/sorting-cell` |
| `one`, `feed` | `production/salvage.lua` `build`, `recycle` | `planets/recycler-build` |
| `tech`, `step` | `production/salvage.lua` `prerequisite`, `goal_step` | `planets/sorting-fresh` |
| `cell` | `production/salvage_sort.lua` `cell_build`, `cell_filters` | `planets/sorting-cell`, `planets/sorting-science` |
| `drill`, `self` | `production/salvage_sort.lua` `scrap_drill`, `drill_site`, `sort_step` | `planets/sorting-drill` |
| `carry` | `production/salvage_sort.lua` `sort_step`, `cell_tend` | `planets/sorting-cell` |
| `done` | `production/salvage.lua` `goal_step`; `production/goals_farms.lua` `add_recycle` | `planets/sorting-cell` |

A sorting cell asked for more than its lightning can power is built for what that gives, and the goal says so (`add_sorting`).
