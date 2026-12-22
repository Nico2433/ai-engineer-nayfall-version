//! `cargo xtask eval planets`: the owner's real local model, playing through
//! the Rust app, on scripted owner requests in throwaway planet worlds. Success is read from the game; replies and tool calls from
//! the app's terminal log. The owner's settings and credential store are only read, and the model server is never started or stopped.
//!
//! Selectors: TIER (quick, the default; milestone; milestone2; memory; all), PLANET=a,b, SCENARIO=id,id, MINUTES (15), TURNS (30, only reported),
//! QUIET (90), SPEED (4, milestone tiers only), REPEAT (1: each scenario that many times, with its successes counted at the end),
//! AIE_APP_BIN, MODEL and CONTEXT (instead of the settings' own, when the server offers others).
//!
//! The milestone tier is the first rung of the milestone ladder (docs/roadmap.md): the planet's first lab input automated, from
//! one open-ended message. Its game runs at SPEED: every wait the engineer has (walking, crafting, growth, remind_me, goal
//! verification) is counted in ticks, so only the model's thinking is real time; at 4 the world moves four times as far while
//! it thinks. The quick tier is never sped up.
//!
//! The memory tier (`TIER=memory`, never part of `all`) starts the app on a long synthetic conversation written into its
//! throwaway home (memory.rs), then sends one live owner request: what the app does with a history that doesn't fit the model's
//! context. Run it with the app built from this branch and again with `AIE_APP_BIN` at one built from main to compare.
//! Results: one JSON line per scenario in .local/eval/results.jsonl, app logs in .local/eval/<time>/, a markdown table at the end.
use crate::cleanup::Cleanup;
use crate::harness::{Session, with_session};
use crate::planets::{self, World};
use crate::server::{exclusive_dir, root};
use crate::suites::ports;
use crate::suites::util::tpl;
use crate::{R, js_regex};
use engineer_core::config::{ConfigError, ConfigOptions, LocalApi, load_config, redact_url};
use engineer_core::credentials::Slot;
use engineer_core::wire;
use serde_json::{Map, Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncReadExt};

mod app;
mod checks;
mod memory;
mod play;
mod scenarios;

