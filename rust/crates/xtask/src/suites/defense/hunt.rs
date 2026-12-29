//! The hunt after a shelling: what is biting on the way is shot at, and a swarm it can't meet isn't walked into. `CASE=hunt`.

use super::*;

/// The engineer at the middle, armed, hunting one biter that stands 200 tiles east; `swarm` of `kind` `from` tiles east of it.
async fn hunting(server: &Server, swarm: u32, kind: &str, from: u32, extra: &str) -> R<()> {
    ground::cleared(
        server,
        "{'heavy-armor',1},{'submachine-gun',1},{'piercing-rounds-magazine',200}",
        [90, 90, 91, 91],
    )
    .await?;
    server
        .mod_lua(&format!(
            "storage.goals={{}} local r=storage.engineers[0] local e=r.entity local s=e.surface \
             s.request_to_generate_chunks({{150,0}},6) s.force_generate_chunk_requests() \
             for _,x in pairs(s.find_entities_filtered{{area={{{{-20,-40}},{{260,40}}}}}}) do if x~=e and x.type~='character' then x.destroy() end end \
             local t={{}} for x=-20,260 do for y=-40,40 do t[#t+1]={{name='grass-1',position={{x,y}}}} end end s.set_tiles(t) \
             local far=s.create_entity{{name='small-biter',position={{200,0}},force='enemy'}} far.disabled_by_script=true \
             for i=1,{swarm} do s.create_entity{{name='{kind}',position={{{from}+(i%6)*1.5,-12+math.floor(i/6)*1.5}},force='enemy'}} end {extra} \
             mod('jobs').start(r,'clear',{{stage='hunt',hunt_from={{x=200,y=0}},since=game.tick,groups={{}},all={{}},total=0,spawners=0,methods={{}},placed=0,recovered=0,lost=0,ammo_used=0,flares=1,describe='hunting what is left'}}) rcon.print(1)"
        ))
        .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(())
}

/// The engineer at the middle, armed, waiting after a shelling, with 5 biters that stand 10 tiles off.
async fn guarding(server: &Server) -> R<()> {
    hunting(server, 0, "small-biter", 10, "").await?;
    server
        .mod_lua(
            "local r=storage.engineers[0] local s=game.surfaces[1] mod('jobs').cancel(r) r.entity.teleport({0,0}) \
             for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
             for i=1,5 do local u=s.create_entity{name='small-biter',position={10,i-3},force='enemy'} u.disabled_by_script=true end \
             mod('jobs').start(r,'clear',{stage='guard',guard_since=game.tick,quiet_since=game.tick,group={},groups={},all={},total=0,spawners=0,methods={},placed=0,recovered=0,lost=0,ammo_used=0,flares=1,describe='waiting by the guns'}) rcon.print(1)",
        )
        .await?;
    Ok(())
}

/// The engineer's health, the swarm left and the farthest east it was seen, after `ticks`.
async fn after(server: &Server, ticks: u64) -> R<(f64, f64, f64)> {
    let start = num_mod(server, "rcon.print(game.tick)").await?;
    let mut said = String::new();
    let mut east = f64::MIN;
    server
        .until("the fight", 90.0, async || {
            said = server
                .mod_lua("local e=storage.engineers[0].entity local alive=e and e.valid \
                          local n=game.surfaces[1].count_entities_filtered{force='enemy',type='unit',area={{-80,-80},{150,80}}} \
                          rcon.print(game.tick..' '..(alive and e.health or 0)..' '..n..' '..(alive and e.position.x or 0))")
                .await?;
            let v: Vec<f64> = said.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() == 4 {
                east = east.max(v[3]);
            }
            Ok((v.len() == 4 && (v[0] >= start + ticks as f64 || v[1] == 0.0)).then(|| (v[1], v[2], east)))
        })
        .await
        .map_err(|e| format!("{e}: {said}"))
}

pub(super) async fn hunt(server: &Server) -> R<()> {
    let case = "defense/hunt";
    // A few in the way: it shoots them as it goes, and is hardly touched.
    hunting(server, 14, "small-biter", 12, "").await?;
    let (health, left, x) = after(server, 900).await?;
    check!(
        case,
        left == 0.0 && health > 150.0,
        "14 small biters on the way to the hunted one: {left} left, health {health}, at x {x}"
    );
    // A swarm it can't meet on foot, out of the turrets' reach: it stays with its turrets and doesn't go out to them. (Medium ones:
    // with everything researched, 90 small biters are met, and were, awake and with no turrets.)
    hunting(
        server,
        90,
        "medium-biter",
        34,
        "for _,u in pairs(s.find_entities_filtered{force='enemy',type='unit'}) do u.disabled_by_script=true end \
         for i=0,5 do local t=s.create_entity{name='gun-turret',position={-6,-10+i*4},force=e.force} t.insert{name='piercing-rounds-magazine',count=100} end",
    )
    .await?;
    let (health, left, x) = after(server, 900).await?;
    // (Where it ends says nothing: one that walked out is called back by the alarm once its turrets no longer cover it.)
    let job = server
        .mod_lua("local j=storage.engineers[0].job rcon.print(j and (j.kind..' '..tostring(j.stage)) or 'none')")
        .await?;
    println!("hunt among the turrets: farthest x {x}, {left} left, job {job}");
    check!(
        case,
        health > 0.0 && x < 6.0 && job.trim() == "clear hunt",
        "90 medium biters on the way, turrets behind: it hunts on from among them, health {health}, farthest x {x}, {left} left, job {job}"
    );
    // Waiting by the guns after the shells: with a gun in hand and biters in its range, it fires too.
    guarding(server).await?;
    let (health, left, _) = after(server, 300).await?;
    check!(
        case,
        left == 0.0 && health > 200.0,
        "5 biters in the gun's range while it waits by the guns: {left} left, health {health}"
    );
    // With nothing to load the gun with, it says which gun has nothing and why.
    server
        .mod_lua("mod('jobs').cancel(storage.engineers[0]) rcon.print(1)")
        .await?;
    let mut feed = Feed::new(server.game("defense-test"));
    feed.poll().await?;
    hunting(
        server,
        0,
        "small-biter",
        12,
        "e.get_inventory(defines.inventory.character_ammo).clear() e.get_main_inventory().remove{name='piercing-rounds-magazine',count=1000}",
    )
    .await?;
    let seen = tool(&feed, "observe", json!({})).await?;
    check!(
        case,
        seen.to_string()
            .contains("submachine-gun (no ammo held for it)"),
        "observe says why the gun is empty: {}",
        seen
    );
    feed.until(server, "the hunt without ammo", 30.0, |f| {
        !f.of("job_done").is_empty() || !f.of("job_failed").is_empty()
    })
    .await?;
    let said = format!("{:?} {:?}", feed.of("job_done"), feed.of("job_failed"));
    check!(
        case,
        said.contains(
            "no loaded gun to hunt the 1 units left: submachine-gun (no ammo held for it)"
        ),
        "it names the gun and what it lacks: {said}"
    );
    server
        .mod_lua("mod('jobs').cancel(storage.engineers[0]) rcon.print(1)")
        .await?;
    ground::cleared(server, "", [90, 90, 91, 91]).await?;
    server.mod_lua("storage.goals={} rcon.print(1)").await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}
