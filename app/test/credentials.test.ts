import { test, expect } from "bun:test";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Credentials, credentialName, writePrivate } from "../src/credentials";
import { MemoryStore } from "./fakes";

const KEY = "sk-ant-secret-value-0123456789";

function setup(env: Record<string, string> = {}) {
  const dir = mkdtempSync(join(tmpdir(), "aie-creds-"));
  const store = new MemoryStore();
  const creds = new Credentials({ store, dir, env });
  return { dir, store, creds, done: () => rmSync(dir, { recursive: true, force: true }) };
}

test("a stored credential reads back; a missing one is none, not an error", async () => {
  const { store, creds, done } = setup();
  expect(await creds.put("app", "anthropic", "api.anthropic.com", KEY, { overwrite: false })).toEqual({ result: "stored" });
  expect(store.values.get(credentialName("app", "anthropic", "api.anthropic.com"))).toBe(KEY);
  expect(await creds.resolve("app", "anthropic", "api.anthropic.com")).toEqual({ value: KEY, from: "store" });
  expect(await creds.resolve("app", "openai", "https://api.openai.com/v1")).toEqual({});
  done();
});

test("two installs and two endpoints never share a key", async () => {
  const { creds, done } = setup();
  await creds.put("one", "local", "http://a:8080", "key-a", { overwrite: false });
  await creds.put("one", "local", "http://b:8080", "key-b", { overwrite: false });
  expect((await creds.resolve("one", "local", "http://a:8080")).value).toBe("key-a");
  expect((await creds.resolve("one", "local", "http://b:8080")).value).toBe("key-b");
  expect((await creds.resolve("two", "local", "http://a:8080")).value).toBeUndefined();
  // A changed URL doesn't get the old URL's key.
  expect((await creds.resolve("one", "local", "http://a:9090")).value).toBeUndefined();
  done();
});

test("order: OS store, then the environment, then credentials.json", async () => {
  const { dir, store, creds, done } = setup({ AI_ENGINEER_OPENAI_API_KEY: "from-env" });
  const endpoint = "https://api.openai.com/v1";
  creds.putFile("app", "openai", endpoint, "from-file");
  expect(await creds.resolve("app", "openai", endpoint)).toEqual({ value: "from-env", from: "env", storeError: undefined });
  await creds.put("app", "openai", endpoint, "from-store", { overwrite: false });
  expect((await creds.resolve("app", "openai", endpoint)).value).toBe("from-store");
  store.values.clear();
  const noEnv = new Credentials({ store, dir, env: {} });
  expect(await noEnv.resolve("app", "openai", endpoint)).toEqual({ value: "from-file", from: "file", storeError: undefined });
  done();
});

test("a throwing store is reported, and falls through to env and file", async () => {
  const { store, creds, done } = setup({ AI_ENGINEER_RCON_PASSWORD: "env-pass" });
  store.fail = "Secret Service is locked";
  expect(await creds.resolve("app", "rcon", "127.0.0.1:27015")).toEqual({ value: "env-pass", from: "env", storeError: "Secret Service is locked" });
  expect(await creds.resolve("app", "anthropic", "api.anthropic.com")).toEqual({ storeError: "Secret Service is locked" });
  const put = await creds.put("app", "anthropic", "api.anthropic.com", KEY, { overwrite: true });
  expect(put).toEqual({ result: "unavailable", error: "Secret Service is locked" });
  expect(JSON.stringify(put)).not.toContain(KEY);
  done();
});

test("conflicts and read-back mismatches are reported, not hidden", async () => {
  const { store, creds, done } = setup();
  await creds.put("app", "anthropic", "api.anthropic.com", "old-key", { overwrite: false });
  expect(await creds.put("app", "anthropic", "api.anthropic.com", KEY, { overwrite: false })).toEqual({ result: "conflict" });
  expect(await creds.put("app", "anthropic", "api.anthropic.com", KEY, { overwrite: true })).toEqual({ result: "stored" });
  store.mangle = true;
  expect(await creds.put("app", "openai", "u", "other", { overwrite: true })).toEqual({ result: "mismatch" });
  done();
});

test("credentials.json is owner-only and removing the last entry deletes it", async () => {
  const { creds, done } = setup();
  creds.putFile("app", "local", "http://x", "k1");
  if (process.platform !== "win32") expect(statSync(creds.file).mode & 0o777).toBe(0o600);
  expect(JSON.parse(readFileSync(creds.file, "utf8"))).toEqual({ "app/local/http://x": "k1" });
  await creds.remove("app", "local", "http://x");
  expect(existsSync(creds.file)).toBe(false);
  done();
});

test("writePrivate leaves the target alone and no temp file when the rename fails", () => {
  const dir = mkdtempSync(join(tmpdir(), "aie-creds-"));
  const path = join(dir, "x.json");
  writePrivate(path, "one");
  expect(() =>
    writePrivate(path, "two", () => {
      throw new Error("rename failed");
    }),
  ).toThrow("rename failed");
  expect(readFileSync(path, "utf8")).toBe("one");
  expect(readdirSync(dir)).toEqual(["x.json"]);
  rmSync(dir, { recursive: true, force: true });
});
