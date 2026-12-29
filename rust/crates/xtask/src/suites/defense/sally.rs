use super::*;

/// Something of ours bitten and the engineer can win: it goes by itself, kills, and goes back to what it did. When it mustn't.
pub(super) async fn sally(server: &Server, feed: &mut Feed) -> R<()> {
    // A clean ground round the engineer at (0,0), armed, with a belt at (40,0) and whatever `extra` sets.
    let ground = async |extra: &str| -> R<()> {
        server
            .mod_lua("local r=storage.engineers[0] mod('jobs').cancel(r) storage.sally=nil r.defense=r.defense or {} r.defense.told=nil r.defense.kit_on=true rcon.print(1)")
            .await?;
        server
            .lua(&format!(
                "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
                 for _,x in pairs(s.find_entities_filtered{{area={{{{-60,-60}},{{70,60}}}},force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 local e={E} e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
                 for _,i in ipairs({{{{'heavy-armor',1}},{{'submachine-gun',1}},{{'firearm-magazine',100}},{{'iron-plate',400}}}}) do e.insert{{name=i[1],count=i[2]}} end \
                 s.create_entity{{name='transport-belt',position={{40.5,0.5}},force='player'}} {extra} rcon.print(1)"
            ))
            .await?;
        Ok(())
    };
    // `n` biters of `name` by the belt at (x,0), standing still, and one bite of theirs on it.
    let bite = async |x: f64, name: &str, n: u32| -> R<()> {
        server
            .lua(&format!(
                "local s=game.surfaces[1] local b=s.find_entities_filtered{{name='transport-belt',position={{{x}+0.5,0.5}},radius=1}}[1] local first \
                 for i=1,{n} do local u=s.create_entity{{name='{name}',position={{{x}+2+(i%4)*0.6,0.5+math.floor(i/4)*0.6}},force='enemy'}} u.disabled_by_script=true first=first or u end \
                 b.damage(1,game.forces.enemy,'physical',first) rcon.print(1)"
            ))
            .await?;
        Ok(())
    };
    let job = "local j=storage.engineers[0].job rcon.print(j and (j.sally and 'sally' or j.kind) or 'none')";
    let units = "rcon.print(game.surfaces[1].count_entities_filtered{force='enemy',type='unit'})";
    let sallied = |f: &Feed| {
        f.of("job_done")
            .iter()
            .filter(|e| {
                e["data"]["job"]
                    .as_str()
                    .is_some_and(|j| j.contains("biters at the"))
            })
            .count()
    };
    // The surface of a bite goes (a platform, a mod's surface): the game goes on, and a sally there ends.
    const GONE: &str = "local s=game.create_surface('gone') s.request_to_generate_chunks({0,0},3) s.force_generate_chunk_requests() \
        local tiles={} for x=-20,60 do for y=-20,20 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
        for _,x in pairs(s.find_entities_filtered{area={{-60,-60},{70,60}}}) do if x.type~='character' then x.destroy() end end \
        local b=s.create_entity{name='transport-belt',position={40.5,0.5},force='player'} ";
    const BITE: &str = "local u=s.create_entity{name='small-biter',position={42,0.5},force='enemy'} u.disabled_by_script=true b.damage(1,game.forces.enemy,'physical',u) ";
    ground("").await?;
    server
        .mod_lua(&format!("{GONE}{BITE}game.delete_surface(s) rcon.print(1)"))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let kept = server
        .mod_lua("rcon.print(storage.sally and table_size(storage.sally) or 0)")
        .await?;
    check_eq!(
        "defense/sally",
        kept.trim(),
        "0",
        "the bite's surface is gone"
    );
    // ...and one under way there, the engineer moved off it in the same tick.
    ground("").await?;
    server
        .mod_lua(&format!(
            "{GONE}storage.engineers[0].entity.teleport({{0,0}},s) {BITE}rcon.print(1)"
        ))
        .await?;
    server
        .until("it leaves for them there", 30.0, async || {
            Ok((server.mod_lua(job).await?.trim() == "sally").then_some(()))
        })
        .await?;
    server
        .mod_lua("storage.engineers[0].entity.teleport({0,0},game.surfaces[1]) game.delete_surface('gone') rcon.print(1)")
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let now = server.mod_lua(job).await?;
    check_eq!(
        "defense/sally",
        now.trim(),
        "none",
        "the sally ends with its surface"
    );
    feed.poll().await?;

    // Idle: it goes and kills them.
    ground("").await?;
    feed.poll().await?;
    let before = sallied(feed);
    bite(40.0, "small-biter", 3).await?;
    feed.until(server, "it goes and kills them by itself", 30.0, |f| {
        sallied(f) > before
    })
    .await?;
    let left = server.lua(units).await?;
    check!(
        "defense/sally",
        left.trim() == "0",
        "idle: they are dead ({left} left)"
    );
    // Worms halfway to two small biters: what it would meet it could kill, but the way there is sure death.
    ground("s.create_entity{name='transport-belt',position={66.5,0.5},force='player'} \
        for i=-1,1 do s.create_entity{name='medium-worm-turret',position={33,i*4},force='enemy'} end").await?;
    bite(66.0, "small-biter", 2).await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let now = server.mod_lua(job).await?;
    check_eq!(
        "defense/sally",
        now.trim(),
        "none",
        "nobody goes past worms that would kill it"
    );
    // A nest 75 tiles past the place that it can't take on, with a biter of its own beside it: that one is no survivor of the bite, so it isn't what ends the hunt.
    ground("local n=s.create_entity{name='biter-spawner',position={115,0},force='enemy'} n.disabled_by_script=true \
        for i=1,6 do s.create_entity{name='behemoth-worm-turret',position={118,-12+4*i},force='enemy'}.disabled_by_script=true end \
        local u=s.create_entity{name='small-biter',position={105,0},force='enemy'} u.disabled_by_script=true").await?;
    feed.poll().await?;
    let before = sallied(feed);
    bite(40.0, "small-biter", 3).await?;
    feed.until(
        server,
        "it goes to a place with a nest far behind",
        30.0,
        |f| sallied(f) > before,
    )
    .await?;
    let note = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    check!(
        "defense/sally",
        note["units_killed"] == json!(3) && note["stopped"].is_null(),
        "it kills what bites, and the nest's own biter is left alone: {note}"
    );
    // On a job, crafting by hand: the job goes on afterwards, the crafting never stopped.
    ground("e.begin_crafting{recipe='iron-gear-wheel',count=150}").await?;
    tool(feed, "walk_to", json!({"x": -50, "y": 0})).await?;
    let gears = "rcon.print(storage.engineers[0].entity.get_item_count('iron-gear-wheel'))";
    let had = server.mod_lua(gears).await?;
    let before = sallied(feed);
    bite(40.0, "small-biter", 3).await?;
    feed.until(server, "it leaves the walk for them", 30.0, |f| {
        sallied(f) > before
    })
    .await?;
    let note = feed
        .of("job_done")
        .last()
        .map(|e| e["data"].clone())
        .unwrap_or_default();
    check!(
        "defense/sally",
        note["result"]["then_back_to"]
            .as_str()
            .is_some_and(|d| d.contains("walking")),
        "one event says what it did and what it goes back to: {note}"
    );
    let now = server.mod_lua(job).await?;
    let has = server.mod_lua(gears).await?;
    check!(
        "defense/sally",
        now.trim() == "walk"
            && has.trim().parse::<i64>().unwrap_or(0) > had.trim().parse::<i64>().unwrap_or(0),
        "the walk goes on, the crafting went on (job {now}, gears {had} then {has})"
    );
    // Its construction robots out: it doesn't wait for them.
    ground(
        "e.get_inventory(defines.inventory.character_armor)[1].set_stack{name='modular-armor'} local g=e.grid g.put{name='personal-roboport-equipment'} for i=1,3 do g.put{name='battery-equipment'} end \
         for _,q in ipairs(g.equipment) do if q.max_energy>0 then q.energy=q.max_energy end end e.insert{name='construction-robot',count=10} e.insert{name='wooden-chest',count=10} \
         for i=0,8 do s.create_entity{name='entity-ghost',inner_name='wooden-chest',position={-8.5,-4.5+i},force='player'} end",
    )
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let out = server
        .lua(&format!("local n={E}.logistic_network rcon.print(n and (n.all_construction_robots-n.available_construction_robots) or 0)"))
        .await?;
    bite(40.0, "small-biter", 3).await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let at = server.lua(&format!("rcon.print({E}.position.x)")).await?;
    check!(
        "defense/sally",
        out.trim() != "0" && at.trim().parse::<f64>().unwrap_or(0.0) > 8.0,
        "robots out ({out}) don't hold it (x {at} after 3 s)"
    );
    // What it mustn't leave for: a swarm it can't meet, a nest where the bite is, "stop", half health, a vehicle it was put in.
    for (why, extra, name, n) in [
        ("a swarm", "", "big-biter", 20),
        (
            "a nest there",
            "s.create_entity{name='biter-spawner',position={60,0},force='enemy'}.disabled_by_script=true",
            "small-biter",
            3,
        ),
        ("hurt", "e.health=e.max_health*0.4", "small-biter", 3),
        (
            "in a car",
            "local c=s.create_entity{name='car',position={2,3},force='player'} c.set_driver(e)",
            "small-biter",
            3,
        ),
        ("stopped", "", "small-biter", 3),
        (
            "setting up a gun",
            "e.insert{name='artillery-turret',count=1}",
            "small-biter",
            3,
        ),
    ] {
        ground(extra).await?;
        if why == "setting up a gun" {
            tool(
                feed,
                "fortify",
                json!({"x": -40, "y": 0, "artillery": true}),
            )
            .await?;
        }
        if why == "stopped" {
            server
                .mod_lua("mod('bridge_chat').player_says({index=0,name='Owner',force=game.forces.player,surface=game.surfaces[1],valid=true,connected=true,print=function() end},'stop',0) rcon.print(1)")
                .await?;
        }
        bite(40.0, name, n).await?;
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        let now = server.mod_lua(job).await?;
        check!(
            "defense/sally",
            now.trim() != "sally",
            "{why}: it stays ({now})"
        );
        // (One answer: the note offers no hunt it won't make without saying why.)
        if why == "stopped" {
            feed.poll().await?;
            let note = feed
                .of("base_attacked")
                .last()
                .map(|e| e["data"]["note"].to_string())
                .unwrap_or_default();
            check!(
                "defense/sally",
                note.contains("I don't go by myself: I was stopped"),
                "stopped: the note says why it won't go ({note})"
            );
        }
        server
            .mod_lua(
                "local r=storage.engineers[0] mod('stopped').let_go(r) mod('crafts').resume(r) rcon.print(1)",
            )
            .await?;
    }
    // Loaded turrets reach the place: only when the bites go on.
    ground("local t=s.create_entity{name='gun-turret',position={34,4},force='player'} t.insert{name='firearm-magazine',count=20} t.disabled_by_script=true").await?;
    bite(40.0, "small-biter", 1).await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let now = server.mod_lua(job).await?;
    check!(
        "defense/sally",
        now.trim() == "none",
        "turrets have it: it waits ({now})"
    );
    let autopilot = server
        .mod_lua("local e=storage.engineers[0].entity rcon.print(tostring(mod('defense').sally.holds(e.surface.index,e.force.index,{x=40.5,y=0.5})))")
        .await?;
    let before = sallied(feed);
    for _ in 0..16 {
        server
            .lua("local s=game.surfaces[1] local b=s.find_entities_filtered{name='transport-belt',position={40.5,0.5},radius=1}[1] local u=s.find_entities_filtered{force='enemy',type='unit'}[1] if b and u then b.health=b.max_health b.damage(1,game.forces.enemy,'physical',u) end rcon.print(1)")
            .await?;
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        feed.poll().await?;
        if sallied(feed) > before {
            break;
        }
    }
    feed.until(server, "the bites go on: it goes", 30.0, |f| {
        sallied(f) > before
    })
    .await?;
    println!("sally: autopilot held at the first bite: {autopilot}");
    // Two places at once: the one with more at stake first.
    ground("s.create_entity{name='transport-belt',position={-39.5,0.5},force='player'} for i=1,8 do s.create_entity{name='transport-belt',position={-39.5,1.5+i},force='player'} end").await?;
    server
        .lua(
            "local s=game.surfaces[1] for _,x in ipairs({40,-40}) do local b=s.find_entities_filtered{name='transport-belt',position={x+0.5,0.5},radius=0.4}[1] \
             local u=s.create_entity{name='small-biter',position={x+2,0.5},force='enemy'} u.disabled_by_script=true b.damage(1,game.forces.enemy,'physical',u) end rcon.print(1)",
        )
        .await?;
    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
    let to = server
        .mod_lua(
            "local j=storage.engineers[0].job rcon.print(j and j.sally and j.hunt_from.x or 0)",
        )
        .await?;
    check!(
        "defense/sally",
        to.trim().parse::<f64>().unwrap_or(0.0) < -30.0,
        "the place with more of ours round it first ({to})"
    );
    ground("").await?;
    server
        .mod_lua(
            "local r=storage.engineers[0] mod('jobs').cancel(r) storage.sally=nil rcon.print(1)",
        )
        .await?;
    set_kit(server, false).await?;
    Ok(())
}

/// Two players' engineers, and one that follows somebody. (Headless has no players: the bitten thing's owner is written by hand where
/// `on_bite` keeps it.)
pub(super) async fn sally_two(server: &Server, feed: &mut Feed) -> R<()> {
    // Both armed at their spots, a belt at (40,0), nothing hostile.
    let ground = async || -> R<()> {
        let said = server
            .mod_lua(
                "local E=mod('engineer') local r=storage.engineers[0] local e=r.entity \
                 if not (storage.two and storage.engineers[storage.two]) then storage.two=E.create(2,e.surface,e.force,{x=-20,y=0},{1,0,0},'Two').id end \
                 for _,x in pairs(e.surface.find_entities_filtered{force='enemy'}) do x.destroy() end \
                 for _,x in pairs(e.surface.find_entities_filtered{area={{-90,-60},{70,60}},force='player'}) do if x.valid and x.type~='character' then x.destroy() end end \
                 storage.sally=nil \
                 for id,at in pairs({[0]={0,0},[storage.two]={-20,0}}) do local rec=storage.engineers[id] local c=rec.entity mod('jobs').cancel(rec) c.teleport(at) c.clear_items_inside() c.health=c.max_health \
                  for _,i in ipairs({{'heavy-armor',1},{'submachine-gun',1},{'firearm-magazine',100}}) do c.insert{name=i[1],count=i[2]} end rec.defense={kit_on=true} end \
                 e.surface.create_entity{name='transport-belt',position={40.5,0.5},force='player'} rcon.print(1)",
            )
            .await?;
        check!(
            "defense/sally-two",
            said.trim() == "1",
            "the ground: {said}"
        );
        Ok(())
    };
    let bite = async |owner: &str| -> R<()> {
        server
            .mod_lua(&format!(
                "local s=game.surfaces[1] local b=s.find_entities_filtered{{name='transport-belt',position={{40.5,0.5}},radius=0.4}}[1] \
                 local u=s.create_entity{{name='small-biter',position={{42,0.5}},force='enemy'}} u.disabled_by_script=true b.damage(1,game.forces.enemy,'physical',u) \
                 for _,x in pairs(storage.sally or {{}}) do x.user={owner} end rcon.print(1)"
            ))
            .await?;
        Ok(())
    };
    let who = "local out='' for _,id in ipairs({0,storage.two}) do local j=storage.engineers[id].job out=out..(j and (j.sally and 'sally' or j.kind) or 'none')..' ' end rcon.print(out)";
    let wait = async || tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    server.lua("game.speed=1 rcon.print(1)").await?;

    ground().await?;
    bite("2").await?;
    wait().await;
    let got = server.mod_lua(who).await?;
    check!(
        "defense/sally-two",
        got.trim() == "none sally",
        "player 2's building: player 2's goes, though player 1's is nearer ({got})"
    );

    ground().await?;
    // (Player 2's in a fight it can't finish; player 1's walking somewhere.)
    server
        .mod_lua(
            "local s=game.surfaces[1] local u=s.create_entity{name='small-biter',position={-20,30},force='enemy'} u.disabled_by_script=true u.destructible=false \
             mod('jobs').start(storage.engineers[storage.two],'clear',mod('clear_walk').hunt_job({x=-20,y=30},1)) \
             mod('jobs').start(storage.engineers[0],'walk',{x=0,y=-50}) rcon.print(1)",
        )
        .await?;
    bite("2").await?;
    wait().await;
    let got = server.mod_lua(who).await?;
    check!(
        "defense/sally-two",
        got.trim() == "walk clear",
        "player 2's is fighting and player 1's is busy: nobody leaves ({got})"
    );
    server.mod_lua("mod('jobs').cancel(storage.engineers[0]) for _,s in pairs(storage.sally) do s.judged=nil end rcon.print(1)").await?;
    bite("2").await?;
    wait().await;
    let got = server.mod_lua(who).await?;
    check!(
        "defense/sally-two",
        got.trim() == "sally clear",
        "player 1's, idle, goes for it ({got})"
    );

    // Following: player 2's stands (its own kit off), player 1's follows it.
    for (there, near) in [(-75.0, false), (-20.0, true)] {
        ground().await?;
        server
            .mod_lua(&format!(
                "local r=storage.engineers[0] storage.engineers[storage.two].defense.kit_on=false storage.engineers[storage.two].entity.teleport({{{there},0}}) \
                 mod('jobs').start(r,'follow',{{engineer=storage.two}}) rcon.print(1)"
            ))
            .await?;
        let before = feed.of("job_done").len();
        bite("nil").await?;
        tokio::time::sleep(std::time::Duration::from_millis(900)).await;
        let got = server.mod_lua(who).await?;
        if near {
            check!(
                "defense/sally-two",
                got.trim().starts_with("sally"),
                "the bite is near who it follows: it goes ({got})"
            );
            feed.until(server, "back from it", 30.0, |f| {
                f.of("job_done").len() > before
            })
            .await?;
            let got = server.mod_lua(who).await?;
            check!(
                "defense/sally-two",
                got.trim().starts_with("follow"),
                "and follows again ({got})"
            );
        } else {
            check!(
                "defense/sally-two",
                got.trim().starts_with("follow"),
                "the bite is far from who it follows: it stays ({got})"
            );
        }
    }
    server
        .mod_lua("for _,id in ipairs({0,storage.two}) do mod('jobs').cancel(storage.engineers[id]) end storage.engineers[storage.two].entity.destroy() storage.engineers[storage.two]=nil storage.two=nil storage.sally=nil for _,x in pairs(game.surfaces[1].find_entities_filtered{name='transport-belt',position={40.5,0.5},radius=0.4}) do x.destroy() end rcon.print(1)")
        .await?;
    set_kit(server, false).await?;
    Ok(())
}

/// What a weighing pass costs, in a base of 200 turrets (none loaded: every one in reach is looked at): three places bitten at once,
/// then 200 biters round one place. Printed, not judged: a shared machine's noise is wider than the budget.
pub(super) async fn sally_time(server: &Server) -> R<()> {
    let setup = "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) storage.sally=nil \
         for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
         for _,x in pairs(s.find_entities_filtered{area={{-90,-60},{100,70}},force='player'}) do if x.valid and x.type~='character' then x.destroy() end end \
         e.teleport({0,0}) e.clear_items_inside() e.health=e.max_health r.defense={kit_on=true} \
         for _,i in ipairs({{'heavy-armor',1},{'submachine-gun',1},{'firearm-magazine',100}}) do e.insert{name=i[1],count=i[2]} end \
         for i=0,199 do s.create_entity{name='gun-turret',position={6+(i%20)*3,-20+math.floor(i/20)*4},force='player'} end ";
    for (name, places, biters) in [
        ("three places", "{16,48,80}", 8),
        ("200 biters", "{48}", 200),
    ] {
        let said = server
            .mod_lua(&format!(
                "{setup} for _,x in ipairs({places}) do local b=s.create_entity{{name='transport-belt',position={{x+0.5,30.5}},force='player'}} \
                  local first for i=0,{biters}-1 do local u=s.create_entity{{name='small-biter',position={{x-9+(i%20),33+math.floor(i/20)}},force='enemy'}} u.disabled_by_script=true first=first or u end \
                  b.damage(1,game.forces.enemy,'physical',first) end rcon.print(1)"
            ))
            .await?;
        check!(
            "defense/sally-time",
            said.trim() == "1",
            "the ground: {said}"
        );
        let mut all = String::new();
        for _ in 0..15 {
            // Everything due again, in the pass's own command (the game's own slot can't weigh a place in between), and a first arming.
            let out = server
                .mod_lua(
                    "for _,p in pairs(storage.sally or {}) do p.judged,p.weighed,p.went,p.job=nil,nil,nil,nil p.last,p.first=game.tick,game.tick-600 end \
                     local r=storage.engineers[0] local t=helpers.create_profiler() mod('sally').tick() t.stop() rcon.print({'',t,r.job and ' went;' or ' held;'})",
                )
                .await?;
            all.push_str(out.trim());
            // (A moment of game: it arms, and the way there is asked for.)
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            server
                .mod_lua(
                    "mod('jobs').cancel(storage.engineers[0]) local e=storage.engineers[0].entity e.teleport({0,0}) e.clear_items_inside() e.health=e.max_health \
                     for _,i in ipairs({{'heavy-armor',1},{'submachine-gun',1},{'firearm-magazine',100}}) do e.insert{name=i[1],count=i[2]} end rcon.print(1)",
                )
                .await?;
        }
        println!("sally-time {name}: {all}");
    }
    server
        .mod_lua(
            "mod('jobs').cancel(storage.engineers[0]) storage.sally=nil local s=storage.engineers[0].entity.surface \
             for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{area={{-90,-60},{100,70}},force='player'}) do if x.valid and x.type~='character' then x.destroy() end end rcon.print(1)",
        )
        .await?;
    Ok(())
}
