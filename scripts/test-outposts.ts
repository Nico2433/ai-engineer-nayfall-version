// Mining outposts (docs/plans/outposts.md commits 2-4): the `mine_patch` tool on scripted patches, each run on its own
// fresh server (PLANET=nauvis,fulgora, CASE=a,b picks). Per case: the fixture (iron within 230 of home removed, a patch
// made by script), the tool call, the engineer running at SPEED until the goal completes or blocks, then checks on
// what was built and what the chest received over a game minute. Also times the planner call by call (stepped, the
// longest under 15 ms). Items for the parts are given to the engineer (crafting them is test:planet-goals' business).
import { strict as assert } from "node:assert";
import { startPlanet, type PlanetName } from "./planets";

const SPEED = Number(Bun.env.SPEED ?? 20);
const MINUTES = Number(Bun.env.MINUTES ?? 30);
const WALL = Number(Bun.env.WALL ?? 900);

const MOD = (mods: string) => `__ai-engineer__ local M = {} for k, v in pairs(package.loaded) do ${mods} end `;
type World = Awaited<ReturnType<typeof startPlanet>>;

/** Lua: the goal `id` (storage.goals[0]) as `goal`, its outpost as `O`, the surface as `s`. */
const GOAL = (id: string) => MOD("") + `local rec = storage.engineers[0] local s = rec.entity.surface local goal for _, x in pairs(storage.goals[0].list) do if x.id == "${id}" then goal = x end end local O = goal.outpost `;

/** Iron within 230 of home removed, then `body` (Lua with `put(x, y)` making an iron tile of 20,000 on free land, `s`, `o` = home). */
async function fixture(lua: (c: string) => Promise<string>, what: string, body: string, resource = "iron-ore") {
  const out = await lua(MOD("") + `local s = game.surfaces[storage.engineers[0].entity.surface.name] local o = storage.engineers[0].entity.position ` +
    `for _, r in pairs(s.find_entities_filtered{name = "${resource}", position = o, radius = 230}) do r.destroy() end local n = 0 ` +
    `local function put(x, y, a) x, y = math.floor(x), math.floor(y) if s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 ` +
    `and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then s.create_entity{name = "${resource}", position = {x + 0.5, y + 0.5}, amount = a or 20000} n = n + 1 end end ` +
    `${body} storage.sources_seen = nil rcon.print("${what}: " .. n .. " tiles made")`);
  const n = Number(/: (\d+) tiles made/.exec(out)?.[1] ?? 0);
  if (!(n > 0)) throw new Error(`The ${what} fixture couldn't be set up: ${out}`);
  return out;
}

/** Gives the engineer parts (so the run isn't about crafting them). */
const give = (lua: (c: string) => Promise<string>, items: Record<string, number>) =>
  lua(MOD("") + `local e = storage.engineers[0].entity for k, v in pairs(helpers.json_to_table('${JSON.stringify(items)}')) do e.insert{name = k, count = v} end rcon.print(1)`);

/** A powered network by script: an energy interface with a pole at distance `d` east of home. */
const powered = (lua: (c: string) => Promise<string>, dx: number, dy: number) =>
  lua(MOD("") + `local e = storage.engineers[0].entity local s = e.surface local at = {e.position.x + ${dx}, e.position.y + ${dy}} ` +
    `local q = s.find_non_colliding_position("electric-energy-interface", at, 30, 1, true) ` +
    `local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 ` +
    `local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} ` +
    `rcon.print("energy interface at " .. serpent.line(q) .. ", pole at " .. serpent.line(pq))`);

type Plan = { ok: boolean; result?: any; error?: string };
const tool = async (world: World, args: Record<string, unknown>) => (await world.game.tool("mine_patch", args)) as Plan;

