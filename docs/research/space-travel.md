# Space travel without a player

What the engine does (Factorio 2.1, Space Age) with a script-owned `character` that has no player, proven in throwaway games and by the suites `travel` and `travel-flight`. The feature is in `crew/ship.lua` and `job/kind_travel.lua`; who may ask for a trip is in [../decisions.md](../decisions.md).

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
schedule, and `fly` the other way with two engineers leaving at once while the owner edits the schedule: our temporary stop goes, that edit stays; a paused ship is not
unpaused (it says so); qualities and a spoilable (spoilage kept) go into the chest; the wiki agrees with the owner's rules (a character takes only its worn armor and guns, a
deleted ship returns the player to the planet it came from). A fresh platform starts paused. Characters inside a hub are not found by `find_entities_filtered`.

Not proven: mods' platforms; a player aboard the same ship (no player in the harness); multiplayer; death rules for players on another planet (the docs
are silent: the engineer comes back on the planet it died on, with a pistol and two magazines).

## How the mod uses it

`fly` moves only the ship remembered as the engineer's, one claim per ship (`storage.ship_claims`), and puts the schedule back: our stop is known by its wait (3600 ticks, or 36000 for a ship called down, plus the engineer's id). A paused ship is never unpaused. Another pod in the air, or somebody standing where the pod would come down, makes it wait in the hub (a pod killed an engineer in a first test); after landing it steps aside.
