// Characterization of a 0.2.40 save, and the migration that keeps it working (docs/plans/multi-engineer.md, steps 1 and 2).
//
// 1. A save is built by the 0.2.40 mod itself (`OLD_REF`'s mod/ folder, taken from git): two owners (the test owner 0 and
//    owner 7), each with a running job, goals, pings and pending events, one with a task queue, shared chat lines, a
//    pairing code waiting, two paired apps with published models, a model request, a walk whose path request is still
//    outstanding when the game is saved, and a tick-paused save.
// 2. It is loaded by the mod under test (`MOD=old` loads it with 0.2.40 again: the characterization checks itself against
//    the code it describes), with a newer version number, so on_configuration_changed runs as it does for a real update.
//    What is checked is what an owner sees: the same engineers, kits, goals, queue, chat, pings, pairing and event
//    cursors, jobs that go on to their ends, protocol answers shaped as `rust/crates/xtask/fixtures/protocol-6.json` says
//    (UPDATE_FIXTURES=1 rewrites it), and one-engineer regressions (death and respawn, research, tasks).
// 3. The result is saved and loaded under yet another version: nothing changes (the migration is idempotent).
//
// The state is read through `snap()` below, which understands both storage shapes (an engineer's key is its `id` when it has
// one, else its owner), so the same assertions hold before and after the migration.
import { strict as assert } from "node:assert";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT, startServer } from "./factorio";
import { Game } from "./lib/game";

const OLD_REF = process.env.OLD_REF ?? "a05b0b3"; // the commit whose mod/ is 0.2.40
const LOAD_OLD = process.env.MOD === "old";
const FIXTURE = join(ROOT, "rust", "crates", "xtask", "fixtures", LOAD_OLD ? "protocol-6.json" : "protocol-8.json");

const oldMod = join(ROOT, ".local", "old-mod", OLD_REF);
if (!existsSync(join(oldMod, "mod", "info.json"))) {
  mkdirSync(oldMod, { recursive: true });
  const tar = execFileSync("git", ["archive", OLD_REF, "mod"], { cwd: ROOT, maxBuffer: 1 << 28 });
  execFileSync("tar", ["-x", "-C", oldMod], { input: tar });
}
const OLD_MOD_DIR = join(oldMod, "mod");

const save1 = join(ROOT, ".local", "migration-save-1.zip");
const save2 = join(ROOT, ".local", "migration-save-2.zip");
mkdirSync(join(ROOT, ".local"), { recursive: true });

