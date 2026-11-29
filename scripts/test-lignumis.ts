// A stone-brick goal on Lignumis (no iron, copper or coal; burner parts only), keep-busy off: it's planned
// as a self-running line with this world's parts (burner drills dropping stone into stone furnaces, a
// burner inserter, a wooden chest, no pole), the drills crafted from gold plates smelted from gold ore off
// stromatolites, fueled with the world's fuel, and bricks come out into its chest with nobody carrying stone.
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
  const spawned = await game.testSpawn(undefined, "lignumis");
  assert.deepEqual([spawned.surface, spawned.planet], ["lignumis", "lignumis"], "the engineer is on Lignumis");
  // Spoiling: what's already spoiling counts, across every precursor, so nothing more is gathered.
  const spoil = (await lua('__ai-engineer__ local ap for k,v in pairs(package.loaded) do if k:find("scripts.autopilot") then ap=v end end local rec=storage.engineers[0] local e=rec.entity e.insert{name="nutrients",count=2} e.insert{name="yumako-mash",count=2} local a,why=ap.obtain(rec,{furnaces={}},"spoilage",3) e.remove_item{name="nutrients",count=2} e.remove_item{name="yumako-mash",count=2} rcon.print(tostring(a==nil).."|"..tostring(why))')).trim();
  console.log("spoiling:", spoil);
  assert.equal(spoil, "true|waiting for nutrients to spoil into spoilage", "waits on what's spoiling instead of gathering more");
  const added = (await game.tool("goal", { item: "stone-brick", per_minute: 10 })) as any;
  console.log("goal:", JSON.stringify(added.result));
  assert.ok(added.ok && added.result.status === "ACTIVE", "the brick goal is active on Lignumis");
  // Lignumis's burner drill needs gold plates: gold ore comes off stromatolites (trees, by hand; its gold
  // patch needs deep mining), smelted in a furnace fed by hand. So the goal is a line that runs by itself.
  assert.equal(added.result.fed, "by its own drills", "planned as a self-running line");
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
      const held = '__ai-engineer__ local c=storage.engineers[0].entity rcon.print(c.get_item_count("peat").." peat "..c.get_item_count("wooden-chest").." chests "..c.get_item_count("burner-inserter").." inserters "..c.get_item_count("stone-furnace").." furnaces held")';
      console.log("  build:", l.text, DEBUG ? "| " + (await lua(parts)).trim() + " | " + (await lua(held)).trim() : "");
    }
    const n = Number(await lua(brick));
    return n >= 5 ? n : null;
  }, 2000);
  const built = (await lua(parts)).trim();
  console.log("bricks in chests:", done, "|", built);
  // The goal's chests hold only bricks: burner inserters are primed with fuel when placed (with Lignumis's
  // burner leech an empty one takes peat out of its furnace and dropped some into the chest), and anything
  // else that gets in is taken out by the goal's maintenance.
  const chests = `local o={} for _,c in pairs(game.surfaces["lignumis"].find_entities_filtered{type="container",force="player"}) do local t={} for _,it in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do t[#t+1]=it.name.."="..it.count end o[#o+1]=c.name.."@"..c.position.x..","..c.position.y.."["..table.concat(t," ").."]" end rcon.print(table.concat(o," | "))`;
  console.log("chests:", (await lua(chests)).trim());
  const unprimed = Number(await lua('local n=0 for _,i in pairs(game.surfaces["lignumis"].find_entities_filtered{name="burner-inserter"}) do if i.get_fuel_inventory().is_empty() then n=n+1 end end rcon.print(n)'));
  console.log("burner inserters without fuel:", unprimed);
  const clean = await server.until("only stone-brick in the goal's chests", 120, async () => {
    const listed = (await lua(chests)).trim();
    const items = [...listed.matchAll(/([\w-]+)=\d+/g)].map((m) => m[1]);
    return listed && items.every((i) => i === "stone-brick") ? listed : null;
  }, 1000);
  console.log("chests after maintenance:", clean);
  assert.ok(clean, "the goal's chests hold only stone-brick");
  // Peat dropped into a goal chest (as a leeching inserter did) is taken out and kept as fuel.
  const peatBefore = Number(await lua('__ai-engineer__ rcon.print(storage.engineers[0].entity.get_item_count("peat"))'));
  await lua('local c=game.surfaces["lignumis"].find_entities_filtered{name="wooden-chest",force="player"}[1] c.insert{name="peat",count=3} rcon.print(1)');
  const cleaned = await server.until("the peat taken out of the goal's chest", 120, async () => {
    const listed = (await lua(chests)).trim();
    const items = [...listed.matchAll(/([\w-]+)=\d+/g)].map((m) => m[1]);
    return items.every((i) => i === "stone-brick") ? listed : null;
  }, 1000);
  console.log("chests after stray peat:", cleaned, "| peat held:", peatBefore, "->", (await lua('__ai-engineer__ rcon.print(storage.engineers[0].entity.get_item_count("peat"))')).trim());
  assert.match(built, /burner-inserter=[1-9]/, "a burner inserter");
  const final = ((await game.tool("goal", { action: "status", id: added.result.id })) as any).result;
  assert.equal(final.fed, "by its own drills");
  const drills = Number(await lua('local n=0 for _,d in pairs(game.surfaces["lignumis"].find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target if t and t.type=="furnace" then n=n+1 end end rcon.print(n)'));
  console.log("drills into furnaces:", drills);
  assert.ok(drills >= 1, "burner drills (made with gold plates) drop stone into the furnaces");
  assert.ok(!seenLog.some((t) => /feeding the stone-brick machines/.test(t)), "nobody carries stone to the furnaces");
  assert.match(built, /small-electric-pole=0/, "no poles");
  assert.match(built, / inserter=0/, "no electric inserters");
  console.log("Lignumis test passed.");
} catch (error) {
  console.error(error);
  const seen = await game.tool("observe", { radius: 16 }).catch(() => null);
  if (seen?.ok) console.error("observe:", JSON.stringify((seen.result as any).engineer).slice(0, 2000));
  console.error("events:", JSON.stringify(events).slice(-2000));
  const machines = await lua('local st={} for k,v in pairs(defines.entity_status) do st[v]=k end local o={} for _,m in pairs(game.surfaces["lignumis"].find_entities_filtered{type={"mining-drill","furnace","inserter","container"},force="player"}) do local c={} for _,i in pairs({1,2,3,4}) do local inv=m.get_inventory(i) if inv then for _,it in pairs(inv.get_contents()) do c[#c+1]=it.name.."="..it.count end end end o[#o+1]=m.name.."@"..m.position.x..","..m.position.y.." "..tostring(m.status and st[m.status]).." ["..table.concat(c," ").."]" end rcon.print(table.concat(o," | "))').catch(() => "");
  console.error("machines:", machines);
  console.error(server.log().slice(-1500));
  process.exitCode = 1;
} finally {
  await server.stop();
}
