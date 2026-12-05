// Roster management (docs/plans/multi-engineer.md step 5): the per-player cap, creating and removing engineers (what they carry
// comes back, queued craft ingredients included), assignments by (engineer, player) with the access policy, owner-only stop /
// clear / management, two viewers of one engineer. The window can't be opened headless: its create / remove / assign / select
// controls and /ai's commands are the same handlers (roster.command, roster.gui_action), exercised here through test ops.
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";

const MOD =
  "__ai-engineer__ local function mod(n) for k, v in pairs(package.loaded) do if type(k) == 'string' and (k:find('scripts/' .. n, 1, true) or k:find('scripts.' .. n, 1, true)) then return v end end end";

async function main() {
  const server = await startServer({ port: 34500 });
  const lua = (code: string) => server.rcon.command("/sc " + code);
  const raw = async (app: string, op: string, payload: Record<string, unknown> = {}) =>
    JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op, app, ...payload }))) as any;
  // (An empty Lua table is `{}` in JSON: a list that is empty reads as one.)
  const json = async (code: string) => {
    const v = JSON.parse(await lua(MOD + " " + code));
    return v !== null && typeof v === "object" && !Array.isArray(v) && Object.keys(v).length === 0 ? [] : v;
  };
  const APP = "ro-app";
  // A made-up player typing: what they were told.
  const say = async (as: number, text: string) => {
    const r = await raw(APP, "test_say", { as, text });
    assert.equal(r.ok, true, JSON.stringify(r));
    return r as { lines: string[]; error?: string };
  };
  const view = async (as: number) => {
    const r = await raw(APP, "test_view", { as });
    assert.equal(r.ok, true, JSON.stringify(r));
    return r;
  };
  const gui = async (as: number, action: string, arg?: unknown, id?: number) => {
    const r = await raw(APP, "test_gui", { as, action, arg, id });
    assert.equal(r.ok, true, JSON.stringify(r));
    return r;
  };
  const setting = async (name: string, value: unknown) => {
    const got = await lua(MOD + ` settings.global['${name}'] = {value = ${JSON.stringify(value)}} rcon.print(serpent.line(settings.global['${name}'].value))`);
    assert.equal(got.trim(), JSON.stringify(value), `setting ${name}`);
  };
  const owned = async (owner: number) => (await json(`local o = {} for _, id in ipairs(mod('util').engineer_ids(${owner})) do o[#o + 1] = {id = id, n = storage.engineers[id].number} end rcon.print(helpers.table_to_json(o))`)) as Array<{ id: number; n: number }>;
  const events = async (id: number, kind: string) =>
    (await json(`local o = {} for _, e in ipairs(storage.events) do if e.engineer == ${id} and e.kind == '${kind}' then o[#o + 1] = e.data or {} end end rcon.print(helpers.table_to_json(o))`)) as any[];
  try {
    await lua("rcon.print(1)");
    await lua(
      "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end " +
        "local t={} for x=-60,59 do for y=-60,59 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) rcon.print('ok')",
    );
    // Anna (3) and Bob (7) own an app and an engineer each; Cy (9) and Dee (11) have no app.
    await raw(APP, "test_pair", { owner: 3 });
    await raw("ro-bob", "test_pair", { owner: 7 });
    for (const [index, name] of [[3, "Anna"], [7, "Bob"], [9, "Cy"], [11, "Dee"]] as const) assert.equal((await raw(APP, "test_player", { index, name })).ok, true);
    assert.equal((await raw(APP, "test_engineer", { owner: 3, id: 20, name: "Anna One" })).ok, true);
    assert.equal((await raw(APP, "test_engineer", { owner: 7, id: 30, name: "Bob One", position: { x: 20, y: 20 } })).ok, true);
    await setting("ai-engineer-access", "owner");
    await setting("ai-engineer-max-per-player", 3);

    // ---- The cap: three by default; a fourth is refused; lowering it deletes nobody and blocks the next.
    assert.match((await say(3, "create \"Two\"")).lines[0]!, /^made\|.*#2.*Two/);
    assert.match((await say(3, "create \"Three\"")).lines[0]!, /^made\|.*#3.*Three/);
    const fourth = await say(3, "create \"Four\"");
    assert.match(fourth.lines[0]!, /^cap\|/, fourth.lines[0]!);
    assert.deepEqual((await owned(3)).map((e) => e.n), [1, 2, 3], "numbers #1..#3");
    await setting("ai-engineer-max-per-player", 2);
    assert.equal((await owned(3)).length, 3, "lowering the cap deletes nobody");
    assert.match((await say(3, "create \"Again\"")).lines[0]!, /^cap\|/);
    // (Assigned ones aren't counted: Bob has one of his own and may be given more.)
    await setting("ai-engineer-max-per-player", 3);
    const [one, two, three] = (await owned(3)).map((e) => e.id) as [number, number, number];
    assert.ok(one === 20 && two > one && three > two, `ids only grow: ${one} ${two} ${three}`);

    // ---- A guest without an app: nothing without an assignment (owner-only), then chat and watch, never control.
    assert.equal((await view(9)).selected, undefined, "Cy sees nothing to select");
    assert.equal((await view(9)).may[String(one)], false);
    const cy0 = await say(9, "hello there");
    assert.ok(cy0.error || cy0.lines.length, "refused: not Cy's engineer");
    assert.equal((await events(one, "message")).length, 0, "nothing reached the engineer");
    assert.match((await say(9, `assign ${one} Dee`)).lines[0]!, /^only-owner-assign\|Anna/, "a guest can't assign");
    assert.match((await say(3, `assign ${one} Cy`)).lines[0]!, /^assigned\|.*Anna One\|Cy$/);
    assert.deepEqual((await view(9)).usable, [one], "assigned: Cy may use it even with Owner only");
    assert.match((await say(9, `select ${one}`)).lines[0]!, /^selected/);
    assert.equal((await say(9, "walk to the iron")).error, undefined);
    assert.deepEqual((await events(one, "message")).map((e) => e.from), ["Cy"], "Cy's message reached the engineer, by name");
    for (const word of ["stop", "clear", "autopilot", "name Zed"]) assert.match((await say(9, word)).error ?? "", /^owner-only-do\|Anna/, `${word} is the owner's`);
    for (const text of [`remove ${one} confirm`, `unassign ${one} Cy`, "create \"Mine\""]) assert.notEqual((await say(9, text)).lines[0]!, undefined, text);
    assert.equal((await owned(3)).length, 3, "Cy removed and created nothing of Anna's");
    assert.equal((await owned(9)).length, 0, "Cy has no app: no engineer of their own");
    assert.equal((await events(one, "stop")).length + (await events(one, "reset")).length, 0, "no stop or clear reached it");
    assert.equal((await json(`rcon.print(storage.engineers[${one}].chat_gen or 0)`)), 0);

    // ---- Two viewers of one engineer: Cy and Dee both see it and speak to it; Anna reads both in its shared chat.
    await say(3, `assign ${one} Dee`);
    await say(11, `select ${one}`);
    await say(11, "I am here too");
    const log = (await json(`local o = {} for _, l in ipairs(storage.chat_log[${one}] or {}) do if l.by then o[#o + 1] = l.by .. ':' .. l.text end end rcon.print(helpers.table_to_json(o))`)) as string[];
    assert.ok(log.includes("9:walk to the iron") && log.includes("11:I am here too"), `both viewers' lines are in its one conversation: ${log}`);
    assert.deepEqual((await events(one, "message")).map((e) => e.from), ["Cy", "Dee"]);
    assert.deepEqual([(await view(9)).selected, (await view(11)).selected], [one, one]);

    // ---- A guest who also hosts: Bob has an app and his own engineer, and is given Anna's second one.
    await say(3, `assign ${two} Bob`);
    const bob = await view(7);
    assert.deepEqual(bob.usable, [30, two], "his own first, then the one assigned");
    assert.deepEqual([bob.own, bob.selected], [true, 30]);
    assert.match((await say(7, `select ${two}`)).lines[0]!, /^selected-guest/);
    assert.equal((await view(7)).own, false);
    await say(7, "from Bob to Anna's #2");
    assert.deepEqual((await events(two, "message")).map((e) => e.from), ["Bob"]);
    assert.match((await say(7, "stop")).error ?? "", /^owner-only-do\|Anna/, "stop addresses the engineer he selected: not his");
    assert.equal((await events(30, "stop")).length, 0, "and did not stop his own");
    assert.match((await say(7, "select 30")).lines[0]!, /^selected/);
    await say(7, "stop");
    assert.equal((await events(30, "stop")).length, 1, "back on his own, stop is his");

    // ---- Revoking and the blacklist end it at the next read, send or click (an open window checks the same each time).
    assert.match((await say(3, `unassign ${one} Cy`)).lines[0]!, /^took-back\|.*\|Cy/);
    const revoked = await view(9);
    assert.equal(revoked.may[String(one)], false);
    assert.equal(revoked.selected, undefined, "Cy's selection ended");
    const before = (await events(one, "message")).length;
    assert.ok((await say(9, "still there?")).error ?? (await say(9, "x")).lines.length, "refused after the revoke");
    assert.equal((await events(one, "message")).length, before, "nothing sent");
    assert.equal((await view(11)).may[String(one)], true, "Dee's assignment stands");
    await setting("ai-engineer-blacklist", "dee");
    const black = await view(11);
    assert.deepEqual([black.may[String(one)], black.selected], [false, undefined], "the blacklist wins over an assignment");
    await say(11, "blocked");
    assert.equal((await events(one, "message")).length, before, "and its messages go nowhere");
    await setting("ai-engineer-blacklist", "");
    assert.equal((await view(11)).may[String(one)], true, "assigned again by lifting the blacklist");
    await setting("ai-engineer-access", "everyone");
    assert.equal((await view(9)).may[String(one)], true, "the access setting still applies to everyone else");
    await setting("ai-engineer-access", "owner");

    // ---- Owner-only clear, per engineer: Anna clears the one she selected; nothing else moves; a guest's clear is refused.
    await say(3, `select ${two}`);
    await say(3, "clear");
    assert.deepEqual(
      await json(`rcon.print(helpers.table_to_json({storage.engineers[${one}].chat_gen or 0, storage.engineers[${two}].chat_gen or 0, storage.engineers[${three}].chat_gen or 0}))`),
      [0, 1, 0],
    );
    assert.equal((await events(two, "reset")).length, 1);
    assert.equal((await events(one, "reset")).length, 0);
    await say(11, `select ${one}`);
    assert.match((await say(11, "clear")).error ?? "", /^owner-only-do\|Anna/);

    // ---- Two owners: Bob doesn't see, remove or assign Anna's engineers except the one given him.
    assert.match((await say(7, `remove ${three} confirm`)).lines[0]!, /^only-owner-remove\|Anna/);
    assert.match((await say(7, `assign ${three} Cy`)).lines[0]!, /^only-owner-assign\|Anna/);
    assert.deepEqual((await view(7)).usable.includes(three), false);
    assert.equal((await owned(3)).length, 3);

    // ---- Remove: confirmed only; stops its job; what it carries (and the ingredients of queued crafts) comes back; what it
    // built stays; records, selection and grants go; its id is never given again.
    await lua(MOD + ` local e = storage.engineers[${three}].entity e.insert{name='iron-plate', count=20} e.insert{name='copper-plate', count=7} ` +
      `game.surfaces[1].create_entity{name='wooden-chest', position={30, 30}, force='player'} ` +
      `storage.goals[${three}] = {next = 2, list = {{id = 'g1', item = 'iron-gear-wheel'}}} storage.tasks[${three}] = {list = {}} ` +
      `local U = mod('util') U.emit(${three}, 'reminder', {note = 'x'}) rcon.print('ok')`);
    const total = (await json(`rcon.print(storage.engineers[${three}].entity.get_item_count('iron-plate'))`)) as number;
    await lua(MOD + ` local e = storage.engineers[${three}].entity e.begin_crafting{recipe = 'iron-gear-wheel', count = 5} rcon.print(e.crafting_queue_size)`);
    await say(3, `select ${three}`);
    const unconfirmed = await say(3, `remove ${three}`);
    assert.match(unconfirmed.lines[0]!, /^remove-confirm/, "asks first");
    assert.equal((await owned(3)).length, 3, "not removed without the word");
    await say(3, `assign ${three} Cy`);
    assert.match((await say(3, `remove ${three} confirm`)).lines[0]!, /^removed(-dropped)?\|Anna · #3 · Three/);
    const gone = await json(
      `local on = 0 local copper = 0 for _, g in pairs(game.surfaces[1].find_entities_filtered{name = 'item-on-ground'}) do if g.stack.name == 'iron-plate' then on = on + g.stack.count elseif g.stack.name == 'copper-plate' then copper = copper + g.stack.count end end ` +
        `local ev = 0 for _, e in ipairs(storage.events) do if e.engineer == ${three} then ev = ev + 1 end end ` +
        `rcon.print(helpers.table_to_json({rec = storage.engineers[${three}] ~= nil, goals = storage.goals[${three}] ~= nil, tasks = storage.tasks[${three}] ~= nil, ev = ev, grant = (storage.grants or {})[${three}] ~= nil, chest = #game.surfaces[1].find_entities_filtered{name = 'wooden-chest'}, ` +
        `iron = on, copper = copper, chars = #game.surfaces[1].find_entities_filtered{type = 'character'}, sel = (storage.selected or {})[3]}))`,
    );
    assert.deepEqual([gone.rec, gone.goals, gone.tasks, gone.ev, gone.grant], [false, false, false, 0, false], "its records are gone");
    assert.equal(gone.chest, 1, "what was built stays");
    assert.ok(gone.iron >= total, `the carried plates and the queued craft's ingredients (${total}) are on the ground: ${gone.iron}`);
    assert.equal(gone.copper, 7);
    assert.notEqual(gone.sel, three, "selection moved off it");
    assert.equal(gone.chars, 3, "its body is gone (Anna's two, Bob's one)");
    // ---- Delete-last and recreate: the number is made again, the id is new.
    assert.match((await say(3, "create \"Again\"")).lines[0]!, /^made\|.*#3/);
    const again = (await owned(3)).at(-1)!;
    assert.deepEqual([again.n, again.id > three], [3, true], "number #3 again, a new id");
    // A removed #2 is not made again as a second #3: the smallest free number.
    await say(3, `remove ${two} confirm`);
    await say(3, "create \"Mid\"");
    assert.deepEqual((await owned(3)).map((e) => e.n).sort(), [1, 2, 3], "numbers stay one each");
    // The same handlers the window's buttons call: remove is armed by a first click, done by the second.
    await say(3, "select " + one);
    assert.match((await gui(3, "remove", undefined, one)).answer, /^click-again/);
    assert.equal((await owned(3)).length, 3);
    assert.match((await gui(3, "remove", undefined, one)).answer, /^removed/);
    assert.equal((await owned(3)).length, 2);
    assert.match((await gui(3, "create", "Window made")).answer, /^made/);
    assert.match((await say(3, "list")).lines.join("\n"), /list-row\|[> ]\|\d+\|Anna · #\d+ · /);

    // ---- Review round 3 -----------------------------------------------------------------------------------------------------
    // (Room under the cap first: the last one the window made goes.)
    await say(3, `remove ${(await owned(3)).at(-1)!.id} confirm`);
    await say(3, 'create "Zed"');
    const zed = (await owned(3)).at(-1)!.id;
    const first = (await owned(3))[0]!.id;
    const fake = (i: number, n: string) => `{index = ${i}, name = '${n}', surface = game.surfaces[1], position = {x = 0, y = 0}, gui = {screen = {}}}`;

    // H1: filming follows the selected engineer; removing a filmed one lets its viewers go (cameras and timelapses).
    assert.equal(await json(`rcon.print(mod('director').film_engineer(${fake(3, "Anna")}))`), zed, "Anna selected Zed (just made): she films it");
    await say(3, `select ${first}`);
    assert.equal(await json(`rcon.print(mod('director').film_engineer(${fake(3, "Anna")}))`), first, "and the one she selects after");
    await say(3, `select ${zed}`);
    // (One call: the director's own tick drops a camera whose player doesn't exist.)
    const filmed = await json(`local D = mod('director') storage.cams = storage.cams or {} storage.timelapses = storage.timelapses or {} ` +
      `storage.cams[9] = {engineer = ${zed}, x = 0, y = 0} storage.cams[3] = {engineer = ${first}, x = 0, y = 0} ` +
      `storage.timelapses[11] = {engineer = ${zed}, follows = 0, wides = 0, folder = 'f', next = 1e9, interval = 60} storage.timelapses[3] = {engineer = ${first}, follows = 0, wides = 0, folder = 'f', next = 1e9, interval = 60} ` +
      `D.engineer_removed(${zed}) rcon.print(helpers.table_to_json({cam = storage.cams[9] ~= nil, tl = storage.timelapses[11] ~= nil, other_cam = storage.cams[3] ~= nil, other_tl = storage.timelapses[3] ~= nil}))`);
    assert.deepEqual(filmed, { cam: false, tl: false, other_cam: true, other_tl: true }, "its viewers are let go, others' cameras stay");

    // H2: its reservations are not believed after it goes (layout index and revisions), its paused drills restart even when it is dead.
    await lua(MOD + ` local G = mod('goals') storage.layout_index = {nauvis = {stale = true}} storage.rev_before = G.layout_rev('nauvis') ` +
      `local d = game.surfaces[1].create_entity{name = 'burner-mining-drill', position = {40, 40}, force = 'player'} d.disabled_by_script = true ` +
      `storage.engineers[${zed}].pollution_control = {paused = {[1] = d}} storage.engineers[${zed}].entity.die() rcon.print('ok')`);
    assert.match((await say(3, `remove ${zed} confirm`)).lines[0]!, /^removed/, "a dead engineer is removed too");
    const after = await json(`local G = mod('goals') local d = game.surfaces[1].find_entities_filtered{name = 'burner-mining-drill'}[1] ` +
      `rcon.print(helpers.table_to_json({index = storage.layout_index == nil, rev = G.layout_rev('nauvis') > storage.rev_before, drill = d.disabled_by_script}))`);
    assert.deepEqual(after, { index: true, rev: true, drill: false }, "layout index dropped, revisions moved, drill restarted though the body was dead");

    // H3: a removed player's engineers go through the same cleanup, in order; their grants and selection too; viewers' windows refresh.
    await say(3, `assign ${first} Bob`);
    await say(7, `select ${first}`);
    assert.equal(((await raw(APP, "test_player_removed", { index: 7 })) as any).ok, true);
    const gone7 = await json(`rcon.print(helpers.table_to_json({eng = storage.engineers[30] ~= nil, sel = (storage.selected or {})[7] ~= nil, grant = ((storage.grants or {})[${first}] or {})[7] ~= nil, grants_two = ((storage.grants or {})[${two}] or {})[7] ~= nil, app = mod('util').owns_app(7)}))`);
    assert.deepEqual(gone7, { eng: false, sel: false, grant: false, grants_two: false, app: false }, "Bob's engineer, selection, grants and app are gone");
    assert.equal((await owned(3)).length >= 1, true, "Anna's engineers stay");

    // H4: a window sends for the engineer it displays, never redirected; one the player may not use gets nothing.
    await say(3, `assign ${first} Bob`);
    const sent = async (id: number) => (await events(id, "message")).length;
    const [n1, n2] = [await sent(first), await sent(zed)];
    await raw(APP, "test_player", { index: 7, name: "Bob" });
    const stale = await raw(APP, "test_say", { as: 9, text: "from a stale window", window: first });
    assert.match(stale.error, /^stale-window/, "Cy (revoked) sending from a window that still shows it");
    assert.deepEqual([await sent(first), await sent(zed)], [n1, n2], "nothing sent, nothing redirected to anyone else");
    const ok = await raw(APP, "test_say", { as: 3, text: "from the displayed one", window: first });
    assert.equal(ok.error, undefined);
    assert.equal(await sent(first), n1 + 1, "Anna's window for Anna One reaches Anna One, whatever else she had selected");

    // M5: every control and confirmation is bound to the engineer the window displays.
    const [a, b] = [first, (await owned(3))[1]!.id];
    assert.match((await gui(3, "remove", undefined, a)).answer, /^click-again/);
    assert.match((await gui(3, "remove", undefined, b)).answer, /^click-again/, "the second click on another engineer only arms that one");
    assert.equal((await owned(3)).length, 2, "nothing removed");
    assert.match((await gui(9, "remove", undefined, a)).answer, /^only-owner-remove\|Anna/, "a guest's click on it");
    assert.match((await gui(9, "assign", "Dee", a)).answer, /^only-owner-assign/);
    const chat = async (id: number) => json(`rcon.print(storage.engineers[${id}].chat_gen or 0)`) as Promise<number>;
    const [c0a, c0b] = [await chat(a), await chat(b)];
    assert.deepEqual(await json(`local g = mod('gui') local p = ${fake(3, "Anna")} rcon.print(helpers.table_to_json({g.confirm_clear(p, ${a}), g.confirm_clear(p, ${b}), g.confirm_clear(p, ${b})}))`), [false, false, true], "armed on A, clicked on B: only arms B; the second B click confirms");
    await lua(MOD + ` mod('bridge').clear(${fake(9, "Cy")}, ${a}) rcon.print('ok')`);
    assert.equal(await chat(a), c0a, "a guest's clear on it does nothing (owner rechecked right before the change)");
    await lua(MOD + ` mod('bridge').clear(${fake(3, "Anna")}, ${b}) rcon.print('ok')`);
    assert.deepEqual([await chat(a), await chat(b)], [c0a, c0b + 1], "the owner's clears exactly the one named");

    // M6: what an engineer carries is handed back with the native stack transfer (stateful items keep their state); a spill that fails
    // keeps the engineer and everything in it; the real spill is verified.
    await lua(MOD + ` local R = mod('roster') R._dest = R._dest or R.destination R._spill = R._spill or R.spill ` +
      `local chest = game.surfaces[1].create_entity{name = 'steel-chest', position = {-40, -40}, force = 'player'} R.destination = function() return chest.get_inventory(defines.inventory.chest) end ` +
      `local e = storage.engineers[${b}].entity local arm = e.get_inventory(defines.inventory.character_armor)[1] arm.set_stack{name = 'modular-armor'} arm.grid.put{name = 'solar-panel-equipment'} ` +
      `e.insert{name = 'repair-pack', count = 1} for i = 1, #e.get_inventory(defines.inventory.character_main) do local s = e.get_inventory(defines.inventory.character_main)[i] if s.valid_for_read and s.name == 'repair-pack' then s.durability = 5 end end ` +
      `e.insert{name = 'iron-plate', count = 33} rcon.print('ok')`);
    await say(3, `select ${b}`);
    await say(3, `remove ${b} confirm`);
    const stored = await json(`local inv = game.surfaces[1].find_entities_filtered{name = 'steel-chest'}[1].get_inventory(defines.inventory.chest) local o = {plates = inv.get_item_count('iron-plate'), grid = 0, dur = false} ` +
      `local arm = inv.find_item_stack('modular-armor') if arm and arm.grid then for _ in pairs(arm.grid.equipment) do o.grid = o.grid + 1 end end ` +
      `for i = 1, #inv do local s = inv[i] if s.valid_for_read and s.name == 'repair-pack' and s.durability == 5 then o.dur = true end end rcon.print(helpers.table_to_json(o))`);
    assert.deepEqual([stored.plates >= 33, stored.grid, stored.dur], [true, 1, true], `armor keeps its grid, the pack its durability, the plates come back: ${JSON.stringify(stored)}`);
    assert.equal((await owned(3)).length, 1, "removed");
    // A spill that fails (no owner to hand back to; nothing can be put down): nothing is lost and the engineer stays.
    await say(3, 'create "Keep"');
    const keep = (await owned(3)).at(-1)!.id;
    await lua(MOD + ` local R = mod('roster') R.destination = function() return nil end R.spill = function() return false end storage.engineers[${keep}].entity.insert{name = 'coal', count = 11} rcon.print('ok')`);
    const coal = () => json(`rcon.print(storage.engineers[${keep}] and storage.engineers[${keep}].entity.get_item_count('coal') or -1)`);
    assert.match((await say(3, `remove ${keep} confirm`)).lines[0]!, /^remove-failed\|.*\|\d+/, "told why");
    assert.equal(await coal(), 11, "the engineer and its coal are still there");
    assert.equal(await json(`rcon.print(tostring(storage.engineers[${keep}] ~= nil and storage.goals ~= nil))`), true as any);
    // The real spill, verified: it puts the stack on the ground.
    await lua(MOD + ` local R = mod('roster') R.spill = R._spill rcon.print('ok')`);
    assert.match((await say(3, `remove ${keep} confirm`)).lines[0]!, /^removed-dropped\|.*\|0\|\d+$/);
    assert.equal(await json(`local n = 0 for _, g in pairs(game.surfaces[1].find_entities_filtered{name = 'item-on-ground'}) do if g.stack.name == 'coal' then n = n + g.stack.count end end rcon.print(n)`), 11, "all of it is on the ground");
    await lua(MOD + ` local R = mod('roster') R.destination = R._dest rcon.print('ok')`);


    // Final review: a deleted player's engineer whose things can be put nowhere is emptied into a chest, never cleared; if even that
    // fails it stays whole.
    assert.equal((await raw(APP, "test_engineer", { owner: 15, id: 90, name: "Rescue", position: { x: -20, y: 30 } })).ok, true);
    const give = `local e = storage.engineers[90].entity local arm = e.get_inventory(defines.inventory.character_armor)[1] arm.set_stack{name = 'modular-armor'} arm.grid.put{name = 'solar-panel-equipment'} e.insert{name = 'iron-plate', count = 77}`;
    await lua(MOD + ` local R = mod('roster') R._dest = R._dest or R.destination R._spill = R._spill or R.spill R._rescue = R._rescue or R.rescue_chest ${give} ` +
      `R.destination = function() return nil end R.spill = function() return false end R.rescue_chest = function() return nil end ` +
      `storage.engineers[90].entity.get_inventory(defines.inventory.character_main) rcon.print('ok')`);
    const plates = () => json(`rcon.print(storage.engineers[90] and storage.engineers[90].entity.get_item_count('iron-plate') or -1)`);
    { const r15 = (await raw(APP, "test_player_removed", { index: 15 })) as any; assert.equal(r15.ok, true, JSON.stringify(r15)); }
    assert.equal(await plates(), 77, "no chest could be made: the engineer stays with everything (nothing cleared)");
    await lua(MOD + ` local R = mod('roster') R.rescue_chest = R._rescue rcon.print('ok')`);
    { const r15 = (await raw(APP, "test_player_removed", { index: 15 })) as any; assert.equal(r15.ok, true, JSON.stringify(r15)); }
    const rescued = await json(`local o = {gone = storage.engineers[90] == nil, plates = 0, grid = 0} for _, c in pairs(game.surfaces[1].find_entities_filtered{name = 'steel-chest', position = {-20, 30}, radius = 14}) do local inv = c.get_inventory(defines.inventory.chest) o.plates = o.plates + inv.get_item_count('iron-plate') local a = inv.find_item_stack('modular-armor') if a and a.grid then for _ in pairs(a.grid.equipment) do o.grid = o.grid + 1 end end end rcon.print(helpers.table_to_json(o))`);
    assert.deepEqual([rescued.gone, rescued.plates >= 77, rescued.grid], [true, true, 1], `emptied into a chest, state kept: ${JSON.stringify(rescued)}`);
    await lua(MOD + ` local R = mod('roster') R.destination = R._dest R.spill = R._spill rcon.print('ok')`);

    // L7: the picker is refreshed for everyone when the roster changes (the revision moves), and replies are locale keys.
    const rev = async () => json(`rcon.print(storage.roster_rev or 0)`) as Promise<number>;
    const r0 = await rev();
    await say(3, 'create "Fresh"');
    assert.ok((await rev()) > r0, "a roster revision for the other viewers' pickers");
    console.log("Roster test passed.");
  } finally {
    await server.stop();
  }
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
