//! order/directed: `/ai supply [gps]` points a pending insert at a chest, for its owner or a guest let in, and nobody else. Plates
//! stand in a given chest close by, which the engineer would use by itself, and in a plain chest further off.
use super::super::util::{flat, modj, modl, wait_ticks};
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const CASE: &str = "order/directed";
const OWNER: i64 = 0;
const GUEST: i64 = 78;
const STRANGER: i64 = 77;

const BASE: &str = "local s, f = game.surfaces[1], game.forces.player local rec = storage.engineers[0] rec.entity.teleport({0, 0}) rec.entity.clear_items_inside() \
    local function chest(x, y, n) local c = s.create_entity{name = 'iron-chest', position = {x, y}, force = f} if n then c.insert{name = 'iron-plate', count = n} end return c end \
    storage.near, storage.far, storage.to = chest(4.5, 0.5, 50), chest(14.5, 14.5, 50), chest(-6.5, 0.5) storage.plain = chest(4.5, -10.5, 60) \
    mod('tools').run(0, 'memory', {action = 'chest', x = 4.5, y = 0.5, role = 'storage'}) \
    storage.grants = storage.grants or {} storage.grants[0] = {[78] = true} rcon.print('ok')";

/// Stand-in players (a headless server has none; `test_player`): the mod asks again, at the chest, whether whoever pointed at it
/// may still talk to the engineer. The owner asks for 20 plates into the far-left chest and, in the same tick (before any are
/// taken), `who` says `supply` on the far chest: what they were told. `then` runs after that, in the same tick still.
async fn said(server: &Server, who: i64, then: &str) -> R<Value> {
    modj(
        server,
        &format!(
            "mod('tools').run(0, 'insert', {{x = -6.5, y = 0.5, item = 'iron-plate', count = 20}}) \
             local said = mod('bridge_app').ops.test_say({{as = {who}, window = 0, text = 'supply [gps=14.5,14.5]'}}) {then} \
             rcon.print(helpers.table_to_json(said))"
        ),
    )
    .await
}

const PLATES: &str = "rcon.print(helpers.table_to_json({to = storage.to.get_item_count('iron-plate'), far = storage.far.get_item_count('iron-plate'), near = storage.near.get_item_count('iron-plate'), pack = storage.engineers[0].entity.get_item_count('iron-plate')}))";
/// What the pack holds goes back to the near chest: the next order starts with none.
const PUT_BACK: &str = "local e = storage.engineers[0].entity local n = e.remove_item{name = 'iron-plate', count = 1000} if n > 0 then storage.near.insert{name = 'iron-plate', count = n} end rcon.print(n)";

async fn delivered(server: &Server, n: i64) -> R<Value> {
    let mut v = modj(server, PLATES).await?;
    for _ in 0..60 {
        if v["to"].as_i64() >= Some(n) {
            break;
        }
        wait_ticks(server, 60).await?;
        v = modj(server, PLATES).await?;
    }
    Ok(v)
}

