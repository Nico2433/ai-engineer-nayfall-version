# Improving what stands: design

For after the first blocks of [bus-blocks.md](bus-blocks.md), asked by the owner on 2026-12-23: improve red or green packs, or an iron mine, without tearing them down (quality, a higher tier, machines with productivity or of another size, modules), or make them use less power. Nothing here has run yet; module and machine numbers are vanilla ones from memory and are read from the prototypes when built.

It leans on three parts of the same version: the chain search, the owner of poles and the owner of inserter rates. Section 6 lists what each must give.

## The decision

One reader turns any standing group, ours or a player's, into the plan table that `block_check` already takes. The check names the limit, and only the limit is changed. Each candidate is the same plan with a few entities swapped, checked again as a whole, so a module's speed penalty or a new power draw shows up as the next limit instead of a surprise.

Changes are tried in the owner's order:
1. Modules, and inserters or machines of the same box (tier, quality), in place by fast replace.
2. One run of machines re-tiled with another size.
3. A new block beside it, with the old one kept until the new one has been measured.

**Dropped alternatives:**
- **Upgrade every machine one tier.** Thirty changes where one inserter was the limit.
- **Keep the plan and trust it.** A player may have changed the block, and the owner's has no plan.
- **An anchor at the machine's centre.** Section 3 explains why the edge is better.
- **Placing beacons.** They compete for the inserter and pole tiles, and they belong to a layout made for them.

## 1. What can be improved

**Reading without a plan.** From the mark, `find` gives the group's entities. The reader asks the game for every link instead of guessing geometry:
- **Inserters:** `pickup_target` and `drop_target`, real pickup and drop positions, hand size with its override, filters.
- **Machines:** recipe, quality, `crafting_speed`, the productivity, speed and consumption bonuses (modules and beacons are already inside them), the module inventory, `status`.
- **Belts:** neighbours, and what each lane carries now from its transport lines.
- **Drills:** `mining_target`, drop target, what the patch has left.
- **Pipes and power:** fluidbox connections, `electric_network_id`.

The group ends at a chest, a lab, or a splitter on a line that runs on (the tap). What crosses that edge is the group's inputs and product.

Our own blocks go through the same reader. Their plan only adds the cell records of section 3.

**The limit is computed and then confirmed.** The check names it. Then `status` is sampled a few times: machines before the limit read `full_output`, those after it read ingredient shortage. If the two disagree, the answer says so and nothing is changed.

| Thing | First release | Later | Refused, and what is said |
|---|---|---|---|
| Blocks and columns, ours or a player's | Inserters, same-box machines, modules | Another size | |
| Mining and pump outposts | Modules, same-box drills, the outlet inserter | Bigger drills | |
| Fluid lines | | Modules, same-box machines | |
| Labs | | Modules | |
| Farms | | Quality (a tower has no slots) | |
| Power plants | | | "Power is grown, not improved": names the goal that adds engines |
| Anything wired to a circuit network, or marked for upgrade or deconstruction | | | Skipped and named |
| A group the reader can't close (mixed belts, over 200 entities) | | | Says which belt or edge it did not understand |
| Limit outside the group | | | "Iron arrives at 1.25/s; nothing in the block raises that", and offers productivity if the recipe allows |

## 2. Goals and scoring

| Asked for | Score of a candidate | Must hold |
|---|---|---|
| More output (default) | Rate gained | Power and input lines carry the increase |
| Less energy | Watts saved, at each machine's duty from the check | Rate not below the measured one |
| Fewer inputs | Inputs per product saved | Rate not below the measured one |
| Less pollution | Pollution a minute saved | Rate not below the measured one |

**The loop** (pure): check, take the limit, list its fixes, apply the best one to the plan, check again. It stops when one of these holds:
- the rate asked is reached;
- the limit leaves the group;
- the next step gains under 10%;
- its items are neither in stock nor craftable from stock;
- three steps were taken with no rate given.

Each step is reported with its gain. The first one not taken is reported with its reason.

**Fixes by kind of limit:**
- **An inserter:** a faster kind with the same pickup and drop vectors, then a better quality, then a second one on a free tile of that side. Two on one lane count at 0.72 of their sum.
- **A stage of machines:** speed modules in free slots, a better quality, the next machine of the same box, then another size (section 3). The whole stage must change for the whole gain, so the cost is per stage, not per machine.
- **A lane:** the next belt tier along that belt. It costs many items and usually loses to stopping there.
- **The input line:** productivity modules, last stage first. This is the only in-place way to more output when the bus gives no more.
- **Power:** efficiency modules where the duty is highest, or refused with the kilowatts missing.

**Where the gain is free:**
- Productivity slows a machine, so it goes where there is slack. The owner's cable and stick machines run at 25%, so they take productivity modules without lowering the rate.
- Efficiency goes where watts × duty is largest, never in a machine that idles.
- Quality gives speed at no extra power (unverified), so it is the best answer to both output and energy when the items are in stock.

