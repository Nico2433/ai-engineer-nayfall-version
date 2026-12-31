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

/// The walks of the defence jobs are judged like any: an ordered fortify past a pack that means death is refused as `place`
/// is, one it can beat is gone to, and a mend its own clock sends stays.
pub(super) async fn defence_walks(server: &Server) -> R<()> {
    let case = "defense/calmdefence";
    const X: &str = "rcon.print(math.floor(game.surfaces[1].find_entities_filtered{type='character'}[1].position.x))";
    const CLEAN: &str = "local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil local e=r.entity e.teleport({0,0}) e.health=e.max_health rcon.print(1)";
    let turrets = json!({"x": 80, "y": 0, "radius": 6, "turrets": 2, "walls": false});
    for (kind, count, goes) in [("medium-biter", 30, false), ("small-biter", 2, true)] {
        let mut feed = stage(server, kind, count, 40, 0).await?;
        modl(server, "local e=storage.engineers[0].entity e.insert{name='gun-turret',count=3} e.insert{name='firearm-magazine',count=60} rcon.print(1)").await?;
        if !goes {
            let placed = feed
                .game
                .tool("place", json!({"item": "gun-turret", "x": 80, "y": 0}))
                .await?;
            wait_ticks(server, 600).await?;
            feed.poll().await?;
            let said = format!(
                "{} {}",
                placed.error,
                feed.of("job_failed")
                    .last()
                    .map_or(String::new(), |e| e["data"].to_string())
            );
            check!(
                case,
                said.contains("sure death"),
                "scene: `place` there is refused: {said}"
            );
            modl(server, CLEAN).await?;
        }
        let answer = feed.game.tool("fortify", turrets.clone()).await?;
        wait_ticks(server, 900).await?;
        feed.poll().await?;
        let x = num(server, X).await?;
        let said = format!(
            "{:?} {} {} {}",
            answer.result,
            answer.error,
            feed.of("job_done")
                .last()
                .map_or(String::new(), |e| e["data"].to_string()),
            feed.of("job_failed")
                .last()
                .map_or(String::new(), |e| e["data"].to_string())
        );
        let stands = num(
            server,
            "rcon.print(game.surfaces[1].count_entities_filtered{name='gun-turret'})",
        )
        .await?;
        println!("{case}: fortify past {count} {kind}: x {x}, turrets {stands}");
        if goes {
            check!(
                case,
                x > 60.0 && stands > 0.0,
                "a pack it can beat: it goes: {x} {said}"
            );
        } else {
            check!(
                case,
                x < 20.0 && stands == 0.0 && said.contains("sure death"),
                "into sure death: refused, with why: {x} {said}"
            );
        }
    }
    // (A wall of ours bitten, 140 tiles off, the mend's own clock sending it. It looks at the spot before it leaves; the pack turns up
    // across its way once it has left.)
    let _feed = stage(server, "small-biter", 0, 0, 0).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity e.insert{name='repair-pack',count=5} \
        local w=e.surface.create_entity{name='stone-wall',position={140,0},force=e.force} mod('core.built').add(r,w) w.health=100 mod('guard_places').damaged(w) rcon.print(1)").await?;
    for (kind, count, goes) in [("medium-biter", 30, false), ("small-biter", 2, true)] {
        modl(server, "for _,u in pairs(storage.foes or {}) do if u.valid then u.destroy() end end storage.foes={} local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil r.rests=nil \
            r.entity.teleport({0,0}) r.defense.next_repair=nil rcon.print(1)").await?;
        let sent = modl(server, "local r=storage.engineers[0] mod('combat.mend').look() rcon.print(r.job and r.job.kind or 'nothing')").await?;
        check!(
            case,
            sent.trim() == "repair",
            "scene: the mend sets out by its own clock: {sent}"
        );
        server
            .until(
                &format!("{case}: the mend is on its way"),
                30.0,
                async || Ok((num(server, X).await? > 10.0).then_some(())),
            )
            .await?;
        foes(server, kind, count, 80, 0).await?;
        wait_ticks(server, 900).await?;
        let x = num(server, X).await?;
        println!("{case}: mend, {count} {kind} on its way: x {x}");
        if goes {
            check!(case, x > 120.0, "a pack it can beat: it goes on: {x}");
        } else {
            check!(case, x < 70.0, "its own work turns back: {x}");
        }
    }
    // (A lone biter on the building, no gun to meet it with: the mend stays, and goes soon after that biter is gone, not half a minute on.)
    let _feed = stage(server, "small-biter", 0, 0, 0).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface r.rests=nil e.get_inventory(defines.inventory.character_armor).clear() e.insert{name='repair-pack',count=5} \
        local t=s.create_entity{name='storage-chest',position={8.5,0.5},force=e.force} mod('core.built').add(r,t) t.health=300 mod('guard_places').damaged(t) \
        local b=s.create_entity{name='medium-biter',position={8,3},force='enemy'} b.destructible=false b.commandable.set_command{type=defines.command.attack,target=t,distraction=defines.distraction.none} storage.t_biter=b \
        mod('combat.mend').look() rcon.print(1)").await?;
    wait_ticks(server, 90).await?;
    let health = num(
        server,
        "rcon.print(game.surfaces[1].find_entities_filtered{name='storage-chest'}[1].health)",
    )
    .await?;
    let stayed = modl(server, "local r=storage.engineers[0] storage.t_biter.destroy() rcon.print(r.job and r.job.kind or 'none')").await?;
    check!(
        case,
        stayed.trim() == "none" && health < 300.0,
        "scene: it stayed back from the biter: {stayed} {health}"
    );
    wait_ticks(server, 900).await?;
    let mended = num(server, "local t=game.surfaces[1].find_entities_filtered{name='storage-chest'}[1] rcon.print(t.health==t.max_health and 1 or 0)").await?;
    check!(
        case,
        mended == 1.0,
        "the biter dead, it is mended within 15 s: {mended}"
    );
    Ok(())
}

