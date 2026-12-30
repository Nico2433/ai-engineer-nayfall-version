//! Whose ground: what defence leaves standing (fortify's turrets and walls, turrets dropped in a fight, a siege's walls) keeps off
//! the ground a goal has planned but not built; with no room outside it, the turrets go there all the same, and that is said.
//! `CASE=ground`.

use super::*;

/// Nothing but the engineer, at the middle, with `gear`; then one goal holding `box` (`left, top, right, bottom`).
pub(super) async fn cleared(server: &Server, gear: &str, claim: [i32; 4]) -> R<()> {
    let [l, t, r, b] = claim;
    let goal = "storage.goals={[0]={next=101,list={{id='g100',item='iron-gear-wheel',status='ACTIVE',surface=s.name,origin='PLAYER',trace={},tasks={}, \
                hung={boxes={{left_top={x=L,y=T},right_bottom={x=R,y=B}}}}}}}} mod('goals').touch(storage.goals[0].list[1],0)"
        .replace("x=L,y=T", &format!("x={l},y={t}"))
        .replace("x=R,y=B", &format!("x={r},y={b}"));
    server
        .mod_lua(&format!(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.defense={{kit_on=false}} storage.sally=nil \
             for _,x in pairs(s.find_entities_filtered{{area={{{{-120,-120}},{{120,120}}}}}}) do if x.valid and x~=e and x.type~='character' and (x.force.name=='enemy' or x.force==e.force) then x.destroy() end end \
             for _,x in pairs(s.find_entities_filtered{{area={{{{-40,-40}},{{40,40}}}},type={{'tree','simple-entity','cliff'}}}}) do x.destroy() end \
             e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health for _,g in ipairs({{{gear}}}) do e.insert{{name=g[1],count=g[2]}} end \
             {goal} rcon.print(1)"
        ))
        .await?;
    Ok(())
}

/// How many of the engineer's `types` stand on the box, and how many in all.
async fn standing(server: &Server, types: &str, claim: [i32; 4]) -> R<(usize, usize)> {
    let [l, t, r, b] = claim;
    let said = server
        .mod_lua(&format!(
            "local e=storage.engineers[0].entity local s=e.surface \
             rcon.print(s.count_entities_filtered{{type={types},force=e.force,area={{{{{l},{t}}},{{{r},{b}}}}}}}..' '..s.count_entities_filtered{{type={types},force=e.force}})"
        ))
        .await?;
    let mut n = said
        .split_whitespace()
        .filter_map(|x| x.parse::<usize>().ok());
    match (n.next(), n.next()) {
        (Some(on), Some(all)) => Ok((on, all)),
        _ => Err(format!("[defense/ground] counting {types}: {said}")),
    }
}

const RING: &str = "{'gun-turret',4},{'stone-wall',200},{'firearm-magazine',200}";

async fn fortify_here(server: &Server, feed: &mut Feed) -> R<Value> {
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 10, "turrets": 4, "walls": true}),
    )
    .await?;
    feed.until(server, "the fortify job", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    Ok(started)
}