use app::*;
use checks::*;
use memory::Seed;
use play::*;
pub(crate) use scenarios::MILESTONE2_SETUP;
use scenarios::*;
/// The owner's local model, read only (no migration, nothing written, only the local server's key).
pub struct Local {
    url: String,
    model: String,
    context: i64,
    think: bool,
    chat_completions: bool,
    api_key: Option<String>,
}
fn env_text(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}
/// Call outside the async runtime: the credential store's client is a blocking one.
pub fn load_local() -> R<Local> {
    let options = ConfigOptions {
        read_only: true,
        slots: Some(vec![Slot::Local]),
        ..Default::default()
    };
    // Only a credential failure's message is printed (a parse error could quote the file).
    let loaded = load_config(&options).map_err(|e| match e {
        ConfigError::Credential { message, .. } => message,
        _ => "Couldn't read the settings (error).".to_string(),
    })?;
    loaded
        .filter(|c| c.provider.as_deref() == Some("local"))
        .and_then(|c| c.local)
        .map(|l| Local {
            url: l.url.unwrap_or_default(),
            model: env_text("MODEL").or(l.model).unwrap_or_default(),
            context: env_text("CONTEXT").and_then(|c| c.parse().ok()).or(l.context).unwrap_or_default(),
            think: l.think.unwrap_or_default(),
            chat_completions: l.local_api == LocalApi::ChatCompletions,
            api_key: l.api_key.filter(|k| !k.is_empty()).map(|k| k.expose().to_string()),
        })
        .ok_or_else(|| {
            "eval:planets needs ~/.config/ai-engineer/config.json with provider \"local\" (run the app's setup first).".to_string()
        })
}
/// The model server must already be up: this never starts or stops it.
async fn model_server_up(local: &Local) -> R<()> {
    let base = local.url.strip_suffix('/').unwrap_or(&local.url);
    let mut request = engineer_core::http::client()
        .get(format!("{base}/v1/models"))
        .timeout(Duration::from_secs(5));
    if let Some(key) = &local.api_key {
        request = request
            .header("authorization", format!("Bearer {key}"))
            .header("x-api-key", key);
    }
    let why = match request.send().await {
        Ok(r) if r.status().is_success() => return Ok(()),
        Ok(r) => format!("HTTP {}", r.status().as_u16()),
        Err(e) => e.without_url().to_string(),
    };
    Err(format!(
        "The local model server at {} isn't answering /v1/models ({why}). Start llama-server (or Ollama) yourself, then run this again.",
        redact_url(&local.url)
    ))
}
fn number(name: &str, default: f64) -> R<f64> {
    match std::env::var(name) {
        Ok(v) => v
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| (0.0..1e9).contains(n))
            .ok_or_else(|| format!("{name}={v} isn't a number")),
        Err(_) => Ok(default),
    }
}
fn list(name: &str) -> Option<Vec<String>> {
    let v = std::env::var(name).ok().filter(|v| !v.is_empty())?;
    Some(
        v.split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    )
}
struct Caps {
    minutes: f64,
    turns: f64,
    quiet: f64,
    /// game.speed of the milestone tier.
    speed: f64,
}
/// The app takes one port per computer: when it is taken every scenario would fail with "already running in another window", so
/// the run stops here saying who holds it. Nothing is killed: it may be the owner's own app.
async fn app_port_free() -> R<()> {
    let port = engineer_core::instance::PORT;
    if tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .is_ok()
    {
        return Ok(());
    }
    let who = std::process::Command::new("ss")
        .args(["-ltnpH", &format!("sport = :{port}")])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "(holder unknown: `ss -ltnp` shows it)".into());
    Err(format!(
        "127.0.0.1:{port} is taken, so the app can't start: {who}. Close that copy of AI Engineer (or kill the leftover app of an interrupted run) and run again."
    ))
}
pub async fn run(local: Local) -> R<()> {
    model_server_up(&local).await?;
    let caps = Caps {
        minutes: number("MINUTES", 15.0)?,
        turns: number("TURNS", 30.0)?,
        quiet: number("QUIET", 90.0)?,
        speed: number("SPEED", 4.0)?,
    };
    let repeat = number("REPEAT", 1.0)?.max(1.0) as usize;
    let (planet_list, ids) = (list("PLANET"), list("SCENARIO"));
    let of_tier = tier(&std::env::var("TIER").unwrap_or_default())?;
    let chosen: Vec<&Scenario> = of_tier
        .iter()
        .copied()
        .filter(|s| {
            planet_list
                .as_ref()
                .is_none_or(|p| p.iter().any(|p| p == s.planet))
                && ids.as_ref().is_none_or(|i| i.iter().any(|i| i == s.id))
        })
        .collect();
    if chosen.is_empty() {
        return Err(format!(
            "No scenario matches PLANET={} SCENARIO={}. Scenarios: {}",
            std::env::var("PLANET").unwrap_or_default(),
            std::env::var("SCENARIO").unwrap_or_default(),
            of_tier.iter().map(|s| s.id).collect::<Vec<_>>().join(", ")
        ));
    }
    let binary = std::env::var_os("AIE_APP_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            root()
                .join("rust/target/debug")
                .join(format!("ai-engineer{}", std::env::consts::EXE_SUFFIX))
        });
    if !binary.is_file() {
        return Err(format!(
            "No app at {}: build it first (cargo build -j 2 -p ai-engineer in rust/) or set AIE_APP_BIN",
            binary.display()
        ));
    }
    let eval_dir = root().join(".local").join("eval");
    let run_dir = eval_dir.join(iso_now().replace([':', '.'], "-"));
    std::fs::create_dir_all(&run_dir).map_err(|e| format!("{}: {e}", run_dir.display()))?;
    let results_file = eval_dir.join("results.jsonl");

    let mut results: Vec<Value> = vec![];
    with_session("eval", async |session: &Session| {
        // (After the lock: whoever held the port before may be the run that just ended.)
        app_port_free().await?;
        for &scenario in chosen.iter().flat_map(|s| std::iter::repeat_n(s, repeat)) {
            let result = one(session, scenario, &local, &caps, &binary, &run_dir).await?;
            append(&results_file, &wire::stringify(&result))?;
            println!(
                "  -> {} ({}; stopped: {}) [rust app]",
                if result["success"] == true {
                    "SUCCESS"
                } else if result["stopped"] == "skipped" {
                    "SKIPPED"
                } else {
                    "FAILED"
                },
                text(&result["why"]),
                text(&result["stopped"])
            );
            results.push(result);
        }
        Ok(())
    })
    .await?;

    println!(
        "\nModel {} at {} (context {}, thinking {}); caps: {} min, {} turns.\n\n{}",
        local.model,
        redact_url(&local.url),
        local.context,
        if local.think { "on" } else { "off" },
        wire::num(caps.minutes),
        wire::num(caps.turns),
        table(&results)
    );
    if repeat > 1 {
        println!("\n{}", repeat_table(&results));
    }
    for r in &results {
        let strings = |k: &str| -> Vec<&str> {
            r[k].as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect()
        };
        let (errors, impossible, id) = (
            strings("errors"),
            strings("impossible"),
            text(&r["scenario"]),
        );
        for e in &errors {
            let kind = if impossible.contains(e) {
                "impossible"
            } else {
                "error"
            };
            println!("  {id} {kind}: {e}");
        }
        for e in impossible.iter().filter(|e| !errors.contains(e)) {
            println!("  {id} impossible: {e}");
        }
    }
    println!(
        "\nResults appended to {}; conversations in {}",
        results_file.display(),
        run_dir.display()
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = concat!(
        "[18:23:16]   ... I'll set up an automated wood farm at that location.\n",
        "[18:23:17]   tool goal {\"item\":\"wood\",\"per_second\":0.25}\n",
        "[18:23:46]   job_failed: placing burner-inserter -> Can't place burner-inserter there: blocked by burner-agricultural-tower at {x = 2.5, y = 40.5}\n",
        "[18:24:08] engineer: The wood farm is now set up\n",
    );
    const REASON: &str = "Can't place burner-inserter there: blocked by burner-agricultural-tower at {x = 2.5, y = 40.5}";

    #[test]
    fn the_app_log_gives_replies_calls_and_job_errors() {
        let (replies, calls) = from_app_log(LOG);
        assert_eq!(
            replies,
            [
                "I'll set up an automated wood farm at that location.",
                "The wood farm is now set up"
            ]
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "goal");
        assert_eq!(calls[0].input, json!({"item": "wood", "per_second": 0.25}));
        assert_eq!(calls[0].error.as_deref(), Some(REASON));
    }

    #[test]
    fn the_message_goes_after_the_engineer_and_must_show_in_the_log() {
        let paired = "[18:00:00] Paired with Alex (save a-0). Say hi with /ai in game.\n";
        let here = format!("{paired}[18:00:01] engineer #1 Test engineer (id 0) is here\n");
        assert!(!engineer_is_here(paired));
        assert!(engineer_is_here(&here));
        assert!(!owner_message_arrived(&here));
        assert!(owner_message_arrived(&format!(
            "{here}[18:00:02] [Your owner says] make stone bricks\n"
        )));
    }

    #[test]
    fn the_seed_loop_closes_only_with_a_returned_seed() {
        let goal = |status: &str, returned: i64| json!({"status": status, "returned": returned});
        let (built, cancelled, back) = (goal("ACTIVE", 0), goal("CANCELLED", 1), goal("ACTIVE", 1));
        assert!(!loop_closed(&[]));
        assert!(!loop_closed(&[&built, &cancelled]));
        assert!(loop_closed(&[&built, &back]));
    }

    #[test]
    fn bricks_must_be_reported_after_goal_done() {
        let early = "[18:00:00] engineer: Stone bricks are on the way\n";
        let woken = "[18:05:00] woken by job_done, goal_done\n";
        assert!(!told_after_done(early));
        assert!(!told_after_done(&format!("{early}{woken}")));
        assert!(told_after_done(&format!(
            "{early}{woken}[18:05:03] engineer: Brick production is running.\n"
        )));
    }

    #[test]
    fn the_default_tier_is_the_quick_one_and_milestones_are_opt_in() {
        let ids = |t: &str| tier(t).unwrap().iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(""), ids("quick"));
        assert_eq!(ids("quick").len(), 21);
        assert!(tier("quick").unwrap().iter().all(|s| !s.milestone));
        assert!(
            tier("milestone")
                .unwrap()
                .iter()
                .all(|s| s.milestone && s.id.ends_with("-milestone") && s.minutes == 40.0)
        );
        assert!(
            tier("milestone2")
                .unwrap()
                .iter()
                .all(|s| s.milestone && s.id.ends_with("-milestone2") && s.minutes == 60.0)
        );
        assert_eq!(ids("milestone2").len(), 4);
        assert_eq!(
            ids("all"),
            [ids("quick"), ids("milestone"), ids("milestone2")].concat()
        );
        assert!(tier("long").is_err());
        // The memory tier is its own: not quick, not in all, eight scenarios each with a seeded conversation and a setup.
        assert_eq!(ids("memory").len(), 8);
        assert!(
            ids("memory")
                .iter()
                .all(|id| !ids("all").contains(id) && !ids("quick").contains(id))
        );
        assert!(
            tier("memory")
                .unwrap()
                .iter()
                .all(|s| s.seed.is_some() && s.setup.is_some() && s.is_final)
        );
    }

    #[test]
    fn repeats_are_counted_per_scenario() {
        let r = |id: &str, ok: bool| json!({"scenario": id, "success": ok});
        let results = [
            r("a", true),
            r("b", false),
            r("a", false),
            r("b", false),
            r("a", true),
        ];
        assert_eq!(
            repeat_table(&results),
            "| scenario | successes |\n|---|---|\n| a | 2/3 |\n| b | 0/2 |"
        );
    }

    #[test]
    fn a_milestone_needs_a_complete_goal_or_machine_made_packs() {
        assert!(!milestone_met("", 0.0));
        assert!(!milestone_met("ACTIVE,CANCELLED", 9.0));
        assert!(milestone_met("CANCELLED,COMPLETE", 0.0));
        assert!(milestone_met("", 10.0));
        let setup = json!({"pack": "p", "tech": "t", "walked": ""});
        assert_eq!(
            first_input(&setup),
            "first lab input p (for t, after: nothing)"
        );
        let second =
            json!({"first": "a", "first_tech": "ta", "pack": "b", "tech": "tb", "walked": "x, ta"});
        assert_eq!(
            first_input(&second),
            "second lab input b (for tb, after: x, ta; rung 1 a via ta)"
        );
    }

    #[test]
    fn gps_is_filled_with_numbers_as_javascript_prints_them() {
        let setup = wire::parse(r#"{"x":2.5,"y":40.0}"#).unwrap();
        assert_eq!(
            fill_gps("tower at {gps}", &setup, "lignumis"),
            "tower at [gps=2.5,40,lignumis]"
        );
    }

    #[test]
    fn a_results_line_has_the_ts_keys_in_order() {
        let p = Played {
            success: false,
            why: "no".into(),
            stopped: "quiet".into(),
            output: format!("{LOG}  turn took 3s, 2s of it waiting for the model\n"),
            ticks: 7200.0,
        };
        let line = wire::stringify(&result_line(
            iso(1_700_000_000_123),
            "lignumis-wood-farm",
            "lignumis",
            "m",
            &p,
            12.6,
        ));
        let error = format!("goal: {REASON}");
        assert_eq!(
            line,
            format!(
                r#"{{"at":"2023-11-14T22:13:20.123Z","scenario":"lignumis-wood-farm","planet":"lignumis","model":"m (rust app)","success":false,"why":"no","stopped":"quiet","turns":1,"requests":0,"tool_calls":1,"tool_errors":1,"errors":["{error}"],"impossible":["{error}"],"prompt_tokens":0,"completion_tokens":0,"tools_per_request":[],"tool_bytes_per_request":[],"prompt_tokens_per_request":[],"real_seconds":13,"game_minutes":2}}"#
            )
        );
    }

    #[test]
    fn every_scenario_has_a_planet_world_and_the_app_gets_no_provider_variables() {
        for s in tier("all").unwrap() {
            assert!(planets::case(s.planet).is_some(), "{}", s.id);
            if !s.milestone && s.seed.is_none() {
                assert_eq!(s.setup.is_some(), s.message.contains("{gps}"), "{}", s.id);
            }
        }
        assert!(inherited("PATH"));
        assert!(!inherited("OPENAI_API_KEY"));
        assert!(!inherited("AI_ENGINEER_HOME"));
    }
}
