use super::*;

/// Making better turret ammo waits while something destroyed is to be put back, and while a guard turret is missing.
pub(super) async fn upgrade_holds(server: &Server) -> R<()> {
    let case = "defense/upgradeholds";
    let _feed = kitnext::world(server).await?;
    // Weak turrets, plates and furnaces for better rounds, nothing else to do.
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor-mk2'}} \
             e.insert{{name='iron-plate',count=400}} e.insert{{name='copper-plate',count=200}} e.insert{{name='coal',count=20}} e.insert{{name='stone-furnace',count=2}} \
             storage.weak={{}} for i,p in ipairs({{{{-4,3}},{{-4,-3}}}}) do local t=s.create_entity{{name='gun-turret',position=p,force='player'}} t.insert{{name='firearm-magazine',count=11}} storage.weak[i]=t end \
             r.auto=r.auto or {{fails={{}},skip={{}},skipped={{}}}} r.defense=r.defense or {{}} rcon.print(1)"
        ),
    )
    .await?;
    // The reason as keep-busy reads it, and what two looks of the upkeep's start under it; what was started, undone again.
    let look = async || -> R<String> {
        modl(server, "storage.engineers[0].auto.ammo_at=0 rcon.print(1)").await?;
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e={E} local d=r.defense mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end \
                 local up=mod('combat.ammo_upgrade') d.choice=nil d.smelting_till=nil d.next_better=0 up.upgrade(r,e,storage.weak) for _=1,2 do if d.choice then d.next_better=0 up.upgrade(r,e,storage.weak) end end \
                 local out=r.job and tostring(r.job.describe) or (e.crafting_queue_size>0 and 'crafting') or 'nothing' \
                 mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil \
                 rcon.print(tostring(r.auto.ammo_waits)..' | '..out)"
            ),
        )
        .await
        .map(|out| out.trim().to_string())
    };
    let quiet = look().await?;
    check!(
        case,
        quiet.starts_with("nil | ") && !quiet.ends_with("| nothing"),
        "with all quiet it starts: {quiet}"
    );
    println!("upgradeholds, all quiet: {quiet}");
    // While a step of keep-busy's has something fetched, no parts are fetched for rounds that would then not be made of it.
    modl(server, "storage.engineers[0].crafts={trip={x={['iron-plate']={n=400,till=game.tick+36000}}}} rcon.print(1)").await?;
    let trip = look().await?;
    check!(
        case,
        trip.starts_with("nil | ") && trip.ends_with("| nothing"),
        "it waits for a trip's end: {trip}"
    );
    // A goal's belt is destroyed.
    modl(
        server,
        "local r=storage.engineers[0] local s=r.entity.surface storage.goal={id='g999',status='COMPLETE',surface=s.name,item='x',origin='PLAYER',tasks={},trace={},evaluated=game.tick+1000000} \
         storage.goals=storage.goals or {} storage.goals[0]=storage.goals[0] or {list={}} table.insert(storage.goals[0].list,storage.goal) \
         local belt=s.create_entity{name='transport-belt',position={0.5,40.5},force='player'} mod('parts').bind(0,storage.goal,belt) belt.die('enemy') rcon.print(1)",
    )
    .await?;
    let lost = look().await?;
    check_eq!(
        case,
        lost.trim(),
        "something destroyed is to be put back | nothing",
        "it waits for the rebuilding"
    );
    // What nobody will put back holds nothing: a paused goal's belt, and the works' belt with the autopilot off.
    modl(server, "storage.goal.status='PAUSED' rcon.print(1)").await?;
    let paused = look().await?;
    modl(
        server,
        "local r=storage.engineers[0] local s=r.entity.surface storage.goal.status='CANCELLED' storage.goal.lost=nil \
         r.auto.works={works=true,status='BUILT',owner=0,surface=s.name,parts={}} \
         local belt=s.create_entity{name='transport-belt',position={2.5,40.5},force='player'} mod('parts').bind(0,r.auto.works,belt) belt.die('enemy') rcon.print(1)",
    )
    .await?;
    let off = look().await?;
    println!("upgradeholds, paused goal: {paused}; works with the autopilot off: {off}");
    for (what, got) in [("a paused goal", &paused), ("the autopilot off", &off)] {
        check!(
            case,
            got.starts_with("nil | ") && !got.ends_with("| nothing"),
            "{what}: nothing is put back, so it doesn't wait: {got}"
        );
    }
    // With the autopilot on it will be put back.
    modl(
        server,
        "storage.keep_busy=storage.keep_busy or {} storage.keep_busy[0]=true rcon.print(1)",
    )
    .await?;
    let on = look().await?;
    check!(
        case,
        on.starts_with("something destroyed is to be put back | "),
        "the autopilot on: it waits for the rebuilding: {on}"
    );
    // Put back; a guard turret is missing where the pollution reaches a nest.
    modl(
        server,
        "local r=storage.engineers[0] storage.goal.status='CANCELLED' storage.goal.lost=nil r.auto.works=nil \
         r.auto.opened=true r.auto.home={x=0,y=0} r.pollution={surface=r.entity.surface_index,next=game.tick+1000000,threats={}} \
         mod('guard_places').cloud(r.entity.surface_index,r.entity.force.index,r.id,{{x=60,y=0,near=true}},{}) rcon.print(1)",
    )
    .await?;
    let bare = look().await?;
    check_eq!(
        case,
        bare.trim(),
        "a guard turret is missing | nothing",
        "it waits for the guard turret"
    );
    Ok(())
}

