# Plan: tool filtering and compact tools for the small local model (2026-12-03)

Step C of planet-only-context.md: hide a tool only when the whole action is impossible here (ids from the mod, no English parsing), local models only, refreshed between turns; Claude keeps a static catalog. Most savings come from shorter descriptions, not from guessing.

Offer policy (local): core tools always (goal, research, steps, queue, stop, queries, jobs). `mine_patch` hidden when the surface has no eligible patch (existing world facts; unknown = offered). `recover_corpse` hidden when this engineer has no corpse record. `build_ghosts`, `marks` kept. Cheat tools: existing profile + map + owner gates; presentation snapshotted per turn, authorization always live. No `tools` meta-tool in v1.

1. Eval parity and baseline: one world-to-facts decoder shared by main.ts, Runner.refreshWorld and the eval (the eval omits static.patches at startup); record per-request tool count, tool bytes, prompt tokens, request count; baseline after the fix.
2. Local copy: optional `short_description` in catalog.lua (+ tool-catalog.ts), used only for provider local; names, schemas, order unchanged; the job-replacement/event rule stated once in local instructions; keep the distinctions that prevent wasted calls (give/insert obtain items; counted take waits; goal = sustained; follow_me vs come_to_me; forced recovery needs approval).
3. Mod names unavailable actions: optional `unavailable_tools` ids (patch eligibility from static facts; corpse absence from the engineer record on poll); missing data = unknown.
4. Freeze the offer per turn: today `Agent.offered` filters Claude and CLI too: make the selector local-only; Claude's catalog stays static across planets/corpse at fixed permissions; stage facts during a turn, select once before the next run; same selection for warm-up, requests and localRoom; full catalog for steps/queue validation.

Release gate: all six eval scenarios five times per arm (30 runs), alternating baseline and candidate, same model and settings; ≥20% lower sum of per-scenario median prompt tokens, no scenario with fewer successes, no more impossible actions; ≥30% smaller serialized local tool definitions; Claude tool bytes unchanged across surfaces. Needs the owner's local key for the eval.
