// Fluid lines (docs/plans/fluids-complex.md commits 1-2): the stepped search, the exact port and underground pipes,
// each case on its own fresh server (PLANET=nauvis,fulgora, CASE=a,b picks). Layout cases run a fake goal through
// `fluid_line.step` (the real stepper, timed call by call with a profiler: the worst under 3 ms, samples asserted);
// the end-to-end ones run the `goal` tool on Fulgora's heavy oil and watch the parts get built.
import { strict as assert } from "node:assert";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { startPlanet, type PlanetName } from "./planets";
import { startServer } from "./factorio";

const SPEED = Number(process.env.SPEED ?? 20);
const MINUTES = Number(process.env.MINUTES ?? 20);
const WALL = Number(process.env.WALL ?? 900);
const WORST_MS = 3;

type World = Awaited<ReturnType<typeof startPlanet>>;

/** Lua prelude: the mod's modules, the engineer, its surface; `fake(id)` a goal for a water line (sulfur's recipe in a
 * chemical plant: the layout only is used), `drive(goal, n, home, avoid)` n calls of `fluid_line.step`, each timed. */
const FL = `__ai-engineer__ local FL, C, G for k, v in pairs(package.loaded) do if k:find("scripts.fluid_line") then FL = v elseif k:find("scripts.cells") then C = v elseif k:find("scripts.goals") then G = v end end ` +
  `local rec = storage.engineers[0] local s = rec.entity.surface local f = game.forces.player local o = rec.entity.position local home = {x = o.x + 45, y = o.y} ` +
  `local function fake(id, fluid, recipe, pump) return {id = id, item = "sulfur", origin = "PLAYER", status = "ACTIVE", surface = s.name, kit = {inserter = "inserter", chest = "wooden-chest"}, ` +
  `fluid = {fluid = fluid or "water", pump_item = pump or "offshore-pump", pump_entity = pump or "offshore-pump", machine = "chemical-plant", machine_item = "chemical-plant", recipe = recipe or "sulfur"}, tasks = {}, rate = 10} end ` +
  `local function drive(goal, n, avoid) local done, code, why for i = 1, n do FL.clock = (FL.clock or 0) + 1 local p = helpers.create_profiler() ` +
  `local b, c, w = FL.step(rec, goal, home, avoid or function() return {} end, C) p.stop() rcon.print({"", "call ", i, ": ", p}) ` +
  `if b then goal.block = b done = true break end if c then code, why = c, w break end end return done, code, why end `;

const lua = async (w: World, code: string) => {
  const out = await w.lua(code);
  if (/Cannot execute command|^\s*\S*\.lua:\d+:/m.test(out)) throw new Error(`Lua error: ${out.slice(0, 600)}`);
  return out;
};
const lastLine = (s: string) => s.split("\n").pop()!;

/** Runs `drive` batches until the goal (a Lua expression) is planned or failed; times every call. */
async function planWith(w: World, setup: string, holder: string, what: string, batches = 60, avoidFn = "nil") {
  const times: number[] = [];
  let end = "";
  for (let i = 0; i < batches && !end; i++) {
    const out = await lua(w, FL + setup + `local goal = ${holder} local done, code, why = drive(goal, 40, ${avoidFn}) ` +
      `if done or code then rcon.print("END " .. (done and "done" or tostring(code)) .. " | " .. tostring(why)) end`);
    times.push(...[...out.matchAll(/Duration: ([\d.]+)ms/g)].map((m) => Number(m[1])));
    end = out.match(/END .*/)?.[0] ?? "";
  }
  assert.ok(end, `${what}: the search ended`);
  assert.ok(times.length >= 3, `${what}: the calls were timed (${times.length} samples)`);
  const worst = Math.max(...times);
  const sorted = [...times].sort((a, b) => a - b);
  console.log(`  ${what}: ${times.length} calls, worst ${worst.toFixed(2)} ms, p95 ${sorted[Math.floor(sorted.length * 0.95)]!.toFixed(2)} ms; ${end.slice(0, 200)}`);
  assert.ok(worst <= WORST_MS, `${what}: the worst planner tick is ${worst.toFixed(2)} ms (limit ${WORST_MS})`);
  return { end, worst, calls: times.length };
}

