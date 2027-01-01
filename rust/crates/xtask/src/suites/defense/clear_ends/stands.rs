//! Where a siege of a `clear` stands and what it lays there. `CASE=clearwormfirst,clearearly,clearwalls`.

use super::*;

/// The cases of this file that were asked for, on one world each.
pub(super) async fn cases(session: &Session, options: impl Fn() -> StartOptions) -> R<()> {
    if wanted("clearwormfirst") {
        session.server(options(), worm_first).await?;
    }
    Ok(())
}

/// The order's end, whichever it is.
async fn ended(server: &Server, feed: &mut Feed, done: usize, failed: usize) -> R<String> {
    server.lua("game.speed=4 rcon.print(1)").await?;
    feed.until(server, "the clear ends", 240.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    Ok(feed
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == json!("job_done") || e["kind"] == json!("job_failed"))
        .map(|e| e["data"].to_string())
        .unwrap_or_default())
}

/// A nest whose only ground to stand on is in the reach of another group's worm, both in one order: the worm's group is taken
/// first, and both fall.
async fn worm_first(server: &Server) -> R<()> {
    let case = "defense/clearwormfirst";
    let mut feed = kitnext::world(server).await?;
    gear(server, 200, 100).await?;
    // Water all round the nest from 16 to 48 tiles out, but toward the worm the engineer on the dry ground inside the ring.
    modl(server, "local e=storage.engineers[0].entity local s=e.surface s.request_to_generate_chunks({80,0},4) s.force_generate_chunk_requests() \
        local t={} for x=30,130 do for y=-50,50 do local dx,dy=x-80,y local d=math.sqrt(dx*dx+dy*dy) \
        if d>=20 and d<=48 and not (dy>0 and math.abs(dx)<dy*0.8) then t[#t+1]={name='water',position={x,y}} end end end s.set_tiles(t) \
        s.create_entity{name='biter-spawner',position={80,0},force='enemy'}.disabled_by_script=true \
        s.create_entity{name='medium-worm-turret',position={80,45},force='enemy'} \
        game.forces.enemy.set_evolution_factor(0.7,s) \
        for _,p in ipairs({{72,0},{76,0},{84,0},{88,0}}) do s.create_entity{name='biter-spawner',position=p,force='enemy'}.disabled_by_script=true end \
        e.insert{name='gun-turret',count=30} e.insert{name='piercing-rounds-magazine',count=1200} rcon.print(1)").await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 22, "radius": 40})).await?;
    println!("{case}: {started}");
    let how = started["first"]["method"].clone();
    // (The water is there to leave the nest no way but past the worm: dried as the worm's group is taken up, at a crawl, so no
    // walk is judged in between.)
    server.lua("game.speed=0.1 rcon.print(1)").await?;
    let turned = until(server, "the worm's group is taken", 60.0, "local j=storage.engineers[0].job if not (j and j.group and j.group[1] and j.group[1].valid and j.group[1].type=='turret') then rcon.print(tostring(j==nil)) return end \
        local s=game.surfaces[1] local t={} for _,p in pairs(s.find_tiles_filtered{area={{30,-50},{131,51}},name='water'}) do t[#t+1]={name='grass-1',position=p.position} end s.set_tiles(t) rcon.print('true')").await;
    check!(
        case,
        turned.is_ok(),
        "the clear goes on or ends: {turned:?}"
    );
    let end = ended(server, &mut feed, done, failed).await?;
    println!("{case}: {end}");
    for l in server.log().lines().filter(|l| l.contains("PS ")) {
        println!("defense/clear {l}");
    }
    let left = say(server, "rcon.print(game.surfaces[1].count_entities_filtered{force='enemy',type={'unit-spawner','turret'}})").await?;
    check!(
        case,
        how == json!("siege") && left == "0",
        "a siege, and all fall: {how}, {left} left: {end}"
    );
    Ok(())
}
