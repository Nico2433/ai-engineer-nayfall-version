// Credentials (API keys and the RCON password) kept out of config.json: in the OS credential store (Bun.secrets:
// Secret Service on Linux, macOS Keychain, Windows Credential Manager), else an environment variable, else a private
// credentials.json (owner-only on Linux and macOS, not encrypted). Nothing here ever logs or throws a value.
import { closeSync, fsyncSync, openSync, readFileSync, renameSync, unlinkSync, writeSync } from "node:fs";
import { dirname, join } from "node:path";

/** One credential per backend, plus the helper's copy of the RCON password (Factorio's config.ini is left alone). */
export type Slot = "anthropic" | "openai" | "local" | "rcon";
export const SLOTS: Slot[] = ["anthropic", "openai", "local", "rcon"];

/** Environment variables. They only apply to the endpoint the settings authorize them for (config.ts). */
export const ENV_VARS: Record<Slot, string> = {
  anthropic: "AI_ENGINEER_ANTHROPIC_API_KEY",
  openai: "AI_ENGINEER_OPENAI_API_KEY",
  local: "AI_ENGINEER_LOCAL_API_KEY",
  rcon: "AI_ENGINEER_RCON_PASSWORD",
};
/** Set to 1 to never touch the OS credential store (no Secret Service, or a keyring that would prompt). */
export const NO_KEYRING = "AI_ENGINEER_NO_KEYRING";

export const LABELS: Record<Slot, string> = {
  anthropic: "Anthropic API key",
  openai: "OpenAI-compatible API key",
  local: "local model server's API key",
  rcon: "RCON password",
};

/**
 * The OS store's operations. `get` returns null for a missing credential; any failure (no Secret Service, a locked
 * collection) throws, and must never be read as "no key". An aborted call must not write afterwards.
 */
export interface SecretStore {
  get(name: string, signal?: AbortSignal): Promise<string | null>;
  set(name: string, value: string, signal?: AbortSignal): Promise<void>;
  delete(name: string, signal?: AbortSignal): Promise<boolean>;
}

export const SERVICE = "ai-engineer";
/** How long one store operation may take (a locked keyring can sit on an unlock prompt). */
export const STORE_TIMEOUT_MS = 10_000;

// Runs in a child process: Bun.secrets blocks its thread on Linux (libsecret) with no way to cancel, and a locked
// collection can wait on an unlock prompt. The request (and any value) goes over stdin, never the command line.
// "ping" touches no store: it answers with the names (never the values) of the variables the child got.
const HELPER = `
const r = JSON.parse(await Bun.stdin.text());
const o = { service: r.service, name: r.name };
try {
  const v = r.op === "get" ? await Bun.secrets.get(o)
    : r.op === "set" ? await Bun.secrets.set({ ...o, value: r.value })
    : r.op === "delete" ? await Bun.secrets.delete(o)
    : Object.keys(process.env).sort();
  process.stdout.write(JSON.stringify({ ok: true, v: v ?? null }));
} catch (e) {
  process.stdout.write(JSON.stringify({ ok: false, e: String(e && e.message ? e.message : e) }));
}`;

/** What the OS credential service needs to be found (D-Bus, the user's profile, the display for an unlock prompt). */
const HELPER_ENV = [
  "PATH",
  "HOME",
  "USER",
  "LOGNAME",
  "DBUS_SESSION_BUS_ADDRESS",
  "XDG_RUNTIME_DIR",
  "DISPLAY",
  "WAYLAND_DISPLAY",
  "USERPROFILE",
  "APPDATA",
  "LOCALAPPDATA",
  "SystemRoot",
  "TEMP",
  "TMP",
];

/** The child's environment: only `HELPER_ENV`, never the app's keys or other settings. */
export function helperEnv(env: Record<string, string | undefined> = process.env): Record<string, string> {
  const out: Record<string, string> = { BUN_BE_BUN: "1" };
  for (const key of HELPER_ENV) {
    const value = env[key];
    if (value !== undefined) out[key] = value;
  }
  return out;
}

/** One operation in a child of this same executable (`BUN_BE_BUN` makes a compiled app run as bun). Killed on abort. */
export async function storeHelper(request: { op: "get" | "set" | "delete" | "ping"; service: string; name: string; value?: string }, signal?: AbortSignal) {
  if (signal?.aborted) throw new Error("cancelled");
  const proc = Bun.spawn([process.execPath, "-e", HELPER], { env: helperEnv(), stdin: "pipe", stdout: "pipe", stderr: "ignore" });
  const kill = () => proc.kill(9);
  signal?.addEventListener("abort", kill, { once: true });
  try {
    proc.stdin.write(JSON.stringify(request));
    await proc.stdin.end();
    const out = await new Response(proc.stdout).text();
    // Awaited so a killed write can't land after this returns.
    await proc.exited;
    if (signal?.aborted) throw new Error("cancelled");
    let reply: { ok: boolean; v?: unknown; e?: string };
    try {
      reply = JSON.parse(out);
    } catch {
      throw new Error(`the credential store helper failed (exit ${proc.exitCode})`);
    }
    if (!reply.ok) throw new Error(reply.e ?? "the credential store failed");
    return reply.v;
  } finally {
    signal?.removeEventListener("abort", kill);
  }
}

