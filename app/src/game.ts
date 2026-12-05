import type { Rcon } from "./rcon";
import type { ToolDef } from "./tools";
import { parseTips, type Tip } from "./tips";

export type PollItem = {
  id: number;
  kind:
    | "message"
    | "job_done"
    | "job_failed"
    | "crafting_done"
    | "engineer_died"
    | "engineer_respawned"
    | "paired"
    | "stop"
    | "reset"
    | "reminder"
    | "goal_done"
    | "goal_blocked"
    | "research_finished"
    | "owner_died"
    | "corpse_recovered"
    | "corpse_unsafe"
    | "corpse_failed"
    | "task_started"
    | "task_done"
    | "task_failed"
    | "queue_done"
    | "keep_busy_needs_owner"
    | "keep_busy_done";
  data?: Record<string, unknown>;
  tick: number;
};
export type Poll = {
  paired: boolean;
  owner?: string;
  owner_online?: boolean;
  seq?: number;
  tick?: number;
  items?: PollItem[];
  alive?: boolean;
  busy?: boolean;
  crafting?: boolean;
  keep_busy?: boolean;
  /** The engineer's name (the owner sets it with /ai name). */
  name?: string;
  /** The surface the engineer is on (its planet's prompt notes follow it). */
  surface?: string;
  /** Revision of the world facts (mod/scripts/world.lua) for the engineer's force and surface: changes when `world`'s status may have changed, and the runner asks `world` again. */
  world_rev?: number;
  /** Ids of tools with nothing to do for this engineer right now (recover_corpse with no corpse). Missing: unknown, or a mod from before. */
  unavailable_tools?: string[];
  /** Keep-busy's build order (run by the mod) still has work to do. */
  autopilot?: boolean;
  /** Keep-busy off Nauvis (its general route): working, waiting (with a reason), needs_owner (an import asked
   * for) or nothing_left here. The last two wake the AI once by an event (keep_busy_needs_owner/keep_busy_done),
   * not by idle nudges. Missing: the vanilla route, or a mod from before. */
  keep_busy_state?: "working" | "waiting" | "needs_owner" | "nothing_left";
  keep_busy_reason?: string;
  /** The map setting "Allow cheats" (missing from older protocol-4 mods: treated as off). */
  cheats_allowed?: boolean;
  /** The build order's log lines after `buildAfter` (numbered), for the terminal. */
  build_log?: Array<{ n: number; text: string }>;
  /** Protocol 5: this pairing's generation (new every time the app is paired). */
  pairing?: number;
  /** Protocol 5: whether the mod holds this pairing's published models (missing: publish them, after a new pairing or a reload). */
  models_known?: boolean;
  /** Protocol 5: the owner's model choice (`/ai model <name>`, the window's list), returned until acknowledged by `id` with `models`. */
  model_request?: { id: number; name: string };
};
/** What the app publishes about its models (protocol 6): public names, labels and their grouping only, never addresses or keys. */
export type ModelsPayload = {
  /** `provider`... group a model under its provider (protocol 6); the mod shows `label` where one line is needed. */
  catalog: Array<{ name: string; label: string; provider?: string; provider_label?: string; model?: string; model_label?: string }>;
  /** The app's default model: what new engineers (and those with none of their own) start with (left out when it isn't one of `catalog`). */
  default?: string;
  /** (Protocol 6's name for it: the frozen Bun app still publishes this; the mod of protocol 8 reads `default`.) */
  active?: string;
  /** A switch the app has taken and not finished yet. */
  pending?: string;
  /** Acknowledges the roster's `default_request` with this id. */
  ack?: number;
};
export type ToolResult = { ok: true; result: unknown } | { ok: false; error: string };

/** The `/aie` protocol version this (frozen) app speaks: the mod now speaks 8, so it refuses it with the usual message. */
export const PROTOCOL = 6;
/** What the test harness' `Game` speaks to the current mod (docs/protocol-8.md); against a protocol 6 mod it speaks 6. */
export const HARNESS_PROTOCOL = 8;

/** Why this app can't talk to the mod that answered `hello`, naming the side to update; undefined when they match. */
export function protocolMismatch(hello: { protocol?: unknown }): string | undefined {
  const theirs = hello.protocol;
  if (theirs === PROTOCOL) return undefined;
  if (typeof theirs !== "number" || theirs < PROTOCOL)
    return `The AI Engineer mod in this game is older than this app (protocol ${typeof theirs === "number" ? theirs : "missing"}, app needs ${PROTOCOL}). Update the mod, then restart the app.`;
  return `This AI Engineer app is older than the mod in this game (protocol ${PROTOCOL}, mod has ${theirs}). Update the app.`;
}

