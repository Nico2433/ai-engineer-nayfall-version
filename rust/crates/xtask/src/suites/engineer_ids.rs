//! Engineer ids are not owner indices. Two owners (player indices 3 and 7) whose engineers carry the
//! swapped ids (owner 3's engineer is #7, owner 7's is #3), so any place that mixes an owner up with an id sends something to the
//! wrong app: events, task queues, goal ledgers, pings, models, chat, death, the AI's turns. Then a configuration change on a save
//! with those records changes nothing, and ids stay monotonic.
use super::util::{Feed, modj, modl, num, und, undefined};
use crate::game::Game;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

mod two_owners;
use two_owners::first;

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
