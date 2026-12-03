import { createHash } from "node:crypto";
import { readFileSync, renameSync, writeFileSync } from "node:fs";
import Anthropic from "@anthropic-ai/sdk";
import { byPriority, completion, factsOfWorld, isGreeting, roomWarning, worldKey, type Agent, type AgentHooks, type WorldFacts } from "./agent";
import type { Game, ModelsPayload, Poll, PollItem } from "./game";
import { redactUrl } from "./config";
import { fitTips } from "./tips";
import type { Backend, PublicProfile } from "./profiles";
import type { PublicChoice } from "./detect";
import { CHAT_FAILURE, CliError } from "./cli/driver";

/**
 * How the runner switches models (main.ts wraps profiles.ts): `prepare` reads the key and builds the backend without
 * changing anything, `commit` saves it as the active one, `switched` runs once the agent uses it (a local model's
 * warm-up). Either of the first two throwing leaves the old model in place.
 */
export type ProfileSwitcher = {
  prepare(name: string): Promise<Backend>;
  commit(backend: Backend): Promise<void>;
  switched?(backend: Backend, agent: Agent): void;
  /** Where config.json is, for the context warning. */
  settingsPath?: string;
  /** The models the owner can switch to (public names and labels) and the active one's name, published to the game. */
  catalog?(): Array<PublicProfile & Partial<Omit<PublicChoice, keyof PublicProfile>>>;
  active?(): string;
};

/** At most this many models are published per provider, and this many in all (the mod keeps up to 200). */
export const MODELS_PER_PROVIDER = 25;
export const MODELS_TOTAL = 150;

/**
 * The catalog as published: bounded per provider and in all, always keeping the entries named in `keep` (the active and the
 * pending model), in the order given; a provider with models left out says so in its label ("Codex (+12 more)"). The rest
 * can still be chosen in the app's terminal. Entries without a provider are bounded in one group, with no note.
 */
export function boundCatalog<T extends { name: string; provider?: string; provider_label?: string }>(list: T[], keep: Array<string | undefined>): T[] {
  const groups = new Map<string, T[]>();
  for (const entry of list) {
    const key = entry.provider ?? "";
    groups.set(key, [...(groups.get(key) ?? []), entry]);
  }
  const cap = Math.min(MODELS_PER_PROVIDER, Math.max(1, Math.floor(MODELS_TOTAL / Math.max(1, groups.size))));
  const keepNames = new Set(keep.filter((n): n is string => !!n));
  const shown = new Set<T>();
  const hidden = new Map<string, number>();
  for (const [key, entries] of groups) {
    let room = cap;
    const mustHave = entries.filter((e) => keepNames.has(e.name));
    for (const e of mustHave) shown.add(e);
    room -= mustHave.length;
    for (const e of entries) if (room > 0 && !shown.has(e)) (shown.add(e), room--);
    hidden.set(key, entries.length - entries.filter((e) => shown.has(e)).length);
  }
  return list
    .filter((e) => shown.has(e))
    .map((e) => {
      const more = hidden.get(e.provider ?? "") ?? 0;
      return more > 0 && e.provider_label ? { ...e, provider_label: `${e.provider_label.slice(0, 40)} (+${more} more)` } : e;
    });
}

/** Turns the AI may take on its own (reacting to finished jobs) per owner message. */
export const AUTO_TURNS = 12;
/** After a restart, messages and events newer than this (5 game minutes) are still handled; older ones are skipped. */
export const RESUME_TICKS = 5 * 60 * 60;
/**
 * Keep-busy: once the mod's build order is done, game ticks with nothing running before the AI is woken
 * to pick its next job (3 s).
 */
export const IDLE_NUDGE_TICKS = 3 * 60;
/** The wait doubles each time a wake-up starts nothing, up to this (2 game minutes). */
export const IDLE_NUDGE_MAX_TICKS = 2 * 60 * 60;

/** Where the runner got to, kept per save so a restarted app carries on instead of dropping the task. */
export type RunnerState = {
  after: number;
  autoTurns: number;
  /** Estimated dollars spent on this save. */
  spent?: number;
  /** The keep-busy setting the AI was last told about. */
  keepBusy?: boolean;
  /** The engineer's name the AI was last told (the owner sets it with /ai name). */
  name?: string;
  /** The world's status (world.lua) the AI was last told in a [World] line. */
  world?: string;
  /**
   * Work the cursor has moved past but no turn has taken into the conversation yet (a model switch's tick, a
   * running turn), saved with the cursor so a restart or reconnect doesn't lose it, and the game tick it was saved at.
   */
  queued?: { messages: string[]; events: QueuedEvent[]; tick: number };
  /** Whether the latest request was the owner's (cheats serve only the owner); missing means unknown: denied. */
  ownerAsked?: boolean;
  /**
   * A turn's input is in the conversation and its first response hasn't come: where it is, a hash of it and the game
   * tick. A reconnect resumes it once (`resumed` is saved before that call, so it's never retried twice).
   */
  awaiting?: Awaiting;
};

type Awaiting = { at: number; hash: string; tick: number; resumed?: boolean };

const digest = (text: string) => createHash("sha256").update(text).digest("hex").slice(0, 16);

/** A game event waiting for a turn. `wake`: whether it starts one on its own; `done`: a finished job or goal, by name. */
type QueuedEvent = { text: string; wake: boolean; routine: boolean; done?: string };

