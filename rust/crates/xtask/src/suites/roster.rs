//! Roster management: the per-player cap, creating and removing
//! engineers (what they carry comes back, queued craft ingredients included), assignments by (engineer, player) with the access
//! policy, owner-only stop / clear / management, two viewers of one engineer. The window can't be opened headless: its create /
//! remove / assign / select controls and /ai's commands are the same handlers (roster.command, roster.gui_action), exercised here
//! through test ops.
use super::util::{PRELUDE, listy, modj, modl, num, tpl, und, undefined};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

const APP: &str = "ro-app";

pub async fn run() -> R<()> {
    with_server("roster", StartOptions::port(ports::ROSTER), body).await
}

/// The mod's Lua whose output is JSON (an empty table, written `{}`, reads as a list).
async fn j(server: &Server, code: &str) -> R<Value> {
    Ok(listy(modj(server, code).await?))
}

pub(super) async fn raw_ok(server: &Server, op: &str, payload: Value) -> R<Value> {
    let r = server.raw(APP, op, payload).await?;
    check!("roster/raw", r["ok"] == json!(true), "{op}: {r}");
    Ok(r)
}

/// A made-up player typing: what they were told.
pub(super) async fn say(server: &Server, who: i64, text: &str) -> R<Value> {
    raw_ok(server, "test_say", json!({"as": who, "text": text})).await
}

fn line0(v: &Value) -> String {
    v["lines"][0].as_str().unwrap_or("").to_string()
}

fn error_of(v: &Value) -> String {
    v["error"].as_str().unwrap_or("").to_string()
}

async fn view(server: &Server, who: i64) -> R<Value> {
    raw_ok(server, "test_view", json!({"as": who})).await
}

async fn gui(
    server: &Server,
    who: i64,
    action: &str,
    arg: Option<Value>,
    id: Option<i64>,
) -> R<String> {
    let mut p = json!({"as": who, "action": action});
    if let Some(a) = arg {
        p["arg"] = a;
    }
    if let Some(i) = id {
        p["id"] = json!(i);
    }
    Ok(raw_ok(server, "test_gui", p).await?["answer"]
        .as_str()
        .unwrap_or("")
        .to_string())
}

pub(super) async fn setting(server: &Server, name: &str, value: Value) -> R<()> {
    let got = server
        .mod_lua(&format!("settings.global['{name}'] = {{value = {value}}} rcon.print(serpent.line(settings.global['{name}'].value))"))
        .await?;
    check_eq!(
        "roster/setting",
        got.trim(),
        value.to_string(),
        "setting {name}"
    );
    Ok(())
}

/// The engineers of `owner`: `(id, number)` in the mod's order.
async fn owned(server: &Server, owner: i64) -> R<Vec<(i64, i64)>> {
    let v = j(
        server,
        &tpl(
            "local o = {} for _, id in ipairs(mod('util').engineer_ids(@o@)) do o[#o + 1] = {id = id, n = storage.engineers[id].number} end rcon.print(helpers.table_to_json(o))",
            &[("o", &owner)],
        ),
    )
    .await?;
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            (
                e["id"].as_i64().unwrap_or(-1),
                e["n"].as_i64().unwrap_or(-1),
            )
        })
        .collect())
}

/// What an engineer was sent of a kind (`data`, or `{}`).
async fn events(server: &Server, id: i64, kind: &str) -> R<Vec<Value>> {
    let v = j(
        server,
        &tpl(
            "local o = {} for _, e in ipairs(storage.events) do if e.engineer == @id@ and e.kind == '@kind@' then o[#o + 1] = e.data or {} end end rcon.print(helpers.table_to_json(o))",
            &[("id", &id), ("kind", &kind)],
        ),
    )
    .await?;
    Ok(v.as_array().cloned().unwrap_or_default())
}

async fn chat_gen(server: &Server, id: i64) -> R<f64> {
    Ok(num(&j(
        server,
        &tpl(
            "rcon.print(storage.engineers[@id@].chat_gen or 0)",
            &[("id", &id)],
        ),
    )
    .await?))
}

fn fake(i: i64, n: &str) -> String {
    format!(
        "{{index = {i}, name = '{n}', surface = game.surfaces[1], position = {{x = 0, y = 0}}, gui = {{screen = {{}}}}}}"
    )
}

