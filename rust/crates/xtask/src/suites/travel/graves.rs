//! A death aboard a ship: what the app is told of where its things are, and of the deaths of one fight.
use super::{REC, T, events, m};
use crate::server::Server;
use crate::suites::util::wait_ticks;
use crate::{R, check};
use serde_json::Value;

const DIE: &str = "r.entity.die()";
const LOSE_THE_SHIP: &str = "local CR = mod('crew.crafts') r.entity.insert{name = 'iron-plate', count = 40} \
     assert(CR.order(r, {recipe = 'iron-gear-wheel', count = 5, by = 'request', quiet = true}), 'no craft') \
     assert(CR.order(r, {recipe = 'iron-chest', count = 2, by = 'request', quiet = true}), 'no second craft') \
     for _, x in pairs(f.platforms) do if x.name == 'Grave' then x.hub.die() end end";

/// A new fight: the next death is told at once, not folded into the last one.
async fn fresh(server: &Server) -> R<()> {
    m(server, &format!("{REC}.deaths = nil rcon.print('{{}}')")).await?;
    Ok(())
}

/// The note of the `n`th summary of a fight told of this engineer.
async fn summary(server: &Server, n: usize) -> R<String> {
    server
        .until("the fight to be told", 400.0, async || {
            let told = events(server, "engineer_died").await?;
            let folded: Vec<&Value> = told.iter().filter(|e| e["count"].is_number()).collect();
            Ok(folded
                .get(n - 1)
                .and_then(|e| e["note"].as_str())
                .map(String::from))
        })
        .await
}

/// Alive (again), holding fifty plates and standing on the first planet, then dead.
async fn die_on_foot(server: &Server) -> R<Value> {
    m(
        server,
        &format!(
            "local r, f = {REC}, game.forces.player \
             if not (r.entity and r.entity.valid) then mod('engineer').respawn({{force = f, color = {{1, 1, 1}}, surface = game.surfaces[1]}}, r) end \
             r.entity.clear_items_inside() r.entity.insert{{name = 'iron-plate', count = 50}} r.entity.die() rcon.print('{{}}')"
        ),
    )
    .await?;
    wait_ticks(server, 60).await?;
    Ok(events(server, "engineer_died")
        .await?
        .pop()
        .unwrap_or_default())
}

/// Aboard the ship 'Grave' with fifty plates, then `kill`: what was told last.
async fn die_aboard(server: &Server, kill: &str) -> R<Value> {
    m(
        server,
        &format!(
            "local r, f = {REC}, game.forces.player \
             if not (r.entity and r.entity.valid) then mod('engineer').respawn({{force = f, color = {{1, 1, 1}}, surface = game.surfaces[1]}}, r) end \
             local p for _, x in pairs(f.platforms) do if x.name == 'Grave' and x.scheduled_for_deletion == 0 then p = x end end \
             if not p then p = f.create_space_platform{{name = 'Grave', planet = 'nauvis', starter_pack = 'space-platform-starter-pack'}} p.apply_starter_pack() end \
             r.entity.clear_items_inside() r.entity.insert{{name = 'iron-plate', count = 50}} \
             r.travel = {{ship = p.index, name = p.name, from = 'nauvis', at = 'nauvis', stage = 'outside'}} \
             r.entity.teleport(p.surface.find_non_colliding_position('character', {{p.hub.position.x + 4, p.hub.position.y + 4}}, 10, 0.5), p.surface) \
             mod('ship').update(r) assert(mod('ship').enter_hub(r, p)) rcon.print('{{}}')"
        ),
    )
    .await?;
    server
        .until("the engineer to be in the hub", 120.0, async || {
            let v = m(server, &format!("local e = {REC}.entity rcon.print(helpers.table_to_json({{hub = e.valid and e.hub ~= nil}}))")).await?;
            Ok((v["hub"] == true).then_some(()))
        })
        .await?;
    m(
        server,
        &format!("local r, f = {REC}, game.forces.player mod('ship').sweep() r.travel = nil {kill} rcon.print('{{}}')"),
    )
    .await?;
    wait_ticks(server, 60).await?;
    Ok(events(server, "engineer_died")
        .await?
        .pop()
        .unwrap_or_default())
}

pub(super) async fn graves(server: &Server) -> R<()> {
    fresh(server).await?;
    let died = die_on_foot(server).await?;
    check!(
        T,
        died["note"]
            .as_str()
            .is_some_and(|n| n.contains("goes back for the corpse")),
        "a death on the ground with things on it says it goes back: {died}"
    );
    fresh(server).await?;
    let died = die_aboard(server, DIE).await?;
    let note = died["note"].as_str().unwrap_or_default();
    check!(
        T,
        died["surface"]
            .as_str()
            .is_some_and(|s| s.starts_with("platform"))
            && note.contains("aboard the ship Grave")
            && note.contains("won't go for it")
            && !note.contains("goes back"),
        "a death aboard says where the corpse is and that it can't be fetched: {died}"
    );
    fresh(server).await?;
    let died = die_aboard(server, LOSE_THE_SHIP).await?;
    check!(
        T,
        died["note"]
            .as_str()
            .is_some_and(|n| n.contains("lost with the ship") && n.contains("no corpse")),
        "a hub destroyed with it aboard leaves nothing to fetch: {died}"
    );
    let left = m(
        server,
        &format!("local c = {REC}.crafts rcon.print(helpers.table_to_json({{crafts = c ~= nil and (c.now ~= nil or #(c.list or {{}}) > 0)}}))"),
    )
    .await?;
    check!(
        T,
        left["crafts"] == false,
        "the crafts that waited went with the ship: {left}"
    );

    // One fight: the deaths after the first are told together, each for what became of its things.
    m(server, "mod('deaths').QUIET = 3600 rcon.print('{}')").await?;
    fresh(server).await?;
    die_on_foot(server).await?;
    die_aboard(server, DIE).await?;
    let note = summary(server, 1).await?;
    check!(
        T,
        note.contains("aboard the ship Grave")
            && !note.contains("on the ground")
            && !note.contains("corpses it left"),
        "the second death of a fight, aboard, is told as such: {note}"
    );
    let told = events(server, "engineer_died").await?;
    let last = told.iter().rfind(|e| e["count"].is_number());
    check!(
        T,
        last.and_then(|e| e["surface"].as_str())
            .is_some_and(|s| s.starts_with("platform")),
        "and the summary says on which surface it was: {last:?}"
    );
    fresh(server).await?;
    die_on_foot(server).await?;
    die_on_foot(server).await?;
    die_aboard(server, DIE).await?;
    die_aboard(server, LOSE_THE_SHIP).await?;
    let note = summary(server, 2).await?;
    check!(
        T,
        note.contains("on the ground")
            && note.contains("lost with the ship Grave")
            && !note.contains("in a corpse aboard"),
        "what was aboard is lost with the ship, what fell on the ground is still there: {note}"
    );
    Ok(())
}
