# Plan: patch-fitted mining outposts (2026-11-30)

By GPT (oracle). Ideas from Mining Patch Planner (MIT, (c) 2021 Rimbas); no code copied (if code is ever adapted, ship its MIT notice).

1. Fit an existing belt line to an irregular patch (belt_line.lua): explicit drill slots along the belt; compact row stays the fast path; on failure shifted starts and bounded skipped slots in the four frames; partial target-ore coverage allowed, never a second resource; rank by drills placed, distinct target tiles in reach, fewer belt tiles, coordinates. Keep the stepped cursor, budgets, old layouts, NO_FUEL_SITE. Done: a crescent fixture with no legal compact row delivers the requested plates/min.
2. Rate-sized ore field to a new chest (outpost.lua via goals/cells): the connected patch at a position; two short shifted rows sharing one outlet when one row fails; sized from prototypes; lane and chest throughput checked. Done: a diagonal fixture builds two rows and delivers ore into one chest; nearby unselected patch untouched.
3. Power and fuel as acceptance checks: electric drills with poles ranked by covered drills and wire reach to a powered network (cells.network_poles/pole_line); burner drills fed from a fuel lane by inserters, startup fuel, ore-only outlet. Done: fewer poles than drills where sharing fits, all drills powered; burner field fuelled from its lane with only ore in the chest.
4. One tool call: mine_patch(resource, per_minute?, position?, destination?) in catalog/tools (and app/test/tool-catalog.ts), through the owner goal ledger; offered only where supported patches exist; completion names what was built and the measured delivered ore/min (chest gain over a game minute).
5. Destination ports later: route the outlet to a declared ore input (belt_route), reserved strips, NO_ROUTE before building.

Nauvis build order unchanged. Defaults (owner may revisit): new chest by default; electric when a powered network is reachable, else a fuel-feasible burner field; explicit blocker instead of building under rate or picking another patch; burner fuel chest refilled by the engineer.

## Status

- Commit 1 (not committed yet): `belt_line.step` tries compact rows first, then patch-fitted rows: explicit drill slots (each drill touching the target ore, never another resource), the first D from slot 0 with up to 4 skipped, in every corner and the four frames (shifted starts), the best 40 ranked by target tiles covered, shorter belt, coordinates, checked in full with the same stepped cursor, budgets (100 ranking candidates a call), feeders and NO_FUEL_SITE. Old layouts load unchanged (no `slots`). Crescent fixture (Nauvis, 68 tiles, 2 thick): no compact row, the fitted line delivers 60.2/min, lanes apart, no ore carried. Worst-case call 11.3 ms (8 drills, fuel drills, fitted phase included). The fixture's fitted row skipped no slot (partial coverage sufficed); skipped slots are exercised only by the search.
- Review fixes: ranked by the ore amount under the drills; each drill needs 2 game hours of ore at its mining rate; tiles under buildings can't hold a drill (read once at the phase's start); rows the compact phase rejected are left out unless it stopped by budget; ties by distance from home; `fed` warns a fitted line loses output as its edge drills run dry. Fixtures: the crescent with a 300-ore tile (no drill relies on it, partly covered drills), a strip with 2-tile gaps and a block with stone walls (a slot skipped). Worst-case call 4-13.5 ms.

## Owner note (2026-12-01)

An outpost need not cover the whole patch: the owner (or the model) can ask for less, e.g. a rate (items/s), a number of drills or part of the patch. `mine_patch` sizes the drills from that and leaves the rest of the patch free for later; covering the whole patch is only one option. Ghosts placed with Mining Patch Planner on part of a patch are built as they are by `build_ghosts`.
