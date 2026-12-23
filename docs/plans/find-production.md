# Searching the base: where it is made and stored

For the version after 0.2.80. `find` answers like a player's Ctrl+F, a line per group.

## Index (`production/index.lua`)

Facts only, per force and surface: machines by product (furnaces, assemblers, drills), stores by item (chests,
machine and tower outputs). No rule about who may take what: each caller re-reads the live entity and applies its own.

Its own reading, not `base_supply`'s cells: those cover 64 tiles round an engineer, exist only with the setting on and
keep only what qualifies as a source.

- `get(surface, force)`: the reading, or nil and `{done, total}`. `stores[item]`, `machines[product]`, `ghosts[name]`.
- `groups(data, tag, list, gap)`: the groups of a list of that reading, or nil and `{done, total}`.
- Built when asked: up to 2,000 buildings within the call, else chunk by chunk, 75 a tick (grouping over 1,500: 60 a
  tick). Reused 10 s, dropped after 60.

`base_supply.far` and `arm_better`'s `stored` stay as they are: both answer within the call from live counts, and the
index does that only up to 2,000 buildings, from a reading up to 10 s old.

## Groups (`core/group.lua`)

One owner of the rule: same name, same product, within 5 tiles, by chain (chests: touching). `chain` walks from one
machine (ping text, taking from a group), `cluster` does a list in hand (search).

## Texts

`made`: `3 assembling-machine-1 making iron-gear-wheel, x 9 to 22, y -1 to 2, nearest at (10.5,0.5) (10 tiles), all no power, your force's`
(`, 1.5/s` while working). `stored`, `ghosts` likewise. Nearest first, five groups, then `and N more`.

## The setting

`find` sees with `ai-engineer-use-force-production` off too, as Ctrl+F does. Taking from a group follows the setting
and `base_supply`'s rules (floors, hands_off, reservations, other engineers).

## Cost (headless, 2 CPU cores' quota; `cargo xtask test search` prints it)

| Buildings | First call | Ticks | Median tick | 99th | Worst |
|---|---|---|---|---|---|
| 1,500 | 1.4 ms | 35 | 0.2 ms | 0.5-2.6 ms | 0.5-2.6 ms |
| 50,000 | 1.7-2.0 ms | about 1,500 (25 s) | 0.3 ms | 2.1-2.3 ms | 13-17 ms |

At 50,000, 6 or 7 ticks of a search go over 4 ms. A control loop running none of the mod's code, but allocating like a
tick does, pauses up to 12 ms there too (Lua's garbage collector); one allocating nothing never passed 0.8 ms.
`find_entities_filtered` over all 50,000 at once is 17-20 ms, hence the slices: regions of 4x4 chunks, 400 units in the
call (answered there when that is all of it), then 75 a tick. A surface of many chunks takes ticks however few its
buildings: a region looked at is 1 unit and 0.25 a chunk. Which regions have chunks is kept in `storage.ground` (made at
init and on a mod change, added to on `on_chunk_generated`): listing 15,000 chunks took 30 ms. A chunk a script marks
generated without that event isn't looked at until the next mod change.

A reading in `storage` (up to a minute) makes a 50,000 save 2.7 MB instead of 1.5, and 140 ms instead of 67.

A real save with 244 mods (2,000 entities, 578 of them read): first call 12-35 ms, read whole, before the slices.

A copy of a late Obsidiax world (`find iron-plate`, two runs after, one before):

| Surface (buildings, chunks) | First call before (read whole) | First call after | Ticks until answered | Worst tick after |
|---|---|---|---|---|
| Cerys (1,772, 3,395) | 14.6 ms | 1.6-1.7 ms | 45 | 3.3 ms |
| Obsidiax (1,077, 1,976) | 18.9 ms | 3.2-3.8 ms | 32 | 2.7 ms |
| Crucible (351, 14,636) | 30.5 ms | 2.8-3.0 ms | 72 | 2.7 ms |

One of the two runs had two ticks of 23 ms that the other didn't.

## Group take

`take` with an item on a line (a ping there, or x, y on no building) takes round the whole line until it has the count:
a round once there are 5 a machine (or all still wanted), or half a minute after the last one. The same five minutes
without a craft as `insert` ends it. Two engineers never walk to the same machine. A line is taken as one with the
setting on, leaving one in each machine and skipping goal-reserved ones, or where the owner pinged (theirs to give: no
floor, reservations aside). Never a goal's fuel loop or another engineer's machines.

## Passes

1. Search (`find`). 2. Ping text. 3. `goal add` notice. 4. Taking from a group.
