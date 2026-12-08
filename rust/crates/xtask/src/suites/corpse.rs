//! The engineer's corpse on flat ground (former scripts/test-corpse.ts): after respawning it walks back for it by itself when the way is safe;
//! beside a worm it doesn't go, says why once, and the recover_corpse tool refuses unless forced.
use super::util::{Feed, flat, und, undefined};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("corpse", StartOptions::port(34440), body).await
}

const ENGINEER: &str = "game.surfaces[1].find_entities_filtered{type=\"character\"}[1]";

async fn corpses(server: &Server) -> R<f64> {
    Ok(crate::case::number(
        &server
            .lua("rcon.print(#game.surfaces[1].find_entities_filtered{type=\"character-corpse\"})")
            .await?,
    ))
}

async fn bricks(server: &Server) -> R<f64> {
    Ok(crate::case::number(
        &server
            .lua(&format!(
                "local c={ENGINEER} rcon.print(c and c.get_item_count(\"stone-brick\") or -1)"
            ))
            .await?,
    ))
}

async fn body(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("corpse-test"));
    server.lua("rcon.print(1)").await?;
    // Flat empty ground, no enemies, daylight.
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;

    // No corpse record: the mod says recover_corpse has nothing to do; with one, it doesn't.
    check_eq!(
        "corpse/tool-listing",
        feed.game.poll(0).await?["unavailable_tools"],
        json!(["recover_corpse"]),
        "no corpse: recover_corpse is unavailable"
    );

    // 1. Dies 40 tiles out with 50 bricks (nothing it crafts by itself uses them); respawns and goes back for them.
    server.lua(&format!("local c={ENGINEER} c.teleport({{40,0}}) c.insert{{name=\"stone-brick\",count=50}} c.die()")).await?;
    check_eq!(
        "corpse/safe",
        corpses(server).await?,
        1.0,
        "a corpse with the inventory"
    );
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?; // stands in for the respawn (the test owner has no player)
    check_eq!(
        "corpse/tool-listing",
        und(&feed.game.poll(0).await?, "unavailable_tools"),
        undefined(),
        "a corpse to go back for: recover_corpse is not listed"
    );
    feed.until(server, "the safe corpse recovered", 60.0, |f| {
        f.count("corpse_recovered") > 0
    })
    .await?;
    check_eq!(
        "corpse/safe",
        corpses(server).await?,
        0.0,
        "the corpse is gone"
    );
    let chars = server
        .lua("local o={} for _,c in pairs(game.surfaces[1].find_entities_filtered{type=\"character\"}) do o[#o+1]=c.unit_number..\"@\"..math.floor(c.position.x)..\":\"..c.get_item_count(\"stone-brick\") end rcon.print(table.concat(o,\" \"))")
        .await?;
    check!(
        "corpse/safe",
        bricks(server).await? >= 50.0,
        "its bricks are back: {chars}"
    );
    println!(
        "safe corpse: {}",
        feed.of("corpse_recovered")
            .first()
            .map(|e| e["data"].to_string())
            .unwrap_or_default()
    );

    // 2. Dies beside a worm: it doesn't go back, and says why once.
    server.lua(&format!("local c={ENGINEER} c.teleport({{60,0}}) c.insert{{name=\"copper-plate\",count=30}} c.die()")).await?;
    server.lua("storage.test_worm=game.surfaces[1].create_entity{name=\"medium-worm-turret\",position={70,0},force=\"enemy\"} storage.test_worm.active=false").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.until(server, "the corpse_unsafe notice", 30.0, |f| {
        f.count("corpse_unsafe") > 0
    })
    .await?;
    let unsafe_data = feed.of("corpse_unsafe")[0]["data"].clone();
    println!("unsafe corpse: {unsafe_data}");
    check_match!(
        "corpse/unsafe",
        unsafe_data["danger"].as_str().unwrap_or(""),
        "^deadly: within reach of an enemy medium-worm-turret",
        "the danger is named"
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    let at: Value = server
        .lua_json(&format!(
            "local c={ENGINEER} rcon.print(helpers.table_to_json(c.position))"
        ))
        .await?;
    check!(
        "corpse/unsafe",
        at["x"].as_f64().unwrap_or(f64::NAN).abs() < 10.0,
        "it stayed away from the worm"
    );
    check_eq!(
        "corpse/unsafe",
        corpses(server).await?,
        1.0,
        "the corpse is still there"
    );

    // 3. The tool: refused with the reason, unless the owner said to try anyway.
    let refused = feed.game.tool("recover_corpse", json!({})).await?;
    check!(
        "corpse/tool",
        !refused.ok && refused.error.contains("Not started: the way to the corpse"),
        "recover_corpse refuses a deadly trip: {}",
        refused.error
    );
    let forced = feed
        .game
        .tool("recover_corpse", json!({"force": true}))
        .await?;
    check!("corpse/tool", forced.ok, "force starts it");
    server.lua("storage.test_worm.destroy()").await?;
    feed.until(server, "the forced trip", 60.0, |f| f.count("job_done") > 0)
        .await?;
    check_eq!(
        "corpse/tool",
        corpses(server).await?,
        0.0,
        "the forced trip took the corpse"
    );
    let none = feed.game.tool("recover_corpse", json!({})).await?;
    check!(
        "corpse/tool",
        !none.ok && none.error.contains("no corpse"),
        "nothing left to recover: {}",
        none.error
    );

    // Dying twice at a spot makes it deadly for a while: walking there is refused.
    server
        .lua(&format!("local c={ENGINEER} c.teleport({{-60,0}}) c.die()"))
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server
        .lua(&format!("local c={ENGINEER} c.teleport({{-60,0}}) c.die()"))
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let walk = feed.game.tool("walk_to", json!({"x": -60, "y": 0})).await?;
    check!(
        "corpse/died-twice",
        !walk.ok && walk.error.contains("died here 2 times"),
        "a spot it died at twice is refused: {}",
        walk.error
    );
    println!("Corpse test passed.");
    Ok(())
}
