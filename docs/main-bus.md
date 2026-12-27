# Main bus: the owner's design

Studied on 2026-12-22 on copies of the owner's game (Krastorio 2, basic belts, `assembling-machine-1`): the bus that runs, and two examples the owner left as ghosts. It is a **classic main bus**: lines that carry, and a block for each product that hangs from them. It is not a modular design in the owner's sense (a block that grows by repeating itself). Rates were worked out from the prototypes; those marked *measured* were checked on a copy.

## Lines

- Each smelter block is two rows of 12 stone furnaces around a shared output belt: 24 x 0.3125 = 7.5 plates a second, half of what a basic belt carries (15, 7.5 on each lane; checked in their game). The two blocks give one iron line and one copper line.
- One item on each line, both lanes. The space between lines depends on the size of the bus:

| Bus | Layout | How a line is taken out |
|---|---|---|
| Small (this one: 2 lines) | No gap, blocks on one side | The lines in front go underground |
| Large | One line, then 2 free tiles | The branch goes underground |
| Massive | 4 belts of the same item, then 2 free tiles | The branch goes underground |

- Nothing is rebalanced after a branch: a branch that is full backs up, and the splitter sends everything on.

## Taking a line out

A splitter on the line, its second half beside it, and a belt that turns away from there.

- **With 2 free tiles between lines**: the splitter's second half and the branch's entrances and exits all fit in the gaps. The branch dives in one gap and comes out in the next, line after line, to either side of the bus. No line is ever touched beyond its splitter, so any line can go to either side at any time. A basic underground (reach 5) passes under two single lines at once, or under one group of four belts, which is why the massive bus has groups of four.
- **With no gap, the line next to the blocks**: the second half lies on free ground. Three tiles.
- **With no gap, a line behind others**: the second half would lie on its neighbour. Every line between it and the blocks goes underground for four tiles (entrance one tile before the splitter, exit one tile after the branch), and the branch runs over them. It works for any number of lines, but each branch interrupts all the lines in front.
- **From a group of four belts**: take out as many of the four as the production needs, by its rate. Where belts join or leave unevenly, a balancer made of splitters evens the group out afterwards. The owner has blueprints for these. An output of a splitter that isn't wanted is shut by setting its filter to an item that never comes.
  - The owner's book has 37 of them, 2 to 8 belts in and out (none takes 7 in, and a few reductions are missing, such as 4 to 2). They are drawn with express belts, but no underground in them is longer than 5, so all work with basic belts too: only the belt tier has to be swapped when placing. The 4 to 4 one is 4 wide and 10 long, so it fits in a group without using the gaps. None uses filters or priorities.
- **Before joining the bus**: a splitter on the feeder, and the branch dives under the lines. Limited by the underground's reach (four lines with the basic one).
- **Without a branch**: a long-handed inserter reaches the second line over the first (1.2 items a second). Good for a machine that needs little; only the two nearest lines.

## Red science block

Target 1.25 packs a second: 10 science machines (20 s for 5, speed 0.5).

| Machine | Makes a second | Needed | Used |
|---|---|---|---|
| 1 tech card | 1.25 | 1.25 | 100% |
| 1 automation core | 0.5 | 0.25 | 50% |
| 1 gear wheel | 1 | 0.5 | 50% |
| 1 iron stick | 2 | 0.5 | 25% |
| 1 copper cable | 2 | 0.5 | 25% |

It takes 1.25 iron and 1 copper a second: the iron of one smelter block feeds six of them, and the belt could carry twice that.

- The first makers stand at the bus and take from it with long-handed inserters; what they make goes straight into the next machine (sticks and gears into the core, cable into the card), with no belt.
- One belt runs down the middle with a part on each lane: cards on one, cores on the other. Science machines stand on both sides, each with one inserter for both parts.
- Packs leave by the outer sides on two belts that join below, one side on each lane. The lab belt then carries red on one lane and green on the other.
- Inserters are paired in the row between two machines, so one small pole serves four machines.
- It is sized once, by the ratios (the owner works them out with the Rate Calculator mod). It has no room to grow past ten science machines, since the card machine is full. More production comes from better machines, inserters and modules in the same places, or from a second block further along the bus.

**Its limit is one inserter.** All cards leave through a single basic inserter (0.83 a second), so the block gives 0.83 packs instead of 1.25 (*measured*: 0.83 cards a second). A fast inserter there gives 1.25 (*measured*), and so does a second basic one beside it (1.21, *measured*). No other inserter limits it.

## Rules for the planner

1. Work out the machine counts, then check every inserter: items a second through it against what it moves. One that falls short gets a faster one, or a second beside it.
2. Read a standing bus before building one: parallel belts of the same direction, the item of each, the side that is free (or the one the player names by the compass: a bus has two, across its flow), what is left on each line.
3. Tap it as above, by the space between its lines and the line's depth. Never cut a line: the belts that go underground are put back in the same step.
4. Size a block by the machine that is at 100%, and refuse a rate the line can't carry, saying how much is left.
5. Prefer direct insertion, then a belt with one part on each lane, then a belt for each part.
6. To make more later, in this order: better machines, inserters and modules in the same places; then another block beside it. Nothing standing is moved.
7. A new bus: no gap up to two lines, 2 free tiles from three on, and groups of up to four belts when an item needs more than one.

How a production block is worked out and hung from a bus: [plans/bus-blocks.md](plans/bus-blocks.md).
