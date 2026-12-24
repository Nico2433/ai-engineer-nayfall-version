//! A guest's window, and the engineers' list when nothing in it is in use.
use super::{
    ASSIGN, At, C, CLOSE, FOLLOW, HELP, LARGE_SIZE, LOG_LINES, MESSAGE, OPEN_VIEW, PICKER, REMOVE,
    SEND, SHORTCUT, SIZE, STOP, UNASSIGN, VIEW, WHO, controls, does, frame, got, has_controls, job,
    modl, number, picks, pin, press, rows, started, types, value, wait,
};
use crate::server::{Client, Server};
use crate::suites::util::Feed;
use crate::{R, check};
use serde_json::json;

/// A guest who has engineers of their own keeps the "+".
const GUEST_CONTROLS: &str = "aie_close aie_create aie_engineer aie_follow aie_help aie_log_lines aie_message aie_send aie_size aie_stop aie_view";
// Bob's app published no models: the engineers' row is where the models' row would be, and the footer is as much higher. A guest
// has no new-chat button, so the message box is wider and what follows it is further right.
const PICKER_NO_MODELS: At = (PICKER.0, 42.0);
// (A guest's row is the list and, at its far end, the "+".)
const GUEST_CREATE: At = (467.0, 42.0);
const REMOVE_NO_MODELS: At = (REMOVE.0, 42.0);
const fn guest_footer(at: At) -> At {
    (at.0 + 27.0, at.1 - 21.0)
}

/// Bob, who has an engineer, picks ann's (assigned above) in his list: a guest window.
pub(super) async fn guest_window(
    server: &Server,
    ann: &mut Client,
    bob: &mut Client,
    feed: &mut Feed,
    a: i64,
) -> R<()> {
    let i = bob.index;
    let f = frame(bob);
    let guest_of = format!("({f} and {f}.tags.guest)");
    let b = number(server, &format!("mod('util').first_engineer({i})")).await?;
    pin(server, bob).await?;
    picks(server, bob, PICKER_NO_MODELS, a).await?;
    wait(
        server,
        "a guest window on ann's engineer",
        &format!("{guest_of} == {a}"),
    )
    .await?;
    pin(server, bob).await?;
    has_controls(server, &f, GUEST_CONTROLS).await?;
    let step = format!("storage.chat_step[{i}]");
    does(
        server,
        bob,
        SIZE,
        "a guest's next size",
        &format!("{step} == 3"),
    )
    .await?;
    press(server, bob, LARGE_SIZE, 3).await?;
    wait(server, "a guest's size before", &format!("{step} == 2")).await?;
    pin(server, bob).await?;
    let shown = format!("#{f}.body.content.log.children");
    let had = number(server, &shown).await?;
    does(
        server,
        bob,
        HELP,
        "the help in a guest's window",
        &format!("{shown} == {}", had + 1),
    )
    .await?;
    does(
        server,
        bob,
        VIEW,
        "a guest's tasks view",
        &format!("{f}.body.side.visible"),
    )
    .await?;
    let side = format!("{f}.body.side");
    let drawn = controls(server, &side).await?;
    check!(
        C,
        drawn.is_empty(),
        "a guest's tasks view has no buttons: {drawn}"
    );
    does(
        server,
        bob,
        OPEN_VIEW,
        "a guest's tasks view to close",
        &format!("not {f}.body.side.visible"),
    )
    .await?;
    types(
        server,
        bob,
        guest_footer(MESSAGE),
        "body.content.input.row.aie_message",
        "guest by button",
    )
    .await?;
    press(server, bob, guest_footer(SEND), 1).await?;
    feed.until(server, "the guest's line at ann's app", 20.0, |f| {
        got(f, "message", "text", "guest by button")
            .iter()
            .any(|e| e["data"]["from"] == "bob")
    })
    .await?;
    // (As `help`, the answer to `world` is for the window being looked at, not behind it.)
    let had = number(server, &shown).await?;
    types(
        server,
        bob,
        guest_footer(MESSAGE),
        "body.content.input.row.aie_message",
        "world",
    )
    .await?;
    does(
        server,
        bob,
        guest_footer(SEND),
        "the world in a guest's window",
        &format!("{shown} == {}", had + 1),
    )
    .await?;
    for (at, key, what) in [
        (FOLLOW, "chat_follow", "follow"),
        (LOG_LINES, "chat_quiet", "log lines"),
    ] {
        let flag = format!("(storage.{key} or {{}})[{i}]");
        does(
            server,
            bob,
            guest_footer(at),
            &format!("a guest's {what}"),
            &format!("{flag} == true"),
        )
        .await?;
        does(
            server,
            bob,
            guest_footer(at),
            &format!("a guest's {what} back"),
            &format!("{flag} == nil"),
        )
        .await?;
    }
    started(feed, "follow_me", json!({})).await?;
    wait(server, "it follows", &job(a, "'follow'")).await?;
    does(
        server,
        bob,
        guest_footer(STOP),
        "a guest's Stop",
        &job(a, "nil"),
    )
    .await?;
    let mine = format!("#mod('util').engineer_ids({i})");
    does(
        server,
        bob,
        GUEST_CREATE,
        "a guest's +",
        &format!("{mine} == 2"),
    )
    .await?;
    pin(server, bob).await?;
    does(
        server,
        bob,
        REMOVE_NO_MODELS,
        "bob's - to ask again",
        &format!("(storage.remove_armed or {{}})[{i}] ~= nil"),
    )
    .await?;
    does(
        server,
        bob,
        REMOVE_NO_MODELS,
        "bob's new engineer removed",
        &format!("{mine} == 1"),
    )
    .await?;
    picks(server, bob, PICKER_NO_MODELS, a).await?;
    wait(
        server,
        "the guest window again",
        &format!("{guest_of} == {a}"),
    )
    .await?;
    pin(server, bob).await?;
    // Unassigned while looking: the guest window goes back to bob's own engineer, or away.
    types(server, ann, WHO, "engineers.aie_who", "bob").await?;
    press(server, ann, UNASSIGN, 1).await?;
    wait(
        server,
        "bob to lose ann's engineer",
        &format!("{guest_of} == nil"),
    )
    .await?;
    if value(server, &format!("{f} == nil")).await? == "true" {
        bob.click(SHORTCUT.0, SHORTCUT.1, 1, 0.1).await?;
    }
    pin(server, bob).await?;
    wait(
        server,
        "bob back on their own",
        &format!("{f}.tags.shown == {b}"),
    )
    .await?;
    nobody_in_use(server, ann, bob, a, b).await?;
    does(server, bob, CLOSE, "bob's X", &format!("{f} == nil")).await?;
    bob.click(SHORTCUT.0, SHORTCUT.1, 1, 0.1).await?;
    wait(server, "bob's window back", &format!("{f} ~= nil")).await
}

