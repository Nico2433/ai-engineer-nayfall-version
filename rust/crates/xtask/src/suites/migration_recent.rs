//! The migration of a save from a recent release (0.2.77 on: protocol 8, engineers with ids, several per player). `migration.rs`
//! runs this for an `OLD_REF` whose mod is not 0.2.40.
//!
//! 1. The save is built by that release's own mod, with its own test operations and tools: two owners, one with two engineers; a
//!    goal running, one blocked and one complete with its machines; keep-busy on; chests by role, a named vehicle, a place and an
//!    order in memory; a queue with its first task under way; a hand-crafting queue half done; a death, so a corpse is remembered
//!    and the trip back to it is under way; pings; two paired apps and a code waiting.
//! 2. It is loaded by the mod under test, paused: what the owner's apps and the mod's records say is what they said. Then it runs:
//!    queue, craft, corpse trip and goals go on to their ends, and ten game minutes of keep-busy pass with no script error.
//! 3. The result is saved and loaded under yet another version: nothing changes.
mod arming;
mod fetch;
mod mend;
mod putmarks;
mod robots;
mod stop;

use super::util::{PRELUDE, errors_in, listy, num};
use crate::game::Game;
use crate::harness::Session;
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const CASE: &str = "migration/recent";
/// (engineer id, the app that drives it): Alpha and Beta are the test owner's, Gamma owner 7's.
const WHO: [(i64, &str); 3] = [(0, "mig-a"), (3, "mig-a"), (9, "mig-b")];
const CANCELLED: [&str; 2] = ["automation-science-pack", "logistic-science-pack"];
/// Keys that may differ between two looks at the same thing.
const VOLATILE: [&str; 5] = ["tick", "age", "ago", "seconds_ago", "minutes_ago"];

/// What the mod's records say of the engineers, apps and pings (read the same way by every release since 0.2.77).
const RECORDS: &str = concat!(
    "local out = {engineers = {}, apps = storage.apps, app_pairing = storage.app_pairing, pairing = {}, session = storage.session, ",
    "schema = storage.schema, next = storage.next_engineer} ",
    "for id, rec in pairs(storage.engineers) do local e = rec.entity local alive = e and e.valid ",
    "local goals = {} for _, g in ipairs((storage.goals[id] or {}).list or {}) do goals[#goals + 1] = g.id .. ' ' .. tostring(g.item) .. ' ' .. g.status end ",
    "local queue = {} for _, t in ipairs((storage.tasks[id] or {}).list or {}) do queue[#queue + 1] = t.id .. ' ' .. tostring(t.title) .. ' ' .. t.status end ",
    "out.engineers[tostring(id)] = {name = rec.name, owner = rec.owner, number = rec.number, unit = alive and e.unit_number or nil, ",
    "job = rec.job and rec.job.describe or '', crafting = alive and e.crafting_queue_size or 0, goals = goals, queue = queue, ",
    "keep_busy = (storage.keep_busy or {})[id] == true, chat = (storage.chat_log or {})[id] or {}, pings = #((storage.pings or {})[id] or {}), ",
    "corpses = alive and #e.surface.find_entities_filtered{type = 'character-corpse'} or 0, ",
    // (The app's cheats setting: by owner until 0.2.79, on the engineer since.)
    "cheats = (rec.app_cheats or ((storage.options or {})[rec.owner] or {}).cheats) == true} end ",
    "for code, p in pairs(storage.pairing) do out.pairing[code] = p.app end rcon.print(helpers.table_to_json(out))",
);

async fn lua(server: &Server, code: &str) -> R<String> {
    Ok(server
        .mod_lua(&format!("{PRELUDE} {code}"))
        .await?
        .trim()
        .to_string())
}

async fn records(server: &Server) -> R<Value> {
    let text = lua(server, RECORDS).await?;
    serde_json::from_str(&text).map_err(|e| format!("[{CASE}] records ({e}): {text}"))
}

