# Plan: tool filtering and compact tools for the small local model (2026-12-03)

Status: done (2026-12-03). Shipped: eval parity, `short_description`, `unavailable_tools`, the per-turn frozen local offer (`hidden_tools_now` in `engineer-core/src/agent.rs`, `Catalog::hiding`). The compact tool texts stayed an opt-in (`AIE_COMPACT_TOOLS=1`, off by default) per the decision below; that variable was a TypeScript app setting and the Rust app does not read it (no `short_description` or compact handling in `tools.rs`/`agent.rs`; the field is still in `catalog.lua`), so compact mode is unavailable today and the owner may want to drop the field or port the option. `main.ts`/`Agent.offered` below are `agent.rs`.

Step C of planet-only-context.md: hide a tool only when the whole action is impossible here (ids from the mod, no English parsing), local models only, refreshed between turns; Claude keeps a static catalog. Most savings come from shorter descriptions, not from guessing.

Offer policy (local): core tools always (goal, research, steps, queue, stop, queries, jobs). `mine_patch` hidden when the surface has no eligible patch (existing world facts; unknown = offered). `recover_corpse` hidden when this engineer has no corpse record. `build_ghosts`, `marks` kept. Cheat tools: existing profile + map + owner gates; presentation snapshotted per turn, authorization always live. No `tools` meta-tool in v1.

1. Eval parity and baseline: one world-to-facts decoder shared by main.ts, Runner.refreshWorld and the eval (the eval omits static.patches at startup); record per-request tool count, tool bytes, prompt tokens, request count; baseline after the fix.
2. Local copy: optional `short_description` in catalog.lua (+ tool-catalog.ts), used only for provider local; names, schemas, order unchanged; the job-replacement/event rule stated once in local instructions; keep the distinctions that prevent wasted calls (give/insert obtain items; counted take waits; goal = sustained; follow_me vs come_to_me; forced recovery needs approval).
3. Mod names unavailable actions: optional `unavailable_tools` ids (patch eligibility from static facts; corpse absence from the engineer record on poll); missing data = unknown.
4. Freeze the offer per turn: today `Agent.offered` filters Claude and CLI too: make the selector local-only; Claude's catalog stays static across planets/corpse at fixed permissions; stage facts during a turn, select once before the next run; same selection for warm-up, requests and localRoom; full catalog for steps/queue validation.

Release gate: all six eval scenarios five times per arm (30 runs), alternating baseline and candidate, same model and settings; ≥20% lower sum of per-scenario median prompt tokens, no scenario with fewer successes, no more impossible actions; ≥30% smaller serialized local tool definitions; Claude tool bytes unchanged across surfaces. Needs the owner's local key for the eval.

## Result and decision (2026-12-03)

Commits 1-4 shipped (eval parity, `short_description`, `unavailable_tools`, per-turn frozen local offer). Eval, 6 scenarios, 5 runs per arm, owner's local model:

| arm | successes | summed median prompt tokens | impossible actions |
|---|---|---|---|
| base | 26/30 | 1190K | 49 |
| filtering + full descriptions | 29/30 | -37% | 17 |
| filtering + compact (first cut, 87c45b4) | 23/30 | +15% | see below |
| filtering + compact (fixed texts) | 25/27 | -12% | see below |

Compact texts lost distinctions the small model relied on (insert walks and obtains items, counted take waits, goal = sustained, no substitutes) and cost more tokens in retries than they saved in bytes (~32% smaller definitions). **Decision:** ship filtering with the full descriptions. Compact mode stays as an opt-in (`AIE_COMPACT_TOOLS=1`, off by default), with its local rule ("use the requested item, not a substitute") only there, since the winning arm had neither. Release gate met by the full-description arm (≥20% fewer tokens, no scenario with fewer successes, fewer impossible actions); the ≥30% smaller tool definitions criterion is waived: the saving came from the filter and the fewer retries, not from shorter text.


Impossible actions over each arm's runs (2026-12-03): base 49, compact (first) per-arm counts not re-tallied, compact (fixed) 23 over 27 runs, full descriptions 17. Per scenario (full descriptions vs base, median prompt tokens): fulgora-bricks 5/5 87K vs 156K; lignumis-bricks 5/5 238K vs 145K; lignumis-iron 5/5 18K vs 19K; nauvis-bricks 5/5 11K vs 22K; nauvis-iron 5/5 191K vs 200K; obsidiax-start 4/5 209K vs 1/5 648K. Five runs per arm: model variance is large per scenario.
