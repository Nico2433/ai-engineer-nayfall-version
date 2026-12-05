// Engineer ids are not owner indices. Two owners (player indices 3 and 7) whose engineers carry the swapped ids (owner 3's
// engineer is #7, owner 7's is #3), so any place that mixes an owner up with an id sends something to the wrong app:
// events, task queues, goal ledgers, pings, models, chat, death, the AI's turns. Then a configuration change on a save with
// those records changes nothing, and ids stay monotonic (docs/plans/multi-engineer.md, step 2).
import { strict as assert } from "node:assert";
import { rmSync } from "node:fs";
import { join } from "node:path";
import { ROOT, startServer } from "./factorio";
import { Game } from "../app/src/game";

const save = join(ROOT, ".local", "ids-save.zip");
const MOD = oneLine([
  "__ai-engineer__ local function mod(n) for k, v in pairs(package.loaded) do if type(k) == 'string' and (k:find('scripts/' .. n, 1, true) or k:find('scripts.' .. n, 1, true)) then return v end end end",
]);
function oneLine(lines: string[]) {
  return lines.join(" ");
}

async function main() {
  let json2: () => Promise<unknown> = async () => null;
  const server = await startServer({ port: 34486 });
  const lua = (code: string) => server.rcon.command("/sc " + code);
  const raw = async (app: string, op: string, payload: Record<string, unknown> = {}) => JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op, app, ...payload })));
  const a = new Game(server.rcon, "ids-a");
  const b = new Game(server.rcon, "ids-b");
  json2 = async () =>
    JSON.parse(await lua(MOD + " local o = {} for id, r in pairs(storage.engineers) do o[tostring(id)] = {job = r.job ~= nil, pings = #(storage.pings[id] or {}), turn = (storage.ai_turn or {})[id]} end rcon.print(helpers.table_to_json(o))"));
  const events = { a: [] as any[], b: [] as any[] };
  const cursor = { a: 0, b: 0 };
  const drain = async () => {
    for (const [name, game] of [["a", a], ["b", b]] as const) {
      const p = (await game.poll(cursor[name])) as any;
      for (const item of p.items ?? []) {
        cursor[name] = Math.max(cursor[name], item.id);
        events[name].push(item);
      }
    }
  };
  try {
    await lua("rcon.print(1)");
    await lua(
      "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-120,-120},{120,120}}}) do e.destroy() end " +
        "local t={} for x=-120,119 do for y=-120,119 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) " +
        "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end " +
        "local eei=s.create_entity{name='electric-energy-interface',position={-12,-12},force='player'} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 " +
        "s.create_entity{name='small-electric-pole',position={-10.5,-10.5},force='player'} " +
        "local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end rcon.print('ok')",
    );
    assert.equal((await raw("ids-a", "test_pair", { owner: 3 })).ok, true);
    assert.equal((await raw("ids-b", "test_pair", { owner: 7 })).ok, true);
    const ea = await a.testEngineer(3, 7, "Engineer of 3", { x: 0, y: 0 });
    const eb = await b.testEngineer(7, 3, "Engineer of 7", { x: 30, y: 30 });
    assert.deepEqual([ea.id, ea.owner, eb.id, eb.owner], [7, 3, 3, 7], "records carry their own id and owner");
    assert.equal((await raw("ids-a", "test_engineer", { owner: 3, id: 7 })).ok, false, "an id is not given twice, not even to its own owner");
    assert.equal((await raw("ids-a", "test_engineer", { owner: 4, id: 7 })).ok, false, "an id is not given twice");
    const keys = JSON.parse(await lua(MOD + " local o = {} for k, r in pairs(storage.engineers) do o[#o + 1] = {key = k, id = r.id, owner = r.owner, number = r.number} end table.sort(o, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))"));
    assert.deepEqual(keys, [{ key: 3, id: 3, owner: 7, number: 1 }, { key: 7, id: 7, owner: 3, number: 1 }], "storage.engineers[id], numbers #1");
    await lua(MOD + " for _, r in pairs(storage.engineers) do r.entity.insert{name='iron-plate',count=600} r.entity.insert{name='copper-plate',count=600} r.entity.insert{name='wood',count=40} end rcon.print('ok')");

    // Who is who, by app.
    const pa = (await a.poll(0)) as any;
    const pb = (await b.poll(0)) as any;
    assert.deepEqual([pa.name, pb.name, pa.alive, pb.alive], ["Engineer of 3", "Engineer of 7", true, true]);
    const hello = [await a.hello(), await b.hello()];
    assert.ok(hello.every((h) => h.paired), "both paired");
    const obs = async (g: Game) => ((await g.tool("observe", { radius: 8 })) as any).result.engineer.position as { x: number; y: number };
    const [oa, ob] = [await obs(a), await obs(b)];
    assert.ok(Math.hypot(oa.x - ea.position.x, oa.y - ea.position.y) < 3, "A observes the engineer of owner 3 (#7)");
    assert.ok(Math.hypot(ob.x - eb.position.x, ob.y - eb.position.y) < 3, "B observes the engineer of owner 7 (#3)");

    // Events go by engineer: an event of #7 is app A's (owner 3), one of #3 app B's, never by confusing 7 with the owner 7.
    await lua(MOD + " local U = mod('util') U.emit(7, 'reminder', {note = 'for-id-7'}) U.emit(3, 'reminder', {note = 'for-id-3'}) rcon.print('ok')");
    await drain();
    const notes = (who: "a" | "b") => events[who].filter((e) => e.kind === "reminder").map((e) => e.data.note);
    assert.deepEqual(notes("a"), ["for-id-7"], "A's reminder");
    assert.deepEqual(notes("b"), ["for-id-3"], "B's reminder");

    // Task queues and goal ledgers sit under the engineer's id.
    for (const [game, x, title] of [[a, 20, "a-walk"], [b, 50, "b-walk"]] as const) {
      const q = (await game.tool("queue", { tool: "walk_to", args: { x, y: x === 20 ? 0 : 30 }, title })) as any;
      assert.ok(q.ok, JSON.stringify(q));
    }
    const ga = (await a.tool("goal", { item: "electronic-circuit", per_minute: 15 })) as any;
    const gb = (await b.tool("goal", { item: "iron-gear-wheel", per_minute: 12 })) as any;
    assert.ok(ga.ok && gb.ok, JSON.stringify([ga, gb]));
    const held = JSON.parse(await lua(MOD + " rcon.print(helpers.table_to_json({t7 = storage.tasks[7].list[1].title, t3 = storage.tasks[3].list[1].title, g7 = storage.goals[7].list[1].item, g3 = storage.goals[3].list[1].item, none = (storage.goals[0] or storage.tasks[0] or storage.tasks[1]) ~= nil}))"));
    assert.deepEqual(held, { t7: "a-walk", t3: "b-walk", g7: "electronic-circuit", g3: "iron-gear-wheel", none: false }, "ledgers and queues under the engineer's id");
    await server.until("both queues to finish", 90, async () => (await drain(), ["a", "b"].every((w) => events[w as "a"].some((e) => e.kind === "queue_done"))));
    assert.deepEqual(events.a.filter((e) => e.kind === "task_done").map((e) => e.data.title), ["a-walk"]);
    assert.deepEqual(events.b.filter((e) => e.kind === "task_done").map((e) => e.data.title), ["b-walk"]);
    const status = async (g: Game) => ((await g.tool("goal", { action: "status", id: "g1" })) as any).result;
    assert.equal((await status(a)).item, "electronic-circuit", "A's g1");
    assert.equal((await status(b)).item, "iron-gear-wheel", "B's g1 (the same local id, another ledger)");
    await server.until("each engineer to work on its own goal", 240, async () => {
      const r = JSON.parse(await lua(MOD + " local o = {} for id, r in pairs(storage.engineers) do o[tostring(id)] = tostring(r.job and r.job.auto and r.job.auto.goal_id) end rcon.print(helpers.table_to_json(o))"));
      return r["7"] === "g1" && r["3"] === "g1";
    });
    const built = JSON.parse(await lua(MOD + " local o = {} for id, r in pairs(storage.engineers) do local g = storage.goals[id].list[1] o[tostring(id)] = g.item end rcon.print(helpers.table_to_json(o))"));
    assert.deepEqual(built, { "7": "electronic-circuit", "3": "iron-gear-wheel" });

    // Pings: kept for an engineer by id, listed by its own app only.
    await lua(MOD + " local K = mod('marks') local who = {index = 3, name = 'Three', force = game.forces.player, surface = game.surfaces[1]} K.record(who, '[gps=5,5]', 7) rcon.print('ok')");
    const marksA = ((await a.tool("marks", {})) as any).result;
    const marksB = ((await b.tool("marks", {})) as any).result;
    assert.deepEqual((marksA.pings ?? []).map((p: any) => p.by), ["Three"], "A has the ping its owner sent to it");
    assert.equal(marksB.pings, undefined, "B has none");

    // Models by app; the AI's turn by engineer (B's poll saying it is thinking doesn't touch A's).
    assert.ok((await b.models({ catalog: [{ name: "gpt", label: "GPT" }, { name: "mini", label: "Mini" }], default: "gpt" })).ok);
    assert.match(String((await raw("ids-b", "test_model", { as: 7, name: "mini" })).answer), /switching to Mini/i);
    assert.equal((await a.roster()).engineers![0]!.model_request, undefined, "A's roster has no model request");
    const turns = async () => JSON.parse(await lua(MOD + " rcon.print(helpers.table_to_json({a = storage.ai_turn[7] or -1, b = storage.ai_turn[3] or -1, tick = game.tick}))"));
    const before = await turns();
    await server.until("some game time to pass", 10, async () => (await turns()).tick > before.tick + 30);
    assert.equal((await b.roster()).engineers![0]!.model_request?.name, "mini", "B's roster carries the request of its engineer (app scope, not a poll)");
    await b.poll(0, { thinking: true });
    const after = await turns();
    assert.equal(after.a, before.a, "B thinking doesn't touch engineer #7's turn (owner 3's)");
    assert.ok(after.b > before.b, "it is engineer #3's turn");

    // Protocol 7's refusals, before anything happens: a call names the protocol, the pairing generation and an engineer of the app's
    // owner. Each app's roster lists only its owner's engineers.
    const rosterA = await a.roster();
    const rosterB = await b.roster();
    assert.deepEqual([rosterA.engineers!.map((e) => e.id), rosterB.engineers!.map((e) => e.id)], [[7], [3]], "each roster lists its own owner's engineers");
    assert.equal(rosterA.owner_index, 3);
    const gen = rosterA.pairing;
    const hello0 = await a.hello();
    // (`null`: left out of the call.)
    const as = (engineer: number | undefined, extra: Record<string, unknown> = {}, pairing: number | null = gen, protocol: number | null = 8) => ({ session: hello0.session, ...(protocol !== null ? { protocol } : {}), ...(pairing !== null ? { pairing } : {}), ...(engineer !== undefined ? { engineer } : {}), ...extra });
    const untouched = JSON.stringify(await json2());
    const scopedOps: Array<[string, Record<string, unknown>]> = [
      ["poll", { after: 0 }], ["world", {}], ["tips", {}], ["tool", { name: "walk_to", args: { x: 60, y: 60 } }],
      ["say", { text: "from the wrong app" }], ["status", { text: "Thinking..." }], ["log", { text: "a line" }],
    ];
    for (const [op, extra] of scopedOps) {
      const foreign = await a.rawCall(op, as(3, extra)); // B's engineer, named by A (reads and writes alike)
      assert.equal(foreign.ok, false, `${op} for another owner's engineer is refused`);
      assert.match(String(foreign.error), /^Not your engineer/, op);
      assert.match(String((await a.rawCall(op, as(999, extra))).error), /^Not your engineer/, `${op}: an engineer nobody has`);
      assert.match(String((await a.rawCall(op, as(undefined, extra))).error), /^Not your engineer/, `${op}: no engineer named`);
      assert.match(String((await a.rawCall(op, as(7, extra, gen - 1))).error), /^Stale pairing/, `${op}: an older pairing generation`);
      assert.match(String((await a.rawCall(op, as(7, extra, null))).error), /^Stale pairing/, `${op}: no pairing generation`);
      assert.match(String((await a.rawCall(op, as(7, extra, gen, null))).error), /^Protocol mismatch/, `${op}: no protocol`);
      assert.match(String((await a.rawCall(op, as(7, extra, gen, 7))).error), /^Protocol mismatch/, `${op}: a protocol 7 app (refused cleanly)`);
      assert.match(String((await a.rawCall(op, { ...as(7, extra), session: "another-save" })).error), /^Stale pairing/, `${op}: a call for another save`);
      assert.match(String((await a.rawCall(op, { ...as(7, extra), session: undefined })).error), /^Stale pairing/, `${op}: a call bound to no save`);
    }
    assert.equal(await json2().then((x) => JSON.stringify(x)), untouched, "refused calls changed nothing: B's engineer still has no job, no ping, no turn of its own");
    for (const op of ["roster", "models"]) {
      assert.match(String((await a.rawCall(op, { protocol: 8, pairing: gen - 1, session: hello0.session })).error), /^Stale pairing/, `${op} under an old generation`);
      assert.match(String((await a.rawCall(op, { pairing: gen, session: hello0.session })).error), /^Protocol mismatch/, `${op} with no protocol`);
    }
    assert.equal((await new Game(server.rcon, "ids-nobody").rawCall("roster", { protocol: 8, pairing: 1, session: hello0.session })).ok, false, "an unpaired app has no roster");
    assert.deepEqual(await new Game(server.rcon, "ids-nobody").rawCall("poll", { protocol: 8, session: hello0.session }), { ok: true, paired: false }, "an unpaired app's poll says so");
    // The mod answers hello for any protocol, naming its own, so each side can refuse the other.
    assert.equal((await new Game(server.rcon, "ids-nobody").rawCall("hello", { protocol: 6 })).protocol, 8);
    assert.equal((await a.rawCall("poll", as(7, { after: 0 }))).ok, true, "the right engineer, protocol and generation work");

    // Events are bounded per engineer: one that floods loses its own oldest (and its app is told), never another's.
    await lua(MOD + " local U = mod('util') for i = 1, 130 do U.emit(7, 'reminder', {note = 'flood-' .. i}) end rcon.print('ok')");
    const flooded = (await a.rawCall("poll", as(7, { after: 0 }))) as any;
    assert.ok(flooded.items.length <= 100 && flooded.overflow === true, `the flooding engineer's stream is bounded and says so: ${flooded.items.length} ${flooded.overflow}`);
    assert.equal(flooded.items.at(-1).data.note, "flood-130", "the newest are kept");
    const calm = (await b.rawCall("poll", { protocol: 8, session: hello0.session, pairing: rosterB.pairing, engineer: 3, after: 0 })) as any;
    assert.equal(calm.overflow, undefined, "the other engineer's stream is not touched");
    assert.ok((calm.items ?? []).some((i: any) => i.data?.note === "for-id-3"), "and still holds its own events");
    assert.equal(((await a.rawCall("poll", as(7, { after: flooded.items.at(-1).id }))) as any).overflow, undefined, "an app that caught up is told nothing more");

    // Death is told to the app of the engineer that died.
    // (A chat cleared before it dies is still at its generation: the poll reads the record, not the body.)
    await lua(MOD + " storage.engineers[7].chat_gen = 5 rcon.print('ok')");
    assert.equal(((await a.poll(0)) as any).clear_generation, 5);
    await lua(MOD + " for _, r in pairs(storage.engineers) do if r.id == 7 then r.entity.die() end end rcon.print('ok')");
    await server.until("A's death event", 30, async () => (await drain(), events.a.some((e) => e.kind === "engineer_died")));
    assert.ok(!events.b.some((e) => e.kind === "engineer_died"), "B isn't told");
    assert.equal(((await a.poll(0)) as any).alive, false);
    assert.equal(((await a.poll(0)) as any).clear_generation, 5, "dead, it still reports the generation (no spurious clear on respawn)");
    assert.equal(((await b.poll(0)) as any).alive, true);
    await lua(MOD + " for _, r in pairs(storage.engineers) do if r.id == 3 then r.entity.insert{name='iron-plate',count=1} end end rcon.print('ok')");

    // Ids only grow: the next two are 8 and 9, and none is given twice.
    const next = JSON.parse(await lua(MOD + " local E = mod('engineer') local x, y = E.allocate(), E.allocate() rcon.print(helpers.table_to_json({x, y, storage.next_engineer}))"));
    assert.deepEqual(next, [8, 9, 10]);

    // Refused test calls change nothing: no body, no pairing, no ping, and a message for nobody isn't public chat.
    const state = async () =>
      JSON.parse(await lua(MOD + " local n = 0 for _ in pairs(game.surfaces[1].find_entities_filtered{type = 'character'}) do n = n + 1 end local pings = 0 for _, l in pairs(storage.pings) do pings = pings + #l end local apps = {} for app, o in pairs(storage.apps) do apps[#apps + 1] = app .. '=' .. o end table.sort(apps) rcon.print(helpers.table_to_json({characters = n, pings = pings, apps = apps, next = storage.next_engineer}))"));
    const clean = await state();
    assert.equal((await raw("ids-c", "test_spawn", { engineer_id: 7 })).ok, false, "test_spawn with a taken id is refused");
    assert.equal((await raw("ids-a", "test_engineer", { owner: 4, id: 3 })).ok, false, "test_engineer with a taken id is refused");
    assert.deepEqual(await state(), clean, "refused spawns left the characters, the pairings and the allocator alone");
    assert.equal((await raw("ids-z", "test_spawn", { engineer_id: 50 })).ok, true, "owner 0's test engineer, id 50");
    const paired = await state();
    assert.equal((await raw("ids-z", "test_chat", { index: 0, name: "Owner", text: "look [gps=5,5]", to: 99 })).ok, false, "a message to an owner without an engineer is refused");
    assert.deepEqual(await state(), paired, "and kept as no ping for anybody (it isn't public chat)");
    assert.equal((await raw("ids-z", "test_chat", { index: 0, name: "Owner", text: "look [gps=5,5]" })).ok, true);
    assert.ok((await state()).pings > paired.pings, "public chat is kept for the engineers");

    // A configuration change on this save: the same records, keys, ledgers and queues.
    const shapeBefore = await shapeOf(lua);
    await server.keep(save);
    await server.stop();
    const again = await startServer({ port: 34488, save, modVersion: "0.2.43" });
    try {
      await again.rcon.command("/sc rcon.print(1)");
      assert.deepEqual(await shapeOf((c) => again.rcon.command("/sc " + c)), shapeBefore, "a configuration change leaves ids, owners and ledgers alone");
    } finally {
      await again.stop();
    }
    console.log("Engineer ids test passed.");
    return true;
  } finally {
    try {
      await server.stop();
    } catch {}
  }
}

async function shapeOf(lua: (c: string) => Promise<string>) {
  return JSON.parse(
    await lua(
      MOD +
        " local o = {engineers = {}, next = storage.next_engineer, schema = storage.schema, goals = {}, tasks = {}, pings = {}} for k, r in pairs(storage.engineers) do o.engineers[tostring(k)] = {id = r.id, owner = r.owner, number = r.number, name = r.name} end " +
        "for k, b in pairs(storage.goals) do local l = {} for _, g in ipairs(b.list) do l[#l + 1] = g.id .. g.item end if #l > 0 then o.goals[tostring(k)] = l end end " +
        "for k, q in pairs(storage.tasks) do local l = {} for _, t in ipairs(q.list) do l[#l + 1] = t.id .. t.title .. t.status end if #l > 0 then o.tasks[tostring(k)] = l end end " +
        "for k, p in pairs(storage.pings) do o.pings[tostring(k)] = #p end rcon.print(helpers.table_to_json(o))",
    ),
  );
}

try {
  await main();
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  rmSync(save, { force: true });
}
