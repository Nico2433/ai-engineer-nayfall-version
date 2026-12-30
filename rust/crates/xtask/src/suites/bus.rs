//! The main bus: with a smelting area's plate belts in place (as the ore lines leave them, each ending in an
//! inserter and chest, fed here from infinity chests by loaders), the owner's goal is built as a sub-factory beside the bus: the old
//! belt ends cleared, the belts turned in and carried on as the bus, splitters and an underground belt bringing both plates onto one
//! feeder belt, and inserters from it into the assemblers. Done once the goal's output is measured, with plates having come by belt.
//! Then red and green science to the labs, and the mall. `SPEED` (10), `MAX_MINUTES` (25). About ten minutes.
use super::util::{env_num, num, tool};
use crate::game::Game;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::time::Duration;

mod pack;
mod taken;

pub async fn run() -> R<()> {
    with_session("bus", async |s: &Session| {
        let mut extra = StartOptions::port(ports::BUS_PACK);
        extra.fixture_mods = vec![pack::fixture()];
        s.server(extra, pack::run).await?;
        s.server(StartOptions::port(ports::BUS), body).await?;
        s.server(StartOptions::port(ports::BUS), taken::run).await
    })
    .await
}

// The smelting area's top left tile, and its rows' furnace counts (copper on top, iron below).
const X0: i64 = -40;
const Y0: i64 = -20;
const TOP: i64 = 3;
const BOTTOM: i64 = 6;

struct Run<'a> {
    server: &'a Server,
    game: Game,
    max_minutes: f64,
    after: i64,
    build_after: i64,
    last: String,
}

impl Run<'_> {
    async fn minutes(&self) -> R<f64> {
        Ok(crate::case::number(&self.server.lua("rcon.print(game.tick)").await?) / 3600.0)
    }

    fn drain_log(&mut self, poll: &Value) {
        for l in poll["build_log"].as_array().into_iter().flatten() {
            println!("    {}", l["text"].as_str().unwrap_or(""));
            self.build_after = self.build_after.max(l["n"].as_i64().unwrap_or(0));
        }
    }

    /// Adds a goal and waits for its goal_done (or goal_blocked) event.
    async fn run_goal(&mut self, args: Value) -> R<()> {
        let goal = tool(&self.game, "goal", args.clone()).await?;
        check_eq!(
            "bus/goal",
            goal["status"],
            json!("ACTIVE"),
            "{}",
            goal["reason"]
        );
        let started = self.minutes().await?;
        let done = loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let poll = self
                .game
                .poll_full(self.after, false, false, self.build_after)
                .await?;
            let mut done = None;
            for item in poll["items"].as_array().into_iter().flatten() {
                self.after = self.after.max(item["id"].as_i64().unwrap_or(0));
                let kind = item["kind"].as_str().unwrap_or("");
                if (kind == "goal_done" || kind == "goal_blocked")
                    && item["data"]["goal"] == goal["id"]
                {
                    done = Some(item.clone());
                }
            }
            self.drain_log(&poll);
            let seen = tool(&self.game, "observe", json!({"radius": 32})).await?;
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
            let minutes = self.minutes().await? - started;
            if line != self.last {
                println!("[{minutes:.1} min] {line}");
            }
            self.last = line;
            if let Some(d) = done {
                break d;
            }
            if minutes > self.max_minutes {
                return Err(format!(
                    "The {} goal wasn't done within {} game minutes",
                    args["item"], self.max_minutes
                ));
            }
        };
        println!("event: {done}");
        check_eq!(
            "bus/goal",
            done["kind"],
            json!("goal_done"),
            "{}",
            done["data"]
        );
        Ok(())
    }

    async fn gears_at(&self) -> R<Vec<(f64, f64)>> {
        let v = self
            .server
            .lua_json(&format!(
                "local x0={X0} local out={{}} for _,a in pairs(game.surfaces[1].find_entities_filtered{{type=\"assembling-machine\"}}) do local r=a.get_recipe() if r and r.name==\"iron-gear-wheel\" then out[#out+1]={{x=a.position.x-x0,made=a.products_finished}} end end rcon.print(helpers.table_to_json(out))"
            ))
            .await?;
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .map(|g| (num(&g["x"]), num(&g["made"])))
            .collect())
    }
}

