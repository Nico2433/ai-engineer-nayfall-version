// Child processes of the coding-CLI backends: each runs in its own process group (so its helpers die with it), and every
// one is killed when the app exits, crashes or is interrupted, and when a turn is stopped. Private temp directories are
// removed the same way. Linux and macOS use `setsid` groups and a small watchdog for the case the app itself is killed
// outright (SIGKILL: no handler can run); Windows kills the process tree with taskkill.
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const windows = process.platform === "win32";
const children = new Set<ChildProcess>();
const directories = new Set<string>();
let hooked = false;

/** Ends `child` and everything it started. Safe to call twice, or after it has exited. */
export function killGroup(child: ChildProcess, signal: NodeJS.Signals = "SIGKILL") {
  if (child.pid === undefined) return;
  try {
    if (windows) spawnSync("taskkill", ["/pid", String(child.pid), "/T", "/F"], { stdio: "ignore" });
    else process.kill(-child.pid, signal);
  } catch {
    // Already gone.
  }
}

/** Kills every child still running and removes the private directories (also what the exit hooks do). */
export function killAll() {
  for (const child of children) killGroup(child);
  children.clear();
  for (const dir of directories) rmSync(dir, { recursive: true, force: true });
  directories.clear();
}

/** How many children are running (tests). */
export const running = () => children.size;

function hook() {
  if (hooked) return;
  hooked = true;
  process.on("exit", killAll);
  // A signal's default action would end the app without running 'exit'.
  for (const [signal, code] of [["SIGINT", 130], ["SIGTERM", 143], ["SIGHUP", 129]] as const)
    process.on(signal, () => {
      killAll();
      process.exit(code);
    });
  process.on("uncaughtException", (error) => {
    killAll();
    console.error(error);
    process.exit(1);
  });
  process.on("unhandledRejection", (error) => {
    killAll();
    console.error(error);
    process.exit(1);
  });
}

/** A new private directory (mode 0700) that's removed when the app exits; `remove` removes it sooner. */
export function privateDir(prefix = "ai-engineer-cli-"): { path: string; remove: () => void } {
  hook();
  const path = mkdtempSync(join(tmpdir(), prefix));
  directories.add(path);
  return {
    path,
    remove: () => {
      directories.delete(path);
      rmSync(path, { recursive: true, force: true });
    },
  };
}

/** Polls a parent and its child's group; when the parent is gone, kills the group. Not on Windows. */
function watchdog(parent: number, group: number): ChildProcess | null {
  if (windows) return null;
  const script = 'while kill -0 "$1" 2>/dev/null && kill -0 "$2" 2>/dev/null; do sleep 1; done; kill -KILL -- "-$2" 2>/dev/null; exit 0';
  const dog = spawn("sh", ["-c", script, "sh", String(parent), String(group)], { detached: true, stdio: "ignore" });
  dog.on("error", () => {});
  dog.unref();
  return dog;
}

export type Group = {
  child: ChildProcess;
  /** Resolves with the exit code (null: killed by a signal) once the process has ended. */
  exited: Promise<number | null>;
  /** Stops it: SIGTERM to the group, SIGKILL after `graceMs`. */
  stop: (graceMs?: number) => void;
};

/** Starts `command` as the leader of a new process group, tracked for cleanup. stdout and stderr are piped. */
export function spawnGroup(command: string, args: string[], options: { cwd: string; env: Record<string, string>; stdin?: string }): Group {
  hook();
  const child = spawn(command, args, { cwd: options.cwd, env: options.env, detached: !windows, stdio: [options.stdin === undefined ? "ignore" : "pipe", "pipe", "pipe"], windowsHide: true });
  children.add(child);
  const dog = child.pid === undefined ? null : watchdog(process.pid, child.pid);
  const exited = new Promise<number | null>((resolve) => {
    // 'error' (no such program) fires without 'close'.
    child.once("error", () => resolve(null));
    child.once("close", (code) => resolve(code));
  });
  void exited.then(() => {
    children.delete(child);
    // Anything it left running goes too.
    killGroup(child);
    dog?.kill();
  });
  if (options.stdin !== undefined) {
    child.stdin!.on("error", () => {});
    child.stdin!.end(options.stdin);
  }
  return {
    child,
    exited,
    stop: (graceMs = 2000) => {
      killGroup(child, "SIGTERM");
      const timer = setTimeout(() => killGroup(child), graceMs);
      timer.unref();
      void exited.then(() => clearTimeout(timer));
    },
  };
}
