import { test, expect } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, GIVE_NUDGE, HAND_OVER_NUDGE, INSERT_NUDGE, MIN_ROOM, localJobRule } from "../src/agent";
import type { LocalModel } from "../src/config";
import type { Tip } from "../src/tips";
import { readFileSync } from "node:fs";
import { AUTO_TURNS, IDLE_NUDGE_MAX_TICKS, IDLE_NUDGE_TICKS, RESUME_TICKS, Runner, currentRequest, type RunnerState } from "../src/runner";
import { FakeAPI, FakeGame, call, text } from "./fakes";
import { CATALOG } from "./tool-catalog";

function setup(responses: ConstructorParameters<typeof FakeAPI>[0]) {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const api = new FakeAPI(responses);
  const game = new FakeGame();
  const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium" }, dir, "s", CATALOG));
  return { api, game, runner, dir, cleanup: () => rmSync(dir, { recursive: true }) };
}

test("old history is skipped; an owner message starts a turn with the current view", async () => {
  const t = setup([{ stop_reason: "end_turn", content: [text("Hello!")] }]);
  try {
    t.game.push("message", { text: "from before the app started" });
    await t.runner.tick(); // the first poll only records where to start
    expect(t.runner.busy).toBe(false);
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    const input = t.api.requests[0]!.messages[0].content[0].text as string;
    expect(input).toContain("[Your owner says] hi");
    expect(input).not.toContain("from before");
    expect(input).toContain("[What you see now]");
    expect(t.game.said).toEqual([{ text: "Hello!", progress: false }]);
    expect(t.game.statuses).toEqual(["Thinking... · $0.00", "$0.00 spent"]); // the cost shows even at $0
  } finally {
    t.cleanup();
  }
});

