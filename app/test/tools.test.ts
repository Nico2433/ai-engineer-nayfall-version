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
