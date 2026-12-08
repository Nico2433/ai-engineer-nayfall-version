//! The main bus facing another way (former scripts/test-bus-turned.ts; frame.lua): the bus's start (two plate belts and the coal belt, fed by
//! loaders from infinity chests) laid out in a turned or mirrored frame, then the owner's electronic-circuit goal and red and green
//! science built beside it, packs reaching the labs by belt. Checked by counts, not map positions, so it holds for any frame.
//! `BUS_DIR` 0-3 (the way the bus runs, default 2), `BUS_MIRROR=1` puts the sub-factories on its other side, `SPEED` (10),
//! `MAX_MINUTES` (25).
use super::util::num;
use crate::game::Game;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("bus-turned", StartOptions::port(34432), body).await
}

/// The mod's frame and bus modules, inside a mod-side command.
const MODS: &str = "local bus, frame for k,v in pairs(package.loaded) do if k:find(\"scripts.bus\") then bus=v elseif k:find(\"scripts.frame\") then frame=v end end ";

async fn tool(game: &Game, name: &str, args: Value) -> R<Value> {
    let r = game.tool(name, args).await?;
    if !r.ok {
        return Err(format!("{name} failed: {}", r.error));
    }
    Ok(r.result)
}

fn env_num(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

async fn body(server: &Server) -> R<()> {
    let (speed, max_minutes) = (env_num("SPEED", 10.0), env_num("MAX_MINUTES", 25.0));
    let dir = env_num("BUS_DIR", 2.0) as i64;
    let mirror = std::env::var("BUS_MIRROR").is_ok_and(|v| v == "1");
    let game = server.game("test-app");
    let minutes_now = async || -> R<f64> {
        Ok(crate::case::number(&server.lua("rcon.print(game.tick)").await?) / 3600.0)
    };
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-130,-130},{130,130}}}) do e.destroy() end ",
            "local t={} for x=-130,130 do for y=-130,130 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            "local f=game.forces.player for _,n in pairs({\"steam-power\",\"electronics\",\"automation-science-pack\",\"automation\",\"logistics\",\"logistic-science-pack\"}) do f.technologies[n].researched=true end ",
            "f.chart(s,{{-160,-160},{160,160}}) rcon.print(\"ok\")",
        ))
        .await?;
    // The frame's origin is placed so the bus and its sub-factories run across the cleared square.
    let frame = format!(
        "{MODS}local m=frame.make({dir}, {mirror}) local o=frame.at(m,{{x=0,y=0}},-60,-20) local g={{x0=o.x,y0=o.y,X=12,width=11,turned=true,m=m}} local s=game.surfaces[1] local taps={{bus.tile(g,g.X+2,2),bus.tile(g,g.X-1,9)}} "
    );
    let setup = server
        .mod_lua(&format!(
            "{frame}{}",
            concat!(
                "local function put(name,tx,ty,d,typ) return s.create_entity{name=name,position=bus.tile(g,tx,ty),direction=d and bus.dir(g,d)*4 or nil,type=typ,force=\"player\"} end ",
                // The bus's start: the top plates (iron) on row 5, coal on 6, the bottom plates (copper) on 7.
                "for _,r in pairs({{5,\"iron-plate\"},{7,\"copper-plate\"}}) do local c=put(\"infinity-chest\",g.X-2,r[1]) c.set_infinity_container_filter(1,{name=r[2],count=100}) ",
                "put(\"loader-1x1\",g.X-1,r[1],1,\"output\") put(\"transport-belt\",g.X,r[1],1) end put(\"transport-belt\",g.X,6,1) ",
                "for _,p in pairs(taps) do s.create_entity{name=\"wooden-chest\",position=p,force=\"player\"} end ",
                "local eei=s.create_entity{name=\"electric-energy-interface\",position=bus.tile(g,g.X-4,8),force=\"player\"} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
                "put(\"small-electric-pole\",g.X-2,9) ",
                "local spawn=bus.tile(g,g.X+6,-6) rcon.print(helpers.table_to_json(spawn))",
            )
        ))
        .await?;
    if !setup.starts_with('{') {
        return Err(setup);
    }
    let spawn: Value = serde_json::from_str(&setup).map_err(|e| e.to_string())?;
    println!(
        "bus running {}{}",
        ["north", "east", "south", "west"][dir as usize % 4],
        if mirror { ", mirrored" } else { "" }
    );
    game.test_spawn(Some((num(&spawn["x"]), num(&spawn["y"]))), None, None)
        .await?;
    // The ore lines' plan as it's stored once they're built (the spawn made the engineer's record).
    let planned = server
        .mod_lua(&format!(
            "{frame}local rec=storage.engineers[0] rec.auto=rec.auto or {{fails={{}},skip={{}},skipped={{}}}} rec.auto.ore_plan={{done=true,frame=g,site={{x=g.x0,y=g.y0}},chests=taps,parts={{}},places={{}},box=bus.box(g,-3,-12,g.X+1,11)}} rcon.print(\"ok\")"
        ))
        .await?;
    if planned.trim() != "ok" {
        return Err(planned);
    }
    server
        .lua(concat!(
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ",
            "for _,i in pairs({{\"iron-plate\",2500},{\"copper-plate\",1000},{\"wood\",60}}) do e.insert{name=i[1],count=i[2]} end rcon.print(\"ok\")",
        ))
        .await?;
    let mut after = game.poll(0).await?["seq"].as_i64().unwrap_or(0);
    server.lua(&format!("game.speed={speed}")).await?;

    let mut last = String::new();
    let mut build_after = 0;
    for args in [
        json!({"item": "electronic-circuit", "per_minute": 15}),
        json!({"item": "automation-science-pack", "per_minute": 5}),
        json!({"item": "logistic-science-pack", "per_minute": 5}),
    ] {
        let goal = tool(&game, "goal", args.clone()).await?;
        check_eq!(
            "bus-turned/goal",
            goal["status"],
            json!("ACTIVE"),
            "{}",
            goal["reason"]
        );
        let started = minutes_now().await?;
        let done = loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let poll = game.poll_full(after, false, false, build_after).await?;
            let mut done = None;
            for item in poll["items"].as_array().into_iter().flatten() {
                after = after.max(item["id"].as_i64().unwrap_or(0));
                let kind = item["kind"].as_str().unwrap_or("");
                if (kind == "goal_done" || kind == "goal_blocked")
                    && item["data"]["goal"] == goal["id"]
                {
                    done = Some(item.clone());
                }
            }
            for l in poll["build_log"].as_array().into_iter().flatten() {
                println!("    {}", l["text"].as_str().unwrap_or(""));
                build_after = build_after.max(l["n"].as_i64().unwrap_or(0));
            }
            let seen = tool(&game, "observe", json!({"radius": 32})).await?;
            let goals: Vec<String> = seen["engineer"]["goals"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| g.as_str().unwrap_or("").to_string())
                .collect();
            let line = format!(
                "{} | {}",
                seen["engineer"]["job"]["doing"].as_str().unwrap_or("-"),
                goals.join(" / ")
            );
            let minutes = minutes_now().await? - started;
            if line != last {
                println!("[{minutes:.1} min] {line}");
            }
            last = line;
            if let Some(d) = done {
                break d;
            }
            if minutes > max_minutes {
                return Err(format!(
                    "The {} goal wasn't done within {max_minutes} game minutes",
                    args["item"]
                ));
            }
        };
        println!("event: {done}");
        check_eq!(
            "bus-turned/goal",
            done["kind"],
            json!("goal_done"),
            "{}",
            done["data"]
        );
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    let c = server
        .lua_json(concat!(
            "local s=game.surfaces[1] local c={splitters=0,paired=0,belt_fed=0,labs=0,lab_fed=0,red=0,green=0,mixed=0} ",
            "c.splitters=#s.find_entities_filtered{name=\"splitter\"} ",
            "for _,u in pairs(s.find_entities_filtered{name=\"underground-belt\"}) do if u.underground_belt_neighbour then c.paired=c.paired+1 end end ",
            "for _,i in pairs(s.find_entities_filtered{name=\"inserter\"}) do local p,d=i.pickup_target,i.drop_target ",
            "if p and d and p.type==\"transport-belt\" and d.type==\"assembling-machine\" then c.belt_fed=c.belt_fed+1 end ",
            "if p and d and p.type==\"transport-belt\" and d.type==\"lab\" then c.lab_fed=c.lab_fed+1 end end ",
            "for _,l in pairs(s.find_entities_filtered{name=\"lab\"}) do c.labs=c.labs+1 local inv=l.get_inventory(defines.inventory.lab_input) ",
            "c.red=c.red+inv.get_item_count(\"automation-science-pack\") c.green=c.green+inv.get_item_count(\"logistic-science-pack\") end ",
            "for _,b in pairs(s.find_entities_filtered{type=\"transport-belt\"}) do for l=1,2 do local line=b.get_transport_line(l) ",
            "if line.get_item_count(\"automation-science-pack\")>0 and line.get_item_count(\"logistic-science-pack\")>0 then c.mixed=c.mixed+1 end end end ",
            "rcon.print(helpers.table_to_json(c))",
        ))
        .await?;
    println!("built: {c}");
    check!(
        "bus-turned/built",
        num(&c["splitters"]) >= 4.0,
        "a splitter on each plate belt for each slot used"
    );
    check!(
        "bus-turned/built",
        num(&c["paired"]) >= 2.0,
        "the top plates go under the bus by paired underground belts"
    );
    check!(
        "bus-turned/built",
        num(&c["belt_fed"]) >= 3.0,
        "inserters feed the assemblers from the feeder belts"
    );
    check_eq!(
        "bus-turned/built",
        c["labs"],
        json!(3),
        "three labs beside the bus's start"
    );
    check!(
        "bus-turned/built",
        num(&c["lab_fed"]) >= 3.0,
        "each lab has an inserter off the science belt"
    );
    check!(
        "bus-turned/built",
        num(&c["red"]) > 0.0 && num(&c["green"]) > 0.0,
        "red and green packs reach the labs by belt"
    );
    check_eq!(
        "bus-turned/built",
        c["mixed"],
        json!(0),
        "red and green ride on separate lanes of the science belt"
    );
    println!("TURNED BUS TEST PASSED");
    Ok(())
}
