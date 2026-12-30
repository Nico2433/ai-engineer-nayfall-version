//! Lignumis's burner parts (a drill and chest on peat), the poll's world revision, fuel per machine, what a surface can give natively,
//! and the mod alongside each case's mods.
use super::world::summary;
use super::{parse, re, strs, tool};
use crate::case::{falsy, number};
use crate::game::HARNESS_PROTOCOL;
use crate::planets::World;
use crate::suites::util::{expected_catalog, list, num, tpl};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;

mod chest;
pub(super) use chest::{check_peat_chest, check_peat_chest_safety, check_peat_ring};

fn q(s: &str) -> String {
    json!(s).to_string()
}

/// `JSON.stringify({x, y})`: whole numbers without a fraction.
fn xy((x, y): (f64, f64)) -> Value {
    let mut v = json!({"x": x, "y": y});
    engineer_core::wire::normalize(&mut v);
    v
}

// What a surface can ever give (imports.native), and the plan built on it, before any research. Obsidiax crafts scrap from scrap rock
// bacteria, but recycling counts only for raw things: no iron ore through scrap and concrete recycling, so its gears' plates come from
// rock bacteria (iron-bacteria-raw, unlocked by obsidiax-welcome), never from ore. Fulgora's mined scrap still recycles into iron ore.
pub(super) async fn check_native(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/native";
    let native = w
        .lua(r##"__ai-engineer-nayfall__ local I = mod('imports') local e = storage.engineers[0].entity local chk = I.checker(e.force, e.surface, e.position) rcon.print(tostring(chk.native("iron-ore")) .. " " .. tostring(chk.native("scrap")))"##)
        .await?;
    if name == "fulgora" {
        check_eq!(
            case,
            native,
            "true true",
            "Fulgora: scrap and iron ore (scrap recycling) are native"
        );
        return Ok("native: iron-ore and scrap on Fulgora".into());
    }
    check_eq!(
        case,
        native,
        "false true",
        "Obsidiax: scrap (from scrap rock bacteria) is native, iron ore isn't"
    );
    let mut out = vec![];
    for goal in ["iron-gear-wheel", "iron-plate"] {
        let r = tool(w, "plan", json!({"goal": goal, "per_minute": 10})).await?;
        let lines = strs(&r["result"]["build"]);
        let all = format!(
            "{} | {}",
            r["result"]["next"]
                .as_str()
                .map_or("undefined".to_string(), String::from),
            lines.join(" | ")
        );
        let making = re(
            r"making iron-plate .*recipe iron-bacteria-raw, recipe not unlocked yet: research obsidiax-welcome",
        )?;
        check!(
            case,
            r["ok"] == json!(true)
                && lines.iter().any(|l| making.is_match(l))
                && r["result"]["next"]
                    .as_str()
                    .is_some_and(|n| n.contains("obsidiax-welcome"))
                && !all.contains("iron-ore"),
            "{goal} plan: plates from iron-bacteria-raw after obsidiax-welcome, never iron ore ({all})"
        );
        out.push(format!("plan {goal}: {all}"));
    }
    Ok(format!(
        "native: iron-ore no, scrap yes; {}",
        out.join("; ")
    ))
}

// B2c: fuel per machine (reach.fuel_for) and the autopilot's spoiling wait.
pub(super) async fn check_fuel(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/fuel";
    let pre = format!(
        r##"__ai-engineer-nayfall__ local R, A = mod('reach'), mod('autopilot') local f, s = game.forces.player, game.surfaces["{}"] "##,
        w.surface
    );
    if name == "gleba-reborn" {
        let out = parse(
            &w.lua(&format!(
                r##"{pre}local o = {{}} o.before = R.fuel_for(prototypes.entity["biolab"], s, f) or "none" f.technologies["agriculture"].researched = true storage.fuel_for = {{}} o.after = R.fuel_for(prototypes.entity["biolab"], s, f) or "none" local rec = storage.engineers[0] rec.entity.insert{{name = "iron-bacteria", count = 20}} local action, why = A.obtain(rec, {{}}, "iron-ore", 5) o.kind = action and action.kind or "none" o.why = why or "" o.spoils = R.spoils_into("iron-ore") rcon.print(helpers.table_to_json(o))"##
            ))
            .await?,
        )?;
        check_eq!(
            case,
            out["after"],
            json!("nutrients"),
            "biolab burns nutrients once they're makeable ({out})"
        );
        check!(
            case,
            !out["why"].as_str().unwrap_or("").contains("bacteria") && out["kind"] == "mine",
            "holding iron bacteria, the autopilot mines ore instead of waiting ({out})"
        );
        check!(
            case,
            !strs(&out["spoils"]).iter().any(|s| s == "iron-bacteria"),
            "nothing bacterial spoils into iron ore"
        );
        return Ok(format!(
            "biolab fuel: {} at the start, {} after agriculture; holding bacteria for iron ore: {}",
            out["before"].as_str().unwrap_or(""),
            out["after"].as_str().unwrap_or(""),
            out["kind"].as_str().unwrap_or("")
        ));
    }
    if name == "obsidiax" {
        let out = parse(
            &w.lua(&format!(
                r##"{pre}local o = {{}} o.before = R.fuel_for(prototypes.entity["obsidiax-foundry"], s, f) or "none" f.technologies["iron-bacteria-basic"].researched = true o.enabled = {{}} for n, r in pairs(prototypes.recipe) do local uses, plate = false, false for _, i in pairs(r.ingredients) do if i.name == "iron-rock-bacteria" or i.name == "copper-rock-bacteria" then uses = true end end for _, p in pairs(r.products) do if p.name == "iron-plate" or p.name == "copper-plate" then plate = true end end if uses and plate and not r.hidden then f.recipes[n].enabled = true o.enabled[#o.enabled + 1] = n end end f.recipes["obsidiax-foundry"].enabled = true storage.fuel_for = {{}} local ctx = R.context(f, s, f.get_spawn_position(s)) o.cube = R.makeable(ctx, "obsidiax-obsidian-cube") o.foundry = R.makeable(ctx, "obsidiax-foundry") o.plate = R.makeable(ctx, "iron-plate") o.after = R.fuel_for(prototypes.entity["obsidiax-foundry"], s, f) or "none" rcon.print(helpers.table_to_json(o))"##
            ))
            .await?,
        )?;
        check_eq!(
            case,
            out["before"],
            json!("none"),
            "nothing fuels the foundry at the start ({out})"
        );
        check_eq!(
            case,
            out["after"],
            json!("obsidiax-obsidian-cube"),
            "the foundry burns obsidian cubes once they're makeable ({out})"
        );
        return Ok(format!(
            "foundry fuel: {} at the start, {} with plates, the foundry and iron-bacteria-basic ({})",
            out["before"].as_str().unwrap_or(""),
            out["after"].as_str().unwrap_or(""),
            strs(&out["enabled"]).join(", ")
        ));
    }
    // Elsewhere, a stone furnace's fuel: coal where there's coal, else the best chemical fuel found.
    let out = w
        .lua(&format!(
            r##"{pre}rcon.print(R.fuel_for(prototypes.entity["stone-furnace"], s, f) or "none")"##
        ))
        .await?;
    if name == "nauvis" {
        check_eq!(case, out, "coal", "a stone furnace burns coal on Nauvis");
    }
    if name == "lignumis" {
        check_eq!(case, out, "peat", "a stone furnace burns peat on Lignumis");
        // Spoiling: what's already spoiling counts, across every precursor, so nothing more is gathered.
        let spoil = w
            .lua(&format!(
                r##"{pre}local rec = storage.engineers[0] local e = rec.entity e.insert{{name = "nutrients", count = 2}} e.insert{{name = "yumako-mash", count = 2}} local a, why = A.obtain(rec, {{furnaces = {{}}}}, "spoilage", 3) e.remove_item{{name = "nutrients", count = 2}} e.remove_item{{name = "yumako-mash", count = 2}} rcon.print(tostring(a == nil) .. "|" .. tostring(mod('words.init').made(why)))"##
            ))
            .await?;
        check_eq!(
            case,
            spoil,
            "true|waiting for nutrients to spoil into spoilage",
            "waits on what's spoiling instead of gathering more"
        );
        return Ok(format!(
            "stone furnace fuel: {out}; holding nutrients and yumako-mash, spoilage: {}",
            spoil.split('|').nth(1).unwrap_or("")
        ));
    }
    Ok(format!("stone furnace fuel: {out}"))
}

// A stone-brick goal on Lignumis is planned with this world's burner parts: no electric network, no trip to Nauvis. (Running it:
// test:planet-goals.)
pub(super) async fn check_burner_plan(w: &World<'_>) -> R<String> {
    let case = "planets/burner-plan";
    let r = tool(w, "goal", json!({"item": "stone-brick", "per_minute": 10})).await?;
    check!(
        case,
        r["ok"] == json!(true) && !falsy(&r["result"]["id"]),
        "a stone-brick goal on Lignumis ({r})"
    );
    let st = tool(
        w,
        "goal",
        json!({"action": "status", "id": r["result"]["id"]}),
    )
    .await?;
    let tasks = strs(&st["result"]["tasks"]);
    tool(
        w,
        "goal",
        json!({"action": "cancel", "id": r["result"]["id"]}),
    )
    .await?;
    check!(
        case,
        !tasks.is_empty()
            && !tasks
                .iter()
                .any(|t| t.contains("power: an electric network")),
        "no electric network for burner cells ({})",
        tasks.join(" | ")
    );
    check!(
        case,
        !tasks
            .iter()
            .any(|t| t.contains("research planet-discovery-nauvis")),
        "no trip to Nauvis ({})",
        tasks.join(" | ")
    );
    // gold-plate (Lignumis's machines with fluid energy sources): plan.proto_boxes reads only 2.1's LuaFluidBoxPrototype keys, so the
    // goal is planned instead of raising; and it reads every such machine.
    let mut planned = vec![];
    for (item, per_minute) in [("gold-plate", 10), ("agricultural-tower", 1)] {
        let g = tool(w, "goal", json!({"item": item, "per_minute": per_minute})).await?;
        let said = g.to_string();
        check!(
            case,
            !re(r"doesn't contain key|\.lua:\d+")?.is_match(&said),
            "a {item} goal on Lignumis plans or says why not, no exception ({said})"
        );
        check!(
            case,
            if g["ok"] == json!(true) {
                !falsy(&g["result"]["id"])
            } else {
                !falsy(&g["error"])
            },
            "a {item} goal on Lignumis ({said})"
        );
        if g["ok"] == json!(true) {
            tool(
                w,
                "goal",
                json!({"action": "cancel", "id": g["result"]["id"]}),
            )
            .await?;
        }
        planned.push(format!(
            "{item}: {}",
            if g["ok"] == json!(true) {
                g["result"]["status"]
                    .as_str()
                    .unwrap_or("planned")
                    .to_string()
            } else {
                g["error"].as_str().unwrap_or("").to_string()
            }
        ));
    }
    let boxes = w
        .lua(r##"__ai-engineer-nayfall__ local P = mod('plan') local n, bad = 0, {} for name, p in pairs(prototypes.entity) do if p.fluid_energy_source_prototype then n = n + 1 local ok, err = pcall(P.proto_boxes, p) if not ok then bad[#bad + 1] = name .. ": " .. tostring(err) end end end rcon.print(n .. " " .. table.concat(bad, " | "))"##)
        .await?;
    check_match!(
        case,
        boxes,
        r"^\d+$",
        "proto_boxes reads every machine with a fluid energy source ({boxes})"
    );
    Ok(format!(
        "stone-brick goal planned without power or a trip to Nauvis: {}; {}; {boxes} fluid-energy machines read",
        tasks.join(" | "),
        planned.join("; ")
    ))
}

// The mod alongside each case's mods: it answers hello and keeps its tool catalog. On Lignumis (a start that isn't Nauvis), the game's
// surfaces and planets, and Nauvis's own profile in that game: it still fits the vanilla build order, with iron near the start and a short
// brief; Lignumis doesn't fit it and says it has no iron.
pub(super) async fn check_modded(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/modded";
    let hello = w.game.hello().await?;
    check_eq!(
        case,
        hello["protocol"],
        json!(HARNESS_PROTOCOL),
        "{name}: the mod answers with its mods loaded"
    );
    check_eq!(
        case,
        w.game.tools().await?,
        expected_catalog()?,
        "{name}: the tool catalog is unchanged by other mods"
    );
    if name != "lignumis" {
        return Ok(format!(
            "hello protocol {}, tool catalog unchanged",
            hello["protocol"]
        ));
    }
    let surfaces = w.lua(r#"local n={} for _,s in pairs(game.surfaces) do n[#n+1]=s.name end rcon.print(table.concat(n,","))"#).await?;
    let planets = w.lua(r#"local n={} for name in pairs(game.planets) do n[#n+1]=name end table.sort(n) rcon.print(table.concat(n,","))"#).await?;
    // (A modded start may not have generated Nauvis's land yet.)
    w.lua(r#"game.surfaces["nauvis"].request_to_generate_chunks({0,0},6) game.surfaces["nauvis"].force_generate_chunk_requests() rcon.print(1)"#).await?;
    let nauvis = w.game.world(json!({"surface": "nauvis"})).await?;
    let c = &nauvis["world"]["center"];
    check_eq!(
        case,
        w.lua(&tpl(
            r#"__ai-engineer-nayfall__ rcon.print(tostring(mod('world_facts').resources(game.surfaces["nauvis"], {x = @X@, y = @Y@})["iron-ore"] ~= nil))"#,
            &[("X", &c["x"]), ("Y", &c["y"])],
        ))
        .await?,
        "true",
        "nauvis has iron near the start"
    );
    let short = nauvis["brief"].as_str().unwrap_or("");
    check!(
        case,
        short.starts_with(summary("nauvis")) && engineer_core::wire::len(short) <= 160,
        "a short brief for a vanilla start: {short}"
    );
    let moon = w.game.world(json!({"surface": w.surface})).await?;
    let mb = moon["brief"].as_str().unwrap_or("");
    check!(
        case,
        mb.starts_with(summary("lignumis")) && !mb.contains("iron-ore"),
        "Lignumis says what it has, not what it lacks: {mb}"
    );
    check!(
        case,
        !list(&moon["world"]["static"]["resources"])
            .iter()
            .any(|r| r["name"] == "iron-ore"),
        "no iron ore in Lignumis's map generation"
    );
    Ok(format!(
        "hello protocol {}, tool catalog unchanged; surfaces {surfaces}; planets {planets}; nauvis: iron, brief \"{short}\"",
        hello["protocol"]
    ))
}

// B2b: poll's world_rev stays put across two polls, and moves once research finishes; the static cache survives that, and the dynamic
// part is stale and worked out again by the next world op.
pub(super) async fn check_rev(w: &World<'_>) -> R<String> {
    let case = "planets/rev";
    let ai = format!(
        r#"__ai-engineer-nayfall__ local s = game.surfaces["{}"] "#,
        w.surface
    );
    let entry = "local by = storage.world_dynamic[game.forces.player.index] by = by and by[s.index] local n, stale = 0, 0 for _, c in pairs(by or {}) do n = n + 1 if c.stale then stale = stale + 1 end end ";
    let state = async || -> R<Value> {
        parse(&w.lua(&format!("{ai}{entry}rcon.print(helpers.table_to_json({{static = storage.world_static[s.index] ~= nil, entries = n, stale = stale}}))")).await?)
    };
    w.game.world(json!({})).await?; // (fresh after any research the case's own checks did)
    let r1 = w.game.poll(0).await?["world_rev"].clone();
    let r2 = w.game.poll(0).await?["world_rev"].clone();
    check!(case, r1.is_number(), "poll has world_rev ({r1})");
    check_eq!(case, r2, r1, "world_rev unchanged across two polls");
    let before = state().await?;
    check!(
        case,
        before["static"] == json!(true)
            && num(&before["entries"]) > 0.0
            && num(&before["stale"]) < num(&before["entries"]),
        "cached and fresh before research: {before}"
    );
    let tech = w
        .lua(r##"local f = game.forces.player local names = {} for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end table.sort(names) f.technologies[names[1]].researched = true rcon.print(names[1])"##)
        .await?;
    let r3 = w.game.poll(0).await?["world_rev"].clone();
    check!(
        case,
        num(&r3) > num(&r1),
        "world_rev moved after {tech} was researched ({r1} -> {r3})"
    );
    let after = state().await?;
    check!(
        case,
        after["static"] == json!(true)
            && after["stale"] == after["entries"]
            && num(&after["entries"]) > 0.0,
        "static kept, dynamic stale after research: {after}"
    );
    w.game.world(json!({})).await?;
    let again = state().await?;
    check!(
        case,
        again["static"] == json!(true) && num(&again["stale"]) < num(&again["entries"]),
        "the world op worked the dynamic part out again: {again}"
    );
    let r4 = w.game.poll(0).await?["world_rev"].clone();
    Ok(format!(
        "world_rev {r1} -> {r3} after researching {tech} (then {r4}); static cache kept, dynamic recomputed"
    ))
}