fn flags(v: &[Value]) -> Vec<Value> {
    v.to_vec()
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end ",
            "local t={} for x=-60,59 do for y=-60,59 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) rcon.print('ok')",
        ))
        .await?;
    // Anna (3) and Bob (7) own an app and an engineer each; Cy (9) and Dee (11) have no app.
    server.raw(APP, "test_pair", json!({"owner": 3})).await?;
    server
        .raw("ro-bob", "test_pair", json!({"owner": 7}))
        .await?;
    for (index, name) in [(3, "Anna"), (7, "Bob"), (9, "Cy"), (11, "Dee")] {
        raw_ok(server, "test_player", json!({"index": index, "name": name})).await?;
    }
    raw_ok(
        server,
        "test_engineer",
        json!({"owner": 3, "id": 20, "name": "Anna One"}),
    )
    .await?;
    raw_ok(
        server,
        "test_engineer",
        json!({"owner": 7, "id": 30, "name": "Bob One", "position": {"x": 20, "y": 20}}),
    )
    .await?;
    setting(server, "ai-engineer-access", json!("owner")).await?;
    setting(server, "ai-engineer-max-per-player", json!(3)).await?;

    // ---- Names: above the head for every player, on the map for its force (the owner's colour needs a real player: stubbed).
    let labels = j(
        server,
        "local W, rec = mod('where'), storage.engineers[20] local real = W.owner_player W.owner_player = function() return {color = {1, 1, 1}} end mod('engineer').decorate(rec) W.owner_player = real \
         local function seen(o) return {text = o.text, players = #(o.players or {}), forces = #(o.forces or {}), own = o.forces and o.forces[1] == rec.entity.force or false} end \
         rcon.print(helpers.table_to_json({head = seen(rec.label), map = seen(rec.marker_name)}))",
    )
    .await?;
    check_eq!(
        "roster/labels",
        labels,
        json!({"head": {"text": "Anna One", "players": 0, "forces": 0, "own": false},
            "map": {"text": "    Anna One", "players": 0, "forces": 1, "own": true}}),
        "everyone sees the name, its force sees it on the map"
    );

    // ---- Its own color (/ai color) paints the body and both names, opaque like a player's name.
    let painted = j(
        server,
        "local W, rec = mod('where'), storage.engineers[20] local real = W.owner_player W.owner_player = function() return {color = {1, 1, 1}} end \
         mod('engineer').set_color(rec, {r = 1, g = 0, b = 0, a = 0.5}) W.owner_player = real \
         local function c(o) local k = o.color return {k.r, k.g, k.b, k.a} end \
         rcon.print(helpers.table_to_json({head = c(rec.label), map = c(rec.marker_name), body = rec.entity.color.r}))",
    )
    .await?;
    check_eq!(
        "roster/color",
        painted,
        json!({"head": [1, 0, 0, 1], "map": [1, 0, 0, 1], "body": 1}),
        "the engineer's color is on its body and its names"
    );
    // (In the chat too, light enough to read; an engineer without a color talks in its owner's.)
    let talks = j(
        server,
        "local U, rec = mod('util'), storage.engineers[20] \
         local out = {red = U.chat_color(rec), none = U.chat_color({}, {r = 1, g = 0.63, b = 0.26}), black = U.chat_color({color = {0, 0, 0}})} \
         mod('gui').log(20, rec.name, 'hello') local l = storage.chat_log[20] out.window = l[#l].color \
         rcon.print(helpers.table_to_json(out))",
    )
    .await?;
    check_eq!(
        "roster/chat-color",
        talks,
        json!({"red": "1.00,0.29,0.29", "none": "1.00,0.63,0.26", "black": "0.50,0.50,0.50", "window": "1.00,0.29,0.29"}),
        "the engineer talks in its color"
    );

    // ---- The cap: three by default; a fourth is refused; lowering it deletes nobody and blocks the next.
    check_match!(
        "roster/cap",
        line0(&say(server, 3, "create \"Two\"").await?),
        "^made\\|.*#2.*Two",
        "second"
    );
    check_match!(
        "roster/cap",
        line0(&say(server, 3, "create \"Three\"").await?),
        "^made\\|.*#3.*Three",
        "third"
    );
    let fourth = say(server, 3, "create \"Four\"").await?;
    check_match!(
        "roster/cap",
        line0(&fourth),
        "^cap\\|",
        "{}",
        line0(&fourth)
    );
    check_eq!(
        "roster/cap",
        owned(server, 3)
            .await?
            .iter()
            .map(|e| e.1)
            .collect::<Vec<_>>(),
        vec![1, 2, 3],
        "numbers #1..#3"
    );
    setting(server, "ai-engineer-max-per-player", json!(2)).await?;
    check_eq!(
        "roster/cap",
        owned(server, 3).await?.len(),
        3,
        "lowering the cap deletes nobody"
    );
    check_match!(
        "roster/cap",
        line0(&say(server, 3, "create \"Again\"").await?),
        "^cap\\|",
        "and blocks the next"
    );
    // (Assigned ones aren't counted: Bob has one of his own and may be given more.)
    setting(server, "ai-engineer-max-per-player", json!(3)).await?;
    let ids: Vec<i64> = owned(server, 3).await?.iter().map(|e| e.0).collect();
    let (one, two, three) = (ids[0], ids[1], ids[2]);
    check!(
        "roster/cap",
        one == 20 && two > one && three > two,
        "ids only grow: {one} {two} {three}"
    );

    // ---- A guest without an app: nothing without an assignment (owner-only), then chat and watch, never control.
    check_eq!(
        "roster/guest",
        und(&view(server, 9).await?, "selected"),
        undefined(),
        "Cy sees nothing to select"
    );
    check_eq!(
        "roster/guest",
        view(server, 9).await?["may"][one.to_string()],
        json!(false),
        "Cy may not use Anna One"
    );
    let cy0 = say(server, 9, "hello there").await?;
    check!(
        "roster/guest",
        !error_of(&cy0).is_empty() || cy0["lines"].as_array().is_some_and(|l| !l.is_empty()),
        "refused: not Cy's engineer"
    );
    check_eq!(
        "roster/guest",
        events(server, one, "message").await?.len(),
        0,
        "nothing reached the engineer"
    );
    check_match!(
        "roster/guest",
        line0(&say(server, 9, &format!("assign {one} Dee")).await?),
        "^only-owner-assign\\|Anna",
        "a guest can't assign"
    );
    check_match!(
        "roster/guest",
        line0(&say(server, 3, &format!("assign {one} Cy")).await?),
        "^assigned\\|.*Anna One\\|Cy$",
        "Anna assigns it"
    );
    check_eq!(
        "roster/guest",
        view(server, 9).await?["usable"],
        json!([one]),
        "assigned: Cy may use it even with Owner only"
    );
    check_match!(
        "roster/guest",
        line0(&say(server, 9, &format!("select {one}")).await?),
        "^selected",
        "Cy selects it"
    );
    check_eq!(
        "roster/guest",
        und(&say(server, 9, "walk to the iron").await?, "error"),
        undefined(),
        "Cy talks to it"
    );
    let from: Vec<Value> = events(server, one, "message")
        .await?
        .iter()
        .map(|e| e["from"].clone())
        .collect();
    check_eq!(
        "roster/guest",
        from,
        vec![json!("Cy")],
        "Cy's message reached the engineer, by name"
    );
    for word in ["clear", "autopilot", "name Zed"] {
        check_match!(
            "roster/guest",
            error_of(&say(server, 9, word).await?),
            "^owner-only-do\\|Anna",
            "{word} is the owner's"
        );
    }
    for text in [
        format!("remove {one} confirm"),
        format!("unassign {one} Cy"),
        "create \"Mine\"".to_string(),
    ] {
        check!(
            "roster/guest",
            say(server, 9, &text)
                .await?
                .get("lines")
                .and_then(|l| l.get(0))
                .is_some(),
            "{text} answers"
        );
    }
    check_eq!(
        "roster/guest",
        owned(server, 3).await?.len(),
        3,
        "Cy removed and created nothing of Anna's"
    );
    check_eq!(
        "roster/guest",
        owned(server, 9).await?.len(),
        0,
        "Cy has no app: no engineer of their own"
    );
    check_eq!(
        "roster/guest",
        events(server, one, "stop").await?.len() + events(server, one, "reset").await?.len(),
        0,
        "no stop or clear reached it"
    );
    // Stop is for whoever may use it (owner's decision, 2026-12-19): the job, the queue, the goals and the autopilot end, and the owner reads who did it.
    let busy = format!("rcon.print(tostring((storage.keep_busy or {{}})[{one}] == true))");
    server
        .mod_lua(&format!(
            "storage.keep_busy = storage.keep_busy or {{}} storage.keep_busy[{one}] = true rcon.print(1)"
        ))
        .await?;
    check_eq!(
        "roster/guest",
        error_of(&say(server, 9, "stop").await?),
        "",
        "an allowed guest may stop it"
    );
    check_eq!(
        "roster/guest",
        events(server, one, "stop").await?.len(),
        1,
        "the stop reached the engineer"
    );
    check_eq!(
        "roster/guest",
        server.mod_lua(&busy).await?.trim(),
        "false",
        "its autopilot is off"
    );
    let told = server
        .mod_lua(&format!(
            "local out = 'no' for _, l in ipairs(storage.chat_log[{one}] or {{}}) do if type(l.text) == 'string' and l.text:find('Cy stopped me', 1, true) then out = 'yes' end end rcon.print(out)"
        ))
        .await?;
    check_eq!(
        "roster/guest",
        told.trim(),
        "yes",
        "the owner's chat says who stopped it"
    );
    check_eq!(
        "roster/guest",
        chat_gen(server, one).await?,
        0.0,
        "no clear"
    );

    // ---- Two viewers of one engineer: Cy and Dee both see it and speak to it; Anna reads both in its shared chat.
    say(server, 3, &format!("assign {one} Dee")).await?;
    say(server, 11, &format!("select {one}")).await?;
    let echoed = say(server, 11, "I am here too").await?;
    let echo_lines: Vec<&str> = echoed["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    check!(
        "roster/viewers",
        echo_lines
            .iter()
            .any(|l| l.starts_with("said|") && l.ends_with("|I am here too")),
        "the speaker's own message is echoed in the game chat: {echo_lines:?}"
    );
    let log = j(
        server,
        &tpl(
            "local o = {} for _, l in ipairs(storage.chat_log[@one@] or {}) do if l.by then o[#o + 1] = l.by .. ':' .. l.text end end rcon.print(helpers.table_to_json(o))",
            &[("one", &one)],
        ),
    )
    .await?;
    let lines: Vec<&str> = log
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    check!(
        "roster/viewers",
        lines.contains(&"9:walk to the iron") && lines.contains(&"11:I am here too"),
        "both viewers' lines are in its one conversation: {lines:?}"
    );
    let from: Vec<Value> = events(server, one, "message")
        .await?
        .iter()
        .map(|e| e["from"].clone())
        .collect();
    check_eq!(
        "roster/viewers",
        from,
        vec![json!("Cy"), json!("Dee")],
        "both reached it"
    );
    check_eq!(
        "roster/viewers",
        vec![
            view(server, 9).await?["selected"].clone(),
            view(server, 11).await?["selected"].clone()
        ],
        vec![json!(one), json!(one)],
        "both select it"
    );

    // ---- A guest who also hosts: Bob has an app and his own engineer, and is given Anna's second one.
    say(server, 3, &format!("assign {two} Bob")).await?;
    let bob = view(server, 7).await?;
    check_eq!(
        "roster/bob",
        bob["usable"],
        json!([30, two]),
        "his own first, then the one assigned"
    );
    check_eq!(
        "roster/bob",
        vec![bob["own"].clone(), bob["selected"].clone()],
        vec![json!(true), json!(30)],
        "own and selected"
    );
    check_match!(
        "roster/bob",
        line0(&say(server, 7, &format!("select {two}")).await?),
        "^selected-guest",
        "selecting the assigned one"
    );
    check_eq!(
        "roster/bob",
        view(server, 7).await?["own"],
        json!(false),
        "no longer his own"
    );
    say(server, 7, "from Bob to Anna's #2").await?;
    let from: Vec<Value> = events(server, two, "message")
        .await?
        .iter()
        .map(|e| e["from"].clone())
        .collect();
    check_eq!(
        "roster/bob",
        from,
        vec![json!("Bob")],
        "his message reached #2"
    );
    check_match!(
        "roster/bob",
        error_of(&say(server, 7, "stop").await?),
        "^$",
        "an allowed guest may stop the engineer he selected"
    );
    check_eq!(
        "roster/bob",
        events(server, two, "stop").await?.len(),
        1,
        "#2 was stopped"
    );
    check_eq!(
        "roster/bob",
        events(server, 30, "stop").await?.len(),
        0,
        "and did not stop his own"
    );
    check_match!(
        "roster/bob",
        line0(&say(server, 7, "select 30").await?),
        "^selected",
        "back on his own"
    );
    say(server, 7, "stop").await?;
    check_eq!(
        "roster/bob",
        events(server, 30, "stop").await?.len(),
        1,
        "back on his own, stop is his"
    );

    // ---- Revoking and the blacklist end it at the next read, send or click (an open window checks the same each time).
    check_match!(
        "roster/revoke",
        line0(&say(server, 3, &format!("unassign {one} Cy")).await?),
        "^took-back\\|.*\\|Cy",
        "Anna takes it back"
    );
    let revoked = view(server, 9).await?;
    check_eq!(
        "roster/revoke",
        revoked["may"][one.to_string()],
        json!(false),
        "Cy may not"
    );
    check_eq!(
        "roster/revoke",
        und(&revoked, "selected"),
        undefined(),
        "Cy's selection ended"
    );
    let before = events(server, one, "message").await?.len();
    let after_revoke = say(server, 9, "still there?").await?;
    check!(
        "roster/revoke",
        !error_of(&after_revoke).is_empty()
            || !say(server, 9, "x").await?["lines"]
                .as_array()
                .is_none_or(|l| l.is_empty()),
        "refused after the revoke"
    );
    check_eq!(
        "roster/revoke",
        events(server, one, "message").await?.len(),
        before,
        "nothing sent"
    );
    let stops = events(server, one, "stop").await?.len();
    say(server, 9, "stop").await?;
    check_eq!(
        "roster/revoke",
        events(server, one, "stop").await?.len(),
        stops,
        "nor may Cy stop it any more"
    );
    check_eq!(
        "roster/revoke",
        view(server, 11).await?["may"][one.to_string()],
        json!(true),
        "Dee's assignment stands"
    );
    setting(server, "ai-engineer-blacklist", json!("dee")).await?;
    let black = view(server, 11).await?;
    check_eq!(
        "roster/blacklist",
        vec![
            black["may"][one.to_string()].clone(),
            und(&black, "selected")
        ],
        vec![json!(false), undefined()],
        "the blacklist wins over an assignment"
    );
    say(server, 11, "blocked").await?;
    check_eq!(
        "roster/blacklist",
        events(server, one, "message").await?.len(),
        before,
        "and its messages go nowhere"
    );
    setting(server, "ai-engineer-blacklist", json!("")).await?;
    check_eq!(
        "roster/blacklist",
        view(server, 11).await?["may"][one.to_string()],
        json!(true),
        "assigned again by lifting the blacklist"
    );
    setting(server, "ai-engineer-access", json!("everyone")).await?;
    check_eq!(
        "roster/blacklist",
        view(server, 9).await?["may"][one.to_string()],
        json!(true),
        "the access setting still applies to everyone else"
    );
    setting(server, "ai-engineer-access", json!("owner")).await?;

    // ---- Owner-only clear, per engineer: Anna clears the one she selected; nothing else moves; a guest's clear is refused.
    say(server, 3, &format!("select {two}")).await?;
    say(server, 3, "clear").await?;
    let gens = j(
        server,
        &tpl(
            "rcon.print(helpers.table_to_json({storage.engineers[@one@].chat_gen or 0, storage.engineers[@two@].chat_gen or 0, storage.engineers[@three@].chat_gen or 0}))",
            &[("one", &one), ("two", &two), ("three", &three)],
        ),
    )
    .await?;
    check_eq!(
        "roster/clear",
        gens,
        json!([0, 1, 0]),
        "only the selected engineer's chat generation moved"
    );
    check_eq!(
        "roster/clear",
        events(server, two, "reset").await?.len(),
        1,
        "#2 was reset"
    );
    check_eq!(
        "roster/clear",
        events(server, one, "reset").await?.len(),
        0,
        "#1 wasn't"
    );
    say(server, 11, &format!("select {one}")).await?;
    check_match!(
        "roster/clear",
        error_of(&say(server, 11, "clear").await?),
        "^owner-only-do\\|Anna",
        "a guest's clear is refused"
    );

    // ---- Two owners: Bob doesn't see, remove or assign Anna's engineers except the one given him.
    check_match!(
        "roster/two-owners",
        line0(&say(server, 7, &format!("remove {three} confirm")).await?),
        "^only-owner-remove\\|Anna",
        "remove"
    );
    check_match!(
        "roster/two-owners",
        line0(&say(server, 7, &format!("assign {three} Cy")).await?),
        "^only-owner-assign\\|Anna",
        "assign"
    );
    check!(
        "roster/two-owners",
        !view(server, 7).await?["usable"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|u| *u == json!(three)),
        "not usable"
    );
    check_eq!(
        "roster/two-owners",
        owned(server, 3).await?.len(),
        3,
        "Anna still has three"
    );

    // ---- Remove: confirmed only; stops its job; what it carries (and the ingredients of queued crafts) comes back; what it
    // built stays; records, selection and grants go; its id is never given again.
    modl(
        server,
        &tpl(
            concat!(
                "local e = storage.engineers[@three@].entity e.insert{name='iron-plate', count=20} e.insert{name='copper-plate', count=7} ",
                "game.surfaces[1].create_entity{name='wooden-chest', position={30, 30}, force='player'} ",
                "storage.goals[@three@] = {next = 2, list = {{id = 'g1', item = 'iron-gear-wheel'}}} storage.tasks[@three@] = {list = {}} ",
                "local U = mod('util') U.emit(@three@, 'reminder', {note = 'x'}) rcon.print('ok')",
            ),
            &[("three", &three)],
        ),
    )
    .await?;
    let total = num(&j(
        server,
        &tpl(
            "rcon.print(storage.engineers[@three@].entity.get_item_count('iron-plate'))",
            &[("three", &three)],
        ),
    )
    .await?);
    modl(
        server,
        &tpl("local e = storage.engineers[@three@].entity e.begin_crafting{recipe = 'iron-gear-wheel', count = 5} rcon.print(e.crafting_queue_size)", &[("three", &three)]),
    )
    .await?;
    say(server, 3, &format!("select {three}")).await?;
    let unconfirmed = say(server, 3, &format!("remove {three}")).await?;
    check_match!(
        "roster/remove",
        line0(&unconfirmed),
        "^remove-confirm",
        "asks first"
    );
    check_eq!(
        "roster/remove",
        owned(server, 3).await?.len(),
        3,
        "not removed without the word"
    );
    say(server, 3, &format!("assign {three} Cy")).await?;
    check_match!(
        "roster/remove",
        line0(&say(server, 3, &format!("remove {three} confirm")).await?),
        "^removed(-dropped)?\\|Anna · #3 · Three",
        "removed"
    );
    let gone = j(
        server,
        &tpl(
            concat!(
                "local on = 0 local copper = 0 for _, g in pairs(game.surfaces[1].find_entities_filtered{name = 'item-on-ground'}) do if g.stack.name == 'iron-plate' then on = on + g.stack.count elseif g.stack.name == 'copper-plate' then copper = copper + g.stack.count end end ",
                "local ev = 0 for _, e in ipairs(storage.events) do if e.engineer == @three@ then ev = ev + 1 end end ",
                "rcon.print(helpers.table_to_json({rec = storage.engineers[@three@] ~= nil, goals = storage.goals[@three@] ~= nil, tasks = storage.tasks[@three@] ~= nil, ev = ev, grant = (storage.grants or {})[@three@] ~= nil, chest = #game.surfaces[1].find_entities_filtered{name = 'wooden-chest'}, ",
                "iron = on, copper = copper, chars = #game.surfaces[1].find_entities_filtered{type = 'character'}, sel = (storage.selected or {})[3]}))",
            ),
            &[("three", &three)],
        ),
    )
    .await?;
    check_eq!(
        "roster/remove",
        vec![
            gone["rec"].clone(),
            gone["goals"].clone(),
            gone["tasks"].clone(),
            gone["ev"].clone(),
            gone["grant"].clone()
        ],
        vec![
            json!(false),
            json!(false),
            json!(false),
            json!(0),
            json!(false)
        ],
        "its records are gone"
    );
    check_eq!(
        "roster/remove",
        gone["chest"],
        json!(1),
        "what was built stays"
    );
    check!(
        "roster/remove",
        num(&gone["iron"]) >= total,
        "the carried plates and the queued craft's ingredients ({total}) are on the ground: {}",
        gone["iron"]
    );
    check_eq!("roster/remove", gone["copper"], json!(7), "the copper too");
    check!(
        "roster/remove",
        gone["sel"] != json!(three),
        "selection moved off it"
    );
    check_eq!(
        "roster/remove",
        gone["chars"],
        json!(3),
        "its body is gone (Anna's two, Bob's one)"
    );
    // ---- Delete-last and recreate: the number is made again, the id is new.
    check_match!(
        "roster/remove",
        line0(&say(server, 3, "create \"Again\"").await?),
        "^made\\|.*#3",
        "recreated as #3"
    );
    let again = *owned(server, 3).await?.last().expect("an engineer");
    check_eq!(
        "roster/remove",
        (again.1, again.0 > three),
        (3, true),
        "number #3 again, a new id"
    );
    // A removed #2 is not made again as a second #3: the smallest free number.
    say(server, 3, &format!("remove {two} confirm")).await?;
    say(server, 3, "create \"Mid\"").await?;
    let mut numbers: Vec<i64> = owned(server, 3).await?.iter().map(|e| e.1).collect();
    numbers.sort();
    check_eq!(
        "roster/remove",
        numbers,
        vec![1, 2, 3],
        "numbers stay one each"
    );
    // The same handlers the window's buttons call: remove is armed by a first click, done by the second.
    say(server, 3, &format!("select {one}")).await?;
    check_match!(
        "roster/window",
        gui(server, 3, "remove", None, Some(one)).await?,
        "^click-again",
        "armed"
    );
    check_eq!(
        "roster/window",
        owned(server, 3).await?.len(),
        3,
        "not yet removed"
    );
    check_match!(
        "roster/window",
        gui(server, 3, "remove", None, Some(one)).await?,
        "^removed",
        "removed"
    );
    check_eq!("roster/window", owned(server, 3).await?.len(), 2, "removed");
    check_match!(
        "roster/window",
        gui(server, 3, "create", Some(json!("Window made")), None).await?,
        "^made",
        "made from the window"
    );
    let listing = say(server, 3, "list").await?["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    check_match!(
        "roster/window",
        listing,
        "list-row\\|[> ]\\|\\d+\\|Anna · #\\d+ · ",
        "the list"
    );

    // ---- Review round 3 -----------------------------------------------------------------------------------------------------
    // (Room under the cap first: the last one the window made goes.)
    let last = owned(server, 3).await?.last().expect("an engineer").0;
    say(server, 3, &format!("remove {last} confirm")).await?;
    say(server, 3, "create \"Zed\"").await?;
    let zed = owned(server, 3).await?.last().expect("an engineer").0;
    let first = owned(server, 3).await?[0].0;
    let anna = fake(3, "Anna");

    // H1: filming follows the selected engineer; removing a filmed one lets its viewers go (cameras and timelapses).
    let film = |who: &str| format!("rcon.print(mod('director').film_engineer({who}))");
    check_eq!(
        "roster/film",
        j(server, &film(&anna)).await?,
        json!(zed),
        "Anna selected Zed (just made): she films it"
    );
    say(server, 3, &format!("select {first}")).await?;
    check_eq!(
        "roster/film",
        j(server, &film(&anna)).await?,
        json!(first),
        "and the one she selects after"
    );
    say(server, 3, &format!("select {zed}")).await?;
    // (One call: the director's own tick drops a camera whose player doesn't exist.)
    let filmed = j(
        server,
        &tpl(
            concat!(
                "local D = mod('director') storage.cams = storage.cams or {} storage.timelapses = storage.timelapses or {} ",
                "storage.cams[9] = {engineer = @zed@, x = 0, y = 0} storage.cams[3] = {engineer = @first@, x = 0, y = 0} ",
                "storage.timelapses[11] = {engineer = @zed@, follows = 0, wides = 0, folder = 'f', next = 1e9, interval = 60} storage.timelapses[3] = {engineer = @first@, follows = 0, wides = 0, folder = 'f', next = 1e9, interval = 60} ",
                "D.engineer_removed(@zed@) rcon.print(helpers.table_to_json({cam = storage.cams[9] ~= nil, tl = storage.timelapses[11] ~= nil, other_cam = storage.cams[3] ~= nil, other_tl = storage.timelapses[3] ~= nil}))",
            ),
            &[("zed", &zed), ("first", &first)],
        ),
    )
    .await?;
    check_eq!(
        "roster/film",
        filmed,
        json!({"cam": false, "tl": false, "other_cam": true, "other_tl": true}),
        "its viewers are let go, others' cameras stay"
    );

    // H2: its reservations are not believed after it goes (layout index and revisions), its paused drills restart even when it is dead.
    modl(
        server,
        &tpl(
            concat!(
                "local G = mod('goals') storage.layout_index = {nauvis = {stale = true}} storage.rev_before = G.layout_rev('nauvis') ",
                "local d = game.surfaces[1].create_entity{name = 'burner-mining-drill', position = {40, 40}, force = 'player'} d.disabled_by_script = true ",
                "storage.engineers[@zed@].pollution_control = {paused = {[1] = d}} storage.engineers[@zed@].entity.die() rcon.print('ok')",
            ),
            &[("zed", &zed)],
        ),
    )
    .await?;
    check_match!(
        "roster/dead-removal",
        line0(&say(server, 3, &format!("remove {zed} confirm")).await?),
        "^removed",
        "a dead engineer is removed too"
    );
    let after = j(
        server,
        concat!(
            "local G = mod('goals') local d = game.surfaces[1].find_entities_filtered{name = 'burner-mining-drill'}[1] ",
            "rcon.print(helpers.table_to_json({index = storage.layout_index == nil, rev = G.layout_rev('nauvis') > storage.rev_before, drill = d.disabled_by_script}))",
        ),
    )
    .await?;
    check_eq!(
        "roster/dead-removal",
        after,
        json!({"index": true, "rev": true, "drill": false}),
        "layout index dropped, revisions moved, drill restarted though the body was dead"
    );

    // H3: a removed player's engineers go through the same cleanup, in order; their grants and selection too; viewers' windows refresh.
    say(server, 3, &format!("assign {first} Bob")).await?;
    say(server, 7, &format!("select {first}")).await?;
    check_eq!(
        "roster/player-removed",
        server
            .raw(APP, "test_player_removed", json!({"index": 7}))
            .await?["ok"],
        json!(true),
        "Bob is removed"
    );
    let gone7 = j(
        server,
        &tpl(
            "rcon.print(helpers.table_to_json({eng = storage.engineers[30] ~= nil, sel = (storage.selected or {})[7] ~= nil, grant = ((storage.grants or {})[@first@] or {})[7] ~= nil, grants_two = ((storage.grants or {})[@two@] or {})[7] ~= nil, app = mod('util').owns_app(7)}))",
            &[("first", &first), ("two", &two)],
        ),
    )
    .await?;
    check_eq!(
        "roster/player-removed",
        gone7,
        json!({"eng": false, "sel": false, "grant": false, "grants_two": false, "app": false}),
        "Bob's engineer, selection, grants and app are gone"
    );
    check!(
        "roster/player-removed",
        !owned(server, 3).await?.is_empty(),
        "Anna's engineers stay"
    );

    // H4: a window sends for the engineer it displays, never redirected; one the player may not use gets nothing.
    say(server, 3, &format!("assign {first} Bob")).await?;
    let sent = async |id: i64| events(server, id, "message").await.map(|e| e.len());
    let (n1, n2) = (sent(first).await?, sent(zed).await?);
    server
        .raw(APP, "test_player", json!({"index": 7, "name": "Bob"}))
        .await?;
    let stale = server
        .raw(
            APP,
            "test_say",
            json!({"as": 9, "text": "from a stale window", "window": first}),
        )
        .await?;
    check_match!(
        "roster/window-send",
        error_of(&stale),
        "^stale-window",
        "Cy (revoked) sending from a window that still shows it"
    );
    check_eq!(
        "roster/window-send",
        (sent(first).await?, sent(zed).await?),
        (n1, n2),
        "nothing sent, nothing redirected to anyone else"
    );
    let ok = server
        .raw(
            APP,
            "test_say",
            json!({"as": 3, "text": "from the displayed one", "window": first}),
        )
        .await?;
    check_eq!(
        "roster/window-send",
        und(&ok, "error"),
        undefined(),
        "Anna's window works"
    );
    check_eq!(
        "roster/window-send",
        sent(first).await?,
        n1 + 1,
        "Anna's window for Anna One reaches Anna One, whatever else she had selected"
    );

    // M5: every control and confirmation is bound to the engineer the window displays.
    let (a, b) = (first, owned(server, 3).await?[1].0);
    check_match!(
        "roster/bound-controls",
        gui(server, 3, "remove", None, Some(a)).await?,
        "^click-again",
        "armed on A"
    );
    check_match!(
        "roster/bound-controls",
        gui(server, 3, "remove", None, Some(b)).await?,
        "^click-again",
        "the second click on another engineer only arms that one"
    );
    check_eq!(
        "roster/bound-controls",
        owned(server, 3).await?.len(),
        2,
        "nothing removed"
    );
    check_match!(
        "roster/bound-controls",
        gui(server, 9, "remove", None, Some(a)).await?,
        "^only-owner-remove\\|Anna",
        "a guest's click on it"
    );
    check_match!(
        "roster/bound-controls",
        gui(server, 9, "assign", Some(json!("Dee")), Some(a)).await?,
        "^only-owner-assign",
        "a guest's assign"
    );
    let (c0a, c0b) = (chat_gen(server, a).await?, chat_gen(server, b).await?);
    let confirm = j(
        server,
        &tpl(
            "local g = mod('gui') local p = @p@ rcon.print(helpers.table_to_json({g.confirm_clear(p, @a@), g.confirm_clear(p, @b@), g.confirm_clear(p, @b@)}))",
            &[("p", &anna), ("a", &a), ("b", &b)],
        ),
    )
    .await?;
    check_eq!(
        "roster/bound-controls",
        confirm,
        json!([false, false, true]),
        "armed on A, clicked on B: only arms B; the second B click confirms"
    );
    modl(
        server,
        &tpl(
            "mod('bridge').clear(@cy@, @a@) rcon.print('ok')",
            &[("cy", &fake(9, "Cy")), ("a", &a)],
        ),
    )
    .await?;
    check_eq!(
        "roster/bound-controls",
        chat_gen(server, a).await?,
        c0a,
        "a guest's clear on it does nothing (owner rechecked right before the change)"
    );
    modl(
        server,
        &tpl(
            "mod('bridge').clear(@anna@, @b@) rcon.print('ok')",
            &[("anna", &anna), ("b", &b)],
        ),
    )
    .await?;
    check_eq!(
        "roster/bound-controls",
        (chat_gen(server, a).await?, chat_gen(server, b).await?),
        (c0a, c0b + 1.0),
        "the owner's clears exactly the one named"
    );

    // M6: what an engineer carries is handed back with the native stack transfer (stateful items keep their state); a spill that fails
    // keeps the engineer and everything in it; the real spill is verified.
    modl(
        server,
        &tpl(
            concat!(
                "local R = mod('roster') R._dest = R._dest or R.destination R._spill = R._spill or R.spill ",
                "local chest = game.surfaces[1].create_entity{name = 'steel-chest', position = {-40, -40}, force = 'player'} R.destination = function() return chest.get_inventory(defines.inventory.chest) end ",
                "local e = storage.engineers[@b@].entity local arm = e.get_inventory(defines.inventory.character_armor)[1] arm.set_stack{name = 'modular-armor'} arm.grid.put{name = 'solar-panel-equipment'} ",
                "e.insert{name = 'repair-pack', count = 1} for i = 1, #e.get_inventory(defines.inventory.character_main) do local s = e.get_inventory(defines.inventory.character_main)[i] if s.valid_for_read and s.name == 'repair-pack' then s.durability = 5 end end ",
                "e.insert{name = 'iron-plate', count = 33} rcon.print('ok')",
            ),
            &[("b", &b)],
        ),
    )
    .await?;
    say(server, 3, &format!("select {b}")).await?;
    say(server, 3, &format!("remove {b} confirm")).await?;
    let stored = j(
        server,
        concat!(
            "local inv = game.surfaces[1].find_entities_filtered{name = 'steel-chest'}[1].get_inventory(defines.inventory.chest) local o = {plates = inv.get_item_count('iron-plate'), grid = 0, dur = false} ",
            "local arm = inv.find_item_stack('modular-armor') if arm and arm.grid then for _ in pairs(arm.grid.equipment) do o.grid = o.grid + 1 end end ",
            "for i = 1, #inv do local s = inv[i] if s.valid_for_read and s.name == 'repair-pack' and s.durability == 5 then o.dur = true end end rcon.print(helpers.table_to_json(o))",
        ),
    )
    .await?;
    check_eq!(
        "roster/hand-back",
        flags(&[
            json!(num(&stored["plates"]) >= 33.0),
            stored["grid"].clone(),
            stored["dur"].clone()
        ]),
        vec![json!(true), json!(1), json!(true)],
        "armor keeps its grid, the pack its durability, the plates come back: {stored}"
    );
    check_eq!(
        "roster/hand-back",
        owned(server, 3).await?.len(),
        1,
        "removed"
    );
    // A spill that fails (no owner to hand back to; nothing can be put down): nothing is lost and the engineer stays.
    say(server, 3, "create \"Keep\"").await?;
    let keep = owned(server, 3).await?.last().expect("an engineer").0;
    modl(
        server,
        &tpl(
            "local R = mod('roster') R.destination = function() return nil end R.spill = function() return false end storage.engineers[@keep@].entity.insert{name = 'coal', count = 11} rcon.print('ok')",
            &[("keep", &keep)],
        ),
    )
    .await?;
    let coal = async || {
        j(server, &tpl("rcon.print(storage.engineers[@keep@] and storage.engineers[@keep@].entity.get_item_count('coal') or -1)", &[("keep", &keep)])).await
    };
    check_match!(
        "roster/failed-spill",
        line0(&say(server, 3, &format!("remove {keep} confirm")).await?),
        "^remove-failed\\|.*\\|\\d+",
        "told why"
    );
    check_eq!(
        "roster/failed-spill",
        coal().await?,
        json!(11),
        "the engineer and its coal are still there"
    );
    check_eq!(
        "roster/failed-spill",
        j(
            server,
            &tpl(
                "rcon.print(tostring(storage.engineers[@keep@] ~= nil and storage.goals ~= nil))",
                &[("keep", &keep)]
            )
        )
        .await?,
        json!(true),
        "still recorded"
    );
    // The real spill, verified: it puts the stack on the ground.
    modl(
        server,
        "local R = mod('roster') R.spill = R._spill rcon.print('ok')",
    )
    .await?;
    check_match!(
        "roster/failed-spill",
        line0(&say(server, 3, &format!("remove {keep} confirm")).await?),
        "^removed-dropped\\|.*\\|0\\|\\d+$",
        "dropped"
    );
    check_eq!(
        "roster/failed-spill",
        j(server, "local n = 0 for _, g in pairs(game.surfaces[1].find_entities_filtered{name = 'item-on-ground'}) do if g.stack.name == 'coal' then n = n + g.stack.count end end rcon.print(n)").await?,
        json!(11),
        "all of it is on the ground"
    );
    modl(
        server,
        "local R = mod('roster') R.destination = R._dest rcon.print('ok')",
    )
    .await?;

    // Final review: a deleted player's engineer whose things can be put nowhere is emptied into a chest, never cleared; if even that
    // fails it stays whole.
    raw_ok(
        server,
        "test_engineer",
        json!({"owner": 15, "id": 90, "name": "Rescue", "position": {"x": -20, "y": 30}}),
    )
    .await?;
    let give = "local e = storage.engineers[90].entity local arm = e.get_inventory(defines.inventory.character_armor)[1] arm.set_stack{name = 'modular-armor'} arm.grid.put{name = 'solar-panel-equipment'} e.insert{name = 'iron-plate', count = 77}";
    modl(
        server,
        &format!(
            "local R = mod('roster') R._dest = R._dest or R.destination R._spill = R._spill or R.spill R._rescue = R._rescue or R.rescue_chest {give} \
             R.destination = function() return nil end R.spill = function() return false end R.rescue_chest = function() return nil end \
             storage.engineers[90].entity.get_inventory(defines.inventory.character_main) rcon.print('ok')"
        ),
    )
    .await?;
    let plates = async || {
        j(server, "rcon.print(storage.engineers[90] and storage.engineers[90].entity.get_item_count('iron-plate') or -1)").await
    };
    raw_ok(server, "test_player_removed", json!({"index": 15})).await?;
    check_eq!(
        "roster/rescue",
        plates().await?,
        json!(77),
        "no chest could be made: the engineer stays with everything (nothing cleared)"
    );
    modl(
        server,
        "local R = mod('roster') R.rescue_chest = R._rescue rcon.print('ok')",
    )
    .await?;
    raw_ok(server, "test_player_removed", json!({"index": 15})).await?;
    let rescued = j(
        server,
        concat!(
            "local o = {gone = storage.engineers[90] == nil, plates = 0, grid = 0} for _, c in pairs(game.surfaces[1].find_entities_filtered{name = 'steel-chest', position = {-20, 30}, radius = 14}) do local inv = c.get_inventory(defines.inventory.chest) o.plates = o.plates + inv.get_item_count('iron-plate') local a = inv.find_item_stack('modular-armor') if a and a.grid then for _ in pairs(a.grid.equipment) do o.grid = o.grid + 1 end end end rcon.print(helpers.table_to_json(o))",
        ),
    )
    .await?;
    check_eq!(
        "roster/rescue",
        flags(&[
            rescued["gone"].clone(),
            json!(num(&rescued["plates"]) >= 77.0),
            rescued["grid"].clone()
        ]),
        vec![json!(true), json!(true), json!(1)],
        "emptied into a chest, state kept: {rescued}"
    );
    modl(
        server,
        "local R = mod('roster') R.destination = R._dest R.spill = R._spill rcon.print('ok')",
    )
    .await?;

    say(server, 3, "create \"Fresh\"").await?;
    pairing_rules(server).await?;
    super::roster_follow::run(server).await?;
    let _ = PRELUDE;
    println!("Roster test passed.");
    Ok(())
}

