//! A death aboard a ship: what the app is told of where its things are.
use super::{REC, T, events, m};
use crate::server::Server;
use crate::suites::util::wait_ticks;
use crate::{R, check};
use serde_json::Value;

/// Alive (again), holding fifty plates and standing on the first planet, then dead.
async fn die_on_foot(server: &Server) -> R<Value> {
    m(
        server,
        &format!(
            "local r, f = {REC}, game.forces.player \
             if not (r.entity and r.entity.valid) then mod('engineer').respawn({{force = f, color = {{1, 1, 1}}, surface = game.surfaces[1]}}, r) end \
             r.entity.clear_items_inside() r.entity.insert{{name = 'iron-plate', count = 50}} r.deaths = nil r.entity.die() rcon.print('{{}}')"
        ),
    )
    .await?;
    wait_ticks(server, 60).await?;
    Ok(events(server, "engineer_died")
        .await?
        .pop()
        .unwrap_or_default())
}

/// Aboard the ship 'Grave' with fifty plates, then `kill`: what the death is told with.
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
        &format!("local r, f = {REC}, game.forces.player mod('ship').sweep() r.deaths, r.travel = nil, nil {kill} rcon.print('{{}}')"),
    )
    .await?;
    wait_ticks(server, 60).await?;
    Ok(events(server, "engineer_died")
        .await?
        .pop()
        .unwrap_or_default())
}

pub(super) async fn graves(server: &Server) -> R<()> {
    let died = die_on_foot(server).await?;
    check!(
        T,
        died["note"]
            .as_str()
            .is_some_and(|n| n.contains("goes back for the corpse")),
        "a death on the ground with things on it says it goes back: {died}"
    );
    let died = die_aboard(server, "r.entity.die()").await?;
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
    let died = die_aboard(
        server,
        "for _, x in pairs(f.platforms) do if x.name == 'Grave' then x.hub.die() end end",
    )
    .await?;
    check!(
        T,
        died["note"]
            .as_str()
            .is_some_and(|n| n.contains("lost with the ship") && n.contains("no corpse")),
        "a hub destroyed with it aboard leaves nothing to fetch: {died}"
    );
    Ok(())
}
