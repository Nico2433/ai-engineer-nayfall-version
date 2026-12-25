//! The standing "keep the labs / furnaces fed" order (memory's order with `keep`, auto/autopilot_keep.lua), autopilot off: two labs, a
//! furnace and a burner drill of the force round a point, and a given chest of packs and coal. Given the order it fills them, and fills
//! them again each time they run dry; the chat's `stop` holds it until the next request; with no packs left it tells the owner; a
//! revoked order feeds nothing.
use super::util::{flat, modj, modl, space_age, tick, wait_ticks};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const T: &str = "keep-fed";
/// Long enough for several looks (300 ticks apart) and the walk; a fill takes less than half of it.
const WINDOW: i64 = 2400;

pub async fn run() -> R<()> {
    let o = StartOptions {
        space_age: space_age(),
        ..StartOptions::port(ports::KEEP_FED)
    };
    with_server(T, o, body).await
}

const BASE: &str = "local s, f = game.surfaces[1], game.forces.player local rec = storage.engineers[0] local e = rec.entity \
    e.teleport({0, 0}) e.clear_items_inside() \
    for _, n in ipairs({'electronics', 'automation-science-pack', 'automation', 'logistics'}) do f.technologies[n].researched = true end \
    f.research_queue = {'logistic-science-pack'} \
    local function put(name, x, y) return s.create_entity{name = name, position = {x, y}, force = f} end \
    storage.labs = {put('lab', 10.5, 0.5), put('lab', 10.5, 5.5)} \
    s.create_entity{name = 'iron-ore', position = {-10.5, 5.5}, amount = 5000} \
    storage.burners = {put('stone-furnace', -10, 0), put('burner-mining-drill', -10, 5)} \
    local c = put('steel-chest', 0.5, -6.5) c.insert{name = 'automation-science-pack', count = 1000} c.insert{name = 'coal', count = 400} \
    storage.stock = c rcon.print(#storage.labs + #storage.burners)";

/// The packs in each lab, the fuel in each burner, the order's note and the last line told to the owner.
const LOOK: &str = "local o = {packs = {}, fuel = {}} \
    for i, l in ipairs(storage.labs) do o.packs[i] = l.get_inventory(defines.inventory.lab_input).get_item_count('automation-science-pack') end \
    for i, b in ipairs(storage.burners) do o.fuel[i] = b.get_fuel_inventory().get_item_count('coal') end \
    local rec = storage.engineers[0] for _, x in ipairs(rec.memory and rec.memory.entries or {}) do if x.keep then o.missing = x.keep.missing end end \
    local log = (storage.chat_log or {})[0] or {} for _, l in ipairs(log) do if (l.text or ''):find('keep the machines fed') then o.told = l.text end end \
    rcon.print(helpers.table_to_json(o))";

const STARVE: &str = "for _, l in ipairs(storage.labs) do l.get_inventory(defines.inventory.lab_input).clear() end \
    for _, b in ipairs(storage.burners) do b.get_fuel_inventory().clear() end rcon.print(1)";

fn fed(v: &Value) -> bool {
    let all = |k: &str, least: i64| {
        v[k].as_array().is_some_and(|a| {
            a.len() == 2 && a.iter().all(|n| n.as_i64().is_some_and(|n| n >= least))
        })
    };
    all("packs", 40) && all("fuel", 1)
}

fn starved(v: &Value) -> bool {
    v["packs"] == json!([0, 0]) && v["fuel"] == json!([0, 0])
}

/// Looks until `done` or the window of game ticks has passed; the last look.
async fn until(server: &Server, done: impl Fn(&Value) -> bool) -> R<Value> {
    let from = tick(server).await?;
    loop {
        let v = modj(server, LOOK).await?;
        if done(&v) || tick(server).await? >= from + WINDOW {
            return Ok(v);
        }
        wait_ticks(server, 60).await?;
    }
}

async fn starve(server: &Server) -> R<()> {
    check_eq!(T, modl(server, STARVE).await?.trim(), "1", "starved");
    Ok(())
}