/// A tool of engineer `id`, through its owner's app: its result.
async fn tool(app: &Game, id: i64, name: &str, args: Value) -> R<Value> {
    Ok(app
        .call("tool", json!({"name": name, "args": args, "engineer": id}))
        .await
        .map_err(|e| format!("[{CASE}] {name} of engineer {id}: {e}"))?["result"]
        .clone())
}

/// What each owner can ask about each engineer.
async fn seen(server: &Server) -> R<Value> {
    let mut out = json!({"records": records(server).await?});
    for (id, app) in WHO {
        let app = server.game(app);
        for (name, args) in [
            ("goal", json!({"action": "status"})),
            ("queue", json!({"action": "list"})),
            ("memory", json!({"action": "list"})),
            ("inventory", json!({})),
            ("marks", json!({})),
        ] {
            out[format!("{name} {id}")] = tool(&app, id, name, args).await?;
        }
    }
    Ok(out)
}

/// The first thing `old` says that `new` doesn't say the same way. New fields are fine: a later release may tell more.
fn lost(old: &Value, new: &Value, at: &str) -> Option<String> {
    let differs = || Some(format!("{at}: was {old}, is {new}"));
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => a
            .iter()
            .filter(|(k, _)| !VOLATILE.contains(&k.as_str()))
            .find_map(|(k, v)| lost(v, b.get(k).unwrap_or(&Value::Null), &format!("{at}.{k}"))),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (x, y))| lost(x, y, &format!("{at}[{i}]"))),
        // (An empty Lua table may come out either way.)
        _ if listy(old.clone()) == listy(new.clone()) => None,
        _ => differs(),
    }
}

/// How many events of `kind` engineer `id` has been sent.
async fn events(server: &Server, id: i64, kind: &str) -> R<f64> {
    let n = lua(
        server,
        &format!(
            "local n = 0 for _, e in ipairs(storage.events) do if e.engineer == {id} and e.kind == '{kind}' then n = n + 1 end end rcon.print(n)"
        ),
    )
    .await?;
    n.parse().map_err(|_| format!("[{CASE}] events: {n}"))
}

async fn goal_status(server: &Server, id: i64, item: &str) -> R<String> {
    lua(
        server,
        &format!(
            "local out = 'none' for _, g in ipairs((storage.goals[{id}] or {{}}).list or {{}}) do if g.item == '{item}' then out = g.status end end rcon.print(out)"
        ),
    )
    .await
}

fn no_errors(server: &Server) -> R<()> {
    let errors = errors_in(&server.log());
    check!(CASE, errors.is_empty(), "no script error: {errors:?}");
    Ok(())
}

