//! Real players: game clients joined to the test server (server/client.rs), each with its own character, window, keys and mouse. What a
//! player does is done as a player does it (the console, a key, a click on the world), and the mod's own event and command handlers
//! run. Where the engine only lets the server do something (a death), the case says so. Every case also ends with no desync.
use super::join::{differences, dump};
use super::util::{Feed, flat, modl};
use crate::harness::with_server;
use crate::server::{Client, Server, StartOptions, client_missing, root};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

mod pins;
mod taken;
mod two;
mod whose;
mod windows;

const APP: &str = "app-ann";
const OTHER: &str = "aie-test-same-keys";
/// Where the mod's shortcut button and the window's X are on a 1280x720 screen.
const SHORTCUT: (f64, f64) = (818.0, 690.0);
const CLOSE: (f64, f64) = (863.0, 167.0);

pub async fn run() -> R<()> {
    if let Some(why) = client_missing() {
        return Err(format!("the players suite needs a game client: {why}"));
    }
    let options = StartOptions {
        unwatched: true,
        // (The agricultural tower, one of the things another player places.)
        space_age: true,
        fixture_mods: vec![same_keys_mod()],
        ..StartOptions::port(ports::PLAYERS)
    };
    with_server("players", options, body).await
}

/// Another mod with a shortcut on the mod's keys, counting its presses.
fn same_keys_mod() -> (String, Vec<(String, String)>) {
    let info = json!({"name": OTHER, "version": "1.0.0", "title": OTHER, "author": "test", "factorio_version": "2.1",
        "dependencies": ["base"]});
    let data = format!(
        "data:extend({{{{type = 'custom-input', name = '{OTHER}', key_sequence = 'CONTROL + SHIFT + E', consuming = 'none'}}}})"
    );
    let control = format!(
        "script.on_event('{OTHER}', function() storage.presses = (storage.presses or 0) + 1 end) \
         remote.add_interface('{OTHER}', {{presses = function() return storage.presses or 0 end}})"
    );
    let files = [
        ("info.json", info.to_string()),
        ("data.lua", data),
        ("control.lua", control),
    ];
    (
        OTHER.to_string(),
        files.map(|(f, text)| (f.to_string(), text)).into(),
    )
}

async fn body(server: &Server) -> R<()> {
    // (Before anyone joins: no intro and no wreck in the way, flat ground with no enemies.)
    server.lua("rcon.print(1)").await?;
    server
        .lua("remote.call('freeplay', 'set_skip_intro', true) remote.call('freeplay', 'set_disable_crashsite', true) rcon.print(1)")
        .await?;
    server.lua(&flat(64, true)).await?;
    let mut clients: Vec<Client> = vec![];
    let mut done = cases(server, &mut clients).await;
    if done.is_err() {
        // (A client that fell out of step shows as some later wait timing out: the desync is the reason to give.)
        if let Some(desync) = clients.iter().find_map(|c| server.in_step(c).err()) {
            done = done.map_err(|e| format!("{desync}\n(seen as: {e})"));
        }
        // What each player had on their screen, beside the kept world.
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        for c in &mut clients {
            let to = root()
                .join(".local")
                .join("failed-saves")
                .join(format!("players-{stamp}-{}.png", c.name));
            match c.screenshot(&to).await {
                Ok(()) => eprintln!("[players] {}'s screen: {}", c.name, to.display()),
                Err(e) => eprintln!("[players] no screen of {}: {e}", c.name),
            }
        }
    }
    done
}

