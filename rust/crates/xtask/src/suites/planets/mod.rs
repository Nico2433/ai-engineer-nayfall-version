//! Each kind of start, checked against the game itself, not world.lua: the tiles' fluids, what nearby things
//! give when mined, a few spoil results, recipes and trigger technologies, from docs/research/planet-starts.md. Each case also checks
//! the mod answers and keeps its tool catalog among the case's mods. `PLANET=a,b` picks cases (default all, one after another, a new
//! server each, then Gleba again for the brief).
use crate::R;
use crate::case::falsy;
use crate::game::ToolResult;
use crate::harness::with_session;
use crate::planets::{NAMES, RADIUS, World, options, start_planet};
use crate::server::Server;
use crate::suites::ports;
use crate::suites::util::{list, pins_agree, tpl, und};
use crate::{check, check_eq, check_match};
use engineer_core::tips::{TIP_MAX, TIPS_MAX, clean_text, fit_tips};
use engineer_core::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

mod advice;
mod burns;
mod late;
mod lignumis;
mod machines;
mod peat;
mod site;
mod steam;
mod world;

mod facts;
mod makeable;
mod tips;
use facts::{ASK, FACTS, check_facts};
use makeable::{check_makeable, check_uranium};
use tips::{check_categories, check_placeholders, check_tips, print_notes};

pub(crate) fn re(p: &str) -> R<Regex> {
    Regex::new(p).map_err(|e| format!("bad pattern {p}: {e}"))
}

/// A tool answer as the TS sees it: `ok`, and `result` or `error` (the other absent, as `undefined`).
pub(crate) fn tv(r: &ToolResult) -> Value {
    if r.ok {
        json!({"ok": true, "result": r.result})
    } else {
        json!({"ok": false, "error": r.error})
    }
}

/// `game.tool` as the TS `tool` helper of the checks: the answer as a value.
pub(crate) async fn tool(w: &World<'_>, name: &str, args: Value) -> R<Value> {
    Ok(tv(&w.game.tool(name, args).await?))
}