/// Builds the world with the old mod and saves it: what the save holds, and how many iron chests its build said it queued for Beta.
async fn build(server: &Server, save: &Path) -> R<(Value, u64)> {
    let (a, b) = (server.game("mig-a"), server.game("mig-b"));
    server.lua("rcon.print(1)").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-200,-200},{200,200}}}) do if e.type~='character' then e.destroy() end end ",
            "local t={} for x=-200,199 do for y=-200,199 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
            "for name,x in pairs({['iron-ore']=-40,['copper-ore']=-28,['coal']=-16,['stone']=-4}) do for i=0,7 do for j=0,7 do s.create_entity{name=name,position={x+i+0.5,-40+j+0.5},amount=5000} end end end ",
            "local eei=s.create_entity{name='electric-energy-interface',position={-12,-12},force='player'} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
            "s.create_entity{name='small-electric-pole',position={-10.5,-10.5},force='player'} ",
            "local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end ",
            "f.chart(s,{{-96,-96},{96,96}}) rcon.print('ready')",
        ))
        .await?;
    a.test_spawn(Some((0.0, 0.0)), None, Some(0)).await?;
    server
        .raw("mig-b", "test_pair", json!({"owner": 7}))
        .await?;
    a.test_engineer(0, 3, Some("Beta"), Some((20.0, 0.0)))
        .await?;
    a.test_engineer(7, 9, Some("Gamma"), Some((40.0, 40.0)))
        .await?;
    lua(
        server,
        "for _, id in pairs({0, 3, 9}) do local e = storage.engineers[id].entity for n, k in pairs({['iron-plate'] = 1500, ['copper-plate'] = 800, wood = 80, coal = 100, ['iron-gear-wheel'] = 100, stone = 100}) do e.insert{name = n, count = k} end end rcon.print(1)",
    )
    .await?;

    // Beta's goal first, alone, until it is complete with its machines standing.
    tool(
        &a,
        3,
        "goal",
        json!({"item": "iron-gear-wheel", "per_minute": 30}),
    )
    .await?;
    server.lua("game.speed=10 rcon.print(1)").await?;
    server
        .until("Beta's gear goal to complete", 300.0, async || {
            Ok((goal_status(server, 3, "iron-gear-wheel").await? == "COMPLETE").then_some(()))
        })
        .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;

    // Two science goals of Beta's that its owner cancelled: keep-busy leaves those packs alone (`left_alone`).
    for pack in CANCELLED {
        let goal = tool(&a, 3, "goal", json!({"item": pack, "per_minute": 5})).await?;
        let id = if goal["id"].is_null() {
            &goal["goal"]
        } else {
            &goal["id"]
        };
        tool(&a, 3, "goal", json!({"action": "cancel", "id": id})).await?;
        check_eq!(
            CASE,
            goal_status(server, 3, pack).await?,
            "CANCELLED",
            "{pack}: {goal}"
        );
    }

    // Alpha's memory: chests by role, a vehicle, a place, an order.
    lua(
        server,
        "local s = game.surfaces[1] local f = game.forces.player for _, c in ipairs({{'steel-chest', 6.5, 6.5}, {'wooden-chest', 8.5, 6.5}}) do s.create_entity{name = c[1], position = {c[2], c[3]}, force = f} end s.create_entity{name = 'car', position = {10, 12}, force = f} rcon.print(1)",
    )
    .await?;
    for args in [
        json!({"action": "chest", "x": 6, "y": 6, "role": "storage"}),
        json!({"action": "chest", "x": 8, "y": 6, "role": "build"}),
        json!({"action": "vehicle", "x": 10, "y": 12, "name": "my car"}),
        json!({"action": "place", "name": "main base", "x": 0, "y": 5}),
        json!({"action": "order", "text": "keep 50 repair packs"}),
    ] {
        tool(&a, 0, "memory", args).await?;
    }
    // Pings, shared chat and a waiting pairing code.
    server.command(&format!("/aie {}", json!({"op": "test_chat", "app": "mig-a", "index": 0, "name": "Owner", "text": "look [gps=3,4]"}))).await?;
    lua(server, "mod('marks').record({index = 7, name = 'Seven', force = game.forces.player, surface = game.surfaces[1]}, '[gps=9,9]', 7) storage.chat_log[0] = {{who='Owner',by=0,text='hello'},{who='Test engineer',text='hello owner',color='0.6,0.85,1'}} storage.chat_log[9] = {{who='Seven',by=7,text='hi'}} rcon.print(1)").await?;
    server.game("mig-c").pair("123456").await?;

    // Gamma: a goal nothing here can supply, then a death far from home and the respawn that sets off back to the corpse.
    let asked = tool(&b, 9, "goal", json!({"item": "raw-fish"})).await?;
    println!("Gamma's goal: {asked}");
    server
        .until("Gamma's fish goal to block", 60.0, async || {
            Ok((goal_status(server, 9, "raw-fish").await? == "BLOCKED").then_some(()))
        })
        .await?;
    lua(
        server,
        "local e = storage.engineers[9].entity e.teleport({150, 150}) e.die() rcon.print(1)",
    )
    .await?;
    let back = lua(
        server,
        "local n = mod('engineer').respawn_dead(function() return {connected = true, controller_type = defines.controllers.character, surface = game.surfaces[1], force = game.forces.player, color = {1, 1, 1}, index = 7, name = 'Seven'} end) rcon.print(n)",
    )
    .await?;
    check_eq!(CASE, back, "1", "Gamma respawned");
    server
        .until("Gamma to set off for its corpse", 60.0, async || {
            let job = lua(
                server,
                "local j = storage.engineers[9].job rcon.print(j and j.describe or '')",
            )
            .await?;
            Ok((!job.is_empty()).then_some(()))
        })
        .await?;

    // Delta's mall, planned where no wood grows and nothing of it up yet: an old version's plan is of wooden chests.
    a.test_engineer(0, 11, Some("Delta"), Some((-40.0, 40.0)))
        .await?;
    lua(
        server,
        "local rec = storage.engineers[11] for n, k in pairs({['iron-chest'] = 20, ['medium-electric-pole'] = 20, ['iron-plate'] = 400, ['copper-plate'] = 200}) do rec.entity.insert{name = n, count = k} end mod('goals').add_mall(rec, 'PLAYER') rcon.print(1)",
    )
    .await?;
    server
        .until("Delta's mall to be planned", 120.0, async || {
            let n = lua(
                server,
                "local g = storage.goals[11].list[1] rcon.print(g.block and not g.block.placed and 1 or 0)",
            )
            .await?;
            Ok((n == "1").then_some(()))
        })
        .await?;

    // Beta crafts by hand; Alpha has a goal of its own running, a queue and keep-busy. Saved while all of it is under way.
    tool(
        &a,
        0,
        "goal",
        json!({"item": "electronic-circuit", "per_minute": 15}),
    )
    .await?;
    // (The gear goal has used a share of Beta's plates that differs from run to run and between releases.)
    lua(
        server,
        "storage.engineers[3].entity.insert{name = 'iron-plate', count = 1500} rcon.print(1)",
    )
    .await?;
    let craft = tool(
        &a,
        3,
        "craft",
        json!({"recipe": "iron-chest", "count": 150}),
    )
    .await?;
    let queued = craft["crafting"].as_u64().unwrap_or(0);
    check!(CASE, queued > 0, "Beta's hand-craft is queued: {craft}");
    for (x, y, title) in [
        (120, 0, "far east"),
        (120, 80, "south east"),
        (0, 0, "home"),
    ] {
        tool(
            &a,
            0,
            "queue",
            json!({"action": "add", "tool": "walk_to", "args": {"x": x, "y": y}, "title": title}),
        )
        .await?;
    }
    a.test_keep_busy(true).await?;
    server
        .until("Alpha's first walk to start", 30.0, async || {
            let task = lua(
                server,
                "local j = storage.engineers[0].job rcon.print(tostring(j and j.task))",
            )
            .await?;
            Ok((task != "nil").then_some(()))
        })
        .await?;
    server.lua("game.tick_paused=true rcon.print(1)").await?;
    // The owner's app offers cheats, last before the save: a release up to 0.2.79, and the first test builds of 0.3.0, keep that by
    // player, and every poll says it anew.
    let answer = a.poll_with(0, true, false).await?;
    no_errors(server)?;
    let before = seen(server).await?;
    check_eq!(
        CASE,
        before["records"]["engineers"]["0"]["cheats"],
        json!(true),
        "the app's setting is in the save: {answer}"
    );
    let r = &before["records"]["engineers"];
    println!("saved: {r}");
    let has = |id: &str, field: &str, text: &str| {
        r[id][field].as_array().is_some_and(|l| {
            l.iter()
                .any(|x| x.as_str().is_some_and(|x| x.ends_with(text)))
        })
    };
    check!(
        CASE,
        has("0", "goals", "electronic-circuit ACTIVE")
            && has("3", "goals", "iron-gear-wheel COMPLETE")
            && has("9", "goals", "raw-fish BLOCKED")
            && has("0", "queue", "far east running")
            && has("0", "queue", "home queued"),
        "a goal running, one complete, one blocked, a queue half done: {r}"
    );
    check!(
        CASE,
        num(&r["3"]["crafting"]) >= 1.0
            && r["9"]["job"] != json!("")
            && r["0"]["keep_busy"] == json!(true)
            && num(&r["9"]["corpses"]) >= 1.0,
        "crafting, the trip back to the corpse and keep-busy are under way: {r}"
    );
    server.keep_save(save).await?;
    Ok((before, queued))
}