**Rules counted** in the facts module, from prototypes:
- The machine's and the recipe's allowed effects and module categories.
- Slots, by quality where the prototype says quality affects them.
- Module effects by the module's quality.
- The machine's built-in productivity, and the recipe's productivity cap. Productivity past the cap is not bought.
- The game's floor on consumption (20% in vanilla, unverified), so the third efficiency module in a drill is reported as worth less than the first two.

**Cost.** Items are taken from the inventory and the chests it may use, through `supply.find`. Hand-crafted only what `core/handcraft` allows. No goal is ever started for modules unasked; the answer names what is missing. What comes out (old machines, inserters, modules) goes to the inventory, and the answer lists it.

**Beacons** are read only. Their effect is inside the entity's bonuses. A same-box swap keeps it; a re-tile reads it again.

## 3. The anchor

Two anchors, both worth keeping in every plan.

**The plan's anchor** is closest to the owner's snap point: one origin and frame per plan (`o`, `m`, already in columns and outposts) plus its grid. For a block the origin is where the spine meets the bus's nearest line, and the grid is the pitch along the bus by the block's length.

**The cell's anchor** is one record per machine: `{anchor, face, w, h, pitch, room}`. The anchor is the middle of the edge its input inserters touch: the spine side in a block, the output tile's side for a drill. The machine grows away from that edge.
- **Why the edge:** what is shared and costly (spine, input inserters, taps) stays put. What moves (one output inserter, the outer belt, a pole) belongs to that column alone.
- **Why not the centre:** odd sizes centre on a tile and even sizes on a corner, so a 3x3 cannot become a 4x4 around its centre. Growth on all four sides also hits both inserter strips.

**How a size changes:**

| Case | What happens |
|---|---|
| Same box (tier, quality) | Fast replace. The record is unused. |
| One tile wider, packed run | The run is re-tiled from its tail: `floor(n × h / h2)` machines replace n. The outer inserter and belt move one tile out, into the block's own free margin. |
| Two or more tiles wider (5x5), a linked head machine, a smaller machine, another recipe or a new fluid | A new block beside. The old one keeps running until the new one's rate is measured, then its removal is offered, never done unasked. |

A re-tile is taken only when the check gives at least 25% more than the best same-box option. Four assemblers at speed 1.25 becoming three 4x4 plants at speed 2 with 50% productivity is 5.0 against 9.0.
```
 before           after              + anchor, on the edge the spine's inserters touch
 v i+M M M i v    v i+N N N N i v
 v . M M M . v    v . N N N N . v    the spine (left) and its side of the column never move
 v . M M M . v    v . N N N N . v
 v i+M M M i v    v . N N N N . v    two out, one in, from the tail; the rest keeps running
 v . M M M . v    v i+N N N N i v
```

**Room in new plans: no by default.** Pitch 4 for 3x3 machines makes the owner's red block 36 rows instead of 31 (16% more ground and belts); pitch 5 makes it 41 (32%). That buys a case that is rare and that a re-tile handles anyway. The record has a `room` field so one plan kind can opt in. The candidate is burner furnace rows, since 2x2 to 3x3 is the commonest size change, but that should be measured first.

**What else the anchors serve:**
- **Outposts:** drills tile along a belt by anchor and pitch, and a bigger drill re-tiles the same way.
- **Poles:** the pole owner gets each cell's free tiles from the records and runs again after a re-tile.
- **Blueprints:** a block exported with `blueprint_snap_to_grid` set to the plan's grid can be stamped by the owner along the bus without overlapping.

## 4. With production running

- **Modules:** walked to and inserted into the module inventory, replaced ones taken out. The machine never stops.
- **Same box:** one owner, `build_site.replace`. It records recipe, direction, mirroring, modules, filters, bar, contents and crafting progress; fast-replaces with the engineer as the character so nothing spills; then sets back what the game did not keep. What doesn't fit goes to the inventory. `shut_in`'s own snapshot and put-back (audit row 1) moves here.
- **One at a time:** each change is one job step. After it, the machine must work again within a few seconds. If it doesn't, that step is undone with the old item still in the inventory, and the plan stops with the reason.
- **Robots:** `order_upgrade` when a network covers the entity and holds the item (the standing rule). By hand otherwise. Modules by robots later.
- **Re-tile:** the tail's inserters are picked up, two machines come out, one goes in, its inserters and the outer strip are placed, then the next pair.
- **Failure, death, load:** the plan is in storage as steps that each look at the world first ("is the target already standing here?"), so it resumes by reading. A record taken before a non-fast replace is stored until that step is verified. Items lost with a corpse wait for the existing recovery.
- **Other people's things:** the request covers entities of the asker, the owner, and whoever the single access rule allows (audit row 15). The rest are counted and skipped: "2 machines are Bob's, not touched". `hands_off` chests are neither taken from nor replaced.

## 5. The request and the answers

No new tool. `goal` gets one action and one argument:
- **`goal improve`** with `id` (a goal of ours) or `x, y` (the mark, any standing group); `per_second` when a rate is named; `aim`: output (default), energy, inputs or pollution.
- **`goal status` with x, y** on a group that is no goal reads it and changes nothing: the answer to "what limits my red science?".
- `mine_patch` outposts are goals already, so the same call serves "more iron from this mine".

