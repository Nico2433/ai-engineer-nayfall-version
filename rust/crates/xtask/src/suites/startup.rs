//! Startup mod settings in a test world (former scripts/test-startup.ts): Any Planet Start + Fulgora Extended with aps-planet=fulgora,
//! written to mod-settings.dat before --create (the server start reads it back and fails on a mismatch). Also checks the linked
//! mod zips load. Needs both mods downloaded in game (read from the mods folder, never changed).
use crate::case::ensure_eq;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, case::ensure};
use engineer_core::modsettings::StartupValue;

pub async fn run() -> R<()> {
    let mut options = StartOptions::port(ports::STARTUP);
    options.mods = vec!["any-planet-start".into(), "fulgora-extended-1".into()];
    options
        .startup
        .insert("aps-planet".into(), StartupValue::Text("fulgora".into()));
    with_server("startup", options, body).await
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let planet = server
        .lua(r#"rcon.print(settings.startup["aps-planet"].value)"#)
        .await?;
    ensure_eq(
        "startup/settings",
        planet.trim(),
        "fulgora",
        "aps-planet read back",
    )?;
    let active = server
        .lua(
            r#"rcon.print(tostring(script.active_mods["fulgora-extended-1"]).." "..tostring(script.active_mods["any-planet-start"]).." "..tostring(script.active_mods["recycler"]))"#,
        )
        .await?;
    println!(
        "fulgora-extended-1, any-planet-start, recycler: {}",
        active.trim()
    );
    ensure(
        "startup/mods",
        !active.contains("nil"),
        "the mods and recycler are loaded",
    )?;
    println!("Startup settings test passed.");
    Ok(())
}