async fn cases(server: &Server, clients: &mut Vec<Client>) -> R<()> {
    clients.push(server.join("ann").await?);
    let ann = &mut clients[0];
    place(server, ann, 0.0, 0.0).await?;
    let mut feed = Feed::new(server.game(APP));
    let id = pairing(server, ann, &mut feed).await?;
    step(server, ann, "the window's message box")?;
    window_box(ann, server, &mut feed).await?;
    step(server, ann, "chat ping")?;
    chat_ping(server, ann, id).await?;
    step(server, ann, "message, name, autopilot")?;
    commands(server, ann, &mut feed, id).await?;
    step(server, ann, "follow")?;
    follow(server, ann, &mut feed, id).await?;
    step(server, ann, "give and come")?;
    give(server, ann, &mut feed, id).await?;
    step(server, ann, "the hotkey")?;
    hotkey(server, ann).await?;
    step(server, ann, "mine and rebuild a part, rotate")?;
    world(server, ann, id).await?;
    step(server, ann, "a spidertron mined with its aim off")?;
    mined_spider(server, ann, id).await?;
    step(server, ann, "camera, leave, join")?;
    leave_and_join(server, clients).await?;
    step(server, &clients[0], "death")?;
    death(server, &mut feed, &clients[0]).await?;
    two::two_players(server, clients, &mut feed, id).await?;
    step(server, &clients[0], "the windows")?;
    windows::windows(server, clients, &mut feed).await?;
    step(server, &clients[0], "pins through a trip and a death")?;
    pins::pins(server, clients).await?;
    step(server, &clients[0], "an old window, on joining")?;
    old_window(server, clients).await?;
    for c in clients.iter() {
        same_world(server, c, "end").await?;
    }
    Ok(())
}

/// A case is done: no desync so far, and its name for the next.
fn step(server: &Server, client: &Client, next: &str) -> R<()> {
    server.in_step(client)?;
    println!("players: {next}");
    Ok(())
}

/// The server and `client` hold the same `storage` and world: the `join` suite's dump, which one command makes each of them write.
/// (The game's own check, `in_step`, only covers part of the state: a mod that keeps something outside `storage` can go unseen.)
async fn same_world(server: &Server, client: &Client, label: &str) -> R<()> {
    let label = format!("{label}-{}", client.name);
    let ours = dump(server, &label).await?;
    let path = client.script_output(&format!("join-{label}.txt"));
    let theirs = server
        .until("the client's dump", 60.0, async || {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            Ok((text.lines().count() == ours.lines().count()).then_some(text))
        })
        .await;
    // (A client with another number of lines never passes the wait: what it wrote says more than the timeout.)
    let theirs = theirs.or_else(|e| std::fs::read_to_string(&path).map_err(|_| e))?;
    let diff = differences(&ours, &theirs);
    check!(
        "players/in-step",
        diff.is_empty(),
        "{} differs from the server (warm: server, cold: client) in {} places:\n{}",
        client.name,
        diff.len(),
        diff.iter().take(10).cloned().collect::<Vec<_>>().join("\n")
    );
    server.in_step(client)
}

/// The mod's Lua expression, printed.
async fn value(server: &Server, expr: &str) -> R<String> {
    Ok(modl(server, &format!("rcon.print(tostring({expr}))"))
        .await?
        .trim()
        .to_string())
}

/// Waits until the mod's Lua expression is true.
async fn wait(server: &Server, what: &str, expr: &str) -> R<()> {
    server
        .until(what, 30.0, async || {
            Ok((value(server, expr).await? == "true").then_some(()))
        })
        .await
}

/// Puts `client`'s character at (x, y) at the normal zoom, so a point of the world is a known pixel of its screen (`pixel`).
async fn place(server: &Server, client: &Client, x: f64, y: f64) -> R<()> {
    // (In the map's view the teleport and the position are the camera's.)
    let own = server
        .lua(&format!(
            "local p = game.get_player({}) if p.controller_type ~= defines.controllers.character then rcon.print(0) return end \
             p.teleport({{{x}, {y}}}) p.zoom = 1 rcon.print(1)",
            client.index
        ))
        .await?;
    check!(
        "players/place",
        own.trim() == "1",
        "{} is in their own body",
        client.name
    );
    // (The client's camera follows within a few frames.)
    tokio::time::sleep(Duration::from_millis(500)).await;
    Ok(())
}

/// The pixel of a point (dx, dy) tiles from the player's character: 32 a tile at zoom 1, the character in the middle of 1280x720.
fn pixel(dx: f64, dy: f64) -> (f64, f64) {
    (640.0 + 32.0 * dx, 360.0 + 32.0 * dy)
}

/// The events of one kind the app got with `text` in `data.<field>`.
fn got(feed: &Feed, kind: &str, field: &str, text: &str) -> Vec<Value> {
    feed.of(kind)
        .into_iter()
        .filter(|e| e["data"][field].as_str().is_some_and(|s| s.contains(text)))
        .cloned()
        .collect()
}