/** Hours of play between the AI being told how long its owner has been playing (so it can suggest a break). */
export const PLAY_HOURS = 2;

/** Events that are routine progress: the AI gets them, but without a fresh look around (it can observe itself). */
const ROUTINE = new Set(["job_done", "crafting_done"]);

const BUSY_ON =
  "Autopilot is on. Between requests the game runs the engineer; observe reports its current work. Don't start work on your own; just handle your owner's requests.";
const IDLE =
  "idle: autopilot mode is on, but the game's own build order, research and goals (engineer.goals) have nothing left they can do, and nothing is running. Never redo what they built (observe shows it). Call plan now and start what its next says, instead of waiting. If you asked your owner something, answer it yourself and act on it.";
const BUSY_OFF = "Autopilot mode is now OFF: finish your current task, then stop and wait for your owner.";
/** Small local models start working on a mere "hello"; they get this reminder with every message while keep-busy is off. */
/**
 * A turn's player messages, put after everything else in its input, other players' before the owner's
 * (`byPriority`): with anything before them, the last is marked as the current request.
 */
export function currentRequest(messages: string[], others: boolean): string[] {
  const ordered = byPriority(messages);
  if (!others) return ordered;
  return ordered.map((m, i) => (i === ordered.length - 1 ? `[Current request: act on this]\n${m}` : m));
}

const REQUESTS_ONLY =
  "Autopilot mode is off: do what was asked (start it now with a tool), then stop. Only a greeting, thanks or chat gets just a short reply and no work.";

const dollars = (n: number) => "$" + (n < 10 ? n.toFixed(2) : n.toFixed(1));
export type StateStore = { load(): RunnerState | null; save(state: RunnerState): void };

export function fileStore(path: string): StateStore {
  return {
    load() {
      try {
        const state = JSON.parse(readFileSync(path, "utf8"));
        return typeof state.after === "number" && typeof state.autoTurns === "number" ? state : null;
      } catch {
        return null;
      }
    },
    save(state) {
      writeFileSync(path + ".tmp", JSON.stringify(state));
      renameSync(path + ".tmp", path);
    },
  };
}

function describeEvent(item: PollItem): string {
  const data = item.data ?? {};
  switch (item.kind) {
    case "job_done":
      return `job_done: ${data.job} -> ${JSON.stringify(data.result ?? {})}`;
    case "job_failed":
      return `job_failed: ${data.job} -> ${data.reason}`;
    case "crafting_done":
      return `crafting_done: inventory now ${JSON.stringify(data.inventory ?? [])}${Array.isArray(data.unlocked) ? `. Research unlocked: ${data.unlocked.join(", ")}` : ""}`;
    case "engineer_died":
      return `engineer_died at ${JSON.stringify(data.position)}${data.cause ? ` (killed by ${data.cause})` : ""}. ${data.note ?? ""}`;
    case "reminder":
      // (A local model repeated an old wait estimate and went back to waiting: the runner attaches a fresh observe.)
      return `reminder: Reminder fired; this timer is no longer pending. Use the current observation and act on the note.${data.note ? ` Note: ${data.note}` : ""}`;
    case "engineer_respawned":
      return `engineer_respawned at ${JSON.stringify(data.position)} with an empty inventory`;
    case "research_finished":
      // Small models said "steam power is now active" when nothing was built yet.
      return `research_finished: ${data.name}. A step closer to getting off this planet: mention it in a few words next time you speak. Say only that it's researched (its recipes are unlocked); nothing is built or running because of it.`;
    case "owner_died":
      return `owner_died: your owner was killed${data.cause ? ` by ${data.cause}` : ""}. They respawn at the start, their items in their corpse. Say something kind and steadying in a sentence.`;
    case "goal_done":
      return `goal_done: ${data.goal} (${data.item}): ${data.result}. Tell your owner in a sentence.`;
    case "goal_blocked":
      return `goal_blocked: ${data.goal} (${data.item}): ${data.result}. Tell your owner what's blocking it in a sentence.`;
    case "keep_busy_needs_owner":
      // (The mod already asked in the owner's chat window when told_owner is set: not said twice.)
      return data.told_owner
        ? `keep_busy_needs_owner: autopilot already asked your owner in the chat window: ${data.reason}. Don't repeat the request; autopilot carries on by itself once it's here. Answer only if they ask, and don't start other work.`
        : `keep_busy_needs_owner: autopilot can't go further on this planet without your owner: ${data.reason}. Tell your owner in a sentence what to bring; autopilot carries on by itself once it's here. Don't start other work.`;
    case "keep_busy_done":
      return `keep_busy_done: autopilot has nothing left it can do on this planet by itself: ${data.reason}. Tell your owner in a sentence. Don't start other work unless they ask.`;
    default:
      return `${item.kind}: ${JSON.stringify(data)}`;
  }
}

/** What to tell the owner when a request fails. `server`: the address of a model that isn't Claude. */
/** Events that never start a turn: they're news for the next one. */
const RIDE_ALONG = new Set<PollItem["kind"]>([
  "research_finished", "corpse_recovered", "corpse_unsafe", "corpse_failed",
  // The queue runs by itself: finished tasks are news; a failed task or the queue running out wakes the AI.
  "task_started", "task_done",
]);

