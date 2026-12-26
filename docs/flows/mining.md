# Mining: by hand, and drills on a patch

By hand is for a little: wood, rocks, or ten ore. Drills do the rest.

| Starts here | Box |
|---|---|
| tool `mine` | `mine` |
| kind `mine` | `job` |
| tool `mine_patch` | `field` |

## Asked to mine by hand

```mermaid
flowchart TD
  mine([Mine something]):::start --> many{Over 10 of an ore that a drill could mine here?}:::ask
  many -->|yes| no([Refused: ask for the item, drills will bring it]):::bad
  many -->|no| same{The same mining under way already?}:::ask
  same -->|yes| going([Goes on, and says how much it has]):::good
  same -->|no| gives{Does anything give it by hand?}:::ask
  gives -->|no| not(["Refused, saying what to name instead; for what only another planet has, to ask the owner to bring it"]):::bad
  gives -->|yes| starts([The job starts; plates already waiting are named]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `mine` | `tool/tools_action.lua` `tools.mine` | `game/mine` |
| `many`, `no` | `tool/tools_action.lua` `hand_mining_check`; `job/jobs_policy.lua` `from_patch` | `game/orders`, `planets/advice` |
| `same`, `going` | `tool/tools_action.lua` `tools.mine`; `core/job_chain.lua` `find` | `game/started` |
| `gives`, `not` | `job/jobs_find.lua` `resolve` | `audit/mine_nothing` |
| `starts` | `job/jobs.lua` `start`; `tool/tools_action.lua` `plates_waiting` | `game/mine` |

"Trees" means wood and "rocks" means stone. The name of a thing, such as `big-rock`, also counts what it drops: 5 of it is 5 stone.

## Digging

`place`, `insert` and `give` dig the same way when what they lack can be dug by hand (`job/jobs_gather.lua` `start_gathering`, `game/insert`).

```mermaid
flowchart TD
  job([Something to dig]):::start --> chest[Takes it from a chest somebody pointed at, if any]:::act
  chest --> enough{Enough?}:::ask
  enough -->|yes| done([Done, saying all it got]):::good
  enough -->|no| biters{Biters within 24 tiles?}:::ask
  biters -->|yes| back[Goes back to where it began]:::act
  back --> got{Did it get any?}:::ask
  biters -->|no| next{A source left that is safe and nobody's crop?}:::ask
  next -->|no| got
  next -->|yes| walk{"Walks to the one that costs the least time: does it get there?"}:::ask
  walk -->|no: passes over that spot| next
  walk -->|yes| full{Room in the pack?}:::ask
  full -->|no| fail([Fails, saying why]):::bad
  full -->|yes| dig[Digs]:::act
  dig --> stuck{No progress for 1.5 seconds?}:::ask
  stuck -->|no| enough
  stuck -->|yes: leaves that one| next
  got -->|yes| part([Done with less, saying why]):::good
  got -->|no| fail
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `job` | `job/kind_mine.lua` `start` | `game/mine` |
| `chest` | `job/jobs_chests.lua` `direct_tick` | `planets/supply` |
| `enough`, `done` | `job/kind_mine.lua` `tick`, `mined_result` | `game/mine` |
| `biters`, `back` | `job/kind_mine.lua` `tick`; `core/enemies.lua` `near` | `game/enemies` |
| `next` | `job/kind_mine.lua` `tick`, `scan`; `knowledge/sources.lua` `tower_areas` | `game/mine-avoid` |
| `walk` | `job/jobs_find.lua` `nearest`; `knowledge/sources.lua` `effort` | `planets/stone-effort` |
| `full` | `job/kind_mine.lua` `tick` | `audit/mine_full` |
| `dig` | `job/kind_mine.lua` `tick` | `game/mine` |
| `stuck` | `job/kind_mine.lua` `tick` | `audit/mine_stuck` |
| `got`, `part`, `fail` | `job/kind_mine.lua` `tick`, `mined_result` | `game/enemies` |

Five spots in a row that it can't walk to end the job, with what it has so far. Sources near an enemy nest are left alone. When only plants still growing are left, it says in how many seconds they are ready.

## Drills on a patch

```mermaid
flowchart TD
  field([A mining field for an ore]):::start --> asked{"Known ore, and one size: a rate, a number of drills, or all a belt takes?"}:::ask
  asked -->|no| no([Refused, saying what to give]):::bad
  asked -->|"yes; no size means 1 a second"| before{Was the same field asked for before?}:::ask
  before -->|"yes, and it still gives enough"| old([Answers with that one]):::good
  before -->|"yes, blocked with something already standing"| goes([That goal goes on]):::good
  before -->|"yes, with too few drills left"| beside[A second one, beside the first]:::act
  before -->|"no, or nothing of it stands, or its ore is used up"| patch{"A patch there that gives one item and needs no fluid?"}:::ask
  beside --> patch
  patch -->|no| blocked([Blocked, saying which]):::bad
  patch -->|yes| goal([A goal: planned, built between jobs and measured]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `field` | `tool/tools_goal.lua` `tools.mine_patch` | `outposts/electric` |
| `asked`, `no` | `tool/tools_goal.lua` `tools.mine_patch`; `production/outpost_search.lua` `resource_of` | `audit/patch_args` |
| `before`, `old`, `beside` | `production/outpost_search.lua` `add`; `production/mined_out.lua` `again` | `outposts/mined-again` |
| `goes` | `production/goals_lifecycle.lua` `go_on` | no case |
| `patch`, `blocked` | `production/outpost_search.lua` `add`, `product_blocker` | `outposts/blockers`, `outposts/scrap` |
| `goal` | `production/goals_index.lua` `add_custom` | `outposts/electric` |

No case: `goes`.

The same field means the same ore, the same spot and the same size. The same patch asked for with another size is a new goal.

What the goal then does is under Outpost on the [goal kinds page](goal-kinds.md).
