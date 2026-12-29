# How the engineer works

What the AI engineer does with a request, and how it decides what to do next. Every arrow was read in the mod's code. The same paths for developers, with files and functions, are in [flows/](flows/README.md).

How to read the diagrams:

```mermaid
flowchart LR
  a([Something starts it]):::start --> b{A question}:::ask
  b -->|yes| c[It does something]:::act --> d([It worked]):::good
  b -->|no| e([It stops and tells you why]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

1. [The trip of a request](#1-the-trip-of-a-request)
2. [Getting you an item](#2-getting-you-an-item)
3. [What autopilot does next](#3-what-autopilot-does-next)
4. [A goal, from asked to measured](#4-a-goal-from-asked-to-measured)
5. [Machines on your main bus](#5-machines-on-your-main-bus)
6. [What interrupts what](#6-what-interrupts-what)
7. [Under attack](#7-under-attack)
8. [Death and coming back](#8-death-and-coming-back)
9. [Travel to another planet](#9-travel-to-another-planet)
10. [Who may ask for what](#10-who-may-ask-for-what)

## 1. The trip of a request

```mermaid
flowchart TD
  say([You write to the engineer]):::start --> stop{"Is it #quot;stop#quot;?"}:::ask
  stop -->|yes| halt([Job, queue, goals, crafts and autopilot stop at once]):::good
  stop -->|no| app[The app picks it up, about twice a second]:::act
  app --> model[The AI reads it with what the game says right now]:::act
  model --> use{Does it use a tool?}:::ask
  use -->|no| reply([You read its reply]):::good
  use -->|yes| may{Does the game accept it?}:::ask
  may -->|"no: the AI is told why"| model
  may -->|yes| long{What did it start?}:::ask
  long -->|"nothing: an answer at once"| model
  long -->|a job| job[The engineer works. The AI waits]:::act
  long -->|a goal| goal[The engineer works on it between jobs]:::act
  job -->|done or failed| model
  goal -->|done or blocked| model
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

A job is one piece of work, such as a trip or a build. A goal is an item it should keep producing (diagram 4). Autopilot is the engineer working on the base by itself (diagram 3).

The AI only chooses. The game checks each step and does the work, so a job goes on while the AI is quiet. What you write while the AI is answering joins that answer at its next step. What happens in the game meanwhile, such as a job that ends, waits until the answer is over.

With a model you pay for, or a coding tool such as Claude Code, the AI reacts by itself to at most 12 such things in a row. Then it says it paused and waits for a message from you. Autopilot lifts that limit.

## 2. Getting you an item

