//! A model per engineer (former scripts/test-models.ts; docs/plans/multi-engineer.md step 7, protocol 8): each engineer has its own model
//! (`rec.model`), the app has a default (what new engineers start with); `/ai model` addresses the selected own engineer, `default`
//! and `all` the other scopes; the window's list acts on the engineer it displays; requests and acknowledgements go by engineer id;
//! only an engineer's owner may change it; a new engineer copies the default.
use super::util::{und, undefined};
use crate::game::Game;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_server("models", StartOptions::port(ports::MODELS), body).await
}

/// A call that must be accepted (`ok: true`): the response.
async fn raw_ok(server: &Server, app: &str, op: &str, payload: Value) -> R<Value> {
    let r = server.raw(app, op, payload).await?;
    check!("models/raw", r["ok"] == json!(true), "{op}: {r}");
    Ok(r)
}

/// What player `who` was told by typing `text`.
async fn say(server: &Server, who: i64, text: &str) -> R<Value> {
    raw_ok(server, "mo-a", "test_say", json!({"as": who, "text": text})).await
}

/// `/ai model <name>` typed by player `who` (`extra`: the window's exact pick): what they were told.
async fn model(server: &Server, who: i64, name: Option<&str>, extra: Value) -> R<String> {
    let mut p = json!({"as": who});
    if let Some(n) = name {
        p["name"] = json!(n);
    }
    for (k, v) in extra.as_object().into_iter().flatten() {
        p[k] = v.clone();
    }
    Ok(raw_ok(server, "mo-a", "test_model", p).await?["answer"]
        .as_str()
        .unwrap_or("")
        .to_string())
}

fn entry(name: &str, provider: &str, model: &str) -> Value {
    json!({"name": name, "label": format!("{provider} {model}"), "provider": provider, "provider_label": provider, "model": model, "model_label": model})
}

async fn eng(g: &Game, i: usize) -> R<Value> {
    Ok(g.roster().await?["engineers"][i].clone())
}

fn name_of(v: &Value) -> Value {
    v["model_request"]["name"].clone()
}

