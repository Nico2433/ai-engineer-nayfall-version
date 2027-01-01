# Moving: on foot and in vehicles

Every job that walks goes through `approach` in `job/jobs_walking.lua`; the first diagram is what each of them does on the way.

| Starts here | Box |
|---|---|
| tool `walk_to` | `to` |
| kind `walk` | `to` |

## Walking to a place

```mermaid
flowchart TD
  to([Walk to a place]):::start --> safe{Is the place deadly?}:::ask
  safe -->|yes| no([Refused, naming the danger]):::bad
  safe -->|no| near{Close enough?}:::ask
  near -->|yes| there([Arrived]):::good
  near -->|no| robots[Far off with its own robots out: waits for them, 15 s at most]:::act
  robots --> path{Does the game find a path?}:::ask
  path -->|yes| worms[Goes round worms and other forces' turrets it knows of]:::act
  worms --> guns{Does the way still go under another force's turret?}:::ask
  guns -->|yes| fail
  guns -->|no| step[Walks from point to point]:::act
  step --> stuck{No progress for 2 seconds?}:::ask
  stuck -->|no| near
  stuck -->|"yes: a new path, twice"| robots
  stuck -->|"yes, again"| shut{Closed in by buildings?}:::ask
  path -->|"no, for walk_to"| shut
  path -->|"no, for a job: straight at it"| worms
  shut -->|"yes, and it can get out"| dig[Takes one or two of its own down, walks out, puts them back]:::act
  dig --> robots
  shut -->|"no, or with no way out"| named{A named place, with free ground round it left to try?}:::ask
  named -->|yes| beside[Aims at that ground instead]:::act
  beside --> path
  named -->|no| tele{"Teleport when stuck is on, and it isn't walk_to with no path?"}:::ask
  tele -->|yes| jump([Teleported, and the result says so]):::good
  tele -->|no| fail([Fails, saying what is in the way]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `to` | `tool/tools_action.lua` `tools.walk_to`; `job/kind_walk.lua` `kind_walk.start` | `game/walk` |
| `safe`, `no` | `job/jobs_walking.lua` `check_safe`; `knowledge/danger.lua` `assess` | `corpse/walk-hint` |
| `near`, `there` | `job/jobs_walking.lua` `step_walk`, `walk_radius` | `game/walk` |
| `robots` | `job/jobs_walking.lua` `wait_for_robots`, `walk_path` | `game/robots` |
| `path` | `job/jobs_walking.lua` `path_finished` | `game/walk`, `game/nested-walk` |
| `worms` | `knowledge/calm_round.lua` `way_round` | `defense/wormwalk`, `defense/gring` |
| `guns` | `job/jobs_walking.lua` `refuse_guns`; `core/enemies.lua` `gun_over` | `defense/gunloop`, `defense/deadgun` |
| `step`, `stuck` | `job/jobs_walking.lua` `step_walk` | `game/stuck` |
| `shut` | `job/shut_in.lua` `start`; for a pocket over 8 tiles each way, up to 64, `far_look` over `core/walkable.lua` `tiles_run`, a share a tick | `tasks/shut-walls-named`, `tasks/shut-water`, `tasks/shore`, `building/ringplace`, `building/ringghost`, `building/ringwide`, `building/ringothers`, `building/ringopened`, `building/ringcar`, `building/ringbiters`, `building/ringtoowide`, `audit/shut_far`, `audit/shut_huge_wall` |
| `dig` | `job/shut_in.lua` `tick`, `finish` | `tasks/shut-out`, `tasks/shut-whole` |
| `named`, `beside` | `crew/memory.lua` `resolve_place`; `core/where.lua` `beside` | `game/base-shut-walk` |
| `tele`, `jump`, `fail` | `job/jobs_walking.lua` `unstick` | `game/stuck` |

A named place (the base, the start, a remembered place) is where one goes, not a point to stand on: when the way to its middle is refused, up to four spots of free ground round it are tried, one path asked for each (and last of all where it stands, within 32 tiles), and the result says so if it ends far from the point. Coordinates keep their exact meaning. A drive to a named place does the same (`game/base-shut-drive`).

A walk stopped halfway out still puts back what it took down (`tick` in `job/jobs.lua`). Looking round a wide pocket takes a second or less, standing. One that reaches further than 64 tiles from where it stands is not known to be a pocket: the plain words of no way there. With enemies about, no wall or gate of the defence is opened: it waits inside and says so. With enemies roaming within 30 tiles it counts as stuck after half a second, not two. An urgent job doesn't wait for its robots. Clearing, fetching a corpse, driving and evading weigh enemies by their own rules: no way round is looked for, and no turret refuses the walk. The way is looked at again every 24 tiles, and gets four legs round something at most. A place refused for a turret is left out by autopilot while that turret stands. Armor that flies plans over water and cliffs while it has charge.

## Coming to somebody, and following

| Starts here | Box |
|---|---|
| tool `come_to_me` | `ask` |
| tool `follow_me` | `ask` |
| kind `come` | `come` |
| kind `follow` | `follow` |

```mermaid
flowchart TD
  ask([Come to me, or follow me]):::start --> who{Is that player or engineer here?}:::ask
  who -->|no| no([Refused with the reason]):::bad
  who -->|yes| arm{Still arming?}:::ask
  arm -->|yes| wait[Waits for the arming]:::act
  arm -->|no| which{Which one?}:::ask
  wait --> which
  which -->|come| come[Walks to them, again when they move off]:::act
  come -->|beside them| came([Done]):::good
  come -->|dead or offline| gone([Fails, saying so]):::bad
  come -->|on another planet| stand[Waits where it is; says so after 10 s]:::act
  which -->|follow| follow[Stays a few tiles behind them, until something else is asked]:::act
  follow -->|"dead, offline or on another planet"| stand
  follow -->|"they attack a nest or a worm"| help[Stops short of the worms' reach and shoots at what they attack]:::act
  help -->|"their hits are over and nothing reaches the spot behind them"| follow
  stand -->|they are back| which
  stand -->|10 minutes| gone
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `ask` | `tool/tools_action.lua` `tools.come_to_me`, `tools.follow_me` | `roster/follow` |
| `who`, `no` | `job/jobs_policy.lua` `person`, `person_arg` | `roster/follow` |
| `arm`, `wait` | `job/jobs.lua` `start_after` | `tasks/cuts` |
| `which`, `come`, `came` | `job/kind_walk.lua` `kind_come.start`, `kind_come.tick` | `roster/follow` |
| `follow`, `stand`, `gone` | `job/kind_walk.lua` `kind_follow.start`, `kind_follow.tick`, `await`, `loops` | `roster/follow` |
| `help` | `knowledge/struck.lua` `helping`; `job/kind_walk.lua` `held_back`; `crew/shot.lua` `kept` | `defense/helping`, `defense/helpedge`, `defense/helphurt` |

A newer order to come, follow or clear takes the place of the one that waits for the arming; the arming goes on (`tasks/follow-along`). Two engineers never follow each other, in a ring of any length: refused at the start, or ended when it comes to be.

What it shoots and when it gets away while it helps: [how it helps who it follows](../decisions.md#combat).

## Vehicles

| Starts here | Box |
|---|---|
| tool `drive` | `ask` |
| kind `drive` | `which` |
| kind `ride` | `board` |

```mermaid
flowchart TD
  ask([Drive, or send a vehicle]):::start --> out{Only get out?}:::ask
  out -->|yes| left([It gets out]):::good
  out -->|no| danger{Is the place deadly?}:::ask
  danger -->|yes| no([Refused with the reason]):::bad
  danger -->|no| which{Is there a free vehicle that fits?}:::ask
  which -->|no| no
  which -->|yes| remote{Can it be sent empty, by the map's remote?}:::ask
  remote -->|yes| send[It goes alone; the way ahead is looked at again and again]:::act
  remote -->|"no, or it was asked to ride"| fuel{Fuel in it, carried, or to be had?}:::ask
  fuel -->|no| no
  fuel -->|yes| fetch[Fetches fuel and ammo from where it may take them]:::act
  fetch --> board[Walks over, gets in, loads it]:::act
  board --> drive[Drives along a path as wide as the vehicle; stuck, it backs up and asks again]:::act
  send --> end1{How does it end?}:::ask
  drive --> end1
  end1 -->|there| done([Arrived; it gets out unless told to stay in]):::good
  end1 -->|"no path, stuck, no fuel, danger or somebody got in"| fail([It stops where it is and says why]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `ask`, `out`, `left` | `tool/tools_combat.lua` `tools.drive`, `drive`; `combat/vehicle.lua` `leave_now` | `defense/car`, `memory/drive` |
| `danger` | `combat/vehicle.lua` `refuse_danger` | `defense/basedrive` |
| `which`, `no` | `combat/vehicle.lua` `which`, `meant`; `crew/vehicle_route.lua` `taken` | `defense/c79-drive` |
| `remote`, `send` | `combat/vehicle.lua` `by_remote`; `combat/vehicle_remote.lua` `refusal`, `start`, `tick` | `defense/remote`, `memory/drive` |
| `fuel`, `fetch` | `combat/vehicle.lua` `wanted`, `carried_fuel` | `memory/drive-fuel` |
| `board` | `combat/vehicle.lua` `put_in`; `crew/vehicle_route.lua` `seat` | `defense/car`, `defense/c79-ride` |
| `drive` | `crew/vehicle_route.lua` `follow`, `steer`, `drive_path` | `defense/car`, `defense/passable`, `defense/basedrive` |
| `end1`, `done`, `fail` | `combat/vehicle.lua` `leave`; `combat/vehicle_remote.lua` `release` | `defense/car`, `defense/remote`, `defense/c79-drive` |

`ride` is the same drive as one step of arming: to far chests and out again (`ride_vehicle` in `combat/vehicle.lua`). A vehicle more than 20 tiles off is first called over by remote; one that can't be called is left out. Several spidertrons at once go by remote, each to a spot of its own, and the job says which arrived (`start_group`, `tick_group` in `combat/vehicle_remote.lua`; suite `spider-group`).