/// The app shows its code, the player types it: an engineer of theirs beside them, their window open, the app told.
async fn pairing(server: &Server, ann: &mut Client, feed: &mut Feed) -> R<i64> {
    const C: &str = "players/pair";
    println!("players: pairing with /ai-pair");
    feed.game.pair("123456").await?;
    ann.say("/ai-pair 123456").await?;
    wait(
        server,
        "ann to be paired",
        &format!("storage.apps['{APP}'] == {}", ann.index),
    )
    .await?;
    let id: i64 = value(
        server,
        &format!("mod('util').first_engineer({})", ann.index),
    )
    .await?
    .parse()
    .map_err(|_| "ann has no engineer after pairing".to_string())?;
    let near = value(
        server,
        &format!(
            "mod('util').distance(storage.engineers[{id}].entity.position, game.get_player({}).position)",
            ann.index
        ),
    )
    .await?;
    check!(
        C,
        near.parse::<f64>().is_ok_and(|d| d <= 10.0),
        "the engineer is beside ann: {near}"
    );
    let window = value(
        server,
        &format!("game.get_player({}).gui.screen.aie_panel ~= nil", ann.index),
    )
    .await?;
    check!(C, window == "true", "ann's window opened");
    feed.until(server, "the app to be told it is paired", 10.0, |f| {
        f.count("paired") == 1
    })
    .await?;
    server.in_step(ann)?;
    Ok(id)
}

/// A link in plain chat (a map ping) is kept for the owner's engineer.
async fn chat_ping(server: &Server, ann: &mut Client, id: i64) -> R<()> {
    ann.say("look here [gps=12,8]").await?;
    server
        .until("the chat line at the server", 30.0, async || {
            Ok(server
                .log_tail(20_000)
                .contains("ann: look here")
                .then_some(()))
        })
        .await?;
    wait(
        server,
        "ann's ping to be kept",
        &format!(
            "(function() for _, p in ipairs((storage.pings or {{}})[{id}] or {{}}) do if p.by == 'ann' and p.x == 12 and p.y == 8 then return true end end return false end)()"
        ),
    )
    .await
}

/// A line typed in the window's message box and sent with Enter (on_gui_confirmed). The box has the keyboard when the window opens,
/// so this runs right after pairing, before anything has clicked elsewhere.
async fn window_box(ann: &mut Client, server: &Server, feed: &mut Feed) -> R<()> {
    ann.type_text("from the window").await?;
    ann.key("ENTER").await?;
    feed.until(server, "the window's line to reach the app", 20.0, |f| {
        !got(f, "message", "text", "from the window").is_empty()
    })
    .await
}

/// `/ai` as the owner: a message to the engineer, a new name, autopilot on and off (and the window's box with it).
async fn commands(server: &Server, ann: &mut Client, feed: &mut Feed, id: i64) -> R<()> {
    const C: &str = "players/ai";
    ann.say("/ai hello there").await?;
    feed.until(server, "the message to reach the app", 20.0, |f| {
        !got(f, "message", "text", "hello there").is_empty()
    })
    .await?;
    let line = value(
        server,
        &format!(
            "(function() for _, l in ipairs(storage.chat_log[{id}] or {{}}) do if l.by == {} and l.text == 'hello there' then return true end end return false end)()",
            ann.index
        ),
    )
    .await?;
    check!(
        C,
        line == "true",
        "ann's line is in the engineer's conversation"
    );
    ann.say("/ai name Rex").await?;
    wait(
        server,
        "the new name",
        &format!("storage.engineers[{id}].name == 'Rex'"),
    )
    .await?;
    let box_state = format!(
        "game.get_player({}).gui.screen.aie_panel.titlebar.autopilot.aie_keep_busy.state",
        ann.index
    );
    ann.say("/ai autopilot").await?;
    wait(
        server,
        "autopilot on",
        &format!("(storage.keep_busy or {{}})[{id}] == true"),
    )
    .await?;
    check!(
        C,
        value(server, &box_state).await? == "true",
        "the window's box is on"
    );
    ann.say("/ai autopilot").await?;
    wait(
        server,
        "autopilot off",
        &format!("(storage.keep_busy or {{}})[{id}] == nil"),
    )
    .await?;
    check!(
        C,
        value(server, &box_state).await? == "false",
        "the window's box is off"
    );
    Ok(())
}

