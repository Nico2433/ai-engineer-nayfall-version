import { test, expect } from "bun:test";
import { chmodSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Credentials, credentialName, helperEnv, newGeneration, storeHelper, writePrivate, WriteError, type SecretStore } from "../src/credentials";
import { MemoryStore } from "./fakes";

const KEY = "sk-ant-secret-value-0123456789";
const posix = process.platform !== "win32";

function setup(env: Record<string, string> = {}, store: SecretStore = new MemoryStore(), timeoutMs?: number) {
  const dir = mkdtempSync(join(tmpdir(), "aie-creds-"));
  const creds = new Credentials({ store, dir, env, timeoutMs });
  return { dir, store: store as MemoryStore, creds, done: () => rmSync(dir, { recursive: true, force: true }) };
}

test("names are per install, backend, endpoint and generation", () => {
  expect(credentialName("app", "local", "http://a:1")).toBe("app/local/http://a:1");
  expect(credentialName("app", "local", "http://a:1", "g1")).toBe("app/local/http://a:1#g1");
  expect(newGeneration()).not.toBe(newGeneration());
  // A full UUID: collisions aren't a practical concern.
  expect(newGeneration()).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
});

test("a stored credential reads back; a missing one is none, not an error", async () => {
  const { store, creds, done } = setup();
  expect(await creds.put("n", KEY)).toEqual({ result: "stored", existed: false });
  expect(store.values.get("n")).toBe(KEY);
  // The same value again is fine (an earlier attempt may have half-landed); another value under the name isn't.
  expect(await creds.put("n", KEY)).toEqual({ result: "stored", existed: true });
  expect(await creds.put("n", "other")).toEqual({ result: "conflict" });
  expect(await creds.resolve("n", "anthropic", { env: true })).toEqual({ value: KEY, from: "store", fileError: undefined });
  expect(await creds.resolve("missing", "openai", { env: true })).toEqual({});
  done();
});

test("order: OS store, then the environment (when allowed), then credentials.json", async () => {
  const { store, creds, done } = setup({ AI_ENGINEER_OPENAI_API_KEY: "from-env" });
  creds.putFile("n", "from-file");
  expect((await creds.resolve("n", "openai", { env: true })).value).toBe("from-env");
  expect(await creds.resolve("n", "openai", { env: false })).toEqual({ value: "from-file", from: "file", storeError: undefined });
  store.values.set("n", "from-file");
  expect((await creds.resolve("n", "openai", { env: true })).from).toBe("store");
  done();
});

test("a store that disagrees with credentials.json is a conflict, not the store's value", async () => {
  const { store, creds, done } = setup();
  creds.putFile("n", "in-file");
  store.values.set("n", "in-store");
  expect(await creds.resolve("n", "local", { env: true })).toEqual({ conflict: true });
  done();
});

test("credentials.json: a different value is a conflict, and only a missing file is empty", async () => {
  const { creds, done } = setup();
  expect(creds.putFile("n", "one")).toBe("stored");
  expect(creds.putFile("n", "one")).toBe("existed");
  expect(creds.putFile("n", "two")).toBe("conflict");
  expect(creds.readFile()).toEqual({ n: "one" });
  if (posix) expect(statSync(creds.file).mode & 0o777).toBe(0o600);
  writeFileSync(creds.file, "{not json");
  expect(() => creds.readFile()).toThrow("isn't valid JSON");
  expect(() => creds.putFile("m", "x")).toThrow("isn't valid JSON");
  expect(readFileSync(creds.file, "utf8")).toBe("{not json");
  writeFileSync(creds.file, JSON.stringify({ n: 5 }));
  expect((await creds.resolve("n", "local", { env: false })).fileError).toContain("isn't a list");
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
  expect(await creds.resolve("n", "rcon", { env: true })).toEqual({ value: "env-pass", from: "env", storeError: "Secret Service is locked", fileError: undefined });
  expect(await creds.put("n", KEY)).toEqual({ result: "unavailable", error: "Secret Service is locked" });
  done();
});

test("a read-back mismatch is reported", async () => {
  const { store, creds, done } = setup();
  store.mangle = true;
  expect(await creds.put("n", "v")).toEqual({ result: "mismatch" });
  done();
});

