# Blocks on a bus: design

The owner's request (2026-12-22): "automate green science from this main bus [mark]". In 0.2.80 a player can request a block on a standing bus. Keep-busy choosing such blocks by itself is switched off. See [coverage](../coverage.md#goals-and-production) for the cases and [main-bus.md](../main-bus.md) for the owner's bus and measured red science block. The design below also covers work not yet built.

Two things are judged when their pass is done: the default rate (fill the bottleneck, at most 24 machines) builds far more than today's 0.25 a second, and the arrangement search of section 3 was only found by hand for two recipes.

## The decision

The proposed layout for every goal is a **block**: a spine of one or two belts running away from the bus, a column of machines on each side, and the product on outer belts. The owner's science rows are this with one belt.

- **Shared rules:** `goals_graph`/`goals_rank` (recipes and steps), `core/frame.lua` (facings), `job/build_site.lua` (building), `claims.keep_out` and `goals.reservation` (ground).
- **Replaced, in passes:** `bus.lua` slots and risers, `cells_sites.on_bus`/`science_lane`, `cells_upkeep.move_to_bus`, then `cells_geometry.column/arrange/settle`.
- **Left alone:** `fluid_line_*`, `farm_*`, `outpost_*`, `belt_line`/`lines`, `cells_labs`, `cells_feed` (it skips blocks fed by belt).

The aim is to retire the second planner. With no bus, a feed chest and inserter would replace the taps at the spine's head. A later bus could then replace the chest with taps instead of moving the machines. For now `cells_upkeep.move_to_bus` still picks up and rebuilds machines.

## The owner's block, judged

**Keep:**
- Direct insertion between single machines.
- One belt with a part on each lane, and one inserter taking both parts.
- Inserters paired around a pole.
- Sizing by the machine at 100%.
- Taps that rebalance nothing.

**Improve:**
- **No edge is checked.** The card inserter moves 0.83/s against 1.25/s needed. Section 7 catches this class before building.
- **The head takes straight from the bus lines with long-handed inserters.** That only works for the two nearest lines and ties the head to the bus edge. Inputs should come by taps onto the spine.
- **It uses three belts** (two feed belts and the middle one) where a segmented spine does it with one column of belts.
- **Its product joins at the tail,** so the tail can't grow. That is fine under the owner's order: upgrade in place, then another block.

## 1. Ratios

All from prototypes through one facts module; no names.

- **Crafts a second per machine:** `speed × (1 + speed bonus) / recipe.energy`.
- **Items per craft:** `amount × (1 + productivity)`, where productivity is the machine's base effect plus the recipe's research bonus plus modules, capped by the recipe's maximum.
- **Planned machines:** `get_crafting_speed(quality)` at normal quality, no modules, no beacons.
- **Standing machines** (re-check, upgrades in place): the entity's own `crafting_speed` and `productivity_bonus`, which already include modules, beacons and quality. Beacons are never planned, only read.
- **Machines per step:** `ceil(rate / per machine − 0.001)`, as `goals_graph.lua:737` does today. The step's own productivity lowers what its inputs must give.
- **Lane capacity:** `belt_speed × 240` items a second (7.5, 15, 22.5, 30 by tier). The block's belts use the lowest tier the force can make that carries the flow; anything placed on a bus row uses that line's own tier.

**Rate when none is given:** the rate at which the first maker of a direct input of the product fills one machine. It is lowered to fit 24 machines (`MAX_UNITS` is 12 today) and what the lines have left, and raised to one whole final machine.
- Krastorio red: the card machine fills at 1.25/s, giving 10 + 5 machines, the owner's block.
- Vanilla green on `assembling-machine-1` (computed from the game by `block-facts`): the inserter maker fills at 1.0/s and that fits: 19 machines (12 packs, 2 cable, 2 gear, 1 circuit, 1 inserter, 1 belt maker), taking 5.5 iron and 1.5 copper a second.
- A rate that is given is built as asked, final machines rounded up.

**Made in the block or taken from the bus:**
1. On the bus with enough left: taken, never made again. `goals_graph` gets the read lines as its supplied set for this goal, which also replaces the `SUPPLIED` name list for bus goals.
2. Not on the bus, one machine or less: made in the head, passed by direct insertion.
3. Not on the bus, several machines: its own rows on the spine, its product on a lane.
4. When the head can't bring what its parts take: one or two of the parts the final machines take are made in **wings** beside the body, each a head and final machines of its own with its own taps, its product on a lane of the body's second parts belt (`block_aside.lua` chooses them, one before two; `block_wings.lua` joins the drawings). Body and wings are one block: one goal, site, check and cancel. Wings are tried only where the block is refused for its parts; a part of a wing is made in the wing's own head. When no wing saves it, and for a block over 24 machines, it is refused, naming the part to put on the bus first. A part made once for several blocks is a block of its own whose product returns to the bus: not built.

## 2. Inserters

Rate between chests (and into or out of a machine) is `hand size × 60 / (2 × ceil(0.5 / rotation_speed))`, owned by `block_facts.inserter_rate`. What moves over belts was measured by the suite `block-facts` (items a second; one lane of a basic belt feeds or takes; the suite fails if a planned figure is over a measured one):

