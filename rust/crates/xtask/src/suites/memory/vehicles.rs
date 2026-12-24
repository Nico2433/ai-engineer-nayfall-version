//! `drive` with the name of a vehicle it remembers takes that very one: the name alone gets in, an empty one is fuelled from the chests first.
use super::{Game, Server, lua, memory, until};
use crate::R;
use crate::check;
use serde_json::json;

pub(super) async fn by_name(server: &Server, app: &Game) -> R<()> {
    // The one it was given stands farther off than another of its kind.
    lua(server, concat!(
        "local e = rec.entity if e.vehicle then e.vehicle.set_driver(nil) end e.teleport({0, -20}) ",
        "for _, name in ipairs({'coal', 'wood'}) do local n = e.get_item_count(name) if n > 0 then e.remove_item{name = name, count = n} end end ",
        "s.create_entity{name = 'tank', position = {-8, -20}, force = e.force} s.create_entity{name = 'tank', position = {16, -20}, force = e.force}.insert{name = 'coal', count = 5} rcon.print('ok')",
    ))
    .await?;
    memory(
        app,
        json!({"action": "vehicle", "x": 16, "y": -20, "name": "tank"}),
    )
    .await?;
    let case = "memory/drive-in";
    let r = app.tool("drive", json!({"vehicle": "tank"})).await?;
    check!(case, r.ok, "the name and no place: {}", r.error);
    until(
        server,
        "the engineer to sit in its tank",
        "rec.entity.vehicle and rec.entity.vehicle == M.vehicle(rec, 'tank').entity and not rec.job",
    )
    .await?;
    let r = app.tool("drive", json!({"leave": true})).await?;
    check!(case, r.ok, "out again: {}", r.error);

    // Nothing to burn in it nor in the pack, coal in the owner's chest.
    let case = "memory/drive-fuel";
    lua(
        server,
        "local tank = M.vehicle(rec, 'tank').entity tank.clear_items_inside() tank.burner.currently_burning = nil M.chest(rec, 'storage').insert{name = 'coal', count = 50} rcon.print('ok')",
    )
    .await?;
    let r = app
        .tool("drive", json!({"vehicle": "tank", "x": 40, "y": -20}))
        .await?;
    check!(case, r.ok, "to a place: {}", r.error);
    let there = until(
        server,
        "the empty tank to be fuelled and arrive",
        "not rec.job and mod('geometry').distance(M.vehicle(rec, 'tank').entity.position, {x = 40, y = -20}) < 6",
    )
    .await;
    let last = lua(server, "local v = M.vehicle(rec, 'tank') local j = rec.job rcon.print(serpent.line({now = game.tick, last = rec.last_end, tank = v and v.entity.position, me = rec.entity.position, job = j and {j.kind, j.stage, j.describe}, coal = rec.entity.get_item_count('coal'), fuel = v and v.entity.get_fuel_inventory().get_contents()}, {maxlevel = 4}))").await?;
    check!(case, there.is_ok(), "it didn't get there: {last}");
    lua(server, "for _, v in ipairs(s.find_entities_filtered{name = 'tank'}) do v.destroy() end rec.entity.insert{name = 'coal', count = 40} rcon.print('ok')").await?;
    until(
        server,
        "the tank to be forgotten",
        "M.vehicle(rec, 'tank') == nil",
    )
    .await
}
