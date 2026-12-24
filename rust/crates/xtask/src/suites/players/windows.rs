//! Every control of the window, pressed with the real mouse: the owner's window, then a guest's. A control is clicked where it is
//! drawn (offsets from the window's corner, pinned so it stays put) and what it does is read from the server. The window's controls are
//! also listed from the game, so one added without a case here fails the suite.
mod guest;
mod panel;

use super::{SHORTCUT, got, job, modl, place, same_world, started, value, wait};
use crate::server::{Client, Server};
use crate::suites::util::Feed;
use crate::{R, check};
use serde_json::json;
use std::time::Duration;

const C: &str = "players/window";
type At = (f64, f64);

// Offsets from the window's corner. Title bar, side panel closed (medium size).
const SIZE: At = (395.0, 16.0);
const VIEW: At = (418.0, 16.0);
const HELP: At = (442.0, 16.0);
const CLOSE: At = (466.0, 16.0);
const AUTOPILOT: At = (225.0, 15.0);
// The same with the side panel open, and at the large size.
const OPEN_VIEW: At = (666.0, 16.0);
const LARGE_SIZE: At = (530.0, 16.0);
// The models' and the engineers' rows.
const PROVIDER: At = (55.0, 42.0);
const MODEL: At = (295.0, 42.0);
const PICKER: At = (138.0, 63.0);
const CREATE: At = (282.0, 63.0);
const REMOVE: At = (304.0, 63.0);
const WHO: At = (349.0, 63.0);
const ASSIGN: At = (405.0, 63.0);
const UNASSIGN: At = (452.0, 63.0);
/// A drop-down's n-th item (from 1) is this far under the drop-down.
const fn item(list: At, n: u32) -> At {
    (list.0, list.1 - 2.0 + 21.0 * n as f64)
}
// The footer of the owner's window.
const MESSAGE: At = (145.0, 343.0);
const SEND: At = (308.0, 343.0);
const STOP: At = (368.0, 343.0);
const FOLLOW: At = (415.0, 343.0);
const LOG_LINES: At = (437.0, 343.0);
const CLEAR: At = (463.0, 343.0);
const OWNER_CONTROLS: &str = "aie_assign aie_clear aie_close aie_create aie_engineer aie_follow aie_help aie_keep_busy aie_log_lines \
    aie_message aie_model aie_provider aie_remove aie_send aie_size aie_stop aie_unassign aie_view aie_who";
fn frame(c: &Client) -> String {
    format!("game.get_player({}).gui.screen.aie_panel", c.index)
}

/// Keeps the window at a known corner. A new window centres itself, and the client's word of where reaches the server some time
/// after: a corner set before that is overwritten there (the window drawn in the corner, the server naming the middle). So that word
/// is waited for, and the corner set until it stays.
async fn pin(server: &Server, c: &Client) -> R<()> {
    let f = frame(c);
    wait(
        server,
        "the window and its place",
        &format!("{f} and {f}.location and ({f}.location.x ~= 0 or {f}.location.y ~= 0)"),
    )
    .await?;
    server
        .until("the window to stay in its corner", 30.0, async || {
            modl(server, &format!("{f}.location = {{100, 40}} rcon.print(1)")).await?;
            tokio::time::sleep(Duration::from_millis(1000)).await;
            let at = value(server, &format!("{f}.location.x .. ' ' .. {f}.location.y")).await?;
            Ok((at == "100 40").then_some(()))
        })
        .await
}

/// Where `at` of `c`'s window is on the screen, wherever the window is now.
async fn on_screen(server: &Server, c: &Client, at: At) -> R<At> {
    let f = frame(c);
    let corner = value(server, &format!("{f}.location.x .. ' ' .. {f}.location.y")).await?;
    let (x, y) = corner
        .split_once(' ')
        .and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)))
        .ok_or(format!("the window's corner: {corner}"))?;
    Ok((x + at.0, y + at.1))
}

/// Clicks `at` in `c`'s window.
async fn press(server: &Server, c: &mut Client, at: At, button: u8) -> R<()> {
    let (x, y) = on_screen(server, c, at).await?;
    c.click(x, y, button, 0.1).await?;
    // (A redraw reaches the client a few ticks after the server: the next click must see it.)
    tokio::time::sleep(Duration::from_millis(800)).await;
    Ok(())
}

