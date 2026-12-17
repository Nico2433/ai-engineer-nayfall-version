//! Tool results and hints that speak about this planet, the starter chest, water-like tiles, planting and the cold brief.
use super::world::{arr, planted};
use super::{parse, re, strs, tool};
use crate::case::falsy;
use crate::game::Game;
use crate::planets::World;
use crate::suites::util::{list, und};
use crate::{R, check, check_eq, check_match};
use engineer_core::js;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// `r.ok ? JSON.stringify(r.result) : String(r.error)`.
pub(super) fn txt(r: &Value) -> String {
    if r["ok"] == json!(true) {
        r["result"].to_string()
    } else {
        r["error"].as_str().unwrap_or("undefined").to_string()
    }
}

fn positive(v: &Value) -> bool {
    num(v) > 0.0
}

// Step D (docs/plans/planet-only-context.md): tool results and hints speak about this planet. Behaviour and text together: what a call
// does (a job started, a plan's lines, a make_steps result) and what it says. Obsidiax: observe names the rock plants (growing), 11
// stone are mined off them (direct, in steps and queued: no drills-first refusal, no order waiting for drills), craft/plan point at rock
// plants and research, items and recipes put off-world things as imports, and keep-busy's vanilla preview is left out. Lignumis: a
// burner lab is told its fuel. Fulgora: hand-smelting asks the owner for a fuel. Nauvis: the hand-mining rule and its words as before,
// the order still builds drills first, the preview still there.
const NAUVIS_HAND_RULE: &str = "Not more than 10 stone by hand: call give or insert with the item you want and its count instead. They take it from the base's drills, furnaces and chests, and if there are none, you build drills for it first, by themselves";

const AI: &str = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface local J, T for k, v in pairs(package.loaded) do if k:find("scripts.jobs") then J = v elseif k:find("scripts.tools") then T = v end end "##;

struct Preview {
    ran: bool,
    progress: Value,
    order: Value,
}

// Keep-busy on until its loop has run once (it waits 3 s after any tool call), then observe; off again.
async fn preview(w: &World<'_>) -> R<Preview> {
    tool(w, "stop", json!({})).await?;
    w.game.test_keep_busy(true).await?;
    let mut auto = json!({"ran": false, "progress": false});
    for _ in 0..40 {
        if auto["ran"] == json!(true) {
            break;
        }
        sleep(Duration::from_millis(500)).await;
        auto = parse(&w.lua(&format!("{AI}local a = rec.auto rcon.print(helpers.table_to_json({{ran = a ~= nil and a.status ~= nil, progress = a and a.progress or false}}))")).await?)?;
    }
    let seen = tool(w, "observe", json!({"radius": 16})).await?;
    w.game.test_keep_busy(false).await?;
    tool(w, "stop", json!({})).await?;
    Ok(Preview {
        ran: auto["ran"] == json!(true),
        progress: auto["progress"].clone(),
        order: seen["result"]["engineer"]["build_order"].clone(),
    })
}