export function friendly(error: unknown, server?: string): string {
  if (error instanceof Anthropic.AuthenticationError)
    return server
      ? `The model server at ${server} rejected my API key. Restart the AI Engineer app with --setup and enter the right one.`
      : "My Anthropic API key was rejected. Restart the AI Engineer app with --setup and enter a new one.";
  if (error instanceof Anthropic.PermissionDeniedError) return "My API key isn't allowed to use this model.";
  if (error instanceof Anthropic.RateLimitError) return "I'm being rate limited by my model's API. Try again in a minute.";
  if (error instanceof Anthropic.APIConnectionError)
    return server
      ? `I can't reach my AI model at ${server}. Check that its server (llama-server, Ollama...) is running there.`
      : "I can't reach my AI model. Check this computer's internet connection.";
  if (error instanceof Anthropic.NotFoundError)
    return server
      ? `My model wasn't found at ${server}. Check the model's name (and, with Ollama, that it's downloaded).`
      : "My AI model wasn't found. Restart the app with --setup and pick another.";
  if (error instanceof Anthropic.APIError) return `My model's API answered with an error (${error.status ?? "?"}). Try again shortly.`;
  return `Something went wrong: ${error instanceof Error ? error.message : String(error)}`;
}

/** Connects one paired game to the agent: polls for messages and events, runs turns. */
export class Runner {
  private after = 0;
  private started = false;
  private messages: string[] = [];
  /** `wake`: whether the event starts a turn on its own (others wait for the next turn). */
  private events: QueuedEvent[] = [];
  /** A turn's messages and events until its input is in the conversation (still saved as queued until then). */
  private inFlight: { messages: string[]; events: QueuedEvent[] } | null = null;
  /** The game tick of the last poll. */
  private lastTick = 0;
  /** The running (or cut-off) turn's input still waits for its first response. */
  private awaiting: Awaiting | null = null;
  /** Restarted with such an input: resume it (once) before anything else. */
  private resumePending = false;
  private spent = 0;
  /** Cheats only serve the owner: they're refused while the latest request is another player's. */
  private ownerAskedLast = false;
  private keepBusy = false;
  /** Told on the next turn: turning keep-busy on starts the mod's build order, not a turn. */
  private busyNotice: string | null = null;
  /** The engineer's name as the AI was last told it, and whether it still needs telling. */
  private name: string | undefined;
  private nameNotice = false;
  /** The surface and world_rev the world facts were last fetched for; a change fetches them again. */
  private surface: string | undefined;
  private worldRev: number | undefined;
  /** The world's latest status (world.lua), and the one the AI was last told in a [World] line. */
  private worldStatus: string | undefined;
  private worldTold: string | undefined;
  /**
   * New world notes fetched while a turn ran: the system prompt can't change inside a turn's tool loop (thinking is
   * bound to it), so they're applied once it has ended.
   */
  private pendingWorld: WorldFacts | null = null;
  /** The owner cleared the chat: start a new conversation once the current turn has stopped. */
  private resetPending = false;
  /** A model the owner asked for, switched to once the current turn has ended (the latest request wins). */
  private pendingProfile: string | null = null;
  /** The pairing generation an in-game request was made under (null: the terminal's, kept across pairings). */
  private pendingPairing: number | null = null;
  /** The models last published to the game (their JSON), and the last model request taken from it, by id. */
  private publishedModels = "";
  private takenRequest: number | null = null;
  private modelsError = "";
  /** Shut down (the connection dropped): no more ticks. */
  private closed = false;
  private autoTurns = 0;
  private turn: Promise<void> | null = null;
  private abort: AbortController | null = null;
  // Unknown at start: the game may still show a status left by an app that stopped mid-turn.
  private lastStatus: string | null = null;
  private pausedNotice = false;
  /** Keep-busy: the game tick when the engineer was first seen with nothing running. */
  private idleSince: number | null = null;
  /** Keep-busy wake-ups in a row that started nothing. */
  private idleNudges = 0;
  private savedState = "";
  /** When this app run started, and the hours of play after which the AI is next told how long it's been. */
  private readonly playStart = Date.now();
  private nextPlayHours = PLAY_HOURS;
  /** The last build order log line printed (null until the first poll, which only catches up). */
  private buildSeen: number | null = null;

  constructor(
    private readonly game: Game,
    private readonly agent: Agent,
    private readonly log: (line: string) => void = () => {},
    private readonly store?: StateStore,
    private readonly profiles?: ProfileSwitcher,
  ) {}

  /**
   * Switch to another model (profile name) at the next turn boundary: after the running turn and its finalizer have
   * ended, before the next turn starts. Stop and chat keep working meanwhile; a later request replaces this one.
   */
  requestProfile(name: string, pairing?: number) {
    this.pendingProfile = name.trim();
    this.pendingPairing = pairing ?? null;
  }

  /** The model asked for and not switched to yet. */
  get pendingModel(): string | null {
    return this.pendingProfile;
  }

  /** The pending switch with the pairing an in-game choice was made under (none for the terminal's), for the next runner. */
  get pendingRequest(): { name: string; pairing?: number } | null {
    if (this.pendingProfile === null) return null;
    return this.pendingPairing === null ? { name: this.pendingProfile } : { name: this.pendingProfile, pairing: this.pendingPairing };
  }

  /**
   * A terminal line that's also shown in the owner's chat window (small and grey), so a recording shows what
   * the engineer is doing. Lines the window already has (owner messages, replies) use `log` alone.
   */
  private note(line: string) {
    this.log(line);
    void this.game.log(line).catch(() => {});
  }

