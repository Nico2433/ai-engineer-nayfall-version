use super::*;

/// A hostile hits the engineer: the app is told, the job waits and goes on, observe says it is under attack.
pub(super) async fn attacked(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{-150,120}}) \
             e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=100}} e.insert{{name=\"light-armor\"}} rcon.print(1)"
        ))
        .await?;
    let first = feed.count("engineer_attacked");
    let jobs_before = feed.count("job_done");
    tool(feed, "walk_to", json!({"x": -150, "y": 190})).await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for i=1,3 do local u=s.create_entity{{name=\"small-biter\",position={{e.position.x+1.5+i*0.3,e.position.y+i*0.4}},force=\"enemy\"}} \
             u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} if i==1 then e.damage(4,game.forces.enemy,\"physical\",u) end end rcon.print(1)"
        ))
        .await?;
    feed.until(server, "engineer_attacked", 60.0, |f| {
        f.count("engineer_attacked") > first
    })
    .await?;
    let ev = feed
        .of("engineer_attacked")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("engineer_attacked: {}", ev["data"]);
    check_eq!(
        "defense/attacked",
        ev["data"]["attacker"],
        json!("small-biter"),
        "it names the attacker"
    );
    check!(
        "defense/attacked",
        ev["data"]["health"].is_number() && ev["data"]["reaction"].is_string(),
        "health and reaction: {}",
        ev["data"]
    );
    let o = tool(feed, "observe", json!({"radius": 8})).await?;
    check!(
        "defense/attacked",
        o["engineer"]["under_attack"].is_string(),
        "observe says it is under attack while it lasts: {}",
        o["engineer"]
    );
    // It fights (armed, healthy) and the walk then goes on to its end.
    feed.until(server, "the walk resuming to its end", 120.0, |f| {
        f.count("job_done") > jobs_before
    })
    .await?;
    let at = server
        .lua_json(&format!(
            "local e={E} rcon.print(helpers.table_to_json(e.position))"
        ))
        .await?;
    check!(
        "defense/attacked",
        (at["y"].as_f64().unwrap_or(0.0) - 190.0).abs() < 3.0,
        "the walk went on to its target after the fight: {at}"
    );
    let left = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name=\"small-biter\",position={-150,190},radius=40})",
    )
    .await?;
    check_eq!("defense/attacked", left, 0.0, "the biters are dead");
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// Under a cease-fire of ours alone the engine's enemy searches see nobody, and the biters still attack: the searches go by
/// the rule (core/enemies).
pub(super) async fn one_sided(server: &Server) -> R<()> {
    let got = modl(
        server,
        "local s=game.surfaces[1] local f=game.forces.player \
         local e=s.find_entities_filtered{type='character'}[1] local p={e.position.x+12,e.position.y} \
         local u=s.create_entity{name='small-biter',position=p,force='enemy'} u.disabled_by_script=true \
         local function nearest() return s.find_nearest_enemy{position=e.position,max_distance=40,force=f}~=nil end \
         local before=nearest() f.set_cease_fire('enemy',true) \
         local units=#s.find_enemy_units(u.position,10,f) local engine=nearest() \
         local kinds=mod('defense_expect').kinds_near(s,f,u.position,10)['small-biter'] or 0 \
         local hit=mod('defense').real_attack(e,{force=game.forces.enemy}) \
         u.destroy() f.set_cease_fire('enemy',false) rcon.print(table.concat({tostring(before),units,tostring(engine),kinds,tostring(hit)},' '))",
    )
    .await?;
    check_eq!(
        "defense/one-sided",
        got.trim(),
        "true 1 false 1 true",
        "nearest seen at peace; under our cease-fire: the engine's count, its nearest, the kinds round the biter, a hit with no cause named counted"
    );
    println!("one-sided cease-fire: {got}");
    Ok(())
}

