# Autopilot: one decision from start to end

Autopilot (`keep_busy` in the code) chooses the next job whenever the engineer has none. The same turn also works on the player's goals, and on orders that wait for drills, when autopilot is off.

## Is it time to decide?

```mermaid
flowchart TD
  tick([Every half second, for each engineer]):::start --> work{"Not aboard a ship, and: autopilot on, a player's goal, a goal with a part destroyed, or an order running or waiting?"}:::ask
  work -->|no| idle([Nothing]):::good
  work -->|yes| job{A job running?}:::ask
  job -->|"a player's, or it digs"| fuel[Only looks whether the machines it waits on need fuel]:::act
  job -->|its own| go([The job goes on]):::good
  job -->|no| quiet{"Did the AI act in the last 3 seconds, or did a job just fail?"}:::ask
  quiet -->|yes| wait([Waits; longer after each failure, up to a minute]):::good
  quiet -->|no| same{Nothing to do last time, and nothing changed since?}:::ask
  same -->|yes| wait2([Looks less often, up to every 5 seconds]):::good
  same -->|no| turn{Has another engineer decided this tick?}:::ask
  turn -->|yes| next([Its turn comes half a second later]):::good
  turn -->|no| choose[Surveys its base and chooses]:::act
  choose --> found{Something to do?}:::ask
  found -->|yes| start1([Starts the job, and says what it is]):::good
  found -->|no| why([Says what it waits for]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `tick`, `work`, `idle` | `events/events_ticks.lua` `keep_busy`; `auto/autopilot.lua` `tick` | `autopilot/owner-request` |
| `job`, `go` | `auto/autopilot.lua` `run` | `order/refuels` |
| `fuel` | `auto/autopilot_decide.lua` `fuel_order`, `cut_for_fuel` | `order/refuels`, `order/long-order` |
| `quiet`, `wait` | `auto/autopilot.lua` `run`, `finished` | `audit/ai_quiet` |
| `same`, `wait2` | `auto/autopilot.lua` `back_off`, `waits`, `idle_stamp` | `planet-goals/idle-decision` |
| `turn`, `next` | `core/budget.lua` `decision_turn`, `decision_order` | `multi/turns`, `multi/starvation` |
| `choose`, `found`, `start1`, `why` | `auto/autopilot.lua` `run`; `auto/autopilot_decide.lua` `decide` | `autopilot/base` |

When it decides, looking after the turrets and its other work take turns, so neither holds up the other. How machines are fuelled, turrets loaded and lost things rebuilt is on the [upkeep page](upkeep.md).

## What comes first

The first line that gives something to do wins. A job that failed three times the same way is passed over for a while.

```mermaid
flowchart TD
  choose([Chooses]):::start --> keep[What the player told it to keep filled]:::act
  keep --> dig["Drills for fuel that nothing digs: for a goal's line; with autopilot on, on Nauvis, the coal drills"]:::act
  dig --> fuel[Fuel for its machines]:::act
  fuel --> guard["Autopilot on, on Nauvis: turrets and their ammo, what was destroyed, scouting, repairs"]:::act
  guard --> store["Autopilot on, on Nauvis: a full pack is emptied into storage"]:::act
  store --> move["Nauvis, once the bus is up: machines fed by hand move onto it"]:::act
  move --> goals[The player's goals]:::act
  goals --> order[An order that waits for drills]:::act
  order --> on{Autopilot on?}:::ask
  on -->|no| stop([Says what the goals wait for]):::good
  on -->|yes| labs[Packs that exist go into the labs]:::act
  labs --> route{"On Nauvis, at the start of a game, and can the opening be built?"}:::ask
  route -->|yes| opening([The opening]):::start
  route -->|no| general([The next milestone]):::start
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `choose` | `auto/autopilot_decide.lua` `choose`; `auto/autopilot_core.lua` `open`, `tally` | `autopilot/base`, `audit/fails_apart` |
| `keep` | `auto/autopilot_keep.lua` `action` | `keep-fed` |
| `dig` | `auto/autopilot_sources.lua` `line_fuel_drill`; `auto/autopilot_build_order.lua` `coal_first` | `multi/coal-first` |
| `fuel` | `auto/autopilot_upkeep.lua` `maintenance` | `order/refuels`, `multi/coal-first` |
| `guard` | `combat/guards.lua` `next`, `decide`; `auto/autopilot_defend.lua` `turret_ammo`, `defend`, `gun_ammo`, `scout`; `auto/autopilot_build_order.lua` `pairs_back`; `auto/autopilot_decide.lua` `put_back`; `auto/autopilot_rebuild.lua` `rebuild`; `auto/autopilot_build.lua` `repair` | `pollution/turrets`, `lines-race/pairs-back`, `lines-race/coal-cut` |
| `store` | `production/stash.lua` `decide` | `stash` |
| `move` | `production/cells_upkeep.lua` `move_to_bus` | `audit/goal_moves` |
| `goals` | `auto/autopilot_decide.lua` `goal_work` | `ids/ledgers` |
| `order` | `auto/autopilot.lua` `starter` | `order/waits-for-drills` |
| `on`, `stop`, `labs` | `auto/autopilot_decide.lua` `choose`; `production/cells_labs.lua` `labs_starved` | `audit/lab_packs` |
| `route`, `opening`, `general` | `auto/autopilot_routes.lua` `route`, `past_start`, `lacking` | `opening` |

The opening burns coal. Where no coal is on the map within 256 tiles of the start (looked at again later), where coal is no fuel, or where a mod's drill takes something that can't be had, there is no opening: it says so once and works from what the base makes.

After a refuelling trip, the goals get as long as the trip took before the next one.

## The opening on Nauvis

```mermaid
flowchart TD
  opening([The opening]):::start --> base{Coal, iron, copper and stone drills up?}:::ask
  base -->|no| drills[The drill and furnace furthest behind]:::act
  base -->|yes| steam["A steam plant, a lab, red science into it"]:::act
  steam --> three["Researches automation, logistics and electric drills"]:::act
  three --> belt[Coal by belt to the boilers]:::act
  belt --> dirty{"Is pollution at or near a nest, with no loaded turret toward it or a building of its base lost in the last 5 minutes?"}:::ask
  dirty -->|yes| hold["Holds back new drills, boilers, machines and labs; burner drills are still swapped for electric ones"]:::act
  dirty -->|no| grow["More power, ore lines, electric drills, longer smelting"]:::act
  hold --> rest
  grow --> rest[A radar, more labs, then goals of its own: science packs, the mall]:::act
  rest --> research[Researches what its packs pay for]:::act
  research --> none([Nothing left: keeps everything running]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `opening`, `base`, `drills` | `auto/autopilot_build_order.lua` `next_goal`; `auto/autopilot_steps.lua`; `auto/autopilot_build.lua` `build` | `autopilot/base`, `autopilot/coal-loop`, `multi/one-opening` |
| `steam` | `auto/autopilot_build_order.lua` `later_steps`; `auto/autopilot_steam.lua` `steam`; `auto/autopilot_science.lua` `science` | `autopilot/power`, `autopilot/science`, `audit/lab_theirs` |
| `three` | `auto/autopilot_build_order.lua` `research` | `autopilot/research` |
| `belt` | `auto/autopilot_coal.lua` `coal_belt`, `coal_places` | `autopilot/coal-belt`, `autopilot/boilers` |
| `dirty`, `hold` | `auto/pollution.lua` `hold`, `held`, `manage` | `pollution/hold`, `pollution/lost`, `pollution/guarded` |
| `grow` | `auto/autopilot_steam.lua` `more_power`, `plant_anew`, `upgrade`; `auto/autopilot_ore_lines.lua` `ore_lines`; `auto/autopilot_ore_growth.lua` `grow_smelting` | `autopilot/power-growth`, `autopilot/ore-lines`, `grow/grew`, `audit/plant_anew` |
| `rest` | `auto/autopilot_decide.lua` `autonomous`; `auto/autopilot_science.lua` `more_science`; `production/goals_lifecycle.lua` `next_autonomous` | `autopilot/green`, `bus/mall` |
| `research`, `none` | `production/cells_labs.lua` `keep_researching`; `auto/autopilot_decide.lua` `choose` | `autopilot/research` |

With no room for a steam plant, the lab goes on the power the player has near home, if there is any (`audit/lab_theirs`). A plant that can't grow where it stands gets a second one elsewhere, said once (`audit/plant_anew`, `audit/plant_stuck`).

## The next milestone, anywhere else

```mermaid
flowchart TD
  general([The next milestone]):::start --> drill["Three burners or more, and their fuel is dug but isn't coal: a drill for it"]:::act
  drill --> goals[Its own goals: built and fed]:::act
  goals --> what{What is next in the research tree?}:::ask
  what -->|unlocked by doing| doing[Does it]:::act
  what -->|a pack nothing makes| pack[Adds a goal for the pack]:::act
  what -->|labs| lab[Fills the labs; more packs when the labs use more]:::act
  what -->|only a recycler gives it| recycle[Runs one by hand]:::act
  what -->|another planet has it| import1[Tries it with what is held]:::act
  what -->|nothing| left([Wakes the AI once: nothing left, or what is asked of the player]):::good
  doing --> able{Did that give a job?}:::ask
  pack --> able
  lab --> able
  recycle --> able
  import1 --> able
  able -->|yes| job([Does the job]):::good
  able -->|it only waits| other[Tries the next two as well]:::act
  able -->|it can't| ask[Asks the player or leaves it, said once]:::act
  ask --> other
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `general`, `goals` | `auto/autopilot_routes.lua` `general` | `planets/soak` |
| `drill` | `auto/autopilot_sources.lua` `fuel_drill` | no case |
| `what` | `knowledge/milestones.lua` `choose`, `next` | `planets/milestones` |
| `doing` | `production/unlock.lua` `advance` | `planets/trigger-exec` |
| `pack`, `lab`, `import1` | `auto/autopilot_routes.lua` `carry_out`, `reconcile_science` | `planets/burner-science`, `autopilot/regressions` |
| `recycle` | `production/salvage.lua` `advance` | `planets/recycle-step` |
| `able`, `job`, `other` | `auto/autopilot_routes.lua` `pursue`, `to_pursue` | `planets/burner-science` |
| `ask` | `auto/autopilot_routes.lua` `pursue`; `knowledge/milestones.lua` `request`, `skip_for` | `imports/asked` |
| `left` | `auto/autopilot_routes.lua` `settle` | `audit/left_once` |

No case: `drill`.

## A job of its own ends

```mermaid
flowchart TD
  ended([The job ends]):::start --> ok{Did it work?}:::ask
  ok -->|yes| said([Says what was built; decides again at once]):::good
  ok -->|"no, plants still growing"| grown([Waits until they are grown; that is no failure]):::good
  ok -->|no| guns{"Another force's gun reaches the place?"}:::ask
  guns -->|"yes, a goal being built"| gone([The goal waits until the gun is gone]):::bad
  guns -->|"yes, a goal that stood"| leaves([That machine is left out; the goal stays]):::good
  guns -->|"yes, anything else"| aside
  guns -->|no| count{"The third time, or the same part put down over and over?"}:::ask
  count -->|no| pause([A pause, longer after each failure in a row]):::good
  count -->|"yes, a goal's"| blocked(["The goal is blocked, and taken up again later; one that stood stays, and is looked at again later"]):::bad
  count -->|"yes, a step of the opening"| skip([Skipped, and said; tried again after half an hour]):::bad
  count -->|"yes, any other"| aside([Set aside for 5 minutes, then longer, up to an hour]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `ended`, `ok`, `said`, `count`, `pause` | `auto/autopilot.lua` `finished` | `autopilot/base`, `audit/fails_apart` |
| `grown` | `auto/autopilot.lua` `finished` | `audit/still_growing` |
| `guns`, `gone`, `leaves` | `auto/autopilot.lua` `finished`; `production/goals_lifecycle.lua` `block_on_guns` | `defense/gungoal`, `defense/gdone` |
| `blocked` | `auto/autopilot.lua` `finished`; `production/goals_lifecycle.lua` `block`, `revive` | `audit/replan`, `audit/churn`, `audit/goal_part_lost` |
| `skip` | `auto/autopilot.lua` `finished`; `auto/autopilot_again.lua` `again` | `audit/given_up` |
| `aside` | `auto/autopilot_core.lua` `tally` | `audit/fails_apart` |
