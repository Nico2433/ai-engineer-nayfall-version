// A model per engineer (docs/plans/multi-engineer.md step 7, protocol 8): each engineer has its own model (`rec.model`), the app
// has a default (what new engineers start with); `/ai model` addresses the selected own engineer, `default` and `all` the other
// scopes; the window's list acts on the engineer it displays; requests and acknowledgements go by engineer id; only an engineer's
// owner may change it; a new engineer copies the default.
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game } from "./lib/game";

const MOD = "__ai-engineer__";

async function main() {
  const server = await startServer({ port: 34510 });
  const lua = (code: string) => server.rcon.command("/sc " + code);
  const raw = async (app: string, op: string, payload: Record<string, unknown> = {}) => JSON.parse(await server.rcon.command("/aie " + JSON.stringify({ op, app, ...payload }))) as any;
  const a = new Game(server.rcon, "mo-a");
  const b = new Game(server.rcon, "mo-b");
  const say = async (as: number, text: string) => {
    const r = await raw("mo-a", "test_say", { as, text });
    assert.equal(r.ok, true, JSON.stringify(r));
    return r as { lines: string[]; error?: string };
  };
  // `/ai model <text>` typed by player `as`: what they were told.
  const model = async (as: number, name?: string, extra: Record<string, unknown> = {}) => {
    const r = await raw("mo-a", "test_model", { as, ...(name !== undefined ? { name } : {}), ...extra });
    assert.equal(r.ok, true, JSON.stringify(r));
    return String(r.answer);
  };
  const entry = (name: string, provider: string, model: string) => ({ name, label: `${provider} ${model}`, provider, provider_label: provider, model, model_label: model });
  const catalog = [entry("m1", "prov-a", "one"), entry("m2", "prov-a", "two"), entry("m3", "prov-b", "three")];
  // (A refused call throws in the harness' Game: the message, or undefined when it was accepted.)
  const refused = async (p: Promise<unknown>) => p.then(() => undefined, (e: Error) => e.message);
  const eng = async (g: Game, i: number) => (await g.roster()).engineers![i]!;
  try {
    await lua("rcon.print(1)");
    await lua("local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end rcon.print('ok')");
    assert.equal((await raw("mo-a", "test_pair", { owner: 3 })).ok, true);
    assert.equal((await raw("mo-b", "test_pair", { owner: 7 })).ok, true);
    for (const [index, name] of [[3, "Anna"], [7, "Bob"], [11, "Dee"]] as const) assert.equal((await raw("mo-a", "test_player", { index, name })).ok, true);
    assert.equal((await raw("mo-a", "test_engineer", { owner: 3, id: 20, name: "A1" })).ok, true);
    assert.equal((await raw("mo-a", "test_engineer", { owner: 3, id: 21, name: "A2", position: { x: 10, y: 0 } })).ok, true);
    assert.equal((await raw("mo-b", "test_engineer", { owner: 7, id: 30, name: "B1", position: { x: 20, y: 0 } })).ok, true);
    assert.equal((await lua(`${MOD} settings.global['ai-engineer-access'] = {value = 'owner'} rcon.print('ok')`)).trim(), "ok");

    // Protocol 8: the mod says so and refuses a 7.
    assert.equal((await a.hello()).protocol, 8);
    const p7 = await a.rawCall("roster", { protocol: 7, pairing: (await a.hello()).pairing, session: (await a.hello()).session });
    assert.match(String(p7.error), /^Protocol mismatch/, "a protocol 7 app is refused");

    // Before the app published anything: nothing to choose from; engineers have no model of their own (migration: they follow the default).
    assert.match(await model(3, "m2"), /hasn't sent its list of models/);
    await a.models({ catalog, default: "m1" });
    await b.models({ catalog: [entry("x1", "prov-x", "one"), entry("x2", "prov-x", "two")], default: "x1" });
    let roster = await a.roster();
    assert.equal(roster.default_model, "m1");
    assert.deepEqual(roster.engineers!.map((e) => [e.id, e.model_active, e.model_request]), [[20, undefined, undefined], [21, undefined, undefined]], "no own model: the default's");
    assert.match(await model(3), / one: one \(active\)/, "the list marks the default as the engineer's");

    // `/ai model <name>`: the selected own engineer (the first until another is selected); never the default or the other one.
    assert.match(await model(3, "m2"), /A1: switching to prov-a two/i);
    let [e20, e21] = [await eng(a, 0), await eng(a, 1)];
    assert.equal(e20.model_request?.name, "m2");
    assert.equal(e21.model_request, undefined, "the other engineer is untouched");
    assert.equal((await a.roster()).default_request, undefined, "and so is the default");
    assert.match(await model(3, "m2"), /A1: switching/i, "the same choice again is still a request while it is pending");
    assert.equal((await say(3, "select 21")).lines[0], "selected|Anna · #2 · A2");
    assert.match(await model(3, "prov-b three"), /A2: switching to prov-b three/i);
    [e20, e21] = [await eng(a, 0), await eng(a, 1)];
    assert.deepEqual([e20.model_request?.name, e21.model_request?.name], ["m2", "m3"], "each engineer has its own request");
    const id21 = e21.model_request!.id;

    // `default` and `all`.
    assert.match(await model(3, "default m1"), /Already the default/, "m1 is the published default");
    assert.match(await model(3, "default m2"), /default model for new engineers will be prov-a two/);
    assert.equal((await a.roster()).default_request?.name, "m2");
    assert.deepEqual([(await eng(a, 0)).model_request?.name, (await eng(a, 1)).model_request?.name], ["m2", "m3"], "default touches no engineer");
    assert.match(await model(3, "all m1"), /Switching 2 engineers to prov-a one/);
    const [r20, r21] = [(await eng(a, 0)).model_request!, (await eng(a, 1)).model_request!];
    assert.deepEqual([r20.name, r21.name], ["m1", "m1"]);
    assert.ok(r21.id > id21, "a newer request replaces the older one of that engineer");

    // Acknowledgements go by engineer id; the default's by the models op. A wrong id acknowledges nothing; another owner can't.
    await a.engineerModel({ engineer: 20, active: "m1", ack: r20.id + 1000 });
    assert.deepEqual((await eng(a, 0)).model_request, r20, "a wrong id doesn't acknowledge it");
    await a.engineerModel({ engineer: 20, active: "m1", ack: r20.id });
    [e20, e21] = [await eng(a, 0), await eng(a, 1)];
    assert.deepEqual([e20.model_active, e20.model_request, e21.model_request?.id], ["m1", undefined, r21.id], "only engineer 20's request is cleared");
    assert.ok(await refused(a.engineerModel({ engineer: 21, active: "m2", pending: "nope" })), "a pending model the app doesn't offer is refused");
    assert.ok(await refused(a.engineerModel({ engineer: 21, active: "bad name!" })));
    assert.ok(await refused(b.engineerModel({ engineer: 21, active: "x1" })), "another owner's engineer");
    assert.match(String(await refused(b.engineerModel({ engineer: 21, active: "x1" }))), /^Not your engineer/);
    await a.engineerModel({ engineer: 21, active: "m2", pending: "m1", error: "[color=red]boom[/color]" });
    const mirror = await eng(a, 1);
    assert.deepEqual([mirror.model_active, mirror.model_pending, mirror.model_request?.id], ["m2", "m1", r21.id], "the host's own state is mirrored");
    await a.models({ catalog, default: "m1", ack: (await a.roster()).default_request!.id });
    assert.equal((await a.roster()).default_request, undefined, "the default's request is acknowledged by the models op");
    await a.models({ catalog, default: "m2" });
    assert.equal((await a.roster()).default_model, "m2");

    // Another owner has her own: Bob's choices reach only his engineer; Anna's guest selection can't change a model.
    assert.equal((await raw("mo-b", "test_model", { as: 7, name: "x2" })).ok, true);
    assert.equal((await eng(b, 0)).model_request?.name, "x2");
    assert.equal((await eng(a, 0)).model_request, undefined, "Anna's engineers don't see Bob's request");
    assert.match(await model(7, "m1"), /no (provider or )?model called "m1"/, "Anna's models aren't Bob's");
    assert.equal((await say(3, "assign 21 Bob")).error, undefined);
    // (Bob's app is mo-b: the typed command runs against his own catalog.)
    const bobSays = await raw("mo-b", "test_say", { as: 7, text: "select 21" });
    assert.match(bobSays.lines[0], /^selected-guest/);
    const answer = String((await raw("mo-b", "test_model", { as: 7, name: "x1" })).answer);
    assert.match(answer, /Only Anna can choose the model of Anna · #2 · A2/, "an assigned engineer's model is its owner's");
    assert.match(String((await raw("mo-b", "test_model", { as: 7, name: "default x2" })).answer), /default model/, "his default and all stay his own");
    assert.match(String((await raw("mo-b", "test_model", { as: 7, name: "x2", id: 21, exact: true })).answer), /Only an engineer's owner can choose its model/, "a window can't pick for one that isn't his");

    // The window's pick is exact, for the displayed engineer; a guest or a stranger is refused; a name that isn't offered too.
    assert.match(await model(3, "m3", { exact: true, id: 20 }), /A1: switching to prov-b three/i);
    assert.equal((await eng(a, 0)).model_request?.name, "m3");
    assert.match(await model(3, "nope", { exact: true, id: 20 }), /no model called "nope"/);
    assert.match(await model(11, "m1", { exact: true, id: 20 }), /Only the owner of a paired AI Engineer app/);

    // A new engineer starts with the default (its own from then on); removing one takes its model with it.
    assert.match((await say(3, 'create "A3"')).lines[0]!, /^made\|/);
    const made = (await a.roster()).engineers!.at(-1)!;
    assert.equal(made.model_active, "m2", "a new engineer copies the app's default");
    await a.models({ catalog, default: "m3" });
    assert.equal((await a.roster()).engineers!.at(-1)!.model_active, "m2", "and keeps it when the default moves on");
    assert.match((await say(3, `remove ${made.id} confirm`)).lines[0]!, /^removed/);
    assert.equal((await a.roster()).engineers!.some((e) => e.id === made.id), false);

    // A request stays until the app answers it: a model missing from the list (it may only not be found yet) doesn't drop it; the app
    // acknowledges or refuses every request itself. Re-pairing drops what was pending but keeps each engineer's confirmed model.
    await a.models({ catalog, default: "m1" });
    assert.match(await model(3, "m3"), /switching/i, "(the selection fell back to #1 when #3 went)");
    assert.match(await model(3, "default m3"), /default model/);
    await a.models({ catalog: catalog.slice(0, 2), default: "m1" });
    const kept = [(await eng(a, 0)).model_request?.name, (await a.roster()).default_request?.name];
    assert.deepEqual(kept, ["m3", "m3"], "the requests wait for the app's answer");
    await a.engineerModel({ engineer: 20, active: "m2", pending: "m1" });
    assert.equal((await eng(a, 0)).model_pending, "m1");
    // A model its host can't make is told as it is, marked unavailable (not the default in its place).
    await a.engineerModel({ engineer: 20, active: "ghost-model", unavailable: true });
    assert.deepEqual([(await eng(a, 0)).model_active, (await eng(a, 0) as any).model_unavailable], ["ghost-model", true]);
    await a.engineerModel({ engineer: 20, active: "m2" });
    assert.equal((await eng(a, 0) as any).model_unavailable, undefined);

    // Models and requests are dropped with the pairing (one owner, one app).
    assert.equal((await raw("mo-c", "test_pair", { owner: 3 })).ok, true);
    assert.equal((await new Game(server.rcon, "mo-c").roster()).models_known, undefined, "a new pairing starts with nothing published");
    const after = (await new Game(server.rcon, "mo-c").roster()).engineers![0]!;
    assert.deepEqual([after.model_request, after.model_pending, after.model_active], [undefined, undefined, "m2"], "pending and requests go with the pairing, the confirmed model stays");
    console.log("Models test passed.");
  } finally {
    await server.stop();
  }
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
