//! Real-game test of keep-busy's storage (former scripts/test-stash.ts): with the engineer's inventory nearly full of ore, it builds an
//! iron chest near home and puts the ore in it.
use crate::R;
use crate::case::ensure;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use serde_json::Value;
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("stash", StartOptions::port(ports::STASH), body).await
}

async fn inventory(server: &Server) -> R<(f64, f64)> {
    let v = server
        .lua_json(concat!(
            r#"local e=game.surfaces[1].find_entities_filtered{type="character"}[1] local inv=e.get_main_inventory() "#,
            r#"rcon.print(helpers.table_to_json({free=inv.count_empty_stacks(),ore=e.get_item_count("iron-ore")+e.get_item_count("copper-ore")}))"#,
        ))
        .await?;
    Ok((
        v["free"].as_f64().unwrap_or(f64::NAN),
        v["ore"].as_f64().unwrap_or(f64::NAN),
    ))
}

async fn body(server: &Server) -> R<()> {
    server.lua(r#"rcon.print("ok")"#).await?;
    server.lua(r#"rcon.print("ok")"#).await?;
    // Flat grass with no ore, so the build order has nothing to start on.
    server
        .lua(concat!(
            r#"local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end "#,
            r#"local t={} for x=-60,60 do for y=-60,60 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) rcon.print("ok")"#,
        ))
        .await?;
    let game = server.game("test-app");
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    // Plates for three iron chests (8 each): the flat ground has no iron ore to smelt more from.
    server
        .lua(concat!(
            r#"local e=game.surfaces[1].find_entities_filtered{type="character"}[1] e.insert{name="iron-plate",count=24} "#,
            "local inv=e.get_main_inventory() local i=0 while inv.count_empty_stacks()>3 do ",
            r#"e.insert{name=(i%2==0) and "iron-ore" or "copper-ore",count=50} i=i+1 end rcon.print("ok")"#,
        ))
        .await?;
    let (free, ore) = inventory(server).await?;
    println!("before: {{\"free\":{free},\"ore\":{ore}}}");
    server.lua("game.speed=10").await?;
    game.test_keep_busy(true).await?;
    // Once started it puts all of the ore away, a chest at a time (3650 ore fills two and a bit).
    let (mut chests, mut chest_ore) = (0.0, 0.0);
    // (The build order may smelt a few itself, in a furnace fed by hand.)
    for _ in 0..90 {
        if chest_ore >= 3600.0 {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        let c: Value = server
            .lua_json(concat!(
                r#"local c={n=0,ore=0} for _,ch in pairs(game.surfaces[1].find_entities_filtered{name="iron-chest"}) do c.n=c.n+1 "#,
                r#"c.ore=c.ore+ch.get_item_count("iron-ore")+ch.get_item_count("copper-ore") end rcon.print(helpers.table_to_json(c))"#,
            ))
            .await?;
        chests = c["n"].as_f64().unwrap_or(f64::NAN);
        chest_ore = c["ore"].as_f64().unwrap_or(f64::NAN);
    }
    let (after_free, after_ore) = inventory(server).await?;
    println!(
        "chest: {{\"n\":{chests},\"ore\":{chest_ore}}} after: {{\"free\":{after_free},\"ore\":{after_ore}}}"
    );
    ensure(
        "stash/chests",
        chests >= 3.0 && chest_ore >= 3600.0,
        "iron chests were built and all the ore put in them",
    )?;
    ensure(
        "stash/inventory",
        after_free >= 6.0 && after_ore == 0.0,
        "the inventory has room again, with no ore in it",
    )?;
    println!("STASH TEST PASSED");
    Ok(())
}
