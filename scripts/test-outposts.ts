// Mining outposts (docs/plans/outposts.md commits 2-4): the `mine_patch` tool on scripted patches, each run on its own
// fresh server (PLANET=nauvis,fulgora, CASE=a,b picks). Per case: the fixture (iron within 230 of home removed, a patch
// made by script), the tool call, the engineer running at SPEED until the goal completes or blocks, then checks on
// what was built and what the chest received over a game minute. Also times the planner call by call (stepped, the
// longest under 15 ms). Items for the parts are given to the engineer (crafting them is test:planet-goals' business).
import { strict as assert } from "node:assert";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startPlanet, type PlanetName } from "./planets";
import { startServer } from "./factorio";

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
  // (A copy of the goal in storage, stepped in batches of calls: an rcon answer holds about 4 KB.)
  await world.lua(MOD("") + `local goal for _, x in pairs(storage.goals[0].list) do if x.id == "${id}" then goal = x end end local O = goal.outpost local c = {} ` +
    `for _, k in ipairs({"resource", "product", "at", "rate_s", "drills_asked", "whole", "home", "seed_from", "seed"}) do c[k] = O[k] end storage.test_copy = {outpost = c, tasks = {{}}, trace = {}} storage.test_calls = 0 rcon.print(1)`);
  const times: number[] = [];
  const slow: string[] = [];
  let result = "";
  for (let batch = 0; batch < 20 && !result; batch++) {
    const out = await world.lua(MOD(`if k:find("scripts.outpost") then M.O = v elseif k:find("scripts.cells") then M.C = v end`) +
      `local rec = storage.engineers[0] local copy = storage.test_copy local done, code, why, n = false, nil, nil, 0 ` +
      `while not done and not code and n < 40 and storage.test_calls < 600 do n = n + 1 storage.test_calls = storage.test_calls + 1 local Oc = copy.outpost local st = Oc.search and (Oc.search.stage .. tostring(Oc.search.phase or "")) or (Oc.mode and "mode" or (Oc.pre and (Oc.pre.mode and (Oc.kit_belt and "kit-final" or Oc.kit_tmp and "kit-belt" or Oc.kit_ins and "kit-tmp" or Oc.kit_names and "kit-ins" or Oc.kit_b and "kit-ins0" or "kit-cell") or "drill") or (Oc.seed and "pick" or "seed"))) ` +
        `local p = helpers.create_profiler() done, code, why = M.O.step(rec, copy, {}, M.C) p.stop() rcon.print({"", "call ", storage.test_calls, " ", st, ": ", p}) end ` +
      `if done or code or storage.test_calls >= 600 then rcon.print("END done " .. tostring(done) .. " code " .. tostring(code) .. " calls " .. storage.test_calls .. " " .. tostring(why)) end`);
    for (const m of out.matchAll(/call (\d+) (\S+): .*?Duration: ([\d.]+)ms/g)) {
      times.push(Number(m[3]));
      if (Number(m[3]) > 2.5) slow.push(`${m[2]}#${m[1]} ${m[3]}`);
    }
    result = out.match(/END .*/)?.[0] ?? "";
  }
  if (slow.length) console.log(`  slow calls: ${slow.join(", ")}`);
  assert.match(result, /^END done true/, `the planner copy reached a layout: ${result}`);
  assert.ok(times.length > 0, "the planner's calls were timed");
  const most = Math.max(...times);
  const sorted = [...times].sort((a, b) => a - b);
  console.log(`  planner: ${times.length} calls, the longest ${most.toFixed(1)} ms, p95 ${sorted[Math.floor(sorted.length * 0.95)]!.toFixed(1)} ms, all ${times.reduce((a, b) => a + b, 0).toFixed(1)} ms; ${result}`);
  // (Each call is one slice of the tick's shared budget, as fluid_line's: the second longest under 3 ms and the longest under 6, a
  // single sample over 3 ms in some hundreds being the host's jitter.)
  const second = sorted.length > 1 ? sorted[sorted.length - 2]! : most;
  assert.ok(second <= 3 && most <= 6, `no call of the planner takes long: the longest ${most.toFixed(1)} ms, the second ${second.toFixed(1)} (limits 6 and 3)`);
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
      for (const it of p.items ?? []) {
        after = Math.max(after, it.id);
        // (What the owner and the model are told says rates per second: no event, news or chat line per minute.)
        assert.ok(!/\/min\b|per minute/.test(JSON.stringify(it)), `an event says a rate per minute: ${JSON.stringify(it).slice(0, 300)}`);
      }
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


const status = async (world: World, id: string) => (((await world.game.tool("goal", { action: "status", id })) as any).result ?? {}) as any;
/** Runs the game (at speed) until `check` answers; polls the mod too, as a running game does. */
async function waitFor<T>(world: World, what: string, seconds: number, check: () => Promise<T | false | null | undefined>, speed = SPEED) {
  await world.lua(`game.speed=${speed}`);
  try {
    return await world.server.until(what, seconds, async () => {
      await world.game.poll(0, {}).catch(() => {});
      return check();
    }, 400);
  } finally {
    await world.lua("game.speed=1");
  }
}
/** Lua: every part (item, position) of goal `id` as plain text, and its outpost's boxes. */
const placesOf = async (world: World, id: string) =>
  JSON.parse(await world.lua(GOAL(id) + `local o = {} for i, pl in ipairs(O.places or {}) do o[#o + 1] = {entity = prototypes.item[pl[1]].place_result.name, x = pl[2].position.x, y = pl[2].position.y, d = pl[2].direction or 0} end ` +
    `rcon.print(helpers.table_to_json({parts = o, boxes = O.boxes or {}, units = O.units or {}}))`)) as { parts: { entity: string; x: number; y: number; d: number }[]; boxes: any[]; units: Record<string, number> };