  get busy() {
    return this.turn !== null;
  }

  /** Wait for the running turn (tests, shutdown). */
  async idle() {
    while (this.turn) await this.turn;
  }

  /**
   * Stops this runner for good (the connection dropped, before main.ts opens the next session): aborts the running
   * turn and waits for it and its finalizer, so nothing it still writes (history, spend) lands after the next agent has
   * loaded; then applies a clear the mod already reported, which would otherwise be lost with this runner. A pending
   * model switch stays in `pendingModel` for the next runner.
   */
  async shutdown() {
    this.closed = true;
    this.abort?.abort();
    await this.idle();
    // The first poll never answered: nothing was loaded, so nothing is saved over what's there.
    if (!this.started) return;
    if (this.resetPending) {
      this.resetPending = false;
      this.agent.reset();
      this.log("chat cleared: new conversation");
      this.worldTold = undefined;
    }
    this.saveState();
  }

  async tick(): Promise<void> {
    if (this.closed) return;
    const saved = this.started ? null : this.store?.load();
    if (saved) this.after = saved.after;
    const poll = await this.game.poll(this.after, {
      cheats: this.agent.cheatsSetting,
      thinking: this.turn !== null,
      buildAfter: this.buildSeen ?? 0,
    });
    if (!poll.paired) throw new Error("This game isn't paired with the app anymore");
    // A model chosen in game under another pairing (the app was paired again, maybe by another player) is dropped.
    if (this.pendingProfile !== null && this.pendingPairing !== null && poll.pairing !== this.pendingPairing) {
      this.log(`model: dropped ${this.pendingProfile}, chosen in game before the app was paired again`);
      this.pendingProfile = null;
      this.pendingPairing = null;
    }
    this.lastTick = poll.tick ?? this.lastTick;
    // Cheat tools are offered only while the map allows them too (admins change it in game).
    this.agent.setMapCheats(poll.cheats_allowed === true);
    this.agent.setUnavailable(poll.unavailable_tools);
    // Whether a job was running at this poll (a reply that says it will let it finish isn't nudged to act).
    this.agent.jobRunning = poll.busy === true;
    // The mod's build order works without AI turns: show what it does in the terminal too.
    for (const line of poll.build_log ?? []) {
      if (this.buildSeen !== null && line.n > this.buildSeen) this.log(`build order: ${line.text}`);
    }
    const lastLine = poll.build_log?.at(-1)?.n;
    if (lastLine !== undefined) this.buildSeen = Math.max(this.buildSeen ?? 0, lastLine);
    else this.buildSeen ??= 0;
    let items = poll.items ?? [];
    if (!this.started) {
      this.started = true;
      // A save loaded from before the saved point reuses event ids: start fresh then.
      if (!saved || saved.after > (poll.seq ?? 0)) {
        // First run for this save: don't replay anything from before the app started.
        this.after = poll.seq ?? 0;
        this.saveState();
        return;
      }
      // Restarted: carry on from where the last run stopped, skipping anything stale.
      this.after = saved.after;
      this.autoTurns = saved.autoTurns;
      this.spent = saved.spent ?? 0;
      this.keepBusy = saved.keepBusy ?? false;
      this.name = saved.name;
      this.worldTold = saved.world;
      this.ownerAskedLast = saved.ownerAsked === true;
      const recent = (poll.tick ?? 0) - RESUME_TICKS;
      // Work taken past the cursor but not into the conversation before the stop, unless it's gone stale.
      if (saved.queued && saved.queued.tick >= recent) {
        this.messages = [...saved.queued.messages];
        this.events = [...saved.queued.events];
        if (this.messages.length) {
          this.ownerAskedLast = this.messages.at(-1)!.startsWith("[Your owner says]");
          this.autoTurns = AUTO_TURNS;
        }
      }
      items = items.filter((item) => item.id > saved.after && item.tick >= recent);
      // A turn cut off before its first response (the connection dropped while the model was answering): resumed once,
      // only if the conversation still ends with exactly that input and it isn't stale. Already resumed once: dropped.
      const marker = saved.awaiting;
      const input = this.agent.unanswered;
      if (
        marker && !marker.resumed && marker.tick >= recent && input !== null &&
        this.agent.history.length - 1 === marker.at && digest(input) === marker.hash
      ) {
        this.awaiting = marker;
        this.resumePending = true;
      }
      if (this.agent.interrupted && this.autoTurns > 0)
        this.events.push({
          text: "app_restarted: the AI Engineer app restarted in the middle of your turn. Check where things stand and carry on.",
          wake: true,
          routine: false,
        });
    }
    for (const item of items) {
      if (item.kind === "message") {
        // Other players' messages (when the map settings let them talk to the engineer) carry their name.
        const from = typeof item.data?.from === "string" ? item.data.from : null;
        this.messages.push(`${from ? `[Player ${from} says]` : "[Your owner says]"} ${String(item.data?.text ?? "")}`);
        this.ownerAskedLast = from === null;
        this.autoTurns = AUTO_TURNS;
      } else if (item.kind === "stop") {
        this.stop();
      } else if (item.kind === "reset") {
        this.abort?.abort();
        this.messages = [];
        this.events = [];
        this.inFlight = null;
        this.awaiting = null;
        this.resumePending = false;
        this.autoTurns = 0;
        this.resetPending = true;
      } else if (item.kind !== "paired") {
        // Crafting finishing while a job still runs can wait for that job's event; finished research
        // (many of them in keep-busy) and the mod's own corpse trips (it tells the owner itself) ride along with the next turn.
        const wake = !(item.kind === "crafting_done" && poll.busy) && !RIDE_ALONG.has(item.kind);
        this.events.push({ text: describeEvent(item), wake, routine: ROUTINE.has(item.kind), done: completion(item.kind, item.data ?? {}) });
        // Hours of keep-busy research between owner messages: only the latest few are news.
        const research = this.events.filter((e) => e.text.startsWith("research_finished"));
        if (research.length > 3) this.events.splice(this.events.indexOf(research[0]!), 1);
      }
    }
    // Keep-busy mode: tell the AI when it changes, on its next turn. The mod runs the build order itself.
    const keepBusy = poll.keep_busy === true;
    if (keepBusy !== this.keepBusy) {
      this.keepBusy = keepBusy;
      this.busyNotice = keepBusy ? BUSY_ON : BUSY_OFF;
      if (keepBusy) this.pausedNotice = false;
    }
    // The world's facts (world.lua), fetched again when the engineer changes surface or poll's world_rev moves
    // (research, mining, ...). Their static part (brief, tips) follows the engineer to another planet in the system
    // prompt; the status is told on the next turn as a [World] line.
    // Recorded only once the world op answered, so a failed fetch is tried again on the next poll.
    if ((poll.surface && poll.surface !== this.surface) || (poll.world_rev !== undefined && poll.world_rev !== this.worldRev)) {
      if (await this.fetchWorld()) {
        this.surface = poll.surface ?? this.surface;
        this.worldRev = poll.world_rev;
      }
    }
    // A new name (/ai name) is told on the next turn, without starting one.
    if (poll.name && poll.name !== this.name) {
      this.name = poll.name;
      this.nameNotice = true;
    }
    await this.syncModels(poll);
    for (const item of poll.items ?? []) this.after = Math.max(this.after, item.id); // skipped ones too
    if (this.messages.length > 0) this.pausedNotice = false;
    if (this.pendingWorld && !this.turn) {
      this.agent.setWorld(this.pendingWorld);
      this.pendingWorld = null;
    }
    if (this.resetPending && !this.turn) {
      this.resetPending = false;
      this.agent.reset();
      this.log("chat cleared: new conversation");
      // The new conversation hasn't heard about keep-busy; tell it on its first turn without starting one.
      if (this.keepBusy && !this.busyNotice) this.busyNotice = BUSY_ON;
      if (this.name) this.nameNotice = true;
      this.worldTold = undefined;
    }
    // A new model between turns: after a clear (so nothing is handed over), before the next turn starts. No work starts
    // in the tick that switched: the next poll tells the mod the new model's cheats offer and brings any Stop, clear,
    // message or newer model request first.
    if (this.pendingProfile && !this.turn && !this.resetPending) {
      await this.switchProfile(this.pendingProfile);
      this.saveState();
      return;
    }
    // Keep-busy: the game keeps progressing. While the mod's build order has work, it picks the jobs. After
    // that, nothing running for a while wakes the AI to pick the next job; the wait grows while those
    // wake-ups start nothing, so an AI with nothing to do doesn't loop.
    // A pending reminder alone doesn't count: it means the AI is waiting, and keep-busy shouldn't wait.
    // (Off Nauvis, keep-busy needing the owner or having nothing left wakes the AI once by its own event:
    // no idle nudges on top.)
    const told = poll.keep_busy_state === "needs_owner" || poll.keep_busy_state === "nothing_left";
    const running = poll.busy || poll.crafting || poll.autopilot || told;
    const pending = this.messages.length > 0 || this.events.some((e) => e.wake);
    if (running || pending) this.idleNudges = 0;
    // A small local model woken with nothing to do improvises (a second power plant, stray furnaces), so
    // only Claude is: with a local model, the mod's build order, goals and research are all keep-busy does.
    if (!this.keepBusy || this.agent.local || this.turn || this.resetPending || running || pending || poll.alive === false) {
      this.idleSince = null;
    } else {
      const now = poll.tick ?? 0;
      this.idleSince ??= now;
      if (now - this.idleSince >= Math.min(IDLE_NUDGE_TICKS * 2 ** this.idleNudges, IDLE_NUDGE_MAX_TICKS)) {
        this.events.push({ text: IDLE, wake: true, routine: false });
        this.idleNudges++;
        this.idleSince = null;
      }
    }
    const waking = this.events.some((e) => e.wake);
    if (!this.turn && !this.resetPending && this.resumePending) {
      this.resumePending = false;
      this.startTurn(true);
    } else if (!this.turn && !this.resetPending) {
      const asked = this.messages.length > 0;
      // Automatic turns are limited per owner message to bound API costs (Claude, or an OpenAI-compatible API with a
      // key), except in keep-busy mode, which the owner chose. A model without a key is free, and the owner wants it to keep at a task until it's done
      // or they say stop (12 turns cut "make 100 ammo" off again and again). It's still only woken by its own
      // jobs and reminders, never by idle nudges, so it stops once it stops starting things.
      const unlimited = this.keepBusy || !this.agent.metered;
      if (asked || (waking && (unlimited || this.autoTurns > 0))) {
        if (!asked && !unlimited) this.autoTurns--;
        this.startTurn();
      } else {
        if (waking && !this.pausedNotice) {
          // Out of automatic turns: say so once instead of going quiet. The events wait for the next message.
          this.pausedNotice = true;
          this.events = this.events.slice(-20);
          await this.game.say(
            this.agent.paid
              ? "I've paused to keep API costs in check. Send me a message to keep going."
              : this.agent.usesCli
                ? "I've paused to keep my use of the coding CLI's quota in check. Send me a message to keep going."
                : "I've stopped here. Send me a message to keep going.",
            false,
          );
        }
        await this.setStatus(poll.busy ? "Working..." : "");
      }
    }
    this.saveState();
  }

