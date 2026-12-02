// Fail closed before a coding CLI is used: which program exactly (an absolute path, run from there every turn), whether its
// version is one the lock-down was tested with, whether the machine administrator's policy files exist (the app can't
// remove those), and, for OpenCode, whether the app-owned login exists. Also where the CLI runs: never under a folder
// that holds project configuration it would load.
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { CLI_COMMANDS, CLI_LABELS, childEnv, managedSettings, type CliKind } from "./backends";

/** Versions the flags were tested with: refused below, warned about above. */
const TESTED: Record<CliKind, { min: [number, number]; tested: string }> = {
  "claude-code": { min: [2, 0], tested: "2.x" },
  codex: { min: [0, 170], tested: "0.17x" },
  opencode: { min: [2, 4], tested: "2.4.x" },
};

/** `[major, minor, patch]` from a CLI's `--version` text, or null. */
export function parseVersion(text: string): [number, number, number] | null {
  const m = /(\d+)\.(\d+)\.(\d+)/.exec(text);
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}

/**
 * What to do with a version: refuse (below the tested ones, or unreadable), warn (above them) or accept. Claude Code 2.x,
 * Codex 0.17x and OpenCode 2.4.x were tested; a newer one may offer tools the flags don't know.
 */
export function versionVerdict(kind: CliKind, version: [number, number, number] | null): { refuse?: string; warn?: string } {
  const label = CLI_LABELS[kind];
  const { min, tested } = TESTED[kind];
  if (!version) return { refuse: `${label}'s version couldn't be read, and only ${tested} was tested.` };
  const [major, minor] = version;
  const text = version.join(".");
  if (major < min[0] || (major === min[0] && minor < min[1])) return { refuse: `${label} ${text} is older than the ones tested (${tested}): update it.` };
  const above = kind === "claude-code" ? major > min[0] : kind === "codex" ? major > 0 || minor > 179 : major > min[0] || minor > min[1];
  return above ? { warn: `${label} ${text} is newer than the ones tested (${tested}); it may offer tools the app's lock-down doesn't know. Run \`bun run test:cli\` to check.` } : {};
}

export type Resolved = { path: string; version: string; warnings: string[] };

/**
 * The CLI's absolute path and version, or throws a message for the owner. The program found on the PATH is the one run
 * from then on (by its absolute path); its version is asked with a clean environment.
 */
export function resolveCli(kind: CliKind, options: { allowManagedPolicy?: boolean; exists?: (path: string) => boolean; path?: string } = {}): Resolved {
  const label = CLI_LABELS[kind];
  const found = Bun.which(CLI_COMMANDS[kind], { PATH: options.path ?? process["env"].PATH });
  if (!found) throw new Error(`${label} isn't installed, or ${CLI_COMMANDS[kind]} isn't on the PATH.`);
  // (In a throwaway home and folder of its own: the CLI may write there.)
  const scratch = mkdtempSync(join(tmpdir(), "aie-ver-"));
  let output: string;
  let ran: ReturnType<typeof Bun.spawnSync>;
  try {
    ran = Bun.spawnSync([found, "--version"], { env: childEnv(process["env"], scratch, false, {}), cwd: scratch, stdout: "pipe", stderr: "pipe", timeout: 20_000 });
    output = `${String(ran.stdout)} ${String(ran.stderr)}`;
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
  const version = parseVersion(output);
  const verdict = versionVerdict(kind, ran.exitCode === 0 ? version : null);
  if (verdict.refuse) throw new Error(`${verdict.refuse} (${found})`);
  const managed = managedSettings(kind, options.exists);
  if (managed.length && !options.allowManagedPolicy)
    throw new Error(
      `${label} has machine-wide settings (${managed.join(", ")}): your administrator's policy, which it reads whatever home it runs in and the app can't remove, and which may add tools, hooks or instructions to the engineer. ` +
        `Not used. If you accept that, set "allowManagedPolicy": true on its profile in config.json.`,
    );
  const warnings = [verdict.warn, managed.length ? `${label} reads your administrator's policy (${managed.join(", ")}), as you allowed.` : undefined].filter((w): w is string => !!w);
  return { path: found, version: version!.join("."), warnings };
}

/** Files and folders that a CLI loads as project configuration or instructions when they're in its folder or above it. */
const PROJECT_FILES = ["AGENTS.md", "CLAUDE.md", "CLAUDE.local.md", ".mcp.json"];
const PROJECT_DIRS = [".claude", ".codex", ".opencode", ".agents"];

/**
 * The first project configuration in `dir` or any folder above it, or null. The owner's own home counts only for its
 * files (its `.claude`, `.codex`… are their user-level settings, which a private HOME keeps the CLI from reading).
 */
export function projectConfigAbove(dir: string, home = homedir(), exists: (path: string) => boolean = existsSync): string | null {
  for (let at = dir; ; at = dirname(at)) {
    for (const name of PROJECT_FILES) if (exists(join(at, name))) return join(at, name);
    if (at !== home) for (const name of PROJECT_DIRS) if (exists(join(at, name))) return join(at, name);
    if (dirname(at) === at) return null;
  }
}

/** Whether the app-owned OpenCode login has a provider (`opencode auth list`, run with its own home and database). */
export function opencodeLoggedIn(path: string, env: Record<string, string>, cwd: string): boolean {
  const ran = Bun.spawnSync([path, "auth", "list", "--standalone"], { env, cwd, stdout: "pipe", stderr: "pipe", timeout: 30_000 });
  const out = ran.stdout.toString();
  return ran.exitCode === 0 && /stored|authenticated/i.test(out) && !/no authenticated/i.test(out);
}
