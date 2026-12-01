import { test, expect } from "bun:test";
import { chmodSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Credentials, credentialName, storeHelper, writePrivate, type SecretStore } from "../src/credentials";
import { MemoryStore } from "./fakes";

const KEY = "sk-ant-secret-value-0123456789";
const posix = process.platform !== "win32";

function setup(env: Record<string, string> = {}, store: SecretStore = new MemoryStore(), timeoutMs?: number) {
  const dir = mkdtempSync(join(tmpdir(), "aie-creds-"));
  const creds = new Credentials({ store, dir, env, timeoutMs });
  return { dir, store: store as MemoryStore, creds, done: () => rmSync(dir, { recursive: true, force: true }) };
}

test("a stored credential reads back; a missing one is none, not an error", async () => {
  const { store, creds, done } = setup();
  expect(await creds.put("app", "anthropic", "api", KEY, { overwrite: false })).toEqual({ result: "stored", previous: null });
  expect(store.values.get(credentialName("app", "anthropic", "api"))).toBe(KEY);
  expect(await creds.resolve("app", "anthropic", "api", { env: true })).toEqual({ value: KEY, from: "store", fileError: undefined });
  expect(await creds.resolve("app", "openai", "https://api.openai.com/v1", { env: true })).toEqual({});
  done();
});

test("two installs and two endpoints never share a key", async () => {
  const { creds, done } = setup();
  await creds.put("one", "local", "http://a:8080", "key-a", { overwrite: false });
  await creds.put("one", "local", "http://b:8080", "key-b", { overwrite: false });
  expect((await creds.resolve("one", "local", "http://a:8080", { env: true })).value).toBe("key-a");
  expect((await creds.resolve("one", "local", "http://b:8080", { env: true })).value).toBe("key-b");
  expect((await creds.resolve("two", "local", "http://a:8080", { env: true })).value).toBeUndefined();
  expect((await creds.resolve("one", "local", "http://a:9090", { env: true })).value).toBeUndefined();
  done();
});

test("order: OS store, then the environment (when allowed), then credentials.json", async () => {
  const { store, creds, done } = setup({ AI_ENGINEER_OPENAI_API_KEY: "from-env" });
  const name = credentialName("app", "openai", "u");
  creds.putFile(name, "from-file", { overwrite: false });
  expect((await creds.resolve("app", "openai", "u", { env: true })).value).toBe("from-env");
  expect(await creds.resolve("app", "openai", "u", { env: false })).toEqual({ value: "from-file", from: "file", storeError: undefined });
  store.values.set(name, "from-file");
  expect((await creds.resolve("app", "openai", "u", { env: true })).from).toBe("store");
  done();
});

test("a store that disagrees with credentials.json is a conflict, not the store's value", async () => {
  const { store, creds, done } = setup();
  const name = credentialName("app", "local", "u");
  creds.putFile(name, "newer-in-file", { overwrite: false });
  store.values.set(name, "stale-in-store");
  expect(await creds.resolve("app", "local", "u", { env: true })).toEqual({ conflict: true });
  done();
});

test("credentials.json: a different value is a conflict, and only a missing file is empty", async () => {
  const { creds, done } = setup();
  expect(creds.putFile("n", "one", { overwrite: false })).toEqual({ result: "stored", previous: undefined });
  expect(creds.putFile("n", "two", { overwrite: false })).toEqual({ result: "conflict" });
  expect(creds.putFile("n", "two", { overwrite: true })).toEqual({ result: "stored", previous: "one" });
  if (posix) expect(statSync(creds.file).mode & 0o777).toBe(0o600);
  writeFileSync(creds.file, "{not json");
  expect(() => creds.readFile()).toThrow("isn't valid JSON");
  expect(() => creds.putFile("n", "x", { overwrite: true })).toThrow("isn't valid JSON");
  expect(readFileSync(creds.file, "utf8")).toBe("{not json");
  writeFileSync(creds.file, JSON.stringify({ n: 5 }));
  expect(() => creds.readFile()).toThrow("isn't a list");
  expect((await creds.resolve("app", "local", "u", { env: false })).fileError).toContain("isn't a list");
  if (posix && process.getuid?.() !== 0) {
    writeFileSync(creds.file, "{}");
    chmodSync(creds.file, 0);
    expect(() => creds.readFile()).toThrow("can't be read");
    chmodSync(creds.file, 0o600);
  }
  rmSync(creds.file);
  expect(creds.readFile()).toEqual({});
  done();
});

