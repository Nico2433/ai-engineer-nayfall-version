//! The game suite's tools, exercised in order on the shared world.
use super::Ctx;
use crate::case::falsy;
use crate::suites::util::{num, text, with};
use crate::{R, check, check_eq, check_match};
use regex::Regex;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::time::sleep;

mod ghost_orders;
mod mining;
mod orders;
mod power;
mod spots;
use ghost_orders::{ghosts, reserved_ghosts};
use mining::{craft_gathers, mining_and_crafting};
use orders::{orders, others_recipe, plan_recipe};
pub(super) use power::started_is_said;
use power::{enemies, power_and_steps};

pub(super) const JOB: &[&str] = &["job_done", "job_failed"];
pub(super) const POSITION: &str = r###"local e=game.surfaces[1].find_entities_filtered{type="character"}[1] rcon.print(e.position.x..","..e.position.y)"###;
const JOBS: &str =
    r###"local jobs = mod('jobs') local rec for _,r in pairs(storage.engineers) do rec=r end "###;
const MODULES: &str = r###"local J, T = mod('jobs'), mod('tools') "###;

fn find<'a>(list: &'a Value, key: &str, value: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|v| v[key] == value)
}

pub(super) fn parsed(s: &str) -> R<Value> {
    serde_json::from_str(s).map_err(|e| format!("invalid JSON ({e}): {s}"))
}

async fn inventory_count(c: &Ctx<'_>, name: &str) -> R<i64> {
    let kit = c.tool("inventory", json!({})).await?;
    check!(
        "game/inventory",
        kit["inventory"].is_array(),
        "inventory: {kit}"
    );
    // TS: inventory.find(...)?.count ?? 0
    match find(&kit["inventory"], "name", name).and_then(|i| i.get("count")) {
        None | Some(Value::Null) => Ok(0),
        Some(n) => n
            .as_i64()
            .ok_or_else(|| format!("[game/inventory] {name} count: {n}")),
    }
}

fn coords(case: &str, note: &str, re: &str, what: &str) -> R<(String, String)> {
    let re = Regex::new(re).map_err(|e| e.to_string())?;
    let m = re.captures(note);
    check!(case, m.is_some(), "{what}: {note}");
    let m = m.unwrap();
    Ok((m[1].into(), m[2].into()))
}

pub(super) async fn refused(
    c: &Ctx<'_>,
    case: &str,
    tool: &str,
    args: Value,
    re: &str,
) -> R<String> {
    let r = c.game.tool(tool, args).await?;
    check!(case, !r.ok, "{tool} should be refused");
    check_match!(case, r.error, re, "{tool} refusal");
    Ok(r.error)
}

pub(super) async fn done(c: &Ctx<'_>, case: &str, ms: u64) -> R<Value> {
    let event = c.wait_for(JOB, ms).await?;
    check_eq!(case, event["kind"], json!("job_done"), "{}", event["data"]);
    Ok(event)
}

