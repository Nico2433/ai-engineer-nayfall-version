import { expect, test } from "bun:test";
import { Catalog } from "../src/tools";
import { CATALOG, TOOL_DEFS } from "./tool-catalog";

/** The same value with object keys in reverse order, as Lua's table iteration might give them. */
const reversed = (value: unknown): unknown =>
  Array.isArray(value)
    ? value.map(reversed)
    : value && typeof value === "object"
      ? Object.fromEntries(Object.keys(value).reverse().map((k) => [k, reversed((value as Record<string, unknown>)[k])]))
      : value;

test("the tools sent to the model are the same bytes whatever order the mod's JSON keys come in", () => {
  const shuffled = new Catalog(reversed(TOOL_DEFS) as typeof TOOL_DEFS);
  expect(JSON.stringify(shuffled.claudeTools())).toBe(JSON.stringify(CATALOG.claudeTools()));
});

test("a queued task's arguments are checked against the tool it will run", () => {
  expect(CATALOG.validate("queue", { tool: "mine", args: { name: "wood", count: 5 }, title: "wood" })).toBeNull();
  expect(CATALOG.validate("queue", { tool: "mine", args: { count: 5 } })).toBe("args for mine: Missing name");
  expect(CATALOG.validate("queue", { tool: "follow_me" })).toContain("can't be queued".replace("can't be", "isn't a job tool that can be"));
  expect(CATALOG.validate("queue", { tool: "observe" })).toContain("isn't a job tool");
  expect(CATALOG.validate("queue", { args: "x" })).toBe("args must be an object");
  expect(CATALOG.validate("queue", { action: "list" })).toBeNull();
});

test("job and cheat flags come from the mod's catalog", () => {
  expect(CATALOG.jobNames.has("steps")).toBe(true);
  expect(CATALOG.jobNames.has("follow_me")).toBe(true);
  expect(CATALOG.jobNames.has("observe")).toBe(false);
  expect(CATALOG.stepActions).toContain("give");
  expect(CATALOG.claudeTools().some((t) => t.name === "run_lua")).toBe(false);
  expect(CATALOG.localTools(true).some((t) => t.name === "run_lua")).toBe(true);
  expect(CATALOG.localTools(false).some((t) => t.name === "run_lua")).toBe(false);
  // The model never sees the flags.
  expect(JSON.stringify(CATALOG.localTools(true))).not.toContain('"job"');
});

test("compact mode (opt-in) sends the mod's short tool texts, at least 30% smaller; Claude's are untouched", async () => {
  const { warmUp } = await import("../src/agent");
  const { FakeAPI, text } = await import("./fakes");
  const local = { url: "http://localhost:11434", model: "qwen3:4b-instruct", context: 32768, think: false };
  const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("ok")] }]);
  await warmUp(api.asAPI(), local, undefined, CATALOG, "", false, true);
  const sent = api.requests[0]!;
  const bytes = (tools: unknown) => JSON.stringify(tools).length;
  const full = bytes(CATALOG.claudeTools().map(({ eager_input_streaming, ...t }) => t));
  expect(bytes(sent.tools)).toBeLessThanOrEqual(full * 0.7);
  // Names, schemas and order are unchanged; no short_description leaks into any request.
  expect(sent.tools.map((t: any) => t.name)).toEqual(CATALOG.tools.map((t) => t.name));
  expect(sent.tools.map((t: any) => t.input_schema)).toEqual(CATALOG.tools.map((t) => t.input_schema));
  expect(JSON.stringify(sent.tools)).not.toContain("short_description");
  expect(JSON.stringify(CATALOG.claudeTools(true))).not.toContain("short_description");
  expect(JSON.stringify(sent.tools)).not.toContain("Starting a job replaces the current one");
  // The job rule is stated once, in the instructions, naming the job tools.
  expect(sent.system.match(/Use the requested item, not a substitute\./g)).toHaveLength(1);
  expect(sent.system).not.toContain("Job tools (");
  // The distinctions that prevent wasted calls survive in the short copies.
  const short = (name: string) => sent.tools.find((t: any) => t.name === name).description as string;
  expect(short("give")).toContain("don't mine or craft first");
  expect(short("insert")).toContain("walks into range and obtains missing items");
  expect(short("insert")).toContain("Don't walk_to, mine or craft first");
  expect(short("take")).toContain("count:N once; it waits for production");
  expect(short("take")).toContain("only what's ready now");
  expect(short("goal")).toStartWith("Automate / keep making / N per second");
  expect(short("goal")).toContain("Make N once → not a goal (use give or insert)");
  expect(short("follow_me")).toContain("come_to_me");
  expect(short("recover_corpse")).toContain("force: only when your owner said");
});

test("a local model gets the full texts and the filtered offer by default; AIE_COMPACT_TOOLS=1 opts into the compact ones", async () => {
  const { Agent } = await import("../src/agent");
  const { FakeAPI, text } = await import("./fakes");
  const { mkdtempSync, rmSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const { join } = await import("node:path");
  const local = { url: "http://localhost:11434", model: "qwen3:4b-instruct", context: 32768, think: false };
  const dir = mkdtempSync(join(tmpdir(), "aie-ctl-"));
  const run = async () => {
    const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("ok")] }]);
    const agent = new Agent(api.asAPI(), { model: "opus", effort: "medium", provider: "local", local }, dir, "s", CATALOG, { planet: "o", unavailable: ["mine_patch"] });
    await agent.run("[Your owner says] hi", { say: () => {}, tool: async () => ({ ok: true as const, result: {} }), takeMessages: () => [] }, new AbortController().signal);
    return api.requests[0]!;
  };
  const vars = process["env"];
  const before = vars["AIE_COMPACT_TOOLS"];
  try {
    delete vars["AIE_COMPACT_TOOLS"];
    const control = await run();
    vars["AIE_COMPACT_TOOLS"] = "1";
    const compact = await run();
    const names = (r: Record<string, any>) => r.tools.map((t: any) => t.name);
    expect(names(control)).not.toContain("mine_patch");
    expect(names(control)).toEqual(names(compact));
    expect(JSON.stringify(control.tools)).toBe(JSON.stringify(CATALOG.hiding(new Set(["mine_patch"])).localTools(false)));
    expect(JSON.stringify(compact.tools).length).toBeLessThan(JSON.stringify(control.tools).length * 0.75);
    expect(control.system).not.toContain("not a substitute");
    expect(compact.system).toContain("not a substitute");
  } finally {
    if (before === undefined) delete vars["AIE_COMPACT_TOOLS"];
    else vars["AIE_COMPACT_TOOLS"] = before;
    rmSync(dir, { recursive: true });
  }
});
