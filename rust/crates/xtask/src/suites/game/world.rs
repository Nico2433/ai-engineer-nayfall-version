//! The first part of the game suite: the test area, the protocol and the model picker, map pings, cheats and the item lookup.
use super::Ctx;
use crate::suites::util::{expected_catalog, list, und, undefined, update_catalog};
use crate::{R, check, check_eq, check_match};
use engineer_core::tools::Catalog;
use serde_json::{Value, json};

use crate::game::HARNESS_PROTOCOL;

mod marks;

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

    marks::marks(c).await?;
    Ok(())
}
