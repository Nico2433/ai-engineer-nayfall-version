# Searching the base: where it is made and stored

For the version after 0.2.80. `find` answers like a player's Ctrl+F, a line per group.

## Index (`production/index.lua`)

Facts only, per force and surface: machines by product (furnaces, assemblers, drills), stores by item (chests,
machine and tower outputs). No rule about who may take what: each caller re-reads the live entity and applies its own.

Its own reading, not `base_supply`'s cells: those cover 64 tiles round an engineer, exist only with the setting on and
keep only what qualifies as a source.

- `get(surface, force)`: the reading, or nil and `{done, total}`. `stores[item]`, `machines[product]`.
- `groups(data, tag, list, gap)`: the groups of a list of that reading, or nil and `{done, total}`.
- Built when asked: up to 2,500 within the call, else 500 a tick (grouping 300 a tick). Reused 10 s, dropped after 60.

`base_supply.far` (0.2.80) and `arm_better`'s `stored` are meant to become calls to it.

## Groups (`core/group.lua`)

One owner of the rule: same name, same product, within 5 tiles, by chain (chests: touching). `chain` walks from one
machine (ping text, taking from a group), `cluster` does a list in hand (search).

## Texts

`made`: `3 assembling-machine-1 making iron-gear-wheel, x 9 to 22, y -1 to 2, nearest at (10.5,0.5) (10 tiles), all no power, your force's`
(`, 1.5/s` while working). `stored`, `ghosts` likewise. Nearest first, five groups, then `and N more`.

## The setting

`find` sees with `ai-engineer-use-force-production` off too, as Ctrl+F does. Taking from a group follows the setting
and `base_supply`'s rules (floors, hands_off, reservations, other engineers).

## Cost (headless, 5 CPU cores' quota; `cargo xtask test search` prints it)

| Entities | First call | find after | Ticks | Worst tick |
|---|---|---|---|---|
| 1,500 | 7 ms | 3 ms | 0 | - |
| 50,000 | 22 ms | 11 ms | 100 reading, 134 grouping | 23 ms |

A 50,000 reading sits in `storage` for up to a minute, so an autosave in that minute is bigger (not measured).

## Group take

`take` with an item on a line (a ping there, or x, y on no building) takes round the whole line until it has the count. The
same five minutes without a craft as `insert` ends it. A line is taken as one with the setting on, leaving one in each
machine and skipping goal-reserved ones, or where the owner pinged (theirs to give: no floor, reservations aside).
Never a goal's fuel loop or another engineer's machines.

## Passes

1. Search (`find`). 2. Ping text. 3. `goal add` notice. 4. Taking from a group.