/// An errand of the kit's or the upkeep's that stayed back from a danger sets out again soon after it is gone.
pub(super) async fn errand_waits(server: &Server) -> R<()> {
    let case = "defense/calmerrand";
    // (What the chest holds, what it is to the engineer, whether a turret stands dry and the upkeep alone is at work.)
    let errands = [
        (
            "refill",
            "{{'submachine-gun',1},{'firearm-magazine',200}}",
            "kit",
            false,
            (60, 40),
        ),
        ("restock", "{{'gun-turret',20}}", "kit", false, (60, 40)),
        ("upkeep", "{{'iron-plate',200}}", "storage", true, (40, 28)),
        // (A worm's reach over the straight way to the chest, the way round it free: the walk's to go round, pack or none.)
        (
            "upkeep round a worm",
            "{{'iron-plate',200}}",
            "storage",
            true,
            (40, 28),
        ),
    ];
    // (Where the chest is, armed as usual, and the pack: thirty medium biters across the way once it has left, gone after so many
    // ticks more than it takes to turn back. None: a lone small biter at the chest from the start.)
    let variants = [
        (20, false, None),
        (40, false, None),
        (0, false, Some(120)),
        (0, false, Some(6000)),
        (20, true, None),
    ];
    const LEFT: &str = "rcon.print(game.surfaces[1].find_entities_filtered{name='steel-chest'}[1].get_item_count())";
    const AT: &str =
        "rcon.print(game.surfaces[1].find_entities_filtered{type='character'}[1].position.x)";
    const OUT: &str = "local j=storage.engineers[0].job rcon.print(j and (j.defense=='kit' or j.defense=='upkeep') and 'out' or '')";
    const TRIPS: &str = "local n=0 for _,l in ipairs(storage.job_log or {}) do if l:find(' start upkeep ') or l:find(' start kit ') then n=n+1 end end rcon.print(n)";
    let _feed = stage(server, "small-biter", 0, 0, 0).await?;
    let mut bad = Vec::new();
    for (what, items, role, dry, (far, foe)) in errands {
        for (x, armed, pack) in variants {
            let worm = what == "upkeep round a worm";
            if worm && (armed || pack != Some(120)) {
                continue;
            }
            let x = if pack.is_some() { far } else { x };
            super::super::holds::field(server, "").await?;
            // (Armed for the refill and the upkeep: a few rounds, so there is something to fetch.)
            let rounds = if what == "restock" { 200 } else { 3 };
            let gun = if armed {
                format!(
                    "e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count={rounds}}} "
                )
            } else {
                String::new()
            };
            let items = if armed && what == "refill" {
                "{{'firearm-magazine',200}}"
            } else {
                items
            };
            let turret = if dry {
                "local t=s.create_entity{name='gun-turret',position={-4,0},force=e.force} mod('core.built').add(r,t) "
            } else {
                ""
            };
            let kit = !dry;
            let biter = if pack.is_some() {
                ""
            } else {
                "local b=s.create_entity{name='small-biter',position={c.position.x,3},force='enemy'} b.destructible=false b.commandable.set_command{type=defines.command.attack,target=c,distraction=defines.distraction.none} storage.foes={b} "
            };
            modl(server, &format!(
                "local r=storage.engineers[0] local e=r.entity local s=e.surface storage.job_log=nil mod('crafts').cancel(r,'all') e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} r.memory=nil r.rests=nil storage.keep_busy={{}} storage.foes={{}} {gun}{turret}\
                 local c=s.create_entity{{name='steel-chest',position={{{x}.5,0.5}},force=e.force}} c.destructible=false for _,i in ipairs({items}) do c.insert{{name=i[1],count=i[2]}} end mod('memory').designate(r,c,'{role}',{{}}) \
                 {biter}game.speed=1 r.defense={{kit_on={kit}}} rcon.print(1)"
            ))
            .await?;
            if worm {
                let straight = modl(server, "local r=storage.engineers[0] local s=r.entity.surface storage.worm=s.create_entity{name='medium-worm-turret',position={20,26},force='enemy'} storage.worm.destructible=false r.entity.force.chart(s,{{-64,-64},{96,64}}) local m=mod('knowledge.calm').may(r.entity,{x=40.5,y=0.5},'work') rcon.print(tostring(m.go)..' '..tostring(m.code))").await?;
                check!(
                    case,
                    straight.trim() == "true risky",
                    "the worm is on the straight way: {straight}"
                );
            }
            let held = num(server, LEFT).await?;
            if let Some(stays) = pack {
                let out = server
                    .until(&format!("{case}: {what}: on its way"), 40.0, async || {
                        Ok((num(server, AT).await? > 6.0).then_some(()))
                    })
                    .await;
                if out.is_err() {
                    let why = modl(server, "local r=storage.engineers[0] local d=r.defense rcon.print(serpent.line({job=r.job and r.job.describe,log=storage.job_log,next=d.next_upkeep,skips=d.skips,short=d.short and d.short.why,tick=game.tick,x=r.entity.position.x},{comment=false}))").await?;
                    bad.push(format!("{what} {x} pack {pack:?}: never set out {why}"));
                    continue;
                }
                foes(server, "medium-biter", 30, foe, 0).await?;
                server.lua("game.speed=5 rcon.print(1)").await?;
                server
                    .until(&format!("{case}: {what}: turned back"), 60.0, async || {
                        Ok(modl(server, OUT).await?.trim().is_empty().then_some(()))
                    })
                    .await?;
                wait_ticks(server, stays).await?;
            } else {
                server.lua("game.speed=5 rcon.print(1)").await?;
                wait_ticks(server, 900).await?;
            }
            let went = num(server, LEFT).await? < held;
            let trips = modl(server, TRIPS).await?.trim().to_string();
            modl(server, "for _,u in pairs(storage.foes) do if u.valid then u.destroy() end end rcon.print(1)").await?;
            let mut took = 0.0;
            if !went {
                let from = num(server, "game.speed=20 rcon.print(game.tick)").await?;
                let done = server
                    .until(&format!("{case}: {what} {x}: taken"), 150.0, async || {
                        Ok((num(server, LEFT).await? < held).then_some(()))
                    })
                    .await;
                took = if done.is_ok() {
                    num(server, "rcon.print(game.tick)").await? - from
                } else {
                    -1.0
                };
                server.lua("game.speed=5 rcon.print(1)").await?;
            }
            if worm {
                modl(server, "storage.worm.destroy() rcon.print(1)").await?;
            }
            println!(
                "MEASURE\t{what} {x} armed {armed} pack {pack:?}: went with it there {went}, else {took} ticks after it was gone; trips {trips}"
            );
            // (A lone biter keeps the errand from being planned at all: its own looks come round in under 30 s.)
            let most = if pack.is_some() { 900.0 } else { 1800.0 };
            // (With the pack standing there it asks before it goes: it sets out at first, and after each rest calm gave the place.)
            if pack == Some(6000) && trips.parse::<u32>().is_ok_and(|n| n > 3) {
                bad.push(format!("{what} {x} pack {pack:?}: set out {trips} times"));
            }
            if !went && !(0.0..=most).contains(&took) {
                bad.push(format!(
                    "{what} {x} armed {armed} pack {pack:?}: {took} ticks"
                ));
            }
        }
    }
    check!(
        case,
        bad.is_empty(),
        "each sets out again soon after the danger is gone: {bad:?}"
    );
    Ok(())
}
