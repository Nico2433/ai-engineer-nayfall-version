import { EventEmitter } from "node:events";
import type { MessagesAPI } from "../src/agent";
import type { SecretStore } from "../src/credentials";
import { PROTOCOL, type Game, type ModelsPayload, type Poll, type PollItem, type ToolResult } from "../src/game";
import type { Tip } from "../src/tips";

type Scripted = { content: Array<Record<string, unknown>>; stop_reason: string; stop_details?: unknown };

/** Scripted Messages API: each stream() call returns the next response and records the request. */
export class FakeAPI {
  requests: Array<Record<string, any>> = [];
  constructor(public responses: Scripted[]) {}
  beta = {
    messages: {
      stream: (params: Record<string, any>, options?: { signal?: AbortSignal }) => {
        this.requests.push(structuredClone(params));
        const response = this.responses.shift();
        const emitter = new EventEmitter();
        return {
          on: (event: string, fn: (...args: any[]) => void) => emitter.on(event, fn),
          finalMessage: async () => {
            await Bun.sleep(1);
            if (options?.signal?.aborted) throw new Error("aborted");
            if (!response) throw new Error("No scripted response left");
            return { id: `msg_${this.requests.length}`, ...response };
          },
        };
      },
    },
  };
  asAPI() {
    return this as unknown as MessagesAPI;
  }
}

export const text = (t: string) => ({ type: "text", text: t });
export const call = (id: string, name: string, input: Record<string, unknown> = {}) => ({
  type: "tool_use",
  id,
  name,
  input,
});

/** In-memory stand-in for the mod's /aie protocol. */
export class FakeGame {
  said: Array<{ text: string; progress: boolean }> = [];
  statuses: string[] = [];
  calls: Array<{ name: string; args: unknown }> = [];
  queue: PollItem[] = [];
  seq = 0;
  tick = 0;
  busy = false;
  keepBusy = false;
  name: string | undefined;
  autopilot = false;
  keepBusyState: Poll["keep_busy_state"];
  /** Whether each poll said the AI was in a turn. */
  thinking: boolean[] = [];
  /** Optional per-tool behavior; defaults to success. */
  handlers: Record<string, (args: unknown) => Promise<ToolResult>> = {};
  /** The build order's log, as the mod keeps it. */
  buildLog: Array<{ n: number; text: string }> = [];
  /** What `hello` reports as the mod's protocol version (undefined: a mod from before protocol versions). */
  protocol: number | undefined = PROTOCOL;
  /** The engineer's surface, and what the world and tips ops tell the AI about it. */
  surface: string | undefined;
  brief: string | undefined;
  /** world.static.patches: whether the planet has ore patches (undefined: not reported). */
  patches: boolean | undefined;
  /** world.static.unavailable_tools (undefined: not reported, as a mod from before it), and poll's unavailable_tools. */
  unavailableStatic: string[] | undefined;
  unavailableNow: string[] | undefined;
  worldStatus: string | undefined;
  /** Poll's world_rev (undefined: no engineer yet). */
  worldRev: number | undefined;
  tipList: Tip[] = [];
  /** How often each op was asked. */
  worldCalls = 0;
  tipCalls = 0;
  /** world() calls that fail before it answers again. */
  worldFails = 0;
  async world() {
    this.worldCalls++;
    if (this.worldFails > 0) {
      this.worldFails--;
      throw new Error("The game didn't answer");
    }
    return { world: { planet: this.surface, surface: this.surface, ...(this.patches === undefined && this.unavailableStatic === undefined ? {} : { static: { ...(this.patches === undefined ? {} : { patches: this.patches }), ...(this.unavailableStatic === undefined ? {} : { unavailable_tools: this.unavailableStatic }) } }) }, brief: this.brief, status: this.worldStatus, world_rev: this.worldRev };
  }
  async tips() {
    this.tipCalls++;
    return this.tipList;
  }
  /** The map setting "Allow cheats" that hello and poll report. */
  cheatsAllowed = false;
  async hello() {
    return { protocol: this.protocol, mod_version: "test", session: "test", tick: this.tick, paired: true, cheats_allowed: this.cheatsAllowed };
  }
  /** Protocol 5: what `models` published (each call), whether the mod holds them, and the owner's pending request. */
  published: ModelsPayload[] = [];
  modelsKnown = false;
  /** Poll's pairing generation (a re-pair changes it). */
  pairing = 1;
  modelRequest: { id: number; name: string } | undefined;
  modelsFail = 0;
  async models(payload: ModelsPayload) {
    if (this.modelsFail > 0) {
      this.modelsFail--;
      throw new Error("The game didn't answer");
    }
    this.published.push(payload);
    this.modelsKnown = true;
    if (payload.ack !== undefined && this.modelRequest?.id === payload.ack) this.modelRequest = undefined;
    return {};
  }
  /** The cheats setting each poll sent (the mod refuses cheat tools the app didn't offer). */
  cheatsSent: boolean[] = [];
  async poll(after: number, options: { thinking?: boolean; buildAfter?: number; cheats?: boolean } = {}): Promise<Poll & { ok: true }> {
    this.thinking.push(options.thinking === true);
    this.cheatsSent.push(options.cheats === true);
    const lines = this.buildLog.filter((l) => l.n > (options.buildAfter ?? 0));
    return {
      build_log: lines.length ? lines : undefined,
      ok: true,
      paired: true,
      seq: this.seq,
      tick: this.tick,
      items: this.queue.filter((i) => i.id > after),
      busy: this.busy,
      keep_busy: this.keepBusy,
      name: this.name,
      surface: this.surface,
      world_rev: this.worldRev,
      ...(this.unavailableNow === undefined ? {} : { unavailable_tools: this.unavailableNow }),
      autopilot: this.autopilot,
      keep_busy_state: this.keepBusyState,
      cheats_allowed: this.cheatsAllowed,
      models_known: this.modelsKnown || undefined,
      pairing: this.pairing,
      model_request: this.modelRequest,
    };
  }
  push(kind: PollItem["kind"], data: Record<string, unknown> = {}) {
    this.seq++;
    this.queue.push({ id: this.seq, kind, data, tick: this.tick });
  }
  async say(text: string, progress = false) {
    this.said.push({ text, progress });
    return {};
  }
  async status(text: string) {
    this.statuses.push(text);
    return {};
  }
  logged: string[] = [];
  async log(text: string) {
    this.logged.push(text);
    return {};
  }
  async tool(name: string, args: unknown): Promise<ToolResult> {
    this.calls.push({ name, args });
    const handler = this.handlers[name];
    return handler ? handler(args) : { ok: true, result: { done: name } };
  }
  asGame() {
    return this as unknown as Game;
  }
}

/** A store held in memory, for tests. `fail` makes every call throw (a missing or locked keyring). */
export class MemoryStore implements SecretStore {
  readonly values = new Map<string, string>();
  fail: string | null = null;
  /** Makes `set` keep something else, as a store that mangles values would (all values, or just this one). */
  mangle: boolean | string = false;
  /** Every name asked for or written, in order. */
  readonly touched: string[] = [];
  async get(name: string) {
    this.touched.push(name);
    if (this.fail) throw new Error(this.fail);
    return this.values.get(name) ?? null;
  }
  async set(name: string, value: string) {
    this.touched.push(name);
    if (this.fail) throw new Error(this.fail);
    this.values.set(name, this.mangle === true || this.mangle === value ? value + "?" : value);
  }
  async delete(name: string) {
    if (this.fail) throw new Error(this.fail);
    return this.values.delete(name);
  }
}
