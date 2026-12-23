//! Goals: with keep-busy off, the owner's goal to automate electronic circuits is planned, built (assemblers on
//! power, fed by the engineer) and only counted done once the circuits really come out. Power is an electric energy interface, so
//! this tests goals rather than the steam build order. Then military science (smelting beyond plates), stone not wasted, and research
//! by goal. `SPEED` (default 10); `TEST_SPACE_AGE` adds the DLC.
use super::util::{num, space_age, tool};
use crate::game::Game;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use regex::Regex;
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    // Its own ports, so it can run alongside test:autopilot. `ONLY=<name>` runs one of them (goals, goals-rates, goals-fresh, goals-steamed, goals-green).
    let only = std::env::var("ONLY").unwrap_or_default();
    let want = |name: &str| only.is_empty() || only == name;
    if want("goals") {
        with_server(
            "goals",
            StartOptions {
                space_age: space_age(),
                port: Some(ports::GOALS),
                ..Default::default()
            },
            body,
        )
        .await?;
    }
    if want("goals-rates") {
        super::goals_rates::run().await?;
    }
    if want("goals-fresh") {
        with_server(
            "goals-fresh",
            StartOptions {
                space_age: space_age(),
                port: Some(ports::GOALS),
                ..Default::default()
            },
            fresh,
        )
        .await?;
    }
    if want("goals-steamed") {
        with_server(
            "goals-steamed",
            StartOptions {
                space_age: space_age(),
                port: Some(ports::GOALS),
                ..Default::default()
            },
            steamed,
        )
        .await?;
    }
    if want("goals-supply") {
        with_server(
            "goals-supply",
            StartOptions {
                space_age: space_age(),
                port: Some(ports::GOALS),
                ..Default::default()
            },
            supply,
        )
        .await?;
    }
    if want("goals-green") {
        with_server(
            "goals-green",
            StartOptions {
                space_age: space_age(),
                port: Some(ports::GOALS),
                ..Default::default()
            },
            green,
        )
        .await?;
    }
    Ok(())
}

/// What a plate shortage is answered by on a grown Nauvis base (looked at in single ticks, nothing built): with electric drills
/// researched, and then everything, still a drill-fed line of burner machines (a furnace of smelted parts isn't planned from
/// scratch); with smelting columns that still grow, no line beside them.
async fn supply(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    game.test_spawn(None, None, None).await?;
    // (A base on power.)
    server
        .lua(concat!(
            "local s=game.surfaces[1] local at=s.find_non_colliding_position('electric-energy-interface',{-8,-8},40,1,true) ",
            "s.create_entity{name='electric-energy-interface',position=at,force='player'} ",
            "local p=s.find_non_colliding_position('medium-electric-pole',{at.x+2,at.y},10,1,true) ",
            "s.create_entity{name='medium-electric-pole',position=p,force='player'} rcon.print(1)",
        ))
        .await?;
    for (case, research) in [
        (
            "electric drills",
            "f.technologies['electric-mining-drill'].researched=true",
        ),
        ("electric furnaces too", "f.research_all_technologies()"),
    ] {
        let line = server
            .lua(&format!(
                "__ai-engineer-nayfall__ local f=game.forces.player for _,n in pairs({{'electronics','steam-power','automation-science-pack','automation'}}) do f.technologies[n].researched=true end {research} \
                 local G=mod('goals') local r=storage.engineers[0] local c=G.add(r,'iron-plate',54,'PLAYER') local plain=c.line and c.line.furnace or 'cells' c.status='CANCELLED' \
                 local g=G.add(r,'iron-plate',55,'PLAYER',nil,'supply1') local l=g.line \
                 rcon.print((l and (l.furnace..' '..l.drill..' burner '..tostring(prototypes.entity[l.furnace].burner_prototype~=nil)) or ('no line: '..tostring(g.no_line)))..' | a goal of the owner: '..plain) g.status='CANCELLED' g.add_tag=nil"
            ))
            .await?;
        check!(
            "goals/supply-electric",
            line.contains("burner true"),
            "{case}: a drill-fed line of burner furnaces ({line})"
        );
    }
    let columns = server
        .lua(concat!(
            "__ai-engineer-nayfall__ local f=game.forces.player f.technologies['logistic-science-pack'].researched=false ",
            "local G,S=mod('goals'),mod('supply_goals') local r=storage.engineers[0] local g=G.add(r,'logistic-science-pack',10,'PLAYER') ",
            "local function supplies() local n=0 for _,x in ipairs(G.list(0)) do if G.is_supply(x) and x.status~='CANCELLED' then n=n+1 end end return n end ",
            "local told=0 local function tell() told=told+1 end ",
            "storage.keep_busy=storage.keep_busy or {} storage.keep_busy[0]=true r.auto=r.auto or {} r.auto.route='vanilla' ",
            "r.auto.ore_plan={done=true,layout={},fields={['iron-ore']={},['copper-ore']={}}} ",
            "S.step(r,g,tell) local with=supplies()..' '..told..' '..tostring(g.short) ",
            "r.auto.ore_plan,storage.keep_busy[0],g.supply_at=nil,nil,nil S.step(r,g,tell) rcon.print(with..' | without '..supplies())",
        ))
        .await?;
    check!(
        "goals/supply-columns",
        columns.starts_with("0 0 ")
            && columns.contains("columns grow")
            && !columns.ends_with("without 0"),
        "columns that grow are waited for, else a line is asked for ({columns})"
    );
    Ok(())
}

