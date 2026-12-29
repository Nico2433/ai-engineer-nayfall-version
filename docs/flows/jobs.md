# Jobs, what cuts them, and the queue

An engineer is at one job at a time (`rec.job`). What waits hangs from it: `aside` (set aside, goes on after; `aside_upkeep` under the reload of a turret), `then_job` (goes on once this one is done), `held_order` (an order held while its machines are refuelled) and `starter` (an order waiting for its drills). `core/job_chain.lua` walks them all. Who ordered it is read once, when the order is given, and kept on the outermost job (`asker`; with `starter` for an order that waits for drills): its ticks run as that person, whoever speaks meanwhile (`core/access.lua` `asker`, `as`). A queued task keeps its own.

| Starts here | Box |
|---|---|
| tool `stop` | `stop` |
| tool `queue` | `add` |

## One job, from start to end

```mermaid
flowchart TD
  ask([An order, autopilot, a goal or a bus block wants a job]):::start --> can{"Can its kind start? (start)"}:::ask
  can -->|no| no([Refused with the reason; the old job goes on]):::bad
  can -->|yes| arm{"Arming, and the new job is come, follow or clear?"}:::ask
  arm -->|yes| behind[It waits behind the arming]:::act
  arm -->|no| old[The old job ends with all that hung from it; a queued task goes back to the front]:::act
  old --> tick["Runs a little every tick (tick)"]:::act
  behind --> tick
  tick --> end1{How did it end?}:::ask
  end1 -->|it needs drills first| starter[The order waits for its drills]:::act
  starter -->|they stand| ask
  end1 -->|done or failed| whose{Whose job was it?}:::ask
  whose -->|"autopilot's or a goal's"| auto([Counted: three failures skip or block; the AI isn't woken]):::good
  whose -->|"a bus block's"| block([The block reads how it ended]):::good
  whose -->|"a defense job or a corpse trip"| own([Its owner module says what is worth saying; what waited goes on]):::good
  whose -->|"a queued task's"| task([The task is done or failed]):::good
  whose -->|an order| event([The AI gets job_done or job_failed]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `ask`, `can` | `job/jobs.lua` `start` | `game/started`, `tasks/direct-starts` |
| `no` | `core/util.lua` `fail`; `net/bridge.lua` `handle` | `tasks/failure-reason` |
| `arm`, `behind` | `job/jobs.lua` `start_after`; `combat/clear_job.lua` `tool` | `tasks/chain`, `tasks/cuts` |
| `old` | `job/jobs.lua` `end_all`, `asked`; `job/tasks.lua` `put_back` | `tasks/interrupted-waits`, `tasks/chain` |
| `tick` | `job/jobs.lua` `tick` | `game/walk` |
| `end1`, `whose` | `job/jobs.lua` `finish` | `tasks/no-job-done` |
| `starter` | `job/jobs_making.lua` `wait_for_drills`; `auto/autopilot.lua` `start_order` | `order/waits-for-drills`, `order/long-order` |
| `auto` | `auto/autopilot.lua` `finished` | `goals/stop`, `autopilot/steps` |
| `block` | `production/block_parts.lua` `start_job` | `block-bus` |
| `own` | `combat/defense_fortify.lua` `on_defense_finished`; `crew/corpse.lua` `on_quiet_finished` | `defense/fortify`, `corpse/safe` |
| `task` | `job/tasks.lua` `on_task_finished` | `tasks/done` |
| `event` | `core/event_queue.lua` `emit` | `game-agent/wake` |

An error nobody expected ends the job as failed with its text, and the game's log keeps the trace. A job also fails when the engineer is no longer on the planet it began on, except a trip, fetching the corpse and vehicles sent by remote; following and coming wait instead (`left_behind`). A build of its own that put the same part down five times in ten minutes fails too (`knowledge/churn.lua`, `audit/churn`). An order that needs drills ends a follow, which would never end by itself (`tasks/drills-say-follow-ends`). After a change of mods, a job about something that is gone ends with that reason (`forget_missing`, `migration/gone`).

## Setting a job aside

A player's order never asks: it replaces the job, as above. Everything else asks `may_break`, and so does whatever wants a free engineer: by its own name, in [one order](../decisions.md#combat) whichever clock looks first.

```mermaid
flowchart TD
  want([Something wants the engineer now]):::start --> next{Is it only the next queued task or a bus block?}:::ask
  next -->|yes| give{"Is the job autopilot's or a goal's? (or a block's, for a task)"}:::ask
  give -->|"no, or an order waits for drills or fuel"| not([Not now]):::bad
  give -->|"yes, or it is at nothing"| drop([It starts; a job it took the place of is decided again later]):::good
  next -->|no| seat{"In a vehicle's seat, and it isn't the vehicle that was hit?"}:::ask
  seat -->|yes| not
  seat -->|no| spared{"Does this job let that cut it? (table below)"}:::ask
  spared -->|no| not
  spared -->|yes| over[The job is set aside, its vehicle stopped, its clocks held]:::act
  over --> errand[The errand runs]:::act
  errand -->|over| on([The job goes on, walking again from where it stands now]):::good
  errand -->|"the engineer dies"| lost([All of it is lost; a queued task waits in front, paused]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `want`, `seat`, `next`, `give`, `spared`, `not` | `job/jobs_break.lua` `may_break` | `tasks/cuts` |
| `drop` | `job/jobs.lua` `start`; `job/tasks.lua` `tick` | `tasks/cuts` |
| `over` | `job/jobs.lua` `over`, `stop_moving` | `tasks/cuts`, `defense/attacked` |
| `errand` | `combat/defense_reaction.lua` `engineer_hit`, `ride_hit`; `combat/sally.lua` `go`; `combat/storm.lua` `shelter`; `combat/defense_upkeep.lua` `upkeep` | `defense/attacked`, `defense/sally`, `defense/storm`, `defense/upkeep` |
| `on` | `job/jobs.lua` `go_on`, `resume` | `defense/attacked` |
| `lost` | `job/jobs.lua` `lost` | `tasks/chain` |

What doesn't cut what (`SPARED` in `job/jobs_break.lua`); everything not listed may:

| The job is | Not cut by |
|---|---|
| a fight (clearing, evading, a sally) | a hit, an enemy near, a hit on the vehicle, a storm, a dry turret, bites on the base |
| sheltering from a storm | a storm, a dry turret, bites on the base |
| driving | a hit on the vehicle, bites on the base |
| a trip to another planet | bites on the base |
| a gun or turrets going up, a volley | bites on the base |
| arming | a dry turret, bites on the base |
| reloading a turret | a dry turret |

Spidertrons sent to fight aren't the engineer's own fight: hit where it stayed, it gets away and the clear goes on after.

An order held for refuelling goes another way: `hold_order` puts it aside, the trip runs as autopilot's own job, and `take_back` returns it (`order/refuels`). Refuelling itself is on the [upkeep page](upkeep.md).

## Stop

```mermaid
flowchart TD
  stop([The stop tool, the word or the button]):::start --> all[The job and everything that hangs from it ends; what it left on the world goes back]:::act
  all --> st{An order waiting for its drills?}:::ask
  st -->|yes| drop[It is dropped too]:::act
  st -->|no| task{A queued task running or waiting?}:::ask
  drop --> task
  task -->|yes| pause[The running one goes back to the front, and the queue pauses]:::act
  task -->|no| how{Who said it?}:::ask
  pause --> how
  how -->|the AI's tool| told([The AI is told what stopped; crafts too, if it asked for that]):::good
  how -->|"a player's word or button"| more([Goals, crafts, autopilot and the trip to its corpse stop as well; the running turn ends]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `stop`, `told` | `tool/tools_action.lua` `tools.stop` | `game/stop` |
| `all` | `job/jobs.lua` `stop`, `cancel`, `end_all`, `release` | `game/stop`, `tasks/chain` |
| `st`, `drop` | `job/jobs.lua` `drop_starter` | `game/stop-dead` |
| `task`, `pause` | `job/tasks.lua` `on_task_interrupted`, `stopped_while_dead` | `tasks/stop-pauses`, `game/stop-dead` |
| `how`, `more` | `net/bridge_chat.lua` `stop_all`; `production/goals_lifecycle.lua` `pause_all`; `crew/crafts.lua` `stop` | `game/stop-said`, `roster/guest`, `corpse/stopped` |

The AI's `stop` with autopilot off counts as the player's word for the body too: the engineer goes back for no corpse by itself until a message, autopilot or `recover_corpse`. If it dies while stopped, the AI and the owner are told that ([death](death.md)).

## The queue

```mermaid
flowchart TD
  add([A job tool is queued by the AI]):::start --> ok{"A tool that ends, and room? (30 tasks)"}:::ask
  ok -->|no| no([Refused with the reason]):::bad
  ok -->|yes| list[It joins the list, with its planet and who asked]:::act
  list --> turn{"Every half second: a task for that planet, and may_break says yes? (not paused, not aboard, no corpse due)"}:::ask
  turn -->|no| turn
  turn -->|yes| run[The tool runs as it was queued, with the rights of who asked]:::act
  run --> got{What came of it?}:::ask
  got -->|a job, or drills first| running[The task runs with that job]:::act
  got -->|an answer without a job| done
  got -->|refused| failed([The task failed, the queue pauses, the AI is told]):::bad
  running -->|done| done([The task is done; after the last one the AI is told the queue is done]):::good
  running -->|failed| failed
  running -->|"cut by a new order"| list
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `add`, `ok`, `no`, `list` | `tool/tools_action.lua` `tools.queue`; `job/tasks.lua` `add` | `tasks/queue`, `game/args` |
| `turn`, `run`, `got` | `job/tasks.lua` `tick` | `tasks/order`, `tasks/cuts` |
| `running` | `job/jobs.lua` `give_task`, `carries` | `tasks/chain`, `tasks/ids-grow` |
| `done` | `job/tasks.lua` `on_task_finished` | `tasks/done`, `ids/ledgers` |
| `failed` | `job/tasks.lua` `on_task_finished`, `tick` | `tasks/failure-pauses` |

Moving, cancelling and clearing tasks is `act` in `job/tasks.lua` (`tasks/order-before-moving`, `tasks/cancelled`, `tasks/clear-cancels`). Cancelling the running task ends its job and nothing else; an evasion over it goes on. A task whose planet is deleted fails with that reason (`forget_surface`). When all that is left was asked for on another planet, the AI is told once that it waits.
