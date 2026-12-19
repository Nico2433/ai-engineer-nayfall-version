use super::*;

/// A JSON value as JavaScript's template strings show it (strings without quotes).
pub(super) fn text(v: &Value) -> String {
    v.as_str()
        .map(String::from)
        .unwrap_or_else(|| wire::stringify(v))
}

pub(super) fn append(path: &Path, line: &str) -> R<()> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| writeln!(f, "{line}"))
        .map_err(|e| format!("{}: {e}", path.display()))
}

pub(super) fn table(results: &[Value]) -> String {
    let first = |v: &Value| match v.as_array().filter(|a| !a.is_empty()) {
        Some(a) => format!("{}/{}", a[0], a[a.len() - 1]),
        None => "-".to_string(),
    };
    let rows: Vec<String> = results
        .iter()
        .map(|r| {
            format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                text(&r["scenario"]),
                if r["success"] == true { "yes" } else { "no" },
                text(&r["stopped"]),
                r["turns"],
                r["tool_calls"],
                r["tool_errors"],
                r["impossible"].as_array().map_or(0, Vec::len),
                first(&r["tools_per_request"]),
                first(&r["tool_bytes_per_request"]),
                r["prompt_tokens"],
                r["completion_tokens"],
                r["real_seconds"],
                r["game_minutes"],
                text(&r["why"])
            )
        })
        .collect();
    format!(
        "| scenario | success | stopped | turns | tool calls | tool errors | impossible | tools (first/last) | tool bytes (first/last) | prompt tok | completion tok | real s | game min | check |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n{}",
        rows.join("\n")
    )
}

/// With REPEAT: how many of each scenario's runs succeeded.
pub(super) fn repeat_table(results: &[Value]) -> String {
    let mut order: Vec<String> = vec![];
    for r in results {
        let id = text(&r["scenario"]);
        if !order.contains(&id) {
            order.push(id);
        }
    }
    let rows: Vec<String> = order
        .iter()
        .map(|id| {
            let runs: Vec<&Value> = results
                .iter()
                .filter(|r| text(&r["scenario"]) == *id)
                .collect();
            let ok = runs.iter().filter(|r| r["success"] == true).count();
            format!("| {id} | {ok}/{} |", runs.len())
        })
        .collect();
    format!("| scenario | successes |\n|---|---|\n{}", rows.join("\n"))
}

/// What one scenario's app run left.
pub(super) struct Played {
    pub(super) success: bool,
    pub(super) why: String,
    pub(super) stopped: String,
    pub(super) output: String,
    pub(super) ticks: f64,
}

pub(super) fn skipped(why: &str) -> Played {
    Played {
        success: false,
        why: format!("no such lab input can be made here: {why}"),
        stopped: "skipped".into(),
        output: String::new(),
        ticks: 0.0,
    }
}

/// What MILESTONE_SETUP found, as `why` shows it.
pub(super) fn first_input(setup: &Value) -> String {
    let walked = setup["walked"].as_str().filter(|w| !w.is_empty());
    let (which, done) = if setup["first"].is_null() {
        ("first", String::new())
    } else {
        (
            "second",
            format!(
                "; rung 1 {} via {}",
                text(&setup["first"]),
                text(&setup["first_tech"])
            ),
        )
    };
    let done = if setup["rung1_goal"].is_null() {
        done
    } else {
        format!(
            "{done}; rung 1 goal {} COMPLETE{}",
            text(&setup["rung1_goal"]),
            if setup["rung1_chest"].is_null() {
                ""
            } else {
                ", 10 packs in a chest"
            }
        )
    };
    format!(
        "{which} lab input {} (for {}, after: {}{done})",
        text(&setup["pack"]),
        text(&setup["tech"]),
        walked.unwrap_or("nothing")
    )
}

/// A COMPLETE goal for the pack (its rate measured by the mod), or enough of it made by machines.
pub(super) fn milestone_met(statuses: &str, crafts: f64) -> bool {
    statuses.split(',').any(|s| s == "COMPLETE") || crafts >= MILESTONE_CRAFTS
}

pub(super) fn fill_gps(message: &str, setup: &Value, surface: &str) -> String {
    // (`{chest}`: where the setup put the gear, as `cx`, `cy`: the owner names it in the message, as a real one does.)
    let message = message.replace(
        "{chest}",
        &format!(
            "[gps={},{},{surface}]",
            wire::stringify(&setup["cx"]),
            wire::stringify(&setup["cy"])
        ),
    );
    message.replace(
        "{gps}",
        &format!(
            "[gps={},{},{surface}]",
            wire::stringify(&setup["x"]),
            wire::stringify(&setup["y"])
        ),
    )
}