/// The rung-2 fixture of the eval on Nauvis (red science researched with its goal COMPLETE, steam power researched, nothing built, no
/// green): the owner's `goal logistic-science-pack` goes all the way to COMPLETE by itself, with no model. Dumps the goal's state
/// and the engineer's job and log every game minute so a stall shows where.
async fn green(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua("game.surfaces[1].peaceful_mode=true for _,e in pairs(game.surfaces[1].find_entities_filtered{force=\"enemy\"}) do e.destroy() end")
        .await?;
    game.test_spawn(None, None, None).await?;
    server
        .lua(concat!(
            "__ai-engineer-nayfall__ local f=game.forces.player for _,n in pairs({\"electronics\",\"steam-power\",\"automation-science-pack\",\"automation\"}) do f.technologies[n].researched=true end ",
            "local G = mod('goals') ",
            "local ok,g=pcall(G.add,storage.engineers[0],\"automation-science-pack\",nil,\"PLAYER\") ",
            "if ok and type(g)==\"table\" and g.status then g.line,g.block=nil,nil local m=g.rate*0.9 ",
            "g.status,g.finished=\"COMPLETE\",game.tick g.reason=g.item..\" is automated: \"..G.verified_text(g,m,\"by hand (the engineer carries the inputs)\") ",
            "for _,k in ipairs(g.tasks or {}) do k.status=\"COMPLETE\" if k.kind==\"VERIFY\" then k.measured=m end end end ",
            // (A technology the owner started meanwhile, as the eval's model does: the goal's own research waits behind it.)
            "f.add_research(\"electric-mining-drill\") ",
            "rcon.print(tostring(ok)..\" \"..tostring(g.id or g))",
        ))
        .await
        .map(|r| println!("rung 1 goal: {r}"))?;
    let goal = tool(
        &game,
        "goal",
        json!({"item": "logistic-science-pack", "per_second": 0.167}),
    )
    .await?;
    let id = goal["id"].clone();
    // (The engineer's time on fuel, looked at once a second: refuelling and coal jobs against all.)
    server
        .lua(concat!(
            "__ai-engineer-nayfall__ storage.t_fuel={0,0} script.on_nth_tick(61,function() local j=storage.engineers[0].job ",
            "local d=j and j.describe or '' local t=storage.t_fuel t[2]=t[2]+1 ",
            "if d:find('refuel') or d:find('coal') or d:find('fuel') then t[1]=t[1]+1 end end) rcon.print(1)",
        ))
        .await?;
    server.lua("game.speed=30").await?;
    let mut next_dump = 1.0;
    let (mut at_30, mut checked_40) = (None, false);
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let minutes = game_minutes(server).await?;
        let status = tool(&game, "goal", json!({"action": "status", "id": id})).await?;
        if minutes >= 30.0 && at_30.is_none() {
            at_30 = Some(research(server).await?);
        }
        if (minutes >= 40.0 || status["status"] == "COMPLETE") && !checked_40 {
            checked_40 = true;
            let (share, now) = (fuel_share(server).await?, research(server).await?);
            println!(
                "at {minutes:.1} game min: {share:.2} of the time on fuel, research {now:.2} (1: done; at 30 min {at_30:?})"
            );
            if share >= 1.0 / 3.0 {
                return Err(format!(
                    "[goals/green] fuel takes {share:.2} of the engineer's time"
                ));
            }
            if now < 1.0 && at_30.is_some_and(|before| now <= before) {
                return Err(format!(
                    "[goals/green] research doesn't advance: {now:.2} at {minutes:.1} game min"
                ));
            }
        }
        if status["status"] == "COMPLETE" {
            let share = fuel_share(server).await?;
            println!(
                "green science goal COMPLETE at {minutes:.1} game min, {share:.2} of the time on fuel"
            );
            return held(server, &game, &id, minutes).await;
        }
        if minutes >= next_dump {
            next_dump = minutes + 2.0;
            let job = server
                .lua("__ai-engineer-nayfall__ local r=storage.engineers[0] local l=r.auto and r.auto.log or {} local o={} for i=math.max(1,#l-2),#l do o[#o+1]=tostring(type(l[i])==\"table\" and serpent.line(l[i]) or l[i]) end local f=game.forces.player local cr=f.current_research local lab=game.surfaces[1].find_entities_filtered{type=\"lab\"}[1] local ch=r.entity local inv=ch.get_main_inventory() rcon.print(serpent.line(r.job and (r.job.describe or r.job.kind) or \"no job\")..\" | research=\"..(cr and cr.name or \"-\")..\" \"..math.floor(f.research_progress*100)..\"% lab=\"..(lab and (lab.get_item_count(\"automation-science-pack\")..\" red, status \"..lab.status) or \"none\")..\" me: red \"..inv.get_item_count(\"automation-science-pack\")..\" fe \"..inv.get_item_count(\"iron-plate\")..\" cu \"..inv.get_item_count(\"copper-plate\")..\" | \"..table.concat(o,\" / \")..\" | auto:\"..(function() local x={} for k,v in pairs(r.auto or {}) do if type(v)~=\"table\" then x[#x+1]=k..\"=\"..tostring(v) end end table.sort(x) return table.concat(x,\",\") end)()..\" tick \"..game.tick..\" furnaces:\"..(function() local x={} for _,fu in pairs(game.surfaces[1].find_entities_filtered{name={\"stone-furnace\",\"steel-furnace\",\"electric-furnace\"}}) do x[#x+1]=\"(\"..fu.position.x..\",\"..fu.position.y..\" fuel \"..serpent.line(fu.get_fuel_inventory().get_contents(),{compact=true})..\" items \"..serpent.line(fu.get_inventory(defines.inventory.crafter_input).get_contents(),{compact=true})..\" out \"..serpent.line(fu.get_inventory(defines.inventory.crafter_output).get_contents(),{compact=true})..\")\" end return table.concat(x,\" \") end)())")
                .await?;
            println!(
                "[{minutes:.1} min] {} next={} waiting={} blocked={} | {job}",
                status["status"], status["next"], status["waiting"], status["reason"]
            );
        }
        if status["status"] == "BLOCKED" || minutes > 180.0 {
            return Err(format!(
                "[goals/green] the green science goal didn't complete ({} at {minutes:.1} game min): {status}",
                status["status"]
            ));
        }
    }
}

