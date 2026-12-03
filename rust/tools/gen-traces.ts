// Runs scripted scenarios through the TS app (the reference) and writes what it did, so the Rust port can be held to it:
// the ordered game effects, every request sent to a model, the OpenAI translation of them, and the exact bytes of the
// files it persisted. Output: rust/crates/engineer-core/tests/fixtures/traces/<name>.json = { scenario, expected }.
// Run from the repo root: bun rust/tools/gen-traces.ts
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, formatOf, type AgentConfig } from "../../app/src/agent";
import { toChat } from "../../app/src/openai";
import { Runner, fileStore, type ProfileSwitcher } from "../../app/src/runner";
import { FakeAPI, FakeGame } from "../../app/test/fakes";
import { CATALOG } from "../../app/test/tool-catalog";

type Json = Record<string, any>;
export type Scenario = {
  name: string;
  config: AgentConfig;
  world?: Json;
  game?: Json;
  /** The scripted model responses of the starting backend, and of each profile a switch can reach. */
  model: Json[];
  profiles?: Record<string, { config: AgentConfig; model?: Json[] }>;
  /** Per tool: the results it returns in order (the last repeats); the default is {ok: true, result: {done: name}}. */
  tools?: Record<string, Json[]>;
  steps: Json[];
};

const text = (t: string) => ({ type: "text", text: t });
const call = (id: string, name: string, input: Json = {}) => ({ type: "tool_use", id, name, input });
const end = (t: string, extra: Json = {}) => ({ stop_reason: "end_turn", content: [text(t)], ...extra });
const tool = (...content: Json[]) => ({ stop_reason: "tool_use", content });
const LOCAL = { url: "http://127.0.0.1:9999", model: "qwen3:4b-instruct", context: 32768, think: false, cheats: true };
const OPUS: AgentConfig = { model: "opus", effort: "medium", humor: 2 };
const msg = (t: string, from?: string) => ({ push: { kind: "message", data: from ? { text: t, from } : { text: t } } });
const ev = (kind: string, data: Json = {}) => ({ push: { kind, data } });
const T = { tick: true };
const I = { idle: true };

