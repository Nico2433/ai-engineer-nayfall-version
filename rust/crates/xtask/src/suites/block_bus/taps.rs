//! The taps of a block: parts it has to get first, and branches the player lays by hand.
use super::super::block_build::{ITEMS, goal, remember, wait};
use super::super::util::modj;
use super::{APP, CASES, T, later, mark, world};
use crate::server::Server;
use crate::{R, check};
use serde_json::json;

/// The block stands and the pack holds nothing its taps are made of: it goes and gets them (here from its own chest), and says so.
pub(super) async fn bare(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "local rec = storage.engineers[storage.who] local s = game.surfaces[1] \
        for _, n in ipairs{'splitter', 'underground-belt'} do rec.entity.remove_item{name = n, count = 100} end \
        local c = s.create_entity{name = 'wooden-chest', position = {-8.5, 40.5}, force = game.forces.player} \
        c.insert{name = 'electronic-circuit', count = 60} c.insert{name = 'iron-plate', count = 200} \
        rec.built = rec.built or {} rec.built[c.unit_number] = c rcon.print('{}')").await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    let at = wait(server, "the taps' parts asked for", |s| {
        s["waiting"]
            .as_str()
            .is_some_and(|w| w.contains("splitter"))
            || s["phase"] == json!("measure")
    })
    .await?;
    let said = goal(server, json!({"action": "status", "id": added["id"]})).await?;
    println!("  waiting: {}, said: {said}", at["waiting"]);
    check!(
        T,
        said.to_string().contains("to connect it to the bus"),
        "the goal says what it is getting: {said}"
    );
    wait(server, "the taps in", |s| {
        s["phase"] == json!("measure") || s["phase"] == json!("done")
    })
    .await?;
    Ok(())
}

/// Lua: taps the branches `ks` of the block the way a player would, with entities of their own, kept in `storage.hand`.
fn hand_taps(ks: &str) -> String {
    format!(
        "local b = mod('block_build').get(storage.block) local s = game.surfaces[1] local f = game.forces.player local site = b.site \
        local lines, at = {{}}, {{}} for _, k in ipairs{{{ks}}} do lines[#lines + 1], at[#at + 1] = site.lines[k], site.at[k] end \
        local plan = assert(mod('bus_taps').plan(b.bus, {{lines = lines, at = at, side = site.side == 1 and 'right' or 'left', depth = 1}}, mod('bus_read').world(s, f, b.bus))) \
        storage.hand = {{}} for _, st in ipairs(plan.steps) do \
          if st.op ~= 'place' then local o = st.old or st s.find_entity(o.name, o.position or st.position).destroy() end \
          if st.op ~= 'remove' then storage.hand[#storage.hand + 1] = assert(s.create_entity{{name = st.name, position = st.position, direction = st.dir * 4, type = st.type, force = f}}) end \
        end rcon.print('{{}}')"
    )
}

/// Splitters standing, and how many of the hand-laid entities are gone.
const HAND_LEFT: &str = "local gone = 0 for _, x in ipairs(storage.hand) do if not x.valid then gone = gone + 1 end end \
    rcon.print(helpers.table_to_json({gone = gone, splitters = game.surfaces[1].count_entities_filtered{type = 'splitter'}}))";

/// The block waits for its taps' parts and the player lays them: all of them, or one branch and the engineer the rest.
pub(super) async fn by_hand(server: &Server, all: bool) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "local rec = storage.engineers[storage.who] for _, n in ipairs{'splitter', 'underground-belt'} do rec.entity.remove_item{name = n, count = 100} end \
        game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the taps' parts asked for", |s| {
        s["waiting"]
            .as_str()
            .is_some_and(|w| w.starts_with("the taps need"))
    })
    .await?;
    modj(server, &hand_taps(if all { "1, 2" } else { "1" })).await?;
    if !all {
        modj(server, "local e = storage.engineers[storage.who].entity e.insert{name = 'splitter', count = 2} e.insert{name = 'underground-belt', count = 40} rcon.print('{}')").await?;
    }
    wait(server, "the block connected", |s| {
        s["phase"] == json!("measure") || s["phase"] == json!("done")
    })
    .await?;
    let said = goal(server, json!({"action": "status", "id": added["id"]})).await?;
    check!(
        T,
        !all || said.to_string().contains("yourself"),
        "the goal says who connected it: {said}"
    );
    let ended = server
        .until("the goal to end", 400.0, async || {
            let v = goal(server, json!({"action": "status", "id": added["id"]})).await?;
            Ok((v["status"] != json!("ACTIVE")).then_some(v))
        })
        .await?;
    check!(
        T,
        ended["status"] == json!("COMPLETE"),
        "tapped by hand: {ended}"
    );
    let left = modj(server, HAND_LEFT).await?;
    check!(
        T,
        left["splitters"] == json!(2),
        "one splitter a line: {left}"
    );
    goal(server, json!({"action": "cancel", "id": added["id"]})).await?;
    wait(server, "the goal cancelled", |s| {
        s["phase"] == json!("cancelled")
    })
    .await?;
    let left = modj(server, HAND_LEFT).await?;
    check!(
        T,
        left["gone"] == json!(0) && left["splitters"] == json!(if all { 2 } else { 1 }),
        "the cancel leaves what the player laid: {left}"
    );
    Ok(())
}