/// Calls a tool as the app; it must be accepted as a job that runs (`started`).
async fn started(feed: &Feed, name: &str, args: Value) -> R<()> {
    let r = feed.game.tool(name, args.clone()).await?;
    check!(
        "players/tool",
        r.ok && r.result["started"].is_string(),
        "{name} {args} starts: {} {}",
        r.result,
        r.error
    );
    Ok(())
}

fn job(id: i64, kind: &str) -> String {
    format!("(storage.engineers[{id}].job or {{}}).kind == {kind}")
}

/// `follow_me` with a real owner starts, and the owner's "stop following me" / "stay here" ends it (and still reaches the app).
async fn follow(server: &Server, ann: &mut Client, feed: &mut Feed, id: i64) -> R<()> {
    place(server, ann, 20.0, 0.0).await?;
    for words in ["stop following me", "stay here"] {
        started(feed, "follow_me", json!({})).await?;
        wait(server, "it follows", &job(id, "'follow'")).await?;
        ann.say(&format!("/ai {words}")).await?;
        wait(
            server,
            &format!("'{words}' to end the follow"),
            &job(id, "nil"),
        )
        .await?;
        feed.until(server, "the words to reach the app too", 20.0, |f| {
            !got(f, "message", "text", words).is_empty()
        })
        .await?;
    }
    Ok(())
}