/// Keep-busy never plans a pack whose goal the owner cancelled, also when an older release (without the mark) did the cancelling.
async fn left_alone(server: &Server) -> R<()> {
    let next = lua(
        server,
        "rcon.print(tostring((mod('goals').next_autonomous(storage.engineers[3], false, false))))",
    )
    .await?;
    check!(
        CASE,
        !CANCELLED.contains(&next.as_str()),
        "keep-busy would plan the cancelled {next} again"
    );
    Ok(())
}

async fn check_loaded(
    server: &Server,
    before: &Value,
    queued: u64,
    save: &Path,
    older: bool,
) -> R<Value> {
    let (a, b) = (server.game("mig-a"), server.game("mig-b"));
    server.lua("rcon.print(1)").await?;
    server.lua("game.tick_paused=true rcon.print(1)").await?;
    let after = seen(server).await?;
    if let Some(what) = lost(before, &after, "") {
        return Err(format!("[{CASE}] the loaded save says otherwise at {what}"));
    }
    left_alone(server).await?;
    let moved = lua(
        server,
        "rcon.print(tostring(storage.options == nil and storage.engineers[0].app_cheats == true))",
    )
    .await?;
    check!(
        CASE,
        moved == "true",
        "the setting is on the engineer, as this build keeps it (on_configuration_changed ran, though the version may be the same): {moved}"
    );
    let marked = lua(
        server,
        "rcon.print(tostring(storage.goals[11].list[1].old_plan))",
    )
    .await?;
    check!(
        CASE,
        !older || marked == "true",
        "a plan from before the parts were chosen is marked: {marked}"
    );
    check!(
        CASE,
        a.hello().await?["paired"] == json!(true) && b.hello().await?["paired"] == json!(true),
        "both apps stay paired"
    );
    server
        .lua("game.tick_paused=false game.speed=10 rcon.print(1)")
        .await?;
    server
        .until("Beta's hand-crafting to finish", 240.0, async || {
            let n = lua(
                server,
                "rcon.print(storage.engineers[3].entity.get_item_count('iron-chest'))",
            )
            .await?;
            Ok((n.parse::<u64>().is_ok_and(|n| n >= queued)).then_some(()))
        })
        .await?;
    server
        .until("Gamma to take back its corpse", 240.0, async || {
            Ok((events(server, 9, "corpse_recovered").await? > 0.0).then_some(()))
        })
        .await?;
    server
        .until("Alpha's queue to run out", 300.0, async || {
            Ok((events(server, 0, "queue_done").await? > 0.0).then_some(()))
        })
        .await?;
    check_eq!(
        CASE,
        events(server, 0, "task_failed").await?,
        0.0,
        "no task of the queue failed"
    );
    check_eq!(
        CASE,
        goal_status(server, 3, "iron-gear-wheel").await?,
        "COMPLETE".to_string(),
        "the complete goal stays complete"
    );
    check_eq!(
        CASE,
        goal_status(server, 9, "raw-fish").await?,
        "BLOCKED".to_string(),
        "the blocked goal stays blocked"
    );
    server
        .until("Alpha's circuit goal to complete", 600.0, async || {
            no_errors(server)?;
            Ok((goal_status(server, 0, "electronic-circuit").await? == "COMPLETE").then_some(()))
        })
        .await?;
    crate::suites::util::without_kits(server, CASE).await?;
    // Ten game minutes of keep-busy.
    let tick = async || -> R<u64> {
        let t = lua(server, "rcon.print(game.tick)").await?;
        t.parse().map_err(|_| format!("[{CASE}] tick: {t}"))
    };
    let end = tick().await? + 10 * 3600;
    server
        .until("ten game minutes of keep-busy", 900.0, async || {
            no_errors(server)?;
            Ok((tick().await? >= end).then_some(()))
        })
        .await?;
    no_errors(server)?;
    server
        .lua("game.tick_paused=true game.speed=1 rcon.print(1)")
        .await?;
    let last = seen(server).await?;
    server.keep_save(save).await?;
    Ok(last)
}

