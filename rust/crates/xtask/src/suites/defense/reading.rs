//! What an independent reading of the combat code made happen: a fight the guns won't join, a player boarding a spidertron, a tank
//! run dry, a bite far from a clear, spider-legged enemies, and words that weren't so. `CASE=reading`.
use super::*;
use std::time::Duration;

/// `r`, `e`, `s`, flat ground with nothing but the engineer (at 0,0), in heavy armor with `gear` ({{name, count}, ...}).
fn stage(gear: &str) -> String {
    format!(
        "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.job=nil r.held_order=nil r.starter=nil r.memory=nil r.auto=nil r.defense={{kit_on=false}} storage.goals={{}} storage.sally=nil \
         if e.vehicle then e.vehicle.set_driver(nil) end \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x.valid and x~=e and (x.force==e.force or x.force.name=='enemy') then x.destroy() end end \
         while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 game.forces.enemy.set_evolution_factor(0.3,s) e.force.set_cease_fire('enemy',false) \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{gear}}}) do e.insert{{name=i[1],count=i[2]}} end "
    )
}

/// The first `job_done` or `job_failed` after `before` of them.
async fn ended(server: &Server, feed: &mut Feed, what: &str, before: usize, secs: f64) -> R<Value> {
    feed.until(server, what, secs, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    Ok(feed
        .events
        .iter()
        .rev()
        .find(|e| matches!(e["kind"].as_str(), Some("job_done" | "job_failed")))
        .cloned()
        .unwrap_or_default())
}
fn ends(feed: &Feed) -> usize {
    feed.count("job_done") + feed.count("job_failed")
}

pub(super) async fn reading(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-reading"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(350, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // (Each on its own ground: all are run, and every one that fails is told.)
    let bad: Vec<String> = [
        left_behind(server).await,
        hunt_cut_short(server).await,
        loading_failed(server, &mut feed).await,
        old_lists(server, &mut feed).await,
        nothing_to_load(server, &mut feed).await,
        strafers(server).await,
        untold(server).await,
        cease(server, &mut feed).await,
        dry_tank(server, &mut feed).await,
        boarded(server, &mut feed).await,
        hunt_counts_the_dead(server, &mut feed).await,
        loaded_not_empty(server, &mut feed).await,
        refuelled(server, &mut feed).await,
        trunk_fuel(server, &mut feed).await,
        fuelled_home(server, &mut feed).await,
        little_fuel(server, &mut feed).await,
        chest_fuel(server, &mut feed).await,
        bitten_at_home(server).await,
    ]
    .into_iter()
    .filter_map(Result::err)
    .map(|e| e.to_string())
    .collect();
    check!(
        "defense/reading",
        bad.is_empty(),
        "{} failed:\n{}",
        bad.len(),
        bad.join("\n")
    );
    Ok(())
}

/// A turret clear broken off: what stays is told, without a promise no clear keeps.
async fn left_behind(server: &Server) -> R<()> {
    let out = modl(server, &format!("{} local W=mod('clear_walk') local t=s.create_entity{{name='gun-turret',position={{5,5}},force=e.force}} \
        local left=W.finish(storage.engineers[0],{{groups={{}},all={{}},total=0,spawners=0,placed=1,recovered=0,lost=0,ammo_used=0,flares=0,methods={{}},turrets={{t}},over=true}},'x') \
        rcon.print(left.left_behind)", stage(""))).await?;
    check!(
        "defense/reading-left",
        out.contains("of my turrets, loaded, stay at") && !out.contains("new clear"),
        "no promise that a new clear takes them back: {out}"
    );
    Ok(())
}

/// A hunt that killed some and was cut short is no failure with nothing done.
async fn hunt_cut_short(server: &Server) -> R<()> {
    let out = modl(server, &format!("{} local W=mod('clear_walk') local hunt=W.hunt_job({{x=0,y=0}},9) hunt.killed=5 local ok,got=pcall(W.finish,storage.engineers[0],hunt,'falling back') \
        rcon.print(ok and tostring(got.units_killed) or (type(got)=='table' and got.message or tostring(got)))", stage(""))).await?;
    check_eq!(
        "defense/reading-hunt",
        out.trim(),
        "5",
        "what it killed is told"
    );
    Ok(())
}

/// An artillery loading job that failed is told with its reason.
async fn loading_failed(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-loading";
    feed.poll().await?;
    let before = ends(feed);
    modl(server, &format!("{} mod('jobs').kinds.arty.finished(r,{{defense='arty',describe='loading the gun'}},false,'the-true-reason') rcon.print(1)", stage(""))).await?;
    let ev = ended(server, feed, case, before, 10.0).await?;
    check!(
        case,
        ev["data"]["reason"] == "the-true-reason",
        "the reason of the failed loading job: {ev}"
    );
    Ok(())
}

/// A save from before holds an artillery list, the turrets' list and a fortify with a volley waiting as plain steps: loaded, each ends as
/// its own kind does, running or behind another job; every other list stays what it is.
async fn old_lists(server: &Server, feed: &mut Feed) -> R<()> {
    // The step that runs a moment, and what the job says of itself.
    const LIST: &str = "{steps={{action='walk_to',x=12,y=0}},tolerant=true,defense='TAG',describe='an old TAG list'}";
    let mut bad = Vec::new();
    for (kind, tag) in [
        ("upkeep", "upkeep"),
        ("arty", "arty"),
        ("fortify_fire", "fortify"),
    ] {
        let list = LIST.replace("TAG", tag);
        let fire = if kind == "fortify_fire" {
            "r.job.then_fire={x=200,y=200}"
        } else {
            ""
        };
        feed.poll().await?;
        let before = ends(feed);
        let now = modl(server, &format!(
            "{} local J=mod('jobs') J.start(r,'{kind}',{list}) r.job.kind='steps' {fire} pcall(J.migrate_lists) rcon.print(r.job.kind)",
            stage("")
        ))
        .await?;
        server
            .until("the old list over", 30.0, async || {
                let job = modl(
                    server,
                    "rcon.print(tostring(storage.engineers[0].job~=nil and storage.engineers[0].job.describe or 'over'))",
                )
                .await?;
                Ok((!job.contains("old")).then_some(()))
            })
            .await?;
        tokio::time::sleep(Duration::from_secs(1)).await;
        feed.poll().await?;
        let said = feed
            .events
            .iter()
            .filter(|e| matches!(e["kind"].as_str(), Some("job_done" | "job_failed")))
            .skip(before)
            .map(|e| format!("{} {}", e["kind"], e["data"]))
            .collect::<Vec<_>>()
            .join(" | ");
        println!("read\told-lists\t{tag}: {} / {said}", now.trim());
        // (The turrets' list says nothing; the artillery's tells the shells in its guns; the volley that waited is tried.)
        let right = match tag {
            "upkeep" => said.is_empty(),
            "arty" => said.contains("shells_in_the_artillery"),
            _ => said.contains("No artillery stands within range"),
        };
        if now.trim() != kind || !right {
            bad.push(format!("{tag}: {} / {said}", now.trim()));
        }
    }
    let behind = modl(server, &format!(
        "{} local J=mod('jobs') J.start(r,'walk',{{x=30,y=0}}) local function old(tag) return {{kind='steps',defense=tag,steps={{}},index=0,describe=tag}} end \
         r.job.then_job=old('upkeep') r.job.aside=old('arty') r.job.aside.then_job=old('fortify') r.job.aside_upkeep=old(nil) pcall(J.migrate_lists) \
         local out=r.job.then_job.kind..' '..r.job.aside.kind..' '..r.job.aside.then_job.kind..' '..r.job.aside_upkeep.kind J.cancel(r) r.job=nil rcon.print(out)",
        stage("")
    ))
    .await?;
    println!("read\told-lists\tbehind: {}", behind.trim());
    if behind.trim() != "upkeep arty steps steps" {
        bad.push(format!("behind another job: {}", behind.trim()));
    }
    check!("defense/reading-old-lists", bad.is_empty(), "{bad:?}");
    Ok(())
}

/// Turrets to load and no magazine anywhere, nor what one is made of: none is named as theirs.
async fn nothing_to_load(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-unheld";
    modl(server, &format!("{} for i=1,3 do s.create_entity{{name='gun-turret',position={{20+8*math.cos(i*2.09),8*math.sin(i*2.09)}},force=e.force}} end rcon.print(1)", stage(""))).await?;
    feed.poll().await?;
    let before = ends(feed);
    let r = feed
        .game
        .tool(
            "fortify",
            json!({"x": 20, "y": 0, "turrets": 3, "walls": false}),
        )
        .await?;
    ended(server, feed, case, before, 60.0).await?;
    check!(
        case,
        r.ok && r.result["ammo"].is_null()
            && r.result["note"]
                .as_str()
                .is_some_and(|n| n.contains("stand empty")),
        "it says they stand empty and names no ammo of theirs: {} {}",
        r.result,
        r.error
    );
    Ok(())
}

/// Spider-legged enemies count like any others when a vehicle's rockets are chosen.
async fn strafers(server: &Server) -> R<()> {
    let case = "defense/reading-strafers";
    let mut got = Vec::new();
    for unit in ["medium-biter", "medium-strafer-pentapod"] {
        let out = modl(server, &format!("{} local v=s.create_entity{{name='spidertron',position={{0,0}},force=e.force}} e.teleport({{-3,0}}) e.set_driving(true) local D=mod('defense') \
            v.get_inventory(defines.inventory.spider_trunk).insert{{name='rocket',count=100}} v.get_inventory(defines.inventory.spider_trunk).insert{{name='explosive-rocket',count=100}} \
            for i=0,11 do s.create_entity{{name='{unit}',position={{45+(i%4),-1+math.floor(i/4)}},force='enemy'}}.disabled_by_script=true end \
            local a=v.get_inventory(defines.inventory.spider_ammo) local function slots() local o={{}} for i=1,#a do o[i]=a[i].valid_for_read and a[i].name or '-' end return table.concat(o,' ') end \
            D.tune_vehicle_ammo(r,v,{{x=46,y=0}}) local dense=slots() \
            for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end for i=1,#a do a[i].set_stack{{name='explosive-rocket',count=20}} end \
            for i=0,11 do s.create_entity{{name='medium-biter',position={{45+(i%4),-1+math.floor(i/4)}},force='enemy'}}.disabled_by_script=true end \
            s.create_entity{{name='{unit}',position={{7,0}},force='enemy'}}.disabled_by_script=true r.ammo_swap=nil D.tune_vehicle_ammo(r,v,{{x=46,y=0}}) \
            rcon.print(dense..' | '..slots()..' | '..tostring(v.vehicle_automatic_targeting_parameters.auto_target_with_gunner)) e.set_driving(false)", stage(""))).await?;
        got.push(out.trim().to_string());
    }
    check_eq!(
        case,
        got[1],
        got[0],
        "strafers, as biters: a dense group gets blast rockets, one inside the blast plain ones"
    );
    Ok(())
}

/// A bite far from where a clear is fighting is remembered like any other; one at the fight is the fight.
async fn untold(server: &Server) -> R<()> {
    let case = "defense/reading-untold";
    let hunt = |at: i32| format!("hunt_from={{x={at},y=0}},");
    for (at, from, remembered) in [
        (300, hunt(300), true),
        (30, hunt(30), false),
        // (The engineer at home while spidertrons fight elsewhere.)
        (0, "fleet={},".to_string(), true),
    ] {
        let out = modl(server, &format!("{} local chest=s.create_entity{{name='steel-chest',position={{-20.5,0.5}},force=e.force}} r.auto={{home={{x=0,y=0}}}} e.teleport({{{at},0}}) \
            mod('jobs').start(r,'clear',{{stage='hunt',{from}since=game.tick,groups={{}},all={{}},total=0,spawners=0,methods={{}},placed=0,recovered=0,lost=0,ammo_used=0,flares=0,describe='a clear'}}) \
            r.defense.last=nil mod('defense').note_attack(chest) rcon.print(tostring(r.defense.last~=nil)..' '..tostring(r.job and r.job.kind)) mod('jobs').cancel(r)", stage(""))).await?;
        check_eq!(
            case,
            out.trim(),
            format!("{remembered} clear"),
            "a bite at home with the clear {at} tiles off"
        );
    }
    Ok(())
}

/// Under a cease-fire of our side the fight isn't begun: why, and what lifts it.
async fn cease(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-cease";
    modl(server, &format!("{} s.create_entity{{name='biter-spawner',position={{100,0}},force='enemy'}} e.force.set_cease_fire('enemy',true) rcon.print(1)",
        stage("{'submachine-gun',1},{'piercing-rounds-magazine',400},{'gun-turret',12}"))).await?;
    let r = feed.game.tool("clear", json!({"x": 100, "y": 0})).await?;
    check!(
        case,
        !r.ok && r.error.contains("cease-fire") && !r.error.contains("set_cease_fire"),
        "refused with the reason and who lifts it, no console command: ok {} {} {}",
        r.ok,
        r.result,
        r.error
    );
    let r = feed
        .game
        .tool("clear", json!({"all": true, "x": 100, "y": 0}))
        .await?;
    check!(
        case,
        !r.ok && r.error.contains("cease-fire"),
        "a group is told of the cease-fire, not that there is no nest: {} {}",
        r.ok,
        r.error
    );
    // Nor is a hunt of loose biters offered, or gone to by itself, that the gun would not fire at.
    let note = modl(server, &format!("{} local w=s.create_entity{{name='stone-wall',position={{20.5,0.5}},force=e.force}} s.create_entity{{name='small-biter',position={{24,0}},force='enemy'}}.disabled_by_script=true \
        local D=mod('defense') local with=D.hunt_note(r,w) e.force.set_cease_fire('enemy',true) local under=D.hunt_note(r,w) r.defense.kit_on=nil D.note_attack(w) for _=1,3 do D.sally.tick() end \
        rcon.print(tostring(with~=nil)..' '..tostring(under)..' '..tostring(r.job and r.job.kind)) e.force.set_cease_fire('enemy',false)", stage("{'submachine-gun',1},{'piercing-rounds-magazine',100}"))).await?;
    check_eq!(
        case,
        note.trim(),
        "true nil nil",
        "offered at war; under the cease-fire not offered and not gone to"
    );
    Ok(())
}

/// What died is what was killed: biters only out of the hunt's sight are not.
async fn hunt_counts_the_dead(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-counted";
    modl(server, &format!("{} storage.b={{}} for i=1,14 do local u=s.create_entity{{name='small-biter',position={{50+(i%4),i}},force='enemy'}} u.disabled_by_script=true storage.b[i]=u end rcon.print(1)",
        stage("{'submachine-gun',1},{'piercing-rounds-magazine',100}"))).await?;
    feed.poll().await?;
    let before = ends(feed);
    let r = feed
        .game
        .tool("clear", json!({"x": 52, "y": 7, "radius": 30}))
        .await?;
    check!(case, r.ok, "the hunt started: {}", r.error);
    server
        .until_every(case, 30.0, Duration::from_millis(100), async || {
            Ok((modl(
                server,
                "local j=storage.engineers[0].job rcon.print(tostring(j and j.units_left))",
            )
            .await?
            .trim()
                == "14")
                .then_some(()))
        })
        .await?;
    modl(server, "for i,u in ipairs(storage.b) do if i<=6 then u.die() else u.teleport({300+i,i}) end end rcon.print(1)").await?;
    let ev = ended(server, feed, case, before, 30.0).await?;
    check_eq!(
        case,
        ev["data"]["result"]["units_killed"],
        json!(6),
        "six died, eight left: {ev}"
    );
    Ok(())
}

/// Loaded turrets are not told of as empty.
async fn loaded_not_empty(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-loaded";
    modl(server, &format!("{} for i=1,3 do local t=s.create_entity{{name='gun-turret',position={{20+8*math.cos(i*2.09),8*math.sin(i*2.09)}},force=e.force}} t.insert{{name='firearm-magazine',count=40}} end rcon.print(1)", stage("{'stone-wall',60}"))).await?;
    feed.poll().await?;
    let before = ends(feed);
    let r = feed
        .game
        .tool(
            "fortify",
            json!({"x": 20, "y": 0, "turrets": 3, "walls": true}),
        )
        .await?;
    check!(
        case,
        r.ok && !r.result["note"]
            .as_str()
            .is_some_and(|n| n.contains("stand empty")),
        "no turret there is empty: {} {}",
        r.result,
        r.error
    );
    ended(server, feed, case, before, 90.0).await?;
    Ok(())
}

/// A tank dry with fuel in the pack is fuelled and fights on.
async fn refuelled(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-refuel";
    in_the_tank(server, feed, case, ",{'coal',100}").await?;
    modl(server, "local v=storage.tank v.get_fuel_inventory().clear() v.burner.currently_burning=nil rcon.print(1)").await?;
    wait_ticks(server, 120).await?;
    let out = modl(server, "local r=storage.engineers[0] rcon.print(tostring(r.job and r.job.stage)..' '..tostring(r.entity.vehicle~=nil)..' '..tostring(not storage.tank.get_fuel_inventory().is_empty())) mod('jobs').cancel(r)").await?;
    check_eq!(
        case,
        out.trim(),
        "combat true true",
        "stage, aboard, fuelled from the pack"
    );
    Ok(())
}

/// A clear in a tank among eight nests, waited for until it fights.
async fn in_the_tank(server: &Server, feed: &mut Feed, case: &str, more: &str) -> R<()> {
    let gear = format!("{{'submachine-gun',1}},{{'piercing-rounds-magazine',100}}{more}");
    modl(server, &format!("{} local v=s.create_entity{{name='tank',position={{4,4}},force=e.force}} v.insert{{name='coal',count=20}} v.insert{{name='cannon-shell',count=150}} v.insert{{name='uranium-rounds-magazine',count=100}} storage.tank=v \
        for i=0,7 do s.create_entity{{name='biter-spawner',position={{110+(i%4)*7,-8+math.floor(i/4)*14}},force='enemy'}} end rcon.print(1)", stage(&gear))).await?;
    feed.poll().await?;
    let r = feed
        .game
        .tool("clear", json!({"x": 118, "y": 0, "vehicle": "tank"}))
        .await?;
    check!(case, r.ok, "started in the tank: {}", r.error);
    server
        .until(case, 120.0, async || {
            Ok((modl(
                server,
                "local j=storage.engineers[0].job rcon.print(tostring(j and j.stage))",
            )
            .await?
            .trim()
                == "combat")
                .then_some(()))
        })
        .await?;
    Ok(())
}

/// The engine refuels from the trunk by itself: that is fuel too.
async fn trunk_fuel(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-trunk";
    in_the_tank(server, feed, case, "").await?;
    modl(server, "local v=storage.tank v.get_fuel_inventory().clear() v.burner.currently_burning='coal' v.burner.remaining_burning_fuel=100000 v.get_inventory(defines.inventory.car_trunk).insert{name='coal',count=50} rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    let out = modl(server, "local r=storage.engineers[0] rcon.print(tostring(r.job and r.job.stage)..' '..tostring(r.entity.vehicle~=nil)) mod('jobs').cancel(r)").await?;
    check_eq!(case, out.trim(), "combat true", "it fights on");
    Ok(())
}

/// Dry on the way home with fuel in the pack: fuelled, not left there.
async fn fuelled_home(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-home";
    in_the_tank(server, feed, case, ",{'coal',100}").await?;
    modl(server, "local j=storage.engineers[0].job local v=storage.tank j.stage,j.since,j.group,j.groups,j.home='leave',game.tick-3600,{},{},{x=0,y=0} v.get_fuel_inventory().clear() v.burner.currently_burning=nil rcon.print(1)").await?;
    // (Its fuel is looked at once a second.)
    wait_ticks(server, 70).await?;
    let out = modl(server, "local r=storage.engineers[0] local j=r.job rcon.print(tostring(j and j.stage)..' '..tostring(j and j.abandoned)..' '..tostring(not storage.tank.get_fuel_inventory().is_empty())) mod('jobs').cancel(r)").await?;
    check_eq!(case, out.trim(), "leave nil true", "still on its way");
    Ok(())
}

/// Too little fuel anywhere for the way and the fight: said before setting out.
async fn little_fuel(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-little";
    modl(server, &format!("{} local v=s.create_entity{{name='tank',position={{4,4}},force=e.force}} v.insert{{name='coal',count=2}} v.insert{{name='cannon-shell',count=150}} v.insert{{name='uranium-rounds-magazine',count=100}} storage.tank=v \
        for i=0,7 do s.create_entity{{name='biter-spawner',position={{110+(i%4)*7,-8+math.floor(i/4)*14}},force='enemy'}} end rcon.print(1)", stage("{'submachine-gun',1},{'piercing-rounds-magazine',100}"))).await?;
    feed.poll().await?;
    let before = ends(feed);
    let r = feed
        .game
        .tool("clear", json!({"x": 118, "y": 0, "vehicle": "tank"}))
        .await?;
    let said = if r.ok {
        ended(server, feed, case, before, 90.0).await?.to_string()
    } else {
        r.error.clone()
    };
    let at = modl(server, "rcon.print(math.floor(storage.tank.position.x))").await?;
    check!(
        case,
        said.contains("has fuel for about") && at.trim() == "4",
        "refused where it stands: {said}, tank at x {at}"
    );
    Ok(())
}

/// Too little fuel, and some in a chest of the owner's: fetched before setting out.
async fn chest_fuel(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-chest";
    modl(server, &format!("{} local v=s.create_entity{{name='tank',position={{4,4}},force=e.force}} v.insert{{name='coal',count=2}} v.insert{{name='cannon-shell',count=150}} v.insert{{name='uranium-rounds-magazine',count=100}} storage.tank=v \
        local c=s.create_entity{{name='steel-chest',position={{-3.5,0.5}},force=e.force}} c.insert{{name='coal',count=100}} mod('memory').designate(r,c,'kit',{{{{name='fuel'}}}}) \
        for i=0,7 do s.create_entity{{name='biter-spawner',position={{110+(i%4)*7,-8+math.floor(i/4)*14}},force='enemy'}} end rcon.print(1)", stage("{'submachine-gun',1},{'piercing-rounds-magazine',100}"))).await?;
    feed.poll().await?;
    let r = feed
        .game
        .tool("clear", json!({"x": 118, "y": 0, "vehicle": "tank"}))
        .await?;
    let said = r.result.to_string();
    check!(
        case,
        r.ok && said.contains("coal"),
        "it fetches coal first: {said} {}",
        r.error
    );
    modl(
        server,
        "mod('jobs').cancel(storage.engineers[0]) rcon.print(1)",
    )
    .await?;
    Ok(())
}

/// Spidertrons sent to fight are not the engineer's own fight: bitten at home, it gets away.
async fn bitten_at_home(server: &Server) -> R<()> {
    let case = "defense/reading-bitten";
    for (fleet, job) in [("fleet={},", "evade"), ("", "clear")] {
        let out = modl(server, &format!("{} mod('jobs').start(r,'clear',{{stage='hunt',{fleet}since=game.tick,groups={{}},all={{}},total=0,spawners=0,methods={{}},placed=0,recovered=0,lost=0,ammo_used=0,flares=0,describe='a clear'}}) \
            local u=s.create_entity{{name='small-biter',position={{3,0}},force='enemy'}} mod('defense').engineer_hit(e,{{cause=u,force=u.force}}) rcon.print(tostring(r.job and r.job.kind)) u.destroy() mod('jobs').cancel(r)", stage(""))).await?;
        check_eq!(case, out.trim(), job, "bitten with [{fleet}]");
    }
    Ok(())
}

/// A tank that runs dry among the nests is left, and said.
async fn dry_tank(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-fuel";
    in_the_tank(server, feed, case, "").await?;
    let before = ends(feed);
    modl(server, "local v=storage.tank v.get_fuel_inventory().clear() v.burner.currently_burning=nil rcon.print(1)").await?;
    let ev = ended(server, feed, case, before, 30.0).await?;
    let out = modl(
        server,
        "local e=storage.engineers[0].entity rcon.print(tostring(e.valid and e.vehicle==nil))",
    )
    .await?;
    check!(
        case,
        ev["data"].to_string().contains("ran out of fuel") && out.trim() == "true",
        "it gets out and says so: {ev} on foot {out}"
    );
    Ok(())
}

/// Somebody gets into a spidertron of a group clear: theirs from that moment, its owner's targeting back, never sent on again.
async fn boarded(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/reading-boarded";
    modl(server, &format!("{} storage.g={{}} for i=1,2 do local v=s.create_entity{{name='spidertron',position={{-20,i*8-12}},force=e.force}} v.get_inventory(defines.inventory.spider_ammo).insert{{name='rocket',count=200}} \
        v.vehicle_automatic_targeting_parameters={{auto_target_without_gunner=false,auto_target_with_gunner=false}} mod('memory').set_vehicle(r,v,'S'..i) storage.g[i]=v end \
        for i=0,23 do s.create_entity{{name='biter-spawner',position={{96+(i%6)*5,-20+math.floor(i/6)*7}},force='enemy'}} end rcon.print(1)", stage(""))).await?;
    feed.poll().await?;
    let before = ends(feed);
    let r = feed
        .game
        .tool(
            "clear",
            json!({"all": true, "x": 100, "y": 0, "radius": 30}),
        )
        .await?;
    check!(case, r.ok, "started with both: {}", r.error);
    server
        .until(case, 90.0, async || {
            Ok((modl(server, "local v=storage.g[1] rcon.print(tostring(v.vehicle_automatic_targeting_parameters.auto_target_without_gunner and v.position.x>20))").await?.trim() == "true").then_some(()))
        })
        .await?;
    modl(server, "local v=storage.g[1] local c=v.surface.create_entity{name='character',position={v.position.x,v.position.y+6},force='player'} v.set_driver(c) storage.driver=c rcon.print(1)").await?;
    let theirs = "local v=storage.g[1] local p=v.vehicle_automatic_targeting_parameters rcon.print(tostring(v.autopilot_destination==nil and not p.auto_target_with_gunner and not p.auto_target_without_gunner))";
    for look in 0..3 {
        wait_ticks(server, 45).await?;
        let now = modl(server, theirs).await?;
        check_eq!(
            case,
            now.trim(),
            "true",
            "their wheel and their targeting, look {look}"
        );
    }
    server.lua("game.speed=4 rcon.print(1)").await?;
    let ev = ended(server, feed, case, before, 200.0).await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let now = modl(server, theirs).await?;
    check!(
        case,
        now.trim() == "true" && ev.to_string().contains("got into it"),
        "not walked home with them in it, and said: {now} {ev}"
    );
    Ok(())
}

/// Which turrets are which: those by something of ours guard it, those out in the open were put down for a fight, and
/// taking a place's last one is done and said.
pub(super) async fn posts(server: &Server) -> R<()> {
    let case = "defense/posts";
    let mut feed = Feed::new(server.game("defense-posts"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    set_kit(server, false).await?;
    let out = modl(server, &format!("{} local TL=mod('tools') local by=mod('built') \
        local function put(n,x,y) local t=s.create_entity{{name=n,position={{x,y}},force=e.force}} by.add(r,t) if t.type=='ammo-turret' then t.insert{{name='firearm-magazine',count=10}} end return t end \
        put('assembling-machine-1',40.5,0.5) local a,b=put('gun-turret',45,0),put('gun-turret',36,0) put('gun-turret',120,0) put('gun-turret',123,0) \
        local function tool(n,args) local ok,x=pcall(TL.run,0,n,args) assert(ok,serpent.line(x)) return x end \
        local st=tool('defense',{{}}).turrets local found=tool('find',{{name='gun-turret'}}).turrets \
        local first=tool('pick_up',{{x=45,y=0}}).left_bare mod('jobs').cancel(r) \
        local last=tool('deconstruct',{{x=36,y=0,radius=2,name='gun-turret'}}).left_bare \
        tool('deconstruct',{{action='cancel',x=36,y=0,radius=2}}) a.destroy() \
        local alone=tool('pick_up',{{x=36,y=0}}).left_bare mod('jobs').cancel(r) \
        local out=tool('deconstruct',{{x=121,y=0,radius=5,name='gun-turret'}}).left_bare \
        rcon.print(helpers.table_to_json({{st=st,found=found,first=first,last=last,alone=alone,out=out}}))", stage(""))).await?;
    let v: Value = serde_json::from_str(out.trim()).map_err(|e| format!("{e}: {out}"))?;
    let says = |x: &Value, w: &str| x.as_str().is_some_and(|t| t.contains(w));
    check!(
        case,
        ["st", "found"]
            .iter()
            .all(|k| says(&v[k]["guarding"], "2 by the assembling-machine-1")
                && says(&v[k]["in_the_open"], "2 at (120,0)")),
        "which guard and which stand out there: {v}"
    );
    check!(
        case,
        v["first"].is_null() && v["out"].is_null(),
        "another still guards it, or nothing was guarded: {v}"
    );
    check!(
        case,
        says(
            &v["alone"],
            "no turret left guarding the assembling-machine-1"
        ) && v["last"].is_null(),
        "the last one of a place is said, one of two isn't: {v}"
    );
    // A player's turrets guard too: said beside its own, not as its own, only the loaded ones; the machine names the place,
    // not the chest that stands nearer.
    let out = modl(server, "local TL,P=mod('tools'),mod('turret_posts') local r=storage.engineers[0] local e=r.entity local s=e.surface local by=mod('built') mod('jobs').cancel(r) \
        for _,t in pairs(s.find_entities_filtered{type='ammo-turret'}) do t.destroy() end e.teleport({0,0}) \
        local function put(n,x,y,mine,empty) local t=s.create_entity{name=n,position={x,y},force=e.force} if mine then by.add(r,t) end \
        if t.type=='ammo-turret' and not empty then t.insert{name='firearm-magazine',count=10} end return t end \
        put('steel-chest',-44.5,0.5) put('assembling-machine-1',-52.5,0.5) local own=put('gun-turret',-42,0,true) \
        local a,b=put('gun-turret',-56,0),put('gun-turret',-49,4) put('gun-turret',-58,4,false,true) \
        local function tool(n,args) local ok,x=pcall(TL.run,0,n,args) assert(ok,serpent.line(x)) return x end \
        local st=tool('defense',{}).turrets local found=tool('find',{name='gun-turret'}).turrets local covered=P.left_bare({own}) \
        for _,t in ipairs({a,b}) do t.get_inventory(defines.inventory.turret_ammo).clear() end \
        rcon.print(helpers.table_to_json({st=st,found=found,covered=covered,bare=P.left_bare({own})}))").await?;
    let w: Value = serde_json::from_str(out.trim()).map_err(|e| format!("{e}: {out}"))?;
    let place = "by the assembling-machine-1 at (-53,0)";
    check!(
        case,
        ["st", "found"]
            .iter()
            .all(|k| says(&w[k]["guarding"], &format!("1 {place}"))
                && says(&w[k]["others"], &format!("2 more, not mine: 2 {place}"))),
        "its own and the others', by one name: {w}"
    );
    check!(
        case,
        w["covered"].is_null() && says(&w["bare"], "the assembling-machine-1 at (-53,0)"),
        "a player's loaded turret still guards, an empty one doesn't: {w}"
    );
    // Asked about another kind of turret, none of it anywhere: the ones it has are still said (a mod pack has several).
    let other = feed
        .game
        .tool("find", json!({"name": "laser-turret"}))
        .await?;
    check!(
        case,
        says(
            &other.result["turrets"]["guarding"],
            "by the assembling-machine-1"
        ),
        "any turret asked about: {} {}",
        other.result,
        other.error
    );
    // Among what has no number (a tree, a rock, a thing on the ground), a turret is taken down as anywhere.
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface local by=mod('built') mod('jobs').cancel(r) \
        for _,t in pairs(s.find_entities_filtered{type='ammo-turret'}) do t.destroy() end e.teleport({0,0}) \
        by.add(r,s.create_entity{name='steel-chest',position={20.5,20.5},force=e.force}) \
        local t=s.create_entity{name='gun-turret',position={24,20},force=e.force} by.add(r,t) \
        for _,x in ipairs({t, s.create_entity{name='tree-01',position={22.5,23.5}}, s.create_entity{name='big-rock',position={27,23}}, \
          s.create_entity{name='item-on-ground',position={21.5,23.5},stack={name='iron-plate'}}}) do x.order_deconstruction(e.force) end rcon.print(1)").await?;
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool(
            "deconstruct",
            json!({"action": "clear", "x": 24, "y": 22, "radius": 6, "by_hand": true}),
        )
        .await?;
    check!(
        case,
        r.ok,
        "clearing trees, a rock, a thing on the ground and a turret: {} {}",
        r.result,
        r.error
    );
    let end = ended(server, &mut feed, "the mixed clear", done, 120.0).await?;
    check!(
        case,
        end["data"]["result"]["total"]
            .as_i64()
            .is_some_and(|n| n >= 4)
            && says(&end["data"]["result"]["left_bare"], "steel-chest"),
        "all taken, the place left bare said: {end}"
    );
    // The same order by the other ways it is given: each says which place is left with none.
    let guards = "local r=storage.engineers[0] local e=r.entity local s=e.surface local by=mod('built') mod('jobs').cancel(r) \
        for _,t in pairs(s.find_entities_filtered{type='ammo-turret'}) do t.destroy() end e.teleport({0,0}) \
        if not s.find_entity('assembling-machine-1',{40.5,0.5}) then by.add(r,s.create_entity{name='assembling-machine-1',position={40.5,0.5},force=e.force}) end \
        for _,x in ipairs({45,36}) do local t=s.create_entity{name='gun-turret',position={x,0},force=e.force} by.add(r,t) t.insert{name='firearm-magazine',count=10} end rcon.print(1)";
    let said = "no turret left guarding the assembling-machine-1";
    let mut bad = Vec::new();
    let picks =
        json!([{"action": "pick_up", "x": 45, "y": 0}, {"action": "pick_up", "x": 36, "y": 0}]);
    modl(server, guards).await?;
    let before = ends(&feed);
    let r = feed.game.tool("steps", json!({"steps": picks})).await?;
    check!(case, r.ok, "steps: {}", r.error);
    let end = ended(server, &mut feed, "the two pickups", before, 90.0).await?;
    let results = &end["data"]["result"]["results"];
    if says(&results[0]["left_bare"], said) || !says(&results[1]["left_bare"], said) {
        bad.push(format!("steps: {end}"));
    }
    modl(server, guards).await?;
    let done = feed.count("task_done");
    for x in [45, 36] {
        let r = feed
            .game
            .tool(
                "queue",
                json!({"action": "add", "tool": "pick_up", "args": {"x": x, "y": 0}}),
            )
            .await?;
        check!(case, r.ok, "queued: {}", r.error);
    }
    feed.until(server, "the two queued pickups", 90.0, |f| {
        f.count("task_done") >= done + 2
    })
    .await?;
    let tasks = feed.of("task_done");
    let last = &tasks[done + 1]["data"]["result"];
    if !says(&last["left_bare"], said) {
        bad.push(format!("queue: {last} of {tasks:?}"));
    }
    modl(server, guards).await?;
    let r = feed
        .game
        .tool(
            "deconstruct",
            json!({"x": 40, "y": 0, "radius": 8, "name": "gun-turret"}),
        )
        .await?;
    if !says(&r.result["left_bare"], said) {
        bad.push(format!("deconstruct: {} {}", r.result, r.error));
    }
    let done = feed.count("job_done");
    let r = feed
        .game
        .tool(
            "deconstruct",
            json!({"action": "clear", "x": 40, "y": 0, "radius": 8, "by_hand": true}),
        )
        .await?;
    check!(case, r.ok, "clear: {}", r.error);
    let end = ended(server, &mut feed, "the clear", done, 90.0).await?;
    if !says(&end["data"]["result"]["left_bare"], said) {
        bad.push(format!("deconstruct clear: {end}"));
    }
    check!(
        case,
        bad.is_empty(),
        "{} ways say nothing:\n{}",
        bad.len(),
        bad.join("\n")
    );
    Ok(())
}