/// What `threat` reads of real weapons: beams (laser and tesla turrets, tesla ammo) do damage, a shotgun's pellets are all
/// counted, a flat resistance bites every hit, and the laser turret's computed rate is what it does to a target.
pub(super) async fn damage_reading(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(60, true)).await?;
    const T: &str = "local T = mod('threat') ";
    println!("tesla ammo: {}", modl(server, "local T=mod('threat') local a=T.ammo('tesla-ammo') rcon.print('own='..tostring(a.own)..' radius='..tostring(a.radius)..' spreads='..tostring(a.spreads)..' chain='..tostring(a.chain)..' line='..tostring(a.line)..' hits='..#(a.hits or {})..' dmg='..serpent.line(a.damage)..' forces='..serpent.line(a.forces))").await?);
    let read = server
        .mod_lua(&format!(
            "{T}local function sum(i) local n=0 for _,v in pairs(i.damage) do n=n+v end return n end \
             local o={{laser=sum(T.attack(prototypes.entity['laser-turret'])),tesla=sum(T.attack(prototypes.entity['tesla-turret'])),tesla_ammo=sum(T.ammo('tesla-ammo')),\
             pellets=sum(T.ammo('piercing-shotgun-shell')),light=T.per_shot(T.ammo('firearm-magazine'),{{physical={{decrease=20,percent=0}}}}),\
             heavy=T.per_shot(T.ammo('cannon-shell'),{{physical={{decrease=20,percent=0}}}}),shells=T.ammo('piercing-shotgun-shell').hits,th=T.attack(prototypes.entity['tesla-turret']).hits,ta=T.ammo('tesla-ammo').hits}} rcon.print(helpers.table_to_json(o))"
        ))
        .await?;
    println!("threat read: {read}");
    let r: Value = serde_json::from_str(read.trim()).map_err(|e| format!("{e}: {read}"))?;
    let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
    check!(
        "defense/threat",
        n("laser") > 0.0 && n("tesla") > 0.0 && n("tesla_ammo") > 0.0,
        "beams and chains are read: {r}"
    );
    // (A piercing shell is 16 pellets of 8; one pellet alone would be 8.)
    check!("defense/threat", n("pellets") >= 80.0, "pellets: {r}");
    check!(
        "defense/threat",
        n("light") < 1.0 && n("heavy") > 500.0,
        "a flat 20 stops bullets, not a shell: {r}"
    );
    for turret in ["laser-turret", "tesla-turret"] {
        server
            .lua(&format!("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{{area={{{{-30,-30}},{{30,30}}}}}}) do if x.valid and x.type~='character' then x.destroy() end end s.create_entity{{name='electric-energy-interface',position={{0,6}},force='player'}} s.create_entity{{name='substation',position={{3,3}},force='player'}} \
                 s.create_entity{{name='{turret}',position={{0,0}},force='player'}} local t=s.create_entity{{name='behemoth-biter',position={{10,0}},force='enemy'}} t.disabled_by_script=true storage.dummy=t rcon.print(1)"))
            .await?;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        const AT: &str =
            "local d=storage.dummy rcon.print(game.tick..' '..(d.valid and d.health or 0))";
        server
            .lua("storage.dummy.health=storage.dummy.max_health rcon.print(1)")
            .await?;
        // (Twenty seconds: ten shots of the tesla turret. In four, one shot more or less at the ends was half as much again.)
        let first = server.lua(AT).await?;
        server.lua("game.speed=5 rcon.print(1)").await?;
        wait_ticks(server, 1200).await?;
        let last = server.lua(AT).await?;
        server.lua("game.speed=1 rcon.print(1)").await?;
        let two = |t: &str| -> (f64, f64) {
            let mut v = t.split_whitespace().filter_map(|x| x.parse().ok());
            (v.next().unwrap_or(0.0), v.next().unwrap_or(0.0))
        };
        let ((t0, h0), (t1, h1)) = (two(&first), two(&last));
        // (A behemoth heals 6 a second.)
        let measured = (h0 - h1) / ((t1 - t0) / 60.0) + 6.0;
        let computed = num_mod(
            server,
            &format!("{T}local p=prototypes.entity['{turret}'] local ap=p.attack_parameters rcon.print(T.per_shot(T.attack(p),T.resistances(prototypes.entity['behemoth-biter']),ap.damage_modifier)*60/ap.cooldown)"),
        )
        .await?;
        println!("threat {turret}: measured {measured:.1} a second, computed {computed:.1}");
        check!(
            "defense/threat",
            (computed - measured).abs() <= 0.25 * measured,
            "{turret}'s rate: measured {measured:.1}, computed {computed:.1}"
        );
    }
    Ok(())
}

