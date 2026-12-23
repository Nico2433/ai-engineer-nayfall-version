//! The game suite's tools, exercised in order on the shared world.
use super::Ctx;
use crate::case::falsy;
use crate::suites::util::{num, text, with};
use crate::{R, check, check_eq, check_match};
use regex::Regex;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::time::sleep;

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
    power_and_steps(c).await?;
    enemies(c).await
}

/// `craft` with the ingredients in a chest the owner gave (memory, role storage) and none held: one job fetches them and crafts;
/// nothing else in the inventory changes.
async fn craft_gathers(c: &Ctx<'_>) -> R<()> {
    let case = "game/craft-gathers";
    let snap = r###"local e = storage.engineers[storage.test_rec].entity local t = {} for _, s in ipairs(e.get_main_inventory().get_contents()) do if s.name ~= "iron-plate" and s.name ~= "iron-chest" then t[s.name] = (t[s.name] or 0) + s.count end end rcon.print(helpers.table_to_json({others = t, plates = e.get_item_count("iron-plate"), chests = e.get_item_count("iron-chest")}))"###;
    let before = parsed(&c.modlua(&format!(r###"local rec for _,r in pairs(storage.engineers) do rec=r end storage.test_rec = rec.id local e = rec.entity local s = e.surface e.remove_item{{name="iron-plate",count=100000}} e.remove_item{{name="iron-chest",count=100000}} local p = s.find_non_colliding_position("wooden-chest", {{e.position.x + 6, e.position.y}}, 8, 1) local chest = s.create_entity{{name="wooden-chest", position=p, force=e.force}} chest.insert{{name="iron-plate", count=8}} storage.test_chest = chest mod("memory").designate(rec, chest, "storage") {snap}"###)).await?)?;
    c.tool("craft", json!({"recipe":"iron-chest"})).await?;
    let r = done(c, case, 120_000).await?;
    let after = parsed(&c.modlua(snap).await?)?;
    check!(
        case,
        r["data"]["result"]["steps_done"] == json!(2),
        "one job: a take, then the craft: {r}"
    );
    check!(
        case,
        after["chests"] == json!(1) && after["plates"] == json!(0),
        "crafted from the fetched plates: {after}"
    );
    check_eq!(
        case,
        after["others"],
        before["others"],
        "the rest of the kit is unchanged"
    );
    c.modlua(r###"local chest = storage.test_chest if chest and chest.valid then chest.destroy() end storage.test_chest, storage.test_rec = nil, nil rcon.print(1)"###).await?;
    Ok(())
}

async fn mining_and_crafting(c: &Ctx<'_>) -> R<()> {
    let found = c.tool("find", json!({"name":"iron-ore","limit":2})).await?;
    check_eq!(
        "game/find",
        found["found"].as_array().map(Vec::len),
        Some(2),
        "found iron"
    );
    let stone = c.tool("find", json!({"name":"stone","limit":2})).await?;
    check!(
        "game/find",
        ["stone", "big-rock"]
            .iter()
            .all(|n| find(&stone["found"], "name", n).is_some()),
        "rocks and patch"
    );
    c.tool("mine", json!({"name":"iron-ore","count":8})).await?;
    let mined = done(c, "game/mine", 90_000).await?;
    check!(
        "game/mine",
        num(&mined["data"]["result"]["mined"]) >= 8.,
        "mined eight ore"
    );
    check_match!(
        "game/mine",
        text(&mined["data"]["result"]["next"]),
        "insert the iron-ore into a fueled furnace",
        "says how ore becomes plates"
    );
    c.tool("mine", json!({"name":"trees","count":4})).await?;
    let wood = done(c, "game/mine", 90_000).await?;
    check_eq!(
        "game/mine",
        wood["data"]["result"]["item"],
        json!("wood"),
        "mined trees"
    );
    let rocks = r###"rcon.print(game.surfaces[1].count_entities_filtered{name="big-rock"})"###;
    let before = c.number(rocks).await?;
    c.tool("mine", json!({"name":"big-rock","count":5})).await?;
    let rock = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/mine",
        rock["data"]["result"]["item"],
        json!("stone"),
        "{rock}"
    );
    check_eq!(
        "game/mine",
        before - c.number(rocks).await?,
        1.,
        "mined one rock"
    );
    c.tool("take", json!({"x":0,"y":10,"item":"coal","count":25}))
        .await?;
    done(c, "game/take", 60_000).await?;
    c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="stone",count=10} end"###).await?;
    let crafted = c
        .tool("craft", json!({"recipe":"stone-furnace","count":2}))
        .await?;
    check_eq!(
        "game/craft",
        crafted["crafting"],
        json!(2),
        "crafting furnaces"
    );
    c.wait(&["crafting_done"]).await?;
    let bad = c
        .game
        .tool("craft", json!({"recipe":"assembling-machine-1","count":1}))
        .await?;
    check!("game/craft", !bad.ok, "cannot craft assembler");
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].teleport({6,-6})"###)
        .await?;
    c.tool("place", json!({"item":"stone-furnace","x":6,"y":-6}))
        .await?;
    done(c, "game/place", 60_000).await?;
    for (item, count) in [("coal", 5), ("iron-ore", 8)] {
        c.tool("insert", json!({"x":6,"y":-6,"item":item,"count":count}))
            .await?;
        done(c, "game/insert", 60_000).await?;
    }
    let seen = c.tool("observe", json!({"radius":16})).await?;
    check!(
        "game/insert",
        find(&seen["buildings"], "name", "stone-furnace").is_some_and(|b| !falsy(&b["fuel"])),
        "furnace has fuel"
    );
    c.tool("take", json!({"x":6,"y":-6,"item":"iron-plate","count":8}))
        .await?;
    let smelted = c.wait_for(JOB, 60_000).await?;
    check_eq!(
        "game/take",
        smelted["data"]["result"]["taken"][0]["count"],
        json!(8),
        "take waits for the rest: {smelted}"
    );
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="stone",count=17}"###).await?;
    c.tool("insert", json!({"x":6,"y":-6,"item":"stone","count":17}))
        .await?;
    done(c, "game/insert", 60_000).await?;
    let take = json!({"x":6,"y":-6,"item":"stone-brick","count":17});
    c.tool("take", take.clone()).await?;
    let left = done(c, "game/take", 120_000).await?;
    check_eq!(
        "game/take",
        left["data"]["result"]["taken"][0]["count"],
        json!(8),
        "8 bricks from 17 stone: {left}"
    );
    let note = "1 stone left; insert 1 more for the next stone-brick";
    check_match!(
        "game/take",
        text(&left["data"]["result"]["note"]),
        note,
        "says what's left"
    );
    c.tool("take", take).await?;
    let none = c.wait_for(JOB, 60_000).await?;
    check_eq!("game/take", none["kind"], json!("job_failed"), "{none}");
    let data = none["data"].to_string();
    check_match!("game/take", data, note, "reports leftover");
    check!(
        "game/take",
        !data.contains("still making the first one"),
        "{data}"
    );
    let count = inventory_count(c, "wood").await? + 2;
    c.tool("insert", json!({"x":0,"y":10,"item":"wood","count":count}))
        .await?;
    let stocked = done(c, "game/insert", 90_000).await?;
    check_eq!(
        "game/insert",
        stocked["data"]["result"]["inserted"],
        json!(count),
        "inserts the full count"
    );
    check!(
        "game/insert",
        num(&stocked["data"]["result"]["mined_first"]) >= 2.,
        "mined the missing wood first"
    );
    refused(
        c,
        "game/craft",
        "craft",
        json!({"recipe":"wooden-box"}),
        r"Did you mean wooden-chest\?",
    )
    .await?;
    let natural = c.tool("recipes", json!({"item":"stone bricks"})).await?;
    check_eq!(
        "game/recipes",
        natural["recipes"][0]["recipe"],
        json!("stone-brick"),
        "natural name: {natural}"
    );
    check_match!(
        "game/recipes",
        text(&natural["read_as"]),
        "read 'stone bricks' as stone-brick",
        "read_as"
    );
    // (Wood has no recipe: a failure carries the note too.)
    for (said, meant) in [("Iron Plates", "iron-plate"), ("the tree", "wood")] {
        let r = c.game.tool("recipes", json!({"item":said})).await?;
        let answer = format!("{} {}", r.error, r.result);
        check_match!(
            "game/names",
            answer,
            &format!("read '{said}' as {meant}"),
            "{said}"
        );
    }
    for unknown in ["wooden boxes", "unobtainium"] {
        refused(
            c,
            "game/names",
            "recipes",
            json!({"item":unknown}),
            "No recipe makes",
        )
        .await?;
    }
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="wood",count=2}"###).await?;
    c.tool("place", json!({"item":"wooden-chest","x":3,"y":12}))
        .await?;
    done(c, "game/place", 30_000).await?;
    c.lua(r###"local e = game.surfaces[1].find_entities_filtered{type="character"}[1] e.remove_item{name="wood", count=1000}"###).await?;
    c.tool("place", json!({"item":"wooden-chest","x":5,"y":12}))
        .await?;
    done(c, "game/place", 90_000).await?;
    c.tool("insert", json!({"x":5,"y":12,"item":"wood","count":12}))
        .await?;
    let filled = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/insert",
        filled["data"]["result"]["now_holds"],
        json!(12),
        "insert reports the chest's total: {filled}"
    );
    chest_take(c).await?;
    let wrong = c
        .tool("take", json!({"x":0,"y":10,"item":"stone","count":1}))
        .await?;
    check!("game/take", !falsy(&wrong["started"]), "take started");
    let none = c.wait(JOB).await?;
    check_match!(
        "game/take",
        text(&none["data"]["reason"]),
        "to put items in, use insert",
        "take explains insert"
    );
    c.tool("walk_to", json!({"x":-30,"y":30})).await?;
    done(c, "game/walk", 90_000).await?;
    Ok(())
}

