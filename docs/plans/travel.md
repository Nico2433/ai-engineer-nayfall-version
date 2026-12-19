# The engineer travelling by rocket (post 0.2.79)

Proven in the engine (Factorio 2.1, Space Age) with a script-owned `character` that has NO player. A disposable probe did this; its
facts are what the feature stands on.

| Question | Answer |
|---|---|
| Can it ride silo → platform? | Yes: `rocket-silo.launch_rocket(destination, character)` puts it in the pod (`c.cargo_pod`). Returns false when no rocket is ready. |
| Same entity on arrival? | Yes: same `unit_number`, inventory, armor with its grid, `valid` all the way, `flight_height` 0. It changes surface at the pod's transition (about 700 ticks up, 700 down at normal speed). |
| Pod to the hub (`{type = station, station = hub}`) | It ends **inside the hub** (`c.hub`, position 0,0), like a player. Same-surface `teleport`, `walking_state` and `pod.set_passenger` do nothing for it there. |
| Pod to a surface position on the platform | It stands and walks on the platform (`c.hub` nil). The feature does not use this: the owner's rule is "in the hub, never walking about". |
| Way out of the hub | A player has `LuaPlayer.land_on_planet`; a character has no such action. By script, in one tick: make a pod at the hub (`hub.create_cargo_pod()`), `teleport` to another surface and back beside the hub, `pod.set_passenger(c)`, then `pod.cargo_pod_destination`. It is never seen outside; a failed `set_passenger` leaves it beside the hub ("outside") and a pod to the hub station puts it back (proven). |
| Down | `cargo_pod_destination = {type = surface, surface, position}`: lands near the position (no landing pad needed); `{type = station, station = cargo-landing-pad}`: lands beside the pad. Same entity. |
| Hatches | `hub.create_cargo_pod()` returns nil when no hatch is free (a hub with 6 hatches gave 2 pods at once). |
| `force.unlock_travel_to_space_platforms` | Only gates players/UI: `launch_rocket` with a character works with it false. The feature honours it as a rule. |
| Inventory | The engine lets a character carry anything (50 plates and power armor arrived intact). The owner's rule is stricter (a player takes only what is equipped): the feature empties the pack, ammo slots and trash into chests first. |
| Platform deleted with it aboard | The character becomes invalid (`rec.entity.valid` false): handled as a death by the ship (`ship.lost`). |
| Save and load in the hub | Still in the hub afterwards (test `travel`). |

Proven later (test `travel-flight`): a ship that really flies (a minimal platform, a thruster fed by script, hub and thruster made unbreakable and asteroid chunks
cleared by script because nothing defends it; Nauvis to Vulcanus takes about 8000 ticks) with engineers aboard; **a hub holds several passengers** (three
characters at once); the game itself makes a planet's surface when the ship arrives there (nothing of ours is needed first); `fly` stopped halfway, the ship's own
schedule, and `fly` the other way with two engineers leaving at once while the owner edits the schedule: our temporary stop goes, his edit stays; a paused ship is not
unpaused (it says so); qualities and a spoilable (spoilage kept) go into the chest; the wiki agrees with the owner's rules (a character takes only its worn armor and guns, a
deleted ship returns the player to the planet it came from). A fresh platform starts paused. Characters inside a hub are not found by `find_entities_filtered`.

Not proven: mods' platforms; a player aboard the same ship (no player in the harness); multiplayer ("travel with Nico"); death rules for players on another planet (the docs
are silent: the engineer comes back on the planet it died on, with a pistol and two magazines).

Where it lives: `crew/ship.lua` (platforms, silo, `rec.travel`, per-surface build-order state, `leave_hub`, `lost`), `job/kind_travel.lua` (the job),
`crew/memory.lua` (`ship`, the index grouped by surface), `core/where.lua` (`aboard`), the gates in `tool/tools.lua`, autopilot, tasks, corpse, chart
and the defense upkeep. Test: `cargo xtask test travel`.

## Who may ask (owner's decision, 2026-12-19)

Whoever may talk to the engineer (`util.may_use`; the blacklist wins) may send it on a trip, name its ship, use `fly` and set what it remembers; the owner is told
in one line when a guest does (`memory.told`). `fly` still moves only the ship remembered as the engineer's, one claim a ship (`storage.ship_claims`), and the
schedule is put back (our stop is known by its wait: 3600 or, for a ship called down, 36000 ticks plus the engineer's id). A paused ship is never unpaused. Landing: another pod
in the air, or someone standing where the pod would come down, makes it wait in the hub (a pod killed an engineer in a first test); after landing it steps aside.
