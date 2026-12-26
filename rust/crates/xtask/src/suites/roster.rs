//! Roster management: the per-player cap, creating and removing
//! engineers (what they carry comes back, queued craft ingredients included), assignments by (engineer, player) with the access
//! policy, owner-only stop / clear / management, two viewers of one engineer. The window can't be opened headless: its create /
//! remove / assign / select controls and /ai's commands are the same handlers (roster.command, roster.gui_action), exercised here
//! through test ops.
use super::util::{PRELUDE, listy, modj, modl, num, tpl, und, undefined};
use crate::case::filter;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

mod access;
mod cheats;
mod gone;
mod ownership;
mod window;

mod pairing;
mod stripped;
use pairing::pairing_rules;

const APP: &str = "ro-app";

/// The scenes `CASE` runs alone.
pub(super) const SCENES: [&str; 3] = ["gone", "cheats", "pairing"];

pub async fn run() -> R<()> {
    with_session("roster", async |s: &Session| {
        s.server(StartOptions::port(ports::ROSTER), body).await?;
        let mut pack = StartOptions::port(ports::ROSTER_STRIPPED);
        pack.fixture_mods = vec![stripped::fixture()];
        s.server(pack, stripped::run).await
    })
    .await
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
    let asked = filter("CASE", &SCENES)?;
    if SCENES.iter().any(|s| asked.names(s)) {
        if asked.names("cheats") {
            cheats::per_engineer(server).await?;
        }
        if asked.names("pairing") {
            pairing::standing_code(server).await?;
        }
        if asked.names("gone") {
            gone::gone(server).await?;
        }
        return Ok(());
    }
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

    let (one, two, three) = access::access(server).await?;
    ownership::ownership(server, one, two, three).await?;
    window::window(server, two).await?;
    cheats::per_engineer(server).await?;
    pairing::standing_code(server).await?;
    gone::gone(server).await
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
