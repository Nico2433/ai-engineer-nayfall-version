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

const SIM = (rounds: number) =>
  "local U = mod('util') local S = storage.sim local order = U.engineer_order() " +
  `for k = 1, ${rounds} do S.t = S.t + 30 local t = S.t for _, id in ipairs(U.decision_order()) do if U.decision_turn(id, t) then ` +
  "if U.turn(id .. ':g1', t, U.budget_left(t) >= 4) then U.take(4, t) S.served[id] = (S.served[id] or 0) + 1 local gap = t - (S.last[id] or S.start) if gap > (S.maxgap[id] or 0) then S.maxgap[id] = gap end S.last[id] = t end end end end " +
  "rcon.print(helpers.table_to_json({order = #order, served = S.served, maxgap = S.maxgap}))";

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

    // Two busy surfaces' scans take turns: the scan served last is kept, the next goes first (not always the first key).
    const scans = await json(
      "local B = mod('base_supply') local s2 = game.surfaces['aie-second'] or game.create_surface('aie-second') s2.request_to_generate_chunks({0, 0}, 4) s2.force_generate_chunk_requests() " +
        "B.drop() B.request(game.surfaces[1], game.forces.player, {x = 0, y = 0}) B.request(s2, game.forces.player, {x = 0, y = 0}) local seen, keys = {}, {} " +
        "for k in pairs(storage.base_supply.scans) do keys[#keys + 1] = k end table.sort(keys) " +
        "local u, c = B.UNITS_PER_TICK, B.CELLS_PER_TICK B.UNITS_PER_TICK, B.CELLS_PER_TICK = 1, 1 " +
        "for i = 1, 6 do B.tick() seen[#seen + 1] = storage.base_supply.scan_last end B.UNITS_PER_TICK, B.CELLS_PER_TICK = u, c rcon.print(helpers.table_to_json({keys = keys, seen = seen}))",
    );
    assert.equal(scans.keys.length, 2, `two surfaces asked: ${JSON.stringify(scans)}`);
    assert.deepEqual(scans.seen, [scans.keys[0], scans.keys[1], scans.keys[0], scans.keys[1], scans.keys[0], scans.keys[1]], `with a budget for one scan a tick, the two surfaces' scans alternate: ${JSON.stringify(scans)}`);

    // A scan that has nothing to do doesn't take the turn: the cursor moves only with progress.
    const idle = await json(
      "local B = mod('base_supply') local s1, s2 = game.surfaces[1], game.surfaces['aie-second'] B.drop() B.request(s1, game.forces.player, {x = 0, y = 0}) " +
        "local key1 for k in pairs(storage.base_supply.scans) do key1 = k end local n = 0 " +
        "while n < 3000 do n = n + 1 B.tick() local sc = storage.base_supply.scans[key1] if sc and #sc.queue == 0 and not sc.cur then break end end " +
        "B.request(s2, game.forces.player, {x = 0, y = 0}) storage.base_supply.scan_last = nil local u, c = B.UNITS_PER_TICK, B.CELLS_PER_TICK B.UNITS_PER_TICK, B.CELLS_PER_TICK = 1, 1 B.tick() " +
        "local out = {first_idle = key1, last = storage.base_supply.scan_last} B.UNITS_PER_TICK, B.CELLS_PER_TICK = u, c rcon.print(helpers.table_to_json(out))",
    );
    assert.ok(idle.last && idle.last !== idle.first_idle, `a finished scan never takes the turn from one that works: ${JSON.stringify(idle)}`);

    // A plan belongs to the surface it was made on: a body elsewhere (or none) neither hides it nor puts it on another surface.
    const surfaces = await json(
      "local ap, cells = mod('autopilot'), mod('cells') local a, b = storage.engineers[11], storage.engineers[12] " +
        "local plan = {site = {x = 300, y = 300}, chests = {{x = 307.5, y = 300}, {x = 307.5, y = 312}}, done = true} b.auto.ore_plan = plan " +
        "local out = {} plan.surface = 'aie-second' out.made_elsewhere = #cells.sibling_areas(a, false, ap.H.planned_areas) plan.surface = 'nauvis' out.made_here = #cells.sibling_areas(a, false, ap.H.planned_areas) " +
        "b.entity.teleport({0, 0}, game.surfaces['aie-second']) out.body_elsewhere = #cells.sibling_areas(a, false, ap.H.planned_areas) b.entity.teleport({0, 10}, game.surfaces[1]) b.auto.ore_plan = nil " +
        "local places = {{'steam-engine', {position = {x = 312, y = 298}}}} b.auto.ore_plan = {site = {x = 295, y = 295}, chests = {{x = 302.5, y = 295}, {x = 302.5, y = 307}}, done = true, surface = 'nauvis'} out.clash = ap.footprint_clash(a, places) or '' " +
        "b.auto.ore_plan = nil out.free = ap.footprint_clash(a, {{'steam-engine', {position = {x = 900, y = 900}}}}) or '' rcon.print(helpers.table_to_json(out))",
    );
    assert.deepEqual([surfaces.made_elsewhere, surfaces.made_here > 0, surfaces.body_elsewhere > 0], [0, true, true], `claims follow the plan's own surface: ${JSON.stringify(surfaces)}`);
    assert.match(surfaces.clash, /another plan's or goal's ground/, "a plant footprint over another plan is refused whole");
    assert.equal(surfaces.free, "", "and one clear of every claim is not");
    // A plan from an older save has no surface: it is the one its engineer's body stands on, until migration (or the next plan) tags it.
    const untagged = await json(
      "local ap, cells, E = mod('autopilot'), mod('cells'), mod('engineer') local a, b = storage.engineers[11], storage.engineers[12] " +
        "b.auto.ore_plan = {site = {x = 300, y = 300}, chests = {{x = 307.5, y = 300}, {x = 307.5, y = 312}}, done = true} local out = {} " +
        "out.here = #cells.sibling_areas(a, false, ap.H.planned_areas) b.entity.teleport({0, 0}, game.surfaces['aie-second']) out.moved = #cells.sibling_areas(a, false, ap.H.planned_areas) " +
        "E.tag_plans() out.tag = b.auto.ore_plan.surface b.entity.teleport({0, 10}, game.surfaces[1]) out.back = #cells.sibling_areas(a, false, ap.H.planned_areas) b.auto.ore_plan = nil rcon.print(helpers.table_to_json(out))",
    );
    assert.deepEqual([untagged.here > 0, untagged.moved, untagged.tag, untagged.back], [true, 0, "aie-second", 0], `an untagged plan follows its body until migration tags it: ${JSON.stringify(untagged)}`);

    // With using the base off, a sibling's private chest isn't collected from (selection and right before taking); one nobody owns is.
    await lua("settings.global['ai-engineer-use-force-production'] = {value = false} rcon.print('ok')");
    const privacy = await json(
      "storage.test_furnace.destroy() local s = game.surfaces[1] local c = s.create_entity{name = 'wooden-chest', position = {80, 80}, force = 'player'} c.insert{name = 'iron-plate', count = 50} " +
        "local a, b = storage.engineers[11], storage.engineers[12] b.built = b.built or {} b.built[c.unit_number] = c a.entity.teleport({82, 80}) a.entity.clear_items_inside() local J = mod('jobs') " +
        "local ok1, err = pcall(J.start, a, 'collect', {item = 'iron-plate', count = 10}) local out = {sibling = ok1, why = ok1 and '' or (type(err) == 'table' and err.message or tostring(err))} J.cancel(a) " +
        "b.built[c.unit_number] = nil local ok2 = pcall(J.start, a, 'collect', {item = 'iron-plate', count = 10}) out.nobody = ok2 J.cancel(a) c.destroy() rcon.print(helpers.table_to_json(out))",
    );
    assert.equal(privacy.sibling, false, `a sibling's chest isn't collected from: ${JSON.stringify(privacy)}`);
    assert.match(privacy.why, /Nothing nearby has or makes iron-plate/);
    assert.equal(privacy.nobody, true, "the same chest with no owner is");

    // Claims are reciprocal and belong to the plan, not the body. Engineer #12 published an ore plan (its future bus corridor
    // included) and holds a goal; #11's plans keep out of all of it, and a plan of #11's whose only overlap is a corridor is refused.
    const claims = await json(
      "local ap, cells, bus = mod('autopilot'), mod('cells'), mod('bus') local a, b = storage.engineers[11], storage.engineers[12] " +
        "local plan = {site = {x = 300, y = 300}, chests = {{x = 307.5, y = 300}, {x = 307.5, y = 312}}, done = true} b.auto = b.auto or {} b.auto.ore_plan = plan " +
        "local out = {with = #cells.sibling_areas(a, false, ap.H.planned_areas), without = #cells.sibling_areas(a, true, ap.H.planned_areas), claims = #ap.claims(a)} " +
        "local mine = {site = {x = 500, y = 500}, chests = {{x = 507.5, y = 500}, {x = 507.5, y = 512}}, box = {left_top = {x = 500, y = 500}, right_bottom = {x = 506, y = 512}}, places = {}, done = true} " +
        "local c2 = bus.area(bus.geometry(mine, true)) out.before = tostring(ap.lines_clash(a, {plan = mine})) " +
        "table.insert(storage.goals[12].list, {id = 'g99', item = 'race', surface = 'nauvis', status = 'PAUSED', origin = 'PLAYER', block = {area = {left_top = {x = c2.right_bottom.x - 3, y = c2.left_top.y + 2}, right_bottom = {x = c2.right_bottom.x - 1, y = c2.left_top.y + 4}}}}) " +
        "out.corridor_only = tostring(ap.lines_clash(a, {plan = mine})) table.remove(storage.goals[12].list) rcon.print(helpers.table_to_json(out))",
    );
    assert.ok(claims.with >= 1 && claims.without === claims.with, `one engineer's own column on its own bus never takes away another's bus: ${JSON.stringify(claims)}`);
    assert.equal(claims.before, "nil", "a plan with no claim over it fits");
    assert.match(claims.corridor_only, /main bus/, "a plan whose only overlap is its future bus corridor over another's claim is refused");
    // A dead engineer's plan goes on reserving (its body is gone, its plan's surface is kept), and after a respawn too.
    const reserve = () =>
      json(
        "local ap, cells = mod('autopilot'), mod('cells') local a, b = storage.engineers[11], storage.engineers[12] " +
          "local plan = {site = {x = 300, y = 300}, chests = {{x = 307.5, y = 300}, {x = 307.5, y = 312}}, box = {left_top = {x = 300, y = 300}, right_bottom = {x = 306, y = 312}}, places = {}, done = true} " +
          "b.auto.ore_plan = {site = plan.site, chests = plan.chests, done = true, box = plan.box} " +
          "rcon.print(helpers.table_to_json({valid = b.entity.valid, areas = #cells.sibling_areas(a, false, ap.H.planned_areas), clash = tostring(ap.lines_clash(a, {plan = plan}))}))",
      );
    assert.equal((await reserve()).valid, true);
    await lua("storage.engineers[12].entity.die() rcon.print('ok')");
    const dead = await reserve();
    assert.equal(dead.valid, false, "#12 is dead");
    assert.ok(dead.areas >= 1, "its plan still reserves with no body");
    assert.match(dead.clash, /smelting area goes/, "a competing publish clashes with a dead engineer's plan");
    await lua("mod('engineer').respawn({index = 7, force = game.forces.player, color = {1, 1, 1}, name = 'Seven'}, storage.engineers[12]) rcon.print('ok')");
    const back = await reserve();
    assert.deepEqual([back.valid, back.areas >= 1], [true, true], "and after the respawn");
    assert.match(back.clash, /smelting area goes/);
    await lua("storage.engineers[12].auto.ore_plan = nil rcon.print('ok')");

    // Simultaneous held-order surveys: one a tick across engineers (the shared budget), measured in real tick time.
    const survey = await lua(
      "local ap = mod('autopilot') local recs = {storage.engineers[11], storage.engineers[12], storage.engineers[13]} local ss = {} " +
        "for i, r in ipairs(recs) do r.job = {kind = 'insert'} r.crafting = false ss[i] = ap.H.state(r) ss[i].order_check = 0 end storage.tick_budget = nil storage.outpost_turn = nil " +
        "local p = helpers.create_profiler() for i, r in ipairs(recs) do ap.fuel_order(r, ss[i]) end p.stop() local n = 0 for i = 1, 3 do if ss[i].order_check > 0 then n = n + 1 end end " +
        "for _, r in ipairs(recs) do r.job = nil r.held_order = nil end rcon.print({'', n, ' surveys, ', p})",
    );
    console.log("held-order surveys in one tick:", survey.trim());
    assert.match(survey.trim(), /^1 surveys/, "three engineers with an order each: one survey this tick");
    const surveyMs = Number(survey.match(/Duration: ([\d.]+)ms/)?.[1]);
    assert.ok(surveyMs < 10, `the whole tick of three engineers' order checks took ${surveyMs} ms`);

    // Starvation: twelve ready engineers, the production cadence (a decision every 30 ticks, in turn): every planner waiting for its turn
    // is served again and again, none gives up its place.
    await lua("for i = 1, 9 do storage.engineers[100 + i] = {id = 100 + i, owner = 7} end storage.engineer_order = nil storage.outpost_turn = nil storage.decision_turn = nil storage.tick_budget = nil storage.sim = {t = 200000, start = 200000, served = {}, last = {}, maxgap = {}} rcon.print('ok')");
    const first = await json(SIM(60));
    assert.equal(first.order, 12);
    const counts1 = Object.values<number>(first.served);
    assert.equal(counts1.length, 12, "every engineer's planner was served");
    assert.ok(Math.min(...counts1) >= 4, `each of twelve is served every round, not starved: ${JSON.stringify(first.served)}`);
    assert.ok(Math.max(...Object.values<number>(first.maxgap)) <= 30 * 12 * 2, `no engineer waits more than two rounds between turns: ${JSON.stringify(first.maxgap)}`);
    await lua("for i = 1, 9 do storage.engineers[100 + i] = nil end storage.engineer_order = nil rcon.print('ok')");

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
    await lua("local U = mod('util') storage.outpost_turn = nil U.turn('11:g1', game.tick, false) U.turn('12:g1', game.tick, false) U.decision_turn(12) game.tick_paused = true rcon.print('ok')");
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
      // The planners' turns after the reload: twelve engineers again, the same cadence, every one still served.
      await l2("for i = 1, 9 do storage.engineers[100 + i] = {id = 100 + i, owner = 7} end storage.engineer_order = nil storage.outpost_turn = nil rcon.print('ok')");
      const second = JSON.parse(await l2(SIM(60)));
      assert.ok(Object.values<number>(second.served).length === 12 && Object.entries<number>(second.served).every(([id, n]) => n >= (first.served[id] ?? 0) + 4), `after the reload every planner goes on being served: ${JSON.stringify([first.served, second.served])}`);
      await l2("for i = 1, 9 do storage.engineers[100 + i] = nil end storage.engineer_order = nil rcon.print('ok')");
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
