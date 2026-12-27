//! A long order: 100 magazines into a chest (400 iron plates) with nothing making iron. The engineer builds 3
//! iron drill and furnace pairs and a coal loop, then collects for many minutes, longer than their first coal lasts: it has to stop to
//! refuel them on the way, then carry on. Then looking after itself: light armor, fish, eating, fishing as a job.
use super::util::{int, num, wait_ticks};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

mod directed;

pub async fn run() -> R<()> {
    with_server(
        "order-directed",
        StartOptions::port(ports::ORDER),
        directed::directed,
    )
    .await?;
    with_server("order", StartOptions::port(ports::ORDER), body).await
}

const ENGINEER: &str = "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ";

/// The events of one poll, with the cursor moved on.
async fn take(game: &crate::game::Game, after: &mut i64) -> R<Vec<Value>> {
    let p = game.poll(*after).await?;
    let items = p["items"].as_array().cloned().unwrap_or_default();
    for i in &items {
        *after = (*after).max(int(&i["id"]));
    }
    Ok(items)
}

async fn body(server: &Server) -> R<()> {
    let game = server.game("test-app");
    let mut after = 0;
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end ",
            "local t={} for x=-60,60 do for y=-60,60 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            "for x=20,34 do for y=0,14 do s.create_entity{name=\"iron-ore\",position={x,y},amount=2000} end end ",
            "for x=-34,-24 do for y=10,20 do s.create_entity{name=\"coal\",position={x,y},amount=2000} end end ",
            "for x=-34,-26 do for y=-30,-22 do s.create_entity{name=\"stone\",position={x,y},amount=2000} end end ",
            "s.create_entity{name=\"wooden-chest\",position={5,12},force=\"player\"} rcon.print(\"ok\")",
        ))
        .await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server
        .lua(concat!(
            "local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] e.insert{name=\"burner-mining-drill\",count=8} ",
            "e.insert{name=\"stone-furnace\",count=6} e.insert{name=\"wooden-chest\",count=4} e.insert{name=\"coal\",count=20} rcon.print(\"ok\")",
        ))
        .await?;
    server.lua("game.speed=8").await?;
    let waiting = game
        .tool(
            "insert",
            json!({"x": 5, "y": 12, "item": "firearm-magazine", "count": 100}),
        )
        .await?;
    check!(
        "order/waits-for-drills",
        !waiting.ok
            && waiting
                .error
                .contains("3 drills, each with a furnace, for iron-plate"),
        "{}",
        waiting.error
    );
    let mut held = false;
    let mut end: Option<Value> = None;
    let deadline = Instant::now() + Duration::from_secs(600);
    while end.is_none() && Instant::now() < deadline {
        for item in take(&game, &mut after).await? {
            if item["kind"] == "job_done" || item["kind"] == "job_failed" {
                end = Some(item);
            }
        }
        held = held
            || server
                .mod_lua("for _,r in pairs(storage.engineers) do rcon.print(tostring(r.held_order ~= nil)) end")
                .await?
                .trim()
                == "true";
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let end = end.unwrap_or(Value::Null);
    println!("order: {end}");
    check_eq!("order/long-order", end["kind"], json!("job_done"), "{end}");
    check_eq!(
        "order/long-order",
        end["data"]["result"]["inserted"],
        json!(100),
        "{end}"
    );
    check!(
        "order/refuels",
        held,
        "it stopped to refuel the drills and furnaces on the way"
    );

    // Looking after itself: idle with 40 iron plates, it crafts light armor and wears it.
    server
        .lua(&format!(
            "{ENGINEER}e.insert{{name=\"iron-plate\",count=40}}"
        ))
        .await?;
    wait_ticks(server, 1440).await?;
    let armor = server.lua(&format!("{ENGINEER}local a=e.get_inventory(defines.inventory.character_armor)[1] rcon.print(a.valid_for_read and a.name or \"none\")")).await?;
    check_eq!(
        "order/armor",
        armor.trim(),
        "light-armor",
        "crafts and wears light armor"
    );
    // Walking past water with fish, it catches some; hurt, it eats one.
    server
        .lua(concat!(
            "local s=game.surfaces[1] local w={} for x=-12,-6 do for y=30,36 do w[#w+1]={name=\"water\",position={x,y}} end end s.set_tiles(w) ",
            "s.create_entity{name=\"fish\",position={-9.5,33.5}}",
        ))
        .await?;
    game.tool("walk_to", json!({"x": -3, "y": 33})).await?;
    for _ in 0..20 {
        let items = take(&game, &mut after).await?;
        if items
            .iter()
            .any(|i| i["kind"] == "job_done" || i["kind"] == "job_failed")
        {
            break;
        }
        wait_ticks(server, 240).await?;
    }
    let fish = crate::case::number(
        &server
            .lua(&format!(
                "{ENGINEER}rcon.print(e.get_item_count(\"raw-fish\"))"
            ))
            .await?,
    );
    check!(
        "order/fish",
        fish >= 2.0,
        "catches fish near water (has {fish})"
    );
    server.lua(&format!("{ENGINEER}e.health = 50")).await?;
    wait_ticks(server, 240).await?;
    let healed = server.lua_json(&format!("{ENGINEER}rcon.print(helpers.table_to_json({{health=e.health, fish=e.get_item_count(\"raw-fish\")}}))")).await?;
    check!(
        "order/eats",
        num(&healed["health"]) > 100.0 && num(&healed["fish"]) == fish - 1.0,
        "eats a fish when hurt: {healed}"
    );
    // The AI can fish too ("mine 2 raw-fish" before going somewhere dangerous).
    server
        .lua(&format!("{ENGINEER}e.remove_item{{name=\"raw-fish\",count=100}} game.surfaces[1].create_entity{{name=\"fish\",position={{-10.5,31.5}}}} e.teleport({{0,0}})"))
        .await?;
    let fishing = game
        .tool("mine", json!({"name": "raw-fish", "count": 2}))
        .await?;
    check!("order/fishing", fishing.ok, "{}", fishing.error);
    let mut fished: Option<Value> = None;
    for _ in 0..60 {
        if fished.is_some() {
            break;
        }
        for item in take(&game, &mut after).await? {
            if item["kind"] == "job_done" || item["kind"] == "job_failed" {
                fished = Some(item);
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let fished = fished.unwrap_or(Value::Null);
    check_eq!(
        "order/fishing",
        fished["kind"],
        json!("job_done"),
        "{fished}"
    );
    check_match!(
        "order/fishing",
        fished["kind"].as_str().unwrap_or(""),
        "job_done",
        "ended"
    );
    println!("ORDER TEST PASSED");
    Ok(())
}
