//! The ore lines' planning racing a goal's column: the planner
//! snapshots the goals' areas when its stepped work starts, and nothing keeps out of the plan until it's published, so a column
//! reserved meanwhile went up where its belts go; building them then failed for good after the copper pairs had been moved out of
//! their way. On flat grass with iron, coal and copper fields and an energy interface: a goal's area is added over a planned belt
//! after the planning started; the finished plan must be found to clash (M.lines_clash, run before publishing) and a new plan keep
//! out of it. Then the copper side: a line furnace holding only iron ore doesn't count as making copper (bootstrap isn't
//! suppressed), and once the ore lines are given up before they're done, the pairs are wanted again (next_goal returns the copper
//! pair). Also another engineer's published plan.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_server("lines-race", StartOptions::port(ports::LINES_RACE), body).await
}

const AP: &str = "local ap = mod('autopilot') local rec=storage.engineers[0] ";

async fn m(server: &Server, code: &str) -> R<String> {
    server.mod_lua(&format!("{AP}{code}")).await
}

async fn mj(server: &Server, code: &str) -> R<Value> {
    let t = m(server, code).await?;
    serde_json::from_str(&t).map_err(|e| format!("not JSON ({e}): {t}"))
}

/// Starts the planning (the snapshot of the goals' areas is taken here); `between` runs after it.
async fn start_plan(server: &Server, between: &str) -> R<()> {
    let r = m(
        server,
        &format!(
            "rec.auto=rec.auto or {{fails={{}},skip={{}},skipped={{}}}} rec.auto.home={{x=-60,y=15}} rec.pollution=nil rec.auto.lines_work=ap.lines_plan(rec, ap.survey(rec)) {between}rcon.print(rec.auto.lines_work.done and (\"done early: \"..tostring(rec.auto.lines_work.why)) or \"ok\")"
        ),
    )
    .await?;
    if r.trim() != "ok" {
        return Err(r);
    }
    Ok(())
}

async fn finish_plan(server: &Server) -> R<()> {
    for _ in 0..2000 {
        let r = m(server, "local w=rec.auto.lines_work for i=1,10 do if w.done then break end ap.lines_step(rec) end rcon.print(w.done and \"done\" or w.stage)").await?;
        if r.trim() == "done" {
            return Ok(());
        }
    }
    Err("planning never finished".into())
}

fn area(x: f64, y: f64) -> String {
    format!(
        "{{left_top={{x={},y={}}},right_bottom={{x={},y={}}}}}",
        x - 1.5,
        y - 1.5,
        x + 1.5,
        y + 1.5
    )
}

