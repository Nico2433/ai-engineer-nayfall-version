// The game's tools as a local MCP server (streamable HTTP, JSON replies), for the coding CLIs (Claude Code, Codex,
// OpenCode). It lives inside the app: bound to 127.0.0.1 on a random port, it answers only requests carrying a bearer
// token made for one CLI run (a lease), and it's gone when the app is. Nothing is ever written into a CLI's own
// settings: each run is handed its address and token through flags and environment (see backends.ts).
import { randomBytes, timingSafeEqual } from "node:crypto";
import type { ToolDef } from "../tools";

/** What a tool call returns to the CLI. */
export type McpResult = { text: string; isError?: boolean };

/** What one lease serves: the tools it lists and what a call does. */
export type Lease = {
  tools: ReadonlyArray<Pick<ToolDef, "name" | "description" | "input_schema">>;
  call: (name: string, args: Record<string, unknown>) => Promise<McpResult>;
};

const VERSIONS = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
export const SERVER_NAME = "factorio";

type Rpc = { jsonrpc?: string; id?: string | number | null; method?: string; params?: Record<string, unknown> };

const same = (a: string, b: string) => a.length === b.length && timingSafeEqual(Buffer.from(a), Buffer.from(b));

export class McpServer {
  private readonly leases = new Map<string, Lease>();
  private constructor(private readonly server: ReturnType<typeof Bun.serve>) {}

  /** Starts listening on 127.0.0.1, port chosen by the system. */
  static start(): McpServer {
    let self: McpServer;
    const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: (request) => self.handle(request) });
    self = new McpServer(server);
    return self;
  }

  get port(): number {
    return this.server.port as number;
  }

  /** The address a CLI connects to (the token goes in an Authorization header, never in the URL). */
  get url(): string {
    return `http://127.0.0.1:${this.port}/mcp`;
  }

  /** A token that serves `lease` until revoked. */
  lease(lease: Lease): { token: string; revoke: () => void } {
    const token = randomBytes(32).toString("hex");
    this.leases.set(token, lease);
    return { token, revoke: () => void this.leases.delete(token) };
  }

  get leased(): number {
    return this.leases.size;
  }

  stop() {
    this.leases.clear();
    this.server.stop(true);
  }

  private find(request: Request): Lease | null {
    const match = /^Bearer (.+)$/.exec(request.headers.get("authorization") ?? "");
    if (!match) return null;
    let found: Lease | null = null;
    // Every token is compared (no early exit on a prefix).
    for (const [token, lease] of this.leases) if (same(token, match[1]!)) found = lease;
    return found;
  }

  private async handle(request: Request): Promise<Response> {
    const url = new URL(request.url);
    // A browser page can't reach this: only the exact local address is accepted, and nothing with an Origin.
    const host = request.headers.get("host") ?? "";
    if (url.pathname !== "/mcp" || (host !== `127.0.0.1:${this.port}` && host !== `localhost:${this.port}`) || request.headers.has("origin"))
      return new Response("Not found", { status: 404 });
    const lease = this.find(request);
    if (!lease) return new Response("Unauthorized", { status: 401, headers: { "www-authenticate": "Bearer" } });
    if (request.method !== "POST") return new Response("Method not allowed", { status: 405, headers: { allow: "POST" } });
    let body: Rpc | Rpc[];
    try {
      body = (await request.json()) as Rpc | Rpc[];
    } catch {
      return Response.json({ jsonrpc: "2.0", id: null, error: { code: -32700, message: "Parse error" } }, { status: 400 });
    }
    const messages = Array.isArray(body) ? body : [body];
    const replies = (await Promise.all(messages.map((m) => this.answer(lease, m)))).filter((r) => r !== null);
    if (!replies.length) return new Response(null, { status: 202 });
    return Response.json(Array.isArray(body) ? replies : replies[0]);
  }

  private async answer(lease: Lease, message: Rpc): Promise<object | null> {
    const id = message.id;
    // Notifications (no id) and stray responses get no reply.
    if (id === undefined || id === null || typeof message.method !== "string") return null;
    const ok = (result: object) => ({ jsonrpc: "2.0", id, result });
    const fail = (code: number, text: string) => ({ jsonrpc: "2.0", id, error: { code, message: text } });
    switch (message.method) {
      case "initialize": {
        const asked = message.params?.protocolVersion;
        return ok({
          protocolVersion: typeof asked === "string" && VERSIONS.includes(asked) ? asked : VERSIONS[0],
          capabilities: { tools: { listChanged: false } },
          serverInfo: { name: SERVER_NAME, version: "1" },
        });
      }
      case "ping":
        return ok({});
      case "tools/list":
        return ok({ tools: lease.tools.map((t) => ({ name: t.name, description: t.description, inputSchema: t.input_schema })) });
      case "tools/call": {
        const name = message.params?.name;
        const args = message.params?.arguments ?? {};
        if (typeof name !== "string" || !lease.tools.some((t) => t.name === name)) return fail(-32602, `Unknown tool ${String(name)}`);
        if (typeof args !== "object" || args === null || Array.isArray(args)) return fail(-32602, "Arguments must be an object");
        try {
          const result = await lease.call(name, args as Record<string, unknown>);
          return ok({ content: [{ type: "text", text: result.text }], ...(result.isError ? { isError: true } : {}) });
        } catch (error) {
          return ok({ content: [{ type: "text", text: `The game didn't respond: ${error instanceof Error ? error.message : String(error)}` }], isError: true });
        }
      }
      default:
        return fail(-32601, "Method not found");
    }
  }
}
