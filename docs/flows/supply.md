# Supply: where an item comes from

Every order, build, goal and refuelling that lacks an item asks the same two questions: where is it to be had, and may it be taken there. `job/supply.lua` answers the first, `job/base_supply_hand.lua` the second.

| Starts here | Box |
|---|---|
| kind `supply` | `errand` |
| kind `collect` | `collect` |
| kind `order_supply` | `marked` |

## Which place it goes to

```mermaid
flowchart TD
  need([An item is short]):::start --> gather["Lists every place near that holds some: its own buildings, then the chests it was given"]:::act
  gather --> on{"Is 'Take from the force's production' on?"}:::ask
  on -->|yes| base["Adds what the base's machines fill within 64 tiles, and the landing pads"]:::act
  on -->|no| pick
  base --> pick[Finds the round that costs the least and brings it all]:::act
  pick --> all{Does a round bring it all?}:::ask
  all -->|yes| go([That round]):::good
  all -->|"no, or a long way"| looked{Is the base looked through?}:::ask
  looked -->|no| wait([Asks again in a moment, ten seconds at most]):::good
  looked -->|yes| far["Adds what lies farther off: its own far chests, and with the setting on the base's"]:::act
  far --> again{And now?}:::ask
  again -->|yes| go
  again -->|no| part([The fullest near ones first; the rest is made, dug or asked for]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `need` | `job/supply.lua` `plan`, `find`, `take_steps` | `far-stock/orders` |
| `gather` | `job/supply.lua` `where`; `job/jobs_own_stock.lua` `own_sources`; `job/jobs_chests.lua` `allowed_chests` | `far-stock/place`, `far-stock/orders` |
| `on`, `base` | `job/base_supply.lua` `on`, `classify`; `job/base_supply_view.lua` `holders` | `far-stock/off`, `far-stock/coal` |
| `pick`, `all`, `go` | `job/supply_decide.lua` `decide`; `knowledge/supply_choice.lua` `pick`, `route` | `far-stock/choice` |
| `looked`, `wait` | `job/jobs_supply.lua` `supply_done`; `job/base_supply_view.lua` `look_over` (the one clock of a wait, from when the look began) | `far-stock/craft` |
| `far`, `again` | `job/supply.lua` `where`; `job/supply_decide.lua` `decide`; `job/base_supply_view.lua` `far` | `far-stock/trips`, `far-stock/chest` |
| `part` | `job/supply.lua` `take_steps` | `far-stock/choice` |

How far each place is decides, not whose it is; whose it is only decides between about equal ones. One of its own machines that an arm empties counts as 30 tiles farther off, unless a player pinged it: something else lives on what it makes (`far-stock/choice`). More than 100 tiles off, a place counts only when what it gives is worth the walk; a fight on, a hit just taken or a full pack change how many it takes there, not whether it goes (`far-stock/trips`). A row with `far = "part"` goes for part of what is short; `least` is how many the far places must bring then (`feed_order`: 20). `feeds` names the machines a taking is for: a chest keeps nothing back for them (`keep-fed`).

A chest is "given" when a player pinged it or gave it a place in the engineer's memory. A machine a player pinged is given too, for that order, with what it has made. The base's production is a chest, a machine's output, a backed-up belt or a landing pad. A chest that nothing fills and nothing empties (a loose chest) is a source too, with the setting on, and the last one: only for what own and given places, production and landing pads don't bring, walked to after them, and the order's answer names it (`supply_choice.pick`, `far-stock/chests`).

## May it take there?

Asked when a place is chosen, and again when the engineer stands beside it.

```mermaid
flowchart TD
  may([May it take from this building?]):::start --> here{"Still there, on this planet, its force's?"}:::ask
  here -->|no| no([Left alone; looks for another place]):::bad
  here -->|yes| asked{Did somebody ask for it at that very spot?}:::ask
  asked -->|yes| yes([Takes it]):::good
  asked -->|no| kit{Its own chest for guns and armor?}:::ask
  kit -->|"yes, and it works for itself without arming"| no
  kit -->|no| own{Its own, or given to it?}:::ask
  own -->|"yes, but it feeds a line or belongs to a goal"| no
  own -->|yes| yes
  own -->|"no, another engineer's"| no
  own -->|"no, the players'"| made{"Setting on, and part of the works?"}:::ask
  made -->|no| said([Left alone; the answer names it and says to ping it]):::bad
  made -->|yes| some[Takes some and leaves a few there]:::act
  some --> yes
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `may`, `here`, `no` | `job/base_supply_hand.lua` `may_take`, `take_out` | `far-stock/gate`, `far-stock/refused` |
| `asked`, `yes` | `job/base_supply_hand.lua` `may_take`, `take_out` | `far-stock/orders`, `game/take` |
| `kit` | `job/base_supply_hand.lua` `kit` | `far-stock/gate` |
| `own` | `job/base_supply_hand.lua` `owned`, `siblings`, `its_own` | `far-stock/gate`, `far-stock/orders` |
| `made`, `some` | `job/base_supply_hand.lua` `source`; `job/base_supply.lua` `withdraw`, `keep` | `far-stock/coal`, `far-stock/works`, `far-stock/off` |
| `said` | `job/base_supply_hand.lua` `left_alone` | `far-stock/said`, `far-stock/theirs` |