  /**
   * Switches the agent to profile `name`: the backend is built and checked (its key read), the agent's history is
   * switched (written first: a summary when the new backend can't take it), then the profile is saved as the active
   * one. Any failure keeps the old model, its history and settings, and says why. A newer request arriving while the
   * key is read replaces this one. The cursor, pending messages, spend and turn budget stay; the paid limits follow
   * the new model.
   */
  private async switchProfile(name: string) {
    this.pendingProfile = null;
    this.pendingPairing = null;
    if (!this.profiles) return;
    const failed = (error: unknown) =>
      this.note(`model: couldn't switch to ${name}, still on the previous one: ${error instanceof Error ? error.message : String(error)}`);
    let backend: Backend;
    try {
      backend = await this.profiles.prepare(name);
    } catch (error) {
      failed(error);
      return;
    }
    if (this.pendingProfile !== null || this.closed) {
      this.note(`model: ${name} was replaced by a newer request before it was switched to`);
      return;
    }
    const before = this.agent.snapshot();
    let outcome: "reused" | "summarized";
    try {
      outcome = this.agent.switchBackend(backend.api, backend.settings, backend.cli);
    } catch (error) {
      failed(error);
      return;
    }
    try {
      await this.profiles.commit(backend);
    } catch (error) {
      try {
        this.agent.restore(before);
      } catch (undo) {
        this.note(`model: the conversation file couldn't be put back (${undo instanceof Error ? undo.message : String(undo)}); the previous model goes on with it in memory`);
      }
      failed(error);
      return;
    }
    this.note(`model: now ${backend.label}${outcome === "summarized" ? " (the earlier conversation was handed over as a summary)" : ""}`);
    const warning = roomWarning(this.agent, this.profiles.settingsPath ?? "config.json");
    if (warning) this.note(warning);
    if (backend.notice) this.log(`warning: ${backend.notice}`);
    this.profiles.switched?.(backend, this.agent);
    // The status shows the spend only for paid models.
    this.lastStatus = null;
  }