/// Presses `at` and waits for what it should do.
async fn does(server: &Server, c: &mut Client, at: At, what: &str, expr: &str) -> R<()> {
    press(server, c, at, 1).await?;
    wait(server, what, expr).await
}

/// Clicks the text field at `at` and types `text` into it: the server sees what a field holds, so a click that missed it is said
/// here (the keys went to the game).
async fn types(server: &Server, c: &mut Client, at: At, field: &str, text: &str) -> R<()> {
    press(server, c, at, 1).await?;
    c.type_text(text).await?;
    let holds = format!("{}.{field}.text == '{text}'", frame(c));
    wait(server, &format!("'{text}' in {field}"), &holds).await
}

/// A list's rows (the window's own words by their key) and the one selected: "1:one,two".
async fn rows(server: &Server, c: &Client, list: &str) -> R<String> {
    value(server, &rows_of(c, list)).await
}

fn rows_of(c: &Client, list: &str) -> String {
    format!(
        "(function() local e, o = {}.{list}, {{}} for i, v in ipairs(e.items) do o[i] = type(v) == 'table' and v[1] or v end \
         return e.selected_index .. ':' .. table.concat(o, ',') end)()",
        frame(c)
    )
}

/// Picks engineer `id` in the list at `at`, on the row it stands on.
async fn picks(server: &Server, c: &mut Client, at: At, id: i64) -> R<()> {
    let row = number(
        server,
        &format!(
            "(function() for i, n in ipairs({}.engineers.aie_engineer.tags.ids) do if n == {id} then return i end end end)()",
            frame(c)
        ),
    )
    .await?;
    press(server, c, at, 1).await?;
    press(server, c, item(at, row as u32), 1).await
}

/// The names of the controls under `element` (a tasks view button by what it does).
async fn controls(server: &Server, element: &str) -> R<String> {
    value(
        server,
        &format!(
            "(function() local seen, o = {{}}, {{}} \
             local kinds = {{button = true, ['sprite-button'] = true, checkbox = true, ['drop-down'] = true, textfield = true}} \
             local function walk(e) if kinds[e.type] then local t, n = e.tags, e.name \
             if n == '' then n = t.aie_queue and ('queue:' .. t.aie_queue) or t.aie_task and ('task:' .. t.act) or t.aie_goal and ('goal:' .. t.act) or e.type end \
             if not seen[n] then seen[n] = true o[#o + 1] = n end end for _, c in ipairs(e.children) do walk(c) end end \
             walk({element}) table.sort(o) return table.concat(o, ' ') end)()"
        ),
    )
    .await
}

async fn has_controls(server: &Server, element: &str, expected: &str) -> R<()> {
    let has = controls(server, element).await?;
    check!(
        C,
        has == expected,
        "every control has a case here.\n  drawn:    {has}\n  expected: {expected}"
    );
    Ok(())
}

async fn number(server: &Server, expr: &str) -> R<i64> {
    let v = value(server, expr).await?;
    v.parse().map_err(|_| format!("[{C}] {expr} is {v}"))
}

pub(super) async fn windows(server: &Server, clients: &mut [Client], feed: &mut Feed) -> R<()> {
    let [ann, bob] = clients else {
        return Err("two clients".into());
    };
    let a = number(
        server,
        &format!("mod('util').first_engineer({})", ann.index),
    )
    .await?;
    let entry = |n: &str, p: &str, m: &str| json!({"name": n, "label": format!("{p} {m}"), "provider": p, "provider_label": p, "model": m, "model_label": m});
    feed.game
        .models(json!({"catalog": [entry("m1", "ProvA", "one"), entry("m2", "ProvA", "two"), entry("x1", "ProvX", "uno")], "default": "m1"}))
        .await?;
    place(server, ann, 0.0, 0.0).await?;
    place(server, bob, 0.0, 6.0).await?;
    for c in [&mut *ann, &mut *bob] {
        if value(server, &format!("{} == nil", frame(c))).await? == "true" {
            c.click(SHORTCUT.0, SHORTCUT.1, 1, 0.1).await?;
        }
        pin(server, c).await?;
    }
    println!("players: the owner's window: title bar");
    title_bar(server, ann, a).await?;
    println!("players: the owner's window: message, stop, switches, new chat");
    footer(server, ann, feed, a).await?;
    println!("players: the owner's window: models");
    models(server, ann, feed, a).await?;
    println!("players: the owner's window: engineers");
    engineers(server, ann, bob, a).await?;
    println!("players: the owner's window: tasks view");
    panel::tasks_view(server, ann, feed, a).await?;
    println!("players: a guest's window");
    guest::guest_window(server, ann, bob, feed, a).await?;
    same_world(server, ann, "windows").await?;
    same_world(server, bob, "windows").await
}