**First answer, immediate:**
> Red science at (52,30): 0.83/s now, limited by the inserter taking cards out at (50,13), which moves 0.83/s of the 1.25/s the card machine makes. Options: a fast inserter there, 1.25/s, 1 item, +33 kW; a second inserter beside it, 1.21/s, 1 item. Taking the fast inserter (crafting it). Next limit after that: the card machine at 100%; 11 machines to the next tier would give 1.87/s and need 0.6/s more iron than the line has left. Not taken.

**For energy:**
> The iron mine at (210,-40): 8 drills, 720 kW. Efficiency modules: 16 in stock, two in each drill save 432 kW; the third saves 144 kW more for 8 more modules, which the stock doesn't hold. Taking two each.

**After:** the baseline is measured while items are gathered. The result is measured over a game minute as goals are, then `goal_done`:
> Red science: 0.83 to 1.24/s measured (planned 1.25). Changed 1 inserter; 1 inserter returned to the inventory.

If the measured gain is under half the planned gain, the event is `goal_blocked` with both figures and the limit read afterwards.

## 6. Files, passes and cases

| File | Owns | Lines |
|---|---|---|
| `production/group_read.lua` | A standing group as the check's plan table; the status sample | 350 |
| `production/improve_options.lua` (pure) | The fixes for a limit; module and box rules | 400 |
| `production/improve_plan.lua` (pure) | The loop, scoring by aim, cost, the steps | 300 |
| `production/improve_run.lua` | Steps one at a time, verify, undo, robots, measuring | 350 |
| `production/improve_retile.lua` (pure, later) | A run re-tiled with another size | 250 |
| `job/build_site.lua` | `replace`, shared with `shut_in` | +80 |
| `block_facts.lua`, `block_check.lua`, `tools_goal.lua`, catalog | Effects, slots, energy, emissions, upgrade groups; power and pollution in the check's result; the action | additions |

**Needed from the work in flight:**
- `find` must return the entity list with the group's edge.
- The inserter owner must give rate by prototype, quality and hand size.
- The pole owner must accept "these tiles are taken" and run again.

| Pass | Builds | Case that proves it |
|---|---|---|
| 1 | Reader, limit, `goal status` at a mark; changes nothing | The owner's red block on a copy: names the card inserter at 0.83/s, and the status sample agrees. A block starved by its line: says the limit is outside. |
| 2 | Inserters and same-box machines, `build_site.replace` | The red block: one fast inserter, at least 1.2/s measured. A column to the next tier: recipes kept, items before equal items after plus inventory. |
| 3 | Modules and the four aims | An iron outpost: speed modules raise ore a second and the power check holds; productivity modules are taken only in drills with slack; "use less power there" puts efficiency modules where the draw is. |
| 4 | Cell records in new plans, re-tile, new block beside | Circuits from four 3x3 machines re-tiled to three 4x4. A 5x5 machine with another recipe: answers with a new block, and the old one stands until the new one is measured. |
| 5 | Robots, bigger drills, fluid lines, labs, blueprint export | A covered block upgraded by `order_upgrade` with nothing built by hand. |

**Smallest first release worth it:** passes 1 to 3. I agree with your guess and would add the energy aim, since it costs only a scoring line once modules exist. Pass 1 alone is already useful to the owner: it would have named the inserter.

## Not verified

- **Script fast replace:** whether `create_entity` with `fast_replace` and a character keeps recipe, modules, contents and progress as a player's does. `build_site.replace` is written to not depend on it, but the cost of each swap does.
- **Quality swaps:** that fast replace and `order_upgrade` accept the same name at another quality, and `order_upgrade`'s exact arguments.
- **Quality and power:** that a better-quality machine draws no more.
- **Module numbers** (the 20% consumption floor; the kilowatts and percentages in the examples) and the 4x4 plant's speed and productivity.
- **API names:** checked in `runtime-api.json` (2026-12-23), all there: the recipe's `allowed_effects`, `allowed_module_categories` and `maximum_productivity`, `get_module_effects(quality)`, `emissions_per_second`, the entity's bonuses, `order_upgrade{target, force, player}`, and per prototype what quality changes (`quality_affects_energy_usage`, `quality_affects_module_slots`, `quality_affects_max_speed`...). `can_fast_replace` takes no quality.
- **A full inventory:** with `spill = false` and no player, `create_entity` deletes what a fast replace gives back and doesn't fit. Room is checked before each swap.
- **Belt lanes:** `drop_target` on a belt gives the belt, not the lane. The lane has to come from the drop position, which I did not test.
- **`status` as evidence:** it is one instant. How many samples make it reliable is for pass 1 to measure.
- **The insert job:** whether it reaches module inventories today.
- **The 0.72** for two inserters on one lane is one measurement, on the owner's block.
- **Room for furnace rows** and the 25% threshold for a re-tile are judgement, not measured.
