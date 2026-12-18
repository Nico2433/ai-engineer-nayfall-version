//! Engineer ids are not owner indices (former scripts/test-engineer-ids.ts). Two owners (player indices 3 and 7) whose engineers carry the
//! swapped ids (owner 3's engineer is #7, owner 7's is #3), so any place that mixes an owner up with an id sends something to the
//! wrong app: events, task queues, goal ledgers, pings, models, chat, death, the AI's turns. Then a configuration change on a save
//! with those records changes nothing, and ids stay monotonic (docs/plans/multi-engineer.md, step 2).
use super::util::{Feed, modj, modl, num, und, undefined};
use crate::game::Game;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_session("engineer-ids", async |s: &Session| {
        let save = root().join(".local").join("ids-save.zip");
        std::fs::create_dir_all(save.parent().expect("a parent")).map_err(|e| e.to_string())?;
        let _remove = RemoveOnDrop(save.clone());
        let shape = std::cell::RefCell::new(Value::Null);
        s.server(
            StartOptions::port(ports::ENGINEER_IDS),
            async |server: &Server| {
                let v = first(server, &save).await?;
                *shape.borrow_mut() = v;
                Ok(())
            },
        )
        .await?;
        // A configuration change on this save: the same records, keys, ledgers and queues.
        let mut again = StartOptions::port(ports::ENGINEER_IDS_2);
        again.save = Some(save.clone());
        again.mod_version = Some("0.2.43".into());
        let before = shape.borrow().clone();
        s.server(again, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            check_eq!(
                "ids/config-change",
                shape_of(server).await?,
                before,
                "a configuration change leaves ids, owners and ledgers alone"
            );
            Ok(())
        })
        .await?;
        println!("Engineer ids test passed.");
        Ok(())
    })
    .await
}

