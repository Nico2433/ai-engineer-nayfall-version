//! goals/site (goals-site): the x, y of `goal add`, and of a `resume` after NO_PLACEMENT, is where the machines go, not by home. Power
//! stands at home and at both places, so a search that ignored the point would build by home.
use super::super::util::{flat, modj, modl, tool, wait_ticks};
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const CASE: &str = "goals/site";
/// The two places named, and how near the machines have to be: the search goes up to 40 tiles from a pole, these have one beside them.
const FIRST: (f64, f64) = (80.0, 0.0);
const SECOND: (f64, f64) = (-80.0, 30.0);
const NEAR: f64 = 25.0;

const BASE: &str = "local s, f = game.surfaces[1], game.forces.player local e = storage.engineers[0].entity e.teleport({0, 0}) \
    for _, n in ipairs({'electronics', 'steam-power', 'automation-science-pack', 'automation'}) do f.technologies[n].researched = true end \
    for _, at in ipairs({{0, -10}, {80, -8}, {-80, 22}}) do \
      s.create_entity{name = 'electric-energy-interface', position = at, force = f} \
      s.create_entity{name = 'medium-electric-pole', position = {at[1] + 2, at[2]}, force = f} end \
    for x = -6, 5 do for y = 14, 25 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end \
    for n, c in pairs({['iron-plate'] = 200, ['copper-plate'] = 100, coal = 100, stone = 50}) do e.insert{name = n, count = c} end rcon.print('ok')";

/// Where the engineer's assemblers and furnaces stand, and the goal's state.
const LOOK: &str = "local o = {at = {}} local g = storage.engineers[0] and mod('goals').get(0, 'g1') \
    o.status, o.reason = g and g.status, g and g.reason \
    for _, m in ipairs(game.surfaces[1].find_entities_filtered{type = {'assembling-machine', 'furnace'}, force = 'player'}) do \
      o.at[#o.at + 1] = {m.position.x, m.position.y} end \
    rcon.print(helpers.table_to_json(o))";

/// A chest put on a spot the running job has yet to place a machine on; answers the machine.
const BLOCK_A_SPOT: &str = "local j = storage.engineers[0].job \
    for i = #(j and j.steps or {}), (j and j.index or 0) + 1, -1 do local s = j.steps[i] \
      if s.action == 'place' and (s.item:find('furnace') or s.item:find('assembling')) and \
        game.surfaces[1].create_entity{name = 'wooden-chest', position = {s.x, s.y}, force = 'player'} then \
        rcon.print(s.item) return end end \
    rcon.print('')";

fn all_near(v: &Value, (x, y): (f64, f64)) -> bool {
    v["at"].as_array().is_some_and(|a| {
        !a.is_empty()
            && a.iter().all(|p| {
                let d = |i: usize, c: f64| p[i].as_f64().unwrap_or(f64::NAN) - c;
                d(0, x).hypot(d(1, y)) <= NEAR
            })
    })
}

async fn built(server: &Server, at: (f64, f64)) -> R<Value> {
    let mut v = modj(server, LOOK).await?;
    for _ in 0..120 {
        if all_near(&v, at) {
            break;
        }
        wait_ticks(server, 300).await?;
        v = modj(server, LOOK).await?;
    }
    Ok(v)
}

pub(super) async fn site(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    check_eq!(
        CASE,
        server.lua(&flat(128, true)).await?.trim(),
        "ok",
        "ground"
    );
    let game = server.game("test-app");
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    check_eq!(CASE, modl(server, BASE).await?.trim(), "ok", "base");
    server.lua("game.speed=1").await?;
    let added = tool(
        &game,
        "goal",
        json!({"item": "iron-gear-wheel", "per_minute": 10, "x": FIRST.0, "y": FIRST.1}),
    )
    .await?;
    check_eq!(CASE, added["id"], json!("g1"), "the goal");
    // Something is put where a machine of the column goes, while it goes up: the column moves, and the goal says why.
    let mut blocked = String::new();
    for _ in 0..200 {
        blocked = modl(server, BLOCK_A_SPOT).await?.trim().to_string();
        if !blocked.is_empty() {
            break;
        }
        wait_ticks(server, 5).await?;
    }
    check!(CASE, !blocked.is_empty(), "a planned spot to block");
    server.lua("game.speed=30").await?;
    let mut said = String::new();
    for _ in 0..120 {
        said = modl(
            server,
            "rcon.print(table.concat(mod('goals').get(0, 'g1').trace, '\\n'))",
        )
        .await?;
        if said.contains("they move elsewhere") {
            break;
        }
        wait_ticks(server, 60).await?;
    }
    check!(
        CASE,
        said.contains("wooden-chest at (")
            && said.contains(") is where the iron-gear-wheel machines go: they move elsewhere"),
        "why the column moves: {said}"
    );
    let v = built(server, FIRST).await?;
    check!(CASE, all_near(&v, FIRST), "built where asked: {v}");

    // No room there after all, and another place named: what stands moves there.
    modl(
        server,
        "local G = mod('goals') G.block(storage.engineers[0], G.get(0, 'g1'), 'NO_PLACEMENT', 'the test') rcon.print(1)",
    )
    .await?;
    tool(
        &game,
        "goal",
        json!({"action": "resume", "id": "g1", "x": SECOND.0, "y": SECOND.1}),
    )
    .await?;
    let v = built(server, SECOND).await?;
    check!(CASE, all_near(&v, SECOND), "moved where asked: {v}");
    Ok(())
}
