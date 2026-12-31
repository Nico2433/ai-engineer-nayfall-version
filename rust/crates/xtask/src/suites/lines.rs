//! A self-running line on Nauvis: an iron-plate goal with keep-busy off is built as burner drills on iron ore
//! dropping straight into furnaces, inserters taking the plates into chests, and nobody carries ore. `SPEED` (default 20).
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::json;
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("lines", StartOptions::port(ports::LINES), body).await?;
    with_server("lines", StartOptions::port(ports::LINES), keep_busy).await
}

async fn body(server: &Server) -> R<()> {
    let speed: f64 = crate::case::selector("SPEED")
        .and_then(|v| v.parse().ok())
        .unwrap_or(20.0);
    let game = server.game("lines-test");
    let mut seen: Vec<String> = vec![];
    let result = async {
        server.lua("rcon.print(1)").await?;
        server.lua("for _,e in pairs(game.surfaces[1].find_entities_filtered{force=\"enemy\"}) do e.destroy() end rcon.print(1)").await?;
        game.test_spawn(Some((0.0, 0.0)), None, None).await?;
        let added = game.tool("goal", json!({"item": "iron-plate", "per_minute": 30})).await?;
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
        println!("plates: {got}");
        // (Every pair the line was planned with: the furnace the engineer smelts its own first ore in isn't one of them.)
        let fed = server
            .mod_lua("local goals=mod('goals') local want=0 for _,x in ipairs(goals.runnable(storage.engineers[0],false)) do if x.line then want=x.line.units end end local n=0 for _,d in pairs(game.surfaces[1].find_entities_filtered{name='burner-mining-drill'}) do local t=d.drop_target if t and t.name:find('furnace') then n=n+1 end end rcon.print(n..' of '..want)")
            .await?;
        println!("drills into furnaces: {fed}");
        check!(
            "lines/drills",
            fed.trim().split_once(" of ").is_some_and(|(a, b)| a == b && a != "0"),
            "every drill of the line drops into its furnace ({fed})"
        );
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
        // Its ore used up: it says so once, keeps no rate from before, and asked for again is planned anew. A paused drill
        // is not mined out.
        let id = added.result["id"].clone();
        server
            .until_every("the line measured", 600.0, Duration::from_secs(2), async || {
                let s = game.tool("goal", json!({"action":"status","id":id})).await?.result;
                Ok((s["status"] == "COMPLETE").then_some(()))
            })
            .await?;
        crate::suites::util::without_kits(server, "lines/no-kit").await?;
        let mut after = game.poll(0).await?["seq"].as_i64().unwrap_or(0);
        let paused = server
            .mod_lua("local d = game.surfaces[1].find_entities_filtered{name='burner-mining-drill'}[1] d.disabled_by_script = true local g = mod('goals').runnable(storage.engineers[0], false) local n = 0 for _, x in ipairs(g) do if x.line then n = (mod('mined_out').look(game.surfaces[1], x)) end end d.disabled_by_script = false rcon.print(n)")
            .await?;
        check_eq!("lines/mined", paused.trim(), "0", "a paused drill isn't mined out");
        // One drill of the two dry: the engineer's own needs take the line as it is; a player asking gets another beside
        // it, and is told what this one still gives.
        const DRAIN: &str = "local p=d.position for _,r in pairs(game.surfaces[1].find_entities_filtered{type='resource',area={{p.x-0.9,p.y-0.9},{p.x+0.9,p.y+0.9}}}) do r.amount=1 end";
        server
            .lua(&format!("local d=game.surfaces[1].find_entities_filtered{{name='burner-mining-drill'}}[1] {DRAIN} rcon.print(1)"))
            .await?;
        server
            .until_every("one drill dry", 120.0, Duration::from_secs(2), async || {
                let s = game.tool("goal", json!({"action":"status","id":id})).await?.result;
                Ok((s["operating"] == "MINED_OUT").then_some(()))
            })
            .await?;
        let own = server
            .mod_lua("local G = mod('goals') local rec = storage.engineers[0] local n = #G.list(0) local out = {} for _, origin in ipairs({'AUTONOMOUS', 'PLAYER'}) do local g, had = G.add(rec, 'iron-plate', 30, origin) out[#out + 1] = g.id .. ' ' .. tostring(had) end rcon.print(table.concat(out, ' ') .. ' ' .. (#G.list(0) - n))")
            .await?;
        let same = id.as_str().unwrap_or("");
        check_eq!("lines/mined", own.trim(), format!("{same} true {same} true 0"), "the engineer's own asking plans nothing new");
        // What other goals may count on from it is what the drills with ore give, not what was planned.
        const COUNTED: &str = "storage.hands_off = nil rcon.print(math.floor((mod('goals').hands_off(storage.engineers[0])['iron-plate'] or 0) + 0.5))";
        let half = server.mod_lua(COUNTED).await?;
        check_eq!("lines/mined", half.trim(), "15", "half its drills dry: it counts for half");
        let beside = game.tool("goal", json!({"item": "iron-plate", "per_minute": 30})).await?;
        check!(
            "lines/mined",
            beside.ok && beside.result["id"] != id && beside.result["beside"].as_str().is_some_and(|t| t.contains("still gives about 0.25") && t.contains("stays")),
            "a player gets another, told what the old one gives: {} {}",
            beside.result,
            beside.error
        );
        let old = game.tool("goal", json!({"action":"status","id":id})).await?.result;
        check!("lines/mined", old["status"] == "COMPLETE", "the old one stays: {old}");
        game.tool("goal", json!({"action":"cancel","id":beside.result["id"]})).await?;
        server
            .lua("for _,d in pairs(game.surfaces[1].find_entities_filtered{name='burner-mining-drill'}) do local p=d.position for _,r in pairs(game.surfaces[1].find_entities_filtered{type='resource',area={{p.x-0.9,p.y-0.9},{p.x+0.9,p.y+0.9}}}) do r.amount=1 end end rcon.print(1)")
            .await?;
        let mut said = Vec::new();
        for _ in 0..30 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let p = game.poll(after).await?;
            for item in p["items"].as_array().into_iter().flatten() {
                after = after.max(item["id"].as_i64().unwrap_or(0));
                let text = item["data"]["result"].as_str().unwrap_or("");
                if text.starts_with("MINED_OUT") {
                    said.push(text.to_string());
                }
            }
        }
        let dry = game.tool("goal", json!({"action":"status","id":id})).await?.result;
        check!(
            "lines/mined",
            dry["operating"] == "MINED_OUT" && dry["verified"].is_null() && dry["measured_per_second"].is_null(),
            "the line says its ore is gone: {dry}"
        );
        check!("lines/mined", said.len() == 1, "said once: {said:?}");
        let none = server.mod_lua(COUNTED).await?;
        check_eq!("lines/mined", none.trim(), "0", "all its drills dry: it counts for nothing");
        let again = game.tool("goal", json!({"item": "iron-plate", "per_minute": 30})).await?;
        check!("lines/mined", again.ok && again.result["id"] != id, "planned again: {} {}", again.result, again.error);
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

/// Keep-busy's own drill line: with one drill dry it takes it as it is; with all dry it plans the line anew, once.
async fn keep_busy(server: &Server) -> R<()> {
    let game = server.game("lines-keep-busy");
    server.lua("for _,e in pairs(game.surfaces[1].find_entities_filtered{force=\"enemy\"}) do e.destroy() end rcon.print(1)").await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let added = game
        .tool("goal", json!({"item": "iron-plate", "per_minute": 30}))
        .await?;
    let id = added.result["id"].clone();
    let status = async || {
        Ok::<_, String>(
            game.tool("goal", json!({"action":"status","id":id}))
                .await?
                .result,
        )
    };
    server.lua("game.speed=20").await?;
    server
        .until_every(
            "the line measured",
            600.0,
            Duration::from_secs(2),
            async || Ok((status().await?["status"] == "COMPLETE").then_some(())),
        )
        .await?;
    // (The line made keep-busy's own, as one it added to feed its science would be.)
    server
        .mod_lua("for _, g in ipairs(mod('goals').list(0)) do g.origin, g.root_origin = 'AUTONOMOUS', 'AUTONOMOUS' end rcon.print(1)")
        .await?;
    game.test_keep_busy(true).await?;
    const PLATES: &str = "local n, live = 0, 0 for _, g in ipairs(mod('goals').list(0)) do if g.item == 'iron-plate' then n = n + 1 if g.status ~= 'CANCELLED' then live = live + 1 end end end rcon.print(n .. ' ' .. live)";
    // (The line's own drills, the first `@n@` of them: keep-busy builds others.)
    const DRAIN: &str = "local s=game.surfaces[1] for i,u in ipairs(mod('goals').list(0)[1].block.direct.units) do if i <= @n@ then local d=s.find_entities_filtered{type='mining-drill',position=u.drill,radius=0.5}[1] local p=d.position for _,r in pairs(s.find_entities_filtered{type='resource',area={{p.x-0.9,p.y-0.9},{p.x+0.9,p.y+0.9}}}) do r.amount=1 end end end rcon.print(1)";
    server.mod_lua(&DRAIN.replace("@n@", "1")).await?;
    server
        .until_every("one drill dry", 120.0, Duration::from_secs(2), async || {
            Ok((status().await?["operating"] == "MINED_OUT").then_some(()))
        })
        .await?;
    // (Twenty seconds at 20 times: keep-busy decides every half second of game time.)
    tokio::time::sleep(Duration::from_secs(20)).await;
    check_eq!(
        "lines/keep-busy",
        server.mod_lua(PLATES).await?.trim(),
        "1 1",
        "one drill dry: no new goal"
    );
    server.mod_lua(&DRAIN.replace("@n@", "99")).await?;
    server
        .until_every(
            "the line planned anew",
            120.0,
            Duration::from_secs(2),
            async || Ok((server.mod_lua(PLATES).await?.trim() == "2 1").then_some(())),
        )
        .await
        .map_err(|e| format!("[lines/keep-busy-dry] {e}: {}", "keep-busy's line, all dry"))?;
    tokio::time::sleep(Duration::from_secs(20)).await;
    check_eq!(
        "lines/keep-busy-dry",
        server.mod_lua(PLATES).await?.trim(),
        "2 1",
        "planned anew once, the dry one let go"
    );
    let old = status().await?;
    check!(
        "lines/keep-busy-dry",
        old["status"] == "CANCELLED",
        "the dry one: {old}"
    );
    println!("Lines keep-busy test passed.");
    Ok(())
}