const overlap = (a: any, b: any) => a.left_top.x < b.right_bottom.x && b.left_top.x < a.right_bottom.x && a.left_top.y < b.right_bottom.y && b.left_top.y < a.right_bottom.y;
const homeAt = async (lua: (c: string) => Promise<string>, dx: number, dy: number) =>
  (await lua(MOD("") + `local o = storage.engineers[0].entity.position rcon.print((o.x + ${dx}) .. " " .. (o.y + ${dy}))`)).split(" ").map(Number) as [number, number];
const BLOCK = `for x = 0, 29 do for y = 0, 23 do put(o.x + 30 + x, o.y - 40 + y) end end`;
const kits2 = { "burner-mining-drill": 20, "transport-belt": 120, "burner-inserter": 40, "wooden-chest": 12, coal: 400 };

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
    // (Copper just outside the block's west and north edges: within an edge drill's 5x5 mining area, outside its 3x3 body.)
    await lua(MOD("") + `local s = storage.engineers[0].entity.surface local o = storage.engineers[0].entity.position local n = 0 for i = 0, 29 do ` +
      `s.create_entity{name = "copper-ore", position = {o.x + 29.5, o.y - 40 + i + 0.5}, amount = 20000} s.create_entity{name = "copper-ore", position = {o.x + 30 + i + 0.5, o.y - 40.5}, amount = 20000} end rcon.print(1)`);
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
    const mixed = await lua(GOAL(id) + `local bad = 0 local r = prototypes.entity[O.drill.entity].mining_drill_radius for _, p in ipairs(O.drills) do ` +
      `bad = bad + s.count_entities_filtered{name = "copper-ore", area = {{p.x - r, p.y - r}, {p.x + r, p.y + r}}} end rcon.print(bad)`);
    assert.equal(Number(mixed), 0, "no drill's mining area reaches the copper just outside the block's edge");
    void game;
    return `6 electric drills powered by ${st.field_poles} poles (+${st.line_poles} to the network), ${st.measured.toFixed(2)}/s into one chest`;
  } },
  { name: "blockers", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    // NO_PATCH: nothing within 16 tiles of a spot with no ore (the call answers at once).
    const np = await tool(world, { resource: "iron-ore", per_second: 1, x: 3000, y: 3000 });
    assert.ok(np.ok && np.result.status === "BLOCKED" && /^NO_PATCH/.test(np.result.reason), `NO_PATCH: ${JSON.stringify(np.result ?? np.error)}`);
    // UNSUPPORTED: a fluid resource and one needing a fluid to mine (an ore-only chest takes neither).
    for (const res of ["crude-oil", "uranium-ore"]) {
      const un = await tool(world, { resource: res, per_second: 1 });
      assert.ok(un.ok && un.result.status === "BLOCKED" && /^UNSUPPORTED/.test(un.result.reason), `UNSUPPORTED ${res}: ${JSON.stringify(un.result ?? un.error)}`);
    }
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
  // Two goals at once on one patch (claims): each searches while the other's layout isn't published yet, so the first to
  // publish must keep the second off (every owner's reservations, poles included, read again at publishing).
  { name: "claims", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", BLOCK));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 44, -28);
    const a = await tool(world, { resource: "iron-ore", per_second: 1, x, y });
    const b = await tool(world, { resource: "iron-ore", per_second: 0.75, x, y });
    assert.ok(a.ok && b.ok, `${a.error} ${b.error}`);
    const ga = await until(world, a.result.id);
    const gb = await until(world, b.result.id);
    assert.equal(ga.status, "COMPLETE", `first: ${ga.status} ${ga.reason}`);
    assert.equal(gb.status, "COMPLETE", `second: ${gb.status} ${gb.reason}`);
    const A = await placesOf(world, a.result.id), B = await placesOf(world, b.result.id);
    const seen = new Set(A.parts.map((p) => `${p.x},${p.y}`));
    const same = B.parts.filter((p) => seen.has(`${p.x},${p.y}`));
    assert.equal(same.length, 0, `no spot is in both outposts: ${JSON.stringify(same)}`);
    for (const ba of A.boxes) for (const bb of B.boxes) assert.ok(!overlap(ba, bb), "the outposts' reserved boxes don't overlap");
    const sa = await state(world, a.result.id), sb = await state(world, b.result.id);
    assert.equal([sa.drills, sb.drills].join(), "4,3", "4 and 3 burner drills");
    return `two goals at once on one patch: ${A.parts.length} + ${B.parts.length} parts, none shared, boxes apart, ${sa.measured.toFixed(2)}/s and ${sb.measured.toFixed(2)}/s`;
  } },
  // A part of the outpost's replaced by someone else's entity of the same name mid-build: never taken for ours.
  { name: "replaced", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", BLOCK));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 44, -28);
    const r = await tool(world, { resource: "iron-ore", per_second: 1, x, y });
    assert.ok(r.ok, `${r.error}`);
    const id = r.result.id as string;
    await world.lua("game.speed=1");
    await world.server.until("the layout planned", 120, async () => ((await placesOf(world, id)).parts.length > 0 ? true : null), 100);
    await world.game.tool("goal", { action: "pause", id });
    // (The last inserter that isn't there yet: a same-name entity of the player force the engineer didn't build.)
    const spot = JSON.parse(await lua(GOAL(id) + `local at for i = #O.places, 1, -1 do local pl = O.places[i] local name = prototypes.item[pl[1]].place_result.name ` +
      `if name == "burner-inserter" and not s.find_entities_filtered{name = name, position = pl[2].position, radius = 0.6}[1] then at = {i = i, x = pl[2].position.x, y = pl[2].position.y, d = pl[2].direction or 0} break end end ` +
      `if at then s.create_entity{name = "burner-inserter", position = at, direction = at.d * 4, force = "player"} end rcon.print(helpers.table_to_json(at or {}))`)) as any;
    assert.ok(spot.x !== undefined, "an inserter still to build was found to replace");
    await world.game.tool("goal", { action: "resume", id });
    const g = await until(world, id);
    console.log(`  goal: ${g.status} ${g.reason}`);
    assert.ok(g.status === "BLOCKED" && /^PART_REPLACED: a burner-inserter the engineer didn't build stands at/.test(g.reason), `PART_REPLACED, got ${g.status} ${g.reason}`);
    const P = await placesOf(world, id);
    assert.equal(P.units[String(spot.i)], undefined, "the same-name replacement isn't bound to the outpost's part");
    return `a same-name burner inserter put at an unbuilt spot is not adopted: ${g.reason.slice(0, 110)}`;
  } },
  // The chest's room: filled before verification, drained, filled again after COMPLETE; a part lost meanwhile is repaired.
  { name: "output", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", BLOCK));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 44, -28);
    const r = await tool(world, { resource: "iron-ore", per_second: 0.5, x, y });
    assert.ok(r.ok, `${r.error}`);
    const id = r.result.id as string;
    const full = (fill: boolean) => lua(GOAL(id) + `local c = s.find_entities_filtered{name = O.kit.chest, position = O.chest, radius = 0.6}[1] if not c then rcon.print("none") return end ` +
      `local inv = c.get_inventory(defines.inventory.chest) ${fill ? `while inv.can_insert{name = O.product, count = 1} do inv.insert{name = O.product, count = 50} end rcon.print("filled")` : `c.clear_items_inside() rcon.print("drained")`}`);
    const events = async (code: string) => Number(await lua(GOAL(id) + `local n = 0 for _, ev in ipairs(storage.events) do if ev.kind == "goal_blocked" and ev.data.goal == "${id}" and ev.data.result:find("^${code}") then n = n + 1 end end rcon.print(n)`));
    await waitFor(world, "the chest built", 240, async () => ((await lua(GOAL(id) + `rcon.print(s.find_entities_filtered{name = O.kit.chest, position = O.chest or {0, 0}, radius = 0.6}[1] and 1 or 0)`)) === "1" ? true : null));
    assert.equal(await full(true), "filled");
    const g1 = await waitFor(world, "OUTPUT_FULL reported", 240, async () => { const g = await status(world, id); return /^OUTPUT_FULL: the wooden-chest at \(-?\d+,-?\d+\)/.test(g.problem ?? "") ? g : null; });
    console.log(`  problem: ${g1.problem}`);
    // Full: said once, no fuel trips, a part lost is put back (and the goal isn't complete: nothing was delivered).
    await lua(GOAL(id) + `local d = s.find_entities_filtered{name = "burner-inserter", position = O.chest, radius = 3}[1] if d then d.destroy() end rcon.print(1)`);
    let trips = 0;
    await world.lua("game.speed=20");
    for (let i = 0; i < 25; i++) {
      const job = await lua(MOD("") + `local rec = storage.engineers[0] rcon.print(rec.job and rec.job.describe or "-")`);
      if (/filling the iron-ore outpost's fuel chests/.test(job)) trips++;
      await Bun.sleep(300);
    }
    await world.lua("game.speed=1");
    assert.equal(trips, 0, "no fuel trips while the chest is full");
    assert.equal(await events("OUTPUT_FULL"), 1, "OUTPUT_FULL said once");
    const back = await lua(GOAL(id) + `rcon.print(s.count_entities_filtered{name = "burner-inserter", position = O.chest, radius = 3})`);
    assert.ok(Number(back) >= 1, `the part lost was put back (${back} inserters by the chest)`);
    assert.notEqual((await status(world, id)).status, "COMPLETE", "not complete while it delivers nothing");
    assert.equal(await full(false), "drained");
    const g2 = await waitFor(world, "COMPLETE after the drain", 400, async () => { const g = await status(world, id); return g.status === "COMPLETE" ? g : null; });
    // After COMPLETE: full again -> operating status says so, the goal stays COMPLETE (history), said again once.
    assert.equal(await full(true), "filled");
    const g3 = await waitFor(world, "operating OUTPUT_FULL after COMPLETE", 240, async () => { const g = await status(world, id); return g.operating === "OUTPUT_FULL" ? g : null; });
    assert.equal(g3.status, "COMPLETE", "the goal stays COMPLETE: that is history");
    assert.match(g3.problem ?? "", /^OUTPUT_FULL: /);
    assert.equal(await events("OUTPUT_FULL"), 2, "said again once for the second time it filled");
    assert.equal(await full(false), "drained");
    const g4 = await waitFor(world, "running again", 240, async () => { const g = await status(world, id); return g.operating === undefined || g.operating === "RUNNING" ? g : null; });
    return `full before verification: "${g1.problem?.slice(0, 60)}" said once, no fuel trips, lost part put back, COMPLETE after the drain (${g2.status}); full after COMPLETE: operating OUTPUT_FULL with status ${g3.status}, said twice in all, running again (${g4.operating ?? "RUNNING"})`;
  } },
  // Buildings beside a layout that would feed it or drain it: a live belt pointing into its first belt tile.
  { name: "leak", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", BLOCK));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 44, -28);
    const first = await tool(world, { resource: "iron-ore", drills: 2, x, y });
    assert.ok(first.ok, `${first.error}`);
    await world.lua("game.speed=1");
    await world.server.until("planned", 120, async () => ((await placesOf(world, first.result.id)).parts.length > 0 ? true : null), 100);
    await world.game.tool("goal", { action: "pause", id: first.result.id });
    await world.game.tool("goal", { action: "cancel", id: first.result.id });
    const old = await placesOf(world, first.result.id);
    // The engineer's builds taken down, then a live belt put behind the first belt tile, pointing into it.
    const made = await lua(GOAL(first.result.id) + `local cleared = 0 for _, ent in pairs(s.find_entities_filtered{force = "player"}) do if ent.type ~= "character" and ent.type ~= "resource" then ent.destroy() cleared = cleared + 1 end end ` +
      `local pl for _, p in ipairs(O.places) do if prototypes.item[p[1]].place_result.type == "transport-belt" then pl = p break end end ` +
      `local V = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}} local d = pl[2].direction or 0 local v = V[d] local at = {x = pl[2].position.x - v[1], y = pl[2].position.y - v[2]} ` +
      `local f = s.create_entity{name = "transport-belt", position = at, direction = d * 4, force = "player"} rcon.print(cleared .. " cleared; foreign belt " .. tostring(f ~= nil) .. " at " .. serpent.line(at))`);
    console.log(`  ${made}`);
    assert.match(made, /foreign belt true/);
    const leak = await lua(GOAL(first.result.id) + `local M = {} for k, v in pairs(package.loaded) do if k:find("scripts.outpost") then M.O = v end end local parts = {} ` +
      `for _, pl in ipairs(O.places) do local e = prototypes.item[pl[1]].place_result.name parts[#parts + 1] = {e, pl[2].position, pl[2].direction or 0} end rcon.print(tostring(M.O.leaks(s, parts, O.area)))`);
    assert.match(leak, /^a transport-belt at .* feeds into it/, `the old layout is seen to be fed by the live belt: ${leak}`);
    const second = await tool(world, { resource: "iron-ore", drills: 2, x, y });
    assert.ok(second.ok, `${second.error}`);
    await world.server.until("replanned", 120, async () => ((await placesOf(world, second.result.id)).parts.length > 0 ? true : null), 100);
    await world.game.tool("goal", { action: "pause", id: second.result.id });
    const fresh = await lua(GOAL(second.result.id) + `local M = {} for k, v in pairs(package.loaded) do if k:find("scripts.outpost") then M.O = v end end local parts = {} ` +
      `for _, pl in ipairs(O.places) do local e = prototypes.item[pl[1]].place_result.name parts[#parts + 1] = {e, pl[2].position, pl[2].direction or 0} end rcon.print(tostring(M.O.leaks(s, parts, O.area)))`);
    assert.equal(fresh, "nil", `the new layout isn't fed or drained by the live belt: ${fresh}`);
    const NEW = await placesOf(world, second.result.id);
    const keys = (p: typeof old) => new Set(p.parts.filter((q) => q.entity === "transport-belt").map((q) => `${q.x},${q.y}`));
    const ko = keys(old), kn = keys(NEW);
    assert.ok([...kn].some((k) => !ko.has(k)), "the new layout's belt isn't the old one");
    return `the layout fed by a live belt is seen (${leak.slice(0, 70)}); the replan avoids it (leaks: ${fresh})`;
  } },
  // Patch keys on both sides of |y| = 32768: planned only (the engineer isn't sent there).
  { name: "far", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    await give(lua, kits2);
    const out: string[] = [];
    for (const [cy, label] of [[32768, "south"], [-32768, "north"]] as [number, string][]) {
      const made = await lua(MOD("") + `local s = storage.engineers[0].entity.surface s.request_to_generate_chunks({0, ${cy}}, 3) s.force_generate_chunk_requests() local n = 0 for _, r in pairs(s.find_entities_filtered{type = "resource", area = {{-60, ${cy - 60}}, {60, ${cy + 60}}}}) do r.destroy() end ` +
        `for x = -8, 8 do for y = ${cy - 12}, ${cy + 12} do if s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then ` +
        `s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 20000} n = n + 1 end end end rcon.print(n)`);
      assert.ok(Number(made) > 100, `a patch made across y=${cy} (${made} tiles)`);
      const r = await tool(world, { resource: "iron-ore", drills: 4, x: 0, y: cy });
      assert.ok(r.ok, `${r.error}`);
      const id = r.result.id as string;
      const g = await until(world, id, (st) => st.status !== "ACTIVE" || /^mined by its own/.test(st.fed ?? ""));
      assert.equal(g.status, "ACTIVE", `planned: ${g.status} ${g.reason}`);
      const on = await lua(GOAL(id) + `local n, ok = 0, 0 for _, p in ipairs(O.drills) do n = n + 1 if s.count_entities_filtered{name = "iron-ore", area = {{p.x - 1, p.y - 1}, {p.x + 1, p.y + 1}}} == 4 and math.abs(p.y - ${cy}) < 14 then ok = ok + 1 end end ` +
        `rcon.print(n .. " " .. ok .. " " .. O.drills[1].y)`);
      const [n, ok] = on.split(" ").map(Number);
      assert.ok(n === 4 && ok === 4, `${label}: 4 drills, each fully on ore near y=${cy}: ${on}`);
      await world.game.tool("goal", { action: "cancel", id });
      out.push(`${label} (y ${on.split(" ")[2]})`);
    }
    return `planned on both sides of |y|=32768: ${out.join(", ")}`;
  } },
  // Electric can't be routed (a wall ring round the patch with a gap on the far side): burner drills instead.
  { name: "fallback", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 12x12 block", `for x = 0, 11 do for y = 0, 11 do put(o.x + 40 + x, o.y - 30 + y) end end`));
    // (A ring of wall 10 thick round the block, 6 clear of it, with a gap on the west side for the engineer: a pole's wire
    // spans 7.5, so a thinner wall would be hopped.)
    await lua(MOD("") + `local s = storage.engineers[0].entity.surface local o = storage.engineers[0].entity.position local x0, y0, x1, y1 = o.x + 40 - 16, o.y - 30 - 16, o.x + 52 + 16, o.y - 30 + 12 + 16 ` +
      `for x = math.floor(x0), math.floor(x1) do for y = math.floor(y0), math.floor(y1) do local edge = x < x0 + 10 or x >= x1 - 10 or y < y0 + 10 or y >= y1 - 10 local gap = x < x0 + 10 and y > (y0 + y1) / 2 - 3 and y < (y0 + y1) / 2 + 3 ` +
      `if edge and not gap then s.create_entity{name = "stone-wall", position = {x + 0.5, y + 0.5}, force = "neutral"} end end end rcon.print(1)`);
    console.log("  " + await powered(lua, 80, -24));
    await lua(`game.forces.player.recipes["fast-inserter"].enabled = true rcon.print(1)`);
    await give(lua, { ...kits2, "electric-mining-drill": 6, "fast-inserter": 4, inserter: 4, "small-electric-pole": 40 });
    const [x, y] = await homeAt(lua, 46, -24);
    const r = await tool(world, { resource: "iron-ore", per_second: 0.5, x, y });
    assert.ok(r.ok, `${r.error}`);
    const id = r.result.id as string;
    // (Obstructed poles: every electric layout's line is tried and fails, then the burner search runs: each call timed.)
    await timePlanner(world, id);
    const g = await until(world, id);
    assert.equal(g.status, "COMPLETE", `COMPLETE, got ${g.status} ${g.reason}`);
    const st = await state(world, id);
    const full = await status(world, id);
    assert.equal(st.mode, "burner", "burner drills after the routing failed");
    assert.ok((full.plan ?? []).some((t: string) => /electric drills can't be powered .*trying burner drills/.test(t)), `the plan says electric was tried: ${JSON.stringify(full.plan)}`);
    return `electric routing failed (a wall ring), burner drills built: ${st.measured.toFixed(2)}/s into the chest`;
  } },
  // Two goals at once on a dense large patch, planning through the real decision path (cells.decide with the engineer's
  // survey), tick by tick with the game paused: the worst tick and the 95th percentile of the planning calls.
  { name: "budget", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "an 80x80 block with walls on a lattice", `for x = 0, 79 do for y = 0, 79 do put(o.x + 30 + x, o.y - 100 + y) end end ` +
      `for x = 3, 79, 7 do for y = 3, 79, 7 do s.create_entity{name = "stone-wall", position = {o.x + 30 + x + 0.5, o.y - 100 + y + 0.5}, force = "neutral"} end end`));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 70, -60);
    const a = await tool(world, { resource: "iron-ore", drills: 5, x, y });
    const b = await tool(world, { resource: "iron-ore", drills: 4, x: x + 6, y: y + 6 });
    assert.ok(a.ok && b.ok, `${a.error} ${b.error}`);
    // (The planner's own calls on the dense patch, apart from the decision pass's survey.)
    await timePlanner(world, a.result.id);
    await lua("game.tick_paused = true rcon.print(1)");
    const times: number[] = [];
    const stages: string[] = [];
    let planned = 0;
    try {
      for (let pass = 1; pass <= 500 && planned < 2; pass++) {
        const out = await lua(MOD(`if k:find("scripts.autopilot") then M.A = v elseif k:find("scripts.cells") then M.C = v elseif k:find("scripts.outpost") then M.O = v elseif k:find("scripts.goals") then M.G = v end`) +
          `M.O.clock = ${pass * 30} local rec = storage.engineers[0] local w = M.A.survey(rec) local st = {} for _, g in ipairs(storage.goals[0].list) do local O = g.outpost if O then st[#st + 1] = (O.search and O.search.stage .. (O.search.phase or "") or (O.places and "done" or (O.mode and "mode" or (O.pre and "pre" or "seed")))) end end local p = helpers.create_profiler() ` +
          `for _, goal in ipairs(M.G.runnable(rec, false)) do if goal.outpost and not goal.outpost.places then M.C.decide(rec, w, goal, M.A.H) end end p.stop() local n = 0 for _, g in ipairs(storage.goals[0].list) do if g.outpost and g.outpost.places then n = n + 1 end end ` +
          `rcon.print({"", "pass ", n, ": ", p, " ", table.concat(st, "/")})`);
        const m = /pass (\d+): .*?Duration: ([\d.]+)ms/s.exec(out);
        if (!m) throw new Error(`a pass printed nothing: ${out.slice(0, 300)}`);
        planned = Number(m[1]);
        times.push(Number(m[2]));
        stages.push(out.split(" ").pop()!);
      }
    } finally {
      await lua(MOD("") + `M.dummy = 1 for k, v in pairs(package.loaded) do if k:find("scripts.outpost") then v.clock = nil end end game.tick_paused = false rcon.print(1)`);
    }
    const why = [await status(world, a.result.id), await status(world, b.result.id)].map((g) => `${g.status} ${g.reason ?? ""} ${g.fed ?? ""}`).join(" | ");
    assert.ok(times.length > 20 && planned === 2, `both goals planned (${planned}) in ${times.length} passes: ${why}`);
    const sorted = [...times].sort((p, q) => p - q);
    const worst = sorted.at(-1)!, p95 = sorted[Math.floor(sorted.length * 0.95)]!;
    const slow = times.map((t, i) => [t, stages[i]!] as const).filter(([t]) => t > 6).map(([t, st]) => `${t.toFixed(1)} ms in ${st}`);
    console.log(`  slow passes (over 6 ms): ${slow.join("; ") || "none"}`);
    console.log(`  decision passes (two goals, dense patch): ${times.length}; worst ${worst.toFixed(1)} ms, p95 ${p95.toFixed(1)} ms, median ${sorted[Math.floor(sorted.length / 2)]!.toFixed(1)} ms`);
    assert.ok(worst < 15, `the worst tick of two goals planning is under 15 ms (${worst.toFixed(1)})`);
    assert.ok(p95 < 6, `the 95th percentile is small (${p95.toFixed(1)} ms)`);
    const A = await placesOf(world, a.result.id), B = await placesOf(world, b.result.id);
    for (const ba of A.boxes) for (const bb of B.boxes) assert.ok(!overlap(ba, bb), "the two layouts' boxes don't overlap");
    await world.game.tool("goal", { action: "cancel", id: a.result.id });
    await world.game.tool("goal", { action: "cancel", id: b.result.id });
    return `two goals on a dense 80x80 patch: ${times.length} passes, worst ${worst.toFixed(1)} ms, p95 ${p95.toFixed(1)} ms, boxes apart`;
  } },
  // The planner's turn queue is in storage: two searches queued survive a save and a load, and go on from there.
  { name: "turnqueue", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", BLOCK));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 44, -28);
    const a = await tool(world, { resource: "iron-ore", drills: 2, x, y });
    const b = await tool(world, { resource: "iron-ore", drills: 3, x, y });
    assert.ok(a.ok && b.ok, `${a.error} ${b.error}`);
    // (The engineer's own decisions held off, so the queue only changes by what this test does.)
    await lua(MOD("") + `storage.engineers[0].auto = storage.engineers[0].auto or {fails = {}, skip = {}, skipped = {}} storage.engineers[0].auto.pause_until = game.tick + 10000000 rcon.print(1)`);
    // (One tick: A is served, B asks and waits, A asks again and waits behind it.)
    const queued = await lua(MOD(`if k:find("scripts.autopilot") then M.A = v elseif k:find("scripts.cells") then M.C = v elseif k:find("scripts.goals") then M.G = v end`) +
      `storage.outpost_turn = nil local rec = storage.engineers[0] local w = M.A.survey(rec) local list = M.G.runnable(rec, false) ` +
      `M.C.decide(rec, w, list[1], M.A.H) M.C.decide(rec, w, list[2], M.A.H) M.C.decide(rec, w, list[1], M.A.H) ` +
      `local q = {} for _, x in ipairs(storage.outpost_turn.q) do q[#q + 1] = x[1] end rcon.print(#q .. " " .. table.concat(q, ","))`);
    console.log(`  queue before the save: ${queued}`);
    assert.match(queued, /^2 0:g2,0:g1$/, "two searches queued, the one that waited longer first");
    const dir = mkdtempSync(join(tmpdir(), "aie-outposts-"));
    const saved = join(dir, "save.zip");
    await world.server.keep(saved);
    await world.server.stop();
    const server2 = await startServer({ save: saved, port: 34620 });
    try {
      const lua2 = async (code: string) => (await server2.rcon.command("/sc " + code)).trim();
      await lua2("rcon.print(1)");
      const after = await lua2(`__ai-engineer__ local q = {} for _, x in ipairs(storage.outpost_turn.q) do q[#q + 1] = x[1] end rcon.print(#q .. " " .. table.concat(q, ","))`);
      console.log(`  queue after the load: ${after}`);
      assert.equal(after, "2 0:g2,0:g1", "the queue survived the save and load");
      await lua2("__ai-engineer__ storage.engineers[0].auto.pause_until = nil game.speed = 20 rcon.print(1)");
      await server2.until("both searches planned after the load", 240, async () =>
        (await lua2(`__ai-engineer__ local n = 0 for _, g in ipairs(storage.goals[0].list) do if g.outpost and g.outpost.places then n = n + 1 end end rcon.print(n)`)) === "2" ? true : null, 500);
    } finally {
      await server2.stop();
      rmSync(dir, { recursive: true, force: true });
    }
    return `two searches queued (${queued}), the same queue after save and load, both planned afterwards`;
  } },
  // A COMPLETE burner outpost whose fuel chest someone replaced: nothing is put into the stranger's chest, at scheduling
  // or at execution.
  { name: "foreignchest", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", BLOCK));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 44, -28);
    const r = await tool(world, { resource: "iron-ore", per_second: 0.5, x, y });
    assert.ok(r.ok, `${r.error}`);
    const id = r.result.id as string;
    const g = await until(world, id);
    assert.equal(g.status, "COMPLETE", `${g.status} ${g.reason}`);
    // The fuel chest swapped for a same-name one of the player force that the engineer didn't build; the old one's unit
    // is kept for a step scheduled before the swap.
    const swapped = JSON.parse(await lua(GOAL(id) + `local at = O.fuel_chests[1] local old = s.find_entities_filtered{name = O.kit.chest, position = at, radius = 0.6}[1] local unit = old.unit_number ` +
      `old.destroy() local c = s.create_entity{name = O.kit.chest, position = at, force = "player"} rcon.print(helpers.table_to_json({unit = unit, x = at.x, y = at.y, ok = c ~= nil}))`)) as any;
    assert.ok(swapped.ok, "the stranger's chest was put in");
    const started = await lua(GOAL(id) + `local J for k, v in pairs(package.loaded) do if k:find("scripts.jobs") then J = v end end ` +
      `local e = rec.entity e.insert{name = "coal", count = 20} J.start(rec, "steps", {steps = {{action = "insert", item = "coal", count = 10, x = ${swapped.x}, y = ${swapped.y}, expect_unit = ${swapped.unit}}}}) rcon.print("started")`);
    assert.equal(started, "started");
    await world.lua("game.speed=20");
    await Bun.sleep(8000);
    await world.lua("game.speed=1");
    const chest = await lua(GOAL(id) + `local c = s.find_entities_filtered{name = O.kit.chest, position = O.fuel_chests[1], radius = 0.6}[1] rcon.print(c.get_item_count("coal"))`);
    assert.equal(Number(chest), 0, "nothing was put into the stranger's chest, by the goal or by the step bound to the old unit");
    const after = await status(world, id);
    console.log(`  problem: ${after.problem}`);
    assert.match(after.problem ?? "", /PART_REPLACED/, "the replacement is reported");
    assert.equal(after.status, "COMPLETE", "a COMPLETE goal only reports it");
    return `a replaced fuel chest got no coal (${after.problem?.slice(0, 80)})`;
  } },
  // A drill built beside the site while the engineer gathers: it would drop into the output chest, which no site selection saw.
  { name: "conflict", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", BLOCK));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 44, -28);
    const r = await tool(world, { resource: "iron-ore", drills: 2, x, y });
    assert.ok(r.ok, `${r.error}`);
    const id = r.result.id as string;
    await world.lua("game.speed=1");
    await world.server.until("planned", 120, async () => ((await placesOf(world, id)).parts.length > 0 ? true : null), 100);
    await world.game.tool("goal", { action: "pause", id });
    const made = await lua(GOAL(id) + `local c = O.chest local ok for dx = -4, 4 do for dy = -4, 4 do for _, d in ipairs({0, 4, 8, 12}) do if not ok then ` +
      `local pos = {x = math.floor(c.x + dx), y = math.floor(c.y + dy)} if s.can_place_entity{name = "burner-mining-drill", position = pos, direction = d, force = "player"} then ` +
      `local drill = s.create_entity{name = "burner-mining-drill", position = pos, direction = d, force = "player"} local dp = drill.drop_position ` +
      `if math.floor(dp.x) == math.floor(c.x) and math.floor(dp.y) == math.floor(c.y) then ok = pos else drill.destroy() end end end end end end rcon.print(ok and serpent.line(ok) or "none")`);
    console.log(`  foreign drill: ${made}`);
    assert.notEqual(made, "none", "a foreign drill dropping into the output chest was put up");
    await world.game.tool("goal", { action: "resume", id });
    const g = await until(world, id);
    console.log(`  goal: ${g.status} ${g.reason}`);
    assert.ok(g.status === "BLOCKED" && /^LAYOUT_CONFLICT: .*would drop into its chest/.test(g.reason), `LAYOUT_CONFLICT, got ${g.status} ${g.reason}`);
    return `a foreign drill into the output chest stopped the build: ${g.reason.slice(0, 120)}`;
  } },
  // Reservations in both directions: another owner's power plant room, planned areas and outpost boxes are kept out of by
  // this engineer's layouts (cells.keep_out, goals.areas_on, which the ore-line planners read too).
  { name: "reserve", planet: "nauvis", run: async (world) => {
    const out = await world.lua(MOD(`if k:find("scripts.autopilot") then M.A = v elseif k:find("scripts.cells") then M.C = v elseif k:find("scripts.goals") then M.G = v end`) +
      `local rec = storage.engineers[0] storage.goals = storage.goals or {} local function box(x) return {left_top = {x = x, y = 500}, right_bottom = {x = x + 3, y = 503}} end ` +
      `storage.engineers[7] = {id = 7, entity = rec.entity, owner = 7, auto = {ore_plan = {box = box(900), places = {}, done = true}, plant = {room = {left_top = {x = 910, y = 500}, right_bottom = {x = 913, y = 503}}}}} ` +
      `storage.goals[7] = {next = 2, list = {{id = "g1", status = "ACTIVE", surface = rec.entity.surface.name, outpost = {boxes = {box(920)}}}, ` +
      `{id = "g2", status = "ACTIVE", surface = "elsewhere", outpost = {boxes = {box(930)}}}}} ` +
      `local keep = M.C.keep_out(rec, M.A.H.state(rec), M.A.H) local have = {} for _, b in ipairs(keep) do have[math.floor(b.left_top.x)] = true end ` +
      `local on = M.G.areas_on(rec.entity.surface.name) local on_x = {} for _, b in ipairs(on) do on_x[math.floor(b.left_top.x)] = true end ` +
      `local mine = M.G.areas(0, nil, rec.entity.surface.name) storage.engineers[7] = nil storage.goals[7] = nil ` +
      `rcon.print(helpers.table_to_json({ore = have[900] or false, plant = have[910] or false, outpost = have[920] or false, other_surface = have[930] or false, on = on_x[920] or false, on_other = on_x[930] or false}))`);
    console.log(`  ${out}`);
    assert.ok(out.startsWith("{"), `the check ran: ${out}`);
    const r = JSON.parse(out);
    assert.deepEqual(r, { ore: true, plant: true, outpost: true, other_surface: false, on: true, on_other: false }, "another owner's reservations on this surface are kept out of, other surfaces' aren't");
    return "another owner's planned ore plan, plant room and outpost boxes are kept out of; another surface's aren't; goals.areas_on is what the ore-line planners read";
  } },
  // The owner takes a part of a running outpost away: PAUSED_BY_OWNER naming it, nothing rebuilt, until a goal resume.
  { name: "owner", planet: "nauvis", run: async (world) => {
    const { lua } = world;
    console.log("  " + await fixture(lua, "a 30x24 block", BLOCK));
    await give(lua, kits2);
    const [x, y] = await homeAt(lua, 44, -28);
    const r = await tool(world, { resource: "iron-ore", per_second: 0.5, x, y });
    assert.ok(r.ok, `${r.error}`);
    const id = r.result.id as string;
    const g = await until(world, id);
    assert.equal(g.status, "COMPLETE", `${g.status} ${g.reason}`);
    // A drill mined "by a player" (control.lua's mined handler calls outpost.part_mined; the game can't raise that event from a script), then taken out of the world as the mining does.
    const mined = await lua(GOAL(id) + `local d = s.find_entities_filtered{name = O.drill.entity, position = O.drills[1], radius = 0.6}[1] local at = serpent.line({d.position.x, d.position.y}) ` +
      `local M = {} for k, v in pairs(package.loaded) do if k:find("scripts.outpost") then M.O = v end end M.O.part_mined(d) d.destroy() rcon.print(at)`);
    console.log(`  mined drill at ${mined}`);
    const paused = await status(world, id);
    assert.equal(paused.status, "PAUSED_BY_OWNER", `${paused.status} ${paused.reason}`);
    assert.match(paused.reason ?? "", /the burner-mining-drill at \(.*\) was mined by a player/, "the part is named");
    await world.lua("game.speed=20");
    await Bun.sleep(8000);
    await world.lua("game.speed=1");
    const n = Number(await lua(GOAL(id) + `rcon.print(s.count_entities_filtered{name = O.drill.entity, force = "player"})`));
    assert.equal(n, 1, `nothing rebuilt while paused by the owner (${n} drills)`);
    assert.equal((await status(world, id)).status, "PAUSED_BY_OWNER", "still paused");
    await world.game.tool("goal", { action: "resume", id });
    await waitFor(world, "the drill put back after the explicit resume", 240, async () =>
      Number(await lua(GOAL(id) + `rcon.print(s.count_entities_filtered{name = O.drill.entity, force = "player"})`)) === 2 ? true : null);
    const back = await status(world, id);
    return `an owner-mined drill paused the goal (${paused.reason?.slice(0, 80)}), nothing rebuilt, rebuilt after the explicit resume (${back.status})`;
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
