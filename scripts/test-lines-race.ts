// Real-game test of the ore lines' planning racing a goal's column (an intermittent test:autopilot
// failure): the planner snapshots the goals' areas when its stepped work starts, and nothing keeps out of the
// plan until it's published, so a column reserved meanwhile went up where its belts go; building them then
// failed for good after the copper pairs had been moved out of their way. On flat grass with iron, coal and
// copper fields and an energy interface: a goal's area is added over a planned belt after the planning
// started; the finished plan must be found to clash (M.lines_clash, run before publishing) and a new plan
// keep out of it. Then the copper side: a line furnace holding only iron ore doesn't count as making copper
// (bootstrap isn't suppressed), and once the ore lines are given up before they're done, the pairs are
// wanted again (next_goal returns the copper pair).
// Usage: bun run test:lines-race
import { strict as assert } from "node:assert";
import { startServer } from "./factorio";
import { Game } from "../app/src/game";

const server = await startServer({ port: 34446 });
const game = new Game(server.rcon, "test-app");
const lua = (code: string) => server.rcon.command("/sc " + code);
const modLua = (code: string) => server.rcon.command("/sc __ai-engineer__ " + code);
const AP = 'local ap for k,v in pairs(package.loaded) do if k:find("scripts.autopilot") then ap=v end end local rec=storage.engineers[0] ';

// Starts the planning (the snapshot of the goals' areas is taken here); `between` runs after it.
const startPlan = async (between = "") => {
  const r = await modLua(
    AP + 'rec.auto=rec.auto or {fails={},skip={},skipped={}} rec.auto.home={x=-60,y=15} rec.pollution=nil ' +
      'rec.auto.lines_work=ap.lines_plan(rec, ap.survey(rec)) ' + between +
      'rcon.print(rec.auto.lines_work.done and ("done early: "..tostring(rec.auto.lines_work.why)) or "ok")',
  );
  if (r.trim() !== "ok") throw new Error(r);
};
const finishPlan = async () => {
  for (let i = 0; i < 2000; i++) {
    const r = await modLua(AP + 'local w=rec.auto.lines_work for i=1,10 do if w.done then break end ap.lines_step(rec) end rcon.print(w.done and "done" or w.stage)');
    if (r.trim() === "done") return;
  }
  throw new Error("planning never finished");
};