pub(super) async fn ground(server: &Server, feed: &mut Feed) -> R<()> {
    // The goal's ground is the east side of the ring.
    let east = [4, -20, 24, 20];
    cleared(server, RING, east).await?;
    let started = fortify_here(server, feed).await?;
    let turrets = standing(server, "'ammo-turret'", east).await?;
    let walls = standing(server, "{'wall','gate'}", east).await?;
    check!(
        "defense/ground",
        turrets.0 == 0 && walls.0 == 0 && turrets.1 > 0 && walls.1 > 0,
        "fortify beside a planned goal: (turrets on its ground, in all) {turrets:?}, walls {walls:?}: {started}"
    );

    // The goal's ground is everything round: the turrets still go up, and it says where.
    let all = [-40, -40, 40, 40];
    cleared(server, RING, all).await?;
    let started = fortify_here(server, feed).await?;
    let turrets = standing(server, "'ammo-turret'", all).await?;
    check!(
        "defense/ground",
        turrets.1 > 0
            && started["note"]
                .as_str()
                .is_some_and(|n| n.contains("planned")),
        "no room outside the planned ground: turrets {turrets:?}, said: {started}"
    );

    // A ring mostly on planned ground: what fits outside it wouldn't hold, so the rest stand on it, and it says so. The ones with a
    // spot outside stay there.
    let most = [-6, -30, 30, 30];
    cleared(server, "{'gun-turret',8},{'firearm-magazine',200}", most).await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 10, "turrets": 8, "walls": false}),
    )
    .await?;
    feed.until(server, "the fortify job", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let turrets = standing(server, "'ammo-turret'", most).await?;
    check!(
        "defense/ground",
        turrets.1 >= 4
            && turrets.1 > turrets.0
            && started["note"]
                .as_str()
                .is_some_and(|n| n.contains("planned")),
        "a ring mostly on planned ground: turrets {turrets:?}, said: {started}"
    );

    // Turrets dropped in a fight and left there: off the goal's ground; all claimed, dropped all the same.
    for (claim, want) in [([1, -20, 20, 20], 0), (all, 2)] {
        cleared(server, "{'gun-turret',2},{'firearm-magazine',40}", claim).await?;
        server
            .mod_lua("local r=storage.engineers[0] rcon.print((mod('defense').h.drop_turrets(r,{x=10,y=0})))")
            .await?;
        let turrets = standing(server, "'ammo-turret'", claim).await?;
        check_eq!(
            "defense/ground",
            turrets,
            (want, 2),
            "dropped turrets (on the goal's ground, in all)"
        );
    }

    // Somebody standing where the first one goes: it goes beside them, though can_build alone still says yes there.
    cleared(
        server,
        "{'gun-turret',2},{'firearm-magazine',40}",
        [0, 0, 0, 0],
    )
    .await?;
    let got = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface local drop=mod('defense').h.drop_turrets \
             local _,put=drop(r,{x=10,y=0}) local at=put[1].position for _,t in ipairs(put) do t.destroy() end \
             e.insert{name='gun-turret',count=2} local other=s.create_entity{name='character',position=at,force=e.force} \
             local yes=mod('util').can_build(s,e.force,'gun-turret',at,0) local n=drop(r,{x=10,y=0}) \
             rcon.print(n..' '..s.count_entities_filtered{type='ammo-turret',area=other.bounding_box}..' '..tostring(yes)) other.destroy()",
        )
        .await?;
    check_eq!(
        "defense/ground",
        got.trim(),
        "2 0 true",
        "dropped turrets (in all, on somebody standing there, can_build there)"
    );

    // A siege's walls stay after it: none on the goal's ground.
    let ahead = [3, -1, 7, 6];
    cleared(
        server,
        "{'gun-turret',1},{'stone-wall',20},{'firearm-magazine',20}",
        ahead,
    )
    .await?;
    server
        .mod_lua(
            "local r=storage.engineers[0] local job={plan={n=1,turret='gun-turret',proto='gun-turret',tammo='firearm-magazine',each=5,gap=2.2},at={x=0,y=0}, \
             stand={x=r.entity.position.x,y=r.entity.position.y},first={x=30,y=0},siege={first={x=30,y=0}},placed=0,group={},methods={}} \
             mod('clear_walk').stages.siege_approach(r,job) rcon.print(1)",
        )
        .await?;
    let walls = standing(server, "'wall'", ahead).await?;
    check!(
        "defense/ground",
        walls.0 == 0 && walls.1 > 0,
        "a siege's walls (on the goal's ground, in all): {walls:?}"
    );
    // A fortified gun asked for where a goal is planned goes up beside it.
    let under = [8, -3, 14, 3];
    cleared(server, "{'artillery-turret',1}", under).await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    tool(feed, "fortify", json!({"x": 10, "y": 0, "artillery": true})).await?;
    feed.until(server, "the gun up", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let gun = standing(server, "'artillery-turret'", under).await?;
    check_eq!(
        "defense/ground",
        gun,
        (0, 1),
        "the gun (on the goal's ground, in all)"
    );
    cleared(server, "", [0, 0, 0, 0]).await?;
    server.mod_lua("storage.goals={} rcon.print(1)").await?;
    Ok(())
}
