//! The taps of a block: parts it has to get first, and branches the player lays by hand.
use super::super::block_build::{ITEMS, goal, remember, wait};
use super::super::util::modj;
use super::{APP, CASES, T, later, mark, world};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::json;

/// Each of them in a world of its own, those `only` names (all when None).
pub(super) async fn cases(s: &Session, only: Option<&str>) -> R<()> {
    let wanted = |name: &str| only.is_none_or(|o| name.contains(o));
    let at = || StartOptions::port(ports::BLOCK_BUS);
    if wanted("bare taps") {
        println!("nothing in hand for the taps");
        s.server(at(), async |server: &Server| bare(server).await)
            .await?;
    }
    if wanted("no wood here") {
        println!("no wood here");
        s.server(at(), async |server: &Server| no_wood(server).await)
            .await?;
    }
    for (name, all, turns) in [
        ("tapped by hand", true, false),
        ("half tapped by hand", false, false),
        ("tapped by hand past the turns", true, true),
    ] {
        if wanted(name) {
            println!("{name}");
            s.server(at(), async |server: &Server| {
                by_hand(server, all, turns).await
            })
            .await?;
        }
    }
    Ok(())
}

/// Nothing here gives the wood of the block's chest: said when the building starts, not after it.
async fn no_wood(server: &Server) -> R<()> {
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
    modj(server, "storage.engineers[storage.who].entity.remove_item{name = 'wooden-chest', count = 100} for _, t in ipairs(game.surfaces[1].find_entities_filtered{type = 'tree'}) do t.destroy() end game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the building begun", |s| {
        s["phase"] == json!("ghosts") || s["phase"] == json!("build")
    })
    .await?;
    let said = goal(server, json!({"action": "status", "id": added["id"]})).await?;
    check!(
        T,
        said.to_string().contains("nothing here gives me") && said.to_string().contains("wood"),
        "what can't be had is said as the building starts: {said}"
    );
    Ok(())
}

/// The block stands and the pack holds nothing its taps are made of: it goes and gets them (here from its own chest), and says so.
async fn bare(server: &Server) -> R<()> {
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
/// (`shift`: tiles along the bus each branch comes in further than where the block planned it.)
fn hand_taps(ks: &str, shift: &str) -> String {
    format!(
        "local b = mod('block_build').get(storage.block) local s = game.surfaces[1] local f = game.forces.player local site = b.site \
        local lines, at = {{}}, {{}} for _, k in ipairs{{{ks}}} do lines[#lines + 1], at[#at + 1] = site.lines[k], site.at[k] + (({{{shift}}})[k] or 0) end \
        local plan = assert(mod('bus_taps').plan(b.bus, {{lines = lines, at = at, side = site.side == 1 and 'right' or 'left', depth = 1}}, mod('bus_read').world(s, f, b.bus))) \
        storage.hand = {{}} for _, st in ipairs(plan.steps) do \
          if st.op ~= 'place' then local o = st.old or st s.find_entity(o.name, o.position or st.position).destroy() end \
          if st.op ~= 'remove' then storage.hand[#storage.hand + 1] = assert(s.create_entity{{name = st.name, position = st.position, direction = st.dir * 4, type = st.type, force = f}}) end \
        end rcon.print('{{}}')"
    )
}

/// Lua: the block's turn belts the player takes out on `PAST_TURNS`' way in.
const TAKE_TURNS: &str = "local b = mod('block_build').get(storage.block) local bs = mod('block_site') \
    for _, x in ipairs{3, 4, 8} do local p = bs.place_of(b.site, {kind = 'belt', x = x, y = 2, dir = 1}) \
      assert(game.surfaces[1].find_entity('transport-belt', p), 'no turn belt at ' .. x).destroy() end rcon.print('{}')";

/// Splitters standing, and how many of the hand-laid entities are gone.
const HAND_LEFT: &str = "local gone = 0 for _, x in ipairs(storage.hand) do if not x.valid then gone = gone + 1 end end \
    rcon.print(helpers.table_to_json({gone = gone, splitters = game.surfaces[1].count_entities_filtered{type = 'splitter'}}))";

/// The block waits for its taps' parts and the player lays them: all of them, or one branch and the engineer the rest.
async fn by_hand(server: &Server, all: bool, turns: bool) -> R<()> {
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
    // (`turns`: in past the turns, their belts taken out, as the owner did it.)
    let shift = if turns { "2, -1" } else { "" };
    modj(server, &hand_taps(if all { "1, 2" } else { "1" }, shift)).await?;
    if turns {
        modj(server, TAKE_TURNS).await?;
    }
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