async fn chest_take(c: &Ctx<'_>) -> R<()> {
    let case = "game/chest-take";
    // The just-placed chest at (5,12) holds twelve wood.
    let chest = r#"local chest=game.surfaces[1].find_entities_filtered{name="wooden-chest",position={5,12},radius=1}[1]"#;
    c.lua(&format!(
        r#"{chest} chest.insert{{name="copper-cable",count=2}}"#
    ))
    .await?;
    let counts = format!(
        r#"{chest} rcon.print(chest.get_item_count("wood")..","..chest.get_item_count("copper-cable"))"#
    );
    refused(c, case, "take", json!({"x":5,"y":12}), "item").await?;
    refused(
        c,
        case,
        "take",
        json!({"x":5,"y":12,"item":"wood"}),
        r#"needs count.*take\{item="wood", count=1, x=5, y=12\}"#,
    )
    .await?;
    refused(
        c,
        case,
        "steps",
        json!({"steps":[
            {"action":"take","x":5,"y":12,"item":"wood","count":1},
            {"action":"take","x":5,"y":12}
        ]}),
        "Step 2",
    )
    .await?;
    check_eq!(
        case,
        c.modlua(&format!("{JOBS} rcon.print(tostring(rec.job == nil))"))
            .await?
            .trim(),
        "true",
        "no earlier step started"
    );
    check_eq!(
        case,
        c.lua(&counts).await?.trim(),
        "12,2",
        "refusals left both stacks untouched"
    );

    c.tool("take", json!({"x":5,"y":12,"item":"wood","count":3}))
        .await?;
    done(c, case, 60_000).await?;
    check_eq!(
        case,
        c.lua(&counts).await?.trim(),
        "9,2",
        "only the requested wood was taken"
    );
    c.tool("take", json!({"x":5,"y":12,"all":true})).await?;
    let all = done(c, case, 60_000).await?;
    let taken = &all["data"]["result"]["taken"];
    for (item, count) in [("wood", 9), ("copper-cable", 2)] {
        check_eq!(
            case,
            find(taken, "name", item).map(|s| &s["count"]),
            Some(&json!(count)),
            "all took the remaining {item}"
        );
    }
    check_eq!(
        case,
        c.lua(&counts).await?.trim(),
        "0,0",
        "all emptied both stacks"
    );
    c.lua(&format!(r#"{chest} local e=game.surfaces[1].find_entities_filtered{{type="character"}}[1] e.remove_item{{name="copper-cable",count=2}} chest.insert{{name="wood",count=e.remove_item{{name="wood",count=12}}}}"#)).await?;
    Ok(())
}

async fn make_plan(c: &Ctx<'_>, item: &str, more: i64) -> R<Vec<Value>> {
    let code = format!(
        r#"{JOBS} local s, why = jobs.make_steps(rec, "{item}", rec.entity.get_item_count("{item}") + {more}) rcon.print(s and helpers.table_to_json(s) or ("no plan: " .. tostring(why)))"#
    );
    let out = c.modlua(&code).await?;
    if out.starts_with("no plan") {
        return Err(format!("{item}: {out}"));
    }
    serde_json::from_str(&out).map_err(|e| format!("[game/orders] {item}: {e}: {out}"))
}

async fn run_plan(c: &Ctx<'_>, mut plan: Vec<Value>) -> R<Value> {
    check_eq!(
        "game/orders",
        plan.pop().and_then(|v| v.get("action").cloned()),
        Some(json!("give")),
        "last step gives"
    );
    c.modlua(&format!(
        r#"{JOBS} jobs.start(rec, "steps", helpers.json_to_table('{}'))"#,
        json!({"steps":plan})
    ))
    .await?;
    c.wait_for(JOB, 180_000).await
}

fn last_result(event: &Value) -> Option<&Value> {
    event["data"]["result"]["results"].as_array()?.last()
}

// A machine somebody else set keeps its recipe when the engineer is asked to put something else in; its own is set anew.
async fn others_recipe(c: &Ctx<'_>) -> R<()> {
    let code = format!(
        r#"{JOBS} local s,e=game.surfaces[1],rec.entity local m=s.create_entity{{name='assembling-machine-1',position={{e.position.x+4,e.position.y+4}},force=e.force}} m.set_recipe('iron-gear-wheel') e.insert{{name='copper-plate',count=2}} local function put() pcall(jobs.start,rec,'insert',{{x=m.position.x,y=m.position.y,item='copper-plate',count=2,recipe='copper-cable'}}) jobs.cancel(rec) return m.get_recipe().name end local theirs=put() rec.built=rec.built or {{}} rec.built[m.unit_number]=m local own=put() rec.built[m.unit_number]=nil m.destroy() e.remove_item{{name='copper-plate',count=2}} rcon.print(theirs..' '..own)"#
    );
    let got = c.modlua(&code).await?;
    check_eq!(
        "game/others-recipe",
        got.trim(),
        "iron-gear-wheel copper-cable",
        "somebody else's recipe is left, the engineer's own machine is set"
    );
    Ok(())
}

// `plan` names the recipe a standing goal chose, and says the choice is open where none has; a blocked goal's doesn't count.
async fn plan_recipe(c: &Ctx<'_>) -> R<()> {
    let code = format!(
        r#"{JOBS} local G,T=mod('goals'),mod('tools_common').tools local function line() for _,l in ipairs(T.plan(rec,{{goal='solid-fuel'}}).build) do if l:find(' making solid-fuel ',1,true) then return l end end return 'none' end local list=G.list(rec.id) local function with(status) list[#list+1]={{id='g999',status=status,surface=rec.entity.surface.name,trace={{'solid-fuel: recipe solid-fuel-from-heavy-oil, 1/s'}}}} local l=line() list[#list]=nil return l end rcon.print(helpers.table_to_json({{none=line(),standing=with('PAUSED'),blocked=with('BLOCKED')}}))"#
    );
    let got = parsed(&c.modlua(&code).await?)?;
    let has = |k: &str, part: &str| got[k].as_str().is_some_and(|l| l.contains(part));
    let open = "a goal may choose another recipe";
    check!(
        "game/plan-recipe",
        has("standing", "recipe solid-fuel-from-heavy-oil")
            && !has("standing", open)
            && has("none", open)
            && !has("blocked", "from-heavy-oil")
            && has("blocked", open),
        "{got}"
    );
    Ok(())
}

async fn orders(c: &Ctx<'_>) -> R<()> {
    let case = "game/orders";
    // A spot among trees is a spot: the place job chops them.
    const WOOD: &str = r#"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] local p=e.position"#;
    c.lua(&format!(r#"{WOOD} storage.wood={{}} for dx=1,18 do for dy=-6,6 do local t=s.create_entity{{name="tree-01",position={{p.x+dx,p.y+dy}}}} if t then storage.wood[#storage.wood+1]=t end end end"#)).await?;
    let wooded = make_plan(c, "stone-brick", 5).await;
    c.lua("for _,t in pairs(storage.wood) do if t.valid then t.destroy() end end storage.wood=nil")
        .await?;
    check_match!(
        case,
        wooded
            .as_ref()
            .ok()
            .and_then(|p| p.first())
            .map(|s| text(&s["action"]))
            .unwrap_or(""),
        "place",
        "places a furnace among trees: {wooded:?}"
    );
    let plan = make_plan(c, "stone-brick", 5).await?;
    check_eq!(
        case,
        plan.first().map(|s| &s["action"]),
        Some(&json!("place")),
        "places a furnace when none is near"
    );
    check_eq!(
        case,
        plan.iter()
            .find(|s| s["item"] == "coal")
            .map(|s| &s["count"]),
        Some(&json!(1)),
        "one coal for 5 bricks"
    );
    let bricks = run_plan(c, plan).await?;
    check_eq!(
        case,
        last_result(&bricks).map(|r| &r["taken"][0]["count"]),
        Some(&json!(5)),
        "smelts all 5"
    );
    let seen = c.tool("observe", json!({"radius":16})).await?;
    let furnace = find(&seen["buildings"], "name", "stone-furnace");
    check_match!(
        case,
        furnace.map(|b| text(&b["input"])).unwrap_or(""),
        "only what's inserted",
        "{seen}"
    );
    c.lua(r###"game.surfaces[1].find_entities_filtered{name="wooden-chest", position={0.5, 10.5}}[1].insert{name="iron-plate", count=20}"###).await?;
    let plan = make_plan(c, "iron-plate", 13).await?;
    check_eq!(
        case,
        plan.first().map(|s| &s["action"]),
        Some(&json!("collect")),
        "collects from the base"
    );
    let iron = run_plan(c, plan).await?;
    check_eq!(
        case,
        iron["data"]["result"]["results"][0]["collected"],
        json!(13),
        "{iron}"
    );
    refused(
        c,
        case,
        "mine",
        json!({"name":"iron-ore","count":50}),
        "Not more than 10 iron-ore by hand",
    )
    .await?;
    let plan = make_plan(c, "firearm-magazine", 3).await?;
    check_eq!(
        case,
        plan.iter().map(|s| &s["action"]).collect::<Vec<_>>(),
        vec![&json!("craft"), &json!("give")],
        "ammo plan"
    );
    let ammo = run_plan(c, plan).await?;
    check_eq!(
        case,
        last_result(&ammo).map(|r| &r["crafted"]),
        Some(&json!(3)),
        "{ammo}"
    );
    let count = inventory_count(c, "iron-plate").await? + 3;
    c.tool(
        "insert",
        json!({"x":5,"y":12,"item":"iron-plate","count":count}),
    )
    .await?;
    let plates = c.wait_for(JOB, 180_000).await?;
    check_eq!(
        case,
        plates["data"]["result"]["inserted"],
        json!(count),
        "{plates}"
    );
    let ores = parsed(&c.modlua(&format!(r#"{JOBS} local s, why, ores = jobs.make_steps(rec, "iron-plate", rec.entity.get_item_count("iron-plate") + 60) rcon.print(helpers.table_to_json(ores or {{}}))"#)).await?)?;
    let projected = ores.as_array().map(|a| {
        a.iter()
            .map(|o| json!({"ore":o["ore"],"kind":o["kind"],"target":o["target"]}))
            .collect::<Vec<_>>()
    });
    check_eq!(
        case,
        projected,
        Some(vec![json!({"ore":"iron-ore","kind":"pair","target":3})]),
        "{ores}"
    );
    c.lua(r###"local e = game.surfaces[1].find_entities_filtered{type="character"}[1] e.insert{name="burner-mining-drill", count=6} e.insert{name="wooden-chest", count=3} e.insert{name="coal", count=50}"###).await?;
    refused(
        c,
        "game/research",
        "research",
        json!({"technology":"red-science"}),
        "automation-science-pack",
    )
    .await?;
    refused(
        c,
        "game/research",
        "research",
        json!({"technology":"lab"}),
        "isn't a technology",
    )
    .await?;
    let count = inventory_count(c, "stone").await? + 20;
    let why = refused(
        c,
        case,
        "insert",
        json!({"x":5,"y":12,"item":"stone","count":count}),
        "a drill and chest, for stone",
    )
    .await?;
    check!(case, !why.contains("coal loop"), "one drill, no coal loop");
    refused(
        c,
        case,
        "mine",
        json!({"name":"stone","count":5}),
        "still building the drills for your insert",
    )
    .await?;
    let small = c.wait_for(JOB, 300_000).await?;
    check_eq!(
        case,
        small["data"]["result"]["inserted"],
        json!(count),
        "{small}"
    );
    check_eq!(case,c.number(r###"local n = 0 for _, d in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do if d.mining_target and d.mining_target.name == "coal" then n = n + 1 end end rcon.print(n)"###).await?,0.,"no coal loop for a small order");
    let count = inventory_count(c, "stone").await? + 60;
    refused(
        c,
        case,
        "insert",
        json!({"x":5,"y":12,"item":"stone","count":count}),
        "3 drills, each with a chest, for stone",
    )
    .await?;
    let ordered = c.wait_for(JOB, 540_000).await?;
    check_eq!(
        case,
        ordered["data"]["result"]["inserted"],
        json!(count),
        "{ordered}"
    );
    check!(case,c.number(r###"local n = 0 for _, d in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do local t = d.drop_target if t and t.type == "container" and d.mining_target and d.mining_target.name == "stone" then n = n + 1 end end rcon.print(n)"###).await? >= 3.,"3 stone drills");
    let blocked = c
        .tool("place", json!({"item":"stone-furnace","x":0,"y":10}))
        .await?;
    check!("game/place", !falsy(&blocked["started"]), "place started");
    let refusal = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/place",
        refusal["kind"],
        json!("job_failed"),
        "blocked place: {refusal}"
    );
    c.tool("pick_up", json!({"x":6,"y":-6})).await?;
    done(c, "game/pick-up", 60_000).await?;
    let research = c.tool("research", json!({})).await?;
    check!(
        "game/research",
        research["unlock_by_doing"]
            .as_array()
            .is_some_and(|v| !v.is_empty()),
        "2.0 trigger technologies are listed"
    );
    refused(
        c,
        "game/research",
        "research",
        json!({"technology":"automation"}),
        "needs|unlocks when",
    )
    .await?;
    refused(
        c,
        "game/research",
        "goal",
        json!({"item":"automation"}),
        "technology, not an item: labs research it with automation-science-pack.*call goal",
    )
    .await?;
    c.lua(r###"local f=game.forces.player f.technologies["steam-power"].researched=true f.technologies["electronics"].researched=true for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="iron-plate",count=100} e.insert{name="copper-plate",count=100} end"###).await?;
    refused(
        c,
        "game/research",
        "research",
        json!({"technology":"automation-science-pack"}),
        "unlocks when.*call goal with item automation-science-pack",
    )
    .await?;
    check_eq!(
        "game/research",
        c.tool("craft", json!({"recipe":"lab"})).await?["crafting"],
        json!(1),
        "crafting lab"
    );
    let lab = c.wait(&["crafting_done"]).await?;
    check_eq!(
        "game/research",
        lab["data"]["unlocked"],
        json!(["automation-science-pack"]),
        "lab crafted: {lab}"
    );
    check_eq!("game/research",c.lua(r###"rcon.print(game.forces.player.technologies["automation-science-pack"].researched)"###).await?.trim(),"true","hand crafting triggered research");
    Ok(())
}

async fn ghosts(c: &Ctx<'_>) -> R<()> {
    let case = "game/ghosts";
    let before = c.lua(POSITION).await?;
    c.lua(r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] e.teleport({14,17}) for _,n in pairs({"stone-furnace","assembling-machine-1","transport-belt","stone-brick","steel-chest"}) do e.remove_item{name=n,count=1000} end e.insert{name="stone-furnace",count=1} e.insert{name="assembling-machine-1",count=1} e.insert{name="stone-brick",count=5} e.insert{name="iron-plate",count=20} s.create_entity{name="entity-ghost",inner_name="stone-furnace",position={10,22},force="player"} local a=s.create_entity{name="entity-ghost",inner_name="assembling-machine-1",position={14.5,22.5},force="player",recipe="iron-gear-wheel"} if not a.get_recipe() then a.set_recipe("iron-gear-wheel") end for x=10,15 do s.create_entity{name="entity-ghost",inner_name="transport-belt",position={x+0.5,26.5},direction=defines.direction.east,force="player"} end for x=10,12 do s.create_entity{name="tile-ghost",inner_name="stone-path",position={x+0.5,30.5},force="player"} end s.create_entity{name="entity-ghost",inner_name="steel-chest",position={18.5,22.5},force="player"} if not game.forces.other then game.create_force("other") end s.create_entity{name="entity-ghost",inner_name="wooden-chest",position={17.5,28.5},force="other"} rcon.print(1)"###).await?;
    let seen = &c.tool("observe", json!({"radius":20})).await?["ghosts"];
    check_eq!(
        case,
        seen["count"],
        json!(12),
        "observe counts the force's ghosts, not another force's"
    );
    check_eq!(
        case,
        seen["items_ready_for"],
        json!(2 + 3),
        "the held furnace and assembler, and 3 tiles from 5 bricks"
    );
    let pairs = |rows: &Value, name: &str, count: &str| {
        rows.as_array().map(|a| {
            a.iter()
                .map(|v| format!("{} {}", text(&v[name]), v[count]))
                .collect::<Vec<_>>()
        })
    };
    check_eq!(
        case,
        pairs(&seen["missing_items"], "item", "short"),
        Some(vec![
            "steel-chest 1".to_string(),
            "transport-belt 6".to_string()
        ]),
        "missing items are listed"
    );
    c.tool("build_ghosts", json!({"x":14,"y":26,"radius":10}))
        .await?;
    let built = done(c, case, 120_000).await?;
    let r = &built["data"]["result"];
    check_eq!(
        case,
        pairs(&r["built"], "name", "count"),
        Some(
            [
                "assembling-machine-1 1",
                "stone-furnace 1",
                "stone-path 3",
                "transport-belt 6"
            ]
            .map(String::from)
            .to_vec()
        ),
        "built ghosts"
    );
    check!(
        case,
        r["skipped"].as_array().is_some_and(|s| s.len() == 1
            && s[0]["name"] == "steel-chest"
            && text(&s[0]["why"]).contains("no steel-chest to be had here")),
        "the steel chest is reported"
    );
    let world = parsed(&c.lua(r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] local a=s.find_entities_filtered{name="assembling-machine-1",position={14.5,22.5},radius=0.5}[1] local belts=0 for _,b in pairs(s.find_entities_filtered{name="transport-belt",area={{10,26},{16,27}}}) do if b.direction==defines.direction.east then belts=belts+1 end end local tiles=0 for x=10,12 do if s.get_tile(x,30).name=="stone-path" then tiles=tiles+1 end end rcon.print(helpers.table_to_json({furnace=s.count_entities_filtered{name="stone-furnace",position={10,22},radius=0.5}, recipe=a and a.get_recipe() and a.get_recipe().name or "none", belts=belts, tiles=tiles, steel_ghost=s.count_entities_filtered{name="entity-ghost",ghost_name="steel-chest"}, other_ghost=s.count_entities_filtered{name="entity-ghost",force="other"}, held={furnace=e.get_item_count("stone-furnace"), assembler=e.get_item_count("assembling-machine-1"), bricks=e.get_item_count("stone-brick")}}))"###).await?)?;
    check_eq!(
        case,
        world,
        json!({"furnace":1,"recipe":"iron-gear-wheel","belts":6,"tiles":3,"steel_ghost":1,"other_ghost":1,"held":{"furnace":0,"assembler":0,"bricks":2}}),
        "after build_ghosts"
    );
    let start = c.modlua(&[MODULES,r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] e.insert{name="transport-belt",count=300} for x=20,39 do for y=34,48 do s.create_entity{name="entity-ghost",inner_name="transport-belt",position={x+0.5,y+0.5},direction=defines.direction.east,force="player"} end end local K = J.kinds.ghosts K.orig = K.orig or K.tick J.prof = {} K.tick = function(rec, job) local p = helpers.create_profiler() local ok, r = pcall(K.orig, rec, job) p.stop() J.prof[#J.prof + 1] = p if not ok then error(r, 0) end return r end local p = helpers.create_profiler() local ok, r = pcall(T.run, 0, "build_ghosts", {x = 30, y = 41, radius = 15}) p.stop() rcon.print({"", "start ", p, " ", tostring(ok)})"###].concat()).await?;
    check_match!(case, start, "true", "{start}");
    let big = c.wait_for(JOB, 180_000).await?;
    let ticks = c.modlua(&[MODULES,r###"local K = J.kinds.ghosts K.tick = K.orig for _, p in ipairs(J.prof) do rcon.print({"", p}) end J.prof = nil"###].concat()).await?;
    let re = Regex::new(r"Duration: ([\d.]+)ms").map_err(|e| e.to_string())?;
    let start_ms = re
        .captures(&start)
        .map_or(f64::NAN, |m| crate::case::number(&m[1]));
    let times: Vec<_> = re
        .captures_iter(&ticks)
        .map(|m| crate::case::number(&m[1]))
        .collect();
    let longest = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    println!(
        "300 belt ghosts: start {start_ms:.2} ms, {} ticks, the longest {longest:.2} ms; {}",
        times.len(),
        big["data"]["result"]
    );
    check_eq!(case, big["kind"], json!("job_done"), "{big}");
    check_eq!(
        case,
        big["data"]["result"]["built"],
        json!([{"name":"transport-belt","count":300}]),
        "300 belt ghosts"
    );
    check!(
        case,
        // (The start is one sample of one call, not repeatable: 15.8 ms was seen on a machine running other builds; the ticks are many.)
        start_ms <= 25. && times.iter().all(|t| *t <= 15.),
        "no tick of the ghost job over 15 ms (start {start_ms}, longest tick {longest})"
    );
    c.lua(r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] for _,d in pairs(s.find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target if d.mining_target and d.mining_target.name=="stone" then if t then t.destroy() end d.destroy() end end for _,c in pairs(s.find_entities_filtered{type="container",force="player"}) do c.remove_item{name="stone",count=10000} end for _,n in pairs({"stone","stone-furnace"}) do e.remove_item{name=n,count=10000} end e.insert{name="burner-mining-drill",count=2} e.insert{name="wooden-chest",count=2} e.insert{name="coal",count=20} for i=0,2 do s.create_entity{name="entity-ghost",inner_name="stone-furnace",position={i*3,52},force="player"} end rcon.print(1)"###).await?;
    refused(c,case,"build_ghosts",json!({"x":3,"y":52,"radius":5}),"Not started yet: the ghosts take more stone than is mined by hand.*a drill and chest, for stone").await?;
    let stone = done(c, case, 300_000).await?;
    let r = &stone["data"]["result"];
    check_eq!(
        case,
        r["built"],
        json!([{"name":"stone-furnace","count":3}]),
        "{r}"
    );
    let hand = &r["mined_by_hand"]["stone"];
    check!(
        case,
        hand.is_null() || num(hand) <= 10.,
        "no more than 10 stone by hand"
    );
    c.lua(&format!(r#"game.surfaces[1].find_entities_filtered{{type="character"}}[1].teleport({{{}}}) rcon.print(1)"#,before.trim())).await?;
    Ok(())
}

/// Ghosts in goals' reserved areas take no items. 12 belt and 4 underground ghosts: 4 + 2 in the engineer's own g1, 3 belts in
/// the g1 of a second engineer of the same owner, 5 + 2 free.
async fn reserved_ghosts(c: &Ctx<'_>) -> R<()> {
    let case = "game/reserved-ghosts";
    let before = c.lua(POSITION).await?;
    // (The engineer's ledger is set aside so its goal is g1 too; the underground recipe is off so one free ghost can't be had.)
    let number = c.modlua(r###"local E, G = mod('engineer'), mod('goals') local rec for _,r in pairs(storage.engineers) do rec=r end storage.test_rec = rec.id local e = rec.entity local s = game.surfaces[1] for _,o in pairs(s.find_entities_filtered{area={{42,20},{58,28}}}) do if o.type ~= "character" then o.destroy() end end for _,n in pairs({"transport-belt","underground-belt","iron-gear-wheel","iron-plate"}) do e.remove_item{name=n,count=100000} end for _,o in pairs(s.find_entities_filtered{type="container",force="player"}) do for _,n in pairs({"transport-belt","underground-belt","iron-gear-wheel"}) do o.remove_item{name=n,count=100000} end end e.teleport({50,18}) e.insert{name="transport-belt",count=2} e.insert{name="underground-belt",count=1} e.insert{name="iron-plate",count=20} local r = e.force.recipes["underground-belt"] storage.test_ug = r.enabled r.enabled = false local b = E.create(rec.owner, s, e.force, {x=50,y=8}, {1,1,1}, "Sibling") b.entity.clear_items_inside() storage.test_sibling = b.id storage.test_goals = storage.goals and storage.goals[rec.id] storage.goals = storage.goals or {} storage.goals[rec.id] = nil storage.layout_index = nil local function box(x0,y0,x1,y1) return {left_top={x=x0,y=y0},right_bottom={x=x1,y=y1}} end local function goal(item, boxes) return {item=item, surface=s.name, status="PAUSED", origin="PLAYER", rate=60, tasks={}, block={boxes=boxes}} end local mine = G.add_custom(rec, goal("iron-plate", {box(44,22,48,23), box(44,25,46,26)})) local theirs = G.add_custom(b, goal("copper-plate", {box(48,22,51,23)})) assert(mine.id == "g1" and theirs.id == "g1") local function ghost(name, x, y) s.create_entity{name="entity-ghost",inner_name=name,position={x,y},direction=defines.direction.east,force=e.force} end for x=44,55 do ghost("transport-belt", x+0.5, 22.5) end for _,x in pairs({44,45,51,53}) do ghost("underground-belt", x+0.5, 25.5) end rcon.print(b.number)"###).await?;
    let number: i64 = number
        .trim()
        .parse()
        .map_err(|e| format!("[{case}] fixture ({e}): {number}"))?;
    let seen = c.tool("observe", json!({"radius":16})).await?["ghosts"].clone();
    check_eq!(
        case,
        vec![
            seen["count"].clone(),
            seen["reserved_count"].clone(),
            seen["items_ready_for"].clone()
        ],
        vec![json!(16), json!(9), json!(3)],
        "held items go to free ghosts only: {seen}"
    );
    check_eq!(
        case,
        seen["missing_items"].as_array().map(|a| a
            .iter()
            .map(|v| (text(&v["item"]), num(&v["short"])))
            .collect::<Vec<_>>()),
        Some(vec![("transport-belt", 3.), ("underground-belt", 1.)]),
        "reserved ghosts are no deficit: {seen}"
    );
    check_eq!(
        case,
        seen["reserved"],
        json!([
            {"count":6,"goal":"g1","item":"iron-plate","area":{"x0":44,"y0":22,"x1":48,"y1":26}},
            {"count":3,"engineer":number,"item":"copper-plate","area":{"x0":48,"y0":22,"x1":51,"y1":23}}
        ]),
        "own goal by id, the sibling's g1 by engineer"
    );
    c.tool("build_ghosts", json!({"x":50,"y":24,"radius":10}))
        .await?;
    let built = done(c, case, 120_000).await?;
    let r = &built["data"]["result"];
    check_eq!(
        case,
        r["built"],
        json!([{"name":"transport-belt","count":5},{"name":"underground-belt","count":1}]),
        "only the buildable ghosts: {r}"
    );
    let skipped: Vec<_> = r["skipped"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| (text(&v["name"]), num(&v["count"]), text(&v["why"])))
        .collect();
    let own = "in an area reserved for a goal: your goal g1 (iron-plate)";
    let sibling = format!(
        "in an area reserved for a goal of engineer #{number} (not one of your goals) (copper-plate)"
    );
    for (name, count, why) in [
        ("transport-belt", 4., own),
        ("transport-belt", 3., sibling.as_str()),
        ("underground-belt", 2., own),
    ] {
        check!(
            case,
            skipped.contains(&(name, count, why)),
            "{count} {name} skipped as {why}: {r}"
        );
    }
    check!(
        case,
        skipped.len() == 4
            && skipped
                .iter()
                .any(|(name, count, why)| *name == "underground-belt"
                    && *count == 1.
                    && why.contains("no underground-belt to be had here")),
        "the free underground with no item says why: {r}"
    );
    // 3 belts short: two crafts (4 belts, 6 plates), one belt over. Counting the reserved ones would craft more.
    let after = parsed(&c.modlua(r###"local e = storage.engineers[storage.test_rec].entity local s = game.surfaces[1] rcon.print(helpers.table_to_json({belt=e.get_item_count("transport-belt"), underground=e.get_item_count("underground-belt"), plates=e.get_item_count("iron-plate"), gears=e.get_item_count("iron-gear-wheel"), ghosts=s.count_entities_filtered{name="entity-ghost",area={{42,20},{58,28}}}}))"###).await?)?;
    check_eq!(
        case,
        after,
        json!({"belt":1,"underground":0,"plates":14,"gears":0,"ghosts":10}),
        "nothing crafted or got for reserved ghosts"
    );
    c.modlua(r###"local R = mod('roster') assert(R.remove_engineer(storage.test_sibling, true)) storage.goals[storage.test_rec] = storage.test_goals storage.layout_index = nil storage.engineers[storage.test_rec].entity.force.recipes["underground-belt"].enabled = storage.test_ug for _,o in pairs(game.surfaces[1].find_entities_filtered{area={{42,20},{58,28}}}) do if o.type ~= "character" then o.destroy() end end storage.test_sibling, storage.test_goals, storage.test_ug = nil, nil, nil storage.test_rec = nil rcon.print(1)"###).await?;
    c.lua(&format!(r#"game.surfaces[1].find_entities_filtered{{type="character"}}[1].teleport({{{}}}) rcon.print(1)"#,before.trim())).await?;
    Ok(())
}

async fn power_and_steps(c: &Ctx<'_>) -> R<()> {
    let case = "game/steam";
    // The steps tool's action list is catalog.STEP_ACTIONS (the refusal names it in the catalog's order).
    refused(
        c,
        case,
        "steps",
        json!({"steps":[{"action":"fly"}]}),
        "Step 1: action must be one of walk_to, mine, place, pick_up, insert, take, give$",
    )
    .await?;
    // walk_to onto a building's center ends beside it (no free spot is within a tile of it).
    let before = c.lua(POSITION).await?;
    let center = parsed(&c.lua(r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] local p=s.find_non_colliding_position("assembling-machine-1",{e.position.x+8,e.position.y},16,1,true) local m=s.create_entity{name="assembling-machine-1",position=p,force="player"} rcon.print(helpers.table_to_json(m.position))"###).await?)?;
    c.tool("walk_to", center.clone()).await?;
    let walked = c.wait_for(JOB, 30_000).await?;
    check_eq!(
        "game/walk",
        walked["kind"],
        json!("job_done"),
        "walk to a building's center: {walked}"
    );
    c.lua(&format!(r#"local s=game.surfaces[1] s.find_entities_filtered{{name="assembling-machine-1",position={{{},{}}}}}[1].destroy() s.find_entities_filtered{{type="character"}}[1].teleport({{{}}}) rcon.print(1)"#, center["x"], center["y"], before.trim())).await?;
    let water = &c.tool("find", json!({"name":"water"})).await?["found"][0];
    check!(
        case,
        ["shore", "offshore_pump", "boiler", "steam_engine"]
            .iter()
            .all(|&k| !falsy(&water[k])),
        "shore and a power layout"
    );
    let deep = c.lua(&format!(r###"local s=game.surfaces[1] local w={{{},{}}} local best for _,t in pairs(s.find_tiles_filtered{{position=w,radius=40,collision_mask="water_tile"}}) do local p=t.position if s.count_tiles_filtered{{area={{{{p.x-4,p.y-4}},{{p.x+5,p.y+5}}}},collision_mask="water_tile"}}==81 then best=p break end end rcon.print(best and (best.x..","..best.y) or "")"###,water["position"]["x"],water["position"]["y"])).await?;
    if !deep.trim().is_empty() {
        let (dx, dy) = deep
            .trim()
            .split_once(',')
            .ok_or_else(|| format!("[game/walk] invalid deep position {deep}"))?;
        let target = json!({"x":crate::case::number(dx)+0.5,"y":crate::case::number(dy)+0.5});
        let from = c.lua(POSITION).await?;
        for on in [false, true] {
            c.lua(&format!(r#"__ai-engineer-nayfall__ settings.global["ai-engineer-teleport-when-stuck"] = {{value = {on}}} rcon.print(1)"#)).await?;
            c.tool("walk_to", target.clone()).await?;
            let lake = c.wait_for(JOB, 30_000).await?;
            check_eq!(
                "game/walk",
                lake["kind"],
                json!("job_failed"),
                "walk into lake with teleport {on}: {lake}"
            );
            if !on {
                check_match!(
                    "game/walk",
                    text(&lake["data"]["reason"]),
                    r"No path to .* \(water/lava or cliffs in the way\)",
                    "lake refusal"
                );
            }
        }
        check_eq!(
            "game/walk",
            c.lua(POSITION).await?.trim(),
            from.trim(),
            "not teleported"
        );
    } else {
        println!(
            "walk into the lake: no open water found near {}",
            water["position"]
        );
    }
    silo_keeps_out_of_trash(c).await?;
    stuck_teleport(c).await?;
    c.lua(r###"game.surfaces[1].create_entity{name="crude-oil", position={-40.5,-40.5}, amount=300000} rcon.print(1)"###).await?;
    let oil = c.tool("find", json!({"name":"crude-oil"})).await?;
    check_eq!(
        "game/find",
        oil["found"][0]["name"],
        json!("crude-oil"),
        "find oil as a resource"
    );
    c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do for _,i in pairs({{"offshore-pump",1},{"boiler",1},{"steam-engine",1},{"small-electric-pole",1},{"automation-science-pack",10},{"coal",10}}) do e.insert{name=i[1],count=i[2]} end end"###).await?;
    let engine = &water["steam_engine"]["position"];
    let (ex, ey) = (num(&engine["x"]), num(&engine["y"]));
    let vertical = num(&water["steam_engine"]["direction"]) % 2. == 0.;
    let side = |offset: f64| {
        if vertical {
            json!({"x":ex-offset,"y":ey})
        } else {
            json!({"x":ex,"y":ey-offset})
        }
    };
    let lab_at = side(6.);
    let mut steps = Vec::new();
    for (item, k) in [
        ("offshore-pump", "offshore_pump"),
        ("boiler", "boiler"),
        ("steam-engine", "steam_engine"),
    ] {
        let s = &water[k];
        let mut place = with(json!({"action":"place","item":item}), s["position"].clone());
        if let Some(d) = s.get("direction") {
            place["direction"] = d.clone();
        }
        steps.push(place);
    }
    steps.extend([
        with(
            json!({"action":"place","item":"small-electric-pole"}),
            side(3.),
        ),
        with(json!({"action":"place","item":"lab"}), lab_at.clone()),
        with(
            json!({"action":"insert","item":"coal","count":5}),
            water["boiler"]["position"].clone(),
        ),
        with(
            json!({"action":"insert","item":"automation-science-pack"}),
            lab_at,
        ),
    ]);
    c.tool("steps", json!({"steps":steps})).await?;
    done(c, case, 90_000).await?;
    check_eq!(
        case,
        c.tool("research", json!({"technology":"automation"}))
            .await?["current"],
        json!("automation"),
        "automation set"
    );
    sleep(Duration::from_millis(3000)).await;
    let seen = c.tool("observe", json!({"radius":24})).await?;
    let lab = find(&seen["buildings"], "name", "lab");
    check_eq!(
        case,
        lab.map(|v| &v["status"]),
        Some(&json!("working")),
        "the lab runs on steam power"
    );
    check!(
        case,
        lab.is_some_and(|v| !falsy(&v["science"]) && falsy(&v["output"])),
        "the lab's packs are listed as science"
    );
    c.lua(r###"game.forces.player.technologies["automation"].researched=true for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="assembling-machine-1",count=1} end"###).await?;
    c.tool(
        "place",
        json!({"item":"assembling-machine-1","x":ex-3.,"y":ey-3.,"recipe":"iron-gear-wheel"}),
    )
    .await?;
    let assembler = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/place",
        assembler["data"]["result"]["recipe"],
        json!("iron-gear-wheel"),
        "{assembler}"
    );

    c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="stone",count=5} end"###).await?;
    let furnaces = inventory_count(c, "stone-furnace").await?;
    c.tool("craft", json!({"recipe":"stone-furnace","count":1}))
        .await?;
    let mut steps = Vec::new();
    for i in 0..=furnaces {
        steps.push(json!({"action":"place","item":"stone-furnace","x":10+i*2,"y":-6}));
    }
    for i in 0..=furnaces {
        steps.push(json!({"action":"insert","item":"coal","count":1,"x":10+i*2,"y":-6}));
    }
    c.tool("steps", json!({"steps":steps.clone()})).await?;
    let multi = done(c, "game/steps", 90_000).await?;
    check_eq!(
        "game/steps",
        multi["data"]["result"]["steps_done"],
        json!(steps.len()),
        "completed steps"
    );
    c.tool("steps",json!({"steps":[{"action":"walk_to","x":8,"y":-9},{"action":"place","item":"stone-furnace","x":10,"y":-6}]})).await?;
    let partial = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/steps",
        partial["kind"],
        json!("job_failed"),
        "partial steps"
    );
    check_match!(
        "game/steps",
        text(&partial["data"]["reason"]),
        r"^Step 2 of 2 failed .*first step is done",
        "reports progress"
    );
    c.tool("walk_to", json!({"x":50,"y":50})).await?;
    check!(
        "game/stop",
        !falsy(&c.tool("stop", json!({})).await?["stopped"]),
        "job stopped"
    );
    let remind = c
        .tool("remind_me", json!({"seconds":10,"note":"check furnaces"}))
        .await?;
    check_eq!(
        "game/reminder",
        remind["remind_in_seconds"],
        json!(10),
        "reminder set"
    );
    let reminder = c.wait_for(&["reminder"], 30_000).await?;
    check_eq!(
        "game/reminder",
        reminder["data"]["note"],
        json!("check furnaces"),
        "reminder arrived"
    );
    check!(
        "game/inventory",
        num(&c.tool("inventory", json!({})).await?["free_slots"]) > 0.,
        "free slots"
    );
    Ok(())
}

/// More than a silo's slot holds stays in the pack: its trash slots would take the rest, and robots carry that off.
async fn silo_keeps_out_of_trash(c: &Ctx<'_>) -> R<()> {
    let out = c
        .lua(r###"__ai-engineer-nayfall__ local e = game.surfaces[1].find_entities_filtered{type="character"}[1] local s = e.surface
            local silo = s.create_entity{name="rocket-silo", position=s.find_non_colliding_position("rocket-silo", e.position, 120, 1), force=e.force}
            silo.set_recipe("rocket-part") local pack = game.create_inventory(20) pack.insert{name="rocket-fuel", count=150}
            local I = mod("core.inventory") local moved = I.move_items(pack, silo, "rocket-fuel")
            local again = I.move_items(pack, silo, "rocket-fuel") local input = silo.get_inventory(defines.inventory.crafter_input)
            local trash = silo.get_inventory(defines.inventory.rocket_silo_trash)
            rcon.print(helpers.table_to_json({moved=moved, again=again, input=input.get_item_count("rocket-fuel"), trash=trash and trash.get_item_count() or -1,
              left=pack.get_item_count("rocket-fuel")})) pack.destroy() silo.destroy()"###)
        .await?;
    let v = parsed(&out)?;
    println!("silo filled past its slot: {v}");
    check!(
        "game/silo-trash",
        num(&v["moved"]) > 0. && v["input"] == v["moved"],
        "the slot took what it holds: {v}"
    );
    check_eq!(
        "game/silo-trash",
        v["trash"],
        json!(0),
        "nothing in its trash"
    );
    check!(
        "game/silo-trash",
        num(&v["left"]) + num(&v["input"]) == 150.,
        "the rest stays in the pack: {v}"
    );
    Ok(())
}

/// A walk inside another job (an `insert`) with water all round the engineer: with the teleport setting off the job says it is stuck;
/// with it on it goes on and its result says it was carried over by script. (The chest is out of reach from the shore.) The ground is put back.
async fn stuck_teleport(c: &Ctx<'_>) -> R<()> {
    c.lua(
        r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] local p=s.find_non_colliding_position("rocket-silo",e.position,120,1) storage.stuck={from=e.position,tiles={}} e.teleport(p) local set={} for x=-6,6 do for y=-6,6 do if math.max(math.abs(x),math.abs(y))>=4 then local at={x=math.floor(p.x)+x,y=math.floor(p.y)+y} storage.stuck.tiles[#storage.stuck.tiles+1]={name=s.get_tile(at.x,at.y).name,position=at} set[#set+1]={name="deepwater",position=at} end end end s.set_tiles(set) local c=s.create_entity{name="iron-chest",position=s.find_non_colliding_position("iron-chest",{p.x+22,p.y},8,1),force="player"} storage.stuck.chest=c e.insert{name="coal",count=10} rcon.print(c.position.x..","..c.position.y)"###,
    )
    .await?;
    let at = c
        .lua(r#"local p=storage.stuck.chest.position rcon.print(p.x..","..p.y)"#)
        .await?;
    let (x, y) = at
        .trim()
        .split_once(',')
        .ok_or_else(|| format!("[game/stuck] invalid chest position {at}"))?;
    let args = json!({"x": crate::case::number(x), "y": crate::case::number(y), "item": "coal", "count": 5});
    for on in [false, true] {
        c.lua(&format!(r#"__ai-engineer-nayfall__ settings.global["ai-engineer-teleport-when-stuck"] = {{value = {on}}} rcon.print(1)"#)).await?;
        c.tool("insert", args.clone()).await?;
        let end = c.wait_for(JOB, 60_000).await?;
        check_eq!(
            "game/stuck",
            end["kind"],
            json!(if on { "job_done" } else { "job_failed" }),
            "an insert across water with teleport {on}: {end}"
        );
        let said = if on {
            &end["data"]["result"]["by_script"]
        } else {
            &end["data"]["reason"]
        };
        check_match!(
            "game/stuck",
            text(said),
            if on {
                r"^teleported \d+ tiles when stuck"
            } else {
                r"^Stuck"
            },
            "what it says with teleport {on}: {end}"
        );
    }
    c.lua(r###"local k=storage.stuck game.surfaces[1].set_tiles(k.tiles) k.chest.destroy() game.surfaces[1].find_entities_filtered{type="character"}[1].teleport(k.from) storage.stuck=nil rcon.print(1)"###).await?;
    Ok(())
}

async fn enemies(c: &Ctx<'_>) -> R<()> {
    let case = "game/enemies";
    c.lua(r###"local c=game.surfaces[1].find_entities_filtered{type="character"}[1] storage.test_biter=game.surfaces[1].create_entity{name="small-biter",position={c.position.x+8,c.position.y},force="enemy"}"###).await?;
    let enemies = &c.tool("observe", json!({"radius":16})).await?["enemies"];
    check_eq!(case, enemies["biters"], json!(1), "biter count");
    check!(
        case,
        (6. ..=9.).contains(&num(&enemies["distance"])),
        "distance from the engineer"
    );
    check_match!(case, text(&enemies["threat"]), "^close", "close biter");
    c.lua(r###"local c=game.surfaces[1].find_entities_filtered{type="character"}[1] storage.test_nest=game.surfaces[1].create_entity{name="biter-spawner",position={c.position.x-100,c.position.y},force="enemy"}"###).await?;
    let nest = &c
        .tool("find", json!({"name":"biter-spawner","limit":1}))
        .await?["found"][0];
    refused(
        c,
        case,
        "walk_to",
        json!({"x":num(&nest["position"]["x"])+10.,"y":nest["position"]["y"]}),
        "within reach of an enemy biter-spawner",
    )
    .await?;
    c.lua(r#"storage.test_nest.destroy()"#).await?;
    check_match!(
        case,
        text(&nest["threat"]),
        "^far",
        "find labels enemies, and 100 tiles is far"
    );
    let deadline = Instant::now() + Duration::from_millis(20_000);
    let valid = r#"rcon.print(storage.test_biter.valid)"#;
    while c.lua(valid).await?.trim() == "true" && Instant::now() < deadline {
        sleep(Duration::from_millis(250)).await;
    }
    check_eq!(
        case,
        c.lua(valid).await?.trim(),
        "false",
        "the engineer killed the biter"
    );
    c.tool("mine", json!({"name":"wood","count":200})).await?;
    sleep(Duration::from_millis(1000)).await;
    c.lua(r###"local c=game.surfaces[1].find_entities_filtered{type="character"}[1] storage.test_biter=game.surfaces[1].create_entity{name="small-biter",position={c.position.x+20,c.position.y},force="enemy"} storage.test_biter.disabled_by_script=true"###).await?;
    let fled = c.wait_for(JOB, 30_000).await?;
    check_match!(
        case,
        fled["data"].to_string(),
        "biters came within",
        "mining stops for a biter nearby"
    );
    c.lua(r#"if storage.test_biter.valid then storage.test_biter.destroy() end"#)
        .await?;
    Ok(())
}

/// The app ends a turn on `started` as text and on nothing else, so every tool the catalog marks as able to start a job says it
/// whenever one is running after its call. A new job tool needs a sample here.
/// Run last: it leaves jobs and events behind in the shared world.
pub(super) async fn started_is_said(c: &Ctx<'_>) -> R<()> {
    let case = "game/started";
    // (tool, args, whether it must start a job here: None, either way)
    let samples: &[(&str, Value, Option<bool>)] = &[
        ("walk_to", json!({"x": 40, "y": 40}), Some(true)),
        ("come_to_me", json!({}), None),
        ("follow_me", json!({}), None),
        ("mine", json!({"name": "wood", "count": 50}), Some(true)),
        (
            "place",
            json!({"item": "wooden-chest", "x": 6, "y": 6}),
            None,
        ),
        ("pick_up", json!({"x": 6, "y": 6}), None),
        (
            "insert",
            json!({"x": 6, "y": 6, "item": "coal", "count": 1}),
            None,
        ),
        (
            "take",
            json!({"x": 6, "y": 6, "item": "coal", "count": 1}),
            None,
        ),
        ("give", json!({"item": "coal", "count": 1}), None),
        ("recover_corpse", json!({"forget": true}), Some(false)),
        (
            "steps",
            json!({"steps": [{"action": "walk_to", "x": 40, "y": 40}]}),
            Some(true),
        ),
        ("build_ghosts", json!({}), None),
        ("defense", json!({"action": "arm"}), None),
        (
            "defense",
            json!({"action": "artillery", "mode": "auto"}),
            Some(false),
        ),
        ("fortify", json!({"x": 10, "y": 10}), None),
        ("clear", json!({}), None),
        ("drive", json!({"leave": true}), Some(false)),
        ("blueprint", json!({"action": "list"}), Some(false)),
        ("deconstruct", json!({"action": "clear"}), None),
        ("travel", json!({"to": "nauvis"}), None),
    ];
    for tool in crate::suites::util::expected_catalog()?
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["job"] == true || t["job_actions"].is_array())
    {
        check!(
            case,
            samples.iter().any(|(name, ..)| tool["name"] == *name),
            "no sample call for the job tool {}",
            tool["name"]
        );
    }
    // Healthy and left alone: what earlier cases did to the engineer or left on the map is not what this one is about.
    c.server
        .mod_lua("for _, x in ipairs(game.surfaces[1].find_entities_filtered{force = 'enemy'}) do x.destroy() end local e = storage.engineers[0].entity e.health = e.max_health rcon.print(1)")
        .await?;
    for (name, args, must) in samples {
        c.tool("stop", json!({})).await?;
        let r = c.game.tool(name, args.clone()).await?;
        let said = r.ok && r.result["started"].is_string();
        if let Some(must) = must {
            check_eq!(case, said, *must, "{name} {args}: {} {}", r.result, r.error);
        }
        if r.ok && !said {
            let seen = c.tool("observe", json!({"radius": 8})).await?;
            check!(
                case,
                seen["engineer"].get("job").is_none_or(falsy),
                "{name} {args} left a job running and didn't say `started`: {}",
                r.result
            );
        }
    }
    // Asked again while it runs, the same mine says it is still the job being waited for.
    c.tool("stop", json!({})).await?;
    let args = json!({"name": "wood", "count": 50});
    c.tool("mine", args.clone()).await?;
    let again = c.tool("mine", args).await?;
    check!(
        case,
        again["already_running"] == true && again["started"].is_string(),
        "{again}"
    );
    c.tool("stop", json!({})).await?;
    Ok(())
}
