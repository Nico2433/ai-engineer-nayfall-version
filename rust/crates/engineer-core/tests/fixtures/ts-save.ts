// Run by tests/interop.rs under bun in a temp AI_ENGINEER_HOME with the keyring off: the TS app writes its settings
// and credentials (private-file fallback), then prints what it loads back as JSON.
import { loadConfig, saveConfig, type Config } from "../../../../../app/src/config";
import type { Slot } from "../../../../../app/src/credentials";

const vars = { AI_ENGINEER_NO_KEYRING: "1" };
const config: Config = {
  provider: "local",
  local: { url: "http://127.0.0.1:8080", model: "qwen3:4b", context: 32768, think: false, apiKey: "ts-local-key", cheats: true },
  openai: { url: "https://api.openai.com/v1", model: "gpt-5-mini", context: 128000, think: false, apiKey: "ts-openai-key", effort: "high" },
  profiles: [{ name: "local-other", backend: "local", url: "http://127.0.0.1:9998", model: "other", context: 16384, think: true }],
  cliProfiles: [{ name: "codex", backend: "codex", model: "gpt-5", cheats: false, effort: "low" }],
  profileCheats: { "claude-sonnet": true },
  activeProfile: "local-qwen3-4b",
  apiKey: "sk-ant-ts-0123456789abcdefghij",
  model: "haiku",
  effort: "high",
  humor: 1,
  rcon: { host: "127.0.0.1", port: 27015, password: "ts-rcon-pass" },
  appId: "interop-app-id",
};
const changes: Partial<Record<Slot, { value: string }>> = {
  local: { value: "ts-local-key" },
  openai: { value: "ts-openai-key" },
  anthropic: { value: config.apiKey },
  rcon: { value: "ts-rcon-pass" },
};
await saveConfig(config, { env: vars, warn: () => {}, changes, allowFallback: () => true });
const loaded = await loadConfig({ env: vars, warn: () => {}, slots: ["anthropic", "openai", "local", "rcon"] });
process.stdout.write(JSON.stringify(loaded));
