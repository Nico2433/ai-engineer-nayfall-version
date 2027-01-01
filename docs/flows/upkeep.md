# Upkeep: fuel, turrets, what was destroyed, storage, keep-fed orders

Upkeep has no tool: each of these ends in a [list of steps](building.md), and only the turrets' list has a job kind of its own, for its end. With autopilot off, turrets are still loaded, and machines are still fuelled while a player's goal, an order that waits or a keep-fed order needs them. Rebuilding and storage are autopilot's.

## Fuel

```mermaid
flowchart TD
  look([Looks at what it feeds by hand]):::start --> low{"A machine under 3 pieces of fuel, or a boiler under 15?"}:::ask
  low -->|no| plates([Only collects plates that pile up]):::good
  low -->|yes| held{Holds fuel that one takes?}:::ask
  held -->|yes| round[Refuels every machine that is getting low, boilers first]:::act
  round --> done([Then the goals get as long as this trip took]):::good
  held -->|no| other{"Does it burn something only made, not dug?"}:::ask
  other -->|yes| make([Gets or makes that]):::good
  other -->|no| store{"Fuel in its chests, buildings, coal belt, or the base's production?"}:::ask
  store -->|yes| fetch([Fetches 30 to 50]):::good
  store -->|no| dig{Any left to dig near home?}:::ask
  dig -->|yes| mine([Digs it]):::good
  dig -->|no| said([Says so once, and goes on with the goals]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `look`, `low` | `auto/autopilot_upkeep.lua` `maintenance`; `auto/autopilot_survey.lua` `fuel`, `hand_fed` | `order/refuels` |
| `plates` | `auto/autopilot_upkeep.lua` `maintenance` | no case |
| `held`, `round` | `auto/autopilot_upkeep.lua` `maintenance`; `knowledge/reach.lua` `fuel_for`, `held_fuel` | `order/refuels`, `planets/wood-base` |
| `done` | `auto/autopilot.lua` `finished` | no case |
| `other`, `make` | `auto/autopilot_upkeep.lua` `maintenance`; `auto/autopilot_acquire.lua` `get_items` | `planets/cube-fuel` |
| `store`, `fetch` | `auto/autopilot_acquire.lua` `get_items`; `auto/autopilot_upkeep.lua` `feeder_fuel` | `far-stock/coal` |
| `dig`, `mine` | `auto/autopilot_upkeep.lua` `maintenance`; `knowledge/sources.lua` `start_fuel` | no case |
| `said` | `auto/autopilot_upkeep.lua` `maintenance` | `audit/fuel_out`, `planets/no-coal` |

No case: `plates`, `done`, `dig`, `mine`.

A machine that a belt or an arm feeds is left to it. Two burner drills that feed each other count as low when both are empty, and one piece of fuel starts the pair again. With none of the planet's fuel left in the pack, coal it carries or has in its chests is the fuel of that round, for drills too; coal it was ordered to leave in a chest stays there, and it goes for the planet's fuel instead. Otherwise what else it carries that a hand gets from the ground, such as coal or wood, is burnt before a trip for more. What is set aside isn't, nor a made fuel: rocket, solid or nuclear. A drill takes only coal or the planet's own fuel. A machine that still holds another fuel burns that out first. Coal is the planet's fuel only while a patch of it is on the map within 256 tiles of the team's start; the answer is kept per planet and team, and looked at again (`planets/wood-base`). So is every other fuel: what gave it runs out (Obsidiax's first rocks gave its only coal). One found only among what can be made is kept five minutes, the rest half a minute. With nothing to burn to be had at all, what it carries that burns in a furnace is used (`planets/coal-gone`). An order that waits on machines is set aside for such a trip and taken up again (`fuel_order` in `auto/autopilot_decide.lua`, `order/refuels`). A trip to dig fuel is cut short when a machine is nearly out and it holds enough by then (`cut_for_fuel`). Fuel that an order had it put into a chest is left there, and that is said. A step of upkeep that lacks coal digs it and never becomes an order with drills (`audit/upkeep_own`).

## Turrets

Its own turrets and artillery are looked at whether autopilot is on or not.

| Starts here | Box |
|---|---|
| kind `upkeep` | `load` |

```mermaid
flowchart TD
  guns([Looks at its turrets]):::start --> low{Any under 10 magazines?}:::ask
  low -->|no| better([Makes better ammo when the enemies near need it]):::good
  low -->|yes| fight{At a job?}:::ask
  fight -->|yes| urgent{"Nearly dry and under attack, ammo held, and may the job be broken off?"}:::ask
  urgent -->|no| wait([Waits; loads those in reach]):::good
  urgent -->|yes| safe
  fight -->|no| safe{Would it come back from there?}:::ask
  safe -->|no| told(["Leaves that turret, says why once, loads it later"]):::bad
  safe -->|yes| ammo{"Ammo held, or in its chests?"}:::ask
  ammo -->|yes| load([Loads up to 25, from the safe side]):::good
  ammo -->|no| make{Can it be made?}:::ask
  make -->|"yes: fetches what that takes"| crafts([Crafts it, ahead of other crafts]):::good
  make -->|no| short([Tells the AI what is missing, and asks for ammo]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `guns`, `low` | `combat/defense_upkeep.lua` `upkeep`, `tick` | `defense/upkeep` |
| `better` | `combat/ammo_upgrade.lua` `upgrade` | `turret-ammo/gun` |
| `fight`, `urgent`, `wait` | `combat/defense_upkeep.lua` `upkeep`, `topup`; `job/jobs_break.lua` `may_break` | `tasks/cuts` |
| `safe`, `told` | `combat/reload_safety.lua` `ask`; `combat/defense_upkeep.lua` `reachable`; `combat/defense_reaction.lua` `watch_reloads`, `turn_back` | `defense/overrun` |
| `ammo`, `load` | `combat/defense_upkeep.lua` `upkeep`, `serve` | `defense/upkeep`, `defense/reload` |
| `make`, `crafts` | `combat/defense_upkeep.lua` `upkeep`; `combat/ammo_upgrade.lua` `fetch_rounds` | `defense/turretammo` |
| `short` | `combat/defense_upkeep.lua` `upkeep` | `defense/upkeep` |

It turns back on the way when the answer to "would it come back" changes. From a vehicle's seat it loads what it can reach, and gets out only for an empty turret by a way that is safe to walk; it says once which it leaves. While at a job, too, it says why it leaves a turret it wouldn't come back from.

## What was destroyed

```mermaid
flowchart TD
  gone([Something it built was destroyed]):::start --> spot{"Is the spot free, safe, and still of use?"}:::ask
  spot -->|"no: another building has it, or its ore is gone"| drop([Left out]):::bad
  spot -->|"no: deadly there now"| later([Waits]):::good
  spot -->|yes| robots{Can robots put it back?}:::ask
  robots -->|yes| ghost[Sets a ghost and waits for them]:::act
  ghost --> did{Did they get to it within minutes?}:::ask
  did -->|yes| done([Back in place]):::good
  did -->|no| hand
  robots -->|no| hand[Puts it back itself, what gives power and fuel first]:::act
  hand --> ok{Did it work?}:::ask
  ok -->|yes| done
  ok -->|"no, three times"| leave([Left for a while, the rest goes on]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `gone` | `auto/autopilot_rebuild.lua` `rebuild`, `adopt`; `knowledge/parts.lua` `lost` | `audit/part_died`, `lines-race/pairs-back` |
| `spot`, `drop` | `auto/autopilot_rebuild_decide.lua` `decide`; `auto/autopilot_rebuild.lua` `rebuild`, `dry_at` | `building/lostrows` |
| `later` | `auto/autopilot_rebuild.lua` `rebuild`; `knowledge/danger.lua` `assess` | no case |
| `robots`, `ghost`, `did` | `job/jobs_ghost_rules.lua` `robots_would`, `robots_leave`, `patient`, `under_attack` | `audit/robots_rebuild`, `audit/robots_overtaken`, `audit/robots_turret` |
| `hand`, `done` | `auto/autopilot_rebuild.lua` `trip`, `held` | `audit/robots_rebuild` |
| `ok`, `leave` | `auto/autopilot_rebuild.lua` `finished` | no case |

No case: `later`, `ok`, `leave`.

What becomes of one lost part is one table, `auto/autopilot_rebuild_decide.lua`, the facts asked in this order. The last column is what the turrets' better rounds wait for (`building/lostrows`, every row and cell).

| Fact | Answer | Goes up now | The rounds wait |
|---|---|---|---|
| it stands there, or a better one of its kind | `bind` | no | no |
| a drill's spot with nothing left under it | `drop` | no | no |
| the base's robots have it | `robots` | no | no |
| a part of the works, given up on for a while after three failed tries | `left` | no | no |
| deadly there by a nest or a worm | `deadly` | no | no |
| deadly there by what roams | `soon` | no | yes |
| something that stays on its spot | `taken`: left out, and said | no | no |
| the same, a pole with another spot | `aside` | yes | yes |
| only what is its own to move is there | `clear`: in a trip of its own | yes | yes |
| nothing | `hand` | yes | yes |

Whoever's part it is (the works, a column or line, a bus block): 5 minutes with nothing of theirs lost or put back, and what is still down holds the rounds up no longer, until the next loss. So does a side the pollution cloud nears that no turret has come to (`building/heldlong`).

While this waits for plates that the ore lines no longer make, drill and furnace pairs go up to make them, and stay until the lines do again (`put_back` in `auto/autopilot_decide.lua`, `lines-race/coal-cut`). A line's furnace with ore but no fuel makes none. Plates go to those pairs first, then to what was destroyed, then to other builds.

With enemies near, robots aren't waited for (`audit/robots_enemy`). When another building has the spot, that is said. This is autopilot's own base on Nauvis. The parts of a goal go the same way inside that goal, robots first too (`audit/robots_goal`, [goals](goals.md)). What a player takes out stays out and is said once (`audit/part_taken`).

## A full pack

```mermaid
flowchart TD
  full([Fewer than 6 free slots]):::start --> spare{"More ore, wood or stone than it keeps on hand, or burner drills and furnaces it has outgrown?"}:::ask
  spare -->|no| nothing([Nothing to put away]):::good
  spare -->|yes| chest{A storage chest with room?}:::ask
  chest -->|yes| put([Puts it in]):::good
  chest -->|no| room{A clear spot near home?}:::ask
  room -->|yes| new([Builds a chest there and fills it]):::good
  room -->|no| later([Tries again later]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `full`, `spare`, `nothing` | `production/stash.lua` `decide`, `surplus`, `spare` | `stash/inventory` |
| `chest`, `put` | `production/stash.lua` `decide`, `chests` | `audit/stash_room` |
| `room`, `new` | `production/stash.lua` `spot`, `decide` | `stash/chests`, `audit/stash_taken` |
| `later` | `production/stash.lua` `decide` | no case |

No case: `later`.

Autopilot does this, on Nauvis. The chest a player named for storage comes first.

## Told to keep something fed

```mermaid
flowchart TD
  keep([Keep the labs or the machines here fed]):::start --> busy{At a job?}:::ask
  busy -->|yes| later([Looks again when it is free]):::good
  busy -->|no| labs{A lab short of a pack of this research?}:::ask
  labs -->|yes| packs{Packs to be had?}:::ask
  packs -->|yes| feed([Fetches them and fills up to 12 labs]):::good
  packs -->|"no: noted on the order"| fuel
  labs -->|no| fuel{A machine there low on fuel?}:::ask
  fuel -->|yes| refuel([Refuels it, whoever built it]):::good
  fuel -->|no| rest([Looks again in 5 seconds]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `keep`, `busy`, `later` | `auto/autopilot_keep.lua` `tick`, `action`; `crew/memory_chests.lua` `keeping` | `memory/keep-fed` |
| `labs`, `packs`, `feed` | `auto/autopilot_keep.lua` `feed_labs`; `job/supply.lua` `take_steps` | `memory/keep-fed` |
| `fuel`, `refuel`, `rest` | `auto/autopilot_keep.lua` `action`; `auto/autopilot_upkeep.lua` `maintenance` | `keep-fed` |

It works with autopilot on or off. One that keeps failing the same way is left for a while, and the next order gets its turn (`memory/keep-fails`). An order can be for the labs only or for the fuel only; then the other half isn't looked at.

A chest with an arm into one of the order's labs keeps nothing back from them (`feeds`, `job/chest_spare.lua`). Packs lying farther off that are fewer than the labs are short of are walked for only when they come to 20 (`least`, the row `feed_order`).
