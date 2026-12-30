//! Where the mod's own walks, trips and ghosts may go: `CASE=calmghost,wayedge,waybehind,waycrowd,waylost,wayorder,wayblock`.
use super::*;

/// A ghost under a worm's reach goes by who asks, like any way: the player's order unless it is sure death, the risk said; so
/// many there that the seconds make it death are refused, naming the worm; the mod's own work leaves one that takes three quarters.
pub(super) async fn ghost(server: &Server) -> R<()> {
    let case = "defense/calmghost";
    let mut feed = stage(server, "small-biter", 0, 0, 0).await?;
    server.lua("script.on_event(defines.events.on_entity_damaged,function(ev) if ev.entity.type=='character' then storage.hurt=(storage.hurt or 0)+ev.final_damage_amount end end) rcon.print(1)").await?;
    const REC: &str = "local r for _,id in ipairs(mod('util').engineer_order()) do r=r or storage.engineers[id] end local e=r.entity local s=e.surface ";
    // (A live worm 24 tiles past the ghosts' spot, the engineer out of its reach; `n` ghosts in the one cell.)
    let scene = |n: u32| {
        format!(
            "{REC}mod('jobs').cancel(r) r.job=nil for _,o in pairs(s.find_entities_filtered{{type={{'turret','fire','entity-ghost','container','projectile','stream','sticker'}}}}) do if o.valid then o.destroy() end end \
             e.teleport({{0,0}}) e.health=e.max_health e.destructible=true e.clear_items_inside() e.insert{{name='wooden-chest',count={n}}} e.force.chart(s,{{{{-100,-100}},{{100,100}}}}) \
             s.create_entity{{name='big-worm-turret',position={{60,0}},force='enemy'}} for i=0,{n}-1 do s.create_entity{{name='entity-ghost',inner_name='wooden-chest',position={{33.5+i%6,0.5+math.floor(i/6)}},force=e.force}} end \
             local v=mod('knowledge.calm').may(e,{{x=36,y=4}},'work',{{stay={n},back=true}}).v "
        )
    };
    // (At 85 in 100 of what it can take: an order goes, the mod's own work doesn't.)
    const HURT: &str = "e.health=math.min(e.max_health,v.damage/0.85-(v.pool-e.health)) v=mod('knowledge.calm').may(e,{x=36,y=4},'work',{stay=1,back=true}).v ";
    const TOLD: &str = "rcon.print(math.ceil(v.damage)..' '..math.floor(v.pool))";
    const CHESTS: &str =
        "rcon.print(game.surfaces[1].count_entities_filtered{name='wooden-chest'})";
    let build = json!({"x": 36, "y": 2, "radius": 5, "by_hand": true});

    let told = modl(server, &format!("{}{HURT}{TOLD}", scene(1))).await?;
    let figures: Vec<f64> = told
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    check!(
        case,
        figures.len() == 2 && figures[0] >= 0.75 * figures[1] && figures[0] < figures[1],
        "scene: three quarters or more, and survivable: {told}"
    );
    server.lua("storage.hurt=0 rcon.print(1)").await?;
    let went = feed.game.tool("build_ghosts", build.clone()).await?;
    wait_ticks(server, 420).await?;
    let built = num(server, CHESTS).await?;
    feed.poll().await?;
    let done = feed
        .of("job_done")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    let back = feed.game.tool("walk_to", json!({"x": 0, "y": 0})).await?;
    wait_ticks(server, 420).await?;
    let lost = server.lua("local c=game.surfaces[1].find_entities_filtered{type='character'}[1] rcon.print(math.floor(storage.hurt or 0)..' '..(c and math.floor(c.position.x) or 999))").await?;
    let lost: Vec<f64> = lost
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    println!(
        "{case}: foretold {} against {}, lost {}",
        figures[0],
        figures[1],
        lost.first().copied().unwrap_or(-1.0)
    );
    check!(
        case,
        went.ok && built == 1.0 && done.contains("risky way"),
        "an order: built, and the risk is said: {} {built} {done}",
        went.error
    );
    check!(
        case,
        back.ok && lost.len() == 2 && lost[0] > 0.0 && lost[0] <= figures[0] && lost[1] < 10.0,
        "it came out, having lost no more than foretold: {lost:?} against {}",
        figures[0]
    );

    let told = modl(server, &format!("{}{TOLD}", scene(30))).await?;
    let went = feed.game.tool("build_ghosts", build.clone()).await?;
    wait_ticks(server, 420).await?;
    feed.poll().await?;
    let done = feed
        .of("job_done")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    let said = format!("{:?} {} {done}", went.result, went.error);
    let built = num(server, CHESTS).await?;
    // (A second's stay and a ghost a 1/64: a big worm doesn't make 30 death.)
    check!(
        case,
        built == 30.0,
        "30 ghosts under a big worm are built ({told}): {built} {said}"
    );

    let death = scene(30).replace("big-worm-turret", "behemoth-worm-turret");
    let told = modl(server, &format!("{death}{TOLD}")).await?;
    let went = feed.game.tool("build_ghosts", build.clone()).await?;
    wait_ticks(server, 420).await?;
    feed.poll().await?;
    let done = feed
        .of("job_done")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    let said = format!("{:?} {} {done}", went.result, went.error);
    let built = num(server, CHESTS).await?;
    check!(
        case,
        built == 0.0 && said.contains("too dangerous there (behemoth-worm-turret)"),
        "under a behemoth they are death, and the worm is named ({told}): {built} {said}"
    );

    const WORK: &str = "local ok,why=pcall(mod('jobs').start,r,'ghosts',{x=36,y=2,radius=5,by_hand=true}) rcon.print(ok and 'started' or tostring(why))";
    let told = modl(server, &format!("{}{HURT}{TOLD}", scene(1))).await?;
    let first = modl(server, &format!("{REC}{WORK}")).await?;
    wait_ticks(server, 420).await?;
    let built = num(server, CHESTS).await?;
    check!(
        case,
        built == 0.0,
        "the mod's own work leaves it ({told}): {built} {first}"
    );
    modl(server, "for _,w in pairs(game.surfaces[1].find_entities_filtered{type={'turret','fire'},force='enemy'}) do w.destroy() end rcon.print(1)").await?;
    let then = modl(
        server,
        &format!("{REC}mod('jobs').cancel(r) r.job=nil {WORK}"),
    )
    .await?;
    wait_ticks(server, 420).await?;
    let built = num(server, CHESTS).await?;
    check!(
        case,
        built == 1.0,
        "the worm gone, it is built: {built} {then}"
    );
    Ok(())
}