A chest is part of the works when an inserter, a loader or a drill fills it, or an inserter or a loader empties it, a logistic chest that gives (provider, storage, a buffer with no request) like a plain one; a chest that asks for things is never a source (one the engineer built too: only a role or a point of the request gives it), and what robots are already on their way to take stays theirs (`far-stock/chests`). One that something empties keeps half, a stack at least, of what would lie there had no engineer taken any, and all the ammo or fuel an inserter brings from it to a turret or a burner; the engineer's own chests, given ones and goals' keep the same for a machine that uses the item (`base_supply.share`). Nobody is asked about what stays (`far-stock/works`). What comes in after a take counts as what the engineers took coming back (`far-stock/halves`). What they took counts until it comes back, or until the works have used up the rest: a stack or less seen there, looked at once a minute. One thing isn't seen: a chest emptied and filled again between two looks still counts as not refilled, and gives less than it could until it is seen empty or holds more than the last take left.

A planned step may use its own goal's machines; anything else leaves them. What an order had it put into a chest, one item or everything, stays there: its own work never takes it out again (`core/put_away.lua`). What it puts into one by itself (arming, gear and loans given back, a block's round) carries no such mark. At a source of a raw material that is its own, was given to it for good, or is the base's production with the setting on, it fills up while it is there, so it isn't back a minute later, but it leaves half of what lies there (`job/working_stock.lua`, `far-stock/working`). A place it may use only because a player pinged it gives what the request needs and no more (`far-stock/said`, `order/directed`).

Two answers come before the rest. A wreck's chest, which belongs to no force, is taken from when asked or as a planned step. A chest the game lets no automation take from, like a hold loaded for a rocket, is left alone unless somebody asked for that one or it has a place in the engineer's memory.

## The trips

