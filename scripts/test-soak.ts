// Soak test of the memory collector mode (mod/control.lua sets generational): the engineer runs keep-busy's build order (goals, planners, sweeps) on a normal
// map for SOAK_MINUTES real minutes, sped up, and the Lua heap (collectgarbage("count")) and the entity count are logged every minute. It fails when the heap
// keeps growing after the first third of the run faster than the world does (a leak shows as heap growth with the entities standing still), or when a minute's
// log is missing. Usage: bun run test:soak (SOAK_MINUTES=30, SPEED=30)
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game } from "../app/src/game";

const SPEED = Number(process.env.SPEED ?? 30);
const SOAK_MINUTES = Number(process.env.SOAK_MINUTES ?? 30);

const server = await startServer();
const game = new Game(server.rcon, "test-app");
const lua = (code: string) => server.rcon.command("/sc " + code);

type Sample = { wall: number; tick: number; kb: number; entities: number };
const samples: Sample[] = [];
try {
  await lua('rcon.print("ok")');
  await lua(
    'local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{force="enemy"}) do e.destroy() end ' +
      'game.forces.player.chart(s,{{-200,-200},{200,200}}) rcon.print("ready")',
  );
  await game.testSpawn({ x: 0, y: 0 });
  let after = (await game.poll(0)).seq ?? 0;
  await lua(`game.speed=${SPEED}`);
  await game.testKeepBusy(true);
  const t0 = performance.now();
  let nextLog = 0;
  while (performance.now() - t0 < SOAK_MINUTES * 60_000) {
    await Bun.sleep(2000);
    const poll = await game.poll(after, {});
    after = poll.seq ?? after;
    const wall = (performance.now() - t0) / 60_000;
    if (wall >= nextLog) {
      nextLog += 1;
      // (`__ai-engineer__`: the mod's own Lua state, where its collector mode is set and its heap is; a plain /sc is another state with a heap of 447 kb.)
      const raw = await lua('__ai-engineer__ rcon.print(game.tick .. " " .. collectgarbage("count") .. " " .. game.surfaces[1].count_entities_filtered{force="player"})');
      const [tick, kb0, entities] = raw.trim().split(/\s+/).map(Number);
      const kb = Math.floor(kb0!);
      samples.push({ wall, tick: tick!, kb: kb!, entities: entities! });
      console.log(`  soak ${wall.toFixed(1)} min: game minute ${(tick! / 3600).toFixed(1)}, heap ${kb} kb, ${entities} entities of the player's`);
    }
  }
  assert.ok(samples.length >= Math.floor(SOAK_MINUTES * 0.9), `a sample a minute (${samples.length})`);
  const third = Math.floor(samples.length / 3);
  const mean = (xs: Sample[], f: (s: Sample) => number) => xs.reduce((a, s) => a + f(s), 0) / xs.length;
  const mid = samples.slice(third, 2 * third);
  const end = samples.slice(2 * third);
  const kbMid = mean(mid, (s) => s.kb), kbEnd = mean(end, (s) => s.kb);
  const entMid = mean(mid, (s) => s.entities), entEnd = mean(end, (s) => s.entities);
  const max = Math.max(...samples.map((s) => s.kb));
  console.log(`  heap: middle third ${kbMid.toFixed(0)} kb, last third ${kbEnd.toFixed(0)} kb (max ${max}); entities ${entMid.toFixed(0)} -> ${entEnd.toFixed(0)}`);
  // (The heap may grow with the world: 10 kb an entity is far more than any data kept for one; the rest of the growth is what a leak would be.)
  const allowed = kbMid * 0.25 + Math.max(0, entEnd - entMid) * 10;
  assert.ok(kbEnd - kbMid <= allowed, `the heap grew ${(kbEnd - kbMid).toFixed(0)} kb from the middle to the last third, ${allowed.toFixed(0)} allowed with ${(entEnd - entMid).toFixed(0)} more entities`);
  console.log(`passed: ${SOAK_MINUTES} minutes of keep-busy, heap ${samples[0]!.kb} -> ${samples[samples.length - 1]!.kb} kb`);
} finally {
  await server.stop();
}