/// `give` puts the items in the owner's own inventory; `come_to_me` walks to the owner.
async fn give(server: &Server, ann: &mut Client, feed: &mut Feed, id: i64) -> R<()> {
    const C: &str = "players/give";
    place(server, ann, 8.0, 0.0).await?;
    modl(
        server,
        &format!(
            "storage.engineers[{id}].entity.insert{{name = 'iron-plate', count = 20}} rcon.print(1)"
        ),
    )
    .await?;
    let plates = format!(
        "game.get_player({}).get_item_count('iron-plate')",
        ann.index
    );
    let had: i64 = value(server, &plates)
        .await?
        .parse()
        .map_err(|_| "ann's plates")?;
    let done = feed.count("job_done");
    started(feed, "give", json!({"item": "iron-plate", "count": 10})).await?;
    feed.until(server, "the give", 60.0, |f| f.count("job_done") > done)
        .await?;
    let has = value(server, &plates).await?;
    check!(
        C,
        has == (had + 10).to_string(),
        "ann has 10 more iron plates: {had} then {has}"
    );
    place(server, ann, -12.0, 0.0).await?;
    let done = feed.count("job_done");
    started(feed, "come_to_me", json!({})).await?;
    feed.until(server, "it to come", 60.0, |f| f.count("job_done") > done)
        .await?;
    let near = value(
        server,
        &format!(
            "mod('util').distance(storage.engineers[{id}].entity.position, game.get_player({}).position) < 6",
            ann.index
        ),
    )
    .await?;
    check!(C, near == "true", "it came to ann");
    // Asked for what only a chest of hers holds, with the force's production off: refused, the chest named and left alone; the
    // same chest given to the engineer is used.
    let chest = "(function() for _, c in ipairs(game.surfaces[1].find_entities_filtered{name = 'steel-chest', position = {4.5, 6.5}, radius = 1}) do return c end end)()";
    modl(server, "game.surfaces[1].create_entity{name = 'steel-chest', position = {4.5, 6.5}, force = 'player', raise_built = true}.insert{name = 'low-density-structure', count = 50} rcon.print(1)").await?;
    let ask = json!({"item": "low-density-structure", "count": 10});
    let r = feed.game.tool("give", ask.clone()).await?;
    let left = value(
        server,
        &format!("{chest}.get_item_count('low-density-structure')"),
    )
    .await?;
    check!(
        C,
        !r.ok
            && r.error
                .contains("50 low-density-structure in the chest at (4.5,6.5)")
            && r.error.contains("not yours to take from yet")
            && left == "50",
        "her chest is named and left alone: {left} left, {} {}",
        r.result,
        r.error
    );
    modl(
        server,
        &format!(
            "mod('memory').designate(storage.engineers[{id}], {chest}, 'build') rcon.print(1)"
        ),
    )
    .await?;
    let done = feed.count("job_done");
    started(feed, "give", ask).await?;
    feed.until(server, "the give out of the chest given to it", 60.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let left = value(
        server,
        &format!("{chest}.get_item_count('low-density-structure')"),
    )
    .await?;
    check!(
        C,
        left == "40",
        "given to it, the chest is used: {left} left"
    );
    modl(server, &format!("{chest}.destroy() rcon.print(1)")).await?;
    Ok(())
}

/// The mouse over a chest at the middle of the screen selects it: nothing is drawn over the world there.
async fn world_in_reach(server: &Server, ann: &mut Client, what: &str) -> R<()> {
    let (x, y) = pixel(2.0, 0.0);
    ann.point(x, y + 200.0).await?;
    ann.point(x, y).await?;
    server
        .until(what, 15.0, async || {
            let s = server
                .lua(&format!(
                    "local s = game.get_player({}).selected rcon.print(s and s.name or 'nothing')",
                    ann.index
                ))
                .await?;
            Ok((s.trim() == "wooden-chest").then_some(()))
        })
        .await
}

/// A press of the hotkey is the window's alone (`consuming = "game-only"`): the game's prototype explorer, on the same keys, doesn't
/// open with it, and another mod's shortcut on them still fires.
async fn hotkey(server: &Server, ann: &mut Client) -> R<()> {
    const C: &str = "players/hotkey";
    place(server, ann, 0.0, 0.0).await?;
    server
        .lua("game.surfaces[1].create_entity{name = 'wooden-chest', position = {2, 0}, force = 'player'} rcon.print(1)")
        .await?;
    let presses = format!("remote.call('{OTHER}', 'presses')");
    let window = format!("game.get_player({}).gui.screen.aie_panel ~= nil", ann.index);
    let before = server.lua(&format!("rcon.print({presses})")).await?;
    ann.key("CONTROL+SHIFT+E").await?;
    wait(
        server,
        "the hotkey to close the window",
        &format!("not ({window})"),
    )
    .await?;
    world_in_reach(
        server,
        ann,
        "the world after the press that closed the window (is the game's explorer over it?)",
    )
    .await?;
    ann.key("CONTROL+SHIFT+E").await?;
    wait(server, "the hotkey to open the window", &window).await?;
    // (Its X is under the explorer when that opened too.)
    toggle_window(server, ann, false).await?;
    world_in_reach(
        server,
        ann,
        "the world after the press that opened the window (is the game's explorer over it?)",
    )
    .await?;
    let after = server.lua(&format!("rcon.print({presses})")).await?;
    check!(
        C,
        before.trim() == "0" && after.trim() == "2",
        "the other mod's shortcut fired on both presses: {before} then {after}"
    );
    server
        .lua("game.surfaces[1].find_entities_filtered{name = 'wooden-chest', position = {2, 0}, radius = 1}[1].destroy() rcon.print(1)")
        .await?;
    toggle_window(server, ann, true).await
}

/// What the player does to the world: mines a goal's part (it is out), builds it again (it is the goal's once more, on_built_entity),
/// and turns a belt (on_player_rotated_entity is passed on to what watches connections).
async fn world(server: &Server, ann: &mut Client, id: i64) -> R<()> {
    const C: &str = "players/world";
    place(server, ann, 0.0, 0.0).await?;
    modl(
        server,
        &format!(
            "local s = game.surfaces[1] storage.engineers[{id}].entity.teleport({{-20, 0}}) \
             local a = s.create_entity{{name = 'stone-furnace', position = {{2, 0}}, force = 'player'}} \
             local b = s.create_entity{{name = 'stone-furnace', position = {{2, 4}}, force = 'player'}} \
             storage.test_goal = {{id = 'aie-players', item = 'stone-furnace', surface = 'nauvis', status = 'ACTIVE', parts = {{}}}} \
             mod('parts').bind({id}, storage.test_goal, a) mod('parts').bind({id}, storage.test_goal, b) \
             local g = mod('goals') local f = g.outlet_event storage.turned = {{}} g.probed = f \
             g.outlet_event = function(e) storage.turned[#storage.turned + 1] = e.name return f(e) end rcon.print(1)"
        ),
    )
    .await?;
    // (The window is over the ground the clicks go to.)
    toggle_window(server, ann, false).await?;
    let (x, y) = pixel(2.0, 0.0);
    ann.click(x, y, 3, 3.0).await?;
    wait(
        server,
        "the mined furnace to be out of the goal",
        "storage.test_goal.parts['2,0'].removed == true",
    )
    .await?;
    server
        .lua(&format!(
            "game.get_player({}).cursor_stack.set_stack{{name = 'stone-furnace', count = 1}} rcon.print(1)",
            ann.index
        ))
        .await?;
    ann.click(x, y, 1, 0.1).await?;
    wait(
        server,
        "the rebuilt furnace to be the goal's part again",
        "(function() local p = storage.test_goal.parts['2,0'] local f = game.surfaces[1].find_entity('stone-furnace', {2, 0}) return f ~= nil and not p.removed and p.unit == f.unit_number end)()",
    )
    .await?;
    // A splitter of a hung block's taps: a player's hand takes it out of the goal, and nothing waits on it giving something.
    modl(
        server,
        &format!(
            "game.get_player({}).cursor_stack.clear() local e = game.surfaces[1].create_entity{{name = 'splitter', position = {{4.5, 1}}, direction = defines.direction.east, force = 'player'}} \
             storage.tap_goal = {{id = 'aie-tap', item = 'splitter', surface = 'nauvis', status = 'COMPLETE', parts = {{}}, hung = {{boxes = {{}}}}}} \
             mod('parts').bind({id}, storage.tap_goal, e) rcon.print(1)",
            ann.index
        ),
    )
    .await?;
    let (sx, sy) = pixel(4.5, 0.5);
    ann.click(sx, sy, 3, 3.0).await?;
    wait(
        server,
        "the mined splitter to be out of the hung goal",
        "(function() local p = storage.tap_goal.parts['4,1'] return p.removed == true and storage.tap_goal.parts_out == nil end)()",
    )
    .await?;
    // (The furnaces left in hand would be turned instead of the belt.)
    server
        .lua(&format!(
            "game.get_player({}).cursor_stack.clear() rcon.print(1)",
            ann.index
        ))
        .await?;
    modl(server, "game.surfaces[1].create_entity{name = 'transport-belt', position = {2.5, -3.5}, force = 'player'} rcon.print(1)").await?;
    let turned = "(function() for _, n in ipairs(storage.turned) do if n == 'transport-belt' then return true end end return false end)()";
    check!(
        C,
        value(server, turned).await? == "false",
        "nothing told yet"
    );
    let (x, y) = pixel(2.5, -3.5);
    ann.point(x, y).await?;
    ann.key("r").await?;
    wait(server, "the turn to be passed on", turned).await?;
    // (The probe is on the peers connected now: left there, one that joins later would not do the same.)
    modl(
        server,
        "local g = mod('goals') g.outlet_event, g.probed = g.probed, nil rcon.print(1)",
    )
    .await?;
    toggle_window(server, ann, true).await
}

/// Opens the window with the shortcut bar's "AI" button, or closes it with its X: real clicks, at where they are on a new player's
/// screen. (Not the hotkey: the game's own prototype explorer is on the same keys and opens with it.)
/// A player mines a spidertron an engineer has switched off: placed again from that item, its targeting is as its owner had it.
async fn mined_spider(server: &Server, ann: &Client, id: i64) -> R<()> {
    place(server, ann, 0.0, 0.0).await?;
    modl(
        server,
        &format!(
            "local r = storage.engineers[{id}] local v = r.entity.surface.create_entity{{name = 'spidertron', position = {{-3, -6}}, force = 'player'}} \
             v.vehicle_automatic_targeting_parameters = {{auto_target_with_gunner = true, auto_target_without_gunner = true}} \
             v.set_driver(r.entity) mod('spider_aim').switch(r, v, false) rcon.print(1)"
        ),
    )
    .await?;
    // (Out of the seat in the tick it is mined: the engineer's clock hasn't put the setting back yet.)
    let got = server
        .lua(&format!(
            "local s, player = game.surfaces[1], game.get_player({}) local v = s.find_entities_filtered{{name = 'spidertron'}}[1] \
             v.set_driver(nil) if not player.mine_entity(v, true) then rcon.print('not mined, '..tostring(v.minable)) return end \
             local pack = player.get_main_inventory() \
             local n = s.create_entity{{name = 'spidertron', position = {{-3, -6}}, force = 'player', item = pack.find_item_stack('spidertron')}} \
             local p = n.vehicle_automatic_targeting_parameters rcon.print(tostring(p.auto_target_with_gunner)..' '..tostring(p.auto_target_without_gunner)) \
             n.destroy() pack.remove{{name = 'spidertron', count = 1}}",
            ann.index
        ))
        .await?;
    check!(
        "players/mined-spider",
        got.trim() == "true true",
        "mined with its aim off, it is placed with the owner's setting: {got}"
    );
    Ok(())
}

async fn toggle_window(server: &Server, client: &mut Client, open: bool) -> R<()> {
    let (x, y) = if open { SHORTCUT } else { CLOSE };
    client.click(x, y, 1, 0.1).await?;
    wait(
        server,
        if open {
            "the shortcut to open the window"
        } else {
            "the X to close the window"
        },
        &format!(
            "(game.get_player({}).gui.screen.aie_panel ~= nil) == {open}",
            client.index
        ),
    )
    .await
}

/// A player leaving while filming gets their body back (on_pre_player_left_game) and is the same player on joining again.
async fn leave_and_join(server: &Server, clients: &mut Vec<Client>) -> R<()> {
    const C: &str = "players/leave";
    let index = clients[0].index;
    clients[0].say("/ai-cam").await?;
    wait(
        server,
        "the camera",
        &format!("game.get_player({index}).controller_type == defines.controllers.spectator"),
    )
    .await?;
    let ann = clients.remove(0);
    ann.leave(server).await?;
    check!(
        C,
        value(server, &format!("storage.cams[{index}] == nil")).await? == "true",
        "the camera ended when ann left"
    );
    clients.insert(0, server.join("ann").await?);
    check!(C, clients[0].index == index, "ann is the same player");
    let p = format!("game.get_player({index})");
    wait(
        server,
        "ann back in their own body",
        &format!("{p}.controller_type == defines.controllers.character and {p}.character ~= nil"),
    )
    .await
}

/// A window of an older layout is drawn again when its player joins (on_player_joined_game). Only with no engineer left does nothing
/// else draw it: the tasks view's redraw walks the engineers, and reaches every player's window.
async fn old_window(server: &Server, clients: &mut Vec<Client>) -> R<()> {
    for c in clients.iter_mut() {
        let id = value(server, &format!("mod('util').first_engineer({})", c.index)).await?;
        c.say(&format!("/ai remove {id} confirm")).await?;
    }
    wait(server, "no engineer left", "next(storage.engineers) == nil").await?;
    let index = clients[0].index;
    let frame = format!("game.get_player({index}).gui.screen.aie_panel");
    wait(server, "ann's window to stay", &format!("{frame} ~= nil")).await?;
    clients.remove(0).leave(server).await?;
    modl(
        server,
        &format!("local f = {frame} local t = f.tags t.layout = 0 f.tags = t rcon.print(1)"),
    )
    .await?;
    // (Past the redraw's period, so that the window is still old only if nothing else draws it.)
    tokio::time::sleep(Duration::from_secs(3)).await;
    check!(
        "players/old-window",
        value(server, &format!("{frame}.tags.layout")).await? == "0",
        "the window stays old while ann is away"
    );
    clients.insert(0, server.join("ann").await?);
    wait(
        server,
        "the window drawn again in today's layout",
        &format!("{frame} ~= nil and {frame}.tags.layout ~= 0"),
    )
    .await
}

/// The owner dies (killed by the server: the engine raises on_player_died): the app is told.
async fn death(server: &Server, feed: &mut Feed, ann: &Client) -> R<()> {
    server
        .lua(&format!(
            "local p = game.get_player({}) p.character.die(game.forces.enemy) p.ticks_to_respawn = 60 rcon.print(1)",
            ann.index
        ))
        .await?;
    feed.until(server, "the app to hear the owner died", 20.0, |f| {
        f.count("owner_died") == 1
    })
    .await?;
    wait(
        server,
        "ann to respawn",
        &format!("game.get_player({}).character ~= nil", ann.index),
    )
    .await
}
