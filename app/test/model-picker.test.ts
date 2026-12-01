import { test, expect } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, formatOf } from "../src/agent";
import type { AgentSettings, Backend } from "../src/profiles";
import { Runner, type ProfileSwitcher } from "../src/runner";
import { FakeAPI, FakeGame, text } from "./fakes";
import { CATALOG } from "./tool-catalog";

const OPUS: AgentSettings = { model: "opus", effort: "medium" };
const SONNET: AgentSettings = { provider: "anthropic", model: "sonnet", effort: "medium" };

/** A runner on claude-opus whose switcher offers claude-opus and claude-sonnet, publishing them to a fake game. */
function setup() {
  const dir = mkdtempSync(join(tmpdir(), "aie-picker-"));
  const game = new FakeGame();
  let active = "claude-opus";
  const settings: Record<string, AgentSettings> = { "claude-opus": OPUS, "claude-sonnet": SONNET };
  const prepared: string[] = [];
  const switcher: ProfileSwitcher = {
    prepare: async (name) => {
      prepared.push(name);
      if (!settings[name]) throw new Error(`no model ${name}`);
      return { name, label: `Model ${name}`, family: formatOf(settings[name]!), api: new FakeAPI([]).asAPI(), settings: settings[name]! } satisfies Backend;
    },
    commit: async (backend) => void (active = backend.name),
    catalog: () => [
      { name: "claude-opus", label: "Claude Opus" },
      { name: "claude-sonnet", label: "Claude Sonnet" },
    ],
    active: () => active,
  };
  const api = new FakeAPI([]);
  const agent = new Agent(api.asAPI(), OPUS, dir, "s", CATALOG);
  const runner = new Runner(game.asGame(), agent, () => {}, undefined, switcher);
  return { game, runner, prepared, api, cleanup: () => rmSync(dir, { recursive: true }) };
}

test("the models are published after the first poll, once, and again when the mod lost them", async () => {
  const t = setup();
  try {
    await t.runner.tick(); // first poll: catches up only
    await t.runner.tick();
    expect(t.game.published).toEqual([
      { catalog: [{ name: "claude-opus", label: "Claude Opus" }, { name: "claude-sonnet", label: "Claude Sonnet" }], active: "claude-opus" },
    ]);
    await t.runner.tick();
    expect(t.game.published).toHaveLength(1); // unchanged: not sent again
    // Paired again or a reloaded save: the mod no longer has them.
    t.game.modelsKnown = false;
    await t.runner.tick();
    expect(t.game.published).toHaveLength(2);
    // Nothing secret or address-like in what's sent.
    expect(JSON.stringify(t.game.published)).not.toMatch(/http|key|url/i);
  } finally {
    t.cleanup();
  }
});

test("a model chosen in game is taken once by id, acknowledged, switched at the boundary and never shown to the model", async () => {
  const t = setup();
  try {
    await t.runner.tick();
    await t.runner.tick();
    t.game.modelRequest = { id: 7, name: "claude-sonnet" };
    await t.runner.tick();
    // Acknowledged with the pending switch shown, then switched in the same tick (no turn running).
    expect(t.game.published.at(-1)).toMatchObject({ ack: 7, pending: "claude-sonnet", active: "claude-opus" });
    expect(t.game.modelRequest).toBeUndefined();
    expect(t.prepared).toEqual(["claude-sonnet"]);
    await t.runner.tick();
    expect(t.game.published.at(-1)).toEqual({
      catalog: [{ name: "claude-opus", label: "Claude Opus" }, { name: "claude-sonnet", label: "Claude Sonnet" }],
      active: "claude-sonnet",
    });
    // The same id again (an acknowledgement that didn't land): acknowledged, not requested twice.
    t.game.modelRequest = { id: 7, name: "claude-sonnet" };
    await t.runner.tick();
    expect(t.prepared).toEqual(["claude-sonnet"]);
    expect(t.game.modelRequest).toBeUndefined();
    // No model call was made and nothing of it reached a conversation.
    expect(t.api.requests).toHaveLength(0);
  } finally {
    t.cleanup();
  }
});

