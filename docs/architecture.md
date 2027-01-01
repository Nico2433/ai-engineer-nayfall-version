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

## Data decides, words only tell

A reason is a code and its facts (names, numbers, positions; never a piece of a sentence; a nested reason as `because`),
plain saveable data. Its sentence is made from them in the last place, by the template in `mod/scripts/words/`. Nothing
decides by reading a sentence. `check`'s "data decides, words only tell" counts what doesn't yet (`rust/crates/xtask/reasons.txt`).

## The layers

| Layer | It does | It never does |
|---|---|---|
| **Engine** | Decides, keeps the queue, and is the only one that touches the game for its resource | Ask who called to make an exception; be decided for by someone else; anything outside its one matter |
| **Action** | Asks one engine for one thing: place this, craft that, take from there | Choose between two ways; read what an engine decides by; write to the game |
| **Procedure** | Puts actions in order: a siege, an ore line, rearming. Says which step is next | Decide what an engine decides; touch the game; keep something held when it stops |
| **Knowledge** | Says what is there, what reaches, what a mod allows | Change, start or tell anything. A choice worked out from facts alone, the same for whoever asks, may live here |

Requests go down only. An answer comes back up; a lower layer never calls a higher one.

## The rules

1. **An engine works out, then does.** The part that decides takes facts and returns an answer without changing the game, so a case can try a decision without playing a game. The part that does it follows the answer. Both are the one engine ([the engine rule](decisions.md#what-the-engineer-is)).
2. **One owner for each resource**: the engineer's body, its weapon, the items, the ground, each machine. When two engines need the same one, its owner decides between them, by an order written there.
3. **Every request says who and what for**: a player, the AI, autopilot or its own defense, and the purpose. The priority comes from that, never from who calls first or writes last.
4. **An engine answers in one of four ways**, and the layers above pass it on as it is:

   | Answer | It carries |
   |---|---|
   | done | what changed, or what was asked (a list of gear, where something is) |
   | under way | what is being done |
   | wait | for what, and until when at most |
   | no | why, and what would make it possible |

5. **A procedure can be paused, taken up again and canceled.** What it has got to is in `storage`. When it stops, for whatever reason, it gives back what it held or changed: a machine switched off, a gun, reserved items, reserved ground.
6. **Knowledge is shared.** A fact has one place, and every engine sees the same one. What only one mod does is read in its [compat pack](decisions.md#what-the-engineer-is) and comes out as a plain fact ("nothing of ours stands within 50 tiles of a nest"), without the mod's name.
7. **Engines don't talk to each other** (owner). Actions talk to engines, and procedures are made of actions. When one engine's answer calls for another's work ("four are to be crafted", "they're in the chest at 12,40"), it only says so, and the procedure's next action asks the other engine. What an engine needs to know of another's matter it reads in Knowledge.
8. **A procedure may use another.** What several need is written once: getting items is one procedure, used to arm, build, repair and fight.
9. **An engine does its own matter and nothing more** (owner, 2026-12-27: single responsibility). It has one reason to change, and its matter stands in one sentence at the top of its file. An "and" in that sentence is a hint to look, not the test.
   - What it lacks to answer it says in its answer. It doesn't fetch it, walk there, craft it, put the job off or tell the player: those are other engines' and the procedure's. When danger or a clock started it and nobody asked, it says what happened itself, once. Whether a fight's bites are said is `crew/deaths`'; what the window has said carries `told_owner`.
   - It may ask another for a fact (is he an enemy, can this be built). It may not ask another engine to act, nor read its private marks.
   - An engine's clock runs its own matter alone.
   - It keeps in `storage` only what its own matter needs, and writes nobody else's.
   - Deciding and doing for one resource are one matter (rule 1). Two questions that change for different reasons are two engines, even when the same procedure asks both. What does several things in order (getting out of a box, sitting out a storm, a sally) is a procedure and says so in its header.
   - The other way round too: one matter isn't cut in pieces that only call each other. An engine in several files is still one, with one place that has the last word.

## An example: arming

"Arm yourself, we're going for the nest to the east." The figures are made up.

```
WHO ASKS   a player (the AI, autopilot and danger come in the same way)
│
PROCEDURE  arm (for: attack a nest · asked by: a player)
├─ 1. action: ask for the turn
│     └─ engine TURN        does it go before what is being done?
│                           → done: the iron goal is paused
├─ 2. action: choose the gear
│     └─ engine GEAR        reads the enemies, the weapons, what is worn
│                           → done: armor, 10 magazines, 6 turrets
├─ 3. PROCEDURE  obtain (the one everybody uses)
│     ├─ action: where from
│     │   └─ engine SUPPLY  gear chests → own → given → the base's
│     │                     → armor and 6 magazines: chest A; 4 to craft
│     │                     → 4 turrets: chest B; 2: no, there are no gears
│     ├─ action: craft 4
│     │   └─ engine CRAFTS  → under way
│     ├─ action: go to chest A
│     │   └─ engine MOVEMENT  on foot or driving, is it safe → done
│     ├─ action: take
│     │   └─ engine SUPPLY  → done
│     └─ (the same with chest B)
├─ 4. action: wear
│     └─ engine GEAR        armor, grid, gun and ammo → done
├─ 5. action: store the spare
│     └─ engine SUPPLY      → done: into the gear chest
└─ 6. gives the turn back and answers: "Ready. Two turrets short: there are no gears."
```

- The procedure holds the order and nothing else: it doesn't know why a chest was chosen, or whether the way is walked or driven.
- **Attacked in step 3:** the hit goes to the turn's engine, which pauses `arm` and gives the turn to the defense. `arm` goes on from the same step, or gives back what it had reserved if it's canceled.
- **A "no" doesn't end it by itself:** the procedure says which steps it can do without (two turrets short) and which it can't (no gun at all).

## What doesn't take the whole way

- **Danger goes straight to the engine.** An event of the game (a hit, a death, a building lost) needs no procedure: the engine that owns the matter hears it, and may cut what is being done.
- **A simple thing is an action and its engine.** No procedure of a single step, no file that only passes a call on. A layer has to earn its place.

## Where it stands

As of 0.3.0. An engine here **evaluates** (says how things are), **decides** (says what is done) or **acts** (touches the game).

| Matter | Engine | What it does today |
|---|---|---|
| Who has the engineer | `job/jobs_break` | decides |
| Where an item is had, how much, wait, make or go | `job/supply` | decides. `job/base_supply` says whether it may take from a building, and takes |
| Hand crafting | `crew/crafts` | decides the queue and crafts |
| What a machine is fed | `job/feed` | decides and puts it in |
| Machines switched off | `production/machine_off` | decides and switches |
| The research the engineer queues by itself | `production/research_own` | decides and queues. A research that was asked for is queued by its tool |
| Whose ground a spot is | `job/ground` | evaluates |
| Putting a building down | `job/build_site`, `job/put_down` | act. Whether it can stand is `core/util`'s `can_build` |
| Moving | `crew/motion`, `job/jobs_walking` | motion acts: every step, pedal and path request. The walking job judges a walk on its way and turns it back |
| Danger | `knowledge/danger`, `knowledge/calm`, `knowledge/refuge` | danger evaluates a spot; calm evaluates a way and also decides who goes; refuge says where to run |
| Who may talk to the engineer or use it, who is an enemy | `core/access`, `core/enemies` | decide |
| Which ammo and turret | `knowledge/arms` (values: `knowledge/threat`) | decides |
| What is fired at, with which gun | `crew/shot`; `crew/engineer_reflex` | shot decides; the reflex holds the trigger and the gun in hand. Beside who it follows as they attack (`knowledge/struck` says whom and what), shot keeps the priority gun for their nests and worms |
| Which guns are carried, with which rounds | `combat/gear`, `combat/wear` | gear decides; wear puts it on |
| Whether a fight on foot is won, how many turrets it takes | `combat/match`, `combat/turret_need` | evaluate |
| How a clear takes a nest, and whether it may die there | `combat/clear_estimate` | evaluates and decides. Where a siege stands and leaps to is `combat/clear_siege_spot`'s and `clear_siege_leap`'s |
| Who sees to an attack, with how many turrets | `combat/guards` | decides; keep-busy makes the trip (`auto/autopilot_defend`) |
| Getting away | `combat/defense_reaction` | decides and acts. While it helps who it follows it leaves early only for what can bite it, and puts no turrets down before a hit. A siege steps out of a reach and off fire by itself (`combat/clear_siege`) |
| Turrets' rounds, damaged buildings | `combat/defense_upkeep`, `combat/mend` | decide and act |

| Layer | Today |
|---|---|
| Action | The job kinds (`job/kind_*`) and the tools. Few still write to the game. Four kinds still choose how an item is had (`insert`, `give`, `place`, `ghosts`), and `goal`'s resume chooses how a goal goes on |
| Procedure | Goals (`production/goals*`), autopilot's plans (`auto/`), `clear` and `arm` (`combat/`). Several still work out for themselves whether a thing can be had, and keep-busy's state is read and written outside `auto/` |
| Knowledge | `knowledge/`, `core/proto`, `core/enemies`, `compat/`. `knowledge/calm` decides, `knowledge/milestones` chooses keep-busy's next goal, and `knowledge/parts` and `knowledge/arms` still write to the game |

What is not split yet is listed in the roadmap, [first after 0.3.0](roadmap.md#next). Questions that keep two answers are in [decisions](decisions.md#two-answers-that-stay).

What is still outside an engine is counted, not guessed: the lists of [`check`](../CLAUDE.md#what-check-refuses-outside-the-owner) (`changes.txt`, `beside.txt`, `engines.txt`, `engines_several.txt`) name each file with its reason, and may only shrink.

## Moving to it

- **One designs, another builds, the first evaluates** (owner). Each engine or procedure starts as a written design: what it decides or orders, its steps, the four answers, what it gives back when it stops, the cases that prove it. Whoever builds it says where they left the design and why. The designer then reads the code against it, and only then is it joined. A small mend with its failing case needs none of this.
- **0.2.80:** written down. What is built new follows it, the turrets sized to the attack first (`combat/guards`).
- **0.3.0 is this move and nothing else** (owner, 2026-12-27), one procedure at a time, each with its cases before and after, and no change a player didn't ask for. Not all at once: that would break what works. For each:
  1. **Go down level by level** and write what it does today: the steps, what each asks for, what it decides by itself, what it writes to the game, down to the last function. Until that is clear, nothing is designed.
  2. **Design it**: its steps as actions, the engine each one asks, what moves into those engines, the answers, how it stops.
  3. **Build it** by the design, by someone else.
  4. **The designer evaluates it**, then it is joined.
- The engines move with the procedures that ask them: a step's decision goes into its engine when that step is done. Getting an item came first, because nearly every other procedure uses it. What 0.3.0 left is in the [roadmap](roadmap.md#next).
- An engine has moved when its row in `check`'s lists is empty, nothing in it is outside its one matter, its answers are the four above, and its decisions have cases that need no game played out.
- **0.3.0 is done when** (owner, 2026-12-27: it is the last restructuring; 0.2.80 was meant to be it and still had repeated code and several places deciding the same thing):
  1. every question with two answers found level by level has one, or stands [written down](decisions.md#two-answers-that-stay) with why both stay;
  2. no line of `check`'s lists waits for a step: what is left says "stays, because";
  3. somebody who designed and built none of it goes through the whole mod looking for a second decider or a copied rule, and what is found is mended before the release.
- **After it**, a new feature names in its design the engine that decides each of its questions. A question that has an engine becomes a rule of that engine, never a second place; one that has none gets its engine first. A mend that needs a second place is a sign that the engine lacks a fact or a rule.
- Folders stay as they are. They say what a file is about; the file's header says its layer where it isn't plain.
