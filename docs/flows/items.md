# Items: handing over, filling, taking, picking up

| Starts here | Box |
|---|---|
| tool `give` | `give` |
| kind `give` | `give` |
| tool `insert` | `insert` |
| kind `insert` | `insert` |
| tool `take` | `take` |
| kind `take` | `take` |
| tool `pick_up` | `pick` |
| kind `pickup` | `pick` |

Where a missing item comes from is on the [supply page](supply.md); how it is made is on the [crafting page](crafting.md).

## Give

```mermaid
flowchart TD
  give([Give an item to somebody]):::start --> there{Is that person here and alive?}:::ask
  there -->|no| no([Refused, saying why]):::bad
  there -->|yes| have{Does it hold enough?}:::ask
  have -->|yes| walk[Walks to them, wherever they go meanwhile]:::act
  have -->|no| base[Takes what the base has]:::act
  base --> short{Still short?}:::ask
  short -->|no| walk
  short -->|yes| how{How is the rest to be had?}:::ask
  how -->|by hand| dig[Digs it or makes it]:::act
  how -->|with drills| wait([The order waits while it builds the drills]):::good
  how -->|"not at all, and it holds none"| none([Fails: why, and what it left alone]):::bad
  how -->|"not at all, but it holds some"| walk
  dig --> walk
  walk --> room{Room in their pack?}:::ask
  room -->|none| none
  room -->|yes| done([Handed over; it says when it was fewer than asked]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `give`, `there`, `no` | `job/kind_give.lua` `start`, `tick`; `job/jobs_policy.lua` `person` | `game/give`, `tasks/give-dead` |
| `have`, `base` | `job/kind_give.lua` `start`, `tick`; `job/obtain.lua` `some`, `start`, `tick` | `far-stock/orders` |
| `short`, `how`, `dig` | `job/kind_give.lua` `give_plan`; `job/jobs_gather.lua` `start_gathering`; `job/jobs_making.lua` `start_making` | `game/orders` |
| `wait` | `job/jobs_making.lua` `wait_for_drills` | `order/waits-for-drills` |
| `none` | `job/kind_give.lua` `give_plan`; `job/jobs_making.lua` `not_taken` | `far-stock/said`, `far-stock/theirs` |
| `walk`, `room`, `done` | `job/kind_give.lua` `give_tick` | `players/give` |

The person is looked for all the way: if they leave or die meanwhile, it fails saying nothing was handed over.

## Insert

```mermaid
flowchart TD
  insert([Put an item into a building]):::start --> all{Everything it carries?}:::ask
  all -->|yes| store([Puts its pack into the chest or trunk; armor, guns and ammo stay on]):::good
  all -->|no| takes{"A furnace, a turret or a drill that never takes it?"}:::ask
  takes -->|yes| no([Refused, saying why]):::bad
  takes -->|no| fetch["Gets what is missing: the base, digging, making"]:::act
  fetch --> walk[Walks there]:::act
  walk --> busy{A furnace busy with something else?}:::ask
  busy -->|"yes, for too long"| later([Ends: try again later]):::good
  busy -->|"yes: waits for it"| busy
  busy -->|no| put[Puts it in]:::act
  put --> went{Did any go in?}:::ask
  went -->|no| full([Says it is full, or fails saying why]):::bad
  went -->|yes| more{More asked for, and room for it?}:::ask
  more -->|"yes, the next batch"| fetch
  more -->|no| done(["Says how many are in it, and when it has no fuel"]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `insert`, `all`, `store` | `job/kind_insert.lua` `start`, `tick`, `store_tick` | `tasks/store-in`, `tasks/store-left` |
| `takes`, `no` | `job/feed.lua` `may`; `job/kind_insert.lua` `start`, `never_takes`, `refusal_why` | `feed`, `game/insert`, `tasks/insert-says-why` |
| `fetch` | `job/kind_insert.lua` `fetch`, `insert_plan` | `game/insert`, `far-stock/orders` |
| `walk`, `put`, `went`, `full` | `job/kind_insert.lua` `insert_tick`; `job/feed.lua` `wants`, `put` | `feed`, `game/insert` |
| `busy`, `later` | `job/feed.lua` `ready`; `core/smelter.lua` `patience`; `job/kind_insert.lua` `insert_tick` | no case |
| `more`, `done` | `job/kind_insert.lua` `next_batch`, `insert_tick` | `tasks/insert-all-of-it` |

No case: `busy`, `later`.

A drill is only given coal, or the fuel this planet has: anything else would jam it. Equipment for something with a grid goes into the grid. What an order puts into a chest is left there by its own work.

A furnace or a turret is asked before the trip only when the pack holds too few. Any other building that won't take the item is found out there: the engineer fetches first, then fails saying why.

## Take

```mermaid
flowchart TD
  take([Take from a spot]):::start --> line{A whole line of machines meant?}:::ask
  line -->|yes| each[Goes from one to the next]:::act
  each --> sum([Says what it got, and which had none]):::good
  line -->|no| what{What is there?}:::ask
  what -->|a chest, with no number given| ask([Refused: how many?]):::bad
  what -->|a belt| belt[Takes it off that belt, as far as it reaches]:::act
  what -->|"a machine, or a chest with a number"| making{Is the rest still being made?}:::ask
  making -->|"yes: waits, unless it is too slow"| making
  making -->|no| may{May it take there?}:::ask
  may -->|no| no([Fails, saying whose it is]):::bad
  may -->|yes| got{Anything to take?}:::ask
  belt --> got
  got -->|no| none(["Fails: what the place holds, what stops the machine, where else there is some"]):::bad
  got -->|yes| done([Taken; it says what is still being made]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `take`, `line`, `each`, `sum` | `job/jobs_group.lua` `line_at`, `group_job`, `group_tick` | `tasks/line-group`, `tasks/line-done` |
| `what`, `ask` | `job/kind_take.lua` `check_count` | `game/chest-take`, `tasks/empty-take-count` |
| `belt` | `job/kind_take.lua` `take_off_belt`, `belt_line` | no case |
| `making` | `job/jobs_machines.lua` `keep_waiting`, `making` | `game/take` |
| `may`, `no` | `job/base_supply_hand.lua` `take_out` | `far-stock/gate` |
| `got`, `none`, `done` | `job/kind_take.lua` `start`, `tick`; `job/jobs_machines.lua` `output_blocked`, `short_input` | `game/take` |

No case: `belt`.

A better armor it takes on an order is put on at once.

## Pick up a building or a body

```mermaid
flowchart TD
  pick([Pick up what stands at a spot]):::start --> what{What is there?}:::ask
  what -->|nothing| none([Says there is nothing]):::bad
  what -->|"a chest that isn't its own empty one"| forced{Told to do it anyway?}:::ask
  forced -->|no| kept([Refused, saying whose it is; take gets things out of it]):::bad
  forced -->|yes| walk
  what -->|a body| body[Walks there and takes everything it can carry, at once]:::act
  body --> left([Says what it got back, and what is still there]):::good
  what -->|a building| walk[Walks there and mines it]:::act
  walk --> done{Is it gone?}:::ask
  done -->|"yes, into its pack"| got([Picked up, with what was inside]):::good
  done -->|"yes, but not into its pack"| lost([Says somebody else took it, or it was destroyed]):::bad
  done -->|not within 10 seconds| stuck([Fails, saying what is in the way]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `pick`, `what`, `none` | `job/kind_pickup.lua` `start`, `tick`; `job/jobs_find.lua` `entity_at` | `game/pick-up` |
| `forced`, `kept` | `job/kind_pickup.lua` `kept_chests` | `defense/c79-pickup` |
| `body`, `left` | `job/kind_pickup.lua` `start`, `tick`; `job/kind_recover.lua` `take_corpse`, `grab_corpse` | `full/pick-up`, `game/corpse-grab` |
| `walk`, `done`, `got` | `job/kind_pickup.lua` `start`, `tick`, `mining`, `got` | `tasks/picked-up` |
| `lost` | `job/kind_pickup.lua` `got` | `tasks/pickup-gone` |
| `stuck` | `job/kind_pickup.lua` `start`, `tick` | no case |

No case: `stuck`.

A part of a goal that a player tells it to pick up counts as taken out by that player: the goal doesn't put it back.

A chest the game lets no automation take from, and a silo under one, is never mined. As a step of its own work it doesn't pick up a chest or a furnace that holds things it may not take; an order does.
