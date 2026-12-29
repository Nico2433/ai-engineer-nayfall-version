# Dying, coming back, and fetching the body

| Starts here | Box |
|---|---|
| kind `recover` | `go` |
| tool `recover_corpse` | `order` |

## It dies

```mermaid
flowchart TD
  dead([The engineer dies]):::start --> job{Was it at a job?}:::ask
  job -->|yes| lost[The job ends as failed; if a player or the AI had asked for it, the queue is paused]:::act
  job -->|no| body
  lost --> body{Anything worth having in the body?}:::ask
  body -->|yes| list[The body goes on its list]:::act
  body -->|no| told
  list --> told{Has it died in this fight before?}:::ask
  told -->|no| say[The AI is told where and of what]:::act
  told -->|yes| fold["Counted; told in one message after 90 seconds with no more deaths, or every 3 minutes while it goes on"]:::act
  say --> online{Is its owner online?}:::ask
  fold --> online
  online -->|no| wait([Waits for the owner]):::good
  online -->|yes| safe{Enemies near the starting area?}:::ask
  safe -->|no| start1([Comes back there]):::good
  safe -->|yes| other([Comes back by a loaded turret or out of their reach, and says so]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `dead`, `job`, `lost` | `job/jobs.lua` `lost`; `job/tasks.lua` `put_back` | `defense/outmatched`, `corpse/died-twice` |
| `body`, `list` | `crew/corpse.lua` `post_died`; `crew/deaths.lua` `add_corpse`, `worth` | `survive/keep` |
| `told`, `say`, `fold` | `crew/deaths.lua` `record`, `note`, `folding`, `tick` | `survive/fold`, `corpse/stopped-told` |
| `online`, `wait` | `crew/engineer_body.lua` `respawn_dead` | `game/respawn` |
| `safe`, `start1`, `other` | `crew/engineer_body.lua` `safe_respawn_spot`, `respawn` | `survive/spot`, `game/respawn-spot` |

It keeps its name, goals, queue and memory, and starts with a pistol and a small kit. After dying on a ship it comes back on the planet the ship was over. With no dry ground to stand on it says so once and tries again (`losses/no-ground`, `losses/lake`).

When it dies on a planet after a stop, the AI is told that its things stay in the body, and what sends it for them: a message, autopilot or `recover_corpse`. The owner is told too, in the chat, at the first death of a fight (`corpse/stopped-told`).

## Getting its things back

```mermaid
flowchart TD
  idle([Back, idle, with a body on its list]):::start --> held{Told to stop since?}:::ask
  held -->|yes| stays([Stays until a message, autopilot or recover_corpse]):::good
  held -->|no| night{Lightning, and no rod?}:::ask
  night -->|yes| dawn([Waits for dawn, said once]):::good
  night -->|no| near{Enemies near the way or the body?}:::ask
  near -->|yes| later([Left for a minute; the owner and the AI are told once]):::good
  near -->|no| safe{A safe way, there and back?}:::ask
  safe -->|no| later
  safe -->|yes| go[Walks to the most valuable body]:::act
  order([recover_corpse]):::start --> deadly{Sure death, or a trip it died on unchanged?}:::ask
  deadly -->|"yes"| no([Refused, with what would make it possible]):::bad
  deadly -->|"no: arms from its chests if the way isn't safe, says so if it is risky"| go
  go --> meet{Enemies on the way?}:::ask
  meet -->|yes| back([Turns back and says why]):::bad
  meet -->|no| grab[Within reach: armor and guns first, put on; then the rest, as far as it fits]:::act
  grab --> done([Says how much, and what stays in the body for want of room; an order goes on to the next]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `idle` | `crew/corpse.lua` `tick`; `crew/deaths.lua` `due`, `ranked` | `corpse/safe` |
| `held`, `stays` | `job/jobs.lua` `stop`; `crew/corpse.lua` `tick` | `corpse/stopped` |
| `night`, `dawn` | `core/lightning.lua` `waits_for_dawn` | `planets/night-corpse` |
| `near`, `safe`, `later` | `crew/corpse.lua` `tick`; `knowledge/calm.lua` `trip` | `survive/near`, `corpse/unsafe`, `defense/judges` |
| `order`, `deadly`, `no` | `tool/tools_combat.lua` `recover_corpse`; `job/kind_recover.lua` `next_corpse`; `knowledge/calm.lua` `trip` | `corpse/tool`, `survive/list`, `defense/again` |
| `go` | `job/kind_recover.lua` `next_corpse` | `corpse/safe` |
| `meet`, `back` | `job/jobs_walking.lua` `approach`; `knowledge/calm.lua` `turns` | `defense/calmcloser`, `corpse/turn` |
| `grab`, `done` | `job/kind_recover.lua` `grab_corpse`, `take_corpse` | `corpse/safe`, `full/recover`, `full/gear-first` |

An order is what the player or the model asks for; a job's own walk or take isn't judged so (`defense/calmown`). A walk away from what is already on it is never refused, surrounded too (`defense/calmaway`, `defense/calmround`); enemies ahead that are not on it yet run at it as it runs at them, and it doesn't stop short within a second's run of them (`defense/calmahead`). The body's time left is said at the death and near its end, when a mod gives bodies one; the base game keeps them (`defense/calmlast`).

An order goes by a risky way and says so; it turns back when going on becomes sure death, and `force` changes nothing. A trip of its own goes only a safe way, and turns back for any enemy that comes near, or a worm or turret that reaches the path it walks, and then doesn't set out again while that one stands. A trip it died on isn't gone again until the way is better or what it has on is. A body within reach is taken before it flees from a hit. One it had to leave things in waits until the pack has a free slot (`full/waits`). With `forget`, it stops going by itself until it dies again.
