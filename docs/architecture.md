# Architecture

The owner's design (2026-12-26). It is where the mod is going, not a description of all of it: what stands today is under [Where it stands](#where-it-stands). New code follows it, what exists moves [one engine at a time](#moving-to-it).

```
Who asks        a player · the AI · autopilot · danger
    ↓
Procedure       the steps, in order
    ↓
Action          one request: what, for whom and what for
    ↓
Engine          decides by rules, permissions, queues and priorities
    ↓           (reads Knowledge)
The game        touched by the engine alone
```

## The layers

| Layer | It does | It never does |
|---|---|---|
| **Engine** | Decides, keeps the queue, and is the only one that touches the game for its resource | Ask who called to make an exception; be decided for by someone else |
| **Action** | Asks one engine for one thing: place this, craft that, take from there | Choose between two ways; read what an engine decides by; write to the game |
| **Procedure** | Puts actions in order: a siege, an ore line, rearming. Says which step is next | Decide what an engine decides; touch the game; keep something held when it stops |
| **Knowledge** | Says what is there, what reaches, what a mod allows | Decide, or change anything |

Requests go down only. An answer comes back up; a lower layer never calls a higher one.

## The rules

1. **An engine works out, then does.** The part that decides takes facts and returns an answer without changing the game, so a case can try a decision without playing a game. The part that does it follows the answer. Both are the one engine ([the engine rule](decisions.md#what-the-engineer-is)).
2. **One owner for each resource**: the engineer's body, its weapon, the items, the ground, each machine. When two engines need the same one, its owner decides between them, by an order written there.
3. **Every request says who and what for**: a player, the AI, autopilot or its own defense, and the purpose. The priority comes from that, never from who calls first or writes last.
4. **An engine answers in one of four ways**, and the layers above pass it on as it is:

   | Answer | It carries |
   |---|---|
   | done | what changed |
   | under way | what is being done |
   | wait | for what, and until when at most |
   | no | why, and what would make it possible |

5. **A procedure can be paused, taken up again and canceled.** What it has got to is in `storage`. When it stops, for whatever reason, it gives back what it held or changed: a machine switched off, a gun, reserved items, reserved ground.
6. **Knowledge is shared.** A fact has one place, and every engine sees the same one. What only one mod does is read in its [compat pack](decisions.md#what-the-engineer-is) and comes out as a plain fact ("nothing of ours stands within 50 tiles of a nest"), without the mod's name.

## What doesn't take the whole way

- **Danger goes straight to the engine.** An event of the game (a hit, a death, a building lost) needs no procedure: the engine that owns the matter hears it, and may cut what is being done.
- **A simple thing is an action and its engine.** No procedure of a single step, no file that only passes a call on. A layer has to earn its place.

## Where it stands

| Layer | Today |
|---|---|
| Engine | There: who has the engineer (`job/jobs_break`), hand crafts (`crew/crafts`), machines switched off (`production/machine_off`), whether something can be built (`core/util` `can_build`). Half there: where an item is had (`production/supply`), walking and driving, the fights |
| Action | The job kinds (`job/kind_*`) and the tools. Many still choose and write to the game themselves |
| Procedure | Goals (`production/goals*`), autopilot's plans (`auto/`), `clear` and `arm` (`combat/`). They still decide much of what an engine should |
| Knowledge | `knowledge/`, `core/proto`, `core/enemies`, `production/index`, `compat/` |

What is still outside an engine is counted, not guessed: the lists of [`check`](../CLAUDE.md#what-check-refuses-outside-the-owner) (`changes.txt`, `beside.txt`, `engines.txt`, `engines_several.txt`) name each file, and may only shrink.

## Moving to it

- **0.3.0:** written down. What is built new follows it, the turrets sized to the attack first (`combat/guards`).
- **After it, one engine at a time**, each with its cases before and after, and no change a player didn't ask for. The order is in the [roadmap](roadmap.md#next), starting with where an item is had. Not all at once: that would break what works.
- An engine has moved when its row in `check`'s lists is empty, its answers are the four above, and its decisions have cases that need no game played out.
- Folders stay as they are. They say what a file is about; the file's header says its layer where it isn't plain.
