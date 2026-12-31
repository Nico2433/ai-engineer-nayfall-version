//! Refueling trips beside an order under way (from `suites/audit.rs`).
use super::{HEAD, wanted};
use crate::server::Server;
use crate::suites::util::modl;
use crate::{R, check};

/// An order whose walk is longer than a refueling trip's wait, with furnaces that run low again every time it goes on: it
/// arrives, set aside a few times at most (it was set aside every 300 ticks for ever).
pub(super) async fn cases(server: &Server, game: &crate::game::Game) -> R<()> {
    if !wanted("refuel") {
        return Ok(());
    }
    modl(
        server,
        &format!(
            "{HEAD}storage.keep_busy, rec.built = {{}}, {{}} storage.t_low = {{}} \
             for i = 1, 2 do local m = put('stone-furnace', -55, i * 3 + 6) rec.built[m.unit_number] = m storage.t_low[i] = m end \
             put('wooden-chest', 55, 0) e.teleport({{-55, 0}}) e.clear_items_inside() e.insert{{name = 'coal', count = 200}} \
             e.insert{{name = 'iron-ore', count = 5}} storage.t_asides = 0 \
             for x = -52, -49 do for y = -6, -3 do put('iron-ore', x, y).amount = 500 end end storage.sources_seen = nil rcon.print(1)"
        ),
    )
    .await?;
    let sent = game
        .tool(
            "insert",
            serde_json::json!({"x": 55, "y": 0, "item": "iron-plate", "count": 5}),
        )
        .await?;
    check!("audit", sent.ok, "refuel: {}", sent.error);
    // (The furnaces run low again whenever the order itself is the job.)
    let asides = server
        .until_every("the far order done", 150.0, std::time::Duration::from_millis(500), async || {
            let out = modl(
                server,
                &format!(
                    "{HEAD}local j = rec.held_order or rec.job \
                     if j and not j.auto then storage.t_asides = math.max(storage.t_asides, j.set_aside or 0) end \
                     if rec.job and not rec.job.auto and not rec.held_order then for _, m in ipairs(storage.t_low) do \
                     local fi = m.get_fuel_inventory() fi.clear() fi.insert{{name = 'coal', count = 1}} end end \
                     rcon.print(s.find_entities_filtered{{name = 'wooden-chest', position = {{55.5, 0.5}}}}[1].get_item_count('iron-plate') == 5 and storage.t_asides or -1)"
                ),
            )
            .await?;
            let n = out.trim().parse::<i64>().unwrap_or(-1);
            Ok((n >= 0).then_some(n))
        })
        .await?;
    check!(
        "audit",
        (1..=4).contains(&asides),
        "refuel: set aside {asides} times"
    );
    println!("ok refuel (set aside {asides} times)");

    // `insert all` waits on nothing: with the same hungry furnaces and fuel in a chest near, no trip fetches anything.
    modl(
        server,
        &format!(
            "{HEAD}e.teleport({{-55, 0}}) e.clear_items_inside() e.insert{{name = 'coal', count = 40}} e.insert{{name = 'wood', count = 40}} \
             storage.t_fuel = put('wooden-chest', -55, -10) storage.t_fuel.insert{{name = 'coal', count = 100}} \
             for _, m in ipairs(storage.t_low) do local fi = m.get_fuel_inventory() fi.clear() fi.insert{{name = 'coal', count = 1}} end \
             storage.t_set_aside = false rcon.print(1)"
        ),
    )
    .await?;
    let sent = game
        .tool("insert", serde_json::json!({"x": 55, "y": 0, "all": true}))
        .await?;
    check!("audit", sent.ok, "refuel all: {}", sent.result);
    let left = server
        .until_every("everything put away", 150.0, std::time::Duration::from_millis(500), async || {
            let out = modl(
                server,
                &format!(
                    "{HEAD}storage.t_set_aside = storage.t_set_aside or rec.held_order ~= nil \
                     if rec.job or rec.held_order then rcon.print('') else rcon.print(e.get_main_inventory().get_item_count() .. ' ' \
                     .. storage.t_fuel.get_item_count('coal') .. ' ' .. tostring(storage.t_set_aside)) end"
                ),
            )
            .await?;
            let out = out.trim().to_string();
            Ok((!out.is_empty()).then_some(out))
        })
        .await?;
    check!(
        "audit",
        left == "0 100 false",
        "refuel all: pack, fuel chest, set aside: {left}"
    );
    println!("ok refuel insert all");
    Ok(())
}