async fn body(server: &Server) -> R<()> {
    let result = main_flow(server).await;
    if result.is_err() {
        // What the bus holds: each belt, splitter and underground east of the smelting area, by tile, with the items on it, and each
        // assembler and inserter there with its status.
        let dump = server
            .lua(&format!(
                "local s=game.surfaces[1] local x0,y0={X0},{Y0} local out={{}} {}",
                concat!(
                    "for _,b in pairs(s.find_entities_filtered{type={\"transport-belt\",\"splitter\",\"underground-belt\",\"inserter\",\"assembling-machine\",\"container\",\"electric-pole\",\"lab\"},area={{x0+15,y0-5},{x0+80,y0+60}}}) do ",
                    "local belty=b.type==\"transport-belt\" or b.type==\"splitter\" or b.type==\"underground-belt\" ",
                    "local items={} for l=1,(belty and b.get_max_transport_line_index() or 0) do ",
                    "local c=b.get_transport_line(l).get_contents() for _,it in pairs(c) do items[#items+1]=l..it.name:sub(1,4)..it.count end end ",
                    "local names={} for k,v in pairs(defines.entity_status) do names[v]=k end ",
                    "local st=b.status and names[b.status] or \"\" ",
                    "if b.type==\"assembling-machine\" then local r=b.get_recipe() st=st..\" \"..(r and r.name or \"-\") for _,it in pairs(b.get_inventory(defines.inventory.crafter_input).get_contents()) do st=st..\" \"..it.name..it.count end end ",
                    "if b.type==\"inserter\" and b.held_stack.valid_for_read then st=st..\" holds \"..b.held_stack.name end ",
                    "out[#out+1]=string.format(\"%s@%g,%g d%s%s %s %s\",b.name:sub(1,8),b.position.x-x0,b.position.y-y0,tostring(b.direction),",
                    "b.type==\"underground-belt\" and b.belt_to_ground_type or \"\",st,table.concat(items,\",\")) end ",
                    "table.sort(out) rcon.print(table.concat(out,\"\\n\"))",
                )
            ))
            .await;
        eprintln!("{}", dump.unwrap_or_default());
    }
    result
}

