// A self-running line on Nauvis: an iron-plate goal with keep-busy off is built as burner drills on iron ore
// dropping straight into furnaces, inserters taking the plates into chests, and nobody carries ore.
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game } from "../app/src/game";

const SPEED = Number(Bun.env.SPEED ?? 20);
const server = await startServer({ port: 34490 });
const lua = (code: string) => server.rcon.command("/sc " + code);
const game = new Game(server.rcon, "lines-test");
const seenLog: string[] = [];
try {
  await lua("rcon.print(1)");
  await lua('for _,e in pairs(game.surfaces[1].find_entities_filtered{force="enemy"}) do e.destroy() end rcon.print(1)');
  await game.testSpawn({ x: 0, y: 0 });
  const added = (await game.tool("goal", { item: "iron-plate", per_minute: 10 })) as any;
  console.log("goal:", JSON.stringify(added.result));
  assert.ok(added.ok && added.result.status === "ACTIVE");
  assert.equal(added.result.fed, "by its own drills", "planned as a line");
  await lua(`game.speed=${SPEED}`);
  let buildAfter = 0;
  const plates = 'local n=0 for _,c in pairs(game.surfaces[1].find_entities_filtered{type="container",force="player"}) do n=n+c.get_item_count("iron-plate") end rcon.print(n)';
  const got = await server.until("iron plates in the line's chests", 600, async () => {
    const p = await game.poll(0, { buildAfter });
    for (const l of p.build_log ?? []) {
      buildAfter = Math.max(buildAfter, l.n);
      if (seenLog.at(-1) !== l.text) {
        seenLog.push(l.text);
        console.log("  build:", l.text);
      }
    }
    const n = Number(await lua(plates));
    return n >= 10 ? n : null;
  }, 2000);
  const drills = Number(await lua('local n=0 for _,d in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target if t and t.type=="furnace" then n=n+1 end end rcon.print(n)'));
  console.log("plates:", got, "drills into furnaces:", drills);
  assert.ok(drills >= 1, "drills drop into the furnaces");
  assert.ok(!seenLog.some((t) => /feeding the iron-plate machines/.test(t)), "nobody carries ore to the furnaces");
  console.log("Lines test passed.");
} catch (error) {
  console.error(error);
  console.error("log:", seenLog.slice(-15).join(" | "));
  console.error(server.log().slice(-1500));
  process.exitCode = 1;
} finally {
  await server.stop();
}
