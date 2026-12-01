// Regressions from the model-picker review: reconnect draining, failed handoffs, switching without starting work.
import { test, expect } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, formatOf, promptFingerprint } from "../src/agent";
import type { AgentSettings, Backend } from "../src/profiles";
import { Runner, type ProfileSwitcher, type RunnerState, type StateStore } from "../src/runner";
import { FakeAPI, FakeGame, call, text } from "./fakes";
import { CATALOG } from "./tool-catalog";

const CLAUDE: AgentSettings = { model: "opus", effort: "medium" };
const SONNET: AgentSettings = { provider: "anthropic", model: "sonnet", effort: "medium" };
const LOCAL: AgentSettings = { ...CLAUDE, provider: "local", local: { url: "http://127.0.0.1:9999", model: "qwen", context: 32768, think: false } };
const SETTINGS: Record<string, AgentSettings> = { sonnet: SONNET, local: LOCAL };
const end = (t: string) => ({ stop_reason: "end_turn", content: [text(t)] });
const FP = promptFingerprint(undefined, CATALOG, "");
/** A Claude history with signed thinking: a local model gets a summary of it. */
const SIGNED = [
  { role: "user", content: [text("[Your owner says] make gears")] },
  { role: "assistant", content: [{ type: "thinking", thinking: "x", signature: "sig" }, text("Making gears.")] },
];

function memoryStore(): StateStore & { state: RunnerState | null } {
  return {
    state: null,
    load() {
      return this.state;
    },
    save(state) {
      this.state = state;
    },
  };
}

function setup(first: ConstructorParameters<typeof FakeAPI>[0] = [], saved?: unknown, options: { failCommit?: boolean; gate?: string } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "aie-safety-"));
  if (saved) writeFileSync(join(dir, "s.json"), JSON.stringify(saved));
  const game = new FakeGame();
  const apis: Record<string, FakeAPI> = { start: new FakeAPI(first), sonnet: new FakeAPI([]), local: new FakeAPI([]) };
  const committed: string[] = [];
  const gate = { open: () => {} };
  const switcher: ProfileSwitcher = {
    prepare: async (name) => {
      if (name === options.gate) await new Promise<void>((resolve) => (gate.open = resolve));
      if (!SETTINGS[name]) throw new Error(`no model ${name}`);
      return { name, label: name, family: formatOf(SETTINGS[name]!), api: apis[name]!.asAPI(), settings: SETTINGS[name]! } satisfies Backend;
    },
    commit: async (backend) => {
      if (options.failCommit) throw new Error("config.json couldn't be written");
      committed.push(backend.name);
    },
  };
  const agent = new Agent(apis.start!.asAPI(), CLAUDE, dir, "s", CATALOG);
  const logs: string[] = [];
  const store = memoryStore();
  const runner = new Runner(game.asGame(), agent, (l) => logs.push(l), store, switcher);
  const file = () => JSON.parse(readFileSync(join(dir, "s.json"), "utf8"));
  return { dir, game, apis, agent, runner, committed, gate, logs, store, file, cleanup: () => rmSync(dir, { recursive: true }) };
}

function hold(game: FakeGame, tool: string) {
  const held = { release: () => {} };
  game.handlers[tool] = () => new Promise((resolve) => (held.release = () => resolve({ ok: true, result: { started: tool } })));
  return held;
}

test("shutdown aborts and drains the old turn, applies a clear it already took, and ticks no more", async () => {
  const t = setup([{ stop_reason: "tool_use", content: [call("t1", "mine", { name: "coal" })] }, end("LATE REPLY")]);
  try {
    const held = hold(t.game, "mine");
    await t.runner.tick();
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await Bun.sleep(20); // the turn waits on the mine tool
    t.game.push("reset");
    await t.runner.tick(); // the clear is taken (the cursor moves past it) but waits for the turn
    const closing = t.runner.shutdown();
    held.release(); // the connection's calls fail or return; the turn ends
    await closing;
    expect(t.runner.busy).toBe(false);
    expect(t.apis.start!.requests).toHaveLength(1); // no reply after the abort
    expect(t.file().messages).toEqual([]); // the clear wasn't lost with the runner
    expect(t.store.state?.after).toBe(t.game.seq);
    // The next session's agent loads exactly that.
    const next = new Agent(new FakeAPI([]).asAPI(), CLAUDE, t.dir, "s", CATALOG);
    expect(next.history).toEqual([]);
    const polls = t.game.thinking.length;
    await t.runner.tick();
    expect(t.game.thinking.length).toBe(polls);
  } finally {
    t.cleanup();
  }
});

