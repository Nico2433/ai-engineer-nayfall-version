//! A clear that goes on for a survivor beside a second nest, its rounds gone.
use super::*;
use std::time::Duration;

/// A survivor beside a second nest, with no rounds left for it: they are made from the kit chest, as for the first. (With the turret-creep
/// guard, so that only a siege takes it.)
pub(super) async fn siege_follow(server: &Server) -> R<()> {
    let case = "defense/gunfollow";
    let mut feed = kitnext::world(server).await?;
    siege_guns::gear(server, 60, 100).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface e.force.recipes['rocket-turret'].enabled=false e.force.recipes['railgun-turret'].enabled=false \
         e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=100}} \
         local c=s.create_entity{{name='steel-chest',position={{-10.5,0.5}},force=e.force,raise_built=true}} c.insert{{name='iron-plate',count=200}} c.insert{{name='explosives',count=100}} mod('memory').designate(r,c,'kit') \
         storage.first,storage.second={{}},{{}} for k,l in pairs({{first={{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}}}},second={{{{'biter-spawner',86,74}}}}}}) do \
         for _,n in ipairs(l) do storage[k][#storage[k]+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end end rcon.print(1)"
    ))
    .await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let asked = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        asked["first"]["method"],
        json!("siege"),
        "a siege: {asked}"
    );
    server.lua("game.speed=2 rcon.print(1)").await?;
    // The first nest down: the rockets and the other gun are gone, and a biter of it stands beside the second.
    // (Looked for and done in one call, the game run ten ticks at a time however loaded the host is: once it has set off for the second, rockets gone are a siege run dry.)
    let first = format!(
        "for _,t in ipairs(storage.first) do if t.valid then rcon.print('') return end end \
         local r=storage.engineers[0] local e={E} e.get_inventory(defines.inventory.character_ammo)[2].clear() e.remove_item{{name='rocket',count=1000}} e.get_inventory(defines.inventory.character_guns)[1].clear() \
         local u=e.surface.create_entity{{name='small-biter',position={{80,48}},force='enemy'}} u.disabled_by_script=true rcon.print(tostring(r.job and r.job.stage))"
    );
    let mut stage = String::new();
    for _ in 0..1800 {
        stage = modl(server, &first).await?;
        if !stage.trim().is_empty() {
            break;
        }
        modl(
            server,
            "game.tick_paused=true game.ticks_to_run=10 rcon.print(1)",
        )
        .await?;
        server
            .until_every(
                "ten ticks run",
                60.0,
                Duration::from_millis(5),
                async || {
                    Ok(
                        (server.lua("rcon.print(game.ticks_to_run)").await?.trim() == "0")
                            .then_some(()),
                    )
                },
            )
            .await?;
    }
    modl(server, "game.tick_paused=false rcon.print(1)").await?;
    println!("{case}: the rockets gone in stage {}", stage.trim());
    check!(
        case,
        !stage.trim().is_empty()
            && !stage.starts_with("siege_muster")
            && !stage.starts_with("siege_approach"),
        "gone before it sets off for the second: {stage}"
    );
    server.lua("game.speed=10 rcon.print(1)").await?;
    feed.until(server, "the clear job", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let made = modl(server, "local c=game.surfaces[1].find_entity('steel-chest',{-10.5,0.5}) rcon.print(100-c.get_item_count('explosives'))").await?;
    let last = feed
        .of("job_done")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    check!(
        case,
        made.trim() != "0" && !last.contains("\"fled_to\""),
        "rockets made from the kit chest for the nest the survivor ran to, and it is taken on: {} explosives used, {last}",
        made.trim()
    );
    Ok(())
}
