//! Who took a goal's parts: ann owns the engineer, bob is another player. Each way a part comes down, by the game's own
//! events: a hand, robots on a planner's mark (one player's, two at once, the engineer's own order) and the engineer's
//! hands on an order.
use super::{got, modl, pixel, place, toggle_window};
use crate::server::{Client, Server};
use crate::suites::util::Feed;
use crate::{R, check};
use serde_json::json;

const C: &str = "players/taken";

/// A goal of ann's engineer with a wooden chest at each `(x, 30.5)`; a hung block's, which no one part stops.
async fn goal(server: &Server, id: i64, xs: &[f64]) -> R<()> {
    let at = xs.iter().map(f64::to_string).collect::<Vec<_>>().join(",");
    modl(
        server,
        &format!(
            "local s = game.surfaces[1] storage.two_goal = {{id = 'aie-two', item = 'wooden-chest', origin = 'PLAYER', surface = 'nauvis', \
             status = 'ACTIVE', parts = {{}}, hung = {{boxes = {{}}}}}} for _, x in ipairs({{{at}}}) do \
             mod('parts').bind({id}, storage.two_goal, s.create_entity{{name = 'wooden-chest', position = {{x, 30.5}}, force = 'player'}}) end rcon.print(1)"
        ),
    )
    .await?;
    Ok(())
}

/// Lua: `p` marks what stands from x `a` to x `b` with a deconstruction planner of their own.
fn marks(p: usize, a: f64, b: f64) -> String {
    format!(
        "do local p = game.get_player({p}) local inv = game.create_inventory(1) inv[1].set_stack('deconstruction-planner') \
         inv[1].deconstruct_area{{surface = game.surfaces[1], force = p.force, area = {{{{{a}, 30}}, {{{b}, 31}}}}, by_player = p}} inv.destroy() end "
    )
}

/// The next event of the goal ann's app gets, its words; the goal and its chests gone after.
async fn told(server: &Server, feed: &mut Feed, what: &str) -> R<String> {
    let before = got(feed, "goal_blocked", "result", "wooden-chest").len();
    feed.until(server, what, 90.0, |f| {
        got(f, "goal_blocked", "result", "wooden-chest").len() > before
    })
    .await?;
    let said = got(feed, "goal_blocked", "result", "wooden-chest");
    let text = said[before]["data"]["result"]
        .as_str()
        .unwrap_or("")
        .to_string();
    println!("  {what}: {text}");
    modl(
        server,
        "mod('parts').forget(storage.two_goal) storage.two_goal = nil \
         for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'wooden-chest', area = {{-20, 30}, {20, 31}}}) do c.destroy() end rcon.print(1)",
    )
    .await?;
    Ok(text)
}

/// Bad words are kept, so that one run says every case that is wrong.
fn judge(bad: &mut Vec<String>, what: &str, text: &str, words: &[&str]) {
    if !words.iter().all(|w| text.contains(w)) || !text.contains("only if asked") {
        bad.push(format!("{what}: {words:?} not in: {text}"));
    }
}

pub(super) async fn taken(
    server: &Server,
    ann: &mut Client,
    bob: &mut Client,
    feed: &mut Feed,
    other: &mut Feed,
    id: i64,
) -> R<()> {
    let mut bad = Vec::new();
    place(server, bob, -6.0, 20.0).await?;
    place(server, ann, 6.0, 20.0).await?;

    modl(
        server,
        "local s = game.surfaces[1] modl_port = s.create_entity{name = 'roboport', position = {0, 40}, force = 'player'} \
         s.create_entity{name = 'electric-energy-interface', position = {5, 40}, force = 'player'} \
         s.create_entity{name = 'substation', position = {4, 37}, force = 'player'} \
         s.create_entity{name = 'storage-chest', position = {-5.5, 40.5}, force = 'player'} \
         modl_port.get_inventory(defines.inventory.roboport_robot).insert{name = 'construction-robot', count = 20} rcon.print(1)",
    )
    .await?;

    // Bob's hand, the client's own click.
    goal(server, id, &[-3.5]).await?;
    place(server, bob, -6.0, 30.0).await?;
    toggle_window(server, bob, false).await?;
    let (x, y) = pixel(2.5, 0.5);
    bob.click(x, y, 3, 3.0).await?;
    let text = told(server, feed, "another player's hand").await?;
    judge(&mut bad, "hand", &text, &["taken out by bob"]);
    place(server, bob, -6.0, 20.0).await?;

    goal(server, id, &[-3.5, -2.5]).await?;
    modl(
        server,
        &(marks(bob.index as usize, -4.0, -2.0) + "rcon.print(1)"),
    )
    .await?;
    let text = told(server, feed, "robots on another player's mark").await?;
    judge(
        &mut bad,
        "robots",
        &text,
        &["2 wooden-chest", "robots, on bob's mark"],
    );

    goal(server, id, &[-3.5, -2.5, 2.5, 3.5]).await?;
    let both = marks(ann.index as usize, -4.0, -2.0) + &marks(bob.index as usize, 2.0, 4.0);
    modl(server, &(both + "rcon.print(1)")).await?;
    let text = told(server, feed, "two players' planners at once").await?;
    judge(
        &mut bad,
        "two planners",
        &text,
        &["4 wooden-chest", "your owner's mark", "bob's mark"],
    );

    // (The turn is the owner's again: the guest who spoke last may no longer use it.)
    ann.say("/ai take those down").await?;
    feed.until(server, "the owner's own words", 20.0, |f| {
        !got(f, "message", "text", "take those down").is_empty()
    })
    .await?;
    goal(server, id, &[-3.5, -2.5]).await?;
    let r = feed
        .game
        .tool(
            "deconstruct",
            json!({"x": -3, "y": 30.5, "radius": 1, "name": "wooden-chest"}),
        )
        .await?;
    check!(
        C,
        r.ok && r.result["total"] == json!(2),
        "marked: {} {}",
        r.result,
        r.error
    );
    let text = told(server, feed, "robots on the engineer's order").await?;
    judge(
        &mut bad,
        "ordered robots",
        &text,
        &["robots, as you ordered"],
    );

    goal(server, id, &[2.5]).await?;
    modl(
        server,
        &format!("storage.engineers[{id}].entity.teleport({{5, 28}}) rcon.print(1)"),
    )
    .await?;
    let r = feed
        .game
        .tool("pick_up", json!({"x": 2.5, "y": 30.5, "force": true}))
        .await?;
    check!(C, r.ok, "picking up: {}", r.error);
    let text = told(server, feed, "the engineer's hands on an order").await?;
    judge(&mut bad, "ordered hands", &text, &["by you, as ordered"]);

    other.poll().await?;
    if !got(other, "goal_blocked", "result", "wooden-chest").is_empty() {
        bad.push("bob's app was told of ann's goal".into());
    }
    modl(
        server,
        "for _, e in ipairs(game.surfaces[1].find_entities_filtered{area = {{-7, 36}, {8, 42}}, force = 'player'}) do \
         if e.type ~= 'character' then e.destroy() end end rcon.print(1)",
    )
    .await?;
    toggle_window(server, bob, true).await?;
    check!(
        C,
        bad.is_empty(),
        "{} wrong:\n{}",
        bad.len(),
        bad.join("\n")
    );
    Ok(())
}