| Research | Inserter | Hand | Chest | Off a belt, moving / standing | Onto an empty lane | Onto a half busy lane | Two on a lane |
|---|---|---|---|---|---|---|---|
| none | basic | 1 | 0.85 | 0.87-0.93 / 0.87-0.91 | 0.87 | 0.87 | 1.72 |
| none | long-handed | 1 | 1.24 | 1.18-1.20 | 1.24 | 1.24 | 2.49 |
| none | fast, bulk | 1 | 2.50 | 2.50-2.82 | 2.50 | 2.50 | 5.01 |
| none | stack | 5 | 12.52 | 7.48 (lane) | 6.25 | 3.75 (lane) | 7.50 |
| some | basic | 2 | 1.70 | 1.67-1.86 | 1.69 | 1.55 | 3.39 |
| some | long-handed | 2 | 2.52 | 2.30-2.40 | 2.46 | 1.86 | 4.89 |
| some | fast | 2 | 4.98 | 4.98-5.46 | 4.81 | 3.75 (lane) | 7.46 |
| some | bulk | 6 | 14.95 | 7.48 (lane) | 6.42 | 3.75 (lane) | 7.49 |
| some | stack | 10 | 24.92 | 7.41 (lane) | 12.49 (stacked) | 7.51 | 14.98 |
| all | basic | 4 | 3.41 | 2.72-3.10 | 2.81 | 2.21 | 5.59 |
| all | long-handed | 4 | 5.05 | 4.30-4.42 | 3.73 | 2.50 | 7.49 |
| all | fast | 4 | 9.98 | 7.50 (lane) | 6.00 | 3.76 (lane) | 7.50 |
| all | bulk | 12 | 29.94 | 7.58 (lane) | 6.93 | 3.76 (lane) | 7.50 |
| all | stack | 16 | 39.93 | 7.58 (lane) | 24.01 (stacked) | 15.04 | 30.01 |

"some" is inserter +1, bulk +5, belt stack +1; "all" is +3, +11, +3. "Lane" means the belt's lane was full, not the arm.

Planned (`block_rates`): off a belt, 0.95 of the formula with a hand of 1 or 2 and 0.8 above, never more than what comes by; onto an empty lane, the whole formula with a hand of 1 or 2 and 0.65 above, never more than 0.8 of the lane times the stack; onto a lane already carrying something, 1 / 0.75 / 0.4 of the formula (hand 1 / 2 / more), never more than the free positions times the stack.

Two inserters side by side on one lane give twice one at a hand of 1: the 1.21 measured on the owner's block against 1.67 was the card machine's own 1.25/s, not the inserters.

- **Hand size** comes from the prototype and the force, never from the inserter's name: 1 + the prototype's own bonus + the research bonus of its class (bulk or not, and only if the prototype uses it), cut by `inserter_stack_size_override` on a standing one. Space Age's stack inserter also puts up to `inserter_max_belt_stack_size` items on one spot of a belt, as far as `belt_stack_size_bonus` allows: a lane whose makers all stack carries that many times more, and one that doesn't is counted as a plain lane.
- **When research raises the hand**, the check of section 7 is run again on standing blocks: what was the limit may no longer be, with nothing touched. That is the first of the owner's ways to make more.
- **A bigger hand isn't always better.** Onto a lane shared by two makers, or into a machine that needs few of each, it only moves a lump and waits. The cheapest inserter that covers the need is taken, and one with a hand above 1 is preferred only where the need asks for it.
- **Per machine and item:** need a second against the edge's rate with a 10% margin. Take the slowest kind the force can build that covers it. A faster kind comes before a second inserter (the 0.72 above). One inserter may carry several items from one belt if their sum fits, as the owner's does.
- **Tiles:** a machine of w by h has h tiles on its spine side, h on its outer side and w in each link gap. That is 2, 3, 4 or 5 a side for 2x2 to 5x5. An edge that needs more tiles than the side has is refused, naming the edge.
- **Poles:** placed from `supply_area_distance` after the inserters, on free tiles. With small poles this is three per four machines on one belt, as the owner has.
- **Direct insertion:** a maker feeds the machine above and the one below it in its column, so two at most. The rate allows `floor(output / need)` and each link must cover its need. A maker under 50% may be built twice so each taker has its own. More takers than that: a lane.

