# Plan: patch-fitted mining outposts (2026-11-30)

By GPT (oracle). Ideas from Mining Patch Planner (MIT, (c) 2021 Rimbas); no code copied (if code is ever adapted, ship its MIT notice).

1. Fit an existing belt line to an irregular patch (belt_line.lua): explicit drill slots along the belt; compact row stays the fast path; on failure shifted starts and bounded skipped slots in the four frames; partial target-ore coverage allowed, never a second resource; rank by drills placed, distinct target tiles in reach, fewer belt tiles, coordinates. Keep the stepped cursor, budgets, old layouts, NO_FUEL_SITE. Done: a crescent fixture with no legal compact row delivers the requested plates/min.
2. Rate-sized ore field to a new chest (outpost.lua via goals/cells): the connected patch at a position; two short shifted rows sharing one outlet when one row fails; sized from prototypes; lane and chest throughput checked. Done: a diagonal fixture builds two rows and delivers ore into one chest; nearby unselected patch untouched.
3. Power and fuel as acceptance checks: electric drills with poles ranked by covered drills and wire reach to a powered network (cells.network_poles/pole_line); burner drills fed from a fuel lane by inserters, startup fuel, ore-only outlet. Done: fewer poles than drills where sharing fits, all drills powered; burner field fuelled from its lane with only ore in the chest.
4. One tool call: mine_patch(resource, per_minute?, position?, destination?) in catalog/tools (and app/test/tool-catalog.ts), through the owner goal ledger; offered only where supported patches exist; completion names what was built and the measured delivered ore/min (chest gain over a game minute).
5. Destination ports later: route the outlet to a declared ore input (belt_route), reserved strips, NO_ROUTE before building.

Nauvis build order unchanged. Defaults (owner may revisit): new chest by default; electric when a powered network is reachable, else a fuel-feasible burner field; explicit blocker instead of building under rate or picking another patch; burner fuel chest refilled by the engineer.
