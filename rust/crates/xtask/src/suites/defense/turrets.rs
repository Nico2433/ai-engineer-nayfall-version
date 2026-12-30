//! A turret is chosen and placed the same way wherever it is put down: a fight drops no turret that can't hit what is on the
//! engineer, and a siege's support turret gets no spot in a fire. `CASE=turrets`.

use super::*;

const BARE: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.defense={kit_on=false} \
     for _,x in pairs(s.find_entities_filtered{area={{-60,-60},{60,60}}}) do if x.valid and x~=e and x.type~='character' then x.destroy() end end \
     e.clear_items_inside() e.teleport({0,0}) e.health=e.max_health ";

pub(super) async fn turrets(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-turrets"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(60, true)).await?;
    server
        .lua("game.surfaces[1].request_to_generate_chunks({0,0},3) game.surfaces[1].force_generate_chunk_requests() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;

    // Its minimum range: dropped beside the engineer it could hit nothing that is on it.
    let dropped = server
        .mod_lua(&format!(
            "{BARE} e.insert{{name='rocket-turret',count=1}} e.insert{{name='rocket',count=20}} rcon.print((mod('defense').h.drop_turrets(r,{{x=10,y=0}})))"
        ))
        .await?;
    check_eq!(
        "defense/turrets",
        dropped.trim(),
        "0",
        "no turret with a minimum range is dropped in a fight"
    );

    // A siege's support turret, its place on fire: it goes up beside the fire.
    let burning = server
        .mod_lua(&format!(
            "{BARE} for _,n in ipairs({{{{'gun-turret',2}},{{'firearm-magazine',20}}}}) do e.insert{{name=n[1],count=n[2]}} end \
             for dx=-1,1 do for dy=-1,1 do s.create_entity{{name='fire-flame',position={{-3+dx*0.7,-3+dy*0.7}},force='enemy'}} end end \
             local job={{plan={{n=1,turret='gun-turret',proto='gun-turret',tammo='firearm-magazine',each=5,gap=2.2,support={{item='gun-turret',proto='gun-turret',ammo='firearm-magazine',each=5,n=1}}}},at={{x=0,y=0}}, \
              stand={{x=0,y=0}},first={{x=12,y=0}},siege={{first={{x=12,y=0}}}},placed=0,group={{}},methods={{}}}} \
             mod('clear_walk').stages.siege_approach(r,job) local t=job.siege.support and job.siege.support[1] \
             rcon.print(t and s.count_entities_filtered{{type='fire',area=t.bounding_box}} or -1)"
        ))
        .await?;
    check_eq!(
        "defense/turrets",
        burning.trim(),
        "0",
        "fires under the support turret (-1: none went up)"
    );

    // Turrets dropped in a retreat, the enemy's side on fire: both go up, neither in it.
    let dropped = server
        .mod_lua(&format!(
            "{BARE} for _,n in ipairs({{{{'gun-turret',2}},{{'firearm-magazine',20}}}}) do e.insert{{name=n[1],count=n[2]}} end \
             for x=1,6,0.7 do for y=-4,4,0.7 do s.create_entity{{name='fire-flame',position={{x,y}},force='enemy'}} end end \
             local n=mod('defense').h.drop_turrets(r,{{x=10,y=0}}) local under=0 local up=s.find_entities_filtered{{type='ammo-turret',force=e.force}} \
             for _,t in ipairs(up) do under=under+s.count_entities_filtered{{type='fire',area=t.bounding_box}} end rcon.print(n..' '..#up..' '..under)"
        ))
        .await?;
    check_eq!(
        "defense/turrets",
        dropped.trim(),
        "2 2 0",
        "turrets dropped with the enemy's side on fire: placed, standing, fires under them"
    );
    Ok(())
}
