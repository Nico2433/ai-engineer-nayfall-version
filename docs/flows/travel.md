# Travel: rockets, ships and landing

| Starts here | Box |
|---|---|
| kind `travel` | `store` |
| tool `travel` | `order` |

## Up to a ship

```mermaid
flowchart TD
  order([Travel to a planet or a ship]):::start --> can{"May it go: place unlocked, not there already, its ship known and able to get there?"}:::ask
  can -->|no| no([Refused with what is missing]):::bad
  can -->|yes| above{Is the ship above this planet?}:::ask
  above -->|"no, and not told to fly it"| no
  above -->|"no, and told to fly it"| room{"Room in chests for its pack?"}:::ask
  above -->|yes| rocket{"A rocket ready, and room in chests for its pack?"}:::ask
  room -->|no| no
  rocket -->|no| no
  room -->|yes| recall[Gives the ship a stop here, and waits]:::act
  rocket -->|yes| store[Empties its pack into chests; keeps armor and guns]:::act
  recall --> store
  store -->|"the chests fill up"| gone
  store --> ready{Rocket ready, ship still there, robots back?}:::ask
  ready -->|no| gone([Ends and says which; for robots it waits]):::bad
  ready -->|yes| up[Rides the rocket into the ship's hub]:::act
  up --> hub([Aboard, in the hub]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `order`, `can`, `room`, `rocket`, `no` | `job/kind_travel.lua` `plan_pack`; `crew/ship.lua` `find`, `remembered`, `stuck`, `silo` | `travel`, `travel-flight` |
| `above`, `recall` | `crew/ship.lua` `where`, `send` | `travel-flight` |
| `store` | `job/kind_travel.lua` `drop_off`, `empty_pack`; `crew/left_pack.lua` `add` | `travel` |
| `ready`, `gone` | `crew/ship.lua` `silo`; `job/jobs_walking.lua` `wait_for_robots` | no case |
| `up`, `hub` | `crew/ship.lua` `update` | `travel` |

No case: `ready`, `gone`.

A ship is only flown when the player asks, and only the one named as the engineer's. The stop it adds is taken off again; the rest of the schedule stays as it was.

## Down to a planet

```mermaid
flowchart TD
  hub([Aboard, with a planet to go to]):::start --> there{Is the ship over that planet?}:::ask
  there -->|no| fly["Waits in the hub; sends the ship if told to fly it"]:::act
  fly --> there
  there -->|yes| danger{Is the landing place dangerous?}:::ask
  danger -->|"deadly, or risky and not forced"| no([Stays aboard and says why]):::bad
  danger -->|no| clear{"A free hatch, and nobody standing there?"}:::ask
  clear -->|"no, for too long"| no
  clear -->|not yet| wait[Waits]:::act
  wait --> there
  clear -->|yes| pod[Comes down in a pod: to a landing pad, else the starting area]:::act
  pod --> aside[Steps aside for the next one]:::act
  aside --> done([Says where it is, and where its pack lies]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `hub`, `there`, `fly` | `crew/ship.lua` `update`, `send` | `travel-flight` |
| `danger`, `no` | `knowledge/danger.lua` `assess` | `travel` |
| `clear`, `wait` | `crew/ship.lua` `landing_blocked`, `leave_hub` | `travel`, `travel-flight` |
| `pod`, `aside`, `done` | `crew/ship.lua` `leave_hub`, `switch_surface`; `crew/left_pack.lua` `where` | `travel` |

Its home, plans and memory of a planet stay with that planet and are there again when it comes back (`crew/by_planet.lua`). Its goals there wait.

## When it ends badly, and a mod's one-way rocket

```mermaid
flowchart TD
  trip([On a trip]):::start --> what{What happens?}:::ask
  what -->|it dies| died(["The added stop goes; it comes back on the planet it died on, or, aboard, on the one the ship is above"]):::bad
  what -->|the ship is destroyed with it aboard| lost([Everything it wore is lost; it comes back where it left]):::bad
  what -->|it is told to stop| stop([The added stop goes; it stays aboard until told where to go]):::good
  ride([A mod's rocket, with no ship needed]):::start --> free{"A ready rocket, empty or named by the player, one left for each player still here, and a safe landing?"}:::ask
  free -->|no| ask(["Refused with the reason: which to take, or to be told to go anyway"]):::bad
  free -->|yes| pack[Leaves in chests what wouldn't fit in the hold]:::act
  pack --> fly[Rides it]:::act
  fly --> land([Stands on the other planet with its pack]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `trip`, `what`, `died` | `crew/ship.lua` `died`, `release`; `crew/engineer_body.lua` `respawn` | `travel-flight` |
| `lost` | `crew/ship.lua` `lost` | `travel` |
| `stop` | `crew/ship.lua` `sweep`, `traveling`, `restore` | `travel-flight` |
| `ride`, `free`, `ask` | `job/travel_ride.lua` `pick`, `start` | `travel/lignumis` |
| `pack`, `fly`, `land` | `job/travel_ride.lua` `overflow`, `sweep`, `landing` | `travel/lignumis` |