struct RemoveOnDrop(std::path::PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn shape_of(server: &Server) -> R<Value> {
    modj(
        server,
        concat!(
            "local o = {engineers = {}, next = storage.next_engineer, schema = storage.schema, goals = {}, tasks = {}, pings = {}} for k, r in pairs(storage.engineers) do o.engineers[tostring(k)] = {id = r.id, owner = r.owner, number = r.number, name = r.name} end ",
            "for k, b in pairs(storage.goals) do local l = {} for _, g in ipairs(b.list) do l[#l + 1] = g.id .. g.item end if #l > 0 then o.goals[tostring(k)] = l end end ",
            "for k, q in pairs(storage.tasks) do local l = {} for _, t in ipairs(q.list) do l[#l + 1] = t.id .. t.title .. t.status end if #l > 0 then o.tasks[tostring(k)] = l end end ",
            "for k, p in pairs(storage.pings) do o.pings[tostring(k)] = #p end rcon.print(helpers.table_to_json(o))",
        ),
    )
    .await
}

async fn raw_ok(server: &Server, app: &str, op: &str, payload: Value) -> R<Value> {
    let r = server.raw(app, op, payload).await?;
    check!("ids/raw", r["ok"] == json!(true), "{op}: {r}");
    Ok(r)
}

/// A call's payload as a refusal test sends it: `None` leaves the field out.
fn scoped(
    session: &Value,
    engineer: Option<i64>,
    extra: &Value,
    pairing: Option<i64>,
    protocol: Option<i64>,
) -> Value {
    let mut p = json!({"session": session});
    if let Some(x) = protocol {
        p["protocol"] = json!(x);
    }
    if let Some(x) = pairing {
        p["pairing"] = json!(x);
    }
    if let Some(x) = engineer {
        p["engineer"] = json!(x);
    }
    for (k, v) in extra.as_object().into_iter().flatten() {
        p[k] = v.clone();
    }
    p
}

async fn error_of(g: &Game, op: &str, p: Value) -> R<String> {
    Ok(g.raw_call(op, p).await?["error"]
        .as_str()
        .unwrap_or("")
        .to_string())
}

async fn observed(g: &Game) -> R<Value> {
    Ok(g.tool("observe", json!({"radius": 8})).await?.result["engineer"]["position"].clone())
}

async fn json_state(server: &Server) -> R<Value> {
    modj(
        server,
        "local o = {} for id, r in pairs(storage.engineers) do o[tostring(id)] = {job = r.job ~= nil, pings = #(storage.pings[id] or {}), turn = (storage.ai_turn or {})[id]} end rcon.print(helpers.table_to_json(o))",
    )
    .await
}

async fn first(server: &Server, save: &std::path::Path) -> R<Value> {
    let a = server.game("ids-a");
    let b = server.game("ids-b");
    let (mut fa, mut fb) = (
        Feed::new(server.game("ids-a")),
        Feed::new(server.game("ids-b")),
    );
    server.lua("rcon.print(1)").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-120,-120},{120,120}}}) do e.destroy() end ",
            "local t={} for x=-120,119 do for y=-120,119 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
            "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end ",
            "local eei=s.create_entity{name='electric-energy-interface',position={-12,-12},force='player'} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
            "s.create_entity{name='small-electric-pole',position={-10.5,-10.5},force='player'} ",
            "local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end rcon.print('ok')",
        ))
        .await?;
    raw_ok(server, "ids-a", "test_pair", json!({"owner": 3})).await?;
    raw_ok(server, "ids-b", "test_pair", json!({"owner": 7})).await?;
    let ea = a
        .test_engineer(3, 7, Some("Engineer of 3"), Some((0.0, 0.0)))
        .await?;
    let eb = b
        .test_engineer(7, 3, Some("Engineer of 7"), Some((30.0, 30.0)))
        .await?;
    check_eq!(
        "ids/identity",
        vec![
            ea["id"].clone(),
            ea["owner"].clone(),
            eb["id"].clone(),
            eb["owner"].clone()
        ],
        vec![json!(7), json!(3), json!(3), json!(7)],
        "records carry their own id and owner"
    );
    check!(
        "ids/identity",
        server
            .raw("ids-a", "test_engineer", json!({"owner": 3, "id": 7}))
            .await?["ok"]
            == json!(false),
        "an id is not given twice, not even to its own owner"
    );
    check!(
        "ids/identity",
        server
            .raw("ids-a", "test_engineer", json!({"owner": 4, "id": 7}))
            .await?["ok"]
            == json!(false),
        "an id is not given twice"
    );
    let keys = modj(
        server,
        "local o = {} for k, r in pairs(storage.engineers) do o[#o + 1] = {key = k, id = r.id, owner = r.owner, number = r.number} end table.sort(o, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    check_eq!(
        "ids/identity",
        keys,
        json!([{"key": 3, "id": 3, "owner": 7, "number": 1}, {"key": 7, "id": 7, "owner": 3, "number": 1}]),
        "storage.engineers[id], numbers #1"
    );
    modl(server, "for _, r in pairs(storage.engineers) do r.entity.insert{name='iron-plate',count=600} r.entity.insert{name='copper-plate',count=600} r.entity.insert{name='wood',count=40} end rcon.print('ok')").await?;

    // Who is who, by app.
    let (pa, pb) = (a.poll(0).await?, b.poll(0).await?);
    check_eq!(
        "ids/who-is-who",
        vec![
            pa["name"].clone(),
            pb["name"].clone(),
            pa["alive"].clone(),
            pb["alive"].clone()
        ],
        vec![
            json!("Engineer of 3"),
            json!("Engineer of 7"),
            json!(true),
            json!(true)
        ],
        "poll names its own engineer"
    );
    let (ha, hb) = (a.hello().await?, b.hello().await?);
    check!(
        "ids/who-is-who",
        ha["paired"] == json!(true) && hb["paired"] == json!(true),
        "both paired"
    );
    let (oa, ob) = (observed(&a).await?, observed(&b).await?);
    let dist = |p: &Value, q: &Value| {
        ((num(&p["x"]) - num(&q["x"])).powi(2) + (num(&p["y"]) - num(&q["y"])).powi(2)).sqrt()
    };
    check!(
        "ids/who-is-who",
        dist(&oa, &ea["position"]) < 3.0,
        "A observes the engineer of owner 3 (#7)"
    );
    check!(
        "ids/who-is-who",
        dist(&ob, &eb["position"]) < 3.0,
        "B observes the engineer of owner 7 (#3)"
    );

    // Events go by engineer: an event of #7 is app A's (owner 3), one of #3 app B's, never by confusing 7 with the owner 7.
    modl(server, "local U = mod('util') U.emit(7, 'reminder', {note = 'for-id-7'}) U.emit(3, 'reminder', {note = 'for-id-3'}) rcon.print('ok')").await?;
    fa.poll().await?;
    fb.poll().await?;
    check_eq!(
        "ids/events",
        fa.field("reminder", "note"),
        vec![json!("for-id-7")],
        "A's reminder"
    );
    check_eq!(
        "ids/events",
        fb.field("reminder", "note"),
        vec![json!("for-id-3")],
        "B's reminder"
    );

    // Task queues and goal ledgers sit under the engineer's id.
    for (game, x, y, title) in [(&a, 20, 0, "a-walk"), (&b, 50, 30, "b-walk")] {
        let q = game
            .tool(
                "queue",
                json!({"tool": "walk_to", "args": {"x": x, "y": y}, "title": title}),
            )
            .await?;
        check!("ids/ledgers", q.ok, "queue {title}: {}", q.error);
    }
    let ga = a
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 15}),
        )
        .await?;
    let gb = b
        .tool("goal", json!({"item": "iron-gear-wheel", "per_minute": 12}))
        .await?;
    check!(
        "ids/ledgers",
        ga.ok && gb.ok,
        "goals: {} {}",
        ga.error,
        gb.error
    );
    let held = modj(
        server,
        "rcon.print(helpers.table_to_json({t7 = storage.tasks[7].list[1].title, t3 = storage.tasks[3].list[1].title, g7 = storage.goals[7].list[1].item, g3 = storage.goals[3].list[1].item, none = (storage.goals[0] or storage.tasks[0] or storage.tasks[1]) ~= nil}))",
    )
    .await?;
    check_eq!(
        "ids/ledgers",
        held,
        json!({"t7": "a-walk", "t3": "b-walk", "g7": "electronic-circuit", "g3": "iron-gear-wheel", "none": false}),
        "ledgers and queues under the engineer's id"
    );
    server
        .until("both queues to finish", 90.0, async || {
            fa.poll().await?;
            fb.poll().await?;
            Ok((fa.count("queue_done") > 0 && fb.count("queue_done") > 0).then_some(()))
        })
        .await?;
    check_eq!(
        "ids/ledgers",
        fa.field("task_done", "title"),
        vec![json!("a-walk")],
        "A's task"
    );
    check_eq!(
        "ids/ledgers",
        fb.field("task_done", "title"),
        vec![json!("b-walk")],
        "B's task"
    );
    let status = async |g: &Game| {
        g.tool("goal", json!({"action": "status", "id": "g1"}))
            .await
            .map(|r| r.result)
    };
    check_eq!(
        "ids/ledgers",
        status(&a).await?["item"],
        json!("electronic-circuit"),
        "A's g1"
    );
    check_eq!(
        "ids/ledgers",
        status(&b).await?["item"],
        json!("iron-gear-wheel"),
        "B's g1 (the same local id, another ledger)"
    );
    server
        .until("each engineer to work on its own goal", 240.0, async || {
            let r = modj(server, "local o = {} for id, r in pairs(storage.engineers) do o[tostring(id)] = tostring(r.job and r.job.auto and r.job.auto.goal_id) end rcon.print(helpers.table_to_json(o))").await?;
            Ok((r["7"] == "g1" && r["3"] == "g1").then_some(()))
        })
        .await?;
    let built = modj(server, "local o = {} for id, r in pairs(storage.engineers) do local g = storage.goals[id].list[1] o[tostring(id)] = g.item end rcon.print(helpers.table_to_json(o))").await?;
    check_eq!(
        "ids/ledgers",
        built,
        json!({"7": "electronic-circuit", "3": "iron-gear-wheel"}),
        "each works its own goal"
    );

    // Pings: kept for an engineer by id, listed by its own app only.
    modl(
        server,
        "local K = mod('marks') local who = {index = 3, name = 'Three', force = game.forces.player, surface = game.surfaces[1]} K.record(who, '[gps=5,5]', 7) rcon.print('ok')",
    )
    .await?;
    let marks_a = a.tool("marks", json!({})).await?.result;
    let marks_b = b.tool("marks", json!({})).await?.result;
    let by: Vec<Value> = marks_a["pings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| p["by"].clone())
        .collect();
    check_eq!(
        "ids/pings",
        by,
        vec![json!("Three")],
        "A has the ping its owner sent to it"
    );
    check_eq!(
        "ids/pings",
        und(&marks_b, "pings"),
        undefined(),
        "B has none"
    );

    // Models by app; the AI's turn by engineer (B's poll saying it is thinking doesn't touch A's).
    check!(
        "ids/models",
        b.models(json!({"catalog": [{"name": "gpt", "label": "GPT"}, {"name": "mini", "label": "Mini"}], "default": "gpt"})).await?["ok"] == json!(true),
        "B publishes its models"
    );
    let answer = raw_ok(
        server,
        "ids-b",
        "test_model",
        json!({"as": 7, "name": "mini"}),
    )
    .await?["answer"]
        .as_str()
        .unwrap_or("")
        .to_string();
    check_match!("ids/models", answer, "(?i)switching to Mini", "B's choice");
    check_eq!(
        "ids/models",
        und(&a.roster().await?["engineers"][0], "model_request"),
        undefined(),
        "A's roster has no model request"
    );
    let turns = async || {
        modj(server, "rcon.print(helpers.table_to_json({a = storage.ai_turn[7] or -1, b = storage.ai_turn[3] or -1, tick = game.tick}))").await
    };
    let before = turns().await?;
    server
        .until("some game time to pass", 10.0, async || {
            Ok((num(&turns().await?["tick"]) > num(&before["tick"]) + 30.0).then_some(()))
        })
        .await?;
    check_eq!(
        "ids/models",
        b.roster().await?["engineers"][0]["model_request"]["name"],
        json!("mini"),
        "B's roster carries the request of its engineer (app scope, not a poll)"
    );
    b.poll_with(0, false, true).await?;
    let after = turns().await?;
    check_eq!(
        "ids/turns",
        after["a"],
        before["a"],
        "B thinking doesn't touch engineer #7's turn (owner 3's)"
    );
    check!(
        "ids/turns",
        num(&after["b"]) > num(&before["b"]),
        "it is engineer #3's turn"
    );

    // Protocol 7's refusals, before anything happens: a call names the protocol, the pairing generation and an engineer of the app's
    // owner. Each app's roster lists only its owner's engineers.
    let (roster_a, roster_b) = (a.roster().await?, b.roster().await?);
    let ids = |r: &Value| -> Vec<Value> {
        r["engineers"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| e["id"].clone())
            .collect()
    };
    check_eq!(
        "ids/refusals",
        vec![ids(&roster_a), ids(&roster_b)],
        vec![vec![json!(7)], vec![json!(3)]],
        "each roster lists its own owner's engineers"
    );
    check_eq!(
        "ids/refusals",
        roster_a["owner_index"],
        json!(3),
        "A's owner"
    );
    let generation = roster_a["pairing"].as_i64().unwrap_or(-1);
    let hello0 = a.hello().await?;
    let session = hello0["session"].clone();
    let untouched = json_state(server).await?.to_string();
    let ops: [(&str, Value); 7] = [
        ("poll", json!({"after": 0})),
        ("world", json!({})),
        ("tips", json!({})),
        (
            "tool",
            json!({"name": "walk_to", "args": {"x": 60, "y": 60}}),
        ),
        ("say", json!({"text": "from the wrong app"})),
        ("status", json!({"text": "Thinking..."})),
        ("log", json!({"text": "a line"})),
    ];
    for (op, extra) in &ops {
        let case = "ids/refusals";
        let foreign = a
            .raw_call(
                op,
                scoped(&session, Some(3), extra, Some(generation), Some(8)),
            )
            .await?;
        check!(
            case,
            foreign["ok"] == json!(false),
            "{op} for another owner's engineer is refused"
        );
        check_match!(
            case,
            foreign["error"].as_str().unwrap_or(""),
            "^Not your engineer",
            "{op}"
        );
        check_match!(
            case,
            error_of(
                &a,
                op,
                scoped(&session, Some(999), extra, Some(generation), Some(8))
            )
            .await?,
            "^Not your engineer",
            "{op}: an engineer nobody has"
        );
        check_match!(
            case,
            error_of(
                &a,
                op,
                scoped(&session, None, extra, Some(generation), Some(8))
            )
            .await?,
            "^Not your engineer",
            "{op}: no engineer named"
        );
        check_match!(
            case,
            error_of(
                &a,
                op,
                scoped(&session, Some(7), extra, Some(generation - 1), Some(8))
            )
            .await?,
            "^Stale pairing",
            "{op}: an older pairing generation"
        );
        check_match!(
            case,
            error_of(&a, op, scoped(&session, Some(7), extra, None, Some(8))).await?,
            "^Stale pairing",
            "{op}: no pairing generation"
        );
        check_match!(
            case,
            error_of(
                &a,
                op,
                scoped(&session, Some(7), extra, Some(generation), None)
            )
            .await?,
            "^Protocol mismatch",
            "{op}: no protocol"
        );
        check_match!(
            case,
            error_of(
                &a,
                op,
                scoped(&session, Some(7), extra, Some(generation), Some(7))
            )
            .await?,
            "^Protocol mismatch",
            "{op}: a protocol 7 app (refused cleanly)"
        );
        let mut other_save = scoped(&session, Some(7), extra, Some(generation), Some(8));
        other_save["session"] = json!("another-save");
        check_match!(
            case,
            error_of(&a, op, other_save).await?,
            "^Stale pairing",
            "{op}: a call for another save"
        );
        let mut no_save = scoped(&session, Some(7), extra, Some(generation), Some(8));
        no_save
            .as_object_mut()
            .expect("an object")
            .remove("session");
        check_match!(
            case,
            error_of(&a, op, no_save).await?,
            "^Stale pairing",
            "{op}: a call bound to no save"
        );
    }
    check_eq!(
        "ids/refusals",
        json_state(server).await?.to_string(),
        untouched,
        "refused calls changed nothing: B's engineer still has no job, no ping, no turn of its own"
    );
    for op in ["roster", "models"] {
        check_match!(
            "ids/refusals",
            error_of(
                &a,
                op,
                json!({"protocol": 8, "pairing": generation - 1, "session": session})
            )
            .await?,
            "^Stale pairing",
            "{op} under an old generation"
        );
        check_match!(
            "ids/refusals",
            error_of(&a, op, json!({"pairing": generation, "session": session})).await?,
            "^Protocol mismatch",
            "{op} with no protocol"
        );
    }
    let nobody = server.game("ids-nobody");
    check!(
        "ids/refusals",
        nobody
            .raw_call(
                "roster",
                json!({"protocol": 8, "pairing": 1, "session": session})
            )
            .await?["ok"]
            == json!(false),
        "an unpaired app has no roster"
    );
    check_eq!(
        "ids/refusals",
        nobody
            .raw_call("poll", json!({"protocol": 8, "session": session}))
            .await?,
        json!({"ok": true, "paired": false}),
        "an unpaired app's poll says so"
    );
    // The mod answers hello for any protocol, naming its own, so each side can refuse the other.
    check_eq!(
        "ids/refusals",
        nobody.raw_call("hello", json!({"protocol": 6})).await?["protocol"],
        json!(8),
        "hello names the mod's protocol"
    );
    check_eq!(
        "ids/refusals",
        a.raw_call(
            "poll",
            scoped(
                &session,
                Some(7),
                &json!({"after": 0}),
                Some(generation),
                Some(8)
            )
        )
        .await?["ok"],
        json!(true),
        "the right engineer, protocol and generation work"
    );

    // Events are bounded per engineer: one that floods loses its own oldest (and its app is told), never another's.
    modl(server, "local U = mod('util') for i = 1, 130 do U.emit(7, 'reminder', {note = 'flood-' .. i}) end rcon.print('ok')").await?;
    let flooded = a
        .raw_call(
            "poll",
            scoped(
                &session,
                Some(7),
                &json!({"after": 0}),
                Some(generation),
                Some(8),
            ),
        )
        .await?;
    let items = flooded["items"].as_array().cloned().unwrap_or_default();
    check!(
        "ids/overflow",
        items.len() <= 100 && flooded["overflow"] == json!(true),
        "the flooding engineer's stream is bounded and says so: {} {}",
        items.len(),
        flooded["overflow"]
    );
    check_eq!(
        "ids/overflow",
        items.last().map(|i| i["data"]["note"].clone()),
        Some(json!("flood-130")),
        "the newest are kept"
    );
    let calm = b
        .raw_call("poll", json!({"protocol": 8, "session": session, "pairing": roster_b["pairing"], "engineer": 3, "after": 0}))
        .await?;
    check_eq!(
        "ids/overflow",
        und(&calm, "overflow"),
        undefined(),
        "the other engineer's stream is not touched"
    );
    check!(
        "ids/overflow",
        calm["items"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|i| i["data"]["note"] == "for-id-3"),
        "and still holds its own events"
    );
    let last_id = items.last().map(|i| i["id"].clone()).unwrap_or(json!(0));
    check_eq!(
        "ids/overflow",
        und(
            &a.raw_call(
                "poll",
                scoped(
                    &session,
                    Some(7),
                    &json!({"after": last_id}),
                    Some(generation),
                    Some(8)
                )
            )
            .await?,
            "overflow",
        ),
        undefined(),
        "an app that caught up is told nothing more"
    );

    // Death is told to the app of the engineer that died.
    // (A chat cleared before it dies is still at its generation: the poll reads the record, not the body.)
    modl(server, "storage.engineers[7].chat_gen = 5 rcon.print('ok')").await?;
    check_eq!(
        "ids/death",
        a.poll(0).await?["clear_generation"],
        json!(5),
        "the chat generation is reported"
    );
    modl(server, "for _, r in pairs(storage.engineers) do if r.id == 7 then r.entity.die() end end rcon.print('ok')").await?;
    server
        .until("A's death event", 30.0, async || {
            fa.poll().await?;
            fb.poll().await?;
            Ok((fa.count("engineer_died") > 0).then_some(()))
        })
        .await?;
    check!("ids/death", fb.count("engineer_died") == 0, "B isn't told");
    check_eq!(
        "ids/death",
        a.poll(0).await?["alive"],
        json!(false),
        "A's engineer is dead"
    );
    check_eq!(
        "ids/death",
        a.poll(0).await?["clear_generation"],
        json!(5),
        "dead, it still reports the generation (no spurious clear on respawn)"
    );
    check_eq!(
        "ids/death",
        b.poll(0).await?["alive"],
        json!(true),
        "B's is alive"
    );
    modl(server, "for _, r in pairs(storage.engineers) do if r.id == 3 then r.entity.insert{name='iron-plate',count=1} end end rcon.print('ok')").await?;

    // Ids only grow: the next two are 8 and 9, and none is given twice.
    let next = modj(server, "local E = mod('engineer') local x, y = E.allocate(), E.allocate() rcon.print(helpers.table_to_json({x, y, storage.next_engineer}))").await?;
    check_eq!("ids/monotonic", next, json!([8, 9, 10]), "the allocator");

    // Refused test calls change nothing: no body, no pairing, no ping, and a message for nobody isn't public chat.
    let state = async || {
        modj(
            server,
            "local n = 0 for _ in pairs(game.surfaces[1].find_entities_filtered{type = 'character'}) do n = n + 1 end local pings = 0 for _, l in pairs(storage.pings) do pings = pings + #l end local apps = {} for app, o in pairs(storage.apps) do apps[#apps + 1] = app .. '=' .. o end table.sort(apps) rcon.print(helpers.table_to_json({characters = n, pings = pings, apps = apps, next = storage.next_engineer}))",
        )
        .await
    };
    let clean = state().await?;
    check!(
        "ids/refused-test-ops",
        server
            .raw("ids-c", "test_spawn", json!({"engineer_id": 7}))
            .await?["ok"]
            == json!(false),
        "test_spawn with a taken id is refused"
    );
    check!(
        "ids/refused-test-ops",
        server
            .raw("ids-a", "test_engineer", json!({"owner": 4, "id": 3}))
            .await?["ok"]
            == json!(false),
        "test_engineer with a taken id is refused"
    );
    check_eq!(
        "ids/refused-test-ops",
        state().await?,
        clean,
        "refused spawns left the characters, the pairings and the allocator alone"
    );
    check!(
        "ids/refused-test-ops",
        server
            .raw("ids-z", "test_spawn", json!({"engineer_id": 50}))
            .await?["ok"]
            == json!(true),
        "owner 0's test engineer, id 50"
    );
    let paired = state().await?;
    check!(
        "ids/refused-test-ops",
        server
            .raw(
                "ids-z",
                "test_chat",
                json!({"index": 0, "name": "Owner", "text": "look [gps=5,5]", "to": 99})
            )
            .await?["ok"]
            == json!(false),
        "a message to an owner without an engineer is refused"
    );
    check_eq!(
        "ids/refused-test-ops",
        state().await?,
        paired,
        "and kept as no ping for anybody (it isn't public chat)"
    );
    check!(
        "ids/refused-test-ops",
        server
            .raw(
                "ids-z",
                "test_chat",
                json!({"index": 0, "name": "Owner", "text": "look [gps=5,5]"})
            )
            .await?["ok"]
            == json!(true),
        "public chat is accepted"
    );
    check!(
        "ids/refused-test-ops",
        num(&state().await?["pings"]) > num(&paired["pings"]),
        "public chat is kept for the engineers"
    );

    // The shape the second server must find again after a save and a configuration change.
    let shape = shape_of(server).await?;
    server.keep_save(save).await?;
    Ok(shape)
}
