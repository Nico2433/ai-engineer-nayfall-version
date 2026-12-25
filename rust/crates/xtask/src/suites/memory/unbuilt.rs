//! When a remembered vehicle is not built again (mod/scripts/auto/replace.lua, crew/memory.lua).

use super::{lua, memory, until};
use crate::game::Game;
use crate::server::Server;
use crate::suites::util::wait_ticks;
use crate::{R, check};
use serde_json::json;

/// Some rounds of the 90 ticks the replacing is looked at.
const LOOKS: i64 = 400;

/// Destroyed with enemies near, it waits for them to go; mined by its owner, it isn't built again at all.
pub(super) async fn run(server: &Server, app: &Game) -> R<()> {
    lua(server, "local b = s.create_entity{name = 'small-biter', position = {rec.entity.position.x + 25, rec.entity.position.y}, force = 'enemy'} b.commandable.set_command{type = defines.command.stop, distraction = defines.distraction.none} storage.test_biter = b rec.entity.insert{name = 'car', count = 1} rec.entity.insert{name = 'coal', count = 40} storage.ai_turn = {} M.vehicle(rec, 'my car').entity.die() rcon.print('ok')").await?;
    wait_ticks(server, LOOKS).await?;
    let held = lua(server, "rcon.print(tostring(M.replacing(rec) ~= nil) .. ' ' .. s.count_entities_filtered{name = 'car'} .. ' ' .. tostring(rec.job == nil))").await?;
    check!(
        "memory/replace-enemies",
        held.trim() == "true 0 true",
        "pending, no car and nothing begun with a biter 25 tiles off: {held}"
    );
    lua(
        server,
        "storage.test_biter.destroy() storage.test_biter = nil rcon.print('ok')",
    )
    .await?;
    until(
        server,
        "the new car once the biter is gone",
        "M.replacing(rec) == nil and M.vehicle(rec, 'my car') ~= nil",
    )
    .await?;
    until(server, "the job to end", "rec.job == nil").await?;

    lua(server, "s.create_entity{name = 'car', position = {rec.entity.position.x, rec.entity.position.y + 8}, force = rec.entity.force} rcon.print('ok')").await?;
    let at = lua(server, "local c for _, x in ipairs(s.find_entities_filtered{name = 'car', position = {rec.entity.position.x, rec.entity.position.y + 8}, radius = 2}) do c = x end rcon.print(helpers.table_to_json(c.position))").await?;
    let at: serde_json::Value = serde_json::from_str(&at).map_err(|e| format!("{e}: {at}"))?;
    memory(
        app,
        json!({"action": "vehicle", "x": at["x"], "y": at["y"], "name": "spare"}),
    )
    .await?;
    memory(app, json!({"action": "order", "text": "if the spare breaks, make a new one", "name": "spare", "replace": "same"})).await?;
    lua(server, "rec.entity.insert{name = 'car', count = 1} storage.ai_turn = {} M.vehicle(rec, 'spare').entity.mine() rcon.print('ok')").await?;
    until(
        server,
        "the mined car to be forgotten",
        "M.vehicle(rec, 'spare') == nil",
    )
    .await?;
    wait_ticks(server, LOOKS).await?;
    let held = lua(server, "rcon.print(tostring(M.replacing(rec) == nil) .. ' ' .. s.count_entities_filtered{name = 'car'} .. ' ' .. rec.entity.get_item_count('car'))").await?;
    check!(
        "memory/replace-mined",
        held.trim() == "true 1 1",
        "nothing pending, only the other car stands, the held one kept: {held}"
    );
    // (The order and the car in hand are this case's own.)
    lua(server, "rec.entity.remove_item{name = 'car', count = 1} for i = #rec.memory.entries, 1, -1 do local x = rec.memory.entries[i] if x.text == 'if the spare breaks, make a new one' then table.remove(rec.memory.entries, i) end end rcon.print('ok')").await?;
    Ok(())
}