/// The code `/ai-pair [code]` of a made-up player would take, or why not (`test_pair_code`: the selection rule and the wrong-code limit).
async fn pair_code(
    server: &Server,
    who: i64,
    admin: bool,
    others: i64,
    code: Option<&str>,
) -> R<Value> {
    raw_ok(
        server,
        "test_pair_code",
        json!({"as": who, "admin": admin, "others": others, "code": code}),
    )
    .await
}

/// Who may take or let go of an app (0.2.79: a friend typing `/ai-pair` took the host's waiting app and its models):
/// no code only for an admin alone in the game with one app waiting, wrong codes are limited, `/ai-unpair` (own app; an admin names
/// another player) and the app's own `unpair` op release only what they name, the engineers stay with their owners.
async fn pairing_rules(server: &Server) -> R<()> {
    for (index, name) in [
        (21, "Eve"),
        (22, "Fay"),
        (23, "Gus"),
        (24, "Hal"),
        (25, "Ivy"),
        (26, "Jon"),
    ] {
        raw_ok(server, "test_player", json!({"index": index, "name": name})).await?;
    }
    // -- No code: the host alone with one app waiting; never with another player around, never for a non-admin.
    check_match!(
        "pairing/no-code",
        error_of(&pair_code(server, 24, true, 0, None).await?),
        "pair-none-waiting",
        "no app waiting"
    );
    server.game("pu-wait").pair("424242").await?;
    check_eq!(
        "pairing/no-code",
        pair_code(server, 24, true, 0, None).await?["code"],
        json!("424242"),
        "an admin alone takes the one waiting app"
    );
    check_match!(
        "pairing/no-code",
        error_of(&pair_code(server, 24, true, 1, None).await?),
        "pair-need-code",
        "another player is connected"
    );
    check_match!(
        "pairing/no-code",
        error_of(&pair_code(server, 23, false, 0, None).await?),
        "pair-need-code",
        "not an admin"
    );
    server.game("pu-wait2").pair("424243").await?;
    check_match!(
        "pairing/no-code",
        error_of(&pair_code(server, 24, true, 0, None).await?),
        "pair-need-code",
        "two apps waiting: whose is which isn't known"
    );
    check_eq!(
        "pairing/no-code",
        pair_code(server, 23, false, 1, Some("424243")).await?["code"],
        json!("424243"),
        "the code still pairs anyone"
    );
    // A new code of an app replaces its older one; wrong codes are limited per player, a right one clears the count.
    server.game("pu-wait2").pair("424244").await?;
    check_match!(
        "pairing/code",
        error_of(&pair_code(server, 23, false, 0, Some("424243")).await?),
        "pair-invalid",
        "the replaced code is gone"
    );
    for _ in 0..3 {
        pair_code(server, 25, false, 1, Some("000001")).await?;
    }
    check_eq!(
        "pairing/limit",
        pair_code(server, 25, false, 1, Some("424244")).await?["code"],
        json!("424244"),
        "a right code under the limit"
    );
    for _ in 0..5 {
        check_match!(
            "pairing/limit",
            error_of(&pair_code(server, 25, false, 1, Some("000002")).await?),
            "pair-invalid",
            "wrong"
        );
    }
    check_match!(
        "pairing/limit",
        error_of(&pair_code(server, 25, false, 1, Some("424244")).await?),
        "pair-locked",
        "five wrong codes lock the player"
    );
    check_eq!(
        "pairing/limit",
        pair_code(server, 26, false, 1, Some("424244")).await?["code"],
        json!("424244"),
        "another player isn't locked"
    );

    // -- Letting go: Eve and Fay have an app and an engineer each.
    for (app, owner, id) in [("pu-eve", 21, 41), ("pu-fay", 22, 42)] {
        server
            .raw(app, "test_pair", json!({"owner": owner}))
            .await?;
        raw_ok(server, "test_engineer", json!({"owner": owner, "id": id})).await?;
    }
    let paired = async |app: &str| -> R<bool> {
        Ok(server.game(app).hello().await?["paired"] == json!(true))
    };
    let unpair = async |who: i64, admin: bool, name: Option<&str>| -> R<Value> {
        raw_ok(
            server,
            "test_unpair",
            json!({"as": who, "admin": admin, "name": name}),
        )
        .await
    };
    check_match!(
        "pairing/unpair",
        error_of(&unpair(23, false, Some("Fay")).await?),
        "unpair-admin-only",
        "a player can't let go of another's app"
    );
    check_match!(
        "pairing/unpair",
        error_of(&unpair(23, true, Some("Nobody")).await?),
        "unpair-unknown",
        "unknown player"
    );
    check_match!(
        "pairing/unpair",
        error_of(&unpair(23, false, None).await?),
        "unpair-none",
        "Gus has none"
    );
    check!(
        "pairing/unpair",
        paired("pu-fay").await? && paired("pu-eve").await?,
        "nothing was released by the refusals"
    );
    check_eq!(
        "pairing/unpair",
        error_of(&unpair(21, false, None).await?),
        "",
        "the owner lets go of their own app"
    );
    check!(
        "pairing/unpair",
        !paired("pu-eve").await? && paired("pu-fay").await?,
        "only Eve's app was released"
    );
    check_match!(
        "pairing/unpair",
        error_of(&unpair(21, false, None).await?),
        "unpair-none",
        "nothing left to let go"
    );
    check_eq!(
        "pairing/unpair",
        error_of(&unpair(24, true, Some("Fay")).await?),
        "",
        "an admin names another player"
    );
    check!(
        "pairing/unpair",
        !paired("pu-fay").await?,
        "Fay's app was released"
    );
    check_eq!(
        "pairing/unpair",
        (
            owned(server, 21).await?.len(),
            owned(server, 22).await?.len()
        ),
        (1, 1),
        "the engineers stay with their owners"
    );

    // -- The app's own op releases its own pairing only (and its waiting code), whoever sits at its PC.
    server
        .raw("pu-eve", "test_pair", json!({"owner": 21}))
        .await?;
    server
        .raw("pu-fay", "test_pair", json!({"owner": 22}))
        .await?;
    server.game("pu-eve").pair("515151").await?;
    let eve = server.game("pu-eve");
    eve.call("unpair", json!({})).await?;
    check!(
        "pairing/op",
        !paired("pu-eve").await? && paired("pu-fay").await?,
        "the op released only the app that sent it"
    );
    let lingering = server
        .mod_lua("rcon.print(tostring(storage.pairing['515151'] ~= nil))")
        .await?;
    check_eq!(
        "pairing/op",
        lingering.trim(),
        "false",
        "its waiting code went with it"
    );
    check_match!(
        "pairing/op",
        eve.refused("unpair", json!({})).await.unwrap_or_default(),
        "Not paired|Stale",
        "an app that isn't paired is refused"
    );
    check_eq!(
        "pairing/op",
        (
            owned(server, 21).await?.len(),
            owned(server, 22).await?.len()
        ),
        (1, 1),
        "the engineers stay"
    );

    // -- Paired again to another player: each player keeps their engineers; the app drives the new owner's.
    server
        .raw("pu-eve", "test_pair", json!({"owner": 23}))
        .await?;
    raw_ok(server, "test_engineer", json!({"owner": 23, "id": 43})).await?;
    let roster = server.game("pu-eve").roster().await?;
    check_eq!(
        "pairing/again",
        roster["owner_index"].clone(),
        json!(23),
        "the app belongs to Gus now"
    );
    check_eq!(
        "pairing/again",
        roster["engineers"].as_array().map(|a| a.len()),
        Some(1),
        "and sees only Gus's engineer"
    );
    check!(
        "pairing/again",
        owned(server, 21).await?.len() == 1
            && owned(server, 22).await?.len() == 1
            && owned(server, 23).await?.len() == 1,
        "each player keeps their own engineer"
    );
    Ok(())
}