async fn title_bar(server: &Server, ann: &mut Client, a: i64) -> R<()> {
    let i = ann.index;
    let f = frame(ann);
    has_controls(server, &f, OWNER_CONTROLS).await?;
    let step = format!("storage.chat_step[{i}]");
    does(server, ann, SIZE, "the next size", &format!("{step} == 3")).await?;
    // (The right button goes back.)
    press(server, ann, LARGE_SIZE, 3).await?;
    wait(server, "the size before", &format!("{step} == 2")).await?;
    pin(server, ann).await?;
    let lines = format!("#storage.chat_log[{a}]");
    let had = number(server, &lines).await?;
    does(
        server,
        ann,
        HELP,
        "the help in the chat",
        &format!("{lines} == {}", had + 1),
    )
    .await?;
    let auto = format!("(storage.keep_busy or {{}})[{a}]");
    does(
        server,
        ann,
        AUTOPILOT,
        "autopilot on",
        &format!("{auto} == true"),
    )
    .await?;
    does(
        server,
        ann,
        AUTOPILOT,
        "autopilot off",
        &format!("{auto} == nil"),
    )
    .await?;
    does(server, ann, CLOSE, "the X to close", &format!("{f} == nil")).await?;
    ann.click(SHORTCUT.0, SHORTCUT.1, 1, 0.1).await?;
    pin(server, ann).await
}

async fn footer(server: &Server, ann: &mut Client, feed: &mut Feed, a: i64) -> R<()> {
    let i = ann.index;
    types(
        server,
        ann,
        MESSAGE,
        "body.content.input.row.aie_message",
        "sent by button",
    )
    .await?;
    press(server, ann, SEND, 1).await?;
    feed.until(server, "the Send button's line at the app", 20.0, |f| {
        !got(f, "message", "text", "sent by button").is_empty()
    })
    .await?;
    for (at, key, what) in [
        (FOLLOW, "chat_follow", "follow"),
        (LOG_LINES, "chat_quiet", "log lines"),
    ] {
        let flag = format!("(storage.{key} or {{}})[{i}]");
        does(
            server,
            ann,
            at,
            &format!("the {what} switch"),
            &format!("{flag} == true"),
        )
        .await?;
        does(
            server,
            ann,
            at,
            &format!("the {what} switch back"),
            &format!("{flag} == nil"),
        )
        .await?;
    }
    place(server, ann, 20.0, 0.0).await?;
    started(feed, "follow_me", json!({})).await?;
    wait(server, "it follows", &job(a, "'follow'")).await?;
    does(server, ann, STOP, "Stop to stop it", &job(a, "nil")).await?;
    let lines = format!("#storage.chat_log[{a}]");
    let had = number(server, &lines).await?;
    does(
        server,
        ann,
        CLEAR,
        "new chat to ask again",
        &format!("(storage.clear_armed or {{}})[{i}] ~= nil"),
    )
    .await?;
    // (A cleared chat still holds the line that says it is new: more than that one has to be left.)
    check!(
        C,
        had > 1 && number(server, &lines).await? >= had,
        "one click keeps the chat"
    );
    let resets = feed.count("reset");
    // (A new chat begins with the line that says so.)
    does(
        server,
        ann,
        CLEAR,
        "the second click to start a new chat",
        &format!("{lines} == 1"),
    )
    .await?;
    feed.until(server, "the app to hear of the new chat", 20.0, |f| {
        f.count("reset") > resets
    })
    .await
}

