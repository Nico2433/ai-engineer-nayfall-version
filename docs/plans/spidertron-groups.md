# Several spidertrons at once (built on `vehicles-next`, not released)

A player selects several spidertrons with the remote and sends them together. The engineer handles one. This is how it would
handle several, as a player does. By entity type `spider-vehicle`, never by name, so modded ones count. No cars (a player can't
command several without a mod) and no other mod's fleet interface.

## What the game gives a script

| What | Use |
|---|---|
| `autopilot_destination`, `add_autopilot_destination`, `autopilot_destinations` | Send one somewhere, or queue a path. Writing `nil` stops it. A spidertron walks straight; there is no path search, and wide water stops it. |
| `follow_target`, `follow_offset` | Follow an entity (the engineer, or another spidertron). The offset is randomized when the target is set. |
| `vehicle_automatic_targeting_parameters` | Two switches: fire by itself without a gunner, and with one. The owner's own settings. |
| `get_driver`, `speed`, `health`, `grid`, the trunk and ammo inventories | Who is in it, and each one's state. |
| `LuaPlayer.spidertron_remote_selection` | What a player has selected with a remote in hand. |
| `entity_label`, `color` | The name the owner gave it in the game. |

A script needs no remote item. As today (`vehicle_remote.remote_locked`), nothing is sent before a player would have the remote.

## Measured (vanilla spidertrons sent by script, 2.1, 1,800 ticks to settle)

| Order | Closest pair, tiles (2 / 5 spidertrons) |
|---|---|
| the same destination | 0.08 / 0.12: they stand inside each other |
| own spots on a ring, 4 apart | 4.02 / 3.45 |
| own spots on a ring, 6 apart | 6.45 / 5.81 |
| `follow_target` on one character | 0.85 / 2.14 |

Each ends about 1 tile off its spot. With 40 tiles of water in the way they stop at the shore, speed 0, **the destination
still set**: arrival is judged by distance, and "stopped" by standing still. So each gets its own spot, 6 apart, and
`follow_target` isn't used to move a group.

## How it is named

`drive` and `clear` take `vehicles` (names or labels), `selected: true` (the asker's remote selection) or `all: true` (every
one given to this engineer; with `vehicle`, only of that kind). A single `vehicle` works as before: `clear` boards it.
The ones left out (occupied, another engineer's, not given by the owner, not found) are listed with why.

## `drive` with several

Each gets its own spot on a ring round the target, neighbours 6 apart. One job; the result lists who arrived and who didn't
and why. Stop halts them all.

## `clear` with several, nobody aboard (`combat/clear_fleet.lua`)

- The estimate (`clear_vehicle.fleet_plan`) adds their fire, counts only the ammo in their slots (none moves from afar) and
  refuses if that doesn't cover the group or the damage on one of them would pass 60% of its health.
- That damage is a worst case (`clear_fleet.worst`): one spidertron takes everything while the targets die one after
  another, every worm that reaches a spot or the way there and back (of this nest or another) spitting all the while, one
  spit more in the air. It comes out about 3 times over what was taken where behemoth worms reach, and far more over
  among medium worms, so a very large field of worms can be refused that they would have taken.
- Area ammo whose blast would reach something of ours keeps that spidertron home.
- They stand on an arc at their standoff, turned away from other worms, and fire with their own targeting switched on.
- Below 40% health or out of ammo one goes back where it came from; all go back when it is over. A stop or the engineer's
  death halts them where they stand. However the job ends or is put aside, each targeting setting is its owner's again.

## Limits

- Big and behemoth worms reach farther than rockets: no spot is outside their reach then.
- No path search: water or cliffs on the way stop them.