/// The owner's examples, decided by the resistance numbers: against an Explosive_biters nest the laser tank is taken over the
/// flame tank (fire and explosion do nothing to them), against a Cold_biters nest the flame tank over the laser tank.
pub(super) async fn families(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-combat"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    for (family, wanted) in [
        ("explosive", "vehicle-laser-tank"),
        ("cold", "vehicle-flame-tank"),
    ] {
        let nest = server
            .lua(&format!(
                "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do if x.valid then x.destroy() end end \
                 for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
                 for _,i in ipairs({{{{'laser-cannon-battery-piercing',200}},{{'flamejet-ammo',200}},{{'coal',50}}}}) do e.insert{{name=i[1],count=i[2]}} end \
                 s.create_entity{{name='vehicle-laser-tank',position={{6,6}},force='player'}} s.create_entity{{name='vehicle-flame-tank',position={{-6,6}},force='player'}} \
                 local names={{}} for n,p in pairs(prototypes.get_entity_filtered{{{{filter='type',type='unit-spawner'}}}}) do if n:find('{family}') then names[#names+1]=n end end table.sort(names) \
                 if names[1] then s.create_entity{{name=names[1],position={{60,0}},force='enemy'}} end rcon.print(tostring(names[1]))"
            ))
            .await?;
        println!("combat {family}: nest {nest}");
        let r = feed
            .game
            .tool("clear", json!({"x": 60, "y": 0, "radius": 16}))
            .await?;
        println!("combat {family}: {} {}", r.result, r.error);
        check_eq!(
            "defense/combat",
            r.result["first"]["vehicle"],
            json!(wanted),
            "against {family} biters: {} {}",
            r.result,
            r.error
        );
        tool(&feed, "stop", json!({})).await?;
        server
            .lua(&format!("local e={E} if e then local v=e.vehicle if v then v.set_driver(nil) end end rcon.print(1)"))
            .await?;
    }

    // Crucible's lens laser turret needs power and lenses: fortify puts it only where a pole supplies it, loaded with lenses.
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do if x.valid then x.destroy() end end for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='planet-crucible-laser-turret',count=2}} e.insert{{name='planet-crucible-lens-0',count=40}} \
             s.create_entity{{name='electric-energy-interface',position={{30,10}},force='player'}} s.create_entity{{name='substation',position={{30,6}},force='player'}} rcon.print(1)"))
        .await?;
    let started = tool(
        &feed,
        "fortify",
        json!({"x": 30, "y": 0, "radius": 5, "turrets": 2, "walls": false}),
    )
    .await?;
    println!("combat crucible: {}", started["turrets"]);
    check!(
        "defense/combat",
        started["turrets"]["item"] == json!("planet-crucible-laser-turret")
            && started["turrets"]["ammo"] == json!("planet-crucible-lens-0"),
        "the lens laser turret is placed on power and loaded with lenses: {started}"
    );
    tool(&feed, "stop", json!({})).await?;
    let dark = feed
        .game
        .tool(
            "fortify",
            json!({"x": -80, "y": 0, "radius": 5, "turrets": 2, "walls": false}),
        )
        .await?;
    check!(
        "defense/combat",
        !dark.ok && dark.error.contains("no turret"),
        "where no pole supplies power it is not placed: {} {}",
        dark.result,
        dark.error
    );
    Ok(())
}