test("a store that never answers is bounded: reported, then not called again", async () => {
  const calls: string[] = [];
  const hang: SecretStore = {
    get: (name) => (calls.push(`get ${name}`), new Promise(() => {})),
    set: (name) => (calls.push(`set ${name}`), new Promise(() => {})),
    delete: (name) => (calls.push(`delete ${name}`), new Promise(() => {})),
  };
  const { creds, done } = setup({ AI_ENGINEER_LOCAL_API_KEY: "env-key" }, hang, 50);
  const started = performance.now();
  const found = await creds.resolve("n", "local", { env: true });
  expect(found.value).toBe("env-key");
  expect(found.storeError).toContain("didn't answer");
  expect((await creds.put("n", "k")).result).toBe("unavailable");
  expect(await creds.remove("n")).toContain("didn't answer");
  expect(performance.now() - started).toBeLessThan(5000);
  expect(calls).toEqual(["get n"]);
  done();
});

test("a write that times out is aborted and never retried", async () => {
  const calls: string[] = [];
  const store: SecretStore = {
    get: async (name) => (calls.push(`get ${name}`), null),
    set: (name, _value, signal) =>
      new Promise(() => {
        calls.push(`set ${name}`);
        signal?.addEventListener("abort", () => calls.push("aborted"));
      }),
    delete: async () => true,
  };
  const { creds, done } = setup({}, store, 50);
  expect((await creds.put("n", "k")).result).toBe("unavailable");
  expect(await creds.remove("n")).toContain("didn't answer");
  expect(calls).toEqual(["get n", "set n", "aborted"]);
  done();
});

test("the store helper gets only what the credential service needs from the environment", async () => {
  const env = {
    PATH: "/bin",
    HOME: "/home/x",
    DBUS_SESSION_BUS_ADDRESS: "unix:path=/run/bus",
    AI_ENGINEER_ANTHROPIC_API_KEY: "SENTINEL",
    AI_ENGINEER_HOME: "/x",
    ANTHROPIC_API_KEY: "SENTINEL",
    OPENAI_API_KEY: "SENTINEL",
    LLAMA_API_KEY: "SENTINEL",
  };
  expect(helperEnv(env)).toEqual({ BUN_BE_BUN: "1", PATH: "/bin", HOME: "/home/x", DBUS_SESSION_BUS_ADDRESS: "unix:path=/run/bus" });
  // The real child: "ping" touches no keyring and lists the variable names it got.
  const names = (await storeHelper({ op: "ping", service: "test", name: "none" })) as string[];
  expect(names).toContain("BUN_BE_BUN");
  for (const name of names) expect(name).not.toMatch(/^(AI_ENGINEER|ANTHROPIC|OPENAI|LLAMA)/);
  const aborted = new AbortController();
  aborted.abort();
  await expect(storeHelper({ op: "ping", service: "test", name: "none" }, aborted.signal)).rejects.toThrow("cancelled");
});

test("writePrivate writes everything, and tells 'not replaced' from 'replaced but maybe not durable'", () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-creds-"));
  const path = join(dir, "x.json");
  const big = "x".repeat(8 * 1024 * 1024) + "é";
  writePrivate(path, big);
  expect(readFileSync(path, "utf8")).toBe(big);
  writePrivate(path, "one");
  if (posix) expect(statSync(path).mode & 0o777).toBe(0o600);

  const notRenamed = (() => {
    try {
      writePrivate(path, "two", {
        rename: () => {
          throw new Error("rename failed");
        },
      });
    } catch (error) {
      return error;
    }
  })();
  expect(notRenamed).toBeInstanceOf(WriteError);
  expect((notRenamed as WriteError).renamed).toBe(false);
  expect(readFileSync(path, "utf8")).toBe("one");
  expect(readdirSync(dir)).toEqual(["x.json"]);

  const uncertain = (() => {
    try {
      writePrivate(path, "three", {
        platform: "linux",
        syncDir: () => {
          throw new Error("EIO");
        },
      });
    } catch (error) {
      return error;
    }
  })();
  expect(uncertain).toBeInstanceOf(WriteError);
  expect((uncertain as WriteError).renamed).toBe(true);
  expect(readFileSync(path, "utf8")).toBe("three");
  expect(existsSync(path)).toBe(true);
  rmSync(dir, { recursive: true, force: true });
});