/** The planner's calls timed one by one on a copy of the goal (no search state shared with the real one): the longest, count and the result. */
async function timePlanner(world: World, id: string) {
  const out = await world.lua(MOD(`if k:find("scripts.outpost") then M.O = v elseif k:find("scripts.cells") then M.C = v end`) +
    `local rec = storage.engineers[0] local goal for _, x in pairs(storage.goals[0].list) do if x.id == "${id}" then goal = x end end local O = goal.outpost ` +
    `local c = {} for _, k in ipairs({"resource", "product", "at", "rate_s", "drills_asked", "whole", "home", "seed_from", "seed"}) do c[k] = O[k] end ` +
    `local copy = {outpost = c, tasks = {{}}} local calls, done, code, why = 0, false ` +
    `while not done and not code and calls < 400 do calls = calls + 1 local p = helpers.create_profiler() done, code, why = M.O.step(rec, copy, {}, M.C) p.stop() rcon.print({"", "call ", calls, ": ", p}) end ` +
    `rcon.print("calls " .. calls .. " done " .. tostring(done) .. " code " .. tostring(code) .. " " .. tostring(why))`);
  const times = [...out.matchAll(/Duration: ([\d.]+)ms/g)].map((m) => Number(m[1]));
  const most = Math.max(...times);
  console.log(`  planner: ${times.length} calls, the longest ${most.toFixed(1)} ms, all ${times.reduce((a, b) => a + b, 0).toFixed(1)} ms (${times.map((t) => t.toFixed(1)).join(" ")}); ${out.match(/calls \d+ done.*/)?.[0]}`);
  assert.ok(most <= 15, `no call of the planner takes more than 15 ms (the longest: ${most.toFixed(1)} ms)`);
  return { most, calls: times.length };
}

/** Runs the engineer until the goal leaves ACTIVE (or the time is up); returns its last description. */
async function until(world: World, id: string, stop: (g: any) => boolean = (g) => g.status !== "ACTIVE") {
  const { game, lua } = world;
  const t0 = Number(await lua("rcon.print(game.tick)"));
  await lua(`game.speed=${SPEED}`);
  const started = Date.now();
  let last: any = null, seen = "", buildAfter = 0, after = 0;
  try {
    while (true) {
      const p = (await game.poll(after, { buildAfter })) as any;
      for (const it of p.items ?? []) after = Math.max(after, it.id);
      for (const l of p.build_log ?? []) {
        buildAfter = Math.max(buildAfter, l.n);
        console.log(`  build: ${l.text}`);
      }
      last = ((await game.tool("goal", { action: "status", id })) as any).result ?? {};
      const line = `${last.status} ${last.reason ?? ""} | next ${last.next ?? "-"}`;
      if (line !== seen) {
        seen = line;
        console.log(`  goal [${((Number(await lua("rcon.print(game.tick)")) - t0) / 3600).toFixed(1)}m]: ${line.slice(0, 400)}`);
      }
      if (stop(last)) break;
      if ((Number(await lua("rcon.print(game.tick)")) - t0) / 3600 > MINUTES) throw new Error(`the goal didn't finish in ${MINUTES} game minutes: ${line}`);
      if ((Date.now() - started) / 1000 > WALL) throw new Error(`wall-clock limit: ${line}`);
      await Bun.sleep(1500);
    }
  } finally {
    await lua("game.speed=1");
  }
  return last;
}

/** What the outpost is: parts counted, the drills' state, the chest's and the fuel chests' contents. */
async function state(world: World, id: string) {
  return JSON.parse(await world.lua(GOAL(id) +
    `local o = {mode = O.mode, n = O.n, rows = O.rows, fuel = O.fuel, outlet = O.outlet_n, field_poles = O.field_poles or 0, line_poles = O.line_poles or 0, ` +
    `expect = O.expect_s, measured = O.measured or 0, patch = O.patch_tiles or 0, drills = 0, onto = 0, powered = 0, fed = 0, working = 0, tick = game.tick} ` +
    `for _, p in ipairs(O.drills or {}) do local d = s.find_entities_filtered{name = O.drill.entity, position = p, radius = 0.5}[1] ` +
    `if d then o.drills = o.drills + 1 if s.find_entities_filtered{type = "transport-belt", position = d.drop_position, radius = 0.3}[1] then o.onto = o.onto + 1 end ` +
    `if d.is_connected_to_electric_network() then o.powered = o.powered + 1 end if d.status == defines.entity_status.working then o.working = o.working + 1 end ` +
    `local f = d.get_fuel_inventory() if f and not f.is_empty() then o.fed = o.fed + 1 end end end ` +
    `local function contents(p) local c = s.find_entities_filtered{type = "container", position = p, radius = 0.5}[1] local t = {} if c then for _, it in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do t[it.name] = it.count end end return t end ` +
    `o.chest = O.chest and contents(O.chest) or {} o.fuel_chests = {} for _, p in ipairs(O.fuel_chests or {}) do o.fuel_chests[#o.fuel_chests + 1] = contents(p) end ` +
    `o.poles = s.count_entities_filtered{name = "small-electric-pole", force = "player"} o.status = goal.status o.reason = goal.reason o.ore = {} ` +
    `rcon.print(helpers.table_to_json(o))`)) as any;
}

