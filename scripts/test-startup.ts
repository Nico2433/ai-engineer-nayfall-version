// Startup mod settings in a test world: Any Planet Start + Fulgora Extended with aps-planet=fulgora, written
// to mod-settings.dat before --create (startServer reads it back and throws on a mismatch). Also checks the
// linked mod zips load. Needs both mods downloaded in game.
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";

const server = await startServer({ mods: ["any-planet-start", "fulgora-extended-1"], startup: { "aps-planet": "fulgora" }, port: 34490 });
const lua = async (code: string) => (await server.rcon.command("/sc " + code)).trim();
try {
  await lua("rcon.print(1)");
  assert.equal(await lua('rcon.print(settings.startup["aps-planet"].value)'), "fulgora", "aps-planet read back");
  const active = await lua('rcon.print(tostring(script.active_mods["fulgora-extended-1"]).." "..tostring(script.active_mods["any-planet-start"]).." "..tostring(script.active_mods["recycler"]))');
  console.log("fulgora-extended-1, any-planet-start, recycler:", active);
  assert.ok(!/nil/.test(active), "the mods and recycler are loaded");
  console.log("Startup settings test passed.");
} catch (error) {
  console.error(error);
  console.error(server.log().slice(-3000));
  process.exitCode = 1;
} finally {
  await server.stop();
}
