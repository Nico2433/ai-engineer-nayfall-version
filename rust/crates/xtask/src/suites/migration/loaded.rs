//! The old save loaded by the mod under test: what is checked then, and again.
use super::*;

pub(super) async fn check(server: &Server, ctx: &Ctx, built: &Built) -> R<(Value, Value)> {
    let before = &built.before;
    let (a, b, c) = (
        server.game("mig-a"),
        server.game("mig-b"),
        server.game("mig-c"),
    );
    let case = "migration/load";
    server.lua("rcon.print(1)").await?;
    // (Paused while loading is looked at: what it kept, before any job could end.)
    server.lua("game.tick_paused=true rcon.print('ok')").await?;
    let after = snapshot(server).await?;
    same_static(before, &after, "load")?;
    let identity = async || -> R<Value> {
        serde_json::from_str(&modl(server, IDENTITY).await?).map_err(|e| e.to_string())
    };
    if !ctx.load_old {
        check_eq!(
            case,
            identity().await?,
            json!({"schema": 2, "next": 8, "e": [{"key": 0, "id": 0, "owner": 0, "number": 1}, {"key": 7, "id": 7, "owner": 7, "number": 1}]}),
            "schema 2, ids kept from the owner keys, display numbers #1, the allocator above every key in use"
        );
        check_eq!(
            case,
            modl(server, "rcon.print(mod('engineer').allocate())")
                .await?
                .trim(),
            "8",
            "the next id is 8"
        );
    }
    let (ha, hb, hc, hunknown) = (
        a.hello().await?,
        b.hello().await?,
        c.hello().await?,
        server.game("nobody").hello().await?,
    );
    check!(
        case,
        ha["paired"] == json!(true) && hb["paired"] == json!(true),
        "both apps stay paired"
    );
    check_eq!(
        case,
        hc["paired"],
        json!(false),
        "the waiting code isn't a pairing"
    );
    check_eq!(
        case,
        hunknown["paired"],
        json!(false),
        "an unknown app isn't paired"
    );
    check_eq!(
        case,
        ha["pairing"],
        before["app_pairing"]["mig-a"],
        "A's pairing generation"
    );
    check_eq!(
        case,
        hb["pairing"],
        before["app_pairing"]["mig-b"],
        "B's pairing generation"
    );
    check_eq!(
        case,
        ha["protocol"],
        json!(if ctx.load_old { 6 } else { 8 }),
        "the protocol"
    );

    // The pending pairing code still pairs: an admin-less test can't /ai-pair, but the code is still held for 10 minutes.
    check_eq!(
        case,
        after["pairing"],
        json!({"123456": "mig-c"}),
        "the waiting code"
    );

    // Events and cursors: each app gets its own, from its own cursor, nothing else.
    let (poll_a, poll_b) = (a.poll(0).await?, b.poll(0).await?);
    let items = |p: &Value| p["items"].as_array().cloned().unwrap_or_default();
    let of_kind = |p: &Value, k: &str| {
        items(p)
            .into_iter()
            .filter(|i| i["kind"] == k)
            .collect::<Vec<_>>()
    };
    check_eq!(
        case,
        of_kind(&poll_a, "message")
            .iter()
            .map(|i| i["kind"].clone())
            .collect::<Vec<_>>(),
        vec![json!("message"), json!("message")],
        "A's two messages"
    );
    check_eq!(
        case,
        of_kind(&poll_b, "reminder")
            .iter()
            .map(|i| i["data"]["note"].clone())
            .collect::<Vec<_>>(),
        vec![json!("b-reminder-1"), json!("b-reminder-2")],
        "B's reminders"
    );
    check!(
        case,
        of_kind(&poll_a, "reminder").is_empty(),
        "A sees none of B's events"
    );
    check!(
        case,
        of_kind(&poll_b, "message").is_empty(),
        "B sees none of A's events"
    );
    let ids =
        |v: &[Value]| -> Vec<Value> { v.iter().map(|i| json!([i["id"], i["kind"]])).collect() };
    check_eq!(
        case,
        ids(&items(&poll_a))[..built.pre_a.len().min(items(&poll_a).len())].to_vec(),
        built.pre_a,
        "A's events are the ones it was sent before the save, same ids"
    );
    check_eq!(
        case,
        ids(&items(&poll_b))[..built.pre_b.len().min(items(&poll_b).len())].to_vec(),
        built.pre_b,
        "B's events likewise"
    );
    let cursor = of_kind(&poll_a, "message")[0]["id"].as_i64().unwrap_or(0);
    let rest = items(&a.poll(cursor).await?);
    let wanted: Vec<Value> = built
        .pre_a
        .iter()
        .filter(|p| p[0].as_i64().unwrap_or(0) > cursor)
        .cloned()
        .collect();
    check_eq!(
        case,
        ids(&rest)[..wanted.len().min(rest.len())].to_vec(),
        wanted,
        "a cursor kept in the middle of the stream resumes exactly after it"
    );
    check_match!(
        case,
        of_kind(&poll_a, "message")[1]["data"]["text"]
            .as_str()
            .unwrap_or(""),
        "^second \\(5,5\\) message \\[((NEW|earlier) ping[^\\]]* from Owner at \\(3,4\\)|Owner pinged \\(3,4\\) \\d+s ago)",
        "A's message carries its own ping, not B's"
    );
    check_eq!(
        case,
        und(&poll_a, "keep_busy"),
        undefined(),
        "no keep-busy flag"
    );
    check_eq!(case, poll_a["alive"], json!(true), "A alive");
    check_eq!(case, poll_b["alive"], json!(true), "B alive");
    check_eq!(case, poll_a["name"], json!("Test engineer"), "A's name");
    check_eq!(case, poll_b["name"], json!("Second engineer"), "B's name");
    // (Protocol 7 and 8 keep a model request in the roster, not in a poll; 8: each engineer's own.)
    let request_a = if ctx.load_old {
        und(&poll_a, "model_request")
    } else {
        und(&a.roster().await?, "default_request")
    };
    let roster_b = if ctx.load_old {
        Value::Null
    } else {
        b.roster().await?
    };
    check_eq!(case, request_a, undefined(), "A has no model request");
    // (An app-wide request of 0.2.40 is the default's request now: the engineers follow the default, so it is the same switch.)
    check_eq!(
        case,
        if ctx.load_old {
            poll_b["model_request"]["name"].clone()
        } else {
            roster_b["default_request"]["name"].clone()
        },
        json!("mini"),
        "B's request is kept"
    );
    if !ctx.load_old {
        check_eq!(
            case,
            vec![
                roster_b["default_model"].clone(),
                a.roster().await?["default_model"].clone()
            ],
            vec![json!("gpt"), json!("claude")],
            "the app's active model is its default; no engineer has a model of its own"
        );
        let rows = |r: &Value| -> Vec<Value> {
            r["engineers"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned()
                .collect()
        };
        check_eq!(
            case,
            rows(&roster_b)
                .iter()
                .map(|e| json!([und(e, "model_active"), und(e, "model_request")]))
                .collect::<Vec<_>>(),
            vec![json!([undefined(), undefined()])],
            "an engineer from before models follows the default"
        );
        check_eq!(
            case,
            rows(&roster_b)
                .iter()
                .map(|e| json!([e["id"], e["number"], e["name"]]))
                .collect::<Vec<_>>(),
            vec![json!([7, 1, "Second engineer"])],
            "B's roster: its one engineer"
        );
        // The engineer that was there before ids says so (the host adopts the old conversation only from that), and a cleared chat is counted.
        check_eq!(
            case,
            rows(&roster_b)
                .iter()
                .map(|e| json!([e["legacy"], e["clear_generation"]]))
                .collect::<Vec<_>>(),
            vec![json!([true, 0])],
            "a migrated engineer is legacy"
        );
    }

    // Protocol answers, normalized, match the committed fixture.
    let say_a = a.say("hello from the app").await?;
    let log_a = a.log("a terminal line").await?;
    let status_b = b.status("Thinking...").await?;
    let unpaired = server.game("nobody").poll(0).await?;
    let bad_tool = tool_json(&a.tool("no_such_tool", json!({})).await?);
    let world = a.world(json!({})).await?;
    let slim = |p: &Value| {
        let mut p = p.clone();
        if let Some(arr) = p["items"].as_array() {
            p["items"] = Value::Array(
                arr.iter()
                    .map(|i| json!({"kind": i["kind"], "id": i["id"], "tick": i["tick"]}))
                    .collect(),
            );
        }
        p
    };
    let mut world_keys: Vec<String> = world
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k.clone())
        .collect();
    world_keys.sort();
    let mut early = json!({
        "hello": {"a": ha, "b": hb, "c": hc, "unknown": hunknown},
        "pollA": slim(&poll_a), "pollB": slim(&poll_b),
        "unpaired": unpaired, "say": say_a, "log": log_a, "status": status_b, "badTool": bad_tool, "worldKeys": world_keys,
    });
    if !ctx.load_old {
        early["roster"] = a.roster().await?;
    }

    // Jobs go on to their ends: A's three queued walks in order, B's walk, neither engineer's job lost or crossed.
    let (mut fa, mut fb) = (
        Feed::new(server.game("mig-a")),
        Feed::new(server.game("mig-b")),
    );
    server
        .lua("game.tick_paused=false game.speed=4 rcon.print('ok')")
        .await?;
    let diag = async || {
        modl(
            server,
            concat!(
                "local o = {} for k, r in pairs(storage.engineers) do local j = r.job local w = j and (j.walk or (j.current and j.current.walk)) local q = (storage.tasks[r.id or k] or {}).list or {} local t = {} for _, x in ipairs(q) do t[#t + 1] = x.id .. ':' .. x.status end ",
                "o[#o + 1] = {owner = r.owner, job = j and j.describe, task = j and j.task, pos = r.entity.valid and (math.floor(r.entity.position.x) .. ',' .. math.floor(r.entity.position.y)) or 'dead', request = w and tostring(w.request), path = w and (w.path and #w.path or 0), tasks = t, tick = game.tick} end rcon.print(helpers.table_to_json(o))",
            ),
        )
        .await
        .unwrap_or_default()
    };
    macro_rules! waiting {
        ($what:expr, $secs:expr, $pred:expr) => {{
            let r = server
                .until($what, $secs, async || {
                    fa.poll().await?;
                    fb.poll().await?;
                    Ok(($pred(&fa, &fb)).then_some(()))
                })
                .await;
            if let Err(e) = &r {
                eprintln!(
                    "state when waiting for {}: {} events: a {} | b {}",
                    $what,
                    diag().await,
                    fa.kinds(),
                    fb.kinds()
                );
                return Err(e.clone());
            }
        }};
    }
    waiting!(
        "B's walk to finish (the path request that was outstanding at save)",
        120.0,
        |_: &Feed, fb: &Feed| fb.count("job_done") > 0
    );
    waiting!("A's queue to run out", 240.0, |fa: &Feed, _: &Feed| fa
        .count("queue_done")
        > 0);
    check_eq!(
        case,
        fa.field("task_done", "title"),
        vec![json!("far east"), json!("south east"), json!("home")],
        "A's queue ran in order"
    );
    check_eq!(case, fb.count("task_done"), 0, "B has no queue");
    println!("outstanding path requests at save: {}", built.outstanding);

    // Goals: each ledger still holds g1 and each engineer works its own (each app is told of its own goal, never the other's).
    waiting!(
        "both engineers' goals to report",
        360.0,
        |fa: &Feed, fb: &Feed| [fa, fb]
            .iter()
            .all(|f| f.count("goal_done") + f.count("goal_blocked") > 0)
    );
    let goal_events: Vec<Value> = [("a", &fa), ("b", &fb)]
        .iter()
        .flat_map(|(app, f)| {
            f.events
                .iter()
                .filter(|e| e["kind"].as_str().is_some_and(|k| k.starts_with("goal_")))
                .map(move |e| json!([app, e["kind"], e["data"]["goal"], e["data"]["item"]]))
        })
        .collect();
    println!("goal events: {}", Value::Array(goal_events.clone()));
    check!(
        case,
        goal_events.iter().all(|e| e[2] == "g1"),
        "g1 in both ledgers"
    );
    let goal_a = a
        .tool("goal", json!({"action": "status", "id": "g1"}))
        .await?;
    let goal_b = b
        .tool("goal", json!({"action": "status", "id": "g1"}))
        .await?;
    check!(case, goal_a.ok && goal_b.ok, "each app reads its own g1");
    check_eq!(
        case,
        goal_a.result["target_per_second"],
        json!(0.25),
        "A's rate"
    );
    check_eq!(
        case,
        goal_b.result["target_per_second"],
        json!(0.2),
        "B's rate"
    );
    // Owner isolation survives: A's tool sees A's engineer.
    let where_is = async |o: i64| -> R<Value> {
        serde_json::from_str(
            &modl(server, &format!("local r for _, x in pairs(storage.engineers) do if x.owner == {o} then r = x end end rcon.print(helpers.table_to_json({{x = r.entity.position.x, y = r.entity.position.y}}))")).await?,
        )
        .map_err(|e| e.to_string())
    };
    let near = |p: &Value, q: &Value| {
        ((num(&p["x"]) - num(&q["x"])).powi(2) + (num(&p["y"]) - num(&q["y"])).powi(2)).sqrt()
    };
    let obs_a =
        a.tool("observe", json!({"radius": 8})).await?.result["engineer"]["position"].clone();
    let obs_b =
        b.tool("observe", json!({"radius": 8})).await?.result["engineer"]["position"].clone();
    let (pos_a, pos_b) = (where_is(0).await?, where_is(7).await?);
    check!(
        case,
        near(&obs_a, &pos_a) < 5.0 && near(&obs_b, &pos_b) < 5.0,
        "each app's observe is its own engineer's ({obs_a} {pos_a} {obs_b} {pos_b})"
    );

    // Protocol answers, normalized, match the committed fixture (`stop` last: it pauses the queue).
    let stop_a = tool_json(&a.tool("stop", json!({})).await?);
    early["stop"] = stop_a;
    let protocol = normalize(&early, "");
    // Only `UPDATE_FIXTURES=1` regenerates the fixture; unset or empty compares; anything else is a mistake worth stopping for.
    let update = match crate::case::selector("UPDATE_FIXTURES").as_deref() {
        Some("1") => true,
        None => false,
        Some(other) => {
            return Err(format!(
                "UPDATE_FIXTURES={other:?}: only 1 regenerates the fixture (unset it to compare)"
            ));
        }
    };
    if update {
        if let Some(d) = ctx.fixture.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(
            &ctx.fixture,
            serde_json::to_string_pretty(&protocol).map_err(|e| e.to_string())? + "\n",
        )
        .map_err(|e| e.to_string())?;
        println!("wrote {}", ctx.fixture.display());
    } else {
        let expected: Value = serde_json::from_str(
            &std::fs::read_to_string(&ctx.fixture)
                .map_err(|e| format!("{}: {e}", ctx.fixture.display()))?,
        )
        .map_err(|e| e.to_string())?;
        check_eq!(
            "migration/fixture",
            protocol,
            expected,
            "protocol answers match {}",
            ctx.fixture.display()
        );
    }

    // One-engineer regressions on A (death and respawn, research, task refresh), then B stays itself.
    // (The `stop` above holds every walk to a corpse, later deaths' too, until the owner speaks: A is spoken to, as a player would.)
    a.test_message("carry on").await?;
    let unit_a = after["engineers"]["0"]["unit"].clone();
    modl(server, "local rec for _, r in pairs(storage.engineers) do if r.owner == 0 then rec = r end end rec.entity.insert{name='stone-brick',count=5} rec.entity.die() rcon.print('ok')").await?;
    server
        .until("A's death event", 30.0, async || {
            fa.poll().await?;
            fb.poll().await?;
            Ok((fa.count("engineer_died") > 0).then_some(()))
        })
        .await?;
    check!(
        case,
        fb.count("engineer_died") == 0,
        "B is not told of A's death"
    );
    check_eq!(case, a.poll(0).await?["alive"], json!(false), "A is dead");
    check_eq!(case, b.poll(0).await?["alive"], json!(true), "B is alive");
    let kit_before = snapshot(server).await?["engineers"]["0"]["kit"].clone();
    a.test_spawn(Some((0.0, 0.0)), None, None).await?; // the respawn of an owner with no player
    let respawned = snapshot(server).await?;
    check!(
        case,
        respawned["engineers"]["0"]["unit"] != unit_a,
        "a new body"
    );
    check_eq!(
        case,
        respawned["engineers"]["0"]["name"],
        json!("Test engineer"),
        "same name"
    );
    check_eq!(
        case,
        list(&respawned["goals"]["0"])
            .iter()
            .map(|g| g["id"].clone())
            .collect::<Vec<_>>(),
        vec![json!("g1")],
        "its goals survive the respawn"
    );
    check!(
        case,
        kit_before.as_object().is_none_or(|k| k.is_empty())
            && respawned["engineers"]["0"]["kit"]
                .get("burner-mining-drill")
                .is_none(),
        "a respawn is not a second kit"
    );
    let trip = server
        .until("the corpse trip", 90.0, async || {
            fa.poll().await?;
            fb.poll().await?;
            Ok((fa.count("corpse_recovered") > 0).then_some(()))
        })
        .await;
    if trip.is_err() {
        let why = modl(server, "for _, r in pairs(storage.engineers) do if r.owner == 0 then local e, c = r.entity, (r.corpses or {})[1] \
            rcon.print(helpers.table_to_json({stopped = mod('stopped').holds(r, 'corpse'), forgotten = r.corpse_forgotten or false, job = r.job and r.job.kind, \
            body = e ~= nil and e.valid, vehicle = e ~= nil and e.valid and e.vehicle ~= nil, corpses = #(r.corpses or {}), next_check = c and c.next_check, \
            unsafe_said = c and c.warned or false, full = c and c.full or false, tick = game.tick})) end end").await?;
        check!(
            case,
            false,
            "no walk back to the corpse ({trip:?}); what the engineer has: {why}"
        );
    }
    check!(
        case,
        num(&snapshot(server).await?["engineers"]["0"]["kit"]["stone-brick"]) >= 5.0,
        "the corpse's items are back"
    );
    server.lua("game.forces.player.technologies['logistic-science-pack'].researched=true rcon.print('ok')").await?;
    server
        .until("research_finished for both apps", 30.0, async || {
            fa.poll().await?;
            fb.poll().await?;
            Ok(
                (fa.count("research_finished") > 0 && fb.count("research_finished") > 0)
                    .then_some(()),
            )
        })
        .await?;
    let refreshed = modl(server, "local B = mod('bridge') for k in pairs(storage.engineers) do B.refresh_tasks(k) end rcon.print('ok')").await?;
    check_eq!(
        case,
        refreshed.trim(),
        "ok",
        "refreshing tasks views with no window open"
    );
    a.test_keep_busy(false).await?;

    same_goals_and_chat(before, &snapshot(server).await?)?;
    server
        .lua("game.tick_paused=true game.speed=1 rcon.print('ok')")
        .await?;
    server.keep_save(&ctx.save2).await?;
    let snap = snapshot(server).await?;
    let ident = if ctx.load_old {
        Value::Null
    } else {
        identity().await?
    };
    Ok((snap, ident))
}