/** A pond east of home (water x 40..50, y -6..6 from home) on grass, everything else in 80 x 80 cleared. */
const POND = `for _, x in pairs(s.find_entities_filtered{area = {{o.x + 10, o.y - 40}, {o.x + 90, o.y + 40}}}) do if x.type ~= "character" then x.destroy() end end ` +
  `local t = {} for x = 10, 90 do for y = -40, 40 do t[#t + 1] = {name = (x >= 40 and x < 50 and y >= -6 and y < 6) and "water" or "grass-1", position = {math.floor(o.x) + x, math.floor(o.y) + y}} end end s.set_tiles(t) ` +
  `for _, r in ipairs({"chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "wooden-chest", "sulfur", "small-electric-pole"}) do local x = f.recipes[r] if x then x.enabled = true end end `;

const WALLS = (cond: string, x0: number, y0: number, x1: number, y1: number) =>
  `for x = ${x0}, ${x1} do for y = ${y0}, ${y1} do local wx, wy = math.floor(o.x) + x, math.floor(o.y) + y ` +
  `if s.get_tile(wx, wy).name ~= "water" and ${cond} then s.create_entity{name = "stone-wall", position = {wx + 0.5, wy + 0.5}, force = "neutral"} end end end `;

/** Lua: builds a layout `g.block` by script (pump, machine with its recipe, chest, inserter, pipes), as the engineer would. */
const BUILD_LINE = `local g = storage.test_goals[1] local b = g.block local F = b.fluid ` +
  `local pump = s.create_entity{name = "offshore-pump", position = F.pump.position, direction = FL.dir(F.pump.direction), force = f} ` +
  `local m = s.create_entity{name = "chemical-plant", position = F.machine.position, direction = FL.dir(F.machine.direction), force = f} m.set_recipe("sulfur") ` +
  `s.create_entity{name = "wooden-chest", position = F.chest, force = f} s.create_entity{name = "inserter", position = F.inserter.position, direction = FL.dir(F.inserter.direction), force = f} ` +
  `for _, p in ipairs(F.pipes) do s.create_entity{name = "pipe", position = p, force = f} end `;

/** Runs the engineer (game at SPEED) until `stop` says the goal is through; returns its last description. */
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
        console.log(`  goal [${((Number(await lua("rcon.print(game.tick)")) - t0) / 3600).toFixed(1)}m]: ${line.slice(0, 300)}`);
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

/** Fulgora: solid fuel from heavy oil, the way test:planet-goals sets it up (recipes, parts and a powered pole given). */
const FULGORA_SETUP = (w: World) => w.lua(`__ai-engineer__ local f = game.forces.player for _, r in pairs({"solid-fuel-from-heavy-oil", "chemical-plant", "offshore-pump", "pipe", "pipe-to-ground", "inserter", "small-electric-pole", "wooden-chest"}) do f.recipes[r].enabled = true end ` +
  `local s = game.surfaces[${JSON.stringify(w.surface)}] local e = storage.engineers[0].entity ` +
  `local q = s.find_non_colliding_position("electric-energy-interface", {e.position.x - 6, e.position.y - 6}, 30, 1, true) ` +
  `local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 ` +
  `local pq = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true) s.create_entity{name = "small-electric-pole", position = pq, force = "player"} ` +
  `for name, n in pairs({["chemical-plant"] = 1, ["offshore-pump"] = 1, pipe = 40, ["pipe-to-ground"] = 20, inserter = 2, ["wooden-chest"] = 2, ["small-electric-pole"] = 50}) do e.insert{name = name, count = n} end rcon.print(1)`);

type Case = { name: string; planet: PlanetName; run: (w: World) => Promise<string> };