pub async fn run(c: &Ctx<'_>) -> R<()> {
    // (Back to where it began: the goals of the cases before had it walk off for coal, farther the slower the PC, and out of sight of the trees.)
    c.lua(r###"local s = game.surfaces[1] local e = s.find_entities_filtered{type="character"}[1] e.teleport(s.find_non_colliding_position("character", {2, 0}, 16, 0.5)) s.create_entity{name="fire-flame",position={4,4}}"###)
        .await?;
    let seen = c.tool("observe", json!({"radius":32})).await?;
    check_eq!(
        "game/observe",
        seen["resources"][0]["name"],
        json!("iron-ore"),
        "nearest resource"
    );
    check!(
        "game/observe",
        find(&seen["nature"], "name", "trees").is_some(),
        "sees trees: {} (engineer {})",
        seen["nature"],
        seen["engineer"]["position"]
    );
    check!(
        "game/observe",
        seen.get("enemies").is_none(),
        "fire isn't reported as enemies"
    );
    check_eq!(
        "game/observe",
        seen["engineer"]["weapons"],
        json!(["pistol with 2 firearm-magazine"]),
        "observe shows the gun"
    );
    let kit = c.tool("inventory", json!({})).await?;
    for name in ["burner-mining-drill", "stone-furnace", "wood"] {
        check!(
            "game/inventory",
            kit["inventory"]
                .as_array()
                .is_some_and(|a| a.iter().any(|i| i["name"] == name && i["count"] == 1)),
            "starts with one {name}"
        );
    }
    check!(
        "game/inventory",
        find(&kit["inventory"], "name", "iron-plate").is_none(),
        "starts without plates"
    );
    check_eq!("game/inventory", c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do rcon.print(e.get_item_count("pistol").." "..e.get_item_count("firearm-magazine")) end"###).await?.trim(), "1 2", "pistol and ammo");
    refused(
        c,
        "game/give",
        "give",
        json!({"item":"wood"}),
        "owner isn't here",
    )
    .await?;
    refused(c, "game/come", "come_to_me", json!({}), "owner isn't here").await?;

    let drill = "game/drill";
    refused(
        c,
        drill,
        "place",
        json!({"item":"burner-mining-drill","x":12,"y":2}),
        r"No ore under .*Nearest spot fully on iron-ore: \{x = 2\d, y = [0-4]\}",
    )
    .await?;
    c.lua(r###"for y=0,4 do game.surfaces[1].create_entity{name="copper-ore",position={25,y},amount=500} end"###).await?;
    let mixed = c
        .game
        .tool("place", json!({"item":"burner-mining-drill","x":25,"y":1}))
        .await?;
    check!(drill, !mixed.ok, "mixed ore refused");
    let spot = coords(
        drill,
        &mixed.error,
        r"fully on iron-ore: \{x = ([-\d.]+), y = ([-\d.]+)\}",
        "suggests a spot on iron only",
    )?;
    let (x, y) = (crate::case::number(&spot.0), crate::case::number(&spot.1));
    c.tool("place", json!({"item":"burner-mining-drill","x":x,"y":y}))
        .await?;
    let clean = done(c, drill, 60_000).await?;
    let feed = coords(
        drill,
        text(&clean["data"]["result"]["note"]),
        r"a stone-furnace placed at \{x = ([-\d.]+), y = ([-\d.]+)\}",
        "says where a furnace would be fed",
    )?;
    let (fx, fy) = (crate::case::number(&feed.0), crate::case::number(&feed.1));
    c.tool("place", json!({"item":"stone-furnace","x":x-2.0,"y":y}))
        .await?;
    let beside = c.wait_for(JOB, 60_000).await?;
    let move_to = coords(
        drill,
        text(&beside["data"]["result"]["note"]),
        r"Not fed: .*must be at \{x = ([-\d.]+), y = ([-\d.]+)\}",
        "not fed",
    )?;
    check_eq!(
        drill,
        move_to,
        feed,
        "a furnace beside the drill is told where to go"
    );
    c.tool("pick_up", json!({"x":x-2.0,"y":y})).await?;
    done(c, drill, 60_000).await?;
    // (The drill's output is free now: without `exact` a chest asked for this near would go onto it.)
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="wooden-chest",count=1}"###).await?;
    c.tool(
        "place",
        json!({"item":"wooden-chest","x":x-2.0,"y":y,"exact":true}),
    )
    .await?;
    done(c, drill, 60_000).await?;
    let there = c.number(&format!("rcon.print(game.surfaces[1].count_entities_filtered{{name='wooden-chest',position={{{},{y}}},radius=0.75}})", x - 2.0)).await?;
    check_eq!(drill, there, 1.0, "exact: true puts the chest where asked");
    c.tool("pick_up", json!({"x":x-2.0,"y":y})).await?;
    done(c, drill, 60_000).await?;
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].remove_item{name="wooden-chest",count=100}"###).await?;
    c.tool("place", json!({"item":"stone-furnace","x":fx,"y":fy}))
        .await?;
    let fed = c.wait_for(JOB, 60_000).await?;
    check_match!(
        drill,
        text(&fed["data"]["result"]["note"]),
        "Fed by the burner-mining-drill",
        "{fed}"
    );
    let seen = c.tool("observe", json!({"radius":32})).await?;
    let feeds =
        find(&seen["buildings"], "name", "burner-mining-drill").and_then(|b| b["feeds"].as_str());
    check_match!(
        drill,
        feeds.unwrap_or(""),
        "^stone-furnace at",
        "observe shows what the drill feeds"
    );
    c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do e.insert{name="coal",count=2} end"###).await?;
    let mut smelting = 0.;
    for _ in 0..40 {
        if smelting != 0. {
            break;
        }
        sleep(Duration::from_millis(500)).await;
        smelting = c.number(r###"local n=0 for _,f in pairs(game.surfaces[1].find_entities_filtered{name="stone-furnace"}) do n=n+f.get_item_count("iron-ore")+f.get_item_count("iron-plate") end rcon.print(n)"###).await?;
    }
    check!(drill, smelting > 0., "the drill feeds ore into the furnace");
    c.lua(r###"game.surfaces[1].find_entities_filtered{name="stone-furnace"}[1].get_output_inventory().insert{name="iron-plate",count=50}"###).await?;
    let seen = c.tool("observe", json!({"radius":32})).await?;
    let ready = find(&seen["ready_to_take"], "item", "iron-plate");
    check!(
        drill,
        ready
            .is_some_and(|v| num(&v["count"]) >= 50.
                && v["take_from"].as_array().is_some_and(|a| !a.is_empty())),
        "observe lists plates ready to take"
    );
    // (Plates ready in a furnace: craft fetches them itself and crafts, one job.)
    let chests = inventory_count(c, "iron-chest").await?;
    let started = c.game.tool("craft", json!({"recipe":"iron-chest"})).await?;
    check!(
        drill,
        started.ok,
        "craft fetches the plates ready in machines: {}",
        started.error
    );
    done(c, drill, 120_000).await?;
    check!(
        drill,
        inventory_count(c, "iron-chest").await? > chests,
        "craft made the chest from the furnace's plates"
    );
    for fuel in ["wood", "solid-fuel"] {
        refused(
            c,
            drill,
            "insert",
            json!({"x":x,"y":y,"item":fuel,"count":1}),
            "coal only",
        )
        .await?;
    }
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="coal",count=30}"###).await?;
    let before = inventory_count(c, "coal").await?;
    c.tool("insert", json!({"x":x,"y":y,"item":"coal"})).await?;
    let fill = done(c, drill, 60_000).await?;
    let put = num(&fill["data"]["result"]["inserted"]);
    check!(
        drill,
        put > 0. && put <= 10. && inventory_count(c, "coal").await? >= before - 10,
        "fuel without a count only fills the drill: {fill}"
    );
    for (px, py) in [(fx, fy), (x, y)] {
        c.tool("pick_up", json!({"x":px,"y":py})).await?;
        done(c, drill, 60_000).await?;
    }
    c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{name="copper-ore"}) do e.destroy() end"###).await?;
    mining_and_crafting(c).await?;
    craft_gathers(c).await?;
    others_recipe(c).await?;
    plan_recipe(c).await?;
    orders(c).await?;
    ghosts(c).await?;
    reserved_ghosts(c).await?;
    spots::run(c).await?;
    power_and_steps(c).await?;
    enemies(c).await
}