// ---------------------------------------------------------------------------------------------------------------------
// 3. Loading the result again under another version changes nothing.
pub(super) async fn again(server: &Server, ctx: &Ctx, first: &Value, ident: &Value) -> R<()> {
    server.lua("rcon.print(1)").await?;
    // (The save is a paused one: nothing runs between the load and this look, so bodies and what they carry are compared as they are.)
    let second = snapshot(server).await?;
    same_static(first, &second, "second configuration change")?;
    // The roster, keys and record shapes themselves are the migration's business: the code under test says so.
    let shape = modl(server, "local o = {} for k, r in pairs(storage.engineers) do o[#o + 1] = {key = k, id = r.id, owner = r.owner} end table.sort(o, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))").await?;
    println!(
        "engineer keys after two configuration changes: {}",
        shape.trim()
    );
    if !ctx.load_old {
        let now: Value =
            serde_json::from_str(&modl(server, IDENTITY).await?).map_err(|e| e.to_string())?;
        check_eq!(
            "migration/again",
            now,
            *ident,
            "the second configuration change leaves schema, ids, numbers and the allocator alone"
        );
        check_eq!(
            "migration/again",
            modl(server, "rcon.print(mod('engineer').allocate())")
                .await?
                .trim(),
            "9",
            "the next id is 9: none is given twice"
        );
    }
    Ok(())
}
