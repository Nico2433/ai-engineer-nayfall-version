//! `test cold`: where machines freeze (planets whose prototype sets `entities_require_heating`: Aquilo, and the owner's installed Paracelsin,
//! Secretas' Frozeta, plus Nulla and Nexus, which don't), our answer (`site.stays_warm`, what `util.can_build` and `place`'s note read)
//! against the engine's own (`entity.frozen` after some seconds), one row per planet x entity x heat source. `PLANET=a,b`, `SECONDS` (default
//! 14) is what the engine gets; `COST=1` also times `util.can_build` with and without the warm check.
use crate::harness::with_session;
use crate::planets::{World, options, start_planet};
use crate::server::Server;
use crate::suites::ports;
use crate::suites::util::{env_num, tpl};
use crate::{R, check};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::time::sleep;

const LUA: &str = include_str!("cold.lua");
const GROUND: &str = include_str!("cold_ground.lua");
const COST: &str = include_str!("cold_cost.lua");
const ALL: [&str; 6] = [
    "aquilo",
    "paracelsin",
    "frozeta",
    "nulla",
    "nexus",
    "nauvis",
];

/// The probes: each thing (vanilla names; a planet's mod adds its own below) and each other kind of heat source.
fn things(planet: &str) -> (String, String, String) {
    let mut t = vec![
        "assembling-machine-2",
        "foundry",
        "transport-belt",
        "inserter",
        "pipe",
        "small-electric-pole",
        "wooden-chest",
    ];
    if planet == "paracelsin" {
        t.push("zinc-pipe");
    }
    let q = |v: &[&str]| {
        v.iter()
            .map(|n| format!("\"{n}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let sources = [
        ("heat-interface", 500),
        ("nuclear-reactor", 500),
        ("heating-tower", 500),
    ]
    .iter()
    .map(|(n, t)| format!("{{name = \"{n}\", temp = {t}}}"))
    .collect::<Vec<_>>()
    .join(", ");
    (q(&t), sources, "\"assembling-machine-2\"".into())
}

pub async fn run() -> R<()> {
    let wanted = std::env::var("PLANET")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| ALL.join(","));
    let seconds = env_num("SECONDS", 14.0);
    with_session("cold", async |session| {
        let mut failed = 0;
        for name in wanted.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            let o = options(name, ports::COLD)?;
            let r = session
                .server(o, async |server: &Server| one(name, server, seconds).await)
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("{name}: FAILED {e}");
            }
        }
        if failed > 0 {
            return Err(format!("{failed} planets disagreed"));
        }
        Ok(())
    })
    .await
}

async fn one(name: &str, server: &Server, seconds: f64) -> R<()> {
    let w = start_planet(server, name, None).await?;
    let case = format!("cold/{name}");
    let facts = w
        .lua(&format!(
            "local s = game.surfaces[{}] local o = {{planet = s.planet.name, cold = s.planet.prototype.entities_require_heating == true, freezing = prototypes.utility_constants.freezing_temperature}} rcon.print(helpers.table_to_json(o))",
            json!(w.surface)
        ))
        .await?;
    println!("\n=== {name}: {facts}");
    let facts: Value = serde_json::from_str(&facts).map_err(|e| e.to_string())?;
    let (things, sources, source_thing) = things(name);
    let surface = json!(w.surface).to_string();
    let code = |mode: &str| {
        tpl(
            &LUA.replace("@MODE@", mode),
            &[
                ("THINGS", &things),
                ("SOURCES", &sources),
                ("SOURCE_THING", &source_thing),
                ("SURFACE", &surface),
            ],
        )
    };
    let made = w.server.mod_lua(&code("make")).await?;
    println!("  made: {}", made.trim());
    sleep(Duration::from_millis((seconds * 1000.0) as u64)).await;
    let read = w.server.mod_lua(&code("read")).await?;
    let rows: Value =
        serde_json::from_str(read.trim()).map_err(|e| format!("not JSON ({e}): {read}"))?;
    let (mut bad, mut compared) = (vec![], 0);
    println!(
        "  {:<22} {:<22} {:<28} {:>7} {:>5} {:>7} {:>6} {:>5}",
        "thing", "case", "source", "heating", "ours", "frozen", "build", "temp"
    );
    for r in rows.as_array().cloned().unwrap_or_default() {
        let s = |k: &str| match &r[k] {
            Value::String(x) => x.clone(),
            Value::Null => "-".into(),
            v => v.to_string(),
        };
        println!(
            "  {:<22} {:<22} {:<28} {:>7} {:>5} {:>7} {:>6} {:>5} {}",
            s("thing"),
            s("label"),
            s("source"),
            s("heating"),
            s("ours"),
            s("frozen"),
            s("build"),
            s("source_temp"),
            s("err")
        );
        if r["err"].is_string() {
            bad.push(format!(
                "{} {} errored: {}",
                s("thing"),
                s("label"),
                s("err")
            ));
            continue;
        }
        compared += 1;
        // Agreement: warm by ours exactly when the engine doesn't freeze it; the planners (can_build) follow ours.
        if r["ours"] == r["frozen"] || r["build"] != r["ours"] {
            bad.push(format!(
                "{} {} ours {} frozen {} build {}",
                s("thing"),
                s("label"),
                s("ours"),
                s("frozen"),
                s("build")
            ));
        }
    }
    place_notes(&w, &surface, facts["cold"] == json!(true)).await?;
    let ground = w
        .server
        .mod_lua(&tpl(GROUND, &[("SURFACE", &surface)]))
        .await?;
    println!("  ground: {}", ground.trim());
    if std::env::var_os("COST").is_some() {
        println!("  cost of 20000 spot checks (least of 5 wall times, ms; each variant alone):");
        for thing in ["assembling-machine-2", "transport-belt", "wooden-chest"] {
            let mut row = vec![];
            for variant in ["as_is", "no_warm", "place_cold", "needs"] {
                let code = tpl(
                    COST,
                    &[
                        ("SURFACE", &surface),
                        ("NAME", &thing),
                        ("N", &20000),
                        ("VARIANT", &variant),
                    ],
                );
                let mut best = f64::MAX;
                for _ in 0..5 {
                    let t = Instant::now();
                    w.server.mod_lua(&code).await?;
                    best = best.min(t.elapsed().as_secs_f64() * 1000.0);
                }
                row.push(format!("{variant} {best:.0}"));
            }
            println!("    {thing:<22} {}", row.join(" | "));
        }
    }
    let _ = facts;
    // (Every planet here makes 26 rows or more: far fewer would leave the agreement nearly unasked.)
    if compared < 25 {
        bad.push(format!("only {compared} rows were compared"));
    }
    check!(
        &case,
        bad.is_empty(),
        "ours and the engine disagree, or a row could not be compared ({}): {}",
        bad.len(),
        bad.join("; ")
    );
    Ok(())
}

