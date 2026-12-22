//! The first part of the game suite: the test area, the protocol and the model picker, map pings, cheats and the item lookup.
use super::Ctx;
use crate::suites::util::{expected_catalog, list, und, undefined, update_catalog};
use crate::{R, check, check_eq, check_match};
use engineer_core::tools::Catalog;
use serde_json::{Value, json};

use crate::game::HARNESS_PROTOCOL;

/// Like the TS `raw` of the model block: a call that isn't hello, pair or a test op names the protocol and the pairing the app holds.
async fn sraw(c: &Ctx<'_>, app: &str, op: &str, payload: Value) -> R<Value> {
    if op.starts_with("test_") || op == "hello" || op == "pair" {
        return c.server.raw(app, op, payload).await;
    }
    let hello = c.server.raw(app, "hello", json!({})).await?;
    let mut p = json!({"protocol": HARNESS_PROTOCOL, "session": hello["session"]});
    if !hello["pairing"].is_null() {
        p["pairing"] = hello["pairing"].clone();
    }
    for (k, v) in payload.as_object().into_iter().flatten() {
        p[k] = v.clone();
    }
    c.server.raw(app, op, p).await
}

async fn choose(c: &Ctx<'_>, who: i64, name: Option<&str>) -> R<String> {
    let mut p = json!({"as": who});
    if let Some(n) = name {
        p["name"] = json!(n);
    }
    Ok(sraw(c, "test-app", "test_model", p).await?["answer"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| "undefined".into()))
}

async fn picked(c: &Ctx<'_>, who: i64, name: &str) -> R<String> {
    let mut p = json!({"as": who, "name": name, "exact": true});
    if who == 0 {
        p["id"] = json!(0);
    }
    Ok(sraw(c, "test-app", "test_model", p).await?["answer"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| "undefined".into()))
}

async fn request_of(g: &crate::game::Game) -> R<Value> {
    Ok(g.roster().await?["engineers"][0]["model_request"].clone())
}

