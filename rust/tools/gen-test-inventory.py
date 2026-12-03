#!/usr/bin/env python3
"""Regenerates docs/plans/rust-app-tests.md from app/test/*.test.ts and the porting table below.
Run from the repo root: python3 rust/tools/gen-test-inventory.py"""
import re, glob, os

M = {
 "agent": ("engineer-core tests/agent.rs", "FakeApi, TestHooks"),
 "cheats-effort": ("engineer-core tests/effort.rs (3); CLI parts in milestone 5", "golden requests"),
 "cli-profiles": ("engineer-core tests/profiles.rs (checks); CLI drivers in milestone 5", "unit"),
 "cli": ("engineer-core tests/cli.rs + tests/cli_exit.rs (fake CLI: tests/support/fake_cli.rs); real CLIs opt-in in tests/cli_real.rs", "fake-cli"),
 "config": ("engineer-core tests/config.rs", "MemStore + temp data dir"),
 "credentials": ("engineer-core tests/credentials.rs", "MemStore; Secret Service in tests/interop.rs"),
 "detect": ("engineer-core tests/profiles.rs + tests/catalog.rs (saved settings); detection pending", "unit"),
 "handoff-safety": ("engineer-core tests/handoff.rs", "history JSON files"),
 "handoff": ("engineer-core tests/handoff.rs", "history JSON files"),
 "instance": ("engineer-core tests/instance.rs (+ interop.rs vs Bun)", "loopback port"),
 "model-picker": ("engineer-core tests/runner_more.rs", "FakeGame, FakeSwitcher"),
 "mod-settings": ("(pending)", "unit"),
 "openai": ("engineer-core tests/openai.rs (scripted local HTTP server)", "HTTP server"),
 "profiles-safety": ("engineer-core tests/profiles.rs", "temp data dir"),
 "profiles": ("engineer-core tests/catalog.rs", "MemStore"),
 "protocol": ("(pending: game protocol)", "FakeGame"),
 "resume": ("engineer-core tests/runner_more.rs", "HangingApi, FakeGame"),
 "runner-final": ("engineer-core tests/runner_more.rs", "FakeGame + FakeApi"),
 "runner-state": ("engineer-core tests/runner_more.rs", "FakeGame + FakeApi"),
 "runner": ("engineer-core tests/runner.rs", "FakeGame + FakeApi"),
 "setup": ("engineer-core tests/setup.rs (RCON ini) + tests/tools.rs (validation)", "scripted Host"),
 "switch-safety": ("engineer-core tests/switch.rs", "FakeGame + FakeSwitcher"),
 "switch": ("engineer-core tests/switch.rs", "FakeGame + FakeSwitcher"),
 "tips": ("engineer-core tests/tips.rs", "unit"),
 "tools": ("engineer-core tests/tools.rs (catalog from tests/fixtures/tools.json)", "tools.json"),
}
NOT = {"config": ["uncaught CredentialError", "eval:planets", "addresses are redacted in setup prompts"], "credentials": ["store helper gets only"]}
ONLY = {
 "setup": ["RCON settings", "tool input validation"],
 "detect": ["model lists are read", "raw ids that hold an address", "nothing detected", "a Claude key lists", "a server's unsaved model takes", "nothing the game gets", "pick:", "listing:"],

 "cheats-effort": ["Claude API models: cheats off", "a local or OpenAI-compatible profile's own cheats", "OpenAI-compatible: reasoning_effort"],
 "cli-profiles": ["profile checks", "hand-edited, invalid CLI profile", "machine-wide settings"],
}
ALL = ["cli", "instance", "profiles-safety", "agent", "runner", "runner-state", "runner-final", "resume", "switch", "switch-safety", "handoff", "handoff-safety", "model-picker", "openai", "tips", "tools", "profiles"]

def ported(b, n):
    if b in ALL: return True
    if b in NOT: return not any(k in n for k in NOT[b])
    if b in ONLY: return any(k in n for k in ONLY[b])
    return False

rows, det, tot, done = [], [], 0, 0
for f in sorted(glob.glob("app/test/*.test.ts")):
    b = os.path.basename(f)[:-8]
    names = [a or c for a, c in re.findall(r'^\s*test\(\s*(?:"((?:[^"\\]|\\.)*)"|`([^`]*)`)', open(f).read(), re.M)]
    p = [ported(b, n) for n in names]
    tot += len(names); done += sum(p)
    rows.append(f"| `{b}.test.ts` | {len(names)} | {sum(p)} | {M[b][0]} | {M[b][1]} |")
    det.append(f"\n### {b}.test.ts ({len(names)}, ported {sum(p)}) -> {M[b][0]}\n")
    det += [f"- [{'x' if q else ' '}] {n}" for n, q in zip(names, p)]

