import { test, expect } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { accepts, Agent, handoffEntries, handoffText, promptFingerprint, type AgentHooks } from "../src/agent";
import { CATALOG } from "./tool-catalog";
import { FakeAPI, call, text } from "./fakes";

const CLAUDE = { model: "opus" as const, effort: "medium" as const };
const LOCAL = { ...CLAUDE, provider: "local" as const, local: { url: "http://127.0.0.1:9999", model: "qwen", context: 32768, think: true } };
const OPENAI = { ...CLAUDE, provider: "openai" as const, openai: { url: "http://127.0.0.1:9998/v1", model: "m", context: 32768, think: false } };

/** The fingerprint the test agents have: their saved thinking stays (a mismatch would drop it on load). */
const FP = promptFingerprint(undefined, CATALOG, "");
const hooks: AgentHooks = { say: () => {}, tool: async () => ({ ok: true, result: { ok: true } }), takeMessages: () => [] };
/** A turn whose whole input is one player's message, passed as the runner does (trusted for the summary). */
const run = (agent: Agent, input: string) => agent.run(input, hooks, new AbortController().signal, { spoken: [input] });

/** A Claude conversation: an owner request, signed thinking, a tool pair, a guest's request, a finished job. */
const claudeHistory = () => [
  { role: "user", content: [{ type: "text", text: '[What you see now]\n{"secret_payload":1}\n\n[Current request: act on this]\n[Your owner says] make 10 gears' }] },
  { role: "assistant", content: [{ type: "thinking", thinking: "PRIVATE REASONING", signature: "sig" }, text("Making gears."), call("toolu_1", "craft", { item: "iron-gear-wheel", count: 10 })] },
  { role: "user", content: [{ type: "tool_result", tool_use_id: "toolu_1", content: '{"queued":10,"raw":"PAYLOAD"}' }, text("[New message] [Player Bob says] come here please")] },
  { role: "assistant", content: [text("Bob, on my way after the gears.")] },
  { role: "user", content: [{ type: "text", text: '[Game events]\njob_done: walk_to -> {"x":1,"PAYLOAD":2}\ngoal_done: g1 (iron-gear-wheel): 10/min. Tell your owner in a sentence.' }] },
  { role: "assistant", content: [text("Gears are automated.")] },
  { role: "user", content: [{ type: "text", text: "[Your owner says] now build a lab" }] },
  { role: "assistant", content: [text("On it.")] },
];

function setup(config: ConstructorParameters<typeof Agent>[1], saved?: unknown) {
  const dir = mkdtempSync(join(tmpdir(), "aie-handoff-"));
  if (saved !== undefined) writeFileSync(join(dir, "s.json"), JSON.stringify(saved));
  const make = (c: ConstructorParameters<typeof Agent>[1], api = new FakeAPI([])) => new Agent(api.asAPI(), c, dir, "s", CATALOG);
  return { dir, agent: make(config), make, file: () => JSON.parse(readFileSync(join(dir, "s.json"), "utf8")), cleanup: () => rmSync(dir, { recursive: true }) };
}

test("a compatible history is reused as it is: Claude to Claude, local to OpenAI-compatible", async () => {
  const t = setup(CLAUDE, { format: "claude", fingerprint: FP, messages: claudeHistory() });
  try {
    const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("ok")] }]);
    expect(t.agent.switchBackend(api.asAPI(), { ...CLAUDE, model: "sonnet" })).toBe("reused");
    await run(t.agent, "[Your owner says] hi");
    expect(api.requests[0]!.model).toBe("claude-sonnet-5-5");
    expect(api.requests[0]!.messages.length).toBe(claudeHistory().length + 1);
    expect(JSON.stringify(api.requests[0])).not.toContain("[Prior conversation]");
    expect(existsSync(join(t.dir, "s.prev.json"))).toBe(false);
  } finally {
    t.cleanup();
  }
  const plain = [
    { role: "user", content: [text("[Your owner says] hi")] },
    { role: "assistant", content: [{ type: "thinking", thinking: "hmm", signature: "" }, text("Hello!")] },
  ];
  const u = setup(LOCAL, { format: "plain", fingerprint: FP, messages: plain });
  try {
    expect(u.agent.switchBackend(new FakeAPI([]).asAPI(), OPENAI)).toBe("reused");
    expect(u.agent.history.length).toBe(2);
  } finally {
    u.cleanup();
  }
});