test("a local model is free: the status shows no cost", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("Hello!")] }]);
  const game = new FakeGame();
  const local = { url: "http://localhost:11434", model: "qwen3:4b", context: 16384, think: true };
  const agent = new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local }, dir, "s", CATALOG);
  const runner = new Runner(game.asGame(), agent);
  try {
    await runner.tick();
    game.push("message", { text: "hi" });
    await runner.tick();
    await runner.idle();
    expect(game.statuses).toEqual(["Thinking...", ""]);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("job events wake the AI, but only a limited number of times per owner message", async () => {
  const replies = Array.from({ length: AUTO_TURNS + 1 }, () => ({ stop_reason: "end_turn", content: [text("ok")] }));
  const t = setup(replies);
  try {
    await t.runner.tick();
    t.game.push("job_done", { job: "mining iron-ore", result: { mined: 10 } });
    await t.runner.tick();
    expect(t.runner.busy).toBe(false); // events alone, before any owner message, start nothing
    t.game.push("message", { text: "mine iron" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests).toHaveLength(1);
    for (let i = 0; i < AUTO_TURNS + 3; i++) {
      t.game.push("job_done", { job: "x", result: {} });
      await t.runner.tick();
      await t.runner.idle();
    }
    expect(t.api.requests).toHaveLength(1 + AUTO_TURNS);
    expect(t.api.requests[1]!.messages.at(-1).content[0].text).toContain("job_done: x");
  } finally {
    t.cleanup();
  }
});

test("a restarted app carries on with recent events and skips stale ones", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const api = new FakeAPI([
    { stop_reason: "end_turn", content: [text("Mining.")] },
    { stop_reason: "end_turn", content: [text("Iron is mined.")] },
  ]);
  const game = new FakeGame();
  let state: RunnerState | null = null;
  const store = { load: () => state, save: (s: RunnerState) => void (state = s) };
  const agent = () => new Agent(api.asAPI(), { model: "opus", effort: "medium" }, dir, "s", CATALOG);
  try {
    const first = new Runner(game.asGame(), agent(), undefined, store);
    await first.tick();
    game.push("message", { text: "mine iron" });
    await first.tick();
    await first.idle();
    await first.tick();

    // The app is closed; jobs keep finishing in the game.
    game.push("job_done", { job: "old job" });
    game.tick = RESUME_TICKS + 100;
    game.push("job_done", { job: "mining iron-ore" });

    const second = new Runner(game.asGame(), agent(), undefined, store);
    await second.tick();
    await second.idle();
    expect(api.requests).toHaveLength(2);
    const input = api.requests[1]!.messages.at(-1).content[0].text as string;
    expect(input).toContain("job_done: mining iron-ore");
    expect(input).not.toContain("old job");

    // A status left over from an app that stopped mid-turn is cleared on start.
    const before = game.statuses.length;
    await new Runner(game.asGame(), agent(), undefined, store).tick();
    expect(game.statuses.slice(before)).toEqual(["$0.00 spent"]);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("event turns that just start the next step stay out of the game chat; running out of turns is announced once", async () => {
  const replies = [
    { stop_reason: "end_turn", content: [text("On it.")] },
    // Starting the job ends each turn, so the note comes in the same response.
    ...Array.from({ length: AUTO_TURNS }, (_, i) => ({
      stop_reason: "tool_use",
      content: [text("Collecting coal."), call(`m${i}`, "mine", { name: "coal" })],
    })),
  ];
  const t = setup(replies);
  try {
    await t.runner.tick();
    t.game.push("message", { text: "get coal" });
    await t.runner.tick();
    await t.runner.idle();
    for (let i = 0; i < AUTO_TURNS + 2; i++) {
      t.game.push("job_done", { job: "x", result: {} });
      await t.runner.tick();
      await t.runner.idle();
    }
    expect(t.game.said.filter((s) => !s.progress).map((s) => s.text)).toEqual([
      "On it.",
      "I've paused to keep API costs in check. Send me a message to keep going.",
    ]);
    expect(t.game.said.filter((s) => s.text === "Collecting coal." && s.progress)).toHaveLength(AUTO_TURNS);
  } finally {
    t.cleanup();
  }
});

test("stop aborts the running turn", async () => {
  const t = setup([{ stop_reason: "tool_use", content: [call("t", "mine", { name: "coal" })] }]);
  try {
    let release: () => void = () => {};
    t.game.handlers.mine = () =>
      new Promise((resolve) => (release = () => resolve({ ok: true, result: { started: "mining coal" } })));
    await t.runner.tick();
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await Bun.sleep(20); // the turn is now waiting on the mine tool
    t.game.push("stop");
    await t.runner.tick();
    release();
    await t.runner.idle();
    expect(t.game.said.some((s) => s.text === "Stopped.")).toBe(true);
    expect(t.api.requests).toHaveLength(1); // no further model calls after stop
  } finally {
    t.cleanup();
  }
});

test("clearing the chat stops the turn and starts a new conversation", async () => {
  const t = setup([
    { stop_reason: "tool_use", content: [call("t", "mine", { name: "coal" })] },
    { stop_reason: "end_turn", content: [text("Hi again.")] },
  ]);
  try {
    let release: () => void = () => {};
    t.game.handlers.mine = () =>
      new Promise((resolve) => (release = () => resolve({ ok: true, result: { started: "mining coal" } })));
    await t.runner.tick(); // the first poll only records where to start
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await Bun.sleep(20); // the turn is now waiting on the mine tool
    t.game.push("reset");
    t.game.keepBusy = true;
    await t.runner.tick();
    expect(t.runner.busy).toBe(true); // keep-busy turning on waits for the reset
    release();
    await t.runner.idle();
    t.game.push("message", { text: "hello" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests).toHaveLength(2);
    const messages = t.api.requests[1]!.messages;
    expect(messages).toHaveLength(1); // nothing from before the reset
    expect(messages[0].content[0].text).toContain("[Your owner says] hello");
    expect(messages[0].content[0].text).toContain("Autopilot is on.");
  } finally {
    t.cleanup();
  }
});

test("keep-busy mode: turning it on or off costs no turn; the AI is told on the next one", async () => {
  const t = setup([
    { stop_reason: "end_turn", content: [text("ok")] },
    { stop_reason: "end_turn", content: [text("ok")] },
  ]);
  try {
    await t.runner.tick();
    t.game.keepBusy = true;
    t.game.autopilot = true; // the mod's build order takes it from here
    await t.runner.tick();
    expect(t.runner.busy).toBe(false);
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests).toHaveLength(1);
    expect(t.api.requests[0]!.messages.at(-1).content[0].text).toContain("Autopilot is on.");
    t.game.keepBusy = false;
    await t.runner.tick();
    expect(t.runner.busy).toBe(false); // turning it off doesn't cost a turn
    t.game.push("message", { text: "hi again" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests[1]!.messages.at(-1).content[0].text).toContain("Autopilot mode is now OFF");
  } finally {
    t.cleanup();
  }
});

test("a local model's automatic turns aren't limited (it's free): it keeps going until told to stop", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const api = new FakeAPI(Array.from({ length: AUTO_TURNS + 4 }, () => ({ stop_reason: "end_turn", content: [text("ok")] })));
  const game = new FakeGame();
  const local = { url: "http://localhost:11434", model: "qwen3:4b", context: 16384, think: true };
  const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local }, dir, "s", CATALOG));
  try {
    await runner.tick();
    game.push("message", { text: "what's the plan?" }); // not a request, so the "ok" replies aren't nudged
    await runner.tick();
    await runner.idle();
    game.keepBusy = true;
    for (let i = 0; i < AUTO_TURNS + 3; i++) {
      game.push("job_done", { job: "x", result: {} });
      await runner.tick();
      await runner.idle();
    }
    expect(api.requests).toHaveLength(AUTO_TURNS + 4);
    expect(game.said.some((s) => s.text.includes("I've stopped here"))).toBe(false);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("finished research waits for the next turn; the owner dying wakes the engineer", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const done = { stop_reason: "end_turn", content: [text("Nice work!")] };
  const api = new FakeAPI([done, done]);
  const game = new FakeGame();
  const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium" }, dir, "s", CATALOG));
  try {
    await runner.tick();
    game.push("research_finished", { name: "automation" });
    await runner.tick();
    await runner.idle();
    expect(api.requests).toHaveLength(0);
    game.push("message", { text: "how's it going" });
    await runner.tick();
    await runner.idle();
    expect(api.requests[0]!.messages[0].content[0].text).toContain("research_finished: automation");
    game.push("owner_died", { cause: "small-biter" });
    await runner.tick();
    await runner.idle();
    expect(api.requests).toHaveLength(2);
    expect(JSON.stringify(api.requests[1]!.messages.at(-1))).toContain("owner_died: your owner was killed by small-biter");
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("other players' messages are labelled, and cheats only run on the owner's requests", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const cheat = { stop_reason: "tool_use", content: [call("c", "cheat_items", { item: "iron-plate", count: 10 })] };
  const done = { stop_reason: "end_turn", content: [text("ok")] };
  const api = new FakeAPI([cheat, done, cheat, done]);
  const game = new FakeGame();
  game.cheatsAllowed = true;
  const local = { url: "http://localhost:11434", model: "qwen3:4b", context: 16384, think: true, cheats: true };
  const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local }, dir, "s", CATALOG));
  const turn = async (data: Record<string, unknown>) => {
    game.push("message", data);
    await runner.tick();
    await runner.idle();
  };
  try {
    await runner.tick();
    await turn({ text: "make plates", from: "Bob" });
    expect(api.requests[0]!.messages[0].content[0].text).toContain("[Player Bob says] make plates");
    expect(api.requests[0]!.tools.map((t: { name: string }) => t.name)).not.toContain("run_lua"); // a guest's turn isn't shown the cheats
    expect(api.requests[0]!.system).toContain("[Player <name> says]");
    expect(game.calls.some((c) => c.name === "cheat_items")).toBe(false); // refused: Bob asked
    await turn({ text: "make plates" });
    expect(game.calls.filter((c) => c.name === "cheat_items")).toHaveLength(1); // the owner asked
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("cheat tools are offered only while both the app's settings and the map's setting allow them", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const lua = { stop_reason: "tool_use", content: [call("l", "run_lua", { code: "return 1" })] };
  const done = { stop_reason: "end_turn", content: [text("ok")] };
  const api = new FakeAPI([lua, done, done, done]);
  const game = new FakeGame();
  const local = { url: "http://localhost:11434", model: "qwen3:4b", context: 16384, think: true, cheats: true };
  const agent = new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local }, dir, "s", CATALOG);
  const runner = new Runner(game.asGame(), agent);
  const names = (i: number) => api.requests[i]!.tools.map((t: { name: string }) => t.name);
  const turn = async () => {
    game.push("message", { text: "give me plates" });
    await runner.tick();
    await runner.idle();
  };
  try {
    await runner.tick();
    // The app allows cheats, the map doesn't: not offered, and a call is refused without reaching the game.
    await turn();
    expect(names(0)).not.toContain("run_lua");
    expect(names(0)).not.toContain("cheat_items");
    expect(api.requests[0]!.system).not.toContain("Cheats are on");
    expect(game.calls.some((c) => c.name === "run_lua")).toBe(false);
    // An admin turns the map setting on: offered from the next request.
    game.cheatsAllowed = true;
    const before = api.requests.length;
    await turn();
    expect(names(before)).toContain("run_lua");
    expect(api.requests[before]!.system).toContain("Cheats are on");
    // The app's own setting off: never offered, whatever the map says.
    const off = new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local: { ...local, cheats: false } }, dir, "t", CATALOG);
    off.setMapCheats(true);
    expect(off.cheats).toBe(false);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("with keep-busy off, a local model told only hello is reminded to just reply and can't start work", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const api = new FakeAPI([
    { stop_reason: "tool_use", content: [text("Hello! Starting the early-game plan."), call("m", "mine", { name: "wood" })] },
    { stop_reason: "end_turn", content: [text("Hello!")] },
    { stop_reason: "tool_use", content: [call("m1b", "mine", { name: "wood" })] },
    { stop_reason: "end_turn", content: [text("You're welcome!")] },
    { stop_reason: "tool_use", content: [call("m2", "mine", { name: "wood" })] },
  ]);
  const game = new FakeGame();
  const local = { url: "http://localhost:11434", model: "qwen3:4b", context: 16384, think: true };
  const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local }, dir, "s", CATALOG));
  try {
    await runner.tick();
    game.push("message", { text: "Hello!" });
    await runner.tick();
    await runner.idle();
    expect(api.requests[0]!.messages[0].content[0].text).toContain("Autopilot mode is off: do what was asked");
    expect(game.calls.some((c) => c.name === "mine")).toBe(false);
    game.push("message", { text: "okay thanks again" }); // thanks is chat too
    await runner.tick();
    await runner.idle();
    expect(game.calls.some((c) => c.name === "mine")).toBe(false);
    game.push("message", { text: "get me wood" });
    await runner.tick();
    await runner.idle();
    expect(game.calls.some((c) => c.name === "mine")).toBe(true); // a real request works
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("keep-busy mode: a local model isn't woken when there's nothing to do (it would improvise)", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("ok")] }]);
  const game = new FakeGame();
  const local = { url: "http://localhost:11434", model: "qwen3:4b-instruct", context: 16384, think: false };
  const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local }, dir, "s", CATALOG));
  try {
    await runner.tick();
    game.keepBusy = true;
    game.autopilot = false;
    for (const tick of [10, 10 + IDLE_NUDGE_TICKS, 10 + IDLE_NUDGE_MAX_TICKS * 3]) {
      game.tick = tick;
      await runner.tick();
      await runner.idle();
    }
    expect(api.requests).toHaveLength(0);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("keep-busy off Nauvis: needing the owner wakes the AI once by its event, never by idle nudges", async () => {
  const t = setup([{ stop_reason: "end_turn", content: [text("Please bring coal.")] }, { stop_reason: "end_turn", content: [text("ok")] }]);
  const at = async (tick: number) => {
    t.game.tick = tick;
    await t.runner.tick();
    await t.runner.idle();
    return t.api.requests.length;
  };
  try {
    await t.runner.tick();
    t.game.keepBusy = true;
    t.game.autopilot = false;
    t.game.keepBusyState = "needs_owner";
    t.game.push("keep_busy_needs_owner", { reason: "bring 14 coal (found on nauvis) for stone-furnace", told_owner: true });
    expect(await at(10)).toBe(1);
    const said = t.api.requests[0]!.messages.at(-1).content.map((c: { text?: string }) => c.text ?? "").join(" ");
    expect(said).toContain("bring 14 coal");
    expect(said).toContain("already asked your owner"); // the mod told them in the chat window: not said twice
    for (const tick of [10 + IDLE_NUDGE_TICKS, 10 + IDLE_NUDGE_MAX_TICKS * 3]) expect(await at(tick)).toBe(1);
    t.game.keepBusyState = "nothing_left";
    expect(await at(10 + IDLE_NUDGE_MAX_TICKS * 6)).toBe(1);
  } finally {
    t.cleanup();
  }
});

test("keep-busy mode: automatic turns aren't limited", async () => {
  const replies = Array.from({ length: AUTO_TURNS + 4 }, () => ({ stop_reason: "end_turn", content: [text("ok")] }));
  const t = setup(replies);
  try {
    await t.runner.tick();
    t.game.keepBusy = true;
    t.game.busy = true; // a job is running, so idle wake-ups stay out of this
    t.game.push("message", { text: "what are you up to" });
    await t.runner.tick();
    await t.runner.idle();
    for (let i = 0; i < AUTO_TURNS + 3; i++) {
      t.game.push("job_done", { job: "x", result: {} });
      await t.runner.tick();
      await t.runner.idle();
    }
    expect(t.api.requests).toHaveLength(AUTO_TURNS + 4);
    expect(t.game.said.some((s) => s.text.includes("paused"))).toBe(false);
  } finally {
    t.cleanup();
  }
});

test("keep-busy mode: once the build order is done, nothing running wakes the AI, waiting longer while wake-ups start nothing", async () => {
  const replies = Array.from({ length: 4 }, () => ({ stop_reason: "end_turn", content: [text("ok")] }));
  const t = setup(replies);
  const at = async (tick: number) => {
    t.game.tick = tick;
    await t.runner.tick();
    await t.runner.idle();
    return t.api.requests.length;
  };
  try {
    await t.runner.tick();
    t.game.keepBusy = true;
    t.game.autopilot = true;
    expect(await at(0)).toBe(0); // the build order runs: no turns
    expect(await at(IDLE_NUDGE_MAX_TICKS * 2)).toBe(0);
    t.game.autopilot = false; // done
    expect(await at(10)).toBe(0); // idle from here
    expect(await at(10 + IDLE_NUDGE_TICKS - 1)).toBe(0);
    expect(await at(10 + IDLE_NUDGE_TICKS)).toBe(1);
    const woken = t.api.requests[0]!.messages.at(-1).content[0].text as string;
    expect(woken).toContain("idle: autopilot mode is on, but the game's own build order");
    expect(woken).toContain("Autopilot is on."); // told on its first turn
    const start = 10 + IDLE_NUDGE_TICKS + 1; // that wake-up started nothing: the next one waits twice as long
    expect(await at(start)).toBe(1);
    expect(await at(start + IDLE_NUDGE_TICKS)).toBe(1);
    expect(await at(start + 2 * IDLE_NUDGE_TICKS)).toBe(2);
    // A running job resets the wait; nothing is woken while it runs.
    t.game.busy = true;
    expect(await at(100_000)).toBe(2);
    t.game.busy = false;
    expect(await at(100_001)).toBe(2);
    expect(await at(100_001 + IDLE_NUDGE_TICKS)).toBe(3);
    // Turned off: no more wake-ups.
    t.game.keepBusy = false;
    expect(await at(200_000)).toBe(3);
    expect(await at(200_000 + IDLE_NUDGE_MAX_TICKS)).toBe(3);
  } finally {
    t.cleanup();
  }
});

test("the build order's new log lines are printed in the terminal, not old ones", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const game = new FakeGame();
  const lines: string[] = [];
  const runner = new Runner(game.asGame(), new Agent(new FakeAPI([]).asAPI(), { model: "opus", effort: "medium" }, dir, "s", CATALOG), (l) => lines.push(l));
  try {
    game.buildLog = [{ n: 1, text: "from before the app started" }];
    await runner.tick();
    game.buildLog.push({ n: 2, text: "building a coal loop" }, { n: 3, text: "refueling machines" });
    await runner.tick();
    await runner.tick();
    expect(lines.filter((l) => l.startsWith("build order:"))).toEqual(["build order: building a coal loop", "build order: refueling machines"]);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("terminal lines the chat window doesn't already show go to it too", async () => {
  const t = setup([
    { stop_reason: "tool_use", content: [call("t", "mine", { name: "coal" })] },
    { stop_reason: "end_turn", content: [text("Mining.")] },
  ]);
  try {
    await t.runner.tick();
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.game.logged.some((l) => l.includes('tool mine {"name":"coal"}'))).toBe(true);
    expect(t.game.logged.some((l) => l.includes("turn took"))).toBe(true);
    // The owner's message and the reply are already in the window.
    expect(t.game.logged.some((l) => l.includes("mine coal") || l.includes("Mining."))).toBe(false);
  } finally {
    t.cleanup();
  }
});

test("crafting finishing during a job waits for the job; routine events skip the automatic look around", async () => {
  const t = setup([
    { stop_reason: "end_turn", content: [text("On it.")] },
    { stop_reason: "end_turn", content: [text("Done.")] },
  ]);
  try {
    await t.runner.tick();
    t.game.push("message", { text: "build drills" });
    await t.runner.tick();
    await t.runner.idle();
    t.game.busy = true;
    t.game.push("crafting_done", { inventory: [] });
    await t.runner.tick();
    expect(t.runner.busy).toBe(false);
    t.game.busy = false;
    t.game.push("job_done", { job: "4 steps", result: {} });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests).toHaveLength(2);
    const input = t.api.requests[1]!.messages.at(-1).content[0].text as string;
    expect(input).toContain("crafting_done");
    expect(input).toContain("job_done: 4 steps");
    expect(input).not.toContain("[What you see now]");
  } finally {
    t.cleanup();
  }
});

test("a reminder wakes the AI saying the timer is done, with the note and a fresh look around", async () => {
  const t = setup([
    { stop_reason: "end_turn", content: [text("Waiting.")] },
    { stop_reason: "end_turn", content: [text("Harvesting.")] },
  ]);
  try {
    await t.runner.tick();
    t.game.push("message", { text: "get wood" });
    await t.runner.tick();
    await t.runner.idle();
    t.game.push("reminder", { note: "harvest the wood-rock-trees" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests).toHaveLength(2);
    const input = t.api.requests[1]!.messages.at(-1).content[0].text as string;
    expect(input).toContain(
      "reminder: Reminder fired; this timer is no longer pending. Use the current observation and act on the note. Note: harvest the wood-rock-trees",
    );
    expect(input.match(/\[What you see now\]/g)).toHaveLength(1);
  } finally {
    t.cleanup();
  }
});

test("polls tell the mod while a turn runs, so the build order waits for it", async () => {
  const t = setup([{ stop_reason: "tool_use", content: [call("t", "mine", { name: "coal" })] }]);
  try {
    let release: () => void = () => {};
    t.game.handlers.mine = () => new Promise((resolve) => (release = () => resolve({ ok: true, result: { started: "mining coal" } })));
    await t.runner.tick();
    t.game.push("message", { text: "mine coal" });
    await t.runner.tick();
    await Bun.sleep(20); // the turn is now waiting on the mine tool
    await t.runner.tick();
    release();
    await t.runner.idle();
    await t.runner.tick();
    expect(t.game.thinking).toEqual([false, false, true, false]);
  } finally {
    t.cleanup();
  }
});

test("the estimated cost is added up and shown in the status", async () => {
  const t = setup([
    {
      stop_reason: "end_turn",
      content: [text("Hi")],
      model: "claude-sonnet-5-5",
      usage: { input_tokens: 1000, output_tokens: 1000, cache_read_input_tokens: 1_000_000, cache_creation_input_tokens: 0 },
    } as any,
  ]);
  try {
    await t.runner.tick();
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    // 1000 * $2 + 1000 * $10 + 1M * $0.20, per million tokens = $0.212
    expect(t.game.statuses.at(-1)).toBe("$0.21 spent");
  } finally {
    t.cleanup();
  }
});

test("the engineer's name is told once on the next turn, and again after a rename, without starting a turn", async () => {
  const t = setup([
    { stop_reason: "end_turn", content: [text("Hi!")] },
    { stop_reason: "end_turn", content: [text("Sure.")] },
    { stop_reason: "end_turn", content: [text("Okay.")] },
  ]);
  const input = (i: number) => t.api.requests[i]!.messages.at(-1).content[0].text as string;
  try {
    t.game.name = "Rusty";
    await t.runner.tick();
    await t.runner.tick();
    expect(t.api.requests).toHaveLength(0); // a name alone doesn't wake the AI
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    expect(input(0)).toContain("[Setting] Your name is Rusty");
    t.game.push("message", { text: "mine wood" });
    await t.runner.tick();
    await t.runner.idle();
    expect(input(1)).not.toContain("Your name is");
    t.game.name = "Bolt";
    t.game.push("message", { text: "hello" });
    await t.runner.tick();
    await t.runner.idle();
    expect(input(2)).toContain("[Setting] Your name is Bolt");
  } finally {
    t.cleanup();
  }
});

test("the mod's own corpse trips don't wake the AI; they ride along with the next turn", async () => {
  const t = setup([{ stop_reason: "end_turn", content: [text("Okay.")] }]);
  try {
    await t.runner.tick();
    t.game.push("corpse_unsafe", { position: { x: 1, y: 2 }, danger: "deadly: within reach of an enemy medium-worm-turret" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests).toHaveLength(0);
    t.game.push("message", { text: "what happened?" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests[0]!.messages.at(-1).content[0].text).toContain("corpse_unsafe");
  } finally {
    t.cleanup();
  }
});

test("the world's notes are in the system prompt, and follow the engineer to another planet", async () => {
  const t = setup([
    { stop_reason: "end_turn", content: [text("Hi!")] },
    { stop_reason: "end_turn", content: [text("Sure.")] },
  ]);
  const system = (i: number) => t.api.requests[i]!.system[0].text as string;
  try {
    t.game.surface = "lignumis";
    t.game.brief = "This world (lignumis) isn't the standard start: there is no iron here at all";
    await t.runner.tick();
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    expect(system(0)).toContain("This world:\n- This world (lignumis) isn't the standard start: there is no iron here at all\n- Planet: lignumis.");
    expect(system(0)).not.toContain("On Nauvis:");
    expect(t.api.requests[0]!.messages.at(-1).content[0].text).not.toContain("This world");
    // Off to Nauvis: its pack instead, no brief (a vanilla world has none).
    t.game.surface = "nauvis";
    t.game.brief = undefined;
    t.game.push("message", { text: "we landed" });
    await t.runner.tick();
    await t.runner.idle();
    expect(system(1)).toContain("On Nauvis:");
    expect(system(1)).toContain("This world:\n- Planet: nauvis.");
    expect(system(1)).not.toContain("This world (lignumis)");
  } finally {
    t.cleanup();
  }
});

// The model only sees the planet it is on (docs/decisions.md): on Obsidiax nothing in the request (prompt,
// tools, keep-busy notice, local nudges) tells it to build drills, coal loops, chop trees for wood or lay out
// steam power; on Nauvis its pack still does.
test("off Nauvis the request carries no Nauvis playbook; on Nauvis the pack has it", async () => {
  const run = async (surface: string, brief: string, patches: boolean) => {
    const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
    const api = new FakeAPI([
      { stop_reason: "end_turn", content: [text("I've put the stone into the chest.")] },
      { stop_reason: "end_turn", content: [text("ok")] },
      { stop_reason: "end_turn", content: [text("Mined 5 stone.")] },
      { stop_reason: "end_turn", content: [text("ok")] },
      { stop_reason: "end_turn", content: [text("Here you go.")] },
      { stop_reason: "end_turn", content: [text("ok")] },
    ]);
    const game = new FakeGame();
    const local = { url: "http://localhost:11434", model: "qwen3:4b-instruct", context: 32768, think: false };
    const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local, humor: 3 }, dir, "s", CATALOG));
    try {
      game.surface = surface;
      game.brief = brief;
      game.patches = patches;
      game.keepBusy = true;
      await runner.tick();
      for (const words of ["put 10 stone in the chest at 1,1", "give me 5 stone", "bring me 3 stone"]) {
        game.push("message", { text: words });
        await runner.tick();
        await runner.idle();
      }
      return JSON.stringify(api.requests);
    } finally {
      rmSync(dir, { recursive: true });
    }
  };
  // Claude with keep-busy on, woken idle (the idle notice).
  const idle = async (surface: string, brief: string, patches: boolean) => {
    const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
    const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("ok")] }]);
    const game = new FakeGame();
    const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium", humor: 3 }, dir, "s", CATALOG));
    try {
      game.surface = surface;
      game.brief = brief;
      game.patches = patches;
      await runner.tick();
      game.keepBusy = true;
      game.autopilot = false;
      for (const tick of [10, 10 + IDLE_NUDGE_TICKS]) {
        game.tick = tick;
        await runner.tick();
        await runner.idle();
      }
      expect(api.requests).toHaveLength(1);
      return JSON.stringify(api.requests);
    } finally {
      rmSync(dir, { recursive: true });
    }
  };
  const brief = "No resource patches: harvest mature rock plants for materials and grow more from seeds.";
  // (No ore patches here: mine_patch isn't offered, so the request has no drills in it.)
  const obsidiax = await run("obsidiax", brief, false);
  const obsidiaxIdle = await idle("obsidiax", brief, false);
  for (const nudge of [INSERT_NUDGE, HAND_OVER_NUDGE, GIVE_NUDGE, "Autopilot is on.", "Your personality"]) expect(obsidiax).toContain(JSON.stringify(nudge).slice(1, -1));
  expect(obsidiaxIdle).toContain("idle: autopilot mode is on");
  expect(obsidiaxIdle).toContain("Your personality");
  // The local request is whole-text checked (its tools are filtered: no mine_patch here). Claude's tool list is static
  // (docs/plans/tool-filtering.md): only its prompt and messages are checked, and its tools are the same on every planet.
  const sansTools = (request: string) => JSON.stringify(JSON.parse(request).map(({ tools, ...rest }: any) => rest));
  for (const request of [obsidiax, sansTools(obsidiaxIdle)]) {
    expect(request).not.toContain("On Nauvis:");
    expect(request).not.toMatch(/build (a |the )?drills?|drill|coal|steam|boiler|offshore|chop|trees? for wood|wood from trees|biter|furnace|\blab\b|\bore\b|-ore\b|iron|keep_clear|power plant/i);
  }
  const nauvis = await run("nauvis", "Standard start: mine iron-ore, copper-ore, coal and stone from patches.", true);
  expect(nauvis).toContain("On Nauvis:");
  expect(nauvis).toContain("mine_patch");
  expect(obsidiax).not.toContain("mine_patch");
  // Claude's catalog doesn't move with the planet.
  const claudeTools = (request: string) => JSON.stringify(JSON.parse(request)[0].tools);
  const nauvisIdle = await idle("nauvis", "Standard start: mine iron-ore, copper-ore, coal and stone from patches.", true);
  expect(claudeTools(obsidiaxIdle)).toBe(claudeTools(nauvisIdle));
  expect(claudeTools(obsidiaxIdle)).toContain("mine_patch");
  expect(nauvis).toContain("Free coal loop");
  expect(nauvis).toContain("offshore_pump, boiler and steam_engine");
});