// Lua is sent as one line: no comments in it.
const oneLine = (lines: string[]) => lines.join(" ");
const PRELUDE = oneLine([
  "local function mod(n) for k, v in pairs(package.loaded) do if type(k) == 'string' and (k:find('scripts/' .. n, 1, true) or k:find('scripts.' .. n, 1, true)) then return v end end end",
]);
const MOD = "__ai-engineer__ " + PRELUDE + " ";
const SNAP = oneLine([
  "local function snap()",
  "local out = {engineers = {}, goals = {}, tasks = {}, chat = {}, status = {}, pings = {}, keep_busy = {}, options = storage.options,",
  "apps = storage.apps, app_pairing = storage.app_pairing, pairing = {}, models = {}, session = storage.session, pairing_seq = storage.pairing_seq}",
  "for k, rec in pairs(storage.engineers) do",
  "local key = rec.id or k local o = tostring(rec.owner) local e = rec.entity local kit = {}",
  "if e and e.valid then for _, inv in ipairs({defines.inventory.character_main, defines.inventory.character_guns, defines.inventory.character_ammo}) do",
  "for _, s in ipairs(e.get_inventory(inv).get_contents()) do kit[s.name] = (kit[s.name] or 0) + s.count end end end",
  "out.engineers[o] = {name = rec.name, unit = (e and e.valid) and e.unit_number or nil, kit = kit, kit_given = rec.kit_given == true, has_entity = (e and e.valid) or false}",
  "local gl = {} for _, g in ipairs(((storage.goals or {})[key] or {}).list or {}) do gl[#gl + 1] = {id = g.id, item = g.item, origin = g.origin} end out.goals[o] = gl",
  "local tl = {} for _, t in ipairs(((storage.tasks or {})[key] or {}).list or {}) do tl[#tl + 1] = {id = t.id, title = t.title, tool = t.tool} end out.tasks[o] = tl",
  "out.chat[o] = (storage.chat_log or {})[key] or {}",
  "out.status[o] = (storage.status or {})[key]",
  "local pl = {} for _, p in ipairs((storage.pings or {})[key] or {}) do pl[#pl + 1] = {by = p.by, x = p.x, y = p.y} end out.pings[o] = pl",
  "out.keep_busy[o] = ((storage.keep_busy or {})[key] == true)",
  "end",
  "for code, p in pairs(storage.pairing) do out.pairing[code] = p.app end",
  "out.paths = {} for req, r in pairs(storage.path_requests) do out.paths[tostring(req)] = tostring(r.owner) end",
  "out.turn = {} for _, x in ipairs((storage.outpost_turn or {q = {}}).q) do out.turn[#out.turn + 1] = {x[1], x[2]} end",
  "for app, m in pairs(storage.models or {}) do local c = {} for _, x in ipairs(m.catalog or {}) do c[#c + 1] = x.name end out.models[app] = {catalog = c, active = m.default or m.active, request = m.request and m.request.name or nil} end",
  "return out end",
]);
// (Lua's empty tables come out of table_to_json as {}: lists are made lists again.)
const asList = (x: any) => (Array.isArray(x) ? x : []);
const snapshot = async (lua: (c: string) => Promise<string>) => {
  const s = JSON.parse(await lua(MOD + SNAP + " rcon.print(helpers.table_to_json(snap()))"));
  s.turn = asList(s.turn);
  for (const key of ["goals", "tasks", "chat", "pings"]) for (const o of Object.keys(s[key])) s[key][o] = asList(s[key][o]);
  for (const m of Object.values<any>(s.models)) m.catalog = asList(m.catalog);
  return s;
};

// What the protocol fixture keeps: numbers that are ticks, ids and generations become "<n>", the session and mod version go.
const VOLATILE = new Set(["tick", "seq", "id", "pairing", "world_rev", "session", "mod_version", "build_log"]);
function normalize(value: any, key = ""): any {
  if (key === "build_log") return "<log>"; // (the build order's notes: a list whose content is the game's business)
  if (Array.isArray(value)) return value.map((v) => normalize(v, key));
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, v]) => [k, normalize(v, k)]));
  if (VOLATILE.has(key)) return typeof value === "string" ? "<s>" : "<n>";
  return value;
}

