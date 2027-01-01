# Fighting: being hit, going out for the base, clearing nests

| Starts here | Box |
|---|---|
| kind `evade` | `evade` |
| kind `shelter` | `shelter` |
| kind `clear` | `pick` |
| tool `clear` | `order` |

## The engineer is in danger

```mermaid
flowchart TD
  hit([An enemy hits it, or comes within its gun's reach]):::start --> may{May the job be broken off?}:::ask
  may -->|"no: fighting already, or in a seat"| on([It goes on; its gun still fires]):::good
  may -->|yes| evade[The job is set aside]:::act
  evade --> how{Can it win on the move?}:::ask
  how -->|yes| kite[Keeps its distance and shoots]:::act
  how -->|"no: unarmed, badly hurt, a crowd, or a gun that reaches it"| back[Falls back to a loaded turret, or home]:::act
  how -->|they are faster| turret{A loaded turret near, or one in the pack?}:::ask
  turret -->|yes| use[Goes to it, or puts its own down]:::act
  turret -->|no| stand["Fights where it stands; from ones that leave a cloud when they die it keeps its distance"]:::act
  kite --> calm
  back --> calm
  use --> calm
  stand --> calm([Quiet again: the job goes on]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `hit` | `combat/defense_reaction.lua` `engineer_hit`, `look`, `engaged`; `combat/defense_attack.lua` `real_attack` | `defense/attacked`, `defense/kitetrace` |
| `may`, `on` | `job/jobs_break.lua` `may_break`; `crew/engineer_reflex.lua` `sight`, `defend` | `tasks/cuts` |
| `evade`, `calm` | `job/jobs.lua` `over`; `combat/defense_reaction.lua` `kinds.evade.finished` | `defense/attacked` |
| `how` | `combat/defense_reaction.lua` `stance`, `under_guns` | `defense/comes-through`, `defense/outmatched` |
| `kite` | `combat/defense_reaction.lua` `kite_vector`, `kite` | `defense/kiting`, `defense/acid` |
| `back` | `knowledge/refuge.lua` `of`; `combat/defense_reaction.lua` `loaded_turret` | `defense/outmatched` |
| `turret`, `use` | `combat/defense_reaction.lua` `loaded_turret`, `drop_turrets` | `defense/chased`, `defense/fights` |
| `stand` | `combat/defense_reaction.lua` `stance` | `evade/standing` |

A target in its gun's reach sends it off before a hit only when something within 32 tiles would attack it. While it helps somebody it follows ([following](moving.md#coming-to-somebody-and-following)), only what can bite it counts: within a second, or within two when that is after it, with the worms that reach it and another force's guns. It puts no turrets down until something hits it, and where moving would gain nothing it stays and helps (`combat/defense_reaction.lua` `counted`, `spares`; `defense/helpevade`, `defense/helpnoturrets`).

In a vehicle's seat only a hit on the vehicle counts. A ride is then set aside and it drives away from them (`defense/ride-hit`); a drive somewhere goes on.

By itself it fires at another force's player only once that player has hit it or the vehicle it sits in, not for being at war with their force, and not at the rest of their side (`crew/shot.lua`; `defense/whofires`).

## Lightning

```mermaid
flowchart TD
  storm([Lightning strikes on this planet]):::start --> hurt{Is it hurt?}:::ask
  hurt -->|no| rod{In the open, standing, with a rod?}:::ask
  rod -->|yes| put([Puts the rod up beside it and goes on]):::good
  rod -->|no| on(["Goes on; with nothing to do and no rod, it makes one if it can"]):::good
  hurt -->|yes| enemies{"Fleeing or fighting, or, between strikes, enemies within 40 tiles?"}:::ask
  enemies -->|yes| first([That comes first]):::good
  enemies -->|no| shelter[The job is set aside]:::act
  shelter --> cover{A rod in the pack, or cover near?}:::ask
  cover -->|yes| under[Puts it up, or walks under the cover]:::act
  cover -->|no| make[Stays, and makes a rod if it can]:::act
  under --> healed([Healed: the job goes on]):::good
  make --> healed
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `storm`, `hurt` | `combat/storm.lua` `struck`, `tick`, `hurt` | `defense/storm` |
| `rod`, `put`, `on` | `combat/storm.lua` `put_rod`, `covered` | `defense/storm`, `defense/stormwork` |
| `enemies`, `first`, `shelter` | `combat/storm.lua` `tick`, `shelter`; `job/jobs_break.lua` `may_break` | `tasks/cuts`, `defense/stormwork` |
| `cover`, `under` | `combat/storm.lua` `cover`, `put_rod` | `defense/stormwork` |
| `make`, `healed` | `combat/storm.lua` `start_crafting_rod` | `defense/stormwork` |

## Something of the base is bitten