test("shutdown without a clear: the aborted turn's late reply never lands in the history", async () => {
  const t = setup([{ stop_reason: "tool_use", content: [call("t1", "mine", { name: "coal" })] }, end("LATE REPLY")]);
  try {
    const held = hold(t.game, "mine");
    await t.runner.tick();
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await Bun.sleep(20);
    const closing = t.runner.shutdown();
    held.release();
    await closing;
    expect(JSON.stringify(t.file().messages)).not.toContain("LATE REPLY");
    expect(t.file().messages.at(-1).role).toBe("user"); // the tool call has its result: a valid history to reload
  } finally {
    t.cleanup();
  }
});

test("a turn stays running until its last status write has finished", async () => {
  const t = setup([end("Hi.")]);
  try {
    const gate = { open: () => {} };
    t.game.status = async (text: string) => {
      if (text.endsWith("spent")) await new Promise<void>((resolve) => (gate.open = resolve));
      return {};
    };
    await t.runner.tick();
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await Bun.sleep(20); // the reply is in; the final status write hangs
    expect(t.runner.busy).toBe(true);
    gate.open();
    await t.runner.idle();
    expect(t.runner.busy).toBe(false);
  } finally {
    t.cleanup();
  }
});

test("a handoff that can't be written keeps the old model, history and settings", async () => {
  const t = setup([], { format: "claude", fingerprint: FP, messages: SIGNED });
  try {
    mkdirSync(join(t.dir, "s.prev.json")); // the old history's copy can't be written
    await t.runner.tick();
    t.runner.requestProfile("local");
    await t.runner.tick();
    expect(t.committed).toEqual([]);
    expect(t.agent.local).toBeUndefined();
    expect(t.agent.history).toEqual(SIGNED as never);
    expect(t.file().messages).toEqual(SIGNED);
    expect(t.logs.some((l) => l.startsWith("model: couldn't switch to local"))).toBe(true);
  } finally {
    t.cleanup();
  }
});

test("a profile that can't be saved after the handoff: the agent and its history are rolled back", async () => {
  const t = setup([end("Still Claude.")], { format: "claude", fingerprint: FP, messages: SIGNED }, { failCommit: true });
  try {
    await t.runner.tick();
    t.runner.requestProfile("local");
    await t.runner.tick();
    expect(t.agent.local).toBeUndefined();
    expect(t.agent.history).toEqual(SIGNED as never);
    expect(t.agent.handoffSummary).toBe("");
    expect(t.file().messages).toEqual(SIGNED);
    expect(t.file().handoff).toBeUndefined();
    expect(t.file().format).toBe("claude");
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.apis.start!.requests).toHaveLength(1);
    expect(t.apis.start!.requests[0]!.messages[0].content[0].text).toBe("[Your owner says] make gears");
  } finally {
    t.cleanup();
  }
});

test("a newer request while the key is read wins; no turn runs on the superseded model", async () => {
  const t = setup([], undefined, { gate: "sonnet" });
  try {
    await t.runner.tick();
    t.runner.requestProfile("sonnet");
    t.game.push("message", { text: "hi" });
    const switching = t.runner.tick();
    await Bun.sleep(5);
    t.runner.requestProfile("local");
    t.gate.open();
    await switching;
    expect(t.committed).toEqual([]);
    expect(t.runner.busy).toBe(false);
    await t.runner.tick(); // the newer one, before any work
    expect(t.committed).toEqual(["local"]);
    expect(t.runner.busy).toBe(false);
    t.apis.local!.responses.push(end("Hello."));
    await t.runner.tick(); // the queued message, answered by the new model
    await t.runner.idle();
    expect(t.apis.sonnet!.requests).toHaveLength(0);
    expect(t.apis.start!.requests).toHaveLength(0);
    expect(JSON.stringify(t.apis.local!.requests[0]!.messages)).toContain("[Your owner says] hi");
  } finally {
    t.cleanup();
  }
});

test("a Stop that arrives while switching is handled before any work starts", async () => {
  const t = setup([], undefined, { gate: "sonnet" });
  try {
    await t.runner.tick();
    t.runner.requestProfile("sonnet");
    t.game.push("message", { text: "mine coal" });
    const switching = t.runner.tick();
    await Bun.sleep(5);
    t.game.push("stop");
    t.gate.open();
    await switching;
    expect(t.committed).toEqual(["sonnet"]);
    await t.runner.tick();
    await t.runner.idle();
    expect(t.game.said.some((s) => s.text === "Stopped.")).toBe(true);
    for (const api of Object.values(t.apis)) expect(api.requests).toHaveLength(0);
  } finally {
    t.cleanup();
  }
});
