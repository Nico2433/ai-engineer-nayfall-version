# A request, from the chat to the answer

| Starts here | Box |
|---|---|
| tool `observe` | `read` |
| tool `find` | `read` |
| tool `marks` | `read` |
| tool `recipes` | `read` |
| tool `items` | `read` |
| tool `inventory` | `read` |
| tool `plan` | `read` |
| tool `memory` | `note` |
| tool `remind_me` | `note` |
| tool `cheat_items` | `cheat` |
| tool `run_lua` | `cheat` |

## From the chat to the app

```mermaid
flowchart TD
  say([A player writes in the window or with /ai]):::start --> word{A word the mod answers itself?}:::ask
  word -->|"help, world, model, the roster's words"| self([Answered in the game, no AI]):::good
  word -->|no| who{Whose engineer, and may this player use it?}:::ask
  who -->|no| refuse([Refused, and the player is told]):::bad
  who -->|yes| kind{stop, or supply?}:::ask
  kind -->|stop| stop([Job, queue, goals, crafts and autopilot stop]):::good
  kind -->|supply| supply([The order at hand is pointed at a chest]):::good
  kind -->|no| own{"autopilot, clear, name?"}:::ask
  own -->|"yes, from its owner"| set([Done in the game]):::good
  own -->|"yes, from a guest"| refuse
  own -->|no| event[The message, with the pings beside it, goes on the engineer's event list]:::act
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `say` | `net/bridge_chat.lua` `player_says` | `players/ai` |
| `word`, `self` | `net/bridge_chat.lua` `player_says`, `help`; `net/bridge_models.lua` `model_said`; `crew/roster.lua` `command` | `players/world`, `roster/cap` |
| `who`, `refuse` | `core/access.lua` `may_use`, `may_talk`; `net/bridge_chat.lua` `player_says` | `roster/window-send`, `roster/blacklist`, `roster/clear` |
| `kind`, `stop` | `net/bridge_chat.lua` `stop_all` | `roster/guest`, `game/stop-said` |
| `supply` | `net/bridge_chat.lua` `supply_order`; `job/jobs_chests.lua` `direct_supply` | `order/directed` |
| `own`, `set` | `net/bridge_chat.lua` `set_keep_busy`, `clear`, `rename` | `roster/clear`, `game/cheats` |
| `event` | `net/bridge_chat.lua` `emit_message`, `push_message`; `crew/marks.lua` `annotate`; `core/event_queue.lua` `emit` | `game/pings`, `ids/overflow` |

Anyone who may use the engineer may stop it; the owner is told who did. The event list is bounded for each engineer: when something was dropped, the poll says so and the app starts again from what is left.

## From the event to the AI

```mermaid
flowchart TD
  poll([The app asks for news, about twice a second]):::start --> admit{Right protocol, save, pairing and engineer?}:::ask
  admit -->|no| no([Refused with the reason]):::bad
  admit -->|yes| bind[The turn gets the rights of who wrote; a guest beside the owner lowers them]:::act
  bind --> what{What came?}:::ask
  what -->|stop or a cleared chat| halt([The running turn ends; what was queued before it goes]):::good
  what -->|a message| busy{Is a turn running?}:::ask
  what -->|"an event: job, goal, attack..."| wake{Does it wake the AI?}:::ask
  wake -->|"no: research, corpse trips, a queued task starting or done, a craft done during a job"| ride([It rides along with the next turn]):::good
  wake -->|yes| free{Is a turn running?}:::ask
  free -->|yes| after[It waits for that turn to end]:::act
  after --> left
  free -->|no| left{"Turns left? (12 a message for a paid model or a coding CLI; no limit with autopilot or a free model)"}:::ask
  left -->|no| paused([It says once that it paused]):::bad
  left -->|yes| turn
  busy -->|yes| join[It joins at the turn's next step]:::act
  busy -->|no| turn[A turn starts: messages, events, the world's news, memory]:::act
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `poll` | `engineer-core/src/runner/tick.rs` `tick`, `round`, `look` | `ids/who-is-who` |
| `admit`, `no` | `net/bridge.lua` `admit`, `handle` | `ids/refusals` |
| `bind` | `core/access.lua` `bind_speaker`, `asking` | `game/cheats`, `roster/viewers` |
| `what`, `halt` | `engineer-core/src/runner/tick.rs` `round`; `engineer-core/src/runner.rs` `stop`, `apply_reset` | `engineer-core/tests/runner/turns.rs` `stop_aborts_the_running_turn`, `clearing_the_chat_stops_the_turn_and_starts_a_new_conversation` |
| `wake`, `ride` | `engineer-core/src/runner/tick.rs` `round`; `engineer-core/src/runner/events.rs` `describe_event` | `engineer-core/tests/runner/turns.rs` `finished_research_waits_for_the_next_turn_the_owner_dying_wakes_the_engineer`; `engineer-core/tests/runner/busy.rs` `the_mods_own_corpse_trips_dont_wake_the_ai_they_ride_along_with_the_next_turn` |
| `free`, `after`, `left`, `paused` | `engineer-core/src/runner/tick.rs` `round`; `engineer-core/src/agent.rs` `metered` | `engineer-core/tests/runner/turns.rs` `job_events_wake_the_ai_but_only_a_limited_number_of_times_per_owner_message`; `engineer-core/tests/runner/busy.rs` `keep_busy_mode_automatic_turns_arent_limited` |
| `busy`, `join` | `engineer-core/src/runner/turn.rs` `take_messages` | `engineer-core/tests/guest_cheats.rs` `a_message_arriving_during_a_turn_counts` |
| `turn` | `engineer-core/src/runner/turn.rs` `start_turn`, `run_turn_task` | `game-agent/world`, `game-agent/wake` |

An autopilot with nothing left to do also wakes a capable model now and then (the same `round`); a small local model is never woken for that.

## A tool call

```mermaid
flowchart TD
  call([The AI calls a tool]):::start --> app{Does the app let it through?}:::ask
  app -->|"no: a call that just failed, a greeting, a cheat a guest is behind"| back([The reason goes back to the AI]):::bad
  app -->|yes| there{Is the engineer in the world?}:::ask
  there -->|"no, and it isn't stop"| back
  there -->|yes| aboard{On a ship, and the tool needs ground?}:::ask
  aboard -->|yes| back
  aboard -->|no| order{Its order waits for drills or fuel, and the tool needs its hands?}:::ask
  order -->|yes| back
  order -->|no| args[Arguments read, natural names understood, numbers kept in range]:::act
  args --> attack{A far trip while the base is attacked, without force?}:::ask
  attack -->|yes| back
  attack -->|no| what{What does it do?}:::ask
  what -->|it tells| read([The answer goes back at once]):::good
  what -->|it notes something| note[Memory, a mark, a reminder]:::act
  what -->|it cheats| cheat{Cheats on in the map and the app, and the owner asks?}:::ask
  what -->|it works| job([A job starts and the AI's turn ends]):::good
  note --> read
  cheat -->|no| back
  cheat -->|yes| read
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

| Box | Code | Case |
|---|---|---|
| `call` | `engineer-core/src/agent/run.rs` `api_turn`; `engineer-core/src/agent/cli_turn.rs` `cli_turn` | `engineer-core/tests/agent/turns.rs` `a_turn_runs_tools_speaks_progress_and_final_text_and_keeps_history_append_only` |
| `app` | `engineer-core/src/runner/turn.rs` `tool`; `engineer-core/src/agent/guards.rs` `refused`, `refused_take_all` | `engineer-core/tests/agent/turns.rs` `any_call_that_failed_isnt_run_again_in_the_same_turn`; `engineer-core/tests/runner/turns.rs` `a_greeting_starts_no_work_in_the_queue_or_as_a_goal`; `engineer-core/tests/guest_cheats.rs` `a_turn_with_a_guests_words_beside_the_owners_takes_no_cheat` |
| `there` | `tool/tools.lua` `dispatch`; `crew/engineer_body.lua` `require` | `game/respawn`, `game/stop-dead` |
| `aboard` | `tool/tools.lua` `dispatch`; `core/where.lua` `aboard` | `travel` |
| `order` | `tool/tools.lua` `dispatch` | `game/orders` |
| `args` | `tool/tool_args.lua` `check`; `core/names.lua` `natural_name` | `game/args`, `game/names` |
| `attack` | `combat/defense_attack.lua` `attack_refusal` | `defense/artyhold` |
| `what`, `read` | `tool/tools.lua` `run`; `tool/tools_observe.lua` `tools.observe`, `tools.find`, `tools.marks`, `tools.inventory`; `tool/tools_recipes.lua` `tools.recipes`, `tools.items`; `tool/tools_research.lua` `tools.plan` | `game/observe`, `game/find`, `game/marks-tags`, `game/recipes`, `game/items`, `game/inventory`, `game/plan` |
| `note` | `tool/tools_observe.lua` `tools.memory`, `tools.marks`; `tool/tools_action.lua` `tools.remind_me` | `memory/tool`, `game/marks-put`, `game/reminder` |
| `cheat` | `tool/tools_cheat.lua` `require_cheats`, `tools.cheat_items`, `tools.run_lua` | `game/cheats` |
| `job` | `tool/tools.lua` `say_started`; `engineer-core/src/tools.rs` `started_job` | `game/started` |
| `back` | `net/bridge.lua` `handle`; `core/util.lua` `fail` | `game-agent/tool-error` |

A message that comes as a tool answers is read at the turn's next step. The end of a job, a goal, an attack or a death comes back as an event: see the diagram above, and [jobs](jobs.md).
