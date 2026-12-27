# Plan: tools by request, for small local models (written 2026-12-19, no code yet)

With thinking on, a 32K local model has about 6,000 tokens left for the conversation after instructions, tools and the reply reserve (`room.rs`). Can we save space and reduce wrong calls by offering fewer tools? See the [decision](../decisions.md#memory-and-conversation).

What exists: the world filter only (`hidden_tools_now`: `mine_patch` where no patch, `recover_corpse` with no corpse), chosen once per turn, local models only. Claude, the CLIs and OpenAI-compatible models keep the whole catalog.

## Initial estimate, 2026-12-19

The [catalog](../../mod/scripts/core/catalog.lua) has 36 tools in 0.2.80. The old estimate of 11,800 tokens was for 35 tools (name, description and schema as JSON, three characters per token). Measure again against [the fixture](../../rust/crates/xtask/src/suites/mod_catalog.json) before comparing options.

| group | tools | tokens |
|---|---|---|
| core | stop, inventory, observe, find, items, recipes, research, plan, remind_me, walk_to, mine, craft, take, give, insert, pick_up, place, goal, steps, queue, come_to_me, follow_me | 5,397 |
| combat | defense 630, fortify 640, clear 572 | 1,842 |
| blueprints | blueprint 786, build_ghosts 356 | 1,142 |
| memory | memory 909, marks 326, recover_corpse 298 | 1,533 |
| vehicles | drive | 618 |
| travel | travel | 467 |
| patches (world-hidden today) | mine_patch | 490 |
| cheats (own gate) | run_lua, cheat_items | 296 |

The core alone took about 5.4K. The savings depend on which other groups a turn needs and which tools the existing filters already hide.

## Options

**A. Keywords of the request.** The app picks groups from the owner's message (and the event kinds of an event turn) before the turn; the offer is frozen for the turn like today's.
- Cheap, deterministic, no extra model call, testable offline.
- English words only unless a table per language is kept; the owner and players write Spanish (the log has "Cancela la madera", "coloca una artillería"). A miss is silent: the tool the request needs isn't there and the model improvises with what it has (the 2026-12-03 failure mode: no substitute for a missing distinction).
- A request of several kinds ("arm yourself and clear that nest and then make plates") needs the union; a vague one ("do something useful", "continue") matches nothing.
- Pings and `[gps=…]` links can identify chests or nests on charted ground, but don't say what the player wants done.

**B. The model opens a group with a small meta-tool** (`tools(group)`, about 150 tokens listing the group names in a line each).
- Handles any language and mixed requests, since the model reads the request itself.
- Costs a call (about 1-2 s on the owner's GPU) and a turn step, and a 9B model sometimes won't call it and answers with words only, the exact failure the nudges exist for. The opened tools appear in the NEXT request: the tool list changes mid-turn.
- Tool lists changing mid-turn invalidate llama.cpp's cache from the tools on (see below), every time.

**C. Both with a safe fallback (recommended shape).** Keywords choose groups in advance (A). The meta-tool exists (B) and is always offered, listing only the groups not offered. A call to a hidden tool name (the model remembers names from the prompt or its history) is not "Unknown tool": the app opens that tool's group, tells the model in the result ("`defense` wasn't offered; it is now: call it again"), and the next request carries it. When no keyword matches, the whole catalog is offered (the safe default of today).

## The things any option has to settle

- **Languages.** Keywords per language (English, Spanish at least; the app already writes `[Your owner says]` text in whatever the player typed). A tool name in the text ("defense", "blueprint") matches in any language. When unsure the whole catalog.
- **Several kinds.** Union of the matched groups; more than three groups: everything.
- **Event turns** (`job_done`, `base_attacked`, `engineer_attacked`, `corpse_unsafe`, `reminder`): a fixed table from event kind to groups: attacks → combat, corpse → memory (`recover_corpse`), `job_done` of a job keeps the groups of the request that started it (kept in the turn memory of the agent), reminders → everything. An unmatched event turn gets the groups the previous turn had.
- **Nested calls.** `steps` accepts only `core/catalog.lua`'s `STEP_ACTIONS`, all in core. `queue` accepts jobs except `follow_me`, including jobs outside core. Keep those limits and full-catalog validation (`Catalog::validate`). Test the fallback with a queued job from a hidden group.
- **Prompt cache (llama.cpp).** The cache reuses the common prefix of the previous request; the tools come before the messages, so a changed tool list re-reads everything after it. Therefore: the offer is chosen once per turn, never changed inside a turn (A), and changed between turns only when the request kind changes; groups are appended in a fixed order and the core first, so a change at the end of the tools only re-reads the messages, not the system prompt and core. The meta-tool's mid-turn change (B/C) costs one full re-read of the conversation, bounded by the 6K room (a few seconds); accept it only on the fallback path.
- **The 2026-12-03 result.** Shortened tool texts lost 14 points of success (23/30 vs 29/30) because the small model relied on distinctions in the long descriptions; filtering with full descriptions won (-37% prompt tokens, 26/30 → 29/30). So: groups hide whole tools, never shorten a text; the core keeps the long descriptions; no `short_description`.
- **Owners with more room.** Only offered when the room for the conversation is small (`Agent::small_room`, under 8,000 tokens or a fifth of the context). A 128K model keeps everything: the full catalog has no cost it can't pay, and the risk of a miss is only worth taking where the room is the problem.
- **Cheats and map rules** keep their own gates; groups never add what they forbid.

## Recommendation

C, behind `small_room`, local models only. Build in this order, each step measurable:
1. The groups table in `catalog.lua` (a `group` field per tool, one place; Rust reads it), with the sizes above in a test that fails when a group grows past a budget.
2. Keywords (English and Spanish tables, tool names in any language) and the event-kind table; whole catalog when nothing matches.
3. The fallback: the hidden-tool call opens its group; the meta-tool.

## Eval to decide it (owner's model, local only, no paid API)

- Compare **base** (today), **A** (keywords) and **C** (keywords plus fallback) at 32K and 65K with the same seeds and `REPEAT=5`.
- Run the 21 quick cases and the 8 memory cases (`TIER=memory` separately). Add Spanish requests to mine, arm, clear and build, a mixed request, a vague "continue", event turns and a queued job from a hidden group.
- Count successes, wrong calls, prompt tokens, requests per turn, hidden tools refused or opened, unknown tools and turns that ended with words only.
- Require fewer wrong calls and no loss of successes in any scenario. For C, require at least 25% fewer prompt tokens at 32K and at most one recovery by fallback in 40 runs. Prefer A if it also handles Spanish and mixed requests. Otherwise keep today's offer.