```mermaid
flowchart TD
  ask([You ask for an item]):::start --> pack{Enough in its pack?}:::ask
  pack -->|yes| give([It walks to you and hands it over]):::good
  pack -->|no| own[Takes from chests you gave it and from what it built nearby]:::act
  own --> set{Setting on: take from your team's production?}:::ask
  set -->|yes| base[Takes from other machines and chests, leaving a few behind]:::act
  set -->|no| rest{Still short? Can it make the rest?}:::ask
  base --> rest
  rest -->|"not short any more"| give
  rest -->|"no way to get it"| no([It says what is missing]):::bad
  rest -->|yes| big{Too much to dig by hand?}:::ask
  big -->|no| make[Digs, smelts and crafts]:::act
  make --> give
  big -->|yes| drills[Builds drills first. Your order waits for them]:::act
  drills -->|"drills are up"| own
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

Its own machines and the chests you gave it are always allowed. What your team built is not, unless the map setting "Take from the force's production" is on. "Too much" is more than 10 of an ore that a drill could dig, or an order over 50 with fewer than three drills on it.

Something only a plant, a farm, a recycler or another planet gives can come from a chest or machine that has it. If none does, the order ends at "says what is missing", and for another planet's item it asks you to bring it. Ask for a goal instead (diagram 4): farms and recyclers are built that way.

"Craft" is stricter: it fetches and smelts what the base has, but it never digs. It makes what it can and names what was short. Crafting and building may also walk to chests farther off when that is worth the trip.

## 3. What autopilot does next

```mermaid
flowchart TD
  idle([No job, and the AI has been quiet for 3 seconds]):::start --> keep[Machines you told it to keep filled]:::act
  keep --> fuel[Its machines low on fuel]:::act
  fuel --> safe[Turrets, ammo, rebuilding, repairs]:::auto
  safe --> tidy[A nearly full pack goes into storage]:::auto
  tidy --> mine[Your goals]:::act
  mine --> drills[Drills an order of yours waits for]:::act
  drills --> labs[Labs short of science packs]:::auto
  labs --> open[The starting base, step by step]:::auto
  open --> grow[Boilers, coal, power, ore lines, better furnaces]:::auto
  grow --> next[The next science pack, then research]:::auto
  next --> wait([Nothing to do: waits a moment and looks again]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
  classDef auto fill:#eeeeee,stroke:#777777,color:#111,stroke-dasharray:5 4
```

It goes down the list, does the first thing that needs doing, and then starts again at the top. Dashed boxes need autopilot on. The others also run with autopilot off, for your goals and orders. After a refuelling trip, the rest of the list gets a turn before the next one.

This is the list for a base begun on Nauvis. On a base already past its start, or on another planet, it chooses its next steps from what can be made there. Away from Nauvis it skips the two boxes after fuel, but it still loads its own turrets there: on every planet it does that between jobs, with autopilot on or off. Once there is a main bus, machines it fed by hand move onto it just before your goals. A step that fails three times is set aside, and it tells you. When a raid leaves its furnaces without coal, it first puts up a few drills that feed furnaces directly, to make the plates it rebuilds with.

## 4. A goal, from asked to measured

```mermaid
flowchart TD
  ask([You ask to automate an item]):::start --> plan[Plans recipes, machines and research]:::act
  plan --> can{Can it be made here?}:::ask
  can -->|no| block([Blocked: it tells you why]):::bad
  can -->|yes| tech[Gets power and does the research it still needs]:::act
  tech --> site{Is there room for the machines?}:::ask
  site -->|no| block
  site -->|yes| build[Gathers the parts and places the machines]:::act
  build --> feed[Feeds them, unless drills, belts or pipes do]:::act
  feed --> rate{Did they make 80% of the rate over five minutes?}:::ask
  rate -->|"not yet"| feed
  rate -->|yes| done([Done: it tells you the rate and keeps them running]):::good
  block -->|"later, by itself, once the reason may be gone"| plan
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

A goal is only done when its output has been measured. It is worked on between jobs, with autopilot on or off, and yours come before autopilot's own.

A blocked goal is looked at again every few minutes and after research, and goes on once what it lacked can be had. One without room looks again when something changes there; you can also name a place yourself. A goal whose job failed three times is picked up again after five minutes, up to three times. Two reasons always wait for you to say resume: an item that takes a trip to space, and a part that keeps disappearing.

Farms, drills on a patch and machines on your main bus are more careful: when blocked, they don't look for another place or plan by themselves. They go on when a missing part, or a farm's seed, can be had. Otherwise fix what they named and say resume.

## 5. Machines on your main bus

```mermaid
flowchart TD
  ask([You ask for an item]):::start --> ping{Did you ping a bus?}:::ask
  ping -->|yes| carry{Do its lines carry what the item takes?}:::ask
  ping -->|no| find{How many main buses near home?}:::ask
  find -->|one| carry
  find -->|none| usual([Built the usual way: diagram 4]):::good
  find -->|several| which([Asks you which one]):::bad
  carry -->|"no, bus not pinged"| usual
  carry -->|"no, bus pinged"| stop([Stops, and tells you what it needs]):::bad
  carry -->|yes| watch[Watches the lines for a game minute]:::act
  watch --> spare{Enough to spare, room and power?}:::ask
  spare -->|no| stop
  spare -->|yes| build[Builds the whole block by hand]:::act
  build -->|"a part is missing"| lack[Tells you which one, and waits for it]:::act
  lack -->|"it is there"| build
  build --> taps[Taps every line at once, as the last step]:::act
  taps --> done([Measures it, tells you the rate and what holds it back]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

Your lines stay whole until the block stands, because the taps go in last and together. The block is sized to what the lines had to spare. If a part is missing, it first builds everything it can without it.

With several buses it asks which one. Without a ping it only looks for a bus when it may take from your team's production; your ping is permission for that bus. Items a block can't make, such as those that need a fluid, are built the usual way.

## 6. What interrupts what

```mermaid
flowchart TD
  job([It is doing a job]):::start --> what{What comes in?}:::ask
  what -->|"a hit, an enemy close, lightning, a dry turret, bites on the base"| aside[Sets the job aside]:::act
  what -->|"machines your order waits for run low on fuel"| aside
  aside --> errand[Deals with that]:::act
  errand --> back([Goes on with the job]):::good
  what -->|"a new order"| swap([The old job ends, the new one starts]):::good
  what -->|"the next queued task"| whose{Whose job is it?}:::ask
  whose -->|yours| turn([The task waits its turn]):::good
  whose -->|"autopilot's or a goal's"| swap
  what -->|stop| stop([Everything ends. The queue pauses]):::bad
  what -->|"it dies"| dead([The job ends as failed: diagram 8]):::bad
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

A job set aside goes on from where it was, and the time away doesn't count against it. A fight it is already in is not cut by a hit, a dry turret or bites elsewhere, and a trip to another planet is not cut by bites on the base.

If a new order replaces a queued task, that task goes back to the front of the queue. Autopilot's own jobs are not resumed: it decides again. While it sits in a vehicle, only a hit on that vehicle can make it set the job aside. An order still waiting for its drills has to be stopped before another can start.

## 7. Under attack

```mermaid
flowchart TD
  hit([It is hit, or an enemy is close]):::start --> fit{Armed, healthy and not swarmed?}:::ask
  fit -->|no| flee[Falls back to a turret, home, or away from them]:::act
  fit -->|yes| fast{Are they faster than it?}:::ask
  fast -->|no| kite[Fights on the move]:::act
  fast -->|yes| near{Turrets near, or in its pack?}:::ask
  near -->|yes| guns[Fights beside them]:::act
  near -->|no| stand[Fights where it stands]:::act
  bite([Something of the base is bitten]):::start --> cover{Do loaded turrets stop it in 4 seconds?}:::ask
  cover -->|yes| leave([It leaves it to them]):::good
  cover -->|no| win{Is it near, healthy, and can it win?}:::ask
  win -->|no| told([You are told about the attack]):::bad
  win -->|yes| hunt[Goes there and clears them]:::act
  flee & kite & guns & stand & hunt --> back([Goes back to what it was doing]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

It shoots back with any loaded gun it has. It stops defending itself after three seconds with no enemy near, or after a minute at most.

It only leaves its job for the base within 100 tiles, with at least half its health and no nest at the spot. After you say stop, it doesn't go out to fight for the base until you ask for something again.

## 8. Death and coming back

```mermaid
flowchart TD
  die([It dies]):::start --> lost[Its job ends as failed]:::act
  lost --> online{Is its owner in the game?}:::ask
  online -->|no| off[Waits until they are]:::act
  off --> online
  online -->|yes| spot{Enemies near the starting area?}:::ask
  spot -->|no| home[Comes back there, with a basic kit]:::act
  spot -->|yes| away[Comes back beside a turret or out of their reach, with a basic kit]:::act
  home & away --> way{Is the way to its things safe?}:::ask
  way -->|yes| fetch[Fetches them, the most valuable first]:::act
  way -->|no| told[Tells you once, and looks again each minute]:::act
  fetch & told --> on([Goes on with your goals, autopilot, and an order that waited for drills]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

A job in progress is lost, and you are told it isn't done. A queued task goes back to the front of the queue, which pauses. An order that was still waiting for its drills is not lost: it builds them after it comes back, and then the order starts.

After you say stop, it leaves its things where they are until you ask for something again or switch autopilot on. What it keeps fed or replaces, mending and its walks to chests for its kit wait the same way. If it dies while stopped, it tells you that its things stay there and what sends it for them. It never walks into danger for them by itself. Tell it to if you want it to try; it still refuses a deadly way. Where lightning strikes and it has no rod, it waits for dawn.

## 9. Travel to another planet

```mermaid
flowchart TD
  ask([You ask it to go]):::start --> ready{Ship above this planet, rocket ready, and a chest for its pack?}:::ask
  ready -->|no| no([It says what is missing]):::bad
  ready -->|yes| pack[Leaves its pack in chests. Armor and guns stay on]:::act
  pack --> up[Rides the rocket to the ship]:::act
  up --> there{Is the ship at the planet?}:::ask
  there -->|"not yet"| wait[Waits inside the ship]:::act
  wait --> there
  there -->|yes| land{Is the landing place safe and free?}:::ask
  land -->|no| stay([Stays aboard and tells you]):::bad
  land -->|yes| down[Comes down on your landing pad, or at the starting area]:::act
  down --> on([Goes on with its goals on that planet]):::good
  classDef start fill:#cfe2ff,stroke:#2f6fd0,color:#111
  classDef ask fill:#fff3c4,stroke:#c79a00,color:#111
  classDef act fill:#eeeeee,stroke:#777777,color:#111
  classDef good fill:#cdeccd,stroke:#2e8b2e,color:#111
  classDef bad fill:#f8cfcf,stroke:#c03a3a,color:#111
```

It doesn't fly a ship by itself. It rides along, or, if you ask, sends the one ship you named as its own, which can also come to fetch it. It never unpauses a ship. On Lignumis no ship is needed: it can ride the mod's own one-way rocket.

The goals of the planet it left wait for its return. Back there, it first fetches the gear it left in the chests.

## 10. Who may ask for what

| | Its owner | A player allowed to use it | Anyone else |
|---|---|---|---|
| Ask for work, goals and trips; stop it | yes | yes, and the owner is told of stops and trips | no |
| Set its chests, places, vehicles, ship and standing orders | yes | yes, and the owner is told | no |
| Turn autopilot on, start a new chat, choose the model | yes | no | no |
| Rename, create, remove or lend an engineer | yes | no | no |
| Edit the queue and goals in the window | yes | no | no |
| Use cheats, if the map allows them | yes | no | no |

You are allowed if the owner lent you the engineer, or if the map setting lets you in: owner only, a list of names, or everyone. A name on the blocked list is kept out either way.

An order runs with the rights of whoever wrote it. If you and the owner write at the same moment, the AI answers both with your rights, not the owner's.