/// Damage made with an enemy force by a script (a mod's crash-ship explosion) and no attacker, with no enemy near, is no attack: no
/// base_attacked, no engineer_attacked, no evade. With an enemy military entity near, or a biter as the cause, it is one.
pub(super) async fn scripted_damage(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{150,-150}}) e.health=e.max_health \
             s.create_entity{{name='steel-chest',position={{154.5,-150.5}},force='player'}} \
             game.forces.player.set_friend('enemy',false) game.forces.enemy.set_friend('player',false) rcon.print(1)"
        ))
        .await?;
    feed.poll().await?;
    let (base0, hit0) = (feed.count("base_attacked"), feed.count("engineer_attacked"));
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local c=s.find_entities_filtered{{name='steel-chest',position={{154.5,-150.5}},radius=1}}[1] \
             c.damage(20,game.forces.enemy,'explosion') e.damage(5,game.forces.enemy,'explosion') rcon.print(1)"
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    feed.poll().await?;
    check!(
        "defense/scripted",
        feed.count("base_attacked") == base0 && feed.count("engineer_attacked") == hit0,
        "a scripted enemy-force explosion with no enemy near tells nobody ({} base_attacked, {} engineer_attacked new)",
        feed.count("base_attacked") - base0,
        feed.count("engineer_attacked") - hit0
    );
    let job = server
        .mod_lua(
            "rcon.print((storage.engineers[0].job and storage.engineers[0].job.kind) or 'none')",
        )
        .await?;
    check!(
        "defense/scripted",
        job.trim() != "evade",
        "no evade job from it: {job}"
    );
    // The same with a biter (disabled) within 40 tiles and no cause, then the engineer hit with the biter as the cause.
    server
        .mod_lua("local r=storage.engineers[0] r.deaths=nil r.defense=r.defense or {} r.defense.hit_told=nil rcon.print(1)")
        .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local u=s.create_entity{{name='small-biter',position={{165,-150}},force='enemy'}} u.disabled_by_script=true \
             local c=s.find_entities_filtered{{name='steel-chest',position={{154.5,-150.5}},radius=1}}[1] c.damage(20,game.forces.enemy,'physical') rcon.print(1)"
        ))
        .await?;
    feed.until(server, "base_attacked with a biter near", 30.0, |f| {
        f.count("base_attacked") > base0
    })
    .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local u=s.find_entities_filtered{{name='small-biter'}}[1] e.damage(4,game.forces.enemy,'physical',u) rcon.print(1)"
        ))
        .await?;
    feed.until(
        server,
        "engineer_attacked with a biter as the cause",
        30.0,
        |f| f.count("engineer_attacked") > hit0,
    )
    .await?;
    server
        .lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do u.destroy() end for _,c in pairs(game.surfaces[1].find_entities_filtered{name='steel-chest',position={154.5,-150.5},radius=2}) do c.destroy() end rcon.print(1)")
        .await?;
    Ok(())
}

