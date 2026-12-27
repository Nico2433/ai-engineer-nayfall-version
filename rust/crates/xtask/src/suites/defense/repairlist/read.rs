//! Scenes that play what was only read in the code about mending (`.local/clean-030/repair-build-0-1.md`). They print what came
//! out, tab-separated after `read`, and fail only when a scene can't be made.
use super::*;

/// One engineer's own turret low with rounds in the pack, damaged wall noted with a pack held, and a chest it built to restock from,
/// the engineer standing at (0, `y`).
fn own_things(id: u32, y: i32) -> String {
    format!(
        "do local r=storage.engineers[{id}] local e=r.entity local s=e.surface r.memory=nil r.defense={{kit_on=true}} e.clear_items_inside() e.teleport({{0,{y}}}) \
         e.insert{{name='firearm-magazine',count=100}} e.insert{{name='repair-pack',count=5}} \
         local t=s.create_entity{{name='gun-turret',position={{14,{y}}},force=e.force}} mod('core.built').add(r,t) t.insert{{name='firearm-magazine',count=1}} \
         local w=s.create_entity{{name='stone-wall',position={{-14.5,{y}.5}},force=e.force}} w.health=10 mod('guard_places').damaged(w) \
         local c=s.create_entity{{name='steel-chest',position={{0.5,{y}+30.5}},force=e.force}} c.insert{{name='rocket-turret',count=10}} c.insert{{name='bioflux',count=50}} \
         mod('core.built').add(r,c) end "
    )
}

const CLEAR: &str = "local s=game.surfaces[1] for _,id in ipairs(mod('util').engineer_order()) do mod('jobs').cancel(storage.engineers[id]) end \
    for _,x in pairs(s.find_entities_filtered{force='player'}) do if x.valid and x.type~='character' then x.destroy() end end storage.guard=nil ";

/// Eight passes of the turrets' clock, run as the game runs them, and the job each engineer of `ids` has right after each.
async fn passes(server: &Server, ids: &[u32]) -> R<Vec<String>> {
    let mut lines = Vec::new();
    let jobs: String = ids
        .iter()
        .map(|id| {
            format!(
                "do local j=storage.engineers[{id}].job out[#out+1]=j and (j.kind..'/'..tostring(j.defense)) or 'none' end "
            )
        })
        .collect();
    for pass in 1..=8 {
        // (The slot: every 150 ticks, at (tick + 5) % 150 == 0. It runs on to the tick after it.)
        modl(server, "local t=game.tick while (t+5)%150~=0 do t=t+1 end game.ticks_to_run=t+1-game.tick rcon.print(1)").await?;
        server
            .until_every(
                "defense/mendorder",
                30.0,
                Duration::from_millis(50),
                async || {
                    let left = modl(server, "rcon.print(game.ticks_to_run)").await?;
                    Ok((left.trim() == "0").then_some(()))
                },
            )
            .await?;
        let got = modl(
            server,
            &format!("local out={{}} {jobs} rcon.print(table.concat(out,'\\t'))"),
        )
        .await?;
        lines.push(format!("{pass}\t{}", got.trim()));
    }
    Ok(lines)
}

/// What the passes left when the three shared one function: the turrets first, mending next, the kit when both are done.
const ONE: [&str; 8] = [
    "steps/upkeep",
    "repair/repair",
    "repair/repair",
    "none",
    "steps/kit",
    "none",
    "none",
    "none",
];
const TWO: [&str; 8] = [
    "steps/upkeep\tsteps/upkeep",
    "repair/repair\tnone",
    "repair/repair\tsteps/kit",
    "repair/repair\tnone",
    "repair/repair\tnone",
    "repair/repair\tnone",
    "none\tnone",
    "steps/kit\tnone",
];

fn numbered(want: [&str; 8]) -> Vec<String> {
    (1..).zip(want).map(|(n, w)| format!("{n}\t{w}")).collect()
}

/// The order of the turrets' upkeep, mending and the kit in one pass of their clock, with one engineer and with two.
pub(super) async fn mend_order(server: &Server) -> R<()> {
    let _feed = kitnext::world(server).await?;
    modl(server, "game.speed=1 game.tick_paused=true rcon.print(1)").await?;
    modl(
        server,
        &format!("{CLEAR} {} rcon.print(1)", own_things(0, 0)),
    )
    .await?;
    let one = passes(server, &[0]).await?;
    for l in &one {
        println!("read\tmendorder\t{l}");
    }
    server
        .game("mendorder")
        .test_engineer(1, 1, Some("Second"), Some((0.0, -60.0)))
        .await?;
    modl(
        server,
        &format!(
            "{CLEAR} {} {} rcon.print(1)",
            own_things(0, 0),
            own_things(1, -60)
        ),
    )
    .await?;
    let two = passes(server, &[0, 1]).await?;
    for l in &two {
        println!("read\tmendorder\ttwo\t{l}");
    }
    check_eq!("defense/mendorder", one, numbered(ONE), "one engineer");
    check_eq!("defense/mendorder", two, numbered(TWO), "two engineers");
    modl(server, "game.tick_paused=false rcon.print(1)").await?;
    Ok(())
}