/// A clear whose turrets' magazines are enough only with the five of the engineer's own gun says it is short of them.
pub(super) async fn clear_sizing(server: &Server) -> R<()> {
    let case = "defense/clearsizing";
    let mut feed = kitnext::world(server).await?;
    modl(
        server,
        "local s=game.surfaces[1] for _,n in ipairs({{'biter-spawner',60,-6},{'biter-spawner',60,6},{'small-worm-turret',56,0},{'small-worm-turret',66,0}}) do s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end \
         local f=game.forces.player f.set_ammo_damage_modifier('bullet',0) f.set_turret_attack_modifier('gun-turret',0) rcon.print(1)",
    )
    .await?;
    // What `clear` answers with `mags` magazines in all, 5 of them in the gun.
    let mut ask = async |mags: u32| -> R<String> {
        modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e={E} mod('jobs').cancel(r) e.clear_items_inside() e.teleport({{0,0}}) e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
                 e.insert{{name='submachine-gun'}} e.insert{{name='gun-turret',count=20}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=5}} \
                 if {mags}>5 then e.get_main_inventory().insert{{name='firearm-magazine',count={mags}-5}} end rcon.print(1)"
            ),
        )
        .await?;
        let answer = tool(&feed, "clear", json!({"x": 60, "y": 0})).await;
        let out = match answer {
            Ok(v) => v.to_string(),
            Err(e) => e,
        };
        modl(
            server,
            "mod('jobs').cancel(storage.engineers[0]) rcon.print(1)",
        )
        .await?;
        feed.poll().await?;
        Ok(out)
    };
    let short = ask(6).await?;
    let wanted: u32 = short
        .split(" firearm-magazine (")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .ok_or(format!("{case}: no shortfall of magazines told: {short}"))?;
    let gun_counted = ask(wanted + 4).await?;
    check!(
        case,
        gun_counted.contains(" firearm-magazine ("),
        "{wanted} wanted by the turrets, {} held, 5 of them the gun's: short: {gun_counted}",
        wanted + 4
    );
    let enough = ask(wanted + 5).await?;
    check!(
        case,
        enough.contains("\"method\":\"turrets\""),
        "with the gun's part on top it goes: {enough}"
    );
    Ok(())
}

/// A walk to a place behind a charted worm goes round its reach, not through it.
pub(super) async fn worm_walk(server: &Server) -> R<()> {
    let case = "defense/wormwalk";
    let mut feed = kitnext::world(server).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) game.forces.enemy.set_evolution_factor(0,s) \
             storage.worm=s.create_entity{{name='small-worm-turret',position={{45,2}},force='enemy'}} game.forces.player.chart(s,{{{{-64,-96}},{{160,96}}}}) \
             storage.near=1000 script.on_nth_tick(1,function() local w=storage.worm if w.valid and e.valid then local dx,dy=e.position.x-w.position.x,e.position.y-w.position.y \
             storage.near=math.min(storage.near,math.sqrt(dx*dx+dy*dy)) end end) rcon.print(1)"
        ))
        .await?;
    // (With no player connected the game takes a chart request and never draws it: asked for is as good as charted, as crew/marks has it.)
    let seen = server.lua("local s,f=game.surfaces[1],game.forces.player rcon.print(tostring(f.is_chunk_charted(s,{1,0}) or f.is_chunk_requested_for_charting(s,{1,0})))").await?;
    check_eq!(case, seen.trim(), "true", "the worm's ground is seen");
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "walk_to", json!({"x": 90, "y": 0})).await?;
    // (A walk into the worm never ends: what it did is judged, not waited for.)
    let ended = feed
        .until(server, "the walk", 60.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await;
    let seen = server
        .lua(&format!(
            "script.on_nth_tick(1,nil) local e={E} rcon.print(math.floor(storage.near)..' '..math.floor(e.max_health-e.health)..' '..math.floor(e.position.x))"
        ))
        .await?;
    let n: Vec<i64> = seen
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    check!(
        case,
        n.len() == 3 && n[0] > 25 && n[1] == 0 && n[2] >= 88,
        "round the worm's reach of 25, unhurt and there (closest, health lost, x): {seen} {ended:?}"
    );
    Ok(())
}

