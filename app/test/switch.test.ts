import { test, expect } from "bun:test";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, formatOf } from "../src/agent";
import type { AgentSettings, Backend } from "../src/profiles";
import { Runner, type ProfileSwitcher } from "../src/runner";
import { FakeAPI, FakeGame, call, text } from "./fakes";
import { CATALOG } from "./tool-catalog";

type Scripted = ConstructorParameters<typeof FakeAPI>[0];
const CLAUDE: AgentSettings = { model: "opus", effort: "medium" };
const SONNET: AgentSettings = { provider: "anthropic", model: "sonnet", effort: "medium" };
const LOCAL: AgentSettings = { ...CLAUDE, provider: "local", local: { url: "http://127.0.0.1:9999", model: "qwen", context: 32768, think: false, cheats: true } };
const end = (t: string) => ({ stop_reason: "end_turn", content: [text(t)] });

/** A runner on Claude Opus, with profiles `sonnet` and `local` (fake APIs) a fake switcher hands out. */
function setup(start: AgentSettings = CLAUDE, first: Scripted = [], options: { failPrepare?: boolean; failCommit?: boolean } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "aie-switch-"));
  const game = new FakeGame();
  const apis = { start: new FakeAPI(first), sonnet: new FakeAPI([]), local: new FakeAPI([]), opus: new FakeAPI([]) };
  const settings: Record<string, AgentSettings> = { sonnet: SONNET, local: LOCAL, opus: CLAUDE, tiny: { ...LOCAL, local: { ...LOCAL.local!, context: 8192, think: true } } };
  const prepared: string[] = [];
  const committed: string[] = [];
  const warmed: string[] = [];
  const switcher: ProfileSwitcher = {
    prepare: async (name) => {
      prepared.push(name);
      if (options.failPrepare || !settings[name]) throw new Error(`no key for ${name}`);
      const api = (apis as Record<string, FakeAPI>)[name] ?? new FakeAPI([]);
      return { name, label: `Model ${name}`, family: formatOf(settings[name]!), api: api.asAPI(), settings: settings[name]! } satisfies Backend;
    },
    commit: async (backend) => {
      if (options.failCommit) throw new Error("config.json couldn't be written");
      committed.push(backend.name);
    },
    switched: (backend) => void warmed.push(backend.name),
  };
  const agent = new Agent(apis.start.asAPI(), start, dir, "s", CATALOG);
  const logs: string[] = [];
  const runner = new Runner(game.asGame(), agent, (line) => logs.push(line), undefined, switcher);
  return { dir, game, apis, agent, runner, prepared, committed, warmed, logs, switcher, cleanup: () => rmSync(dir, { recursive: true }) };
}

/** A tool the turn waits on until `release()`. */
function hold(game: FakeGame, tool: string) {
  const held = { release: () => {} };
  game.handlers[tool] = () => new Promise((resolve) => (held.release = () => resolve({ ok: true, result: { started: tool } })));
  return held;
}

test("two switches asked during a held turn, plus a guest's message: the turn ends on the old model, then only the latest applies", async () => {
  // Claude's signed thinking: a local model can't take this history, so it gets a summary.
  const t = setup(CLAUDE, [{ stop_reason: "tool_use", content: [{ type: "thinking", thinking: "x", signature: "sig" }, call("t1", "mine", { name: "coal" })] }, end("Bob, coming after the coal.")]);
  try {
    const held = hold(t.game, "mine");
    await t.runner.tick();
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await Bun.sleep(20); // waiting on the mine tool
    t.runner.requestProfile("sonnet");
    t.runner.requestProfile("local");
    t.game.push("message", { text: "come here", from: "Bob" });
    await t.runner.tick();
    expect(t.runner.busy).toBe(true);
    expect(t.prepared).toEqual([]); // nothing until the turn has ended
    held.release();
    await t.runner.idle();
    expect(t.apis.start.requests).toHaveLength(2); // the guest's message was answered by the old model
    expect(JSON.stringify(t.apis.start.requests[1]!.messages)).toContain("[Player Bob says] come here");
    await t.runner.tick();
    expect(t.prepared).toEqual(["local"]);
    expect(t.committed).toEqual(["local"]);
    expect(t.agent.local?.model).toBe("qwen");
    expect(t.runner.busy).toBe(false);
    // The next request goes to the new model, with the handed-over summary first.
    t.apis.local.responses.push(end("Done."));
    t.game.push("message", { text: "status?" });
    await t.runner.tick();
    await t.runner.idle();
    const first = t.apis.local.requests[0]!.messages[0].content[0].text as string;
    expect(first).toStartWith("[Prior conversation]");
    expect(first).toContain("Player Bob: come here");
    expect(t.logs.some((l) => l.startsWith("model: now Model local (the earlier conversation was handed over as a summary)"))).toBe(true);
  } finally {
    t.cleanup();
  }
});

