# Goals: from asked to measured

A goal is a plan kept in its engineer's ledger (`knowledge/goals_ledger.lua`) that is worked on between jobs. This page is the plain one: machines in a column beside a chest. What farms, outposts, lines and the others do instead is in [goal kinds](goal-kinds.md), and a block on a bus in [bus block](bus-block.md).

| Starts here | Box |
|---|---|
| tool `goal` | `tool` |
| goal `plain` | `keep` |

## Asked for

```mermaid
flowchart TD
  tool(["The goal tool: add an item, at a rate"]):::start --> known{Is there such an item?}:::ask
  known -->|no| refuse([Refused, with names that look like it]):::bad
  known -->|yes| bus{Can it go on a bus?}:::ask
  bus -->|yes| hung([A goal with a bus block]):::good
  bus -->|no| same{Is there a goal for it here already?}:::ask
  same -->|"yes: at this rate, or one not yet giving its own"| that([That goal answers, at its own rate; a paused one goes on]):::good
  same -->|no| resolve[Resolves recipes and machines down to what the base supplies, with research and parts]:::act
  resolve --> plants[Wild plants won't last: a farm goal goes first]:::act
  plants --> special{Only a farm, a recycler or a plain smelting line gives it?}:::ask
  special -->|yes| kind([A goal of that kind]):::good
  special -->|no| stop{Does something stop it?}:::ask
  stop -->|"no fuel, no source, an import, a space trip"| blocked([Kept as blocked, with every reason]):::bad
  stop -->|no| keep([Active: tasks for research, power, supply, building and measuring]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `tool`, `known`, `refuse` | `tool/tools_goal.lua` `tools.goal`, `site_arg` | `game/planner`, `goals/circuits` |
| `bus`, `hung` | `production/block_goal.lua` `try` | `block-bus` |
| `same`, `that` | `production/goals_create.lua` `add`, `standing`, `stands`; `production/goals_lifecycle.lua` `asked_again` | `planet-goals/blocked-dedupe`, `goals/pause` |
| `resolve` | `production/goals_graph.lua` `resolve`, `supplied_here`; `production/goals_capabilities.lua` `cell_kit` | `game/planner`, `goals/parts` |
| `plants` | `production/goals_create.lua` `wild_short`; `production/goals_farms.lua` `ensure_farm` | `planets/farm-supply` |
| `special`, `kind` | `production/goals_create.lua` `add`; `production/goals_farms.lua` `farm_plan`; `knowledge/reach_salvage.lua` `recycle_for`; `production/lines.lua` `plan` | `lines/goal`, `planets/sorting-cell`, `planets/planting` |
| `stop`, `blocked` | `production/goals_create.lua` `add`; `production/goals_measure.lua` `blocked` | `imports/blocked`, `game/planner` |
| `keep` | `production/goals_capabilities.lua` `tasks_for` | `goals/circuits` |

A player's goal is planned in the call. Autopilot's own, and a blocked goal planned again, spread the same planning over many ticks (`planned` and `plan_step` in `production/goals_planning.lua`; `goals-rates/plans-over-ticks`). A blocked goal asked for again goes on with what stands of it; with nothing standing it is let go and planned anew (`stands`, `go_on`).

## Worked on

One pass of `decide`, each time autopilot reaches the goals (with autopilot on or off for a player's, see [autopilot](autopilot.md)).

```mermaid
flowchart TD
  turn([It is the goals' turn]):::start --> first["In order: the player's, then autopilot's; of each, those that feed others first"]:::act
  first --> look[Reads each task's state from the world]:::act
  look --> power{Electric machines and no power?}:::ask
  power -->|yes| steam[A steam plant comes first]:::act
  power -->|no| tech{Research missing?}:::ask
  tech -->|yes| lab[Research, in the base's labs or its own]:::act
  tech -->|no| built{Does everything stand?}:::ask
  built -->|no| site{Is there a place for it?}:::ask
  site -->|"looking: a bit each tick"| wait([Says what it waits for; the next goal gets its turn]):::good
  site -->|none| blocked([Blocked: no room]):::bad
  site -->|yes| parts[Gets the parts, then places them]:::act
  built -->|yes| stray[Takes what doesn't belong out of its chests]:::act
  stray --> feed{Is a machine short of inputs or fuel?}:::ask
  feed -->|yes| carry[Carries them over by hand]:::act
  feed -->|no| wait
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `turn`, `first` | `auto/autopilot_decide.lua` `goal_work`; `production/goals_lifecycle.lua` `runnable` | `ids/ledgers`, `lines/keep-busy` |
| `look` | `production/goals_measure.lua` `evaluate` | `g1/build`, `audit/done_pace` |
| `power`, `steam` | `production/cells_upkeep.lua` `decide_goal`; `auto/autopilot_steam.lua` `steam` | `goals/built` |
| `tech`, `lab` | `production/cells_labs.lua` `research` | `base-labs/goal` |
| `built`, `site`, `blocked` | `production/cells_build.lua` `build`; `production/cells_search.lua` `find_column` | `goals/site`, `audit/half` |
| `parts` | `production/cells_build.lua` `build`, `move_site`; `auto/autopilot_place.lua` `stage` | `goals/built`, `audit/moved` |
| `stray` | `production/cells_upkeep.lua` `stray_takes`, `off_lane` | `planet-goals/lignumis-line`, `audit/pack_lanes` |
| `feed`, `carry` | `production/cells_feed.lua` `feed` | `goals/military`, `goals/stone` |
| `wait` | `production/goals_lifecycle.lua` `note_waiting` | `audit/long_wait` |

When there is no room for all the machines it looks again for fewer, and the goal says it was made smaller (`shrink_column`). A blocked goal whose column stood gets its lost parts back all the same (`hurt`; `audit/lost_parts`). What an inserter passes on from the machine beside it is left to the inserter. What a machine with no such inserter has made is carried to the one that is short, a batch at least and no more than it holds (`audit/spare_maker`); not in the mall. Where parts and inputs come from is on the [supply page](supply.md).

## Measured, blocked, and tried again

```mermaid
flowchart TD
  stands([Every machine stands]):::start --> rate{80% of the rate over five game minutes?}:::ask
  rate -->|"not yet: it keeps feeding"| rate
  rate -->|yes| done([Complete: the AI is told the measured rate; it stays fed]):::good
  done -->|"a part is missing"| fill[It is put back, unless a player took it]:::act
  fill --> done
  fail([Something stops it]):::start --> code{What?}:::ask
  code -->|its jobs failed three times| later[Taken up after 5 minutes, three times]:::act
  code -->|"parts, power, or another force's turret"| there[Taken up once that is had, or gone]:::act
  code -->|"fuel, a source, an import, a nest"| again[Looked at every 5 minutes and after research changes; planned anew once it can be]:::act
  code -->|no room| room[Looked for again after a change there, less often each time]:::act
  code -->|"only a space trip, or a part that never stays"| owner([Waits for the owner to resume it]):::bad
  later --> stands
  there --> stands
  again --> stands
  room --> stands
  waits([Active, waiting ten minutes for what nothing here gives]):::start --> fail
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `stands`, `rate` | `production/goals_measure.lua` `evaluate`, `sample`, `measured` | `goals/circuits`, `g1/verify` |
| `done` | `production/goals_measure.lua` `finish`, `news` | `goals/circuits`, `goals/pause` |
| `fill` | `production/cells_upkeep.lua` `decide_goal`; `knowledge/parts.lua` `lost`, `taken` | `audit/part_died`, `audit/part_taken`, `parts-column` |
| `fail`, `code` | `production/goals_lifecycle.lua` `block`; `auto/autopilot.lua` `finished` | `goals/stop`, `imports/blocked` |
| `later` | `production/goals_lifecycle.lua` `revive` | `planets/busy-machines` |
| `there` | `production/goals_lifecycle.lua` `take_again`, `can_have` | `defense/gungoal` |
| `room` | `production/goals_lifecycle.lua` `site_due`, `ground_stamp` | `audit/site_wakes` |
| `again` | `production/goals_lifecycle.lua` `replan_tick`, `replannable`, `replan`, `research_changed` | `audit/replan`, `imports/again`, `audit/nest_back` |
| `owner` | `tool/tools_goal.lua` `tools.goal`; `production/goals_lifecycle.lua` `resume_blocked`, `take_up`; `production/cells_upkeep.lua` `resume_conflict` | `audit/churn`, `audit/conflict_resume` |
| `waits` | `production/goals_lifecycle.lua` `note_waiting` | `audit/long_wait` |

Machines that need longer for four crafts are measured that long. The goals behind it start sooner: after one good minute, or after ten slow ones, and then it says once what is short (`audit/goal_slow`). A lost part is put back at once, and every ten minutes everything is looked over. Resuming a blocked goal looks at it now; `stop` pauses it, so that it doesn't go on by itself.

Pausing, blocking and cancelling also end the job the engineer is at for that goal, wherever it waits (`end_work`; `goals/stop`). What was built stays. Autopilot never adds an item again whose goal the owner cancelled.