/// What `place` says: a foundry placed away from heat gets the note "It needs heat here and no heat source reaches it", one placed by a hot
/// pipe none (the same `site.stays_warm` the planners read). The engineer walks to the two last cells of the probe patch.
/// Away from heat the freeze note is there only on a planet that freezes (`cold`), and never next to a heat source.
async fn place_notes(w: &World<'_>, surface: &str, cold: bool) -> R<()> {
    let case = format!("cold/{}/place", w.planet);
    let spots = w
        .server
        .mod_lua_json(&tpl(
            r##"local s = game.surfaces[@SURFACE@] local e = storage.engineers[0].entity local o = {x = math.floor(e.position.x) + 0.5, y = math.floor(e.position.y) + 0.5}
local a, b = {x = o.x + 80, y = o.y + 64}, {x = o.x + 80, y = o.y + 48}
for _, p in ipairs({a, b}) do for _, x in ipairs(s.find_entities_filtered{area = {{p.x - 8, p.y - 8}, {p.x + 8, p.y + 8}}}) do if x.type ~= "character" then x.destroy() end end end
local h = s.create_entity{name = "heat-pipe", position = {b.x - 3, b.y}, force = e.force} h.temperature = 500
local item = prototypes.item["foundry"] and "foundry" or "stone-furnace"
e.insert{name = item, count = 2}
rcon.print(helpers.table_to_json({far = a, warm = b, item = item}))"##,
            &[("SURFACE", &surface)],
        ))
        .await?;
    for (label, key, note) in [("far", "far", cold), ("warm", "warm", false)] {
        let p = &spots[key];
        w.server
            .mod_lua(&tpl(
                "local s = game.surfaces[@SURFACE@] local e = storage.engineers[0].entity e.teleport(s.find_non_colliding_position('character', {@X@, @Y@ + 6}, 10, 0.5)) rcon.print(1)",
                &[("SURFACE", &surface), ("X", &p["x"]), ("Y", &p["y"])],
            ))
            .await?;
        let r = w
            .game
            .tool(
                "place",
                json!({"item": spots["item"], "x": p["x"], "y": p["y"]}),
            )
            .await?;
        let mut after = 0;
        let mut said = String::new();
        for _ in 0..120 {
            let poll = w.game.poll(after).await?;
            for item in poll["items"].as_array().into_iter().flatten() {
                after = after.max(item["id"].as_i64().unwrap_or(0));
                if item["kind"] == "job_done" || item["kind"] == "job_failed" {
                    said = item["data"].to_string();
                }
            }
            if !said.is_empty() {
                break;
            }
            sleep(Duration::from_millis(250)).await;
        }
        println!("  place {label}: {said}");
        // (A silent answer would pass where no note is wanted: the call starts a job, and it places the thing.)
        let stands = w
            .server
            .mod_lua(&tpl(
                "rcon.print(#game.surfaces[@SURFACE@].find_entities_filtered{name = '@ITEM@', position = {@X@, @Y@}, radius = 1})",
                &[
                    ("SURFACE", &surface),
                    ("ITEM", &spots["item"].as_str().unwrap_or_default()),
                    ("X", &p["x"]),
                    ("Y", &p["y"]),
                ],
            ))
            .await?;
        check!(
            &case,
            r.ok && r.result["started"].is_string() && !said.is_empty() && stands.trim() == "1",
            "place {label}: it starts, ends and stands: {} {} said {said}, {} there",
            r.result,
            r.error,
            stands.trim()
        );
        check!(
            &case,
            said.contains("no heat source reaches it") == note,
            "place {label}: the freeze note is {} ({said})",
            if note { "there" } else { "not there" }
        );
    }
    Ok(())
}
