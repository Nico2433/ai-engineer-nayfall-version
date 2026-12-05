// Several engineers of one owner in one base (docs/plans/multi-engineer.md, step 3). Owner 7 has three: #11 (the one its app
// drives), #12 and #13, made by test_engineer; the siblings are driven through the mod's own Lua (tools.run), as the app will.
//  - the same local goal id g1 in two ledgers: separate goals, outputs, owned buildings, no area on top of the other's;
//  - stopping one leaves the other running;
//  - a force's production isn't credited twice to two engineers asking for it;
//  - ids are ordered (util.engineer_order), the decision turn and the planning turn/budget rotate fairly and stay inside
//    the tick's budget, the state in storage;
//  - a save in the middle of it (a turn queue and a decision turn pending) loads to the same, and both engineers go on.
import { strict as assert } from "node:assert";
import { rmSync } from "node:fs";
import { join } from "node:path";
import { ROOT, startServer } from "./factorio";
import { Game } from "../app/src/game";

const save = join(ROOT, ".local", "multi-save.zip");
const MOD =
  "__ai-engineer__ local function mod(n) for k, v in pairs(package.loaded) do if type(k) == 'string' and (k:find('scripts/' .. n, 1, true) or k:find('scripts.' .. n, 1, true)) then return v end end end " +
  "local function run(id, name, args) local ok, r = pcall(mod('tools').run, id, name, args) if ok then return {ok = true, result = r} end return {ok = false, error = type(r) == 'table' and r.message or tostring(r)} end ";

const FLAT =
  "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-160,-160},{160,160}}}) do e.destroy() end " +
  "local t={} for x=-160,159 do for y=-160,159 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) " +
  "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end " +
  "local eei=s.create_entity{name='electric-energy-interface',position={-12,-12},force='player'} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 " +
  "s.create_entity{name='small-electric-pole',position={-10.5,-10.5},force='player'} " +
  "local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end " +
  "f.chart(s,{{-96,-96},{96,96}}) rcon.print('ready')";

