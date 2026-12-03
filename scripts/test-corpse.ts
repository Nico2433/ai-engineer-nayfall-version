// The engineer's corpse on flat ground: after respawning it walks back for it by itself when the way is safe;
// beside a worm it doesn't go, says why once, and the recover_corpse tool refuses unless forced.
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game } from "../app/src/game";

const server = await startServer({ port: 34440 });
const lua = (code: string) => server.rcon.command("/sc " + code);
const game = new Game(server.rcon, "corpse-test");
let after = 0;
const events: Array<{ kind: string; data?: any }> = [];
async function poll() {
  const p = await game.poll(after);
  for (const item of p.items ?? []) {
    after = Math.max(after, item.id);
    events.push(item);
  }
}
// (Time spent watching the test doesn't count: the game runs slower meanwhile.)
const until = <T>(what: string, seconds: number, check: () => Promise<T | false | undefined | null>) =>
  server.until(what, seconds, async () => (await poll(), check()));
const engineer = 'game.surfaces[1].find_entities_filtered{type="character"}[1]';
const corpses = async () => Number(await lua('rcon.print(#game.surfaces[1].find_entities_filtered{type="character-corpse"})'));
const bricks = async () => Number(await lua(`local c=${engineer} rcon.print(c and c.get_item_count("stone-brick") or -1)`));

try {
  await lua("rcon.print(1)");
  // Flat empty ground, no enemies, daylight.
  await lua(
    'local s=game.surfaces[1] s.always_day=true ' +
      'for _,e in pairs(s.find_entities_filtered{area={{-200,-200},{200,200}}}) do if e.type~="character" then e.destroy() end end ' +
      'local t={} for x=-200,199 do for y=-200,199 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) ' +
      'for _,e in pairs(s.find_entities_filtered{force="enemy"}) do e.destroy() end rcon.print("ok")',
  );
  await game.testSpawn({ x: 0, y: 0 });
  await poll();

  // No corpse record: the mod says recover_corpse has nothing to do; with one, it doesn't.
  assert.deepEqual((await game.poll(0)).unavailable_tools, ["recover_corpse"], "no corpse: recover_corpse is unavailable");

  // 1. Dies 40 tiles out with 50 bricks (nothing it crafts by itself uses them); respawns and goes back for them.
  await lua(`local c=${engineer} c.teleport({40,0}) c.insert{name="stone-brick",count=50} c.die()`);
  assert.equal(await corpses(), 1, "a corpse with the inventory");
  await game.testSpawn({ x: 0, y: 0 }); // stands in for the respawn (the test owner has no player)
  assert.equal((await game.poll(0)).unavailable_tools, undefined, "a corpse to go back for: recover_corpse is not listed");
  await until("the safe corpse recovered", 60, async () => events.some((e) => e.kind === "corpse_recovered"));
  assert.equal(await corpses(), 0, "the corpse is gone");
  const chars = await lua('local o={} for _,c in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do o[#o+1]=c.unit_number.."@"..math.floor(c.position.x)..":"..c.get_item_count("stone-brick") end rcon.print(table.concat(o," "))');
  assert.ok((await bricks()) >= 50, "its bricks are back: " + chars);
  console.log("safe corpse:", JSON.stringify(events.find((e) => e.kind === "corpse_recovered")?.data));

  // 2. Dies beside a worm: it doesn't go back, and says why once.
  await lua(`local c=${engineer} c.teleport({60,0}) c.insert{name="copper-plate",count=30} c.die()`);
  await lua('storage.test_worm=game.surfaces[1].create_entity{name="medium-worm-turret",position={70,0},force="enemy"} storage.test_worm.active=false');
  await game.testSpawn({ x: 0, y: 0 });
  const unsafe = await until("the corpse_unsafe notice", 30, async () => events.find((e) => e.kind === "corpse_unsafe"));
  console.log("unsafe corpse:", JSON.stringify(unsafe.data));
  assert.match(unsafe.data.danger, /^deadly: within reach of an enemy medium-worm-turret/);
  await Bun.sleep(3000);
  const where = JSON.parse(await lua(`local c=${engineer} rcon.print(helpers.table_to_json(c.position))`));
  assert.ok(Math.abs(where.x) < 10, "it stayed away from the worm");
  assert.equal(await corpses(), 1, "the corpse is still there");

  // 3. The tool: refused with the reason, unless the owner said to try anyway.
  const refused = await game.tool("recover_corpse", {});
  assert.ok(!refused.ok && /Not started: the way to the corpse/.test(refused.error), "recover_corpse refuses a deadly trip");
  const forced = await game.tool("recover_corpse", { force: true });
  assert.ok(forced.ok, "force starts it");
  await lua("storage.test_worm.destroy()");
  await until("the forced trip", 60, async () => events.some((e) => e.kind === "job_done"));
  assert.equal(await corpses(), 0, "the forced trip took the corpse");
  const none = await game.tool("recover_corpse", {});
  assert.ok(!none.ok && /no corpse/.test(none.error), "nothing left to recover");

  // Dying twice at a spot makes it deadly for a while: walking there is refused.
  await lua(`local c=${engineer} c.teleport({-60,0}) c.die()`);
  await game.testSpawn({ x: 0, y: 0 });
  await lua(`local c=${engineer} c.teleport({-60,0}) c.die()`);
  await game.testSpawn({ x: 0, y: 0 });
  const walk = await game.tool("walk_to", { x: -60, y: 0 });
  assert.ok(!walk.ok && /died here 2 times/.test(walk.error), "a spot it died at twice is refused");
  console.log("Corpse test passed.");
} catch (error) {
  console.error(error);
  console.error("events:", JSON.stringify(events).slice(-2000));
  console.error(server.log().slice(-2000));
  process.exitCode = 1;
} finally {
  await server.stop();
}