/// One scenario in a world of its own. Only a world or setup that can't be made is an error; the app run's failures are results.
pub(super) async fn one(
    session: &Session,
    scenario: &Scenario,
    local: &Local,
    caps: &Caps,
    binary: &Path,
    run_dir: &Path,
) -> R<Value> {
    let mut played: Option<(Played, Instant)> = None;
    let closed = session
        .server(
            {
                let mut o = planets::options(scenario.planet, ports::EVAL)?;
                o.space_age |= scenario.space_age;
                o
            },
            async |server| {
                let app_id = format!("eval-{}", scenario.id);
                let world = planets::start_planet(server, scenario.planet, Some(&app_id)).await?;
                let mut setup = Value::Null;
                let mut message = scenario.message.to_string();
                if let Some(lua) = scenario.setup {
                    setup = parse(&world.lua(lua).await?)?;
                    message = fill_gps(&message, &setup, &world.surface);
                }
                println!("\n=== {} ({}): \"{message}\"", scenario.id, scenario.planet);
                let started = Instant::now();
                if let Some(why) = setup["skip"].as_str() {
                    played = Some((skipped(why), started));
                    return Ok(());
                }
                if scenario.milestone {
                    println!("  {}", first_input(&setup));
                }
                let app = App {
                    binary,
                    local,
                    caps,
                    run_dir,
                    started,
                };
                played = Some((app.play(&world, scenario, &message, &setup).await?, started));
                Ok(())
            },
        )
        .await;
    let Some((p, started)) = played else {
        return Err(closed
            .err()
            .unwrap_or_else(|| "the scenario didn't run".into()));
    };
    if let Err(e) = closed {
        eprintln!("  ({e})");
    }
    Ok(result_line(
        iso_now(),
        scenario.id,
        scenario.planet,
        &local.model,
        &p,
        started.elapsed().as_secs_f64(),
    ))
}

/// The results.jsonl object, keys in the TS order. Requests and tokens aren't visible from outside the app: zero and empty.
pub(super) fn result_line(
    at: String,
    scenario: &str,
    planet: &str,
    model: &str,
    p: &Played,
    seconds: f64,
) -> Value {
    let (_, calls) = from_app_log(&p.output);
    let impossible = js_regex!(IMPOSSIBLE);
    let describe = |c: &Call| {
        format!(
            "{}: {}",
            c.name,
            wire::slice(c.error.as_deref().unwrap_or(""), 0, Some(160))
        )
    };
    let failed: Vec<&Call> = calls
        .iter()
        .filter(|c| c.error.as_deref().is_some_and(|e| !e.is_empty()))
        .collect();
    // ("[18:15:30]   tool recipes {...}")
    let tool_lines = js_regex!(r"(?m)^(\[[^\]]*\])?\s+tool \S+ [{\[]");
    json!({
        "at": at,
        "scenario": scenario,
        "planet": planet,
        "model": format!("{model} (rust app)"),
        "success": p.success,
        "why": p.why,
        "stopped": p.stopped,
        "turns": p.output.matches("turn took").count(),
        "requests": 0,
        "tool_calls": tool_lines.find_iter(&p.output).count(),
        "tool_errors": failed.len(),
        "errors": failed.iter().map(|c| describe(c)).collect::<Vec<_>>(),
        "impossible": failed
            .iter()
            .filter(|c| impossible.is_match(c.error.as_deref().unwrap_or("")))
            .map(|c| describe(c))
            .collect::<Vec<_>>(),
        "prompt_tokens": 0,
        "completion_tokens": 0,
        "tools_per_request": [],
        "tool_bytes_per_request": [],
        "prompt_tokens_per_request": [],
        "real_seconds": seconds.round() as i64,
        "game_minutes": wire::num((p.ticks / 3600.0 * 10.0).round() / 10.0),
    })
}

pub(super) struct Call {
    pub(super) name: String,
    pub(super) input: Value,
    pub(super) error: Option<String>,
}

/// What the app's terminal log shows of the model: its replies ("engineer: ...", "... text" after tools) and tool calls
/// ("tool name {json}", with a following "job_failed: ... -> reason" taken as that call's error).
pub(super) fn from_app_log(output: &str) -> (Vec<String>, Vec<Call>) {
    let stamp = js_regex!(r"^\[[^\]]*\]");
    let said = js_regex!(r"^\s*(?:engineer:|\.\.\.)\s+(.*)$");
    let tool = js_regex!(r"^\s+tool (\S+) (.*)$");
    let failed = js_regex!(r"^\s+job_failed: .*? -> (.*)$");
    let mut replies = vec![];
    let mut calls: Vec<Call> = vec![];
    for line in output.split('\n') {
        let body = stamp.replace(line, "");
        if let Some(m) = said.captures(&body) {
            replies.push(m[1].to_string());
        } else if let Some(m) = tool.captures(&body) {
            calls.push(Call {
                name: m[1].to_string(),
                input: wire::parse(&m[2]).unwrap_or_else(|_| json!(&m[2])),
                error: None,
            });
        } else if let (Some(m), Some(last)) = (failed.captures(&body), calls.last_mut()) {
            last.error.get_or_insert_with(|| m[1].to_string());
        }
    }
    (replies, calls)
}

pub(super) fn parse(text: &str) -> R<Value> {
    wire::parse(text).map_err(|e| format!("not JSON ({e}): {text}"))
}