```mermaid
flowchart TD
  bite([Enemies bite something of ours]):::start --> told[The AI is told, at most every half minute]:::act
  bite --> turrets{Do loaded turrets reach the place?}:::ask
  turrets -->|yes| wait[They get a while to deal with it]:::act
  turrets -->|no| who
  wait -->|the bites go on| who{"No nest there, and an engineer within 100 tiles (or out on an errand that set out that near, the way back not death), at half its health or more, free to leave its job, and sure to win?"}:::ask
  who -->|no| stay([Nobody goes; autopilot may put turrets there]):::bad
  who -->|yes| go[Its job is set aside; it takes gun, ammo and armor from its pack]:::act
  go --> hunt[Walks there and hunts them]:::act
  hunt --> done([They are dead: the job goes on]):::good
  hunt -->|badly hurt, or no ammo| fail([It backs out and says why]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

While the engineer is dead, bites are still counted (where, and how many) and a destroyed chest with a role is still noted in its window; the AI isn't told of the attack.

| Box | Code | Case |
|---|---|---|
| `bite`, `told` | `combat/defense_attack.lua` `note_attack`; `combat/sally.lua` `on_bite` | `defense/sally`, `defense/attack-note` |
| `turrets`, `wait` | `combat/sally.lua` `covered`, `wanted` | `defense/sally` |
| `who` | `combat/sally.lua` `pick`, `free`; `combat/match.lua` `meets` | `defense/sally-two` |
| `stay` | `combat/sally.lua` `holds`; `combat/guards.lua` `decide` | `defense/sally-two` |
| `go` | `combat/sally.lua` `go`; `combat/clear_job.lua` `sally_arm`, `sally_fill` | `defense/sally` |
| `hunt`, `done` | `combat/clear_job.lua` `sally_go`, `hunt` | `defense/sally`, `defense/hunt` |
| `fail` | `combat/clear_stages.lua` `hurt`; `combat/clear_walk.lua` `flee_spot` | `defense/c79-hunt`, `defense/huntfar` |

## Clear: an order to take nests

```mermaid
flowchart TD
  order([Clear, with a point or without]):::start --> refuse{The base under attack, or a named vehicle that isn't there?}:::ask
  refuse -->|yes| no1([Refused with the reason]):::bad
  refuse -->|no| what{What is there?}:::ask
  what -->|nothing| no2([Says so]):::bad
  what -->|"loose enemies, more than it can meet on foot"| no1
  what -->|only loose enemies| hunt[Hunts them with its own gun]:::act
  what -->|"nests, several spidertrons named"| fleet[Sends them; the engineer stays]:::act
  what -->|nests| holds{Would what it holds win?}:::ask
  holds -->|yes| pick([Starts with the nearest group]):::good
  holds -->|no| fetch[Fetches gear from its chests, or makes what is missing]:::act
  fetch --> again{And now?}:::ask
  again -->|yes| pick
  again -->|no| no3([Refused, with what each way lacks]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `order` | `combat/clear_job.lua` `tool`; `combat/clear_scan.lua` `targets`, `groups` | `defense/clear`, `defense/roamers` |
| `refuse`, `no1` | `combat/defense_attack.lua` `attack_refusal`; `combat/clear_job.lua` `tool` | `defense/artyhold`, `defense/roamers` |
| `what`, `no2` | `combat/clear_job.lua` `tool`, `connected` | `defense/roamers` |
| `hunt` | `combat/clear_walk.lua` `hunt_job` | `defense/hunt` |
| `fleet` | `combat/clear_fleet.lua` `start`, `fleet_plan` | `spider-clear` |
| `holds`, `pick` | `combat/clear_estimate.lua` `choose` | `defense/clear` |
| `fetch` | `combat/kit_fetch.lua` `fetch_plan`; `combat/defense_status.lua` `arm_up`; `combat/clear_stages.lua` `gather`; `job/craft_gather.lua` `plan_list` | `defense/clear-makes`, `defense/gunsupplies` |
| `again`, `no3` | `combat/clear_job.lua` `tool`, `gear_key` | `defense/c79-refusal` |

## Clear: how a group is taken

The first way its estimate says can win is used. A vehicle named in the order, or "on foot", is the only way tried. Enemies whose harm can't be read from the game are never taken on (`defense/unread`), and those its guns won't fire at are left out.

```mermaid
flowchart TD
  pick([The nearest group still standing]):::start --> guns{Loaded artillery in range?}:::ask
  guns -->|yes| shells[Shells them; turrets for what comes back]:::act
  guns -->|no| leaps{"A gun that reaches far past them, with rounds enough?"}:::ask
  leaps -->|yes| snipe[Snipes from behind turrets, moving nearer as the nests fall]:::act
  leaps -->|no| turrets{Can turrets do it?}:::ask
  turrets -->|"yes: few, a safe way, out of every reach"| creep[Puts turrets at their edge, waits, picks them up]:::act
  turrets -->|no| siege{A gun that outranges them?}:::ask
  siege -->|yes| snipe
  siege -->|"no, but turrets can"| creep
  siege -->|"no, and turrets can't"| ride{A vehicle that can?}:::ask
  ride -->|yes| drive[Circles them, always moving, and fires]:::act
  ride -->|no| foot{Its own gun?}:::ask
  foot -->|yes| walk[Shoots and keeps its distance]:::act
  foot -->|no| rocket{"An atomic rocket, and legs to run?"}:::ask
  rocket -->|yes| boom[Fires it and runs]:::act
  rocket -->|no| none([Ends, with what each way lacks]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `leaps` | `combat/clear_estimate.lua` `choose` | `defense/siegefirst` |
| `pick`, `none` | `combat/clear_stages.lua` `pick`; `combat/clear_estimate.lua` `choose` | `defense/clear`, `defense/c79-refusal` |
| `guns`, `shells` | `combat/clear_estimate.lua` `loaded_artillery`; `combat/clear_stages.lua` `artillery`, `guard` | `defense/clear` |
| `turrets`, `creep` | `combat/clear_estimate.lua` `turret_plan`; `combat/clear_stages.lua` `prepare`, `approach`, `wait`, `reload`, `recover` | `defense/clear`, `defense/clear-spent` |
| `siege`, `snipe` | `combat/clear_estimate.lua` `siege_plan`; `combat/clear_siege.lua` `siege_prepare`, `siege_fire`; `combat/clear_siege_spot.lua` `positions`; `combat/clear_siege_leap.lua` `ready` | `defense/siege`, `defense/siegefirst`, `defense/siegeleap`, `defense/siegemove`, `defense/siegerounds`, `defense/gunbehind`, `defense/siege-short`, `defense/gunground`, `defense/gundry`, `defense/guntrees`, `defense/guncreep`, `defense/gunfollow` |
| `ride`, `drive` | `combat/clear_vehicle.lua` `vehicle_plan`; `combat/clear_job.lua` `drive`, `combat`, `leave` | `defense/clear`, `defense/spider-left` |
| `foot`, `walk` | `combat/clear_estimate.lua` `foot_plan`; `combat/clear_stages.lua` `advance`, `fight` | `defense/clear` |
| `rocket`, `boom` | `combat/clear_estimate.lua` `atomic_plan`; `combat/clear_siege.lua` `atomic_go`, `atomic_fire`, `atomic_flee` | `defense/atomic` |

A fight is sized from the health standing there (a nest's grows with evolution; `core/enemies.max_health` for one not there yet). A siege counts whole shots, target by target, and 1.4 times that for the units that cross the line; a nest or worm standing in front of the chosen one is shot first. With fewer than twice the shots it says before it starts that it may end short; run out, it takes its turrets back and says what is left, where, and how many more rounds it needs (`defense/siegeout`). Units that reach the engineer, spitters from their own range, are kept off with the other gun. Behind turrets whose rounds don't hurt something there, it warns that it may die (`defense/siegeleap`).

While a fight runs, the gun it planned with keeps its ammo (`defense/holdammo`) and its turrets are filled to the number it planned, not the upkeep's (`defense/holdturret`). Once the planned rounds are gone, a fight set aside under an evade gets the usual pick (`defense/holdrunout`). Area ammo is held while something of ours is within its blast of the target or of any nest or worm in reach; a foot fight held so for 5 s ends and says why (`defense/holdblast`). On a map where a mod removes what is built near an enemy, nothing is built there: a site search starts outside, a spot asked for inside is refused with the reason, and no turret is counted as a way out (`defense/keepout`, `defense/keepcopy`, `defense/keepitem`).

A vehicle needs fuel for the way and the fight. It is filled from the pack, and left when it runs low (`defense/reading-fuel`, `defense/reading-refuel`). The atomic rocket waits while something of its own is in the blast, and then isn't fired at all (`defense/lateblast`).

## Clear: until it is over

```mermaid
flowchart TD
  fight([A group is being taken]):::start --> bad{Did something go wrong?}:::ask
  bad -->|badly hurt| flee([Backs out, then says why]):::bad
  bad -->|a stronger enemy comes| fall([Says so, falls back, then fetches its turrets]):::bad
  bad -->|nothing falls for ten minutes| stop([Ends, says where it stood]):::bad
  bad -->|no| more{Another group left?}:::ask
  more -->|yes| fight
  more -->|no| hunt[Hunts the enemies still loose]:::act
  hunt --> ran{Did one run to another nest?}:::ask
  ran -->|"yes, one it can take"| fight
  ran -->|"yes, too strong"| tell([Ends, and says where it ran]):::bad
  ran -->|no| done([Says what was cleared and what it cost]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `fight`, `more` | `combat/clear_stages.lua` `pick`; `combat/clear_walk.lua` `next_stage` | `defense/clear` |
| `bad`, `flee` | `combat/clear_stages.lua` `hurt`, `flee` | `defense/c79-hunt` |
| `fall` | `combat/clear_job.lua` `roamer_alarm`; `combat/clear_walk.lua` `fall_back`; `combat/defense_reaction.lua` `fall_back` | `defense/roamers` |
| `stop` | `combat/clear_job.lua` `stalled` | `audit/clear_stalls` |
| `hunt`, `done` | `combat/clear_job.lua` `hunt`; `combat/clear_walk.lua` `report`, `finish` | `defense/hunt`, `defense/clear` |
| `ran`, `tell` | `combat/clear_job.lua` `hunt` | `defense/clear` |
