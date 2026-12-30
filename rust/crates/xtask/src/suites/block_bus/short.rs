//! A block's machine by what can be had: without steel it is the tier below and says so, steel in a chest keeps the better one,
//! and steel gone after planning is waited for by name.
use super::super::block_build::{goal, remember, wait};
use super::super::util::modj;
use super::state::stage;
use super::{CASES, T, later, mark};
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};

/// Assembling machine 2 researched, and no iron ore near to smelt steel from: the only steel is what a chest given to the engineer
/// holds (`steel` plates), with the plates everything else is made of beside it.
async fn steel(server: &Server, steel: u32) -> R<()> {
    modj(server, &format!("local f = game.forces.player for _, n in ipairs({{'steel-processing', 'automation-2'}}) do f.technologies[n].researched = true end \
        local rec = storage.engineers[storage.who] local c = game.surfaces[1].create_entity{{name = 'steel-chest', position = {{-8.5, 30.5}}, force = f}} \
        for name, n in pairs({{['iron-plate'] = 1500, ['copper-plate'] = 800, ['steel-plate'] = {steel}}}) do if n > 0 then c.insert{{name = name, count = n}} end end \
        storage.chest = c mod('memory').designate(rec, c, 'storage') rcon.print('{{}}')")).await?;
    Ok(())
}

/// Lua: the steel and the machines gone from the chest and the pack, and no craft of them left under way.
const STRIP: &str = "local e = storage.engineers[storage.who].entity while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = 1000} end \
        for _, inv in ipairs({storage.chest.get_inventory(defines.inventory.chest), e.get_main_inventory()}) do \
        for _, n in ipairs({'steel-plate', 'assembling-machine-2'}) do local k = inv.get_item_count(n) if k > 0 then inv.remove{name = n, count = k} end end end rcon.print('{}')";

async fn ask(server: &Server) -> R<Value> {
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    Ok(added["id"].clone())
}

/// The machines of the planned block, by name, and what the goal says of it.
async fn machines(server: &Server, id: &Value) -> R<(Value, String)> {
    wait(server, "the block planned", |s| !s["all"].is_null()).await?;
    let got = modj(server, "local b = mod('block_build').get(storage.block) local n = {} for _, t in ipairs(b.todo) do if t.recipe then n[t.name] = true end end \
        rcon.print(helpers.table_to_json(n))").await?;
    let said = goal(server, json!({"action": "status", "id": id})).await?;
    Ok((got, said.to_string()))
}

/// The goal's status once it is `want`.
async fn status(server: &Server, id: &Value, what: &str, want: &str) -> R<Value> {
    server
        .until(what, 420.0, async || {
            let v = goal(server, json!({"action": "status", "id": id})).await?;
            Ok((v["status"] == json!(want)).then_some(v))
        })
        .await
}

pub(super) async fn none(server: &Server) -> R<()> {
    stage(server).await?;
    steel(server, 0).await?;
    let id = ask(server).await?;
    let (got, said) = machines(server, &id).await?;
    check!(
        T,
        got == json!({"assembling-machine-1": true}),
        "without steel the block is planned with the tier that will stand: {got}"
    );
    check!(
        T,
        said.contains("With assembling-machine-1: there is no steel-plate"),
        "the goal says why: {said}"
    );
    // (The tier's note is a whole sentence and more follows it: one full stop between the two.)
    check!(
        T,
        said.contains("copper-plate") && !said.contains(".. "),
        "one full stop between sentences: {said}"
    );
    Ok(())
}

pub(super) async fn stocked(server: &Server) -> R<()> {
    stage(server).await?;
    steel(server, 500).await?;
    let id = ask(server).await?;
    let (got, said) = machines(server, &id).await?;
    check!(
        T,
        got == json!({"assembling-machine-2": true}) && !said.contains("there is no"),
        "steel in a chest keeps the better machine: {got} {said}"
    );
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    Ok(())
}

pub(super) async fn runs_out(server: &Server) -> R<()> {
    run_out(server, false).await
}