async fn say(server: &Server, text: &str) -> R<()> {
    let r = server
        .raw("keep-app", "test_say", json!({"as": 0, "text": text}))
        .await?;
    check!(T, r["ok"] == true, "chat '{text}': {r}");
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    check_eq!(T, server.lua(&flat(60, true)).await?.trim(), "ok", "ground");
    let game = server.game("keep-app");
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let owner = server
        .raw(
            "keep-app",
            "test_player",
            json!({"index": 0, "name": "Owner"}),
        )
        .await?;
    check!(T, owner["ok"] == true, "register the owner: {owner}");
    check_eq!(T, modl(server, BASE).await?.trim(), "4", "the machines");
    server.lua("game.speed=10").await?;
    let r = game
        .tool(
            "memory",
            json!({"action": "chest", "x": 0.5, "y": -6.5, "role": "storage"}),
        )
        .await?;
    check!(T, r.ok, "the chest is given: {}", r.error);

    // Nothing is fed before the order.
    wait_ticks(server, 600).await?;
    let v = modj(server, LOOK).await?;
    check!(T, starved(&v), "no order, nothing fed: {v}");
    let order = game
        .tool(
            "memory",
            json!({"action": "order", "keep": "both", "x": 0, "y": 0, "radius": 30}),
        )
        .await?;
    check!(
        T,
        order.ok
            && order.result["remembered"]
                .as_str()
                .is_some_and(|t| t.starts_with("keep the labs and burners fed within 30 tiles")),
        "the order: {} {}",
        order.result,
        order.error
    );
    let v = until(server, fed).await?;
    check!(T, fed(&v), "labs and burners filled: {v}");

    // It stands: run dry again, filled again.
    starve(server).await?;
    let v = until(server, fed).await?;
    check!(T, fed(&v), "filled again: {v}");

    // The chat's stop holds it; the next request lets it go on.
    say(server, "stop").await?;
    starve(server).await?;
    wait_ticks(server, WINDOW).await?;
    let v = modj(server, LOOK).await?;
    check!(T, starved(&v), "held by stop: {v}");
    say(server, "carry on").await?;
    let v = until(server, fed).await?;
    check!(T, fed(&v), "fed again after the next request: {v}");

    // No packs anywhere: the burners are still fed, and the owner is told what is missing.
    let gone = modl(server, "storage.stock.remove_item{name = 'automation-science-pack', count = 100000} storage.engineers[0].entity.remove_item{name = 'automation-science-pack', count = 100000} rcon.print(storage.stock.get_item_count('automation-science-pack'))").await?;
    check_eq!(T, gone.trim(), "0", "the packs are gone");
    starve(server).await?;
    let v = until(server, |v| {
        v["told"].is_string() && v["fuel"] != json!([0, 0])
    })
    .await?;
    check!(
        T,
        v["told"]
            .as_str()
            .is_some_and(|t| t.contains("no automation-science-pack left"))
            && v["packs"] == json!([0, 0])
            && v["fuel"]
                .as_array()
                .is_some_and(|a| a.iter().all(|n| *n != json!(0))),
        "said what is missing, and the burners are still fed: {v}"
    );
    check_eq!(
        T,
        modl(
            server,
            "rcon.print(storage.stock.insert{name = 'automation-science-pack', count = 500})"
        )
        .await?
        .trim(),
        "500",
        "packs again"
    );
    let v = until(server, |v| fed(v) && v["missing"].is_null()).await?;
    check!(
        T,
        fed(&v) && v["missing"].is_null(),
        "fed again, and nothing is missing any more: {v}"
    );

    // A burner that takes neither coal nor anything makeable here yet (a biochamber, nutrients): what is in the pack goes in.
    if space_age() {
        let put = "local s, rec = game.surfaces[1], storage.engineers[0] \
            storage.bio = s.create_entity{name = 'biochamber', position = {-5, -5}, force = rec.entity.force} \
            rec.entity.insert{name = 'nutrients', count = 50} rcon.print(storage.bio and 1 or 0)";
        check_eq!(T, modl(server, put).await?.trim(), "1", "a biochamber");
        let from = tick(server).await?;
        let fuel = "rcon.print(storage.bio.get_fuel_inventory().get_item_count('nutrients'))";
        while modl(server, fuel).await?.trim() == "0" {
            check!(
                T,
                tick(server).await? < from + WINDOW,
                "the biochamber gets the nutrients held"
            );
            wait_ticks(server, 60).await?;
        }
    }

    // Revoked: it feeds nothing.
    let r = game
        .tool(
            "memory",
            json!({"action": "forget", "id": order.result["id"]}),
        )
        .await?;
    check!(T, r.ok, "revoked: {}", r.error);
    // (A trip it already started may still be walking.)
    wait_ticks(server, 600).await?;
    starve(server).await?;
    wait_ticks(server, WINDOW).await?;
    let v = modj(server, LOOK).await?;
    check!(T, starved(&v), "the revoked order feeds nothing: {v}");
    println!("KEEP FED TEST PASSED");
    Ok(())
}
