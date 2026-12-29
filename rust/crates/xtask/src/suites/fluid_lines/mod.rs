//! Fluid lines: the stepped search, the exact port, underground
//! pipes, rows and chains, each case on its own fresh server (`PLANET=nauvis,fulgora`, `CASE=a,b` picks). Layout cases run
//! a fake goal through `fluid_line.step` (the real stepper, timed call by call with a profiler); the end-to-end ones run the
//! `goal` tool and watch the parts get built. Also `SPEED`, `MINUTES`, `WALL`, `FIRST_BUILD`, `BATCH_LIMIT`, `GC_MODE`,
//! `PLAN_DEBUG`, `PLAN_REPORT`. The Lua is in `lua.rs`, byte for byte as the TS sent it.
use crate::case::{filter, number, ran, select};
use crate::game::ToolResult;
use crate::harness::{Session, with_session};
use crate::planets::{self, World, start_planet};
use crate::server::{Server, StartOptions, exclusive_dir};
use crate::suites::ports;
use crate::suites::util::{cut, env_num, num, tpl};
use crate::timing;
use crate::{R, check, check_eq};
use engineer_core::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

mod lua;
mod oil;
mod planner;
mod read;
mod rows;

use lua as l;

const WORST_MS: f64 = 3.0;
const PORT: u16 = ports::FLUID_LINES;
const HOLDER: &str = "storage.test_goals[1]";

/// (name, planet, optional), in the TS order.
pub(super) const CASES: [(&str, &str, bool); 36] = [
    ("planner", "nauvis", false),
    ("wrongbox", "nauvis", false),
    ("corner", "nauvis", false),
    ("upgraded", "nauvis", false),
    ("saveload", "nauvis", false),
    ("legacy", "nauvis", false),
    ("reach", "nauvis", false),
    ("underground", "nauvis", false),
    ("fulgora-underground", "fulgora", false),
    ("desync", "nauvis", false),
    ("offsets-desync", "nauvis", false),
    ("slices", "nauvis", false),
    ("boxes", "nauvis", false),
    ("short-pole", "nauvis", false),
    ("neighbours", "nauvis", false),
    ("combined", "nauvis", false),
    ("acid", "nauvis", false),
    ("field", "nauvis", false),
    ("field-reach", "nauvis", false),
    ("field-rings", "nauvis", false),
    ("field-poles", "nauvis", false),
    ("plastic", "nauvis", false),
    ("advanced-oil", "nauvis", false),
    ("advanced-oil-row", "nauvis", false),
    ("sulfur-far", "nauvis", false),
    ("sulfur", "nauvis", false),
    ("concrete", "nauvis", false),
    ("rate", "nauvis", false),
    ("fulgora-repair", "fulgora", false),
    ("fulgora", "fulgora", false),
    ("row-fulgora", "fulgora", false),
    ("row-owners", "nauvis", false),
    ("row-nauvis", "nauvis", false),
    ("inserter-rate", "nauvis", false),
    ("row-many", "nauvis", false),
    ("row-reload", "nauvis", false),
];

fn env_set(name: &str) -> Option<String> {
    crate::case::selector(name)
}

