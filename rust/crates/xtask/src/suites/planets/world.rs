//! The world op against the facts read from the game, and the goal checks that depend on what a planet gives (fuel, oil, imports).
use super::{has, keys, parse, re, strs, tool};
use crate::case::falsy;
use crate::planets::World;
use crate::suites::util::{list, tpl, und};
use crate::{R, check, check_eq, check_match};
use engineer_core::wire;
use serde_json::{Value, json};
use std::time::Instant;

const BRIEF_MAX: usize = 900;
const STATUS_MAX: usize = 600;

// The brief's first sentence: how the planet's start works (world.lua source_summary, from prototype evidence, not the planet's
// name), and the plants static facts tie to the surface (planted).
pub(super) fn summary(name: &str) -> &'static str {
    match name {
        "nauvis" => "Standard start: mine iron-ore, copper-ore, coal and stone from patches.",
        "gleba" | "gleba-reborn" => {
            "Grow and harvest fruit from seed; gather starting ore from stromatolites and stone from patches."
        }
        "lignumis" => {
            "Harvest wood and grow more trees from seed; peat and stone also come from patches."
        }
        "obsidiax" => {
            "No resource patches: harvest mature rock plants for materials and grow more from seeds."
        }
        _ => {
            "Gather scrap from patches and salvage ruins; recycling turns scrap into other materials."
        }
    }
}

// (Fulgora's seeds exist but grow nowhere there: an unassociated seed makes no planting world.)
pub(super) fn planted(name: &str) -> &'static [&'static str] {
    match name {
        "gleba" | "gleba-reborn" => &["jellystem", "yumako-tree"],
        "lignumis" => &["tree-plant"],
        "obsidiax" => &["copper-rock-tree", "iron-rock-tree", "wood-rock-tree"],
        _ => &[],
    }
}

pub(super) fn planet_of(name: &str) -> &'static str {
    crate::planets::case(name).map_or("", |c| c.planet)
}

/// An empty Lua list comes back as `{}`: a value expected to be a list reads as one.
pub(super) fn arr(v: &Value) -> Vec<Value> {
    list(v)
}