/** The real store, one child process per operation. Tests inject their own and never reach this. */
export function osStore(service = SERVICE): SecretStore {
  return {
    get: async (name, signal) => {
      const v = await storeHelper({ op: "get", service, name }, signal);
      return typeof v === "string" ? v : null;
    },
    // An empty value would delete the credential instead: callers never pass one.
    set: async (name, value, signal) => void (await storeHelper({ op: "set", service, name, value }, signal)),
    delete: async (name, signal) => (await storeHelper({ op: "delete", service, name }, signal)) === true,
  };
}

/** The store when it's turned off (`AI_ENGINEER_NO_KEYRING=1`): every operation fails as unavailable. */
export const noStore: SecretStore = {
  get: async () => {
    throw new Error(`turned off with ${NO_KEYRING}`);
  },
  set: async () => {
    throw new Error(`turned off with ${NO_KEYRING}`);
  },
  delete: async () => {
    throw new Error(`turned off with ${NO_KEYRING}`);
  },
};

/**
 * A credential's name in the store: per install (`appId`), backend, endpoint and generation (`id`). Every write uses
 * a fresh generation, so a name only ever holds one value: a write that timed out (and may have landed) never
 * overwrites a credential in use, and the settings switch to a new one only once it's verified.
 */
export function credentialName(appId: string, slot: Slot, endpoint: string, id?: string): string {
  return `${appId}/${slot}/${endpoint}${id ? `#${id}` : ""}`;
}

/** A fresh generation id. */
export const newGeneration = () => crypto.randomUUID();

export type WriteOptions = {
  /** For tests: replace the rename that puts the file in place, and the folder flush after it. */
  rename?: (from: string, to: string) => void;
  syncDir?: (dir: string) => void;
  platform?: NodeJS.Platform;
};

function syncDir(dir: string) {
  const fd = openSync(dir, "r");
  try {
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
}

/** A private file write that failed. `renamed`: the new file is in place, only its durability is uncertain. */
export class WriteError extends Error {
  constructor(
    message: string,
    readonly renamed: boolean,
  ) {
    super(message);
    this.name = "WriteError";
  }
}

/**
 * Writes a file only its owner can read (on Linux and macOS): an exclusive 0600 temp file, flushed to disk, renamed
 * over the target, then the folder flushed. Before the rename nothing changed (the temp file is removed); a failure
 * after it (`renamed`) means the new file is there but may not survive a crash.
 */
export function writePrivate(path: string, text: string, options: WriteOptions = {}) {
  const tmp = `${path}.${process.pid}.${crypto.randomUUID()}.tmp`;
  let fd: number | undefined;
  try {
    fd = openSync(tmp, "wx", 0o600);
    const bytes = Buffer.from(text, "utf8");
    let done = 0;
    while (done < bytes.length) done += writeSync(fd, bytes, done, bytes.length - done);
    fsyncSync(fd);
    closeSync(fd);
    fd = undefined;
    (options.rename ?? renameSync)(tmp, path);
  } catch (error) {
    if (fd !== undefined)
      try {
        closeSync(fd);
      } catch {}
    try {
      unlinkSync(tmp);
    } catch {}
    throw new WriteError(reason(error), false);
  }
  if ((options.platform ?? process.platform) === "win32") return;
  try {
    (options.syncDir ?? syncDir)(dirname(path));
  } catch (error) {
    throw new WriteError(`${reason(error)} (after the file was replaced)`, true);
  }
}

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));

export type Resolved = {
  value?: string;
  from?: "store" | "env" | "file";
  /** Why the OS store couldn't be read. */
  storeError?: string;
  /** Why credentials.json couldn't be read. */
  fileError?: string;
  /** The store and credentials.json hold different values: neither is used. */
  conflict?: boolean;
};
export type PutResult =
  /** `existed`: the name already held this value before (so it isn't this write's to undo). */
  | { result: "stored"; existed: boolean }
  | { result: "unavailable"; error: string }
  /** Something else is already stored under that name. */
  | { result: "conflict" }
  /** The store took the value but gave back something else. */
  | { result: "mismatch" };

export type Env = Record<string, string | undefined>;

export class Credentials {
  readonly file: string;
  private readonly store: SecretStore;
  private readonly env: Env;
  private readonly timeoutMs: number;
  private readonly write: WriteOptions;
  /** Set once an operation timed out or failed: later ones fail at once, and nothing is retried blindly. */
  private down: string | null = null;

  constructor(options: { store: SecretStore; dir: string; env?: Env; timeoutMs?: number } & WriteOptions) {
    this.store = options.store;
    this.file = join(options.dir, "credentials.json");
    this.env = options.env ?? process.env;
    this.timeoutMs = options.timeoutMs ?? STORE_TIMEOUT_MS;
    this.write = { rename: options.rename, syncDir: options.syncDir, platform: options.platform };
  }