/** The mod's `/aie` protocol, for one helper app identified by `app`. */
export class Game {
  constructor(
    readonly rcon: Rcon,
    readonly app: string,
  ) {}

  /** The pairing generation and first engineer of this app's owner, as protocol 7 wants every call to name them; undefined until asked. */
  private scope?: { legacy: boolean; pairing?: number; engineer?: number; session?: string };

  /** Forgets what was learned of the pairing and roster (the test ops that change them call this). */
  forget() {
    this.scope = undefined;
  }

  private async scoped(op: string, payload: Record<string, unknown>) {
    const ENGINEER = ["poll", "tool", "world", "tips", "say", "status", "log", "model"];
    const APP = ["roster", "models"];
    if (!this.scope) {
      const hello = await this.rawRequest("hello", {});
      const legacy = hello.protocol !== HARNESS_PROTOCOL;
      const scope: { legacy: boolean; pairing?: number; engineer?: number; session?: string } = { legacy, pairing: hello.pairing as number | undefined, session: hello.session as string | undefined };
      if (!legacy && hello.paired === true) {
        const roster = await this.rawRequest("roster", { protocol: HARNESS_PROTOCOL, pairing: scope.pairing, session: scope.session });
        scope.engineer = (roster.engineers as Array<{ id: number }> | undefined)?.[0]?.id;
      }
      this.scope = scope;
    }
    if (this.scope.legacy || !(ENGINEER.includes(op) || APP.includes(op) || op === "tools")) return payload;
    const out: Record<string, unknown> = { protocol: HARNESS_PROTOCOL, session: this.scope.session, ...payload };
    if (op === "tools") return out;
    if (this.scope.pairing !== undefined) out.pairing = this.scope.pairing;
    if (ENGINEER.includes(op) && out.engineer === undefined && this.scope.engineer !== undefined) out.engineer = this.scope.engineer;
    return out;
  }

  private async request(op: string, payload: Record<string, unknown> = {}) {
    if (op.startsWith("test_")) this.scope = undefined;
    const send = op === "hello" || op === "pair" || op.startsWith("test_") ? payload : await this.scoped(op, payload);
    const response = await this.rawRequest(op, send);
    if (op.startsWith("test_") || op === "pair") this.scope = undefined;
    // (A stale pairing or an engineer that changed: asked again once, with what the mod says now.)
    if (response.ok !== true && /^(Stale pairing|Not your engineer)/.test(String(response.error)) && !op.startsWith("test_")) {
      this.scope = undefined;
      return this.rawRequest(op, await this.scoped(op, payload));
    }
    return response;
  }

  private async rawRequest(op: string, payload: Record<string, unknown>) {
    const text = await this.rcon.command("/aie " + JSON.stringify({ op, app: this.app, ...payload }));
    let response: Record<string, unknown>;
    try {
      response = JSON.parse(text);
    } catch {
      throw new Error(
        text.includes("Unknown command")
          ? "The AI Engineer mod isn't enabled in this game"
          : `Unexpected reply from Factorio: ${text.slice(0, 200)}`,
      );
    }
    return response;
  }

  private async call(op: string, payload: Record<string, unknown> = {}) {
    const response = await this.request(op, payload);
    if (response.ok !== true) throw new Error(String(response.error || "Request failed"));
    return response;
  }

