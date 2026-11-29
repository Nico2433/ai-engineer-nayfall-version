// The mod alongside other mods from your mods folder (default Lignumis, which replaces the early game and
// starts on its own moon): it loads, answers the app, and the game's surfaces and planets are listed.
// MODS="a,b" picks others; they must be downloaded in game first.
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game, PROTOCOL } from "../app/src/game";
import { TOOL_DEFS } from "../app/test/tool-catalog";

const mods = (Bun.env.MODS || "lignumis").split(",").map((m) => m.trim()).filter(Boolean);
console.log("mods:", mods.join(", "));
const server = await startServer({ mods, port: 34410 });
const lua = (code: string) => server.rcon.command("/sc " + code);
try {
  await lua("rcon.print(1)"); // the first Lua command only warns about achievements
  const game = new Game(server.rcon, "modded-test");
  const hello = await game.hello();
  assert.equal(hello.protocol, PROTOCOL, "the mod answers with other mods loaded");
  assert.deepEqual(await game.tools(), TOOL_DEFS, "the tool catalog is unchanged by other mods");
  const surfaces = await lua('local n={} for _,s in pairs(game.surfaces) do n[#n+1]=s.name end rcon.print(table.concat(n,","))');
  const planets = await lua('local n={} for name in pairs(game.planets) do n[#n+1]=name end table.sort(n) rcon.print(table.concat(n,","))');
  console.log("surfaces:", surfaces.trim());
  console.log("planets:", planets.trim());
  // The world profile reads each surface from the loaded game: Nauvis still fits the vanilla build order.
  // (A modded start may not have generated Nauvis's land yet.)
  await lua('game.surfaces["nauvis"].request_to_generate_chunks({0,0},6) game.surfaces["nauvis"].force_generate_chunk_requests() rcon.print(1)');
  const nauvis = (await game.world({ surface: "nauvis" })).world;
  console.log("nauvis:", JSON.stringify({ resources: Object.keys(nauvis.resources ?? {}), fuels: nauvis.fuels, vanilla: nauvis.vanilla_build_order }));
  assert.ok(nauvis.resources?.["iron-ore"], "nauvis has iron near the start");
  if (mods.includes("lignumis")) {
    // Lignumis is its own moon: gold, stone and peat, no iron or coal, wood-age machines.
    await lua('game.planets["lignumis"].create_surface() rcon.print(1)');
    await lua('game.surfaces["lignumis"].request_to_generate_chunks({0,0},6) game.surfaces["lignumis"].force_generate_chunk_requests() rcon.print(1)');
    const moon = (await game.world({ surface: "lignumis" })).world;
    console.log("lignumis:", JSON.stringify(moon, null, 1).slice(0, 4000));
    assert.equal(moon.vanilla_build_order, false, "the vanilla build order doesn't fit Lignumis");
    // The AI is told what's really here (once per conversation), so it doesn't go looking for iron.
    const brief = (await game.world({ surface: "lignumis" })).brief;
    console.log("brief:", brief);
    assert.match(brief ?? "", /there is no iron, copper, coal here at all/);
    assert.equal((await game.world({ surface: "nauvis" })).brief, undefined, "no brief for a vanilla start");
    assert.ok(!moon.resources?.["iron-ore"], "no iron ore on Lignumis");
    assert.ok(moon.fuels?.length > 0, "fuels found on Lignumis");
    // A brick goal on Lignumis is blocked by the vanilla cell parts (they need iron, behind reaching Nauvis): it says so at once instead of sitting idle,
    // in a short result (a small local model's context filled up with the whole plan).
    await game.testSpawn(undefined, "lignumis");
    const bricks = await game.tool("goal", { item: "stone-brick" });
    console.log("stone-brick goal on lignumis:", JSON.stringify(bricks));
    assert.ok(bricks.ok, "the goal tool answers");
    const g = bricks.result as any;
    assert.equal(g.status, "BLOCKED");
    assert.match(g.reason, /NEEDS_SPACE_TRAVEL: .*planet-discovery-nauvis/);
    assert.ok(JSON.stringify(g).length < 1500, "a short result");
    // Bricks themselves don't need Nauvis: only the vanilla inserter and pole every cell uses do, and the
    // reason says so. Same for wood science.
    assert.match(g.reason, /parts every production cell uses/, "the cell's parts, not the bricks, need Nauvis");
    const wood = (await game.tool("goal", { item: "wood-science-pack" })) as any;
    console.log("wood-science-pack goal on lignumis:", wood.result?.reason);
    assert.match(wood.result.reason, /parts every production cell uses/);
  }
  console.log("Modded test passed.");
} catch (error) {
  console.error(error);
  console.error(server.log().slice(-3000));
  process.exitCode = 1;
} finally {
  await server.stop();
}