test("Claude to local to Claude: each switch hands over a bounded summary, never reasoning, payloads or calls", async () => {
  const t = setup(CLAUDE, { format: "claude", fingerprint: FP, messages: claudeHistory() });
  try {
    const local = new FakeAPI([{ stop_reason: "end_turn", content: [{ type: "thinking", thinking: "local thoughts", signature: "" }, text("Lab coming up.")] }]);
    expect(t.agent.switchBackend(local.asAPI(), LOCAL)).toBe("summarized");
    expect(t.agent.history).toEqual([]);
    expect(JSON.parse(readFileSync(join(t.dir, "s.prev.json"), "utf8")).length).toBe(claudeHistory().length);
    await run(t.agent, "[Your owner says] is the lab done?");
    const first = local.requests[0]!.messages[0].content[0].text as string;
    expect(first.startsWith("[Prior conversation]")).toBe(true);
    for (const kept of ["Your owner: make 10 gears", "Player Bob: come here please", "Your owner: now build a lab", "Making gears."])
      expect(first).toContain(kept);
    // An old file's finished work is only text in its inputs: left out (the runner records it from now on).
    expect(first).not.toContain("job_done");
    for (const gone of ["PRIVATE REASONING", "PAYLOAD", "secret_payload", "toolu_1", "craft"]) expect(JSON.stringify(local.requests[0]!.messages)).not.toContain(gone);
    // The lab was asked after the last finished job: listed as possibly still open.
    expect(first.slice(first.indexOf("may still be open"))).toContain("now build a lab");
    // The local turn's own request follows the summary in the same message.
    expect(local.requests[0]!.messages[0].content.at(-1).text).toContain("is the lab done?");

    // Back to Claude: the local history has unsigned thinking, so it's summarized again, merged with the first summary.
    const claude = new FakeAPI([{ stop_reason: "end_turn", content: [text("Yes.")] }]);
    expect(t.agent.switchBackend(claude.asAPI(), CLAUDE)).toBe("summarized");
    await run(t.agent, "[Your owner says] thanks");
    const request = claude.requests[0]!;
    const summary = request.messages[0].content[0].text as string;
    expect(summary).toContain("Your owner: make 10 gears");
    expect(summary).toContain("Your owner: is the lab done?");
    expect(summary).toContain("Lab coming up.");
    expect(JSON.stringify(request)).not.toContain("local thoughts");
    expect(JSON.stringify(request.messages)).not.toContain('"signature":""');
  } finally {
    t.cleanup();
  }
});

test("legacy files: a bare array and an untagged file count as the backend in use", () => {
  // A bare array has no fingerprint: its thinking was dropped on load, so what's left goes anywhere.
  const bare = setup(CLAUDE, claudeHistory());
  try {
    expect(bare.agent.switchBackend(new FakeAPI([]).asAPI(), LOCAL)).toBe("reused");
    expect(JSON.stringify(bare.agent.history)).not.toContain("PRIVATE REASONING");
  } finally {
    bare.cleanup();
  }
  // Untagged, with Claude's thinking: Claude's history, summarized for a local model.
  const signed = setup(CLAUDE, { fingerprint: FP, messages: claudeHistory() });
  try {
    expect(signed.agent.switchBackend(new FakeAPI([]).asAPI(), LOCAL)).toBe("summarized");
    expect(signed.file().format).toBe("plain");
  } finally {
    signed.cleanup();
  }
  // A local history with only text and answered calls goes to Claude as it is.
  const portable = [
    { role: "user", content: [text("[Your owner says] hi")] },
    { role: "assistant", content: [call("call_1", "observe")] },
    { role: "user", content: [{ type: "tool_result", tool_use_id: "call_1", content: "{}" }] },
    { role: "assistant", content: [text("Hello.")] },
  ];
  const untagged = setup(LOCAL, { fingerprint: FP, messages: portable });
  try {
    expect(untagged.agent.switchBackend(new FakeAPI([]).asAPI(), CLAUDE)).toBe("reused");
    expect(untagged.agent.history.length).toBe(4);
    // Still unknown until Claude writes the next reply (then tagged claude).
    expect(untagged.file().format).toBeUndefined();
  } finally {
    untagged.cleanup();
  }
});