async fn run_out(server: &Server, bill_silent: bool) -> R<()> {
    stage(server).await?;
    steel(server, 500).await?;
    let id = ask(server).await?;
    machines(server, &id).await?;
    if bill_silent {
        modj(
            server,
            "mod('jobs').bill_lacks = function() return nil end rcon.print('{}')",
        )
        .await?;
    }
    modj(server, STRIP).await?;
    let said = status(server, &id, "it to stop for the steel", "BLOCKED").await?;
    println!("  {}", said["reason"]);
    check!(
        T,
        said["reason"]
            .as_str()
            .is_some_and(|r| r.starts_with("NO_MATERIAL")
                && r.contains("assembling-machine-2")
                && r.contains("steel-plate")),
        "what is missing is named: {said}"
    );
    later(server, 1800).await?;
    modj(
        server,
        "storage.chest.insert{name = 'steel-plate', count = 500} rcon.print('{}')",
    )
    .await?;
    status(server, &id, "it to go on by itself", "ACTIVE").await?;
    wait(server, "it to go on by itself and finish", |s| {
        s["phase"] == json!("done")
    })
    .await?;
    Ok(())
}

/// Steel as some overhauls have it, two things in: a furnace line could make it, the engineer by hand can't.
pub(super) fn two_in() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"steel-two-in-fixture","version":"0.0.1","title":"steel takes two","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"table.insert(data.raw.recipe["steel-plate"].ingredients, {type = "item", name = "coal", amount = 1})"#;
    (
        "steel-two-in-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data-final-fixes.lua".to_string(), data.to_string()),
        ],
    )
}

/// The force's production on, iron ore near, and a chest of steel nothing fills any more: no source, and nothing else is.
pub(super) async fn unfed(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, "local f = game.forces.player for _, n in ipairs({'steel-processing', 'automation-2'}) do f.technologies[n].researched = true end \
        settings.global['ai-engineer-use-force-production'] = {value = true} storage.engineers[storage.who].adopted = true \
        game.surfaces[1].create_entity{name = 'iron-ore', position = {-30.5, 30.5}, amount = 1000} \
        game.surfaces[1].create_entity{name = 'coal', position = {-33.5, 30.5}, amount = 1000} \
        game.surfaces[1].create_entity{name = 'copper-ore', position = {-36.5, 30.5}, amount = 1000} \
        local c = game.surfaces[1].create_entity{name = 'steel-chest', position = {-8.5, 30.5}, force = f} c.insert{name = 'steel-plate', count = 500} rcon.print('{}')").await?;
    let id = ask(server).await?;
    let (got, said) = machines(server, &id).await?;
    check!(
        T,
        got == json!({"assembling-machine-1": true}) && said.contains("there is no steel-plate"),
        "a chest nothing fills is no source, and a furnace line that could be built is no steel: {got} {said}"
    );
    Ok(())
}

/// Should the bill and the getting ever differ again (the bill is made to say nothing here), the block says what the
/// getting said, and goes on once that can be had.
pub(super) async fn getting_says(server: &Server) -> R<()> {
    run_out(server, true).await
}

/// Steel gone, iron plates enough to smelt it from: the engineer smelts it, and the block doesn't give up meanwhile.
pub(super) async fn smelted(server: &Server) -> R<()> {
    stage(server).await?;
    steel(server, 500).await?;
    let id = ask(server).await?;
    machines(server, &id).await?;
    modj(server, STRIP).await?;
    wait(server, "only the machines left", |s| {
        s["phase"] == json!("build") && s["ghosts"].as_i64().is_some_and(|n| n <= 20)
    })
    .await?;
    // (Its tries spent, while the steel is still being smelted.)
    modj(server, "local b = mod('block_build').get(storage.block) b.tries, b.tried, b.left_at = 99, nil, 0 rcon.print('{}')").await?;
    wait(server, "it to smelt the steel and finish", |s| {
        s["phase"] == json!("done")
    })
    .await?;
    Ok(())
}

/// Iron for the gears and circuits and a few plates over: no steel is smelted out of those.
pub(super) async fn few_plates(server: &Server) -> R<()> {
    stage(server).await?;
    steel(server, 0).await?;
    modj(server, "storage.chest.get_inventory(defines.inventory.chest).clear() local e = storage.engineers[storage.who].entity e.insert{name = 'iron-plate', count = 16} e.insert{name = 'copper-plate', count = 20} rcon.print('{}')").await?;
    let id = ask(server).await?;
    let (got, said) = machines(server, &id).await?;
    check!(
        T,
        got == json!({"assembling-machine-1": true}),
        "a few plates aren't the steel of them: {got} {said}"
    );
    Ok(())
}