/// A trip that puts up two turrets loads both, though the upkeep loads what is near it meanwhile: it gives each no more than the trip
/// means to, and what it put in counts for the trip.
pub(super) async fn trip_loads(server: &Server) -> R<()> {
    let case = "defense/triploads";
    let mut feed = kitnext::world(server).await?;
    feed.events.clear();
    let near = modj(
        server,
        &format!(
            "local rec=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() e.teleport({{0,0}}) mod('jobs').cancel(rec) \
             e.insert{{name='submachine-gun'}} e.insert{{name='firearm-magazine',count=30}} \
             local b=s.create_entity{{name='small-biter',position={{14,3}},force='enemy'}} b.disabled_by_script=true \
             local steps={{}} storage.t_pair={{}} \
             for i,y in ipairs({{0,5}}) do local t=s.create_entity{{name='gun-turret',position={{6,y}},force=e.force}} t.disabled_by_script=true mod('core.built').add(rec,t) storage.t_pair[i]=t \
             steps[i]={{action='insert',item='firearm-magazine',count=10,upto=true,x=t.position.x,y=t.position.y,tag='ammo'}} end \
             mod('jobs').start(rec,'steps',{{steps=steps,describe='putting up turrets'}}) mod('defense').tick() \
             local n={{}} for i,t in ipairs(storage.t_pair) do n[i]=t.get_item_count('firearm-magazine') end rcon.print(helpers.table_to_json(n))"
        ),
    )
    .await?;
    println!("triploads, the upkeep in the middle of the trip: {near}");
    feed.until(server, "the trip's end", 60.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    let end = modj(server, "local n={} for i,t in ipairs(storage.t_pair) do n[i]=t.get_item_count('firearm-magazine') end rcon.print(helpers.table_to_json(n))").await?;
    let failed = feed.of("job_failed").last().cloned().cloned();
    println!("triploads, its end: {end} {failed:?}");
    check!(
        case,
        near == json!([10, 10]),
        "the upkeep loads both as the trip would: {near}"
    );
    check!(
        case,
        failed.is_none() && (0..2).all(|i| end[i].as_i64() >= Some(10)),
        // (Once it is over the upkeep goes on filling them with what is to spare.)
        "and the trip ends well with them loaded: {end} {failed:?}"
    );
    // Set out while its rounds are still being made: it waits for them at the turret.
    feed.events.clear();
    modl(
        server,
        &format!(
            "local rec=storage.engineers[0] local e={E} mod('jobs').cancel(rec) e.clear_items_inside() e.insert{{name='submachine-gun'}} \
             e.insert{{name='firearm-magazine',count=mod('inventory').GUN_PART}} e.insert{{name='iron-plate',count=16}} e.begin_crafting{{recipe='firearm-magazine',count=4}} \
             local steps={{}} for i,t in ipairs(storage.t_pair) do t.get_inventory(defines.inventory.turret_ammo).clear() \
             steps[i]={{action='insert',item='firearm-magazine',count=2,upto=true,x=t.position.x,y=t.position.y,tag='ammo'}} end \
             mod('jobs').start(rec,'steps',{{steps=steps,describe='putting up turrets'}}) rcon.print(1)"
        ),
    )
    .await?;
    feed.until(
        server,
        "the end of the trip whose rounds were being made",
        60.0,
        |f| f.count("job_done") + f.count("job_failed") > 0,
    )
    .await?;
    let late = feed.of("job_failed").last().cloned().cloned();
    println!("triploads, rounds still being made: {late:?}");
    check!(
        case,
        late.is_none(),
        "rounds still in the hands are waited for: {late:?}"
    );
    Ok(())
}

/// An atomic bomb in the launcher's slot and three biters in a clump past its blast: the trigger doesn't spend it on them, alone in its
/// hands or beside another gun.
pub(super) async fn bomb_held(server: &Server) -> R<()> {
    let case = "defense/bombheld";
    let _feed = kitnext::world(server).await?;
    for (beside, more) in [
        ("alone", ""),
        (
            "beside a submachine gun",
            "e.insert{name='submachine-gun'} e.insert{name='firearm-magazine',count=100}",
        ),
    ] {
        modl(
            server,
            &format!(
                "local e={E} local s=e.surface mod('jobs').cancel(storage.engineers[0]) for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
                 e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='rocket-launcher'}} e.insert{{name='atomic-bomb',count=5}} {more} \
                 for _,p in ipairs({{{{45,0}},{{45,1.5}},{{46.5,0}}}}) do local u=s.create_entity{{name='small-biter',position=p,force='enemy'}} \
                 u.commandable.set_command{{type=defines.command.stop,distraction=defines.distraction.none}} end rcon.print(1)"
            ),
        )
        .await?;
        wait_ticks(server, 600).await?;
        let got = modj(
            server,
            &format!("local e={E} rcon.print(helpers.table_to_json({{bombs=e.get_item_count('atomic-bomb'),biters=e.surface.count_entities_filtered{{force='enemy',type='unit'}}}}))"),
        )
        .await?;
        println!("bombheld, {beside}: {got}");
        check!(
            case,
            got["bombs"] == 5 && got["biters"] == 3,
            "{beside}: the bomb isn't fired at three biters: {got}"
        );
    }
    Ok(())
}
