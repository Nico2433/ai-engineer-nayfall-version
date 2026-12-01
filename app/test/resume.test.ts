// A turn cut off by a dropped connection before its first response is resumed once on reconnect.
import { test, expect } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, type MessagesAPI } from "../src/agent";
import type { AgentSettings } from "../src/profiles";
import { Runner, type RunnerState, type StateStore } from "../src/runner";
import { FakeAPI, FakeGame, text } from "./fakes";
import { CATALOG } from "./tool-catalog";

const CLAUDE: AgentSettings = { model: "opus", effort: "medium" };
const end = (t: string) => ({ stop_reason: "end_turn", content: [text(t)] });

function memoryStore(): StateStore & { state: RunnerState | null; seen: RunnerState[] } {
  return {
    state: null,
    seen: [],
    load() {
      return this.state && structuredClone(this.state);
    },
    save(state) {
      this.state = structuredClone(state);
      this.seen.push(structuredClone(state));
    },
  };
}

/** A model that never answers until the request is aborted (the connection drops while it thinks). */
function hanging() {
  const api = { calls: 0 } as { calls: number } & MessagesAPI;
  (api as unknown as { beta: unknown }).beta = {
    messages: {
      stream: (_: unknown, options?: { signal?: AbortSignal }) => {
        api.calls++;
        return {
          on: () => {},
          finalMessage: () =>
            new Promise((_, reject) => {
              options?.signal?.addEventListener("abort", () => reject(new Error("aborted")));
            }),
        };
      },
    },
  };
  return api;
}

/** One session: a runner on `game` with `api`, ended by the connection dropping after `during` has run. */
async function session(game: FakeGame, store: StateStore, dir: string, api: MessagesAPI, during: (runner: Runner) => Promise<void>) {
  const runner = new Runner(game.asGame(), new Agent(api, CLAUDE, dir, "s", CATALOG), () => {}, store);
  await runner.tick();
  await during(runner);
  const poll = game.poll.bind(game);
  game.poll = async () => {
    throw new Error("RCON closed");
  };
  await expect(runner.tick()).rejects.toThrow();
  await runner.shutdown();
  game.poll = poll;
}

const count = (haystack: string, needle: string) => haystack.split(needle).length - 1;

test("a request cut off before its first response is resumed once on reconnect, without appending it again", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-resume-"));
  try {
    const game = new FakeGame();
    const store = memoryStore();
    const first = hanging();
    await session(game, store, dir, first, async (runner) => {
      game.push("message", { text: "make gears" });
      await runner.tick();
      await Bun.sleep(10); // the model is answering
    });
    expect(first.calls).toBe(1);
    expect(store.state?.awaiting).toMatchObject({ at: 0 });
    expect(store.state?.queued).toBeUndefined(); // the request is in the conversation, not the queue
    const api = new FakeAPI([end("Making gears.")]);
    const agent = new Agent(api.asAPI(), CLAUDE, dir, "s", CATALOG);
    const runner = new Runner(game.asGame(), agent, () => {}, store);
    await runner.tick();
    await runner.idle();
    expect(api.requests).toHaveLength(1);
    expect(count(JSON.stringify(api.requests[0]!.messages), "[Your owner says] make gears")).toBe(1);
    expect(agent.history.map((m) => m.role)).toEqual(["user", "assistant"]);
    expect(store.state?.awaiting).toBeUndefined();
    // Marked as resumed before the call.
    expect(store.seen.some((s) => s.awaiting?.resumed === true)).toBe(true);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("a resumed turn cut off again is never resumed a second time", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-resume-"));
  try {
    const game = new FakeGame();
    const store = memoryStore();
    await session(game, store, dir, hanging(), async (runner) => {
      game.push("message", { text: "make gears" });
      await runner.tick();
      await Bun.sleep(10);
    });
    const second = hanging();
    await session(game, store, dir, second, async () => {
      await Bun.sleep(10); // the resume hangs too
    });
    expect(second.calls).toBe(1);
    expect(store.state?.awaiting?.resumed).toBe(true);
    const third = new FakeAPI([]);
    const runner = new Runner(game.asGame(), new Agent(third.asAPI(), CLAUDE, dir, "s", CATALOG), () => {}, store);
    await runner.tick();
    await runner.tick();
    await runner.idle();
    expect(third.requests).toHaveLength(0);
    expect(store.state?.awaiting).toBeUndefined();
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("a Stop or a clear drops the marker: nothing is resumed", async () => {
  for (const control of ["stop", "reset"] as const) {
    const dir = mkdtempSync(join(tmpdir(), "aie-resume-"));
    try {
      const game = new FakeGame();
      const store = memoryStore();
      await session(game, store, dir, hanging(), async (runner) => {
        game.push("message", { text: "make gears" });
        await runner.tick();
        await Bun.sleep(10);
        game.push(control);
        await runner.tick();
        await runner.idle();
      });
      expect(store.state?.awaiting).toBeUndefined();
      const api = new FakeAPI([]);
      const runner = new Runner(game.asGame(), new Agent(api.asAPI(), CLAUDE, dir, "s", CATALOG), () => {}, store);
      await runner.tick();
      await runner.idle();
      expect(api.requests).toHaveLength(0);
    } finally {
      rmSync(dir, { recursive: true });
    }
  }
  // A Stop that arrives while the app was away cancels the resume too.
  const dir = mkdtempSync(join(tmpdir(), "aie-resume-"));
  try {
    const game = new FakeGame();
    const store = memoryStore();
    await session(game, store, dir, hanging(), async (runner) => {
      game.push("message", { text: "make gears" });
      await runner.tick();
      await Bun.sleep(10);
    });
    game.push("stop");
    const api = new FakeAPI([]);
    const runner = new Runner(game.asGame(), new Agent(api.asAPI(), CLAUDE, dir, "s", CATALOG), () => {}, store);
    await runner.tick();
    await runner.idle();
    expect(api.requests).toHaveLength(0);
    expect(store.state?.awaiting).toBeUndefined();
  } finally {
    rmSync(dir, { recursive: true });
  }
});