/// A ghost 5 tiles past a worm's range is built: the margin over a range is 2.
pub(super) async fn edge(server: &Server) -> R<()> {
    let case = "defense/wayedge";
    let mut feed = stage(server, "big-worm-turret", 1, 47, 4).await?;
    modl(server, &format!(
        "local e={E} e.insert{{name='wooden-chest',count=1}} e.surface.create_entity{{name='entity-ghost',inner_name='wooden-chest',position={{1.5,1.5}},force=e.force}} rcon.print(1)"
    ))
    .await?;
    let _ = feed
        .game
        .tool(
            "build_ghosts",
            json!({"x": 1, "y": 1, "radius": 4, "by_hand": true}),
        )
        .await?;
    wait_ticks(server, 600).await?;
    feed.poll().await?;
    let built = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name='wooden-chest'})",
    )
    .await?;
    check!(case, built == 1.0, "it's out of the worm's reach: {built}");
    Ok(())
}

/// A walk of the mod's own to a quiet spot with biters between isn't begun.
pub(super) async fn behind_them(server: &Server) -> R<()> {
    let case = "defense/waybehind";
    stage(server, "medium-biter", 12, 30, 0).await?;
    let said = modl(
        server,
        "local r for _,id in ipairs(mod('util').engineer_order()) do r=r or storage.engineers[id] end \
         local ok,why=pcall(mod('job.jobs_walking').check_spot,r,{x=80,y=0}) rcon.print(ok and 'goes' or tostring(type(why)=='table' and why.message or why))",
    )
    .await?;
    check!(
        case,
        said.contains("too dangerous"),
        "the way counts, not only its end: {said}"
    );
    Ok(())
}

const ME: &str = "local r for _,id in ipairs(mod('util').engineer_order()) do r=r or storage.engineers[id] end local e=r.entity local s=e.surface ";

/// Its own work doesn't go among ten biters that would hurt it, though the count lets an armed body; a sally does.
pub(super) async fn crowd(server: &Server) -> R<()> {
    let case = "defense/waycrowd";
    stage(server, "small-biter", 12, 40, 0).await?;
    const ASK: &str = "local c=mod('knowledge.calm') local m,w=c.may(e,{x=40,y=0},'work'),c.may(e,{x=40,y=0},'work',{wins=true}) rcon.print(tostring(m.go)..' '..tostring(w.go))";
    let twelve = modl(
        server,
        &format!("{ME}e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} e.get_inventory(defines.inventory.character_guns).insert{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo).insert{{name='piercing-rounds-magazine',count=100}} {ASK}"),
    )
    .await?;
    let nine = modl(
        server,
        &format!("{ME}for i=1,3 do table.remove(storage.foes).destroy() end {ASK}"),
    )
    .await?;
    check!(
        case,
        twelve.trim() == "false true" && nine.trim() == "true true",
        "work, a sally: among twelve {twelve}, among nine {nine}"
    );
    Ok(())
}

