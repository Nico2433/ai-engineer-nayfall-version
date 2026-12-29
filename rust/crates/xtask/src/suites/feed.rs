//! FEED's working out without a scene: `job/feed_decide` answers from made-up facts, a case a row (`feed.lua`), inside the mod on
//! one server.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};

const ROWS: &str = include_str!("feed.lua");

pub async fn run() -> R<()> {
    with_server("feed", StartOptions::port(ports::FEED), body).await
}

async fn body(server: &Server) -> R<()> {
    // (The first command of a server is eaten by the game's warning about Lua in the console.)
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    let said = server.mod_lua(ROWS).await?;
    println!("rows: {}", said.trim());
    check!("feed/rows", said.starts_with("ok "), "{said}");
    println!("FEED TEST PASSED");
    Ok(())
}