/// The share of the looks so far that found the engineer refuelling or fetching coal.
async fn fuel_share(server: &Server) -> R<f64> {
    let r = server
        .lua("__ai-engineer-nayfall__ rcon.print(storage.t_fuel[1] / math.max(storage.t_fuel[2], 1))")
        .await?;
    Ok(crate::case::number(&r))
}

/// The green science research: 1 once done, else its progress.
async fn research(server: &Server) -> R<f64> {
    let r = server
        .lua("local f=game.forces.player local t=f.technologies['logistic-science-pack'] rcon.print(t.researched and 1 or (f.current_research==t and f.research_progress or t.saved_progress))")
        .await?;
    Ok(crate::case::number(&r))
}

/// One good minute can be a stock running through: the goal's output, measured a minute apart five times after it
/// completed, has to average what completing takes (0.8 of 0.167 a second).
async fn held(server: &Server, game: &Game, id: &Value, from: f64) -> R<()> {
    let mut rates = Vec::new();
    while rates.len() < 5 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if game_minutes(server).await? < from + rates.len() as f64 + 1.0 {
            continue;
        }
        let status = tool(game, "goal", json!({"action": "status", "id": id})).await?;
        rates.push(status["measured_per_second"].as_f64().unwrap_or(0.0));
    }
    let mean = rates.iter().sum::<f64>() / rates.len() as f64;
    println!("green science a second, the five minutes after: {rates:?}, mean {mean:.3}");
    if mean < 0.8 * 0.167 {
        return Err(format!(
            "[goals/green] the rate didn't hold after completing: {rates:?}, mean {mean:.3}"
        ));
    }
    Ok(())
}