async function main() {
  const server = await startServer({ port: 34490 });
  const lua = (code: string) => server.rcon.command("/sc " + MOD + code);
  const json = async (code: string) => JSON.parse(await lua(code));
  const app = new Game(server.rcon, "multi");
  try {
    await server.rcon.command("/sc rcon.print(1)");
    await server.rcon.command("/sc " + FLAT);
    assert.equal(JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op: "test_pair", app: "multi", owner: 7 }))).ok, true);
    const e11 = await app.testEngineer(7, 11, "First", { x: 0, y: 0 });
    const e12 = await app.testEngineer(7, 12, "Second", { x: 0, y: 10 });
    const e13 = await app.testEngineer(7, 13, "Third", { x: 0, y: 20 });
    assert.deepEqual([e11, e12, e13].map((e) => [e.id, e.owner, e.number]), [[11, 7, 1], [12, 7, 2], [13, 7, 3]], "one owner, three engineers, numbered #1-#3");
    assert.deepEqual(await json("rcon.print(helpers.table_to_json({owned = mod('engineer').owned(7), order = mod('util').engineer_order(), first = mod('engineer').id_of(7)}))"), { owned: [11, 12, 13], order: [11, 12, 13], first: 11 });
    await lua("for _, r in pairs(storage.engineers) do r.entity.insert{name='iron-plate',count=600} r.entity.insert{name='copper-plate',count=600} r.entity.insert{name='wood',count=40} end rcon.print('ok')");

    // The same local goal id in two ledgers, one asked through the app (engineer #11), one by the sibling.
    const g1 = (await app.tool("goal", { item: "electronic-circuit", per_minute: 15 })) as any;
    assert.ok(g1.ok, JSON.stringify(g1));
    const g2 = await json("rcon.print(helpers.table_to_json(run(12, 'goal', {item = 'iron-gear-wheel', per_minute = 12})))");
    assert.ok(g2.ok, JSON.stringify(g2));
    assert.deepEqual(await json("rcon.print(helpers.table_to_json({a = storage.goals[11].list[1].id .. storage.goals[11].list[1].item, b = storage.goals[12].list[1].id .. storage.goals[12].list[1].item, c = storage.goals[13] and #storage.goals[13].list or 0}))"), { a: "g1electronic-circuit", b: "g1iron-gear-wheel", c: 0 }, "two ledgers, the same g1");

    // Both build, side by side, near the same power.
    await lua("game.speed = 4 rcon.print('ok')");
    const built = await server.until("both goals to place their blocks", 420, async () => {
      const r = await json("local o = {} for _, id in ipairs({11, 12}) do local g = storage.goals[id].list[1] o[tostring(id)] = {block = g.block ~= nil, status = g.status} end rcon.print(helpers.table_to_json(o))");
      return r["11"].block && r["12"].block ? r : false;
    });
    console.log("goals:", JSON.stringify(built));
    const geometry = await json(
      "local G = mod('goals') local out = {boxes = {}, built = {}} for _, id in ipairs({11, 12}) do out.boxes[tostring(id)] = G.areas(id) end " +
        "for _, id in ipairs({11, 12}) do local mine = {} for u in pairs(storage.engineers[id].built or {}) do mine[#mine + 1] = u end table.sort(mine) out.built[tostring(id)] = mine end rcon.print(helpers.table_to_json(out))",
    );
    const overlap = (a: any, b: any) => a.left_top.x < b.right_bottom.x && b.left_top.x < a.right_bottom.x && a.left_top.y < b.right_bottom.y && b.left_top.y < a.right_bottom.y;
    for (const a of geometry.boxes["11"]) for (const b of geometry.boxes["12"]) assert.ok(!overlap(a, b), `the two goals' areas never overlap: ${JSON.stringify([a, b])}`);
    assert.ok(geometry.boxes["11"].length > 0 && geometry.boxes["12"].length > 0, "each goal has an area of its own");
    const list = (x: unknown) => (Array.isArray(x) ? (x as number[]) : []);
    const shared = list(geometry.built["11"]).filter((u) => list(geometry.built["12"]).includes(u));
    assert.deepEqual(shared, [], "no building is both engineers' own");
    await server.until("both goals to run", 420, async () => {
      const r = await json("local o = {} for _, id in ipairs({11, 12}) do o[#o + 1] = storage.goals[id].list[1].status end rcon.print(helpers.table_to_json(o))");
      return r.every((s: string) => s === "COMPLETE") ? r : false;
    });
    // Own outputs: each goal's output chest holds its own product (circuits for #11's goal, gears for #12's).
    const outputs = await json(
      "local o = {} for _, id in ipairs({11, 12}) do local g = storage.goals[id].list[1] local s = game.surfaces[1] local total = {} " +
        "for _, op in ipairs(g.block.outputs or {}) do local c = op.chest and s.find_entities_filtered{position = op.chest, radius = 0.6, type = 'container'}[1] " +
        "if c then for _, st in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do total[st.name] = (total[st.name] or 0) + st.count end end end o[tostring(id)] = total end rcon.print(helpers.table_to_json(o))",
    );
    console.log("outputs:", JSON.stringify(outputs));
    assert.ok(!("iron-gear-wheel" in outputs["11"]) && !("electronic-circuit" in outputs["12"]), "no goal's chest holds the other's product");

    // Task queues are theirs: each runs its own tasks in order, the app of #11 hears only #11's, and pausing #12's queue leaves #11's.
    const queued = await json(
      "local o = {} o.a = run(11, 'queue', {action = 'add', tool = 'walk_to', args = {x = 20, y = 0}, title = 'a-walk'}) " +
        "o.b = run(12, 'queue', {action = 'add', tool = 'walk_to', args = {x = -20, y = 0}, title = 'b-walk'}) " +
        "o.c = run(12, 'queue', {action = 'add', tool = 'walk_to', args = {x = -30, y = 0}, title = 'b-walk-2'}) rcon.print(helpers.table_to_json(o))",
    );
    assert.ok(queued.a.ok && queued.b.ok && queued.c.ok, JSON.stringify(queued));
    await server.until("both queues to run out", 120, async () => {
      const r = await json("local o = {} for _, id in ipairs({11, 12}) do local n = 0 for _, t in ipairs(storage.tasks[id].list) do if t.status ~= 'done' then n = n + 1 end end o[#o + 1] = n end rcon.print(helpers.table_to_json(o))");
      return r[0] === 0 && r[1] === 0;
    });
    const titles = JSON.parse(await json("local o = {} for _, id in ipairs({11, 12}) do local l = {} for _, t in ipairs(storage.tasks[id].list) do l[#l + 1] = t.id .. ':' .. t.title end o[tostring(id)] = l end rcon.print(helpers.table_to_json(o))").then((x) => JSON.stringify(x)));
    assert.deepEqual(titles, { "11": ["1:a-walk"], "12": ["1:b-walk", "2:b-walk-2"] }, "task ids are each queue's own");
    const told = ((await app.poll(0)) as any).items.filter((i: any) => i.kind === "task_done").map((i: any) => i.data.title);
    assert.deepEqual(told, ["a-walk"], "the app hears its own engineer's tasks only");
    await json("rcon.print(helpers.table_to_json(run(12, 'queue', {action = 'pause'})))");
    const paused = await json("local o = {a = run(11, 'queue', {action = 'add', tool = 'walk_to', args = {x = 10, y = 0}, title = 'a-again'}), b = run(12, 'queue', {action = 'add', tool = 'walk_to', args = {x = -10, y = 0}, title = 'b-again'})} rcon.print(helpers.table_to_json(o))");
    assert.ok(paused.a.ok && paused.b.ok);
    await server.until("#11's second task", 60, async () => (await json("rcon.print(helpers.table_to_json({storage.tasks[11].list[2].status}))"))[0] === "done");
    assert.deepEqual(await json("rcon.print(helpers.table_to_json({storage.tasks[12].list[3].status, storage.tasks[12].paused == true}))"), ["queued", true], "#12's paused queue holds its task while #11's ran");
    await json("rcon.print(helpers.table_to_json(run(12, 'queue', {action = 'resume'})))");
    await server.until("#12's task after resuming", 60, async () => (await json("rcon.print(helpers.table_to_json({storage.tasks[12].list[3].status}))"))[0] === "done");

    // Stopping one leaves the other running.
    await lua("game.speed = 1 rcon.print('ok')");
    const walks = await json("rcon.print(helpers.table_to_json({a = run(11, 'walk_to', {x = 140, y = 0}), b = run(12, 'walk_to', {x = -140, y = 0})}))");
    assert.ok(walks.a.ok && walks.b.ok, JSON.stringify(walks));
    // (What the owner's "stop" does for one engineer: its job, its goals; the tool alone only ends the job.)
    await json("local r = run(12, 'stop', {}) mod('goals').pause_all(storage.engineers[12]) rcon.print(helpers.table_to_json(r))");
    assert.deepEqual(await json("rcon.print(helpers.table_to_json({a = storage.engineers[11].job ~= nil, b = storage.engineers[12].job ~= nil, ga = storage.goals[11].list[1].status, gb = storage.goals[12].list[1].status}))"), { a: true, b: false, ga: "COMPLETE", gb: "PAUSED" }, "#12 stopped (job gone, goals paused), #11 walks on with its goal untouched");

    // Use the base: two engineers asking the same furnace's plates are not both credited the same ones.
    await lua("settings.global['ai-engineer-use-force-production'] = {value = true} rcon.print('ok')");
    await lua(
      "local s = game.surfaces[1] local f = s.create_entity{name = 'stone-furnace', position = {60, 60}, force = 'player'} " +
        "f.get_output_inventory().insert{name = 'iron-plate', count = 30} storage.test_furnace = f for _, id in ipairs({11, 12}) do local e = storage.engineers[id].entity e.teleport({62, 60}) end rcon.print('ok')",
    );
    const credit = await server.until("the force's production to be scanned", 120, async () => {
      const r = await json(
        "local B = mod('base_supply') local a, b = storage.engineers[11], storage.engineers[12] local sa, wa = B.find(a, 'iron-plate', 'normal', 25, {}) local sb, wb = B.find(b, 'iron-plate', 'normal', 25, {}) " +
          "if not (sa and sb) then rcon.print(helpers.table_to_json({wait = tostring(wa) .. tostring(wb)})) return end " +
          "local ta, tb = B.withdraw(a, sa, 'iron-plate', 'normal', 25), B.withdraw(b, sb, 'iron-plate', 'normal', 25) " +
          "rcon.print(helpers.table_to_json({a = ta and ta.taken or 0, b = tb and tb.taken or 0, left = storage.test_furnace.get_output_inventory().get_item_count('iron-plate')}))",
      );
      return r.wait ? false : r;
    });
    console.log("force's plates:", JSON.stringify(credit));
    assert.ok(credit.a + credit.b <= 29, `the 30 plates (one stays as the floor) aren't credited twice: ${JSON.stringify(credit)}`);
    assert.equal(credit.a + credit.b + credit.left, 30, "what was taken and what is left are the 30 there were");
    assert.equal(credit.a, 25, "the first took its 25");

    // Ordered ids, rotating decision turns and a shared tick budget (a made-up clock: nothing waits for real time).
    const sim = await json(
      "local U = mod('util') storage.decision_turn = nil storage.outpost_turn = nil storage.tick_budget = nil local served, seq, lines, worst = {}, {}, {}, 0 " +
        "for k = 1, 60 do local t = 100000 + k * 30 for _, id in ipairs(U.decision_order()) do if U.decision_turn(id, t) then seq[#seq + 1] = id served[id] = (served[id] or 0) + 1 end end " +
        "for _, id in ipairs(U.engineer_order()) do if U.turn(id .. ':lines', t, U.budget_left(t) >= 16) then U.take(16, t) lines[id] = (lines[id] or 0) + 1 end end " +
        "for _, id in ipairs(U.engineer_order()) do U.take(4, t) end worst = math.max(worst, U.TICK_UNITS - U.budget_left(t)) end " +
        "local first = {} for i = 1, 6 do first[i] = seq[i] end rcon.print(helpers.table_to_json({served = served, first = first, lines = lines, worst = worst}))",
    );
    assert.deepEqual(sim.first, [11, 12, 13, 11, 12, 13], "decision turns rotate in id order");
    assert.deepEqual(sim.served, { "11": 20, "12": 20, "13": 20 }, "each engineer decides as often as the others");
    const counts = Object.values<number>(sim.lines);
    assert.ok(counts.length === 3 && Math.max(...counts) - Math.min(...counts) <= 1, `planning turns are shared evenly: ${JSON.stringify(sim.lines)}`);
    assert.ok(sim.worst <= 24, `no tick spends more than the shared budget: ${sim.worst}`);

    // A save in the middle: a pending planning turn queue and a decision turn load to the same, and both engineers go on.
    await lua("local U = mod('util') U.turn('11:g1', game.tick, false) U.turn('12:g1', game.tick, false) U.decision_turn(12) game.tick_paused = true rcon.print('ok')");
    const pending = await json("rcon.print(helpers.table_to_json({q = storage.outpost_turn.q, d = storage.decision_turn, a = storage.engineers[11].job ~= nil}))");
    assert.equal(pending.q.length, 2);
    await server.keep(save);
    await server.stop();
    const again = await startServer({ port: 34492, save });
    try {
      const l2 = (code: string) => again.rcon.command("/sc " + MOD + code);
      await again.rcon.command("/sc rcon.print(1)");
      await l2("game.tick_paused = true rcon.print('ok')");
      const loaded = JSON.parse(await l2("rcon.print(helpers.table_to_json({q = storage.outpost_turn.q, d = storage.decision_turn, a = storage.engineers[11].job ~= nil}))"));
      assert.deepEqual(loaded, pending, "the turn queue, the decision turn and the jobs survive the save");
      assert.deepEqual(JSON.parse(await l2("rcon.print(helpers.table_to_json(mod('util').engineer_order()))")), [11, 12, 13]);
      await l2("game.tick_paused = false game.speed = 4 rcon.print('ok')");
      await again.until("#11's walk to end", 120, async () => (await l2("rcon.print(storage.engineers[11].job == nil)")).trim() === "true");
      assert.equal(JSON.parse(await l2("rcon.print(helpers.table_to_json({a = storage.goals[11].list[1].status, b = storage.goals[12].list[1].status}))")).b, "PAUSED", "#12 stays stopped across the save, #11 finished its own walk");
    } finally {
      await again.stop();
    }
    console.log("Multi-engineer test passed.");
  } finally {
    try {
      await server.stop();
    } catch {}
  }
}

try {
  await main();
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  rmSync(save, { force: true });
}