test("switching back and forth and restarting gives the same summary; nothing is summarized twice", () => {
  const t = setup(CLAUDE, { format: "claude", fingerprint: FP, messages: claudeHistory() });
  try {
    t.agent.switchBackend(new FakeAPI([]).asAPI(), LOCAL);
    const once = t.agent.handoffSummary;
    expect(t.agent.switchBackend(new FakeAPI([]).asAPI(), CLAUDE)).toBe("reused");
    expect(t.agent.switchBackend(new FakeAPI([]).asAPI(), LOCAL)).toBe("reused");
    expect(t.agent.handoffSummary).toBe(once);
    // Restarted: the handoff is in the saved file.
    const again = t.make(LOCAL);
    expect(again.handoffSummary).toBe(once);
    expect(once.match(/make 10 gears/g)?.length).toBe(1);
  } finally {
    t.cleanup();
  }
});

test("a pending tool call is answered before a switch and never shows in a summary", () => {
  const dangling = [
    { role: "user", content: [text("[Your owner says] go north")] },
    { role: "assistant", content: [{ type: "thinking", thinking: "x", signature: "s" }, call("toolu_9", "walk_to", { x: 0, y: -999 })] },
  ];
  const same = setup(CLAUDE, { format: "claude", fingerprint: FP, messages: dangling });
  try {
    // Loading answers it ("Interrupted."); a same-kind switch keeps the history.
    expect(same.agent.switchBackend(new FakeAPI([]).asAPI(), { ...CLAUDE, model: "haiku" })).toBe("reused");
    expect(same.agent.history.at(-1)).toEqual({ role: "user", content: [{ type: "tool_result", tool_use_id: "toolu_9", is_error: true, content: "Interrupted." }] });
  } finally {
    same.cleanup();
  }
  const other = setup(CLAUDE, { format: "claude", fingerprint: FP, messages: dangling });
  try {
    expect(other.agent.switchBackend(new FakeAPI([]).asAPI(), LOCAL)).toBe("summarized");
    expect(other.agent.handoffSummary).toContain("Your owner: go north");
    expect(other.agent.handoffSummary).not.toContain("walk_to");
    expect(other.agent.handoffSummary).not.toContain("-999");
  } finally {
    other.cleanup();
  }
  expect(accepts("claude", "claude", dangling as never)).toBe(false);
});

test("clear, then switch: nothing is handed over", () => {
  const t = setup(CLAUDE, { format: "claude", fingerprint: FP, messages: claudeHistory() });
  try {
    t.agent.switchBackend(new FakeAPI([]).asAPI(), LOCAL);
    t.agent.reset();
    expect(t.agent.switchBackend(new FakeAPI([]).asAPI(), CLAUDE)).toBe("reused");
    expect(t.agent.handoffSummary).toBe("");
    expect(t.file().handoff).toBeUndefined();
  } finally {
    t.cleanup();
  }
});

test("the summary is deterministic and fits a small local model's share of its context", () => {
  const long = Array.from({ length: 40 }, (_, i) => [
    { role: "user", content: [text(`[Your owner says] request ${i} ${"x".repeat(400)}`)] },
    { role: "assistant", content: [{ type: "thinking", thinking: "t", signature: "s" }, text(`reply ${i} ${"y".repeat(400)}`)] },
    { role: "user", content: [text(`[Game events]\njob_done: mine -> {"n":${i}}`)] },
  ]).flat();
  const entries = handoffEntries(long as never);
  expect(entries.every((e) => e.text.length <= 200)).toBe(true);
  const fitted = handoffText(entries, 4500);
  expect(fitted.length).toBeLessThanOrEqual(4500);
  expect(handoffText(entries, 4500)).toBe(fitted);
  expect(fitted).toContain("request 39"); // the newest stay
  expect(fitted).not.toContain("request 0 ");
  const t = setup(CLAUDE, { format: "claude", fingerprint: FP, messages: long });
  try {
    t.agent.switchBackend(new FakeAPI([]).asAPI(), { ...LOCAL, local: { ...LOCAL.local, context: 16384 } });
    // A 16K context with thinking: a quarter of the little room there is.
    expect(t.agent.handoffSummary.length).toBeLessThanOrEqual(Math.max(600, Math.floor(t.agent.localRoom() / 4) * 3));
    expect(t.agent.handoffSummary.length).toBeLessThan(fitted.length);
    expect(t.agent.handoffSummary.startsWith("[Prior conversation]")).toBe(true);
  } finally {
    t.cleanup();
  }
});