/// The engineers' list asks too when none of its rows is in use: bob, with none of their own, has picked nobody and ann's is on
/// another surface (both set from the server: no real input makes either). Its one engineer can still be picked.
async fn nobody_in_use(
    server: &Server,
    ann: &mut Client,
    bob: &mut Client,
    a: i64,
    b: i64,
) -> R<()> {
    let i = bob.index;
    let f = frame(bob);
    let grant = format!("((storage.grants or {{}})[{a}] or {{}})[{i}]");
    types(server, ann, WHO, "engineers.aie_who", "bob").await?;
    does(
        server,
        ann,
        ASSIGN,
        "assign once more",
        &format!("{grant} == true"),
    )
    .await?;
    modl(
        server,
        &format!(
            "mod('roster').remove(game.get_player({i}), {b}, true) storage.selected[{i}] = nil \
             local s = game.create_surface('aie_away') s.request_to_generate_chunks({{0, 0}}, 1) s.force_generate_chunk_requests() \
             assert(storage.engineers[{a}].entity.teleport({{0, 0}}, s)) rcon.print(1)"
        ),
    )
    .await?;
    bob.click(SHORTCUT.0, SHORTCUT.1, 1, 0.1).await?;
    wait(server, "bob's window closed", &format!("{f} == nil")).await?;
    bob.click(SHORTCUT.0, SHORTCUT.1, 1, 0.1).await?;
    pin(server, bob).await?;
    let found = rows(server, bob, "engineers.aie_engineer").await?;
    picks(server, bob, PICKER_NO_MODELS, a).await?;
    wait(
        server,
        "the one engineer picked",
        &format!("{f} ~= nil and {f}.tags.guest == {a}"),
    )
    .await?;
    check!(
        C,
        found.starts_with("1:ai-engineer-roster.choose-engineer,"),
        "the list asks to choose: {found}"
    );
    modl(
        server,
        &format!("assert(storage.engineers[{a}].entity.teleport({{20, 0}}, game.surfaces[1])) rcon.print(1)"),
    )
    .await?;
    pin(server, bob).await
}
