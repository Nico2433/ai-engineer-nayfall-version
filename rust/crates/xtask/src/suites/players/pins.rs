//! Players' pins on an engineer (crew/pins.lua): the game drops a pin with its target, at a trip to another surface and at a death;
//! the mod puts it on again, for each player who had one. A pin is added by script: in the game only a click on the engineer does it.
use super::{modl, value, wait};
use crate::server::{Client, Server};
use crate::{R, check};

const C: &str = "players/pins";

pub(super) async fn pins(server: &Server, clients: &[Client]) -> R<()> {
    let id = value(
        server,
        &format!("mod('util').first_engineer({})", clients[0].index),
    )
    .await?;
    let rec = format!("storage.engineers[{id}]");
    let mut all = vec![];
    for c in clients {
        modl(
            server,
            &format!(
                "game.get_player({}).add_pin{{entity = {rec}.entity, label = '{}'}} rcon.print(1)",
                c.index, c.name
            ),
        )
        .await?;
        all.push(format!("has({}, '{}')", c.index, c.name));
    }
    // How many of the players have their one pin on the engineer as it is now.
    let count = format!(
        "(function() local e = {rec}.entity local function has(i, label) local n = 0 for _, p in ipairs(game.get_player(i).get_pins()) do \
         if p.targets[1] == e and p.label == label then n = n + 1 end end return n == 1 and 1 or 0 end return {} end)()",
        all.join(" + ")
    );
    let pinned = format!(
        "{rec}.entity and {rec}.entity.valid and {count} == {}",
        all.len()
    );
    wait(
        server,
        "the pins to be seen",
        &format!("{rec}.pins and #{rec}.pins.list == {}", all.len()),
    )
    .await?;

    // A trip: the same body on another surface.
    let left = modl(
        server,
        &format!(
            "local s = game.create_surface('aie-pins') s.request_to_generate_chunks({{0, 0}}, 1) s.force_generate_chunk_requests() \
             storage.pins_back = {{{rec}.entity.surface.name, {rec}.entity.position}} {rec}.entity.teleport({{0, 0}}, s) rcon.print({count})"
        ),
    )
    .await?;
    check!(
        C,
        left.trim() == "0",
        "the game drops the pins on a trip: {left}"
    );
    wait(server, "the pins back after a trip", &pinned).await?;

    // A death: a new body. (The game keeps each old pin with no target at all, and draws nothing for it.)
    let who = clients
        .iter()
        .map(|c| c.index.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let left = modl(
        server,
        &format!(
            "storage.pins_body = {rec}.entity.unit_number {rec}.entity.die(game.forces.enemy) local n = 0 for _, i in ipairs({{{who}}}) do \
             for _, p in ipairs(game.get_player(i).get_pins()) do if p.label ~= '' and #p.targets > 0 then n = n + 1 end end end rcon.print(n)"
        ),
    )
    .await?;
    check!(
        C,
        left.trim() == "0",
        "the game drops the pins at a death: {left}"
    );
    let again = format!("{pinned} and {rec}.entity.unit_number ~= storage.pins_body");
    server
        .until("the pins on the new body", 120.0, async || {
            Ok((value(server, &again).await? == "true").then_some(()))
        })
        .await?;
    modl(
        server,
        &format!(
            "{rec}.entity.teleport(storage.pins_back[2], storage.pins_back[1]) game.delete_surface('aie-pins') \
             storage.pins_back, storage.pins_body = nil, nil rcon.print(1)"
        ),
    )
    .await?;
    Ok(())
}