test("an idle switch makes no model call; a local model gets its warm-up hook", async () => {
  const t = setup();
  try {
    await t.runner.tick();
    t.runner.requestProfile("local");
    expect(t.runner.pendingModel).toBe("local");
    await t.runner.tick();
    expect(t.runner.pendingModel).toBeNull();
    for (const api of Object.values(t.apis)) expect(api.requests).toHaveLength(0);
    expect(t.runner.busy).toBe(false);
    expect(t.warmed).toEqual(["local"]);
    // A context too small for the conversation is said, as at start.
    t.runner.requestProfile("tiny");
    await t.runner.tick();
    expect(t.logs.some((l) => l.startsWith("Only about"))).toBe(true);
    expect(t.game.logged.some((l) => l.startsWith("Only about"))).toBe(true);
  } finally {
    t.cleanup();
  }
});

test("a switch that can't be prepared or saved keeps the old model", async () => {
  for (const options of [{ failPrepare: true }, { failCommit: true }]) {
    const t = setup(CLAUDE, [end("Still here.")], options);
    try {
      await t.runner.tick();
      t.runner.requestProfile("local");
      await t.runner.tick();
      expect(t.agent.local).toBeUndefined();
      expect(t.logs.some((l) => l.startsWith("model: couldn't switch to local, still on the previous one"))).toBe(true);
      t.game.push("message", { text: "hi" });
      await t.runner.tick();
      await t.runner.idle();
      expect(t.apis.start.requests).toHaveLength(1);
      expect(t.apis.local.requests).toHaveLength(0);
    } finally {
      t.cleanup();
    }
  }
  // An unknown name is refused the same way.
  const t = setup();
  try {
    await t.runner.tick();
    t.runner.requestProfile("nope");
    await t.runner.tick();
    expect(t.agent.local).toBeUndefined();
    expect(t.committed).toEqual([]);
  } finally {
    t.cleanup();
  }
});

test("a clear before the switch: the new model starts fresh; a stop: the switch still applies, no turn starts", async () => {
  const t = setup(CLAUDE, [{ stop_reason: "tool_use", content: [call("t1", "mine", { name: "coal" })] }]);
  try {
    const held = hold(t.game, "mine");
    await t.runner.tick();
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await Bun.sleep(20);
    t.runner.requestProfile("local");
    t.game.push("reset");
    await t.runner.tick();
    held.release();
    await t.runner.idle();
    await t.runner.tick();
    expect(t.agent.local?.model).toBe("qwen");
    expect(t.agent.history).toEqual([]);
    expect(t.agent.handoffSummary).toBe("");
    expect(existsSync(join(t.dir, "s.prev.json"))).toBe(false);
  } finally {
    t.cleanup();
  }
  const u = setup(CLAUDE, [{ stop_reason: "tool_use", content: [call("t1", "mine", { name: "coal" })] }]);
  try {
    const held = hold(u.game, "mine");
    await u.runner.tick();
    u.game.push("message", { text: "mine coal" });
    await u.runner.tick();
    await Bun.sleep(20);
    u.runner.requestProfile("sonnet");
    u.game.push("stop");
    await u.runner.tick();
    held.release();
    await u.runner.idle();
    await u.runner.tick();
    expect(u.game.said.some((s) => s.text === "Stopped.")).toBe(true);
    expect(u.committed).toEqual(["sonnet"]);
    expect(u.runner.busy).toBe(false);
    expect(u.apis.sonnet.requests).toHaveLength(0);
    // The same kind of model: the history goes on as it is.
    expect(u.agent.history.length).toBeGreaterThan(0);
  } finally {
    u.cleanup();
  }
});

