use super::*;

/// A nest 60 tiles out, and an engineer with rounds for turrets but no turret: `items` is what else it holds, `chest` what lies
/// in the output of a furnace of its force's behind it.
async fn stage(server: &Server, items: &str, chest: &str) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface settings.global['ai-engineer-use-force-production']={{value=true}} mod('jobs').cancel(r) r.job=nil r.engage=nil r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 game.forces.enemy.set_evolution_factor(0,s) e.force.recipes['rocket-turret'].enabled=false e.force.recipes['railgun-turret'].enabled=false \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         for _,i in ipairs({{{{'firearm-magazine',100}},{items}}}) do e.insert{{name=i[1],count=i[2]}} end \
         local have={{{chest}}} if #have>0 then local c=s.create_entity{{name='steel-furnace',position={{-50,0}},force=e.force,raise_built=true}} \
         for _,i in ipairs(have) do assert(c.get_output_inventory().insert{{name=i[1],count=i[2]}}==i[2]) end end \
         for _,n in ipairs({{{{'biter-spawner',60,-6}},{{'biter-spawner',60,6}},{{'small-worm-turret',56,0}}}}) do \
         s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

pub(super) async fn siege_supplies(server: &Server) -> R<()> {
    let case = "defense/gunsupplies";
    let mut feed = kitnext::world(server).await?;
    // The plates are in a furnace the base hasn't been looked through for yet: the job waits for that and goes on by itself. Then
    // there are no plates, only ore, coal and a furnace: smelted, as `craft` would.
    for (label, items, chest) in [
        (
            "plates in a furnace not yet looked at",
            "{'copper-plate',100},{'iron-gear-wheel',100}",
            "{'iron-plate',100}",
        ),
        (
            "ore and a furnace for the plates",
            "{'copper-plate',100},{'iron-gear-wheel',100},{'iron-ore',100},{'coal',30},{'stone-furnace',2}",
            "",
        ),
    ] {
        stage(server, items, chest).await?;
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let asked = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
        check!(case, asked.ok, "{label}: not refused: {}", asked.error);
        server.lua("game.speed=10 rcon.print(1)").await?;
        feed.until(server, "the clear job", 600.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        check!(
            case,
            feed.count("job_failed") == failed,
            "{label}: cleared: {}",
            feed.of("job_failed")
                .last()
                .map_or(String::new(), |e| e["data"].to_string())
        );
    }
    // What is only short says first which way would do with it.
    stage(server, "{'copper-plate',1}", "").await?;
    // (Nothing to look through: the answer is at once.)
    modl(
        server,
        "settings.global['ai-engineer-use-force-production']={value=false} rcon.print(1)",
    )
    .await?;
    let asked = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    check!(
        case,
        !asked.ok
            && asked
                .error
                .contains("with gun-turret turrets I can, short ")
            && asked.error.find("with ") < asked.error.find("no loaded artillery"),
        "the way nearest to possible is said first: {}",
        asked.error
    );
    Ok(())
}