  /**
   * The owner's model choice in game (`/ai model <name>`, the window's list) becomes a request at the next turn boundary
   * like the terminal's, taken once per id and acknowledged; it's never a message or event for the model. Then the
   * models are published when they changed or the mod doesn't hold them (a new pairing, a reloaded save). A failed
   * publish is tried again on the next tick (the mod returns the request until acknowledged).
   */
  private async syncModels(poll: Poll) {
    const catalog = this.profiles?.catalog?.();
    const active = this.profiles?.active?.();
    if (!catalog || active === undefined) return;
    const request = poll.model_request;
    let ack: number | undefined;
    if (request && typeof request.id === "number") {
      ack = request.id;
      if (request.id !== this.takenRequest) {
        this.takenRequest = request.id;
        // (Bound to this pairing: a re-pair before it's applied drops it.)
        if (catalog.some((p) => p.name === request.name) && typeof poll.pairing === "number") {
          this.requestProfile(request.name, poll.pairing);
          this.log(`model: ${request.name} chosen in game${this.turn ? "; switching once the current turn ends" : ""}`);
        }
      }
    }
    const payload: ModelsPayload = {
      catalog: boundCatalog(catalog, [active, this.pendingProfile ?? undefined]).map((p) => ({
        name: p.name,
        label: p.label.slice(0, 120),
        ...(p.provider ? { provider: p.provider, provider_label: (p.provider_label ?? p.provider).slice(0, 60), model: (p.model ?? p.name).slice(0, 80), model_label: (p.model_label ?? p.label).slice(0, 80) } : {}),
      })),
      ...(catalog.some((p) => p.name === active) ? { active } : {}),
      ...(this.pendingProfile ? { pending: this.pendingProfile } : {}),
    };
    const key = JSON.stringify(payload);
    if (key === this.publishedModels && poll.models_known === true && ack === undefined) return;
    try {
      await this.game.models(ack === undefined ? payload : { ...payload, ack });
      this.publishedModels = key;
      this.modelsError = "";
    } catch (error) {
      this.publishedModels = "";
      // (Said once per distinct error: it's tried again every tick.)
      const message = `model: couldn't tell the game the models: ${error instanceof Error ? error.message : String(error)}`;
      if (message !== this.modelsError) this.log(message);
      this.modelsError = message;
    }
  }

  private saveState() {
    const messages = [...(this.inFlight?.messages ?? []), ...this.messages];
    const events = [...(this.inFlight?.events ?? []), ...this.events];
    const state = JSON.stringify({
      after: this.after,
      autoTurns: this.autoTurns,
      spent: this.spent,
      keepBusy: this.keepBusy,
      name: this.name,
      world: this.worldTold,
      ...(this.ownerAskedLast ? { ownerAsked: true } : {}),
      ...(this.awaiting ? { awaiting: this.awaiting } : {}),
      ...(messages.length || events.length ? { queued: { messages, events, tick: this.lastTick } } : {}),
    } satisfies RunnerState);
    if (state === this.savedState) return;
    this.savedState = state;
    this.store?.save(JSON.parse(state));
  }

