//! A "keep it fed" order with keep-busy off and no goal: its trips are the engineer's own, so none wakes the model, and one that can't
//! be done, or can't even start, is left a while.
use super::{Game, Server, json_of, lua, memory, until};
use crate::R;
use crate::{check, check_eq};
use serde_json::{Value, json};

/// The ends of jobs the model was told of since `storage.t_from`.
const TOLD: &str = "(function() local n = 0 for _, ev in ipairs(storage.events) do if ev.tick >= storage.t_from and (ev.kind == 'job_done' or ev.kind == 'job_failed') then n = n + 1 end end return n end)()";

async fn told(server: &Server) -> R<Value> {
    Ok(json_of(server, &format!("{{n = {TOLD}}}")).await?["n"].clone())
}

async fn order(app: &Game, x: i64, y: i64) -> R<Value> {
    let order = json!({"action": "order", "keep": "labs", "x": x, "y": y, "radius": 10});
    Ok(memory(app, order).await?["id"].clone())
}

pub(super) async fn alone(server: &Server, app: &Game) -> R<()> {
    lua(server, concat!(
        "local f = rec.entity.force f.technologies['automation-science-pack'].researched = true f.add_research('automation') ",
        "assert(f.current_research, 'nothing to research') rec.entity.teleport({20, -20}) M.chest(rec, 'storage').insert{name = 'automation-science-pack', count = 80} ",
        "s.create_entity{name = 'lab', position = {30.5, -30.5}, force = f} ",
        // (The other lab in a lake wider than the engineer's reach.)
        "local lake = {} for x = -28, 28 do for y = -28, 28 do if x * x + y * y <= 784 and not (math.abs(x) <= 1 and math.abs(y) <= 1) then ",
        "lake[#lake + 1] = {name = 'water', position = {x - 50, y - 50}} end end end s.set_tiles(lake) ",
        "s.create_entity{name = 'lab', position = {-49.5, -49.5}, force = f} storage.t_from, storage.ai_turn = game.tick, {} rcon.print('ok')",
    ))
    .await?;
    let case = "memory/keep-fed";
    let id = order(app, 30, -30).await?;
    until(
        server,
        "the lab to be fed",
        "s.find_entity('lab', {30.5, -30.5}).get_item_count('automation-science-pack') >= 5 and not rec.job",
    )
    .await?;
    check_eq!(
        case,
        told(server).await?,
        json!(0),
        "a refill nobody asked for just now wakes nobody"
    );
    memory(app, json!({"action": "forget", "id": id})).await?;

    // (No trip refuses to start by itself: `steps` never does. Here it is made to, as an error in it would.)
    let case = "memory/keep-refused";
    lua(server, concat!(
        "local K = mod('jobs').kinds.steps K.kept_start, storage.t_starts, storage.t_from = K.start, 0, game.tick ",
        "K.start = function() storage.t_starts = storage.t_starts + 1 mod('util').fail('no way to start') end ",
        "s.find_entity('lab', {30.5, -30.5}).clear_items_inside() rcon.print('ok')",
    ))
    .await?;
    let id = order(app, 30, -30).await?;
    let past = json_of(server, "{tick = game.tick}").await?["tick"]
        .as_i64()
        .unwrap_or(0)
        + 7200;
    until(
        server,
        "two minutes of refused starts",
        &format!("game.tick >= {past}"),
    )
    .await?;
    let state = json_of(
        server,
        &format!("{{starts = storage.t_starts, told = {TOLD}, job = rec.job ~= nil}}"),
    )
    .await?;
    check_eq!(
        case,
        state,
        json!({"starts": 3, "told": 0, "job": false}),
        "three tries, then left a while, nobody woken"
    );
    lua(server, "local K = mod('jobs').kinds.steps K.start, K.kept_start = K.kept_start, nil rec.auto.aside, rec.auto.tries = nil, nil rcon.print('ok')").await?;
    until(
        server,
        "the lab to be fed once it starts again",
        "s.find_entity('lab', {30.5, -30.5}).get_item_count('automation-science-pack') >= 5 and not rec.job",
    )
    .await?;
    memory(app, json!({"action": "forget", "id": id})).await?;

    let case = "memory/keep-fails";
    lua(server, "rec.entity.insert{name = 'automation-science-pack', count = 60} storage.t_from = game.tick rcon.print('ok')").await?;
    let id = order(app, -50, -50).await?;
    until(
        server,
        "the lab in the lake to be left a while, or the model told",
        &format!("rec.auto and rec.auto.aside and next(rec.auto.aside) or {TOLD} > 0"),
    )
    .await?;
    check_eq!(
        case,
        told(server).await?,
        json!(0),
        "nor does one that fails"
    );
    // (Two minutes of the game's: a try every 450 ticks before.)
    let tries = "{tick = game.tick, ended = rec.last_end.tick}";
    let before = json_of(server, tries).await?;
    let past = before["tick"].as_i64().unwrap_or(0) + 7200;
    until(server, "two minutes", &format!("game.tick >= {past}")).await?;
    let after = json_of(server, tries).await?;
    check!(
        case,
        before["ended"] == after["ended"],
        "it goes on trying what fails: {before} {after}"
    );
    memory(app, json!({"action": "forget", "id": id})).await?;
    lua(server, concat!(
        "for _, l in ipairs(s.find_entities_filtered{type = 'lab'}) do l.destroy() end rec.entity.force.cancel_current_research() ",
        "local land = {} for x = -79, -21 do for y = -79, -21 do land[#land + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(land) ",
        "rec.entity.teleport({0, 0}) storage.t_from, storage.t_starts = nil, nil rcon.print('ok')",
    ))
    .await?;
    Ok(())
}
