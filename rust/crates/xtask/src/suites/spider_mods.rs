//! Spidertrons of real mods, by type (needs FACTORIO_MODS with SpidertronPatrols, Big-Monsters and mferrari_lib): sent and
//! clearing; the one without weapons is left out of a clear and says why.

use super::spider_group::{STAGE, ended, jobs, world};
use super::util::{Feed, modl, tool};
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use engineer_core::modsettings::StartupValue;
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_session("spider-mods", async |s| {
        // The spiderling with its guns taken away (its mod's own setting).
        let mut o = StartOptions::port(ports::TRAVEL);
        o.mods = vec!["SpidertronPatrols".into()];
        o.startup.insert(
            "sp-remove-military-requirement".into(),
            StartupValue::Bool(true),
        );
        s.server(o, async |server: &Server| unarmed(server).await)
            .await?;
        let mut o = StartOptions::port(ports::TRAVEL);
        o.mods = vec!["SpidertronPatrols".into(), "Big-Monsters".into()];
        s.server(o, async |server: &Server| armed(server).await)
            .await
    })
    .await
}

/// Sent to (60, 0), then told to clear a nest and a worm at (90, 0): both events.
async fn both(server: &Server, feed: &mut Feed, names: &[&str]) -> R<(Value, Value)> {
    let spawn: String = names
        .iter()
        .enumerate()
        .map(|(i, n)| format!("do local v = spider('{n}', -20, {i} * 9 - 12, 'M{i}') local inv = v.get_inventory(defines.inventory.spider_ammo) if inv then inv.insert{{name = 'rocket', count = 200}} end end "))
        .collect();
    modl(server, &format!("{STAGE} {spawn} rcon.print(1)")).await?;
    let info = modl(server, "local out = {} for _, v in ipairs(storage.g) do local inv = v.get_inventory(defines.inventory.spider_ammo) local g = 0 for _ in pairs(v.prototype.indexed_guns or {}) do g = g + 1 end out[#out+1] = v.name .. ' guns ' .. g .. ' slots ' .. (inv and #inv or 0) .. ' health ' .. v.max_health end rcon.print(table.concat(out, ', '))").await?;
    println!("made: {info}");
    let before = jobs(feed);
    let started = tool(&feed.game, "drive", json!({"all": true, "x": 40, "y": 0})).await?;
    println!("drive: {started}");
    let drove = ended(server, feed, "drive", before).await?;
    println!("drive ended: {} {}", drove["kind"], drove["data"]);
    modl(server, "storage.engineers[0].job = nil for i, v in ipairs(storage.g) do v.teleport({-20, i * 9 - 21}) v.autopilot_destination = nil end s = game.surfaces.nauvis \
        for _, p in ipairs({{90, -4}, {94, 4}}) do s.create_entity{name = 'biter-spawner', position = p, force = game.forces.enemy} end \
        s.create_entity{name = 'small-worm-turret', position = {86, 0}, force = game.forces.enemy} rcon.print(1)").await?;
    let before = jobs(feed);
    let started = tool(
        &feed.game,
        "clear",
        json!({"all": true, "x": 90, "y": 0, "radius": 30}),
    )
    .await?;
    println!("clear: {started}");
    let cleared = ended(server, feed, "clear", before).await?;
    println!("clear ended: {} {}", cleared["kind"], cleared["data"]);
    Ok((drove, cleared))
}

fn count(v: &Value) -> usize {
    v.as_array().map_or(0, Vec::len)
}

async fn unarmed(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("spider-mods"));
    world(server, &mut feed).await?;
    let (drove, cleared) = both(server, &mut feed, &["sp-spiderling", "spidertron"]).await?;
    check!(
        "spider-mods",
        count(&drove["data"]["result"]["arrived"]) == 2,
        "the unarmed one is sent like any: {drove}"
    );
    let r = &cleared["data"]["result"];
    check!(
        "spider-mods",
        cleared["kind"] == json!("job_done")
            && count(&r["spidertrons"]) == 1
            && r["left_out"].to_string().contains("has no weapons"),
        "it is left out of the fight, and why: {cleared}"
    );
    Ok(())
}

async fn armed(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("spider-mods-2"));
    world(server, &mut feed).await?;
    let (drove, cleared) =
        both(server, &mut feed, &["sp-spiderling", "maf_flying_saucer_1"]).await?;
    check!(
        "spider-mods",
        count(&drove["data"]["result"]["arrived"]) == 2,
        "both are sent: {drove}"
    );
    let r = &cleared["data"]["result"];
    check!(
        "spider-mods",
        cleared["kind"] == json!("job_done")
            && count(&r["spidertrons"]) == 2
            && r["nests_destroyed"] == json!(2)
            && r["worms_destroyed"] == json!(1),
        "both clear: {cleared}"
    );
    Ok(())
}
