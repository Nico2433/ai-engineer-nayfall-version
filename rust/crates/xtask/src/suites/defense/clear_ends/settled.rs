//! Nests and worms that go up on the ordered ground after the order: a last look takes them on, or says they stand.
//! `CASE=clearsettled`.

use super::super::siege_guns::gear;
use super::super::*;
use super::gun_only;

pub(super) async fn cases(session: &Session, options: impl Fn() -> StartOptions) -> R<()> {
    if wanted("clearsettled") {
        session.server(options(), taken).await?;
        session.server(options(), too_much).await?;
    }
    Ok(())
}

/// An order on one spawner, `after` run right behind it; what `job_done` said, and what stands on the ground.
async fn order(server: &Server, case: &str, radius: i32, after: &str) -> R<(Value, String)> {
    let mut feed = kitnext::world(server).await?;
    gear(server, 60, 100).await?;
    gun_only(server, 200).await?;
    modl(server, "local e=storage.engineers[0].entity e.insert{name='gun-turret',count=6} e.insert{name='piercing-rounds-magazine',count=400} \
        e.surface.create_entity{name='biter-spawner',position={80,0},force='enemy'} rcon.print(1)").await?;
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    tool(&feed, "clear", json!({"x": 80, "y": 0, "radius": radius})).await?;
    modl(
        server,
        &format!("local e=storage.engineers[0].entity local s=e.surface {after} rcon.print(1)"),
    )
    .await?;
    server.lua("game.speed=8 rcon.print(1)").await?;
    feed.until(server, "the clear ends", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let end = feed.of("job_done")[done..]
        .last()
        .map_or(json!(null), |e| e["data"]["result"].clone());
    let stands = modl(server, "local s=storage.engineers[0].entity.surface rcon.print(s.count_entities_filtered{force='enemy',type={'unit-spawner','turret'}})").await?.trim().to_string();
    println!(
        "{case}: {end} {:?} stands {stands}",
        &feed.of("job_failed")[failed..]
    );
    Ok((end, stands))
}

async fn taken(server: &Server) -> R<()> {
    let case = "defense/clearsettled";
    // A worm goes up beyond the nest, and a spawner that goes up and dies before anyone looks.
    let (end, stands) = order(
        server,
        case,
        24,
        "s.create_entity{name='small-worm-turret',position={94,10},force='enemy'} \
        s.create_entity{name='biter-spawner',position={86,-6},force='enemy'}.die()",
    )
    .await?;
    check_eq!(
        case,
        stands.as_str(),
        "0",
        "what went up after the order is cleared too"
    );
    check!(
        case,
        end["worms_destroyed"] == 1
            && end["nests_destroyed"] == 2
            && end["nests_left"] == 0
            && end["worms_left"] == 0,
        "and counted: {end}"
    );
    Ok(())
}

async fn too_much(server: &Server) -> R<()> {
    let case = "defense/clearsettled";
    let (end, stands) = order(
        server,
        case,
        60,
        "s.create_entity{name='behemoth-worm-turret',position={138,0},force='enemy'}",
    )
    .await?;
    check!(
        case,
        stands == "1"
            && end["worms_left"] == 1
            && end["stopped"]
                .as_str()
                .is_some_and(|w| w.contains("went up after the order")),
        "what it can't take on is said and counted as left: {stands} {end}"
    );
    Ok(())
}
