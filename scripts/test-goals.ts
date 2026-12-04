// Real-game test of goals: with keep-busy off, the owner's goal to automate electronic circuits is planned,
// built (assemblers on power, fed by the engineer) and only counted done once the circuits really come out.
// Power is an electric energy interface, so this tests goals rather than the steam build order.
// Usage: bun run test:goals
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game } from "../app/src/game";

const SPEED = Number(process.env.SPEED ?? 10);

// Its own ports, so it can run alongside test:autopilot.
const server = await startServer({ spaceAge: !!process.env.TEST_SPACE_AGE, port: 34420 });
const game = new Game(server.rcon, "test-app");
const lua = (code: string) => server.rcon.command("/sc " + code);
const tool = async (name: string, args: Record<string, unknown> = {}) => {
  const r = await game.tool(name, args);
  if (!r.ok) throw new Error(`${name} failed: ${r.error}`);
  return r.result as any;
};
const gameMinutes = async () => Number(await lua("rcon.print(game.tick)")) / 3600;

try {
  await lua('rcon.print("ok")');
  await lua('rcon.print("ok")');
  // A flat area with no ore or biters, power from an energy interface and one pole, and the research
  // assemblers need (the goal's research is checked in test:game and its plan; here it's about building).
  await lua(
    'local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do e.destroy() end ' +
      'local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) ' +
      'local eei=s.create_entity{name="electric-energy-interface",position={-12,-12},force="player"} ' +
      'eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ' +
      's.create_entity{name="small-electric-pole",position={-10.5,-10.5},force="player"} ' +
      'local f=game.forces.player for _,n in pairs({"steam-power","electronics","automation-science-pack","automation","logistics"}) do f.technologies[n].researched=true end ' +
      'f.chart(s,{{-96,-96},{96,96}}) rcon.print("ready")',
  );
  await game.testSpawn({ x: 0, y: 0 });
  // Materials for the machines and their feed (the base would supply plates; there's none here).
  await lua(
    'local e=game.surfaces[1].find_entities_filtered{type="character"}[1] ' +
      'for _,i in pairs({{"iron-plate",600},{"copper-plate",600},{"wood",40}}) do e.insert{name=i[1],count=i[2]} end',
  );
  let after = (await game.poll(0)).seq ?? 0;
  await lua(`game.speed=${SPEED}`);

  const goal = await tool("goal", { item: "electronic-circuit", per_minute: 15 });
  console.log("goal:", JSON.stringify(goal, null, 1));
  assert.equal(goal.status, "ACTIVE");
  const started = await gameMinutes();
  let done: any = null;
  let last = "";
  while (!done) {
    await Bun.sleep(2000);
    const poll = await game.poll(after);
    for (const item of poll.items ?? []) {
      after = Math.max(after, item.id);
      if (item.kind === "goal_done" || item.kind === "goal_blocked") done = item;
    }
    const seen = await tool("observe", { radius: 32 });
    const line = `${seen.engineer.job?.doing ?? "-"} | ${(seen.engineer.goals ?? []).join(" / ")}`;
    const minutes = (await gameMinutes()) - started;
    if (line !== last) console.log(`[${minutes.toFixed(1)} min] ${line}`);
    last = line;
    if (minutes > 20) throw new Error("The goal wasn't done within 20 game minutes");
  }
  console.log("event:", JSON.stringify(done));
  assert.equal(done.kind, "goal_done", JSON.stringify(done.data));
  const status = await tool("goal", { action: "status", id: goal.id });
  console.log("status:", JSON.stringify(status, null, 1));
  assert.equal(status.status, "COMPLETE");
  const measured = Number(String(status.tasks.at(-1)).match(/now ([\d.]+)\/s/)?.[1]) * 60;
  assert.ok(measured >= 12, `measured ${measured}/min (a second ${measured / 60})`);
  // The machines are the engineer's, on power, and the circuits collect in the chest.
  const built = JSON.parse(
    await lua(
      'local s=game.surfaces[1] local c={assemblers=0,powered=0,chest=0} ' +
        'for _,a in pairs(s.find_entities_filtered{type="assembling-machine"}) do c.assemblers=c.assemblers+1 ' +
        'if a.is_connected_to_electric_network() then c.powered=c.powered+1 end end ' +
        'for _,ch in pairs(s.find_entities_filtered{name="wooden-chest"}) do c.chest=c.chest+ch.get_item_count("electronic-circuit") end ' +
        'c.links=0 for _,i in pairs(s.find_entities_filtered{name="inserter"}) do local p,d=i.pickup_target,i.drop_target ' +
        'if p and d and p.type=="assembling-machine" and d.type=="assembling-machine" and p.get_recipe().name=="copper-cable" then c.links=c.links+1 end end ' +
        'rcon.print(helpers.table_to_json(c))',
    ),
  );
  console.log("built:", JSON.stringify(built));
  assert.ok(built.assemblers >= 2 && built.powered === built.assemblers, "cable and circuit assemblers on power");
  assert.ok(built.chest > 0, "circuits collect in the output chest");
  assert.equal(built.links, 1, "an inserter passes cable from its assembler straight into the circuit assembler");
  // Keep-busy is off: nothing of its own was started.
  const all = await tool("goal", { action: "status" });
  assert.equal(all.goals.length, 1, "no goals besides the owner's");
  // A paused goal stops its work; resumed, it carries on (and stays complete).
  assert.equal((await tool("goal", { action: "pause", id: goal.id })).status, "PAUSED");
  const poll = await game.poll(after);
  assert.ok(!poll.autopilot, "nothing left to do while paused");
  assert.equal((await tool("goal", { action: "resume", id: goal.id })).status, "COMPLETE");

  // Smelting beyond plates: military science needs steel and bricks, made in furnaces the engineer fuels
  // and feeds, with the bricks passed straight to the wall assembler. Its research is done here, and the
  // circuits goal paused so the engineer isn't busy feeding both.
  await tool("goal", { action: "pause", id: goal.id });
  await lua(
    'local f=game.forces.player for _,n in pairs({"logistic-science-pack","steel-processing","military","military-2","stone-wall","military-science-pack"}) do f.technologies[n].researched=true end ' +
      'local e=game.surfaces[1].find_entities_filtered{type="character"}[1] ' +
      'for _,i in pairs({{"iron-plate",600},{"copper-plate",200},{"coal",300},{"stone",400}}) do e.insert{name=i[1],count=i[2]} end rcon.print("ok")',
  );
  const military = await tool("goal", { item: "military-science-pack", per_minute: 5 });
  console.log("goal military:", JSON.stringify(military, null, 1));
  assert.equal(military.status, "ACTIVE", String(military.reason));
  const milStarted = await gameMinutes();
  done = null;
  while (!done) {
    await Bun.sleep(2000);
    const poll = await game.poll(after);
    for (const item of poll.items ?? []) {
      after = Math.max(after, item.id);
      if ((item.kind === "goal_done" || item.kind === "goal_blocked") && item.data?.goal === military.id) done = item;
    }
    const seen = await tool("observe", { radius: 32 });
    const line = `${seen.engineer.job?.doing ?? "-"} | ${(seen.engineer.goals ?? []).join(" / ")}`;
    const minutes = (await gameMinutes()) - milStarted;
    if (line !== last) console.log(`[${minutes.toFixed(1)} min] ${line}`);
    last = line;
    if (minutes > 30) throw new Error("The military science goal wasn't done within 30 game minutes");
  }
  console.log("event:", JSON.stringify(done));
  assert.equal(done.kind, "goal_done", JSON.stringify(done.data));
  const smelted = JSON.parse(
    await lua(
      'local s=game.surfaces[1] local c={steel=0,brick=0,fueled=0,furnaces=0,brick_link=0,packs=0} ' +
        'for _,f in pairs(s.find_entities_filtered{type="furnace"}) do c.furnaces=c.furnaces+1 ' +
        'if f.get_fuel_inventory().get_item_count("coal")>0 then c.fueled=c.fueled+1 end ' +
        'if f.products_finished>0 then local r=f.get_recipe() or f.previous_recipe local n=r and (r.name or (r.prototype and r.prototype.name)) ' +
        'if f.get_item_count("steel-plate")>0 or n=="steel-plate" then c.steel=c.steel+1 end ' +
        'if f.get_item_count("stone-brick")>0 or n=="stone-brick" then c.brick=c.brick+1 end end end ' +
        'for _,i in pairs(s.find_entities_filtered{name="inserter"}) do local p,d=i.pickup_target,i.drop_target ' +
        'if p and d and p.type=="furnace" and d.type=="assembling-machine" and d.get_recipe().name=="stone-wall" then c.brick_link=c.brick_link+1 end end ' +
        'for _,ch in pairs(s.find_entities_filtered{name="wooden-chest"}) do c.packs=c.packs+ch.get_item_count("military-science-pack") end ' +
        'rcon.print(helpers.table_to_json(c))',
    ),
  );
  console.log("smelted:", JSON.stringify(smelted));
  assert.ok(smelted.steel >= 1 && smelted.brick >= 1, "steel and brick furnaces have smelted");
  assert.ok(smelted.fueled === smelted.furnaces, "every furnace has fuel");
  assert.ok(smelted.brick_link >= 1, "an inserter passes bricks from a furnace into the wall assembler");
  assert.ok(smelted.packs > 0, "military science collects in the output chest");
  // Stone isn't wasted: a stone-wall goal (bricks into walls) started while the engineer holds plenty of bricks: the brick furnace's raw input is
  // not refilled (no stone mined for it) and the wall assembler is given bricks by hand instead. (The finished military goal is no longer fed.)
  await lua(
    'local s=game.surfaces[1] local c=s.find_entities_filtered{type="character"}[1] ' +
      'c.remove_item{name="stone",count=100000} c.insert{name="stone-brick",count=600} c.insert{name="iron-plate",count=200} c.insert{name="copper-plate",count=100} rcon.print("bricks")',
  );
  const wallGoal = await tool("goal", { item: "stone-wall", per_minute: 10 });
  assert.equal(wallGoal.status, "ACTIVE", `the stone-wall goal was planned: ${JSON.stringify(wallGoal)}`);
  const stoneBefore = Number(await lua('rcon.print(game.surfaces[1].find_entities_filtered{type="character"}[1].get_item_count("stone"))'));
  let fed = false;
  for (let i = 0; i < 150 && !fed; i++) {
    await Bun.sleep(2000);
    fed = (await lua(
      'local s=game.surfaces[1] local n=0 for _,m in pairs(s.find_entities_filtered{type="assembling-machine",force="player"}) do local r=m.get_recipe() ' +
        'if r and r.name=="stone-wall" then n=n+m.get_inventory(defines.inventory.assembling_machine_input).get_item_count("stone-brick") end end rcon.print(n>0 and "yes" or "no")',
    )) === "yes";
  }
  const stoneAfter = Number(await lua('rcon.print(game.surfaces[1].find_entities_filtered{type="character"}[1].get_item_count("stone"))'));
  const furnaceStone = Number(await lua('local n=0 for _,f in pairs(game.surfaces[1].find_entities_filtered{type="furnace",force="player"}) do n=n+f.get_item_count("stone") end rcon.print(n)'));
  const ledger = fed ? "" : await lua(
    '__ai-engineer__ local o={} for _,g in pairs(storage.goals[0].list) do o[#o+1]=g.id.." "..g.item.." "..g.status.." "..tostring(g.reason):sub(1,160) end ' +
      'local r=storage.engineers[0] o[#o+1]="job="..tostring(r.job and r.job.describe).." auto="..tostring(r.auto and r.auto.note) rcon.print(table.concat(o," | "))');
  assert.ok(fed, `the wall assembler was given bricks from the engineer's stock (goals: ${ledger})`);
  assert.ok(stoneAfter <= stoneBefore && furnaceStone === 0, `no stone was mined or put into the brick furnace while bricks are held (inventory ${stoneBefore} -> ${stoneAfter}, furnaces hold ${furnaceStone})`);
  // Lab chains: a lab placed one gap from another says where the link inserter goes; with it placed, packs put into the first lab reach the second
  // and both research.
  await lua(
    'local s=game.surfaces[1] local f=game.forces.player s.create_entity{name="lab",position={-4.5,40.5},force=f} ' +
      's.create_entity{name="small-electric-pole",position={-6.5,42.5},force=f} ' +
      'local c=s.find_entities_filtered{type="character"}[1] c.insert{name="lab",count=1} c.insert{name="inserter",count=2} ' +
      'c.insert{name="automation-science-pack",count=60} f.technologies["logistic-science-pack"].researched=false rcon.print("chain")',
  );
  const second = await tool("place", { item: "lab", x: -4.5, y: 44.5 });
  console.log("second lab:", JSON.stringify(second));
  let chainNote = "";
  for (let i = 0; i < 40 && !chainNote; i++) {
    await Bun.sleep(1500);
    const poll = await game.poll(after);
    for (const item of poll.items ?? []) {
      after = Math.max(after, item.id);
      const text = JSON.stringify(item);
      if (/place an inserter at/.test(text)) chainNote = text;
    }
    if (!chainNote && (await lua('rcon.print(#game.surfaces[1].find_entities_filtered{type="lab",force="player",position={-4.5,44.5},radius=1})')) === "1") {
      chainNote = JSON.stringify(second);
    }
  }
  assert.match(chainNote, /place an inserter at/, "placing a lab one gap from another says where the inserter goes");
  await tool("place", { item: "inserter", x: -4.5, y: 42.5, direction: "north" });
  await tool("insert", { x: -4.5, y: 40.5, item: "automation-science-pack", count: 40 });
  await tool("research", { technology: "logistic-science-pack" });
  let chained = false;
  for (let i = 0; i < 60 && !chained; i++) {
    await Bun.sleep(1500);
    chained = (await lua(
      'local s=game.surfaces[1] local a=s.find_entities_filtered{type="lab",position={-4.5,40.5},radius=1}[1] local b=s.find_entities_filtered{type="lab",position={-4.5,44.5},radius=1}[1] ' +
        'local ok=a and b and b.get_inventory(defines.inventory.lab_input).get_item_count("automation-science-pack")>0 and b.status==defines.entity_status.working ' +
        'rcon.print(ok and "yes" or "no")',
    )) === "yes";
  }
  assert.ok(chained, "the second lab, fed only through the inserter from the first, holds packs and researches");
  // Research by goal, not bulk inserts: while a goal makes military science, the first insert of it into a lab answers with a pointer to the
  // goal; the same insert asked again (the owner's explicit request) goes through.
  await lua(
    'local s=game.surfaces[1] local lab=s.create_entity{name="lab",position={-4.5,30.5},force="player"} ' +
      's.create_entity{name="small-electric-pole",position={-6.5,30.5},force="player"} ' +
      'game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="military-science-pack",count=10} rcon.print("lab")',
  );
  const first = await game.tool("insert", { x: -4.5, y: 30.5, item: "military-science-pack", count: 5 });
  assert.ok(first.ok, "the insert goes ahead: " + JSON.stringify(first));
  assert.match(JSON.stringify(first.result), /makes military-science-pack: a science goal keeps labs supplied/, "the result carries the advisory pointing to the goal");
  // (Packs reached the lab: nothing was refused, so the owner's explicit request is honoured at once, and an internal feeding step has no advisory.)
  let inLab = 0;
  for (let i = 0; i < 40 && inLab < 5; i++) {
    await Bun.sleep(1000);
    inLab = Number(await lua('rcon.print(game.surfaces[1].find_entities_filtered{type="lab",position={-4.5,30.5},radius=1}[1].get_inventory(defines.inventory.lab_input).get_item_count("military-science-pack"))'));
  }
  assert.ok(inLab >= 5, `the packs reached the lab (${inLab})`);
  console.log("GOALS TEST PASSED");
} catch (error) {
  console.error(server.log().slice(-3000));
  throw error;
} finally {
  await server.stop();
}