pub(super) async fn directed(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    check_eq!(
        CASE,
        server.lua(&flat(48, true)).await?.trim(),
        "ok",
        "ground"
    );
    let game = server.game("test-app");
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    check_eq!(CASE, modl(server, BASE).await?.trim(), "ok", "base");
    for (index, name) in [(OWNER, "Owner"), (GUEST, "Guest"), (STRANGER, "Stranger")] {
        let r = server
            .raw(
                "test-app",
                "test_player",
                json!({"index": index, "name": name, "x": 0, "y": 0}),
            )
            .await?;
        check!(CASE, r["ok"] == true, "{name}: {r}");
    }
    server.lua("game.speed=8").await?;

    // A player let in by nobody: refused, and the order takes from the chest it would have used.
    let v = said(server, STRANGER, "").await?;
    check!(
        CASE,
        v.to_string().contains("stale-window"),
        "a stranger directs nothing: {v}"
    );
    // (The order's 20 are all put in. The five more are the engineer's own raw stock, in its pack: at a chest it was given to store in
    // it fills up, out of half of what lies there. A chest it was not given, only pointed at, gives what the order needs and no more: below, by `supply` and by a ping.)
    let v = delivered(server, 20).await?;
    check_eq!(
        CASE,
        v,
        json!({"to": 20, "far": 50, "near": 25, "pack": 5}),
        "undirected: {v}"
    );
    check_eq!(CASE, modl(server, PUT_BACK).await?.trim(), "5", "put back");
    for (who, to, far) in [(GUEST, 40, 30), (OWNER, 60, 10)] {
        let v = said(server, who, "").await?;
        check!(
            CASE,
            v.to_string().contains("One pickup of iron-plate"),
            "{who} points at the far chest: {v}"
        );
        let v = delivered(server, to).await?;
        check_eq!(
            CASE,
            v,
            json!({"to": to, "far": far, "near": 30, "pack": 0}),
            "{who}'s: {v}"
        );
    }
    // A guest no longer let in between pointing and taking: the pickup is off, the order takes from where it would have.
    let v = said(server, GUEST, "storage.grants[0] = {}").await?;
    check!(
        CASE,
        v.to_string().contains("One pickup of iron-plate"),
        "pointed while still let in: {v}"
    );
    let v = delivered(server, 80).await?;
    check_eq!(
        CASE,
        v,
        json!({"to": 80, "far": 10, "near": 10, "pack": 0}),
        "revoked guest's: {v}"
    );
    pinged(server).await
}

/// Pings the chest `at` (the others empty) and runs `order`: what is left in that chest and in the pack once the order is over.
async fn ping(server: &Server, at: &str, order: &str) -> R<Value> {
    let start = format!(
        "local rec, c = storage.engineers[0], storage.{at} for _, x in ipairs({{storage.near, storage.far, storage.plain, storage.to}}) do x.clear_items_inside() end \
         rec.entity.clear_items_inside() c.insert{{name = 'iron-plate', count = 60}} rec.given_view = nil \
         storage.request_points = storage.request_points or {{}} storage.request_points[0] = {{{{x = c.position.x, y = c.position.y, surface = c.surface.name, tick = game.tick, by = 'message', index = 0}}}} \
         local ok, why = pcall(mod('tools').run, 0, {order}) rcon.print(ok and 'ok' or type(why) == 'table' and why.message or tostring(why))"
    );
    check_eq!(CASE, modl(server, &start).await?.trim(), "ok", "{order}");
    let look = format!(
        "local rec = storage.engineers[0] rcon.print(helpers.table_to_json({{busy = rec.job ~= nil, left = storage.{at}.get_item_count('iron-plate'), pack = rec.entity.get_item_count('iron-plate')}}))"
    );
    let mut v = modj(server, &look).await?;
    for _ in 0..60 {
        if v["busy"] == false {
            break;
        }
        wait_ticks(server, 60).await?;
        v = modj(server, &look).await?;
    }
    Ok(v)
}

/// A ping is leave for that request: the plain chest gives the eight asked for. The one given to store in fills the pack up, pinged or not.
async fn pinged(server: &Server) -> R<()> {
    // (Given to another engineer of the same owner: a headless server has no player to hand things to.)
    server
        .game("test-app")
        .test_engineer(0, 7, Some("Second"), Some((-3.5, 4.5)))
        .await?;
    let insert = "'insert', {x = -6.5, y = 0.5, item = 'iron-plate', count = 8}";
    let give = "'give', {item = 'iron-plate', count = 8, engineer = 'Second'}";
    let mut wrong = vec![];
    for (at, order, left, pack) in [
        ("plain", insert, 52, 0),
        ("plain", give, 52, 0),
        ("near", insert, 30, 22),
        ("near", give, 30, 22),
    ] {
        let v = ping(server, at, order).await?;
        if v != json!({"busy": false, "left": left, "pack": pack}) {
            wrong.push(format!(
                "{order} out of the {at} chest: {v}, not {left} left and {pack} in the pack"
            ));
        }
    }
    check!(CASE, wrong.is_empty(), "pinged: {wrong:#?}");
    Ok(())
}
