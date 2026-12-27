//! A side named by the compass (`goal` add's `side`): a bus of each heading, both sides it has, one it hasn't, a side with
//! no room, and the side kept by a resume. The mark is always right of the flow, so half of these are asked against it.
//! Where the block stands is judged from map coordinates, not by the mod's own words for them.
use super::super::block_build::{ITEMS, remember};
use super::super::util::modj;
use super::{APP, Case, PLATES, RED, T, later, mark, world};
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};

const fn heading(dir: u8) -> Case {
    Case {
        name: "a side named",
        goal: RED,
        dir,
        side: 1,
        lines: PLATES,
    }
}

/// Where the newest goal's block is: whether a site was taken, a point in its middle, and why it stands still.
const SITED: &str = r#"local goal for _, g in ipairs(mod('goals').list(storage.who)) do if g.hung then goal = g end end
    local b = goal and mod('block_build').get(goal.hung.block)
    local out = {status = goal and goal.status, phase = b and b.phase, why = b and b.why}
    if b and b.site and b.block then local p = mod('frame').at(b.site.m, b.site.o, b.block.w / 2, b.block.h / 2) out.x, out.y = p.x, p.y end
    rcon.print(helpers.table_to_json(out))"#;

pub(super) async fn fresh(server: &Server, case: &Case) -> R<()> {
    modj(server, "for _, g in ipairs(mod('goals').list(storage.who)) do if g.status ~= 'CANCELLED' then mod('tools').run(storage.who, 'goal', {action = 'cancel', id = g.id}) end end rcon.print('{}')").await?;
    later(server, 120).await?;
    modj(server, &world(case)).await?;
    modj(server, ITEMS).await?;
    later(server, 3600).await
}

/// `goal` with `args`: its result, or the error's words.
pub(super) async fn ask(server: &Server, args: Value) -> R<Result<Value, String>> {
    let r = server.game(APP).tool("goal", args).await?;
    Ok(if r.ok {
        Ok(r.result)
    } else {
        Err(r.error.to_string())
    })
}

/// Once the block has its site, or the goal is blocked.
pub(super) async fn sited(server: &Server) -> R<Value> {
    server
        .until("a site or a refusal", 400.0, async || {
            let v = modj(server, SITED).await?;
            Ok((v["x"].is_number() || v["status"] == json!("BLOCKED")).then_some(v))
        })
        .await
}

/// Whether the block's middle lies on `side` of both lines: they run through the map's middle, two tiles wide.
pub(super) fn stands(at: &Value, side: &str) -> bool {
    let (Some(x), Some(y)) = (at["x"].as_f64(), at["y"].as_f64()) else {
        return false;
    };
    match side {
        "north" => y < -2.0,
        "south" => y > 2.0,
        "east" => x > 2.0,
        _ => x < -2.0,
    }
}

pub(super) async fn side_named(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&heading(1))).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] game.speed = 30 rcon.print('{}')",
    )
    .await?;
    let names = ["north", "east", "south", "west"];
    for dir in 0..4u8 {
        let case = heading(dir);
        let (x, y) = mark(&case);
        let across = [names[(dir as usize + 1) % 4], names[(dir as usize + 3) % 4]];
        for side in across {
            fresh(server, &case).await?;
            let added = ask(server, json!({"item": RED, "x": x, "y": y, "side": side})).await?;
            check!(T, added.is_ok(), "{side} of a bus heading {dir}: {added:?}");
            let at = sited(server).await?;
            println!("  bus heading {}, side {side}: {at}", names[dir as usize]);
            check!(
                T,
                stands(&at, side),
                "asked {side} of a bus heading {}: {at}",
                names[dir as usize]
            );
        }
        // A side the bus doesn't have is refused by the tool, saying which it has, and no goal is left.
        fresh(server, &case).await?;
        let wrong = names[dir as usize];
        let said = ask(server, json!({"item": RED, "x": x, "y": y, "side": wrong})).await?;
        let words = said.as_ref().err().map_or("", String::as_str);
        println!("  {words}");
        check!(
            T,
            words.contains(&format!("heads {wrong}")) && across.iter().all(|s| words.contains(s)),
            "{wrong} of a bus heading {wrong}: {said:?}"
        );
    }

    // No room on the side asked for (walls along it): said, with the other side; nothing built there. Room again and a
    // resume: still the asked side, though the mark is on the other one.
    let case = heading(1);
    let (x, y) = (0.5, -2.5);
    fresh(server, &case).await?;
    modj(server, "for i = -39, 59 do game.surfaces[1].create_entity{name = 'stone-wall', position = {i + 0.5, 5.5}, force = game.forces.player} end rcon.print('{}')").await?;
    let added = ask(
        server,
        json!({"item": RED, "x": x, "y": y, "side": "south"}),
    )
    .await?;
    let id = added.map_err(|e| format!("[{T}] no room: {e}"))?["id"].clone();
    remember(server, &id).await?;
    let at = sited(server).await?;
    let why = at["why"].as_str().unwrap_or("");
    println!("  {why}");
    check!(
        T,
        at["x"].is_null()
            && why.contains("south of the bus (the side you asked for)")
            && why.contains("stone-wall")
            && why.contains("ask again with side north"),
        "no room south: {at}"
    );
    modj(server, "for _, w in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-wall'}) do w.destroy() end rcon.print('{}')").await?;
    let back = ask(server, json!({"action": "resume", "id": id})).await?;
    check!(T, back.is_ok(), "resume: {back:?}");
    let at = sited(server).await?;
    check!(T, stands(&at, "south"), "resumed, still south: {at}");

    // Asked again on the other side while it stands for this one: refused, not answered with the old one.
    let other = ask(server, json!({"item": RED, "side": "north"})).await?;
    let words = other.as_ref().err().map_or("", String::as_str);
    check!(
        T,
        words.contains("cancel it, then add again with side north"),
        "another side is another request: {other:?}"
    );

    // No place named: the bus is found, and the side still holds.
    fresh(server, &case).await?;
    modj(server, "storage.pings = {} rcon.print('{}')").await?;
    let found = ask(server, json!({"item": RED, "side": "north"})).await?;
    check!(T, found.is_ok(), "no place: {found:?}");
    let at = sited(server).await?;
    check!(T, stands(&at, "north"), "a bus found, north: {at}");

    // No bus where it was asked: built the usual way, and the side said to mean nothing there.
    fresh(server, &case).await?;
    let none = ask(
        server,
        json!({"item": RED, "x": 0.5, "y": 60.5, "side": "north"}),
    )
    .await?;
    let none = none.map_err(|e| format!("[{T}] no bus: {e}"))?;
    check!(
        T,
        none["side_ignored"].is_string(),
        "no bus, side said to be unused: {none}"
    );
    Ok(())
}