  /**
   * What main.ts's world op at connect found, so the first poll doesn't ask again: the engineer's surface, the
   * revision the op answered for, and the status (told on the first turn).
   */
  seedWorld(surface: string | undefined, rev: number | undefined, status: string | undefined) {
    this.surface = surface;
    this.worldRev = rev;
    this.worldStatus = status ?? "";
  }

  /**
   * The world op again; false when it failed. The system prompt's notes change only when the planet or brief does
   * (worldKey: the brief is static, so research and mining never touch the prompt or its cache); the tips are
   * fetched only then, and applied between turns. A new status (an empty one too) waits for the next turn.
   */
  private async fetchWorld(): Promise<boolean> {
    const w = await this.game.world().catch(() => null);
    if (!w) return false;
    const facts = factsOfWorld(w);
    if (worldKey(facts) !== worldKey(this.pendingWorld ?? undefined) && worldKey(facts) !== this.agent.worldKey) {
      const tips = await this.game.tips().catch(() => []);
      const next = { ...facts, tips: fitTips(tips) };
      if (this.turn) this.pendingWorld = next;
      else {
        this.agent.setWorld(next);
        // Newer facts than anything staged during a turn: the older ones must not be applied after them.
        this.pendingWorld = null;
      }
    } else if (this.pendingWorld && worldKey(facts) === this.agent.worldKey) {
      // Back where the prompt already is before the turn ended: nothing to apply.
      this.pendingWorld = null;
    }
    this.worldStatus = w.status ?? "";
    return true;
  }

  private stop() {
    this.abort?.abort();
    this.messages = [];
    this.events = [];
    this.inFlight = null;
    this.awaiting = null;
    this.resumePending = false;
    this.autoTurns = 0;
    this.saveState();
    void this.game.say("Stopped.", false).catch(() => {});
  }

