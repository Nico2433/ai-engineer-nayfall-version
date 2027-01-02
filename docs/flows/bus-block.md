# Bus blocks: machines hung from a main bus

A goal with a place on a bus, or with one bus near home, becomes a block: machines beside the bus, fed by splitters on its lines. `production/block_goal.lua` keeps the goal and `production/block_build.lua` takes one step a tick. The reasons behind it are in [the plan](../plans/bus-blocks.md).

`side` (north, south, east, west) names the side of the bus to build on; without it the ping's side, else where there is more room. A bus has only the two sides across its flow: another is refused (`WRONG_SIDE`). No room on the named side blocks the goal (`NO_ROOM`), never building on the other. `production/block_site.lua` decides. The taps go in at once from one spot where one reaches them all, else in groups (`bus_taps.groups`) that each leave every line whole: dives first, then each branch from the block toward its line, the splitter last. Broken off between two groups (Stop, pause, death, a changed tile, cancel), what is in is taken out again, in groups; a save and load goes on where it was. A side where one step alone can't be reached is refused before anything is built (`TAPS_OUT_OF_REACH`).

| Starts here | Box |
|---|---|
| goal `hung` | `ask` |

## Planned

```mermaid
flowchart TD
  ask([A goal for an item]):::start --> place{Was a place named, or pinged?}:::ask
  place -->|yes| there{A bus there, or beside it?}:::ask
  there -->|no| column([The usual goal, saying why]):::good
  there -->|yes| may{May it take the base's production?}:::ask
  may -->|no| no([Refused: ping the bus, or turn the setting on]):::bad
  place -->|no| buses{How many main buses near home?}:::ask
  buses -->|"none, or the base's production is off"| column
  buses -->|several| which([Blocked: which one?]):::bad
  buses -->|one| read
  may -->|yes| read[Reads its lines and picks recipes from what they carry]:::act
  read --> lines{Do the lines carry what it takes?}:::ask
  lines -->|"no, on a bus somebody pointed at"| wait([Blocked: not on the bus]):::bad
  lines -->|"no, on the one it found"| column
  lines -->|yes| watch[Watches a game minute what each line has to spare]:::act
  watch --> draw([Goes on to drawing it]):::start
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `ask`, `place` | `production/block_goal.lua` `try`, `create` | `block-bus`, `block-build` |
| `there`, `column` | `production/block_goal.lua` `by`, `column`; `production/block_build.lua` `no_shape` | `block-bus` |
| `may`, `no` | `production/block_goal.lua` `try`, `pinged` | `block-bus` |
| `buses`, `which` | `production/bus_find.lua` `step`; `production/block_build.lua` `phases.find` | `block-bus` |
| `read` | `production/bus_read.lua` `read`; `production/block_build.lua` `phases.read`; `production/block_plan.lua` `search`, `step` | `bus-tap`, `block-green` |
| `lines`, `wait` | `production/block_build.lua` `phases.recipes`, `no_shape` | `block-bus` |
| `watch` | `production/bus_budget.lua` `step`; `production/block_build.lua` `phases.budget` | `block-build` |
| `draw` | `production/block_build.lua` `phases.plan` | `block-green` |

A mark beside the bus, and a bus that lacks something: the usual goal is made there. Where somebody pointed at a bus no block can be hung from and the usual goal is blocked too, the goal stays blocked with the bus's reason (`no_way_either`, `block-bus` "a mark beside").

Refused for the parts it would have to make itself, it makes one or two of them in wings beside it (`production/block_aside.lua` chooses, a step a tick; `production/block_wings.lua` joins the drawings), each fed by taps of its own into the body's second parts belt. When no wing saves it, it tries each part on the bus, then all of them at once, before it says what to put there; where not even that helps it says what stops it then (`parts_no_help`). A big ask refused for its size is looked at again for what stops one final machine, which wings may mend: the block is then built for less. A block with wings is built, cancelled and mended as any other; a slow one names a dry line of the bus first, else the wing that doesn't give enough (`block-green` "wings", `block-bus` "a part made beside it", "what to put on it", "a wing stands still", "one of two branches dry", "a wing that stops later", "by robots", "saves before it").

What grows under its ghosts is marked with them (`put_down.mark`), as the game does for a blueprint a player forces down: a robot can't build over an unmarked tree and hovers there. Cancelled, those marks go too. What the robots were left and didn't build in two tries the engineer builds by hand. Somebody standing on a ghost is waited for by name; an engineer at nothing is sent a step aside (`block-bus` "trees where robots build", "somebody standing on it").

Autopilot doesn't hang blocks by itself: that is switched off in the code (`BY_ITSELF` in `production/block_goal.lua`).

Asked for again, the block that is there answers, whatever place is named, and a paused one goes on; another recipe or side than it has is refused. A blocked one goes on when something of it stands and no other place, recipe or side is named; else it is cancelled and a new one read (`try` in `production/block_goal.lua`, `audit/same_place`). With no place named or pinged and a usual goal for the item there already, nothing is hung.

## Drawn, built and measured

```mermaid
flowchart TD
  draw([Draws a block for the rate, or for what is spare]):::start --> enough{Is there enough to spare on the lines?}:::ask
  enough -->|no| rate([Blocked: which line is short, and what to add]):::bad
  enough -->|yes| site{Room and power beside the bus?}:::ask
  site -->|no| room([Blocked: no room, or no power]):::bad
  site -->|yes| build[Sets ghosts and builds them by hand; the owner's orders go first]:::act
  build --> parts{Is a part nowhere to be had?}:::ask
  parts -->|yes| wait([Blocked: no material; goes on when it comes]):::bad
  parts -->|no| taps[Gets the parts for the taps and walks there]:::act
  taps --> tap{Do all the taps go in, a group within reach at a time?}:::ask
  tap -->|no| undo([All taken back, and blocked]):::bad
  tap -->|yes| measure[Two game minutes measured, after one to fill]:::act
  measure --> done([Complete with the measured rate; short, it says what to add]):::good
  done -->|a part was destroyed| build
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `draw`, `enough`, `rate` | `production/block_shape.lua` `start`, `step`; `production/block_build.lua` `phases.shape` | `block-build`, `block-green` |
| `site`, `room` | `production/block_site.lua` `start`, `step`; `production/block_power.lua`; `production/block_build.lua` `phases.site` | `block-bus` |
| `build` | `production/block_build.lua` `phases.ghosts`; `production/block_parts.lua` `build`, `ordered` | `block-build`, `block-bus` |
| `parts`, `wait` | `production/block_parts.lua` `lacking`, `arrived` | `block-bus` |
| `taps` | `production/block_taps.lua` `taps`, `approach`; `production/block_parts.lua` `taps_parts` | `block-bus` |
| `tap`, `undo` | `production/block_taps.lua` `go_on`, `lay`, `take_back`; `production/bus_taps.lua` `plan`, `groups`, `back` | `bus-tap`, `block-bus` |
| `measure`, `done` | `production/block_measure.lua` `measure` | `block-build`, `block-bus` |

A branch the player has already joined to the bus is left as it is (`fed` in `production/block_taps.lua`). A splitter of the block's gives the line priority, so what is further down keeps what it had. Cancelling takes the ghosts and the taps out; the machines stay (`cancel`). A tap or a part that a player takes out is said once and stays out (`taps_news`); one that was only turned blocks the goal until it is turned back.
