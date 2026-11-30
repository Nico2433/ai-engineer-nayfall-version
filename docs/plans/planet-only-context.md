# Plan: the model only sees the planet it is on (2026-11-29)

Decision: [../decisions.md](../decisions.md) "The model only sees the planet it is on". Plan by GPT (oracle); order chosen by the owner: B first.

## B. Prompt describes this planet (first commit)
- Move Nauvis/vanilla playbook out of the shared text: `app/src/prompts/core.md` (transport, trees/rocks, fuel, fish/nests/turrets, drill footprint), `app/src/agent.ts` (give/insert playbooks: wood/stone/coal/ore, coal loop, labs, biters), `app/src/runner.ts:40` (keep-busy notice naming the coal belt and power plant). Nauvis specifics live only in `nauvis.md`.
- Tool descriptions in `mod/scripts/catalog.lua` (mirrored in `app/test/tool-catalog.ts`): describe operations and contracts, no Nauvis examples. Names, schemas and semantics unchanged.
- `world.brief` starts with one static "how this planet works" sentence from prototype evidence (`source_summary`): patches, seed -> plant -> products tied to the surface (map generation, planting tiles plus surface conditions, or a planet-linked mine trigger naming the plant), ore-dropping nature, recycling with salvageable nature. Never from dynamic state. Expected first sentences:
  - Nauvis: "Standard start: mine iron-ore, copper-ore, coal and stone from patches."
  - Gleba / Gleba Reborn: "Grow and harvest fruit from seed; gather starting ore from stromatolites and stone from patches."
  - Lignumis: "Harvest wood and grow more trees from seed; peat and stone also come from patches."
  - Obsidiax: "No resource patches: harvest mature rock plants for materials and grow more from seeds."
  - Fulgora / Fulgora Extended: "Gather scrap from patches and salvage ruins; recycling turns scrap into other materials."
  - Unknown/ambiguous: list established sources only.
- Drop the blanket "No iron-ore, copper-ore, coal" line; state positive sources.
- Tests: the seven sentences; same bytes after harvesting, moving home, research, static cache rebuild; an unassociated seed doesn't make a planting world; serialized requests on Obsidiax (incl. keep-busy on and local nudges) carry no drill/coal-loop/tree-for-wood/steam instructions; Nauvis keeps them via its pack.
- Cache: one prefix change on rollout; stable afterwards.

## A. Starting kit per planet
Deterministic selector in `engineer.lua` `give_kit` from the spawn surface (reach: drills, present, makeable, surface_ok, fuel_for): a drill only with a usable nearby patch, a furnace only with a local smelting recipe and usable fuel, a native seed when planting is the way. Nauvis exactly as today. Never re-award or strip. **Done** (`engineer.kit`): Nauvis burner drill, stone furnace, wood; Gleba and Gleba Reborn burner drill (stone patch), stone furnace, wood, jellynut-seed; Lignumis burner drill, stone furnace, wood (lumber uses it); Obsidiax stone furnace and wood (no drill; its chest has the seeds); Fulgora nothing (no fuel); Fulgora Extended burner drill and stone furnace (solid fuel from ruins). Before, every start got the drill Obsidiax's model tried to place. Lignumis's wood-science goal stays close to its 40-minute limit (passed at 38.7). Owner choice: no duplicate gift where a starter chest already supplies it (recommended).

## D. Tool results and hints
`observe` shows plants in nature; `how_to_get`, `craft`, `lab_note`, `hand_mining_check`, `steps` validation, and the underlying jobs/bootstrap paths use real local sources, fuel and power; no vanilla build-order preview where it doesn't apply; `items`/`recipes`/`plan` filtered by surface, off-world items only as imports. Mod texts B left alone (tool results, not the prompt): `tools.lua` ~627 "you build drills for it first, by themselves" (mine's over-10 refusal), `jobs.lua` ~1320 give/insert "Not started yet: … You're building the drills for it now (…)". **Done** (CLAUDE.md, prompts bullet; `test:planets` `checkAdvice`): the behaviour behind those texts changed with them (`reach.drilled_here` for the starter's own drill plus `jobs.starter_fuel`: no hand limit or drills-first order unless the starter could build and fuel its drill on a patch near home), fuel from `goals.burner_fuel`/`fuel_ask`. Nauvis keeps its limits and behaviour; a few shared texts were reworded there too (CLAUDE.md lists them). Left: keep-busy's build order itself still tries its vanilla steps off Nauvis.

## E. Planting awareness
Profile/status: seed -> plant -> products, tower item; grows here / seed obtainable / tower usable / in starter supplies (tower accepted_seeds, tiles, surface, fuel). Goals harvest and wait but don't farm; next: one tested plant/harvest/replant cycle before advertising farming. **Done** (CLAUDE.md, world.lua planting; `checkPlanting` in `test:planets`; plant goals in `test:planet-goals`): `reach.planting` (grows here, seed from held/starter chest/harvested/makeable, tower by accepted_seeds with supplied/unlocked/makeable/fuel or power/usable), a "Planting:" clause after imports (Gleba, Gleba Reborn, Lignumis, Obsidiax; none on Nauvis and Fulgora), `reach.planted` checks accepted_seeds, plant sources and goals say they harvest existing plants (NOT_MADE for a plant product).

## C. Filter actions
No drill-only tool exists; keep multipurpose tools. Hide a tool only when a whole action is impossible here, with unavailable tool ids from the mod (no English parsing); local models only, refreshed between turns. Owner decision later: a planet-exclusive tool would need a per-capability static catalog for Claude (cache miss on travel only).

## Later question for the owner
History on travel: "only this planet" may mean starting a fresh local-world history on a surface change (keeping the owner's open request).