async fn body(server: &Server) -> R<()> {
    let a = server.game("mo-a");
    let b = server.game("mo-b");
    let catalog = json!([
        entry("m1", "prov-a", "one"),
        entry("m2", "prov-a", "two"),
        entry("m3", "prov-b", "three")
    ]);
    server.lua("rcon.print(1)").await?;
    server
        .lua("local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end rcon.print('ok')")
        .await?;
    raw_ok(server, "mo-a", "test_pair", json!({"owner": 3})).await?;
    raw_ok(server, "mo-b", "test_pair", json!({"owner": 7})).await?;
    for (index, name) in [(3, "Anna"), (7, "Bob"), (11, "Dee")] {
        raw_ok(
            server,
            "mo-a",
            "test_player",
            json!({"index": index, "name": name}),
        )
        .await?;
    }
    raw_ok(
        server,
        "mo-a",
        "test_engineer",
        json!({"owner": 3, "id": 20, "name": "A1"}),
    )
    .await?;
    raw_ok(
        server,
        "mo-a",
        "test_engineer",
        json!({"owner": 3, "id": 21, "name": "A2", "position": {"x": 10, "y": 0}}),
    )
    .await?;
    raw_ok(
        server,
        "mo-b",
        "test_engineer",
        json!({"owner": 7, "id": 30, "name": "B1", "position": {"x": 20, "y": 0}}),
    )
    .await?;
    check_eq!(
        "models/setup",
        server
            .mod_lua("settings.global['ai-engineer-access'] = {value = 'owner'} rcon.print('ok')")
            .await?
            .trim(),
        "ok",
        "access setting"
    );

    // Protocol 8: the mod says so and refuses a 7.
    let hello = a.hello().await?;
    check_eq!(
        "models/protocol",
        hello["protocol"],
        json!(8),
        "the mod's protocol"
    );
    let p7 = a
        .raw_call(
            "roster",
            json!({"protocol": 7, "pairing": hello["pairing"], "session": hello["session"]}),
        )
        .await?;
    check_match!(
        "models/protocol",
        p7["error"].as_str().unwrap_or(""),
        "^Protocol mismatch",
        "a protocol 7 app is refused"
    );

    // Before the app published anything: nothing to choose from; engineers have no model of their own (migration: they follow the default).
    check_match!(
        "models/before-publish",
        model(server, 3, Some("m2"), json!({})).await?,
        "hasn't sent its list of models",
        "nothing to choose from"
    );
    a.models(json!({"catalog": catalog, "default": "m1"}))
        .await?;
    b.models(json!({"catalog": [entry("x1", "prov-x", "one"), entry("x2", "prov-x", "two")], "default": "x1"})).await?;
    let roster = a.roster().await?;
    check_eq!(
        "models/default",
        roster["default_model"],
        json!("m1"),
        "the published default"
    );
    let rows: Vec<Value> = roster["engineers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| json!([e["id"], und(e, "model_active"), und(e, "model_request")]))
        .collect();
    check_eq!(
        "models/follow-default",
        rows,
        vec![
            json!([20, undefined(), undefined()]),
            json!([21, undefined(), undefined()])
        ],
        "no own model: the default's"
    );
    check_match!(
        "models/list-marks-default",
        model(server, 3, None, json!({})).await?,
        " one: one \\(active\\)",
        "the list marks the default as the engineer's"
    );

    // `/ai model <name>`: the selected own engineer (the first until another is selected); never the default or the other one.
    check_match!(
        "models/own",
        model(server, 3, Some("m2"), json!({})).await?,
        "(?i)A1: switching to prov-a two",
        "the first engineer"
    );
    let (e20, e21) = (eng(&a, 0).await?, eng(&a, 1).await?);
    check_eq!(
        "models/own",
        e20["model_request"]["name"],
        json!("m2"),
        "its request"
    );
    check_eq!(
        "models/own",
        und(&e21, "model_request"),
        undefined(),
        "the other engineer is untouched"
    );
    check_eq!(
        "models/own",
        und(&a.roster().await?, "default_request"),
        undefined(),
        "and so is the default"
    );
    check_match!(
        "models/own",
        model(server, 3, Some("m2"), json!({})).await?,
        "(?i)A1: switching",
        "the same choice again is still a request while it is pending"
    );
    check_eq!(
        "models/select",
        say(server, 3, "select 21").await?["lines"][0],
        json!("selected|Anna · #2 · A2"),
        "selecting #2"
    );
    check_match!(
        "models/own",
        model(server, 3, Some("prov-b three"), json!({})).await?,
        "(?i)A2: switching to prov-b three",
        "the second engineer"
    );
    let (e20, e21) = (eng(&a, 0).await?, eng(&a, 1).await?);
    check_eq!(
        "models/own",
        vec![name_of(&e20), name_of(&e21)],
        vec![json!("m2"), json!("m3")],
        "each engineer has its own request"
    );
    let id21 = e21["model_request"]["id"].as_i64().unwrap_or(-1);

    // `default` and `all`.
    check_match!(
        "models/default-scope",
        model(server, 3, Some("default m1"), json!({})).await?,
        "Already the default",
        "m1 is the published default"
    );
    check_match!(
        "models/default-scope",
        model(server, 3, Some("default m2"), json!({})).await?,
        "default model for new engineers will be prov-a two",
        "default m2"
    );
    check_eq!(
        "models/default-scope",
        a.roster().await?["default_request"]["name"],
        json!("m2"),
        "the default's request"
    );
    check_eq!(
        "models/default-scope",
        vec![name_of(&eng(&a, 0).await?), name_of(&eng(&a, 1).await?)],
        vec![json!("m2"), json!("m3")],
        "default touches no engineer"
    );
    check_match!(
        "models/all-scope",
        model(server, 3, Some("all m1"), json!({})).await?,
        "Switching 2 engineers to prov-a one",
        "all"
    );
    let (r20, r21) = (
        eng(&a, 0).await?["model_request"].clone(),
        eng(&a, 1).await?["model_request"].clone(),
    );
    check_eq!(
        "models/all-scope",
        vec![r20["name"].clone(), r21["name"].clone()],
        vec![json!("m1"), json!("m1")],
        "both"
    );
    check!(
        "models/all-scope",
        r21["id"].as_i64().unwrap_or(-1) > id21,
        "a newer request replaces the older one of that engineer"
    );

    // Acknowledgements go by engineer id; the default's by the models op. A wrong id acknowledges nothing; another owner can't.
    let r20_id = r20["id"].as_i64().unwrap_or(-1);
    a.engineer_model(json!({"engineer": 20, "active": "m1", "ack": r20_id + 1000}))
        .await?;
    check_eq!(
        "models/ack",
        eng(&a, 0).await?["model_request"],
        r20,
        "a wrong id doesn't acknowledge it"
    );
    a.engineer_model(json!({"engineer": 20, "active": "m1", "ack": r20_id}))
        .await?;
    let (e20, e21) = (eng(&a, 0).await?, eng(&a, 1).await?);
    check_eq!(
        "models/ack",
        vec![
            e20["model_active"].clone(),
            und(&e20, "model_request"),
            e21["model_request"]["id"].clone()
        ],
        vec![json!("m1"), undefined(), r21["id"].clone()],
        "only engineer 20's request is cleared"
    );
    check!(
        "models/refusals",
        a.refused(
            "model",
            json!({"engineer": 21, "active": "m2", "pending": "nope"})
        )
        .await
        .is_some(),
        "a pending model the app doesn't offer is refused"
    );
    check!(
        "models/refusals",
        a.refused("model", json!({"engineer": 21, "active": "bad name!"}))
            .await
            .is_some(),
        "a malformed name is refused"
    );
    let foreign = b
        .refused("model", json!({"engineer": 21, "active": "x1"}))
        .await;
    check!(
        "models/refusals",
        foreign.is_some(),
        "another owner's engineer"
    );
    check_match!(
        "models/refusals",
        foreign.unwrap_or_default(),
        "^Not your engineer",
        "named as foreign"
    );
    a.engineer_model(json!({"engineer": 21, "active": "m2", "pending": "m1", "error": "[color=red]boom[/color]"})).await?;
    let mirror = eng(&a, 1).await?;
    check_eq!(
        "models/mirror",
        vec![
            mirror["model_active"].clone(),
            mirror["model_pending"].clone(),
            mirror["model_request"]["id"].clone()
        ],
        vec![json!("m2"), json!("m1"), r21["id"].clone()],
        "the host's own state is mirrored"
    );
    let default_ack = a.roster().await?["default_request"]["id"].clone();
    a.models(json!({"catalog": catalog, "default": "m1", "ack": default_ack}))
        .await?;
    check_eq!(
        "models/ack",
        und(&a.roster().await?, "default_request"),
        undefined(),
        "the default's request is acknowledged by the models op"
    );
    a.models(json!({"catalog": catalog, "default": "m2"}))
        .await?;
    check_eq!(
        "models/default",
        a.roster().await?["default_model"],
        json!("m2"),
        "the default moved"
    );

    // Another owner has her own: Bob's choices reach only his engineer; Anna's guest selection can't change a model.
    raw_ok(server, "mo-b", "test_model", json!({"as": 7, "name": "x2"})).await?;
    check_eq!(
        "models/other-owner",
        eng(&b, 0).await?["model_request"]["name"],
        json!("x2"),
        "Bob's request"
    );
    check_eq!(
        "models/other-owner",
        und(&eng(&a, 0).await?, "model_request"),
        undefined(),
        "Anna's engineers don't see Bob's request"
    );
    check_match!(
        "models/other-owner",
        model(server, 7, Some("m1"), json!({})).await?,
        "no (provider or )?model called \"m1\"",
        "Anna's models aren't Bob's"
    );
    check_eq!(
        "models/assign",
        und(&say(server, 3, "assign 21 Bob").await?, "error"),
        undefined(),
        "assigning #2 to Bob"
    );
    // (Bob's app is mo-b: the typed command runs against his own catalog.)
    let bob_says = raw_ok(
        server,
        "mo-b",
        "test_say",
        json!({"as": 7, "text": "select 21"}),
    )
    .await?;
    check_match!(
        "models/assign",
        bob_says["lines"][0].as_str().unwrap_or(""),
        "^selected-guest",
        "Bob selects it as a guest"
    );
    let answer =
        raw_ok(server, "mo-b", "test_model", json!({"as": 7, "name": "x1"})).await?["answer"]
            .as_str()
            .unwrap_or("")
            .to_string();
    check_match!(
        "models/assign",
        answer,
        "Only Anna can choose the model of Anna · #2 · A2",
        "an assigned engineer's model is its owner's"
    );
    let own = raw_ok(
        server,
        "mo-b",
        "test_model",
        json!({"as": 7, "name": "default x2"}),
    )
    .await?["answer"]
        .as_str()
        .unwrap_or("")
        .to_string();
    check_match!(
        "models/assign",
        own,
        "default model",
        "his default and all stay his own"
    );
    let exact = raw_ok(
        server,
        "mo-b",
        "test_model",
        json!({"as": 7, "name": "x2", "id": 21, "exact": true}),
    )
    .await?["answer"]
        .as_str()
        .unwrap_or("")
        .to_string();
    check_match!(
        "models/assign",
        exact,
        "Only an engineer's owner can choose its model",
        "a window can't pick for one that isn't his"
    );

    // The window's pick is exact, for the displayed engineer; a guest or a stranger is refused; a name that isn't offered too.
    check_match!(
        "models/window",
        model(server, 3, Some("m3"), json!({"exact": true, "id": 20})).await?,
        "(?i)A1: switching to prov-b three",
        "the displayed engineer"
    );
    check_eq!(
        "models/window",
        eng(&a, 0).await?["model_request"]["name"],
        json!("m3"),
        "its request"
    );
    check_match!(
        "models/window",
        model(server, 3, Some("nope"), json!({"exact": true, "id": 20})).await?,
        "no model called \"nope\"",
        "a name that isn't offered"
    );
    check_match!(
        "models/window",
        model(server, 11, Some("m1"), json!({"exact": true, "id": 20})).await?,
        "Only the owner of a paired AI Engineer app",
        "a stranger"
    );

    // A new engineer starts with the default (its own from then on); removing one takes its model with it.
    check_match!(
        "models/new-engineer",
        say(server, 3, "create \"A3\"").await?["lines"][0]
            .as_str()
            .unwrap_or(""),
        "^made\\|",
        "created"
    );
    let made = a.roster().await?["engineers"]
        .as_array()
        .and_then(|e| e.last().cloned())
        .unwrap_or(Value::Null);
    check_eq!(
        "models/new-engineer",
        made["model_active"],
        json!("m2"),
        "a new engineer copies the app's default"
    );
    a.models(json!({"catalog": catalog, "default": "m3"}))
        .await?;
    let last = a.roster().await?["engineers"]
        .as_array()
        .and_then(|e| e.last().cloned())
        .unwrap_or(Value::Null);
    check_eq!(
        "models/new-engineer",
        last["model_active"],
        json!("m2"),
        "and keeps it when the default moves on"
    );
    let removed = say(server, 3, &format!("remove {} confirm", made["id"])).await?;
    check_match!(
        "models/new-engineer",
        removed["lines"][0].as_str().unwrap_or(""),
        "^removed",
        "removed"
    );
    check!(
        "models/new-engineer",
        !a.roster().await?["engineers"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|e| e["id"] == made["id"]),
        "it is gone from the roster"
    );

    // A request stays until the app answers it: a model missing from the list (it may only not be found yet) doesn't drop it; the app
    // acknowledges or refuses every request itself. Re-pairing drops what was pending but keeps each engineer's confirmed model.
    a.models(json!({"catalog": catalog, "default": "m1"}))
        .await?;
    check_match!(
        "models/requests-wait",
        model(server, 3, Some("m3"), json!({})).await?,
        "(?i)switching",
        "(the selection fell back to #1 when #3 went)"
    );
    check_match!(
        "models/requests-wait",
        model(server, 3, Some("default m3"), json!({})).await?,
        "default model",
        "the default too"
    );
    a.models(json!({"catalog": catalog.as_array().map(|c| c[..2].to_vec()), "default": "m1"}))
        .await?;
    let kept = vec![
        eng(&a, 0).await?["model_request"]["name"].clone(),
        a.roster().await?["default_request"]["name"].clone(),
    ];
    check_eq!(
        "models/requests-wait",
        kept,
        vec![json!("m3"), json!("m3")],
        "the requests wait for the app's answer"
    );
    a.engineer_model(json!({"engineer": 20, "active": "m2", "pending": "m1"}))
        .await?;
    check_eq!(
        "models/requests-wait",
        eng(&a, 0).await?["model_pending"],
        json!("m1"),
        "the pending model is kept"
    );
    // A model its host can't make is told as it is, marked unavailable (not the default in its place).
    a.engineer_model(json!({"engineer": 20, "active": "ghost-model", "unavailable": true}))
        .await?;
    let e = eng(&a, 0).await?;
    check_eq!(
        "models/unavailable",
        vec![e["model_active"].clone(), e["model_unavailable"].clone()],
        vec![json!("ghost-model"), json!(true)],
        "told as it is"
    );
    a.engineer_model(json!({"engineer": 20, "active": "m2"}))
        .await?;
    check_eq!(
        "models/unavailable",
        und(&eng(&a, 0).await?, "model_unavailable"),
        undefined(),
        "available again"
    );

    // Models and requests are dropped with the pairing (one owner, one app).
    raw_ok(server, "mo-c", "test_pair", json!({"owner": 3})).await?;
    let c = server.game("mo-c");
    check_eq!(
        "models/repair",
        und(&c.roster().await?, "models_known"),
        undefined(),
        "a new pairing starts with nothing published"
    );
    let after = eng(&c, 0).await?;
    check_eq!(
        "models/repair",
        vec![
            und(&after, "model_request"),
            und(&after, "model_pending"),
            after["model_active"].clone()
        ],
        vec![undefined(), undefined(), json!("m2")],
        "pending and requests go with the pairing, the confirmed model stays"
    );
    println!("Models test passed.");
    Ok(())
}