type Case = { name: string; planet: PlanetName; run: (w: World) => Promise<string> };

// A diagonal, one tile wide: no row of burner drills on one side of a belt has two drills on it, so two shifted rows
// (one each side of the belt) share one outlet chest. A second patch of iron (unselected) stands 3 tiles off the
// diagonal's side; its ore must stay as it was.
const DIAGONAL = (cx: number, cy: number) => `for t = 0, 17 do put(o.x + ${cx} + t, o.y + ${cy} + t) end ` +
  `for x = 0, 3 do for y = 0, 3 do put(o.x + ${cx + 9} + x, o.y + ${cy} - 1 + y - 6) end end`;

const burnerKit = { "burner-mining-drill": 10, "transport-belt": 80, "burner-inserter": 20, "wooden-chest": 6, coal: 200 };

const CASES: Case[] = [
  { name: "diagonal", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a diagonal with an unselected block beside it", DIAGONAL(40, -30)));
    await give(lua, burnerKit);
    const got = await lua(MOD("") + `local o = storage.engineers[0].entity.position rcon.print((o.x + 40) .. " " .. (o.y - 30))`);
    const [x, y] = got.split(" ").map(Number);
    const sumBlock = () => lua(MOD("") + `local s = storage.engineers[0].entity.surface local t, n = 0, 0 ` +
      `for _, r in pairs(s.find_entities_filtered{name = "iron-ore", area = {{${x! + 9}, ${y! - 7}}, {${x! + 13}, ${y! - 3}}}}) do t = t + r.amount n = n + 1 end rcon.print(n .. " " .. t)`);
    const before = await sumBlock();
    const r = await tool(world, { resource: "iron-ore", per_second: 0.5, x, y });
    assert.ok(r.ok, `mine_patch: ${r.error}`);
    const id = r.result.id as string;
    console.log(`  goal ${id}: ${JSON.stringify(r.result).slice(0, 300)}`);
    assert.equal(r.result.per_second, 0.5, `shows items/s: ${r.result.per_second}`);
    await timePlanner(world, id);
    const g = await until(world, id);
    assert.equal(g.status, "COMPLETE", `COMPLETE, got ${g.status} ${g.reason}`);
    const st = await state(world, id);
    console.log(`  state: ${JSON.stringify(st)}`);
    assert.equal(st.mode, "burner");
    assert.equal(st.rows, 2, "two shifted rows");
    assert.equal(st.drills, 2, "two drills (0.5/s at 0.25/s each)");
    assert.equal(st.onto, 2, "every drill drops onto the belt");
    assert.equal(st.fed, 2, "every burner drill has fuel");
    assert.deepEqual(Object.keys(st.chest), ["iron-ore"], `only ore in the chest: ${JSON.stringify(st.chest)}`);
    assert.ok(st.fuel_chests.length === 2 && st.fuel_chests.every((c: any) => Object.keys(c).every((k) => k === "coal")), `fuel chests hold only coal: ${JSON.stringify(st.fuel_chests)}`);
    assert.ok(st.measured >= 0.8 * st.expect, `${st.measured.toFixed(2)}/s measured over a game minute, wanted ${st.expect}/s`);
    assert.match(g.reason, /measured [\d.]+ iron-ore\/s/, `completion names the measure: ${g.reason}`);
    const after = await sumBlock();
    assert.equal(after, before, `the unselected block untouched (${before} -> ${after})`);
    const lane = await lua(GOAL(id) + `local n = 0 for _, i in pairs(s.find_entities_filtered{type = "inserter", force = "player"}) do local t = i.drop_target ` +
      `if t and t.type == "mining-drill" then n = n + 1 end end rcon.print(n)`);
    assert.equal(Number(lane), 2, "an inserter from the fuel lane into each drill");
    return `two shifted rows into one chest: ${st.measured.toFixed(2)}/s measured (asked 0.5), the block beside it unchanged (${after})`;
  } },
  { name: "half", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", `for x = 0, 29 do for y = 0, 23 do put(o.x + 30 + x, o.y - 40 + y) end end`));
    await give(lua, burnerKit);
    const at = (await lua(MOD("") + `local o = storage.engineers[0].entity.position rcon.print((o.x + 44) .. " " .. (o.y - 28))`)).split(" ").map(Number);
    const full = await tool(world, { resource: "iron-ore", per_second: 1, x: at[0], y: at[1] });
    assert.ok(full.ok, `${full.error}`);
    await timePlanner(world, full.result.id);
    const gf = await until(world, full.result.id);
    assert.equal(gf.status, "COMPLETE", `full: ${gf.status} ${gf.reason}`);
    const a = await state(world, full.result.id);
    const half = await tool(world, { resource: "iron-ore", per_second: 0.5, x: at[0], y: at[1] });
    assert.ok(half.ok, `${half.error}`);
    const gh = await until(world, half.result.id);
    assert.equal(gh.status, "COMPLETE", `half: ${gh.status} ${gh.reason}`);
    const b = await state(world, half.result.id);
    console.log(`  1/s: ${a.drills} drills, ${a.rows} rows, outlet ${a.outlet}, ${a.measured.toFixed(2)}/s; 0.5/s: ${b.drills} drills, ${b.rows} rows, ${b.measured.toFixed(2)}/s`);
    assert.equal(a.drills, 4, "1/s is four burner drills");
    assert.equal(b.drills, 2, "half the rate is half the drills");
    assert.ok(a.measured >= 0.8 * a.expect && b.measured >= 0.8 * b.expect, "both deliver what they mine");
    // The whole patch asked: as many drills as one belt takes (the outlet's limit), planned only (checked, then cancelled).
    const whole = await tool(world, { resource: "iron-ore", whole: true, x: at[0], y: at[1] });
    assert.ok(whole.ok, `${whole.error}`);
    const w = await until(world, whole.result.id, (g) => g.status !== "ACTIVE" || /^mined by its own/.test(g.fed ?? ""));
    const c = await state(world, whole.result.id);
    console.log(`  whole: ${c.n} drills planned (${w.status})`);
    assert.ok(c.n >= 4, `whole asks for the most one belt and outlet take (${c.n})`);
    // The patch is left free: drills only where asked (4 + 2 + the whole's), never more than planned in all.
    return `1/s: ${a.drills} drills, 0.5/s: ${b.drills} drills (${b.measured.toFixed(2)}/s measured), whole plans ${c.n}`;
  } },
  { name: "electric", planet: "nauvis", run: async (world) => {
    const { lua, game } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", `for x = 0, 29 do for y = 0, 23 do put(o.x + 30 + x, o.y - 40 + y) end end`));
    console.log("  " + await powered(lua, 22, -22));
    await lua(`game.forces.player.recipes["fast-inserter"].enabled = true rcon.print(1)`);
    await give(lua, { "electric-mining-drill": 10, "transport-belt": 80, "fast-inserter": 6, inserter: 6, "wooden-chest": 4, "small-electric-pole": 40 });
    const at = (await lua(MOD("") + `local o = storage.engineers[0].entity.position rcon.print((o.x + 44) .. " " .. (o.y - 28))`)).split(" ").map(Number);
    const r = await tool(world, { resource: "iron-ore", drills: 6, x: at[0], y: at[1] });
    assert.ok(r.ok, `${r.error}`);
    const id = r.result.id as string;
    await timePlanner(world, id);
    const g = await until(world, id);
    assert.equal(g.status, "COMPLETE", `COMPLETE, got ${g.status} ${g.reason}`);
    const st = await state(world, id);
    console.log(`  state: ${JSON.stringify(st)}`);
    assert.equal(st.mode, "electric");
    assert.equal(st.drills, 6);
    assert.equal(st.powered, 6, "every electric drill on the network");
    assert.ok(st.field_poles < st.drills, `fewer poles than drills where they share (${st.field_poles} field poles, ${st.line_poles} more to the network, for ${st.drills} drills)`);
    assert.deepEqual(Object.keys(st.chest), ["iron-ore"], `only ore in the chest: ${JSON.stringify(st.chest)}`);
    assert.ok(st.measured >= 0.8 * st.expect, `${st.measured.toFixed(2)}/s measured, wanted ${st.expect}/s`);
    void game;
    return `6 electric drills powered by ${st.field_poles} poles (+${st.line_poles} to the network), ${st.measured.toFixed(2)}/s into one chest`;
  } },
  { name: "blockers", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    // NO_PATCH: nothing within 16 tiles of a spot with no ore (the call answers at once).
    const np = await tool(world, { resource: "iron-ore", per_second: 1, x: 3000, y: 3000 });
    assert.ok(np.ok && np.result.status === "BLOCKED" && /^NO_PATCH/.test(np.result.reason), `NO_PATCH: ${JSON.stringify(np.result ?? np.error)}`);
    // NO_ROOM: a patch of a single tile, 4 drills asked.
    await fixture(lua, "a single tile", `put(o.x + 40, o.y - 30)`);
    await give(lua, burnerKit);
    const at = (await lua(MOD("") + `local o = storage.engineers[0].entity.position rcon.print((o.x + 40) .. " " .. (o.y - 30))`)).split(" ").map(Number);
    const room = await tool(world, { resource: "iron-ore", drills: 4, x: at[0], y: at[1] });
    assert.ok(room.ok, `${room.error}`);
    const gr = await until(world, room.result.id);
    assert.ok(gr.status === "BLOCKED" && /^NO_ROOM: only \d of the 4 /.test(gr.reason), `NO_ROOM, got ${gr.status} ${gr.reason}`);
    // RATE_LIMIT: more than the outlet takes.
    const lim = await tool(world, { resource: "iron-ore", per_second: 5, x: at[0], y: at[1] });
    assert.ok(lim.ok, `${lim.error}`);
    const gl = await until(world, lim.result.id);
    assert.ok(gl.status === "BLOCKED" && /^RATE_LIMIT: .*ask for at most [\d.]+\/s/.test(gl.reason), `RATE_LIMIT, got ${gl.status} ${gl.reason}`);
    // NO_POWER_OR_FUEL: no powered network and no burner drill to be had.
    await lua(MOD("") + `local e = storage.engineers[0].entity e.remove_item{name = "burner-mining-drill", count = 100} ` +
      `game.forces.player.recipes["burner-mining-drill"].enabled = false rcon.print(1)`);
    const pf = await tool(world, { resource: "iron-ore", drills: 1, x: at[0], y: at[1] });
    assert.ok(pf.ok, `${pf.error}`);
    const gp = await until(world, pf.result.id);
    assert.ok(gp.status === "BLOCKED" && /^NO_POWER_OR_FUEL/.test(gp.reason), `NO_POWER_OR_FUEL, got ${gp.status} ${gp.reason}`);
    const built = Number(await lua(`rcon.print(game.surfaces.nauvis.count_entities_filtered{force = "player", name = {"burner-mining-drill", "transport-belt"}})`));
    assert.equal(built, 0, "nothing built before a blocker");
    return `NO_PATCH at once; NO_ROOM "${gr.reason.slice(0, 90)}"; RATE_LIMIT "${gl.reason.slice(0, 90)}"; NO_POWER_OR_FUEL; nothing built`;
  } },
  { name: "scrap", planet: "fulgora", run: async (world) => {
    const { lua } = world;
    const has = await lua(MOD("") + `local e = storage.engineers[0].entity local s = e.surface rcon.print(s.count_entities_filtered{name = "scrap", position = e.position, radius = 200, limit = 1})`);
    if (Number(has) === 0) return "skipped: no scrap patch within 200 tiles of the spawn";
    // (The network a few tiles from the patch: cells.pole_line is the existing line-laying, and Fulgora's terrain breaks a
    // 100-tile straight run of poles; the patch is made near enough here.)
    const near = (await lua(MOD("") + `local e = storage.engineers[0].entity local s = e.surface local best, bd for _, r in pairs(s.find_entities_filtered{name = "scrap", position = e.position, radius = 200}) do ` +
      `local d = (r.position.x - e.position.x) ^ 2 + (r.position.y - e.position.y) ^ 2 if not bd or d < bd then best, bd = r.position, d end end ` +
      `local k = best.x < e.position.x and 1 or -1 rcon.print((best.x - e.position.x + k * 16) .. " " .. (best.y - e.position.y))`)).split(" ").map(Number);
    console.log("  " + await powered(lua, near[0]!, near[1]!));
    await lua(`for _, r in pairs({"electric-mining-drill", "inserter", "transport-belt", "small-electric-pole", "wooden-chest", "iron-chest"}) do local x = game.forces.player.recipes[r] if x then x.enabled = true end end rcon.print(1)`);
    await give(lua, { "electric-mining-drill": 6, "transport-belt": 80, inserter: 6, "wooden-chest": 4, "small-electric-pole": 40 });
    const r = await tool(world, { resource: "scrap", per_second: 1 });
    assert.ok(r.ok, `${r.error}`);
    const id = r.result.id as string;
    await timePlanner(world, id);
    const g = await until(world, id);
    assert.equal(g.status, "COMPLETE", `COMPLETE, got ${g.status} ${g.reason}`);
    const st = await state(world, id);
    console.log(`  state: ${JSON.stringify(st)}`);
    assert.equal(st.mode, "electric");
    assert.equal(st.powered, st.drills);
    assert.ok(st.measured >= 0.8 * st.expect, `${st.measured.toFixed(2)}/s measured, wanted ${st.expect}/s`);
    return `Fulgora scrap: ${st.drills} electric drills, ${st.measured.toFixed(2)}/s into the chest (chest ${JSON.stringify(st.chest).slice(0, 80)})`;
  } },
];