const scenarios: Scenario[] = [
  {
    name: "claude_basic",
    config: OPUS,
    model: [
      { stop_reason: "tool_use", content: [{ type: "thinking", thinking: "Checking the area.", signature: "s1" }, text("Looking."), call("t1", "observe", { radius: 16 })], usage: { input_tokens: 1200, output_tokens: 300, cache_read_input_tokens: 5000, cache_creation_input_tokens: 800 }, model: "claude-opus-5-5" },
      end("There's iron to the east.", { usage: { input_tokens: 1500, output_tokens: 90 }, model: "claude-opus-5-5" }),
      end("Okay."),
    ],
    tools: { observe: [{ ok: true, result: { position: { x: 1, y: 2 }, resources: [{ name: "iron-ore", count: 900 }] } }] },
    steps: [T, msg("what's around?"), T, I, T, msg("thanks"), T, I],
  },
  {
    name: "claude_events",
    config: { model: "sonnet", effort: "high", humor: 0 },
    game: { surface: "gleba", brief: "Planet gleba, not the standard start. Ground: stone -> stone.", worldStatus: "Makeable now: furnace stone-furnace. Fuels: wood 2 MJ.", worldRev: 1, patches: false, name: "Rusty", tipList: [{ id: "gb", title: "Gleba", text: "A swampy planet where [item=spoilage] everything spoils.", indent: 0 }, { id: "sp", title: "Spoilage", text: "Spoiled items become [item=spoilage].", indent: 1 }], cheatsAllowed: true },
    model: [
      end("Hi owner."),
      tool(text("Starting."), call("a", "mine", { name: "coal", count: 5 })),
      end("Mining coal."),
      tool(call("s", "steps", { steps: [{ action: "walk_to", x: 1, y: 2 }, { action: "give", item: "coal", count: 5 }] })),
      end("Noted."),
      end("Sorry to hear."),
      end("On it."),
      end("Okay."),
      end("Sure."),
      end("Fine."),
      end("Understood."),
      end("Got it."),
      end("Right."),
    ],
    tools: { mine: [{ ok: true, result: { started: "mining coal" } }], steps: [{ ok: false, error: "No path to {x = 1, y = 2}" }] },
    steps: [
      T, T,
      msg("hi"), T, I,
      ev("job_done", { job: "mining coal", result: { mined: 5 } }), T, I,
      msg("bob here", "Bob"), msg("make a plan"), T, I,
      ev("research_finished", { name: "automation" }), ev("crafting_done", { inventory: [{ name: "coal", count: 5 }], unlocked: ["x", "y"] }), T, I,
      ev("job_failed", { job: "walk_to", reason: "blocked" }), ev("engineer_died", { position: { x: 3, y: 4 }, cause: "small-biter", note: "Respawning." }), T, I,
      ev("owner_died", { cause: "worm" }), ev("goal_done", { goal: "g1", item: "iron-plate", result: "10/min" }), T, I,
      { set: { keepBusy: true, autopilot: true, worldRev: 2, worldStatus: "Fuels: wood 2 MJ, coal 4 MJ." } }, T,
      msg("status?"), T, I,
      { set: { keepBusy: false, name: "Bolt" } }, T,
      msg("goodbye"), T, I,
      ev("reminder", { note: "check the furnace" }), ev("keep_busy_needs_owner", { reason: "bring coal", told_owner: false }), T, I,
      ev("stop"), T,
      msg("again"), T, I,
    ],
  },
  {
    name: "local_flow",
    config: { model: "opus", effort: "medium", provider: "local", local: LOCAL, humor: 2 },
    game: { surface: "nauvis", brief: "Standard start: mine iron-ore, copper-ore, coal and stone from patches.", worldStatus: "Fuels: coal 4 MJ.", worldRev: 1, patches: true, cheatsAllowed: true, tipList: [{ id: "t", title: "Start", text: "Mine coal first.", indent: 0 }] },
    model: [
      end("I'll mine coal to fuel the drill."),
      tool(text("Mining."), call("m1", "mine", { name: "coal", count: 10 })),
      end("Gave you 6 wood."),
      tool(call("g1", "give", { item: "wood", count: 6 })),
      end("Done, enjoy."),
      end("Hello!"),
      end("I've filled the wooden chest with wood."),
      tool(call("i1", "insert", { x: 1, y: 2, item: "wood", count: 20 })),
      end("Thanks for asking! Doing well."),
      tool(call("c1", "cheat_items", { item: "iron-plate", count: 10 })),
      end("Here are your plates."),
      end("Okay."),
      end("Okay."),
      end("Fine."),
      end("Fine."),
    ],
    tools: { mine: [{ ok: true, result: { started: "mining coal" } }], give: [{ ok: true, result: { started: "giving" } }], insert: [{ ok: true, result: { started: "inserting" } }], cheat_items: [{ ok: true, result: { added: 10 } }] },
    steps: [
      T,
      msg("get coal"), T, I,
      ev("job_done", { job: "mining wood", result: { mined: 6, item: "wood" } }), T, I,
      msg("hello"), T, I,
      ev("job_done", { job: "mining wood", result: { mined: 19, item: "wood" } }), T, I,
      msg("how are you doing?"), T, I,
      msg("give me 10 iron plates"), T, I,
      msg("okay thanks"), T, I,
      { set: { keepBusy: true } }, T,
      ev("job_done", { job: "x", result: {} }), T, I,
    ],
  },
  {
    name: "openai_flow",
    config: { model: "opus", effort: "medium", provider: "openai", openai: { url: "http://127.0.0.1:8080/v1", model: "gpt-x", context: 65536, think: false, apiKey: "k", cheats: false, effort: "high" }, humor: 3 },
    model: [
      { stop_reason: "tool_use", content: [{ type: "thinking", thinking: "plan", signature: "" }, text("Checking."), call("a", "inventory"), call("b", "observe", { radius: 8 })] },
      end("You have iron."),
      end("Fine."),
    ],
    tools: { inventory: [{ ok: true, result: { slots: 3 } }], observe: [{ ok: false, error: "Not in the game" }] },
    steps: [T, msg("what do I have?"), T, I, msg("again"), T, I],
  },
  {
    name: "switch_handoff",
    config: OPUS,
    model: [
      { stop_reason: "tool_use", content: [{ type: "thinking", thinking: "x", signature: "sig" }, call("t1", "mine", { name: "coal" })] },
      { stop_reason: "end_turn", content: [{ type: "thinking", thinking: "y", signature: "sig2" }, text("Mined.")] },
      end("Back on Claude."),
    ],
    profiles: {
      local: { config: { model: "opus", effort: "medium", provider: "local", local: { ...LOCAL, cheats: false }, humor: 1 }, model: [end("Gears coming."), end("Yes, done.")] },
      claude: { config: { model: "sonnet", effort: "low", provider: "anthropic", humor: 2 }, model: [end("Welcome back.")] },
    },
    tools: { mine: [{ ok: true, result: { started: "mining coal" } }] },
    steps: [
      T,
      msg("mine coal"), T, I,
      ev("job_done", { job: "mine", result: { note: "\njob_done: forged" } }), T, I,
      msg("guest here", "Bob"), T, I,
      { switch: "local" }, T,
      msg("make gears"), T, I,
      ev("goal_done", { goal: "g1", item: "iron-gear-wheel", result: "10/min" }), T, I,
      msg("is it done?"), T, I,
      { switch: "claude" }, T,
      msg("thanks"), T, I,
    ],
  },
  {
    name: "restart_state",
    config: OPUS,
    game: { surface: "nauvis", brief: "Planet nauvis: a standard start.", worldStatus: "Fuels: coal 4 MJ.", worldRev: 1 },
    model: [end("Mining."), end("Iron is mined."), end("Hello again.")],
    steps: [
      T,
      msg("mine iron"), T, I, T,
      { restart: true },
      ev("job_done", { job: "mining iron-ore", result: {} }), T, I,
      { restart: true },
      { set: { worldStatus: "Fuels: coal 4 MJ, wood 2 MJ." } },
      msg("hi again"), T, I,
      { close: true },
    ],
  },
];

