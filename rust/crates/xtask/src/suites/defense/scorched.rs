use super::*;

/// Acid a dead worm left, or a fire of nobody's: no enemy on the map, so no hit is an attack. Watched every tick: how long it
/// stands in it, its lowest health, and how often it turns back on its own steps.
async fn pool(server: &Server, fires: &str) -> R<()> {
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,f in pairs(s.find_entities_filtered{{type='fire'}}) do f.destroy() end \
             e.health=e.max_health local p=e.position {fires} \
             storage.pool={{t=0,inside=0,out=-1,back=0,low=e.health}} script.on_nth_tick(1,function() local a=storage.pool \
             if not (e and e.valid) then a.low=0 return end a.t=a.t+1 a.low=math.min(a.low,e.health) \
             local p,l=e.position,a.last a.last={{x=p.x,y=p.y}} \
             if s.count_entities_filtered{{type='fire',position=p,radius=1.6}}>0 then a.inside=a.inside+1 a.out=-1 elseif a.out<0 then a.out=a.t end \
             if l and a.out<0 then local dx,dy=p.x-l.x,p.y-l.y if dx*dx+dy*dy>0.0004 then \
             if a.way and dx*a.way.x+dy*a.way.y<0 then a.back=a.back+1 end a.way={{x=dx,y=dy}} end end end) rcon.print(1)"
        ))
        .await?;
    Ok(())
}

/// (Ten seconds: standing in it, the old way, it lost most of its health or died.)
async fn watched(server: &Server, case: &str, what: &str, most: f64) -> R<()> {
    wait_ticks(server, 600).await?;
    let r = server
        .lua_json("script.on_nth_tick(1,nil) for _,f in pairs(game.surfaces[1].find_entities_filtered{type='fire'}) do f.destroy() end rcon.print(helpers.table_to_json(storage.pool))")
        .await?;
    let n = |k: &str| r[k].as_f64().unwrap_or(-1.0);
    let after = server
        .mod_lua("local r=storage.engineers[0] rcon.print(tostring(r.defense and r.defense.calm_until)..' '..tostring(r.job and r.job.defense))")
        .await?;
    println!(
        "{case}: {what}: {} ticks in it, out at {}, lowest health {:.0}, steps back {}",
        n("inside"),
        n("out"),
        n("low"),
        n("back")
    );
    check!(
        case,
        n("inside") <= most && n("out") >= 0.0 && n("low") >= 150.0 && n("back") == 0.0,
        "{what}: out of it and not back and forth in it: {r}"
    );
    check_eq!(
        case,
        after.trim(),
        "nil nil",
        "{what}: no calm after it, no flight left over"
    );
    Ok(())
}

const PUDDLE: &str = "for dx=-1,1 do for dy=-1,1 do s.create_entity{name='acid-splash-fire-worm-big',position={p.x+dx,p.y+dy},force='enemy'} end end";

pub(super) async fn scorched(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/acidstand";
    let items = "{'iron-plate',40}";
    stage(server, (-150.0, -150.0), items).await?;
    server
        .mod_lua("local r=storage.engineers[0] mod('jobs').cancel(r) r.job,r.corpse=nil,nil r.defense.calm_until=nil rcon.print(1)")
        .await?;
    feed.poll().await?;
    let told = feed.count("engineer_attacked");

    pool(server, PUDDLE).await?;
    watched(server, case, "idle", 90.0).await?;

    stage(server, (-150.0, -150.0), items).await?;
    // (A job standing still at its craft: set aside for the step out, and gone on with.)
    server
        .mod_lua("mod('jobs').start(storage.engineers[0],'craft',{recipe='iron-gear-wheel',count=20}) rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    pool(server, PUDDLE).await?;
    watched(server, case, "crafting", 90.0).await?;
    feed.until(server, "the craft goes on", 60.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    check_eq!(
        case,
        num(
            server,
            &format!("rcon.print({E}.get_item_count('iron-gear-wheel'))")
        )
        .await?,
        20.0,
        "gears crafted"
    );

    stage(server, (-150.0, -150.0), items).await?;
    feed.game.tool("stop", json!({})).await?;
    pool(server, PUDDLE).await?;
    watched(server, case, "after a Stop", 90.0).await?;
    check_eq!(
        case,
        server
            .mod_lua(
                "local r=storage.engineers[0] rcon.print(tostring(mod('stopped').holds(r,'sally')))"
            )
            .await?
            .trim(),
        "true",
        "the Stop still holds"
    );

    // Wide, and it starts off its middle: all the way out of it, not to and fro inside. (The far edge is 15 tiles off, walked
    // slowed; standing, the old way, it was in it all 600 ticks.)
    stage(server, (-150.0, -150.0), items).await?;
    pool(
        server,
        "for i=0,14 do for j=0,12 do s.create_entity{name='acid-splash-fire-worm-big',position={p.x-8+i*1.5,p.y-9+j*1.5},force='enemy'} end end",
    )
    .await?;
    watched(server, case, "a wide pool", 330.0).await?;

    // A thin spot with thick acid all round: it goes through the ring, not back to the thin spot at every look.
    stage(server, (-150.0, -150.0), items).await?;
    pool(
        server,
        "s.create_entity{name='acid-splash-fire-worm-big',position=p,force='enemy'} for i=0,23 do local a=i*math.pi/12 for r=3,5 do \
         s.create_entity{name='acid-splash-fire-worm-big',position={p.x+r*math.cos(a),p.y+r*math.sin(a)},force='enemy'} end end",
    )
    .await?;
    watched(server, case, "ringed", 240.0).await?;

    feed.poll().await?;
    check_eq!(
        case,
        feed.count("engineer_attacked"),
        told,
        "nothing told: it isn't an attack"
    );

    // Bitten on its way out: a flight like any other, told, with no step out left under it.
    stage(server, (-150.0, -150.0), items).await?;
    pool(server, PUDDLE).await?;
    wait_ticks(server, 20).await?;
    let got = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local was=r.job and r.job.out \
             local u=e.surface.create_entity{name='small-biter',position={e.position.x+12,e.position.y},force='enemy'} u.disabled_by_script=true \
             e.damage(2,game.forces.enemy,'physical',u) local j=r.job \
             rcon.print(tostring(was)..' '..tostring(j and j.kind)..' '..tostring(j and j.out)..' '..tostring(j and j.aside and j.aside.out)) u.destroy()",
        )
        .await?;
    server
        .lua("script.on_nth_tick(1,nil) for _,f in pairs(game.surfaces[1].find_entities_filtered{type='fire'}) do f.destroy() end rcon.print(1)")
        .await?;
    check_eq!(
        case,
        got.trim(),
        "true evade nil nil",
        "stepping out, what it is at after a bite, still only stepping out, a step out under it"
    );
    feed.until(server, "the bite told", 30.0, |f| {
        f.count("engineer_attacked") > told
    })
    .await?;
    Ok(())
}
