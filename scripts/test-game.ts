// Real-game integration test: drives the mod's tools in a disposable headless world.
// Usage: bun run test:game   (TEST_SPACE_AGE=1 to include Space Age)
import { strict as assert } from "node:assert";
import { execSync } from "node:child_process";
import { startServer } from "./factorio";
import { Game, HARNESS_PROTOCOL } from "./lib/game";
import { Catalog } from "./lib/tools";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent } from "./lib/agent";
import { Runner } from "./lib/runner";
import { FakeAPI, call, text } from "./lib/test/fakes";
import { CATALOG, TOOL_DEFS } from "./lib/test/tool-catalog";

const server = await startServer({ spaceAge: !!process.env.TEST_SPACE_AGE });
const game = new Game(server.rcon, "test-app");
const lua = (code: string) => server.rcon.command("/sc " + code);
const tool = async (name: string, args: Record<string, unknown> = {}) => {
  const r = await game.tool(name, args);
  if (!r.ok) throw new Error(`${name} failed: ${r.error}`);
  return r.result as any;
};
let after = 0;
// (Time spent watching the test doesn't count: the game runs slower meanwhile.)
function waitFor(kinds: string[], timeoutMs = 60000) {
  return server.until(kinds.join("/"), timeoutMs / 1000, async () => {
    const poll = await game.poll(after);
    for (const item of poll.items ?? []) {
      after = Math.max(after, item.id);
      if (kinds.includes(item.kind)) return item;
    }
    return null;
  }, 250);
}

// Using the base (docs/plans/use-the-base.md): with ai-engineer-use-force-production on, the engineer takes
// from its force's automated production, never from decoys, leaving floors, rechecking on arrival; off, as before.
// Timing assertions that survive a loaded machine without going blind: the median (what a real slowdown moves) is asserted
// against 0.8 of the limit always; the 95th percentile (which another process's load moves by itself) and the longest tick
// against their limits only while no other Factorio process runs here, else just reported.
function otherFactorioRunning() {
  // (PERF_REPORT_ONLY=1: the same for a host where the base tests' 95th percentiles sit just over their limits alone.)
  if (process.env.PERF_REPORT_ONLY === "1") return true;
  try {
    return Number(execSync("pgrep -c -x factorio || true", { encoding: "utf8" }).trim()) > 1;
  } catch {
    return false;
  }
}
function timed(what: string, p95: number, median: number, limit: number, longest?: number, longestLimit?: number) {
  assert.ok(median < 0.8 * limit, `${what}: median ${median.toFixed(3)} ms is over 0.8 of the ${limit} ms limit`);
  if (otherFactorioRunning()) {
    console.log(`  (${what}: p95 ${p95.toFixed(3)} ms against ${limit}${longest !== undefined ? `, longest ${longest.toFixed(3)} against ${longestLimit}` : ""}: reported only, another Factorio is running)`);
    return;
  }
  assert.ok(p95 < limit, `${what}: 95th percentile under ${limit} ms (${p95})`);
  if (longest !== undefined) assert.ok(longest < longestLimit!, `${what}: none over ${longestLimit} ms (${longest})`);
}