pub async fn prepare_and_protocol(c: &Ctx<'_>) -> R<()> {
    let (server, game) = (c.server, &c.game);
    // A flat test area: grass, an iron patch, trees, a chest with coal.
    c.lua(concat!(
        "local s=game.surfaces[1]; for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do e.destroy() end; ",
        "local t={} for x=-60,60 do for y=-60,60 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t); ",
        "for x=20,24 do for y=0,4 do s.create_entity{name=\"iron-ore\",position={x,y},amount=500} end end; ",
        "for i=0,4 do s.create_entity{name=\"tree-01\",position={-20,i*3}} end; ",
        "local c=s.create_entity{name=\"wooden-chest\",position={0,10},force=\"player\"}; c.insert{name=\"coal\",count=25}; ",
        "local w={} for x=40,50 do for y=-50,-40 do w[#w+1]={name=\"water\",position={x,y}} end end s.set_tiles(w); ",
        "for x=-44,-36 do for y=-44,-36 do s.create_entity{name=\"stone\",position={x,y},amount=500} end end; ",
        "for i=0,3 do s.create_entity{name=\"big-rock\",position={-12-i*4,-14}} end; ",
        "game.forces.player.chart(s,{{-64,-64},{64,64}}); rcon.print(\"ready\")",
    ))
    .await?;

    // The chat window isn't built in headless tests; at least check the sprites it uses exist.
    for sprite in [
        "utility/trash",
        "utility/close",
        "utility/questionmark",
        "utility/list_view",
        "utility/play",
        "utility/pause",
        "utility/speed_up",
        "utility/collapse",
        "utility/down_arrow",
    ] {
        check_eq!(
            "game/sprites",
            c.lua(&format!(
                "rcon.print(helpers.is_valid_sprite_path(\"{sprite}\"))"
            ))
            .await?
            .trim(),
            "true",
            "sprite {sprite}"
        );
    }

    let hello = game.hello().await?;
    check!(
        "game/hello",
        !crate::case::falsy(&hello["session"]) && !crate::case::falsy(&hello["mod_version"]),
        "hello"
    );
    check_eq!(
        "game/hello",
        hello["paired"],
        json!(false),
        "unpaired at the start"
    );
    check_eq!(
        "game/hello",
        hello["protocol"],
        json!(HARNESS_PROTOCOL),
        "the mod's protocol matches the harness's"
    );
    // A surface that doesn't exist is refused, never swapped for the first one.
    let no_surface = game
        .test_spawn(Some((0.0, 0.0)), Some("no-such-surface"), None)
        .await;
    check_match!(
        "game/spawn",
        no_surface.err().unwrap_or_default(),
        "No surface no-such-surface; create it first",
        "refused"
    );
    let world_unpaired = game.world(json!({"surface": "no-such-surface"})).await;
    check_match!(
        "game/spawn",
        world_unpaired.err().unwrap_or_default(),
        "Not paired",
        "an unpaired app has no world (protocol 7 refuses before the surface is looked at)"
    );
    let spawned = game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let world_missing = game.world(json!({"surface": "no-such-surface"})).await;
    check_match!(
        "game/spawn",
        world_missing.err().unwrap_or_default(),
        "No surface no-such-surface; create it first",
        "once paired, the surface is looked at"
    );
    check_eq!(
        "game/spawn",
        vec![spawned["surface"].clone(), spawned["planet"].clone()],
        vec![json!("nauvis"), json!("nauvis")],
        "test_spawn says where the engineer is"
    );
    // Already wearing armor, so it doesn't craft some from plates the tests below count (test-order covers that).
    c.lua("game.surfaces[1].find_entities_filtered{type=\"character\"}[1].get_inventory(defines.inventory.character_armor).insert{name=\"light-armor\"}").await?;
    let mod_tools = game.tools().await?;
    update_catalog(&mod_tools)?;
    let fixture = expected_catalog()?;
    check_eq!(
        "game/catalog",
        mod_tools,
        fixture,
        "the snapshot of mod/scripts/net/catalog.lua (changed on purpose? UPDATE_FIXTURES=1 cargo xtask test game)"
    );
    let (a, b) = (list(&mod_tools), list(&fixture));
    check_eq!(
        "game/catalog",
        Catalog::new(&a).claude_tools(false),
        Catalog::new(&b).claude_tools(false),
        "the tools sent to Claude are byte-stable"
    );

    // Model picker (protocol 5): each app's models and the owner's choice stay with that pairing. A is the test owner 0, B another
    // owner (7, no player needed); a choice is returned by poll until acknowledged by id, never as an event.
    let game_b = server.game("app-b");
    check!(
        "game/models",
        sraw(c, "app-b", "test_pair", json!({"owner": 7})).await?["ok"] == json!(true),
        "B paired"
    );
    check_eq!(
        "game/models",
        und(&game.roster().await?, "models_known"),
        undefined(),
        "nothing published yet"
    );
    check_match!(
        "game/models",
        choose(c, 0, Some("local-a")).await?,
        "hasn't sent its list of models",
        "nothing to choose from"
    );
    game.models(json!({"catalog": [{"name": "claude-sonnet", "label": "Claude Sonnet"}, {"name": "local-a", "label": "[color=red]A[/color] (local)"}], "default": "claude-sonnet"})).await?;
    game_b
        .models(json!({"catalog": [{"name": "openai-b", "label": "B"}], "default": "openai-b"}))
        .await?;
    check_eq!(
        "game/models",
        game.roster().await?["models_known"],
        json!(true),
        "published"
    );
    // Bad payloads are refused whole.
    check_eq!(
        "game/models",
        sraw(
            c,
            "test-app",
            "models",
            json!({"catalog": [{"name": "Bad Name!", "label": "x"}], "default": "x"})
        )
        .await?["ok"],
        json!(false),
        "a bad name is refused"
    );
    check_eq!(
        "game/models",
        sraw(
            c,
            "unpaired-app",
            "models",
            json!({"catalog": [], "default": ""})
        )
        .await?["ok"],
        json!(false),
        "an unpaired app can't publish"
    );
    let list_text = choose(c, 0, None).await?;
    check_match!(
        "game/models",
        list_text,
        "claude-sonnet: Claude Sonnet \\(active\\)",
        "the list"
    );
    check_match!(
        "game/models",
        list_text,
        "local-a: A \\(local\\)",
        "labels lose rich text"
    );
    check!(
        "game/models",
        !list_text.contains("openai-b"),
        "only the asking owner's app's models"
    );
    // Unknown names, and a name only another owner's app has.
    check_match!(
        "game/models",
        choose(c, 0, Some("openai-b")).await?,
        "no (provider or )?model called \"openai-b\"",
        "unknown"
    );
    check_match!(
        "game/models",
        choose(c, 7, Some("local-a")).await?,
        "no (provider or )?model called \"local-a\"",
        "another owner's"
    );
    check_match!(
        "game/models",
        choose(c, 99, Some("local-a")).await?,
        "Only the owner of a paired AI Engineer app",
        "a stranger"
    );
    check_match!(
        "game/models",
        choose(c, 0, Some("claude-sonnet")).await?,
        "(?i)already uses",
        "the active one"
    );
    check_eq!(
        "game/models",
        und(&game.roster().await?["engineers"][0], "model_request"),
        undefined(),
        "no request yet"
    );
    check_eq!(
        "game/models",
        und(&game_b.roster().await?, "default_request"),
        undefined(),
        "B's none"
    );
    // A's choice reaches A only, until acknowledged; the newer choice replaces the older.
    check_match!(
        "game/models",
        choose(c, 0, Some("LOCAL-A")).await?,
        "(?i)switching to",
        "case-insensitive"
    );
    let first = request_of(&game).await?;
    check_eq!(
        "game/models",
        first["name"],
        json!("local-a"),
        "the request"
    );
    check_eq!(
        "game/models",
        und(&game_b.roster().await?, "default_request"),
        undefined(),
        "B never sees A's request"
    );
    let poll_a = game.poll(0).await?;
    check_eq!(
        "game/models",
        request_of(&game).await?,
        first,
        "returned again until acknowledged"
    );
    check!(
        "game/models",
        !list(&poll_a["items"])
            .iter()
            .any(|i| i.to_string().contains("local-a")),
        "not an event or message"
    );
    check_match!(
        "game/models",
        choose(c, 7, Some("default openai-b")).await?,
        "Already the default",
        "B's default"
    );
    let id = first["id"]
        .as_i64()
        .ok_or_else(|| format!("[game/models] the request has no id: {first}"))?;
    game.engineer_model(json!({"active": "claude-sonnet", "ack": id + 1000}))
        .await?;
    check_eq!(
        "game/models",
        request_of(&game).await?,
        first,
        "a wrong id doesn't acknowledge it"
    );
    // A malformed payload is refused whole: nothing published changes and the request stays.
    let good = json!([{"name": "claude-sonnet", "label": "Claude Sonnet"}, {"name": "local-a", "label": "A"}]);
    let with = |extra: Value| -> Value {
        let mut a = good.as_array().cloned().unwrap_or_default();
        a.push(extra);
        Value::Array(a)
    };
    let bads = [
        json!({"catalog": good, "default": "nope", "ack": id}),
        json!({"catalog": good, "default": "claude-sonnet", "pending": 5, "ack": id}),
        json!({"catalog": good, "default": "claude-sonnet", "ack": id.to_string()}),
        json!({"catalog": with(json!({"name": "x", "label": ""})), "default": "claude-sonnet", "ack": id}),
        json!({"catalog": with(json!({"name": "x"})), "default": "claude-sonnet", "ack": id}),
        json!({"catalog": with(json!({"name": "claude-sonnet", "label": "again"})), "default": "claude-sonnet", "ack": id}),
        json!({"catalog": with(json!("x")), "default": "claude-sonnet", "ack": id}),
        json!({"catalog": {"a": good[0]}, "default": "claude-sonnet", "ack": id}),
    ];
    for bad in bads {
        let r = sraw(c, "test-app", "models", bad.clone()).await?;
        check_eq!(
            "game/models",
            r["ok"],
            json!(false),
            "refused: {}",
            bad.to_string().chars().take(120).collect::<String>()
        );
    }
    check_eq!(
        "game/models",
        request_of(&game).await?,
        first,
        "the request outlives malformed payloads"
    );
    check_match!(
        "game/models",
        choose(c, 0, None).await?,
        "claude-sonnet: Claude Sonnet \\(active\\)",
        "the published models didn't change"
    );
    game.engineer_model(json!({"active": "claude-sonnet", "pending": "local-a", "ack": id}))
        .await?;
    check_eq!(
        "game/models",
        und(&game.roster().await?["engineers"][0], "model_request"),
        undefined(),
        "acknowledged"
    );
    check_match!(
        "game/models",
        choose(c, 0, None).await?,
        "local-a: A \\(local\\) \\(switching to it\\)",
        "the pending model"
    );
    // A request for a model the app no longer offers stays until the app answers it (it may only not have found it yet).
    check_match!(
        "game/models",
        choose(c, 0, Some("claude-sonnet")).await?,
        "(?i)switching to",
        "a new request"
    );
    let waiting = request_of(&game).await?;
    game.models(json!({"catalog": [{"name": "local-a", "label": "A"}], "default": "local-a"}))
        .await?;
    check_eq!(
        "game/models",
        request_of(&game).await?,
        waiting,
        "the catalog doesn't drop it"
    );
    game.engineer_model(json!({"active": "local-a", "ack": waiting["id"]}))
        .await?;
    check_eq!(
        "game/models",
        und(&game.roster().await?["engineers"][0], "model_request"),
        undefined(),
        "the app's answer does"
    );
    // A label longer than the mod keeps is trimmed between letters, never a reason to refuse the list.
    game.models(
        json!({"catalog": [{"name": "local-a", "label": "ñ".repeat(100)}], "default": "local-a"}),
    )
    .await?;
    // The app sends a round's lines in one call: each is its own note in the chat.
    game.log("first line\nsecond line").await?;
    check_eq!(
        "game/log",
        c.lua("local out = {} for _, log in pairs(storage.chat_log) do for _, e in ipairs(log) do if e.log and (e.text == 'first line' or e.text == 'second line') then out[#out + 1] = e.text end end end rcon.print(table.concat(out, '|'))")
            .await?
            .trim(),
        "first line|second line",
        "one note a line"
    );
    // Grouped models (protocol 6): the list is grouped by provider; `<provider>` alone lists its models, `<provider> <model>` chooses,
    // a provider's id wins over a model of the same name; a bad provider id is refused whole.
    let entry = |name: &str, provider: &str, provider_label: &str, model: &str| json!({"name": name, "label": format!("{provider_label} {model}"), "provider": provider, "provider_label": provider_label, "model": model, "model_label": model});
    let grouped = json!([
        entry("claude-sonnet", "claude", "Claude API", "sonnet"),
        entry("codex", "codex", "Codex", "default"),
        entry("codex-gpt-5", "codex", "Codex", "gpt-5")
    ]);
    game.engineer_model(json!({})).await?; // (the engineer follows the default again: the list marks the default as its model)
    game.models(json!({"catalog": grouped, "default": "claude-sonnet"}))
        .await?;
    let grouped_list = choose(c, 0, None).await?;
    check_match!(
        "game/grouped",
        grouped_list,
        "Claude API \\(claude\\)\\n {2}sonnet: sonnet \\(active\\)",
        "grouped by provider: {grouped_list}"
    );
    check_match!(
        "game/grouped",
        grouped_list,
        "Codex \\(codex\\)\\n {2}default: default\\n {2}gpt-5: gpt-5",
        "the second group"
    );
    check_match!(
        "game/grouped",
        choose(c, 0, Some("codex")).await?,
        "Codex models \\(choose with /ai model codex <model>\\):\\n {2}default: default\\n {2}gpt-5: gpt-5",
        "a provider alone lists its models"
    );
    check_eq!(
        "game/grouped",
        und(&game.roster().await?["engineers"][0], "model_request"),
        undefined(),
        "listing chooses nothing"
    );
    check_match!(
        "game/grouped",
        choose(c, 0, Some("claude")).await?,
        "(?i)switching to Claude API sonnet|already uses",
        "a provider with one model chooses it"
    );
    check_match!(
        "game/grouped",
        choose(c, 0, Some("nope")).await?,
        "no provider or model called \"nope\". Choose a provider: claude, codex",
        "unknown"
    );
    check_match!(
        "game/grouped",
        choose(c, 0, Some("codex nope")).await?,
        "Its models: default, gpt-5",
        "unknown model of a provider"
    );
    // A window's pick is by exact name: the default model named like its provider ("codex") is chosen, not listed; a name the app
    // doesn't offer, or another owner's pick, is refused.
    check_match!(
        "game/grouped",
        picked(c, 0, "codex").await?,
        "(?i)switching to Codex default",
        "the provider-named default is switched to"
    );
    check_eq!(
        "game/grouped",
        request_of(&game).await?["name"],
        json!("codex"),
        "its request"
    );
    check_match!(
        "game/grouped",
        picked(c, 0, "nope").await?,
        "no model called \"nope\"",
        "a name that isn't offered"
    );
    check_match!(
        "game/grouped",
        picked(c, 99, "codex").await?,
        "Only the owner of a paired AI Engineer app",
        "a stranger"
    );
    check_match!(
        "game/grouped",
        choose(c, 0, Some("CODEX GPT-5")).await?,
        "(?i)switching to Codex gpt-5",
        "provider and model"
    );
    let grp = request_of(&game).await?;
    check_eq!(
        "game/grouped",
        grp["name"],
        json!("codex-gpt-5"),
        "its request"
    );
    let bad_provider = {
        let mut e = entry("claude-sonnet", "claude", "Claude API", "sonnet");
        e["provider"] = json!("Bad Provider!");
        sraw(
            c,
            "test-app",
            "models",
            json!({"catalog": [e], "default": "claude-sonnet"}),
        )
        .await?
    };
    check_eq!(
        "game/grouped",
        bad_provider["ok"],
        json!(false),
        "a bad provider id is refused"
    );
    game.engineer_model(json!({"active": "local-a", "ack": grp["id"]}))
        .await?;
    check_eq!(
        "game/grouped",
        und(&game.roster().await?["engineers"][0], "model_request"),
        undefined(),
        "acknowledged"
    );
    // Re-pairing B's owner with another app drops B's pairing and data; the new app starts with nothing published.
    check_match!(
        "game/repair",
        choose(c, 7, Some("default openai-b")).await?,
        "Already the default",
        "B's default"
    );
    let pairing_b = game_b.hello().await?["pairing"].clone();
    check!(
        "game/repair",
        pairing_b.is_number(),
        "poll names the pairing"
    );
    check!(
        "game/repair",
        sraw(c, "app-c", "test_pair", json!({"owner": 7})).await?["ok"] == json!(true),
        "re-paired"
    );
    check_eq!(
        "game/repair",
        game_b.poll(0).await?["paired"],
        json!(false),
        "B is no longer paired"
    );
    let app_c = server.game("app-c");
    check!(
        "game/repair",
        app_c.hello().await?["pairing"] != pairing_b,
        "a new pairing, a new generation"
    );
    let roster_c = app_c.roster().await?;
    check_eq!(
        "game/repair",
        vec![
            und(&roster_c, "models_known"),
            und(&roster_c, "default_request")
        ],
        vec![undefined(), undefined()],
        "re-pair drops the old data"
    );
    check_match!(
        "game/repair",
        choose(c, 7, None).await?,
        "hasn't sent its list of models",
        "the new app has nothing"
    );
    // A removed player's app is unpaired, its data gone.
    app_c
        .models(json!({"catalog": [{"name": "openai-c", "label": "C"}], "default": "openai-c"}))
        .await?;
    check!(
        "game/repair",
        sraw(c, "app-c", "test_player_removed", json!({"index": 7})).await?["ok"] == json!(true),
        "removed"
    );
    check_eq!(
        "game/repair",
        app_c.poll(0).await?["paired"],
        json!(false),
        "player removal unpairs the app"
    );
    check_eq!("game/repair", c.lua("__ai-engineer-nayfall__ rcon.print(tostring(storage.models[\"app-c\"] == nil and storage.apps[\"app-c\"] == nil))").await?.trim(), "true", "its data is gone");
    // Test owner A's models stay (they're per pairing).
    check_eq!(
        "game/repair",
        game.roster().await?["models_known"],
        json!(true),
        "A's stay"
    );
    check_eq!("game/repair", c.lua("__ai-engineer-nayfall__ storage.apps[\"app-c\"] = nil storage.models[\"app-c\"] = nil rcon.print(\"ok\")").await?.trim(), "ok", "cleaned");

    // Map pings: a [gps] in the owner's plain chat is kept, told with their next message (whose own [gps] reads as plain coordinates)
    // and listed by marks with the force's map tags; one from a player who may not talk to the engineer, or from another force, isn't kept.
    let chat = async |payload: Value| -> R<()> {
        let mut p = json!({});
        for (k, v) in payload.as_object().into_iter().flatten() {
            p[k] = v.clone();
        }
        let r = server.raw("test-app", "test_chat", p).await?;
        check!("game/pings", r["ok"] == json!(true), "{r}");
        Ok(())
    };
    chat(json!({"text": "here [gps=-65.5,-17.5,nauvis]"})).await?;
    chat(json!({"text": "[gps=30,30,nauvis]", "index": 99, "name": "Stranger"})).await?;
    chat(json!({"text": "[gps=40,40,nauvis]", "force": "enemy"})).await?;
    chat(json!({"text": "[gps=50,50,no-such-surface]"})).await?;
    c.lua("game.forces.player.add_chart_tag(game.surfaces[1], {position = {10, 10}, text = \"iron\", icon = {type = \"item\", name = \"iron-plate\"}})").await?;
    game.test_message("build the ghost [gps=1,2] here").await?;
    let pinged = c.wait(&["message"]).await?;
    println!("pinged message: {}", pinged["data"]);
    check_match!(
        "game/pings",
        pinged["data"]["text"].as_str().unwrap_or(""),
        "^build the ghost \\(1,2\\)( \\[[^\\]]*\\])? here \\[NEW ping with this message from Owner at \\(-65\\.5,-17\\.5\\), \\d+s ago(: [^\\]]*)?\\]$",
        "the ping is told with the message"
    );
    let marked = c.tool("marks", json!({})).await?;
    println!("marks: {marked}");
    let by: Vec<Value> = list(&marked["pings"])
        .iter()
        .map(|p| json!([p["by"], p["position"]["x"], p["position"]["y"]]))
        .collect();
    check_eq!(
        "game/pings",
        by,
        vec![json!(["Owner", -65.5, -17.5])],
        "only the owner's ping is kept"
    );
    check_eq!(
        "game/pings",
        vec![
            marked["tags"][0]["text"].clone(),
            marked["tags"][0]["icon"].clone(),
            marked["tags"][0]["position"]["x"].clone()
        ],
        vec![json!("iron"), json!("iron-plate"), json!(10)],
        "the force's map tag"
    );
    // Strict links: malformed ones stay as typed, another surface's keeps its name.
    game.test_message("a [gps=.,2] b [gps=1,2,gleba] c [gps=3,4] d [gps=5,6,]")
        .await?;
    let strict = c.wait(&["message"]).await?["data"]["text"]
        .as_str()
        .unwrap_or("")
        .to_string();
    check_match!(
        "game/pings",
        strict,
        "^a \\[gps=\\.,2\\] b \\(1,2 on gleba\\) c \\(3,4\\)( \\[[^\\]]*\\])? d \\[gps=5,6,\\] \\[(NEW|earlier) ping[^\\]]* from Owner at",
        "strict links: {strict}"
    );
    // With everyone allowed and a second engineer (made by script, gone in the same tick): a link sent to engineer 0 stays its own;
    // public chat reaches both. A force change drops the kept pings from marks.
    let leak = server
        .mod_lua(concat!(
            "local K = mod('marks') ",
            "local s = game.surfaces[1] settings.global[\"ai-engineer-access\"] = {value = \"everyone\"} ",
            "local c = s.create_entity{name = \"character\", position = {5, 5}, force = \"player\"} storage.engineers[7] = {id = 7, entity = c, owner = 7} ",
            "local who = {index = 0, name = \"Owner\", force = game.forces.player, surface = s} ",
            "K.record(who, \"[gps=7,7]\", 0) local private = #((storage.pings or {})[7] or {}) ",
            "K.record(who, \"[gps=8,8]\") local public = #((storage.pings or {})[7] or {}) ",
            "storage.engineers[7] = nil storage.pings[7] = nil c.destroy() settings.global[\"ai-engineer-access\"] = {value = \"owner\"} ",
            "rcon.print(helpers.table_to_json({private = private, public = public}))",
        ))
        .await
        .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| format!("not JSON ({e}): {t}")))?;
    check_eq!(
        "game/pings",
        leak,
        json!({"private": 0, "public": 1}),
        "a link sent to one engineer isn't kept for another; public chat is"
    );
    // The engineer's own marks: a ping (rich text and long text cleaned, kept out of the players' pings, listed to another engineer
    // as from this one), a lasting tag it can remove but only its own (never the players'), and a few a minute.
    c.lua("storage.mark_ticks = nil storage.placed_pings = nil")
        .await?;
    let ping = game
        .tool(
            "marks",
            json!({"action": "ping", "x": 20, "y": 21, "text": "[item=iron-plate] iron [color=red]ore"}),
        )
        .await?;
    check!("game/marks-put", ping.ok, "ping: {}", ping.error);
    check_eq!(
        "game/marks-put",
        ping.result["text"].clone(),
        json!("iron ore"),
        "rich text is cleaned"
    );
    let mine = c.tool("marks", json!({})).await?;
    check!(
        "game/marks-put",
        list(&mine["pings"])
            .iter()
            .all(|p| p["position"]["x"] != json!(20)),
        "its own ping is not a player's ping ({mine})"
    );
    let theirs = server
        .mod_lua(concat!(
            "local K = mod('marks') local s = game.surfaces[1] ",
            "local c = s.create_entity{name = \"character\", position = {5, 5}, force = \"player\"} ",
            "local rec = {id = 7, entity = c, owner = 7, name = \"Seven\"} storage.engineers[7] = rec ",
            "local l = K.list(rec).pings or {} storage.engineers[7] = nil c.destroy() ",
            "rcon.print(helpers.table_to_json({by = l[1] and l[1].by, text = l[1] and l[1].text}))",
        ))
        .await
        .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| format!("not JSON ({e}): {t}")))?;
    check_eq!(
        "game/marks-put",
        theirs["text"].clone(),
        json!("iron ore"),
        "another engineer lists it ({theirs})"
    );
    check!(
        "game/marks-put",
        theirs["by"].as_str().unwrap_or("").ends_with("(engineer)"),
        "as from an engineer ({theirs})"
    );
    let tag = game
        .tool(
            "marks",
            json!({"action": "tag", "x": 30, "y": 31, "text": "nest"}),
        )
        .await?;
    check!("game/marks-put", tag.ok, "tag: {}", tag.error);
    let has = async |x: i64| -> R<String> {
        c.lua(&format!("rcon.print(#game.forces.player.find_chart_tags(game.surfaces[1], {{{{{}, {}}}, {{{}, {}}}}}))", x - 1, x - 1, x + 2, x + 2)).await
    };
    check_eq!(
        "game/marks-put",
        has(30).await?.trim(),
        "1",
        "the tag is on the map"
    );
    let foreign = game
        .tool("marks", json!({"action": "untag", "x": 10, "y": 10}))
        .await?;
    check!(
        "game/marks-put",
        !foreign.ok && foreign.error.contains("only the tags you put yourself"),
        "a player's tag isn't removed: {}",
        foreign.error
    );
    check_eq!(
        "game/marks-put",
        has(10).await?.trim(),
        "1",
        "the player's tag stays"
    );
    let gone = game
        .tool("marks", json!({"action": "untag", "x": 30, "y": 31}))
        .await?;
    check!("game/marks-put", gone.ok, "untag: {}", gone.error);
    check_eq!(
        "game/marks-put",
        has(30).await?.trim(),
        "0",
        "its own tag is removed"
    );
    // Two have been placed; two more, then the fifth is refused.
    for i in 0..2 {
        let r = game
            .tool("marks", json!({"action": "ping", "x": 40 + i, "y": 40, "text": format!("{}é", "a".repeat(59))}))
            .await?;
        check!("game/marks-put", r.ok, "ping {i}: {}", r.error);
        check_eq!(
            "game/marks-put",
            r.result["text"].clone(),
            json!("a".repeat(59)),
            "the cap never cuts a letter in half"
        );
    }
    let spam = game
        .tool("marks", json!({"action": "ping", "x": 50, "y": 50}))
        .await?;
    check!(
        "game/marks-put",
        !spam.ok && spam.error.contains("at most 4"),
        "rate limited: {}",
        spam.error
    );
    c.lua("storage.mark_ticks = nil storage.placed_pings = nil")
        .await?;
    c.lua("local f = game.forces[\"aie-other\"] or game.create_force(\"aie-other\") game.surfaces[1].find_entities_filtered{type=\"character\"}[1].force = f").await?;
    let other_force = c.tool("marks", json!({})).await?;
    c.lua("game.surfaces[1].find_entities_filtered{type=\"character\"}[1].force = \"player\"")
        .await?;
    check!(
        "game/pings",
        other_force
            .get("pings")
            .is_none_or(|p| crate::case::falsy(p)),
        "no pings after a force change ({other_force})"
    );
    // Cheats are refused unless the map setting allows them and the app's poll turns them on.
    let cheat_off = game
        .tool("cheat_items", json!({"item": "iron-plate"}))
        .await?;
    check!(
        "game/cheats",
        !cheat_off.ok && cheat_off.error.contains("Cheats are off"),
        "cheats are off by default"
    );
    game.poll_with(0, true, false).await?;
    let map_off = game
        .tool("cheat_items", json!({"item": "iron-plate"}))
        .await?;
    check!(
        "game/cheats",
        !map_off.ok && map_off.error.contains("map's settings"),
        "the app alone can't turn cheats on"
    );
    // Only the mod itself may set its map settings by script.
    server
        .command(
            "/sc __ai-engineer-nayfall__ settings.global[\"ai-engineer-allow-cheats\"] = {value = true}",
        )
        .await?;
    let ran = game
        .tool(
            "run_lua",
            json!({"code": "print('hi') return engineer.name, 1 + 1"}),
        )
        .await?;
    check!(
        "game/cheats",
        ran.ok
            && ran.result["returned"] == json!("\"character\"")
            && ran.result["printed"][0] == json!("hi"),
        "run_lua runs code: {}",
        ran.result
    );
    let items = game
        .tool("cheat_items", json!({"item": "iron-plate", "count": 5}))
        .await?;
    check!(
        "game/cheats",
        items.ok && items.result["added"] == json!(5),
        "cheat_items adds items"
    );
    game.tool(
        "run_lua",
        json!({"code": "engineer.remove_item{name = 'iron-plate', count = 5}"}),
    )
    .await?;
    // Someone else's request is running (the owner's later words wait for the next turn): no cheats for it.
    server
        .command(
            "/sc __ai-engineer-nayfall__ for _, r in pairs(storage.engineers) do r.speaker = {index = 99, tick = game.tick} end",
        )
        .await?;
    let guest = game
        .tool("cheat_items", json!({"item": "iron-plate"}))
        .await?;
    check!(
        "game/cheats",
        !guest.ok && guest.error.contains("owner's requests"),
        "a guest's turn gets no cheats: {}",
        guest.error
    );
    server
        .command(
            "/sc __ai-engineer-nayfall__ for _, r in pairs(storage.engineers) do r.speaker = nil end",
        )
        .await?;
    check_eq!(
        "game/cheats",
        game.poll(0).await?["name"],
        json!("Test engineer"),
        "poll returns the engineer's name"
    );

    // The item lookup: groups, one group by subgroup, and a search by what players call things.
    let groups = list(&c.tool("items", json!({})).await?["groups"]);
    println!(
        "item groups: {}",
        groups
            .iter()
            .map(|g| format!("{} {}", g["name"].as_str().unwrap_or(""), g["count"]))
            .collect::<Vec<_>>()
            .join(", ")
    );
    check!(
        "game/items",
        groups
            .iter()
            .any(|g| g["name"] == "combat" && g["count"].as_f64().unwrap_or(0.0) > 5.0),
        "item groups are listed"
    );
    let combat = list(&c.tool("items", json!({"group": "combat"})).await?["subgroups"]);
    check!(
        "game/items",
        combat
            .iter()
            .any(|s| list(&s["items"]).contains(&json!("pistol"))),
        "a group lists its items by subgroup"
    );
    let weapons = list(&c.tool("items", json!({"search": "weapon"})).await?["found"]);
    println!(
        "weapons: {}",
        weapons
            .iter()
            .map(|i| i["name"].as_str().unwrap_or(""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    check!(
        "game/items",
        ["pistol", "submachine-gun", "firearm-magazine", "grenade"]
            .iter()
            .all(|n| weapons.iter().any(|i| i["name"] == *n)),
        "weapon search finds guns, ammo and grenades"
    );
    Ok(())
}