const CASES: Case[] = [
  // The stepper on an open pond, a dense lattice of walls round it, and walled solid (nothing fits: the blocker is
  // named, never a hang). Every call timed.
  { name: "planner", planet: "nauvis", run: async (w) => {
    await lua(w, FL + POND + `storage.test_goals = {fake("t1")} rcon.print(1)`);
    const open = await planWith(w, "", "storage.test_goals[1]", "open pond");
    assert.match(open.end, /^END done/, "a layout by the open pond");
    const info = JSON.parse(lastLine(await lua(w, FL + `local g = storage.test_goals[1] local F = g.block.fluid ` +
      `rcon.print(helpers.table_to_json({box = F.box, pipes = #F.pipes, boxes = #g.block.boxes, search = g.fluid_search == nil}))`)));
    console.log("  open pond layout:", JSON.stringify(info));
    assert.equal(info.box, 1, "water goes to box 1 of sulfur's recipe (its first ingredient, the first free input)");
    assert.ok(info.boxes >= 5 && info.search, "a box per part, the search state gone once the block is kept");
    // Dense: a wall on every fifth tile both ways over the land round the pond.
    await lua(w, FL + WALLS("(x % 5 == 0 and y % 5 == 0)", 20, -30, 70, 30) + `storage.test_goals = {fake("t2")} rcon.print(1)`);
    const dense = await planWith(w, "", "storage.test_goals[1]", "dense lattice");
    assert.match(dense.end, /^END done/, "a layout among the lattice");
    // Solid walls over every free tile round the pond: the shore it uses is another lake's, far off.
    await lua(w, FL + WALLS("true", 20, -30, 70, 30) + `storage.test_goals = {fake("t3")} rcon.print(1)`);
    const solid = await planWith(w, "", "storage.test_goals[1]", "walled solid", 400);
    assert.match(solid.end, /^END (done|NO_)/, `ended: ${solid.end}`);
    // Impossible: everything within 400 tiles is reserved by someone else: every ring is read, and it says why.
    await lua(w, FL + `storage.test_goals = {fake("t4")} rcon.print(1)`);
    const none = await planWith(w, "", "storage.test_goals[1]", "everything reserved", 600,
      `function() return {{left_top = {x = o.x - 400, y = o.y - 400}, right_bottom = {x = o.x + 400, y = o.y + 400}}} end`);
    assert.match(none.end, /^END NO_FLUID_SITE/, `blocked, said with a code: ${none.end}`);
    return `open pond, dense lattice, walled solid and an all-reserved map planned a tick at a time (worst ${Math.max(open.worst, dense.worst, solid.worst, none.worst).toFixed(2)} ms over ${open.calls + dense.calls + solid.calls + none.calls} calls)`;
  } },
  // A pipe run to the wrong box of the right machine: not fed, said so (WRONG_PORT), with the boxes empty and after
  // they fill; then the right port and it is fed.
  { name: "wrongbox", planet: "nauvis", run: async (w) => {
    await lua(w, FL + POND + `storage.test_goals = {fake("t1")} rcon.print(1)`);
    await planWith(w, "", "storage.test_goals[1]", "layout");
    // The machine, pump, chest and inserter by script, and pipes from the pump to the port of box 2 (box 1's port tile left empty).
    const built = JSON.parse(lastLine(await lua(w, FL + BUILD_LINE.replace(/for _, p in ipairs\(F.pipes\) do s.create_entity\{name = "pipe", position = p, force = f\} end $/, "") +
      `local c2 = FL.connections("chemical-plant", 2, F.machine.position, F.machine.direction)[1] local T2, T1 = c2.target, F.port ` +
      `local function k(p) return math.floor(p.x) .. "," .. math.floor(p.y) end ` +
      `local function ok(x, y) local kk = x .. "," .. y if kk == k(T1) then return false end if kk == k(T2) then return true end ` +
      `return s.can_place_entity{name = "pipe", position = {x = x + 0.5, y = y + 0.5}, force = f} end ` +
      `local conn = FL.connections("offshore-pump", 1, F.pump.position, F.pump.direction)[1] ` +
      `local path = FL.route(conn.target, T2, ok, {math.floor(T2.x) - 20, math.floor(T2.y) - 20, math.floor(T2.x) + 20, math.floor(T2.y) + 20}, 3000) ` +
      `if not path then rcon.print(helpers.table_to_json({error = "no wrong route"})) return end ` +
      `for _, p in ipairs(path) do s.create_entity{name = "pipe", position = p, force = f} end F.pipes = path F.units = nil ` +
      `rcon.print(helpers.table_to_json({pipes = #path, box = F.box}))`)));
    assert.ok(!built.error, built.error);
    const diag = async () => JSON.parse(lastLine(await lua(w, FL + `local function pipe_seg(e, i) local okc, cs = pcall(e.get_fluid_box_pipe_connections, i) for _, c in ipairs(okc and cs or {}) do if c.target and c.target.valid then local ok, v = pcall(c.target.get_fluid_segment_id, c.target_fluidbox_index) return ok and v or -1 end end return -2 end local g = storage.test_goals[1] local F = g.block.fluid F.verdict = nil F.sweep = nil ` +
      `local code, why = FL.diagnose(rec, g, true) local pump = s.find_entities_filtered{name = "offshore-pump", position = F.pump.position, radius = 1}[1] ` +
      `local m = s.find_entities_filtered{name = "chemical-plant", position = F.machine.position, radius = 1}[1] ` +
      `rcon.print(helpers.table_to_json({code = code, why = why, state = FL.port_state(F, pump, m), water1 = m.get_fluid_count("water"), seg_pump = pipe_seg(pump, 1), seg1 = pipe_seg(m, 1), seg2 = pipe_seg(m, 2)}))`)));
    const empty = await diag();
    console.log("  wrong port, empty:", JSON.stringify(empty));
    assert.equal(empty.code, "WRONG_PORT", `a pipe to the wrong box fails: ${JSON.stringify(empty)}`);
    assert.equal(empty.state, "wrong");
    await w.server.until("the pipes fill with water", 60, async () =>
      (Number(await lua(w, FL + `rcon.print(s.find_entities_filtered{name = "offshore-pump", position = storage.test_goals[1].block.fluid.pump.position, radius = 1}[1].get_fluid_count("water"))`)) > 0) || null, 400);
    const filled = await diag();
    console.log("  wrong port, filled:", JSON.stringify(filled));
    assert.equal(filled.code, "WRONG_PORT", "still the wrong port once the pipes hold water");
    assert.equal(filled.water1, 0, "the machine's box 1 is still empty");
    assert.ok(filled.seg_pump >= 0 && filled.seg_pump !== filled.seg1 && filled.seg_pump === filled.seg2, `by segment ids: box 1 apart from the pump's, box 2 in it (${JSON.stringify(filled)})`);
    // The right pipes: the planned route to box 1's port.
    const fixed = lastLine(await lua(w, FL + `local g = storage.test_goals[1] local F = g.block.fluid for _, p in ipairs(F.pipes) do local e = s.find_entities_filtered{name = "pipe", position = p, radius = 0.4}[1] if e then e.destroy() end end ` +
      `local conn = FL.connections("offshore-pump", 1, F.pump.position, F.pump.direction)[1] local T1 = F.port ` +
      `local function ok(x, y) if x == math.floor(T1.x) and y == math.floor(T1.y) then return true end return s.can_place_entity{name = "pipe", position = {x = x + 0.5, y = y + 0.5}, force = f} end ` +
      `local path = FL.route(conn.target, T1, ok, {math.floor(T1.x) - 20, math.floor(T1.y) - 20, math.floor(T1.x) + 20, math.floor(T1.y) + 20}, 3000) ` +
      `for _, p in ipairs(path) do s.create_entity{name = "pipe", position = p, force = f} end F.pipes = path rcon.print(#path)`));
    assert.ok(Number(fixed) > 0, `the right route: ${fixed}`);
    const right = await diag();
    console.log("  right port:", JSON.stringify(right));
    assert.equal(right.state, "ok", `the planned port is fed: ${JSON.stringify(right)}`);
    assert.ok(right.code !== "WRONG_PORT" && right.code !== "DISCONNECTED", `no port code: ${right.code}`);
    return "a pipe to box 2 of the chemical plant: WRONG_PORT empty and filled; the pipe to box 1: ok";
  } },
  // Save and load in the middle of planning: three goals queued for the turn, the cursors in storage, the same layout
  // as a straight run, and the queue the same after the load.
  { name: "saveload", planet: "nauvis", run: async (w) => {
    await lua(w, FL + POND + `storage.test_goals = {fake("a1"), fake("b1")} rcon.print(1)`);
    const ref = JSON.parse(lastLine(await lua(w, FL + `local g = storage.test_goals[2] local n = 0 for i = 1, 600 do local done = drive(g, 1) n = n + 1 if done then break end end ` +
      `local F = g.block.fluid rcon.print(helpers.table_to_json({n = n, pump = F.pump.position, machine = F.machine.position, dir = F.machine.direction, pipes = #F.pipes}))`)));
    const mid = await lua(w, FL + `local g = storage.test_goals[1] for i = 1, 3 do FL.clock = 1000 + i local b = FL.step(rec, g, home, function() return {} end, C) end ` +
      `rcon.print(g.fluid_search and g.fluid_search.stage or "none")`);
    console.log(`  after 3 steps, stage: ${lastLine(mid)}`);
    assert.ok(/^(shore|pumps|sites)$/.test(lastLine(mid)), `still planning: ${mid}`);
    const q = await lua(w, FL + `storage.outpost_turn = nil local a, b = storage.test_goals[1], fake("c1") FL.clock = 7000 ` +
      `local av = function() return {} end FL.step(rec, a, home, av, C) FL.step(rec, b, home, av, C) FL.step(rec, a, home, av, C) ` +
      `local out = {} for _, x in ipairs(storage.outpost_turn.q) do out[#out + 1] = x[1] end FL.clock = nil rcon.print(#out .. " " .. table.concat(out, ","))`);
    console.log(`  queue before the save: ${lastLine(q)}`);
    assert.match(lastLine(q), /^2 0:c1,0:a1$/, "the one that waited is next");
    const dir = mkdtempSync(join(tmpdir(), "aie-fluids-"));
    const saved = join(dir, "save.zip");
    await w.server.keep(saved);
    await w.server.stop();
    const server2 = await startServer({ save: saved, port: 34660 });
    try {
      const lua2 = async (code: string) => (await server2.rcon.command("/sc " + code)).trim();
      await lua2("rcon.print(1)");
      const after = await lua2(`__ai-engineer__ local out = {} for _, x in ipairs(storage.outpost_turn.q) do out[#out + 1] = x[1] end rcon.print(#out .. " " .. table.concat(out, ","))`);
      console.log(`  queue after the load: ${after}`);
      assert.equal(after, "2 0:c1,0:a1", "the queue survived");
      const done = JSON.parse(lastLine(await lua2(FL + `local g = storage.test_goals[1] local n = 0 local av = function() return {} end ` +
        `for i = 1, 600 do FL.clock = 20000 + i local b = FL.step(rec, g, home, av, C) n = n + 1 if b then g.block = b break end end ` +
        `if not g.block then rcon.print(helpers.table_to_json({n = n, none = true})) return end local F = g.block.fluid ` +
        `rcon.print(helpers.table_to_json({n = n, pump = F.pump.position, machine = F.machine.position, dir = F.machine.direction, pipes = #F.pipes}))`)));
      assert.ok(!done.none, "planned after the load");
      assert.deepEqual([done.pump, done.machine, done.dir, done.pipes], [ref.pump, ref.machine, ref.dir, ref.pipes], "the same layout as a straight run");
    } finally {
      await server2.stop();
      rmSync(dir, { recursive: true, force: true });
    }
    return `planning went on after a save and load to the same layout as a straight run (${ref.n} steps), the turn queue survived`;
  } },
  // A block made before bound parts and per-part boxes existed (no units, no boxes, no sweep): still read, still
  // reserved by its one box, nothing taken for foreign.
  { name: "legacy", planet: "nauvis", run: async (w) => {
    await lua(w, FL + POND + `storage.test_goals = {fake("t1")} rcon.print(1)`);
    await planWith(w, "", "storage.test_goals[1]", "layout");
    const out = JSON.parse(lastLine(await lua(w, FL + BUILD_LINE +
      `b.boxes, F.units, F.verdict, F.sweep = nil, nil, nil, nil g.surface = s.name storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} table.insert(storage.goals[0].list, g) ` +
      `local code, why = FL.diagnose(rec, g) local areas = G.areas_on(s.name) local n = 0 for _, a in ipairs(areas) do if a == b.area then n = n + 1 end end ` +
      `table.remove(storage.goals[0].list) rcon.print(helpers.table_to_json({code = code or "none", why = why or "", state = FL.port_state(F, pump, m), area = n}))`)));
    console.log("  legacy block:", JSON.stringify(out));
    assert.equal(out.state, "ok", "the live port is fine");
    assert.ok(out.code !== "FOREIGN_PART" && out.code !== "MISSING_PART", `nothing foreign or missing: ${out.code} ${out.why}`);
    assert.equal(out.area, 1, "the one box still reserved");
    return "a legacy block (no units, boxes or sweep) is read as before";
  } },
  // Fulgora, end to end: the goal tool with per_second (items a second), the fluid said in units/s, the line built from
  // its parts bound to the goal's own entities, the live port fed, a box per part reserved, the output measured.
  { name: "fulgora", planet: "fulgora", run: async (w) => {
    await FULGORA_SETUP(w);
    const r = (await w.game.tool("goal", { item: "solid-fuel", recipe: "solid-fuel-from-heavy-oil", per_second: 0.2 })) as any;
    assert.ok(r.ok, `goal: ${JSON.stringify(r)}`);
    const d = r.result;
    console.log(`  goal: ${JSON.stringify(d).slice(0, 400)}`);
    assert.equal(d.per_minute, 12, "0.2 items a second is 12 a minute");
    assert.deepEqual([d.fluid?.name, d.fluid?.unit, d.fluid?.requested_per_second], ["heavy-oil", "units/s", 4], `the fluid rate in units/s: ${JSON.stringify(d.fluid)}`);
    const g = await until(w, d.id);
    assert.equal(g.status, "COMPLETE", `COMPLETE, got ${g.status} ${g.reason}`);
    const st = JSON.parse(lastLine(await lua(w, FL + `local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local b = goal.block local F = b.fluid ` +
      `local pump = s.find_entities_filtered{name = F.pump.entity, position = F.pump.position, radius = 1}[1] local m = FL.machine(rec, goal) ` +
      `local units, n = 0, 0 for _, v in pairs(F.units) do n = n + 1 if v ~= 0 then units = units + 1 end end local areas = G.areas_on(s.name) ` +
      `rcon.print(helpers.table_to_json({state = FL.port_state(F, pump, m), bound = n, with_unit = units, parts = 2 + #F.pipes + 2 + (F.pole and 1 or 0) + #(F.line or {}), boxes = #b.boxes, areas = #areas, ` +
      `search = goal.fluid_search == nil, sweeps = F.sweeps_checked or 0, verdict = F.verdict and F.verdict.code or "none", box = F.box}))`)));
    console.log(`  line: ${JSON.stringify(st)}`);
    assert.equal(st.state, "ok", "the live port is fed");
    assert.ok(st.bound === st.parts && st.with_unit === st.bound, `every part is bound to its entity (${st.bound} of ${st.parts}, ${st.with_unit} with a unit number)`);
    assert.ok(st.boxes >= 6 && st.areas >= st.boxes && st.search, `a box per part kept (${st.boxes}) and joined to the reserved areas (${st.areas})`);
    assert.ok(st.sweeps > 0, "the parts were looked at in sweeps");
    return `solid fuel from heavy oil on Fulgora: ${g.reason?.slice(0, 80)}; port ok, ${st.bound} parts bound, ${st.boxes} boxes reserved`;
  } },
];

const planets = (process.env.PLANET || "nauvis,fulgora").split(",").map((p) => p.trim());
const only = process.env.CASE ? process.env.CASE.split(",").map((p) => p.trim()) : null;
const rows: string[] = [];
let failed = 0;
for (const c of CASES.filter((c) => planets.includes(c.planet) && (!only || only.includes(c.name)))) {
  console.log(`\n=== ${c.planet}: ${c.name} ===`);
  const started = Date.now();
  let world: World | null = null;
  try {
    world = await startPlanet(c.planet, { port: 34640 });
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
