//! A trip to a corpse that meets enemies: whoever judges it, it goes back to its refuge and ends there with the reason; and only
//! those that would attack stop the trip it starts by itself.
use super::*;

/// Flat ground, nothing hostile or lying, both sides at war, no corpse and no fight remembered; the body at the spawn.
const CLEAN: &str = "local s = game.surfaces[1] \
    for _, u in pairs(s.find_entities_filtered{type = {'unit', 'character-corpse', 'turret', 'unit-spawner', 'ammo-turret'}}) do u.destroy() end \
    local r = storage.engineers[0] r.job, r.deaths, r.corpse, r.corpses, r.corpse_forgotten = nil mod('stopped').let_go(r) \
    game.forces.player.set_cease_fire('enemy', false) game.forces.enemy.set_cease_fire('player', false) storage.aggressors = nil \
    r.entity.teleport({0, 0}) r.entity.health = r.entity.max_health rcon.print(1)";
/// Frozen biters about the point, `n` of them: they are seen and never move or bite.
fn biters(x: i32, n: i32) -> String {
    format!(
        "for i = 1, {n} do local u = game.surfaces[1].create_entity{{name = 'small-biter', position = {{{x} + (i % 4), (i % 3) - 1}}, force = 'enemy'}} \
         u.disabled_by_script = true end rcon.print(1)"
    )
}

/// It dies at (100, 0) with bricks, and is back at the spawn.
async fn die_east(server: &Server, feed: &mut Feed, by_itself: bool) -> R<()> {
    mod_ctx(server, CLEAN).await?;
    server.lua(&format!("local c={ENGINEER} c.teleport({{100,0}}) c.insert{{name=\"stone-brick\",count=30}} c.die()")).await?;
    if !by_itself {
        mod_ctx(
            server,
            "storage.engineers[0].corpse_forgotten = true rcon.print(1)",
        )
        .await?;
    }
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    // (No gun: with biters in reach the reaction would take the body before the trip had looked.)
    mod_ctx(
        server,
        "local e = storage.engineers[0].entity e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() rcon.print(1)",
    )
    .await?;
    Ok(())
}

async fn x_of(server: &Server) -> R<f64> {
    Ok(crate::case::number(
        &server
            .lua(&format!(
                "local c={ENGINEER} rcon.print(c and c.position.x or -1000)"
            ))
            .await?,
    ))
}

/// Half way there the biters are seen; where the body is once the trip has ended.
async fn met(server: &Server, at: i32, n: i32) -> R<f64> {
    server
        .until("the trip 25 tiles out", 60.0, async || {
            Ok((x_of(server).await? >= 25.0).then_some(()))
        })
        .await?;
    mod_ctx(server, &biters(at, n)).await?;
    server
        .until("the trip's end", 90.0, async || {
            Ok((mod_ctx(server, GOING).await?.trim() != "recover").then_some(()))
        })
        .await?;
    x_of(server).await
}

pub(super) async fn turned(server: &Server, feed: &mut Feed) -> R<()> {
    let mut wrong = Vec::new();
    let mut row = |name: &str, ok: bool, got: String| {
        println!("turn  {} {name}: {got}", if ok { "ok" } else { "WRONG" });
        if !ok {
            wrong.push(format!("{name}: {got}"));
        }
    };
    feed.game.tool("stop", json!({})).await?;

    // Idle biters that hold their fire stop nothing: it goes by itself past them, and takes it.
    die_east(server, feed, false).await?;
    mod_ctx(
        server,
        &format!(
            "game.forces.enemy.set_cease_fire('player', true) {}",
            biters(60, 1)
        ),
    )
    .await?;
    mod_ctx(
        server,
        "storage.engineers[0].corpse_forgotten = nil rcon.print(1)",
    )
    .await?;
    let taken = server
        .until("the trip past biters that hold fire", 40.0, async || {
            Ok((corpses(server).await? == 0.0).then_some(()))
        })
        .await
        .is_ok();
    row(
        "biters that hold their fire don't stop the trip by itself",
        taken,
        format!("taken {taken}, at x {}", x_of(server).await?),
    );

    // By itself, one unit comes near on the way: back where it set out, then over.
    die_east(server, feed, true).await?;
    let x = met(server, 75, 1).await?;
    row(
        "by itself, a unit comes near: it goes back, then ends",
        x.abs() < 6.0,
        format!("ended at x {x}"),
    );

    // Asked, without force, a herd comes: the same, and it says why.
    die_east(server, feed, false).await?;
    feed.poll().await?;
    let failed = feed.count("job_failed");
    let asked = feed.game.tool("recover_corpse", json!({})).await?;
    check!("corpse/turned", asked.ok, "it sets out: {}", asked.error);
    // (Within danger's own 30 still a second after calm has turned it.)
    let x = met(server, 45, 12).await?;
    feed.until(server, "the trip's reason", 30.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"]["reason"].to_string())
        .unwrap_or_default();
    row(
        "asked, a herd comes: it goes back, then ends with the reason",
        x.abs() < 6.0 && why.contains("Turned back"),
        format!("ended at x {x}, {why}"),
    );
    mod_ctx(server, CLEAN).await?;
    check!("corpse/turned", wrong.is_empty(), "{}", wrong.join("; "));
    Ok(())
}