/// Where a case begins on a server another one has used: every goal cancelled and the job and the crafts stopped, in one tick. A `stop` alone
/// leaves the goals, and the next job of one (a farm fetching its fuel) then runs into the case, or not, by how busy the PC is.
pub(crate) async fn begin(w: &World<'_>, case: &str) -> R<()> {
    let left = w
        .lua(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local goals = mod("goals") for _, g in ipairs(storage.goals and storage.goals[0] and storage.goals[0].list or {}) do if g.status ~= "CANCELLED" then goals.cancel(rec.id, g) end end mod("jobs").stop(rec) mod("crafts").cancel(rec, "all") rcon.print(tostring(rec.job and rec.job.describe) .. ", " .. rec.entity.crafting_queue_size .. " crafts")"##)
        .await?;
    check_eq!(
        case,
        left.trim(),
        "nil, 0 crafts",
        "nothing of the case before is still on its way"
    );
    Ok(())
}

pub(crate) fn strs(v: &Value) -> Vec<String> {
    list(v)
        .iter()
        .map(|x| x.as_str().unwrap_or("").to_string())
        .collect()
}

pub(crate) fn keys(v: &Value) -> Vec<String> {
    v.as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

/// `want.every((w) => list?.includes(w))`.
pub(crate) fn has(v: &Value, want: &[&str]) -> bool {
    let l = list(v);
    want.iter().all(|w| l.iter().any(|x| x == w))
}

/// JavaScript's `Object.values` of a Lua table that may be an array or an object.
pub(crate) fn values(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o.values().cloned().collect(),
        _ => vec![],
    }
}

pub(crate) fn parse(s: &str) -> R<Value> {
    wire::parse(s.trim()).map_err(|e| format!("not JSON ({e}): {s}"))
}

/// One case: a new server, every check in the TS order.
async fn one(name: &str, brief_of: &RefCell<BTreeMap<String, String>>, server: &Server) -> R<()> {
    let started = Instant::now();
    let w = start_planet(server, name, None).await?;
    if name == "lignumis" {
        println!("  {}", lignumis::check_fresh_walk(&w).await?);
        println!("  {}", steam::check_pipe_net(&w).await?);
    }
    let raw = w
        .lua(&tpl(
            FACTS,
            &[
                ("S", &json!(w.surface)),
                ("R", &(RADIUS * 32)),
                ("ASK", &json!(ASK)),
            ],
        ))
        .await?;
    if !raw.starts_with('{') {
        return Err(format!("Reading the facts failed: {raw}"));
    }
    let facts = parse(&raw)?;
    if let Err(e) = check_facts(name, &facts) {
        eprintln!(
            "{name}: what the game has: {}",
            serde_json::to_string_pretty(&facts).unwrap_or_default()
        );
        return Err(e);
    }
    println!("  {}", late::check_kit(name, &w).await?);
    println!("  {}", late::check_milestones(name, &w).await?);
    let tipped = check_tips(name, &w).await?;
    println!("  {}", late::check_compat(name, &w).await?);
    if name == "nauvis" {
        check_placeholders(&w).await?;
    }
    if name == "gleba-reborn" {
        println!("  {}", check_categories(&w).await?);
    }
    println!("  {}", check_makeable(name, &w).await?);
    let (brief, line) = world::check_world(name, &w, &facts).await?;
    brief_of
        .borrow_mut()
        .insert(name.to_string(), brief.clone());
    println!("  {line}");
    pins_agree(
        w.server,
        &format!("game.surfaces[{}]", json!(w.surface)),
        60,
    )
    .await?;
    // (Planting at the start, before the other checks research anything; checked with the tower flip later.)
    let planting_before = w.game.world(json!({})).await?;
    if name == "obsidiax" {
        println!("  {}", site::check_fuel_hint(&w).await?);
    }
    println!("  {}", print_notes(name, &w).await?);
    if name == "obsidiax" || name == "fulgora" {
        println!("  {}", peat::check_native(name, &w).await?);
    }
    println!("  {}", peat::check_fuel(name, &w).await?);
    if name == "fulgora" || name == "fulgora-ext" {
        println!("  {}", world::check_no_fuel(name, &w).await?);
    }
    println!("  {}", world::check_imports(name, &w).await?);
    if ["gleba", "gleba-reborn", "fulgora", "fulgora-ext"].contains(&name) {
        println!("  {}", world::check_oil(name, &w).await?);
    }
    if name == "lignumis" {
        println!("  {}", peat::check_burner_plan(&w).await?);
        println!("  {}", lignumis::check_stone_effort(&w).await?);
        println!("  {}", lignumis::check_outpost_blockers(&w).await?);
        println!("  {}", peat::check_peat_chest(&w).await?);
        println!("  {}", peat::check_peat_chest_safety(&w).await?);
        println!("  {}", peat::check_peat_ring(&w).await?);
        println!("  {}", lignumis::check_supply_chest(&w).await?);
        println!("  {}", lignumis::check_next_pack(&w).await?);
        println!("  {}", lignumis::check_gold_outlet(&w).await?);
    }
    println!("  {}", peat::check_rev(&w).await?);
    println!("  {}", peat::check_modded(name, &w).await?);
    if name == "nauvis" {
        println!("  {}", check_uranium(&w).await?);
    }
    if ["obsidiax", "lignumis", "fulgora", "nauvis"].contains(&name) {
        println!("  {}", advice::check_advice(name, &w).await?);
    }
    if name == "obsidiax" {
        println!("  {}", advice::check_starter_chest(&w).await?);
    }
    println!("  {}", advice::check_liquids(name, &w).await?);
    println!(
        "  {}",
        advice::check_planting(name, &w, &planting_before).await?
    );
    if name == "obsidiax" || name == "nauvis" {
        println!("  {}", advice::check_cold_brief(name, &brief)?);
    }
    if name == "obsidiax" {
        println!("  {}", site::check_obsidiax_site(&w).await?);
        println!("  {}", site::check_lava_heat(&w).await?);
        println!("  {}", site::check_lab_energy(&w).await?);
    }
    if name == "gleba" {
        println!("  {}", late::check_tower_planners(&w).await?);
    }
    if name == "lignumis" {
        println!("  {}", site::check_tower_soil(&w).await?);
        println!("  {}", lignumis::check_seed_loop(&w, false).await?);
        println!("  {}", lignumis::check_seed_loop(&w, true).await?);
        println!("  {}", lignumis::check_gold_farm(&w).await?);
    }
    if name == "gleba" || name == "nauvis" {
        println!("  {}", late::check_plant_hints(&w, name).await?);
    }
    println!("  {}", late::check_brief_stable(&w, &brief).await?);
    println!("  {}", late::check_no_second_kit(&w).await?);
    if name == "lignumis" {
        println!("  {}", steam::check_pipe_join(&w).await?);
        println!("  {}", steam::check_supply(&w).await?);
    }
    if name == "obsidiax" {
        println!("  {}", site::check_seed_goal(&w).await?);
        println!("  {}", site::check_replan(&w).await?);
        println!("  {}", site::check_no_flip(&w).await?);
        println!("  {}", site::check_burner_science(&w).await?);
    }
    if ["lignumis", "fulgora", "nauvis"].contains(&name) {
        println!("  {}", late::check_trigger_exec(name, &w).await?);
    }
    if name == "nauvis" {
        println!("  {}", site::check_plate_trigger(&w).await?);
    }
    if name == "fulgora" {
        println!("  {}", late::check_delivery(&w).await?);
        println!("  {}", late::check_recycle_step(&w).await?);
    }
    // (Last: it researches everything.)
    if name == "fulgora" {
        println!("  {}", machines::check_fallback(&w).await?);
    }
    let copy = if name == "obsidiax" {
        " (fixture copy)"
    } else {
        ""
    };
    let patches = {
        let k = keys(&facts["resources"]);
        if k.is_empty() {
            "no patches".to_string()
        } else {
            k.join(", ")
        }
    };
    println!(
        "{name}: passed{copy} (on {}, {}; {} chunks generated; {patches}; {tipped}; {} s)",
        w.surface,
        w.tile,
        w.chunks,
        started.elapsed().as_secs()
    );
    Ok(())
}

pub async fn run() -> R<()> {
    let wanted = crate::case::selector("PLANET").unwrap_or_else(|| NAMES.join(","));
    let names: Vec<String> = wanted
        .split(',')
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    for n in &names {
        if !NAMES.contains(&n.as_str()) {
            return Err(format!(
                "No planet case {n}; there are {}",
                NAMES.join(", ")
            ));
        }
    }
    // `CASE=a,b`: only those of the obsidiax checks, none of the planets' own.
    let only: Option<Vec<String>> =
        crate::case::selector("CASE").map(|c| c.split(',').map(|n| n.trim().to_string()).collect());
    const CASES: [&str; 2] = ["cube-cycle", "farm-supply"];
    if let Some(n) = only.iter().flatten().find(|n| !CASES.contains(&n.as_str())) {
        return Err(format!(
            "No planets CASE {n}; there are {}",
            CASES.join(", ")
        ));
    }
    let all = only.is_none();
    let asked = |case: &str| only.as_ref().is_none_or(|o| o.iter().any(|n| n == case));
    // The brief of a case started twice (a new server each time) must be the same: it's from map generation only.
    let again = "gleba";
    with_session("planets", async |session| {
        let briefs = RefCell::new(BTreeMap::new());
        let mut failed = 0;
        for name in names.iter().filter(|_| all) {
            let o = options(name, ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| one(name, &briefs, server).await)
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("{name}: FAILED {e}");
            }
        }
        let expected = briefs.borrow().get(again).cloned();
        if let Some(expected) = expected {
            let o = options(again, ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, again, None).await?;
                    let b = w.game.world(json!({})).await?;
                    check_eq!(
                        "planets/again",
                        und(&b, "brief"),
                        json!(expected),
                        "{again}: the same brief on a second new server"
                    );
                    println!("{again} again: the same brief on a second new server");
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("{again} again: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "fulgora") {
            let o = options("fulgora", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "fulgora", None).await?;
                    println!("  {}", late::check_busy_machines(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("fulgora busy machines: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "fulgora") {
            let o = options("fulgora", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "fulgora", None).await?;
                    println!("  {}", late::check_night_corpse(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("fulgora night corpse: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "fulgora") {
            let o = options("fulgora", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "fulgora", None).await?;
                    println!("  {}", late::check_recycler_build(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("fulgora recycler: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "fulgora") {
            let o = options("fulgora", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "fulgora", None).await?;
                    println!("  {}", late::check_sorting_fresh(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("fulgora sorting fresh: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "fulgora") {
            for (science, drill) in [(false, false), (true, false), (false, true)] {
                let o = options("fulgora", ports::PLANETS)?;
                let r = session
                    .server(o, async |server: &Server| {
                        let w = start_planet(server, "fulgora", None).await?;
                        println!("  {}", late::check_sorting_cell(&w, science, drill).await?);
                        Ok(())
                    })
                    .await;
                if let Err(e) = r {
                    failed += 1;
                    eprintln!(
                        "fulgora sorting cell (science {science}, drill {drill}): FAILED {e}"
                    );
                }
            }
        }
        if all && names.iter().any(|n| n == "gleba") {
            let o = options("gleba", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "gleba", None).await?;
                    println!("  {}", burns::check_gleba(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("gleba burns: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "nauvis") {
            let o = options("nauvis", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "nauvis", None).await?;
                    println!("  {}", burns::check_wood_base(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("wood base: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "nauvis") {
            let o = options("nauvis", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "nauvis", None).await?;
                    println!("  {}", burns::check_no_coal_ore(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("no coal ore: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "nauvis") {
            let mut o = options("nauvis", ports::PLANETS)?;
            burns::coal_no_fuel(&mut o);
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "nauvis", None).await?;
                    println!("  {}", burns::check_coal_no_fuel(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("coal no fuel: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_cube_fuel(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax cube fuel: FAILED {e}");
            }
        }
        if asked("cube-cycle") && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_cube_cycle(&w, 0, false).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax cube cycle: FAILED {e}");
            }
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_cube_cycle(&w, 0, true).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax cubes in the tower: FAILED {e}");
            }
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_cube_cycle(&w, 2, false).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax cube bootstrap: FAILED {e}");
            }
        }
        if asked("farm-supply") && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_farm_supply(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax farm supply: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_far_lava(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax far lava: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_seed_loop(&w).await?);
                    println!("  {}", site::check_hand_busy(&w).await?);
                    println!("  {}", site::check_plant_clear(&w).await?);
                    println!("  {}", burns::check_coal_gone(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax seed loop: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "nauvis") {
            let mut o = options("nauvis", ports::PLANETS)?;
            o.space_age = true;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "nauvis", None).await?;
                    println!("  {}", machines::check_only_big(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("nauvis with Space Age: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_midrun_exhaust(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax mid-run exhaust: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_soak(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax soak: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_no_coal(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax no coal: FAILED {e}");
            }
        }
        if all && names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_column_search(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax column search: FAILED {e}");
            }
        }
        if failed > 0 {
            println!("{failed} planet checks failed.");
            return Err(format!("{failed} planet checks failed"));
        }
        println!("All {} planet cases passed.", names.len());
        Ok(())
    })
    .await
}
