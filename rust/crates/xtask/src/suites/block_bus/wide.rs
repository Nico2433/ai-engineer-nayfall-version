//! A bus wider than the engineer reaches from one spot, iron and copper on one edge of it (a line touching copper's, which
//! dives under its tap), heading east and heading north.
use super::super::util::modj;
use super::side::{ask, fresh, sited, stands};
use super::{APP, Case, RED, T, mark, world};
use crate::server::Server;
use crate::{R, check};
use serde_json::json;

const WIDE: &[(i64, &str)] = &[
    (0, "iron-plate"),
    (1, "copper-plate"),
    (2, "stone"),
    (5, "stone"),
    (6, "stone"),
    (9, "stone"),
    (10, "stone"),
    (13, "stone"),
    (14, "stone"),
    (17, "stone"),
    (18, "stone"),
    (21, "stone"),
    (22, "stone"),
];

const fn wide(dir: u8) -> Case {
    Case {
        name: "a wide bus",
        goal: RED,
        dir,
        side: 1,
        lines: WIDE,
    }
}

/// Machines and ghosts of the force standing beside the bus.
const BUILT: &str = "local s = game.surfaces[1] rcon.print(helpers.table_to_json({n = s.count_entities_filtered{type = {'entity-ghost', 'assembling-machine'}}}))";

/// Where one spot can't reach every tap: refused before anything stands, with the other side; that side builds.
pub(super) async fn too_wide(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&wide(1))).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 30.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] game.speed = 30 rcon.print('{}')",
    )
    .await?;
    for (dir, far, near) in [(1u8, "south", "north"), (0, "east", "west")] {
        let case = wide(dir);
        let (x, y) = mark(&case);
        fresh(server, &case).await?;
        let added = ask(server, json!({"item": RED, "x": x, "y": y, "side": far})).await?;
        check!(T, added.is_ok(), "{far}: {added:?}");
        let at = sited(server).await?;
        let why = at["why"].as_str().unwrap_or("");
        println!("  {far}: {why}");
        check!(
            T,
            at["x"].is_null()
                && why.contains("TAPS_OUT_OF_REACH")
                && why.contains("the taps would spread over")
                && why.contains(&format!("It can be done {near} of the bus")),
            "{far} of a wide bus: {at}"
        );
        let built = modj(server, BUILT).await?;
        check!(T, built["n"] == json!(0), "nothing built in vain: {built}");
        let added = ask(server, json!({"item": RED, "x": x, "y": y, "side": near})).await?;
        check!(T, added.is_ok(), "{near}: {added:?}");
        let at = sited(server).await?;
        println!("  {near}: {at}");
        check!(T, stands(&at, near), "{near}: {at}");
    }
    Ok(())
}
