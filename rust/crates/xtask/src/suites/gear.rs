//! GEAR's working-out without a scene: `combat/gear_decide` answers from made-up facts, a case a row (`gear.lua`), inside the mod on
//! one server.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};

const ROWS: &str = include_str!("gear.lua");

/// Ammo and guns the game doesn't have, that some rows turn on.
fn fixture() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"gear-rows-fixture","version":"0.0.1","title":"gear rows fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    (
        "gear-rows-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            (
                "data.lua".to_string(),
                include_str!("gear_fixture.lua").to_string(),
            ),
        ],
    )
}

pub async fn run() -> R<()> {
    let mut o = StartOptions::port(ports::GEAR);
    o.space_age = true;
    o.fixture_mods = vec![fixture()];
    with_server("gear", o, body).await
}

async fn body(server: &Server) -> R<()> {
    // (The first command of a server is eaten by the game's warning about Lua in the console.)
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    let said = server.mod_lua(ROWS).await?;
    println!("rows: {}", said.trim());
    check!("gear/rows", said.starts_with("ok "), "{said}");
    println!("GEAR TEST PASSED");
    Ok(())
}
