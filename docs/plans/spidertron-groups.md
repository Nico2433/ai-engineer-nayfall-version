# Several spidertrons at once (design, not built)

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

## Today, with one

`drive` sends the one named or nearest, by remote when nobody is in it. `clear` rides one: it chooses by the estimate
(`clear_vehicle.vehicle_plan`), boards, circles the group, switches the spidertron's own aim off while area ammo could reach
something of ours, and puts the owner's setting back afterwards. `memory vehicle` remembers one under a name.

## How the model would name several

No new tool.

- `drive` and `clear` take `vehicle` as today. A value naming a kind (`spidertron`, or a modded prototype's name) with a new
  `all: true` means every free one of ours of that type on the surface.
- A remembered name, a label (`entity_label`) or a list of either picks particular ones.
- When the owner asks with spidertrons selected, `spidertron_remote_selection` is "these": the observation of the asker would
  list them.

"Free" is `vehicle_route.taken`: nobody sits in it and no other engineer's job has it. The ones left out are listed with why.

## Whose

Only the engineer's force, and only those the owner gave it: remembered ones, or those named or selected in the request.
`all: true` is an owner's word, never the engineer's own choice: a base's parked spidertrons have jobs the engineer can't see.

## Moving without piling up

Give each its own destination round the target: a ring with the spots 6 apart, in unit-number order, so it is the same on
every peer.

One job, one result: it ends when all have arrived or stopped, and lists each one that didn't and why.

## Ammo and health

Read per spidertron (ammo slots, trunk, health, shields in the grid). Load each from its trunk, and from the engineer only
those within reach, as a player would: no ammo moves at a distance.

## What `clear` would do with a group

Spidertrons fire by themselves, so a group needs no one aboard: the way a player attacks with them.

1. Estimate the group (the sum of their guns and health) with `clear_estimate`; refuse what it can't beat.
2. Refuse area ammo where its blast reaches anything of ours, and switch that spidertron's own aim off there.
3. Walk them to spots just inside their range, spread on an arc outside worm reach where the ranges allow.
4. Watch every few ticks: pull one out below 40% health or out of ammo, as the ride does today.
5. Bring them back, restore each targeting setting, and report losses per spidertron.

The engineer may ride one of them or stay home. Riding adds nothing to the others' fire.

The `drive` tool's text says guns can't be fired by remote. That is true for cars and tanks, not for a spidertron with its
own targeting on: it needs saying when this is built.