/// Steam power and red science researched (as after a milestone's research), no power built: the red science goal builds the steam
/// plant first, then goes on to its machines on that power instead of blocking for want of a powered pole.
async fn steamed(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua(concat!(
            "game.surfaces[1].peaceful_mode=true for _,e in pairs(game.surfaces[1].find_entities_filtered{force=\"enemy\"}) do e.destroy() end ",
            "local f=game.forces.player for _,n in pairs({\"electronics\",\"steam-power\",\"automation-science-pack\",\"automation\"}) do f.technologies[n].researched=true end",
        ))
        .await?;
    game.test_spawn(None, None, None).await?;
    let mut after = game.poll(0).await?["seq"].as_i64().unwrap_or(0);
    tool(
        &game,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    server.lua("game.speed=30").await?;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let poll = game.poll(after).await?;
        for item in poll["items"].as_array().into_iter().flatten() {
            after = after.max(item["id"].as_i64().unwrap_or(0));
            if item["kind"] == "goal_blocked" {
                return Err(format!(
                    "[goals/steamed] the goal blocked at {:.1} game min: {}",
                    game_minutes(server).await?,
                    item["data"]
                ));
            }
        }
        let state = server
            .lua("local s=game.surfaces[1] rcon.print(s.count_entities_filtered{name=\"steam-engine\"}..\" \"..s.count_entities_filtered{type=\"assembling-machine\"})")
            .await?;
        if state.trim().ends_with(" 0") || state.trim().starts_with("0 ") {
            if game_minutes(server).await? > 40.0 {
                let status = tool(&game, "goal", json!({"action": "status"})).await?;
                return Err(format!(
                    "[goals/steamed] no steam plant and assembler after 40 game minutes ({state}): {status}"
                ));
            }
            continue;
        }
        println!(
            "steamed map: steam plant and assembler built at {:.1} game min",
            game_minutes(server).await?
        );
        return Ok(());
    }
}

/// A new game, nothing researched or built, keep-busy off: an owner's powered goal does the research by doing that unlocks steam
/// itself (the plates smelted), instead of waiting on power for good.
async fn fresh(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua("game.surfaces[1].peaceful_mode=true for _,e in pairs(game.surfaces[1].find_entities_filtered{force=\"enemy\"}) do e.destroy() end")
        .await?;
    game.test_spawn(None, None, None).await?;
    tool(
        &game,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 1}),
    )
    .await?;
    server.lua("game.speed=30").await?;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let state = server
            .lua("rcon.print(tostring(game.forces.player.technologies[\"steam-power\"].researched)..\" \"..game.surfaces[1].count_entities_filtered{name=\"steam-engine\"})")
            .await?;
        if state.trim() == "true 1" {
            println!(
                "fresh map: steam power built at {:.1} game min",
                game_minutes(server).await?
            );
            return Ok(());
        }
        if game_minutes(server).await? > 25.0 {
            let status = tool(&game, "goal", json!({"action": "status"})).await?;
            return Err(format!(
                "[goals/fresh] no steam power after 25 game minutes ({state}): {status}"
            ));
        }
    }
}

async fn game_minutes(server: &Server) -> R<f64> {
    Ok(crate::case::number(&server.lua("rcon.print(game.tick)").await?) / 3600.0)
}

/// Polls every 2 s until a goal_done / goal_blocked event (of `only`, when given) arrives, printing the engineer's line when it changes.
async fn wait_goal(
    server: &Server,
    game: &Game,
    after: &mut i64,
    only: Option<&str>,
    limit_minutes: f64,
    last: &mut String,
) -> R<Value> {
    let started = game_minutes(server).await?;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let poll = game.poll(*after).await?;
        let mut done = None;
        for item in poll["items"].as_array().into_iter().flatten() {
            *after = (*after).max(item["id"].as_i64().unwrap_or(0));
            let kind = item["kind"].as_str().unwrap_or("");
            if (kind == "goal_done" || kind == "goal_blocked")
                && only.is_none_or(|g| item["data"]["goal"] == g)
            {
                done = Some(item.clone());
            }
        }
        let seen = tool(game, "observe", json!({"radius": 32})).await?;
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
        let minutes = game_minutes(server).await? - started;
        if line != *last {
            println!("[{minutes:.1} min] {line}");
        }
        *last = line;
        if let Some(d) = done {
            return Ok(d);
        }
        if minutes > limit_minutes {
            return Err(format!(
                "The goal wasn't done within {limit_minutes} game minutes"
            ));
        }
    }
}