/// What a bite on the base tells the model: one biter it can take with its own gun is named with the `clear` call that hunts it there
/// (run as told: it kills it, hand-crafting going on, a nest farther off left alone); a swarm it can't meet keeps the turrets' wording.
pub(super) async fn attack_note(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{area={{{{-60,-60}},{{60,60}}}},force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             local e={E} e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             for _,i in ipairs({{{{'submachine-gun',1}},{{'firearm-magazine',100}},{{'light-armor',1}},{{'iron-plate',400}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             s.create_entity{{name='transport-belt',position={{40.5,0.5}},force='player'}} s.create_entity{{name='biter-spawner',position={{150,0}},force='enemy'}} \
             e.begin_crafting{{recipe='iron-gear-wheel',count=150}} rcon.print(1)"
        ))
        .await?;
    set_kit(server, false).await?;
    let bite = async |feed: &mut Feed, names: &str| -> R<Value> {
        let before = feed.count("base_attacked");
        server
            .mod_lua("local r=storage.engineers[0] r.deaths=nil rcon.print(1)")
            .await?;
        server
            .lua(&format!(
                "local s=game.surfaces[1] local first for i,n in ipairs({names}) do local u=s.create_entity{{name=n,position={{41.8+(i%4)*0.6,0.5+math.floor(i/4)*0.6}},force='enemy'}} u.disabled_by_script=true first=first or u end \
                 s.find_entities_filtered{{name='transport-belt',position={{40.5,0.5}},radius=1}}[1].damage(10,game.forces.enemy,'physical',first) rcon.print(1)"
            ))
            .await?;
        feed.until(server, "base_attacked", 30.0, |f| {
            f.count("base_attacked") > before
        })
        .await?;
        Ok(feed
            .of("base_attacked")
            .last()
            .map(|e| e["data"].clone())
            .unwrap_or_default())
    };
    feed.poll().await?;
    let told = bite(feed, "{'small-biter'}").await?;
    let note = told["note"].as_str().unwrap_or("").to_string();
    check!(
        "defense/attack-note",
        note.contains("Call clear (x 40, y 0, radius 30)")
            && note.contains("only if more keep coming"),
        "one biter: hunt it, no turrets first ({told})"
    );
    let queued = "rcon.print(game.surfaces[1].find_entities_filtered{type='character'}[1].crafting_queue_size > 0 and storage.engineers[0].entity.get_item_count('iron-gear-wheel') or -1)";
    let gears = server.mod_lua(queued).await?;
    let done = feed.count("job_done");
    let started = tool(feed, "clear", json!({"x": 40, "y": 0, "radius": 30})).await?;
    check!(
        "defense/attack-note",
        started["units"] == json!(1),
        "the call hunts the biter there, the nest farther off left alone ({started})"
    );
    feed.until(server, "the hunt", 60.0, |f| f.count("job_done") > done)
        .await?;
    let after = server.mod_lua(queued).await?;
    println!(
        "hunt: {}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"].clone())
            .unwrap_or_default()
    );
    let state = server
        .mod_lua("local s=game.surfaces[1] rcon.print(s.count_entities_filtered{name='small-biter',position={40,0},radius=30} .. ' ' .. s.count_entities_filtered{name='biter-spawner'})")
        .await?;
    check!(
        "defense/attack-note",
        state.trim() == "0 1",
        "the biter is dead, the nest untouched ({state})"
    );
    check!(
        "defense/attack-note",
        after.trim().parse::<i64>().unwrap_or(-1) > gears.trim().parse::<i64>().unwrap_or(-1),
        "crafting by hand went on ({gears} then {after})"
    );
    server
        .lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy',type='unit'}) do u.destroy() end rcon.print(1)")
        .await?;
    let swarm = bite(feed, "{'big-biter','big-biter','big-biter','big-biter','big-biter','big-biter','big-biter','big-biter','big-biter','big-biter'}").await?;
    check!(
        "defense/attack-note",
        swarm["note"]
            .as_str()
            .is_some_and(|n| n.starts_with("Call fortify")),
        "a swarm it can't meet: turrets, as before ({swarm})"
    );
    server
        .lua("local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end for _,c in pairs(s.find_entities_filtered{name='transport-belt',position={40.5,0.5},radius=1}) do c.destroy() end game.surfaces[1].find_entities_filtered{type='character'}[1].clear_items_inside() rcon.print(1)")
        .await?;
    Ok(())
}

/// The magazine in the gun is one of the magazines it has, counted once: the same number of them gives the same "do I come through this
/// on foot", all in the slot or one there and the rest in the pack.
pub(super) async fn loaded_once(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health e.insert{{name='heavy-armor'}} e.insert{{name='submachine-gun'}} \
             for i=1,30 do local u=s.create_entity{{name='small-biter',position={{20+i%6,i/6}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"
        ))
        .await?;
    let answers = server
        .mod_lua(
            "local rec=storage.engineers[0] local e=rec.entity local function out(r,u) if not mod('match').meets(r,u,'together') then return true end end local units=e.surface.find_entities_filtered{name='small-biter'} \
             local slot=e.get_inventory(defines.inventory.character_ammo)[e.selected_gun_index] local pack=e.get_main_inventory() local seen={} local differ={} \
             for n=1,40 do pack.remove{name='firearm-magazine',count=1000} slot.set_stack{name='firearm-magazine',count=n} local a=out(rec,units)==nil \
              slot.set_stack{name='firearm-magazine',count=1} if n>1 then pack.insert{name='firearm-magazine',count=n-1} end local b=out(rec,units)==nil \
              seen[tostring(b)]=true if a~=b then differ[#differ+1]=n end end \
             for _,u in pairs(units) do u.destroy() end e.clear_items_inside() rcon.print(tostring(seen['true'])..' '..tostring(seen['false'])..' '..table.concat(differ,','))",
        )
        .await?;
    check!(
        "defense/loaded-once",
        answers.trim() == "true true",
        "it passes with enough and not with few, and the slot counts once (passes, fails, magazine counts answered differently: {answers})"
    );
    Ok(())
}

/// One answer to "do I come through this on foot": it doesn't run from nine small biters it would shrug off (and still runs from a
/// swarm it can't meet), and worn shields count even while their charge is down.
pub(super) async fn comes_through(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health rcon.print(1)"
        ))
        .await?;
    let out = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface r.job=nil \
             local function stance(name,n) for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
              e.clear_items_inside() e.insert{name='heavy-armor'} e.insert{name='submachine-gun'} e.insert{name='firearm-magazine',count=100} e.health=e.max_health \
              local first for i=1,n do local u=s.create_entity{name=name,position={9+i%5,-4+i/5},force='enemy'} u.disabled_by_script=true first=first or u end \
              r.defense.calm_until=nil mod('defense').engaged(r,first) local got=r.job and r.job.stance or 'holds' r.job=nil return got end \
             r.defense=r.defense or {} local few=stance('small-biter',9) local swarm=stance('big-biter',20) \
             for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             local function out(r,u) if not mod('match').meets(r,u,'together') then return true end end local shielded \
             e.clear_items_inside() e.insert{name='modular-armor'} e.insert{name='submachine-gun'} e.insert{name='piercing-rounds-magazine',count=200} e.health=e.max_health \
             local units={} for n=1,40 do units[n]=s.create_entity{name='medium-biter',position={20+n%8,-4+n/8},force='enemy'} units[n].disabled_by_script=true \
              local grid=e.grid grid.clear() local bare=out(r,units)==nil grid.put{name='energy-shield-equipment'} grid.put{name='energy-shield-equipment'} \
              if not bare and out(r,units)==nil then shielded=n end grid.clear() if shielded then break end end \
             for _,u in pairs(units) do u.destroy() end e.clear_items_inside() rcon.print(few..' '..swarm..' '..tostring(shielded~=nil))",
        )
        .await?;
    check!(
        "defense/comes-through",
        out.trim() != "retreating retreating false"
            && !out.trim().starts_with("retreating")
            && out.trim().ends_with("retreating true"),
        "nine small biters don't scare it, a swarm does, and empty shields still count (nine small, a swarm, shields matter): {out}"
    );
    Ok(())
}

