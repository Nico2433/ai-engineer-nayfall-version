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
    // What it mustn't leave for: a swarm it can't meet, "stop", half health, a vehicle it was put in.
    for (why, extra, name, n) in [
        ("a swarm", "", "big-biter", 20),
        ("hurt", "e.health=e.max_health*0.4", "small-biter", 3),
        (
            "in a car",
            "local c=s.create_entity{name='car',position={2,3},force='player'} c.set_driver(e)",
            "small-biter",
            3,
        ),
        ("stopped", "", "small-biter", 3),
    ] {
        ground(extra).await?;
        if why == "stopped" {
            server
                .mod_lua("mod('crafts').stop(storage.engineers[0]) rcon.print(1)")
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
        server
            .mod_lua(
                "local r=storage.engineers[0] if r.crafts then r.crafts.held=nil end rcon.print(1)",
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