async fn body(server: &Server) -> R<()> {
    let speed: f64 = std::env::var("SPEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10.0);
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    // A flat area with no ore or biters, power from an energy interface and one pole, and the research assemblers need (the goal's
    // research is checked in test:game and its plan; here it's about building).
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do e.destroy() end ",
            "local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            "local eei=s.create_entity{name=\"electric-energy-interface\",position={-12,-12},force=\"player\"} ",
            "eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
            "s.create_entity{name=\"small-electric-pole\",position={-10.5,-10.5},force=\"player\"} ",
            "local f=game.forces.player for _,n in pairs({\"steam-power\",\"electronics\",\"automation-science-pack\",\"automation\",\"logistics\"}) do f.technologies[n].researched=true end ",
            "f.chart(s,{{-96,-96},{96,96}}) rcon.print(\"ready\")",
        ))
        .await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    // Materials for the machines and their feed (the base would supply plates; there's none here).
    server
        .lua(concat!(
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ",
            "for _,i in pairs({{\"iron-plate\",600},{\"copper-plate\",600},{\"wood\",40}}) do e.insert{name=i[1],count=i[2]} end",
        ))
        .await?;
    let mut after = game.poll(0).await?["seq"].as_i64().unwrap_or(0);
    server.lua(&format!("game.speed={speed}")).await?;

    let goal = tool(
        &game,
        "goal",
        json!({"item": "electronic-circuit", "per_minute": 15}),
    )
    .await?;
    println!(
        "goal: {}",
        serde_json::to_string_pretty(&goal).unwrap_or_default()
    );
    check_eq!(
        "goals/circuits",
        goal["status"],
        json!("ACTIVE"),
        "the circuits goal is active"
    );
    let mut last = String::new();
    let done = wait_goal(server, &game, &mut after, None, 20.0, &mut last).await?;
    println!("event: {done}");
    check_eq!(
        "goals/circuits",
        done["kind"],
        json!("goal_done"),
        "{}",
        done["data"]
    );
    let status = tool(&game, "goal", json!({"action": "status", "id": goal["id"]})).await?;
    println!(
        "status: {}",
        serde_json::to_string_pretty(&status).unwrap_or_default()
    );
    check_eq!(
        "goals/circuits",
        status["status"],
        json!("COMPLETE"),
        "complete once measured"
    );
    let re = Regex::new(r"now ([\d.]+)/s").map_err(|e| e.to_string())?;
    let last_task = status["tasks"]
        .as_array()
        .and_then(|t| t.last())
        .map(|t| {
            t.as_str()
                .map(String::from)
                .unwrap_or_else(|| t.to_string())
        })
        .unwrap_or_default();
    let measured = re
        .captures(&last_task)
        .and_then(|c| c[1].parse::<f64>().ok())
        .unwrap_or(f64::NAN)
        * 60.0;
    check!(
        "goals/circuits",
        measured >= 12.0,
        "measured {measured}/min (a second {})",
        measured / 60.0
    );
    // The machines are the engineer's, on power, and the circuits collect in the chest.
    let built = server
        .lua_json(concat!(
            "local s=game.surfaces[1] local c={assemblers=0,powered=0,chest=0} ",
            "for _,a in pairs(s.find_entities_filtered{type=\"assembling-machine\"}) do c.assemblers=c.assemblers+1 ",
            "if a.is_connected_to_electric_network() then c.powered=c.powered+1 end end ",
            "for _,ch in pairs(s.find_entities_filtered{name=\"wooden-chest\"}) do c.chest=c.chest+ch.get_item_count(\"electronic-circuit\") end ",
            "c.links=0 for _,i in pairs(s.find_entities_filtered{name=\"inserter\"}) do local p,d=i.pickup_target,i.drop_target ",
            "if p and d and p.type==\"assembling-machine\" and d.type==\"assembling-machine\" and p.get_recipe().name==\"copper-cable\" then c.links=c.links+1 end end ",
            "rcon.print(helpers.table_to_json(c))",
        ))
        .await?;
    println!("built: {built}");
    check!(
        "goals/built",
        num(&built["assemblers"]) >= 2.0 && built["powered"] == built["assemblers"],
        "cable and circuit assemblers on power"
    );
    check!(
        "goals/built",
        num(&built["chest"]) > 0.0,
        "circuits collect in the output chest"
    );
    check_eq!(
        "goals/built",
        built["links"],
        json!(1),
        "an inserter passes cable from its assembler straight into the circuit assembler"
    );
    // Keep-busy is off: nothing of its own was started.
    let all = tool(&game, "goal", json!({"action": "status"})).await?;
    check_eq!(
        "goals/ledger",
        all["goals"].as_array().map(Vec::len),
        Some(1),
        "no goals besides the owner's"
    );
    // A young goal with a small hand-fed input (gears: 12 iron plates a minute) is short of nothing: no supply goal, no word.
    let gears = tool(
        &game,
        "goal",
        json!({"item": "iron-gear-wheel", "per_minute": 6}),
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(15)).await;
    let seen = tool(
        &game,
        "goal",
        json!({"action": "status", "id": gears["id"]}),
    )
    .await?;
    let listed = tool(&game, "goal", json!({"action": "status"})).await?;
    let told = server
        .lua("__ai-engineer-nayfall__ local n=0 for _,l in ipairs(storage.engineers[0].auto.log or {}) do if serpent.line(l):find('short of iron') and serpent.line(l):find('gear') then n=n+1 end end rcon.print(n)")
        .await?;
    check!(
        "goals/young-goal",
        !seen.to_string().contains("short of")
            && listed["goals"].as_array().map(Vec::len) == Some(2)
            && told.trim() == "0",
        "a small hand-fed input of a young goal is no shortage ({seen}; {listed}; told {told})"
    );
    tool(
        &game,
        "goal",
        json!({"action": "cancel", "id": gears["id"]}),
    )
    .await?;

    // Upkeep held back for the goals goes on when keep-busy finds nothing else to do (asked in one tick, its general route
    // stubbed to find nothing).
    let upkeep = server
        .lua(concat!(
            "__ai-engineer-nayfall__ local AP,D,S,B=mod('autopilot'),mod('autopilot_decide'),mod('autopilot_survey'),mod('built') ",
            "local r=storage.engineers[0] local e=r.entity local at=e.surface.find_non_colliding_position('stone-furnace',{e.position.x+6,e.position.y},20,1,true) ",
            "local m=e.surface.create_entity{name='stone-furnace',position=at,force=e.force} B.add(r,m) e.insert{name='coal',count=20} ",
            "local s=r.auto or {} r.auto=s local route,after=s.route,s.upkeep_after s.route,s.upkeep_after='general',game.tick+18000 ",
            "local g=AP.general AP.general=function() return nil,'nothing' end local a=D.decide(r,S.survey(r),true) AP.general=g ",
            "s.route,s.upkeep_after=route,after B.remove(r,m.unit_number) m.destroy() rcon.print(a and (a.describe or a.kind) or 'none')",
        ))
        .await?;
    check!(
        "goals/held-upkeep",
        upkeep.contains("refuel"),
        "idle with a machine low on fuel: refuelled ({upkeep})"
    );

    // A paused goal stops its work; resumed, it carries on (and stays complete).
    check_eq!(
        "goals/pause",
        tool(&game, "goal", json!({"action": "pause", "id": goal["id"]})).await?["status"],
        json!("PAUSED"),
        "paused"
    );
    let poll = game.poll(after).await?;
    check!(
        "goals/pause",
        crate::case::falsy(&poll["autopilot"]),
        "nothing left to do while paused"
    );
    check_eq!(
        "goals/pause",
        tool(&game, "goal", json!({"action": "resume", "id": goal["id"]})).await?["status"],
        json!("COMPLETE"),
        "resumed, still complete"
    );
    // Asked for again while paused, it is taken up where it was paused, as a resume does.
    tool(&game, "goal", json!({"action": "pause", "id": goal["id"]})).await?;
    tool(
        &game,
        "goal",
        json!({"action": "add", "item": goal["item"]}),
    )
    .await?;
    let again = server
        .lua(&format!(
            "__ai-engineer-nayfall__ rcon.print(mod('goals').get(0,{}).status)",
            goal["id"]
        ))
        .await?;
    check_eq!(
        "goals/pause",
        again.trim(),
        "COMPLETE",
        "asked for again, still complete"
    );

    // Smelting beyond plates: military science needs steel and bricks, made in furnaces the engineer fuels and feeds, with the bricks
    // passed straight to the wall assembler. Its research is done here, and the circuits goal paused so the engineer isn't busy
    // feeding both.
    tool(&game, "goal", json!({"action": "pause", "id": goal["id"]})).await?;
    server
        .lua(concat!(
            "local f=game.forces.player for _,n in pairs({\"logistic-science-pack\",\"steel-processing\",\"military\",\"military-2\",\"stone-wall\",\"military-science-pack\"}) do f.technologies[n].researched=true end ",
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ",
            "for _,i in pairs({{\"iron-plate\",600},{\"copper-plate\",200},{\"coal\",300},{\"stone\",400}}) do e.insert{name=i[1],count=i[2]} end rcon.print(\"ok\")",
        ))
        .await?;
    let military = tool(
        &game,
        "goal",
        json!({"item": "military-science-pack", "per_minute": 5}),
    )
    .await?;
    println!(
        "goal military: {}",
        serde_json::to_string_pretty(&military).unwrap_or_default()
    );
    check_eq!(
        "goals/military",
        military["status"],
        json!("ACTIVE"),
        "{}",
        military["reason"]
    );
    let id = military["id"].as_str().unwrap_or("").to_string();
    let done = wait_goal(server, &game, &mut after, Some(&id), 30.0, &mut last).await?;
    println!("event: {done}");
    check_eq!(
        "goals/military",
        done["kind"],
        json!("goal_done"),
        "{}",
        done["data"]
    );
    let smelted = server
        .lua_json(concat!(
            "local s=game.surfaces[1] local c={steel=0,brick=0,fueled=0,furnaces=0,brick_link=0,packs=0} ",
            "for _,f in pairs(s.find_entities_filtered{name={\"stone-furnace\",\"steel-furnace\",\"electric-furnace\"}}) do c.furnaces=c.furnaces+1 ",
            "if f.get_fuel_inventory().get_item_count(\"coal\")>0 then c.fueled=c.fueled+1 end ",
            "if f.products_finished>0 then local r=f.get_recipe() or f.previous_recipe local n=r and (r.name or (r.prototype and r.prototype.name)) ",
            "if f.get_item_count(\"steel-plate\")>0 or n==\"steel-plate\" then c.steel=c.steel+1 end ",
            "if f.get_item_count(\"stone-brick\")>0 or n==\"stone-brick\" then c.brick=c.brick+1 end end end ",
            "for _,i in pairs(s.find_entities_filtered{name=\"inserter\"}) do local p,d=i.pickup_target,i.drop_target ",
            "if p and d and p.name:find(\"furnace\") and d.type==\"assembling-machine\" and d.get_recipe().name==\"stone-wall\" then c.brick_link=c.brick_link+1 end end ",
            "for _,ch in pairs(s.find_entities_filtered{name=\"wooden-chest\"}) do c.packs=c.packs+ch.get_item_count(\"military-science-pack\") end ",
            "rcon.print(helpers.table_to_json(c))",
        ))
        .await?;
    println!("smelted: {smelted}");
    check!(
        "goals/military",
        num(&smelted["steel"]) >= 1.0 && num(&smelted["brick"]) >= 1.0,
        "steel and brick furnaces have smelted"
    );
    check!(
        "goals/military",
        smelted["fueled"] == smelted["furnaces"],
        "every furnace has fuel"
    );
    check!(
        "goals/military",
        num(&smelted["brick_link"]) >= 1.0,
        "an inserter passes bricks from a furnace into the wall assembler"
    );
    check!(
        "goals/military",
        num(&smelted["packs"]) > 0.0,
        "military science collects in the output chest"
    );
    // Stone isn't wasted: a stone-wall goal (bricks into walls) started while the engineer holds plenty of bricks: the brick furnace's
    // raw input is not refilled (no stone mined for it) and the wall assembler is given bricks by hand instead. (The finished military
    // goal is no longer fed.)
    server
        .lua(concat!(
            "local s=game.surfaces[1] local c=s.find_entities_filtered{type=\"character\"}[1] ",
            "c.remove_item{name=\"stone\",count=100000} c.insert{name=\"stone-brick\",count=600} c.insert{name=\"iron-plate\",count=200} c.insert{name=\"copper-plate\",count=100} rcon.print(\"bricks\")",
        ))
        .await?;
    let wall_goal = tool(
        &game,
        "goal",
        json!({"item": "stone-wall", "per_minute": 10}),
    )
    .await?;
    check_eq!(
        "goals/stone",
        wall_goal["status"],
        json!("ACTIVE"),
        "the stone-wall goal was planned: {wall_goal}"
    );
    let character = "game.surfaces[1].find_entities_filtered{type=\"character\"}[1]";
    let furnace_stone = "local n=0 for _,f in pairs(game.surfaces[1].find_entities_filtered{name={\"stone-furnace\",\"steel-furnace\",\"electric-furnace\"},force=\"player\"}) do n=n+f.get_item_count(\"stone\") end rcon.print(n)";
    let stone_before = crate::case::number(
        &server
            .lua(&format!(
                "rcon.print({character}.get_item_count(\"stone\"))"
            ))
            .await?,
    );
    let furnace_stone_before = crate::case::number(&server.lua(furnace_stone).await?);
    // The wall goal gets built and verified from the bricks carried: done (COMPLETE) with the engineer's bricks used up some and no
    // stone mined or put into the brick furnace for them.
    let mut wall_done = false;
    for _ in 0..150 {
        if wall_done {
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        wall_done = server
            .mod_lua("for _,g in pairs(storage.goals[0].list) do if g.item==\"stone-wall\" and g.status==\"COMPLETE\" then rcon.print(\"yes\") return end end rcon.print(\"no\")")
            .await?
            .trim()
            == "yes";
    }
    let ledger = if wall_done {
        String::new()
    } else {
        server
            .mod_lua(concat!(
                "local o={} for _,g in pairs(storage.goals[0].list) do o[#o+1]=g.id..\" \"..g.item..\" \"..g.status..\" \"..tostring(g.reason):sub(1,160) end ",
                "local r=storage.engineers[0] o[#o+1]=\"job=\"..tostring(r.job and r.job.describe) rcon.print(table.concat(o,\" | \"))",
            ))
            .await?
    };
    let bricks_after = crate::case::number(
        &server
            .lua(&format!(
                "rcon.print({character}.get_item_count(\"stone-brick\"))"
            ))
            .await?,
    );
    let stone_after = crate::case::number(
        &server
            .lua(&format!(
                "rcon.print({character}.get_item_count(\"stone\"))"
            ))
            .await?,
    );
    let furnace_stone_after = crate::case::number(&server.lua(furnace_stone).await?);
    check!(
        "goals/stone",
        wall_done,
        "the stone-wall goal was verified (goals: {ledger})"
    );
    check!(
        "goals/stone",
        bricks_after < 600.0,
        "the walls were made from the bricks carried ({bricks_after} of 600 left)"
    );
    // (A few stone are mined to craft the goal's own furnaces, 5 each: what the rule stops is stone for refilling the furnace's input,
    // which was 32 and 50 at a time.)
    check!(
        "goals/stone",
        stone_after - stone_before <= 10.0 && furnace_stone_after <= furnace_stone_before,
        "no stone was mined for the brick furnace's input while bricks are held (inventory {stone_before} -> {stone_after}, furnaces hold {furnace_stone_before} -> {furnace_stone_after})"
    );
    // Research by goal, not bulk inserts: while a goal makes military science, the first insert of it into a lab answers with a pointer
    // to the goal; the same insert asked again (the owner's explicit request) goes through.
    server
        .lua(concat!(
            "local s=game.surfaces[1] local lab=s.create_entity{name=\"lab\",position={-4.5,30.5},force=\"player\"} ",
            "s.create_entity{name=\"small-electric-pole\",position={-6.5,30.5},force=\"player\"} ",
            "game.surfaces[1].find_entities_filtered{type=\"character\"}[1].insert{name=\"military-science-pack\",count=10} rcon.print(\"lab\")",
        ))
        .await?;
    let first = game
        .tool(
            "insert",
            json!({"x": -4.5, "y": 30.5, "item": "military-science-pack", "count": 5}),
        )
        .await?;
    check!(
        "goals/research-advisory",
        first.ok,
        "the insert goes ahead: {}",
        first.error
    );
    check_match!(
        "goals/research-advisory",
        json!(first.result).to_string(),
        "makes military-science-pack: a science goal keeps labs supplied",
        "the result carries the advisory pointing to the goal ({})",
        first.result
    );
    // (Packs reached the lab: nothing was refused, so the owner's explicit request is honoured at once, and an internal feeding step
    // has no advisory.)
    let mut in_lab = 0.0;
    for _ in 0..40 {
        if in_lab >= 5.0 {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        in_lab = crate::case::number(
            &server
                .lua("rcon.print(game.surfaces[1].find_entities_filtered{type=\"lab\",position={-4.5,30.5},radius=1}[1].get_inventory(defines.inventory.lab_input).get_item_count(\"military-science-pack\"))")
                .await?,
        );
    }
    check!(
        "goals/research-advisory",
        in_lab >= 5.0,
        "the packs reached the lab ({in_lab})"
    );
    println!("GOALS TEST PASSED");
    Ok(())
}
