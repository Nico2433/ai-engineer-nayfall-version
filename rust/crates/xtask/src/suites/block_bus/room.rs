//! Room beside a bus: a side walled off, and the engineer's own plant room kept out of.
use super::super::block_build::{ITEMS, goal, remember};
use super::super::util::modj;
use super::{APP, CASES, T, later, mark, world};
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};

/// Waits for the site search of goal `id` to end: the block's state and the goal's.
pub(super) async fn sited(server: &Server, id: &Value) -> R<Value> {
    remember(server, id).await?;
    server
        .until("the site, or the refusal", 300.0, async || {
            let v = modj(server, "local b = mod('block_build').get(storage.block) local g = mod('goals').get(storage.who, storage.goal) \
                rcon.print(helpers.table_to_json({side = b.site and b.site.side, status = g.status, reason = g.reason}))").await?;
            Ok((!v["side"].is_null() || v["status"] != json!("ACTIVE")).then_some(v))
        })
        .await
}

/// Lua: the block's search run twice over, the second time with its first tick's budget spent by another.
const SPENT: &str = "local util = mod('util') local bs = mod('block_site') local b = mod('block_build').get(storage.block) \
    local rec = storage.engineers[storage.who] local t = game.tick + 100000 \
    local function run(s) local n = 0 repeat n = n + 1 t = t + 1 until bs.step(s, rec, t) or n > 2000 \
      return {n = n, x0 = s.site and s.site.x0, side = s.site and s.site.side, refusal = s.refusal and mod('words.init').say(s.refusal)} end \
    local free, held = bs.start(b.bus, b.block, b.names, b.mark), bs.start(b.bus, b.block, b.names, b.mark) \
    local a = run(free) t = t + 1 util.take(1000, t) \
    local waited = bs.step(held, rec, t) == false and held.k == 1 and held.s == 1 and not held.trying \
    rcon.print(helpers.table_to_json({waited = waited, free = a, held = run(held)}))";

/// South of the bus walled off: a mark there is refused saying there is room north; a mark on the bus goes north.
pub(super) async fn walled(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    modj(server, "for x = -60, 90 do game.surfaces[1].create_entity{name = 'stone-wall', position = {x + 0.5, 12.5}, force = game.forces.player} end rcon.print('{}')").await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, -24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    let told = sited(server, &added["id"]).await?;
    println!("  marked south: {}", told["reason"]);
    let why = told["reason"].as_str().unwrap_or("");
    check!(
        T,
        told["status"] == json!("BLOCKED")
            && why.contains("south of the bus (the side you marked)")
            && why.contains("There is room north of the bus"),
        "the marked side is kept: {told}"
    );
    goal(server, json!({"action": "cancel", "id": added["id"]})).await?;
    let added = goal(server, json!({"item": case.goal, "x": 0.5, "y": 0.5})).await?;
    let got = sited(server, &added["id"]).await?;
    println!("  marked on the bus: {got}");
    check!(
        T,
        got["side"] == json!(-1),
        "with no side asked, the side with room: {got}"
    );
    let spent = modj(server, SPENT).await?;
    println!("  a tick another has spent: {spent}");
    check!(
        T,
        spent["waited"] == json!(true) && spent["free"] == spent["held"],
        "with the tick's budget spent the search waits, then ends the same: {spent}"
    );
    Ok(())
}

/// The only free ground beside the bus on the marked side is the room the engineer's own steam plant grows into: no block
/// goes there, and it says where there is room.
pub(super) async fn plant_room(server: &Server) -> R<()> {
    let case = &CASES[0];
    server.lua("rcon.print(1)").await?;
    modj(server, &world(case)).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, -24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await?;
    // (All of the south side, as far as the search goes.)
    modj(server, "local s = mod('autopilot_core').state(storage.engineers[storage.who]) \
        s.plant = {surface = 'nauvis', room = {left_top = {x = -90, y = 4}, right_bottom = {x = 99, y = 60}}} rcon.print('{}')").await?;
    let (x, y) = mark(case);
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    let told = sited(server, &added["id"]).await?;
    println!("  marked on the plant's room: {told}");
    let why = told["reason"].as_str().unwrap_or("");
    check!(
        T,
        told["status"] == json!("BLOCKED")
            && why.contains("ground another plan or goal holds")
            && why.contains("There is room north of the bus"),
        "the plant's room is kept: {told}"
    );
    // The bus taken for one the engineer planned itself (the ground it holds reaches from 4 tiles above its first line
    // to 37 below): the block hangs beside it all the same.
    goal(server, json!({"action": "cancel", "id": added["id"]})).await?;
    modj(server, "local s = mod('autopilot_core').state(storage.engineers[storage.who]) s.plant = nil \
        s.ore_plan = {surface = 'nauvis', frame = {m = mod('frame').make(1), x0 = -30, y0 = 0, X = 20}} rcon.print('{}')").await?;
    let added = goal(server, json!({"item": case.goal, "x": x, "y": y})).await?;
    let got = sited(server, &added["id"]).await?;
    println!("  beside its own planned bus: {got}");
    check!(
        T,
        got["side"] == json!(1),
        "its own bus's ground isn't kept from the block: {got}"
    );
    Ok(())
}