```mermaid
flowchart TD
  collect([Collect: a step of an order]):::start --> own[Goes round its own machines and given chests]:::act
  own --> making{Still being made, and told to wait?}:::ask
  making -->|"yes: comes round again"| own
  making -->|no| errand
  errand([Supply: a trip to the base's production]):::start --> enough{"Enough, no room, ten trips made, or nothing left?"}:::ask
  enough -->|yes| done([Ends, saying what it took, from where, and what changed]):::good
  enough -->|no| walk[Walks to the next place]:::act
  walk --> still{Still wanted when it gets there?}:::ask
  still -->|"no: the ghost is gone, or the plates are for a goal"| done
  still -->|yes| take[Takes what it may]:::act
  take --> enough
  marked([Order supply: a player marked a chest]):::start --> empty[Takes from it what the waiting order lacks]:::act
  empty --> order([The order goes on when that is all]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `collect`, `own` | `job/jobs_own_stock.lua` `start`, `tick`, `collected`; `job/supply.lua` `machines_with` | `game/base`, `game/orders` |
| `making` | `job/jobs_own_stock.lua` `collected`; `job/jobs_machines.lua` `keep_waiting` | `game/base` |
| `errand`, `enough`, `done` | `job/jobs_supply.lua` `start`, `tick`, `supply_done`, `supply_report` | `far-stock/coal`, `far-stock/half-way` |
| `walk`, `take` | `job/jobs_supply.lua` `supply_done`; `job/base_supply.lua` `withdraw` | `far-stock/coal` |
| `still` | `job/jobs_supply.lua` `supply_done` | no case |
| `marked`, `empty`, `order` | `job/jobs_chests.lua` `start`, `tick`, `direct_supply`, `direct_tick` | `planets/supply` |

No case: `still`.

A trip also ends when the walk fails (as failed, if it has taken nothing yet), or when the base is still being looked through after ten seconds. A marked chest can be refused to the player, with the reason (`direct_supply`).

## What a goal or autopilot lacks

The parts of a build are looked for in this order. Each step is one trip; then it decides again. Twice it waits instead of going on: while a running goal is still to make a part this one counts on, and while the base is still being looked through.

```mermaid
flowchart TD
  parts([Parts for a build]):::start --> held{All in the pack?}:::ask
  held -->|yes| ok([Builds]):::good
  held -->|no| chests{"In chests it was given, the mall, storage or its own buildings?"}:::ask
  chests -->|yes| fetch([Fetches them]):::good
  chests -->|no| made{Do the chests it was given hold what they are made of?}:::ask
  made -->|yes| fetch
  made -->|no| base{Does the base's production have them, or what they are made of?}:::ask
  base -->|yes| trip([A supply trip]):::good
  base -->|no| raw{Raw material missing?}:::ask
  raw -->|"yes: collects it from its own drills and furnaces, digs or smelts it"| gather([Gathers it]):::good
  raw -->|"yes, and there is none"| none([Says what is missing; the goal is blocked]):::bad
  raw -->|no| craft([Crafts them]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `parts`, `held`, `ok` | `auto/autopilot_acquire.lua` `get_items` | `far-stock/ingredients` |
| `chests`, `fetch` | `auto/autopilot_acquire.lua` `get_items`; `job/supply.lua` `where` | `far-stock/place`, `far-stock/walks` |
| `made` | `auto/autopilot_acquire.lua` `get_items`; `core/handcraft.lua` `expand` | `far-stock/ingredients`, `far-stock/ore` |
| `base`, `trip` | `auto/autopilot_acquire.lua` `get_items`; `job/supply.lua` `where` | `far-stock/chest`, `far-stock/quality` |
| `raw`, `gather` | `auto/autopilot_acquire.lua` `acquire`, `bootstrap` | `far-stock/trips`, `autopilot/base` |
| `none` | `auto/autopilot_acquire.lua` `acquire` | no case |
| `craft` | `auto/autopilot_acquire.lua` `plan_crafts`, `queue`; `crew/crafts_spoken.lua` `for_builds` | `autopilot/base` |

No case: `none`.

## Which engine answers what

Each question has one function that answers it. New code asks that one.

| Question | Ask |
|---|---|
| Where is this item to be had? | `job/supply.lua` `plan`, `find` |
| Fetch, wait, ask or build drills? | `job/supply.lua` `before_drills` |
| Was it told not to take from this? | `crew/memory.lua` `told_no` |
| Which of these places first? | `knowledge/supply_choice.lua` `pick` |
| May the engineer take from this? | `job/base_supply_hand.lua` `may_take` |
| Put it in the pack | `job/base_supply_hand.lua` `take_out` |
| Why was this left alone? | `job/base_supply_hand.lua` `left_alone` |
| Which chests were given? | `job/supply_given.lua` `list` |
| How much may a chest give and still feed what it feeds? | `job/chest_spare.lua` `counter` |
| Can this be had at all on this planet? | `knowledge/reach.lua` `makeable` |
| What does a craft take, down to its raw materials? | `core/handcraft.lua` `expand` |
| How far away is a source of ore, wood or stone, in effort? | `knowledge/sources.lua` `effort` |
| Who else needs what is in the pack? | `crew/crafts_spoken.lua` `took`, `feeds` |