S = ["test-tasks","test-corpse","test-planets","test-planet-goals","test-outposts","test-fluid-lines","test-game","smoke-app","test-autopilot","test-goals","test-pollution","test-bus","test-bus-turned","test-smelter","test-layout-dir","test-grow","test-route","test-stash","test-order","test-cli","test-lines","test-lines-race","test-startup"]
out = ["# Rust port: test inventory (updated 2026-12-03, after milestone 5)\n",
 f"Counted with `bun test app`: **{tot} TS tests in {len(glob.glob('app/test/*.test.ts'))} files**. `app/test/fakes.ts`, `fake-cli.ts` and `tool-catalog.ts` are helpers. The `64` in `app/test/codemap.md` is stale.\n",
 f"Port status: **{done} of {tot}** TS tests ported (`[x]` below). The Rust suite (`cargo test -p engineer-core`) also has tests with no TS counterpart: RCON (9), the Messages SSE backend (6), the Claude wire goldens in tests/golden.rs (5 + 1 opt-in live), the OpenAI stream fixtures (2), console subcommands (10, in the ai-engineer crate), the CLI drivers' extra tests (the MCP batch/host checks, tests/cli_real.rs opt-in), setup flow (10), interop with the Bun app (3 + 1 ignored), prompt parity (4), and the six **parity traces** below. Not ported inside a ported file: `config` 3 (two spawn bun children, one greps source) and `credentials` 1 (the Bun child helper's environment).\n",
 "A Rust test keeps the TS test's name in snake_case so the mapping stays greppable.\n",
 "## Unit/integration tests (`app/test/*.test.ts`)\n",
 "| TS file | Tests | Ported | Rust target | Shared fixture / double |", "| --- | ---: | ---: | --- | --- |"] + rows + [f"| **Total** | **{tot}** | **{done}** | | |"]
out += ["\n## Parity with the TS app (`rust/crates/engineer-core/tests/parity.rs`)\n",
 "`rust/tools/gen-traces.ts` runs six scripted scenarios through the TS runner and agent (fake game, fake model) and writes `tests/fixtures/traces/<name>.json`: the ordered game effects (said, statuses, tool calls, terminal lines, polls), every request sent to a model (system prompt, tools, history: compared as JSON text, key order included), the OpenAI translation of them, and the bytes of the conversation file, the previous-history file and the runner state. The Rust test replays the same scenario and must reproduce all of it. Scenarios: `claude_basic` (cost, thinking, usage), `claude_events` (every event kind, two players, name, keep-busy, world notes and tips, stop), `local_flow` (nudges, give/insert claims, cheats, keep-busy), `openai_flow` (plain request, translation), `switch_handoff` (Claude -> local -> Claude, summaries, previous file, a failing retry path), `restart_state` (a restarted runner resumes from its state file). A negative control (an altered fixture) fails as it should.\n",
 "## Cross-checks with the Bun app (`tests/interop.rs`)\n",
 "- settings and credentials written by the TS app load identically here, and the other way round; the single-instance claim sees across the two apps; a `#[ignore]` Secret Service sentinel test (run by hand).\n",
 "## Real-game harnesses (`scripts/*.ts`, need Factorio)\n",
 "`smoke-app` now drives either app: `bun run smoke:app` (Bun) and `bun run smoke:rust` (the Rust binary); with `SMOKE_FAKE_MODEL=1` a fake model server stands in for the owner's llama (the same for both apps, so each parser accepts what the other's does). Run on 2026-12-02 against a real Factorio test server: both apps pass (pairing, in-game and terminal model lists, a reply, secret-free config, 0600 credentials). The others stay TS reference harnesses until the Bun app is retired.\n",
 "| Script | Alias |", "| --- | --- |"] + [f"| `{s}.ts` | |" for s in S]
out.append("\n## Per-test mapping (TS test name -> Rust test with the same snake_case name)\n")
open("docs/plans/rust-app-tests.md", "w").write("\n".join(out + det) + "\n")
print(tot, done)
