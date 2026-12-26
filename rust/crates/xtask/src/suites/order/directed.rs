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
    storage.near, storage.far, storage.to = chest(4.5, 0.5, 50), chest(14.5, 14.5, 50), chest(-6.5, 0.5) \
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
    // it fills up, out of half of what lies there. A chest only pointed at, below, gives what the order needs and no more.)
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
    Ok(())
}
