// Child processes of the coding-CLI backends: each runs in its own process group (so its helpers die with it), and every
// one is killed when the app exits, crashes or is interrupted, and when a turn is stopped. Private temp directories are
// removed the same way. Linux and macOS use `setsid` groups and a small watchdog for the case the app itself is killed
// outright (SIGKILL: no handler can run); Windows kills the process tree with taskkill.
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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

const PREFIX = "ai-engineer-cli-";
/** Marks a run directory with the app that made it, so a later app can tell it's stale. */
const MARKER = ".owner";

const alive = (pid: number) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === "EPERM";
  }
};

/**
 * Removes run directories (and what they hold: symlinks are removed, never followed) that an earlier app run left
 * behind: marked with a pid that no longer exists. Directories of other apps still running, or without a marker, stay.
 */
export function removeStale(root = tmpdir()): number {
  let removed = 0;
  for (const name of readdirSync(root)) {
    if (!name.startsWith(PREFIX)) continue;
    const dir = join(root, name);
    try {
      const pid = Number(readFileSync(join(dir, MARKER), "utf8").trim());
      if (Number.isInteger(pid) && pid > 0 && pid !== process.pid && !alive(pid)) {
        rmSync(dir, { recursive: true, force: true });
        removed++;
      }
    } catch {
      // No marker, or gone already.
    }
  }
  return removed;
}

/** A new private directory (mode 0700) that's removed when the app exits; `remove` removes it sooner. */
export function privateDir(prefix = PREFIX): { path: string; remove: () => void } {
  hook();
  const path = mkdtempSync(join(tmpdir(), prefix));
  directories.add(path);
  try {
    writeFileSync(join(path, MARKER), String(process.pid), { mode: 0o600 });
  } catch (error) {
    directories.delete(path);
    rmSync(path, { recursive: true, force: true });
    throw error;
  }
  return {
    path,
    remove: () => {
      directories.delete(path);
      rmSync(path, { recursive: true, force: true });
    },
  };
}

/** Polls a parent and its child's group; when the parent is gone, kills the group. Not on Windows. */
function watchdog(parent: number, group: number, directory?: string): ChildProcess | null {
  if (windows) return null;
  // After the group is killed it also removes the run's directory (rm -rf removes symlinks, never what they point to).
  const script =
    'while kill -0 "$1" 2>/dev/null && kill -0 "$2" 2>/dev/null; do sleep 1; done; kill -KILL -- "-$2" 2>/dev/null; if ! kill -0 "$1" 2>/dev/null && [ -n "$3" ]; then sleep 1; rm -rf -- "$3"; fi; exit 0';
  const dog = spawn("sh", ["-c", script, "sh", String(parent), String(group), directory ?? ""], { detached: true, stdio: "ignore" });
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
export function spawnGroup(command: string, args: string[], options: { cwd: string; env: Record<string, string>; stdin?: string; directory?: string }): Group {
  hook();
  const child = spawn(command, args, { cwd: options.cwd, env: options.env, detached: !windows, stdio: [options.stdin === undefined ? "ignore" : "pipe", "pipe", "pipe"], windowsHide: true });
  children.add(child);
  const dog = child.pid === undefined ? null : watchdog(process.pid, child.pid, options.directory);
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