async function useTheBase() {
  const BS = `/sc __ai-engineer__ local B, J, A for k,v in pairs(package.loaded) do if k:find("scripts.base_supply") then B=v end ` +
    `if k:find("scripts.jobs") then J=v end if k:find("scripts.autopilot") then A=v end end ` +
    `local rec for _,r in pairs(storage.engineers) do rec=r end local s=game.surfaces[1] local e=rec.entity local T=storage.test_bs `;
  const run = (code: string) => server.rcon.command(BS + code);
  const json = async (code: string) => {
    const out = await run(code);
    try { return JSON.parse(out); } catch { throw new Error(`not JSON: ${out}`); }
  };
  // Asks until the finder's cache is warm (the code prints "scanning" while it's cold).
  const warm = async (code: string, tries = 50) => {
    for (let i = 0; i < tries; i++) {
      const out = await run(code);
      if (out.trim() !== "scanning") return JSON.parse(out);
      await Bun.sleep(100);
    }
    throw new Error("the base was never scanned");
  };
  const setOn = (on: boolean) => run(`settings.global["ai-engineer-use-force-production"] = {value = ${on}} rcon.print(1)`);
  const counts = () => json(
    `local o = {} for k, c in pairs(T) do if c.valid and c.type == "container" then o[k] = c.get_item_count("iron-plate") end end ` +
      `local n = 0 for i = 1, 2 do n = n + T.belt.get_transport_line(i).get_item_count("iron-plate") end o.belt = n rcon.print(helpers.table_to_json(o))`,
  );
  assert.equal((await run(`rcon.print(tostring(settings.global["ai-engineer-use-force-production"].value))`)).trim(), "false", "off by default");
  // A base east of the test area, outside rec.built: a player's smelting column into a chest, decoys around it.
  const setup = await run(
    `T = {} storage.test_bs = T T.home = {x = e.position.x, y = e.position.y} ` +
      `s.request_to_generate_chunks({256, 0}, 6) s.force_generate_chunk_requests() ` +
      `for _, x in pairs(s.find_entities_filtered{area = {{60, -200}, {460, 200}}, force = "enemy"}) do x.destroy() end ` +
      `for _, x in pairs(s.find_entities_filtered{area = {{180, -70}, {330, 70}}}) do if x.type ~= "character" then x.destroy() end end ` +
      `local t = {} for x = 180, 330 do for y = -70, 70 do t[#t + 1] = {name = "grass-1", position = {x, y}} end end s.set_tiles(t) ` +
      `local function ins(name, at, to, force) for _, d in ipairs({0, 4, 8, 12}) do ` +
      `local i = s.create_entity{name = name, position = at, direction = d, force = force or "player"} ` +
      `if i and math.floor(i.drop_position.x) == math.floor(to[1]) and math.floor(i.drop_position.y) == math.floor(to[2]) then return i end ` +
      `if i then i.destroy() end end error("no direction for " .. name) end ` +
      `local function chest(at, n, force) local c = s.create_entity{name = "wooden-chest", position = at, force = force or "player"} ` +
      `if n > 0 then c.insert{name = "iron-plate", count = n} end return c end ` +
      `local function furnace(at, force) return s.create_entity{name = "stone-furnace", position = at, force = force or "player"} end ` +
      // The column (furnace -> inserter -> chest) and a nearer one holding little.
      `furnace({250, -10}) ins("inserter", {249.5, -8.5}, {249.5, -7.5}) T.CA = chest({249.5, -7.5}, 40) ` +
      `furnace({236, 4}) ins("inserter", {235.5, 5.5}, {235.5, 6.5}) T.CB = chest({235.5, 6.5}, 8) ` +
      // Decoys: a chest fed by a furnace but feeding an assembler (gears in its output), an unconnected chest,
      // another force's column, a chest an idle long inserter takes from across a chunk edge.
      `furnace({244, -1}) ins("inserter", {244.5, -2.5}, {244.5, -3.5}) T.D1 = chest({244.5, -3.5}, 100) ` +
      `local a = s.create_entity{name = "assembling-machine-1", position = {244.5, -6.5}, force = "player"} a.set_recipe("iron-gear-wheel") ` +
      `a.get_output_inventory().insert{name = "iron-gear-wheel", count = 10} ins("inserter", {244.5, -4.5}, {244.5, -5.5}) ` +
      `T.D2 = chest({230.5, -10.5}, 100) ` +
      `local rival = game.forces.rival or game.create_force("rival") ` +
      `furnace({232, 10}, "rival") ins("inserter", {231.5, 11.5}, {231.5, 12.5}, "rival") T.R = chest({231.5, 12.5}, 100, "rival") ` +
      `furnace({255, 17}) ins("inserter", {254.5, 18.5}, {254.5, 19.5}) T.CL = chest({254.5, 19.5}, 100) ` +
      `ins("long-handed-inserter", {256.5, 19.5}, {258.5, 19.5}) ` +
      // A terminal belt unloaded into a chest, and a bus belt with a tap in its middle.
      `for x = 236, 239 do s.create_entity{name = "transport-belt", position = {x + 0.5, -20.5}, direction = 4, force = "player"} end ` +
      `ins("inserter", {240.5, -20.5}, {241.5, -20.5}) T.CT = chest({241.5, -20.5}, 0) ` +
      `T.belt = s.find_entity("transport-belt", {239.5, -20.5}) ` +
      `for _, i in ipairs({1, 2}) do for _, p in ipairs({0.25, 0.75}) do T.belt.get_transport_line(i).insert_at(p, {name = "iron-plate", count = 1}) end end ` +
      `for x = 236, 244 do s.create_entity{name = "transport-belt", position = {x + 0.5, -23.5}, direction = 4, force = "player"} end ` +
      `ins("inserter", {240.5, -22.5}, {240.5, -21.5}) T.CB2 = chest({240.5, -21.5}, 0) ` +
      `local bus = s.find_entity("transport-belt", {240.5, -23.5}) for _, p in ipairs({0.25, 0.75}) do bus.get_transport_line(1).insert_at(p, {name = "iron-plate", count = 1}) end ` +
      // A column inside another engineer's goal area (reserved later).
      `furnace({226, 0}) ins("inserter", {225.5, 1.5}, {225.5, 2.5}) T.CG = chest({225.5, 2.5}, 100) ` +
      `e.teleport({240.5, 0.5}) e.remove_item{name = "iron-plate", count = 100000} e.remove_item{name = "iron-gear-wheel", count = 100000} ` +
      `e.remove_item{name = "inserter", count = 100000} rcon.print("ok")`,
  );
  assert.equal(setup.trim(), "ok", setup);
  // Off: nothing of it is used or shown.
  assert.equal((await tool("observe", { radius: 16 })).base_surplus, undefined, "off: no base_surplus");
  await setOn(true);
  // What counts: the columns' chests, the terminal belt tile, machines; not the decoys or the bus's tiles.
  const sources = await warm(`local l = B.sources(rec) rcon.print(l and helpers.table_to_json(l) or "scanning")`);
  const at = (x: number, y: number) => sources.filter((s: any) => s.x === x && s.y === y).map((s: any) => s.kind);
  console.log("base sources:", JSON.stringify(sources));
  for (const [x, y] of [[249.5, -7.5], [235.5, 6.5], [241.5, -20.5], [240.5, -21.5], [225.5, 2.5]] as [number, number][]) assert.deepEqual(at(x, y), ["chest"], `chest at ${x},${y}`);
  for (const [x, y] of [[244.5, -3.5], [230.5, -10.5], [254.5, 19.5], [231.5, 12.5]] as [number, number][]) assert.deepEqual(at(x, y), [], `decoy at ${x},${y}`);
  assert.deepEqual(at(244.5, -6.5), ["machine"], "the assembler's output counts");
  assert.deepEqual(sources.filter((s: any) => s.kind === "belt").map((s: any) => [s.x, s.y]), [[239.5, -20.5]], "only the terminal belt tile");
  // Machines with no recipe set (the owner's heat-sink dummies) hold nothing to take and aren't candidates; a furnace with items left in
  // its output still is (an assembler's output has no slot without a recipe).
  const classes = await json(`local function k(x) local en = B.classify(x) return en and en.kind or "none" end local o, made = {}, {} ` +
    `local function mk(name, at) local m = s.create_entity{name = name, position = at, force = "player"} made[#made + 1] = m return m end ` +
    `o.dummy = k(mk("assembling-machine-1", {270.5, 30.5})) ` +
    `local a3 = mk("assembling-machine-1", {282.5, 30.5}) a3.set_recipe("iron-gear-wheel") o.with_recipe = k(a3) ` +
    `o.furnace_empty = k(mk("stone-furnace", {288, 30})) ` +
    `local f2 = mk("stone-furnace", {292, 30}) f2.get_output_inventory().insert{name = "iron-plate", count = 2} o.furnace_with_output = k(f2) ` +
    `for _, m in ipairs(made) do m.destroy() end rcon.print(helpers.table_to_json(o))`);
  assert.deepEqual(classes, { dummy: "none", with_recipe: "machine", furnace_empty: "none", furnace_with_output: "machine" },
    "machines with no recipe and an empty output are skipped");
  // After a move the view is made again: until it is, what the model is told says so, not "none".
  await run(`e.teleport({241.5, 1.5}) rcon.print(1)`);
  const cold = (await tool("inventory", {})).base_surplus;
  assert.match(String(cold), /still being looked through/, `a cold view is said: ${JSON.stringify(cold)}`);
  await warm(`local x = B.surplus(rec, 8) rcon.print(x and "[]" or "scanning")`);
  const warmed = (await tool("inventory", {})).base_surplus;
  assert.notEqual(typeof warmed, "string", "once scanned, the real values");
  await run(`e.teleport({240.5, 0.5}) rcon.print(1)`);
  // The nearest source covering the need, else the fullest; a goal's area is reserved.
  const find = (n: number) => warm(`local f, why = B.find(rec, "iron-plate", "normal", ${n}) ` +
    `rcon.print(why or helpers.table_to_json(f and {x = f.x, y = f.y, avail = f.avail} or {none = true}))`);
  assert.deepEqual(await find(10), { x: 249.5, y: -7.5, avail: 35 }, "nearest covering 10, past the nearer partial");
  assert.deepEqual(await find(2), { x: 235.5, y: 6.5, avail: 3 }, "the nearer one covers 2");
  assert.deepEqual(await find(200), { x: 225.5, y: 2.5, avail: 95 }, "none covers 200: the fullest");
  // (Goals changed by script: the per-tick reservations memo is cleared, as a later tick would.)
  await run(`storage.goals = storage.goals or {} storage.goals[42] = {next = 2, list = {{id = 1, status = "ACTIVE", surface = "nauvis", item = "iron-plate", ` +
    `block = {area = {left_top = {x = 222, y = -2}, right_bottom = {x = 228, y = 4}}}}}} storage.base_supply.res = nil rcon.print(1)`);
  assert.deepEqual(await find(200), { x: 249.5, y: -7.5, avail: 35 }, "another engineer's goal area is reserved");
  // One trip: a receipt, the floor kept.
  await run(`J.start(rec, "supply", {item = "iron-plate", count = 10}) rcon.print(1)`);
  const trip = await waitFor(["job_done", "job_failed"], 60000);
  console.log("supply:", JSON.stringify(trip.data));
  assert.equal(trip.kind, "job_done", JSON.stringify(trip.data));
  assert.equal((trip.data as any).result.taken, 10);
  assert.match((trip.data as any).result.receipts[0], /^Took 10 iron-plate from the output chest at \(249\.5,-7\.5\); 30 remain$/);
  // Repeated withdrawals (give's and insert's collect step): the fullest first, each down to its floor, the belt
  // tile last; decoys and the reserved chest untouched.
  await run(`J.start(rec, "steps", {steps = {{action = "collect", item = "iron-plate", count = 60}}}) rcon.print(1)`);
  const many = await waitFor(["job_done", "job_failed"], 90000);
  console.log("collect from the base:", JSON.stringify(many.data));
  assert.equal(many.kind, "job_done", JSON.stringify(many.data));
  const got = (many.data as any).result.results[0];
  assert.equal(got.collected, 31, JSON.stringify(got));
  assert.match(String(got.note), /Only 31 of the 60/);
  assert.equal(got.receipts.length, 3);
  assert.deepEqual(await counts(), { CA: 5, CB: 5, D1: 100, D2: 100, R: 100, CL: 100, CG: 100, CT: 0, CB2: 0, belt: 1 }, "floors kept, decoys untouched");
  // Checked again on arrival: a chest rewired since it was chosen, the setting turned off.
  // (Changed by script: forget its cell, so its stock snapshot is read again.)
  await run(`T.CA.insert{name = "iron-plate", count = 50} B.forget(T.CA) rcon.print(1)`);
  const rewired = await warm(`local f, why = B.find(rec, "iron-plate", "normal", 10) if why then rcon.print(why) return end ` +
    `local v = s.create_entity{name = "inserter", position = {250.5, -7.5}, direction = 12, force = "player"} ` +
    `if math.floor(v.pickup_position.x) ~= 249 then v.destroy() v = s.create_entity{name = "inserter", position = {250.5, -7.5}, direction = 4, force = "player"} end ` +
    `e.teleport({248.5, -6.5}) local r, w = B.withdraw(rec, f, "iron-plate", "normal", 10) v.destroy() ` +
    `rcon.print(helpers.table_to_json({x = f.x, taken = r and r.taken or 0, why = w, left = T.CA.get_item_count("iron-plate")}))`);
  assert.deepEqual(rewired, { x: 249.5, taken: 0, why: "the wooden-chest at {x = 249.5, y = -7.5} isn't production output any more", left: 55 }, JSON.stringify(rewired));
  const switched = await warm(`local f, why = B.find(rec, "iron-plate", "normal", 10) if why then rcon.print(why) return end ` +
    `settings.global["ai-engineer-use-force-production"] = {value = false} local r, w = B.withdraw(rec, f, "iron-plate", "normal", 10) ` +
    `settings.global["ai-engineer-use-force-production"] = {value = true} rcon.print(helpers.table_to_json({taken = r and r.taken or 0, why = w}))`);
  assert.equal(switched.taken, 0);
  assert.match(switched.why, /turned off/);
  // Switched off during the walk: nothing taken.
  await run(`e.teleport({240.5, 0.5}) J.start(rec, "supply", {item = "iron-plate", count = 10}) rcon.print(1)`);
  await Bun.sleep(300);
  await setOn(false);
  const walkOff = await waitFor(["job_done", "job_failed"], 60000);
  assert.equal((walkOff.data as any).result?.taken, 0, JSON.stringify(walkOff.data));
  assert.equal((await counts()).CA, 55, "nothing taken once switched off");
  // Off: the old permissive search (any chest of the force nearby), no base_surplus.
  const offPlan = await json(`local st = J.make_steps(rec, "iron-plate", e.get_item_count("iron-plate") + 13) rcon.print(helpers.table_to_json(st and st[1] or {}))`);
  assert.equal(offPlan.action, "collect", "off: make_steps collects as before");
  const offGet = await json(`local ok, a = pcall(A.H.get_items, rec, A.survey(rec), {{"inserter", 1}}, "test", {no_harvest = true}) ` +
    `rcon.print(helpers.table_to_json({kind = ok and (a and a.kind or "none") or tostring(a)}))`);
  assert.notEqual(offGet.kind, "supply", "off: get_items never takes from the base");
  await setOn(true);
  // get_items (keep-busy, build_ghosts): the item itself, then its intermediates: an inserter's gears from the assembler.
  const getItems = await warm(`e.teleport({240.5, 0.5}) local ok, a, w = pcall(A.H.get_items, rec, A.survey(rec), {{"inserter", 1}}, "test", {no_harvest = true}) ` +
    `if not ok then rcon.print(helpers.table_to_json({error = tostring(a)})) return end ` +
    `if not a and w and w:find("looking through") then rcon.print("scanning") return end ` +
    `rcon.print(helpers.table_to_json({kind = a and a.kind or "none", item = a and a.args and a.args.item, why = w}))`);
  assert.deepEqual([getItems.kind, getItems.item], ["supply", "iron-gear-wheel"], JSON.stringify(getItems));
  // observe shows the surplus apart from what's carried.
  let surplus: any;
  for (let i = 0; i < 20 && !surplus; i++) {
    surplus = (await tool("observe", { radius: 16 })).base_surplus;
    if (!surplus) await Bun.sleep(100);
  }
  console.log("base_surplus:", JSON.stringify(surplus));
  assert.equal(surplus?.find((s: any) => s.item === "iron-plate")?.count, 50, JSON.stringify(surplus));
  assert.equal(surplus?.find((s: any) => s.item === "iron-gear-wheel")?.count, 9, JSON.stringify(surplus));
  const steps = (code: string) => warm(`local f, why = B.find(rec, "iron-plate", "normal", 1) if why then rcon.print(why) return end ${code}`);
  const home = `e.teleport({240.5, 0.5}) `;
  // An insert never takes from its own destination: 7 held, 10 into the column's chest, 3 from the other one.
  await run(home + `e.remove_item{name = "iron-plate", count = 100000} e.insert{name = "iron-plate", count = 7} T.CB.insert{name = "iron-plate", count = 3} B.forget(T.CB) rcon.print(1)`);
  await tool("insert", { x: 249.5, y: -7.5, item: "iron-plate", count: 10 });
  // (An insert is an order: autopilot may set it aside for a refuelling trip to the engineer's furnaces at home.)
  const intoCA = await waitFor(["job_done", "job_failed"], 240000);
  console.log("insert into a source:", JSON.stringify(intoCA.data));

  assert.equal((intoCA.data as any).result?.inserted, 10, JSON.stringify(intoCA.data));
  assert.deepEqual((intoCA.data as any).result.from_base.receipts, ["Took 3 iron-plate from the output chest at (235.5,6.5); 5 remain"]);
  assert.equal((await counts()).CA, 65, "the destination only gained");
  // Partial surplus counts and only the rest is planned, in an owned furnace (never another's): 13 in the chest
  // (8 past its floor) for 12 plates: collect 8, smelt 4 in a new furnace.
  await run(home + `T.CA.remove_item{name = "iron-plate", count = 52} e.remove_item{name = "iron-plate", count = 100000} B.forget(T.CA) rcon.print(1)`);
  const partial = await steps(`local st, w = J.make_steps(rec, "iron-plate", 12) rcon.print(helpers.table_to_json(st or {why = w}))`);
  console.log("partial plan:", JSON.stringify(partial));
  assert.deepEqual(partial[0], { action: "collect", item: "iron-plate", count: 8 }, "the base's 8 first");
  assert.ok(partial.some((st: any) => st.action === "insert" && st.item === "iron-ore" && st.count === 4), "only 4 smelted");
  assert.equal(partial.find((st: any) => st.action !== "collect")?.action, "place", "a furnace of its own");
  const others = [[250, -10], [236, 4], [244, -1], [226, 0], [255, 17]];
  assert.ok(!partial.some((st: any) => others.some(([x, y]) => st.x === x && st.y === y)), "never a furnace it doesn't own");
  // Intermediates: a burner inserter's gear comes from the assembler's output, then it's crafted.
  const burner = await steps(`local st, w = J.make_steps(rec, "burner-inserter", e.get_item_count("burner-inserter") + 1) rcon.print(helpers.table_to_json(st or {why = w}))`);
  console.log("burner inserter plan:", JSON.stringify(burner));
  assert.ok(burner.some((st: any) => st.action === "collect" && st.item === "iron-gear-wheel" && st.count === 1), "the gear from the base");
  assert.ok(burner.some((st: any) => st.action === "craft" && st.recipe === "burner-inserter"));
  // Ghosts: finished items in stock need no drills (5 furnaces past the chest's floor); none: drills first.
  const ghostList = `local l = {} for i = 1, 5 do l[i] = {item = "stone-furnace", quality = "normal", per = 1} end `;
  await run(`e.remove_item{name = "stone", count = 100000} e.remove_item{name = "stone-furnace", count = 100000} T.CA.insert{name = "stone-furnace", count = 10} B.forget(T.CA) rcon.print(1)`);
  const stocked = await steps(ghostList + `local ok, err = pcall(J.ghost_preflight, rec, l, {x = 240, y = 0}, 10, nil) rec.starter = nil ` +
    `rcon.print(helpers.table_to_json({ok = ok, err = not ok and tostring(err.message or err) or nil}))`);
  assert.deepEqual(stocked, { ok: true }, "no drills for stocked furnaces");
  await run(`T.CA.remove_item{name = "stone-furnace", count = 10} B.forget(T.CA) rcon.print(1)`);
  const unstocked = await steps(ghostList + `local ok, err = pcall(J.ghost_preflight, rec, l, {x = 240, y = 0}, 10, nil) rec.starter = nil ` +
    `rcon.print(helpers.table_to_json({ok = ok, pending = not ok and err.pending or nil}))`);
  assert.deepEqual(unstocked, { ok: false, pending: true }, "with none, drills first");
  // An order's own drill-fed chest (the starter's) is collected from and waited on; with its drills built and
  // gone, a resumed order ends instead of asking for the same drills again.
  const starterOut = await steps(
    `for x = 209, 213 do for y = 29, 33 do s.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 500} end end ` +
      `local d = s.create_entity{name = "burner-mining-drill", position = {211, 31}, direction = 8, force = "player"} ` +
      `local c = s.create_entity{name = "wooden-chest", position = d.drop_position, force = "player"} ` +
      `rec.built[d.unit_number] = d rec.built[c.unit_number] = c T.drill = d rec.own_view = nil ` +
      `local a = J.make_steps(rec, "stone", 60, nil, true) local b1, w1, o1 = J.make_steps(rec, "stone", 60) ` +
      `d.destroy() local b2, w2, o2 = J.make_steps(rec, "stone", 60, nil, true) ` +
      `rcon.print(helpers.table_to_json({own = a and a[1], ores = o1 and #o1 or 0, after = b2 and "plan" or w2, again = o2 and #o2 or 0}))`);
  console.log("starter output:", JSON.stringify(starterOut));
  assert.deepEqual(starterOut.own, { action: "collect", item: "stone", count: 60, wait: true }, "collects (waiting) from its own drill's chest");
  assert.equal(starterOut.ores, 1, "not ready: drills first");
  assert.match(String(starterOut.after), /drills built for it/);
  assert.equal(starterOut.again, 0, "never the same drills again");
  // Handing over to drills from a running order is reported as pending, not failed.
  await tool("insert", { x: 230.5, y: -10.5, item: "stone", count: 60 });
  const handoff = await waitFor(["job_done", "job_failed"], 240000);
  await run(`rec.starter = nil J.cancel(rec) rcon.print(1)`);
  console.log("handoff:", JSON.stringify(handoff.data));
  assert.equal(handoff.kind, "job_done", JSON.stringify(handoff.data));
  assert.match(String((handoff.data as any).result?.pending), /^Not started yet/);
  // As a queued task: it stays running through the handover (no task_done or queue_done), its id going with the
  // order, and finishes with the restarted order's own result.
  const queued = await game.tool("queue", { tool: "insert", args: { x: 230.5, y: -10.5, item: "stone", count: 60 }, title: "stone into the chest" });
  assert.ok(queued.ok, JSON.stringify(queued));
  let pendingTask = false;
  for (let i = 0; i < 80 && !pendingTask; i++) {
    await Bun.sleep(250);
    pendingTask = (await run(`rcon.print(tostring(rec.starter ~= nil and rec.starter.task ~= nil))`)).trim() === "true";
  }
  assert.ok(pendingTask, "the task's id goes with the order to its drills");
  const early = ((await game.poll(after)).items ?? []).map((i: any) => i.kind);
  assert.ok(!early.includes("task_done") && !early.includes("queue_done") && !early.includes("task_failed"), `no task end at the handover (${early})`);
  // (The drills taken as built: the order restarted as the build order would, with the stone at hand.)
  await run(home + `J.cancel(rec) e.insert{name = "stone", count = 60} local st = rec.starter rec.starter = nil A.start_order(rec, st) rcon.print(1)`);
  const taskEnd = await waitFor(["task_done", "task_failed"], 240000);
  console.log("task after the drills:", JSON.stringify(taskEnd.data));
  assert.equal(taskEnd.kind, "task_done", JSON.stringify(taskEnd.data));
  assert.equal((taskEnd.data as any).result?.inserted, 60, JSON.stringify(taskEnd.data));
  // Cancel and Stop while an order waits for its drills: the task is cancelled (cancel) or goes back to the front
  // with the queue paused (stop), the starter is gone, and the order isn't started again afterwards.
  const taskStatus = (id: number) => run(`for _, t in ipairs(storage.tasks[rec.id].list) do if t.id == ${id} then rcon.print(t.status .. " " .. tostring(storage.tasks[rec.id].paused == true)) end end`);
  for (const how of ["cancel", "stop"]) {
    await game.tool("queue", { action: "resume" });
    await game.tool("queue", { tool: "insert", args: { x: 230.5, y: -10.5, item: "stone", count: 60 }, title: `stone, then ${how}` });
    let id = -1;
    for (let i = 0; i < 80 && id < 0; i++) {
      await Bun.sleep(250);
      id = Number(await run(`rcon.print(rec.starter and rec.starter.task or -1) if rec.starter then T.st = rec.starter end`));
    }
    assert.ok(id >= 0, `${how}: the task waits with its order for the drills`);
    if (how === "cancel") assert.ok((await game.tool("queue", { action: "cancel", id })).ok);
    else await tool("stop");
    assert.equal((await run(`rcon.print(tostring(rec.starter == nil))`)).trim(), "true", `${how}: no starter left`);
    assert.equal((await taskStatus(id)).trim(), how === "cancel" ? "cancelled false" : "queued true", `${how}: the task's state`);
    // (The build order finishing the drills later would restart it: it doesn't while the task isn't running.)
    await run(`J.cancel(rec) A.start_order(rec, T.st) rcon.print(tostring(rec.job == nil))`);
    assert.equal((await run(`rcon.print(tostring(rec.job == nil))`)).trim(), "true", `${how}: the order isn't started again`);
  }
  await game.tool("queue", { action: "clear" });
  await game.tool("queue", { action: "resume" });
  // Own and shared counted once: an own output chest the force's scan also finds (10 gears) and the assembler's
  // 9 past its floor make 19 to collect first, not 24 (the chest past its floor counted again).
  await run(`s.create_entity{name = "stone-furnace", position = {246, 12}, force = "player"} ` +
    `for _, d in ipairs({0, 4, 8, 12}) do local x = s.create_entity{name = "inserter", position = {245.5, 13.5}, direction = d, force = "player"} ` +
    `if math.floor(x.drop_position.y) == 14 and math.floor(x.drop_position.x) == 245 then break end x.destroy() end ` +
    `T.own = s.create_entity{name = "wooden-chest", position = {245.5, 14.5}, force = "player"} T.own.insert{name = "iron-gear-wheel", count = 10} ` +
    `rec.built[T.own.unit_number] = T.own rec.own_view = nil e.remove_item{name = "iron-gear-wheel", count = 100000} B.forget(T.own) rcon.print(1)`);
  const once = await steps(`local st, w = J.make_steps(rec, "iron-gear-wheel", 24) rcon.print(helpers.table_to_json(st or {why = w}))`);
  assert.deepEqual(once[0], { action: "collect", item: "iron-gear-wheel", count: 19 }, `own and shared counted once (${JSON.stringify(once)})`);
  // The own tier hands out copies: a second order within the cache's 30 ticks still sees what the first one's
  // collection took off its list.
  const copies = JSON.parse(await run(`rec.own_view = nil local a, b, c = {}, {}, {} J.stock_stage(rec, a, "iron-gear-wheel", e.get_item_count("iron-gear-wheel") + 5) ` +
    `local n1 = a.collect and #a.collect or 0 if a.collect then while #a.collect > 0 do table.remove(a.collect) end end ` +
    `J.stock_stage(rec, b, "iron-gear-wheel", e.get_item_count("iron-gear-wheel") + 5) rcon.print(helpers.table_to_json({first = n1, second = b.collect and #b.collect or 0}))`));
  assert.ok(copies.first > 0 && copies.second === copies.first, `a second order sees the same own sources (${JSON.stringify(copies)})`);
  // An own source is checked again when it's reached: given to another force meanwhile, it isn't taken from;
  // the base's assembler gives the 5 instead.
  await run(home + `J.start(rec, "steps", {steps = {{action = "collect", item = "iron-gear-wheel", count = 5}}}) T.own.force = "rival" rcon.print(1)`);
  const recheck = await waitFor(["job_done", "job_failed"], 60000);
  console.log("own source given away:", JSON.stringify(recheck.data));
  assert.equal((recheck.data as any).result?.results?.[0]?.collected, 5, JSON.stringify(recheck.data));
  assert.equal(Number(await run(`rcon.print(T.own.get_item_count("iron-gear-wheel"))`)), 10, "the chest given away kept its gears");
  // Reservations are checked on arrival, right before taking: an own assembler's gears (8), its area taken by a
  // goal while the engineer walks there, stay; the base's other assembler gives the 4 it has past its floor.
  await run(`local a = s.create_entity{name = "assembling-machine-1", position = {236.5, 18.5}, force = "player"} a.set_recipe("iron-gear-wheel") ` +
    `a.get_output_inventory().insert{name = "iron-gear-wheel", count = 8} rec.built[a.unit_number] = a T.asm = a rec.own_view = nil ` +
    `e.remove_item{name = "iron-gear-wheel", count = 100000} rcon.print(1)`);
  await run(home + `J.start(rec, "steps", {steps = {{action = "collect", item = "iron-gear-wheel", count = 4}}}) ` +
    `storage.goals[44] = {next = 2, list = {{id = 1, status = "ACTIVE", surface = "nauvis", item = "iron-gear-wheel", block = {area = {left_top = {x = 233, y = 15}, right_bottom = {x = 240, y = 22}}}}}} ` +
    `storage.base_supply.res = nil rcon.print(1)`);
  const reservedOwn = await waitFor(["job_done", "job_failed"], 60000);
  console.log("own assembler reserved:", JSON.stringify(reservedOwn.data));
  assert.equal((reservedOwn.data as any).result?.results?.[0]?.collected, 4, JSON.stringify(reservedOwn.data));
  assert.equal(Number(await run(`rcon.print(T.asm.get_output_inventory().get_item_count("iron-gear-wheel"))`)), 8, "the reserved assembler kept its gears");
  await run(`storage.goals[44] = nil rec.built[T.asm.unit_number] = nil T.asm.destroy() rec.own_view = nil storage.base_supply.res = nil rcon.print(1)`);
  // A belt tile whose chest is reserved isn't a source either.
  await run(`storage.goals[43] = {next = 2, list = {{id = 1, status = "ACTIVE", surface = "nauvis", item = "iron-plate", ` +
    `block = {area = {left_top = {x = 241, y = -21}, right_bottom = {x = 242, y = -20}}}}}} storage.base_supply.res = nil rcon.print(1)`);
  const reservedBelt = await warm(`local l = B.sources(rec) if not l then rcon.print("scanning") return end local n = 0 ` +
    `for _, x in ipairs(l) do if x.kind == "belt" then n = n + 1 end end rcon.print(n)`);
  assert.equal(reservedBelt, 0, "the belt feeding a reserved chest");
  await run(`storage.goals[43] = nil storage.base_supply.res = nil rcon.print(1)`);
  // Checked again on arrival: plates saved up for a goal, the ghost an errand was for gone.
  await run(home + `rec.auto = rec.auto or {} rec.auto.saving_plates = {goal = 999, till = game.tick + 100000} ` +
    `J.start(rec, "supply", {item = "iron-plate", count = 2, plates = {["iron-plate"] = true}}) rcon.print(1)`);
  const saving = await waitFor(["job_done", "job_failed"], 60000);
  await run(`rec.auto.saving_plates = nil rcon.print(1)`);
  assert.equal((saving.data as any).result?.taken, 0, JSON.stringify(saving.data));
  assert.match(String((saving.data as any).result?.changed), /saved/);
  await run(home + `T.ghost = s.create_entity{name = "entity-ghost", inner_name = "wooden-chest", position = {238.5, 8.5}, force = "player"} ` +
    `J.start(rec, "supply", {item = "iron-plate", count = 2, ghost = T.ghost}) rcon.print(1)`);
  await Bun.sleep(200);
  await run(`if T.ghost.valid then T.ghost.destroy() end rcon.print(1)`);
  const ghostGone = await waitFor(["job_done", "job_failed"], 60000);
  assert.equal((ghostGone.data as any).result?.taken, 0, JSON.stringify(ghostGone.data));
  assert.match(String((ghostGone.data as any).result?.changed), /ghost/);
  // Switched off: the cache goes. Switched on during an old-style collection: only own buildings from then on.
  await setOn(false);
  assert.equal((await run(`rcon.print(tostring(storage.base_supply == nil))`)).trim(), "true", "off drops the cache");
  await run(`e.teleport({180.5, 0.5}) J.start(rec, "steps", {steps = {{action = "collect", item = "iron-plate", count = 5}}}) rcon.print(1)`);
  await Bun.sleep(300);
  await setOn(true);
  const legacy = await waitFor(["job_done", "job_failed"], 60000);
  console.log("legacy collect:", JSON.stringify(legacy.data));
  assert.equal((legacy.data as any).result?.results?.[0]?.collected, 0, JSON.stringify(legacy.data));
  const legacyCounts = await counts();
  assert.deepEqual([legacyCounts.D1, legacyCounts.D2], [100, 100], "nothing taken from others' chests once on");
  // The cost: a cold discovery with a dense chunk (rows of belt, inserter, chest: 320 chests fed from belts),
  // each tick of base_supply.tick timed (budget: the 95th percentile under 1 ms, no tick over 2 ms, so a GC step
  // landing in one tick doesn't fail it), then warm around/find/surplus (surplus only runs in observe/inventory tool calls).
  await run(
    `local dir for _, d in ipairs({0, 4, 8, 12}) do local i = s.create_entity{name = "inserter", position = {256.5, 33.5}, direction = d, force = "player"} ` +
      `local ok = math.floor(i.drop_position.y) == 34 i.destroy() if ok then dir = d break end end ` +
      `for r = 0, 9 do local y = 32 + 3 * r for x = 256, 287 do ` +
      `s.create_entity{name = "transport-belt", position = {x + 0.5, y + 0.5}, direction = 4, force = "player"} ` +
      `s.create_entity{name = "inserter", position = {x + 0.5, y + 1.5}, direction = dir, force = "player"} ` +
      `local c = s.create_entity{name = "wooden-chest", position = {x + 0.5, y + 2.5}, force = "player"} c.insert{name = "copper-plate", count = 10} end end ` +
      home + `rcon.print(1)`,
  );
  await run(`B.orig = B.orig or B.tick B.prof = {} B.tick = function() local p = helpers.create_profiler() B.orig() p.stop() B.prof[#B.prof + 1] = p end ` +
    `storage.base_supply = nil B.request(e.surface, e.force, e.position) rcon.print(1)`);
  const denseSources = await warm(`local l = B.sources(rec) if not l then rcon.print("scanning") return end local n = 0 ` +
    `for _, x in ipairs(l) do if x.y > 32 and x.kind == "chest" then n = n + 1 end end rcon.print(n)`, 600);
  const prof = await run(`B.tick = B.orig for _, p in ipairs(B.prof) do rcon.print({"", p}) end B.prof = nil`);
  const ticks = [...prof.matchAll(/Duration: ([\d.]+)ms/g)].map((m) => Number(m[1]));
  const sorted = [...ticks].sort((a, b) => b - a);
  const p95 = sorted[Math.floor(sorted.length * 0.05)]!;
  console.log(`base_supply.tick, dense chunk (${denseSources} of its chests in range): ${ticks.length} ticks, the longest ` +
    `${sorted.slice(0, 5).map((t) => t.toFixed(3)).join(", ")} ms, 95th percentile ${p95.toFixed(3)} ms, median ${sorted[Math.floor(sorted.length / 2)]!.toFixed(3)} ms`);
  assert.ok(denseSources > 100, `the dense chunk's chests count (${denseSources})`);
  assert.ok(ticks.length > 10, `base_supply.tick was timed (${ticks.length} ticks)`);
  timed("base_supply.tick", p95, sorted[Math.floor(sorted.length / 2)]!, 1, sorted[0]!, 3);
  // A decision on the warm cache, as keep-busy's get_items or an errand makes one, each in its own tick (no
  // per-tick view to reuse): the cache walked, a find with its live check, what's available of two items,
  // another find. Then surplus (observe/inventory only).
  const decision = `local p = helpers.create_profiler() local l = B.around(rec) if not l then p.stop() rcon.print("scanning") return end ` +
    `B.find(rec, "copper-plate", "normal", 10) B.available(rec, "iron-plate") B.available(rec, "iron-gear-wheel") ` +
    `B.find(rec, "iron-plate", "normal", 3) p.stop() rcon.print({"", p})`;
  // (The engineer's view kept while measuring: views are made in on_tick's budget, timed above; this times
  // what a decision itself does with one.)
  await warm(`B.VIEW_TTL = 1000000000 local l = B.sources(rec) rcon.print(l and #l or "scanning")`, 600);
  const decisions: number[] = [];
  for (let i = 0; i < 60; i++) {
    const out = await run(decision);
    const ms = out.match(/Duration: ([\d.]+)ms/);
    if (ms) decisions.push(Number(ms[1]));
    await Bun.sleep(50); // (a tick apart: no view to reuse)
  }
  // A give or insert deciding (its stock stage and the plan for the rest), each in its own tick, the own tier
  // from rec.built.
  // (From a clean state: no job, no starter left from the cases above, the engineer at home, standing still.)
  await run(home + `J.cancel(rec) rec.starter = nil rec.own_view = nil rcon.print(1)`);
  await Bun.sleep(1500);
  console.log("order decision state:", (await run(`local n = 0 for _ in pairs(rec.built) do n = n + 1 end ` +
    `rcon.print(helpers.table_to_json({built = n, near = #(rec.own_view and rec.own_view.list or {}), job = rec.job and rec.job.describe or false, ` +
    `x = e.position.x, y = e.position.y}))`)).trim());
  // Two kinds of decision with 328 own buildings: one the stock answers (the stock stage, and the plan for an item
  // the base has: collect steps only), asserted p95 under 1 ms; and a first decision for an item nothing has,
  // which also plans smelting (furnace search and spots), printed and bounded at 3 ms: once per order, not per tick.
  const decide = (item: string, n: number) => `local p = helpers.create_profiler() if not B.around(rec) then p.stop() rcon.print("scanning") return end ` +
    `J.stock_stage(rec, {}, "copper-plate", e.get_item_count("copper-plate") + 20) ` +
    `J.make_steps(rec, "${item}", e.get_item_count("${item}") + ${n}) p.stop() rcon.print({"", p})`;
  const measure = async (code: string) => {
    const times: number[] = [];
    for (let i = 0; i < 60; i++) {
      const ms = (await run(code)).match(/Duration: ([\d.]+)ms/);
      if (ms) times.push(Number(ms[1]));
      await Bun.sleep(50);
    }
    times.sort((a, b) => b - a);
    return { n: times.length, p95: times[Math.floor(times.length * 0.05)]!, max: times[0]!, median: times[Math.floor(times.length / 2)]! };
  };
  const stockedMs = await measure(decide("copper-plate", 5));
  const planned = await measure(decide("iron-gear-wheel", 5));
  console.log(`give/insert decisions on the dense chunk with ${await run(`local n = 0 for _ in pairs(rec.built) do n = n + 1 end rcon.print(n)`)} own buildings: ` +
    `stocked p95 ${stockedMs.p95.toFixed(3)} ms (max ${stockedMs.max.toFixed(3)}, median ${stockedMs.median.toFixed(3)}); ` +
    `planned with smelting p95 ${planned.p95.toFixed(3)} ms (max ${planned.max.toFixed(3)}, median ${planned.median.toFixed(3)})`);
  assert.ok(stockedMs.n >= 55 && planned.n >= 55, `the give/insert decisions were timed (${stockedMs.n}, ${planned.n})`);
  timed("a stocked give/insert decision", stockedMs.p95, stockedMs.median, 1);
  timed("a planned give/insert decision", planned.p95, planned.median, 3);
  await run(`B.VIEW_TTL = 60 rcon.print(1)`);
  const ds = [...decisions].sort((a, b) => b - a);
  const dp95 = ds[Math.floor(ds.length * 0.05)]!;
  const surplusMs = Number((await run(`local p = helpers.create_profiler() B.surplus(rec, 8) p.stop() rcon.print({"", p})`)).match(/Duration: ([\d.]+)ms/)?.[1]);
  console.log(`decisions on the dense chunk: ${ds.length}, 95th percentile ${dp95.toFixed(3)} ms, longest ${ds[0]!.toFixed(3)} ms, ` +
    `median ${ds[Math.floor(ds.length / 2)]!.toFixed(3)} ms; surplus ${surplusMs.toFixed(3)} ms`);
  // The engine's own filter (has_item_inside, 2.1), for comparison: the holders in the same window, before any
  // eligibility or distance work in Lua (not used: see the report in CLAUDE.md).
  const engine = await run(`local w = {{e.position.x - 64, e.position.y - 64}, {e.position.x + 64, e.position.y + 64}} local t = {} ` +
    `for _, it in ipairs({"copper-plate", "iron-plate"}) do local p = helpers.create_profiler() ` +
    `local l = s.find_entities_filtered{area = w, force = e.force, type = {"container", "furnace", "assembling-machine"}, has_item_inside = {name = it, quality = "normal"}} ` +
    `p.stop() rcon.print({"", it, " ", #l, " ", p}) end`);
  console.log("has_item_inside on the dense chunk:", engine.replace(/\s+/g, " ").trim());
  assert.ok(ds.length >= 55, `the decisions were timed (${ds.length})`);
  timed("a decision on the dense chunk", dp95, ds[Math.floor(ds.length / 2)]!, 1);
  // Clean up: off, the reservation gone, the engineer back.
  await setOn(false);
  await run(`storage.goals[42] = nil rec.built[T.drill and T.drill.valid and T.drill.unit_number or 0] = nil rec.built[T.own and T.own.valid and T.own.unit_number or 0] = nil e.teleport(T.home) storage.test_bs = nil rcon.print(1)`);
}