**Which kind** (built; the owner asks that cheaper inserters be mixed in where a higher tier isn't needed). A kind's price is the raw materials one takes with the force's recipes (`block_facts.price`). For each edge, among one of a kind or two of a kind (where the second tile is free) that cover the need with the margin, the cheapest wins; a tie goes to fewer, then to less idle power. The hand-over between machines and the chests at the tail follow the same rule. When the cheapest choices leave a block short of a count of final machines, that count is tried once more with the fewest inserters before it makes less.
- Left out: a kind already lying in the base's chests doesn't count as free. That wants the at-hand rule that the pole work has, once it is one rule for both.

**From a full belt, standing or flowing** (`block-facts`, "full" cases): basic, long-handed and fast inserters pick up about as much either way, on a basic and on a fast belt, and at or above what `block_rates.take` says, at no, some and all research. Machines that take from the bus upstream of a tap aren't slowed by the line standing. Not so for bulk and stack inserters with much research: from two full lanes they move less than `take` says (bulk 13.5 of 15 a second on a basic belt, 15 of 22 on a fast one; stack 15 of 29). The planner rarely picks them (they cost more); their pickup isn't asserted.

## 3. Block shape

Frame: x along the bus's flow, y away from it; the nearest line is y = 0, the block starts at y = 1. Turned and mirrored by `frame.lua` for the other side and other directions.

Legend: `M` machine, `i` inserter, `L` long-handed, `p` pole, `v > <` belt, `S` splitter, `U u` underground entrance and exit, `=` pipe, `.` free.

**Section by what a row takes** (lanes = sum over solid inputs of `ceil(flow / lane capacity)`):

| Lanes of solid inputs | Fluid in | Section | Width, 3x3 |
|---|---|---|---|
| 1 or 2 | 0 | S1: one belt | 13 |
| 3 or 4 | 0 | S2: two belts, long-handed for the far one | 14 |
| 1 or 2 | 1 | F1: pipe outside, parts belt and product belt in the middle | 12 |
| 5 or 6 | 0 | S2 plus an input belt outside, product over it by long-handed | 16, later |
| More; 3+ solids with a fluid; 2 fluids in; any fluid out | | Not a block: `fluid_line` as today, or refused with the reason | |

An item over one lane takes both lanes of a belt. Over one belt, the block is split into two of half the rate.

**S1, two machines per column** (the owner's science rows):
```
 x   0 1 2 3 4 5 6 7 8 9 0 1 2
 s   v . M M M . v . M M M . v
 s+1 v p M M M . v p M M M p v    the middle pole reaches both spine-side columns
 s+2 v i M M M i v i M M M i v    x=5,7: spine into machine. x=1,11: product onto the outer belt
 s+3 v i M M M i v i M M M i v    the next machine's, paired with the one above
 s+4 v . M M M . v . M M M . v
 s+5 v . M M M . v . M M M . v    free tiles: where a second inserter goes
```

**S2, one machine per column** (pitch 3):
```
 x   0 1 2 3 4 5 6 7 8 9 0 1 2 3
 s   v i M M M i a b L M M M i v    left: from a.        right: from a, long
 s+1 v p M M M L a b i M M M p v    left: from b, long.  right: from b
 s+2 v . M M M p a b p M M M . v    spare tile: a pole every second machine, else a second inserter
```

**F1** (machines turned so the fluid input faces out):
```
 x   0 1 2 3 4 5 6 7 8 9 0 1
 s   = M M M i a c i M M M =    left: parts from a.            right: product onto c
 s+1 = M M M L a c L M M M =    left: product onto c, long.    right: parts from a, long
 s+2 = M M M p a c p M M M =
```

**Lanes.** An inserter drops on the far lane of a belt. So the left column fills a's right lane (and b's right lane by long-handed), and the right column fills b's left lane (and a's left by long-handed). Bus inputs are side-loaded onto the outer lanes (a's left, b's right), which leaves the inner lanes for what the block makes. On one belt, two bus inputs take both lanes and made parts go by link or onto the next segment.

**What the final machines take off the bus** (built; vanilla red takes its copper plate so). The parts belt has two lanes, so the final machines' inputs ride it when they fit them: one or two items of the bus, two lanes in all with the made parts.
- With one part, the bus item's branch side-loads onto the belt from the right and the part's makers stand in the right column, whose inserters fill the other lane. The head starts a row lower: the belt needs a tile behind the joining point (fed from the side alone it turns with the branch, on both lanes), and the tap's splitter has the first row.
- With one final machine its own inserter fills the chest: the product has no belt and the block no tail. With more, the belt gathers it into one chest.
- With no part (gears, cable, pipes) there is no head. One item turns onto the belt and has both lanes; two side-load from both sides.
- Where they don't fit beside the made parts, or the makers need the room to get there, up to two of them (the most taken of) come down the outer side on the second parts belt, straight from the bus. The final machines then take from two belts, the further one by long-handed.
- At most four items in all, and with three made parts none from the bus. Where the makers take more from the bus than a block brings them, or it can't be hung otherwise, the refusal says which part to put on the bus, and the usual way builds it.
- When one machine's two inserters can't feed and empty a maker, up to two more makers are tried.
- A recipe not researched yet is never built as a block; the usual way researches first.

**Segments.** A belt ends at its last taker. A new belt starts one tile further with free lanes. A machine at the join takes from the old belts on its first rows and puts onto the new belt on its last.

**Head and join** (single machines at pitch 4, linked, into the body):
```
 x   0 1 2 3 4 5 6 7 8 9 0 1 2 3
 r-4 . . M M M i a b . M M M . .    makers X1 (left) and X2 (right) take from the spine
 r-3 . . M M M . a b i M M M . .
 r-2 . . M M M . a b . M M M . .
 r-1 . p . i . . a b . . i . p .    links: X1 into Y1, X2 into Y2
 r   . . M M M L a b L M M M . .    Y1 and Y2 take their other parts; belt a ends here
 r+1 . . M M M . . b i M M M . .    belt b ends here
 r+2 . . M M M i c p L M M M . .    belt c starts: Y1 fills its right lane, Y2 its left by long-handed
 r+3 v i M M M i c . L M M M i v    body: one inserter takes both parts; outer belts start
```