test("after a reconnect the new runner and agent carry on with the switched model and its handoff", async () => {
  const t = setup(CLAUDE, [end("Hello.")]);
  try {
    await t.runner.tick();
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    // A Claude reply with thinking, so a local model gets a summary.
    t.apis.start.responses.push({ stop_reason: "end_turn", content: [{ type: "thinking", thinking: "x", signature: "sig" }, text("Sure.")] });
    t.game.push("message", { text: "make gears" });
    await t.runner.tick();
    await t.runner.idle();
    t.runner.requestProfile("local");
    await t.runner.tick();
    // The connection drops; main.ts builds a new agent from the active backend and a new runner.
    const backend = await t.switcher.prepare("local");
    const api = new FakeAPI([end("On it.")]);
    const agent = new Agent(api.asAPI(), backend.settings, t.dir, "s", CATALOG);
    const game = new FakeGame();
    const runner = new Runner(game.asGame(), agent, () => {}, undefined, t.switcher);
    await runner.tick();
    game.push("message", { text: "status?" });
    await runner.tick();
    await runner.idle();
    const first = api.requests[0]!.messages[0].content[0].text as string;
    expect(first).toStartWith("[Prior conversation]");
    expect(first).toContain("Your owner: make gears");
    expect(api.requests[0]!.model).toBe("qwen");
  } finally {
    t.cleanup();
  }
});

test("cheats: no work starts in the switching tick; the next poll tells the mod before any tool call", async () => {
  const t = setup(LOCAL);
  try {
    t.game.cheatsAllowed = true;
    await t.runner.tick();
    expect(t.agent.cheats).toBe(true);
    expect(t.game.cheatsSent.at(-1)).toBe(true);
    const sentAtCall: boolean[] = [];
    t.game.handlers.observe = async () => {
      sentAtCall.push(t.game.cheatsSent.at(-1)!);
      return { ok: true, result: {} };
    };
    t.apis.sonnet.responses.push(end("Hi."));
    t.runner.requestProfile("sonnet");
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    expect(t.runner.busy).toBe(false); // switched, nothing started
    expect(t.agent.cheats).toBe(false);
    await t.runner.tick();
    await t.runner.idle();
    expect(sentAtCall).toEqual([false]); // the turn's observe came after a poll offering no cheats
    expect(t.apis.sonnet.requests).toHaveLength(1);
    t.runner.requestProfile("local");
    await t.runner.tick();
    await t.runner.tick();
    expect(t.game.cheatsSent.at(-1)).toBe(true);
    expect(t.agent.cheats).toBe(true);
  } finally {
    t.cleanup();
  }
});

test("paid limits follow the model: a free one is woken by events, Claude pauses once out of automatic turns", async () => {
  const t = setup(LOCAL, [end("ok")]);
  try {
    await t.runner.tick();
    t.game.push("job_done", { job: "mine", result: {} });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.apis.start.requests).toHaveLength(1); // free: woken without an owner message
    expect(t.game.statuses.at(-1)).toBe("");
    t.runner.requestProfile("sonnet");
    await t.runner.tick();
    t.game.push("job_done", { job: "mine", result: {} });
    await t.runner.tick();
    expect(t.runner.busy).toBe(false);
    expect(t.apis.sonnet.requests).toHaveLength(0);
    expect(t.game.said.at(-1)?.text).toBe("I've paused to keep API costs in check. Send me a message to keep going.");
    expect(t.game.statuses.at(-1)).toBe("$0.00 spent"); // the spend shows for a paid model
  } finally {
    t.cleanup();
  }
});