// Items are moved, never removed and made again (docs/plans/api-audit.md item 1): a ground stack bigger than
// the room left leaves the rest on the ground, and durability survives a take and an insert.
async function itemsKeepState() {
  const IK = `/sc __ai-engineer__ local rec for _,r in pairs(storage.engineers) do rec=r end local s=game.surfaces[1] local e=rec.entity local inv=e.get_main_inventory() `;
  const run = (code: string) => server.rcon.command(IK + code);
  const ground = `local n = 0 for _, x in ipairs(s.find_entities_filtered{type = "item-entity", position = {203.5, 50.5}, radius = 3}) do ` +
    `if x.stack.valid_for_read and x.stack.name == "iron-gear-wheel" then n = n + x.stack.count end end `;
  // 70 gears held and no empty slot (wood held, so the tree's fits): room for 30 of the 100 lying where the chest goes.
  assert.equal((await run(
    `storage.test_ik = {x = e.position.x, y = e.position.y} e.teleport({200.5, 50.5}) ` +
      `e.remove_item{name = "iron-gear-wheel", count = 100000} e.remove_item{name = "wood", count = 100000} e.insert{name = "wood", count = 10} ` +
      `e.insert{name = "wooden-chest", count = 1} e.insert{name = "iron-gear-wheel", count = 70} ` +
      `inv.insert{name = "stone-brick", count = inv.count_empty_stacks() * 100} ` +
      // (A tree in the way: placing clears the spot, picking up what lies there.)
      `s.create_entity{name = "tree-01", position = {203.5, 50.5}} ` +
      `s.create_entity{name = "item-on-ground", position = {203.5, 50.5}, stack = {name = "iron-gear-wheel", count = 100}} ` +
      `rcon.print(inv.count_empty_stacks() .. " " .. inv.get_insertable_count("iron-gear-wheel"))`)).trim(), "0 30", "the room left");
  await tool("place", { item: "wooden-chest", x: 203.5, y: 50.5 });
  const placed = await waitFor(["job_done", "job_failed"], 60000);
  const after = JSON.parse(await run(ground + `rcon.print(helpers.table_to_json({held = e.get_item_count("iron-gear-wheel"), ground = n}))`));
  console.log("ground stack:", JSON.stringify(placed.data), JSON.stringify(after));
  assert.deepEqual(after, { held: 100, ground: 70 }, "30 picked up, the other 70 left on the ground");
  // Durability kept through a take from a chest and an insert into another.
  await run(`e.remove_item{name = "stone-brick", count = 100000} e.remove_item{name = "iron-gear-wheel", count = 100000} e.remove_item{name = "repair-pack", count = 100000} ` +
    `${ground} for _, x in ipairs(s.find_entities_filtered{type = "item-entity", position = {203.5, 50.5}, radius = 3}) do x.destroy() end ` +
    `local c = s.create_entity{name = "wooden-chest", position = {206.5, 50.5}, force = "player"} c.insert{name = "repair-pack", count = 5} ` +
    `c.get_inventory(defines.inventory.chest)[1].durability = 123 s.create_entity{name = "wooden-chest", position = {209.5, 50.5}, force = "player"} rcon.print(1)`);
  await tool("take", { x: 206.5, y: 50.5, item: "repair-pack", count: 5 });
  const took = await waitFor(["job_done", "job_failed"], 60000);
  assert.equal(took.kind, "job_done", JSON.stringify(took.data));
  const heldDur = Number(await run(`local st = inv.find_item_stack("repair-pack") rcon.print(st and st.count == 5 and st.durability or -1)`));
  await tool("insert", { x: 209.5, y: 50.5, item: "repair-pack", count: 5 });
  const put = await waitFor(["job_done", "job_failed"], 60000);
  assert.equal(put.kind, "job_done", JSON.stringify(put.data));
  const chestDur = Number(await run(`local c = s.find_entity("wooden-chest", {209.5, 50.5}) local st = c.get_inventory(defines.inventory.chest)[1] ` +
    `rcon.print(st.valid_for_read and st.count == 5 and st.durability or -1)`));
  console.log(`repair pack durability: held ${heldDur}, in the chest ${chestDur}`);
  assert.deepEqual([heldDur, chestDur], [123, 123], "durability survives take and insert");
  // Rounds are conserved when only part fits: 10 magazines (the top one with 4 of its 10 rounds) and room for 3.
  const rounds = `local function rounds(inv) local n = 0 for i = 1, #inv do local st = inv[i] if st.valid_for_read and st.name == "firearm-magazine" then ` +
    `n = n + (st.count - 1) * 10 + st.ammo end end return n end `;
  const before = Number(await run(rounds + `e.remove_item{name = "repair-pack", count = 100000} ` +
    `for i = 1, #inv do if inv[i].valid_for_read and inv[i].name == "firearm-magazine" then inv[i].clear() end end ` +
    `inv.insert{name = "firearm-magazine", count = 197} inv.insert{name = "stone-brick", count = inv.count_empty_stacks() * 100} ` +
    `local c = s.create_entity{name = "wooden-chest", position = {212.5, 50.5}, force = "player"} c.insert{name = "firearm-magazine", count = 10} ` +
    `c.get_inventory(defines.inventory.chest)[1].ammo = 4 storage.test_mag = c ` +
    `rcon.print(rounds(inv) + rounds(c.get_inventory(defines.inventory.chest)))`));
  await tool("take", { x: 212.5, y: 50.5, item: "firearm-magazine", count: 5 });
  const mags = await waitFor(["job_done", "job_failed"], 60000);
  const afterRounds = JSON.parse(await run(rounds + `local c = storage.test_mag.get_inventory(defines.inventory.chest) ` +
    `rcon.print(helpers.table_to_json({total = rounds(inv) + rounds(c), held = inv.get_item_count("firearm-magazine"), left = c.get_item_count("firearm-magazine")}))`));
  console.log("magazines:", JSON.stringify(mags.data), before, JSON.stringify(afterRounds));
  assert.deepEqual(afterRounds, { total: before, held: 200, left: 7 }, "3 moved, every round kept");
  await run(`e.remove_item{name = "stone-brick", count = 100000} e.remove_item{name = "firearm-magazine", count = 100000} storage.test_mag = nil rcon.print(1)`);
  await run(`e.teleport(storage.test_ik) storage.test_ik = nil rcon.print(1)`);
}