pub(super) async fn check_advice(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/advice";
    let mut out: Vec<String> = vec![];
    // Nauvis advice the other planets mustn't get: drills first, steam, coal, chopping trees, asteroid crushers.
    let nauvis_advice = re(
        r"build(ing)? (the )?drills|burner-mining-drill|steam power|coal|chop trees|crusher|iron-ore",
    )?;
    if name == "obsidiax" {
        let seen = tool(w, "observe", json!({"radius": 48})).await?;
        let rock = re(r"rock-tree$")?;
        let plants: Vec<Value> = list(&seen["result"]["nature"])
            .into_iter()
            .filter(|n| rock.is_match(n["name"].as_str().unwrap_or("")))
            .collect();
        let ready_in = re(r"ready in \d+ s")?;
        check!(
            case,
            plants.len() >= 3
                && plants.iter().all(|p| positive(&p["count"])
                    && positive(&p["growing"])
                    && positive(&p["ready_in_s"])
                    && (positive(&p["harvestable"])
                        || ready_in.is_match(p["wait"].as_str().unwrap_or("")))),
            "observe names the growing rock plants ({})",
            seen["result"]["nature"]
        );
        out.push(format!(
            "observe: {}",
            plants
                .iter()
                .map(|p| format!(
                    "{} {} ({} growing, {} s)",
                    p["name"].as_str().unwrap_or(""),
                    p["count"],
                    p["growing"],
                    p["ready_in_s"]
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        // 11 stone off rock plants: a mine job starts, directly and as a step.
        let direct = tool(w, "mine", json!({"name": "stone", "count": 11})).await?;
        let stepped = tool(
            w,
            "steps",
            json!({"steps": [{"action": "mine", "name": "stone", "count": 11}]}),
        )
        .await?;
        for (label, r) in [("mine", direct), ("steps", stepped)] {
            check!(
                case,
                r["ok"] == json!(true) && re(r"mining stone|steps")?.is_match(&txt(&r)),
                "{label} 11 stone starts a job on Obsidiax ({})",
                txt(&r)
            );
            tool(w, "stop", json!({})).await?;
        }
        // Queued: the task runs and only fails for the plants still growing, never for the hand-mining rule.
        tool(
            w,
            "queue",
            json!({"action": "add", "tool": "mine", "args": {"name": "stone", "count": 11}}),
        )
        .await?;
        sleep(Duration::from_millis(2000)).await;
        let q = tool(w, "queue", json!({"action": "list"})).await?;
        let tasks = list(&q["result"]["tasks"]);
        let task = tasks.last().cloned().unwrap_or(Value::Null);
        check!(
            case,
            !falsy(&task)
                && task["status"] != "queued"
                && !re(r"Not more than|drill")?.is_match(task["reason"].as_str().unwrap_or("")),
            "the queued mine of 11 stone ran ({task})"
        );
        tool(w, "stop", json!({})).await?;
        tool(w, "queue", json!({"action": "clear"})).await?;
        // An order of 20 stone: mined (by hand, off the rock plants), not drills first.
        let steps = w.lua(&format!(r##"{AI}local a, why, ores = J.make_steps(rec, "stone", 20) rcon.print(helpers.table_to_json({{steps = a or false, why = why or false, ores = ores or false}}))"##)).await?;
        let made = parse(&steps)?;
        check!(
            case,
            !falsy(&made["steps"]) && made["steps"][0]["action"] == "mine" && falsy(&made["ores"]),
            "20 stone are mined, no drills first ({steps})"
        );
        let crafted = tool(w, "craft", json!({"recipe": "iron-gear-wheel"})).await?;
        let ce = crafted["error"].as_str().unwrap_or("");
        check!(
            case,
            crafted["ok"] != json!(true)
                && ce.contains("iron-plate")
                && !nauvis_advice.is_match(ce)
                && re("research|rock")?.is_match(ce),
            "craft says how plates are had here ({ce})"
        );
        let furnace = tool(w, "craft", json!({"recipe": "stone-furnace"})).await?;
        let fe = furnace["error"].as_str().unwrap_or("");
        check!(
            case,
            furnace["ok"] != json!(true) && fe.contains("rock-tree") && !nauvis_advice.is_match(fe),
            "craft names the rock plants for stone ({fe})"
        );
        out.push(format!("craft: {ce}"));
        out.push(format!("craft: {fe}"));
        let planned = tool(
            w,
            "plan",
            json!({"goal": "iron-gear-wheel", "per_minute": 10}),
        )
        .await?;
        let lines = strs(&planned["result"]["build"]);
        check!(
            case,
            planned["ok"] == json!(true)
                && lines.iter().any(|l| l.contains("rock-tree"))
                && !lines.iter().any(|l| nauvis_advice.is_match(l)),
            "the plan harvests rock plants, no drills or crushers ({})",
            lines.join(" | ")
        );
        out.push(format!("plan: {}", lines.join(" | ")));
        // (The import checks' time in the game, one tick's work: printed.)
        let timed = w
            .lua(&format!(r##"{AI}local p = helpers.create_profiler() pcall(T.run, 0, "items", {{group = "intermediate-products"}}) p.stop() local q = helpers.create_profiler() pcall(T.run, 0, "items", {{search = "plate"}}) q.stop() local r = helpers.create_profiler() pcall(T.run, 0, "recipes", {{item = "iron-plate"}}) r.stop() rcon.print({{"", "items group ", p, ", items search ", q, ", recipes ", r}})"##))
            .await?
            .replace("Duration: ", "");
        out.push(format!("import checks: {timed}"));
        let items = tool(w, "items", json!({"group": "intermediate-products"})).await?;
        let away = list(&items["result"]["elsewhere"]);
        let here: Vec<String> = list(&items["result"]["subgroups"])
            .iter()
            .flat_map(|g| strs(&g["items"]))
            .collect();
        check!(
            case,
            !away.is_empty()
                && !here
                    .iter()
                    .any(|n| away.iter().any(|a| a["name"] == json!(n))),
            "off-world items listed apart ({})",
            json!(away)
        );
        let first_away = away[0]["name"].as_str().unwrap_or("").to_string();
        let recipe = tool(w, "recipes", json!({"item": first_away})).await?;
        check!(
            case,
            recipe["ok"] == json!(true)
                && recipe["result"]["import"].as_str().is_some_and(|s| s
                    .contains("can't be made on obsidiax; ask your owner to bring it (found on ")),
            "recipes for {first_away} answers as an import ({})",
            txt(&recipe)
        );
        out.push(format!(
            "recipes {first_away}: {}",
            recipe["result"]["import"].as_str().unwrap_or("")
        ));
        // Keep-busy's vanilla preview isn't shown here: base_progress is the milestone record.
        let busy = preview(w).await?;
        let record = strs(&busy.order["base_progress"]);
        check!(
            case,
            busy.ran
                && busy.progress == json!(false)
                && !falsy(&busy.order)
                && record.first().is_some_and(|r| r.starts_with("state: "))
                && !re(r"drill|furnace pairs|steam power")?.is_match(&record.join(" ")),
            "no vanilla build order preview on Obsidiax, the milestone record instead (ran {}, progress {}, order {})",
            busy.ran,
            busy.progress,
            busy.order
        );
        out.push(format!(
            "keep-busy: {}, no preview",
            busy.order["doing"].as_str().unwrap_or("undefined")
        ));
    }
    if name == "lignumis" {
        // Iron isn't on Lignumis: find, mine and craft say to ask the owner to bring it, not "none found" or "not researched".
        // (A mine job that starts says so when its search finds nothing: its job_failed.)
        let failure = async |n: &str, a: Value| -> R<String> {
            let before = w.game.poll(0).await?;
            let last = list(&before["items"])
                .iter()
                .map(|i| i["id"].as_i64().unwrap_or(0))
                .max()
                .unwrap_or(0)
                .max(0);
            let r = tool(w, n, a).await?;
            if r["ok"] != json!(true) || n != "mine" {
                return Ok(txt(&r));
            }
            for _ in 0..40 {
                sleep(Duration::from_millis(250)).await;
                let p = w.game.poll(last).await?;
                if let Some(ended) = list(&p["items"])
                    .into_iter()
                    .find(|x| x["kind"] == "job_failed" || x["kind"] == "job_done")
                {
                    return Ok(ended["data"].to_string());
                }
            }
            Ok(txt(&r))
        };
        tool(w, "stop", json!({})).await?;
        let asks = re(
            r"can't be made on lignumis; ask your owner to bring (?:it|\d+) \(found on [^)]*nauvis",
        )?;
        for (n, a) in [
            ("find", json!({"name": "iron-ore"})),
            ("mine", json!({"name": "iron-ore"})),
            ("mine", json!({"name": "iron plates"})),
            ("craft", json!({"recipe": "iron-plate"})),
        ] {
            let why = failure(n, a.clone()).await?;
            check!(
                case,
                asks.is_match(&why),
                "{n} {a} asks for an import ({why})"
            );
        }
        tool(w, "stop", json!({})).await?;
        // Plates the owner brought: the gear recipe (locked at Lignumis's start) is said to need research, not an import; once
        // researched they craft into gears.
        w.lua(&format!(
            r##"{AI}e.insert{{name = "iron-plate", count = 2}} rcon.print("ok")"##
        ))
        .await?;
        let locked = tool(w, "craft", json!({"recipe": "iron-gear-wheel"})).await?;
        check!(
            case,
            locked["ok"] != json!(true)
                && locked["error"]
                    .as_str()
                    .unwrap_or("")
                    .contains("isn't researched yet"),
            "locked gears with plates held: research, not an import ({})",
            txt(&locked)
        );
        let was = w.lua(&format!(r##"{AI}local r = e.force.recipes["iron-gear-wheel"] local was = r.enabled r.enabled = true rcon.print(tostring(was))"##)).await?;
        let gears = tool(w, "craft", json!({"recipe": "iron-gear-wheel"})).await?;
        check!(
            case,
            gears["ok"] == json!(true) && gears["result"]["crafting"] == json!(1),
            "craft iron-gear-wheel with iron plates in inventory works on Lignumis ({})",
            txt(&gears)
        );
        tool(w, "stop", json!({})).await?;
        w.lua(&format!(
            r##"{AI}e.force.recipes["iron-gear-wheel"].enabled = {} rcon.print("ok")"##,
            was == "true"
        ))
        .await?;
        out.push(
            "iron: find, mine and craft ask the owner to bring it; brought plates craft into gears"
                .into(),
        );
        // A burner lab with packs and no fuel is told this world's fuel for it.
        let note = w
            .lua(&format!(
                r##"{AI}local lab for n, p in pairs(prototypes.get_entity_filtered{{{{filter = "type", type = "lab"}}}}) do if p.burner_prototype and (not lab or n < lab) then lab = n end end local p = s.find_non_colliding_position(lab, {{e.position.x, e.position.y + 6}}, 30, 1) local l = s.create_entity{{name = lab, position = p, force = e.force}} local inputs = {{}} for _, x in pairs(l.prototype.lab_inputs) do inputs[x] = true end local f = e.force local tech for n, t in pairs(f.technologies) do if t.enabled and not t.researched and not t.prototype.research_trigger and (not tech or n < tech) then local ok = #t.research_unit_ingredients > 0 for _, i in pairs(t.research_unit_ingredients) do ok = ok and inputs[i.name] == true end if ok then tech = n end end end for _, pre in pairs(f.technologies[tech].prerequisites) do pre.researched = true end f.add_research(tech) for _, i in pairs(f.technologies[tech].research_unit_ingredients) do l.insert{{name = i.name, count = 5}} end rcon.print(lab .. " " .. tech)"##
            ))
            .await?;
        sleep(Duration::from_millis(500)).await;
        let said = w
            .lua(&format!("{AI}rcon.print(tostring(T.lab_note(rec)))"))
            .await?;
        check!(
            case,
            re(r"has no fuel: insert [\w-]+ into it")?.is_match(&said)
                && !re(r"steam|power")?.is_match(&said),
            "the burner lab is told its fuel ({note}: {said})"
        );
        out.push(format!("lab note ({note}): {said}"));
    }
    if name == "fulgora" {
        // Hand-smelting bricks: nothing here burns in the stone furnace, so the owner is asked for a fuel.
        let made = w.lua(&format!(r##"{AI}local a, why = J.make_steps(rec, "stone-brick", 5) rcon.print(a and "steps" or tostring(why))"##)).await?;
        check_match!(
            case,
            made,
            r"nothing here burns in a stone-furnace: it needs [\w-]+, which can't be made on fulgora: ask your owner to bring \d+ \(found on [^)]*nauvis",
            "hand-smelting on Fulgora asks for a fuel"
        );
        let placed = w
            .lua(&format!(
                r##"{AI}local p = s.find_non_colliding_position("stone-furnace", {{e.position.x + 4, e.position.y}}, 30, 1) local f = s.create_entity{{name = "stone-furnace", position = p, force = e.force}} rcon.print(J.fuel_note(rec, f, "to run"))"##
            ))
            .await?;
        check!(
            case,
            re(r"^It needs fuel to run, and nothing here burns in it yet; it needs [\w-]+, which can't be made on fulgora")?.is_match(&placed) && !placed.contains("(coal)"),
            "an empty furnace's note asks for a fuel ({placed})"
        );
        out.push(format!("make_steps stone-brick: {made}"));
        out.push(format!("furnace note: {placed}"));
        // A burner drill on the scrap patch with nothing to burn: the starter couldn't run it, so scrap has no hand limit (the
        // drill's recipe on, to be sure the fuel is what decides).
        let scrap = parse(
            &w.lua(&format!(
                r##"{AI}local f = e.force f.recipes["burner-mining-drill"].enabled = true local R for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v end end local ctx = R.context(f, s, J.home_of(rec)) rcon.print(helpers.table_to_json({{drilled = R.drilled_here(ctx, "scrap", J.STARTER_DRILL), fuel = J.starter_fuel(rec) or false, patch = J.from_patch("scrap", rec)}}))"##
            ))
            .await?,
        )?;
        let mined = tool(w, "mine", json!({"name": "scrap", "count": 11})).await?;
        tool(w, "stop", json!({})).await?;
        check!(
            case,
            scrap["fuel"] == json!(false)
                && scrap["patch"] == json!(false)
                && mined["ok"] == json!(true),
            "no fuel for the burner drill: no hand limit on scrap ({scrap}; {})",
            txt(&mined)
        );
        out.push(format!(
            "scrap: {scrap}, mine 11 {}",
            if mined["ok"] == json!(true) {
                "started".to_string()
            } else {
                mined["error"].as_str().unwrap_or("").to_string()
            }
        ));
    }
    if name == "nauvis" {
        let direct = tool(w, "mine", json!({"name": "stone", "count": 11})).await?;
        let stepped = tool(
            w,
            "steps",
            json!({"steps": [{"action": "mine", "name": "stone", "count": 11}]}),
        )
        .await?;
        for r in [direct, stepped] {
            check_eq!(
                case,
                und(&r, "error"),
                json!(NAUVIS_HAND_RULE),
                "Nauvis keeps the hand-mining rule, word for word"
            );
        }
        let steps = w.lua(&format!(r##"{AI}local a, why, ores = J.make_steps(rec, "stone", 20) rcon.print(helpers.table_to_json({{why = why or false, ores = ores or false}}))"##)).await?;
        check!(
            case,
            steps.contains("than is mined by hand")
                && steps.contains(r#""kind":"chest""#)
                && steps.contains(r#""ore":"stone""#),
            "20 stone on Nauvis wait for a drill ({steps})"
        );
        let placed = w
            .lua(&format!(
                r##"{AI}local p = s.find_non_colliding_position("stone-furnace", {{e.position.x + 4, e.position.y}}, 30, 1) local f = s.create_entity{{name = "stone-furnace", position = p, force = e.force}} local n = J.fuel_note(rec, f, "to run") .. " | " .. J.fuel_note(rec, f, "too") f.destroy() rcon.print(n)"##
            ))
            .await?;
        check_eq!(
            case,
            placed,
            "It needs fuel (coal) to run | insert coal too",
            "Nauvis furnace notes as before"
        );
        // Only an electric drill could mine the stone (the burner drill's recipe off): the starter can't build that, so the rule
        // doesn't apply: 11 stone are mined, 20 stone mined by hand rather than waiting for drills.
        let electric = w
            .lua(&format!(
                r##"{AI}local f = e.force f.recipes["burner-mining-drill"].enabled = false f.recipes["electric-mining-drill"].enabled = true local R for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v end end local ctx = R.context(f, s, J.home_of(rec)) local o = {{electric = R.makeable(ctx, "electric-mining-drill"), patch = J.from_patch("stone", rec)}} local a, why, ores = J.make_steps(rec, "stone", 20) o.steps = a and a[1].action or tostring(why) o.ores = ores ~= nil rcon.print(helpers.table_to_json(o))"##
            ))
            .await?;
        let mined = tool(w, "mine", json!({"name": "stone", "count": 11})).await?;
        tool(w, "stop", json!({})).await?;
        w.lua(&format!(r##"{AI}e.force.recipes["burner-mining-drill"].enabled = true e.force.recipes["electric-mining-drill"].enabled = false rcon.print(1)"##)).await?;
        let el = parse(&electric)?;
        check!(
            case,
            el["electric"] == json!(true)
                && el["patch"] == json!(false)
                && el["steps"] == "mine"
                && falsy(&el["ores"])
                && mined["ok"] == json!(true),
            "only an electric drill: no hand limit, no drills first ({electric}; mine 11: {})",
            txt(&mined)
        );
        out.push(format!(
            "electric drill only: {electric}, mine 11 {}",
            if mined["ok"] == json!(true) {
                "started".to_string()
            } else {
                mined["error"].as_str().unwrap_or("").to_string()
            }
        ));
        let busy = preview(w).await?;
        check!(
            case,
            busy.ran && !strs(&busy.order["base_progress"]).is_empty(),
            "Nauvis keeps the build order preview (ran {}, order {})",
            busy.ran,
            busy.order
        );
        out.push("mine 11 stone: refused as before; 20 stone: drill and chest first; furnace notes name coal; preview kept".into());
    }
    Ok(if out.is_empty() {
        "advice: (no case)".to_string()
    } else {
        format!("advice: {}", out.join("; "))
    })
}

// Obsidiax's failed engineer (a neutral chest at (4,10)): observe lists it with its contents, take empties items from it into the
// engineer's inventory, insert into it is refused. Then, with every rock plant grown (tick_grown forced), observe and find say they're
// harvestable, with no wait.
pub(super) async fn check_starter_chest(w: &World<'_>) -> R<String> {
    let case = "planets/starter-chest";
    let ai = "__ai-engineer-nayfall__ local e = storage.engineers[0].entity ";
    tool(w, "stop", json!({})).await?;
    let seen = tool(w, "observe", json!({"radius": 32})).await?;
    let chest = list(&seen["result"]["neutral_containers"])
        .into_iter()
        .find(|c| c["name"] == "failed-engineer")
        .unwrap_or(Value::Null);
    check!(
        case,
        !falsy(&chest)
            && chest["position"]["x"] == json!(4)
            && chest["position"]["y"] == json!(10)
            && chest["hint"].as_str().is_some_and(|h| h.contains("take"))
            && list(&chest["contents"])
                .iter()
                .any(|s| s["name"] == "lucky-coin" && s["count"] == 6),
        "observe lists the failed engineer's chest with its contents ({})",
        seen["result"]["neutral_containers"]
    );
    let coins = async || -> R<f64> {
        Ok(crate::case::number(
            &w.lua(&format!(
                r##"{ai}rcon.print(e.get_item_count("lucky-coin"))"##
            ))
            .await?,
        ))
    };
    let before = coins().await?;
    let took = tool(
        w,
        "take",
        json!({"x": 4, "y": 10, "item": "lucky-coin", "count": 2}),
    )
    .await?;
    check!(
        case,
        took["ok"] == json!(true),
        "take from the failed engineer's chest starts ({took})"
    );
    let mut now = before;
    for _ in 0..60 {
        if now != before {
            break;
        }
        sleep(Duration::from_millis(250)).await;
        now = coins().await?;
    }
    check_eq!(
        case,
        now,
        before + 2.0,
        "2 lucky coins taken into the engineer's inventory"
    );
    let put = tool(
        w,
        "insert",
        json!({"x": 4, "y": 10, "item": "lucky-coin", "count": 1}),
    )
    .await?;
    check!(
        case,
        put["ok"] != json!(true),
        "insert into the neutral chest is refused ({put})"
    );
    let left = crate::case::number(&w.lua(&format!(r##"rcon.print(game.surfaces["{}"].find_entities_filtered{{name = "failed-engineer", limit = 1}}[1].get_item_count("lucky-coin"))"##, w.surface)).await?);
    check_eq!(case, left, 4.0, "the chest keeps the other 4 coins");
    // Every plant grown: harvestable, nearest one given, no wait or growing count.
    let grown = w.lua(&format!(r##"{ai}local n = 0 for _, p in pairs(e.surface.find_entities_filtered{{type = "plant", position = e.position, radius = 64}}) do p.tick_grown = game.tick n = n + 1 end rcon.print(n)"##)).await?;
    let after = tool(w, "observe", json!({"radius": 48})).await?;
    let rock = re(r"rock-tree$")?;
    let plants: Vec<Value> = list(&after["result"]["nature"])
        .into_iter()
        .filter(|n| rock.is_match(n["name"].as_str().unwrap_or("")))
        .collect();
    check!(
        case,
        plants.len() >= 3
            && plants.iter().all(|p| p["harvestable"] == p["count"]
                && positive(&p["count"])
                && !falsy(&p["nearest"])
                && falsy(&p["growing"])
                && falsy(&p["ready_in_s"])
                && falsy(&p["wait"])),
        "observe: grown rock plants harvestable, no wait ({})",
        after["result"]["nature"]
    );
    let found = tool(w, "find", json!({"name": "wood"})).await?;
    let trees: Vec<Value> = list(&found["result"]["found"])
        .into_iter()
        .filter(|f| f["name"] == "wood-rock-tree")
        .collect();
    check!(
        case,
        found["ok"] == json!(true)
            && !trees.is_empty()
            && trees.iter().all(|f| f["harvestable"] == json!(true)),
        "find wood: harvestable wood-rock-trees ({found})"
    );
    Ok(format!(
        "starter chest: observed ({} kinds), took 2 lucky-coin, insert refused; {grown} plants grown: {}",
        list(&chest["contents"]).len(),
        plants
            .iter()
            .map(|p| format!(
                "{} {} harvestable",
                p["name"].as_str().unwrap_or(""),
                p["harvestable"]
            ))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

// Water-like tiles by what they hold: find water only returns tiles of water (never lava), find <fluid> those of that fluid, and
// observe names each kind it sees (lava.nearest). Run last: it moves the engineer.
pub(super) async fn check_liquids(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/liquids";
    let ai = format!(
        r##"__ai-engineer-nayfall__ local s = game.surfaces["{}"] local e = storage.engineers[0].entity "##,
        w.surface
    );
    let fluid_at = async |p: &Value| -> R<String> {
        Ok(w.lua(&format!(r##"{ai}local f = s.get_tile({}, {}).prototype.fluid rcon.print(f and f.name or "none")"##, p["x"], p["y"])).await?)
    };
    let mut out: Vec<String> = vec![];
    // How long find water takes in the game (one tick's work), timed in Lua around the tool's handler.
    let ms = w
        .lua(&format!(
            r##"{ai}local T for k, v in pairs(package.loaded) do if k:find("scripts.tools") then T = v end end local p = helpers.create_profiler() pcall(T.run, 0, "find", {{name = "water"}}) p.stop() local q = helpers.create_profiler() pcall(T.run, 0, "find", {{name = "water"}}) q.stop() rcon.print({{"", "cold ", p, ", warm ", q}})"##
        ))
        .await?;
    out.push(format!("find water {}", ms.replace("Duration: ", "")));
    let water = tool(w, "find", json!({"name": "water"})).await?;
    if water["ok"] == json!(true) {
        let f = fluid_at(&water["result"]["found"][0]["position"]).await?;
        check_eq!(case, f, "water", "{name}: find water returned a {f} tile");
        out.push(format!(
            "water {} tiles away",
            water["result"]["found"][0]["distance"]
        ));
    } else {
        out.push("no water".into());
    }
    let other = w
        .lua(&format!(
            r##"{ai}local best, bd for _, t in pairs(s.find_tiles_filtered{{position = e.position, radius = 256, collision_mask = "water_tile"}}) do local f = t.prototype.fluid if f and f.name ~= "water" then local d = (t.position.x - e.position.x)^2 + (t.position.y - e.position.y)^2 if not bd or d < bd then best, bd = {{fluid = f.name, x = t.position.x + 0.5, y = t.position.y + 0.5}}, d end end end rcon.print(best and helpers.table_to_json(best) or "")"##
        ))
        .await?;
    if other.is_empty() {
        return Ok(format!("{}; no other water-like tiles", out.join(", ")));
    }
    let o = parse(&other)?;
    let fl = o["fluid"].as_str().unwrap_or("");
    let found = tool(w, "find", json!({"name": fl})).await?;
    check!(
        case,
        found["ok"] == json!(true),
        "{name}: find {fl}: {found}"
    );
    check_eq!(
        case,
        fluid_at(&found["result"]["found"][0]["position"]).await?,
        fl,
        "{name}: find {fl} returns its tiles"
    );
    // Observe from beside it.
    w.lua(&format!(r##"{ai}local p = s.find_non_colliding_position("character", {{{}, {}}}, 20, 0.5) if p then e.teleport(p) end rcon.print(1)"##, o["x"], o["y"])).await?;
    let seen = tool(w, "observe", json!({"radius": 32})).await?;
    let fls = &seen["result"]["fluids"];
    check!(
        case,
        seen["ok"] == json!(true) && !falsy(&fls[fl]["nearest"]),
        "{name}: observe reports fluids.{fl}.nearest ({fls})"
    );
    if !falsy(&fls["water"]) {
        check_eq!(
            case,
            fluid_at(&fls["water"]["nearest"]).await?,
            "water",
            "{name}: observe's water is water"
        );
    }
    Ok(format!(
        "{}; {fl}: find and observe name it ({} tiles)",
        out.join(", "),
        fls[fl]["distance"]
    ))
}

// The starting kit (engineer.lua M.kit), read from the engineer's inventory right after it spawned: chosen from the planet, never a
// fixed list. Nauvis exactly as always; no drill without a patch it can fuel, no furnace without a fuel, nothing the starter chest
// already holds. Gleba: a drill on its stone patch, a native seed; Lignumis: wood for lumber (no machine burns it there); Obsidiax: no
// drill (no patches), no seed (the failed engineer's chest has them); Fulgora: nothing burns here; Fulgora Extended: solid fuel from the
// ruins fuels both machines.
pub(super) fn kit_of(name: &str) -> Value {
    match name {
        "nauvis" | "lignumis" => json!({"burner-mining-drill": 1, "stone-furnace": 1, "wood": 1}),
        "gleba" | "gleba-reborn" => {
            json!({"burner-mining-drill": 1, "stone-furnace": 1, "wood": 1, "jellynut-seed": 1})
        }
        "obsidiax" => json!({"stone-furnace": 1, "wood": 1}),
        "fulgora" => json!({}),
        _ => json!({"burner-mining-drill": 1, "stone-furnace": 1}),
    }
}

pub(super) async fn contents(game: &Game) -> R<Value> {
    let r = game.tool("inventory", json!({})).await?;
    let mut o = serde_json::Map::new();
    for s in list(&r.result["inventory"]) {
        o.insert(
            s["name"].as_str().unwrap_or("").to_string(),
            s["count"].clone(),
        );
    }
    Ok(Value::Object(o))
}

// Step E: planting shown honestly (world.lua `planting`, reach.planting). Where static facts tie plants to the surface: seed -> plant ->
// products, whether it grows near home, where the seed comes from, and the tower that takes the seed (accepted_seeds), with what it
// lacks; a "Planting:" clause in the status after fuels. Researching the tower's technology by script flips "not unlocked". Nauvis and
// Fulgora: no clause.
pub(super) async fn check_planting(name: &str, w: &World<'_>, before: &Value) -> R<String> {
    let case = "planets/planting";
    let lst = arr(&before["world"]["dynamic"]["planting"]);
    let before_status = before["status"].as_str().unwrap_or("");
    if planted(name).is_empty() {
        check_eq!(
            case,
            lst,
            Vec::<Value>::new(),
            "no planting facts on {name} ({})",
            json!(lst)
        );
        check!(
            case,
            !before_status.contains("Planting"),
            "no planting clause on {name} ({before_status})"
        );
        return Ok("no planting clause".into());
    }
    let tower = lst
        .first()
        .map(|x| x["tower"]["item"].clone())
        .unwrap_or(Value::Null);
    // The technology unlocking the tower's recipe, researched by script (prerequisites left as they are).
    let tech = match tower.as_str() {
        Some(t) => {
            w.lua(&format!(
                r##"local f = game.forces.player local want = {{}} for n, r in pairs(prototypes.recipe) do for _, p in pairs(r.products) do if p.name == "{t}" then want[n] = true end end end local names = {{}} for n, t in pairs(f.technologies) do for _, e in pairs(t.prototype.effects or {{}}) do if e.type == "unlock-recipe" and want[e.recipe] and not t.researched then names[#names + 1] = n end end end table.sort(names) if names[1] then f.technologies[names[1]].researched = true end storage.fuel_for = {{}} rcon.print(names[1] or "none")"##
            ))
            .await?
        }
        None => "none".to_string(),
    };
    let after = w.game.world(json!({})).await?;
    let later = arr(&after["world"]["dynamic"]["planting"]);
    let clause = |s: &str| {
        re(r"Planting: [^.]*\.")
            .ok()
            .and_then(|r| r.find(s).map(|m| m.as_str().to_string()))
            .unwrap_or_default()
    };
    let verdict = async {
        let plants: Vec<&str> = lst.iter().map(|x| x["plant"].as_str().unwrap_or("")).collect();
        check!(case, planted(name).iter().all(|p| plants.contains(p)), "planting for {:?} (got {plants:?})", planted(name));
        for x in &lst {
            check!(case, !falsy(&x["seed"]) && !arr(&x["products"]).is_empty(), "{}: seed and products ({x})", x["plant"]);
            check!(case, !falsy(&x["tower"]), "{}: a tower that takes {} ({x})", x["plant"], x["seed"]);
        }
        check!(
            case,
            before_status.contains(&format!("Planting: {} -> {} -> ", lst[0]["seed"].as_str().unwrap_or(""), lst[0]["plant"].as_str().unwrap_or(""))),
            "the planting clause in the status ({before_status})"
        );
        if name == "obsidiax" {
            // The seed filter itself: vanilla's tower lists its seeds (not nil, which takes any) and iron-rock-seed isn't one.
            let vanilla = parse(
                &w.lua(r##"local e = prototypes.entity["agricultural-tower"] local a = e and e.accepted_seeds local o = {listed = a ~= nil, iron = false} for _, x in pairs(a or {}) do if (type(x) == "table" and x.name or x) == "iron-rock-seed" then o.iron = true end end rcon.print(helpers.table_to_json(o))"##)
                    .await?,
            )?;
            check_eq!(case, vanilla, json!({"listed": true, "iron": false}), "vanilla agricultural-tower doesn't take iron-rock-seed ({vanilla})");
            check!(case, !lst.iter().any(|x| x["tower"]["item"] == "agricultural-tower"), "no rock plant gets vanilla's tower");
        }
        // After imports, makeable, research by doing and fuels (research by doing survives the cap), at most 280 chars.
        let s = before_status;
        let at = |part: &str| s.find(part).map(|i| i as i64).unwrap_or(-1);
        if !arr(&before["world"]["dynamic"]["imports"]).is_empty() {
            check!(case, s.starts_with("Imports: "), "imports first ({s})");
        }
        if !arr(&before["world"]["dynamic"]["research_by_doing"]).is_empty() {
            check!(case, at("Research by doing: ") >= 0 && at("Research by doing: ") < at("Planting: "), "research by doing kept, before planting ({s})");
        }
        check!(case, at("Fuels: ") >= 0 && at("Fuels: ") < at("Planting: "), "planting after fuels ({s})");
        check!(case, js::len(&clause(s)) <= 340, "the clause within 340 ({})", js::len(&clause(s)));
        check!(case, js::len(s) <= 600, "status within 600");
        let (t0, t1) = (&lst[0]["tower"], &later[0]["tower"]);
        check_eq!(case, t0["unlocked"], json!(false), "{} locked at the start ({t0})", t0["item"]);
        if falsy(&t0["supplied"]) {
            check!(case, falsy(&t0["usable"]) && clause(before_status).contains("not unlocked"), "\"not unlocked\" before ({})", clause(before_status));
        }
        let after_status = after["status"].as_str().unwrap_or("");
        check!(case, !falsy(&t1["unlocked"]) && !clause(after_status).contains("not unlocked"), "after {tech}: unlocked ({t1}; {})", clause(after_status));
        match name {
            "obsidiax" => {
                // Rock seeds go only in Obsidiax's tower, which the failed engineer's chest holds with seeds and cubes.
                check_eq!(case, t0["item"], json!("obsidiax-agricultural-tower"), "Obsidiax's own tower (vanilla's doesn't take rock seeds)");
                check_eq!(case, t0["supplied"], json!("starter chest"), "the tower is in the starter chest");
                check_eq!(case, lst.iter().find(|x| x["plant"] == "iron-rock-tree").map(|x| und(x, "seed_from")), Some(json!("starter chest")), "iron-rock-seed in the starter chest");
            }
            "gleba" | "gleba-reborn" => {
                check_eq!(case, t0["item"], json!("agricultural-tower"), "Gleba's tower");
                check_eq!(case, lst.iter().find(|x| x["plant"] == "jellystem").map(|x| und(x, "seed_from")), Some(json!("held")), "the kit's jellynut-seed is held");
            }
            "lignumis" => {
                check!(case, !falsy(&t0["burner"]) && !falsy(&t0["energy"]), "Lignumis's burner tower with a fuel ({t0})");
            }
            _ => {}
        }
        Ok::<(), String>(())
    }
    .await;
    if verdict.is_err() {
        eprintln!(
            "{name}: planting before: {}\nstatus: {before_status}",
            json!(lst)
        );
        eprintln!(
            "{name}: planting after {tech}: {}\nstatus: {}",
            json!(later),
            after["status"].as_str().unwrap_or("")
        );
    }
    verdict?;
    println!("  planting (before): {}", clause(before_status));
    let after_clause = clause(after["status"].as_str().unwrap_or(""));
    println!(
        "  planting (after {tech}): {}",
        if after_clause.is_empty() {
            format!(
                "(left out by the status cap: {})",
                after["status"].as_str().unwrap_or("")
            )
        } else {
            after_clause
        }
    );
    let x = &lst[0];
    Ok(format!(
        "planting: {} plants; tower {} ({}) -> unlocked after {tech}",
        lst.len(),
        x["tower"]["item"].as_str().unwrap_or("undefined"),
        if !falsy(&x["tower"]["usable"]) {
            "usable"
        } else {
            "not usable"
        }
    ))
}

// Cold: the brief says machines freeze only where the planet requires heating (Obsidiax, not Nauvis).
pub(super) fn check_cold_brief(name: &str, brief: &str) -> R<String> {
    let case = "planets/cold";
    let cold = brief.contains("freeze away from heat");
    if name == "obsidiax" {
        check!(
            case,
            cold && brief.contains("obsidiax-foundry")
                && !re(r"assembling-machine|\d+ more")?.is_match(brief),
            "the brief names Obsidiax's own freezing buildings ({brief})"
        );
        let nature = re(r"Nature|Spoils")?.find(brief).map(|m| m.start());
        // (`indexOf` gives -1 without a "Cold:", which is before anything.)
        check!(
            case,
            nature.is_none_or(|n| brief.find("Cold:").is_none_or(|c| c < n)),
            "cold before nature and spoils ({brief})"
        );
    } else {
        check!(case, !cold, "no freezing on {name} ({brief})");
    }
    Ok(if cold {
        format!(
            "cold: {}",
            re(r"Cold: [^.]*\.")?
                .find(brief)
                .map_or("undefined", |m| m.as_str())
        )
    } else {
        "cold: not said".into()
    })
}