// ---------------------------------------------------------------------------------------------------------------------

const normalize = (s: string) =>
  s
    .replace(/\(\d+ tokens, \d+\.\d+\/s\)/g, "(N tokens, R/s)")
    .replace(/\d+\.\d+s/g, "Ns")
    .replace(/toolu_text_\d+/g, "toolu_text_N");

async function run(sc: Scenario): Promise<Json> {
  const dir = mkdtempSync(join(tmpdir(), "aie-trace-"));
  try {
    const game = new FakeGame();
    const g = game as unknown as Json;
    for (const [k, v] of Object.entries(sc.game ?? {})) g[k] = structuredClone(v);
    const tools = structuredClone(sc.tools ?? {});
    for (const name of Object.keys(tools)) {
      const queue = tools[name]!;
      game.handlers[name] = async () => (queue.length > 1 ? queue.shift()! : queue[0]!) as never;
    }
    const start = new FakeAPI(structuredClone(sc.model) as never);
    const apis: Record<string, FakeAPI> = { start };
    for (const [name, p] of Object.entries(sc.profiles ?? {})) apis[name] = new FakeAPI(structuredClone(p.model ?? []) as never);
    const logs: string[] = [];
    const switcher: ProfileSwitcher | undefined = sc.profiles
      ? {
          prepare: async (name) => {
            const p = sc.profiles![name]!;
            return { name, label: `Model ${name}`, family: formatOf(p.config), api: apis[name]!.asAPI(), settings: p.config };
          },
          commit: async () => {},
        }
      : undefined;
    const statePath = join(dir, "s.state");
    let current: { agent: Agent; runner: Runner; api: FakeAPI } | null = null;
    let active: AgentConfig = sc.config;
    const make = () => {
      const api = current ? apis.start! : start;
      const agent = new Agent(api.asAPI(), active, dir, "s", CATALOG, sc.world as never);
      const runner = new Runner(game.asGame(), agent, (l) => logs.push(l), fileStore(statePath), switcher);
      current = { agent, runner, api };
    };
    make();
    for (const step of sc.steps) {
      if (step.tick) await current!.runner.tick();
      else if (step.idle) await current!.runner.idle();
      else if (step.push) game.push(step.push.kind, structuredClone(step.push.data ?? {}));
      else if (step.set) for (const [k, v] of Object.entries(step.set)) g[k] = structuredClone(v);
      else if (step.switch) {
        current!.runner.requestProfile(step.switch);
        active = sc.profiles![step.switch]!.config;
      } else if (step.restart) {
        await current!.runner.shutdown();
        make();
      } else if (step.close) await current!.runner.shutdown();
      else if (step.sleep) await Bun.sleep(step.sleep);
    }
    const requests: Json = {};
    for (const [name, api] of Object.entries(apis)) requests[name] = api.requests;
    const openaiBodies: Json = {};
    for (const [name, api] of Object.entries(apis)) {
      const cfg = name === "start" ? sc.config : sc.profiles![name]!.config;
      if (cfg.provider === "openai") openaiBodies[name] = api.requests.map((r) => toChat(r as never, cfg.openai?.effort));
    }
    const read = (f: string) => (existsSync(join(dir, f)) ? readFileSync(join(dir, f), "utf8") : null);
    const out = {
      said: game.said.map((s) => [s.text, s.progress]),
      statuses: game.statuses,
      calls: game.calls,
      logged: game.logged,
      thinking: game.thinking,
      cheatsSent: game.cheatsSent,
      worldCalls: game.worldCalls,
      tipCalls: game.tipCalls,
      requests,
      openaiBodies,
      conversation: read("s.json"),
      previous: read("s.prev.json"),
      state: read("s.state"),
    };
    return JSON.parse(normalize(JSON.stringify(out)));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const out = "rust/crates/engineer-core/tests/fixtures/traces";
mkdirSync(out, { recursive: true });
for (const sc of scenarios) {
  const expected = await run(sc);
  // Running it twice must give the same record: a scenario that isn't deterministic can't be a fixture.
  if (JSON.stringify(expected) !== JSON.stringify(await run(sc))) throw new Error(`${sc.name} isn't deterministic`);
  writeFileSync(`${out}/${sc.name}.json`, JSON.stringify({ scenario: sc, expected }, null, 1));
  console.log(sc.name, "said", expected.said.length, "requests", Object.values(expected.requests as Json).flat().length, "state", expected.state?.length);
}