pub async fn run(session: &Session, old_mod: PathBuf, old_ref: &str) -> R<()> {
    let only = crate::case::selector("CASE");
    let wanted = |name| only.as_deref().is_none_or(|o| o == name);
    // (0.2.78 refuses the two orders instead of fetching, and has no corpse table.)
    let since_79 = old_mod.join("scripts/crew/deaths.lua").exists();
    if wanted("fetch") {
        if since_79 {
            fetch::run(session, old_mod.clone()).await?;
        } else {
            println!("fetch: skipped, {old_ref} doesn't fetch for those orders");
        }
    }
    if wanted("mend") {
        mend::run(session, old_mod.clone()).await?;
    }
    // (The works, and with them a lost part left to the robots, came after 0.2.79: an older save has none.)
    if wanted("robotsleft") {
        if old_mod.join("scripts/knowledge/parts.lua").exists() {
            robots::run(session, old_mod.clone()).await?;
        } else {
            println!("robotsleft: skipped, {old_ref} keeps no works");
        }
    }
    if wanted("stopmarks") {
        if since_79 {
            stop::run(session, old_mod.clone()).await?;
        } else {
            println!("stopmarks: skipped, {old_ref} has no corpse table");
        }
    }
    if wanted("putmarks") {
        putmarks::run(session, old_mod.clone()).await?;
    }
    // (Arming in stages, and with it these two saves, came with 0.2.80.)
    if wanted("arming") {
        if old_mod.join("scripts/combat/sally.lua").exists() {
            arming::run(session, old_mod.clone()).await?;
        } else {
            println!("arming: skipped, {old_ref} doesn't arm in stages");
        }
    }
    if let Some(name @ ("arming" | "fetch" | "mend" | "robotsleft" | "stopmarks" | "putmarks")) =
        only.as_deref()
    {
        println!("Migration test passed: {name} only ({old_ref}).");
        return Ok(());
    }
    let keep = crate::case::selector("KEEP_SAVES").is_some();
    let save1 = OwnSave::new("migration-save-1")?.keep(keep);
    let save2 = OwnSave::new("migration-save-2")?.keep(keep);
    let older = !old_mod.join("scripts/production/goal_kit.lua").exists();
    let mut o = StartOptions::port(ports::MIGRATION);
    o.mod_dir = Some(old_mod);
    let (mut before, mut queued) = (Value::Null, 0);
    session
        .server(o, async |server: &Server| {
            (before, queued) = build(server, &save1).await?;
            Ok(())
        })
        .await?;
    let mut o = StartOptions::port(ports::MIGRATION_2);
    o.save = Some(save1.to_path_buf());
    let mut last = Value::Null;
    session
        .server(o, async |server: &Server| {
            // (A release before the mall chose its parts saved none.)
            last = check_loaded(server, &before, queued, &save2, older).await?;
            Ok(())
        })
        .await?;
    let mut o = StartOptions::port(ports::MIGRATION_3);
    o.save = Some(save2.to_path_buf());
    o.mod_version = Some("0.2.99".into());
    session
        .server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            let again = seen(server).await?;
            if let Some(what) = lost(&last, &again, "") {
                return Err(format!("[{CASE}] a second version change altered {what}"));
            }
            no_errors(server)
        })
        .await?;
    println!(
        "Migration test passed (current mod {} loading a {old_ref} save).",
        std::fs::read_to_string(root().join("mod/info.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v["version"].as_str().map(String::from))
            .unwrap_or_default()
    );
    Ok(())
}