const GLEBA_TIPS: Tip[] = [
  { id: "gleba-briefing", title: "Gleba", text: "A swampy planet where everything spoils.", indent: 0 },
  { id: "spoilables", title: "Spoilage", text: "Spoiled items become [item=spoilage].", indent: 1 },
];

test("research keeps the world notes; a new status is a [World] line once per change, on the first turn and after a new chat", async () => {
  const thought = { type: "thinking", thinking: "plan", signature: "sig" };
  const t = setup([
    { stop_reason: "end_turn", content: [thought, text("Hi!")] },
    { stop_reason: "end_turn", content: [text("Okay.")] },
    { stop_reason: "end_turn", content: [text("Noted.")] },
    { stop_reason: "end_turn", content: [text("Hello again.")] },
  ]);
  const system = (i: number) => t.api.requests[i]!.system[0].text as string;
  const input = (i: number) => t.api.requests[i]!.messages.at(-1).content[0].text as string;
  const fingerprint = () => JSON.parse(readFileSync(join(t.dir, "s.json"), "utf8")).fingerprint as string;
  const say = async (words: string) => {
    t.game.push("message", { text: words });
    await t.runner.tick();
    await t.runner.idle();
  };
  try {
    t.game.surface = "gleba";
    t.game.brief = "Planet gleba, not the standard start. Ground: stone -> stone.";
    t.game.worldStatus = "Makeable now: furnace stone-furnace. Fuels: wood 2 MJ.";
    t.game.tipList = GLEBA_TIPS;
    t.game.worldRev = 1;
    await t.runner.tick(); // the first poll only records where to start
    await t.runner.tick();
    expect(t.api.requests).toHaveLength(0); // the world alone doesn't wake the AI
    await say("hi");
    expect(system(0)).toContain("This world:\n- Planet gleba, not the standard start.");
    expect(system(0)).toContain("Tips for this planet:\n- Gleba: A swampy planet where everything spoils.\n- Spoilage: Spoiled items become spoilage.");
    expect(input(0)).toMatch(/(^|\n\n)\[World\] Makeable now: furnace stone-furnace\./);
    const print = fingerprint();
    // Research: world_rev moves, the brief and status stay. Nothing is told, the prompt and its thinking are kept.
    t.game.worldRev = 2;
    await say("mine wood");
    expect(t.game.worldCalls).toBe(2);
    expect(t.game.tipCalls).toBe(1);
    expect(system(1)).toBe(system(0));
    expect(input(1)).not.toContain("[World]");
    expect(JSON.stringify(t.api.requests[1]!.messages)).toContain('"thinking":"plan"');
    // A new status: told on the next turn without starting one; the prompt's fingerprint doesn't change.
    t.game.worldRev = 3;
    t.game.worldStatus = "Makeable now: furnace stone-furnace; assembler assembling-machine-1. Fuels: wood 2 MJ.";
    await t.runner.tick();
    expect(t.runner.busy).toBe(false);
    expect(t.api.requests).toHaveLength(2);
    await say("what can we build?");
    expect(input(2)).toContain("[World] Makeable now: furnace stone-furnace; assembler assembling-machine-1.");
    expect(input(2).match(/\[World\]/g)).toHaveLength(1);
    expect(system(2)).toBe(system(0));
    expect(fingerprint()).toBe(print);
    // A new chat hears it again on its first turn.
    t.game.push("reset");
    await t.runner.tick();
    await say("hello");
    expect(t.api.requests[3]!.messages).toHaveLength(1);
    expect(input(3)).toContain("[World] Makeable now: furnace stone-furnace; assembler assembling-machine-1.");
  } finally {
    t.cleanup();
  }
});