test("a throwing store is reported, and falls through to env and file", async () => {
  const { store, creds, done } = setup({ AI_ENGINEER_RCON_PASSWORD: "env-pass" });
  store.fail = "Secret Service is locked";
  expect(await creds.resolve("app", "rcon", "h:1", { env: true })).toEqual({ value: "env-pass", from: "env", storeError: "Secret Service is locked", fileError: undefined });
  const put = await creds.put("app", "anthropic", "api", KEY, { overwrite: true });
  expect(put).toEqual({ result: "unavailable", error: "Secret Service is locked" });
  done();
});

test("conflicts and read-back mismatches are reported, with what to undo", async () => {
  const { store, creds, done } = setup();
  await creds.put("app", "anthropic", "api", "old-key", { overwrite: false });
  expect(await creds.put("app", "anthropic", "api", KEY, { overwrite: false })).toEqual({ result: "conflict" });
  expect(await creds.put("app", "anthropic", "api", KEY, { overwrite: true })).toEqual({ result: "stored", previous: "old-key" });
  store.mangle = true;
  expect(await creds.put("app", "openai", "u", "other", { overwrite: true })).toEqual({ result: "mismatch", previous: null });
  done();
});

test("a store that never answers is bounded: reported, then not called again, and writes never retried", async () => {
  const calls: string[] = [];
  const hang: SecretStore = {
    get: (name) => (calls.push(`get ${name}`), new Promise(() => {})),
    set: (name) => (calls.push(`set ${name}`), new Promise(() => {})),
    delete: (name) => (calls.push(`delete ${name}`), new Promise(() => {})),
  };
  const { creds, done } = setup({ AI_ENGINEER_LOCAL_API_KEY: "env-key" }, hang, 50);
  const started = performance.now();
  const found = await creds.resolve("app", "local", "u", { env: true });
  expect(found.value).toBe("env-key");
  expect(found.storeError).toContain("didn't answer");
  expect((await creds.put("app", "local", "u", "k", { overwrite: true })).result).toBe("unavailable");
  expect(await creds.remove("app", "local", "u")).toContain("didn't answer");
  expect(performance.now() - started).toBeLessThan(5000);
  expect(calls).toEqual(["get app/local/u"]);
  done();
});

test("a write that times out isn't retried and nothing reads the store after it", async () => {
  const calls: string[] = [];
  const store: SecretStore = {
    get: async (name) => (calls.push(`get ${name}`), null),
    set: (name, _value, signal) =>
      new Promise((resolve) => {
        calls.push(`set ${name}`);
        // A late write would land here; the abort is the real store's kill.
        signal?.addEventListener("abort", () => calls.push("aborted"));
        void resolve;
      }),
    delete: async () => true,
  };
  const { creds, done } = setup({}, store, 50);
  expect((await creds.put("app", "local", "u", "k", { overwrite: true })).result).toBe("unavailable");
  expect(await creds.restore("app/local/u", null)).toContain("didn't answer");
  expect(calls).toEqual(["get app/local/u", "set app/local/u", "aborted"]);
  done();
});

test("the store helper runs in a child of this executable", async () => {
  // "ping" touches no keyring: it only checks the child process round trip.
  expect(await storeHelper({ op: "ping", service: "test", name: "none" })).toBe("pong");
  const aborted = new AbortController();
  aborted.abort();
  await expect(storeHelper({ op: "ping", service: "test", name: "none" }, aborted.signal)).rejects.toThrow("cancelled");
});

test("writePrivate leaves the target alone and no temp file when the rename fails", () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-creds-"));
  const path = join(dir, "x.json");
  writePrivate(path, "one");
  if (posix) expect(statSync(path).mode & 0o777).toBe(0o600);
  expect(() =>
    writePrivate(path, "two", {
      rename: () => {
        throw new Error("rename failed");
      },
    }),
  ).toThrow("rename failed");
  expect(readFileSync(path, "utf8")).toBe("one");
  expect(readdirSync(dir)).toEqual(["x.json"]);
  expect(existsSync(path)).toBe(true);
  rmSync(dir, { recursive: true, force: true });
});
