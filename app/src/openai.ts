// An OpenAI-compatible Chat Completions server (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...) behind the
// same `MessagesAPI` the agent uses for Claude and Ollama. The agent keeps the conversation in Anthropic's
// format; each request is translated to /chat/completions and the reply translated back.
import Anthropic from "@anthropic-ai/sdk";
import type { MessagesAPI } from "./agent";

type Block = Record<string, any>;
type AnthropicMessage = { role: "user" | "assistant"; content: string | Block[] };
type ChatMessage = Record<string, unknown>;

/** The Anthropic-style request the agent builds for plain providers (see `localPrefix` in agent.ts). */
export type PlainRequest = {
  model: string;
  max_tokens: number;
  system?: string;
  tools?: Array<{ name: string; description: string; input_schema: unknown }>;
  messages: AnthropicMessage[];
};

const text = (blocks: Block[]) =>
  blocks
    .filter((b) => b.type === "text")
    .map((b) => b.text as string)
    .join("\n\n");

/** Anthropic messages → Chat Completions messages. Thinking is left out (servers don't take it back). */
export function toChat(request: PlainRequest, effort?: "low" | "medium" | "high"): Record<string, unknown> {
  const messages: ChatMessage[] = request.system ? [{ role: "system", content: request.system }] : [];
  for (const message of request.messages) {
    const blocks: Block[] = typeof message.content === "string" ? [{ type: "text", text: message.content }] : message.content;
    if (message.role === "assistant") {
      const calls = blocks.filter((b) => b.type === "tool_use");
      messages.push({
        role: "assistant",
        content: text(blocks) || null,
        ...(calls.length
          ? { tool_calls: calls.map((b) => ({ id: b.id, type: "function", function: { name: b.name, arguments: JSON.stringify(b.input ?? {}) } })) }
          : {}),
      });
      continue;
    }
    // Tool results become `tool` messages, which must come straight after the call; other text follows them.
    for (const b of blocks.filter((b) => b.type === "tool_result")) {
      const content = typeof b.content === "string" ? b.content : text(b.content ?? []);
      messages.push({ role: "tool", tool_call_id: b.tool_use_id, content: b.is_error ? `Error: ${content}` : content });
    }
    const said = text(blocks);
    if (said) messages.push({ role: "user", content: said });
  }
  return {
    model: request.model,
    max_tokens: request.max_tokens,
    // Only when set: servers that don't know it would reject the field.
    ...(effort ? { reasoning_effort: effort } : {}),
    messages,
    ...(request.tools?.length
      ? { tools: request.tools.map((t) => ({ type: "function", function: { name: t.name, description: t.description, parameters: t.input_schema } })) }
      : {}),
  };
}

const STOP: Record<string, string> = { tool_calls: "tool_use", function_call: "tool_use", length: "max_tokens", content_filter: "refusal" };

/** A Chat Completions reply → an Anthropic message. A tool call whose arguments aren't JSON throws, so the agent asks again. */
export function fromChat(reply: any): Anthropic.Beta.Messages.BetaMessage {
  const choice = reply?.choices?.[0];
  if (!choice?.message) throw new Error(`Unexpected reply from the model server: ${JSON.stringify(reply).slice(0, 200)}`);
  const message = choice.message;
  const content: Block[] = [];
  // llama.cpp and others return the reasoning separately; kept as thinking, which the agent doesn't show for these.
  const reasoning = message.reasoning_content ?? message.reasoning;
  if (typeof reasoning === "string" && reasoning.trim()) content.push({ type: "thinking", thinking: reasoning, signature: "" });
  if (typeof message.content === "string" && message.content.trim()) content.push({ type: "text", text: message.content, citations: null });
  for (const call of message.tool_calls ?? []) {
    const args = call.function?.arguments;
    let input: unknown;
    try {
      input = typeof args === "string" ? (args.trim() ? JSON.parse(args) : {}) : (args ?? {});
    } catch {
      throw new Error(`The model's ${call.function?.name} call wasn't valid JSON`);
    }
    content.push({ type: "tool_use", id: call.id || `call_${content.length}`, name: call.function?.name, input });
  }
  return {
    id: reply.id ?? "chat",
    type: "message",
    role: "assistant",
    model: reply.model ?? "",
    content,
    stop_reason: (STOP[choice.finish_reason] ?? "end_turn") as any,
    stop_sequence: null,
    usage: { input_tokens: reply.usage?.prompt_tokens ?? 0, output_tokens: reply.usage?.completion_tokens ?? 0 },
  } as unknown as Anthropic.Beta.Messages.BetaMessage;
}

/**
 * The agent's `MessagesAPI` over `${url}/chat/completions`. `url` includes the API version (".../v1").
 * HTTP errors throw Anthropic's `APIError`, which the agent reports instead of retrying.
 */
export function openAIMessages(url: string, apiKey: string | undefined, get: typeof fetch = fetch, effort?: "low" | "medium" | "high"): MessagesAPI {
  const stream = (params: PlainRequest, options?: { signal?: AbortSignal }) => ({
    finalMessage: async () => {
      let response: Response;
      try {
        response = await get(`${url.replace(/\/+$/, "")}/chat/completions`, {
          method: "POST",
          headers: { "content-type": "application/json", ...(apiKey ? { authorization: `Bearer ${apiKey}` } : {}) },
          body: JSON.stringify(toChat(params, effort)),
          signal: options?.signal,
        });
      } catch (cause) {
        // Unreachable server: the same error the SDK gives, so the agent doesn't retry and the owner is told.
        if (options?.signal?.aborted) throw cause;
        throw new Anthropic.APIConnectionError({ cause: cause instanceof Error ? cause : undefined });
      }
      const body = await response.text();
      let json: any;
      try {
        json = JSON.parse(body);
      } catch {
        json = undefined;
      }
      if (!response.ok)
        throw Anthropic.APIError.generate(response.status, json, json?.error?.message ?? body.slice(0, 300), response.headers);
      return fromChat(json);
    },
    on: () => {},
  });
  return { beta: { messages: { stream } } } as unknown as MessagesAPI;
}
