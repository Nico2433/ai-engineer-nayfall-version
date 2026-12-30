# Research: asked for, needed, or chosen

The engineer never reorders what a player queued, with one exception for turrets (last diagram).

| Starts here | Box |
|---|---|
| tool `research` | `tool` |

## Who picks the technology

```mermaid
flowchart TD
  tool([The research tool]):::start --> can{Known, not done, and what it needs done?}:::ask
  can -->|no| no([Refused, naming what comes first]):::bad
  can -->|yes| doing{Does it unlock by doing something?}:::ask
  doing -->|yes| tell([Refused, saying what to do]):::bad
  doing -->|no| queue([Queued: the player's from here on]):::good
  goal([A goal or a part needs a recipe]):::start --> first[The first one ready on the way to it]:::act
  auto([Autopilot with nothing being researched]):::start --> cheap[The lowest packs first, then the cheapest, of those its machines make]:::act
  first --> kind{Labs, or by doing?}:::ask
  kind -->|by doing| trigger([Does it: see below]):::good
  kind -->|labs| packs{Is every pack somewhere, and the queue empty?}:::ask
  cheap --> packs
  packs -->|yes| own([Queued as its own]):::good
  packs -->|no| wait([Not queued; fills the labs for what is running]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `tool`, `can`, `no`, `tell` | `tool/tools_research.lua` `tools.research` | `game/research` |
| `doing` | `tool/tools_research.lua` `tools.research`; `knowledge/tech.lua` `trigger_text` | `game/research` |
| `queue` | `production/research_own.lua` `theirs` | `game/research` |
| `goal`, `first`, `kind` | `production/cells_labs.lua` `next_research`, `research`; `production/unlock.lua` `toward` | `base-labs/goal`, `goals/built` |
| `auto`, `cheap` | `production/cells_labs.lua` `pick_research`, `next_tech` | `autopilot/research` |
| `trigger` | `production/unlock.lua` `advance` | `planets/trigger-exec` |
| `packs`, `own`, `wait` | `production/research_own.lua` `queue`, `missing` | `autopilot/research`, `block-bus` |

Called with no technology, the tool queues nothing and answers what is running, what the labs could research next and what unlocks by doing. One that is queued already stays where it is and becomes the player's. On the way to a part's recipe both kinds are taken in one pass: the first ready one for the labs is queued, and the first ready one by doing is done (`toward` in `production/unlock.lua`).

## Unlocking by doing

```mermaid
flowchart TD
  start1([A technology that unlocks by doing]):::start --> what{What does it ask?}:::ask
  what -->|mine something| mine{A grown one within reach that a hand can mine?}:::ask
  mine -->|yes| dig([Mines the nearest]):::good
  mine -->|still growing| grow([Waits for it]):::good
  what -->|craft something| craft{Can a hand craft it, or a furnace smelt it?}:::ask
  craft -->|yes| make([Gets what it takes and makes what is still missing]):::good
  what -->|build something| build{A legal place for it?}:::ask
  build -->|yes| put([Gets it and places it]):::good
  what -->|anything else| other
  mine -->|no| other{Another one ready for the goal?}:::ask
  craft -->|no| other
  build -->|no| other
  other -->|yes| what
  other -->|no| blocked([The goal is blocked with the first reason]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `start1`, `what` | `production/unlock.lua` `advance` | `planets/trigger-exec` |
| `mine`, `dig`, `grow` | `production/unlock.lua` `mine`, `hand_minable` | `planets/trigger-exec` |
| `craft`, `make` | `production/unlock.lua` `craft` | `planets/trigger-exec`, `game/research` |
| `build`, `put` | `production/unlock.lua` `build`, `build_site` | `planets/trigger-exec` |
| `other`, `blocked` | `production/cells_labs.lua` `research` | `audit/research_other` |

When the parts of the craft can't be had, the goal is blocked naming all of them, and goes on by itself once they can (`production/goals_lifecycle.lua`, `block_bill`). The game counts what a character mines. Crafts and script-placed buildings are counted by `crew/triggers.lua`.

## Filling labs

```mermaid
flowchart TD
  lab([Something is to be researched in labs]):::start --> own{A lab of its own that takes the packs?}:::ask
  own -->|no| base{Labs of the base it may use?}:::ask
  base -->|yes| head[Fills the first lab of their chain, and builds nothing there]:::act
  base -->|no| new{Can it build one?}:::ask
  new -->|yes| build[Builds a lab where it has power or fuel]:::act
  new -->|no| none([The goal is blocked: no lab]):::bad
  own -->|yes| link[Joins labs side by side with inserters; autopilot adds labs when packs pile up, up to four]:::act
  link --> short{Is a lab short of a pack nothing brings?}:::ask
  head --> short
  build --> short
  short -->|"yes, held or in chests"| fill([Carries packs over]):::good
  short -->|"yes, and none is there"| get([Gets or makes some by hand]):::good
  short -->|no| run([Says what is being researched]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `lab`, `own` | `production/cells_labs.lua` `in_lab`, `hand_lab` | `base-labs/own` |
| `base`, `head` | `production/cells_labs.lua` `base_labs`, `in_the_base` | `base-labs/on` |
| `new`, `build`, `none` | `production/cells_labs.lua` `new_lab`, `pick_lab` | `base-labs/off`, `planets/burner-science` |
| `link` | `production/cells_labs.lua` `lab_chain`, `link_labs`, `grow_lab` | `audit/lab_poles` |
| `short`, `fill` | `production/cells_labs.lua` `in_lab`, `brought`; `production/cells_feed.lua` `holding` | `base-labs/on`, `audit/lab_packs` |
| `get`, `run` | `production/cells_labs.lua` `in_lab` | `base-labs/goal` |

With another technology under way, the labs are filled for that one first. A lab at the science belt is left to the belt, unless it stands dry with none of that pack on the belt: then the packs the engineer holds go in by hand. Packs of a goal that lie on the other pack's lane of that belt are taken off and put into a lab (`off_lane` in `production/cells_upkeep.lua`, `audit/pack_lanes`).

## Its own research taken back

```mermaid
flowchart TD
  sweep([Something it queued itself]):::start --> pack{Has a pack been nowhere for two minutes?}:::ask
  pack -->|no| stay([Stays]):::good
  pack -->|yes| out([Taken out again, and said]):::good
  biters([Biters attacked or are reached by the smoke, and there is no turret]):::start --> can{Its packs there, or nothing being researched?}:::ask
  can -->|yes| jump([Turrets go to the front of the queue, a player's too]):::good
  can -->|no| stay
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `sweep`, `pack`, `stay`, `out` | `production/research_own.lua` `sweep`, `missing` | `block-bus` |
| `biters`, `can`, `jump` | `auto/autopilot_defend.lua`; `production/research_own.lua` `turrets_first` | `block-bus` |

Its own research is judged only on the planet where it was queued. The turrets' research stays when it is alone in the queue (`sweep`).
