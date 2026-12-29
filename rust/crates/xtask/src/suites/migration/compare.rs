//! What must be the same before and after loading.
use super::*;

/// (Lua's empty tables come out of table_to_json as {}: lists are made lists again.)
pub(super) async fn snapshot(server: &Server) -> R<Value> {
    let text = server
        .mod_lua(&format!(
            "{PRELUDE} {LUA_OWN_GOALS}{SNAP} rcon.print(helpers.table_to_json(snap()))"
        ))
        .await?;
    let mut s: Value = serde_json::from_str(&text).map_err(|e| {
        format!(
            "snapshot isn't JSON ({e}): {}",
            text.chars().take(300).collect::<String>()
        )
    })?;
    s["turn"] = listy(s["turn"].clone());
    for key in ["goals", "tasks", "chat", "pings"] {
        if let Some(m) = s[key].as_object_mut() {
            for v in m.values_mut() {
                *v = listy(v.clone());
            }
        }
    }
    if let Some(m) = s["models"].as_object_mut() {
        for v in m.values_mut() {
            v["catalog"] = listy(v["catalog"].clone());
        }
    }
    Ok(s)
}

/// What the protocol fixture keeps: numbers that are ticks, ids and generations become "<n>", the session and mod version go.
pub(super) fn normalize(value: &Value, key: &str) -> Value {
    const VOLATILE: [&str; 8] = [
        "tick",
        "seq",
        "id",
        "pairing",
        "world_rev",
        "session",
        "mod_version",
        "build_log",
    ];
    if key == "build_log" {
        return json!("<log>"); // (the build order's notes: a list whose content is the game's business)
    }
    match value {
        Value::Array(a) => Value::Array(a.iter().map(|v| normalize(v, key)).collect()),
        Value::Object(m) => {
            let mut sorted: Vec<(&String, &Value)> = m.iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(
                sorted
                    .into_iter()
                    .map(|(k, v)| (k.clone(), normalize(v, k)))
                    .collect::<Map<_, _>>(),
            )
        }
        _ if VOLATILE.contains(&key) => json!(if value.is_string() { "<s>" } else { "<n>" }),
        // (JavaScript can't tell 7 from 7.0; the fixture says 7.)
        Value::Number(n)
            if n.as_f64()
                .is_some_and(|f| f.fract() == 0.0 && f.abs() < 9e15) =>
        {
            json!(n.as_f64().unwrap_or(0.0) as i64)
        }
        _ => value.clone(),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// 2. Load it and check what an owner sees.
pub(super) fn same_static(before: &Value, after: &Value, label: &str) -> R<()> {
    let case = "migration/static";
    let keys = |v: &Value| -> Vec<String> {
        let mut k: Vec<String> = v["engineers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, _)| k.clone())
            .collect();
        k.sort();
        k
    };
    check_eq!(
        case,
        keys(after),
        keys(before),
        "{label}: the same engineers"
    );
    for o in keys(before) {
        let (was, now) = (&before["engineers"][&o], &after["engineers"][&o]);
        check_eq!(
            case,
            now["name"],
            was["name"],
            "{label}: engineer {o}'s name"
        );
        check_eq!(
            case,
            now["unit"],
            was["unit"],
            "{label}: engineer {o}'s entity is the same one"
        );
        check_eq!(
            case,
            now["kit_given"],
            was["kit_given"],
            "{label}: kit_given kept"
        );
        for (item, count) in now["kit"].as_object().into_iter().flatten() {
            let had = was["kit"].get(item).map(num).unwrap_or(0.0);
            check!(
                case,
                num(count) <= had,
                "{label}: no duplicate kit: {item} {count} > {had}"
            );
        }
        let ids = |v: &Value, f: &str| -> Vec<String> {
            list(&v[f][&o])
                .iter()
                .map(|x| {
                    format!(
                        "{}{}",
                        x["id"]
                            .as_str()
                            .map(String::from)
                            .unwrap_or_else(|| x["id"].to_string()),
                        x["item"].as_str().or(x["title"].as_str()).unwrap_or("")
                    )
                })
                .collect()
        };
        check_eq!(
            case,
            ids(after, "goals"),
            ids(before, "goals"),
            "{label}: engineer {o}'s goals"
        );
        check_eq!(
            case,
            ids(after, "tasks"),
            ids(before, "tasks"),
            "{label}: engineer {o}'s tasks"
        );
        check_eq!(
            case,
            after["chat"][&o],
            before["chat"][&o],
            "{label}: engineer {o}'s shared chat"
        );
        check_eq!(
            case,
            after["status"][&o],
            before["status"][&o],
            "{label}: engineer {o}'s status"
        );
        check_eq!(
            case,
            after["pings"][&o],
            before["pings"][&o],
            "{label}: engineer {o}'s pings"
        );
        check_eq!(
            case,
            after["keep_busy"][&o],
            before["keep_busy"][&o],
            "{label}: engineer {o}'s keep-busy"
        );
    }
    check_eq!(
        case,
        after["apps"],
        before["apps"],
        "{label}: apps -> owners"
    );
    check_eq!(
        case,
        after["app_pairing"],
        before["app_pairing"],
        "{label}: pairing generations"
    );
    check_eq!(
        case,
        after["pairing_seq"],
        before["pairing_seq"],
        "{label}: the pairing counter"
    );
    check_eq!(
        case,
        after["pairing"],
        before["pairing"],
        "{label}: the code still waiting"
    );
    check_eq!(
        case,
        after["models"],
        before["models"],
        "{label}: models and requests"
    );
    check_eq!(
        case,
        after["options"],
        before["options"],
        "{label}: options from the app's poll"
    );
    check_eq!(
        case,
        after["paths"],
        before["paths"],
        "{label}: the pathfinder's outstanding requests still point at their engineers"
    );
    check_eq!(
        case,
        after["turn"],
        before["turn"],
        "{label}: the planner's turn queue (a pending key and its tick)"
    );
    check_eq!(
        case,
        after["session"],
        before["session"],
        "{label}: the save's session"
    );
    Ok(())
}

/// What mustn't change however long the game runs: the ledgers' ids and items, the chat (the test engineer's chat gains nothing from
/// the app).
pub(super) fn same_goals_and_chat(before: &Value, after: &Value) -> R<()> {
    for o in before["engineers"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k)
    {
        let g = |v: &Value| -> Vec<String> {
            list(&v["goals"][o])
                .iter()
                .map(|x| {
                    format!(
                        "{}{}",
                        x["id"].as_str().unwrap_or(""),
                        x["item"].as_str().unwrap_or("")
                    )
                })
                .collect()
        };
        check_eq!("migration/goals-chat", g(after), g(before), "goals of {o}");
        // What was there stays as it was; the mod's own work may add grey lines, kept while the owner is away.
        let (old, new) = (list(&before["chat"][o]), list(&after["chat"][o]));
        check!(
            "migration/goals-chat",
            new.starts_with(&old)
                && new[old.len()..]
                    .iter()
                    .all(|l| l["log"] == true || l["progress"] == true),
            "chat of {o}: {new:?} after {old:?}"
        );
    }
    Ok(())
}