test("an unknown name is acknowledged and dropped; a failed publish is tried again", async () => {
  const t = setup();
  try {
    await t.runner.tick();
    t.game.modelsFail = 1;
    await t.runner.tick();
    expect(t.game.published).toHaveLength(0);
    t.game.modelRequest = { id: 3, name: "claude-mythical" };
    await t.runner.tick();
    expect(t.game.published.at(-1)).toMatchObject({ ack: 3, active: "claude-opus" });
    expect(t.game.published.at(-1)!.pending).toBeUndefined();
    expect(t.prepared).toEqual([]);
    expect(t.runner.pendingModel).toBeNull();
  } finally {
    t.cleanup();
  }
});

test("a request taken during a turn waits for it, shown as pending", async () => {
  const t = setup();
  try {
    let release = () => {};
    t.game.handlers.mine = () => new Promise((resolve) => (release = () => resolve({ ok: true, result: {} })));
    t.api.responses.push(
      { stop_reason: "tool_use", content: [{ type: "tool_use", id: "t1", name: "mine", input: { name: "coal" } }] },
      { stop_reason: "end_turn", content: [text("ok")] },
    );
    await t.runner.tick();
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await Bun.sleep(20);
    t.game.modelRequest = { id: 1, name: "claude-sonnet" };
    await t.runner.tick();
    expect(t.runner.busy).toBe(true);
    expect(t.game.published.at(-1)).toMatchObject({ ack: 1, pending: "claude-sonnet", active: "claude-opus" });
    expect(t.prepared).toEqual([]);
    release();
    await t.runner.idle();
    await t.runner.tick();
    expect(t.prepared).toEqual(["claude-sonnet"]);
    // The model never saw the choice.
    expect(JSON.stringify(t.api.requests.map((r) => r.messages))).not.toContain("claude-sonnet");
  } finally {
    t.cleanup();
  }
});

/** Holds the turn on a `mine` call until `release()`. */
async function heldTurn(t: ReturnType<typeof setup>) {
  let release = () => {};
  t.game.handlers.mine = () => new Promise((resolve) => (release = () => resolve({ ok: true, result: {} })));
  t.api.responses.push(
    { stop_reason: "tool_use", content: [{ type: "tool_use", id: "t1", name: "mine", input: { name: "coal" } }] },
    { stop_reason: "end_turn", content: [text("ok")] },
  );
  await t.runner.tick();
  t.game.push("message", { text: "mine coal" });
  await t.runner.tick();
  await Bun.sleep(20);
  return () => release();
}

test("an in-game choice is dropped when the app is paired again; the terminal's survives", async () => {
  const t = setup();
  try {
    const release = await heldTurn(t);
    t.game.modelRequest = { id: 4, name: "claude-sonnet" };
    await t.runner.tick();
    expect(t.runner.pendingRequest).toEqual({ name: "claude-sonnet", pairing: 1 });
    // Paired again (maybe by another player) before the turn ended: the choice goes.
    t.game.pairing = 2;
    await t.runner.tick();
    expect(t.runner.pendingRequest).toBeNull();
    // The terminal's request isn't bound to a pairing.
    t.runner.requestProfile("claude-sonnet");
    t.game.pairing = 3;
    await t.runner.tick();
    expect(t.runner.pendingRequest).toEqual({ name: "claude-sonnet" });
    release();
    await t.runner.idle();
    await t.runner.tick();
    expect(t.prepared).toEqual(["claude-sonnet"]);
  } finally {
    t.cleanup();
  }
});

test("an active name that isn't listed is left out of what's published", async () => {
  const t = setup();
  try {
    (t.runner as any).profiles.active = () => "";
    await t.runner.tick();
    await t.runner.tick();
    expect(t.game.published.at(-1)!.active).toBeUndefined();
    expect("active" in t.game.published.at(-1)!).toBe(false);
  } finally {
    t.cleanup();
  }
});
