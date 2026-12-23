# Main bus: the owner's design

Studied on 2026-12-22 on a copy of the owner's game (Krastorio 2, basic belts, `assembling-machine-1`). It is the model for the next version's production: lines that carry, modules that hang from them. Rates below were worked out from the prototypes, and those marked *measured* were checked on the copy.

## Lines

- Each smelter block is two rows of 12 stone furnaces around a shared output belt: 24 x 0.3125 = 7.5 plates a second, one full basic belt. The two blocks give one iron line and one copper line.
- The lines run side by side with **no gap**, one item each, both lanes. Modules hang on one side only, so the bus can grow on the other side and in length.
- Nothing is rebalanced after a branch: a branch that is full backs up, and the splitter sends everything on.

## Taking a line out

A splitter on the line, its second half towards the modules, and a belt that turns down from it.

- **The line next to the modules**: the second half lies on free ground. Three tiles.
- **A line behind others**: the second half would lie on its neighbour. Every line between it and the modules goes underground for four tiles (entrance one tile before the splitter, exit one tile after the branch), and the branch runs over them on the surface. The buried stretch is two tiles whatever the number of lines, so it works for any bus with the shortest underground belt and needs no gaps between lines.
- **Before joining the bus**: a splitter on the feeder, and the branch dives under the lines. Limited by the underground's reach (four lines with the basic one).
- **Without a branch**: a long-handed inserter reaches the second line over the first (1.2 items a second). Good for a machine that needs little; only the two nearest lines.

## Red science module

Target 1.25 packs a second: 10 science machines (20 s for 5, speed 0.5).

| Machine | Makes a second | Needed | Used |
|---|---|---|---|
| 1 tech card | 1.25 | 1.25 | 100% |
| 1 automation core | 0.5 | 0.25 | 50% |
| 1 gear wheel | 1 | 0.5 | 50% |
| 1 iron stick | 2 | 0.5 | 25% |
| 1 copper cable | 2 | 0.5 | 25% |

It takes 1.25 iron and 1 copper a second: a full line of iron feeds six of them.

- The first makers stand at the bus and take from it with long-handed inserters; what they make goes straight into the next machine (sticks and gears into the core, cable into the card), with no belt.
- One belt runs down the middle with a part on each lane: cards on one, cores on the other. Science machines stand on both sides, each with one inserter for both parts.
- Packs leave by the outer sides on two belts that join below, one side on each lane. The lab belt then carries red on one lane and green on the other.
- Inserters are paired in the row between two machines, so one small pole serves four machines.
- It grows downwards, two machines at a time, up to ten for each card machine.

**Its limit is one inserter.** All cards leave through a single basic inserter (0.83 a second), so the module gives 0.83 packs instead of 1.25 (*measured*: 0.83 cards a second). A fast inserter there gives 1.25 (*measured*), and so does a second basic one beside it (1.21, *measured*). No other inserter limits it.

## Rules for the planner

1. Work out the machine counts, then check every inserter: items a second through it against what it moves. One that falls short gets a faster one, or a second beside it.
2. Read a standing bus before building one: parallel belts of the same direction, the item of each, the side that is free, what is left on each line.
3. Tap it as above, chosen by the line's depth. Never cut a line: the belts that go underground are put back in the same step.
4. Size a module by the machine that is at 100%, and refuse a rate the line can't carry, saying how much is left.
5. Prefer direct insertion, then a belt with one part on each lane, then a belt for each part.
6. A module can be made longer later without moving anything.
