// The few shapes the runner and its tests share with the frozen Bun app's profile switching (deleted: the Rust app owns
// profiles, detection and setup). Kept here so the runner's own switching code still type-checks.
import type { MessagesAPI } from "./agent";
import type { CliDriver } from "./cli/driver";
import type { Config } from "./config";

export type PublicProfile = { name: string; label: string };

export type PublicChoice = PublicProfile & { provider: string; provider_label: string; model: string; model_label: string };

/** What the agent reads of the settings for one backend. `provider` is "cli" for a coding CLI (never in config.json). */
export type AgentSettings = Pick<Config, "model" | "effort" | "humor" | "local" | "openai"> & {
  provider?: Config["provider"] | "cli";
  /** Whether this profile is offered the cheat tools (the map's setting and the owner's request decide the rest). */
  cheats?: boolean;
};

/** A profile ready to use: its client and the agent's settings for it. */
export type Backend = {
  name: string;
  label: string;
  /** Claude takes Anthropic's extensions (thinking signatures, compaction); the others get plain requests. */
  family: "claude" | "plain";
  api: MessagesAPI;
  settings: AgentSettings;
  /** A coding CLI's driver: turns run through it, not through `api`. */
  cli?: CliDriver;
  /** Something the owner should be told when this backend is activated (a coding CLI's machine-wide settings). */
  notice?: string;
};
