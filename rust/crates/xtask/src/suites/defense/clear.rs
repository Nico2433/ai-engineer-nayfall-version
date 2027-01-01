use super::*;

/// (c) with too little it refuses and says what it needs; (b) loaded artillery does it from range; (d) a spidertron does it.
/// The ammo the estimate on foot asks for is for what a nest sends as well as for the nest: it never sets out with fewer rounds
/// than killing both takes.
async fn foot_ammo(server: &Server) -> R<()> {
    let out = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface local m='piercing-rounds-magazine' local threat=mod('threat') \
             for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end game.forces.enemy.set_evolution_factor(0.45,s) \
             e.clear_items_inside() e.teleport({0,0}) e.character_health_bonus=100000 e.health=e.max_health \
             e.insert{name='submachine-gun'} e.insert{name=m,count=1} \
             local nest=s.create_entity{name='biter-spawner',position={60,0},force='enemy'} \
             local ammo=e.get_inventory(defines.inventory.character_ammo)[1] local least=0 \
             for n=1,200 do ammo.set_stack{name=m,count=n} if mod('clear_estimate').choose(r,{foot_only=true},{nest}) then least=n break end end \
             local info=threat.ammo(m) local shots,units=0,0 \
             local stats=threat.shot_stats(e.force,mod('gun_proto').attack(prototypes.item['submachine-gun']),m) \
             for _,f in ipairs(mod('clear_scan').foes(e,{nest})) do \
               shots=shots+f.n*f.proto.get_max_health()/threat.per_shot(info,threat.resistances(f.proto),stats.mult) \
               if f.proto.type=='unit' then units=units+f.n end end \
             nest.destroy() e.character_health_bonus=0 e.clear_items_inside() \
             rcon.print(least..' '..math.ceil(shots/prototypes.item[m].magazine_size)..' '..units)",
        )
        .await?;
    let v: Vec<f64> = out
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    check!(
        "defense/clear",
        v.len() == 3 && v[2] > 0.0 && v[0] >= v[1],
        "on foot it sets out with rounds for the nest and what it sends (magazines taken as enough, needed to kill both, units): {out}"
    );
    Ok(())
}

