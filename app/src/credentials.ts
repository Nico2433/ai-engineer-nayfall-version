// Credentials (API keys and the RCON password) kept out of config.json: in the OS credential store (Bun.secrets:
// Secret Service on Linux, macOS Keychain, Windows Credential Manager), else an environment variable, else a private
// credentials.json (owner-only on Linux and macOS, not encrypted). Nothing here ever logs or throws a value.
import { closeSync, fsyncSync, openSync, readFileSync, renameSync, unlinkSync, writeSync } from "node:fs";
import { dirname, join } from "node:path";

/** One credential per backend, plus the helper's copy of the RCON password (Factorio's config.ini is left alone). */
export type Slot = "anthropic" | "openai" | "local" | "rcon";
export const SLOTS: Slot[] = ["anthropic", "openai", "local", "rcon"];

/** Environment variables. They only apply to the endpoint the settings bind them to (config.ts). */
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
const HELPER = `
const r = JSON.parse(await Bun.stdin.text());
const o = { service: r.service, name: r.name };
try {
  const v = r.op === "get" ? await Bun.secrets.get(o)
    : r.op === "set" ? await Bun.secrets.set({ ...o, value: r.value })
    : r.op === "delete" ? await Bun.secrets.delete(o)
    : "pong";
  process.stdout.write(JSON.stringify({ ok: true, v: v ?? null }));
} catch (e) {
  process.stdout.write(JSON.stringify({ ok: false, e: String(e && e.message ? e.message : e) }));
}`;

/** One operation in a child of this same executable (`BUN_BE_BUN` makes a compiled app run as bun). Killed on abort. */
export async function storeHelper(request: { op: "get" | "set" | "delete" | "ping"; service: string; name: string; value?: string }, signal?: AbortSignal) {
  if (signal?.aborted) throw new Error("cancelled");
  const proc = Bun.spawn([process.execPath, "-e", HELPER], {
    env: { ...process.env, BUN_BE_BUN: "1" },
    stdin: "pipe",
    stdout: "pipe",
    stderr: "ignore",
  });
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
 * A credential's name in the store: per install (`appId`), backend and endpoint, so two installs or two servers never
 * share a key, and a changed URL never gets the old URL's key.
 */
export function credentialName(appId: string, slot: Slot, endpoint: string): string {
  return `${appId}/${slot}/${endpoint}`;
}

export type WriteOptions = { rename?: (from: string, to: string) => void; platform?: NodeJS.Platform };

/**
 * Writes a file only its owner can read (on Linux and macOS): an exclusive 0600 temp file, flushed to disk, renamed
 * over the target, then the folder flushed. The temp file is removed when anything fails.
 */
export function writePrivate(path: string, text: string, options: WriteOptions = {}) {
  const tmp = `${path}.${process.pid}.${crypto.randomUUID()}.tmp`;
  let fd: number | undefined = openSync(tmp, "wx", 0o600);
  try {
    writeSync(fd, text);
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
    throw error;
  }
  if ((options.platform ?? process.platform) !== "win32") {
    const dir = openSync(dirname(path), "r");
    try {
      fsyncSync(dir);
    } finally {
      closeSync(dir);
    }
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
  /** `previous`: what the store held before (null: nothing), to undo the write. */
  | { result: "stored"; previous: string | null }
  | { result: "unavailable"; error: string }
  /** The store already holds another value under that name (only when not overwriting). */
  | { result: "conflict" }
  /** The store took the value but gave back something else. Its previous value, to undo. */
  | { result: "mismatch"; previous: string | null };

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
    this.write = { rename: options.rename, platform: options.platform };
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

  async storeGet(name: string): Promise<string | null> {
    return this.op((signal) => this.store.get(name, signal));
  }

  /**
   * The OS store, then (when `env`) the slot's variable, then credentials.json. A store or file error is reported, not
   * taken as "none"; a store value that differs from the file's is a conflict.
   */
  async resolve(appId: string, slot: Slot, endpoint: string, options: { env: boolean }): Promise<Resolved> {
    const name = credentialName(appId, slot, endpoint);
    let stored: string | null = null;
    let storeError: string | undefined;
    try {
      stored = await this.storeGet(name);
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

  /** Stores a value and reads it back. Without `overwrite`, a different value already there is a conflict. */
  async put(appId: string, slot: Slot, endpoint: string, value: string, options: { overwrite: boolean }): Promise<PutResult> {
    if (!value) throw new Error(`Refusing to store an empty ${LABELS[slot]}`);
    const name = credentialName(appId, slot, endpoint);
    let previous: string | null;
    try {
      previous = await this.storeGet(name);
    } catch (error) {
      return { result: "unavailable", error: reason(error) };
    }
    if (previous === value) return { result: "stored", previous };
    if (previous && !options.overwrite) return { result: "conflict" };
    try {
      await this.op((signal) => this.store.set(name, value, signal));
      return (await this.storeGet(name)) === value ? { result: "stored", previous } : { result: "mismatch", previous };
    } catch (error) {
      // A write that failed or timed out may or may not have landed: report it, never retry it.
      return { result: "unavailable", error: reason(error) };
    }
  }

  /** Puts back what the store held before a write (null: nothing). Returns the error, if it couldn't. */
  async restore(name: string, previous: string | null): Promise<string | undefined> {
    try {
      if (previous) await this.op((signal) => this.store.set(name, previous, signal));
      else await this.op((signal) => this.store.delete(name, signal));
    } catch (error) {
      return reason(error);
    }
  }

  /** Removes a credential from the store and credentials.json. Returns what went wrong, if anything. */
  async remove(appId: string, slot: Slot, endpoint: string): Promise<string | undefined> {
    const name = credentialName(appId, slot, endpoint);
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
   * The private fallback, credentials.json. Without `overwrite`, a different value already there is a conflict.
   * Returns what was there before (to undo), flushed to disk before returning.
   */
  putFile(name: string, value: string, options: { overwrite: boolean }): { result: "stored"; previous: string | undefined } | { result: "conflict" } {
    const all = this.readFile();
    const previous = all[name];
    if (previous === value) return { result: "stored", previous };
    if (previous !== undefined && !options.overwrite) return { result: "conflict" };
    all[name] = value;
    this.writeFile(all);
    return { result: "stored", previous };
  }

  /** Puts back a credentials.json entry (undefined: none). */
  restoreFile(name: string, previous: string | undefined) {
    const all = this.readFile();
    if (previous === undefined) delete all[name];
    else all[name] = previous;
    this.writeFile(all);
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
