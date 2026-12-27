# Whose request is this

Planned, not built (owner, 2026-12-24). Who is asking is worked out on two sides, by the mod (`access.bind_speaker`) and by the app (the message labels), instead of travelling with the request. That leaves three holes, all needing a guest the owner has let in:

- a guest's job outlives the turn: once the owner writes, the turn after the job goes on with the guest's request and the owner's rights;
- a save loaded while the app still holds a guest's message may not have that guest bound (`runner/tick.rs` `guest_waits`);
- in a mixed batch the app gives the owner's words priority while the mod binds the guest ([protocol 8](../protocol-8.md#who-is-asking)).

In 0.2.80 the app checks `guest_wrote` and `guest_unanswered` in `runner/turn.rs`. Once a guest has written in a conversation, cheats require the owner's own words in the turn and no unanswered guest message. This guard covers cheats, not the other rights that follow the mod's binding.

## Design

- **One owner of the question:** `core/access.lua`: `asking`, `as(rec, asker, fn)` and `stamp(rec)`.
- **Poll:** each item carries `asker`. The app keeps it with queued messages and events, in its saved state and in the conversation file.
- **Tool call:** the app sends `asker` from one place (the hook in `runner/turn.rs`), never from the model's arguments. The mod runs the call as that asker and checks their access again, as queued tasks do today.
- **One turn, one asker:** the owner's messages go first. A different asker's message waits instead of joining the running turn, which removes the mismatch.
- **What remembers the asker:** jobs and their follow-on jobs, waiting orders, crafts, reminders and goals (tasks already do). `emit` stamps events from that context, so the emit sites don't each change.
- **Events nobody asked for** (attacks, research) count as the owner's, unless a guest's request is unfinished.

Older sides, protocol 8 staying:

- **Older app:** it sends no `asker`, so the mod keeps today's `bind_speaker`, holes included.
- **Older mod:** items have no `asker`, so the app reads the message labels.
- **Older save:** a job or goal without an asker behaves as today. A held guest message keeps its asker in the app, whatever the save says.

## Cases that prove it

- A guest's job, then the owner writes: the turn after the job has the guest's rights, and its note the guest's name.
- An older save loaded while a guest's message is held.
- Owner and guest messages queued together give two turns.
- A guest's reminder, task or goal news starts a guest's turn.
- A guest who lost access counts as lapsed.
- An older app behaves as today.

Size: about 10 mod files, 12 app files, 5 test files and this and the protocol page.

## Risks

- A job type or event that misses the stamp silently counts as the owner's, so a test has to list them all.
- More turns, so more model cost.
- The owner waits behind a guest's running turn (Stop still works).

## Solved by neither

The conversation is shared: in the owner's own turn the model can still pick up a guest's earlier words and act on them with the owner's rights.
