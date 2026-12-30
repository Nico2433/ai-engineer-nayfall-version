# Crafting: by hand, and in a furnace

What is crafted by hand goes through one queue per engineer, `crew/crafts.lua`. Nothing else touches the game's own crafting queue.

| Starts here | Box |
|---|---|
| tool `craft` | `craft` |
| kind `fetch_craft` | `look` |
| kind `craft` | `order` |

## Asked to craft something

```mermaid
flowchart TD
  craft([Craft something]):::start --> can{Researched, and made by hand?}:::ask
  can -->|no| no([Refused, saying why]):::bad
  can -->|yes| have{Does the pack have enough for all?}:::ask
  have -->|yes| queue([Into the queue; crafting_done comes when it ends]):::good
  have -->|no| find{Does the base have the rest, or ore to smelt it from?}:::ask
  find -->|"yes, or it isn't looked through yet"| busy{At a job somebody asked for?}:::ask
  busy -->|yes| later([Refused: ask again after that job]):::bad
  busy -->|no| view{Is the base looked through?}:::ask
  view -->|no| look[Stands until it is]:::act
  look --> rest{Is the rest there?}:::ask
  view -->|yes| fetch[Fetches it, smelts what is only ore, then crafts]:::act
  rest -->|yes| fetch
  fetch --> made([Made, saying what came from an unexpected place]):::good
  rest -->|no| some{Enough for at least one?}:::ask
  find -->|no| some
  some -->|yes| part([Makes those, and says what was short]):::good
  some -->|no| miss([Not made: what is missing, and how to get it]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `craft`, `can`, `no` | `tool/tools_recipes.lua` `craft` | `game/craft` |
| `have`, `queue` | `tool/tools_recipes.lua` `craft`; `core/handcraft.lua` `count`; `crew/crafts.lua` `give_way_for` | `game/craft`, `far-stock/craft` |
| `find` | `job/craft_gather.lua` `plan`; `job/supply.lua` `take_steps` | `defense/craftsources`, `far-stock/ore` |
| `busy`, `later` | `tool/tools_recipes.lua` `craft` | `far-stock/craft` |
| `view`, `look`, `rest` | `job/kind_fetch_craft.lua` `tick` | `far-stock/craft` |
| `fetch`, `made` | `job/craft_gather.lua` `plan`; `job/kind_steps.lua` `tick` | `game/craft-gathers`, `far-stock/ore` |
| `some`, `part`, `miss` | `tool/tools_recipes.lua` `craft`; `job/kind_fetch_craft.lua` `tick` | `far-stock/craft`, `game/craft` |

`craft` never digs. What it fetches, or what any order took from a chest, is set aside for that order, so no armor or kit is made of it (`audit/sent_for`). The kit chest is used only when the owner asked for the craft. Ammo that is weaker than what can be had is made, and the answer says so (`defense/turretammo`).

## The queue

```mermaid
flowchart TD
  order([An order for a craft]):::start --> held{"Automatic, and crafting is stopped or its parts are set aside?"}:::ask
  held -->|yes| refused([Not made; asked again later]):::bad
  held -->|no| runs{Is something being crafted?}:::ask
  runs -->|no| make[Handed to the game]:::act
  runs -->|yes| urgent{"More urgent (armor, a lightning rod, turret ammo), with room for what comes back?"}:::ask
  urgent -->|yes| aside[What runs goes back to the front of the list]:::act
  aside --> make
  urgent -->|no| wait[Waits its turn]:::act
  wait --> parts{Are its parts still there?}:::ask
  parts -->|"all or some"| make
  parts -->|"none, or not all"| short[What can't be made is noted]:::act
  make --> loud{Is somebody to be told?}:::ask
  short --> loud
  loud -->|yes| told([crafting_done, with what wasn't made]):::good
  loud -->|"no: a job or autopilot ordered it"| quiet([Whoever ordered it sees it]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `order` | `crew/crafts.lua` `order`; `job/kind_craft.lua` `start` | `game/crafting-priority` |
| `held`, `refused` | `crew/crafts.lua` `refused`; `crew/crafts_spoken.lua` `spoken_for` | `game/crafting-set-aside`, `game/crafting-priority` |
| `runs`, `make` | `crew/crafts.lua` `advance`, `start` | `game/crafting-priority` |
| `urgent` | `crew/crafts.lua` `preempts`, `room`, `owed` | `game/crafting-urgent`, `game/crafting-no-room` |
| `aside` | `crew/crafts.lua` `interrupt` | `game/crafting-urgent`, `game/crafting-care` |
| `wait` | `crew/crafts.lua` `advance`, `waiting` | `game/crafting-priority` |
| `parts`, `short` | `crew/crafts.lua` `advance`, `fell_short` | `tasks/short-told`, `tasks/short-job` |
| `loud`, `told` | `crew/crafts.lua` `tick`, `told_short` | `game/crafting-told`, `tasks/short-told` |
| `quiet` | `job/kind_craft.lua` `tick`; `crew/crafts.lua` `shortfall` | `game/crafting-told`, `tasks/short-job` |

Turns go by who asks: armor and lightning rods, turret ammo, an order, autopilot, the kit; then the oldest first. Turret ammo may use parts that are set aside. When an order lacks just what a craft of autopilot's or of the kit holds, that craft gives the parts back and waits until the order's own is made (`give_way`).

`stop` with `crafting` empties the queue and stops automatic crafts. An order still works. The owner's next message, or switching autopilot on, allows them again. A queue from an older save counts as an order (`game/crafting-old-save`).

## Making an item the base is short of

`give` and `insert` use this when the item isn't there. It ends in a list of steps, or in a reason.

```mermaid
flowchart TD
  want([An item to hand over or put in]):::start --> stock[Collects what the base has of it and of its parts]:::act
  stock --> has{"For each raw material missing: does the base make it?"}:::ask
  has -->|yes| collect[Collects it, waiting for the machines]:::act
  has -->|"no, or over 50 with fewer than 3 drills on it"| can{Can it be dug by hand here, or smelted from an ore at hand?}:::ask
  can -->|no| fail([Fails, saying what can't be had]):::bad
  can -->|yes| much{"Over 10 to dig where a drill could, or a big order short of drills?"}:::ask
  much -->|"yes, and its drills were built already"| fail
  much -->|"yes, the first time"| drills([The order waits while it builds the drills]):::good
  much -->|no| how{Dug or smelted?}:::ask
  how -->|dug| dig[Digs it]:::act
  how -->|smelted| smelt[Smelts it by hand]:::act
  collect --> last([Crafts what is crafted, and hands it over]):::good
  dig --> last
  smelt --> last
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `want` | `job/kind_give.lua` `start`; `job/kind_insert.lua` `start` | `game/orders` |
| `stock` | `job/jobs_making.lua` `plan_steps`, `raw_for` | `game/orders`, `game/base` |
| `has`, `collect` | `job/jobs_making.lua` `supplied`, `drill_fed` | `game/base` |
| `can` | `job/jobs_making.lua` `raw_source`, `smelted_from` | `far-stock/ore` |
| `fail` | `job/jobs_making.lua` `plan_steps`, `make_steps` | `game/base` |
| `much`, `drills` | `job/jobs_policy.lua` `too_much_by_hand`; `job/jobs_making.lua` `wait_for_drills` | `game/orders` |
| `how`, `dig` | `job/jobs_making.lua` `plan_steps` | `planets/advice` |
| `smelt` | `job/jobs_making.lua` `furnace_steps` | `game/orders` |
| `last` | `job/kind_steps.lua` `tick`; `job/kind_give.lua` `tick` | `game/orders` |

How an order waits for its drills is on the [jobs page](jobs.md). What the engineer does by itself (autopilot's jobs, a block's, its kit's) is held neither to the ten nor to the three drills: it digs (`by_itself` in `job/jobs_policy.lua`).

## Smelting by hand

```mermaid
flowchart TD
  plates([Plates or bricks to smelt]):::start --> free{A furnace of its own standing free within 32 tiles?}:::ask
  free -->|yes| burns{"Does something here burn in it? (not asked of an electric one)"}:::ask
  free -->|no| own{Does it hold one that burns fuel, or can it make one?}:::ask
  own -->|no| fail([Can't smelt, saying why]):::bad
  own -->|yes| room{Room near the engineer?}:::ask
  room -->|no| fail
  room -->|yes| place[Places it]:::act
  place --> burns
  burns -->|no| fail
  burns -->|yes| fuel[Puts in just the fuel it will burn]:::act
  fuel --> ore[Puts the ore in, 50 at a time]:::act
  ore --> take([Takes the plates out as they come]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `plates`, `place` | `job/jobs_making.lua` `furnace_steps` | `game/orders`, `far-stock/ore` |
| `free` | `job/jobs_making.lua` `furnace_steps`; `job/base_supply.lua` `reserved` | `audit/furnace_free` |
| `own` | `job/jobs_making.lua` `new_furnace` | `stripped/no-furnace` |
| `fail` | `job/jobs_making.lua` `furnace_steps` | `stripped/no-furnace`, `planets/advice` |
| `room` | `core/util.lua` `can_build` | `game/orders` |
| `burns` | `production/goals_capabilities.lua` `burner_fuel` | `planets/advice` |
| `fuel`, `ore`, `take` | `job/jobs_making.lua` `furnace_steps`; `job/kind_steps.lua` `tick` | `game/orders` |

Over 50 to smelt, it uses two furnaces if it can. A furnace that belongs to a goal is never used. New ones stay standing.