/// A folder of its own for a kept save, removed with it.
struct TempDir(PathBuf);
impl TempDir {
    fn new(prefix: &str) -> R<TempDir> {
        Ok(TempDir(exclusive_dir(&std::env::temp_dir(), prefix)?))
    }
    fn save(&self) -> PathBuf {
        self.0.join("save.zip")
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a case ends with: its summary, or a second server to start (once the first is stopped) on the save it kept.
enum Done {
    Said(String),
    Reload {
        dir: TempDir,
        port: u16,
        then: planner::Reload,
    },
}

/// One case's world.
struct Cx<'a> {
    w: World<'a>,
    /// The case id (`fluid-lines/<name>`).
    id: String,
    /// What `@GOAL@` stands for in this case's Lua.
    goal: RefCell<String>,
}

/// The Lua with the shared preludes in place of their markers.
fn fill(code: &str, goal: &str) -> String {
    code.replace("@GOAL@", goal)
        .replace("@GOALP@", goal)
        .replace("@PLAN@", l::BOXES_1)
        .replace("@FL@", l::FL_1)
        .replace("@POND@", l::POND_1)
        .replace("@BUILD_LINE@", l::BUILD_LINE_1)
        .replace("@BUILD_ALL@", l::BUILD_ALL_1)
        .replace("@POWER@", l::COMBINED_1)
}

fn last_line(s: &str) -> &str {
    s.rsplit('\n').next().unwrap_or("")
}

fn parse(text: &str) -> R<Value> {
    wire::parse(text).map_err(|e| format!("not JSON ({e}): {}", cut(text, 300)))
}

/// `${value}`.
fn d(v: &Value) -> String {
    wire::display(Some(v))
}

fn truthy(v: &Value) -> bool {
    !crate::case::falsy(v)
}

/// A list (Lua writes an empty one as `{}`).
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// `Object.entries`: an array's keys are its indexes.
fn entries(v: &Value) -> Vec<(String, &Value)> {
    match v {
        Value::Object(m) => m.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        _ => vec![],
    }
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern")
}

fn matches(pattern: &str, text: &str) -> bool {
    re(pattern).is_match(text)
}

/// Every first group of `pattern` as a number.
fn numbers(pattern: &str, text: &str) -> Vec<f64> {
    re(pattern)
        .captures_iter(text)
        .map(|c| number(&c[1]))
        .collect()
}

fn max(of: &[f64]) -> f64 {
    of.iter().copied().fold(f64::NEG_INFINITY, f64::max)
}

fn sorted(of: &[f64]) -> Vec<f64> {
    let mut s = of.to_vec();
    s.sort_by(f64::total_cmp);
    s
}

/// `JSON.stringify` of a tool's answer.
fn shown(r: &ToolResult) -> String {
    if r.ok {
        json!({"ok": true, "result": r.result}).to_string()
    } else {
        json!({"ok": false, "error": r.error}).to_string()
    }
}

/// A Lua `LAKE(cx, cy, water, land)`.
fn lake(cx: &str, cy: &str, water: &str, land: &str) -> String {
    tpl(
        l::LAKE_1,
        &[("cx", &cx), ("cy", &cy), ("water", &water), ("land", &land)],
    )
}

fn channel_fixture() -> String {
    let lake = lake("math.floor(o.x)", "math.floor(o.y)", "WATER", "LAND");
    tpl(l::CHANNEL_FIXTURE_1, &[("e1", &lake)])
}

/// What `planWith` found.
struct Plan {
    end: String,
    worst: f64,
    calls: usize,
}

impl Cx<'_> {
    fn set_goal(&self, code: &str) {
        let goal = fill(code, "");
        *self.goal.borrow_mut() = goal;
    }

    async fn lua(&self, code: &str) -> R<String> {
        let code = fill(code, &self.goal.borrow());
        self.w.lua(&code).await
    }

    async fn last(&self, code: &str) -> R<String> {
        Ok(last_line(&self.lua(code).await?).to_string())
    }

    async fn json(&self, code: &str) -> R<Value> {
        parse(&self.last(code).await?)
    }

    async fn number(&self, code: &str) -> R<f64> {
        Ok(number(&self.last(code).await?))
    }

    async fn tick(&self) -> R<f64> {
        self.number("rcon.print(game.tick)").await
    }

    async fn speed(&self, speed: u32) -> R<()> {
        self.lua(&format!("game.speed = {speed}")).await?;
        Ok(())
    }

    /// The helper's poll, whose failure doesn't matter (the engineer repairs when the helper polls).
    async fn nudge(&self) {
        // (After every event there is: a poll that returns events marks the engineer as in the model's turn, and it decides nothing for
        // three seconds of game time, which a loaded host's polls never leave.)
        let _ = self.w.game.poll(i64::from(i32::MAX)).await;
    }

    async fn tool(&self, args: Value) -> R<ToolResult> {
        self.w.game.tool("goal", args).await
    }

    /// The `goal` tool, which must answer ok: its result.
    async fn start_goal(&self, args: Value) -> R<Value> {
        let r = self.tool(args).await?;
        check!(&self.id, r.ok, "goal: {}", shown(&r));
        Ok(r.result)
    }

    async fn wait<T>(
        &self,
        what: &str,
        seconds: f64,
        every_ms: u64,
        check: impl AsyncFnMut() -> R<Option<T>>,
    ) -> R<T> {
        self.w
            .server
            .until_every(what, seconds, Duration::from_millis(every_ms), check)
            .await
    }

