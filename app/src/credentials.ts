// Credentials (API keys and the RCON password) kept out of config.json: in the OS credential store (Bun.secrets:
// Secret Service on Linux, macOS Keychain, Windows Credential Manager), else an environment variable, else a private
// credentials.json (owner-only, not encrypted) with a warning. Nothing here ever logs a value.
import { existsSync, readFileSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** One credential per backend, plus the helper's copy of the RCON password (Factorio's config.ini is left alone). */
export type Slot = "anthropic" | "openai" | "local" | "rcon";
export const SLOTS: Slot[] = ["anthropic", "openai", "local", "rcon"];

/** Environment variables, read after the OS store and before credentials.json. */
export const ENV_VARS: Record<Slot, string> = {
  anthropic: "AI_ENGINEER_ANTHROPIC_API_KEY",
  openai: "AI_ENGINEER_OPENAI_API_KEY",
  local: "AI_ENGINEER_LOCAL_API_KEY",
  rcon: "AI_ENGINEER_RCON_PASSWORD",
};

export const LABELS: Record<Slot, string> = {
  anthropic: "Anthropic API key",
  openai: "OpenAI-compatible API key",
  local: "local model server's API key",
  rcon: "RCON password",
};

/**
 * The OS store's operations. `get` returns null for a missing credential; any failure (no Secret Service, a locked
 * collection) throws, and must never be read as "no key".
 */
export interface SecretStore {
  get(name: string): Promise<string | null>;
  set(name: string, value: string): Promise<void>;
  delete(name: string): Promise<boolean>;
}

export const SERVICE = "ai-engineer";

/** The real store. Tests inject their own and never reach this. */
export function osStore(service = SERVICE): SecretStore {
  return {
    get: (name) => Bun.secrets.get({ service, name }),
    // An empty value would delete the credential instead: callers never pass one.
    set: (name, value) => Bun.secrets.set({ service, name, value }),
    delete: (name) => Bun.secrets.delete({ service, name }),
  };
}

/**
 * A credential's name in the store: per install (`appId`), backend and endpoint, so two installs or two servers never
 * share a key, and a changed URL never gets the old URL's key.
 */
export function credentialName(appId: string, slot: Slot, endpoint: string): string {
  return `${appId}/${slot}/${endpoint}`;
}

/** Writes a file only its owner can read: an exclusive 0600 temp file, then a rename over the target. */
export function writePrivate(path: string, text: string, rename: (from: string, to: string) => void = renameSync) {
  const tmp = `${path}.${process.pid}.${crypto.randomUUID()}.tmp`;
  writeFileSync(tmp, text, { mode: 0o600, flag: "wx" });
  try {
    rename(tmp, path);
  } catch (error) {
    try {
      unlinkSync(tmp);
    } catch {}
    throw error;
  }
}

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));

export type Resolved = { value?: string; from?: "store" | "env" | "file"; /** Why the OS store couldn't be read. */ storeError?: string };
export type PutResult =
  | { result: "stored" }
  | { result: "unavailable"; error: string }
  /** The store already holds another value under that name (only when not overwriting). */
  | { result: "conflict" }
  /** The store accepted the value but gave back something else. */
  | { result: "mismatch" };

export type Env = Record<string, string | undefined>;

export class Credentials {
  readonly file: string;
  private readonly store: SecretStore;
  private readonly env: Env;
  private readonly rename?: (from: string, to: string) => void;

  constructor(options: { store: SecretStore; dir: string; env?: Env; rename?: (from: string, to: string) => void }) {
    this.store = options.store;
    this.file = join(options.dir, "credentials.json");
    this.env = options.env ?? process.env;
    this.rename = options.rename;
  }

  /** The OS store, then the environment, then credentials.json. A store error is reported, not taken as "none". */
  async resolve(appId: string, slot: Slot, endpoint: string): Promise<Resolved> {
    const name = credentialName(appId, slot, endpoint);
    let storeError: string | undefined;
    try {
      const value = await this.store.get(name);
      if (value) return { value, from: "store" };
    } catch (error) {
      storeError = reason(error);
    }
    const env = this.fromEnv(slot);
    if (env) return { value: env, from: "env", storeError };
    const file = this.readFile()[name];
    if (file) return { value: file, from: "file", storeError };
    return { storeError };
  }

  fromEnv(slot: Slot): string | undefined {
    return this.env[ENV_VARS[slot]] || undefined;
  }

  /** Stores a value and reads it back. Without `overwrite`, a different value already there is a conflict. */
  async put(appId: string, slot: Slot, endpoint: string, value: string, options: { overwrite: boolean }): Promise<PutResult> {
    if (!value) throw new Error(`Refusing to store an empty ${LABELS[slot]}`);
    const name = credentialName(appId, slot, endpoint);
    try {
      const existing = await this.store.get(name);
      if (existing === value) return { result: "stored" };
      if (existing && !options.overwrite) return { result: "conflict" };
      await this.store.set(name, value);
      return (await this.store.get(name)) === value ? { result: "stored" } : { result: "mismatch" };
    } catch (error) {
      return { result: "unavailable", error: reason(error) };
    }
  }

  /** Removes a credential from the store and credentials.json. Returns the store's error, if it couldn't be reached. */
  async remove(appId: string, slot: Slot, endpoint: string): Promise<string | undefined> {
    const name = credentialName(appId, slot, endpoint);
    this.dropFile(name);
    try {
      await this.store.delete(name);
    } catch (error) {
      return reason(error);
    }
  }

  /** The private fallback: credentials.json, owner-only, not encrypted. */
  putFile(appId: string, slot: Slot, endpoint: string, value: string) {
    const all = this.readFile();
    all[credentialName(appId, slot, endpoint)] = value;
    this.writeFile(all);
  }

  dropFile(name: string) {
    const all = this.readFile();
    if (!(name in all)) return;
    delete all[name];
    this.writeFile(all);
  }

  private readFile(): Record<string, string> {
    if (!existsSync(this.file)) return {};
    try {
      const all = JSON.parse(readFileSync(this.file, "utf8"));
      return all && typeof all === "object" ? (all as Record<string, string>) : {};
    } catch {
      return {};
    }
  }

  private writeFile(all: Record<string, string>) {
    if (Object.keys(all).length === 0 && existsSync(this.file)) {
      unlinkSync(this.file);
      return;
    }
    writePrivate(this.file, JSON.stringify(all, null, 2), this.rename);
  }
}
