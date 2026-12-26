# Site search: finding ground, a bit each tick

Everything that needs a place looks for it in small steps, so that no tick is long. Where walking routes come from is in [moving](moving.md).

## One search, step by step

```mermaid
flowchart TD
  need([A goal needs ground]):::start --> turn{"Is it this one's turn, and is any of the tick's budget left?"}:::ask
  turn -->|"no: it keeps its place in the queue"| later[Asks again: next tick, or a column at the next decision]:::act
  later --> turn
  turn -->|yes| step[Tries a few places, and remembers where it was]:::act
  step --> found{Found one?}:::ask
  found -->|not yet| later
  found -->|"no, all tried"| none([Blocked, with what was in the way]):::bad
  found -->|yes| again{Did somebody claim it meanwhile?}:::ask
  again -->|yes| turn
  again -->|no| keep([Its ground now: others keep off it, built or not]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `need` | `production/cells_plan.lua` `plan_site`; `production/cells_build.lua` `build` | `outposts/waits` |
| `turn` | `core/budget.lua` `turn`, `take`, `afford` | `outposts/turnqueue`, `multi/starvation`, `outposts/budget` |
| `later` | `auto/autopilot.lua` `step_searches` | `outposts/waits`, `multi/turns` |
| `step`, `found` | `production/outpost_site.lua` `step`; `production/fluid_line_place.lua` `step`; `production/belt_line.lua` `step`; `production/farm_site.lua` `find_site`; `production/cells_search.lua` `find_column` | `fluid-lines/slices`, `outposts/diagonal` |
| `none` | `production/goals_lifecycle.lua` `block` | `outposts/blockers` |
| `again` | `production/outpost_site.lua` `step`; `production/fluid_line_routes.lua` `init` | `outposts/claims`, `multi/claims` |
| `keep` | `production/goals_index.lua` `touch`; `production/claims.lua` `keep_out` | `multi/areas` |

One search gets its turn each tick, over every engineer and goal. One that is passed over four times for want of budget makes the others wait for it. Where a search was is kept in the save, so loading or a player joining changes nothing.

## Is this spot free?

```mermaid
flowchart TD
  spot([A spot is tried]):::start --> game{Would the game allow the building there?}:::ask
  game -->|no| no([Not this one]):::bad
  game -->|yes| cold{Do machines freeze on this planet?}:::ask
  cold -->|"yes, and nothing warms it"| no
  cold -->|no, or it is warm| tower{In the planting area of a farm tower?}:::ask
  tower -->|yes| no
  tower -->|no| goals{On a goal's ground, whoever's it is?}:::ask
  goals -->|yes| no
  goals -->|no| plans{Where any engineer plans something, or is about to build?}:::ask
  plans -->|yes| no
  plans -->|no| yes([Free]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `spot`, `game` | `core/util.lua` `can_build` | `cold` |
| `cold` | `knowledge/site.lua` `needs_heat`, `warm`, `stays_warm` | `cold`, `planets/lava-heat` |
| `tower` | `knowledge/sources.lua` `tower_areas`; `knowledge/site.lua` `blocking` | `planets/farm-supply` |
| `goals` | `knowledge/goals_ledger.lua` `areas_on`; `production/goals_index.lua` `areas_near` | `multi/areas`, `audit/hung_ground` |
| `plans` | `production/claims.lua` `planned`, `others` | `multi/plan-surface`, `multi/dead-plan`, `audit/planned_spot` |
| `no`, `yes` | `production/claims.lua` `keep_out`, `free` | `multi/claims` |

A dead engineer's plans still count. An order to place something by hand is held only to what the game allows, warmth and the towers; put where a goal's own part stands, it is told whose ground that is (`start` in `job/kind_place.lua`). Ghosts on a goal's ground are skipped with the reason (`production/goals_index.lua`, `reservation`).

## Where a column of machines goes

```mermaid
flowchart TD
  column([A plain goal's column]):::start --> fluid{Does a machine need a fluid?}:::ask
  fluid -->|yes| pipe{A pipe of the owner's with some to spare, or a supply of its own?}:::ask
  pipe -->|yes| beside([Beside it]):::good
  pipe -->|no| nofluid([Blocked: no fluid]):::bad
  fluid -->|no| burner{Do its machines burn fuel?}:::ask
  burner -->|yes| home[Round home, or the named place; where it freezes, along lava or heat]:::act
  burner -->|no| bus{Its own bus with a slot free, and no place named?}:::ask
  bus -->|yes| slot([The slot on its bus]):::good
  bus -->|no| poles[Beside a powered pole, then up to 40 tiles off]:::act
  home --> clear{Clear ground?}:::ask
  poles --> clear
  clear -->|yes| there([There, with room to grow and a line of poles]):::good
  clear -->|no| fewer{Would it fit with a machine less?}:::ask
  fewer -->|yes| column
  fewer -->|no| noroom([Blocked: no room]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `column`, `burner` | `production/cells_search.lua` `find_column` | `goals/built`, `parts-column` |
| `fluid`, `pipe`, `beside` | `production/cells_search.lua` `find_piped`, `find_supplied` | `planets/steam-join`, `planets/steam-supply` |
| `nofluid` | `production/cells_search.lua` `find_piped` | `audit/no_fluid` |
| `home` | `production/cells_search.lua` `find_column`; `knowledge/site.lua` `nearest_heat` | `planet-goals/peat-and-science` |
| `bus`, `slot` | `production/cells_sites.lua` `on_bus` | `bus/built` |
| `poles`, `clear`, `there` | `production/cells_search.lua` `spread`, `find_column` | `goals/site`, `goals/built` |
| `fewer`, `noroom` | `production/cells_build.lua` `shrink_column`, `build` | `audit/half` |
