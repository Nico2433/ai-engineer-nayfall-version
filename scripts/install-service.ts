// Linux: writes a systemd user service that runs the helper app in the background from login, so it's
// there whenever you host a game (it waits for Factorio and reconnects by itself). It doesn't enable it.
// Usage: bun run app:service [path to a built ai-engineer binary]   (default: run from this source tree)
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { configPath } from "../app/src/config";

if (process.platform !== "linux") throw new Error("The service is for Linux (systemd). Elsewhere, add the app to your startup programs.");
const ROOT = resolve(import.meta.dir, "..");
const binary = process.argv[2] && resolve(process.argv[2]);
if (binary && !existsSync(binary)) throw new Error(`No app at ${binary}`);
if (!existsSync(configPath())) console.warn(`Note: no settings at ${configPath()} yet. Run the app once in a terminal first.`);

const exec = binary ? `"${binary}"` : `"${process.execPath}" "${join(ROOT, "app/src/main.ts")}"`;
const unit = `[Unit]
Description=AI Engineer helper app for Factorio
After=network-online.target

[Service]
ExecStart=${exec}
WorkingDirectory=${ROOT}
Restart=on-failure
RestartSec=10
# Exit status 1 means something only you can fix (settings, password, mod/app versions): don't loop.
RestartPreventExitStatus=1

[Install]
WantedBy=default.target
`;
const dir = join(process.env.XDG_CONFIG_HOME || join(homedir(), ".config"), "systemd", "user");
mkdirSync(dir, { recursive: true });
const file = join(dir, "ai-engineer.service");
writeFileSync(file, unit);
console.log(`Wrote ${file}. To start it now and at every login:

  systemctl --user daemon-reload && systemctl --user enable --now ai-engineer

Its output (pairing codes, errors):   journalctl --user -u ai-engineer -f
In game, an admin (the host) pairs with just /ai-pair. To stop and remove it:

  systemctl --user disable --now ai-engineer && rm ${file}`);