  hello() {
    return this.call("hello") as Promise<{
      /** Missing from mods older than protocol 1. */
      protocol?: number;
      mod_version: string;
      session: string;
      tick: number;
      paired: boolean;
      owner?: string;
      owner_online?: boolean;
      /** Protocol 5: the pairing's generation, while paired. */
      pairing?: number;
      /** The map setting "Allow cheats" (missing from older protocol-4 mods: treated as off). */
      cheats_allowed?: boolean;
    }>;
  }
  /** Protocol 7: the owner's engineers, the pairing generation and the app's model request. */
  roster() {
    return this.call("roster") as Promise<{
      pairing: number;
      revision: number;
      owner_index: number;
      engineers?: Array<{ id: number; number: number; name: string; model_active?: string; model_pending?: string; model_request?: { id: number; name: string } }>;
      session: string;
      tick: number;
      models_known?: boolean;
      default_model?: string;
      default_request?: { id: number; name: string };
      cheats_allowed?: boolean;
    }>;
  }
  /** A request exactly as sent (no scoping added): the mod's answer, whatever it is (tests of refusals). */
  async rawCall(op: string, payload: Record<string, unknown> = {}) {
    return this.rawRequest(op, payload);
  }
  pair(code: string) {
    return this.call("pair", { code });
  }
  /**
   * `options`: what the mod enforces from the app's side (cheat tools offered), and whether the AI is in a turn
   * (the build order waits for it). Who else may talk to the engineer is a map setting in the mod.
   */
  poll(after: number, options: { cheats?: boolean; thinking?: boolean; buildAfter?: number } = {}) {
    return this.call("poll", {
      after,
      cheats: options.cheats === true,
      thinking: options.thinking === true,
      build_after: options.buildAfter ?? 0,
    }) as Promise<Poll & { ok: true }>;
  }
  testKeepBusy(on: boolean) {
    return this.call("test_keep_busy", { on });
  }
  /** Publishes the app's models (after pairing or a reconnect, and on change) and acknowledges a model request. */
  models(payload: ModelsPayload) {
    return this.call("models", payload);
  }
  /** An engineer's own model (protocol 8): what its host runs it on, its own switch, the request it acknowledges, a refusal. */
  engineerModel(payload: { active?: string; pending?: string; ack?: number; error?: string; engineer?: number }) {
    return this.call("model", payload);
  }
  say(text: string, progress = false) {
    return this.call("say", { text, progress });
  }
  status(text: string) {
    return this.call("status", { text });
  }
  /** A terminal line, shown small and grey in the owner's chat window. */
  log(text: string) {
    return this.call("log", { text });
  }
  /** Tool failures are results for the AI, not exceptions. */
  async tool(name: string, args: unknown): Promise<ToolResult> {
    const response = await this.request("tool", { name, args });
    return response.ok === true
      ? { ok: true, result: response.result }
      : { ok: false, error: String(response.error || "Tool failed") };
  }
  /** The mod's tool catalog: schemas plus job/cheat flags. */
  async tools(): Promise<ToolDef[]> {
    return ((await this.call("tools")).tools as ToolDef[]) || [];
  }
  /**
   * What the world offers (mod/scripts/world.lua): around the engineer's home, or `position` on `surface` (tests).
   * `world.static`/`world.dynamic` are the profile's fields; `brief` the static facts as text, `status` the dynamic ones,
   * `world_rev` the revision (as poll's) for the force and surface asked about, after this answer.
   */
  world(where: { surface?: string; position?: { x: number; y: number } } = {}) {
    return this.call("world", where) as Promise<{ world: Record<string, any>; brief?: string; status?: string; world_rev?: number }>;
  }
  /**
   * The game's tips for the planet of `surface` (default the engineer's), in the server's language, as the game
   * wrote them (rich text and all: `fitTips` in tips.ts cleans and caps them). Not JSON: see `parseTips`.
   */
  async tips(surface?: string): Promise<Tip[]> {
    const body = await this.scoped("tips", surface ? { surface } : {});
    return parseTips(await this.rcon.command("/aie " + JSON.stringify({ op: "tips", app: this.app, ...body })));
  }
  /** Test-only: player `as` has built `name` at `position` (the engine's on_built_entity can't be raised from a script). */
  testBuilt(name: string, position: { x: number; y: number }, as: number) {
    return this.call("test_built", { name, position, as });
  }
  /** Test-only: an engineer of player index `owner` with engineer id `id` (an app is paired to the owner with `test_pair`). */
  testEngineer(owner: number, id: number, name?: string, position?: { x: number; y: number }) {
    return this.call("test_engineer", { owner, id, ...(name ? { name } : {}), ...(position ? { position } : {}) }) as Promise<{
      id: number;
      owner: number;
      /** Its place in its owner's roster (#1 is the first). */
      number: number;
      position: { x: number; y: number };
    }>;
  }
  testMessage(text: string) {
    return this.call("test_message", { text });
  }
  /** Test-only: the goal planner on a made-up recipe graph. */
  testPlan(payload: { fixture: unknown; item: string; rate?: number; recipe?: string; supplied?: string[] }) {
    return this.call("test_plan", payload) as Promise<{ plan: any }>;
  }
  /**
   * Test-only: a player-less engineer. Fails when `surface` doesn't exist; returns where it really is. `engineerId` (the first
   * spawn only): the engineer's id, 0 by default, which the tests' own Lua addresses it by (TEST_ENGINEER_ID sets another).
   */
  testSpawn(position?: { x: number; y: number }, surface?: string, engineerId?: number) {
    const fromEnv = Bun.env.TEST_ENGINEER_ID;
    const id = engineerId ?? (fromEnv ? Number(fromEnv) : undefined);
    return this.call("test_spawn", {
      ...(position ? { position } : {}),
      ...(surface ? { surface } : {}),
      ...(id !== undefined ? { engineer_id: id } : {}),
    }) as Promise<{
      surface: string;
      /** Missing on a surface without a planet. */
      planet?: string;
      position: { x: number; y: number };
    }>;
  }
}