async fn asked(server: &Server, feed: &mut Feed, a: i64, model: &str) -> R<()> {
    server
        .until(
            &format!("{model} to be asked of the app"),
            20.0,
            async || {
                let roster = feed.game.roster().await?;
                let chosen = roster["engineers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|e| e["id"].as_i64() == Some(a) && e["model_request"]["name"] == model);
                Ok(chosen.then_some(()))
            },
        )
        .await
}

/// Every model can be picked, a provider's only one too: the model in use stands selected under its own provider, and under
/// another a first row asks to choose.
async fn models(server: &Server, ann: &mut Client, feed: &mut Feed, a: i64) -> R<()> {
    const LIST: &str = "models.aie_model";
    const ASKING: &str = "1:ai-engineer-gui.choose-model,uno";
    let list = rows_of(ann, LIST);
    wait(
        server,
        "the model in use, selected",
        &format!("{list} == '1:one,two'"),
    )
    .await?;
    press(server, ann, PROVIDER, 1).await?;
    does(
        server,
        ann,
        item(PROVIDER, 2),
        "the second provider's models",
        &format!("{list}:find('uno') ~= nil"),
    )
    .await?;
    let found = rows(server, ann, LIST).await?;
    let uno = found
        .split(',')
        .position(|r| r.ends_with("uno"))
        .ok_or("no uno")? as u32
        + 1;
    press(server, ann, MODEL, 1).await?;
    press(server, ann, item(MODEL, uno), 1).await?;
    asked(server, feed, a, "x1").await?;
    check!(
        C,
        found == ASKING,
        "another provider's list asks to choose: {found}"
    );

    // (The switch waits for the turn to end, so the model in use is still the first provider's.)
    press(server, ann, PROVIDER, 1).await?;
    does(
        server,
        ann,
        item(PROVIDER, 2),
        "it still asks",
        &format!("{list} == '{ASKING}'"),
    )
    .await?;
    let none = value(
        server,
        &format!(
            "tostring(mod('gui').model_choice(game.get_player({}), {}.{LIST}))",
            ann.index,
            frame(ann)
        ),
    )
    .await?;
    check!(C, none == "nil", "the asking row chooses nothing: {none}");
    press(server, ann, PROVIDER, 1).await?;
    does(
        server,
        ann,
        item(PROVIDER, 1),
        "the first provider's models again",
        &format!("{list} == '1:one,two'"),
    )
    .await?;
    press(server, ann, MODEL, 1).await?;
    press(server, ann, item(MODEL, 2), 1).await?;
    asked(server, feed, a, "m2").await
}

/// "+", the list, "-" (twice), and the name field with assign and unassign.
async fn engineers(server: &Server, ann: &mut Client, bob: &mut Client, a: i64) -> R<()> {
    let i = ann.index;
    let mine = format!("#mod('util').engineer_ids({i})");
    let selected = format!("mod('util').owned_selected({i})");
    does(
        server,
        ann,
        CREATE,
        "+ to make an engineer",
        &format!("{mine} == 2 and {selected} ~= {a}"),
    )
    .await?;
    let b = number(server, &selected).await?;
    picks(server, ann, PICKER, a).await?;
    wait(
        server,
        "the first engineer picked",
        &format!("{selected} == {a}"),
    )
    .await?;
    picks(server, ann, PICKER, b).await?;
    wait(
        server,
        "the second engineer picked",
        &format!("{selected} == {b}"),
    )
    .await?;
    does(
        server,
        ann,
        REMOVE,
        "- to ask again",
        &format!("(storage.remove_armed or {{}})[{i}] ~= nil"),
    )
    .await?;
    check!(
        C,
        number(server, &mine).await? == 2,
        "one click removes nothing"
    );
    does(
        server,
        ann,
        REMOVE,
        "the second click to remove it",
        &format!("{mine} == 1 and {selected} == {a}"),
    )
    .await?;
    let grant = format!("((storage.grants or {{}})[{a}] or {{}})[{}]", bob.index);
    for (at, want, what) in [
        (ASSIGN, "true", "assign"),
        (UNASSIGN, "nil", "unassign"),
        (ASSIGN, "true", "assign again"),
    ] {
        types(server, ann, WHO, "engineers.aie_who", "bob").await?;
        does(server, ann, at, what, &format!("{grant} == {want}")).await?;
    }
    Ok(())
}