fn f64_of(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

// The world op (mod/scripts/knowledge/world.lua) against the facts read above: tile fluids, nature, spoils, fuels, imports, research by doing;
// brief and status within their budgets and the same when asked twice; the brief (static, map generation only) the same after
// mining near home and with home moved. Prints both, and the profile's time.
pub(super) async fn check_world(name: &str, w: &World<'_>, f: &Value) -> R<(String, String)> {
    let case = "planets/world";
    let a = w.game.world(json!({})).await?;
    let b = w.game.world(json!({})).await?;
    let p = &a["world"];
    let c = &p["center"];
    let time = w
        .lua(&tpl(
            r##"__ai-engineer-nayfall__ local W = mod('world') local f, s = game.forces.player, game.surfaces["@S@"] local c = {x = @X@, y = @Y@} local pr = helpers.create_profiler() local q = W.profile(f, s, c) W.brief(q) W.status(q) pr.stop() rcon.print({"", pr})"##,
            &[("S", &w.surface), ("X", &c["x"]), ("Y", &c["y"])],
        ))
        .await?;
    let (st, dy) = (&p["static"], &p["dynamic"]);
    // (Tile fluids and nature near home, which the profile is worked out from.)
    let near = parse(
        &w.lua(&tpl(
            r##"__ai-engineer-nayfall__ local F = mod('world_facts') local s = game.surfaces["@S@"] local c = {x = @X@, y = @Y@} rcon.print(helpers.table_to_json({fluids = F.fluids_near(s, c), nature = F.nature(s, c)}))"##,
            &[("S", &w.surface), ("X", &c["x"]), ("Y", &c["y"])],
        ))
        .await?,
    )?;
    let want_unavailable: Vec<Value> = if falsy(&st["patches"]) {
        vec![json!("mine_patch")]
    } else {
        vec![]
    };
    check_eq!(
        case,
        st.get("unavailable_tools")
            .cloned()
            .unwrap_or_else(|| json!([])),
        json!(want_unavailable),
        "static: mine_patch is unavailable exactly where no drillable patch is placed"
    );
    // The static tiles' fluids, from the prototypes.
    let static_tiles: Vec<(String, Value)> = arr(&st["fluids"])
        .iter()
        .flat_map(|x| {
            strs(&x["tiles"])
                .into_iter()
                .map(|t| (t, x["fluid"].clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    let tile_names: Vec<&String> = static_tiles.iter().map(|(t, _)| t).collect();
    let tile_fluid_text = w
        .lua(&format!(
            r##"local o = {{}} for _, t in ipairs(helpers.json_to_table('{}') or {{}}) do local p = prototypes.tile[t] o[t] = p and p.fluid and p.fluid.name or "none" end rcon.print(helpers.table_to_json(o))"##,
            json!(tile_names)
        ))
        .await?;
    let tile_fluid = if tile_fluid_text.is_empty() {
        json!({})
    } else {
        parse(&tile_fluid_text)?
    };
    // Mine (remove) one nature entity near home, then ask again, and with home 200 tiles away.
    let mined = w
        .lua(&tpl(
            r##"local s = game.surfaces["@S@"] local e = s.find_entities_filtered{position = {@X@, @Y@}, radius = 256, type = {"tree", "simple-entity", "plant", "fish"}, limit = 1}[1] if e then local n = e.name e.destroy() rcon.print(n) else rcon.print("none") end"##,
            &[("S", &w.surface), ("X", &c["x"]), ("Y", &c["y"])],
        ))
        .await?;
    let after_mining = w.game.world(json!({})).await?;
    let moved = w
        .game
        .world(json!({"surface": w.surface, "position": {"x": f64_of(&c["x"]) + 200.0, "y": f64_of(&c["y"]) + 200.0}}))
        .await?;
    let verdict = async {
        let brief = a["brief"].as_str().unwrap_or("");
        let status = a["status"].as_str().unwrap_or("");
        check!(case, brief.starts_with(summary(name)), "the brief starts with \"{}\" (got \"{brief}\")", summary(name));
        check!(case, !re(r"\bNo [\w-]+(, [\w-]+)* on this planet\b|placed by script")?.is_match(brief), "no blanket absence or scripted line ({brief})");
        let planted_names: Vec<String> = arr(&st["planted"]).iter().map(|x| x["name"].as_str().unwrap_or("").to_string()).collect();
        if !planted(name).is_empty() {
            check!(case, planted(name).iter().all(|n| planted_names.iter().any(|p| p == n)), "planted: {:?} (got {planted_names:?})", planted(name));
        } else {
            check_eq!(case, planted_names, Vec::<String>::new(), "nothing planted here: seeds that grow elsewhere don't count (got {planted_names:?})");
        }
        check_eq!(case, a["brief"], b["brief"], "the same brief when asked twice");
        check_eq!(case, a["status"], b["status"], "the same status when asked twice");
        check_eq!(case, after_mining["brief"], a["brief"], "the same brief after mining {mined} near home");
        check_eq!(case, moved["brief"], a["brief"], "the same brief with home moved");
        check!(case, !brief.is_empty() && wire::len(brief) <= BRIEF_MAX, "brief within {BRIEF_MAX} ({})", wire::len(brief));
        check!(case, !status.is_empty() && wire::len(status) <= STATUS_MAX, "status within {STATUS_MAX} ({})", wire::len(status));
        check_eq!(case, p["planet"], json!(planet_of(name)), "the engineer's planet");
        for (t, fl) in &static_tiles {
            check_eq!(case, tile_fluid[t], *fl, "static: {t} gives {fl}");
        }
        // Near home: each tile's fluid as the game has it; the facts (a wider square) count at least as many.
        for fl in arr(&near["fluids"]) {
            for (t, n) in fl["tiles"].as_object().into_iter().flatten() {
                check_eq!(case, f["tiles"][t]["fluid"], fl["fluid"], "{t} gives {}", fl["fluid"]);
                check!(case, f64_of(n) > 0.0 && f64_of(n) <= f64_of(&f["tiles"][t]["n"]), "{t}: {n} tiles (facts {})", f["tiles"][t]["n"]);
            }
        }
        let static_fluids: Vec<Value> = arr(&st["fluids"]).iter().map(|x| x["fluid"].clone()).collect();
        let near_fluids: Vec<Value> = arr(&near["fluids"]).iter().map(|x| x["fluid"].clone()).collect();
        let tiles_of = |fluid: &str| -> Value { arr(&near["fluids"]).into_iter().find(|x| x["fluid"] == fluid).map(|x| x["tiles"].clone()).unwrap_or(json!({})) };
        // Nature near home: each kind is near spawn in the facts and gives what the game says; the static kinds too, where present.
        for k in arr(&near["nature"]) {
            let n = k["name"].as_str().unwrap_or("");
            check!(case, !falsy(&f["nature"][n]), "{n} near spawn");
            let gives: Vec<String> = strs(&k["gives"]);
            let g: Vec<&str> = gives.iter().map(String::as_str).collect();
            check!(case, has(&f["nature"][n]["products"], &g), "{n} gives {gives:?} (facts {})", f["nature"][n]["products"]);
        }
        for k in arr(&st["nature"]) {
            let n = k["name"].as_str().unwrap_or("");
            if !falsy(&f["nature"][n]) {
                let gives: Vec<String> = strs(&k["gives"]);
                let g: Vec<&str> = gives.iter().map(String::as_str).collect();
                check!(case, has(&f["nature"][n]["products"], &g), "static: {n} gives {gives:?}");
            }
        }
        let spoil = |item: &str| arr(&st["spoils"]).into_iter().find(|x| x["item"] == item);
        let fuels = arr(&dy["fuels"]);
        let wood = fuels.iter().find(|x| x["name"] == "wood");
        // (Lignumis gives wood its own fuel category, "wood".)
        if let Some(wd) = wood {
            check!(case, wd["mj"] == json!(2) && !arr(&wd["categories"]).is_empty(), "wood: 2 MJ, with its fuel categories ({wd})");
        }
        let mut sorted = fuels.clone();
        sorted.sort_by(|x, y| {
            f64_of(&y["mj"]).total_cmp(&f64_of(&x["mj"])).then_with(|| x["name"].as_str().unwrap_or("").cmp(y["name"].as_str().unwrap_or("")))
        });
        check_eq!(case, fuels.iter().map(|x| x["name"].clone()).collect::<Vec<_>>(), sorted.iter().map(|x| x["name"].clone()).collect::<Vec<_>>(), "fuels by MJ, then name");
        let imports = arr(&dy["imports"]);
        let imported = |item: &str| imports.iter().any(|x| x["item"] == item);
        let research = strs(&dy["research_by_doing"]);
        check!(
            case,
            imports.len() <= 5 && arr(&dy["makeable"]["materials"]).len() <= 12 && research.len() <= 5,
            "imports 5, materials 12, research 5 at most"
        );
        if !imports.is_empty() {
            check!(case, status.starts_with("Imports: "), "imports first in the status");
        }
        match name {
            "nauvis" => {
                check!(case, static_fluids.contains(&json!("water")) && near_fluids.contains(&json!("water")), "water");
                check!(case, wire::len(brief) <= 160, "a short brief on Nauvis ({})", wire::len(brief));
                check!(case, wood.is_some(), "wood among the fuels");
                check_eq!(case, imports, Vec::<Value>::new(), "nothing to import on Nauvis");
            }
            "gleba" => {
                let s = spoil("iron-bacteria");
                check_eq!(case, vec![s.as_ref().map(|x| und(x, "to")).unwrap_or(json!(null)), s.as_ref().map(|x| und(x, "ticks")).unwrap_or(json!(null))], vec![json!("iron-ore"), json!(3600)], "iron bacteria -> iron ore in 1 min");
                check!(case, !research.iter().any(|r| r.contains("crude-oil")), "no crude-oil research on Gleba ({research:?})");
                check!(case, !imported("iron-plate"), "Gleba doesn't import iron plates");
            }
            "gleba-reborn" => {
                check_eq!(case, spoil("iron-bacteria").map(|x| x["to"].clone()), Some(json!("spoilage")), "iron bacteria -> spoilage");
                let ore: Vec<Value> = arr(&st["spoils"]).into_iter().filter(|x| x["to"].as_str().is_some_and(|t| t.ends_with("-ore"))).collect();
                check_eq!(case, ore, Vec::<Value>::new(), "nothing spoils into ore");
            }
            "lignumis" => {
                check!(case, !strs(&dy["makeable"]["assemblers"]).iter().any(|x| x == "burner-lamp"), "a burner lamp isn't an assembler");
                check!(case, wood.is_some(), "wood among the fuels");
                if imported("iron-plate") {
                    check!(
                        case,
                        imports.iter().any(|x| x["item"] == "iron-plate" && strs(&x["from"]).iter().any(|p| p == "nauvis")),
                        "iron-plate from nauvis ({})",
                        json!(imports)
                    );
                    check_match!(case, status, r"iron-plate: not here \(on [^)]*nauvis[^)]*\): ask your owner to bring some", "the status asks for iron plates");
                } else {
                    // (Not forced: the horizon decides. Say why, for the owner.)
                    println!(
                        "  NOTE: Lignumis imports no iron-plate. Makeable: {}; imports: {}; research: {}",
                        dy["makeable"],
                        json!(imports),
                        json!(research)
                    );
                }
            }
            "obsidiax" => {
                check!(case, static_fluids.contains(&json!("lava")) && near_fluids.contains(&json!("lava")), "lava");
                let plate = re("plate")?;
                let needs = re("needs import")?;
                check!(case, !research.iter().any(|r| plate.is_match(r) && !needs.is_match(r)), "no plate triggers unless needing an import ({research:?})");
                check!(case, !imported("iron-plate"), "Obsidiax doesn't import iron plates");
            }
            "fulgora" => {
                check!(
                    case,
                    static_fluids.contains(&json!("heavy-oil")) && !static_fluids.contains(&json!("water")) && near_fluids.contains(&json!("heavy-oil")),
                    "heavy oil, no water"
                );
                check!(case, !imported("wood"), "Fulgora doesn't import wood");
            }
            _ => {
                check!(case, !falsy(&tiles_of("fulgora-sludge")["oil-ocean-deep"]), "sludge on oil-ocean-deep");
                check!(case, !falsy(&tiles_of("fulgora-chemical-muck")["oil-ocean-shallow"]), "muck on oil-ocean-shallow");
                let oily = keys(&tiles_of("heavy-oil"));
                let two = re(r"-2$")?;
                check!(case, !oily.is_empty() && oily.iter().all(|t| two.is_match(t)), "heavy oil only on -2 tiles ({oily:?})");
                check!(case, !imported("wood"), "Fulgora doesn't import wood");
            }
        }
        if name != "fulgora" && name != "fulgora-ext" {
            check!(case, !fuels.is_empty(), "fuels found");
        }
        Ok::<(), String>(())
    }
    .await;
    if verdict.is_err() {
        eprintln!(
            "{name}: world op: {}",
            serde_json::to_string_pretty(&a).unwrap_or_default()
        );
        eprintln!(
            "{name}: after mining {mined}: {}\nhome moved: {}",
            after_mining["brief"], moved["brief"]
        );
    }
    verdict?;
    let brief = a["brief"].as_str().unwrap_or("").to_string();
    println!("  brief ({}): {brief}", wire::len(&brief));
    println!(
        "  status ({}): {}",
        wire::len(a["status"].as_str().unwrap_or("")),
        a["status"].as_str().unwrap_or("")
    );
    Ok((
        brief,
        format!(
            "world op: {}; brief unchanged after mining {mined} and with home moved",
            time.replace("Duration: ", "")
        ),
    ))
}

/// `r.ok ? r.result : r` of the checks: the goal an add answered, or the whole failure.
fn goal_of(r: &Value) -> Value {
    if r["ok"] == json!(true) {
        r["result"].clone()
    } else {
        r.clone()
    }
}

// A goal whose only buildable machine is a burner nothing here fuels is blocked naming it and asking the owner for a fuel (Fulgora at
// the start: the stone furnace, no chemical fuel); with solid fuel from the ruins (Fulgora Extended) it isn't.
pub(super) async fn check_no_fuel(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/no-fuel";
    let r = tool(w, "goal", json!({"item": "stone-brick", "per_minute": 10})).await?;
    let goal = goal_of(&r);
    let text = goal.to_string();
    if name == "fulgora" {
        // (Fuel another planet has is asked of the owner.)
        check!(
            case,
            goal["status"] == "BLOCKED"
                && re("NEEDS_IMPORT")?.is_match(goal["reason"].as_str().unwrap_or(""))
                && re("stone-furnace needs chemical fuel; none obtainable here yet")?
                    .is_match(&text)
                && !falsy(&goal["ask_owner"]["item"]),
            "a stone-brick goal on Fulgora is blocked for fuel, asking for some ({text})"
        );
    } else {
        check!(
            case,
            goal["status"] == "ACTIVE" && !re("NO_FUEL")?.is_match(&text),
            "a stone-brick goal on Fulgora Extended is taken up, not blocked for fuel ({text})"
        );
    }
    if !falsy(&goal["id"]) {
        tool(w, "goal", json!({"action": "cancel", "id": goal["id"]})).await?;
    }
    let reason = if falsy(&goal["reason"]) {
        String::new()
    } else {
        format!(" ({})", goal["reason"].as_str().unwrap_or(""))
    };
    Ok(format!(
        "stone-brick goal: {}{reason}",
        goal["status"].as_str().unwrap_or("undefined")
    ))
}

// D2: what can't be had on the planet is asked of the owner (NEEDS_IMPORT, ask_owner). Oil products where there is no crude oil
//: a plastic goal on Gleba is blocked by what its own route lacks (the biochamber's fuel: a
// fluid is never imported, and never a Nauvis oil fallback), never planned from crude oil mined or asked of the owner. On Fulgora
// (heavy oil shores, no crude) it is planned from what the planet gives or blocked naming what it lacks, again with no crude oil in it.
pub(super) async fn check_oil(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/oil";
    let r = tool(w, "goal", json!({"item": "plastic-bar", "per_second": 0.2})).await?;
    let goal = goal_of(&r);
    let text = goal.to_string();
    let trace: String = w
        .lua(r##"__ai-engineer-nayfall__ local g for _, x in ipairs(storage.goals[0] and storage.goals[0].list or {}) do if x.item == "plastic-bar" then g = x end end rcon.print(g and serpent.line(g.trace, {comment = false}):sub(1, 3000) or "none")"##)
        .await?;
    check!(
        case,
        !falsy(&goal["id"]) && trace.trim() != "none",
        "a plastic goal was taken on, with its trace ({text})"
    );
    check!(
        case,
        !re(r"crude-oil: [\d.]+/s mined from crude-oil")?.is_match(&trace)
            && !re(r"NEEDS_IMPORT: needs (crude-oil|petroleum-gas)")?.is_match(&text),
        "no crude oil mined or imported for plastic on {name} ({})",
        trace.chars().take(300).collect::<String>()
    );
    if name == "gleba" || name == "gleba-reborn" {
        // (Gleba makes plastic its own way, through the biochamber: blocked there by what it names, never by crude oil from elsewhere.)
        // Wild plants are a finite patch: ACTIVE only when the plants standing near home cover 30 game minutes of what the plan
        // harvests of them (counted here from the world, not the mod's own count); else BLOCKED, the plants' shortfall named.
        let reason = goal["reason"].as_str().unwrap_or("");
        if goal["status"] == "BLOCKED" {
            check!(
                case,
                re("NO_FUEL|UNKNOWN_CAPABILITY|NO_WELL|NO_SOURCE")?.is_match(reason),
                "plastic on Gleba is blocked by something it names ({text}) TRACE {trace}"
            );
            if reason.contains("NO_SOURCE: only") {
                check_match!(
                    case,
                    reason,
                    r"NO_SOURCE: only \d+ \S+ near home, [\d.]+/s of \S+ needs \d+ for 30 min: .*(agricultur|farm)",
                    "{reason}"
                );
            }
        } else {
            let wild = re(r#""(\S+): ([\d.]+)/s harvested from existing (\S+) near home"#)?;
            let found: Vec<_> = wild.captures_iter(&trace).collect();
            check!(
                case,
                goal["status"] == "ACTIVE" && !found.is_empty(),
                "plastic on Gleba is blocked, or active on named wild plants ({text}) TRACE {trace}"
            );
            for m in found {
                let (item, rate, plant) = (&m[1], &m[2], &m[3]);
                let counted = parse(
                    &w.lua(&format!(
                        r##"local s=game.surfaces[{}] local e=s.find_entities_filtered{{type="character"}}[1] local c=e and e.position or {{x=0,y=0}} local n=s.count_entities_filtered{{name={},position=c,radius=256}} local y=0 for _,p in pairs(prototypes.entity[{}].mineable_properties.products or {{}}) do if p.name=={} then y=y+(p.amount or ((p.amount_min or 1)+(p.amount_max or 1))/2)*(p.probability or 1) end end rcon.print(helpers.table_to_json({{n=n,y=y}}))"##,
                        json!(w.surface),
                        json!(plant),
                        json!(plant),
                        json!(item)
                    ))
                    .await?,
                )?;
                let n = f64_of(&counted["n"]);
                let yv = f64_of(&counted["y"]);
                check!(
                    case,
                    n * yv >= rate.parse::<f64>().unwrap_or(f64::NAN) * 1800.0,
                    "{plant}: {n} plants x {yv} {item} cover 30 min of {rate}/s ({trace})"
                );
            }
        }
    }
    if !falsy(&goal["id"]) {
        tool(w, "goal", json!({"action": "cancel", "id": goal["id"]})).await?;
    }
    let reason = if falsy(&goal["reason"]) {
        String::new()
    } else {
        format!(
            " ({})",
            goal["reason"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(220)
                .collect::<String>()
        )
    };
    Ok(format!(
        "plastic goal on {name}: {}{reason}",
        goal["status"].as_str().unwrap_or("undefined")
    ))
}

pub(super) async fn check_imports(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/imports";
    let item = "iron-gear-wheel";
    let started = Instant::now();
    let r = tool(w, "goal", json!({"item": item, "per_minute": 10})).await?;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let goal = goal_of(&r);
    let text = goal.to_string();
    if name == "lignumis" {
        // Both reasons, and no asking: the plates alone wouldn't get it going, for a machine that makes gears is behind a trip to Nauvis.
        let reason = goal["reason"].as_str().unwrap_or("");
        check!(
            case,
            goal["status"] == "BLOCKED"
                && re(r"NEEDS_IMPORT: needs iron-plate, which can't be made on lignumis \(found on [^)]*nauvis[^)]*\)")?.is_match(reason)
                && reason.contains("NEEDS_SPACE_TRAVEL: its research path"),
            "a gear goal on Lignumis says the plates and the trip it needs ({text})"
        );
        check!(
            case,
            falsy(&goal["ask_owner"])
                && !reason.contains("ask your owner")
                && !reason.contains("goes on once"),
            "it asks for nothing and promises nothing while the trip is in the way ({text})"
        );
        let after = w
            .lua(
                "__ai-engineer-nayfall__ local rec = storage.engineers[0] rec.entity.insert{name = 'iron-plate', count = 200} rcon.print(1)",
            )
            .await?;
        check_eq!(case, after.trim(), "1", "the plates are handed over");
        tool(w, "goal", json!({"action": "cancel", "id": goal["id"]})).await?;
        let again = goal_of(&tool(w, "goal", json!({"item": item, "per_minute": 10})).await?);
        let id = again["id"].clone();
        let again = again.to_string();
        check!(
            case,
            again.contains("NEEDS_SPACE_TRAVEL") && !again.contains("NEEDS_IMPORT"),
            "with the plates in hand only the trip is left ({again})"
        );
        tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
        w.lua("__ai-engineer-nayfall__ storage.engineers[0].entity.remove_item{name = 'iron-plate', count = 200} rcon.print(1)")
            .await?;
    } else {
        // (Where gears are only collected from ruins the goal is blocked, truthfully; elsewhere it is taken up, as on
        // fulgora-ext, whose base has the plates to assemble them from.)
        let as_expected = if name == "fulgora" {
            goal["status"] == "BLOCKED"
                && goal["reason"]
                    .as_str()
                    .is_some_and(|r| r.contains("NOT_MADE"))
        } else {
            goal["status"] == "ACTIVE"
        };
        check!(
            case,
            as_expected
                && !re("NEEDS_IMPORT: needs iron-plate")?.is_match(&text)
                && goal["ask_owner"]["item"] != "iron-plate",
            "a gear goal on {name} doesn't ask for iron plates ({text})"
        );
    }
    if !falsy(&goal["id"]) {
        tool(w, "goal", json!({"action": "cancel", "id": goal["id"]})).await?;
    }
    let reason = if falsy(&goal["reason"]) {
        String::new()
    } else {
        format!(" ({})", goal["reason"].as_str().unwrap_or(""))
    };
    Ok(format!(
        "{item} goal (add took {ms:.0} ms): {}{reason}",
        goal["status"].as_str().unwrap_or("undefined")
    ))
}
