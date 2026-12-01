import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import Anthropic from "@anthropic-ai/sdk";
import { Agent } from "../src/agent";
import { fromChat, openAIMessages, toChat } from "../src/openai";
import { CATALOG } from "./tool-catalog";

test("Anthropic messages become Chat Completions messages, tool results right after their call", () => {
  const chat = toChat({
    model: "m",
    max_tokens: 100,
    system: "be useful",
    tools: [{ name: "walk_to", description: "Walk", input_schema: { type: "object" } }],
    messages: [
      { role: "user", content: [{ type: "text", text: "go" }] },
      {
        role: "assistant",
        content: [
          { type: "thinking", thinking: "hmm", signature: "" },
          { type: "text", text: "Walking." },
          { type: "tool_use", id: "c1", name: "walk_to", input: { x: 1, y: 2 } },
        ],
      },
      {
        role: "user",
        content: [
          { type: "tool_result", tool_use_id: "c1", content: "blocked", is_error: true },
          { type: "text", text: "[New message: the current request] hurry" },
        ],
      },
    ],
  });
  expect(chat.messages).toEqual([
    { role: "system", content: "be useful" },
    { role: "user", content: "go" },
    { role: "assistant", content: "Walking.", tool_calls: [{ id: "c1", type: "function", function: { name: "walk_to", arguments: '{"x":1,"y":2}' } }] },
    { role: "tool", tool_call_id: "c1", content: "Error: blocked" },
    { role: "user", content: "[New message: the current request] hurry" },
  ]);
  expect(chat.tools).toEqual([{ type: "function", function: { name: "walk_to", description: "Walk", parameters: { type: "object" } } }]);
});

test("a Chat Completions reply becomes an Anthropic message", () => {
  const message = fromChat({
    model: "m",
    choices: [
      {
        finish_reason: "tool_calls",
        message: { content: "", reasoning_content: "think", tool_calls: [{ id: "t", function: { name: "mine", arguments: '{"name":"wood"}' } }] },
      },
    ],
    usage: { prompt_tokens: 10, completion_tokens: 3 },
  });
  expect(message.stop_reason).toBe("tool_use");
  expect(message.content.map((b) => b.type)).toEqual(["thinking", "tool_use"]);
  expect((message.content[1] as any).input).toEqual({ name: "wood" });
  expect(message.usage.output_tokens).toBe(3);
  expect(fromChat({ choices: [{ finish_reason: "length", message: { content: "cut" } }] }).stop_reason).toBe("max_tokens");
  expect(() => fromChat({ choices: [{ message: { tool_calls: [{ id: "t", function: { name: "x", arguments: "{oops" } }] } }] })).toThrow("valid JSON");
});

test("requests go to /chat/completions with the key, and HTTP errors are API errors", async () => {
  const sent: Array<{ url: string; init: RequestInit }> = [];
  let status = 200;
  const fake = (async (url: string, init: RequestInit) => {
    sent.push({ url, init });
    return status === 200
      ? Response.json({ choices: [{ finish_reason: "stop", message: { content: "hi" } }] })
      : Response.json({ error: { message: "bad key" } }, { status });
  }) as unknown as typeof fetch;
  const api = openAIMessages("https://example.test/v1/", "sk-x", fake);
  const params = { model: "m", max_tokens: 10, messages: [{ role: "user", content: "hello" }] } as any;
  const reply = await api.beta.messages.stream(params).finalMessage();
  expect(reply.content[0]).toMatchObject({ type: "text", text: "hi" });
  expect(sent[0]!.url).toBe("https://example.test/v1/chat/completions");
  expect((sent[0]!.init.headers as Record<string, string>).authorization).toBe("Bearer sk-x");
  status = 401;
  const error = await api.beta.messages.stream(params).finalMessage().catch((e) => e);
  expect(error).toBeInstanceOf(Anthropic.APIError);
  expect(error.message).toContain("bad key");
});

test("an agent on an OpenAI-compatible API runs tools and counts as paid only with a key", async () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-openai-"));
  const replies = [
    { choices: [{ finish_reason: "tool_calls", message: { content: "", tool_calls: [{ id: "a", function: { name: "inventory", arguments: "{}" } }] } }] },
    { choices: [{ finish_reason: "stop", message: { content: "You have nothing." } }] },
  ];
  const bodies: any[] = [];
  const fake = (async (_url: string, init: RequestInit) => {
    bodies.push(JSON.parse(String(init.body)));
    return Response.json(replies.shift());
  }) as unknown as typeof fetch;
  const openai = { url: "http://127.0.0.1:8080/v1", model: "m", context: 16384, think: false };
  try {
    const agent = new Agent(openAIMessages(openai.url, undefined, fake), { model: "sonnet", effort: "medium", provider: "openai", openai }, dir, "s", CATALOG);
    expect(agent.paid).toBe(false);
    const said: string[] = [];
    await agent.run("[Your owner says] what do I have?", {
      say: (t) => void said.push(t),
      tool: async (name) => ({ ok: true, result: { tool: name } }),
      takeMessages: () => [],
    }, new AbortController().signal);
    expect(said).toEqual(["You have nothing."]);
    expect(bodies[1].messages.at(-1)).toEqual({ role: "tool", tool_call_id: "a", content: '{"tool":"inventory"}' });
    expect(bodies[0].tools.some((t: any) => t.function.name === "run_lua")).toBe(false);
    const keyed = new Agent(openAIMessages(openai.url, "k", fake), { model: "sonnet", effort: "medium", provider: "openai", openai: { ...openai, apiKey: "k" } }, dir, "t", CATALOG);
    expect(keyed.paid).toBe(true);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("an unreachable server is a connection error, and the owner is told which address to check", async () => {
  const { friendly } = await import("../src/runner");
  const down = (async () => {
    throw new TypeError("connect ECONNREFUSED");
  }) as unknown as typeof fetch;
  const error = await openAIMessages("http://127.0.0.1:9/v1", undefined, down)
    .beta.messages.stream({ model: "m", max_tokens: 1, messages: [] } as any)
    .finalMessage()
    .catch((e) => e);
  expect(error).toBeInstanceOf(Anthropic.APIConnectionError);
  expect(friendly(error, "http://127.0.0.1:9/v1")).toContain("at http://127.0.0.1:9/v1");
  expect(friendly(new Anthropic.APIConnectionError({}))).not.toContain("Ollama");
});
