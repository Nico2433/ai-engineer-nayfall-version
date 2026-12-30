# Arming: guns, armor, turrets, artillery, repairs

| Starts here | Box |
|---|---|
| tool `defense` | `arm`, `gun` |
| tool `fortify` | `fortify` |
| kind `door` | `looks`, `waits` |
| kind `arm` | `arm` |
| kind `equip` | `equip` |
| kind `kit` | `refill` |
| kind `made` | `make` |
| kind `volley` | `volley` |
| kind `arty` | `load`, `bring` |
| kind `fortify_fire` | `ring` |
| kind `repair` | `mend` |

`defense` with `status` only reads; with `stow` it puts its spare gear in the kit chest.

## Arm: gear from the chests

```mermaid
flowchart TD
  arm([Told to arm itself, or a fight needs it]):::start --> near{Enemies near?}:::ask
  near -->|yes| wear[Puts on the best of its pack at once; no trip]:::act
  near -->|no| seen{Is the base looked through?}:::ask
  seen -->|no| waits[Waits for the look, ten seconds at most]:::act
  waits --> wants
  seen -->|yes, or a clear asks| wants{"Something better in its chests, a vehicle to fit, or spare ammo to put back? (None of it while an order waits for its drills.)"}:::ask
  wants -->|no| wear
  wants -->|yes| far{Chests far off, and a vehicle at hand?}:::ask
  far -->|yes| ride[Rides there]:::act
  far -->|no| walk[Walks there]:::act
  ride --> take[Takes the gear]:::act
  walk --> take
  take --> making{Its own machine is making something it wants?}:::ask
  making -->|no| equip
  making -->|yes| dress[Puts on what it has]:::act
  dress --> stand["Waits there, 60 s at most (less with something behind it, enemies near or a turret in need; a clear doesn't)"]:::act
  stand --> equip["Beside the vehicle, if there is one: puts on armor and guns, fits and loads both"]:::act
  equip --> more{"Told to arm and lacking what it can fetch parts for and make, or the gun that hits what is next to it has no rounds?"}:::ask
  more -->|yes| make[Fetches the parts, makes it and waits; enemies near end this]:::act
  make --> equip
  more -->|no| back[Puts back what it doesn't use]:::act
  wear --> done([Says what it wears and what is missing]):::good
  back --> done
  done --> goes([What waited for this goes on: a clear, a walk, a follow]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `arm`, `near` | `combat/defense_status.lua` `run`, `arm_up`; `combat/kit_stock.lua` `chased` | `defense/arm`, `defense/chased` |
| `wear` | `combat/defense_status.lua` `equip_all`; `combat/defense_arm.lua` `arm`, `wear_best`; `combat/wear.lua` `first`, `others`; `crew/worn.lua` `load` | `defense/arm`, `defense/kit` |
| `seen`, `waits` | `job/look.lua` `wait`; a clear waits there before it takes its loadout (`tool/tools_combat.lua` `clear`) | `far-stock/look`, `far-stock/unread` |
| `wants` | `combat/kit_fetch.lua` `fetch_plan` | `defense/armchests`, `defense/kitchests` |
| `far`, `ride` | `combat/defense_status.lua` `arm_up` | `defense/c79-ride` |
| `walk`, `take` | `combat/defense_status.lua` `arm_up` | `defense/armchests` |
| `making`, `dress`, `stand` | `combat/kit_fetch.lua` `at_hand`, `fetch_plan`; `combat/defense_status.lua` `arm_up`; `job/jobs_own_stock.lua` `collected` | `defense/armstand`, `defense/armwaiting` |
| `equip` | `combat/defense_status.lua` `beside_vehicle`, `equip_all`; `combat/defense_equipment.lua` `layout`, `pack` | `defense/c79-ride`, `defense/grid` |
| `more`, `make` | `combat/arm.lua` `more`, `unfed`, the job kind made | `defense/armmade`, `defense/armparts`, `defense/armfed` |
| `back` | `combat/kit_fetch.lua` `surplus`; `combat/kit_stock.lua` `give_back` | `defense/c79-grid` |
| `done`, `goes` | `combat/arm.lua` `finished` | `tasks/chain` |

Gun and ammo are chosen by what they do to the enemies near, read from the game's own numbers, so a mod's weapons count too (`knowledge/threat.lua`, `knowledge/arms.lua`).
Which guns it carries, in which role and with how many rounds is `combat/gear.lua`'s to say, worked out in `combat/gear_decide.lua` (`gear/rows`). A status names each gun's role as it was last armed; one put in since reads "not weighed yet" (`defense/armrole`). Ordered to arm, it makes a lacking gun even out of what a goal saves; by itself only from spare materials (`defense/armpays`).

## The kit, by itself

```mermaid
flowchart TD
  idle([Nothing to do, and turrets can be had]):::start --> over{"The fighting long over, and gear to spare?"}:::ask
  over -->|yes| chest([Takes it to the kit chest]):::good
  over -->|no| left{Its pack left here before a trip?}:::ask
  left -->|yes| fetch([Fetches what it needs of it]):::good
  left -->|no| gear{"Nothing near, and do the gear chests or the base hold what arming would take?"}:::ask
  gear -->|yes| refill([Goes for it, puts it on, puts back what it doesn't use]):::good
  gear -->|no| wear[Puts on the best it holds]:::act
  wear --> raw{"Do its own chests, given ones or the base, near, hold materials the kit lacks?"}:::ask
  raw -->|yes| restock([Fetches them]):::good
  raw -->|no| make{Can it craft a missing piece from what is spare?}:::ask
  make -->|yes| craft([Crafts a few]):::good
  make -->|no| rest([Looks again when something changes]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `idle` | `combat/kit_stock.lua` `tick`, `step_all` | `defense/kit-idle` |
| `over`, `chest` | `combat/kit_stock.lua` `give_back_idle`, `stow`; `combat/kit_fetch.lua` `hoard` | `defense/c79-hoard` |
| `left`, `fetch` | `combat/kit_stock.lua` `fetch_left`; `crew/left_pack.lua` `here` | `travel-flight` |
| `gear`, `refill` | `combat/own_trips.lua` `refill`; `combat/kit_fetch.lua` `fetch_plan`; the job kind kit | `defense/armalone` |
| `wear` | `combat/defense_arm.lua` `arm`; `combat/wear.lua` `others`, `fill_ammo` | `defense/kit` |
| `raw`, `restock` | `combat/kit_stock.lua` `restock`; `job/supply.lua` `take_steps` | `audit/kit_restock`, `far-stock/look` |
| `make`, `craft` | `combat/kit_stock.lua` `deficits` | `defense/crafted`, `defense/kit-surplus` |
| `rest` | `combat/kit_stock.lua` `signature`, `in_own_chests` | `defense/kit-idle` |

One part of one engineer's kit is looked at each tick. Any job stops it.

Stopped by its owner it goes to no chest, but for one trip: bitten and out of rounds, once for rounds (`combat/own_trips.lua` `go`, `defense/stoprounds`).

## Fortify

```mermaid
flowchart TD
  fortify([Fortify a place]):::start --> gun{With artillery in the middle?}:::ask
  gun -->|yes| place1[Puts the artillery up first]:::act
  gun -->|no| look{"Is the base looked through, or is it urgent with a turret in the pack?"}:::ask
  look -->|no| looks[Waits for the look, ten seconds at most]:::act
  look -->|yes| size
  looks --> size
  place1 --> size["Counts the enemies to expect; picks turrets, ammo and a ring, a square or a line"]:::act
  size --> turret{Any turret it can have?}:::ask
  turret -->|no| no([Refused: what to research or bring]):::bad
  turret -->|yes| spot{A free spot for each?}:::ask
  spot -->|"for under half, off planned ground"| planned[Uses planned ground too, and says so]:::act
  spot -->|yes, or most| build
  planned --> build[Takes what it lacks from the chests, places, loads, walls it in]:::act
  build --> done([Says what stands, what was skipped and why]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `fortify` | `combat/defense_status.lua` `fortify_tool`; `combat/defense_fortify.lua` `fortify` | `defense/fortify`, `defense/ring` |
| `gun`, `place1` | `combat/defense_artillery.lua` `fortified_gun` | `defense/guns` |
| `look`, `looks` | `combat/defense_status.lua` `fortify_tool`; `job/look.lua` `wait` | `far-stock/look` |
| `size` | `combat/defense_expect.lua` `wave`; `combat/defense_layout.lua` `choose`; `combat/defense_fortify.lua` `size_shape` | `defense/c79-layout`, `defense/choice`, `defense/layers` |
| `turret`, `no` | `combat/defense_fortify.lua` `fortify` | `audit/fortify_bare` |
| `spot`, `planned` | `combat/defense_fortify.lua` `find_spot`; `production/claims.lua` `claimed_in`, `say_taken` | `defense/ground` |
| `build` | `combat/defense_fortify.lua` `wall_steps`; `combat/defense_walls.lua` `plan` | `defense/fortify`, `defense/c79-wall` |
| `done` | `combat/defense_result.lua` `defense_result` | `defense/fortify` |

With `urgent` it arms first and keeps the ring small, without walls. Turrets whose ammo can only be made later go up empty, and the answer says so. The steps run as any [list of steps](building.md).

## Artillery

```mermaid
flowchart TD
  gun([Fire at a place]):::start --> safe{"Is the blast clear of its own things, and is there an enemy to hit?"}:::ask
  safe -->|no| no([Not fired, with the reason]):::bad
  safe -->|yes| reach{Does one of its side's guns reach it?}:::ask
  reach -->|no| bring[Brings a turret and shells, and puts it up in reach]:::act
  reach -->|yes| shells{Enough shells in it?}:::ask
  shells -->|no| load[Loads it]:::act
  shells -->|yes| hold
  bring --> hold{Must the gun be held?}:::ask
  load --> hold
  hold -->|yes| ring[Turrets and walls round it]:::act
  hold -->|no| volley[Marks each target and fires all the guns that reach]:::act
  ring --> volley
  volley -->|the gun is held| wait[Stays until the counterattack is over]:::act
  volley -->|it is not| done
  wait --> done([Says what fell and what still stands]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `gun` | `combat/defense_artillery.lua` `artillery` | `defense/artillery` |
| `safe`, `no` | `combat/defense_artillery.lua` `artillery` | `defense/volley` |
| `reach`, `bring` | `combat/defense_artillery.lua` `fire_at_group`, `plan_emplacement`, `emplacement` | `defense/artillery-plan`, `defense/artyhold` |
| `shells`, `load` | `combat/defense_artillery.lua` `shells_needed`, `load_artillery` | `defense/armchests` |
| `hold`, `ring` | `combat/defense_artillery.lua` `hold_check`, `start_volley` | `defense/artyhold` |
| `volley` | `combat/defense_volley.lua` `aim_points`, `follow_flares` | `defense/volley` |
| `wait`, `done` | `combat/defense_volley.lua` `report`; `combat/defense_artillery.lua` `start_volley` | `defense/guns` |

A shot is called off when something of its own comes into the blast after the order was given (`defense/lateflare`). With `auto` or `manual` and no target it only sets how the guns choose their targets.

## Repairs

```mermaid
flowchart TD
  hurt([Something of the base is damaged by an attack, or by its own vehicle]):::start --> note[Remembered at its place, for whoever is free first]:::act
  note --> idle{Idle, not stopped, and the turrets loaded?}:::ask
  idle -->|no| wait([Stays remembered]):::good
  idle -->|yes| robots{Can robots mend it?}:::ask
  robots -->|yes| theirs([Left to them]):::good
  robots -->|no| held{A repair pack held, had somewhere, or to be made?}:::ask
  held -->|no| said([Says so once; stays remembered]):::bad
  held -->|yes| mend[Goes to each one and mends it]:::act
  mend --> pack{Pack used up, and none can be made?}:::ask
  pack -->|yes| stop([Stops, saying why; tries again in half a minute]):::bad
  pack -->|no| done([All mended]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `hurt`, `note` | `knowledge/base_types.lua` (the types watched) and `events/events_combat.lua`; `knowledge/guard_places.lua` `damaged`; `combat/defense_attack.lua` `vehicle_hit` | `defense/bittensilo`, `defense/hit`, `defense/damagescope` |
| `idle`, `wait` | `combat/mend.lua` `repairs`; `crew/stopped.lua` `holds` (a Stop holds mending) | `defense/hit`, `defense/stopmend` |
| `robots`, `theirs` | `combat/mend.lua` `by_hand`; `job/jobs_ghost_rules.lua` `robots_mend` | `audit/robots_repair` |
| `held`, `said` | `combat/mend.lua` `packs_to_be_had`, `repairs`, `fetching` | `defense/nopacks`, `defense/repair-list` |
| `mend`, `done` | `combat/mend.lua` `repair_pack` | `defense/hit` |
| `pack`, `stop` | `combat/mend.lua` `repair_pack`, `finished` | `audit/packs_out`, `defense/repair-list` |

Only what an attack or its own vehicle damaged is remembered. Health is given by script at the repair pack's own speed, since the game does nothing for a character without a player.