/// The smelting area and its plate belts, the engineer beside them with plates and wood, the game running at `SPEED`.
async fn lay_out(server: &Server) -> R<Run<'_>> {
    let speed = env_num("SPEED", 10.0);
    let mut run = Run {
        server,
        game: server.game("test-app"),
        max_minutes: env_num("MAX_MINUTES", 25.0),
        after: 0,
        build_after: 0,
        last: String::new(),
    };
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    // Flat grass with no ore or biters; the smelting area's belts with plates coming from infinity chests by fast inserters, powered by
    // an energy interface.
    server
        .lua(&[
            concat!(
                "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-100,-100},{100,100}}}) do e.destroy() end ",
                "local t={} for x=-100,100 do for y=-100,100 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            ),
            &format!(
                concat!(
                    "local x0,y0={x0},{y0} local function at(tx,ty) return {{x0+tx+0.5,y0+ty+0.5}} end ",
                    "local function put(name,tx,ty,dir) return s.create_entity{{name=name,position=at(tx,ty),direction=dir,force=\"player\"}} end ",
                    "local E=defines.direction.east ",
                    "for tx=0,{top1} do put(\"transport-belt\",tx,0,E) end put(\"inserter\",{top3},0,defines.direction.west) put(\"wooden-chest\",{top3p},0) ",
                    "for tx=0,{bot1} do put(\"transport-belt\",tx,12,E) put(\"transport-belt\",tx,6,E) end ",
                    "put(\"inserter\",{bot3},12,defines.direction.west) local old=put(\"wooden-chest\",{bot3p},12) old.insert{{name=\"iron-plate\",count=50}} ",
                    "for _,r in pairs({{{{0,\"copper-plate\"}},{{12,\"iron-plate\"}}}}) do local c=put(\"infinity-chest\",-2,r[1]) c.set_infinity_container_filter(1,{{name=r[2],count=100}}) ",
                    // A loader (a full belt's worth; with five sub-factories an inserter's trickle starves the last ones).
                    "s.create_entity{{name=\"loader-1x1\",position=at(-1,r[1]),direction=E,type=\"output\",force=\"player\"}} end ",
                    "local eei=s.create_entity{{name=\"electric-energy-interface\",position={{x0-2,y0+7}},force=\"player\"}} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
                    "for _,ty in pairs({{1,6,11}}) do put(\"small-electric-pole\",-1,ty) end ",
                    "for tx=2,{bot3},6 do put(\"small-electric-pole\",tx,8) end put(\"small-electric-pole\",{bot3},11) ",
                    "local f=game.forces.player for _,n in pairs({{\"steam-power\",\"electronics\",\"automation-science-pack\",\"automation\",\"logistics\"}}) do f.technologies[n].researched=true end ",
                    "f.chart(s,{{{{-128,-128}},{{128,128}}}}) rcon.print(\"ready\")",
                ),
                x0 = X0,
                y0 = Y0,
                top1 = 3 * TOP - 1,
                top3 = 3 * TOP,
                top3p = 3 * TOP + 1,
                bot1 = 3 * BOTTOM - 1,
                bot3 = 3 * BOTTOM,
                bot3p = 3 * BOTTOM + 1,
            )
        ]
        .concat())
        .await?;
    run.game
        .test_spawn(Some(((X0 + 20) as f64, (Y0 + 20) as f64)), None, None)
        .await?;
    // The ore lines' plan as it's stored once they're built: its site and the chests its plate belts end in.
    server
        .mod_lua(&format!(
            "local rec=storage.engineers[0] rec.auto=rec.auto or {{fails={{}},skip={{}},skipped={{}}}} rec.auto.ore_plan={{done=true,site={{x={X0},y={Y0}}},chests={{{{x={},y={}}},{{x={},y={}}}}},parts={{}},places={{}},box={{left_top={{x={},y={Y0}}},right_bottom={{x={},y={}}}}}}} rcon.print(\"ok\")",
            X0 as f64 + (3 * TOP) as f64 + 1.5,
            Y0 as f64 + 0.5,
            X0 as f64 + (3 * BOTTOM) as f64 + 1.5,
            Y0 as f64 + 12.5,
            X0 - 1,
            X0 + 3 * BOTTOM + 2,
            Y0 + 13,
        ))
        .await?;
    server
        .lua(concat!(
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ",
            "for _,i in pairs({{\"iron-plate\",1200},{\"copper-plate\",400},{\"wood\",60}}) do e.insert{name=i[1],count=i[2]} end",
        ))
        .await?;
    run.after = run.game.poll(0).await?["seq"].as_i64().unwrap_or(0);
    server.lua(&format!("game.speed={speed}")).await?;

    Ok(run)
}