async fn body(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-200,-200},{200,200}}}) do e.destroy() end ",
            "local t={} for x=-200,200 do for y=-200,200 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            "for _,f in pairs({{\"iron-ore\",-25},{\"coal\",5},{\"copper-ore\",35}}) do for x=-80,-61 do for y=f[2],f[2]+19 do ",
            "s.create_entity{name=f[1],position={x+0.5,y+0.5},amount=5000} end end end ",
            "s.create_entity{name=\"electric-energy-interface\",position={-45,-40},force=\"player\"} ",
            "s.create_entity{name=\"small-electric-pole\",position={-42.5,-40.5},force=\"player\"} ",
            // (A steam engine for the build order's power check: idle, so the load is 0.)
            "s.create_entity{name=\"steam-engine\",position={-30,-60},force=\"player\"} ",
            "game.forces.player.research_all_technologies() rcon.print(\"ok\")",
        ))
        .await?;
    game.test_spawn(Some((-60.0, 60.0)), None, None).await?;
    // (Nothing runs by itself meanwhile: the steps are called here.)
    server.lua("game.tick_paused=true rcon.print('ok')").await?;

    // The plan as it comes with nothing in the way: a route belt (off the ore, outside the smelting area) for the goal's area to land on.
    start_plan(server, "").await?;
    finish_plan(server).await?;
    let target = mj(
        server,
        concat!(
            "local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) local sb=w.plan.box local s=rec.entity.surface local out ",
            "for _,pl in ipairs(w.plan.places) do local p=pl[2].position ",
            "local inside=p.x>sb.left_top.x and p.x<sb.right_bottom.x and p.y>sb.left_top.y and p.y<sb.right_bottom.y ",
            "if not out and pl[1]==\"transport-belt\" and not inside and s.count_entities_filtered{position=p,type=\"resource\"}==0 then out={x=p.x,y=p.y} end end ",
            "rec.auto.lines_work=nil rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    println!("route belt at {target}");
    let col = area(
        target["x"].as_f64().unwrap_or(f64::NAN),
        target["y"].as_f64().unwrap_or(f64::NAN),
    );

    // The race: the planning starts, then a goal's column is reserved over that belt (paused, so nothing builds it; goals.areas
    // counts it all the same).
    start_plan(
        server,
        &format!("storage.goals=storage.goals or {{}} storage.goals[0]=storage.goals[0] or {{next=1,list={{}}}} table.insert(storage.goals[0].list, {{id=990, item=\"race-test\", surface=\"nauvis\", status=\"PAUSED\", origin=\"PLAYER\", block={{area={col}}}}}) "),
    )
    .await?;
    finish_plan(server).await?;
    let clash = m(server, "local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) rcon.print(tostring(mod('words.init').made(ap.lines_clash(rec, w))))").await?;
    println!("published?  {}", clash.trim());
    check_match!(
        "lines-race/clash",
        clash,
        "goal's machines went where",
        "the finished plan is found to clash with the column reserved meanwhile"
    );
    // The build order's own step: it isn't published, and is planned again.
    let published = mj(
        server,
        "local s=rec.auto s.lines_replans=nil local a, why=ap.ore_lines(rec, ap.survey(rec), false) rcon.print(helpers.table_to_json({replans=s.lines_replans or 0, plan=s.ore_plan~=nil, work=s.lines_work~=nil, why=tostring(mod('words.init').made(why))}))",
    )
    .await?;
    println!("ore_lines: {published}");
    check_eq!(
        "lines-race/replan",
        published["replans"],
        json!(1),
        "ore_lines planned again"
    );
    check_eq!(
        "lines-race/replan",
        published["plan"],
        json!(false),
        "the clashing plan wasn't published"
    );
    check_eq!(
        "lines-race/replan",
        published["why"],
        json!("ore lines: planning the layout"),
        "its reason"
    );

    // Planned again (as ore_lines does on a clash), the column's area is kept out of from the start.
    start_plan(server, "").await?;
    finish_plan(server).await?;
    let again = mj(
        server,
        &format!(
            "local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) local a={col} local n=0 for _,pl in ipairs(w.plan.places) do local p=pl[2].position if p.x>a.left_top.x-0.5 and p.x<a.right_bottom.x+0.5 and p.y>a.left_top.y-0.5 and p.y<a.right_bottom.y+0.5 then n=n+1 end end rcon.print(helpers.table_to_json({{clash=tostring(mod('words.init').made(ap.lines_clash(rec, w))), inside=n}}))"
        ),
    )
    .await?;
    println!("replanned: {again}");
    check_eq!(
        "lines-race/keeps-out",
        again["clash"],
        json!("nil"),
        "the new plan fits"
    );
    check_eq!(
        "lines-race/keeps-out",
        again["inside"],
        json!(0),
        "nothing of the new plan is in the column's area"
    );

    // A goal's area reserved before the planning starts, over one of the fields' drills (a column's growth room, a farm): the fields
    // keep out of it too, so the plan passes the check and nothing goes there.
    let drill = mj(
        server,
        "local out for _,pl in ipairs(rec.auto.lines_work.plan.places) do if not out and pl[1]==\"electric-mining-drill\" then out={x=pl[2].position.x,y=pl[2].position.y} end end rec.auto.lines_work=nil rcon.print(helpers.table_to_json(out))",
    )
    .await?;
    let old = area(
        drill["x"].as_f64().unwrap_or(f64::NAN),
        drill["y"].as_f64().unwrap_or(f64::NAN),
    );
    m(server, &format!("table.insert(storage.goals[0].list, {{id=991, item=\"race-test-2\", surface=\"nauvis\", status=\"PAUSED\", origin=\"PLAYER\", block={{area={old}}}}}) rcon.print(\"ok\")")).await?;
    start_plan(server, "").await?;
    finish_plan(server).await?;
    let fields = mj(
        server,
        &format!(
            "local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) local a={old} local n=0 for _,pl in ipairs(w.plan.places) do local b=ap.place_box(pl) if b.left_top.x<a.right_bottom.x and a.left_top.x<b.right_bottom.x and b.left_top.y<a.right_bottom.y and a.left_top.y<b.right_bottom.y then n=n+1 end end rcon.print(helpers.table_to_json({{clash=tostring(mod('words.init').made(ap.lines_clash(rec, w))), inside=n}}))"
        ),
    )
    .await?;
    println!("with an older area over a drill: {drill} {fields}");
    check_eq!(
        "lines-race/older-area",
        fields["clash"],
        json!("nil"),
        "the plan fits"
    );
    check_eq!(
        "lines-race/older-area",
        fields["inside"],
        json!(0),
        "no field part in the older area"
    );

    // Another engineer's published plan is as much in the way as a goal's column: engineer #5 (a made record) published an ore plan over
    // the box this plan took meanwhile; the finished plan is found to clash, and planned again it keeps out of it.
    let sibling = mj(
        server,
        concat!(
            "local w=rec.auto.lines_work local b=w.plan.box local before=tostring(mod('words.init').made(ap.lines_clash(rec, w))) ",
            "storage.engineers[5]={id=5,owner=0,entity=rec.entity,auto={ore_plan={box=b}}} local with=tostring(mod('words.init').made(ap.lines_clash(rec, w))) ",
            "rcon.print(helpers.table_to_json({before=before, with=with}))",
        ),
    )
    .await?;
    println!("a sibling's ore plan over it: {sibling}");
    check_eq!(
        "lines-race/sibling",
        sibling["before"],
        json!("nil"),
        "the plan fits with nobody else planning"
    );
    check_match!(
        "lines-race/sibling",
        sibling["with"].as_str().unwrap_or(""),
        "smelting area goes",
        "the finished plan clashes with another engineer's published plan"
    );
    start_plan(server, "").await?;
    finish_plan(server).await?;
    let kept = mj(
        server,
        concat!(
            "local w=rec.auto.lines_work assert(w.plan, tostring(w.why)) local a, b=storage.engineers[5].auto.ore_plan.box, w.plan.box ",
            "local over=b.left_top.x<a.right_bottom.x and a.left_top.x<b.right_bottom.x and b.left_top.y<a.right_bottom.y and a.left_top.y<b.right_bottom.y ",
            "rcon.print(helpers.table_to_json({clash=tostring(mod('words.init').made(ap.lines_clash(rec, w))), overlap=over}))",
        ),
    )
    .await?;
    println!("planned again with the sibling's plan there: {kept}");
    check_eq!(
        "lines-race/sibling",
        kept,
        json!({"clash": "nil", "overlap": false}),
        "a new plan keeps out of another engineer's"
    );
    m(server, "storage.engineers[5]=nil rcon.print('ok')").await?;

    // Copper: the plan published, an iron line furnace holding iron ore only, and coal.
    let copper = mj(
        server,
        concat!(
            "local s=rec.auto local plan=rec.auto.lines_work.plan s.lines_work=nil s.ore_plan=plan rec.built=rec.built or {} local f ",
            "for _,pl in ipairs(plan.places) do if pl[1]==\"stone-furnace\" and not f then ",
            "f=rec.entity.surface.create_entity{name=\"stone-furnace\",position=pl[2].position,force=rec.entity.force} end end ",
            "rec.built[f.unit_number]=f f.insert{name=\"iron-ore\",count=10} f.insert{name=\"coal\",count=5} ",
            "local w=ap.survey(rec) local out={line_furnaces=#w.line_furnaces, iron=ap.producing(w,\"iron-plate\"), copper=ap.producing(w,\"copper-plate\")} ",
            // The pairs: iron's and the coal loop set aside, so the next base goal is the copper pair or what follows it.
            "s.skipped[\"pair:iron-ore\"]=true s.skipped[\"loop:coal\"]=true ",
            "local g=ap.next_goal(rec, w) out.planned=g and (g.kind..\":\"..g.ore) or \"none\" ",
            "s.fails.ore_lines=ap.MAX_FAILS g=ap.next_goal(rec, w) out.given_up=g and (g.kind..\":\"..g.ore) or \"none\" ",
            "rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    println!("copper: {copper}");
    check_eq!(
        "lines-race/copper",
        copper["line_furnaces"],
        json!(1),
        "the furnace counts as the ore lines'"
    );
    check_eq!(
        "lines-race/copper",
        copper["iron"],
        json!(true),
        "it makes iron plates"
    );
    check_eq!(
        "lines-race/copper",
        copper["copper"],
        json!(false),
        "an iron line furnace doesn't count as making copper"
    );
    check_eq!(
        "lines-race/copper",
        copper["planned"],
        json!("chest:stone"),
        "with ore lines planned, the pairs aren't built: the stone drill is next"
    );
    check_eq!(
        "lines-race/copper",
        copper["given_up"],
        json!("pair:copper-ore"),
        "with the ore lines given up before they were done, the copper pair is built again"
    );

    // A finished plan waits, and the red science's other units and labs aren't up yet: they go first, for ten minutes at most.
    start_plan(server, "rec.auto.ore_plan=nil ").await?;
    finish_plan(server).await?;
    let order = mj(
        server,
        concat!(
            "local s=rec.auto s.fails, s.skipped, s.science_till={}, {}, nil ",
            "s.science_spot={lab=77, units=3, places={{\"lab\", {position={x=-40.5, y=60.5}}}}} ",
            "local w=ap.survey(rec) w.count.science_gears, w.count.science_units, w.labs=1, 1, {{unit_number=77}} ",
            "local D, out=mod('autopilot_decide'), {} local function ask() local a, why=D.lines(rec, w, false) return tostring(a and a.describe or why) end ",
            "out.first=ask() out.planned=s.ore_plan~=nil s.science_till=0 out.later=ask() out.then_planned=s.ore_plan~=nil ",
            "rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    println!("science before the lines: {order}");
    check!(
        "lines-race/science-first",
        order["planned"] == false
            && order["first"]
                .as_str()
                .is_some_and(|t| t.contains("more red science")),
        "the labs' part is asked for before the lines are planned: {order}"
    );
    check_eq!(
        "lines-race/science-first",
        order["then_planned"],
        json!(true),
        "not waited for longer than that"
    );

    // Biters took every drill and furnace pair while the planned lines still wait for their plates. With drills and stone in the pack the pairs
    // go up again: before ore is dug by hand for anything else, before the rest is rebuilt, and no more of them than stood.
    let back = mj(
        server,
        concat!(
            "local s, e, D, A=rec.auto, rec.entity, mod('autopilot_decide'), mod('autopilot_acquire') local sf, out=e.surface, {} ",
            "s.fails, s.skipped, s.base_done, s.route, s.works={}, {}, true, 'vanilla', nil s.science_spot=nil ",
            "storage.keep_busy=storage.keep_busy or {} storage.keep_busy[rec.id]=true ",
            "for _, x in pairs(sf.find_entities_filtered{type={'furnace','mining-drill'}}) do x.destroy() end ",
            "e.clear_items_inside() e.insert{name='burner-mining-drill', count=7} e.insert{name='stone', count=200} e.insert{name='stone-furnace', count=7} ",
            "e.insert{name='coal', count=150} ",
            "local function turrets() local a, why=A.get_items(rec, ap.survey(rec), {{'gun-turret', 2}}, 'turrets') return tostring(a and a.describe or why) end ",
            "local field=mod('jobs').nearest(sf, {'iron-ore'}, rec.auto.home, nil, 256, {}).position local biters={} ",
            // (On a peaceful map biters attack nobody unprovoked, and nothing waits for them to go.)
            "sf.peaceful_mode=false for i=1, 12 do biters[i]=sf.create_entity{name='small-biter', position={field.x-6+i, field.y-8}, force='enemy'} end ",
            "out.raid=turrets() out.raid_next=tostring((D.decide(rec, ap.survey(rec), true) or {}).describe) for _, b in ipairs(biters) do b.destroy() end sf.peaceful_mode=true ",
            "out.dig=turrets() e.remove_item{name='burner-mining-drill', count=7} out.own=turrets() e.insert{name='burner-mining-drill', count=7} ",
            // (A steam engine of the works that biters took too, and no plates to make one of.)
            "local P=mod('parts') s.works={works=true, status='BUILT', owner=rec.id, surface=sf.name, parts={}} ",
            "P.plan(rec.id, s.works, {'steam-engine', {position={x=-30, y=-50}, direction=0}}) ",
            "local asked={} for i=1, 12 do local a, why=D.decide(rec, ap.survey(rec), true) ",
            "asked[i]=tostring(a and a.describe or why) local placed=false ",
            "for _, st in ipairs(a and a.kind=='steps' and a.args.steps or {}) do if st.action=='place' and (st.item=='burner-mining-drill' or st.item=='stone-furnace') then ",
            "placed=true local x=sf.create_entity{name=st.item, position={st.x, st.y}, direction=(st.direction or 0)*4, force=e.force} rec.built[x.unit_number]=x ",
            "x.insert{name='coal', count=5} e.remove_item{name=st.item, count=1} end end if not placed then break end end ",
            "out.asked=asked local c=ap.survey(rec).count out.iron, out.copper=c['pair:iron-ore'] or 0, c['pair:copper-ore'] or 0 ",
            "rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    println!("after a breach: {back}");
    check!(
        "lines-race/pairs-back",
        back["dig"]
            .as_str()
            .is_some_and(|t| t.contains("building a iron drill and furnace")),
        "a pair goes up from the pack, no ore is dug by hand for turrets: {back}"
    );
    check!(
        "lines-race/pairs-back",
        !format!("{}{}", back["raid"], back["raid_next"]).contains("building a iron"),
        "not while the biters are still at the field: {back}"
    );
    check_match!(
        "lines-race/pairs-back",
        back["own"].as_str().unwrap_or(""),
        "iron drill and furnace: smelting hand-mined iron-ore",
        "with no drill in the pack, ore is dug for the pair's own parts"
    );
    check_eq!(
        "lines-race/pairs-back",
        json!([back["iron"], back["copper"]]),
        json!([4, 1]),
        "the pairs stand again, and no more of them"
    );

    // The lines were done; biters cut their coal and took a part of the works. The iron column's furnace stands with ore in it and no fuel, the few
    // plates left are set aside for turrets, and one furnace fed by hand is all that makes any: a pair goes up with those, and stays until the
    // column's furnace burns again.
    m(
        server,
        concat!(
            "local s, e=rec.auto, rec.entity local sf=e.surface s.ore_plan.done=true s.fails, s.skipped={}, {} ",
            "for _, x in pairs(sf.find_entities_filtered{type={'furnace','mining-drill'}}) do x.destroy() end rec.crafts=nil ",
            "e.clear_items_inside() e.insert{name='iron-plate', count=30} e.insert{name='copper-plate', count=200} e.insert{name='stone', count=50} e.insert{name='coal', count=50} ",
            "for _, pl in ipairs(s.ore_plan.places) do if pl[1]=='stone-furnace' then ",
            "local x=sf.create_entity{name='stone-furnace', position=pl[2].position, force=e.force} rec.built[x.unit_number]=x x.insert{name='iron-ore', count=10} storage.t_furnace=x break end end ",
            "local x=sf.create_entity{name='stone-furnace', position={e.position.x+4, e.position.y+4}, force=e.force} rec.built[x.unit_number]=x x.insert{name='iron-ore', count=10} x.insert{name='coal', count=5} ",
            "mod('autopilot_acquire').get_items(rec, ap.survey(rec), {{'gun-turret', 2}}, 'turrets') rcon.print('ok')",
        ),
    )
    .await?;
    let cut = mj(
        server,
        concat!(
            "local e, D, out=rec.entity, mod('autopilot_decide'), {asked={}} local sf, build=e.surface, rec.crafts and rec.crafts.build ",
            "out.held=build and build.label out.makes=ap.lines_make(ap.survey(rec), 'iron-plate') ",
            "for i=1, 3 do local a, why=D.decide(rec, ap.survey(rec), true) out.asked[i]=tostring(a and a.describe or why) end ",
            "build=rec.crafts and rec.crafts.build out.pair=build and build.label ",
            "storage.t_furnace.insert{name='coal', count=5} rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    let burns = m(
        server,
        "rcon.print(tostring(ap.lines_make(ap.survey(rec), 'iron-plate')))",
    )
    .await?;
    println!("after the coal was cut: {cut}, with coal {burns}");
    check_eq!(
        "lines-race/coal-cut",
        cut["held"],
        json!("turrets"),
        "the plates are set aside for something else: {cut}"
    );
    check_eq!(
        "lines-race/coal-cut",
        cut["makes"],
        json!(false),
        "a furnace with ore and no fuel makes no plates"
    );
    check!(
        "lines-race/coal-cut",
        cut["pair"] == "iron drill and furnace",
        "the plates go to a pair first, which makes those the rebuild waits for: {cut}"
    );
    check_eq!(
        "lines-race/coal-cut",
        burns.trim(),
        "true",
        "with coal again it does"
    );
    // A raid took the power: the arm no longer empties a line furnace, and the plates in it are stock. They're collected, not waited for.
    m(
        server,
        concat!(
            "local s, e=rec.auto, rec.entity local sf=e.surface rec.crafts=nil e.clear_items_inside() ",
            "for _, x in pairs(sf.find_entities_filtered{type={'furnace','mining-drill','inserter','electric-pole'}}) do x.destroy() end ",
            "for _, pl in ipairs(s.ore_plan.places) do if pl[1]=='stone-furnace' then local p=pl[2].position ",
            "local x=sf.create_entity{name='stone-furnace', position=p, force=e.force} rec.built[x.unit_number]=x x.get_output_inventory().insert{name='iron-plate', count=30} storage.t_dead=x ",
            "for _, o in pairs(sf.find_entities_filtered{position={p.x+1.5, p.y+0.5}}) do if o ~= x and o.type ~= 'character' then o.destroy() end end ",
            "sf.create_entity{name='inserter', position={p.x+1.5, p.y+0.5}, direction=defines.direction.west, force=e.force} break end end rcon.print('ok')",
        ),
    )
    .await?;
    // (What it does, not what it calls it: asked for 20, the plan is played.)
    let sent = m(
        server,
        "local a, why=mod('autopilot_acquire').get_items(rec, ap.survey(rec), {{'iron-plate', 20}}, 'rebuilding') if a then mod('jobs').start(rec, a.kind, a.args) end game.tick_paused=false local takes=0 for _, st in ipairs(a and a.args.steps or {}) do if st.action=='take' then takes=takes+1 end end rcon.print(takes..' take steps: '..tostring(a and a.describe or why))",
    )
    .await?;
    println!("the dead arm's furnace: {sent}");
    let mut got = json!(null);
    for _ in 0..60 {
        got = mj(server, "local f=storage.t_dead rcon.print(helpers.table_to_json({pack=rec.entity.get_item_count('iron-plate'), left=f.get_output_inventory().get_item_count('iron-plate'), job=rec.job and rec.job.describe}))").await?;
        if got["pack"].as_i64().unwrap_or(0) >= 20 {
            break;
        }
        crate::suites::util::wait_ticks(server, 60).await?;
    }
    println!("after it: {got}");
    check!(
        "lines-race/dead-arm",
        got["pack"].as_i64().unwrap_or(0) >= 20,
        "the plates a dead arm leaves in a line furnace are brought: {sent}; {got}"
    );
    println!("LINES RACE TEST PASSED");
    Ok(())
}
