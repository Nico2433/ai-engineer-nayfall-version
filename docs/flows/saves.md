# Saves: a new map, loading, a changed mod, players and the app

## The game starts, or a save is loaded

```mermaid
flowchart TD
  new([A new map]):::start --> make[Makes its empty records and gives the save a name of its own]:::act
  load([A save is loaded, or a player joins]):::start --> facts[Works out again what can be read from the game's items and recipes]:::act
  facts --> mods{Did the mods change since it was saved?}:::ask
  mods -->|no| on
  mods -->|yes| old[Brings an older save's records up to date]:::act
  old --> gone["Drops what the game no longer has: jobs end with the reason, goals are blocked"]:::act
  gone --> kit[Gives an engineer the kit it lacks]:::act
  make --> on([Everything goes on from where it was]):::good
  kit --> on
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `new`, `make` | `core/kept.lua` `init`; `production/index.lua` `list_ground` | no case |
| `load`, `facts` | `knowledge/warm.lua` `load`, `tick` | `join/ticks` |
| `mods` | `core/kept.lua` `changed` | `migration/again` |
| `old` | `crew/engineer_migrate.lua` `migrate`; `production/goals_index.lua` `migrate`; `job/tasks.lua` `migrate` | `migration/load`, `migration/goals-chat` |
| `gone` | `core/gone.lua` `is`, `drop_keys`; `job/jobs.lua` `forget_missing` | `migration/gone` |
| `kit` | `crew/engineer_kit.lua` `give_kit` | `migration/load` |
| `on` | `events/events_ticks.lua` `due` | `reload/load`, `join/on-the-way` |

No case: `new`, `make`.

Every key of the save is listed in `core/kept.lua` with who writes it and what it belongs to. While loading, nothing in the save is written, so a player who joins computes the same as everybody else. `test join` compares the two.

## Something goes away

```mermaid
flowchart TD
  goes([Something goes away]):::start --> what{What?}:::ask
  what -->|an engineer| eng[Its things go into a chest, then its body]:::act
  what -->|a player| player[The player's engineers go, and the app's pairing]:::act
  what -->|a planet or a ship| surface[What was kept of that place goes]:::act
  what -->|a team, merged into another| team[Its records move to the other team]:::act
  eng --> owners
  player --> owners
  surface --> owners[Each module puts right what it left in the world]:::act
  owners --> keys([Every record about it is dropped]):::good
  team --> facts([What can be made is worked out again]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `goes`, `what`, `eng` | `crew/roster.lua` `remove`; `core/kept.lua` `forget_engineer` | `roster/remove`, `roster/hand-back` |
| `player` | `net/bridge_app.lua` `player_removed`; `core/kept.lua` `forget_player` | `roster/player-removed` |
| `surface` | `core/kept.lua` `forget_surface`; `crew/ship.lua` `forget_surface` | `roster/gone` |
| `team`, `facts` | `core/kept.lua` `merge_force`; `knowledge/world_cache.lua` `stale` | `roster/gone` |
| `owners`, `keys` | `core/kept.lua` `ask`, `all` | `roster/gone` |

## The app connects

```mermaid
flowchart TD
  start1([The app starts]):::start --> door{"Does the game answer, with the right password?"}:::ask
  door -->|no answer| wait[Says so and tries again]:::act
  wait --> door
  door -->|wrong password| stop([Stops and says what to correct]):::bad
  door -->|yes| mod{The mod there, of the same protocol?}:::ask
  mod -->|not there| wait
  mod -->|another protocol| stop
  mod -->|yes| paired{Paired with a player of this save?}:::ask
  paired -->|no| code[Shows a code; the player types it in the game]:::act
  code --> paired
  paired -->|yes| rounds[Twice a second: one AI for each engineer, its messages, its turns]:::act
  rounds --> change{What changed?}:::ask
  change -->|nothing| rounds
  change -->|"another save, an earlier moment of it, or paired again"| again[Forgets what was under way, and starts from there]:::act
  again --> rounds
  change -->|connection lost, or unpaired| back([Lets every engineer go and connects again]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `start1`, `door`, `wait` | `ai-engineer/src/session.rs` `run_until_fatal`, `connect` | `ai-engineer/src/session_tests.rs` `a_game_without_the_mod_is_said_once_and_played_in_once_it_has_it` |
| `stop` | `ai-engineer/src/session.rs` `connect`, `pair` | `ai-engineer/src/session_tests.rs` `a_wrong_rcon_password_ends_the_run_and_says_so`, `a_mod_of_another_protocol_ends_the_run_and_names_the_side_to_update` |
| `mod`, `paired`, `code` | `ai-engineer/src/session.rs` `pair`; `net/bridge.lua` `admit` | `ai-engineer/src/session_tests.rs` `an_unpaired_app_asks_for_a_code_renews_it_and_plays_once_paired` |
| `rounds` | `ai-engineer/src/supervisor.rs` `tick`; `ai-engineer/src/supervisor/roster.rs` `reconcile`, `spawn` | `ai-engineer/src/supervisor_tests/hosting_tests.rs` `two_engineers_each_get_their_own_scope_runner_and_files_and_take_turns_at_the_one_model_slot` |
| `change`, `again` | `ai-engineer/src/supervisor/models.rs` `follow`; `ai-engineer/src/supervisor/roster.rs` `drop_all_with` | `ai-engineer/src/supervisor_tests/hosting_tests.rs` `a_save_loaded_from_earlier_starts_every_cursor_again`, `a_new_pairing_lets_every_host_go_and_a_reply_that_comes_late_never_reaches_the_game` |
| `back` | `ai-engineer/src/session.rs` `let_go` | `ai-engineer/src/supervisor_tests/hosting_tests.rs` `a_lost_connection_is_the_sessions_to_handle_and_a_stale_pairing_ends_the_round` |

Each save keeps its own conversations, one file for each engineer, named after the save, the player and the engineer.