/// A clear job that gets its engineer out of a spidertron leaves it standing: it doesn't walk on to where it was last sent.
pub(super) async fn spider_left(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{0,0}}) s.create_entity{{name='spidertron',position={{3,3}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let out = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local v=e.surface.find_entities_filtered{name='spidertron'}[1] r.job=nil \
             v.set_driver(e) v.autopilot_destination={40,40} \
             mod('clear_walk').stages.drive(r,{group={},all={},plan={vehicle=v,range=20},stage='drive',loaded=v.unit_number}) \
             rcon.print(tostring(e.vehicle==nil)..' '..#v.autopilot_destinations) v.destroy()",
        )
        .await?;
    check!(
        "defense/spider-left",
        out.trim() == "true 0",
        "out of it, and it goes nowhere (out, destinations left): {out}"
    );
    Ok(())
}

/// `on_entity_damaged` leaves at once for a thing of a force no engineer belongs to (a tree a car runs over, a biter under fire): no
/// `defense.vehicle_hit`, `real_attack` or `note_attack` call for it; hits on our own things still reach them: a vehicle the engineer
/// drives hitting a wall remembers it for repair, and a biter biting a wall is noted (`CASE=damagescope`).
pub(super) async fn damage_scope(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    let mut feed = Feed::new(server.game("defense-damagescope"));
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    server
        .mod_lua(
            "local D = mod('defense') storage.dscope = {vehicle_hit = 0, real_attack = 0, note_attack = 0} \
             for name in pairs(storage.dscope) do local f = D[name] D[name] = function(...) storage.dscope[name] = storage.dscope[name] + 1 return f(...) end end rcon.print(1)",
        )
        .await?;
    let read = || async {
        server
            .mod_lua_json("rcon.print(helpers.table_to_json(storage.dscope))")
            .await
    };
    let setup = "local s = game.surfaces[1] local e = storage.engineers[0].entity e.teleport({0, 0}) \
                 for _, u in pairs(s.find_entities_filtered{area = {{10, 10}, {60, 60}}}) do u.destroy() end \
                 local car = s.create_entity{name = 'car', position = {30, 20}, force = 'player'} ";
    // A tree hit by a car nobody drives, a biter hit by the same car, and a neutral thing hit by the engineer's car: no defense work.
    server
        .mod_lua(&format!(
            "{setup} local tree = s.create_entity{{name = 'tree-01', position = {{34, 20}}}} tree.damage(5, 'neutral', 'impact', car) \
             local biter = s.create_entity{{name = 'small-biter', position = {{36, 24}}, force = 'enemy'}} biter.damage(1, 'neutral', 'impact', car) \
             car.set_driver(e) tree.damage(5, 'neutral', 'impact', car) rcon.print(1)"
        ))
        .await?;
    let none = read().await?;
    println!("damagescope: neutral and enemy impacts: {none}");
    check!(
        "defense/damagescope",
        none == json!({"vehicle_hit": 0, "real_attack": 0, "note_attack": 0}),
        "{none}"
    );
    // The engineer's car hits a wall of its force: remembered for repair. A biter biting the wall: noted.
    let hit = server
        .mod_lua_json(
            "local s = game.surfaces[1] local rec = storage.engineers[0] local e = rec.entity \
             local car = s.find_entities_filtered{name = 'car', position = {30, 20}, radius = 3}[1] \
             local wall = s.create_entity{name = 'stone-wall', position = {26, 20}, force = 'player'} \
             wall.damage(5, 'neutral', 'impact', car) local d = rec.defense or {} \
             local biter = s.create_entity{name = 'small-biter', position = {27, 20}, force = 'enemy'} wall.damage(5, 'enemy', 'physical', biter) \
             rcon.print(helpers.table_to_json({repair = mod('guard_places').damaged_unit(rec, wall.unit_number), counts = storage.dscope}))",
        )
        .await?;
    println!("damagescope: own things: {hit}");
    check!("defense/damagescope", hit["repair"] == true, "{hit}");
    check!(
        "defense/damagescope",
        hit["counts"]["vehicle_hit"].as_i64().unwrap_or(0) >= 1
            && hit["counts"]["real_attack"].as_i64().unwrap_or(0) >= 1
            && hit["counts"]["note_attack"].as_i64().unwrap_or(0) >= 1,
        "{hit}"
    );
    Ok(())
}

/// A fight is said as it starts and once more when it goes badly, with one closing word after a bad one; and what bites it
/// takes the body back after an order.
pub(super) async fn fight_told(server: &Server, feed: &mut Feed) -> R<()> {
    let c = "defense/fight-told";
    // (`bite` / `gnaw`: the engineer / its wall hit by a biter that stands disabled beside it; `herd`: far too many.)
    const HEAD: &str = "local r = storage.engineers[0] local e, s = r.entity, r.entity.surface \
        local function biter(name) local u = s.find_entities_filtered{force = 'enemy', position = e.position, radius = 20, limit = 1}[1] \
            if not u then u = s.create_entity{name = name or 'small-biter', position = {e.position.x + 8, e.position.y}, force = 'enemy'} u.disabled_by_script = true end return u end \
        local function wall() local w = s.find_entities_filtered{name = 'stone-wall'}[1] or s.create_entity{name = 'stone-wall', position = {3, 3}, force = e.force} return w end ";
    let run = async |code: &str| server.mod_lua(&format!("{HEAD}{code} rcon.print(1)")).await;
    let clear = "for _, x in pairs(s.find_entities_filtered{force = 'enemy'}) do x.destroy() end for _, x in pairs(s.find_entities_filtered{name = 'stone-wall'}) do x.destroy() end ";
    run(&format!("{clear}mod('jobs').stop(r) mod('stopped').let_go(r) r.deaths, r.defense = nil, {{kit_on = false}} e.teleport({{0, 0}}) e.clear_items_inside() e.insert{{name = 'heavy-armor'}} e.insert{{name = 'submachine-gun'}} e.insert{{name = 'firearm-magazine', count = 100}} game.speed = 10")).await?;
    let said = async |feed: &mut Feed, kind: &str| -> R<usize> {
        wait_ticks(server, 30).await?;
        feed.poll().await?;
        Ok(feed.count(kind))
    };
    let (base, hit, over) = (
        feed.count("base_attacked"),
        feed.count("engineer_attacked"),
        feed.count("attack_over"),
    );
    for _ in 0..13 {
        run("wall().damage(1, game.forces.enemy, 'physical', biter())").await?;
        wait_ticks(server, 300).await?;
    }
    check_eq!(
        c,
        said(feed, "base_attacked").await? - base,
        1,
        "65 s of bites on a wall"
    );
    run("wall().die(game.forces.enemy, biter())").await?;
    run("wall().damage(1, game.forces.enemy, 'physical', biter())").await?;
    check_eq!(
        c,
        said(feed, "base_attacked").await? - base,
        1,
        "a wall lost is no fight going badly"
    );
    for _ in 0..2 {
        run("s.create_entity{name = 'gun-turret', position = {6, 3}, force = e.force}.die(game.forces.enemy, biter())").await?;
    }
    check_eq!(
        c,
        said(feed, "base_attacked").await? - base,
        2,
        "a turret lost, and no third"
    );
    run(&format!("{clear}r.deaths = nil")).await?;
    let bite = "e.health = e.max_health e.damage(1, game.forces.enemy, 'physical', biter())";
    for _ in 0..12 {
        run(bite).await?;
        wait_ticks(server, 300).await?;
    }
    check_eq!(
        c,
        said(feed, "engineer_attacked").await? - hit,
        1,
        "a minute of bites it stands"
    );
    let herd = "for i = 1, 30 do local u = s.create_entity{name = 'behemoth-biter', position = {e.position.x + 10, e.position.y - 15 + i}, force = 'enemy'} if u then u.disabled_by_script = true end end ";
    wait_ticks(server, 600).await?;
    run(&format!("{herd}{bite}")).await?;
    check_eq!(
        c,
        said(feed, "engineer_attacked").await? - hit,
        2,
        "it falls back: said once more"
    );
    // An order of the model cuts the reaction: the next bite has the body back.
    let order = server.mod_lua("local e = storage.engineers[0].entity local ok, err = pcall(mod('tools').run, 0, 'walk_to', {x = e.position.x - 40, y = e.position.y}) local j = storage.engineers[0].job rcon.print(ok and tostring(j and j.defense) or serpent.line(err))").await?;
    check_eq!(
        c,
        order.trim(),
        "nil",
        "the model's order cuts the reaction"
    );
    run(bite).await?;
    wait_ticks(server, 60).await?;
    let job = server
        .mod_lua("local j = storage.engineers[0].job rcon.print(tostring(j and j.defense))")
        .await?;
    check_eq!(
        c,
        job.trim(),
        "evade",
        "the reaction has the body after an order"
    );
    wait_ticks(server, 600).await?;
    run(bite).await?;
    check_eq!(
        c,
        said(feed, "engineer_attacked").await? - hit,
        2,
        "no third"
    );
    check_eq!(
        c,
        feed.count("attack_over") - over,
        0,
        "no closing word while it goes on"
    );
    run(&format!(
        "{clear}mod('deaths').QUIET = 120 e.health = e.max_health"
    ))
    .await?;
    wait_ticks(server, 600).await?;
    let closed = said(feed, "attack_over").await? - over;
    run("mod('deaths').QUIET = 90 * 60").await?;
    check_eq!(c, closed, 1, "one closing word");
    run(&format!(
        "r.deaths.bites.body.last = game.tick - mod('deaths').WINDOW - 1 r.defense.hit_told = nil {bite}"
    ))
    .await?;
    check_eq!(
        c,
        said(feed, "engineer_attacked").await? - hit,
        3,
        "quiet for long, bitten again: said again"
    );
    // The base's fight is another: a hit on it is said though the body's was just told, and a loss after the closing word.
    let lose = "s.create_entity{name = 'gun-turret', position = {6, 3}, force = e.force}.die(game.forces.enemy, biter())";
    let base = said(feed, "base_attacked").await?;
    run("s.create_entity{name = 'gun-turret', position = {9, 3}, force = e.force}.damage(1, game.forces.enemy, 'physical', biter())").await?;
    check_eq!(
        c,
        said(feed, "base_attacked").await? - base,
        1,
        "a turret hit just after its body was bitten"
    );
    run(lose).await?;
    check_eq!(
        c,
        said(feed, "base_attacked").await? - base,
        2,
        "it falls: said once more"
    );
    run("mod('deaths').QUIET = 120").await?;
    wait_ticks(server, 600).await?;
    said(feed, "attack_over").await?;
    run("mod('deaths').QUIET = 90 * 60").await?;
    run(lose).await?;
    check_eq!(
        c,
        said(feed, "base_attacked").await? - base,
        3,
        "a loss after the closing word"
    );
    run(&format!(
        "{clear}mod('jobs').stop(r) r.deaths = nil e.health = e.max_health game.speed = 5"
    ))
    .await?;
    Ok(())
}