async fn main_flow(server: &Server) -> R<()> {
    let mut run = lay_out(server).await?;
    // Built before the bus could be (no splitters yet), a goal's machines are fed by hand; once the bus can be built, they're picked up
    // and built again beside it.
    server
        .lua("game.forces.player.recipes[\"splitter\"].enabled=false rcon.print(\"ok\")")
        .await?;
    run.run_goal(json!({"item": "iron-gear-wheel", "per_minute": 10}))
        .await?;
    let before = run.gears_at().await?;
    println!("gears before the bus: {before:?}");
    let edge = (3 * BOTTOM + 5) as f64;
    check!(
        "bus/gears-off-bus",
        !before.is_empty() && before.iter().all(|g| g.0 <= edge),
        "without splitters the gears are made off the bus"
    );
    server
        .lua("game.forces.player.recipes[\"splitter\"].enabled=true rcon.print(\"ok\")")
        .await?;
    {
        let started = run.minutes().await?;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let poll = run
                .game
                .poll_full(run.after, false, false, run.build_after)
                .await?;
            for item in poll["items"].as_array().into_iter().flatten() {
                run.after = run.after.max(item["id"].as_i64().unwrap_or(0));
            }
            run.drain_log(&poll);
            let now = run.gears_at().await?;
            if !now.is_empty() && now.iter().all(|g| g.0 > edge) && now.iter().any(|g| g.1 > 0.0) {
                break;
            }
            if run.minutes().await? - started > run.max_minutes {
                return Err("The gear machines weren't moved onto the bus".into());
            }
        }
        println!("gears on the bus: {:?}", run.gears_at().await?);
    }

    run.run_goal(json!({"item": "electronic-circuit", "per_minute": 15}))
        .await?;
    let built = server
        .lua_json(&format!(
            "local s=game.surfaces[1] local x0,y0={X0},{Y0} local c={{}} {}",
            concat!(
                "c.splitters=#s.find_entities_filtered{name=\"splitter\"} c.undergrounds=#s.find_entities_filtered{name=\"underground-belt\"} ",
                "c.paired=0 for _,u in pairs(s.find_entities_filtered{name=\"underground-belt\"}) do if u.underground_belt_neighbour then c.paired=c.paired+1 end end ",
                "c.belt_fed=0 for _,i in pairs(s.find_entities_filtered{name=\"inserter\"}) do local p,d=i.pickup_target,i.drop_target ",
                "if p and d and p.type==\"transport-belt\" and d.type==\"assembling-machine\" then c.belt_fed=c.belt_fed+1 end end ",
                "c.assemblers={} for _,a in pairs(s.find_entities_filtered{type=\"assembling-machine\"}) do c.assemblers[#c.assemblers+1]=a.position.x-x0 end ",
                // The feeder belt, a few tiles down: copper on one lane, iron on the other.
                "c.lanes={} for _,b in pairs(s.find_entities_filtered{name=\"transport-belt\",area={{x0,y0+11},{x0+60,y0+12}}}) do if b.direction==defines.direction.south then ",
                "for l=1,2 do local line=b.get_transport_line(l) c.lanes[#c.lanes+1]=l..\":\"..line.get_item_count(\"iron-plate\")..\"i/\"..line.get_item_count(\"copper-plate\")..\"c\" end end end ",
                "c.old_chests=0 for _,ch in pairs(s.find_entities_filtered{name=\"wooden-chest\",area={{x0,y0},{x0+20,y0+13}}}) do c.old_chests=c.old_chests+1 end ",
                "c.taps=0 for _,ch in pairs(s.find_entities_filtered{name=\"wooden-chest\",area={{x0+20,y0},{x0+23,y0+13}}}) do c.taps=c.taps+ch.get_item_count(\"iron-plate\")+ch.get_item_count(\"copper-plate\") end ",
                "rcon.print(helpers.table_to_json(c))",
            )
        ))
        .await?;
    println!("built: {built}");
    check!(
        "bus/built",
        num(&built["splitters"]) >= 2.0,
        "a splitter on each plate belt of the bus"
    );
    check!(
        "bus/built",
        num(&built["paired"]) >= 2.0,
        "the top plates go under the bus by a paired underground belt"
    );
    check!(
        "bus/built",
        num(&built["belt_fed"]) >= 2.0,
        "inserters feed the assemblers from the feeder belt"
    );
    check!(
        "bus/built",
        built["assemblers"]
            .as_array()
            .is_some_and(|a| a.iter().all(|x| num(x) > edge)),
        "the assemblers stand beside the bus, past the smelting area"
    );
    let mixed_lane = regex::Regex::new(r"[1-9]\d*i/[1-9]").map_err(|e| e.to_string())?;
    let (iron, copper) = (
        regex::Regex::new(r":[1-9]\d*i/").map_err(|e| e.to_string())?,
        regex::Regex::new(r"/[1-9]\d*c").map_err(|e| e.to_string())?,
    );
    let lanes: Vec<&str> = built["lanes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
        .collect();
    check!(
        "bus/built",
        lanes.iter().any(|x| iron.is_match(x))
            && lanes.iter().any(|x| copper.is_match(x))
            && !lanes.iter().any(|x| mixed_lane.is_match(x)),
        "the feeder carries iron and copper on separate lanes ({lanes:?})"
    );
    check_eq!(
        "bus/built",
        built["old_chests"],
        json!(0),
        "the plate belts' old end chests are gone"
    );
    check!(
        "bus/built",
        num(&built["taps"]) > 0.0,
        "the taps collect plates"
    );

    // Science: red and then green beside the bus, their packs going up under it to the labs by belt, each on its own lane of the science
    // belt, and green's gears coming down its parts belt.
    server
        .lua(concat!(
            "local f=game.forces.player f.technologies[\"logistic-science-pack\"].researched=true ",
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ",
            "for _,i in pairs({{\"iron-plate\",1500},{\"copper-plate\",600}}) do e.insert{name=i[1],count=i[2]} end rcon.print(\"ok\")",
        ))
        .await?;
    run.run_goal(json!({"item": "automation-science-pack", "per_minute": 5}))
        .await?;
    run.run_goal(json!({"item": "logistic-science-pack", "per_minute": 5}))
        .await?;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let science = server
        .lua_json(&format!(
            "local s=game.surfaces[1] local x0,y0={X0},{Y0} local c={{labs=0,red=0,green=0,lab_fed=0,parts=0,mixed=0}} {}",
            concat!(
                "for _,l in pairs(s.find_entities_filtered{name=\"lab\",area={{x0,y0-6},{x0+60,y0}}}) do c.labs=c.labs+1 ",
                "local inv=l.get_inventory(defines.inventory.lab_input) c.red=c.red+inv.get_item_count(\"automation-science-pack\") c.green=c.green+inv.get_item_count(\"logistic-science-pack\") end ",
                "for _,i in pairs(s.find_entities_filtered{name=\"inserter\"}) do local p,d=i.pickup_target,i.drop_target ",
                "if p and d and p.type==\"transport-belt\" and d.type==\"lab\" then c.lab_fed=c.lab_fed+1 end ",
                // Off the parts belt: east of the assembler it feeds.
                "if p and d and p.type==\"transport-belt\" and d.type==\"assembling-machine\" and i.position.x>d.position.x then c.parts=c.parts+1 end end ",
                "for _,b in pairs(s.find_entities_filtered{name=\"transport-belt\",area={{x0,y0+1},{x0+80,y0+2}}}) do for l=1,2 do local line=b.get_transport_line(l) ",
                "if line.get_item_count(\"automation-science-pack\")>0 and line.get_item_count(\"logistic-science-pack\")>0 then c.mixed=c.mixed+1 end end end ",
                "rcon.print(helpers.table_to_json(c))",
            )
        ))
        .await?;
    println!("science: {science}");
    check_eq!(
        "bus/science",
        science["labs"],
        json!(3),
        "three labs north of the bus"
    );
    check!(
        "bus/science",
        num(&science["lab_fed"]) >= 3.0,
        "each lab has an inserter off the science belt"
    );
    check!(
        "bus/science",
        num(&science["red"]) > 0.0 && num(&science["green"]) > 0.0,
        "red and green packs reach the labs by belt"
    );
    check_eq!(
        "bus/science",
        science["mixed"],
        json!(0),
        "red and green ride on separate lanes of the science belt"
    );
    check!(
        "bus/science",
        num(&science["parts"]) >= 1.0,
        "a parts belt brings what neighbors don't pass"
    );

    // The mall: assemblers filling chests with what the engineer builds with.
    run.run_goal(json!({"item": "mall"})).await?;
    let mall = server
        .lua_json(&format!(
            "local s=game.surfaces[1] local x0,y0={X0},{Y0} local c={{}} {}",
            concat!(
                "for _,ch in pairs(s.find_entities_filtered{name=\"wooden-chest\",area={{x0+20,y0+9},{x0+140,y0+120}}}) do ",
                "for _,it in pairs(ch.get_inventory(defines.inventory.chest).get_contents()) do c[it.name]=(c[it.name] or 0)+it.count end end ",
                "local made={} for _,m in pairs(s.find_entities_filtered{type=\"assembling-machine\",area={{x0+20,y0+9},{x0+140,y0+120}}}) do ",
                "local r=m.get_recipe() if r then made[r.name]=(made[r.name] or 0)+m.products_finished end end ",
                "rcon.print(helpers.table_to_json({chests=c,made=made}))",
            )
        ))
        .await?;
    println!("mall: {mall}");
    for item in [
        "transport-belt",
        "inserter",
        "underground-belt",
        "assembling-machine-1",
    ] {
        // (What its machine made: the engineer takes the first ones out of the chest to feed the next machine.)
        check!(
            "bus/mall",
            num(&mall["made"][item]) > 0.0,
            "the mall makes {item}: {mall}"
        );
    }
    println!("BUS TEST PASSED");
    Ok(())
}
