// Starts a disposable headless Factorio server with this mod, for integration tests.
import { spawn, type ChildProcess } from "node:child_process";
import { cpSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { createSocket } from "node:dgram";
import { createServer } from "node:net";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { unzipSync } from "fflate";
import { Rcon } from "../app/src/rcon";
import { encodeModSettings, type StartupValue } from "./mod-settings";

export const ROOT = resolve(import.meta.dir, "..");

export function factorioBinary(): string {
  const candidates = [
    process.env.FACTORIO_BINARY,
    "C:/Program Files (x86)/Steam/steamapps/common/Factorio/bin/x64/factorio.exe",
    "C:/Program Files/Factorio/bin/x64/factorio.exe",
    `${process.env.HOME}/.steam/steam/steamapps/common/Factorio/bin/x64/factorio`,
    `${process.env.HOME}/.var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/common/Factorio/bin/x64/factorio`,
    "/Applications/factorio.app/Contents/MacOS/factorio",
  ];
  const found = candidates.find((path) => path && existsSync(path));
  if (!found) throw new Error("Set FACTORIO_BINARY to your factorio executable");
  return found;
}

/** Your Factorio mods folder (FACTORIO_MODS overrides it). */
export function modsDir(): string {
  return (
    process.env.FACTORIO_MODS ||
    (process.platform === "win32"
      ? join(process.env.APPDATA || join(homedir(), "AppData", "Roaming"), "Factorio", "mods")
      : process.platform === "darwin"
        ? join(homedir(), "Library", "Application Support", "factorio", "mods")
        : join(homedir(), ".factorio", "mods"))
  );
}

/** `port` (RCON, TCP) and `port - 1` (game, UDP) if both are free on 127.0.0.1, else the next pair up. */
async function freePorts(port: number): Promise<number> {
  for (let p = port; p < port + 40; p += 2) {
    const tcp = await new Promise<boolean>((done) => {
      const s = createServer().once("error", () => done(false)).listen(p, "127.0.0.1", () => s.close(() => done(true)));
    });
    const udp = await new Promise<boolean>((done) => {
      const s = createSocket("udp4").once("error", () => done(false));
      s.bind(p - 1, "127.0.0.1", () => s.close(() => done(true)));
    });
    if (tcp && udp) return p;
  }
  throw new Error(`No free port pair from ${port}`);
}

/** Whether a child process has ended (by itself or by a signal). */
const exited = (p: ChildProcess) => p.exitCode !== null || p.signalCode !== null;
/** Kills `p` and waits for it to end. */
async function killed(p: ChildProcess) {
  if (!exited(p)) p.kill();
  await new Promise((done) => (exited(p) ? done(null) : p.once("exit", done)));
}

/** Mods that ship with the game: never looked for as zips. */
const BUILT_IN = new Set(["base", "core", "space-age", "quality", "elevated-rails", "recycler"]);

/**
 * Puts a mod zip into a test's mods folder without copying it where it can (cr-commons is 244 MB, and
 * ~/.factorio/mods is often on another filesystem than the repo): a symlink (Factorio loads it), else a
 * hard link (same filesystem), else a copy.
 */
function linkZip(from: string, to: string) {
  try {
    return symlinkSync(from, to);
  } catch {}
  try {
    return linkSync(from, to);
  } catch {}
  cpSync(from, to);
}

/**
 * The zips in your mods folder for `names` and every mod they require, by name. Optional ("?", "(?)"),
 * incompatible ("!") and unknown-prefix dependencies are left out. Throws when a required one is missing.
 */
export function modZips(names: string[], dir = modsDir()): Map<string, string> {
  const files = existsSync(dir) ? readdirSync(dir).filter((f) => f.endsWith(".zip")).sort() : [];
  const found = new Map<string, string>();
  const wanted = [...names];
  while (wanted.length) {
    const name = wanted.shift()!;
    if (BUILT_IN.has(name) || found.has(name)) continue;
    // name_version.zip; the last sorted is the newest for same-length versions, good enough for tests.
    const file = files.filter((f) => f.slice(0, f.lastIndexOf("_")) === name).at(-1);
    if (!file) throw new Error(`Mod ${name} isn't in ${dir}: download it in game first`);
    found.set(name, join(dir, file));
    const zip = unzipSync(readFileSync(join(dir, file)), { filter: (f) => /^[^/]+\/info\.json$/.test(f.name) });
    const info = JSON.parse(new TextDecoder().decode(Object.values(zip)[0]!)) as { dependencies?: string[] };
    for (const dep of info.dependencies ?? []) {
      const m = /^\s*(~\s*)?([A-Za-z0-9_-][^<>=]*?)\s*(?:[<>=]+.*)?$/.exec(dep);
      if (m && !/^[!?(+]/.test(dep.trim())) wanted.push(m[2]!.trim());
    }
  }
  return found;
}

// With `save`, a copy of that save is loaded instead of a fresh map. `mods`: other mods from your mods folder
// (with what they require) to load too; Space Age is turned on when one of them is given. `startup`: startup
// mod settings (name -> value, e.g. {"aps-planet": "fulgora"}), written to mod-settings.dat before the map is
// created and read back once the server runs (throws if the game has another value).
export async function startServer(
  options: {
    spaceAge?: boolean;
    port?: number;
    save?: string;
    mods?: string[];
    startup?: Record<string, StartupValue>;
    /** Another copy of the mod's folder than this tree's `mod/` (an older release, to build a save with its code). */
    modDir?: string;
    /** Replaces `version` in the copied mod's info.json, so loading an older save runs on_configuration_changed. */
    modVersion?: string;
  } = {},
) {
  const binary = factorioBinary();
  const root = join(ROOT, ".local", "test-server", String(Date.now()));
  const mods = join(root, "mods");
  mkdirSync(mods, { recursive: true });
  let output = "";
  let common: string[] = [];
  let child: ChildProcess | undefined; // the last one started, killed if starting fails
  const run = (args: string[]) => {
    child = spawn(binary, [...common, ...args], { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
    const append = (chunk: Buffer) => (output = (output + chunk.toString()).slice(-40000));
    child.stdout!.on("data", append);
    child.stderr!.on("data", append);
    return child;
  };
  let server!: ChildProcess;
  let port = 0;
  let rcon!: Rcon; // (unset in the catch below when starting failed before it)
  // Anything failing from here on (a missing mod, map creation, a server that never answers, a startup setting
  // read back wrong) stops the process it started and removes the test's folder, so no server holds the ports.
  try {
    cpSync(options.modDir ?? join(ROOT, "mod"), join(mods, "ai-engineer"), { recursive: true });
    if (options.modVersion) {
      const info = join(mods, "ai-engineer", "info.json");
      writeFileSync(info, readFileSync(info, "utf8").replace(/"version":\s*"[^"]*"/, `"version": "${options.modVersion}"`));
    }
    const extra = modZips(options.mods ?? []);
    // (Absolute, so a symlink still points at it from the test's folder when FACTORIO_MODS is relative.)
    for (const path of extra.values()) linkZip(resolve(path), join(mods, path.split(/[\\/]/).at(-1)!));
    const dlc = !!options.spaceAge || (options.mods?.length ?? 0) > 0;
    const startup = options.startup ?? {};
    if (Object.keys(startup).length) {
      const info = JSON.parse(readFileSync(resolve(dirname(binary), "../../data/base/info.json"), "utf8")) as { version: string };
      writeFileSync(join(mods, "mod-settings.dat"), encodeModSettings(info.version, startup));
    }
    writeFileSync(
      join(mods, "mod-list.json"),
      JSON.stringify({
        mods: [
          { name: "base", enabled: true },
          { name: "elevated-rails", enabled: dlc },
          { name: "quality", enabled: dlc },
          { name: "space-age", enabled: dlc },
          { name: "recycler", enabled: dlc },
          { name: "ai-engineer", enabled: true },
          ...[...extra.keys()].map((name) => ({ name, enabled: true })),
        ],
      }),
    );
    const config = join(root, "config.ini");
    const readData = resolve(dirname(binary), "../../data").replaceAll("\\", "/");
    writeFileSync(config, `[path]\nread-data=${readData}\nwrite-data=${root.replaceAll("\\", "/")}\n`);
    common = ["--config", config, "--mod-directory", mods];
    if (options.save) {
      cpSync(options.save, join(root, "test.zip"));
    } else {
      const created = run(["--create", join(root, "test.zip"), "--map-gen-seed", "424242"]);
      const code = await new Promise<number | null>((done) => created.on("exit", done));
      if (code !== 0) throw new Error("Creating the test map failed:\n" + output);
    }

    // The asked port, or the next free pair after it (another test, maybe one you're running yourself, may hold it).
    port = await freePorts(options.port ?? 34398);
    const password = crypto.randomUUID();
    writeFileSync(
      join(root, "server-settings.json"),
      JSON.stringify({ name: "ai-engineer test", description: "Disposable test world", require_user_verification: false, visibility: { public: false, lan: false }, auto_pause: false, autosave_interval: 0 }),
    );
    server = run([
      "--start-server", join(root, "test.zip"), "--server-settings", join(root, "server-settings.json"),
      // RCON on this computer only (--rcon-port alone listens on every network interface).
      "--rcon-bind", `127.0.0.1:${port}`, "--rcon-password", password, "--port", String(port - 1), "--bind", "127.0.0.1",
    ]);
    rcon = new Rcon({ host: "127.0.0.1", port, password });
    const deadline = Date.now() + 90000;
    while (!rcon.connected) {
      if (exited(server) || Date.now() > deadline) throw new Error("Factorio server didn't start:\n" + output);
      try {
        await rcon.connect();
      } catch {
        await Bun.sleep(300);
      }
    }
    // The startup settings the game really has (a wrong mod-settings.dat would silently give the defaults).
    if (Object.keys(startup).length) {
      await rcon.command("/sc rcon.print(1)"); // the first Lua command only warns about achievements
      for (const [name, want] of Object.entries(startup)) {
        const got = (await rcon.command(`/sc local s=settings.startup[${JSON.stringify(name)}] rcon.print(s and tostring(s.value) or "(no such setting)")`)).trim();
        if (typeof want === "number" ? Number(got) !== want : got !== String(want)) {
          throw new Error(`Startup setting ${name} is ${got} in the game, not ${want}:\n` + output.slice(-3000));
        }
      }
    }
  } catch (error) {
    rcon?.close();
    if (child) await killed(child);
    rmSync(root, { recursive: true, force: true });
    throw error;
  }
  // Watching: you can join the test from your own Factorio (same mods: `bun run mod:install`). While a player
  // is connected the game slows to WATCH_SPEED (default 1) so your client keeps up, and goes back to the test's
  // speed when they leave; a test setting game.speed meanwhile is remembered for then. Joining players become
  // spectators (a stray character would get in the tests' way). Time spent watching doesn't count against
  // `until`'s wait.
  const watchSpeed = Number(process.env.WATCH_SPEED ?? 1);
  let watching = false;
  let wanted = 1;
  let watchedMs = 0;
  let watchStarted = 0;
  let stopped = false;
  let checking = false; // one check at a time, even when the server is slow to answer
  console.log(`  (to watch this test: Multiplayer > Connect to address 127.0.0.1:${port - 1}; same mods as the test)`);
  const watcher = setInterval(async () => {
    if (stopped || checking || !rcon.connected) return;
    checking = true;
    try {
      const text = await rcon.command(
        "/sc local n=0 for _,p in pairs(game.connected_players) do n=n+1 " +
          "if p.controller_type~=defines.controllers.spectator then local c=p.character " +
          "p.set_controller{type=defines.controllers.spectator} if c and c.valid then c.destroy() end end end " +
          "rcon.print(n..' '..game.speed)",
      );
      const [players = NaN, speed = NaN] = text.trim().split(" ").map(Number);
      if (!Number.isFinite(players) || !Number.isFinite(speed)) return; // the first /sc only warns about achievements
      if (players > 0) {
        if (!watching) {
          watching = true;
          watchStarted = Date.now();
          wanted = speed;
          console.log(`  (watcher joined: game slowed from x${wanted} to x${watchSpeed})`);
        } else if (speed !== watchSpeed) wanted = speed; // the test changed the speed while being watched
        if (speed !== watchSpeed) await rcon.command(`/sc game.speed=${watchSpeed}`);
      } else if (watching) {
        watching = false;
        watchedMs += Date.now() - watchStarted;
        await rcon.command(`/sc game.speed=${wanted}`);
        console.log(`  (watcher left: back to x${wanted})`);
      }
    } catch {
      // The server is stopping, or busy: try again next second.
    } finally {
      checking = false;
    }
  }, 1000);
  const watched = () => watchedMs + (watching ? Date.now() - watchStarted : 0);

  return {
    rcon,
    log: () => output,
    /** Real milliseconds spent with a watcher connected (the game ran slower meanwhile). */
    watched,
    /** Waits up to `seconds` (not counting time spent watching) for `check` to return something truthy. */
    async until<T>(what: string, seconds: number, check: () => Promise<T | false | undefined | null>, every = 300): Promise<T> {
      const start = Date.now();
      const watchedBefore = watched();
      while (Date.now() - start - (watched() - watchedBefore) < seconds * 1000) {
        const got = await check();
        if (got) return got;
        await Bun.sleep(every);
      }
      throw new Error(`Timed out waiting for ${what}`);
    },
    // Saves the game and copies it to `to` (to load again with `save`, e.g. after a failure).
    async keep(to: string) {
      // (Saved over the map it was started from.)
      const saved = join(root, "test.zip");
      const before = statSync(saved).mtimeMs;
      await rcon.command('/sc game.server_save() rcon.print("ok")');
      const deadline = Date.now() + 60000;
      while (statSync(saved).mtimeMs === before && Date.now() < deadline) await Bun.sleep(300);
      await Bun.sleep(3000);
      cpSync(saved, to);
    },
    async stop() {
      stopped = true;
      clearInterval(watcher);
      rcon.close();
      await killed(server);
      rmSync(root, { recursive: true, force: true });
    },
  };
}