// ---------------------------------------------------------------------------------------------------------------------
// 1. Build the 0.2.40 save.
async function build() {
  const server = await startServer({ port: 34480, modDir: OLD_MOD_DIR });
  const lua = (code: string) => server.rcon.command("/sc " + code);
  const a = new Game(server.rcon, "mig-a");
  const b = new Game(server.rcon, "mig-b");
  try {
    await lua("rcon.print(1)");
    await lua(
      "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-200,-200},{200,200}}}) do if e.type~='character' then e.destroy() end end " +
        "local t={} for x=-200,199 do for y=-200,199 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) " +
        "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end " +
        "local eei=s.create_entity{name='electric-energy-interface',position={-12,-12},force='player'} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 " +
        "s.create_entity{name='small-electric-pole',position={-10.5,-10.5},force='player'} " +
        "local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end " +
        "f.chart(s,{{-96,-96},{96,96}}) rcon.print('ready')",
    );
    // Two owners: the test owner 0 (app A) and owner 7 (app B, no player needs to exist).
    await a.testSpawn({ x: 0, y: 0 });
    assert.equal(JSON.parse(await b.rcon.command("/aie " + JSON.stringify({ op: "test_pair", app: "mig-b", owner: 7 }))).ok, true);
    const spawned = (
      await lua(
        MOD +
          "local E = mod('engineer') " +
          "E.spawn_at(7, game.surfaces[1], game.forces.player, {x = 40, y = 40}, {0.2, 0.6, 1}, 'Second engineer') " +
          "local r = storage.engineers[7] or {} rcon.print(tostring(r.owner))",
      )
    ).trim();
    assert.equal(spawned, "7", "owner 7's engineer spawned");
    for (const [who, name] of [
      [0, "A"],
      [7, "B"],
    ] as const) {
      await lua(
        MOD +
          "local rec for _, r in pairs(storage.engineers) do if r.owner == " + who + " then rec = r end end " +
          "for _, i in pairs({{'iron-plate',600},{'copper-plate',600},{'wood',40}}) do rec.entity.insert{name=i[1],count=i[2]} end rcon.print('" + name + "')",
      );
    }
    // Models: A's catalog, and B's with a request B's owner made (poll returns it until acknowledged).
    assert.ok((await a.models({ catalog: [{ name: "claude", label: "Claude" }, { name: "local", label: "Local" }], default: "claude", active: "claude" } as any)).ok);
    assert.ok((await b.models({ catalog: [{ name: "gpt", label: "GPT" }, { name: "mini", label: "Mini" }], default: "gpt", active: "gpt" } as any)).ok);
    assert.match(String((await a.rcon.command("/aie " + JSON.stringify({ op: "test_model", app: "mig-b", as: 7, name: "mini" })))), /switching to Mini/i);
    // A pairing waiting for its owner.
    assert.ok((await new Game(server.rcon, "mig-c").pair("123456")).waiting);
    // Settings the app sent with a poll (cheats on for A).
    await a.poll(0, { cheats: true });
    // Pings: A's by a (test) chat, B's by the engineer's marks.
    await lua(
      MOD +
        "local K = mod('marks') " +
        "local who = {index = 7, name = 'Seven', force = game.forces.player, surface = game.surfaces[1]} K.record(who, '[gps=9,9]', 7) rcon.print('ok')",
    );
    await a.rcon.command("/aie " + JSON.stringify({ op: "test_chat", app: "mig-a", index: 0, name: "Owner", text: "look [gps=3,4]" }));
    // Events: A has messages queued; B a reminder. The cursors are taken part of the way through.
    await a.testMessage("first message");
    await a.testMessage("second [gps=5,5] message");
    await lua(MOD + "local U = mod('util') U.emit(7, 'reminder', {note = 'b-reminder-1'}) U.emit(7, 'reminder', {note = 'b-reminder-2'}) rcon.print('ok')");
    // The shared chat (headless: no window to write to, so the conversation is stored as gui.lua does) and statuses.
    await lua(
      "storage.chat_log[0] = {{who='Owner',by=0,text='hello engineer'},{who='Test engineer',text='hello owner',color='0.6,0.85,1'},{text='walking',log=true},{who='Guest',by=3,text='can I help?'}} " +
        "storage.chat_log[7] = {{who='Seven',by=7,text='hi second'},{who='Second engineer',text='hi',color='0.6,0.85,1'}} " +
        "storage.status[0] = 'Thinking... · $0.12' storage.status[7] = 'Working' rcon.print('ok')",
    );
    // Goals: the same local id g1 in both ledgers.
    const toolB = async (name: string, args: unknown) => (await b.tool(name, args)) as any;
    const ga = (await a.tool("goal", { item: "electronic-circuit", per_minute: 15 })) as any;
    assert.ok(ga.ok, JSON.stringify(ga));
    const gb = await toolB("goal", { item: "electronic-circuit", per_minute: 12 });
    assert.ok(gb.ok, JSON.stringify(gb));
    // A's task queue: three walks (the first running, two waiting, the pause flag untouched). B: a direct walk job.
    for (const [x, y, title] of [[150, 0, "far east"], [150, 60, "south east"], [0, 0, "home"]] as const) {
      const q = (await a.tool("queue", { tool: "walk_to", args: { x, y }, title })) as any;
      assert.ok(q.ok, JSON.stringify(q));
    }
    await server.until("the queue's first task to start", 30, async () => Number(await lua("rcon.print(#(game.surfaces[1].find_entities_filtered{type='character'}))")) > 0 && (await snapshot(lua)).tasks["0"].length === 3 && ((await lua(MOD + "local r for _, e in pairs(storage.engineers) do if e.owner == 0 then r = e end end rcon.print(tostring(r.job and r.job.task))")).trim() !== "nil"));
    // B's job: a walk, started and ticked once by hand so its path request is outstanding when the game is paused and saved.
    const outstanding = (
      await lua(
        MOD +
          "local T = mod('tools') local J = mod('jobs') " +
          "local key for k, r in pairs(storage.engineers) do if r.owner == 7 then key = k end end " +
          "mod('util').turn('0:g1', game.tick, false) " +
          "T.run(key, 'walk_to', {x = 100, y = 40}) J.tick({tick = game.tick}) local n = 0 for _ in pairs(storage.path_requests) do n = n + 1 end " +
          "game.tick_paused = true rcon.print(n)",
      )
    ).trim();
    console.log("path requests outstanding at save:", outstanding);
    // What each app had been sent before the save, to be resumed from a cursor in the middle.
    const sent = (p: any) => (p.items ?? []).map((i: any) => [i.id, i.kind]);
    const preA = sent(await a.poll(0));
    const preB = sent(await b.poll(0));
    assert.ok(preA.length >= 3 && preB.length >= 2, "events are waiting for both apps");
    const before = await snapshot(lua);
    assert.ok(Object.keys(before.paths).length >= 1 && before.turn.length === 1, `a path request and a planner key are pending: ${JSON.stringify([before.paths, before.turn])}`);
    writeFileSync(join(ROOT, ".local", "migration-before.json"), JSON.stringify(before, null, 1));
    await server.keep(save1);
    return { before, outstanding: Number(outstanding), preA, preB };
  } finally {
    await server.stop();
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// 2. Load it and check what an owner sees.
type Before = Awaited<ReturnType<typeof build>>["before"];

function sameStatic(before: Before, after: Before, label: string) {
  assert.deepEqual(Object.keys(after.engineers).sort(), Object.keys(before.engineers).sort(), `${label}: the same engineers`);
  for (const o of Object.keys(before.engineers)) {
    const was = before.engineers[o];
    const now = after.engineers[o];
    assert.equal(now.name, was.name, `${label}: engineer ${o}'s name`);
    assert.equal(now.unit, was.unit, `${label}: engineer ${o}'s entity is the same one`);
    assert.equal(now.kit_given, was.kit_given, `${label}: kit_given kept`);
    for (const [item, count] of Object.entries(now.kit as Record<string, number>)) {
      assert.ok(count <= (was.kit[item] ?? 0), `${label}: no duplicate kit: ${item} ${count} > ${was.kit[item] ?? 0}`);
    }
    assert.deepEqual(after.goals[o].map((g: any) => g.id + g.item), before.goals[o].map((g: any) => g.id + g.item), `${label}: engineer ${o}'s goals`);
    assert.deepEqual(after.tasks[o].map((t: any) => t.id + t.title), before.tasks[o].map((t: any) => t.id + t.title), `${label}: engineer ${o}'s tasks`);
    assert.deepEqual(after.chat[o], before.chat[o], `${label}: engineer ${o}'s shared chat`);
    assert.deepEqual(after.status[o], before.status[o], `${label}: engineer ${o}'s status`);
    assert.deepEqual(after.pings[o], before.pings[o], `${label}: engineer ${o}'s pings`);
    assert.equal(after.keep_busy[o], before.keep_busy[o], `${label}: engineer ${o}'s keep-busy`);
  }
  assert.deepEqual(after.apps, before.apps, `${label}: apps -> owners`);
  assert.deepEqual(after.app_pairing, before.app_pairing, `${label}: pairing generations`);
  assert.equal(after.pairing_seq, before.pairing_seq, `${label}: the pairing counter`);
  assert.deepEqual(after.pairing, before.pairing, `${label}: the code still waiting`);
  assert.deepEqual(after.models, before.models, `${label}: models and requests`);
  assert.deepEqual(after.options, before.options, `${label}: options from the app's poll`);
  assert.deepEqual(after.paths, before.paths, `${label}: the pathfinder's outstanding requests still point at their engineers`);
  assert.deepEqual(after.turn, before.turn, `${label}: the planner's turn queue (a pending key and its tick)`);
  assert.equal(after.session, before.session, `${label}: the save's session`);
}

// The save was written by 0.2.40. The mod under test is loaded at its own version (so on_configuration_changed runs as for a real
// update); 0.2.40 itself is loaded under a made-up newer one, as is the second load below (the next release's number).
async function check(before: Before, outstanding: number, preA: any[], preB: any[]) {
  const server = await startServer({ port: 34482, save: save1, ...(LOAD_OLD ? { modDir: OLD_MOD_DIR, modVersion: "0.2.41" } : {}) });
  const lua = (code: string) => server.rcon.command("/sc " + code);
  const a = new Game(server.rcon, "mig-a");
  const b = new Game(server.rcon, "mig-b");
  const c = new Game(server.rcon, "mig-c");
  try {
    await lua("rcon.print(1)");
    // (Paused while loading is looked at: what it kept, before any job could end.)
    await lua("game.tick_paused=true rcon.print('ok')");
    const after = await snapshot(lua);
    sameStatic(before, after, "load");
    const IDENTITY =
      MOD + "local o = {schema = storage.schema, next = storage.next_engineer, e = {}} for k, r in pairs(storage.engineers) do o.e[#o.e + 1] = {key = k, id = r.id, owner = r.owner, number = r.number} end " +
      "table.sort(o.e, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))";
    if (!LOAD_OLD) {
      const ident = JSON.parse(await lua(IDENTITY));
      assert.deepEqual(ident, { schema: 2, next: 8, e: [{ key: 0, id: 0, owner: 0, number: 1 }, { key: 7, id: 7, owner: 7, number: 1 }] }, "schema 2, ids kept from the owner keys, display numbers #1, the allocator above every key in use");
      assert.equal((await lua(MOD + "rcon.print(mod('engineer').allocate())")).trim(), "8", "the next id is 8");
    }
    const hello = { a: await a.hello(), b: await b.hello(), c: await c.hello(), unknown: await new Game(server.rcon, "nobody").hello() };
    assert.equal(hello.a.paired && hello.b.paired, true, "both apps stay paired");
    assert.equal(hello.c.paired, false, "the waiting code isn't a pairing");
    assert.equal(hello.unknown.paired, false);
    assert.equal(hello.a.pairing, before.app_pairing["mig-a"], "A's pairing generation");
    assert.equal(hello.b.pairing, before.app_pairing["mig-b"], "B's pairing generation");
    assert.equal(hello.a.protocol, LOAD_OLD ? 6 : 8);

    // The pending pairing code still pairs: an admin-less test can't /ai-pair, but the code is still held for 10 minutes.
    assert.deepEqual(after.pairing, { "123456": "mig-c" });

    // Events and cursors: each app gets its own, from its own cursor, nothing else.
    const pollA = (await a.poll(0)) as any;
    const pollB = (await b.poll(0)) as any;
    const kinds = (p: any) => (p.items ?? []).map((i: any) => i.kind);
    assert.deepEqual(kinds(pollA).filter((k: string) => k === "message"), ["message", "message"], "A's two messages");
    assert.deepEqual((pollB.items ?? []).filter((i: any) => i.kind === "reminder").map((i: any) => i.data.note), ["b-reminder-1", "b-reminder-2"], "B's reminders");
    assert.ok(!(pollA.items ?? []).some((i: any) => i.kind === "reminder"), "A sees none of B's events");
    assert.ok(!(pollB.items ?? []).some((i: any) => i.kind === "message"), "B sees none of A's events");
    const ids = (items: any[]) => items.map((i: any) => [i.id, i.kind]);
    assert.deepEqual(ids(pollA.items).slice(0, preA.length), preA, "A's events are the ones it was sent before the save, same ids");
    assert.deepEqual(ids(pollB.items).slice(0, preB.length), preB, "B's events likewise");
    const cursor = pollA.items.find((i: any) => i.kind === "message").id;
    const rest = ((await a.poll(cursor)) as any).items ?? [];
    assert.deepEqual(ids(rest).slice(0, preA.filter(([id]) => id > cursor).length), preA.filter(([id]) => id > cursor), "a cursor kept in the middle of the stream resumes exactly after it");
    assert.match(String(pollA.items.filter((i: any) => i.kind === "message")[1].data.text), /^second \(5,5\) message \[Owner pinged \(3,4\)/, "A's message carries its own ping, not B's");
    assert.equal(pollA.keep_busy, undefined);
    assert.equal(pollA.alive, true);
    assert.equal(pollB.alive, true);
    assert.equal(pollA.name, "Test engineer");
    assert.equal(pollB.name, "Second engineer");
    // (Protocol 7 and 8 keep a model request in the roster, not in a poll; 8: each engineer's own.)
    const requestA = LOAD_OLD ? pollA.model_request : (await a.roster()).default_request;
    const rosterB = LOAD_OLD ? null : await b.roster();
    assert.equal(requestA, undefined, "A has no model request");
    // (An app-wide request of 0.2.40 is the default's request now: the engineers follow the default, so it is the same switch.)
    assert.equal(LOAD_OLD ? pollB.model_request?.name : rosterB!.default_request?.name, "mini", "B's request is kept");
    if (rosterB) assert.deepEqual([rosterB.default_model, (await a.roster()).default_model], ["gpt", "claude"], "the app's active model is its default; no engineer has a model of its own");
    if (rosterB) assert.deepEqual(rosterB.engineers!.map((e) => [e.model_active, e.model_request]), [[undefined, undefined]], "an engineer from before models follows the default");
    if (rosterB) assert.deepEqual(rosterB.engineers!.map((e) => [e.id, e.number, e.name]), [[7, 1, "Second engineer"]], "B's roster: its one engineer");
    // The engineer that was there before ids says so (the host adopts the old conversation only from that), and a cleared chat is counted.
    if (rosterB) assert.deepEqual(rosterB.engineers!.map((e: any) => [e.legacy, e.clear_generation]), [[true, 0]], "a migrated engineer is legacy");

    // Protocol answers, normalized, match the committed fixture.
    const sayA = await a.say("hello from the app");
    const logA = await a.log("a terminal line");
    const statusB = await b.status("Thinking...");
    const unpaired = await new Game(server.rcon, "nobody").poll(0);
    const badTool = await a.tool("no_such_tool", {});
    const world = (await a.world()) as any;
    const early = { hello, pollA: { ...pollA, items: pollA.items?.map((i: any) => ({ kind: i.kind, id: i.id, tick: i.tick })) }, pollB: { ...pollB, items: pollB.items?.map((i: any) => ({ kind: i.kind, id: i.id, tick: i.tick })) },
      unpaired, say: sayA, log: logA, status: statusB, badTool, worldKeys: Object.keys(world).sort(),
      ...(LOAD_OLD ? {} : { roster: await a.roster() }) };

    // Jobs go on to their ends: A's three queued walks in order, B's walk, neither engineer's job lost or crossed.
    let after_a = 0;
    let after_b = 0;
    const events: Array<{ app: string; kind: string; data?: any }> = [];
    const drain = async () => {
      for (const [game, app] of [[a, "a"], [b, "b"]] as const) {
        const p = (await game.poll(app === "a" ? after_a : after_b)) as any;
        for (const item of p.items ?? []) {
          if (app === "a") after_a = Math.max(after_a, item.id);
          else after_b = Math.max(after_b, item.id);
          events.push({ app, kind: item.kind, data: item.data });
        }
      }
    };
    await lua("game.tick_paused=false game.speed=4 rcon.print('ok')");
    const diag = async () =>
      lua(
        MOD +
          "local o = {} for k, r in pairs(storage.engineers) do local j = r.job local w = j and (j.walk or (j.current and j.current.walk)) local q = (storage.tasks[r.id or k] or {}).list or {} local t = {} for _, x in ipairs(q) do t[#t + 1] = x.id .. ':' .. x.status end " +
          "o[#o + 1] = {owner = r.owner, job = j and j.describe, task = j and j.task, pos = r.entity.valid and (math.floor(r.entity.position.x) .. ',' .. math.floor(r.entity.position.y)) or 'dead', request = w and tostring(w.request), path = w and (w.path and #w.path or 0), tasks = t, tick = game.tick} end rcon.print(helpers.table_to_json(o))",
      );
    const waiting = async (what: string, seconds: number, check: () => Promise<boolean>) => {
      try {
        await server.until(what, seconds, async () => (await drain(), check()));
      } catch (error) {
        console.error("state when waiting for " + what + ":", await diag(), "events:", JSON.stringify(events.map((e) => e.app + ":" + e.kind)));
        throw error;
      }
    };
    await waiting("B's walk to finish (the path request that was outstanding at save)", 120, async () => events.some((e) => e.app === "b" && e.kind === "job_done"));
    await waiting("A's queue to run out", 240, async () => events.some((e) => e.app === "a" && e.kind === "queue_done"));
    assert.deepEqual(events.filter((e) => e.app === "a" && e.kind === "task_done").map((e) => e.data.title), ["far east", "south east", "home"], "A's queue ran in order");
    assert.ok(!events.some((e) => e.app === "b" && e.kind === "task_done"), "B has no queue");
    console.log(`outstanding path requests at save: ${outstanding}`);

    // Goals: each ledger still holds g1 and each engineer works its own (each app is told of its own goal, never the other's).
    await waiting("both engineers' goals to report", 360, async () =>
      ["a", "b"].every((app) => events.some((e) => e.app === app && (e.kind === "goal_done" || e.kind === "goal_blocked"))),
    );
    console.log("goal events:", JSON.stringify(events.filter((e) => e.kind.startsWith("goal_")).map((e) => [e.app, e.kind, e.data.goal, e.data.item])));
    assert.ok(events.filter((e) => e.kind.startsWith("goal_")).every((e) => e.data.goal === "g1"), "g1 in both ledgers");
    const goalA = (await a.tool("goal", { action: "status", id: "g1" })) as any;
    const goalB = (await b.tool("goal", { action: "status", id: "g1" })) as any;
    assert.ok(goalA.ok && goalB.ok, "each app reads its own g1");
    assert.equal(goalA.result.target_per_second, 0.25);
    assert.equal(goalB.result.target_per_second, 0.2);
    // Owner isolation survives: A's tool sees A's engineer.
    const where = async (o: number) =>
      JSON.parse(await lua(MOD + `local r for _, x in pairs(storage.engineers) do if x.owner == ${o} then r = x end end rcon.print(helpers.table_to_json({x = r.entity.position.x, y = r.entity.position.y}))`));
    const near = (p: any, q: any) => Math.hypot(p.x - q.x, p.y - q.y);
    const obsA = ((await a.tool("observe", { radius: 8 })) as any).result.engineer.position;
    const obsB = ((await b.tool("observe", { radius: 8 })) as any).result.engineer.position;
    const [posA, posB] = [await where(0), await where(7)];
    assert.ok(near(obsA, posA) < 5 && near(obsB, posB) < 5, `each app's observe is its own engineer's (${JSON.stringify([obsA, posA, obsB, posB])})`);

    // Protocol answers, normalized, match the committed fixture (`stop` last: it pauses the queue).
    const stopA = await a.tool("stop", {});
    const protocol = normalize({ ...early, stop: stopA });
    if (process.env.UPDATE_FIXTURES) {
      mkdirSync(join(ROOT, "rust", "crates", "xtask", "fixtures"), { recursive: true });
      writeFileSync(FIXTURE, JSON.stringify(protocol, null, 2) + "\n");
      console.log("wrote", FIXTURE);
    } else {
      assert.deepEqual(protocol, JSON.parse(readFileSync(FIXTURE, "utf8")), "protocol 6 answers match rust/crates/xtask/fixtures/protocol-6.json");
    }

    // One-engineer regressions on A (death and respawn, research, task refresh), then B stays itself.
    const unitA = after.engineers["0"].unit;
    await lua(MOD + "local rec for _, r in pairs(storage.engineers) do if r.owner == 0 then rec = r end end rec.entity.insert{name='stone-brick',count=5} rec.entity.die() rcon.print('ok')");
    await server.until("A's death event", 30, async () => (await drain(), events.some((e) => e.app === "a" && e.kind === "engineer_died")));
    assert.ok(!events.some((e) => e.app === "b" && e.kind === "engineer_died"), "B is not told of A's death");
    assert.equal((await a.poll(0)).alive, false, "A is dead");
    assert.equal((await b.poll(0)).alive, true, "B is alive");
    const kitBefore = (await snapshot(lua)).engineers["0"].kit;
    await a.testSpawn({ x: 0, y: 0 }); // the respawn of an owner with no player
    const respawned = await snapshot(lua);
    assert.notEqual(respawned.engineers["0"].unit, unitA, "a new body");
    assert.equal(respawned.engineers["0"].name, "Test engineer");
    assert.deepEqual(respawned.goals["0"].map((g: any) => g.id), ["g1"], "its goals survive the respawn");
    assert.ok(Object.keys(kitBefore).length === 0 && respawned.engineers["0"].kit["burner-mining-drill"] === undefined, "a respawn is not a second kit");
    await server.until("the corpse trip", 90, async () => (await drain(), events.some((e) => e.app === "a" && e.kind === "corpse_recovered")));
    assert.ok((await snapshot(lua)).engineers["0"].kit["stone-brick"] >= 5, "the corpse's items are back");
    await lua("game.forces.player.technologies['logistic-science-pack'].researched=true rcon.print('ok')");
    await server.until("research_finished for both apps", 30, async () => (await drain(), ["a", "b"].every((app) => events.some((e) => e.app === app && e.kind === "research_finished"))));
    const refreshed = (await lua(MOD + "local B = mod('bridge') for k in pairs(storage.engineers) do B.refresh_tasks(k) end rcon.print('ok')")).trim();
    assert.equal(refreshed, "ok", "refreshing tasks views with no window open");
    await a.testKeepBusy(false);

    sameGoalsAndChat(before, await snapshot(lua));
    await lua("game.tick_paused=false game.speed=1 rcon.print('ok')");
    await server.keep(save2);
    return { snap: await snapshot(lua), ident: LOAD_OLD ? null : JSON.parse(await lua(IDENTITY)) };
  } catch (error) {
    console.error("server log:", server.log().slice(-3500));
    throw error;
  } finally {
    await server.stop();
  }
}

// What mustn't change however long the game runs: the ledgers' ids and items, the chat (the test engineer's chat gains nothing from the app).
function sameGoalsAndChat(before: Before, after: Before) {
  for (const o of Object.keys(before.engineers)) {
    assert.deepEqual(after.goals[o].map((g: any) => g.id + g.item), before.goals[o].map((g: any) => g.id + g.item), `goals of ${o}`);
    assert.deepEqual(after.chat[o], before.chat[o], `chat of ${o}`);
  }
}

// ---------------------------------------------------------------------------------------------------------------------
// 3. Loading the result again under another version changes nothing.
async function again(first: Before, ident: any) {
  const server = await startServer({ port: 34484, save: save2, ...(LOAD_OLD ? { modDir: OLD_MOD_DIR } : {}), modVersion: LOAD_OLD ? "0.2.42" : "0.2.43" });
  const lua = (code: string) => server.rcon.command("/sc " + code);
  try {
    await lua("rcon.print(1)");
    // Static state only: the engineers keep working while the game runs, so compare right away and ignore inventories.
    const second = await snapshot(lua);
    for (const o of Object.keys(first.engineers)) {
      second.engineers[o].kit = first.engineers[o].kit;
      second.engineers[o].unit = first.engineers[o].unit;
    }
    sameStatic(first, second, "second configuration change");
    // The roster, keys and record shapes themselves are the migration's business: the code under test says so.
    const shape = JSON.parse(await lua(MOD + "local o = {} for k, r in pairs(storage.engineers) do o[#o + 1] = {key = k, id = r.id, owner = r.owner} end table.sort(o, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))"));
    console.log("engineer keys after two configuration changes:", JSON.stringify(shape));
    if (!LOAD_OLD) {
      const IDENTITY =
        MOD + "local o = {schema = storage.schema, next = storage.next_engineer, e = {}} for k, r in pairs(storage.engineers) do o.e[#o.e + 1] = {key = k, id = r.id, owner = r.owner, number = r.number} end " +
        "table.sort(o.e, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))";
      assert.deepEqual(JSON.parse(await lua(IDENTITY)), ident, "the second configuration change leaves schema, ids, numbers and the allocator alone");
      assert.equal((await lua(MOD + "rcon.print(mod('engineer').allocate())")).trim(), "9", "the next id is 9: none is given twice");
    }
  } finally {
    await server.stop();
  }
}

try {
  const built = await build();
  const first = await check(built.before, built.outstanding, built.preA, built.preB);
  await again(first.snap, first.ident);
  console.log(`Migration test passed (${LOAD_OLD ? "0.2.40 loading its own save" : "current mod loading a 0.2.40 save"}).`);
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  if (!process.env.KEEP_SAVES) for (const f of [save1, save2]) rmSync(f, { force: true });
}