pub(super) async fn clear(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-clear"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("local f=game.forces.player for _,n in ipairs({'gun-turret','military','military-2'}) do local t=f.technologies[n] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=true end rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    foot_ammo(server).await?;
    // A fresh engineer at the middle with `items`, and the nest.
    let stage = |items: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.nest={{}} for _,n in ipairs({{{{'biter-spawner',60,-6}},{{'biter-spawner',60,6}},{{'small-worm-turret',56,0}},{{'small-worm-turret',66,0}}}}) do \
             storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(#storage.nest)"
        )
    };
    const LEFT: &str =
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)";
    async fn run_at(server: &Server, feed: &mut Feed, args: Value) -> R<Value> {
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let started = tool(feed, "clear", args).await?;
        println!("clear: {started}");
        server.lua("game.speed=5 rcon.print(1)").await?;
        feed.until(server, "the clear job", 400.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        if let Some(e) = feed.of("job_failed").get(failed) {
            return Err(format!("the clear job failed: {}", e["data"]));
        }
        let result = feed
            .of("job_done")
            .last()
            .map(|e| e["data"]["result"].clone())
            .unwrap_or_default();
        println!("clear done: {result}");
        Ok(result)
    }
    async fn run(server: &Server, feed: &mut Feed) -> R<Value> {
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let started = tool(feed, "clear", json!({"x": 60, "y": 0})).await?;
        println!("clear: {started}");
        server.lua("game.speed=5 rcon.print(1)").await?;
        feed.until(server, "the clear job", 400.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        if let Some(e) = feed.of("job_failed").get(failed) {
            return Err(format!("the clear job failed: {}", e["data"]));
        }
        let result = feed
            .of("job_done")
            .last()
            .map(|e| e["data"]["result"].clone())
            .unwrap_or_default();
        println!("clear done: {result}");
        Ok(result)
    }

    // Every tick while it rides: the longest it stands still with an enemy within 25 tiles, and the vehicle's lowest health.
    let ride = "storage.ride={now=0,longest=0,fought=0,low=1e9} script.on_nth_tick(1,function() local a=storage.ride \
         local v for _,x in ipairs(game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}) do if x.get_driver() then v=x end end if not v then return end a.low=math.min(a.low,v.health) \
         if v.surface.count_entities_filtered{force='enemy',position=v.position,radius=25,type={'unit','turret','unit-spawner'}}==0 then a.now=0 return end \
         a.fought=a.fought+1 if math.abs(v.speed)<0.02 then a.now=a.now+1 a.longest=math.max(a.longest,a.now) else a.now=0 end end) rcon.print(1)".to_string();
    const RODE: &str = "script.on_nth_tick(1,nil) local a=storage.ride rcon.print(a.longest..' '..a.fought..' '..math.floor(a.low))";

    // (c) Too little: refused with what it needs, and status lists the nest.
    server
        .lua(&stage("{'gun-turret',1},{'firearm-magazine',5}"))
        .await?;
    let refused = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    println!("clear refused: {}", refused.error);
    check!(
        "defense/clear",
        !refused.ok
            && refused.error.contains("short ")
            && refused.error.contains("firearm-magazine"),
        "refused with what it needs: {}",
        refused.error
    );
    let status = tool(&feed, "defense", json!({})).await?;
    check_eq!(
        "defense/clear",
        status["nests"]["total"],
        json!(4),
        "status lists them: {status}"
    );
    let clean = feed.game.tool("clear", json!({"polluted": true})).await?;
    check!(
        "defense/clear",
        !clean.ok && clean.error.contains("pollution reaches"),
        "none reached by pollution: {}",
        clean.error
    );

    server
        .lua("game.surfaces[1].pollute({60,0},1000) rcon.print(1)")
        .await?;
    let dirty = feed.game.tool("clear", json!({"polluted": true})).await?;
    check!(
        "defense/clear",
        !dirty.ok && dirty.error.contains("can't be beaten"),
        "the polluted nest is found: {}",
        dirty.error
    );

    // Biters left over from a round, on it when the next round is judged short: shot first, then the magazines are made and the nest
    // taken. (Made to happen: once the first turrets are picked up, the magazines are cut to 20 and a biter stands 30 tiles off.)
    server
        .lua(&stage(
            "{'submachine-gun',1},{'gun-turret',1},{'firearm-magazine',8}",
        ))
        .await?;
    server
        .mod_lua("local c=game.surfaces[1].create_entity{name='steel-chest',position={0.5,-5.5},force='player'} c.insert{name='iron-plate',count=900} c.insert{name='copper-plate',count=300} mod('memory').designate(storage.engineers[0],c,'storage') storage.engineers[0].own_view=nil rcon.print(1)")
        .await?;
    server
        .lua(&format!(
            "storage.left_over={{}} script.on_nth_tick(1,function() local s,a=game.surfaces[1],storage.left_over local n=s.count_entities_filtered{{type='ammo-turret'}} \
             if n>0 then a.had=true elseif a.had and not a.done then a.done=true local e={E} local m=e.get_item_count('firearm-magazine') \
             if m>20 then e.remove_item{{name='firearm-magazine',count=m-20}} end \
             s.create_entity{{name='small-biter',position={{e.position.x-30,e.position.y}},force='enemy'}}.disabled_by_script=true end end) rcon.print(1)"
        ))
        .await?;
    // (And the job has made things three times already: rounds that brought something down don't count against it.)
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    server
        .mod_lua("storage.engineers[0].job.then_job.gathered=3 rcon.print(1)")
        .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the clear job", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let answered = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    server
        .lua("script.on_nth_tick(1,nil) rcon.print(1)")
        .await?;
    check_eq!(
        "defense/clear-leftover",
        server.lua(LEFT).await?.trim(),
        "0",
        "the nest is taken; the job answered {answered}"
    );
    server.lua("game.speed=1 rcon.print(1)").await?;

    // Short of turrets and magazines, but the plates for them are in a chest of ours: fetched, crafted, and the nest taken. Then
    // with some finished magazines in a second chest: it arms from the chest first, and what is still short is made when the fight is judged.
    for (finished, what) in [(0, "plates only"), (10, "finished magazines too")] {
        server
            .lua(&stage(
                "{'submachine-gun',1},{'gun-turret',1},{'firearm-magazine',8}",
            ))
            .await?;
        server
            .mod_lua(&format!(
                "local c=game.surfaces[1].create_entity{{name='steel-chest',position={{0.5,-5.5}},force='player'}} \
                 c.insert{{name='iron-plate',count=900}} c.insert{{name='copper-plate',count=300}} mod('memory').designate(storage.engineers[0],c,'storage') storage.engineers[0].own_view=nil if {finished}>0 then local m=game.surfaces[1].create_entity{{name='steel-chest',position={{-4.5,-5.5}},force='player'}} m.insert{{name='firearm-magazine',count={finished}}} mod('memory').designate(storage.engineers[0],m,'storage') end rcon.print(1)"
            ))
            .await?;
        // (And, once, more magazines put into each of its turrets by somebody else: what it says it fired stays what was fired.)
        server
            .lua(
                "storage.fed={} script.on_nth_tick(1,function() for _,t in ipairs(game.surfaces[1].find_entities_filtered{name='gun-turret'}) do \
                 if not storage.fed[t.unit_number] and t.get_item_count()>0 then storage.fed[t.unit_number]=true t.insert{name='firearm-magazine',count=30} end end end) rcon.print(1)",
            )
            .await?;
        let result = run_at(server, &mut feed, json!({"x": 60, "y": 0}))
            .await
            .map_err(|e| format!("[defense/clear-makes] {what}: {e}"))?;
        server
            .lua("script.on_nth_tick(1,nil) rcon.print(1)")
            .await?;
        check!(
            "defense/clear-spent",
            result["ammo_used"].is_object(), // (by ammo name; 0 when none)
            "{what}: magazines were fired, whatever else went into the turrets: {result}"
        );
        check_eq!(
            "defense/clear-makes",
            server.lua(LEFT).await?.trim(),
            "0",
            "{what}: the nest is taken; the job answered {result}"
        );
        server.lua("game.speed=1 rcon.print(1)").await?;
    }

    // The path walked, not the straight line: a lake bends the way past a worm, and that is refused (a worm too big to take first; a small one is
    // taken first by the job itself: `vehammo` adopt).
    server
        .lua(&stage("{'gun-turret',12},{'piercing-rounds-magazine',200},{'submachine-gun',1},{'firearm-magazine',100}"))
        .await?;
    let lake = |tile: &str| {
        format!(
            "local t={{}} for x=20,24 do for y=-40,14 do t[#t+1]={{name='{tile}',position={{x,y}}}} end end game.surfaces[1].set_tiles(t) rcon.print(1)"
        )
    };
    server.lua(&lake("water")).await?;
    server
        .lua("for _,y in ipairs({36,-62}) do game.surfaces[1].create_entity{name='behemoth-worm-turret',position={22,y},force='enemy'} end rcon.print(1)")
        .await?;
    let failed = feed.count("job_failed");
    tool(&feed, "clear", json!({"x": 60, "y": 0, "radius": 16})).await?;
    feed.until(server, "the refused walk", 60.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    println!("clear path: {why}");
    check!(
        "defense/clear",
        why.contains("passes within reach of the behemoth-worm-turret at {x = 22")
            && why.contains("taken first"),
        "the walked path is checked, and a blocker that can't be beaten first is said: {why}"
    );
    server.lua(&lake("grass-1")).await?;

    // (a) Turret creep, with the turrets and magazines in a chest.
    server
        .lua(&stage("{'submachine-gun',1},{'firearm-magazine',100}"))
        .await?;
    server
        .lua("local c=game.surfaces[1].create_entity{name='steel-chest',position={-3.5,3.5},force='player'} c.insert{name='gun-turret',count=12} c.insert{name='piercing-rounds-magazine',count=200} rcon.print(1)")
        .await?;
    ping_at(server, -3.5, 3.5).await?;
    let r = run(server, &mut feed).await?;
    let (placed, back) = (
        r["turrets_placed"].as_i64().unwrap_or(0),
        r["turrets_recovered"].as_i64().unwrap_or(0),
    );
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0
            && r["nests_left"] == json!(0)
            && r["methods"]["turrets"] == json!(true),
        "turret creep clears the nest: {r}"
    );
    check!(
        "defense/clear",
        placed >= 2 && back * 4 >= placed * 3,
        "and takes its turrets back: {back} of {placed}"
    );

    // (b) Artillery from range.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage("{'gun-turret',12},{'piercing-rounds-magazine',200},{'submachine-gun',1},{'firearm-magazine',100}"))
        .await?;
    server
        .lua("local a=game.surfaces[1].create_entity{name='artillery-turret',position={-60,0},force='player'} a.insert{name='artillery-shell',count=15} a.artillery_auto_targeting=false rcon.print(1)")
        .await?;
    let r = run(server, &mut feed).await?;
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0
            && r["methods"]["artillery"] == json!(true)
            && r["turrets_placed"] == json!(0),
        "artillery clears it from range: {r}"
    );

    // Survivors: biters that come once the shells have done the nest are met with turrets put down and picked up again.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server.lua(&stage("{'gun-turret',4},{'piercing-rounds-magazine',100},{'submachine-gun',1},{'firearm-magazine',100}")).await?;
    // (A survivor of the scene before may have bitten its artillery turret, watched now: not this scene's attack.)
    server
        .mod_lua("local r=storage.engineers[0] if r.defense then r.defense.last=nil end local a=game.surfaces[1].create_entity{name='artillery-turret',position={-60,0},force='player'} a.insert{name='artillery-shell',count=15} a.artillery_auto_targeting=false rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    server
        .until("the shelled nest gone", 120.0, async || {
            Ok((num(server, LEFT).await? == 0.0).then_some(()))
        })
        .await?;
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for i=1,6 do local u=s.create_entity{{name='small-biter',position={{40,i*2-7}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(1)"))
        .await?;
    feed.until(server, "the guard over", 120.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let r = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("clear survivors: {r}");
    check!(
        "defense/clear",
        r["survivors"]["turrets_put_down"].as_i64().unwrap_or(0) >= 2
            && num(
                server,
                &format!("local e={E} rcon.print(e and e.health>0 and 1 or 0)")
            )
            .await?
                == 1.0
            && num(
                server,
                "rcon.print(game.surfaces[1].count_entities_filtered{type='ammo-turret'})"
            )
            .await?
                == 0.0,
        "turrets put down against them and picked up: {r}"
    );

    // Worms out-range the gun turret. Big ones with no armor: the dash to place turrets would cost too much, and it says so.
    // Medium ones in heavy armor: it goes in from its own side, waits out of reach, and kites a rush of biters while waiting.
    server.lua("game.speed=1 rcon.print(1)").await?;
    let worms = stage(
        "{'gun-turret',12},{'piercing-rounds-magazine',200},{'submachine-gun',1},{'piercing-rounds-magazine',100}",
    );
    server
        .lua(
            &worms
                .replace("small-worm-turret", "big-worm-turret")
                .replace(
                    "{'piercing-rounds-magazine',200}",
                    "{'uranium-rounds-magazine',200}",
                ),
        )
        .await?;
    // (A biter of the scene before may have bitten its artillery turret, watched now: not this scene's attack.)
    server
        .mod_lua("local r=storage.engineers[0] r.entity.get_inventory(defines.inventory.character_armor).clear() if r.defense then r.defense.last=nil end rcon.print(1)")
        .await?;
    let refused = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    println!("clear big refused: {}", refused.error);
    check!(
        "defense/clear",
        !refused.ok
            && refused
                .error
                .contains("big-worm-turret out-ranges gun-turret"),
        "big worms with no armor: refused with why: {}",
        refused.error
    );
    server
        .lua(&worms.replace("small-worm-turret", "medium-worm-turret"))
        .await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    println!("clear medium: {started}");
    server
        .until("waiting out of reach", 60.0, async || {
            let t = server.mod_lua("local r=storage.engineers[0] local j=r.job rcon.print(j and j.stage=='wait' and j.walked_off and 1 or 0)").await?;
            Ok((t.trim() == "1").then_some(()))
        })
        .await?;
    let at = server.lua(&format!("local e={E} local p=e.position for i=1,3 do local u=e.surface.create_entity{{name='small-biter',position={{p.x-6,p.y+i*2-4}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(p.x..' '..p.y)")).await?;
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let dodged = server
        .mod_lua("rcon.print(storage.engineers[0].job and storage.engineers[0].job.dodged or 0)")
        .await?;
    println!(
        "clear dodge: from {} moved ticks {}",
        at.trim(),
        dodged.trim()
    );
    check!(
        "defense/clear",
        number(&dodged) >= 20.0,
        "it kites while waiting: {dodged}"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the medium worms job", 400.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let r = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("clear medium done: {r}");
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0
            && r["methods"]["turrets"] == json!(true)
            && num(
                server,
                &format!("local e={E} rcon.print(e and e.health or 0)")
            )
            .await?
                > 100.0,
        "the medium worms are cleared and the engineer is well: {r}"
    );

    // Turret ammo by threat: a big group near gets more than the floor (under half a stack, none dry), two small biters the floor.
    server.lua("game.speed=1 rcon.print(1)").await?;
    for (n, name, big) in [(24, "medium-biter", true), (2, "small-biter", false)] {
        server
            .lua(&stage(
                "{'gun-turret',4},{'firearm-magazine',400},{'submachine-gun',1}",
            ))
            .await?;
        server
            .lua(&format!("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{{force='player',type='ammo-turret'}}) do x.destroy() end for i=1,{n} do local u=s.create_entity{{name='{name}',position={{70+(i%5),-6+i%7}},force='enemy'}} u.commandable.set_command{{type=defines.command.stop}} end rcon.print(1)"))
            .await?;
        let done = feed.count("job_done");
        let started = tool(
            &feed,
            "fortify",
            json!({"x": 30, "y": 0, "radius": 6, "turrets": 4, "walls": false}),
        )
        .await?;
        server.lua("game.speed=5 rcon.print(1)").await?;
        feed.until(server, "the fortify job", 240.0, |f| {
            f.count("job_done") > done
        })
        .await?;
        server.lua("game.speed=1 rcon.print(1)").await?;
        let each = started["turrets"]["ammo_each"].as_i64().unwrap_or(0);
        let held = num(server, "local m=1e9 for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret'}) do m=math.min(m,t.get_inventory(defines.inventory.turret_ammo).get_item_count()) end rcon.print(m)").await?;
        println!(
            "fortify ammo vs {n} {name}: {} {}",
            started["turrets"]["ammo_each"], started["turrets"]["ammo_for"]
        );
        if big {
            check!(
                "defense/clear",
                each > 10 && each <= 100 && held >= each as f64,
                "a big group: {each} each, the least loaded holds {held}"
            );
        } else {
            check!(
                "defense/clear",
                each == 10 && held == 10.0,
                "two small biters: the floor, {each} each, the least loaded holds {held}"
            );
        }
    }

    // A turret nearly dry under attack is reloaded in the middle of another job, which then goes on. (The biters stand 25 tiles from the turret: inside the 35 the mod
    // calls an attack, outside its range, or it would shoot them before the mod's next look and there'd be no attack to reload under.)
    server
        .lua(&stage("{'firearm-magazine',100},{'submachine-gun',1}"))
        .await?;
    server
        .mod_lua("local s=game.surfaces[1] local r=storage.engineers[0] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end local t=s.create_entity{name='gun-turret',position={12,12},force='player'} t.insert{name='firearm-magazine',count=2} r.built=r.built or {} r.built[t.unit_number]=t storage.reload_turret=t for i=1,3 do local u=s.create_entity{name='small-biter',position={36+i,14},force='enemy'} u.commandable.set_command{type=defines.command.stop} end rcon.print(1)")
        .await?;
    server
        .mod_lua("storage.engineers[0].defense.next_upkeep=nil storage.job_log={} rcon.print(1)")
        .await?;
    let walked = feed.count("job_done");
    tool(&feed, "walk_to", json!({"x": 0, "y": -70})).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    // (The three biters are kept where they stand - they wander off now and then, and then there is no attack to reload under.)
    for _ in 0..480 {
        server
            .lua("local n=0 for _,u in pairs(game.surfaces[1].find_entities_filtered{name='small-biter',force='enemy'}) do n=n+1 u.teleport({36+n,14}) u.commandable.set_command{type=defines.command.stop} end rcon.print(n)")
            .await?;
        feed.poll().await?;
        if feed.count("job_done") > walked {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let doing = server
        .mod_lua("local r=storage.engineers[0] local j=r.job rcon.print((j and (j.kind..' '..tostring(j.stage)) or 'no job')..' at '..serpent.line(r.entity.position)..' health '..r.entity.health..' log '..table.concat(storage.job_log or {}, ' ; '))")
        .await?;
    check!(
        "defense/clear",
        feed.count("job_done") > walked,
        "the walk's own job_done came ({doing})"
    );
    // (Where the walk ended is in its own job_done; and the job log must show it set aside for the reload, put back, and ended on its own:
    // a job that vanished with no end event would have no 'done walk'.)
    let log = server
        .mod_lua("rcon.print(table.concat(storage.job_log or {}, ' ; '))")
        .await?;
    let ammo = num_mod(
        server,
        "rcon.print(storage.reload_turret.get_inventory(defines.inventory.turret_ammo).get_item_count())",
    )
    .await?;
    let at = |what: &str| log.find(what);
    check!(
        "defense/clear",
        ammo >= 10.0
            && matches!((at("aside-for-reload walk"), at("resume walk"), at("done walk")), (Some(a), Some(b), Some(c)) if a < b && b < c),
        "the walk was set aside for the reload, put back and ended with its own job_done: {log}"
    );
    let ended = feed.of("job_done");
    let y = ended
        .last()
        .and_then(|e| e["data"]["result"]["position"]["y"].as_f64())
        .unwrap_or(0.0);
    check!(
        "defense/clear",
        y < -60.0,
        "the walk went on to its target after the reload (ended at y {y})"
    );

    // (d) A spidertron with rockets.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'rocket',200},{'submachine-gun',1},{'firearm-magazine',100}",
        ))
        .await?;
    server
        .lua("game.surfaces[1].create_entity{name='spidertron',position={4,4},force='player'} rcon.print(1)")
        .await?;
    server.lua(&ride).await?;
    let r = run(server, &mut feed).await?;
    let rode = server.lua(RODE).await?;
    println!("clear spidertron ride: {rode}");
    let still: Vec<f64> = rode
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    check!(
        "defense/clear",
        still.len() == 3 && still[1] >= 10.0 && still[0] * 10.0 < still[1],
        "the spidertron keeps moving while it fights: never still for a tenth of the fight (longest still, ticks fighting, lowest health: {rode})"
    );
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0 && r["methods"]["spidertron"] == json!(true),
        "the spidertron clears it: {r}"
    );

    // Loose units: clear at a point with no nest kills them on foot; a clear ends only when none of the nest's are left.
    server.lua("game.speed=5 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100}",
        ))
        .await?;
    server
        .lua("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end for i=1,2 do s.create_entity{name='small-biter',position={30,i*3},force='enemy'} end rcon.print(1)")
        .await?;
    let r = run_at(server, &mut feed, json!({"x": 30, "y": 3, "radius": 20})).await?;
    check!(
        "defense/clear",
        r["units_killed"] == json!(2) && r["units_left"] == json!(0),
        "clear at a point with only two biters kills them: {r}"
    );
    // A survivor is hunted before the job reports: one nest cleared by shells, a biter left loose.
    server.lua(&stage("{'submachine-gun',1},{'piercing-rounds-magazine',100},{'gun-turret',6},{'firearm-magazine',100}")).await?;
    server.lua(ONE).await?;
    server
        .lua("local s=game.surfaces[1] s.create_entity{name='small-biter',position={44,-4},force='enemy'} rcon.print(1)")
        .await?;
    let r = run_at(server, &mut feed, json!({"x": 60, "y": 0})).await?;
    check!(
        "defense/clear",
        r["units_left"] == json!(0)
            && num(
                server,
                "rcon.print(#game.surfaces[1].find_entities_filtered{type='unit',force='enemy'})"
            )
            .await?
                == 0.0,
        "no unit of the nest is left when clear reports: {r}"
    );

    // A survivor that runs to another nest: a weak one is followed and cleared, a strong one is reported and left.
    for (strong, nest_b) in [
        (false, "{'biter-spawner',60,56}"),
        (
            true,
            "{'biter-spawner',60,56},{'big-worm-turret',54,56},{'big-worm-turret',66,56},{'big-worm-turret',60,62}",
        ),
    ] {
        server.lua("game.speed=1 rcon.print(1)").await?;
        server
            .lua(&stage("{'submachine-gun',1},{'piercing-rounds-magazine',100},{'gun-turret',12},{'firearm-magazine',100}"))
            .await?;
        server.lua(ONE).await?;
        server
            .lua(&format!(
                "local s=game.surfaces[1] storage.other={{}} for _,n in ipairs({{{nest_b}}}) do storage.other[#storage.other+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
                 local u=s.create_entity{{name='small-biter',position={{58,52}},force='enemy'}} u.commandable.set_command{{type=defines.command.stop}} rcon.print(1)"
            ))
            .await?;
        let r = run_at(server, &mut feed, json!({"x": 60, "y": 0, "radius": 20})).await?;
        let left = num(server, "local n=0 for _,t in ipairs(storage.other) do if t.valid then n=n+1 end end rcon.print(n)").await?;
        if strong {
            check!(
                "defense/clear",
                left == 4.0
                    && r["fled_to"]["at"].is_object()
                    && r["stopped"]
                        .as_str()
                        .is_some_and(|t| t.contains("survivor")),
                "a survivor at a strong nest is reported, not followed: {r} ({left} of it left)"
            );
        } else {
            // (Sent at a spawner and a worm, followed to a spawner: two nests and one worm, the followed one no worm.)
            let counted = r["nests_destroyed"] == json!(2) && r["worms_destroyed"] == json!(1);
            check!(
                "defense/clear",
                left == 0.0 && r["followed"] == json!(1) && r["units_left"] == json!(0) && counted,
                "a survivor at a weak nest is followed, cleared and counted as a nest: {r}"
            );
        }
    }

    // (e) On foot, one nest and a small worm, no turrets: refused while the damage is more than armor and health cover, won with
    // fish to eat.
    const ONE: &str = "for _,i in ipairs({2,4}) do storage.nest[i].destroy() end rcon.print(1)";
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100}",
        ))
        .await?;
    server.lua(ONE).await?;
    let refused = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    println!("clear foot refused: {}", refused.error);
    check!(
        "defense/clear",
        !refused.ok && refused.error.contains("damage over") && refused.error.contains("0 healing"),
        "on foot without healing: refused with the numbers: {}",
        refused.error
    );
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100},{'raw-fish',20}",
        ))
        .await?;
    server.lua(ONE).await?;
    let r = run(server, &mut feed).await?;
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0
            && r["methods"]["on foot"] == json!(true)
            && num(
                server,
                &format!("local e={E} rcon.print(e and e.health or 0)")
            )
            .await?
                > 0.0,
        "on foot the small nest falls: {r}"
    );

    // (f) A tank, for the whole group.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100},{'coal',20}",
        ))
        .await?;
    server
        .lua("game.surfaces[1].create_entity{name='tank',position={4,6},force='player'} rcon.print(1)")
        .await?;
    let r = run(server, &mut feed).await?;
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0 && r["methods"]["vehicle"] == json!(true),
        "the tank clears it: {r}"
    );

    // (f2) The gun runs dry mid-fight with little left: it is loaded with that and fired, not left holding it.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100},{'coal',40}",
        ))
        .await?;
    server
        .lua("game.surfaces[1].create_entity{name='tank',position={4,6},force='player'} rcon.print(1)")
        .await?;
    let before = feed.count("job_done") + feed.count("job_failed");
    tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    server
        .until("firing from the tank", 60.0, async || {
            Ok((modl(
                server,
                "local j = storage.engineers[0].job rcon.print(j and j.stage == 'combat')",
            )
            .await?
            .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    // (Two magazines in the pack, none anywhere else.)
    modl(server, "local e = storage.engineers[0].entity local t = game.surfaces[1].find_entities_filtered{name='tank'}[1] local m = 'piercing-rounds-magazine' \
        for _, inv in ipairs({t.get_inventory(defines.inventory.car_ammo), t.get_inventory(defines.inventory.car_trunk), e.get_main_inventory(), e.get_inventory(defines.inventory.character_ammo)}) do inv.remove{name = m, count = 1000} end \
        e.get_main_inventory().insert{name = m, count = 2} rcon.print(1)").await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the dry clear", 300.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let held = modl(server, "local m = 'piercing-rounds-magazine' local t = game.surfaces[1].find_entities_filtered{name='tank'}[1] \
        rcon.print(storage.engineers[0].entity.get_item_count(m) + (t and t.get_item_count(m) or 0))").await?;
    check!(
        "defense/clear",
        held.trim() == "0",
        "the two magazines left were loaded and fired ({} still held)",
        held.trim()
    );

    // (g) A tank against medium worms and spitters: it never stops among them, and comes out well.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(
            // (A passing ride drinks 15 of 20 coal; a longer one ran it dry on the way out and stood there.)
            &stage("{'submachine-gun',1},{'piercing-rounds-magazine',400},{'coal',40}")
                .replace("small-worm-turret", "medium-worm-turret"),
        )
        .await?;
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} s.create_entity{{name='tank',position={{4,6}},force='player'}} for i=1,6 do local u=s.create_entity{{name='medium-spitter',position={{52,i*3-10}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(1)"))
        .await?;
    server.lua(&ride).await?;
    let r = run(server, &mut feed).await?;
    let rode = server.lua(RODE).await?;
    println!("clear tank ride: {rode}");
    let n: Vec<f64> = rode
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0 && r["methods"]["vehicle"] == json!(true),
        "the tank takes the medium worms: {r}"
    );
    check!(
        "defense/clear",
        n.len() == 3 && n[1] > 120.0 && n[0] < 60.0 && n[2] > 1000.0,
        "always moving while it fights (longest still, ticks fighting, lowest health: {rode})"
    );

    // (h) Sitting in a car with no job when biters hit it: it drives off.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server.lua(&stage("{'coal',5}")).await?;
    let turrets = server.mod_lua("rcon.print(tostring(prototypes.entity.car.turret_rotation_speed)..' '..tostring(prototypes.entity.tank.turret_rotation_speed))").await?;
    println!("clear turrets: {turrets}");
    check!(
        "defense/clear",
        !turrets.contains("nil"),
        "car and tank guns turn: {turrets}"
    );
    server
        .lua(&format!("local s=game.surfaces[1] for _,t in ipairs(s.find_entities_filtered{{force='enemy'}}) do t.destroy() end local e={E} local c=s.create_entity{{name='car',position={{4,4}},force='player'}} c.get_fuel_inventory().insert{{name='coal',count=5}} c.set_driver(e) storage.test_car=c for i=1,3 do local u=s.create_entity{{name='small-biter',position={{14,i*2}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=c,distraction=defines.distraction.none}} end rcon.print(1)"))
        .await?;
    server
        .until("the car driven off", 30.0, async || {
            let d = num(server, "local c=storage.test_car rcon.print(c.valid and math.sqrt((c.position.x-4)^2+(c.position.y-4)^2) or 0)").await?;
            Ok((d > 15.0).then_some(()))
        })
        .await?;
    Ok(())
}