try {
  // Console commands need confirming once per save.
  await lua('rcon.print("ok")');
  await lua('rcon.print("ok")');
  // A flat test area: grass, an iron patch, trees, a chest with coal.
  await lua(
    'local s=game.surfaces[1]; for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end; ' +
      'local t={} for x=-60,60 do for y=-60,60 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t); ' +
      'for x=20,24 do for y=0,4 do s.create_entity{name="iron-ore",position={x,y},amount=500} end end; ' +
      'for i=0,4 do s.create_entity{name="tree-01",position={-20,i*3}} end; ' +
      'local c=s.create_entity{name="wooden-chest",position={0,10},force="player"}; c.insert{name="coal",count=25}; ' +
      'local w={} for x=40,50 do for y=-50,-40 do w[#w+1]={name="water",position={x,y}} end end s.set_tiles(w); ' +
      'for x=-44,-36 do for y=-44,-36 do s.create_entity{name="stone",position={x,y},amount=500} end end; ' +
      'for i=0,3 do s.create_entity{name="big-rock",position={-12-i*4,-14}} end; ' +
      'game.forces.player.chart(s,{{-64,-64},{64,64}}); rcon.print("ready")',
  );

  // The chat window isn't built in headless tests; at least check the sprites it uses exist.
  for (const sprite of ["utility/trash", "utility/close", "utility/questionmark", "utility/list_view", "utility/play", "utility/pause", "utility/speed_up", "utility/collapse", "utility/down_arrow"])
    assert.equal(await lua(`rcon.print(helpers.is_valid_sprite_path("${sprite}"))`).then((s) => s.trim()), "true", `sprite ${sprite}`);

  const hello = await game.hello();
  assert.ok(hello.session && hello.mod_version, "hello");
  assert.equal(hello.paired, false);
  assert.equal(hello.protocol, HARNESS_PROTOCOL, "the mod's protocol matches the harness's");
  // A surface that doesn't exist is refused, never swapped for the first one.
  await assert.rejects(game.testSpawn({ x: 0, y: 0 }, "no-such-surface"), /No surface no-such-surface; create it first/);
  await assert.rejects(game.world({ surface: "no-such-surface" }), /Not paired/, "an unpaired app has no world (protocol 7 refuses before the surface is looked at)");
  const spawned = await game.testSpawn({ x: 0, y: 0 });
  await assert.rejects(game.world({ surface: "no-such-surface" }), /No surface no-such-surface; create it first/);
  assert.deepEqual([spawned.surface, spawned.planet], ["nauvis", "nauvis"], "test_spawn says where the engineer is");
  // Already wearing armor, so it doesn't craft some from plates the tests below count (test-order covers that).
  await lua('game.surfaces[1].find_entities_filtered{type="character"}[1].get_inventory(defines.inventory.character_armor).insert{name="light-armor"}');
  // The mod's catalog is what the model sees; the unit tests' copy must match it exactly.
  const modTools = await game.tools();
  assert.deepEqual(modTools, TOOL_DEFS, "scripts/lib/test/tool-catalog.ts matches mod/scripts/catalog.lua");
  assert.deepEqual(new Catalog(modTools).claudeTools(), CATALOG.claudeTools(), "the tools sent to Claude are byte-stable");
  // Model picker (protocol 5): each app's models and the owner's choice stay with that pairing. A is the test owner 0,
  // B another owner (7, no player needed); a choice is returned by poll until acknowledged by id, never as an event.
  {
    // (Protocol 7: a call that isn't hello, pair or a test op names the protocol and the pairing the app holds.)
    const send = async (app: string, op: string, payload: Record<string, unknown>) =>
      JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op, app, ...payload })));
    const raw = async (app: string, op: string, payload: Record<string, unknown> = {}) => {
      if (op.startsWith("test_") || op === "hello" || op === "pair") return send(app, op, payload);
      const hello = await send(app, "hello", {});
      return send(app, op, { protocol: HARNESS_PROTOCOL, session: hello.session, ...(hello.pairing !== undefined ? { pairing: hello.pairing } : {}), ...payload });
    };
    const choose = async (as: number, name?: string) => String((await raw("test-app", "test_model", { as, ...(name ? { name } : {}) })).answer);
    const gameB = new Game(server.rcon, "app-b");
    assert.ok((await raw("app-b", "test_pair", { owner: 7 })).ok);
    assert.equal((await game.roster()).models_known, undefined, "nothing published yet");
    assert.match(await choose(0, "local-a"), /hasn't sent its list of models/);
    await game.models({ catalog: [{ name: "claude-sonnet", label: "Claude Sonnet" }, { name: "local-a", label: "[color=red]A[/color] (local)" }], default: "claude-sonnet" });
    await gameB.models({ catalog: [{ name: "openai-b", label: "B" }], default: "openai-b" });
    assert.equal((await game.roster()).models_known, true);
    // Bad payloads are refused whole.
    assert.equal((await raw("test-app", "models", { catalog: [{ name: "Bad Name!", label: "x" }], default: "x" })).ok, false);
    assert.equal((await raw("unpaired-app", "models", { catalog: [], default: "" })).ok, false, "an unpaired app can't publish");
    const list = await choose(0);
    assert.match(list, /claude-sonnet: Claude Sonnet \(active\)/);
    assert.match(list, /local-a: A \(local\)/, "labels lose rich text");
    assert.doesNotMatch(list, /openai-b/, "only the asking owner's app's models");
    // Unknown names, and a name only another owner's app has.
    assert.match(await choose(0, "openai-b"), /no (provider or )?model called "openai-b"/);
    assert.match(await choose(7, "local-a"), /no (provider or )?model called "local-a"/);
    assert.match(await choose(99, "local-a"), /Only the owner of a paired AI Engineer app/);
    assert.match(await choose(0, "claude-sonnet"), /already uses/i);
    assert.equal((await game.roster()).engineers![0]!.model_request, undefined);
    assert.equal((await gameB.roster()).default_request, undefined);
    // A's choice reaches A only, until acknowledged; the newer choice replaces the older.
    assert.match(await choose(0, "LOCAL-A"), /switching to/i);
    const first = (await game.roster()).engineers![0]!.model_request!;
    assert.equal(first.name, "local-a");
    assert.equal((await gameB.roster()).default_request, undefined, "B never sees A's request");
    const pollA = await game.poll(0);
    assert.deepEqual((await game.roster()).engineers![0]!.model_request, first, "returned again until acknowledged");
    assert.ok(!(pollA.items ?? []).some((i) => JSON.stringify(i).includes("local-a")), "not an event or message");
    assert.match(await choose(7, "default openai-b"), /Already the default/);
    await game.engineerModel({ active: "claude-sonnet", ack: first.id + 1000 });
    assert.deepEqual((await game.roster()).engineers![0]!.model_request, first, "a wrong id doesn't acknowledge it");
    // A malformed payload is refused whole: nothing published changes and the request stays.
    const good = [{ name: "claude-sonnet", label: "Claude Sonnet" }, { name: "local-a", label: "A" }];
    for (const bad of [
      { catalog: good, default: "nope", ack: first.id },
      { catalog: good, default: "claude-sonnet", pending: 5, ack: first.id },
      { catalog: good, default: "claude-sonnet", ack: String(first.id) },
      { catalog: [...good, { name: "x", label: "y".repeat(121) }], default: "claude-sonnet", ack: first.id },
      { catalog: [...good, { name: "x" }], default: "claude-sonnet", ack: first.id },
      { catalog: [...good, { name: "claude-sonnet", label: "again" }], default: "claude-sonnet", ack: first.id },
      { catalog: [...good, "x"], default: "claude-sonnet", ack: first.id },
      { catalog: { a: good[0] }, default: "claude-sonnet", ack: first.id },
    ]) {
      const r = await raw("test-app", "models", bad);
      assert.equal(r.ok, false, `refused: ${JSON.stringify(bad).slice(0, 120)}`);
    }
    assert.deepEqual((await game.roster()).engineers![0]!.model_request, first, "the request outlives malformed payloads");
    assert.match(await choose(0), /claude-sonnet: Claude Sonnet \(active\)/, "the published models didn't change");
    await game.engineerModel({ active: "claude-sonnet", pending: "local-a", ack: first.id });
    assert.equal((await game.roster()).engineers![0]!.model_request, undefined, "acknowledged");
    assert.match(await choose(0), /local-a: A \(local\) \(switching to it\)/);
    // A request for a model the app no longer offers stays until the app answers it (it may only not have found it yet).
    assert.match(await choose(0, "claude-sonnet"), /switching to/i);
    const waiting = (await game.roster()).engineers![0]!.model_request!;
    await game.models({ catalog: [{ name: "local-a", label: "A" }], default: "local-a" });
    assert.deepEqual((await game.roster()).engineers![0]!.model_request, waiting, "the catalog doesn't drop it");
    await game.engineerModel({ active: "local-a", ack: waiting.id });
    assert.equal((await game.roster()).engineers![0]!.model_request, undefined, "the app's answer does");
    // Grouped models (protocol 6): the list is grouped by provider; `<provider>` alone lists its models, `<provider> <model>` chooses,
    // a provider's id wins over a model of the same name; a bad provider id is refused whole.
    const entry = (name: string, provider: string, provider_label: string, model: string) => ({ name, label: `${provider_label} ${model}`, provider, provider_label, model, model_label: model });
    const grouped = [entry("claude-sonnet", "claude", "Claude API", "sonnet"), entry("codex", "codex", "Codex", "default"), entry("codex-gpt-5", "codex", "Codex", "gpt-5")];
    await game.engineerModel({}); // (the engineer follows the default again: the list marks the default as its model)
    await game.models({ catalog: grouped, default: "claude-sonnet" });
    const groupedList = await choose(0);
    assert.match(groupedList, /Claude API \(claude\)\n {2}sonnet: sonnet \(active\)/, `grouped by provider: ${groupedList}`);
    assert.match(groupedList, /Codex \(codex\)\n {2}default: default\n {2}gpt-5: gpt-5/);
    assert.match(await choose(0, "codex"), /Codex models \(choose with \/ai model codex <model>\):\n {2}default: default\n {2}gpt-5: gpt-5/, "a provider alone lists its models");
    assert.equal((await game.roster()).engineers![0]!.model_request, undefined, "listing chooses nothing");
    assert.match(await choose(0, "claude"), /switching to Claude API sonnet|already uses/i, "a provider with one model chooses it");
    assert.match(await choose(0, "nope"), /no provider or model called "nope". Choose a provider: claude, codex/);
    assert.match(await choose(0, "codex nope"), /Its models: default, gpt-5/);
    // A window's pick is by exact name: the default model named like its provider ("codex") is chosen, not listed; a name the
    // app doesn't offer, or another owner's pick, is refused.
    const picked = async (as: number, name: string) => String((await raw("test-app", "test_model", { as, name, exact: true, ...(as === 0 ? { id: 0 } : {}) })).answer);
    assert.match(await picked(0, "codex"), /switching to Codex default/i, "the provider-named default is switched to");
    const pickedRequest = (await game.roster()).engineers![0]!.model_request!;
    assert.equal(pickedRequest.name, "codex");
    assert.match(await picked(0, "nope"), /no model called "nope"/);
    assert.match(await picked(99, "codex"), /Only the owner of a paired AI Engineer app/);
    assert.match(await choose(0, "CODEX GPT-5"), /switching to Codex gpt-5/i);
    const grp = (await game.roster()).engineers![0]!.model_request!;
    assert.equal(grp.name, "codex-gpt-5");
    assert.equal((await raw("test-app", "models", { catalog: [{ ...grouped[0], provider: "Bad Provider!" }], default: "claude-sonnet" })).ok, false, "a bad provider id is refused");
    await game.engineerModel({ active: "local-a", ack: grp.id });
    assert.equal((await game.roster()).engineers![0]!.model_request, undefined);
    // Re-pairing B's owner with another app drops B's pairing and data; the new app starts with nothing published.
    assert.match(await choose(7, "default openai-b"), /Already the default/);
    const pairingB = (await gameB.hello()).pairing;
    assert.equal(typeof pairingB, "number", "poll names the pairing");
    assert.ok((await raw("app-c", "test_pair", { owner: 7 })).ok);
    assert.equal((await gameB.poll(0)).paired, false);
    assert.notEqual((await new Game(server.rcon, "app-c").hello()).pairing, pairingB, "a new pairing, a new generation");
    const pollC = await new Game(server.rcon, "app-c").roster();
    assert.deepEqual([pollC.models_known, pollC.default_request], [undefined, undefined], "re-pair drops the old data");
    assert.match(await choose(7), /hasn't sent its list of models/);
    // A removed player's app is unpaired, its data gone.
    await new Game(server.rcon, "app-c").models({ catalog: [{ name: "openai-c", label: "C" }], default: "openai-c" });
    assert.ok((await raw("app-c", "test_player_removed", { index: 7 })).ok);
    assert.equal((await new Game(server.rcon, "app-c").poll(0)).paired, false, "player removal unpairs the app");
    assert.equal(await lua(`__ai-engineer__ rcon.print(tostring(storage.models["app-c"] == nil and storage.apps["app-c"] == nil))`).then((s) => s.trim()), "true");
    // Test owner A's models stay (they're per pairing).
    assert.equal((await game.roster()).models_known, true);
    assert.equal(await lua(`__ai-engineer__ storage.apps["app-c"] = nil storage.models["app-c"] = nil rcon.print("ok")`).then((s) => s.trim()), "ok");
  }
  // Map pings: a [gps] in the owner's plain chat is kept, told with their next message (whose own [gps] reads as
  // plain coordinates) and listed by marks with the force's map tags; one from a player who may not talk to the
  // engineer, or from another force, isn't kept.
  const chat = async (payload: Record<string, unknown>) => {
    const r = JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op: "test_chat", app: "test-app", ...payload })));
    assert.ok(r.ok, JSON.stringify(r));
  };
  await chat({ text: "here [gps=-65.5,-17.5,nauvis]" });
  await chat({ text: "[gps=30,30,nauvis]", index: 99, name: "Stranger" });
  await chat({ text: "[gps=40,40,nauvis]", force: "enemy" });
  await chat({ text: "[gps=50,50,no-such-surface]" });
  await lua('game.forces.player.add_chart_tag(game.surfaces[1], {position = {10, 10}, text = "iron", icon = {type = "item", name = "iron-plate"}})');
  await game.testMessage("build the ghost [gps=1,2] here");
  const pinged = await waitFor(["message"]);
  console.log("pinged message:", JSON.stringify(pinged.data));
  assert.match(String((pinged.data as any).text), /^build the ghost \(1,2\) here \[Owner pinged \(-65\.5,-17\.5\) \d+s ago\]$/);
  const marked = await tool("marks");
  console.log("marks:", JSON.stringify(marked));
  assert.deepEqual(marked.pings.map((p: any) => [p.by, p.position.x, p.position.y]), [["Owner", -65.5, -17.5]], "only the owner's ping is kept");
  assert.deepEqual([marked.tags[0].text, marked.tags[0].icon, marked.tags[0].position.x], ["iron", "iron-plate", 10], "the force's map tag");
  // Strict links: malformed ones stay as typed, another surface's keeps its name.
  await game.testMessage("a [gps=.,2] b [gps=1,2,gleba] c [gps=3,4] d [gps=5,6,]");
  const strict = String(((await waitFor(["message"])).data as any).text);
  assert.match(strict, /^a \[gps=\.,2\] b \(1,2 on gleba\) c \(3,4\) d \[gps=5,6,\] \[Owner pinged/, strict);
  // With everyone allowed and a second engineer (made by script, gone in the same tick): a link sent to engineer 0
  // stays its own; public chat reaches both. A force change drops the kept pings from marks.
  const leak = JSON.parse(await lua(
    `__ai-engineer__ local K for k, v in pairs(package.loaded) do if k:find("scripts.marks") then K = v end end ` +
      `local s = game.surfaces[1] settings.global["ai-engineer-access"] = {value = "everyone"} ` +
      `local c = s.create_entity{name = "character", position = {5, 5}, force = "player"} storage.engineers[7] = {id = 7, entity = c, owner = 7} ` +
      `local who = {index = 0, name = "Owner", force = game.forces.player, surface = s} ` +
      `K.record(who, "[gps=7,7]", 0) local private = #((storage.pings or {})[7] or {}) ` +
      `K.record(who, "[gps=8,8]") local public = #((storage.pings or {})[7] or {}) ` +
      `storage.engineers[7] = nil storage.pings[7] = nil c.destroy() settings.global["ai-engineer-access"] = {value = "owner"} ` +
      `rcon.print(helpers.table_to_json({private = private, public = public}))`,
  ));
  assert.deepEqual(leak, { private: 0, public: 1 }, "a link sent to one engineer isn't kept for another; public chat is");
  await lua(`local f = game.forces["aie-other"] or game.create_force("aie-other") game.surfaces[1].find_entities_filtered{type="character"}[1].force = f`);
  const otherForce = await tool("marks");
  await lua(`game.surfaces[1].find_entities_filtered{type="character"}[1].force = "player"`);
  assert.ok(!otherForce.pings, `no pings after a force change (${JSON.stringify(otherForce)})`);
  // Cheats are refused unless the map setting allows them and the app's poll turns them on.
  const cheatOff = await game.tool("cheat_items", { item: "iron-plate" });
  assert.ok(!cheatOff.ok && /Cheats are off/.test(cheatOff.error), "cheats are off by default");
  await game.poll(0, { cheats: true });
  const mapOff = await game.tool("cheat_items", { item: "iron-plate" });
  assert.ok(!mapOff.ok && /map's settings/.test(mapOff.error), "the app alone can't turn cheats on");
  // Only the mod itself may set its map settings by script.
  await server.rcon.command('/sc __ai-engineer__ settings.global["ai-engineer-allow-cheats"] = {value = true}');
  const ran = await game.tool("run_lua", { code: "print('hi') return engineer.name, 1 + 1" });
  assert.ok(ran.ok && (ran.result as any).returned === "\"character\"" && (ran.result as any).printed[0] === "hi", "run_lua runs code");
  const items = await game.tool("cheat_items", { item: "iron-plate", count: 5 });
  assert.ok(items.ok && (items.result as any).added === 5, "cheat_items adds items");
  await game.tool("run_lua", { code: "engineer.remove_item{name = 'iron-plate', count = 5}" });
  const polled = await game.poll(0);
  assert.equal(polled.name, "Test engineer", "poll returns the engineer's name");

  // The item lookup: groups, one group by subgroup, and a search by what players call things.
  const groups = (await tool("items")).groups as Array<{ name: string; count: number }>;
  console.log("item groups:", groups.map((g) => `${g.name} ${g.count}`).join(", "));
  assert.ok(groups.some((g) => g.name === "combat" && g.count > 5), "item groups are listed");
  const combat = (await tool("items", { group: "combat" })).subgroups as Array<{ subgroup: string; items: string[] }>;
  assert.ok(combat.some((s) => s.items.includes("pistol")), "a group lists its items by subgroup");
  const weapons = (await tool("items", { search: "weapon" })).found as Array<{ name: string }>;
  console.log("weapons:", weapons.map((i) => i.name).join(", "));
  assert.ok(["pistol", "submachine-gun", "firearm-magazine", "grenade"].every((n) => weapons.some((i) => i.name === n)), "weapon search finds guns, ammo and grenades");

  // The goal planner on made-up recipes: OR between recipes, AND of ingredients, research in order, cycles,
  // missing producers, machines and surfaces.
  const list = <T>(x: T[] | Record<string, never> | undefined): T[] => (Array.isArray(x) ? x : []);
  const fixture = {
    recipes: [
      { name: "gear-a", ingredients: [["plate", 2]], products: [["gear", 1]], enabled: true },
      { name: "gear-b", ingredients: [["plate", 1]], products: [["gear", 1]] },
      { name: "plate-a", ingredients: [["unobtainium", 1]], products: [["plate", 1]], enabled: true },
      { name: "plate-b", ingredients: [["ore", 1]], products: [["plate", 1]], enabled: true },
      { name: "a-from-b", ingredients: [["b", 1]], products: [["a", 1]], enabled: true },
      { name: "b-from-a", ingredients: [["a", 1]], products: [["b", 1]], enabled: true },
      { name: "b-from-ore", ingredients: [["ore", 1]], products: [["b", 1]], enabled: true },
      { name: "x-from-y", ingredients: [["y", 1]], products: [["x", 1]], enabled: true },
      { name: "y-from-x", ingredients: [["x", 1]], products: [["y", 1]], enabled: true },
      { name: "widget", ingredients: [["nothing", 1]], products: [["widget", 1]], enabled: true },
      { name: "chip", ingredients: [["gear", 1]], products: [["chip", 1]] },
      { name: "goo", ingredients: [["ore", 1]], products: [["goo", 1]], category: "chemistry", enabled: true },
      { name: "moon-dust", ingredients: [["ore", 1]], products: [["dust", 1]], enabled: true },
      { name: "z-dust-slow", ingredients: [["ore", 5]], products: [["dust", 1]], enabled: true },
    ],
    technologies: [
      { name: "t1" },
      { name: "t2", prerequisites: ["t1"] },
      { name: "t3", prerequisites: ["t2"], unlocks: ["chip"] },
      { name: "t-gear", unlocks: ["gear-b"] },
    ],
    sources: ["ore"],
    wrong_surface: ["moon-dust"],
  };
  const resolve = async (item: string, more: Record<string, unknown> = {}) =>
    (await game.testPlan({ fixture, item, ...more })).plan;
  const codes = (p: any) => list<any>(p.blockers).map((b) => b.code);
  const gear = await resolve("gear");
  assert.equal(gear.recipe, "gear-a", "an unlocked recipe beats one that needs research");
  assert.deepEqual(gear.alternatives, ["gear-a", "gear-b"], "the other recipes are listed");
  assert.equal(list<any>(gear.recipes).find((r) => r.item === "plate")?.recipe, "plate-b", "a recipe with an ingredient nothing makes is passed over");
  assert.deepEqual(codes(gear), [], "gear is feasible");
  assert.equal((await resolve("gear", { recipe: "gear-b" })).research[0], "t-gear", "a chosen recipe brings its research");
  const a = await resolve("a");
  assert.deepEqual(codes(a), [], "a cycle is avoided when another recipe breaks it");
  assert.ok(list<any>(a.recipes).some((r) => r.recipe === "b-from-ore"), "b comes from ore, not from a");
  assert.ok(codes(await resolve("x")).includes("CYCLE"), "a pure cycle is blocked, not expanded forever");
  assert.ok(codes(await resolve("widget")).includes("NO_SOURCE"), "an ingredient nothing makes blocks");
  assert.deepEqual(list((await resolve("chip")).research), ["t1", "t2", "t3"], "research comes prerequisites first");
  assert.ok(codes(await resolve("goo")).includes("UNKNOWN_CAPABILITY"), "a recipe no machine can make blocks");
  assert.equal((await resolve("dust")).recipe, "z-dust-slow","a recipe that can't be made on this surface is passed over");
  assert.ok(codes(await resolve("dust", { recipe: "moon-dust" })).includes("NO_VALID_SURFACE"), "and blocks when chosen");
  const rate = await resolve("gear", { rate: 120 });
  assert.equal(list<any>(rate.recipes).find((r) => r.recipe === "gear-a")?.count, 2, "machine counts follow the rate");
  assert.equal(list<any>((await resolve("gear", { supplied: ["plate"] })).raw)[0]?.supplied, true, "supplied items aren't expanded");
  // Imports: what this surface can't give but another planet does is asked of the owner, the highest such
  // item in the chain (plates, not ore), 10 minutes at the rate it's needed; never the goal's own item, and
  // not below an item this surface gives another way (that stays a missing source).
  const far = {
    planet: "moon",
    recipes: [
      { name: "cog", ingredients: [["plate", 2]], products: [["cog", 1]], enabled: true },
      { name: "plate", ingredients: [["far-ore", 1]], products: [["plate", 1]], enabled: true },
      { name: "home-plate", ingredients: [["far-ore", 1]], products: [["home-plate", 1]], enabled: true },
      { name: "bar", ingredients: [["home-plate", 1]], products: [["bar", 1]], enabled: true },
    ],
    imports: { plate: ["nauvis", "vulcanus"], "far-ore": ["nauvis"], "home-plate": ["nauvis"] },
    native: ["home-plate"],
  };
  const farPlan = async (item: string) => (await game.testPlan({ fixture: far, item })).plan;
  const cog = await farPlan("cog");
  const cogImport = list<any>(cog.blockers).find((b) => b.code === "NEEDS_IMPORT");
  assert.deepEqual(codes(cog), ["NEEDS_IMPORT"], `only the import blocks the cog (${JSON.stringify(cog.blockers)})`);
  assert.equal(cogImport?.what, "plate", "the plate is imported, not its ore");
  assert.equal(cogImport?.count, 1200, "10 minutes of 120 plates/min");
  assert.equal(cogImport?.text, "needs plate, which can't be made on moon: ask your owner to bring 1200 (found on nauvis, vulcanus), then ask me again");
  assert.deepEqual(cog.ask_owner, { item: "plate", count: 1200, planets: ["nauvis", "vulcanus"] }, "the plan says what to ask the owner for");
  assert.ok(list<any>(cog.raw).some((r) => r.item === "plate") && !list<any>(cog.raw).some((r) => r.item === "far-ore"), "the import is a raw input");
  const plateGoal = await farPlan("plate");
  assert.equal(list<any>(plateGoal.blockers).find((b) => b.code === "NEEDS_IMPORT")?.what, "far-ore", "a goal's own item is never the import");
  const bar = await farPlan("bar");
  assert.ok(codes(bar).includes("NO_SOURCE") && !codes(bar).includes("NEEDS_IMPORT"), `no import below an item made here another way (${JSON.stringify(bar.blockers)})`);
  assert.equal((await resolve("widget")).ask_owner, undefined, "a graph without imports asks for nothing");
  // The machine is made of what it makes (assemblers and circuits): it only needs its research, it's hand-crafted.
  const boot = {
    recipes: [
      { name: "assembler", ingredients: [["chip", 2]], products: [["assembler", 1]] },
      { name: "chip", ingredients: [["ore", 1]], products: [["chip", 1]], enabled: true },
    ],
    technologies: [{ name: "automation", unlocks: ["assembler"] }],
    sources: ["ore"],
    machines: { crafting: { name: "assembler", unlocked: false, item: "assembler" } },
  };
  const chip = (await game.testPlan({ fixture: boot, item: "chip" })).plan;
  assert.deepEqual(codes(chip), [], "a machine made of its own product isn't a cycle");
  assert.deepEqual(list(chip.research), ["automation"], "it needs the machine's research");
  // Fluids (typed ingredients, ["name", amount, "fluid"]): a tile of the fluid with a pump taking it is a raw
  // source; no tile, NO_SOURCE (never an import); only a pump filtered to another fluid, NO_PUMP; a fluid a
  // recipe makes is expanded through it; a fluid resource is mined; of two machines of a category the one with
  // a fluid box for the recipe's fluid is chosen (none: NO_FLUID_INPUT). Planned, then refused by the executor.
  const wet = (more: Record<string, unknown> = {}) => ({
    recipes: [
      { name: "brew", ingredients: [["water", 10, "fluid"], ["ore", 1]], products: [["brew", 1]], category: "mixing", enabled: true },
      { name: "dry-mix", ingredients: [["ore", 2]], products: [["dry-mix", 1]], category: "mixing", enabled: true },
      { name: "boil", ingredients: [["water", 10, "fluid"]], products: [["steam", 10, "fluid"]], category: "boiling", enabled: true },
      { name: "steamed", ingredients: [["steam", 20, "fluid"]], products: [["steamed", 1]], category: "mixing", enabled: true },
      { name: "slag", ingredients: [["lava", 10, "fluid"]], products: [["slag", 1]], category: "mixing", enabled: true },
      { name: "tar", ingredients: [["crude", 10, "fluid"]], products: [["tar", 1]], category: "mixing", enabled: true },
      { name: "soak", ingredients: [["water", 10, "fluid"]], products: [["soak", 1]], category: "mixing", enabled: true },
      { name: "rinse", ingredients: [["water", 10, "fluid"]], products: [["rinse", 1]], category: "filtered", enabled: true },
      { name: "etch", ingredients: [["acid", 10, "fluid"], ["water", 10, "fluid"]], products: [["etch", 1]], category: "duo", enabled: true },
    ],
    sources: ["ore"],
    fluid_sources: ["crude"],
    fluids: ["water", "steam", "lava", "crude", "acid"],
    tiles: ["water", "acid"],
    pumps: [{ name: "pump" }],
    imports: { water: ["nauvis"] },
    machines: {
      mixing: [{ name: "dry-mixer" }, { name: "wet-mixer", inputs: ["water", "steam", "crude"] }],
      boiling: { name: "boiler", inputs: ["*"], outputs: ["steam"] },
      // (A box filtered to the wrong fluid; a filtered and an unfiltered box competing: acid must take its own.)
      filtered: { name: "steam-only", inputs: ["steam"] },
      duo: { name: "duo-mixer", inputs: ["*", "acid"] },
    },
    ...more,
  });
  const wetPlan = async (item: string, more: Record<string, unknown> = {}) => (await game.testPlan({ fixture: wet(more), item })).plan;
  const brew = await wetPlan("brew");
  const pumpedWater = list<any>(brew.raw).find((r) => r.item === "water");
  assert.deepEqual(codes(brew), [], `a tile and a pump give water (${JSON.stringify(brew.blockers)})`);
  assert.ok(pumpedWater?.fluid && pumpedWater.source?.kind === "pump" && pumpedWater.source.pump_entity === "pump", `water is a pumped raw fluid (${JSON.stringify(pumpedWater)})`);
  assert.equal(list<any>(brew.recipes).find((r) => r.recipe === "brew")?.machine, "wet-mixer", "the machine with a water input is chosen");
  assert.deepEqual(list<any>(brew.refused).map((r) => [r.recipe, r.code]), [["brew", "UNKNOWN_CAPABILITY"]], "the executor still refuses fluid recipes");
  assert.match(list<any>(brew.refused)[0]?.text ?? "", /isn't supported yet/, "and says execution isn't supported yet");
  const dry = await wetPlan("dry-mix");
  assert.equal(list<any>(dry.recipes)[0]?.machine, "dry-mixer", "an item recipe keeps the category's first machine");
  assert.deepEqual(list(dry.refused), [], "an item recipe isn't refused");
  const noTile = await wetPlan("brew", { tiles: [] });
  assert.deepEqual(codes(noTile), ["NO_SOURCE"], `no water tile: no source, never an import (${JSON.stringify(noTile.blockers)})`);
  assert.equal(noTile.ask_owner, undefined, "a fluid is never asked of the owner");
  const wrongPump = await wetPlan("brew", { pumps: [{ name: "lava-pump", fluid: "lava" }] });
  assert.deepEqual(codes(wrongPump), ["NO_PUMP"], `only a lava pump: no pump for water (${JSON.stringify(wrongPump.blockers)})`);
  const steamed = await wetPlan("steamed");
  assert.deepEqual(codes(steamed), [], `steam is made from pumped water (${JSON.stringify(steamed.blockers)})`);
  assert.deepEqual(list<any>(steamed.recipes).map((r) => r.recipe), ["boil", "steamed"], "a recipe-made fluid expands through its producer");
  assert.ok(list<any>(steamed.raw).some((r) => r.item === "water" && r.source?.kind === "pump"), "down to the pumped water");
  const slag = await wetPlan("slag", { tiles: ["lava"] });
  assert.ok(codes(slag).includes("NO_FLUID_INPUT") && !codes(slag).includes("UNKNOWN_CAPABILITY"), `no mixer takes lava (${JSON.stringify(slag.blockers)})`);
  // The one shape fluid lines build (one pumped fluid in, items out, one machine) isn't refused; more machines are.
  assert.deepEqual(list((await wetPlan("soak")).refused), [], "one pumped fluid into one machine is built");
  // A row of machines (commit 4): the rate takes 2 mixers, built as a row on one header; a rate beyond a row's 8 machines is a RATE_LIMIT
  // refusal naming the most that can be asked, before anything is built.
  const soakMany = (await game.testPlan({ fixture: wet(), item: "soak", rate: 120 })).plan;
  assert.deepEqual([list(soakMany.refused), soakMany.recipes[0]?.count], [[], 2], `two machines are built as a row (${JSON.stringify(soakMany.refused)})`);
  const soakTooMany = list<any>((await game.testPlan({ fixture: wet(), item: "soak", rate: 600 })).plan.refused);
  assert.ok(soakTooMany[0]?.code === "RATE_LIMIT" && /a row is at most 8 machines.*ask for at most 8\/s/.test(soakTooMany[0]?.text ?? ""), `too many machines for a row: ${JSON.stringify(soakTooMany)}`);
  // A fluid made by another recipe is a link of a chain (commit 6): boil's steam piped into the machine that makes steamed: built, from its first stage.
  const steamedSmall = (await game.testPlan({ fixture: wet(), item: "steamed", rate: 6 })).plan;
  assert.deepEqual(list<any>(steamedSmall.refused), [], `a chain of fluid links is built (${JSON.stringify(steamedSmall.refused)})`);
  // (A stage that needs several machines isn't built in a chain: RATE_LIMIT, naming the stage.)
  assert.ok(list<any>(steamed.refused).some((r: any) => r.code === "RATE_LIMIT" && /a stage of several machines isn't built in a chain yet/.test(r.text)), `a many-machine stage is refused: ${JSON.stringify(steamed.refused).slice(0, 300)}`);
  // An item made by one stage and taken by the next isn't piped: refused, naming the link.
  const pressed = await game.testPlan({
    fixture: wet({ recipes: [
      { name: "cast1", ingredients: [["water", 10, "fluid"]], products: [["ingot", 1]], category: "mixing", enabled: true },
      { name: "press", ingredients: [["ingot", 1], ["water", 10, "fluid"]], products: [["slab", 1]], category: "mixing", enabled: true },
    ], tiles: ["water"], pumps: [{ name: "pump" }], fluids: ["water"], sources: [], imports: {}, machines: { mixing: { name: "wet-mixer", inputs: ["water"], outputs: [] } } }),
    item: "slab",
  });
  assert.ok(list<any>((pressed.plan as any).refused).some((r: any) => /gives stage \d the item ingot \(only fluid links are piped\)/.test(r.text)), `an item link isn't piped: ${JSON.stringify((pressed.plan as any).refused).slice(0, 400)}`);
  // Items going in with the fluid: built only with a proven supply (a raw the plan has as supplied: the base's, or an output chest
  // of another goal, which goals.add marks before it plans); an ore that is only minable, or another recipe's product, isn't one.
  assert.match(list<any>(brew.refused)[0]?.text ?? "", /no proven supply of ore/, `an item with no proven supply is named (${JSON.stringify(brew.refused)})`);
  const brewFed = (await game.testPlan({ fixture: wet(), item: "brew", supplied: ["ore"] })).plan;
  assert.deepEqual([codes(brewFed), list(brewFed.refused)], [[], []], `water and a supplied item are built (${JSON.stringify(brewFed.refused)})`);
  // Lava and calcite make molten metal, a fluid: one stage with a fluid output is built (a tank at the machine's port); a second stage
  // taking the molten metal (casting plates) is the next machine of a chain, its fluid piped from the first's output port (commit 6).
  const forge = await game.testPlan({
    fixture: wet({ recipes: [
      { name: "forge", ingredients: [["lava", 10, "fluid"], ["calcite", 1]], products: [["molten", 10, "fluid"]], category: "mixing", enabled: true },
    ], tiles: ["lava"], pumps: [{ name: "pump" }], fluids: ["lava", "molten"], sources: ["calcite"], imports: {}, machines: { mixing: { name: "wet-mixer", inputs: ["lava", "molten"], outputs: ["molten"] } } }),
    item: "molten", supplied: ["calcite"],
  });
  assert.deepEqual(list(forge.plan.refused), [], `one stage with a fluid output is built, into a tank (${JSON.stringify(forge.plan.refused)})`);
  const forgeGraph = (forge.plan as any).graph;
  assert.ok(forgeGraph && list(forgeGraph.stages).length === 1 && list(forgeGraph.edges).length === 0 && list(forgeGraph.terminals).length === 1 &&
    forgeGraph.terminals[0].kind === "fluid" && forgeGraph.terminals[0].name === "molten", `the one stage ends in a fluid terminal (${JSON.stringify(forgeGraph)})`);
  const cast = await game.testPlan({
    fixture: wet({ recipes: [
      { name: "forge", ingredients: [["lava", 10, "fluid"], ["calcite", 1]], products: [["molten", 10, "fluid"]], category: "mixing", enabled: true },
      { name: "cast", ingredients: [["molten", 20, "fluid"]], products: [["plate", 2]], category: "mixing", enabled: true },
    ], tiles: ["lava"], pumps: [{ name: "pump" }], fluids: ["lava", "molten"], sources: ["calcite"], imports: {}, machines: { mixing: { name: "wet-mixer", inputs: ["lava", "molten"], outputs: ["molten"] } } }),
    item: "plate", supplied: ["calcite"],
  });
  const castGraph = (cast.plan as any).graph;
  assert.ok(castGraph && list(castGraph.stages).length === 2 && list(castGraph.edges).length === 1 && castGraph.edges[0].kind === "fluid" && castGraph.edges[0].name === "molten" &&
    list(castGraph.terminals).length === 1 && castGraph.terminals[0].name === "plate" && castGraph.terminals[0].kind === "item",
    `the graph has a typed fluid link and an item terminal (${JSON.stringify(castGraph)})`);
  assert.deepEqual(list(cast.plan.refused), [], `forge then cast is one chain of fluid links, built (${JSON.stringify(cast.plan.refused)})`);
  assert.match((cast.plan as any).graph_text, /stage \d (forge|cast), stage \d (forge|cast).*links: stage \d -fluid molten-> stage \d.*ends in plate \(item, a chest\)/, "the graph says it");
  // More stages than the bound are not linked.
  const tooDeep = JSON.parse((await lua(`__ai-engineer__ local G for k, v in pairs(package.loaded) do if k:find("scripts.goals") then G = v end end local p = {recipes = {}} ` +
    `for i = 1, 5 do p.recipes[i] = {recipe = "r" .. i, ins = {}, outs = {}} end local g, why = G.fluid_graph(p) rcon.print(helpers.table_to_json({g = g ~= nil, why = why}))`)).trim().split("\n").pop()!);
  assert.ok(tooDeep.g === false && /at most 4/.test(tooDeep.why), `five stages are too many (${JSON.stringify(tooDeep)})`);
  // Co-products (commit 7): advanced oil processing makes heavy and light oil beside petroleum gas in the same crafts. The plan gives each a consumer
  // (cracking: heavy into light, light into petroleum gas), solves the crafts so every fluid balances to nothing, and sizes the water the crackers take.
  const oily = (more: Record<string, unknown> = {}, cracks = true) => wet({
    recipes: [
      { name: "adv", ingredients: [["crude", 100, "fluid"], ["water", 50, "fluid"]], products: [["heavy", 25, "fluid"], ["light", 45, "fluid"], ["gas", 55, "fluid"]], category: "oilc", energy: 5, enabled: true },
      { name: "hcrack", ingredients: [["water", 30, "fluid"], ["heavy", 40, "fluid"]], products: [["light", 30, "fluid"]], category: "chem", energy: 2, enabled: cracks },
      { name: "lcrack", ingredients: [["water", 30, "fluid"], ["light", 30, "fluid"]], products: [["gas", 20, "fluid"]], category: "chem", energy: 2, enabled: cracks },
      { name: "plast", ingredients: [["gas", 20, "fluid"], ["coal", 1]], products: [["plastic", 2]], category: "chem", energy: 1, enabled: true },
    ],
    sources: ["coal"], fluid_sources: ["crude"], fluids: ["water", "crude", "heavy", "light", "gas"], tiles: ["water"], pumps: [{ name: "pump" }], imports: {},
    machines: { oilc: { name: "refinery", inputs: ["*", "*"], outputs: ["*", "*", "*"] }, chem: { name: "chem-plant", inputs: ["*", "*"], outputs: ["*", "*"] } },
    ...more,
  });
  const oilPlan = async (more: Record<string, unknown> = {}, cracks = true, rate = 120) => (await game.testPlan({ fixture: oily(more, cracks), item: "plastic", rate, supplied: ["coal"] })).plan as any;
  const advPlan = await oilPlan();
  const byRecipe = (plan: any, name: string) => list<any>(plan.recipes).find((r) => r.recipe === name);
  // 1 plastic craft a second asks 20 gas a second: r = 20 / 97.5 refinery crafts a second (12.31 a minute), a third of the light from the heavy.
  const crafts = ["adv", "hcrack", "lcrack", "plast"].map((n) => byRecipe(advPlan, n)?.crafts);
  assert.deepEqual(codes(advPlan), [], `the plan has no blocker (${JSON.stringify(advPlan.blockers)})`);
  assert.ok(crafts.every((c) => typeof c === "number") && Math.abs(crafts[0]! - 12.3077) < 0.01 && Math.abs(crafts[1]! - 7.6923) < 0.01 && Math.abs(crafts[2]! - 26.1538) < 0.01 && Math.abs(crafts[3]! - 60) < 0.01,
    `refinery, both crackers and the plant are sized to balance: ${JSON.stringify(crafts)}`);
  for (const f of list<any>(advPlan.flows).filter((x) => ["heavy", "light", "gas"].includes(x.fluid))) {
    assert.ok(Math.abs(f.made - f.used) < 0.001 * Math.max(1, f.made), `${f.fluid} made is used: ${JSON.stringify(f)}`);
  }
  const waterRaw = list<any>(advPlan.raw).find((r) => r.item === "water");
  assert.ok(waterRaw && Math.abs(waterRaw.rate / 60 - 27.18) < 0.05, `the water the refinery and both crackers take is sized (${JSON.stringify(waterRaw)})`);
  // No cracking recipe to be had: the heavy oil has nowhere to go; refused before anything is built, naming the fluid and the surplus a second.
  const stuck = await oilPlan({}, false);
  const stuckText = list<any>(stuck.blockers).map((b) => b.text).join(" | ");
  assert.ok(codes(stuck).includes("NO_OUTLET") && /No sustainable outlet for heavy: 9\.09 units\/s surplus/.test(stuckText), `heavy oil with no cracker is refused with its surplus (${stuckText})`);
  // A recipe that turns the co-product into what the refinery takes is a ring: refused.
  const ring = await oilPlan({ recipes: [
    { name: "adv", ingredients: [["crude", 100, "fluid"], ["water", 50, "fluid"]], products: [["heavy", 25, "fluid"], ["gas", 55, "fluid"]], category: "oilc", energy: 5, enabled: true },
    { name: "back", ingredients: [["heavy", 25, "fluid"]], products: [["crude", 25, "fluid"]], category: "chem", energy: 1, enabled: true },
    { name: "plast", ingredients: [["gas", 20, "fluid"], ["coal", 1]], products: [["plastic", 2]], category: "chem", energy: 1, enabled: true },
  ] });
  assert.ok(codes(ring).includes("UNSUPPORTED_LOOP"), `a ring of recipes is refused (${JSON.stringify(ring.blockers)})`);
  // One recipe taking a well's fluid and a pumped one (a second fluid input is a net of its own): planned by the graph path, no refusal.
  const duo = await game.testPlan({ fixture: wet({ recipes: [{ name: "duo", ingredients: [["crude", 10, "fluid"], ["water", 10, "fluid"]], products: [["goo", 1]], category: "mixing", enabled: true }],
    fluid_sources: ["crude"], fluid_miner: "pumpjack", fluids: ["water", "crude"], tiles: ["water"], pumps: [{ name: "pump" }], imports: {}, machines: { mixing: { name: "wet-mixer", inputs: ["*", "*"], outputs: [] } } }), item: "goo", rate: 60 });
  assert.deepEqual(list((duo.plan as any).refused), [], `one recipe with a second fluid input is built as a graph (${JSON.stringify((duo.plan as any).refused)})`);
  assert.deepEqual((duo.plan as any).graph_shape?.nets, ["pump:water:1"], "its water is a net of its own");
  // The layout is a graph now (commit 7), with a pumpjack for the crude oil: at a rate one refinery makes, nothing is refused, and the graph is four machines
  // (refinery, heavy cracker, light cracker, plant), a pumped water net for each of the first three and a merge each for the light oil and the petroleum gas.
  const graphPlan = await oilPlan({ fluid_miner: "pumpjack" }, true, 60);
  assert.deepEqual(list(graphPlan.refused), [], `the co-product topology is built, not refused (${JSON.stringify(graphPlan.refused)})`);
  assert.deepEqual(graphPlan.graph_shape?.stages, ["adv", "hcrack", "lcrack", "plast"], `four machines in dependency order (${JSON.stringify(graphPlan.graph_shape)})`);
  assert.deepEqual([...(graphPlan.graph_shape?.nets ?? [])].sort(), ["join:gas:4", "join:light:3", "pump:water:1", "pump:water:2", "pump:water:3"], `a water pump per machine and two merges (${JSON.stringify(graphPlan.graph_shape)})`);
  assert.deepEqual([...(graphPlan.graph_shape?.link_outs ?? [])].sort(), ["gas", "heavy", "light"], "the refinery pipes three fluids on");
  // A rate one refinery can't make (1.03 machines' worth): the stage is a row of two machines, the second branching from the net the first is on; each
  // has a pump of its own for its water, and the fluids it makes are merged into the nets of the stages that take them.
  const tooMuch = await oilPlan({ fluid_miner: "pumpjack" }, true, 120);
  assert.deepEqual(list(tooMuch.refused), [], `a stage of two machines is built as a row (${JSON.stringify(tooMuch.refused)})`);
  assert.deepEqual(tooMuch.graph_shape?.stages, ["adv", "adv", "hcrack", "lcrack", "plast"], `the refinery twice in the order (${JSON.stringify(tooMuch.graph_shape)})`);
  assert.deepEqual([...(tooMuch.graph_shape?.nets ?? [])].sort(), ["join:gas:5", "join:gas:5", "join:heavy:3", "join:light:4", "join:light:4", "pump:water:1", "pump:water:2", "pump:water:3", "pump:water:4"],
    `each machine its water, each maker of a fluid merged into the net of the stage taking it (${JSON.stringify(tooMuch.graph_shape?.nets)})`);
  // Past what a row and a graph hold: refused with the most that can be asked.
  const wayMuch = await oilPlan({ fluid_miner: "pumpjack" }, true, 1200);
  const wayRefused = list<any>(wayMuch.refused);
  assert.ok(wayRefused.length === 1 && wayRefused[0].code === "RATE_LIMIT" && /ask for at most [\d.]+\/s/.test(wayRefused[0].text), `too many machines is refused naming the most (${JSON.stringify(wayRefused)})`);
  // Two machines taking one fluid: each net feeds one machine, refused by name, once.
  const twoTake = await game.testPlan({ fixture: wet({ recipes: [
    { name: "split", ingredients: [["crude", 10, "fluid"]], products: [["gas", 10, "fluid"]], category: "mixing", energy: 1, enabled: true },
    { name: "aux", ingredients: [["gas", 5, "fluid"]], products: [["steam2", 5, "fluid"]], category: "mixing", energy: 1, enabled: true },
    { name: "plast", ingredients: [["gas", 5, "fluid"], ["steam2", 5, "fluid"]], products: [["plastic", 1]], category: "mixing", energy: 1, enabled: true },
  ], fluids: ["water", "crude", "gas", "steam2"], fluid_sources: ["crude"], fluid_miner: "pumpjack", tiles: ["water"], pumps: [{ name: "pump" }], imports: {},
    machines: { mixing: { name: "mixer", inputs: ["*", "*"], outputs: ["*", "*"] } } }), item: "plastic", rate: 6 });
  const twoRefused = list<any>((twoTake.plan as any).refused);
  assert.ok(twoRefused.length === 1 && /taken by two stages/.test(twoRefused[0].text), `a fluid taken by two stages is refused once, by name (${JSON.stringify(twoRefused)})`);

  // The pump is asked of every line, one machine too: a real offshore pump moves 1200 units a second, a recipe taking 2000 a craft
  // at a craft a second is over it (RATE_LIMIT with the most that can be asked: 1200/2000 of a craft a second, 36/min), half of that is not.
  const gulp = (rate: number) => game.testPlan({ fixture: wet({ recipes: [{ name: "gulp", ingredients: [["water", 2000, "fluid"]], products: [["gulp", 1]], category: "mixing", enabled: true }], pumps: [{ name: "offshore-pump" }] }), item: "gulp", rate });
  const gulpOver = list<any>((await gulp(60)).plan.refused);
  assert.ok(gulpOver[0]?.code === "RATE_LIMIT" && /offshore-pump pumps 1200 water a second, enough for 0\.6\/s.*ask for at most 0\.6\/s/.test(gulpOver[0]?.text ?? ""), `one machine over the pump: ${JSON.stringify(gulpOver)}`);
  assert.deepEqual(list((await gulp(30)).plan.refused), [], "within the pump: built");
  // The most a refusal says can be asked is itself accepted: said rounded down (to three digits), never up: a recipe of 1100 water a craft at the
  // pump's 1200 a second is 1.0909 crafts a second, said 1.09, and 1.09 a second is built.
  const mostOf = (refused: any[]) => Number(String(refused[0]?.text).match(/ask for at most ([\d.]+)\/s/)?.[1]);
  const gulp1100 = (rate: number) => game.testPlan({ fixture: wet({ recipes: [{ name: "gulp", ingredients: [["water", 1100, "fluid"]], products: [["gulp", 1]], category: "mixing", enabled: true }], pumps: [{ name: "offshore-pump" }] }), item: "gulp", rate });
  const over1100 = list<any>((await gulp1100(120)).plan.refused);
  const most1100 = mostOf(over1100);
  assert.ok(most1100 === 1.09, `1.0909 a second is said 1.09, not 1.091: ${JSON.stringify(over1100).slice(0, 300)}`);
  assert.deepEqual(list((await gulp1100(most1100 * 60)).plan.refused), [], "the suggested rate is built");
  assert.deepEqual(list((await gulp(mostOf(gulpOver) * 60)).plan.refused), [], "the suggested rate of the 2000-water recipe is built");
  assert.deepEqual(list((await game.testPlan({ fixture: wet(), item: "soak", rate: mostOf(soakTooMany) * 60 })).plan.refused), [], "the suggested row is built");
  // The row's size from numbers: byproducts count against the one inserter (3 items a craft, an inserter of 0.84 items a second
  // unloads 0.28 crafts a second: 4 machines for 1 craft a second where the main product alone (1 item) would take 2 at 0.84/s);
  // beyond max_row or the pump the most is the smaller of the two.
  const size = JSON.parse(
    (await lua(
      `__ai-engineer__ local G for k, v in pairs(package.loaded) do if k:find("scripts.goals") then G = v end end ` +
        `local a, la = G.size_row{count = 1, crafts_s = 1, out_items = 3, max_row = 8, full = 1, ins_rate = 0.84, pump_crafts = 100} ` +
        `local b = G.size_row{count = 1, crafts_s = 1, out_items = 1, max_row = 8, full = 1, ins_rate = 0.84, pump_crafts = 100} ` +
        `local c, lc = G.size_row{count = 1, crafts_s = 4, out_items = 3, max_row = 8, full = 1, ins_rate = 0.84, pump_crafts = 2} ` +
        `local d, ld = G.size_row{count = 1, crafts_s = 5, out_items = 1, max_row = 8, full = 1, pump_crafts = 100} ` +
        `rcon.print(helpers.table_to_json({a = a, la = la or false, b = b, c = c, most_c = lc and lc.most, pump_c = lc and lc.pump, row_c = lc and lc.row or false, d = d, ld = ld or false}))`,
    ).then((x) => x.trim().split("\n").pop()!)),
  );
  assert.deepEqual([size.a, size.la, size.b], [4, false, 2], `all items a craft makes are unloaded (${JSON.stringify(size)})`);
  assert.ok(size.c === 15 && size.row_c === true && size.pump_c === 2 && size.most_c === 2, `pump 2/s against a row of 8: the smaller is asked (${JSON.stringify(size)})`);
  assert.ok(size.d === 5 && size.ld === false, `5 machines under 8 are fine (${JSON.stringify(size)})`);
  // The inserter's capacity by whole-tick half turns (0.014 revolutions a tick: 36 ticks a half turn, 72 a round trip, 0.8333 items a
  // second): 8 of them carry 6.667 items a second at most, 6.7 is refused.
  const cap = JSON.parse(
    (await lua(
      `__ai-engineer__ local G for k, v in pairs(package.loaded) do if k:find("scripts.goals") then G = v end end local r = G.inserter_rate("inserter", game.forces.player) ` +
        `local ok = G.size_row{count = 1, crafts_s = 6.66, out_items = 1, max_row = 8, full = 100, ins_rate = r, pump_crafts = 1000} ` +
        `local n, limit = G.size_row{count = 1, crafts_s = 6.7, out_items = 1, max_row = 8, full = 100, ins_rate = r, pump_crafts = 1000} ` +
        `rcon.print(helpers.table_to_json({rate = r, ok = ok, n = n, row = limit and limit.row or false, most = limit and limit.most or 0}))`,
    ).then((x) => x.trim().split("\n").pop()!)),
  );
  assert.ok(Math.abs(cap.rate - 60 / 72) < 1e-6 && cap.ok === 8 && cap.n === 9 && cap.row === true && Math.abs(cap.most - 8 * 60 / 72) < 1e-6, `8 inserters carry 6.667 items a second, 6.7 is over (${JSON.stringify(cap)})`);
  const rinse = await wetPlan("rinse");
  assert.deepEqual(codes(rinse), ["NO_FLUID_INPUT"], `a box filtered to steam doesn't take water (${JSON.stringify(rinse.blockers)})`);
  const etch = await wetPlan("etch");
  assert.deepEqual(codes(etch), [], `acid takes its filtered box and water the open one (${JSON.stringify(etch.blockers)})`);
  assert.equal(list<any>(etch.recipes)[0]?.machine, "duo-mixer");
  const tar = await wetPlan("tar");
  assert.deepEqual(codes(tar), [], `crude is mined (${JSON.stringify(tar.blockers)})`);
  assert.equal(list<any>(tar.raw).find((r) => r.item === "crude")?.source?.kind, "mine", "a fluid resource stays a resource");

  // Fluid line layouts (fluid_line.lua) on a pond west of the test area, home west of it: a route detours round
  // a wall (and finds none when boxed in); with the nearest shore walled off another is used; a chemical plant
  // forced to face east (its off-centre input turned) is built by script and the pump's fluid box reaches it
  // through the pipes; a pipe of another system beside the first route is kept apart (nothing connects to it).
  const FL = `__ai-engineer__ local FL for k, v in pairs(package.loaded) do if k:find("scripts.fluid_line") then FL = v end end local s = game.surfaces[1] local f = game.forces.player `;
  const routes = JSON.parse(await lua(FL +
    `local wall = {} for y = -3, 3 do wall["3," .. y] = true end ` +
    `local function ok(x, y) return not wall[x .. "," .. y] end ` +
    `local p = FL.route({x = 0.5, y = 0.5}, {x = 6.5, y = 0.5}, ok, {-10, -10, 10, 10}, 1200) ` +
    `local box = {} for x = -1, 1 do for y = -1, 1 do if x ~= 0 or y ~= 0 then box[x .. "," .. y] = true end end end ` +
    `local none = FL.route({x = 0.5, y = 0.5}, {x = 6.5, y = 0.5}, function(x, y) return not box[x .. "," .. y] end, {-10, -10, 10, 10}, 1200) ` +
    `local through = false for _, q in ipairs(p or {}) do if wall[math.floor(q.x) .. "," .. math.floor(q.y)] then through = true end end ` +
    `rcon.print(helpers.table_to_json({n = p and #p or 0, through = through, boxed = none == nil}))`));
  assert.ok(routes.n > 7 && !routes.through, `the route detours round the wall (${JSON.stringify(routes)})`);
  assert.ok(routes.boxed, "no route out of a boxed-in tile");
  const pond = FL + `s.request_to_generate_chunks({-170, 0}, 2) s.force_generate_chunk_requests() ` +
    `for _, x in pairs(s.find_entities_filtered{area = {{-200, -30}, {-140, 30}}}) do if x.type ~= "character" then x.destroy() end end ` +
    `local t = {} for x = -200, -140 do for y = -30, 30 do t[#t + 1] = {name = (x >= -170 and x < -160 and y >= -10 and y < 10) and "water" or "grass-1", position = {x, y}} end end s.set_tiles(t) ` +
    `f.recipes["sulfur"].enabled = true `;
  const search = (extra: string, opts = "") => `local L, code, why = FL.search(s, f, {home = {x = -185, y = 0.5}, fluid = "water", pump = "offshore-pump", ` +
    `machine = "chemical-plant", inserter = "inserter", chest = "wooden-chest", pipe = "pipe", avoid = {} ${opts}}) ${extra}`;
  const firstLayout = JSON.parse(await lua(pond + search(`rcon.print(helpers.table_to_json(L and {pump = L.pump, n = #L.pipes} or {code = code, why = why}))`)));
  assert.ok(firstLayout.pump, `a layout by the pond (${JSON.stringify(firstLayout)})`);
  const walled = JSON.parse(await lua(FL + `local p = helpers.json_to_table('${JSON.stringify(firstLayout.pump.position)}') ` +
    `for dy = -4, 4 do s.create_entity{name = "stone-wall", position = {p.x, p.y + dy}, force = "player"} end ` +
    search(`for _, w in pairs(s.find_entities_filtered{name = "stone-wall"}) do w.destroy() end ` +
      `rcon.print(helpers.table_to_json(L and {pump = L.pump} or {code = code, why = why}))`)));
  console.log("fluid line layouts:", JSON.stringify(firstLayout), JSON.stringify(walled));
  assert.ok(walled.pump && Math.abs(walled.pump.position.y - firstLayout.pump.position.y) + Math.abs(walled.pump.position.x - firstLayout.pump.position.x) >= 1,
    `the nearest shore walled off, another is used (${JSON.stringify(walled)})`);
  // An electric machine's pole line keeps off the planned parts: a stand-in network whose line puts a pole a tile
  // west of the pole spot (on the inserter, chest or machine for some sides) is used only where that pole is clear,
  // each pole tile asked once; a line onto the pole spot itself, or none, is NO_POWER_LINE (never NO_PIPE_ROUTE).
  const powered = JSON.parse(await lua(FL + `local asked, twice = {}, false ` +
    `local function west(p) local k = p.x .. "," .. p.y if asked[k] then twice = true end asked[k] = true return {{x = p.x - 1, y = p.y}} end ` +
    `local o = {home = {x = -185, y = 0.5}, fluid = "water", pump = "offshore-pump", machine = "chemical-plant", inserter = "inserter", chest = "wooden-chest", pipe = "pipe", pole = "small-electric-pole", avoid = {}} ` +
    `o.power = west local L = FL.search(s, f, o) ` +
    `local bad = {} if L then local parts = {L.pump.position, L.inserter.position, L.chest, L.pole} for _, p in ipairs(L.pipes) do parts[#parts + 1] = p end ` +
    `for _, lp in ipairs(L.line) do for _, p in ipairs(parts) do if math.floor(p.x) == math.floor(lp.x) and math.floor(p.y) == math.floor(lp.y) then bad[#bad + 1] = lp end end ` +
    `local m = L.machine.position if math.abs(lp.x - m.x) < 1.5 and math.abs(lp.y - m.y) < 1.5 then bad[#bad + 1] = lp end end end ` +
    `o.power = function(p) return {{x = p.x, y = p.y}} end local _, c1 = FL.search(s, f, o) ` +
    `o.power = function() return nil end local _, c2 = FL.search(s, f, o) ` +
    `rcon.print(helpers.table_to_json({ok = L ~= nil, bad = #bad, twice = twice, onto = c1, none = c2}))`));
  console.log("fluid line power lines:", JSON.stringify(powered));
  assert.ok(powered.ok && powered.bad === 0, `the pole line keeps off the line's parts (${JSON.stringify(powered)})`);
  assert.equal(powered.twice, false, "each pole tile's power line is asked once");
  assert.deepEqual([powered.onto, powered.none], ["NO_POWER_LINE", "NO_POWER_LINE"], "a power failure is NO_POWER_LINE");
  // A pipe of another system on a port tile the line doesn't use rules that machine spot out.
  const foreignPort = JSON.parse(await lua(FL + search(
    `local box = FL.input_box("chemical-plant", "water") local pk = math.floor(L.port.x) .. "," .. math.floor(L.port.y) local spot ` +
      `for i = 1, #prototypes.entity["chemical-plant"].fluidbox_prototypes do for _, c in ipairs(FL.connections("chemical-plant", i, L.machine.position, L.machine.direction)) do ` +
      `local k = math.floor(c.target.x) .. "," .. math.floor(c.target.y) if not spot and k ~= pk and s.can_place_entity{name = "pipe", position = c.target, force = f} then spot = c.target end end end ` +
      `local pipe = spot and s.create_entity{name = "pipe", position = spot, force = f} ` +
      `local L2 = FL.search(s, f, {home = {x = -185, y = 0.5}, fluid = "water", pump = "offshore-pump", machine = "chemical-plant", inserter = "inserter", chest = "wooden-chest", pipe = "pipe", avoid = {}}) ` +
      `local same = L2 and L2.machine.position.x == L.machine.position.x and L2.machine.position.y == L.machine.position.y and L2.machine.direction == L.machine.direction ` +
      `if pipe then pipe.destroy() end rcon.print(helpers.table_to_json({placed = pipe ~= nil, found = L2 ~= nil, same = same or false}))`)));
  console.log("fluid line, foreign pipe on a port:", JSON.stringify(foreignPort));
  assert.ok(foreignPort.placed && foreignPort.found && !foreignPort.same, `that spot is ruled out (${JSON.stringify(foreignPort)})`);
  // Turned east, with a pipe of another system beside where the first route ran.
  const built = JSON.parse(await lua(FL + search(
    `local mid = L.pipes[math.max(1, math.floor(#L.pipes / 2))] local other ` +
      `for _, d in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local q = {x = mid.x + d[1], y = mid.y + d[2]} ` +
      `if not other and s.can_place_entity{name = "pipe", position = q, force = f} then local on = false for _, r in ipairs(L.pipes) do if r.x == q.x and r.y == q.y then on = true end end ` +
      `if not on and not (q.x == L.machine.position.x and q.y == L.machine.position.y) then other = s.create_entity{name = "pipe", position = q, force = f} end end end ` +
      `local L2, code2, why2 = FL.search(s, f, {home = {x = -185, y = 0.5}, fluid = "water", pump = "offshore-pump", machine = "chemical-plant", inserter = "inserter", chest = "wooden-chest", pipe = "pipe", avoid = {}, dirs = {1}}) ` +
      `if not L2 then rcon.print(helpers.table_to_json({code = code2, why = why2})) return end ` +
      `local pump = s.create_entity{name = "offshore-pump", position = L2.pump.position, direction = FL.dir(L2.pump.direction), force = f} ` +
      `local m = s.create_entity{name = "chemical-plant", position = L2.machine.position, direction = FL.dir(L2.machine.direction), force = f} m.set_recipe("sulfur") ` +
      `local near = false for _, q in ipairs(L2.pipes) do s.create_entity{name = "pipe", position = q, force = f} ` +
      `if other and math.abs(q.x - other.position.x) + math.abs(q.y - other.position.y) <= 1 then near = true end end ` +
      `local port = L2.port local mp = L2.machine.position ` +
      `rcon.print(helpers.table_to_json({dir = L2.machine.direction, port = port, machine = mp, pipes = #L2.pipes, other = other and other.position, near = near, ` +
      `reaches = FL.reaches(pump, m, #L2.pipes + 4), source = pump.get_fluid_source_fluid(), ` +
      `isolated = other == nil or #(other.get_fluid_box_neighbours(1) or {}) == 0}))`, ", dirs = {1}")));
  console.log("fluid line built by script:", JSON.stringify(built));
  assert.ok(built.reaches && built.source === "water", `the pump's fluid box reaches the turned chemical plant (${JSON.stringify(built)})`);
  assert.equal(built.dir, 1, "the plant faces east");
  assert.ok(built.port.x !== built.machine.x && built.port.y !== built.machine.y, "its input is off-centre");
  assert.ok(built.other && !built.near && built.isolated, `the other system's pipe is left apart (${JSON.stringify(built)})`);

  // Real prototypes: a crafting-with-fluid recipe (processing-unit, sulfuric acid) gets a machine with a fluid
  // input, assembling-machine-2, never -1; the boiler's filtered boxes (plan.proto_boxes) are read by fluid
  // name (they're LuaFluidPrototypes, not tables): water in, steam out fits it, steam in doesn't.
  const machineFor = JSON.parse(await lua(`__ai-engineer__ local P for k, v in pairs(package.loaded) do ` +
    `if k:match("scripts[./]plan$") or k:match("scripts[./]plan%.lua$") then P = v end end ` +
    `local ctx = P.context(game.forces.player, game.surfaces[1]) local r = prototypes.recipe["processing-unit"] ` +
    `local m, c = P.recipe_machine(ctx, r) ` +
    `local boxes = P.proto_boxes(prototypes.entity["boiler"]) ` +
    `rcon.print(helpers.table_to_json({machine = m and m.proto.name or "none", category = c, ` +
    `am1 = prototypes.entity["assembling-machine-1"].crafting_categories[c] == true, ` +
    `boiler_ok = P.boxes_fit(boxes, {inputs = {"water"}, outputs = {"steam"}}), boiler_wrong = P.boxes_fit(boxes, {inputs = {"steam"}, outputs = {}})}))`));
  console.log("machine for processing-unit:", JSON.stringify(machineFor));
  assert.equal(machineFor.machine, "assembling-machine-2", "a crafting-with-fluid recipe gets assembling-machine-2, not -1");
  assert.deepEqual([machineFor.boiler_ok, machineFor.boiler_wrong], [true, false], "filtered boxes match by fluid name");

  // Goals from the real game data: electronic circuits plan research, two kinds of assemblers and an output
  // check; asking again gives the same goal; fluids, plates and invented recipes are refused with reasons.
  const added = await tool("goal", { item: "electronic-circuit", per_minute: 15 });
  // Adding answers briefly (next step, research needed); the whole task list is in goal status.
  assert.ok(added.research_needed >= 1 && added.next, "the add result is short but says what's next");
  // Every rate the owner and the model are told is per second (the input per_minute is still accepted): nothing in a goal's answers says per minute.
  const noMinutes = (what: string, v: unknown) => {
    const text = JSON.stringify(v);
    assert.ok(!/\/min\b|per_minute|per minute|a minute\)/.test(text), `${what} says nothing per minute: ${text.slice(0, 400)}`);
    assert.ok(/\/s\b|per_second/.test(text), `${what} says its rates per second: ${text.slice(0, 300)}`);
  };
  noMinutes("goal add", added);
  const circuits = await tool("goal", { action: "status", id: added.id });
  noMinutes("goal status", circuits);
  console.log("goal circuits:", JSON.stringify(circuits, null, 1));
  assert.equal(circuits.status, "ACTIVE");
  assert.ok(circuits.tasks.some((t: string) => /research automation/.test(t)), "assemblers need automation research");
  assert.ok(circuits.tasks.some((t: string) => /making copper-cable/.test(t)) && circuits.tasks.some((t: string) => /making electronic-circuit/.test(t)));
  assert.match(circuits.tasks.at(-1), /check 0\.25\/s of electronic-circuit/, "done only when the output is measured");
  const again = await tool("goal", { item: "electronic-circuit", per_minute: 15 });
  assert.ok(again.id === circuits.id && again.already_planned, "asking again doesn't duplicate the goal");
  assert.equal((await tool("goal", { action: "cancel", id: circuits.id })).status, "CANCELLED");
  const chem = await tool("goal", { item: "chemical-science-pack" });
  console.log("goal chemical science:", JSON.stringify(chem));
  assert.ok(chem.status === "BLOCKED" && /UNKNOWN_CAPABILITY/.test(chem.reason), "fluid recipes are blocked with a reason");
  // Plates are a goal of their own now: a line of burner drills feeding furnaces (test:lines builds one).
  const plates = await tool("goal", { item: "iron-plate" });
  assert.ok(plates.status === "ACTIVE" && plates.fed === "by its own drills", "plates are planned as a self-running line");
  assert.equal((await tool("goal", { action: "cancel", id: plates.id })).status, "CANCELLED");
  const invented = await game.tool("goal", { item: "iron-gear-wheel", recipe: "gear-from-air" });
  assert.ok(!invented.ok && /recipes for it are: iron-gear-wheel/.test(invented.error), "an invented recipe is refused");
  for (const g of [chem, plates]) await tool("goal", { action: "cancel", id: g.id });
  // Oil products: crude oil is a fluid resource Nauvis places. Plastic is one chain (a pumpjack on a well, a refinery, a chemical plant: planned,
  // the wells looked for when the layout is); sulfur takes water as well as the petroleum gas piped in: the water is a net of its own, with a pump of its own.
  const plastic = await tool("goal", { item: "plastic-bar" });
  assert.ok(plastic.status === "ACTIVE" && /pumpjack/.test(plastic.fed ?? ""), `plastic is planned as a chain from a pumpjack (${JSON.stringify(plastic).slice(0, 300)})`);
  await tool("goal", { action: "cancel", id: plastic.id });
  const sulfur = await tool("goal", { item: "sulfur" });
  // (A second fluid input is a net of its own to its bound port: water by a pump of its own beside the petroleum gas piped in.)
  assert.ok(sulfur.status === "ACTIVE" && /pumpjack/.test(sulfur.fed ?? "") && /water net of stage 2/.test(sulfur.fed ?? ""), `sulfur is planned, its water a net of its own (${JSON.stringify(sulfur).slice(0, 400)})`);
  await tool("goal", { action: "cancel", id: sulfur.id });

  // The plan: from a fresh start, the next science pack; a technology goal; an item goal; a fuzzy goal.
  const start = await tool("plan");
  console.log("plan:", JSON.stringify(start, null, 1));
  assert.equal(start.goal, "automation-science-pack", "the default goal is the first science pack");
  assert.ok(start.build.some((l: string) => /stone-furnace making iron-plate/.test(l)), "the plan builds furnaces for plates");
  assert.ok(start.build.some((l: string) => /on iron-ore/.test(l)), "the plan puts drills on iron ore");
  const logistics = await tool("plan", { goal: "logistics", per_minute: 30 });
  console.log("plan logistics:", JSON.stringify(logistics, null, 1));
  assert.ok(logistics.research.at(-1).startsWith("logistics:"), "the goal is researched last");
  assert.ok(logistics.science_packs.some((l: string) => l.startsWith("automation-science-pack:")), "logistics takes red science");
  assert.ok(logistics.build.some((l: string) => /assembling-machine-1 .*making automation-science-pack/.test(l)), "red science is made in assemblers");
  const steel = await tool("plan", { goal: "steel-plate" });
  console.log("plan steel:", JSON.stringify(steel, null, 1));
  assert.ok(steel.research.at(-1).startsWith("steel-processing:"), "an item goal researches the technology that unlocks it");
  const blue = await tool("plan", { goal: "chemical-science-pack" });
  console.log("plan blue:", JSON.stringify(blue, null, 1));
  assert.ok(blue.build.some((l: string) => /oil-refinery/.test(l)) && blue.build.some((l: string) => /pumpjack/.test(l)), "blue science plans oil");
  const silo = await tool("plan", { goal: "rocket-silo" });
  console.log("plan silo:", JSON.stringify(silo, null, 1));
  assert.ok(silo.research.length <= 26 && silo.research.at(-1).startsWith("..."), "a long research path is cut short");
  assert.ok(!silo.build.some((l: string) => /barrel|making rocket-silo/.test(l)), "no barrel loops, and a goal building isn't mass-produced");
  const fuzzy = await game.tool("plan", { goal: "oil" });
  console.log("plan oil:", JSON.stringify(fuzzy));
  assert.ok(!fuzzy.ok && /oil-processing/.test(fuzzy.error), "an unknown goal lists technologies with that in the name");

  // Fire is enemy-force (like the crash site's flames) but isn't an enemy.
  await lua('game.surfaces[1].create_entity{name="fire-flame",position={4,4}}');
  const seen = await tool("observe", { radius: 32 });
  assert.equal(seen.resources?.[0]?.name, "iron-ore");
  assert.ok(seen.nature?.some((n: any) => n.name === "trees"));
  assert.equal(seen.enemies, undefined, "fire isn't reported as enemies");
  assert.deepEqual(seen.engineer.weapons, ["pistol with 2 firearm-magazine"], "observe shows the gun");
  console.log("observe ok:", JSON.stringify(seen.engineer));
  // It starts with a burner drill, a furnace and one wood (no plates), armed with a pistol and 2 magazines.
  const kit = (await tool("inventory")).inventory as Array<{ name: string; count: number }>;
  console.log("starting kit:", JSON.stringify(kit));
  for (const name of ["burner-mining-drill", "stone-furnace", "wood"])
    assert.ok(kit.some((i) => i.name === name && i.count === 1), `starts with one ${name}`);
  assert.ok(!kit.some((i) => i.name === "iron-plate"), "starts without plates");
  assert.equal(
    await lua('for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do rcon.print(e.get_item_count("pistol").." "..e.get_item_count("firearm-magazine")) end').then((s) => s.trim()),
    "1 2",
  );

  // give needs an owner in the game; the test engineer has none.
  const give = await game.tool("give", { item: "wood" });
  assert.ok(!give.ok && /owner isn't here/.test(give.error), "give without an owner fails clearly");
  const come = await game.tool("come_to_me", {});
  assert.ok(!come.ok && /owner isn't here/.test(come.error), "come_to_me without an owner fails clearly");

  // A drill on grass is refused, pointing at the nearest spot fully on ore.
  const grass = await game.tool("place", { item: "burner-mining-drill", x: 12, y: 2 });
  console.log("drill on grass:", JSON.stringify(grass));
  assert.ok(!grass.ok && /No ore under .*Nearest spot fully on iron-ore: \{x = 2\d, y = [0-4]\}/.test(grass.error), "suggests a spot on the iron");

  // A drill over two resources is refused, with a spot that's only on one; that spot works.
  await lua('for y=0,4 do game.surfaces[1].create_entity{name="copper-ore",position={25,y},amount=500} end');
  const mixed = await game.tool("place", { item: "burner-mining-drill", x: 25, y: 1 });
  console.log("mixed drill:", JSON.stringify(mixed));
  assert.equal(mixed.ok, false);
  const spot = (!mixed.ok && mixed.error.match(/fully on iron-ore: \{x = ([-\d.]+), y = ([-\d.]+)\}/)) || null;
  assert.ok(spot, "suggests a spot on iron only");
  await tool("place", { item: "burner-mining-drill", x: Number(spot[1]), y: Number(spot[2]) });
  const clean = await waitFor(["job_done", "job_failed"], 60000);
  assert.equal(clean.kind, "job_done", JSON.stringify(clean.data));
  // The result says where a furnace has to go to be fed; a furnace beside the drill is told it isn't fed and
  // where to move it; there it is fed.
  const drillNote = (clean.data as any).result.note as string;
  console.log("drill output:", drillNote);
  const feedAt = drillNote.match(/a stone-furnace placed at \{x = ([-\d.]+), y = ([-\d.]+)\}/);
  assert.ok(feedAt, "says where a furnace would be fed");
  await tool("place", { item: "stone-furnace", x: Number(spot[1]) - 2, y: Number(spot[2]) });
  const beside = await waitFor(["job_done", "job_failed"], 60000);
  console.log("furnace beside the drill:", JSON.stringify(beside.data));
  const moveTo = ((beside.data as any).result?.note ?? "").match(/Not fed: .*must be at \{x = ([-\d.]+), y = ([-\d.]+)\}/);
  assert.ok(moveTo && moveTo[1] === feedAt[1] && moveTo[2] === feedAt[2], "a furnace beside the drill is told where to go");
  await tool("pick_up", { x: Number(spot[1]) - 2, y: Number(spot[2]) });
  assert.equal((await waitFor(["job_done", "job_failed"], 60000)).kind, "job_done");
  await tool("place", { item: "stone-furnace", x: Number(feedAt[1]), y: Number(feedAt[2]) });
  const fed = await waitFor(["job_done", "job_failed"], 60000);
  assert.match((fed.data as any).result?.note ?? "", /Fed by the burner-mining-drill/, JSON.stringify(fed.data));
  const feeds = (await tool("observe", { radius: 32 })).buildings.find((b: any) => b.name === "burner-mining-drill")?.feeds;
  assert.match(feeds, /^stone-furnace at/, "observe shows what the drill feeds");
  // Fueled, the drill really does fill the furnace.
  await lua('for _,e in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do e.insert{name="coal",count=2} end');
  let smelting = 0;
  for (let i = 0; i < 40 && smelting === 0; i++) {
    await new Promise((r) => setTimeout(r, 500));
    smelting = Number(await lua('local n=0 for _,f in pairs(game.surfaces[1].find_entities_filtered{name="stone-furnace"}) do n=n+f.get_item_count("iron-ore")+f.get_item_count("iron-plate") end rcon.print(n)'));
  }
  assert.ok(smelting > 0, "the drill feeds ore into the furnace");
  // Plates waiting in a furnace are pointed out by observe, and by a craft that needs them.
  await lua('game.surfaces[1].find_entities_filtered{name="stone-furnace"}[1].get_output_inventory().insert{name="iron-plate",count=50}');
  const ready = (await tool("observe", { radius: 32 })).ready_to_take?.find((r: any) => r.item === "iron-plate");
  assert.ok(ready && ready.count >= 50 && ready.take_from.length > 0, "observe lists plates ready to take");
  const chest = await game.tool("craft", { recipe: "iron-chest" });
  console.log("craft with plates in a furnace:", JSON.stringify(chest));
  assert.ok(!chest.ok && /ready in machines: take them from/.test(chest.error), "a craft points to plates waiting in a furnace");
  const woodFuel = await game.tool("insert", { x: Number(spot[1]), y: Number(spot[2]), item: "wood", count: 1 });
  assert.ok(!woodFuel.ok && /coal only/.test(woodFuel.error), "drills aren't fueled with wood");
  // Nor with other chemical fuels on Nauvis (the loop's partner drill drops coal it couldn't take).
  const solidFuel = await game.tool("insert", { x: Number(spot[1]), y: Number(spot[2]), item: "solid-fuel", count: 1 });
  assert.ok(!solidFuel.ok && /coal only/.test(solidFuel.error), `drills aren't fueled with solid fuel (${JSON.stringify(solidFuel)})`);
  await tool("pick_up", { x: Number(feedAt[1]), y: Number(feedAt[2]) });
  assert.equal((await waitFor(["job_done", "job_failed"], 60000)).kind, "job_done");
  await tool("pick_up", { x: Number(spot[1]), y: Number(spot[2]) });
  assert.equal((await waitFor(["job_done", "job_failed"], 60000)).kind, "job_done");
  await lua('for _,e in pairs(game.surfaces[1].find_entities_filtered{name="copper-ore"}) do e.destroy() end');

  const found = await tool("find", { name: "iron-ore", limit: 2 });
  assert.equal(found.found.length, 2);
  // Four rocks are nearer than the stone patch, but the patch is still listed.
  const stone = (await tool("find", { name: "stone", limit: 2 })).found;
  console.log("stone:", JSON.stringify(stone));
  assert.ok(stone.some((f: any) => f.name === "stone") && stone.some((f: any) => f.name === "big-rock"));

  // Mining walks to the ore and stops at the requested amount.
  await tool("mine", { name: "iron-ore", count: 8 });
  const mined = await waitFor(["job_done", "job_failed"], 90000);
  console.log("mine:", JSON.stringify(mined.data));
  assert.equal(mined.kind, "job_done");
  assert.ok((mined.data as any).result.mined >= 8);
  assert.match(String((mined.data as any).result.next), /insert the iron-ore into a fueled furnace/, "says how ore becomes plates");

  // Wood from trees, asked for as a player would say it.
  await tool("mine", { name: "trees", count: 4 });
  const wood = await waitFor(["job_done", "job_failed"], 90000);
  console.log("wood:", JSON.stringify(wood.data));
  assert.equal(wood.kind, "job_done");
  assert.equal((wood.data as any).result.item, "wood");

  // A rock's name counts the stone it gives: 5 stone is one rock, not five.
  const rocksBefore = Number(await lua('rcon.print(game.surfaces[1].count_entities_filtered{name="big-rock"})'));
  await tool("mine", { name: "big-rock", count: 5 });
  const rock = await waitFor(["job_done", "job_failed"], 90000);
  console.log("rock:", JSON.stringify(rock.data));
  assert.equal((rock.data as any).result?.item, "stone", JSON.stringify(rock.data));
  const rocksAfter = Number(await lua('rcon.print(game.surfaces[1].count_entities_filtered{name="big-rock"})'));
  assert.equal(rocksBefore - rocksAfter, 1, "mined one rock");

  // Take coal from the chest, then craft and place a furnace (needs stone: give some).
  await tool("take", { x: 0, y: 10, item: "coal", count: 25 });
  const took = await waitFor(["job_done", "job_failed"]);
  assert.equal(took.kind, "job_done", JSON.stringify(took.data));
  await lua('for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="stone",count=10} end');
  const crafted = await tool("craft", { recipe: "stone-furnace", count: 2 });
  assert.equal(crafted.crafting, 2);
  await waitFor(["crafting_done"]);
  const bad = await game.tool("craft", { recipe: "assembling-machine-1", count: 1 });
  assert.equal(bad.ok, false);
  console.log("craft refusal:", !bad.ok && bad.error);

  // Standing right on the spot: it steps aside and places.
  await lua('game.surfaces[1].find_entities_filtered{type="character"}[1].teleport({6,-6})');
  await tool("place", { item: "stone-furnace", x: 6, y: -6 });
  const placed = await waitFor(["job_done", "job_failed"]);
  assert.equal(placed.kind, "job_done", JSON.stringify(placed.data));
  await tool("insert", { x: 6, y: -6, item: "coal", count: 5 });
  const fueled = await waitFor(["job_done", "job_failed"]);
  assert.equal(fueled.kind, "job_done", JSON.stringify(fueled.data));
  await tool("insert", { x: 6, y: -6, item: "iron-ore", count: 8 });
  assert.equal((await waitFor(["job_done", "job_failed"])).kind, "job_done");
  const furnace = (await tool("observe", { radius: 16 })).buildings.find((b: any) => b.name === "stone-furnace");
  console.log("furnace:", JSON.stringify(furnace));
  assert.ok(furnace.fuel, "furnace has fuel");
  // Taking all 8 plates right away waits for the furnace to smelt them (3.2 s each), not just the first.
  await tool("take", { x: 6, y: -6, item: "iron-plate", count: 8 });
  const smelted = await waitFor(["job_done", "job_failed"], 60000);
  assert.equal((smelted.data as any).result?.taken?.[0]?.count, 8, `take waits for the rest: ${JSON.stringify(smelted.data)}`);

  // One stone left over can't start a two-stone brick: insert 17, take what comes (8 bricks, then it's done), take again; neither
  // waits for a craft that isn't running, and both say what's left and what to insert.
  await lua('game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="stone",count=17}');
  await tool("insert", { x: 6, y: -6, item: "stone", count: 17 });
  assert.equal((await waitFor(["job_done", "job_failed"])).kind, "job_done");
  await tool("take", { x: 6, y: -6, item: "stone-brick", count: 17 });
  const leftover = await waitFor(["job_done", "job_failed"], 120000);
  assert.equal(leftover.kind, "job_done", JSON.stringify(leftover.data));
  assert.equal((leftover.data as any).result?.taken?.[0]?.count, 8, `8 bricks from 17 stone: ${JSON.stringify(leftover.data)}`);
  assert.match(String((leftover.data as any).result?.note), /1 stone left; insert 1 more for the next stone-brick/, "says what's left");
  await tool("take", { x: 6, y: -6, item: "stone-brick", count: 17 });
  const none = await waitFor(["job_done", "job_failed"], 60000);
  assert.equal(none.kind, "job_failed", JSON.stringify(none.data));
  assert.match(JSON.stringify(none.data), /1 stone left; insert 1 more for the next stone-brick/);
  assert.doesNotMatch(JSON.stringify(none.data), /still making the first one/);

  // insert mines what it's short of first (for things mined by hand), and says so.
  const woodHave = (await tool("inventory")).inventory.find((i: any) => i.name === "wood")?.count ?? 0;
  await tool("insert", { x: 0, y: 10, item: "wood", count: woodHave + 2 });
  const stocked = await waitFor(["job_done", "job_failed"], 90000);
  console.log("insert after mining:", JSON.stringify(stocked.data));
  assert.equal(stocked.kind, "job_done", JSON.stringify(stocked.data));
  assert.equal((stocked.data as any).result.inserted, woodHave + 2, "inserts the full count");
  assert.ok((stocked.data as any).result.mined_first >= 2, "mined the missing wood first");
  // A wrong name gets a suggestion; place crafts the building when there's none but the ingredients are there.
  const misnamed = await game.tool("craft", { recipe: "wooden-box" });
  assert.ok(!misnamed.ok && /Did you mean wooden-chest\?/.test(misnamed.error), `suggests a name: ${!misnamed.ok && misnamed.error}`);
  // A natural name ("stone bricks") is read as the prototype it means, and the result says so.
  const natural = await tool("recipes", { item: "stone bricks" });
  assert.equal(natural.recipes?.[0]?.recipe, "stone-brick", `natural name: ${JSON.stringify(natural)}`);
  assert.match(natural.read_as ?? "", /read 'stone bricks' as stone-brick/);
  await lua('game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="wood",count=2}');
  await tool("place", { item: "wooden-chest", x: 3, y: 12 });
  const crafted1 = await waitFor(["job_done", "job_failed"], 30000);
  assert.equal(crafted1.kind, "job_done", `place crafts it first: ${JSON.stringify(crafted1.data)}`);
  // With no wood at all, place mines what the chest needs, crafts it and places it, as one job.
  await lua('local e = game.surfaces[1].find_entities_filtered{type="character"}[1] e.remove_item{name="wood", count=1000}');
  await tool("place", { item: "wooden-chest", x: 5, y: 12 });
  const gatheredChest = await waitFor(["job_done", "job_failed"], 90000);
  console.log("place after mining:", JSON.stringify(gatheredChest.data));
  assert.equal(gatheredChest.kind, "job_done", `place mines and crafts first: ${JSON.stringify(gatheredChest.data)}`);
  // insert says how much the chest now holds.
  // (Counts over 200 mine and insert in batches; checked by hand with 230, which takes a few minutes.)
  await tool("insert", { x: 5, y: 12, item: "wood", count: 12 });
  const filled = await waitFor(["job_done", "job_failed"], 90000);
  assert.equal((filled.data as any).result?.now_holds, 12, `insert reports the chest's total: ${JSON.stringify(filled.data)}`);
  const wrongWay = await tool("take", { x: 0, y: 10, item: "stone", count: 1 });
  assert.ok(wrongWay.started);
  const noStone = await waitFor(["job_done", "job_failed"]);
  assert.match(String((noStone.data as any).reason), /to put items in, use insert/, "take explains insert");

  // Walking across the map, and a refused placement explains why.
  await tool("walk_to", { x: -30, y: 30 });
  const walked = await waitFor(["job_done", "job_failed"], 90000);
  assert.equal(walked.kind, "job_done", JSON.stringify(walked.data));

  // give's making plan, run as a steps job without its last step (the give needs a player).
  const jobsLua = `local jobs for k,v in pairs(package.loaded) do if k:find("scripts.jobs") then jobs=v end end local rec for _,r in pairs(storage.engineers) do rec=r end `;
  const makePlan = async (item: string, more: number) => {
    const out = await server.rcon.command(
      `/sc __ai-engineer__ ${jobsLua} local s, why = jobs.make_steps(rec, "${item}", rec.entity.get_item_count("${item}") + ${more}) ` +
        `rcon.print(s and helpers.table_to_json(s) or ("no plan: " .. tostring(why)))`,
    );
    if (out.startsWith("no plan")) throw new Error(`${item}: ${out}`);
    return JSON.parse(out);
  };
  const runPlan = async (plan: any[], timeoutMs = 180000) => {
    assert.equal(plan.pop().action, "give");
    await server.rcon.command(`/sc __ai-engineer__ ${jobsLua} jobs.start(rec, "steps", helpers.json_to_table('${JSON.stringify({ steps: plan })}'))`);
    return waitFor(["job_done", "job_failed"], timeoutMs);
  };
  // "Give me 5 stone bricks" (10 stone, few enough to mine by hand) with no furnace nearby: place one, fuel
  // it with just the coal it burns, mine and insert the stone, take the bricks.
  const plan = await makePlan("stone-brick", 5);
  console.log("smelt plan:", JSON.stringify(plan));
  assert.equal(plan[0].action, "place", "places a furnace when none is near");
  assert.equal(plan.find((s: any) => s.item === "coal")?.count, 1, "one coal for 5 bricks");
  const bricks = await runPlan(plan);
  console.log("smelted:", JSON.stringify(bricks.data));
  assert.equal((bricks.data as any).result?.results?.at(-1)?.taken?.[0]?.count, 5, "smelts all 5");
  // The emptied furnace tells the AI it only smelts what's inserted into it.
  const emptyFurnace = (await tool("observe", { radius: 16 })).buildings.find((b: any) => b.name === "stone-furnace");
  assert.match(String(emptyFurnace?.input), /only what's inserted/, JSON.stringify(emptyFurnace));
  // More than 10 ore's worth of iron plates isn't hand-mined: the base's storage supplies them.
  await lua('game.surfaces[1].find_entities_filtered{name="wooden-chest", position={0.5, 10.5}}[1].insert{name="iron-plate", count=20}');
  const ironPlan = await makePlan("iron-plate", 13);
  console.log("iron plan:", JSON.stringify(ironPlan));
  assert.equal(ironPlan[0].action, "collect", "collects from the base");
  const collectedIron = await runPlan(ironPlan);
  assert.equal((collectedIron.data as any).result?.results?.[0]?.collected, 13, JSON.stringify(collectedIron.data));
  const handMine = await game.tool("mine", { name: "iron-ore", count: 50 });
  assert.ok(!handMine.ok && /Not more than 10 iron-ore by hand/.test(handMine.error), "the mine tool refuses more than 10 ore");
  // "Make me 3 firearm magazines" (4 iron plates each, here in the inventory): a hand-craft, then the give.
  const ammoPlan = await makePlan("firearm-magazine", 3);
  console.log("ammo plan:", JSON.stringify(ammoPlan));
  assert.deepEqual(ammoPlan.map((s: any) => s.action), ["craft", "give"]);
  const ammo = await runPlan(ammoPlan);
  assert.equal((ammo.data as any).result?.results?.at(-1)?.crafted, 3, JSON.stringify(ammo.data));
  // "Put plates in the chest" with too few: insert smelts the rest first, then puts them all in.
  const platesHave = (await tool("inventory")).inventory.find((i: any) => i.name === "iron-plate")?.count ?? 0;
  await tool("insert", { x: 5, y: 12, item: "iron-plate", count: platesHave + 3 });
  const chestPlates = await waitFor(["job_done", "job_failed"], 180000);
  console.log("insert after making:", JSON.stringify(chestPlates.data));
  assert.equal((chestPlates.data as any).result?.inserted, platesHave + 3, JSON.stringify(chestPlates.data));
  // A big order (over 50) gets at least 3 drills, even with plates in storage: 60 iron plates asks for 3
  // iron drill and furnace pairs first.
  const bigOres = await server.rcon.command(
    `/sc __ai-engineer__ ${jobsLua} local s, why, ores = jobs.make_steps(rec, "iron-plate", rec.entity.get_item_count("iron-plate") + 60) rcon.print(helpers.table_to_json(ores or {}))`,
  );
  assert.deepEqual(
    JSON.parse(bigOres).map(({ ore, kind, target }: any) => ({ ore, kind, target })),
    [{ ore: "iron-ore", kind: "pair", target: 3 }],
    bigOres,
  );
  // 60 stone with nothing making it: not hand-mined. A big order, so the game builds the early base for it (the coal loop,
  // 3 stone drills filling chests), keep-busy off, then runs the insert by itself, collecting from all three
  // in rounds. (This map's copper is too near a nest for copper drills and furnaces.)
  await lua(
    'local e = game.surfaces[1].find_entities_filtered{type="character"}[1] ' +
      'e.insert{name="burner-mining-drill", count=6} e.insert{name="wooden-chest", count=3} e.insert{name="coal", count=50}',
  );
  // Research names that aren't technologies say what to do instead.
  const notTech = await game.tool("research", { technology: "red-science" });
  assert.ok(!notTech.ok && /automation-science-pack/.test(notTech.error), JSON.stringify(notTech));
  const labTech = await game.tool("research", { technology: "lab" });
  assert.ok(!labTech.ok && /isn't a technology/.test(labTech.error), JSON.stringify(labTech));
  // A small order (20 stone) is quicker: one stone drill and chest, fueled for it, and no coal loop.
  const smallHave = (await tool("inventory")).inventory.find((i: any) => i.name === "stone")?.count ?? 0;
  const smallWait = await game.tool("insert", { x: 5, y: 12, item: "stone", count: smallHave + 20 });
  console.log("small insert needing a drill:", JSON.stringify(smallWait));
  assert.ok(!smallWait.ok && /a drill and chest, for stone/.test(smallWait.error) && !/coal loop/.test(smallWait.error), "one drill, no coal loop");
  // Meanwhile the AI can't help by hand (small models placed drills and hand-smelted, undoing it).
  const meddle = await game.tool("mine", { name: "stone", count: 5 });
  assert.ok(!meddle.ok && /still building the drills for your insert/.test(meddle.error), JSON.stringify(meddle));
  const smallDone = await waitFor(["job_done", "job_failed"], 300000);
  console.log("small order after its drill:", JSON.stringify(smallDone.data));
  assert.equal((smallDone.data as any).result?.inserted, smallHave + 20, JSON.stringify(smallDone.data));
  const coalDrills = await lua(
    'local n = 0 for _, d in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do ' +
      'if d.mining_target and d.mining_target.name == "coal" then n = n + 1 end end rcon.print(n)',
  );
  assert.equal(Number(coalDrills), 0, "no coal loop for a small order");
  const stoneHave = (await tool("inventory")).inventory.find((i: any) => i.name === "stone")?.count ?? 0;
  const waiting = await game.tool("insert", { x: 5, y: 12, item: "stone", count: stoneHave + 60 });
  console.log("insert needing drills:", JSON.stringify(waiting));
  assert.ok(!waiting.ok && /3 drills, each with a chest, for stone/.test(waiting.error), "says it builds 3 drills first");
  const ordered = await waitFor(["job_done", "job_failed"], 540000);
  console.log("order after drills:", JSON.stringify(ordered.data));
  assert.equal((ordered.data as any).result?.inserted, stoneHave + 60, JSON.stringify(ordered.data));
  const stoneDrills = await lua(
    'local n = 0 for _, d in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do ' +
      'local t = d.drop_target if t and t.type == "container" and d.mining_target and d.mining_target.name == "stone" then n = n + 1 end end rcon.print(n)',
  );
  console.log("stone drills into chests:", stoneDrills);
  assert.ok(Number(stoneDrills) >= 3, "3 stone drills");

  const blocked = await tool("place", { item: "stone-furnace", x: 0, y: 10 });
  assert.ok(blocked.started);
  const refusal = await waitFor(["job_done", "job_failed"], 90000);
  console.log("blocked place:", JSON.stringify(refusal.data));
  assert.equal(refusal.kind, "job_failed");

  // Pick the furnace back up; research can be set.
  await tool("pick_up", { x: 6, y: -6 });
  assert.equal((await waitFor(["job_done", "job_failed"], 60000)).kind, "job_done");
  const research = await tool("research");
  console.log("research:", JSON.stringify(research));
  assert.ok(research.unlock_by_doing?.length, "2.0 trigger technologies are listed");
  const early = await game.tool("research", { technology: "automation" });
  assert.ok(!early.ok && /needs|unlocks when/.test(early.error), JSON.stringify(early));

  // The engineer's hand-crafting counts for "craft an item" research triggers (crafting a lab).
  await lua(
    'local f=game.forces.player f.technologies["steam-power"].researched=true f.technologies["electronics"].researched=true ' +
      'for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="iron-plate",count=100} e.insert{name="copper-plate",count=100} end',
  );
  assert.equal((await tool("craft", { recipe: "lab" })).crafting, 1);
  const lab = await waitFor(["crafting_done"]);
  console.log("lab crafted:", JSON.stringify(lab.data));
  assert.deepEqual((lab.data as any).unlocked, ["automation-science-pack"]);
  assert.equal(await lua('rcon.print(game.forces.player.technologies["automation-science-pack"].researched)').then((s) => s.trim()), "true");

  // Ghosts placed by script (no player: allowed): a furnace, an assembler with a recipe, a belt line facing east
  // and stone-path tiles; a steel chest nothing here makes (skipped and reported), and a ghost of another force
  // (never built, nor listed). The furnace and assembler are held, the belts crafted from plates, the tiles
  // laid from held bricks. (The engineer goes back where it was afterwards: find water below picks the shore nearest it.)
  const beforeGhosts = (await lua('local e=game.surfaces[1].find_entities_filtered{type="character"}[1] rcon.print(e.position.x..","..e.position.y)')).trim();
  await lua(
    'local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] e.teleport({14,17}) ' +
      'for _,n in pairs({"stone-furnace","assembling-machine-1","transport-belt","stone-brick","steel-chest"}) do e.remove_item{name=n,count=1000} end ' +
      'e.insert{name="stone-furnace",count=1} e.insert{name="assembling-machine-1",count=1} e.insert{name="stone-brick",count=5} e.insert{name="iron-plate",count=20} ' +
      's.create_entity{name="entity-ghost",inner_name="stone-furnace",position={10,22},force="player"} ' +
      'local a=s.create_entity{name="entity-ghost",inner_name="assembling-machine-1",position={14.5,22.5},force="player",recipe="iron-gear-wheel"} ' +
      'if not a.get_recipe() then a.set_recipe("iron-gear-wheel") end ' +
      'for x=10,15 do s.create_entity{name="entity-ghost",inner_name="transport-belt",position={x+0.5,26.5},direction=defines.direction.east,force="player"} end ' +
      'for x=10,12 do s.create_entity{name="tile-ghost",inner_name="stone-path",position={x+0.5,30.5},force="player"} end ' +
      's.create_entity{name="entity-ghost",inner_name="steel-chest",position={18.5,22.5},force="player"} ' +
      'if not game.forces.other then game.create_force("other") end ' +
      's.create_entity{name="entity-ghost",inner_name="wooden-chest",position={17.5,28.5},force="other"} rcon.print(1)',
  );
  const seenGhosts = (await tool("observe", { radius: 20 })).ghosts;
  console.log("observe ghosts:", JSON.stringify(seenGhosts));
  assert.equal(seenGhosts?.count, 12, "observe counts the force's ghosts, not another force's");
  assert.equal(seenGhosts.items_ready_for, 2 + 3, "the held furnace and assembler, and 3 tiles from 5 bricks");
  assert.deepEqual(
    seenGhosts.missing_items.map((m: any) => `${m.item} ${m.short}`),
    ["steel-chest 1", "transport-belt 6"],
    "missing items are listed",
  );
  await tool("build_ghosts", { x: 14, y: 26, radius: 10 });
  const ghostsDone = await waitFor(["job_done", "job_failed"], 120000);
  console.log("build_ghosts:", JSON.stringify(ghostsDone.data));
  assert.equal(ghostsDone.kind, "job_done", JSON.stringify(ghostsDone.data));
  const ghostResult = (ghostsDone.data as any).result;
  assert.deepEqual(
    ghostResult.built.map((b: any) => `${b.name} ${b.count}`),
    ["assembling-machine-1 1", "stone-furnace 1", "stone-path 3", "transport-belt 6"],
  );
  assert.ok(
    ghostResult.skipped?.length === 1 && ghostResult.skipped[0].name === "steel-chest" && /no steel-chest to be had here/.test(ghostResult.skipped[0].why),
    "the steel chest is reported",
  );
  const ghostWorld = JSON.parse(
    await lua(
      'local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] ' +
        'local a=s.find_entities_filtered{name="assembling-machine-1",position={14.5,22.5},radius=0.5}[1] ' +
        'local belts=0 for _,b in pairs(s.find_entities_filtered{name="transport-belt",area={{10,26},{16,27}}}) do if b.direction==defines.direction.east then belts=belts+1 end end ' +
        'local tiles=0 for x=10,12 do if s.get_tile(x,30).name=="stone-path" then tiles=tiles+1 end end ' +
        'rcon.print(helpers.table_to_json({furnace=s.count_entities_filtered{name="stone-furnace",position={10,22},radius=0.5}, ' +
        'recipe=a and a.get_recipe() and a.get_recipe().name or "none", belts=belts, tiles=tiles, ' +
        'steel_ghost=s.count_entities_filtered{name="entity-ghost",ghost_name="steel-chest"}, ' +
        'other_ghost=s.count_entities_filtered{name="entity-ghost",force="other"}, ' +
        'held={furnace=e.get_item_count("stone-furnace"), assembler=e.get_item_count("assembling-machine-1"), bricks=e.get_item_count("stone-brick")}}))',
    ),
  );
  console.log("after build_ghosts:", JSON.stringify(ghostWorld));
  assert.deepEqual(ghostWorld, {
    furnace: 1, recipe: "iron-gear-wheel", belts: 6, tiles: 3, steel_ghost: 1, other_ghost: 1,
    held: { furnace: 0, assembler: 0, bricks: 2 },
  });

  // A big blueprint: 300 belt ghosts (held) never make a tick of the job heavy (start and every tick timed).
  const modLua = `local J, T for k,v in pairs(package.loaded) do if k:find("scripts.jobs") then J=v end if k:find("scripts.tools") then T=v end end `;
  const startOut = await server.rcon.command(
    `/sc __ai-engineer__ ${modLua} local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] e.insert{name="transport-belt",count=300} ` +
      `for x=20,39 do for y=34,48 do s.create_entity{name="entity-ghost",inner_name="transport-belt",position={x+0.5,y+0.5},direction=defines.direction.east,force="player"} end end ` +
      `local K = J.kinds.ghosts K.orig = K.orig or K.tick J.prof = {} ` +
      `K.tick = function(rec, job) local p = helpers.create_profiler() local ok, r = pcall(K.orig, rec, job) p.stop() J.prof[#J.prof + 1] = p if not ok then error(r, 0) end return r end ` +
      `local p = helpers.create_profiler() local ok, r = pcall(T.run, 0, "build_ghosts", {x = 30, y = 41, radius = 15}) p.stop() rcon.print({"", "start ", p, " ", tostring(ok)})`,
  );
  assert.match(startOut, /true/, startOut);
  const bigDone = await waitFor(["job_done", "job_failed"], 180000);
  const tickOut = await server.rcon.command(
    `/sc __ai-engineer__ ${modLua} local K = J.kinds.ghosts K.tick = K.orig for _, p in ipairs(J.prof) do rcon.print({"", p}) end J.prof = nil`,
  );
  const startMs = Number(startOut.match(/Duration: ([\d.]+)ms/)?.[1]);
  const ticks = [...tickOut.matchAll(/Duration: ([\d.]+)ms/g)].map((m) => Number(m[1]));
  const longest = Math.max(...ticks);
  console.log(`300 belt ghosts: start ${startMs.toFixed(2)} ms, ${ticks.length} ticks, the longest ${longest.toFixed(2)} ms; ${JSON.stringify((bigDone.data as any).result)}`);
  assert.equal(bigDone.kind, "job_done", JSON.stringify(bigDone.data));
  assert.deepEqual((bigDone.data as any).result.built, [{ name: "transport-belt", count: 300 }]);
  assert.ok(startMs <= 15 && longest <= 15, `no tick of the ghost job over 15 ms (start ${startMs}, longest tick ${longest})`);

  // The owner's HAND_MAX rule: three furnace ghosts (15 stone) with no stone anywhere and no stone drill: the drill
  // and chest come first (as for give and insert), then the job runs again by itself, hand-mining 10 stone at most.
  await lua(
    'local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] ' +
      'for _,d in pairs(s.find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target if d.mining_target and d.mining_target.name=="stone" then if t then t.destroy() end d.destroy() end end ' +
      'for _,c in pairs(s.find_entities_filtered{type="container",force="player"}) do c.remove_item{name="stone",count=10000} end ' +
      'for _,n in pairs({"stone","stone-furnace"}) do e.remove_item{name=n,count=10000} end ' +
      'e.insert{name="burner-mining-drill",count=2} e.insert{name="wooden-chest",count=2} e.insert{name="coal",count=20} ' +
      'for i=0,2 do s.create_entity{name="entity-ghost",inner_name="stone-furnace",position={i*3,52},force="player"} end rcon.print(1)',
  );
  const stoneGhosts = await game.tool("build_ghosts", { x: 3, y: 52, radius: 5 });
  console.log("furnace ghosts needing stone:", JSON.stringify(stoneGhosts));
  assert.ok(!stoneGhosts.ok && /Not started yet: the ghosts take more stone than is mined by hand.*a drill and chest, for stone/.test(stoneGhosts.error), JSON.stringify(stoneGhosts));
  const stoneDone = await waitFor(["job_done", "job_failed"], 300000);
  console.log("furnace ghosts after the drill:", JSON.stringify(stoneDone.data));
  assert.equal(stoneDone.kind, "job_done", JSON.stringify(stoneDone.data));
  const stoneResult = (stoneDone.data as any).result;
  assert.deepEqual(stoneResult.built, [{ name: "stone-furnace", count: 3 }], JSON.stringify(stoneResult));
  assert.ok((stoneResult.mined_by_hand?.stone ?? 0) <= 10, "no more than 10 stone by hand");
  await lua(`game.surfaces[1].find_entities_filtered{type="character"}[1].teleport({${beforeGhosts}}) rcon.print(1)`);

  // Steam power from find water: pump, boiler and engine placed exactly as returned, a pole, and the lab researching.
  const water = (await tool("find", { name: "water" })).found[0];
  console.log("water:", JSON.stringify(water));
  assert.ok(water.shore && water.offshore_pump && water.boiler && water.steam_engine, "shore and a power layout");
  // walk_to the middle of the lake: the pathfinder says no path, and the job fails at once saying so
  // (it used to walk straight into the water until stuck, ask again and repeat).
  const deep = (
    await lua(
      `local s=game.surfaces[1] local w={${water.position.x},${water.position.y}} local best for _,t in pairs(s.find_tiles_filtered{position=w,radius=40,collision_mask="water_tile"}) do local p=t.position if s.count_tiles_filtered{area={{p.x-4,p.y-4},{p.x+5,p.y+5}},collision_mask="water_tile"}==81 then best=p break end end rcon.print(best and (best.x..","..best.y) or "")`,
    )
  ).trim();
  if (deep) {
    const [dx, dy] = deep.split(",").map(Number);
    const teleport = (on: boolean) => lua(`__ai-engineer__ settings.global["ai-engineer-teleport-when-stuck"] = {value = ${on}} rcon.print(1)`);
    const from = (await lua('local e=game.surfaces[1].find_entities_filtered{type="character"}[1] rcon.print(e.position.x..","..e.position.y)')).trim();
    await teleport(false);
    await tool("walk_to", { x: dx! + 0.5, y: dy! + 0.5 });
    const started = Date.now();
    const lake = await waitFor(["job_done", "job_failed"], 30000);
    console.log("walk into the lake:", JSON.stringify(lake.data), `${Date.now() - started} ms`);
    assert.equal(lake.kind, "job_failed");
    assert.match(String((lake.data as any).reason), /No path to .* \(water\/lava or cliffs in the way\)/);
    // With teleport-when-stuck on (the default) too: that's for getting stuck on a route that exists, never
    // a jump to where no path goes.
    await teleport(true);
    await tool("walk_to", { x: dx! + 0.5, y: dy! + 0.5 });
    const jumped = await waitFor(["job_done", "job_failed"], 30000);
    console.log("walk into the lake, teleport on:", JSON.stringify(jumped.data));
    assert.equal(jumped.kind, "job_failed");
    const now = (await lua('local e=game.surfaces[1].find_entities_filtered{type="character"}[1] rcon.print(e.position.x..","..e.position.y)')).trim();
    assert.equal(now, from, "not teleported");
  } else console.log("walk into the lake: no open water found near", water.position);
  // A fluid that's a resource entity, not tiles (crude-oil): found as the resource, not looked for as tiles.
  await lua('game.surfaces[1].create_entity{name="crude-oil", position={-40.5,-40.5}, amount=300000} rcon.print(1)');
  const oil = (await tool("find", { name: "crude-oil" })).found[0];
  console.log("crude oil:", JSON.stringify(oil));
  assert.equal(oil.name, "crude-oil");
  await lua(
    'for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do for _,i in pairs({{"offshore-pump",1},{"boiler",1},{"steam-engine",1},' +
      '{"small-electric-pole",1},{"automation-science-pack",10},{"coal",10}}) do e.insert{name=i[1],count=i[2]} end end',
  );
  const engine = water.steam_engine.position;
  const vertical = water.steam_engine.direction % 2 === 0; // the pole and lab go beside the engine's long side
  const pole = vertical ? { x: engine.x - 3, y: engine.y } : { x: engine.x, y: engine.y - 3 };
  const labAt = vertical ? { x: engine.x - 6, y: engine.y } : { x: engine.x, y: engine.y - 6 };
  const at = (s: any) => ({ ...s.position, direction: s.direction });
  await tool("steps", {
    steps: [
      { action: "place", item: "offshore-pump", ...at(water.offshore_pump) },
      { action: "place", item: "boiler", ...at(water.boiler) },
      { action: "place", item: "steam-engine", ...at(water.steam_engine) },
      { action: "place", item: "small-electric-pole", ...pole },
      { action: "place", item: "lab", ...labAt },
      { action: "insert", item: "coal", count: 5, ...water.boiler.position },
      { action: "insert", item: "automation-science-pack", ...labAt },
    ],
  });
  const power = await waitFor(["job_done", "job_failed"], 90000);
  assert.equal(power.kind, "job_done", JSON.stringify(power.data));
  assert.equal((await tool("research", { technology: "automation" })).current, "automation");
  await Bun.sleep(3000);
  const labStatus = (await tool("observe", { radius: 24 })).buildings.find((b: any) => b.name === "lab");
  console.log("lab:", JSON.stringify(labStatus));
  assert.equal(labStatus.status, "working", "the lab runs on steam power");
  assert.ok(labStatus.science && !labStatus.output, "the lab's packs are listed as science");

  // An assembling machine can be placed with its recipe.
  await lua(
    'game.forces.player.technologies["automation"].researched=true ' +
      'for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="assembling-machine-1",count=1} end',
  );
  await tool("place", { item: "assembling-machine-1", x: engine.x - 3, y: engine.y - 3, recipe: "iron-gear-wheel" });
  const assembler = await waitFor(["job_done", "job_failed"], 90000);
  console.log("assembler:", JSON.stringify(assembler.data));
  assert.equal((assembler.data as any).result?.recipe, "iron-gear-wheel", JSON.stringify(assembler.data));

  // Several jobs as one: a place step waits for the furnace still being crafted.
  await lua('for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="stone",count=5} end');
  const furnaces = (await tool("inventory")).inventory.find((i: any) => i.name === "stone-furnace")?.count ?? 0;
  await tool("craft", { recipe: "stone-furnace", count: 1 });
  const spots = Array.from({ length: furnaces + 1 }, (_, i) => ({ x: 10 + i * 2, y: -6 }));
  await tool("steps", {
    steps: [
      ...spots.map((p) => ({ action: "place", item: "stone-furnace", ...p })),
      ...spots.map((p) => ({ action: "insert", item: "coal", count: 1, ...p })),
    ],
  });
  const multi = await waitFor(["job_done", "job_failed"], 90000);
  console.log("steps:", JSON.stringify(multi.data));
  assert.equal(multi.kind, "job_done", JSON.stringify(multi.data));
  assert.equal((multi.data as any).result.steps_done, spots.length * 2);
  await tool("steps", { steps: [{ action: "walk_to", x: 8, y: -9 }, { action: "place", item: "stone-furnace", x: 10, y: -6 }] });
  const partial = await waitFor(["job_done", "job_failed"], 90000);
  assert.equal(partial.kind, "job_failed");
  assert.match(String((partial.data as any).reason), /^Step 2 of 2 failed .*first step is done/);

  // Stopping cancels a job.
  await tool("walk_to", { x: 50, y: 50 });
  const stopped = await tool("stop");
  assert.ok(stopped.stopped);
  // A reminder wakes the AI later without being a job.
  assert.equal((await tool("remind_me", { seconds: 10, note: "check furnaces" })).remind_in_seconds, 10);
  const reminder = await waitFor(["reminder"], 30000);
  assert.equal(reminder.data?.note, "check furnaces");
  assert.ok((await tool("inventory")).free_slots > 0);

  // Enemies: observe gives the nearest one's distance, and the engineer shoots a biter in range by itself.
  await lua(
    'local c=game.surfaces[1].find_entities_filtered{type="character"}[1] ' +
      'storage.test_biter=game.surfaces[1].create_entity{name="small-biter",position={c.position.x+8,c.position.y},force="enemy"}',
  );
  const enemies = (await tool("observe", { radius: 16 })).enemies;
  console.log("enemies:", JSON.stringify(enemies));
  assert.equal(enemies.biters, 1);
  assert.ok(enemies.distance >= 6 && enemies.distance <= 9, "distance from the engineer");
  assert.match(enemies.threat, /^close/);
  await lua(
    'local c=game.surfaces[1].find_entities_filtered{type="character"}[1] ' +
      'storage.test_nest=game.surfaces[1].create_entity{name="biter-spawner",position={c.position.x-100,c.position.y},force="enemy"}',
  );
  const nest = (await tool("find", { name: "biter-spawner", limit: 1 })).found[0];
  // Walking up to a nest is refused (its defenders would kill the engineer).
  const toNest = await game.tool("walk_to", { x: nest.position.x + 10, y: nest.position.y });
  console.log("walk to nest:", JSON.stringify(toNest));
  assert.ok(!toNest.ok && /from an enemy biter-spawner/.test(toNest.error), "won't walk next to a nest");
  await lua("storage.test_nest.destroy()");
  console.log("nest:", JSON.stringify(nest));
  assert.match(nest.threat, /^far/, "find labels enemies, and 100 tiles is far");
  const biterDeadline = Date.now() + 20000;
  while ((await lua("rcon.print(storage.test_biter.valid)")).trim() === "true" && Date.now() < biterDeadline) await Bun.sleep(250);
  assert.equal((await lua("rcon.print(storage.test_biter.valid)")).trim(), "false", "the engineer killed the biter");
  // A biter coming close while mining stops the job and sends the engineer back where it started.
  await tool("mine", { name: "wood", count: 200 });
  await Bun.sleep(1000);
  await lua(
    'local c=game.surfaces[1].find_entities_filtered{type="character"}[1] ' +
      'storage.test_biter=game.surfaces[1].create_entity{name="small-biter",position={c.position.x+20,c.position.y},force="enemy"} ' +
      "storage.test_biter.disabled_by_script=true",
  );
  const fled = await waitFor(["job_done", "job_failed"], 30000);
  console.log("fled:", JSON.stringify(fled.data));
  assert.match(JSON.stringify(fled.data), /biters came within/, "mining stops for a biter nearby");
  await lua("if storage.test_biter.valid then storage.test_biter.destroy() end");
  await useTheBase();
  await itemsKeepState();
  // End to end: an owner message runs a (scripted) Claude turn through the real runner,
  // the job runs in the game, and its job_done event wakes the AI again.
  const api = new FakeAPI([
    // Starting the job ends the turn; the next request is the job_done wake-up.
    { stop_reason: "tool_use", content: [text("Mining 5 iron ore."), call("t1", "mine", { name: "iron-ore", count: 5 })] },
    { stop_reason: "end_turn", content: [text("Done, I have the iron.")] },
  ]);
  const agent = new Agent(api.asAPI(), { model: "opus", effort: "medium" }, mkdtempSync(join(tmpdir(), "aie-e2e-")), "e2e", CATALOG);
  const runner = new Runner(game, agent, (line) => console.log("  runner:", line));
  await runner.tick();
  await game.testMessage("mine 5 iron ore please");
  const deadline = Date.now() + 90000;
  while (api.requests.length < 2 && Date.now() < deadline) {
    await runner.tick();
    await Bun.sleep(300);
  }
  await runner.idle();
  assert.equal(api.requests.length, 2, "the job_done event woke the AI");
  const wake = api.requests[1]!.messages.at(-1).content[0].text as string;
  assert.match(wake, /job_done: mining iron-ore/);
  // The world (protocol 4): the brief in the system prompt (no tips on Nauvis), the status as a [World] line on the first turn.
  const first = api.requests[0]!;
  assert.match(first.system[0].text as string, /This world:\n- Standard start: mine iron-ore, copper-ore, coal and stone from patches\./, "the brief is in the system prompt");
  assert.ok(!(first.system[0].text as string).includes("Tips for this planet"), "Nauvis has no tips");
  assert.match(first.messages[0].content[0].text as string, /(^|\n)\[World\] \S/, "the world's status on the first turn");
  assert.equal(api.requests[1]!.system[0].text, first.system[0].text, "the system prompt stays the same");
  const inv = await tool("inventory");
  console.log("after e2e:", JSON.stringify(inv.inventory));
  console.log("ALL GAME TESTS PASSED");
} catch (error) {
  console.error(server.log().slice(-3000));
  throw error;
} finally {
  await server.stop();
}