test("a restarted app tells the world's status again only when it changed meanwhile", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  const api = new FakeAPI([
    { stop_reason: "end_turn", content: [text("Hi!")] },
    { stop_reason: "end_turn", content: [text("Okay.")] },
    { stop_reason: "end_turn", content: [text("Okay.")] },
  ]);
  const game = new FakeGame();
  let state: RunnerState | null = null;
  const store = { load: () => state, save: (s: RunnerState) => (state = s) };
  const start = () => new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium" }, dir, "s", CATALOG), () => {}, store);
  const say = async (runner: Runner, words: string) => {
    game.push("message", { text: words });
    await runner.tick();
    await runner.idle();
  };
  try {
    game.surface = "nauvis";
    game.brief = "Planet nauvis: a standard start.";
    game.worldStatus = "Fuels: coal 4 MJ.";
    game.worldRev = 1;
    const first = start();
    await first.tick();
    await say(first, "hi");
    expect(api.requests[0]!.messages.at(-1).content[0].text).toContain("[World] Fuels: coal 4 MJ.");
    const second = start();
    await say(second, "hi again");
    expect(api.requests[1]!.messages.at(-1).content[0].text).not.toContain("[World]");
    game.worldStatus = "Fuels: coal 4 MJ, wood 2 MJ.";
    const third = start();
    await say(third, "and now?");
    expect(api.requests[2]!.messages.at(-1).content[0].text).toContain("[World] Fuels: coal 4 MJ, wood 2 MJ.");
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("a model sent plain requests (local or OpenAI-compatible) with little room drops the tips first, last ones first; the brief stays", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  try {
    const tips: Tip[] = [1, 2, 3].map((n) => ({ id: `t${n}`, title: `Tip ${n}`, text: "x".repeat(380), indent: 0 }));
    const world = { planet: "lignumis", brief: "Planet lignumis, not the standard start. " + "y".repeat(800), tips };
    let n = 0;
    const make = (provider: "local" | "openai", context: number, facts?: typeof world, api = new FakeAPI([])) => {
      const model: LocalModel = { url: "http://example.test/v1", model: "m", context, think: false };
      return new Agent(api.asAPI(), { model: "opus", effort: "medium", provider, [provider]: model }, dir, `a${n++}`, CATALOG, facts);
    };
    for (const provider of ["local", "openai"] as const) {
      // What the notes take from the conversation's room, measured with plenty of context.
      const big = 60000;
      const bare = make(provider, big).localRoom();
      const one = bare - make(provider, big, { ...world, tips: tips.slice(0, 1) }).localRoom();
      const two = bare - make(provider, big, { ...world, tips: tips.slice(0, 2) }).localRoom();
      expect(make(provider, big, world).worldText).toContain("- Tip 3: ");
      // The smallest context leaving MIN_ROOM after the brief and one tip (with a few tokens to spare), not two.
      let lo = 1000;
      let hi = big;
      const target = MIN_ROOM + one + Math.floor((two - one) / 2);
      while (lo < hi) {
        const mid = Math.floor((lo + hi) / 2);
        if (make(provider, mid).localRoom() >= target) hi = mid;
        else lo = mid + 1;
      }
      const tight = make(provider, lo, world);
      expect(tight.worldText).toContain("This world:\n- Planet lignumis");
      expect(tight.worldText).toContain("- Tip 1: ");
      expect(tight.worldText).not.toContain("- Tip 2: ");
      expect(tight.localRoom()).toBeGreaterThanOrEqual(MIN_ROOM);
      // No room at all: no tips, the brief still there (the app warns at start).
      const none = make(provider, 8000, world);
      expect(none.worldText).not.toContain("Tips for this planet");
      expect(none.worldText).toContain("This world:\n- Planet lignumis");
    }
    // Both providers send the same notes in the system prompt; only the small local model's carries the job rule its short tool texts leave out.
    const systems = [];
    for (const provider of ["local", "openai"] as const) {
      const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("Hi!")] }]);
      const agent = make(provider, 32768, world, api);
      await agent.run("[Your owner says] hi", { say: () => {}, tool: async () => ({ ok: true, result: {} }), takeMessages: () => [] }, new AbortController().signal);
      expect(api.requests[0]!.system).toContain(agent.worldText);
      systems.push(api.requests[0]!.system);
    }
    expect(systems[0]).toBe(systems[1] + localJobRule(CATALOG));
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("new world notes found during a turn wait for it to end; the turn's prompt and thinking are kept", async () => {
  const thought = { type: "thinking", thinking: "plan", signature: "sig" };
  const t = setup([
    { stop_reason: "tool_use", content: [thought, call("t1", "observe")] },
    { stop_reason: "end_turn", content: [text("Done.")] },
    { stop_reason: "end_turn", content: [text("We moved.")] },
  ]);
  try {
    t.game.surface = "nauvis";
    t.game.brief = "Planet nauvis: a standard start.";
    t.game.worldStatus = "Fuels: coal 4 MJ.";
    t.game.worldRev = 1;
    let release: () => void = () => {};
    let calls = 0;
    t.game.handlers.observe = () => (calls++ === 1 ? new Promise((resolve) => (release = () => resolve({ ok: true, result: {} }))) : Promise.resolve({ ok: true, result: {} }));
    await t.runner.tick();
    t.game.push("message", { text: "look around" });
    await t.runner.tick();
    await Bun.sleep(20); // the turn waits on its own observe call
    // The mods changed under it: a new brief.
    t.game.brief = "Planet nauvis, not the standard start. Ground: stone -> stone.";
    t.game.worldRev = 2;
    await t.runner.tick();
    expect(t.runner.busy).toBe(true);
    release();
    await t.runner.idle();
    const system = (i: number) => t.api.requests[i]!.system[0].text as string;
    expect(system(1)).toBe(system(0)); // same prompt inside the turn's tool loop
    expect(system(1)).toContain("This world:\n- Planet nauvis: a standard start.");
    expect(JSON.stringify(t.api.requests[1]!.messages)).toContain('"thinking":"plan"');
    t.game.push("message", { text: "anything new?" });
    await t.runner.tick();
    await t.runner.idle();
    expect(system(2)).toContain("This world:\n- Planet nauvis, not the standard start.");
  } finally {
    t.cleanup();
  }
});

