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

test("a local model's tool definitions are the mod's short ones, at least 30% smaller; Claude's are untouched", async () => {
  const { warmUp } = await import("../src/agent");
  const { FakeAPI, text } = await import("./fakes");
  const local = { url: "http://localhost:11434", model: "qwen3:4b-instruct", context: 32768, think: false };
  const api = new FakeAPI([{ stop_reason: "end_turn", content: [text("ok")] }]);
  await warmUp(api.asAPI(), local, undefined, CATALOG);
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
  expect(sent.system).toContain("Job tools (walk_to,");
  expect(sent.system.match(/Job tools \(/g)).toHaveLength(1);
  // The distinctions that prevent wasted calls survive in the short copies.
  const short = (name: string) => sent.tools.find((t: any) => t.name === name).description as string;
  expect(short("give")).toContain("don't mine or craft first");
  expect(short("insert")).toContain("don't mine or craft first");
  expect(short("take")).toContain("waits while a machine");
  expect(short("goal")).toContain("don't build those machines yourself");
  expect(short("follow_me")).toContain("come_to_me");
  expect(short("recover_corpse")).toContain("force: only when your owner said");
});
