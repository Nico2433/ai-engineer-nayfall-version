// Installs exactly the packaged zip into your Factorio mods folder and enables it. Restart Factorio afterwards.
// Multiplayer needs every player to load identical mod contents, so the folder copy and older zips are removed.
import { copyFileSync, existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { modsDir } from "./factorio";
import { packageMod } from "./package-mod";

const mods = modsDir();
if (!existsSync(mods)) throw new Error(`No Factorio mods folder at ${mods} (set FACTORIO_MODS)`);
const zip = packageMod();
for (const name of readdirSync(mods)) {
  if (name === "ai-engineer" || /^ai-engineer_[0-9.]+(\.zip)?$/.test(name)) {
    rmSync(join(mods, name), { recursive: true, force: true });
    console.log(`Removed ${join(mods, name)}`);
  }
}
const target = join(mods, basename(zip));
copyFileSync(zip, target);
const listPath = join(mods, "mod-list.json");
const list = existsSync(listPath) ? JSON.parse(readFileSync(listPath, "utf8")) : { mods: [{ name: "base", enabled: true }] };
const entry = list.mods.find((m: { name: string }) => m.name === "ai-engineer");
if (entry) entry.enabled = true;
else list.mods.push({ name: "ai-engineer", enabled: true });
writeFileSync(listPath, JSON.stringify(list, null, 2));
console.log(`Installed ${target}. Restart Factorio to load it.`);
console.log(`Zip: ${zip}`);
console.log("Send this same zip to anyone joining your game.");
