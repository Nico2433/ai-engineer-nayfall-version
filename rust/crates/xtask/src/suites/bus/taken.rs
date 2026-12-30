//! A chest of the player's on the last machine's spot of a column beside the bus: the others go up, then the goal says what stands where;
//! the chest gone, it finishes.
use super::{lay_out, tool};
use crate::server::Server;
use crate::suites::util::modl;
use crate::{R, check};
use serde_json::json;

/// The goal asked for (those it plans for itself come after it): its Lua: `g`, its engineer's surface `s`.
const GOAL: &str = "local G = mod('goals') local rec = storage.engineers[0] local s = rec.entity.surface \
    local list = storage.goals[rec.id].list local g = list[1] local b = g.block ";

pub(super) async fn run(server: &Server) -> R<()> {
    let run = lay_out(server).await?;
    server.lua("game.speed=1").await?;
    tool(
        &run.game,
        "goal",
        json!({"item": "iron-gear-wheel", "per_minute": 120}),
    )
    .await?;
    // (The chest goes down as soon as the column is planned, well before its machines.)
    let machines = server
        .until("the column's plan", 60.0, async || {
            let out = modl(server, &format!("{GOAL}{}", concat!(
                "if not (b and b.machines) then return end local p = G.machine_pos(b, #b.machines) ",
                "storage.t_chest = assert(s.create_entity{name = 'wooden-chest', position = p, force = 'player'}, 'no chest') rcon.print(#b.machines)",
            )))
            .await?;
            Ok(out.trim().parse::<usize>().ok())
        })
        .await?;
    check!(
        "bus/taken",
        machines >= 2,
        "a column of two machines or more ({machines})"
    );
    server
        .lua(&format!("game.speed={}", super::env_num("SPEED", 10.0)))
        .await?;
    let said = server
        .until("the goal to stop", 600.0, async || {
            let out = modl(server, &format!("{GOAL}{}", concat!(
                "if g.status == 'ACTIVE' then return end ",
                "rcon.print(g.status .. ' up ' .. s.count_entities_filtered{type = 'assembling-machine'} .. ': ' .. tostring(g.reason))",
            )))
            .await?;
            Ok(Some(out.trim().to_string()).filter(|o| !o.is_empty()))
        })
        .await?;
    println!("taken: {said}");
    check!(
        "bus/taken",
        said.starts_with(&format!("BLOCKED up {}: ", machines - 1))
            && said.contains("a wooden-chest at")
            && said.contains("stands where"),
        "the other machines are up and the goal names the chest ({said})"
    );
    // The chest taken away, the goal goes on by itself and the last machine goes up (looked at every five minutes).
    modl(server, "storage.t_chest.destroy() game.speed = 20").await?;
    server
        .until("the column finished", 600.0, async || {
            let out = modl(server, &format!("{GOAL}{}", "if g.status ~= 'BLOCKED' and s.count_entities_filtered{type = 'assembling-machine'} == #b.machines then rcon.print('up') end")).await?;
            Ok((out.trim() == "up").then_some(()))
        })
        .await?;
    println!("taken: the chest gone, the column is finished");
    Ok(())
}
