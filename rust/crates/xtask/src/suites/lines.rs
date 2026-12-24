//! A self-running line on Nauvis: an iron-plate goal with keep-busy off is built as burner drills on iron ore
//! dropping straight into furnaces, inserters taking the plates into chests, and nobody carries ore. `SPEED` (default 20).
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::json;
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("lines", StartOptions::port(ports::LINES), body).await
}

async fn body(server: &Server) -> R<()> {
    let speed: f64 = std::env::var("SPEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20.0);
    let game = server.game("lines-test");
    let mut seen: Vec<String> = vec![];
    let result = async {
        server.lua("rcon.print(1)").await?;
        server.lua("for _,e in pairs(game.surfaces[1].find_entities_filtered{force=\"enemy\"}) do e.destroy() end rcon.print(1)").await?;
        game.test_spawn(Some((0.0, 0.0)), None, None).await?;
        let added = game.tool("goal", json!({"item": "iron-plate", "per_minute": 10})).await?;
        println!("goal: {}", added.result);
        check!("lines/goal", added.ok && added.result["status"] == "ACTIVE", "the goal is active: {} {}", added.result, added.error);
        check_eq!("lines/goal", added.result["fed"], json!("by its own drills"), "planned as a line");
        server.lua(&format!("game.speed={speed}")).await?;
        let mut build_after = 0;
        let plates = "local n=0 for _,c in pairs(game.surfaces[1].find_entities_filtered{type=\"container\",force=\"player\"}) do n=n+c.get_item_count(\"iron-plate\") end rcon.print(n)";
        let got = server
            .until_every("iron plates in the line's chests", 600.0, Duration::from_secs(2), async || {
                let p = game.poll_full(0, false, false, build_after).await?;
                for l in p["build_log"].as_array().into_iter().flatten() {
                    build_after = build_after.max(l["n"].as_i64().unwrap_or(0));
                    let text = l["text"].as_str().unwrap_or("").to_string();
                    if seen.last() != Some(&text) {
                        println!("  build: {text}");
                        seen.push(text);
                    }
                }
                let n = crate::case::number(&server.lua(plates).await?);
                Ok((n >= 10.0).then_some(n))
            })
            .await?;
        let drills = crate::case::number(
            &server
                .lua("local n=0 for _,d in pairs(game.surfaces[1].find_entities_filtered{name=\"burner-mining-drill\"}) do local t=d.drop_target if t and t.name:find(\"furnace\") then n=n+1 end end rcon.print(n)")
                .await?,
        );
        println!("plates: {got} drills into furnaces: {drills}");
        check!("lines/drills", drills >= 1.0, "drills drop into the furnaces");
        check!("lines/no-carrying", !seen.iter().any(|t| t.contains("feeding the iron-plate machines")), "nobody carries ore to the furnaces");
        // Its own drills feed it: the main bus coming up doesn't take its furnaces away (they were picked up and put back for ever).
        let moved = server
            .mod_lua(concat!(
                "local cells,goals=mod('cells'),mod('goals') local rec for _,r in pairs(storage.engineers) do rec=r end ",
                "local g for _,x in ipairs(goals.runnable(rec,false)) do if x.line then g=x end end ",
                "local was=g.status g.status='COMPLETE' local s={bus_slots={},fails={}} ",
                "local a=cells.move_to_bus(rec,{science={},inserters={}},{state=function() return s end,tell=function() end},false) ",
                "g.status=was rcon.print((a and a.describe or 'stays')..' '..tostring(s.moved and next(s.moved)))"
            ))
            .await?;
        check_eq!("lines/bus", moved.trim(), "stays nil", "a line fed by its own drills isn't moved to the bus");
        println!("Lines test passed.");
        Ok(())
    }
    .await;
    if result.is_err() {
        eprintln!(
            "log: {}",
            seen.iter()
                .rev()
                .take(15)
                .rev()
                .cloned()
                .collect::<Vec<_>>()
                .join(" | ")
        );
    }
    result
}
