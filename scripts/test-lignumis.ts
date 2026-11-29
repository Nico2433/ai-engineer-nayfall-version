// A stone-brick goal on Lignumis (no iron, copper or coal; burner parts only), keep-busy off: it's planned
// with this world's parts (a stone furnace, a burner inserter, a wooden chest, no pole), built near home,
// fueled with the world's fuel, and bricks come out into its chest.
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game } from "../app/src/game";

const SPEED = Number(Bun.env.SPEED ?? 20);
const DEBUG = Bun.env.DEBUG === "1"; // what's built and carried at each build-log line
const server = await startServer({ mods: ["lignumis"], port: 34480 });
const lua = (code: string) => server.rcon.command("/sc " + code);
const game = new Game(server.rcon, "lignumis-test");
let after = 0;
const events: Array<{ kind: string; data?: any }> = [];
try {
  await lua("rcon.print(1)");
  await lua('game.planets["lignumis"].create_surface() local s=game.surfaces["lignumis"] s.request_to_generate_chunks({0,0},6) s.force_generate_chunk_requests() rcon.print(1)');
  // (A headless server has no player to be attacked; enemies off so the test is about building.)
  await lua('for _,e in pairs(game.surfaces["lignumis"].find_entities_filtered{force="enemy"}) do e.destroy() end rcon.print(1)');
  await game.testSpawn(undefined, "lignumis");
  const added = (await game.tool("goal", { item: "stone-brick", per_minute: 10 })) as any;
  console.log("goal:", JSON.stringify(added.result));
  assert.ok(added.ok && added.result.status === "ACTIVE", "the brick goal is active on Lignumis");
  const status = (await game.tool("goal", { action: "status", id: added.result.id })) as any;
  const tasks: string[] = status.result.tasks;
  console.log("tasks:", tasks.join(" | "));
  assert.ok(!tasks.some((t) => /power: an electric network/.test(t)), "no electric network for burner cells");
  assert.ok(!tasks.some((t) => /research planet-discovery-nauvis/.test(t)), "no trip to Nauvis");
  await lua(`game.speed=${SPEED}`);
  const brick = 'local n=0 for _,c in pairs(game.surfaces["lignumis"].find_entities_filtered{type="container"}) do n=n+c.get_item_count("stone-brick") end rcon.print(n)';
  const parts = 'local o={} for _,t in pairs({"burner-mining-drill","stone-furnace","burner-inserter","wooden-chest","small-electric-pole","inserter"}) do o[#o+1]=t.."="..game.surfaces["lignumis"].count_entities_filtered{name=t} end rcon.print(table.concat(o," "))';
  let last = "";
  let buildAfter = 0;
  const seenLog: string[] = [];
  const done = await server.until("bricks in the goal's chest", 600, async () => {
    const p = await game.poll(after, { buildAfter });
    for (const it of p.items ?? []) {
      after = Math.max(after, it.id);
      events.push(it);
    }
    for (const l of p.build_log ?? []) {
      buildAfter = Math.max(buildAfter, l.n);
      if (l.text === last) continue;
      last = l.text;
      seenLog.push(l.text);
      const held = 'local c=storage.engineers[0].entity rcon.print(c.get_item_count("wooden-chest").." chests "..c.get_item_count("burner-inserter").." inserters "..c.get_item_count("stone-furnace").." furnaces held")';
      console.log("  build:", l.text, DEBUG ? "| " + (await lua(parts)).trim() + " | " + (await lua(held)).trim() : "");
    }
    const n = Number(await lua(brick));
    return n >= 5 ? n : null;
  }, 2000);
  const built = (await lua(parts)).trim();
  console.log("bricks in chests:", done, "|", built);
  assert.match(built, /burner-inserter=[1-9]/, "a burner inserter");
  // Lignumis's burner drill needs gold plates (deep mining, out of reach): no self-running line yet, and
  // the goal says so instead of calling a hand-fed cell automated.
  const final = ((await game.tool("goal", { action: "status", id: added.result.id })) as any).result;
  assert.match(final.fed, /^by hand/);
  assert.match(final.why_by_hand, /burner drill/);
  assert.match(built, /small-electric-pole=0/, "no poles");
  assert.match(built, / inserter=0/, "no electric inserters");
  console.log("Lignumis test passed.");
} catch (error) {
  console.error(error);
  const seen = await game.tool("observe", { radius: 16 }).catch(() => null);
  if (seen?.ok) console.error("observe:", JSON.stringify((seen.result as any).engineer).slice(0, 2000));
  console.error("events:", JSON.stringify(events).slice(-2000));
  console.error(server.log().slice(-1500));
  process.exitCode = 1;
} finally {
  await server.stop();
}