  /** One store call, bounded: past the timeout it's aborted and its late result discarded. */
  private async op<T>(run: (signal: AbortSignal) => Promise<T>): Promise<T> {
    if (this.down) throw new Error(this.down);
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let timedOut = false;
    const call = run(controller.signal);
    const late = call.catch(() => {});
    const timeout = new Promise<never>((_, reject) => {
      timer = setTimeout(() => {
        timedOut = true;
        reject(new Error(`the credential store didn't answer within ${Math.round(this.timeoutMs / 1000)} s`));
      }, this.timeoutMs);
    });
    try {
      return await Promise.race([call, timeout]);
    } catch (error) {
      this.down = reason(error);
      if (timedOut) {
        controller.abort();
        // The real store kills its child on abort; let it be gone before anything else runs.
        await Promise.race([late, Bun.sleep(1000)]);
      }
      throw error;
    } finally {
      clearTimeout(timer);
    }
  }

  get unavailable(): string | null {
    return this.down;
  }

  /**
   * The OS store, then (when `env`) the slot's variable, then credentials.json. A store or file error is reported, not
   * taken as "none"; a store value that differs from the file's is a conflict.
   */
  async resolve(name: string, slot: Slot, options: { env: boolean }): Promise<Resolved> {
    let stored: string | null = null;
    let storeError: string | undefined;
    try {
      stored = await this.op((signal) => this.store.get(name, signal));
    } catch (error) {
      storeError = reason(error);
    }
    let file: string | undefined;
    let fileError: string | undefined;
    try {
      file = this.readFile()[name];
    } catch (error) {
      fileError = reason(error);
    }
    if (stored) {
      if (file !== undefined && file !== stored) return { conflict: true };
      return { value: stored, from: "store", fileError };
    }
    const env = options.env ? this.fromEnv(slot) : undefined;
    if (env) return { value: env, from: "env", storeError, fileError };
    if (file) return { value: file, from: "file", storeError };
    return { storeError, fileError };
  }

  fromEnv(slot: Slot): string | undefined {
    return this.env[ENV_VARS[slot]] || undefined;
  }

  /** Stores a value under a name (a fresh generation, or the same value again) and reads it back. */
  async put(name: string, value: string): Promise<PutResult> {
    if (!value) throw new Error("Refusing to store an empty credential");
    let existing: string | null;
    try {
      existing = await this.op((signal) => this.store.get(name, signal));
    } catch (error) {
      return { result: "unavailable", error: reason(error) };
    }
    if (existing === value) return { result: "stored", existed: true };
    if (existing) return { result: "conflict" };
    try {
      await this.op((signal) => this.store.set(name, value, signal));
      return (await this.op((signal) => this.store.get(name, signal))) === value ? { result: "stored", existed: false } : { result: "mismatch" };
    } catch (error) {
      // A write that failed or timed out may or may not have landed: reported, never retried. Its name is a fresh
      // generation nothing refers to yet.
      return { result: "unavailable", error: reason(error) };
    }
  }

  /** Removes a name from the store and credentials.json. Returns what went wrong, if anything. */
  async remove(name: string): Promise<string | undefined> {
    const errors: string[] = [];
    try {
      this.dropFile(name);
    } catch (error) {
      errors.push(reason(error));
    }
    try {
      await this.op((signal) => this.store.delete(name, signal));
    } catch (error) {
      errors.push(reason(error));
    }
    return errors.length ? errors.join("; ") : undefined;
  }

  /**
   * The private fallback, credentials.json; a different value already under that name is a conflict. Flushed to
   * disk before returning (a WriteError with `renamed` means it's there but maybe not durable).
   */
  putFile(name: string, value: string): "stored" | "existed" | "conflict" {
    const all = this.readFile();
    if (all[name] === value) return "existed";
    if (all[name] !== undefined) return "conflict";
    all[name] = value;
    this.writeFile(all);
    return "stored";
  }

  dropFile(name: string) {
    const all = this.readFile();
    if (!(name in all)) return;
    delete all[name];
    this.writeFile(all);
  }

  /** credentials.json's entries. Only a missing file is empty: unreadable or malformed throws. */
  readFile(): Record<string, string> {
    let text: string;
    try {
      text = readFileSync(this.file, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") return {};
      throw new Error(`${this.file} can't be read (${(error as NodeJS.ErrnoException).code ?? "error"})`);
    }
    let all: unknown;
    try {
      all = JSON.parse(text);
    } catch {
      throw new Error(`${this.file} isn't valid JSON`);
    }
    if (!all || typeof all !== "object" || Array.isArray(all) || Object.values(all).some((v) => typeof v !== "string"))
      throw new Error(`${this.file} isn't a list of credentials`);
    return all as Record<string, string>;
  }

  private writeFile(all: Record<string, string>) {
    if (Object.keys(all).length === 0) {
      try {
        unlinkSync(this.file);
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
      }
      return;
    }
    writePrivate(this.file, JSON.stringify(all, null, 2), this.write);
  }
}