  /** `resume`: run the cut-off turn whose input ends the conversation (once), instead of a new one. */
  private startTurn(resume = false) {
    const messages = resume ? [] : this.messages.splice(0);
    const events = resume ? [] : this.events.splice(0);
    // Saved as queued until the turn's input is in the conversation.
    if (!resume) this.inFlight = { messages, events };
    const busyNotice = resume ? null : this.busyNotice;
    if (!resume) this.busyNotice = null;
    const name = this.nameNotice && !resume ? this.name : undefined;
    if (!resume) this.nameNotice = false;
    // The world's status once per change, and on a conversation's first turn (a new chat, or a new save). It counts
    // as told once the turn's input is in the conversation; an emptied status is only noted.
    const worldNew =
      !resume && this.worldStatus !== undefined && (this.worldStatus !== this.worldTold || this.agent.history.length === 0) ? this.worldStatus : undefined;
    const world = worldNew || undefined;

    this.idleSince = null;
    const abort = new AbortController();
    this.abort = abort;
    const run = async () => {
      await this.setStatus("Thinking...");
      const parts: string[] = [];
      if (name) parts.push(`[Setting] Your name is ${name}: your owner chose it. Answer to it.`);
      if (world) parts.push(`[World] ${world}`);

      if (busyNotice) parts.push(`[Setting] ${busyNotice}`);
      else if (messages.length && !this.keepBusy && this.agent.local) parts.push(`[Setting] ${REQUESTS_ONLY}`);
      // A companion notices when its human has been at it a long time.
      const hours = Math.floor((Date.now() - this.playStart) / 3_600_000);
      if (messages.length && hours >= this.nextPlayHours) {
        this.nextPlayHours = hours + PLAY_HOURS;
        parts.push(`[Setting] Your owner has been playing for about ${hours} hours. If it fits, suggest a stretch or a drink of water, once, in a few words.`);
      }
      if (events.length) parts.push(`[Game events]\n${events.map((e) => e.text).join("\n")}`);
      // A fresh look around for requests and surprises; routine progress events carry their own results.
      if (messages.length || busyNotice || events.some((e) => !e.routine)) {
        const seen = await this.game.tool("observe", { radius: 16 }).catch(() => null);
        if (seen?.ok) parts.push(`[What you see now]\n${JSON.stringify(seen.result)}`);
      }
      // The players' messages last, the latest marked as the request to act on now: a small local model given a new
      // request above earlier job results answered the job results and lost the request.
      if (messages.length) parts.push(...currentRequest(messages, parts.length > 0));
      if (resume) this.note("resuming the turn the dropped connection cut off");
      else if (messages.length) this.log(messages.join(" / "));
      else if (busyNotice) this.log(busyNotice);
      else this.note(`woken by ${events.map((e) => e.text.split(/[:\s]/)[0]).join(", ")}`);
      // Why a job failed, so a log the owner sends shows it (the model's reply often doesn't).
      for (const e of events) if (e.text.startsWith("job_failed")) this.note(`  ${e.text.slice(0, 300)}`);
      let turnCost = 0;
      let turnSeconds = 0;
      const turnStarted = performance.now();
      // A turn woken by events that only starts the next step ("Collecting coal.") stays out of the game
      // chat: its text shows as a progress note in the chat window. Replies to the owner always show.
      let ownerSpoke = messages.length > 0;
      // A local model told only "hello" with keep-busy off isn't allowed to start work (it tends to).
      let greetedOnly =
        this.agent.local !== undefined && !this.keepBusy && !busyNotice && messages.length > 0 && messages.every(isGreeting);
      let continuing = false;
      const before = this.agent.history.length;
      const hooks: AgentHooks = {
          say: (text, progress) => {
            const quiet = progress || (!ownerSpoke && continuing);
            this.log(`${quiet ? "  ..." : "engineer:"} ${text}`);
            return this.game.say(text, quiet);
          },
          tool: async (name, input) => {
            this.note(`  tool ${name} ${JSON.stringify(input)}`);
            if (greetedOnly && (this.agent.catalog.jobNames.has(name) || name === "craft" || this.agent.catalog.cheatNames.has(name)))
              return { ok: false as const, error: "Not started: that was only a greeting or thanks, not a request. Just reply briefly." };
            if (this.agent.catalog.cheatNames.has(name) && !this.ownerAskedLast)
              return {
                ok: false as const,
                error: "Cheats only work on your owner's requests, and the latest request is from another player. Do it the normal way.",
              };
            const result = await this.game.tool(name, input);
            if (result.ok && (this.agent.catalog.jobNames.has(name) || name === "remind_me")) continuing = true;
            return result;
          },
          takeMessages: () => {
            const taken = this.messages.splice(0);
            if (taken.length) ownerSpoke = true;
            if (!taken.every(isGreeting)) greetedOnly = false;
            return taken;
          },
          cost: (amount) => {
            turnCost += amount;
            this.spent += amount;
          },
          timing: (seconds, tokens) => {
            // The first response is in: nothing to resume any more.
            this.awaiting = null;
            turnSeconds += seconds;
            this.note(tokens > 0 ? `  reply took ${seconds.toFixed(1)}s (${tokens} tokens, ${(tokens / Math.max(seconds, 0.1)).toFixed(1)}/s)` : `  first words after ${seconds.toFixed(1)}s`);
          },
        };
      const input = parts.join("\n\n");
      if (resume) {
        // Spent before the call: a resumed turn is never resumed again, whatever happens to it.
        this.awaiting = this.awaiting && { ...this.awaiting, resumed: true };
        this.saveState();
      }
      this.agent.setOwnerTurn(this.ownerAskedLast);
      const turn = resume
        ? this.agent.resume(hooks, abort.signal)
        : this.agent.run(input, hooks, abort.signal, { spoken: messages, done: events.flatMap((e) => (e.done ? [e.done] : [])) });
      try {
        // run() appends the input before its first await: from here the conversation has it, waiting for its first
        // response (resumed once after a reconnect if that never comes).
        this.inFlight = null;
        if (!resume) this.awaiting = { at: before, hash: digest(input), tick: this.lastTick };
        // run() appends the input before its first await.
        if (worldNew !== undefined && this.agent.history.length > before) this.worldTold = worldNew;
        this.saveState();
      } catch (error) {
        // The turn has started: never leave it running unwatched. Stop it and wait for it before reporting.
        this.note(`error: ${error instanceof Error ? error.message : String(error)}`);
        abort.abort();
        await turn.catch(() => {});
        throw error;
      }
      await turn.finally(() => {
        this.note(`  turn took ${((performance.now() - turnStarted) / 1000).toFixed(1)}s, ${turnSeconds.toFixed(1)}s of it waiting for the model`);
        if (turnCost > 0) this.note(`  cost about ${dollars(turnCost)} (${dollars(this.spent)} so far on this save)`);
        this.saveState();
      });
    };
    this.turn = run()
      .catch(async (error) => {
        if (abort.signal.aborted) return;
        // A coding CLI's failure text (its stderr, its error messages) stays in the app's log: the game's chat, which other
        // players read, gets a fixed message.
        if (error instanceof CliError) {
          this.log(`error: ${error.message}`);
          await this.game.say(error.chat ?? CHAT_FAILURE, false).catch(() => {});
          return;
        }
        this.note(`error: ${error instanceof Error ? error.message : String(error)}`);
        await this.game.say(friendly(error, this.agent.local?.url && redactUrl(this.agent.local.url)), false).catch(() => {});
      })
      .finally(async () => {
        this.abort = null;
        // Answered, failed or stopped: nothing to resume. Only a shutdown (a dropped connection) keeps the marker.
        if (!this.closed && this.awaiting) {
          this.awaiting = null;
          try {
            this.saveState();
          } catch {}
        }
        // A turn that ended before its input reached the conversation (a failed status write or observe, a
        // disconnect): its work goes back to the front of the queue, still saved with the cursor. Only a Stop or a
        // clear drops it (they empty inFlight themselves).
        if (this.inFlight) {
          this.messages.unshift(...this.inFlight.messages);
          this.events.unshift(...this.inFlight.events);
          this.inFlight = null;
          try {
            this.saveState();
          } catch {}
        }
        // Still the running turn until its last status write is done: nothing else starts (or shuts down) before.
        await this.setStatus("").catch(() => {});
        this.turn = null;
      });
  }

  /** The chat window's status, with the estimated spend for this save (local models are free: no spend shown). */
  private async setStatus(base: string) {
    const text = this.agent.local || this.agent.usesCli ? base : base ? `${base} · ${dollars(this.spent)}` : `${dollars(this.spent)} spent`;
    if (text === this.lastStatus) return;
    this.lastStatus = text;
    await this.game.status(text);
  }
}