    /// Runs the engineer (game at SPEED) until the goal is no longer ACTIVE; returns its last description.
    async fn until(&self, id: &Value) -> R<Value> {
        let t0 = self.tick().await?;
        let speed = env_num("SPEED", 20.0);
        let minutes = env_num("MINUTES", 20.0);
        let wall = env_num("WALL", 900.0);
        // (FIRST_BUILD: the game at normal speed until the first line says it builds, so the tick of that is read to a few ticks.)
        let first = env_set("FIRST_BUILD").is_some();
        self.w
            .lua(&format!("game.speed={}", if first { 1.0 } else { speed }))
            .await?;
        let result = self.follow(id, t0, speed, minutes, wall, first).await;
        self.w.lua("game.speed=1").await?;
        result
    }

    async fn follow(
        &self,
        id: &Value,
        t0: f64,
        speed: f64,
        minutes: f64,
        wall: f64,
        mut waiting_build: bool,
    ) -> R<Value> {
        let per_minute = re(r"/min\b|per minute");
        let building = re(r"^(Building|Built) the ");
        let started = Instant::now();
        let (mut seen, mut build_after, mut after) = (String::new(), 0, 0);
        loop {
            let p = self
                .w
                .game
                .poll_full(after, false, false, build_after)
                .await?;
            for it in list(&p["items"]) {
                after = after.max(it["id"].as_i64().unwrap_or(0));
                // (What the owner and the model are told says rates per second: no event, news or chat line per minute.)
                let text = it.to_string();
                check!(
                    &self.id,
                    !per_minute.is_match(&text),
                    "an event says a rate per minute: {}",
                    cut(&text, 300)
                );
            }
            for line in list(&p["build_log"]) {
                build_after = build_after.max(line["n"].as_i64().unwrap_or(0));
                let text = d(&line["text"]);
                println!("  build: {text}");
                if waiting_build && building.is_match(&text) {
                    waiting_build = false;
                    let took = self.tick().await? - t0;
                    println!("  first build: {took} game ticks after the goal was asked");
                    self.w.lua(&format!("game.speed={speed}")).await?;
                }
            }
            let status = self.tool(json!({"action": "status", "id": id})).await?;
            let last = if status.result.is_null() {
                json!({})
            } else {
                status.result
            };
            let or = |v: &Value, other: &str| {
                if v.is_null() { other.to_string() } else { d(v) }
            };
            let line = format!(
                "{} {} | next {}",
                wire::display(last.get("status")),
                or(&last["reason"], ""),
                or(&last["next"], "-")
            );
            if line != seen {
                seen = line.clone();
                println!(
                    "  goal [{:.1}m]: {}",
                    (self.tick().await? - t0) / 3600.0,
                    cut(&line, 300)
                );
            }
            if last["status"] != "ACTIVE" {
                return Ok(last);
            }
            if (self.tick().await? - t0) / 3600.0 > minutes {
                return Err(format!(
                    "the goal didn't finish in {minutes} game minutes: {line}"
                ));
            }
            if started.elapsed().as_secs_f64() > wall {
                return Err(format!("wall-clock limit: {line}"));
            }
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
    }

    /// `until`, printing `<label>: <the Lua's answer>` when it fails.
    async fn until_or(&self, id: &Value, label: &str, code: &str) -> R<Value> {
        match self.until(id).await {
            Ok(g) => Ok(g),
            Err(e) => {
                println!("  {label}: {}", self.lua(code).await?);
                Err(e)
            }
        }
    }

    fn complete(&self, g: &Value) -> R<()> {
        check_eq!(
            &self.id,
            g["status"],
            json!("COMPLETE"),
            "COMPLETE, got {} {}",
            d(&g["status"]),
            d(&g["reason"])
        );
        Ok(())
    }

    /// Runs `drive` batches until the goal (a Lua expression) is planned or failed; times every call.
    async fn plan(&self, holder: &str, what: &str, batches: u32, avoid: &str) -> R<Plan> {
        let mut samples: Vec<(f64, f64)> = vec![];
        let mut slow: Vec<(String, String)> = vec![];
        // (Each timed call's position in the search, in call order.)
        let mut at: Vec<String> = vec![];
        // (Vectors, not maps: ties keep the order they were first seen in.)
        let mut by_stage: Vec<(String, u32, f64)> = vec![];
        let mut growth: Vec<(String, u32, f64)> = vec![];
        let (mut all, mut all_drop, mut gc_slow, mut slow_drop) = (0, 0, 0, 0);
        let (mut max_kb, mut last_kb) = (0i64, 0i64);
        let mut end = String::new();
        let limit = env_set("BATCH_LIMIT").map_or(f64::INFINITY, |v| number(&v));
        let debug = env_set("PLAN_DEBUG").is_some();
        let gc_mode = env_set("GC_MODE").map_or(String::new(), |m| {
            let args = m
                .split(',')
                .map(|x| {
                    if !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()) {
                        x.to_string()
                    } else {
                        format!("\"{x}\"")
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("rcon.print(\"gc mode \" .. tostring(pcall(collectgarbage, {args}))) ")
        });
        // (About what one planning call takes on a quiet host.)
        const STICK: f64 = 2.0;
        let code = tpl(
            l::PLANWITH_1,
            &[
                ("e2", &if debug { "true" } else { "nil" }),
                ("e3", &gc_mode),
                ("setup", &timing::yard(STICK)),
                ("holder", &holder),
                ("avoidFn", &avoid),
            ],
        );
        let call = re(r"call \d+ \[[^\]]*\]: Duration: ([\d.]+)ms");
        let sample = re(r"\[([^\]]*)\]: Duration: ([\d.]+)ms kb (-?\d+)>(-?\d+)");
        let staged = re(r"\[([^\]]*)\]: Duration: ([\d.]+)ms");
        let slot = re(r":\d+/\d+/\d+");
        let row = re(r"^(\w+):\d+");
        let ended = re(r"END .*");
        let mut batch = 0u32;
        while f64::from(batch) < f64::from(batches).min(limit) && end.is_empty() {
            batch += 1;
            let out = self.lua(&code).await?;
            if debug {
                let lines: Vec<&str> = out.split('\n').collect();
                let mut count = 0;
                for (i, line) in lines.iter().enumerate() {
                    if call.captures(line).is_some_and(|c| number(&c[1]) > 2.5) && count < 2000 {
                        count += 1;
                        let before: Vec<&str> = lines[i.saturating_sub(8)..=i]
                            .iter()
                            .map(|x| x.trim())
                            .collect();
                        println!("  slow: {}", before.join(" | "));
                    }
                }
            }
            samples.extend(timing::sections(&out, "call ").into_iter().flatten());
            for m in sample.captures_iter(&out) {
                let (from, to): (i64, i64) = (number(&m[3]) as i64, number(&m[4]) as i64);
                let drop = to < from;
                all += 1;
                if drop {
                    all_drop += 1;
                }
                max_kb = max_kb.max(to);
                last_kb = to;
                let kind = slot.replace(&m[1], ":*").into_owned();
                let kind = row.replace(&kind, "$1").into_owned();
                add(&mut growth, &kind, (to - from).max(0) as f64);
                if number(&m[2]) > 2.5 {
                    gc_slow += 1;
                    if drop {
                        slow_drop += 1;
                    }
                }
            }
            for m in staged.captures_iter(&out) {
                at.push(m[1].to_string());
                if number(&m[2]) > 2.5 {
                    slow.push((m[1].to_string(), m[2].to_string()));
                }
                let stage = m[1].split(':').take(2).collect::<Vec<_>>().join(":");
                add(&mut by_stage, &stage, number(&m[2]));
            }
            end = ended
                .find(&out)
                .map_or(String::new(), |m| m.as_str().to_string());
        }
        if end.is_empty() {
            let state = self
                .last(&tpl(l::PLANWITH_2, &[("holder", &holder)]))
                .await?;
            println!("  not ended: {state}");
        }
        check!(
            &self.id,
            !end.is_empty() || env_set("BATCH_LIMIT").is_some(),
            "{what}: the search ended"
        );
        check!(
            &self.id,
            samples.len() >= 3,
            "{what}: the calls were timed ({} samples)",
            samples.len()
        );
        // (Over the limit, the case runs again and these are each call's minimum, matched by position: see `timing`.)
        let key = format!("{} {what}", self.id);
        let times = if env_set("PLAN_REPORT").is_none() && env_set("BATCH_LIMIT").is_none() {
            timing::paced_at(&key, STICK, &at, &samples)
        } else {
            samples.iter().map(|x| x.0).collect()
        };
        let worst = max(&times);
        growth.sort_by(|a, b| b.2.total_cmp(&a.2));
        println!(
            "  growth by call kind (kb/call, calls): {}",
            growth
                .iter()
                .take(10)
                .map(|(k, n, kb)| format!("{k} {:.1} x{n}", kb / f64::from(*n)))
                .collect::<Vec<_>>()
                .join("; ")
        );
        println!("  memory in use: {last_kb} kb at the end, {max_kb} kb at most");
        println!(
            "  memory: {all_drop} of {all} calls ended with less memory than they began with (a collector step); of the {gc_slow} calls over 2.5 ms, {slow_drop} did"
        );
        by_stage.sort_by_key(|x| std::cmp::Reverse(x.1));
        println!(
            "  calls by stage:slot: {}",
            by_stage
                .iter()
                .take(14)
                .map(|(k, n, ms)| format!("{k} {n} ({ms:.0} ms)"))
                .collect::<Vec<_>>()
                .join("; ")
        );
        if !slow.is_empty() {
            let mut top = slow.clone();
            top.sort_by(|a, b| number(b.1.as_str()).total_cmp(&number(a.1.as_str())));
            let mut kinds: Vec<(String, u32, f64)> = vec![];
            for (stage, _) in &slow {
                // (The TS splits "<tag> <ms>ms" at its first space.)
                let tag = stage.split(' ').next().unwrap_or("");
                add(&mut kinds, &slot.replace(tag, ":*"), 0.0);
            }
            kinds.sort_by_key(|x| std::cmp::Reverse(x.1));
            println!(
                "  calls over 2.5 ms: {} (stage:slot:spot/machine/connection, a = route started); by stage:slot {}; worst first: {}",
                slow.len(),
                kinds
                    .iter()
                    .take(12)
                    .map(|(k, n, _)| format!("{k} x{n}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                top.iter()
                    .take(12)
                    .map(|(s, ms)| format!("{s} {ms}ms"))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
        }
        let ordered = sorted(&times);
        let p95 = ordered[(ordered.len() as f64 * 0.95).floor() as usize];
        println!(
            "  {what}: {} calls, worst {worst:.2} ms, p95 {p95:.2} ms; {}",
            times.len(),
            cut(&end, 1500)
        );
        // (One sample over the limit in some hundreds is the host's jitter -- the same step runs under 2 ms the next time -- two
        // are not: the second worst must be under the limit and the worst under twice it.)
        let second = if ordered.len() > 1 {
            ordered[ordered.len() - 2]
        } else {
            worst
        };
        if env_set("PLAN_REPORT").is_none() {
            timing::check(
                &self.id,
                &key,
                second <= WORST_MS && worst <= 2.0 * WORST_MS,
                format!(
                    "{what}: the worst planner ticks are {worst:.2} and {second:.2} ms (limit {WORST_MS})"
                ),
            )?;
        }
        Ok(Plan {
            end,
            worst,
            calls: times.len(),
        })
    }
}

/// One more of `key`, with `amount` added.
fn add(to: &mut Vec<(String, u32, f64)>, key: &str, amount: f64) {
    match to.iter_mut().find(|e| e.0 == key) {
        Some(e) => {
            e.1 += 1;
            e.2 += amount;
        }
        None => to.push((key.to_string(), 1, amount)),
    }
}

async fn run_case(cx: &Cx<'_>, name: &str) -> R<Done> {
    let said = match name {
        "saveload" => return Box::pin(planner::saveload(cx)).await,
        "desync" => return Box::pin(planner::desync(cx)).await,
        "offsets-desync" => return Box::pin(planner::offsets_desync(cx)).await,
        "planner" => Box::pin(planner::planner(cx)).await,
        "wrongbox" => Box::pin(planner::wrongbox(cx)).await,
        "corner" => Box::pin(planner::corner(cx)).await,
        "upgraded" => Box::pin(planner::upgraded(cx)).await,
        "legacy" => Box::pin(planner::legacy(cx)).await,
        "reach" => Box::pin(planner::reach(cx)).await,
        "underground" => Box::pin(planner::underground(cx)).await,
        "fulgora-underground" => Box::pin(planner::fulgora_underground(cx)).await,
        "slices" => Box::pin(planner::slices(cx)).await,
        "boxes" => Box::pin(planner::boxes(cx)).await,
        "short-pole" => Box::pin(planner::short_pole(cx)).await,
        "neighbours" => Box::pin(planner::neighbours(cx)).await,
        "combined" => Box::pin(planner::combined(cx)).await,
        "acid" => Box::pin(oil::acid(cx)).await,
        "field" => Box::pin(oil::field(cx)).await,
        "field-reach" => Box::pin(oil::field_reach(cx)).await,
        "field-rings" => Box::pin(oil::field_rings(cx)).await,
        "field-poles" => Box::pin(oil::field_poles(cx)).await,
        "plastic" => Box::pin(oil::plastic(cx)).await,
        "advanced-oil" => Box::pin(oil::advanced_oil(cx)).await,
        "advanced-oil-row" => Box::pin(oil::advanced_oil_row(cx)).await,
        "sulfur-far" => Box::pin(oil::sulfur_far(cx)).await,
        "sulfur" => Box::pin(oil::sulfur(cx)).await,
        "concrete" => Box::pin(rows::concrete(cx)).await,
        "rate" => Box::pin(rows::rate(cx)).await,
        "fulgora-repair" => Box::pin(rows::fulgora_repair(cx)).await,
        "fulgora" => Box::pin(rows::fulgora(cx)).await,
        "row-fulgora" => Box::pin(rows::row_fulgora(cx)).await,
        "row-owners" => Box::pin(rows::row_owners(cx)).await,
        "row-nauvis" => Box::pin(rows::row_nauvis(cx)).await,
        "inserter-rate" => Box::pin(rows::inserter_rate(cx)).await,
        "row-many" => Box::pin(rows::row_many(cx)).await,
        "row-reload" => Box::pin(rows::row_reload(cx)).await,
        _ => Err(format!("no case {name}")),
    };
    Ok(Done::Said(said?))
}

/// One case: its server, and the second one a save/load case asks for after the first is stopped.
async fn one(session: &Session, name: &str, planet: &str) -> R<String> {
    let mut done = None;
    let mut options = planets::options(planet, PORT)?;
    // (row-many has an agricultural tower built: Space Age's.)
    options.space_age |= name == "row-many";
    if name == "short-pole" {
        options.fixture_mods = vec![planner::short_pole_mod()];
    }
    session
        .server(options, async |server: &Server| {
            let cx = Cx {
                w: start_planet(server, planet, None).await?,
                id: format!("fluid-lines/{name}"),
                goal: RefCell::new(String::new()),
            };
            done = Some(run_case(&cx, name).await?);
            Ok(())
        })
        .await?;
    match done.ok_or("the case didn't run")? {
        Done::Said(said) => Ok(said),
        Done::Reload { dir, port, then } => {
            let mut options = StartOptions::port(port);
            options.save = Some(dir.save());
            let mut said = None;
            let id = format!("fluid-lines/{name}");
            session
                .server(options, async |server: &Server| {
                    said = Some(planner::reloaded(server, &id, then).await?);
                    Ok(())
                })
                .await?;
            said.ok_or_else(|| "the loaded game didn't run".to_string())
        }
    }
}

pub async fn run() -> R<()> {
    let planets = filter("PLANET", &["nauvis", "fulgora"])?;
    let only = select("CASE", &CASES.map(|c| c.0))?;
    with_session("fluid-lines", async |session: &Session| {
        let mut table = vec![];
        let mut failed: Vec<String> = vec![];
        for (name, planet, optional) in CASES {
            // (An optional case runs only by name.)
            let picked = only.picks(name) && (!optional || only.names(name));
            if !picked || !planets.picks(planet) {
                continue;
            }
            ran(name);
            println!("\n=== {planet}: {name} ===");
            let started = Instant::now();
            match timing::retrying(async || one(session, name, planet).await).await {
                Ok(said) => {
                    println!("  passed: {said}");
                    table.push(format!(
                        "| {name} | {planet} | ok | {} |",
                        said.replace('|', "/")
                    ));
                }
                Err(e) => {
                    failed.push(e.clone());
                    eprintln!("  FAILED: {e}");
                    table.push(format!(
                        "| {name} | {planet} | FAIL | {} |",
                        cut(&e.replace('|', "/"), 200)
                    ));
                }
            }
            println!("  ({:.0} s)", started.elapsed().as_secs_f64());
        }
        println!("\n| case | planet | result | what |\n|---|---|---|---|");
        for row in table {
            println!("{row}");
        }
        if !failed.is_empty() {
            let slow = timing::all_limits(&failed);
            return Err(format!("{} case(s) failed{slow}", failed.len()));
        }
        Ok(())
    })
    .await
}