/// A lost part on quiet ground behind a pack isn't gone for; one the other way is.
pub(super) async fn lost_behind(server: &Server) -> R<()> {
    let case = "defense/waylost";
    stage(server, "medium-biter", 8, 60, 0).await?;
    const LOSE: &str = "local m=s.create_entity{name='stone-furnace',position={X,0},force=e.force} mod('core.built').add(r,m) mod('knowledge.parts').bind(r.id,storage.works,m) m.die('enemy') \
        storage.keep_busy=storage.keep_busy or {} storage.keep_busy[r.id]=true local a=mod('auto.autopilot_rebuild').rebuild(r,{}) storage.keep_busy[r.id]=nil rcon.print(a and 'goes' or 'waits')";
    let setup = "s.request_to_generate_chunks({0,0},7) s.force_generate_chunk_requests() e.force.chart(s,{{-200,-200},{200,200}}) e.insert{name='stone-furnace',count=2} \
        local st=mod('auto.autopilot_core').state(r) st.home={x=0,y=0} st.fails=st.fails or {} storage.works={works=true,status='BUILT',owner=r.id,surface=s.name,parts={}} st.works=storage.works r.built=r.built or {} ";
    let behind = modl(server, &format!("{ME}{setup}{}", LOSE.replace('X', "140"))).await?;
    let other = modl(server, &format!("{ME}{}", LOSE.replace('X', "-60"))).await?;
    check!(
        case,
        behind.trim() == "waits" && other.trim() == "goes",
        "behind the pack it {behind}, the other way it {other}"
    );
    Ok(())
}

/// An order for what lies in its own chest past a worm is fetched where the way isn't sure death, though its own work wouldn't go.
pub(super) async fn order_past(server: &Server) -> R<()> {
    let case = "defense/wayorder";
    stage(server, "small-biter", 0, 0, 0).await?;
    let asked = modl(
        server,
        &format!("{ME}s.request_to_generate_chunks({{0,0}},7) s.force_generate_chunk_requests() e.force.chart(s,{{{{-200,-200}},{{200,200}}}}) \
            e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).clear() e.health=250 s.create_entity{{name='medium-worm-turret',position={{120,1}},force='enemy'}} \
            local from=s.create_entity{{name='iron-chest',position={{150,0}},force=e.force}} r.built=r.built or {{}} mod('core.built').add(r,from) from.insert{{name='steel-plate',count=200}} s.create_entity{{name='iron-chest',position={{4,4}},force=e.force}} \
            local c=mod('knowledge.calm') local w,o=c.may(e,from.position,'work'),c.may(e,from.position,'order') rcon.print(tostring(w.go)..' '..tostring(o.go)..' '..math.floor(w.v.damage)..' of '..math.floor(w.v.pool))"),
    )
    .await?;
    println!("{case}: {asked}");
    check!(
        case,
        asked.starts_with("false true"),
        "scene: work, order: {asked}"
    );
    let mut said = String::new();
    for _ in 0..30 {
        said = modl(
            server,
            &format!("{ME}local ok,why=pcall(mod('jobs').start,r,'insert',{{x=4.5,y=4.5,item='steel-plate',count=60,external=true}}) rcon.print(ok and 'fetches' or tostring(type(why)=='table' and why.message or why))"),
        )
        .await?;
        // (The base is still being looked through: asked again.)
        if !said.contains("looking through") {
            break;
        }
        wait_ticks(server, 30).await?;
    }
    check!(case, said.trim() == "fetches", "the order: {said}");
    Ok(())
}

/// A block whose ghosts weren't built for enemies on the way waits for them, says so once, and doesn't give up.
pub(super) async fn block_waits(server: &Server) -> R<()> {
    let case = "defense/wayblock";
    stage(server, "medium-biter", 8, 40, 0).await?;
    let got = modl(
        server,
        &format!("{ME}e.insert{{name='stone-wall',count=20}} local ghosts,todo={{}},{{}} for k=0,9 do local p={{x=80.5+k,y=0.5}} ghosts[#ghosts+1]=s.create_entity{{name='entity-ghost',inner_name='stone-wall',position=p,force=e.force}} todo[#todo+1]={{name='stone-wall',position=p,dir=0}} end \
            local b={{id=99,engineer=r.id,goal='iron-gear-wheel',phase='build',tries=5,left_at=10,ghosts=ghosts,todo=todo,ghost_t={{}},started=game.tick}} local g,notes=mod('ui.gui'),{{}} local note=g.note g.note=function(_,t) notes[#notes+1]=t end \
            for i=1,2 do if b.phase=='build' then b.tries,b.tried=5,nil mod('production.block_parts').build(b,r) mod('jobs').cancel(r) r.job=nil end end g.note=note rcon.print(b.phase..' '..#notes..' '..tostring(notes[1]))"),
    )
    .await?;
    println!("{case}: {got}");
    check!(
        case,
        got.starts_with("build 1 The iron-gear-wheel block waits, enemies are on the way to it: "),
        "it waits for them, and says so once: {got}"
    );
    Ok(())
}