**Other sizes.** Width is `2w + 6 + belts` and pitch is h, or h + 1 when linked. A column is as wide as its widest machine, and smaller ones sit against the spine. A 2x2 has two tiles a side, so S2 leaves no spare and its poles go outside. Fluid machines are turned by their prototype's pipe connections.

**Arrangement.** A bounded search over which column each head machine takes, their order, doubling a maker under 50%, and where the belts break. Section 7's check accepts or refuses each candidate, and the shortest accepted one wins. If none passes: the rule of section 1 step 4, then today's column, saying why.

## 4. Taps

A branch is a straight column from its splitter to the corridor (rows 1 to 3), so branches never cross whatever the order. What limits them is the tiles they take on shared rows. Splitters and undergrounds on a bus row are the line's own tier.

**Touching lines** (the owner's), P the near line and Q the one behind:
```
 x     3 4 5 6 7 8 9
 y=-1  > > > > S > >    Q's splitter: second half on P's row
 y= 0  > S > U S v u    P's splitter, then P dives 3 tiles under Q's half and Q's branch
 y= 1  . S v . . v .
 y= 2  . . > a b < .    P onto a's left lane, Q onto b's right lane (one belt: both onto it)
```
Each line in front of the tapped one dives from one tile before the splitter to one after the branch. That is 3 tiles, within any tier's reach.

**Two free tiles between lines:**
```
 x     4 5 6 7 8
 y=-3  > > S > >    Q
 y=-2  . . S v .    gap: the splitter's second half, the branch turns
 y=-1  . . . U .    gap: the branch dives
 y= 0  > S > > >    P, untouched but for its own splitter
 y= 1  . S v u .
 y= 2  . . > a <
```
One dive passes `floor((reach + 1) / 3)` lines: 2, 2, 3 and 4 for reach 5, 7, 9 and 11. Beyond that it surfaces in a gap and dives again; the two free tiles are exactly an exit and an entrance.

**Groups of four:**
- Belts taken: `ceil(need / what one belt has left)`.
- The edge belt is tapped like a line with a gap.
- The second belt is tapped like a touching line, so the edge belt dives.
- A branch from a group behind dives under all four: 4 tiles, reach 5.
- First release takes at most the two belts nearest the gap and places no balancer; each belt keeps its own budget.

**Three or four inputs** (built for final machines that take them all off the bus, with no part made). Two parts belts, one item a lane; of three, the one most is taken of has a belt to itself. Each belt's two items are brought together on its own outer side, so no branch crosses a belt. Branches are four columns apart, the room two taps take. A final machine takes from the further belt by a long-handed inserter. A rate that a lane can't bring is lowered, or refused when it was asked for.

**Order and failure.**
- Taps go in last, when the block stands and every tap item is in the inventory.
- A splitter fast-replaces a belt, so the line is never cut.
- Its output priority is the line that goes on (section 6). For a group of four, each belt's own splitter.
- A dive is one step: entrance, exit, then the two belts between come out, then the splitter half and the branch.
- All taps of a block go in **in one tick** where one spot reaches them. Wider, they go in groups that each leave every line whole (a dive is never split; a branch is laid from the block toward its line, the splitter last). The undo steps are written first and run back when a step fails or the laying breaks off, only where the pack has what to put back; after death it may have to wait for parts. A save and load between two groups goes on laying: a mod can't tell that it happened.
- Taps are never ghosts: robots would cut the line in any order.

**Product.**
- First release: a chest at the tail with its bar set.
- Science: onto a lab belt past the tail, on its free lane, when one stands (the owner's: one pack per lane).
- Back to the bus as a new line: later. It is only possible past the last tap on that side.

## 5. Spacing

- **A block reserves:** its rectangle (width by 3 corridor rows + head + body + 2 tail rows), one free tile on each long side and past the tail, and its taps' tiles on the bus rows.
- **Between neighbours** there are two free tiles: a walking player and a pole line. That makes the pitch along the bus 15 (S1) or 16 (S2) for 3x3 machines.
- **Growth** needs no room inside. The game only upgrades onto the same box, so better machines and inserters fit where they stand; the check is run again with the entities' real values. More after that is another block at the next fit.
- **Every side** (owner: not only downwards, also up and to the sides): a block hangs from either side of a bus running any of the four ways.
- **Where:** a mark more than a tile beyond the outer line asks for that side. A mark on the bus, or a tile off it, leaves it to the free ground: the roomier side first, then the other. The first position downstream of the mark where the taps' tiles are free on every line needed and the rectangle is clear, tried up to 64 tiles along; then the same up the bus from the mark (a line that ends not far past it is still tapped).
- **A side asked for is kept.** With no room there nothing is built, and the refusal says whether the other side has room.
- **Clear** means one function: `cells_sites.keep_out` (other engineers' plans, own planned areas, towers), `goals.reservation`, `autopilot_claims.claims`, then `util.can_build` and `site.tower_refusal` for each entity. The audit found five partial rebuilds of this; the block adds none.
- Nothing standing is moved. Trees and rocks are cleared as `place` does. The rectangle becomes the goal's area in `goals_index` the moment the plan is accepted.

**Refusal** (nothing built):
> NO_ROOM: green science needs 14 by 50 tiles beside the bus. South of your mark, tiles (120,31)-(133,80) are taken by 3 assembling machines of yours and the smelters Bob's engineer planned; north has 9 tiles before the water. The nearest fit is south at (171,31): goal add with x, y there.

## 6. What is left on a line

**A tap can't slow anyone.** Every tap splitter gives the line that goes on output priority: the branch gets only what that line can't take, so whatever stands downstream keeps all it had, whether the budget guessed right or not. A block that asked for too much just runs slower, and faster again when the line carries more. (Takers upstream of the tap were served first already. A block tapped further down the same line goes before one tapped earlier.)

**Two blocks on one line** (built). The block tapped further down gets first pick of what passes, so it can leave an earlier one short when the line carries less than both want. A new block is therefore placed upstream of our earlier taps when there is room there: an upstream tap only gets what passes everyone further down. Giving the earlier block's tap priority instead would leave the standing machines downstream short. With no room upstream the block goes downstream, and after its measuring the goal says which earlier block now runs short, and what it makes.

**What the line does now sizes the block; what it could be asked for is told.** (The first design budgeted every taker at full speed, which refuses green on the owner's bus while both lines stand full. The second counted every held maker at full speed: on the owner's bus that said 7.7/s of copper where 4/s is made, and with plain splitters their cable machines fell from 72 to 33 a minute.)

- **What feeds a line** (`bus_feed`): the belts that reach it walked upstream (undergrounds, splitters, sideloads, inserters from a belt), and the machines and drills that drop on any of them. Makers elsewhere in the base don't count: counting the whole force's made a block on a bus with no smelters of its own eat the line's stock and stop. A furnace's ore supply is not walked: whether it holds what it needs says enough.
- **The taps go only into what was read:** a splitter past a line's end (beyond a chest, say) would take from a stretch the budget never looked at.
- **A source out of sight** (a chest, a loader on one, a train, a pad): the walk can't tell. What stands backed up counts as fed in full, what moves as what passed, and the goal says it: "I can't see what feeds the iron-plate: if it falls short I'll tell you".
- **Made** = what those machines and drills really made of the item over a game minute, capped by the belt's capacity. One that waited with its output full, was never short of an ingredient, fuel or power, on a line that is backed up, counts at full speed, whatever its own supply can keep up: made, and so what is left, is a **ceiling**, said as "at most" (`block_words.lua`; the real figure is in the [roadmap](../roadmap.md)). A drill counts no crafts: it counts at its own speed while it digs or waits with nowhere to put it.
- **Taken** = what the takers hanging downstream of those belts really took over that minute, plus `takes` of our blocks not measured yet.
- **Left** = made − taken, per item, shared over its lines that stood **backed up** at the mark (`bus_meter`). A line that isn't full has nothing to spare.
- **Asked** = the takers at full speed. When asked plus the block exceeds made, the goal says it in one sentence and is built all the same.
- A rate asked for that doesn't fit, with something to spare, is built for what does fit and says the figure. With less than one machine takes, from a tenth of it on, the smallest block goes up, and it says what part of the time the line keeps it busy. With nothing to spare it is refused (nothing built), saying what to add:
> RATE_LIMIT: the lines leave 0.00/s at most: copper-plate. copper-plate gives 0.0/s to spare, the block needs 3.7/s; one more copper-plate smelter block fills it. …
- **After the taps,** two game minutes are measured and the goal completes with the real rate. Short, it names the item whose branch into the block stands unfilled (not the ones the block stopped using), what reaches it, what it needs and what to add:
> … copper-plate gives 2.6/s to spare, the block needs 3.7/s: it runs at 1.3/s; one more copper-plate smelter block fills it

A done block is watched (`block_watch`): under half its measured rate for ten game minutes, it says which items the bus no longer brings.

## 7. Check before building

A pure function over the plan's tile grid. Each test names the element and tile that fails:
1. No two entities share a tile; all lie inside the rectangle.
2. Belts: every lane carries one item from its source to a taker, by the side-load, curve and far-lane rules; flow is under the lane's capacity.
3. Inserters: pickup and drop tiles, from the prototype's vectors, are what the plan says. Every ingredient of every machine has a source carrying it and enough rate; every product has an outlet with enough rate.
4. Fluid connections meet; each machine can craft its recipe.
5. Every electric entity is in a pole's supply area (the pole chosen by the one owner of that, see the roadmap); poles are wired to the chosen network; the draw fits that network's spare (one rule, `knowledge/power.lua`, per audit row 16).
6. Every dive has both ends within reach and the line continues after the tap.
7. The rate is the smallest capacity along the chain; the plan passes if it is at least the rate asked, else the answer names the limit.

Run on the owner's red blueprint, it must answer 0.83/s, limited by the card machine's inserter, and 1.25/s with a fast one. That is its first test.

World checks (`can_build`, keep-out) come after, in the site module. Measuring in a real world is the suites' job, not the runtime's.

## 8. The request

- **Call:** `goal add` with an item and optionally a rate, recipe and x, y. A mall or a farm at a named tower goes straight to its own planner (`tool/tools_goal.lua`).
- **Which bus:** x, y or the asker's recent ping within 8 tiles of a standing bus, or on the ground up to 32 tiles beside one: the widest there, and the block goes on that side (the owner marked 13 tiles off and was told there was no bus, 2027-01-01). For a new request with neither, the engineer can look near home: it uses a single bus and asks which if there are several. With no bus there, or no suitable block shape, it tries the usual plan. If a bus the player pointed at lacks an ingredient, the goal is blocked (`NOT_ON_BUS`) and nothing is built. Resume or ask again to read the bus again.
- **Force production off:** tapping takes the base's production, so it is refused saying so, unless the asker pinged that bus.
- **The goal:** `block_goal` makes it, `block_build` drives it. The ground and the taps' tiles are the goal's areas from the moment the site is chosen. Pause and Stop hold it. Cancel removes the ghosts and leaves the machines standing. `block_taps.cancel` tries to remove the engineer's own connections; it can fail if it can't reach them.
- **Built by hand** (the job `ghosts`), giving way to the owner's orders and queued tasks; taps last.

## 9. Files and passes

Pure modules take plain tables of facts. The repo has no Lua runner outside the game, so they are tested in a suite with fixture tables, as `fixture_graph` is.

| File (`production/`) | Owns | Original estimate (lines) |
|---|---|---|
| `block_facts.lua` | Prototype facts as tables: sizes, speeds, effects, inserter vectors and rates, belt speed and reach, pole areas | 250 |
| `block_rates.lua` (pure) | Counts per step, the default rate, inserter choice per edge, lane capacity | 300 |
| `block_check.lua` (pure) | Section 7 | 450 |
| `block_shape.lua` (pure) | Sections, head, lanes, segments, the arrangement search | 500 |
| `bus_taps.lua` (pure) | Tap templates and undo lists | 300 |
| `bus_read.lua` | The reader | fixer's |
| `bus_budget.lua` | Section 6 | 200 |
| `block_site.lua` | Position, side, clear, refusal texts | 300 |
| `block_build.lua` | Order of placing and measurement | 350 |
| `block_taps.lua` | Connecting the lines and undoing the connections | — |

| Pass | Builds | Case that proves it |
|---|---|---|
| 1 | Facts, rates; belt-pickup rates measured | Krastorio red: 10 + 5 machines at 1.25/s by default |
| 2 | Check | The owner's red blueprint: 0.83/s at the card inserter; 1.25/s with a fast one |
| 3 | Shape: S1, head, join | Red planned and passing at 1.25/s |
| 4 | Reader, touching taps, site, build | Red built on a copy of the owner's bus: at least 1.2/s measured (the owner's gives 0.83) |
| 5 | Taps for gaps and groups; an intermediate with several machines | Green from the owner's two touching lines, from a bus with 2-tile gaps, from groups of four |
| 6 | S2, F1, pipe lines in the reader | Blue science or plastic; the first enabled recipe of a mod pack with four or more solid inputs |
| 7 | Feed chests for goals with no bus; delete the column code and the bus slot code | Today's goal suites pass on the block |

## What passes 1 to 3 showed

- **Built:** `bus_read`, `bus_meter`, `bus_taps` (`bus-tap`), `block_facts`, `block_rates` (`block-facts`), `block_check`, `block_shape` (`block-check`). No site, budget or build module yet.
- **Red (Krastorio 2):** planned 1.25/s, 13 by 34 tiles, 15 machines, 31 inserters; built and fed it gives 1.21. The card machine runs full; with supply equal to demand the last pack machine stocks up only slowly.
- **Green (vanilla), from iron and copper:** planned 1.0/s (12 pack machines, 22 in all, 13 by 55 tiles); built 1.0.
- **Green in the owner's game** is made from iron and copper alone: the planner's choice for the circuit is `electronic-circuit-iron` (2 iron plates, 6 cable), not the item's own recipe, which takes wood. Recipes always come from `goals.resolve` with the bus's lines as supplied (`block_plan`), never from `force.recipes[item]`.
- **Vanilla Krastorio 2** has no iron-only circuit unless its own recipes or another mod give one; where the planner's only choice takes wood and no line carries it, the block is refused, naming wood.
- **S2 as built:** the third part's maker puts onto an outer belt, which comes in below the head as the second parts belt, so the head is no wider. The body is one column wider (14) and a final machine takes from both belts, the further one by long-handed.
- **Green (owner's recipes):** planned 1.0/s (8 pack machines, 17 in all, 14 by 43 tiles); built 0.98. Circuits are the two machines, cable five.
- **More makers for a part:** 6 cable a second is three cable machines beside one circuit machine, which a column can't hold; two circuit machines at half rate take two each. So green reaches the default 1.0/s: 8 pack machines, 17 in all.
- **The tail** has as many inserters into chests as the rate takes, and the check counts them (one basic inserter held a 1.0/s block at 0.875).
- **The head differs from section 3's diagram:** each part is a straight chain of machines handing on by inserter, one chain to a column; belt c runs one tile right of belt a and steps across once a has ended. Two corridor rows, not three.
- **Planning** is stepped (`block_shape.start`/`step`, plain data): a step is a drawing, a few poles or a part of the check, at most 2.3 ms (`block-green` holds 3), and gives the same block as `plan`.

## What the reader follows, and what it doesn't

The reader takes straight runs of belts facing one way; it doesn't walk the belts. Checked against the cases Belt Visualizer walks (`block-bus`, and the owner's bus):

- **Read right:** the owner's two lines (they turn into their feeders upstream, which aren't bus lines), 2-tile gaps, groups of four, a splitter balancing two lines of one item, a loader as source.
- **Cut short:** a line that jogs a tile aside is read up to the jog, and one through a linked-belt pair (or, not tested, a lane splitter) up to the pair. What lies beyond is never tapped; the refusal, if any, is "no plain belt".
- **A bus that turns** is read a leg at a time: the leg at the mark.

Not done. Following a jog isn't just another walk: a line would then run over more than one row, and the taps, the site search and the free room beside the bus all take a line to be one row. Linked belts and lane splitters come from mods or the editor. When it is done, it uses `group_read.lua`'s walk over `belt_neighbours`: there must end up being one walk.

## Later: a branch of the bus

The owner asks that the bus itself can branch, up, down and to the sides, not only that blocks hang from it. A branch is a tap whose lines turn off and run on as a smaller bus, from which blocks hang the same way. It is the next pass after the block shapes; nothing of it is built.

- **What it takes:** a list of {item, belts}, chosen from what the blocks planned for it need, or named by the owner. Each belt is one tap of the parent (`bus_taps` plans them; several lines of one plan already see each other). Items keep their order across the branch, so it can be read and tapped like any bus.
- **Spacing:** two free tiles between its lines, or groups of up to four belts of one item, as [main-bus.md](../main-bus.md) says. The branch's width is fixed when it is laid; it never widens in place.
- **Turning:** the taps' branch belts leave the parent at right angles and run on in that direction. They need their own splitters along the parent (four tiles apart) and then line up: the first taps' columns are the outer lines. It may turn again only where it has no block yet, all its lines turning together.
- **Budget:** what is left on the parent's line, as for a block. Its tap splitters give the parent priority too, so a branch can't slow anyone. A block on the branch is budgeted by what reaches the branch, measured there.
- **Branch or feed:** a branch is two or more parallel belts, no more than two free tiles apart, running 12 tiles or more with no machines' inserters along them: the reader already calls that a bus, and `bus_read` picks by the belts' direction at the mark. One belt alone turned off the parent is a feed. A branch of one line is therefore not read as a bus, and a block can't hang from it.
- **Ground:** the branch reserves its rectangle like a block, and two free tiles beside it for its own taps' dives.

**Nothing in the block passes closes this.** Taps, reader, budget and site take any bus in any direction; a block's tap is a branch of one belt that ends at the block.

## Later: a branch that adds to the bus

The owner (2026-12-23): a branch either sustains itself (it takes base plates and makes its own parts on the spot, as every block does today) or **adds to the bus**: it makes an intermediate (steel, gears...) and puts it on the bus as one more line, for everybody after it, instead of each branch making its own. Nothing of this is built. What exists already: an item found on a line of the bus is taken from it and not made in the block (`block_plan.search`'s `carried`), whoever put it there.

**Which items earn a line.** From the recipes and what hangs from the bus, no list of names:

| The item | Then |
|---|---|
| can't be made by a block's machines (steel: a furnace's) and something on the bus takes it | adds to the bus; there is no other way |
| takes less belt than what it is made of (a gear: half its plates; a circuit), and two or more products here take it | adds to the bus |
| takes more belt than what it is made of (cable: two from one plate) | made on the spot, always |
| has one taker | made on the spot |

The owner's word wins over the table, both ways.

**How it joins.**
- A line of that item with room to spare is filled up first, before a new one is laid.
- A new line takes a free row of the bus: two free tiles from the next, or in a group, as [main-bus.md](../main-bus.md) says. It starts where the branch gives it and exists only for what lies after that, so the branch goes as far upstream as there is ground, past the last balancer.
- **Rows have to be kept free.** A block hung beside the outer line closes that side to new lines. So one side of a bus is for blocks and the other grows, decided before the first block goes in and read from what stands. This touches today's site search and comes first.
- It runs as far as its last taker and is made longer when a block is hung further on.
- The product leaves the block on a belt, not into a chest, and passes under the lines it has to cross.

**The growing side** (agreed 2026-12-23, first step, not built). One side of a bus is for consumers, the other grows.
Nothing is stored: a side is taken when machines of the force fed from this bus, or standing where a block would, are within
8 tiles of its outer line (a pole, a chest or a lab nobody taps for doesn't take it). One side taken: blocks go there; neither:
the marked side, else the roomier. The search tries only that side. With no room there the answer offers the way out: further
along the bus if there is room past the last block, else a mark on the other side, which takes it (the owner's word wins); a
bus that simply ends needs to be longer. With both sides taken, the search is as before and the block says no side is left.

The growing side is kept from **consumers**, not empty for ever: a branch that adds to the bus stands there, upstream of the
line it starts, so its product joins the outer row without crossing the bus and runs downstream. Its takers hang from the
block side, so a tap of the farthest line crosses all the others. `bus_taps` has no limit on that: the branch passes touching
lines in one dive while they fit its underground's reach (4 with yellow, 6 with red, 8 with blue), and past it each line
crossed dives four tiles under the branch instead. It is refused only where a line has no four straight plain belts there, or
its tier no underground that reaches three.

**What it takes.** Its tap is budgeted like any block's: what the plate lines have to spare. The plates that go into gears here are plates no later block asks for. When its line is full the branch stops by itself. When it runs short, everybody after it does: its rate is what its takers ask for with some to spare, and it says which line limits it.

**The request.** "Add steel to the bus" is a goal for the item with the bus as its destination. A block refused for want of a solid item (`NOT_ON_BUS`) that the bus's own lines could make says so: "the bus has no steel; I can add a line of it from the iron". Keep-busy does it by itself only once it hangs its own goals.

**Order:** the free side in the site search; a product on a belt; joining a line that stands; a new line; the request; the table for keep-busy.

## Keep-busy hangs its own goals

Built (`production/block_goal.lua`), **switched off** (`BY_ITSELF`). Measured on 2026-12-23, 60 game minutes with and without: on
`night.zip` nothing changed (what is fed by hand there is the owner's), on `green-2126.zip` no block was hung (the bus lacks
copper ore, which red takes there), keep-busy asked 14 times instead of once, and the labs got 260 red packs against 370 (one
run each). On again when a refusal is asked once and a base with a fitting bus measures better.

A goal keep-busy adds for a pack or a part goes the way `goal add` does when a main bus near home carries what it takes. Laying a new bus is the section after this one.

- **Where it hooks:** `block_goal.auto` in front of the places keep-busy calls `goals.add` for an item, and `block_goal.offer`, once every ten seconds, for the goals it already has: those are under way or done, so none of the adding places comes by them again.
- **What counts as there already:** any goal for the item except keep-busy's own that the engineer feeds by hand (no block, belts, line, outpost or farm). A block is hung beside such a goal. Mall goals and further scale goals are left as they are.
- **Which bus:** nearest first, the first that carries everything the item takes. No question to anyone; the goal says which.
- **One at a time:** while a hung block of the force is planned or built, keep-busy adds no second one and goes on with everything else. A block that got nowhere for `STALL_TICKS` (the set-aside time of its milestones) holds nothing up: the usual way takes the next goal.
- **Hand-fed machines:** once the block is measured at its rate, keep-busy's hand-fed goals for the item are paused ("the block on the bus makes it now"). Their machines stay. A cancelled block gives them back. A block measured short pauses nothing. The owner's goals are never touched.
- **Refusal** before anything is placed (not carried, `RATE_LIMIT`, `NO_ROOM`, `NO_POWER`): the hung goal is dropped and the usual way takes the item. The same answer is said once per item. It is asked again when the research or the number of belts near home changes (a stand-in for "the bus changed": a new item on an old line goes unnoticed), and after 15 game minutes for `RATE_LIMIT`. A block blocked after its ghosts stand stays as a blocked goal.
- **Rate:** the rate keep-busy asks for; the budget may size the block smaller. Scale goals make up the rest the usual way for now. They should become a second block.
- **Run dry:** while a block stands in for hand-fed goals it is looked at every two game minutes, one block at a time. Under half its measured rate for 10 minutes with room in its chest, the paused goals run again (said once, with the items the bus no longer brings); at 90% or a full chest for 10 minutes, the block takes over again. The reason is read from its own branches: `group_judge` answers about a standing group of machines and isn't used here.
- **Errors:** an error in keep-busy's two hooks is logged and the item made the usual way; one in a block's phase blocks that goal instead of leaving `on_tick`.

## Later: keep-busy chooses a bus

The owner's default on most planets is a main bus ([decisions](../decisions.md)). Before laying one, keep-busy would check:

- **Ground:** a free strip the bus's size near home (its width, the blocks' depth on at least one side, and room to run on), by the same `keep_out` and claims the block site uses. Where there is none (space platforms, Fulgora's islands, Aquilo's ice), no bus.
- **Robots:** with construction and logistic robots researched and ground scarce or broken up, the logistic network is the better answer.
- **What the planet's items are:** a bus carries solids made in bulk and used by many products. A planet whose chain is mostly fluids, or items that spoil, doesn't suit one.

Nothing of this is built. Laying a new bus is itself left out (rule 7 of [main-bus.md](../main-bus.md)).

## Left out of the first release

- Planning modules, beacons or quality above normal (they are read on standing machines).
- Fluid products and two fluid inputs.
- More than four input lanes.
- Balancers and the inner belts of a group.
- A product returning to the bus.
- Building a new bus (rule 7 of `main-bus.md`).
- A ghost preview.

## Not verified

- **API names:** `related_underground_belt`, `max_underground_distance`, `effect_receiver`, the entity's `crafting_speed` and `productivity_bonus`, and the recipe's research bonus are from memory of the 2.0 API. Check them against the docs.
- **Fluid connections:** whether an assembler's unused fluid connections stay open with a fluid recipe decides F1's pitch.
- **Scan cost:** the makers-and-takers scan in section 6 is unmeasured.