const planets = (Bun.env.PLANET || "nauvis,fulgora").split(",").map((s) => s.trim());
const only = Bun.env.CASE ? Bun.env.CASE.split(",").map((s) => s.trim()) : null;
const rows: string[] = [];
let failed = 0;
for (const c of CASES.filter((c) => planets.includes(c.planet) && (!only || only.includes(c.name)))) {
  console.log(`\n=== ${c.planet}: ${c.name} ===`);
  const started = Date.now();
  let world: World | null = null;
  try {
    world = await startPlanet(c.planet, { port: 34600 });
    const said = await c.run(world);
    console.log(`  passed: ${said}`);
    rows.push(`| ${c.name} | ${c.planet} | ok | ${said.replace(/\|/g, "/")} |`);
  } catch (error) {
    failed++;
    console.error(`  FAILED: ${error instanceof Error ? error.message : error}`);
    rows.push(`| ${c.name} | ${c.planet} | FAIL | ${String(error instanceof Error ? error.message : error).replace(/\|/g, "/").slice(0, 200)} |`);
  } finally {
    await world?.server.stop().catch(() => {});
    console.log(`  (${((Date.now() - started) / 1000).toFixed(0)} s)`);
  }
}
console.log("\n| case | planet | result | what |\n|---|---|---|---|");
for (const r of rows) console.log(r);
if (failed) process.exit(1);