try {
  await lua('rcon.print("ok")');
  await lua('rcon.print("ok")');
  await lua(
    'local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-200,-200},{200,200}}}) do e.destroy() end ' +
      'local t={} for x=-200,200 do for y=-200,200 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) ' +
      'for _,f in pairs({{"iron-ore",-25},{"coal",5},{"copper-ore",35}}) do for x=-80,-61 do for y=f[2],f[2]+19 do ' +
      's.create_entity{name=f[1],position={x+0.5,y+0.5},amount=5000} end end end ' +
      's.create_entity{name="electric-energy-interface",position={-45,-40},force="player"} ' +
      's.create_entity{name="small-electric-pole",position={-42.5,-40.5},force="player"} ' +
      // (A steam engine for the build order's power check: idle, so the load is 0.)
      's.create_entity{name="steam-engine",position={-30,-60},force="player"} ' +
      'game.forces.player.research_all_technologies() rcon.print("ok")',
  );
  await game.testSpawn({ x: -60, y: 60 });
  // (Nothing runs by itself meanwhile: the steps are called here.)
  await lua("game.tick_paused=true rcon.print('ok')");

  // The plan as it comes with nothing in the way: a route belt (off the ore, outside the smelting area)
  // for the goal's area to land on.
  await startPlan();
  await finishPlan();
  const target = JSON.parse(
    await modLua(
      AP + 'local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) local sb=w.plan.box local s=rec.entity.surface local out ' +
        'for _,pl in ipairs(w.plan.places) do local p=pl[2].position ' +
        'local inside=p.x>sb.left_top.x and p.x<sb.right_bottom.x and p.y>sb.left_top.y and p.y<sb.right_bottom.y ' +
        'if not out and pl[1]=="transport-belt" and not inside and s.count_entities_filtered{position=p,type="resource"}==0 then out={x=p.x,y=p.y} end end ' +
        'rec.auto.lines_work=nil rcon.print(helpers.table_to_json(out))',
    ),
  ) as { x: number; y: number };
  console.log("route belt at", JSON.stringify(target));
  const area = `{left_top={x=${target.x - 1.5},y=${target.y - 1.5}},right_bottom={x=${target.x + 1.5},y=${target.y + 1.5}}}`;

  // The race: the planning starts, then a goal's column is reserved over that belt (paused, so nothing
  // builds it; goals.areas counts it all the same).
  await startPlan(
    'storage.goals=storage.goals or {} storage.goals[0]=storage.goals[0] or {next=1,list={}} ' +
      `table.insert(storage.goals[0].list, {id=990, item="race-test", surface="nauvis", status="PAUSED", origin="PLAYER", block={area=${area}}}) `,
  );
  await finishPlan();
  const clash = await modLua(AP + 'local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) rcon.print(tostring(ap.lines_clash(rec, w)))');
  console.log("published? ", clash.trim());
  assert.match(clash, /goal's machines went where/, "the finished plan is found to clash with the column reserved meanwhile");
  // The build order's own step: it isn't published, and is planned again.
  const published = JSON.parse(
    await modLua(
      AP + 'local s=rec.auto s.lines_replans=nil local a, why=ap.ore_lines(rec, ap.survey(rec), false) ' +
        'rcon.print(helpers.table_to_json({replans=s.lines_replans or 0, plan=s.ore_plan~=nil, work=s.lines_work~=nil, why=tostring(why)}))',
    ),
  ) as { replans: number; plan: boolean; work: boolean; why: string };
  console.log("ore_lines:", JSON.stringify(published));
  assert.equal(published.replans, 1, "ore_lines planned again");
  assert.equal(published.plan, false, "the clashing plan wasn't published");
  assert.equal(published.why, "ore lines: planning the layout");

  // Planned again (as ore_lines does on a clash), the column's area is kept out of from the start.
  await startPlan();
  await finishPlan();
  const again = JSON.parse(
    await modLua(
      AP + `local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) local a=${area} local n=0 ` +
        'for _,pl in ipairs(w.plan.places) do local p=pl[2].position ' +
        'if p.x>a.left_top.x-0.5 and p.x<a.right_bottom.x+0.5 and p.y>a.left_top.y-0.5 and p.y<a.right_bottom.y+0.5 then n=n+1 end end ' +
        'rcon.print(helpers.table_to_json({clash=tostring(ap.lines_clash(rec, w)), inside=n}))',
    ),
  ) as { clash: string; inside: number };
  console.log("replanned:", JSON.stringify(again));
  assert.equal(again.clash, "nil", "the new plan fits");
  assert.equal(again.inside, 0, "nothing of the new plan is in the column's area");

  // A goal's area reserved before the planning starts, over one of the fields' drills (a column's growth
  // room, a farm): the fields keep out of it too, so the plan passes the check and nothing goes there.
  const drill = JSON.parse(
    await modLua(
      AP + 'local out for _,pl in ipairs(rec.auto.lines_work.plan.places) do if not out and pl[1]=="electric-mining-drill" then out={x=pl[2].position.x,y=pl[2].position.y} end end ' +
        'rec.auto.lines_work=nil rcon.print(helpers.table_to_json(out))',
    ),
  ) as { x: number; y: number };
  const old = `{left_top={x=${drill.x - 1.5},y=${drill.y - 1.5}},right_bottom={x=${drill.x + 1.5},y=${drill.y + 1.5}}}`;
  await modLua(`table.insert(storage.goals[0].list, {id=991, item="race-test-2", surface="nauvis", status="PAUSED", origin="PLAYER", block={area=${old}}}) rcon.print("ok")`);
  await startPlan();
  await finishPlan();
  const fields = JSON.parse(
    await modLua(
      AP + `local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) local a=${old} local n=0 ` +
        'for _,pl in ipairs(w.plan.places) do local b=ap.place_box(pl) ' +
        'if b.left_top.x<a.right_bottom.x and a.left_top.x<b.right_bottom.x and b.left_top.y<a.right_bottom.y and a.left_top.y<b.right_bottom.y then n=n+1 end end ' +
        'rcon.print(helpers.table_to_json({clash=tostring(ap.lines_clash(rec, w)), inside=n}))',
    ),
  ) as { clash: string; inside: number };
  console.log("with an older area over a drill:", JSON.stringify(drill), JSON.stringify(fields));
  assert.equal(fields.clash, "nil", "the plan fits");
  assert.equal(fields.inside, 0, "no field part in the older area");

  // Another engineer's published plan is as much in the way as a goal's column: engineer #5 (a made record) published an ore plan
  // over the box this plan took meanwhile; the finished plan is found to clash, and planned again it keeps out of it.
  const sibling = JSON.parse(
    await modLua(
      AP + 'local w=rec.auto.lines_work local b=w.plan.box local before=tostring(ap.lines_clash(rec, w)) ' +
        'storage.engineers[5]={id=5,owner=0,entity=rec.entity,auto={ore_plan={box=b}}} local with=tostring(ap.lines_clash(rec, w)) ' +
        'rcon.print(helpers.table_to_json({before=before, with=with}))',
    ),
  ) as { before: string; with: string };
  console.log("a sibling's ore plan over it:", JSON.stringify(sibling));
  assert.equal(sibling.before, "nil", "the plan fits with nobody else planning");
  assert.match(sibling.with, /smelting area goes/, "the finished plan clashes with another engineer's published plan");
  await startPlan();
  await finishPlan();
  const kept = JSON.parse(
    await modLua(
      AP + 'local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) local a, b=storage.engineers[5].auto.ore_plan.box, w.plan.box ' +
        'local over=b.left_top.x<a.right_bottom.x and a.left_top.x<b.right_bottom.x and b.left_top.y<a.right_bottom.y and a.left_top.y<b.right_bottom.y ' +
        'rcon.print(helpers.table_to_json({clash=tostring(ap.lines_clash(rec, w)), overlap=over}))',
    ),
  ) as { clash: string; overlap: boolean };
  console.log("planned again with the sibling's plan there:", JSON.stringify(kept));
  assert.deepEqual(kept, { clash: "nil", overlap: false }, "a new plan keeps out of another engineer's");
  await modLua("storage.engineers[5]=nil rcon.print('ok')");

  // Copper: the plan published, an iron line furnace holding iron ore only.
  const copper = JSON.parse(
    await modLua(
      AP + 'local s=rec.auto local plan=rec.auto.lines_work.plan s.lines_work=nil s.ore_plan=plan rec.built=rec.built or {} local f ' +
        'for _,pl in ipairs(plan.places) do if pl[1]=="stone-furnace" and not f then ' +
        'f=rec.entity.surface.create_entity{name="stone-furnace",position=pl[2].position,force=rec.entity.force} end end ' +
        'rec.built[f.unit_number]=f f.insert{name="iron-ore",count=10} ' +
        'local w=ap.survey(rec) local out={line_furnaces=#w.line_furnaces, iron=ap.producing(w,"iron-plate"), copper=ap.producing(w,"copper-plate")} ' +
        // The pairs: iron's and the coal loop set aside, so the next base goal is the copper pair or what follows it.
        's.skipped["pair:iron-ore"]=true s.skipped["loop:coal"]=true ' +
        'local g=ap.next_goal(rec, w) out.planned=g and (g.kind..":"..g.ore) or "none" ' +
        's.fails.ore_lines=ap.MAX_FAILS g=ap.next_goal(rec, w) out.given_up=g and (g.kind..":"..g.ore) or "none" ' +
        'rcon.print(helpers.table_to_json(out))',
    ),
  ) as { line_furnaces: number; iron: boolean; copper: boolean; planned: string; given_up: string };
  console.log("copper:", JSON.stringify(copper));
  assert.equal(copper.line_furnaces, 1, "the furnace counts as the ore lines'");
  assert.equal(copper.iron, true, "it makes iron plates");
  assert.equal(copper.copper, false, "an iron line furnace doesn't count as making copper");
  assert.equal(copper.planned, "chest:stone", "with ore lines planned, the pairs aren't built: the stone drill is next");
  assert.equal(copper.given_up, "pair:copper-ore", "with the ore lines given up before they were done, the copper pair is built again");
  console.log("LINES RACE TEST PASSED");
} finally {
  await server.stop();
}