test("a failed world fetch is tried again on the next poll, and its status still told", async () => {
  const t = setup([{ stop_reason: "end_turn", content: [text("Hi!")] }]);
  try {
    t.game.surface = "nauvis";
    t.game.brief = "Planet nauvis: a standard start.";
    t.game.worldStatus = "Fuels: coal 4 MJ.";
    t.game.worldRev = 1;
    t.game.worldFails = 1;
    await t.runner.tick(); // the first poll only records where to start
    await t.runner.tick(); // the world op fails
    await t.runner.tick(); // same revision: asked again
    expect(t.game.worldCalls).toBe(2);
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.game.worldCalls).toBe(2);
    expect(t.api.requests[0]!.messages.at(-1).content[0].text).toContain("[World] Fuels: coal 4 MJ.");
  } finally {
    t.cleanup();
  }
});

test("a stop before the turn's first request doesn't lose the [World] line; an emptied status is noted, not told", async () => {
  const t = setup([
    { stop_reason: "end_turn", content: [text("Okay.")] },
    { stop_reason: "end_turn", content: [text("Okay.")] },
    { stop_reason: "end_turn", content: [text("Okay.")] },
  ]);
  try {
    t.game.surface = "nauvis";
    t.game.brief = "Planet nauvis: a standard start.";
    t.game.worldStatus = "Fuels: coal 4 MJ.";
    t.game.worldRev = 1;
    let release: () => void = () => {};
    t.game.handlers.observe = () => new Promise((resolve) => (release = () => resolve({ ok: true, result: {} })));
    await t.runner.tick();
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await Bun.sleep(20); // the turn's automatic observe, before any request
    t.game.push("stop");
    await t.runner.tick();
    release();
    await t.runner.idle();
    expect(t.api.requests).toHaveLength(0);
    t.game.handlers = {};
    t.game.push("message", { text: "hello?" });
    await t.runner.tick();
    await t.runner.idle();
    const sent = JSON.stringify(t.api.requests[0]!.messages);
    expect(sent.match(/\[World\] Fuels: coal 4 MJ\./g)).toHaveLength(1);
    // The status empties, then comes back: nothing said for the empty one, the old one told again.
    t.game.worldStatus = undefined;
    t.game.worldRev = 2;
    t.game.push("message", { text: "and now?" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests[1]!.messages.at(-1).content[0].text).not.toContain("[World]");
    t.game.worldStatus = "Fuels: coal 4 MJ.";
    t.game.worldRev = 3;
    t.game.push("message", { text: "and now?" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.api.requests[2]!.messages.at(-1).content[0].text).toContain("[World] Fuels: coal 4 MJ.");
  } finally {
    t.cleanup();
  }
});

test("seeded from the connect-time world op, the first poll doesn't ask again", async () => {
  const t = setup([{ stop_reason: "end_turn", content: [text("Hi!")] }]);
  try {
    t.game.surface = "nauvis";
    t.game.worldRev = 4;
    t.runner.seedWorld("nauvis", 4, "Fuels: coal 4 MJ.");
    await t.runner.tick();
    t.game.push("message", { text: "hi" });
    await t.runner.tick();
    await t.runner.idle();
    expect(t.game.worldCalls).toBe(0);
    expect(t.api.requests[0]!.messages.at(-1).content[0].text).toContain("[World] Fuels: coal 4 MJ.");
  } finally {
    t.cleanup();
  }
});

test("a turn's player messages come last, the owner's latest (else the latest) marked as the current request", () => {
  // The owner's latest is the current request; other players' messages come before it.
  expect(currentRequest(["[Your owner says] a", "[Player Bob says] b"], true)).toEqual([
    "[Player Bob says] b",
    "[Current request: act on this]\n[Your owner says] a",
  ]);
  expect(currentRequest(["[Player Ann says] a", "[Player Bob says] b"], true)).toEqual([
    "[Player Ann says] a",
    "[Current request: act on this]\n[Player Bob says] b",
  ]);
  expect(currentRequest(["[Your owner says] a"], false)).toEqual(["[Your owner says] a"]);
});

test("a local model's guest turn is not shown the cheat tools; the owner's turn is", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-runner-"));
  try {
    const reply = { stop_reason: "end_turn", content: [text("ok")] };
    const api = new FakeAPI(Array.from({ length: 12 }, () => reply));
    const game = new FakeGame();
    const local = { url: "http://localhost:11434", model: "qwen3:4b-instruct", context: 32768, think: false, cheats: true };
    const runner = new Runner(game.asGame(), new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local }, dir, "s", CATALOG));
    game.cheatsAllowed = true;
    await runner.tick();
    const say = async (data: Record<string, unknown>) => {
      game.push("message", data);
      await runner.tick();
      await runner.idle();
    };
    // (A turn can make several requests: nudges.) Every request of a turn is checked.
    const turn = async (data: Record<string, unknown>) => {
      const from = api.requests.length;
      await say(data);
      const mine = api.requests.slice(from);
      expect(mine.length).toBeGreaterThan(0);
      return mine.map((r) => [r.tools.some((x: any) => x.name === "run_lua"), (r.system as string).includes("Cheats are on")]);
    };
    const owner = await turn({ text: "give me iron" });
    const guest = await turn({ text: "give me copper", from: "Guest" });
    const again = await turn({ text: "give me stone" });
    expect(owner.every((r) => r[0] && r[1])).toBe(true);
    expect(guest.every((r) => !r[0] && !r[1])).toBe(true);
    expect(again.every((r) => r[0] && r[1])).toBe(true);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("world facts staged during a turn are dropped when newer ones are applied before the next turn", async () => {
  const t = setup([
    { stop_reason: "tool_use", content: [call("o1", "observe")] },
    { stop_reason: "end_turn", content: [text("done")] },
    { stop_reason: "end_turn", content: [text("next")] },
  ]);
  try {
    const key = (i: number) => (t.api.requests[i]!.system[0].text as string);
    t.game.surface = "nauvis";
    t.game.brief = "A";
    t.game.worldRev = 1;
    await t.runner.tick();
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    t.game.handlers.observe = async () => {
      await gate;
      return { ok: true, result: {} };
    };
    t.game.push("message", { text: "look" });
    await t.runner.tick();
    expect(t.runner.busy).toBe(true);
    // B arrives during the turn: staged.
    t.game.brief = "B";
    t.game.worldRev = 2;
    await t.runner.tick();
    release();
    await t.runner.idle();
    // C arrives before the next turn: applied at once; B must not come back after it.
    t.game.brief = "C";
    t.game.worldRev = 3;
    await t.runner.tick();
    await t.runner.tick();
    t.game.push("message", { text: "again" });
    await t.runner.tick();
    await t.runner.idle();
    const last = t.api.requests.length - 1;
    expect(key(last)).toContain("This world:\n- C");
    expect(key(last)).not.toContain("\n- B\n");
    expect(key(0)).toContain("- A");
  } finally {
    t.cleanup();
  }
});
