//! Choosing which way the smelting columns and main bus face (former scripts/test-layout-dir.ts; stage 3 of the layout plan): on flat grass,
//! iron, copper and coal fields in a row with a lake over all the land east of them, so a bus running east (the old fixed layout)
//! would run into water. The ore lines are planned (not built) and the frame they chose must keep the bus's whole area dry; then,
//! with an enemy nest placed on the dry side the first plan used, the second plan's bus must be further from it.
use super::util::num;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::{R, check, check_eq};
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_server("layout-dir", StartOptions::port(34436), body).await
}

const MODS: &str = "local ap, bus, frame for k,v in pairs(package.loaded) do if k:find(\"scripts.autopilot\") then ap=v elseif k:find(\"scripts.bus\") then bus=v elseif k:find(\"scripts.frame\") then frame=v end end ";

/// Plans the ore lines a step at a time and returns where the bus went and what's under it.
async fn plan_lines(server: &Server, nest: Option<(f64, f64)>) -> R<Value> {
    let pollution = match nest {
        Some((x, y)) => format!("rec.pollution={{nearest={{x={x},y={y}}}}} "),
        None => "rec.pollution=nil ".into(),
    };
    let started = server
        .mod_lua(&format!(
            "{MODS}local rec=storage.engineers[0] rec.auto=rec.auto or {{fails={{}},skip={{}},skipped={{}}}} rec.auto.home={{x=-60,y=15}} {pollution}rec.auto.lines_work=ap.lines_plan(rec, ap.survey(rec)) rcon.print(rec.auto.lines_work.done and (\"done early: \"..tostring(rec.auto.lines_work.why)) or \"ok\")"
        ))
        .await?;
    if started.trim() != "ok" {
        return Err(started);
    }
    for _ in 0..2000 {
        let r = server
            .mod_lua(&format!("{MODS}local rec=storage.engineers[0] local w=rec.auto.lines_work for i=1,10 do if w.done then break end ap.lines_step(rec) end rcon.print(w.done and \"done\" or w.stage)"))
            .await?;
        if r.trim() == "done" {
            break;
        }
    }
    let text = server
        .mod_lua(&format!(
            "{MODS}{}",
            concat!(
                "local rec=storage.engineers[0] local w=rec.auto.lines_work local out={why=w.why} ",
                "if w.plan then local g=w.plan.frame local m=g.m or frame.IDENTITY ",
                "local ux,uy=frame.vec(m,1,0) local sx,sy=frame.vec(m,0,1) out.run=({[0]=\"north\",\"east\",\"south\",\"west\"})[frame.dir(m,1)] out.side={sx,sy} ",
                "local a=bus.area(g) local box={{a.left_top.x,a.left_top.y},{a.right_bottom.x,a.right_bottom.y}} ",
                "local s=game.surfaces[1] out.water=s.count_tiles_filtered{area=box,collision_mask=\"water_tile\"} ",
                "out.bus_mid={x=(box[1][1]+box[2][1])/2,y=(box[1][2]+box[2][2])/2} ",
                // Planned parts other than the layout's own and poles inside the bus's area (ore belts crossing it).
                "out.crossing=0 ",
                "for _,pl in ipairs(w.plan.places) do local p=pl[2].position local sb=w.plan.box ",
                "local in_bus=p.x>box[1][1] and p.x<box[2][1] and p.y>box[1][2] and p.y<box[2][2] ",
                "local in_smelter=p.x>sb.left_top.x and p.x<sb.right_bottom.x and p.y>sb.left_top.y and p.y<sb.right_bottom.y ",
                "if in_bus and not in_smelter and pl[1]~=\"small-electric-pole\" then out.crossing=out.crossing+1 end end ",
                "local sb=w.plan.box out.smelter_mid={x=(sb.left_top.x+sb.right_bottom.x)/2,y=(sb.left_top.y+sb.right_bottom.y)/2} end ",
                "out.sites={} for _,st in ipairs(w.sites or {}) do out.sites[#out.sites+1]=string.format(\"%s %d,%d score %.0f\",({[0]=\"N\",\"E\",\"S\",\"W\"})[frame.dir(st.frame.m or frame.IDENTITY,1)],st.x0,st.y0,st.score) end ",
                "rec.auto.lines_work=nil rcon.print(helpers.table_to_json(out))",
            )
        ))
        .await?;
    serde_json::from_str(&text).map_err(|e| format!("not JSON ({e}): {text}"))
}

async fn body(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    // Flat grass; three fields side by side west of the middle; water over everything from x = -20 east.
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-200,-200},{200,200}}}) do e.destroy() end ",
            "local t={} for x=-200,200 do for y=-200,200 do t[#t+1]={name=x>=-20 and \"water\" or \"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            "for _,f in pairs({{\"iron-ore\",-25},{\"coal\",5},{\"copper-ore\",35}}) do for x=-80,-61 do for y=f[2],f[2]+19 do ",
            "s.create_entity{name=f[1],position={x+0.5,y+0.5},amount=5000} end end end ",
            // A power network near the middle (an energy interface counts as a power source).
            "s.create_entity{name=\"electric-energy-interface\",position={-45,-40},force=\"player\"} ",
            "s.create_entity{name=\"small-electric-pole\",position={-42.5,-40.5},force=\"player\"} ",
            "local f=game.forces.player f.research_all_technologies() rcon.print(\"ok\")",
        ))
        .await?;
    game.test_spawn(Some((-60.0, 60.0)), None, None).await?;

    let first = plan_lines(server, None).await?;
    println!("planned: {first}");
    check!(
        "layout-dir/first",
        first["run"].as_str().is_some_and(|r| !r.is_empty()),
        "the ore lines were planned: {}",
        first["why"]
    );
    check_eq!(
        "layout-dir/first",
        first["water"],
        json!(0),
        "the bus's area keeps clear of the lake"
    );
    check!(
        "layout-dir/first",
        first["run"] != "east",
        "the bus doesn't run east into the lake"
    );
    check_eq!(
        "layout-dir/first",
        first["crossing"],
        json!(0),
        "no ore belt crosses the bus's area"
    );

    // A nest out past where that bus went: planned again, the bus keeps further from it.
    let (bm, sm) = (&first["bus_mid"], &first["smelter_mid"]);
    let away = (
        num(&bm["x"]) + (num(&bm["x"]) - num(&sm["x"])) * 2.0,
        num(&bm["y"]) + (num(&bm["y"]) - num(&sm["y"])) * 2.0,
    );
    let second = plan_lines(server, Some(away)).await?;
    println!(
        "with a nest at {{\"x\":{},\"y\":{}}} planned: {second}",
        away.0, away.1
    );
    check!(
        "layout-dir/second",
        second["run"].as_str().is_some_and(|r| !r.is_empty()),
        "planned again with the nest: {}",
        second["why"]
    );
    check_eq!(
        "layout-dir/second",
        second["water"],
        json!(0),
        "still clear of the lake"
    );
    check_eq!(
        "layout-dir/second",
        second["crossing"],
        json!(0),
        "nothing crosses the bus's area"
    );
    let d = |p: &Value| ((num(&p["x"]) - away.0).powi(2) + (num(&p["y"]) - away.1).powi(2)).sqrt();
    check!(
        "layout-dir/second",
        d(&second["bus_mid"]) > d(&first["bus_mid"]),
        "the bus moved away from the nest"
    );
    println!("LAYOUT DIRECTION TEST PASSED");
    Ok(())
}
