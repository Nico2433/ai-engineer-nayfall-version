use super::*;

mod guns;
pub(super) use guns::{artillery, artillery_chests, artillery_plan};

/// `fortify`, the wave, and the upkeep.
pub(super) async fn fortify(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() \
             e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=200}} \
             e.insert{{name=\"gun-turret\",count=4}} e.insert{{name=\"stone-wall\",count=30}} rcon.print(1)"
        ))
        .await?;
    let started = tool(
        feed,
        "fortify",
        json!({"x": 60, "y": 40, "radius": 10, "turrets": 4, "walls": true}),
    )
    .await?;
    println!("fortify: {started}");
    check!(
        "defense/fortify",
        started["center"]["x"].as_f64() == Some(60.0)
            && started["center"]["y"].as_f64() == Some(40.0),
        "the center is the requested one: {}",
        started["center"]
    );
    check_eq!(
        "defense/fortify",
        started["radius"],
        json!(10),
        "and so is the radius"
    );
    feed.until(server, "the fortify job", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    check_eq!(
        "defense/fortify",
        feed.count("job_failed"),
        0,
        "it didn't fail: {}",
        feed.kinds()
    );
    let done = feed
        .of("job_done")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("fortify done: {}", done["data"]);
    let result = &done["data"]["result"];
    check_eq!(
        "defense/fortify",
        result["placed"]["gun-turret"],
        json!(4),
        "four turrets placed"
    );
    check_eq!(
        "defense/fortify",
        result["turrets_loaded"],
        json!(4),
        "each loaded"
    );
    check!(
        "defense/fortify",
        result["placed"]["stone-wall"].as_i64().unwrap_or(0) > 0,
        "walls placed: {result}"
    );
    let geo = server
        .lua_json(
            "local s=game.surfaces[1] local out={turrets={},walls={}} \
             for _,t in pairs(s.find_entities_filtered{type=\"ammo-turret\"}) do out.turrets[#out.turrets+1]={d=math.sqrt((t.position.x-60)^2+(t.position.y-40)^2),ammo=t.get_inventory(defines.inventory.turret_ammo).get_item_count()} end \
             for _,w in pairs(s.find_entities_filtered{type=\"wall\"}) do out.walls[#out.walls+1]=math.sqrt((w.position.x-60)^2+(w.position.y-40)^2) end \
             rcon.print(helpers.table_to_json(out))",
        )
        .await?;
    println!("geometry: {geo}");
    let turrets = geo["turrets"].as_array().cloned().unwrap_or_default();
    check_eq!("defense/ring", turrets.len(), 4, "four turrets stand");
    for t in &turrets {
        let d = t["d"].as_f64().unwrap_or(0.0);
        check!(
            "defense/ring",
            (d - 10.0).abs() <= 1.5,
            "a turret at {d:.1} tiles from the asked center: the radius was 10"
        );
        check!(
            "defense/ring",
            t["ammo"].as_i64().unwrap_or(0) >= 10,
            "loaded with 10 magazines: {t}"
        );
    }
    check!(
        "defense/ring",
        each(list(&geo["walls"]), |w| (10.0..=15.5)
            .contains(&w.as_f64().unwrap_or(0.0))),
        "walls stand, outside the turrets, never past the radius plus the gap: {}",
        geo["walls"]
    );
    let st = tool(feed, "defense", json!({})).await?;
    check_eq!(
        "defense/status",
        st["turrets"]["mine"],
        json!(4),
        "status counts the engineer's own turrets: {st}"
    );

    if wanted("biters") {
        biters(server, feed).await?;
    }
    if wanted("upkeep") {
        upkeep(server, feed).await?;
    }
    Ok(())
}

/// A wave of small biters sent at the ring dies; the turrets stand; the app is told once.
pub(super) async fn biters(server: &Server, feed: &mut Feed) -> R<()> {
    let before = feed.count("base_attacked");
    server
        .lua(
            "local s=game.surfaces[1] game.forces.enemy.set_friend(game.forces.player,false) \
             local g=s.create_unit_group{position={100,40},force=\"enemy\"} \
             for i=1,8 do local u=s.create_entity{name=\"small-biter\",position={98+i%3,38+i},force=\"enemy\"} g.add_member(u) end \
             g.set_command{type=defines.command.attack_area,destination={60,40},radius=25,distraction=defines.distraction.by_enemy} \
             rcon.print(#g.members)",
        )
        .await?;
    // A bite on a turret: the damage event (only enemy damage counts) is what tells the app.
    server
        .lua("local t=game.surfaces[1].find_entities_filtered{type=\"ammo-turret\"}[1] t.damage(5,game.forces.enemy,\"physical\") rcon.print(1)")
        .await?;
    server
        .until("the wave dead", 120.0, async || {
            let n = num(
                server,
                "rcon.print(game.surfaces[1].count_entities_filtered{name=\"small-biter\"})",
            )
            .await?;
            Ok((n == 0.0).then_some(()))
        })
        .await?;
    feed.poll().await?;
    let turrets = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{type=\"ammo-turret\"})",
    )
    .await?;
    check_eq!(
        "defense/biters",
        turrets,
        4.0,
        "all four turrets survived the wave"
    );
    let walls = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{type=\"wall\"})",
    )
    .await?;
    check!("defense/biters", walls > 0.0, "the walls stand");
    let alive = num(
        server,
        &format!("local e={E} rcon.print(e and e.valid and 1 or 0)"),
    )
    .await?;
    check_eq!("defense/biters", alive, 1.0, "the engineer lives");
    check_eq!(
        "defense/event",
        feed.count("base_attacked"),
        before + 1,
        "one base_attacked, not one per bite: {}",
        feed.kinds()
    );
    let ev = feed
        .of("base_attacked")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("base_attacked: {}", ev["data"]);
    check_eq!(
        "defense/event",
        ev["data"]["turrets"],
        json!(4),
        "it says how many turrets stand"
    );
    check_eq!(
        "defense/event",
        ev["data"]["armed"],
        json!(true),
        "and that the engineer is armed"
    );
    check!(
        "defense/event",
        ev["data"]["position"]["x"].is_number(),
        "and where: {}",
        ev["data"]
    );
    Ok(())
}

/// A drained turret is loaded again by the engineer; with nothing to load it says so once; given plates it makes magazines.
pub(super) async fn upkeep(server: &Server, feed: &mut Feed) -> R<()> {
    let ammo = "local t=game.surfaces[1].find_entities_filtered{type=\"ammo-turret\"}[1] rcon.print(t.get_inventory(defines.inventory.turret_ammo).get_item_count())";
    server
        .lua("local t=game.surfaces[1].find_entities_filtered{type=\"ammo-turret\"}[1] storage.test_turret=t.unit_number t.get_inventory(defines.inventory.turret_ammo).clear() rcon.print(1)")
        .await?;
    check_eq!("defense/upkeep", num(server, ammo).await?, 0.0, "drained");
    server
        .until("the turret loaded again", 120.0, async || {
            Ok((num(server, ammo).await? >= 10.0).then_some(()))
        })
        .await?;
    // No ammo but its own gun's part (which no turret gets) and no plates: the shortage is said once.
    // Magazines an order had put into its chest, which its own work leaves: told where they are.
    modl(server, "local r=storage.engineers[0] local c=game.surfaces[1].create_entity{name='steel-chest',position={r.entity.position.x+20,r.entity.position.y},force=r.entity.force} c.insert{name='firearm-magazine',count=200} mod('core.built').add(r,c) mod('put_away').mark(r,c,'firearm-magazine') storage.put_chest=c rcon.print(1)").await?;
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=5}} \
             game.surfaces[1].find_entities_filtered{{type=\"ammo-turret\"}}[1].get_inventory(defines.inventory.turret_ammo).clear() rcon.print(1)"
        ))
        .await?;
    feed.until(server, "the shortage event", 120.0, |f| {
        f.count("defense_ammo_short") > 0
    })
    .await?;
    let short = feed.of("defense_ammo_short")[0]["data"].clone();
    println!("shortage: {short}");
    check!(
        "defense/short",
        short["turrets_low"].as_i64().unwrap_or(0) >= 1 && short["reason"].is_string(),
        "it says how many and why: {short}"
    );
    check!(
        "defense/short",
        short["reason"]
            .as_str()
            .is_some_and(|r| r.contains("in the steel-chest")),
        "it says where the put-away rounds are: {short}"
    );
    modl(server, "storage.put_chest.destroy() rcon.print(1)").await?;
    let st = tool(feed, "defense", json!({})).await?;
    check!(
        "defense/short",
        st["ammo_shortage"]["turrets_low"].as_i64().unwrap_or(0) >= 1,
        "status carries the shortage: {st}"
    );
    // Once, however long they stay dry.
    server.lua("game.speed=40 rcon.print(1)").await?;
    wait_ticks(server, 11 * 3600).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    feed.poll().await?;
    check_eq!(
        "defense/short",
        feed.count("defense_ammo_short"),
        1,
        "eleven minutes dry: said once"
    );
    // (What it is short of coming and going changes the counts in the reason, not the reason.)
    for count in ["insert", "remove_item"] {
        server
            .lua(&format!(
                "{E}.{count}{{name=\"uranium-238\",count=1}} rcon.print(1)"
            ))
            .await?;
        wait_ticks(server, 900).await?;
    }
    feed.poll().await?;
    check_eq!(
        "defense/short",
        feed.count("defense_ammo_short"),
        1,
        "counts that changed: nothing more"
    );
    // Iron plates: it crafts magazines and loads. They are the turret's from the tick they come (nothing else uses them up first), also
    // when the ammo it named as short needs something it still lacks.
    let theirs = modl(
        server,
        &format!("local e={E} e.insert{{name=\"iron-plate\",count=60}} rcon.print(tostring(mod('defense').plates_for_rounds(storage.engineers[0])))"),
    )
    .await?;
    check_eq!(
        "defense/upkeep",
        theirs.trim(),
        "true",
        "the plates wait for the turret's rounds"
    );
    server
        .until("magazines made and loaded", 180.0, async || {
            Ok((num(server, ammo).await? >= 10.0).then_some(()))
        })
        .await?;
    let gun = format!("rcon.print({E}.get_inventory(defines.inventory.character_ammo)[1].count)");
    // (At least its part: what is still being made lands in the gun's slot before upkeep takes it on to the turret.)
    let held = num(server, &gun).await?;
    check!(
        "defense/upkeep",
        held >= 5.0,
        "the gun has its part still: {held}"
    );
    // Loaded and then dry again: said again.
    wait_ticks(server, 900).await?;
    let dry = format!(
        "local e={E} e.clear_items_inside() e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=5}} \
         game.surfaces[1].find_entities_filtered{{type=\"ammo-turret\"}}[1].get_inventory(defines.inventory.turret_ammo).clear() rcon.print(1)"
    );
    server.lua(&dry).await?;
    feed.until(server, "the shortage said again", 120.0, |f| {
        f.count("defense_ammo_short") > 1
    })
    .await?;
    server
        .mod_lua("storage.engineers[0].defense.short_told = {another = true} rcon.print(1)")
        .await?;
    feed.until(server, "another reason said", 120.0, |f| {
        f.count("defense_ammo_short") > 2
    })
    .await?;
    server
        .lua("game.surfaces[1].find_entities_filtered{type=\"ammo-turret\"}[1].get_inventory(defines.inventory.turret_ammo).insert{name=\"firearm-magazine\",count=10} rcon.print(1)")
        .await?;
    // Rounds for a turret whose slot holds no more: it says so, and that is no failure.
    let at = modj(
        server,
        &format!(
            "local t=game.surfaces[1].find_entities_filtered{{type='ammo-turret'}}[1] local slot=t.get_inventory(defines.inventory.turret_ammo)[1] \
             slot.count=slot.prototype.stack_size {E}.insert{{name='firearm-magazine',count=30}} rcon.print(helpers.table_to_json(t.position))"
        ),
    )
    .await?;
    feed.events.clear();
    let put = tool(
        feed,
        "insert",
        json!({"x": at["x"], "y": at["y"], "item": "firearm-magazine", "count": 5}),
    )
    .await?;
    feed.until(server, "the rounds for a full turret", 60.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    let done = feed
        .of("job_done")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("a full turret: {put} then {done}");
    check!(
        "defense/upkeep",
        done["data"]["result"]["full"] == true,
        "a turret that holds no more is no failure: {done} {:?}",
        feed.of("job_failed").last()
    );
    Ok(())
}

/// Ammo and armor are chosen by what the enemies near the target really resist and deal (prototype data), and area ammo is never
/// the choice with own buildings in its blast.
pub(super) async fn counters(server: &Server, feed: &mut Feed) -> R<()> {
    // The arithmetic on made-up enemies and two ammo kinds of known damage: against a flat physical resistance of 8 the explosive
    // 8 beats the physical 10, against explosion resistance 10 at 50% the physical one does.
    let r = modj(
        server,
        "local T=mod('threat') \
             local A={damage={physical=10},radius=0} local B={damage={explosion=8},radius=0} \
             local e1={{resist={physical={decrease=8,percent=0}},weight=1}} local e2={{resist={explosion={decrease=10,percent=0.5}},weight=1}} \
             rcon.print(helpers.table_to_json({a1=T.effective(A,e1),b1=T.effective(B,e1),a2=T.effective(A,e2),b2=T.effective(B,e2)}))",
    )
        .await?;
    check!(
        "defense/counters",
        r["b1"].as_f64() > r["a1"].as_f64() && r["a2"].as_f64() > r["b2"].as_f64(),
        "the better ammo changes with what the enemy resists: {r}"
    );
    // Real enemies far from the engineer: arm reads them from the prototypes and says so in a line.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() \
             e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=50}} e.insert{{name=\"piercing-rounds-magazine\",count=50}} \
             e.insert{{name=\"light-armor\"}} e.insert{{name=\"heavy-armor\"}} \
             for i=1,3 do local u=s.create_entity{{name=\"medium-biter\",position={{-150+i*3,150}},force=\"enemy\"}} u.commandable.set_command{{type=defines.command.stop}} end rcon.print(1)"
        ))
        .await?;
    let r = tool(
        feed,
        "defense",
        json!({"action": "arm", "x": -146, "y": 150}),
    )
    .await?;
    println!("counters: {r}");
    let line = r["reasoning"].as_str().unwrap_or("");
    check_match!(
        "defense/counters",
        line,
        "medium-biter",
        "the enemy is named: {line}"
    );
    check_match!(
        "defense/counters",
        line,
        "piercing-rounds-magazine best",
        "the stronger ammo is chosen: {line}"
    );
    check_eq!(
        "defense/counters",
        r["equipped"]["armor"],
        json!("heavy-armor"),
        "the armor that takes the most off their damage"
    );
    server
        .lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{name=\"medium-biter\"}) do u.destroy() end rcon.print(1)")
        .await?;

    // Friendly fire: own walls from the fortify ring stand near (60,40). Rockets are kept off near them, loaded far from them,
    // and the engineer's gun holds fire there.
    let wall = server
        .lua_json("local w=game.surfaces[1].find_entities_filtered{type=\"wall\"}[1] rcon.print(helpers.table_to_json(w.position))")
        .await?;
    let guard = modl(
        server,
        &format!(
            "local E=mod('engineer') \
             local R=storage.engineers[0] local near={{x={x},y={y}}} \
             rcon.print(tostring(E.shoot_guard(R,'explosive-rocket',near))..' '..tostring(E.shoot_guard(R,'explosive-rocket',{{x=-150,y=-150}}))..' '..tostring(E.shoot_guard(R,'firearm-magazine',near)))",
            x = wall["x"],
            y = wall["y"]
        ),
    )
        .await?;
    check_eq!(
        "defense/friendly-fire",
        guard.trim(),
        "false true true",
        "the engineer's gun holds fire with its walls in the blast, not elsewhere, and a plain bullet always"
    );
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name=\"rocket-launcher\",count=1}} e.insert{{name=\"explosive-rocket\",count=20}} e.insert{{name=\"light-armor\"}} \
             e.teleport({{{x},{y}}}) rcon.print(1)",
            x = wall["x"].as_f64().unwrap_or(0.0) + 4.0,
            y = wall["y"].as_f64().unwrap_or(0.0) + 4.0
        ))
        .await?;
    let near = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("arm among walls: {near}");
    let loaded = num(
        server,
        &format!("local e={E} local a=e.get_inventory(defines.inventory.character_ammo)[1] rcon.print(a.valid_for_read and a.count or 0)"),
    )
    .await?;
    check_eq!(
        "defense/friendly-fire",
        loaded,
        0.0,
        "no rockets are loaded among its own walls"
    );
    check!(
        "defense/friendly-fire",
        near["missing"].to_string().contains("blast would hit your"),
        "it says why: {}",
        near["missing"]
    );
    server
        .lua(&format!(
            "local e={E} e.teleport({{-150,-150}}) rcon.print(1)"
        ))
        .await?;
    tool(feed, "defense", json!({"action": "arm"})).await?;
    let loaded = num(
        server,
        &format!("local e={E} local a=e.get_inventory(defines.inventory.character_ammo)[1] rcon.print(a.valid_for_read and a.count or 0)"),
    )
    .await?;
    check!(
        "defense/friendly-fire",
        loaded > 0.0,
        "far from them the rockets are loaded"
    );
    Ok(())
}

/// `fortify urgent` puts down the turrets it carries, without crafting others.
pub(super) async fn carried(server: &Server, feed: &mut Feed) -> R<()> {
    stage(
        server,
        (-100.0, -100.0),
        "{'gun-turret',2},{'iron-plate',100},{'submachine-gun',1},{'firearm-magazine',100}",
    )
    .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    let done = feed.count("job_done");
    let r = tool(
        feed,
        "fortify",
        json!({"x": -96, "y": -100, "turrets": 2, "urgent": true}),
    )
    .await?;
    println!("fortify urgent with carried turrets: {}", r["turrets"]);
    feed.until(server, "the turrets up", 120.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let got = server
        .lua(&format!("local e={E} rcon.print(e.get_item_count('gun-turret')..' '..e.get_item_count('iron-plate')..' '..e.crafting_queue_size..' '..#game.surfaces[1].find_entities_filtered{{type='ammo-turret',position={{-96,-100}},radius=10}})"))
        .await?;
    check_eq!(
        "defense/carried",
        got.trim(),
        "0 100 0 2",
        "both carried turrets are up and no plate was spent on others (turrets held, plates, queue, standing)"
    );
    Ok(())
}

/// Outmatched, the engineer says what would make the base hold: unarmed and with no loaded turret, it falls back and names arm and fortify.
pub(super) async fn outmatched(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-outmatched"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end e.clear_items_inside() e.teleport({{0,0}}) for i=1,12 do local u=s.create_entity{{name='medium-biter',position={{e.position.x+6+i*0.4,e.position.y+(i%3)}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"))
        .await?;
    let before = feed.count("engineer_attacked");
    modl(server, "local D=mod('defense') local r=storage.engineers[0] local e=r.entity local b=game.surfaces[1].find_entities_filtered{force='enemy',type='unit'}[1] D.engineer_hit(e,{cause=b}) rcon.print(1)").await?;
    feed.poll().await?;
    let ev = feed
        .of("engineer_attacked")
        .get(before)
        .cloned()
        .unwrap_or_default();
    println!("outmatched: {}", ev["data"]);
    let needs = ev["data"]["needs"].as_str().unwrap_or("");
    check!(
        "defense/outmatched",
        ev["data"]["reaction"] == json!("retreating")
            && needs.contains("arm")
            && needs.contains("fortify"),
        "outmatched it falls back and says what is needed: {}",
        ev["data"]
    );
    // The engineer dying on a job: the job ends as a failure that says so (a model told its owner "cleared" right after the death).
    let failed = feed.count("job_failed");
    tool(&feed, "walk_to", json!({"x": 80, "y": 0})).await?;
    server
        .lua(&format!("local e={E} e.die() rcon.print(1)"))
        .await?;
    feed.until(server, "the death's job_failed", 30.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .get(failed)
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    println!("outmatched death: {why}");
    check!(
        "defense/outmatched",
        why.contains("The engineer died") && why.contains("Do not report it as done"),
        "the job ends saying the engineer died: {why}"
    );
    // Target filters for support turrets (a siege): set to the worm, a turret ignores the biters in front of it and shoots the worm; cleared,
    // it shoots them.
    server
        .mod_lua("local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             local t=s.create_entity{name='gun-turret',position={30,0},force='player'} t.insert{name='piercing-rounds-magazine',count=40} \
             local w=s.create_entity{name='small-worm-turret',position={44,0},force='enemy'} w.destructible=true storage.worm=w storage.sturret=t \
             storage.bait={} for i=1,3 do local u=s.create_entity{name='small-biter',position={38,-3+i*2},force='enemy'} u.disabled_by_script=true storage.bait[#storage.bait+1]=u end rcon.print(1)")
        .await.map(|r| println!("outmatched filter setup: {r}"))?;
    let set = modl(
        server,
        "rcon.print(mod('core.turret_filter').set({storage.sturret},{'small-worm-turret'}))",
    )
    .await?;
    server.lua("game.speed=3 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    let state = server.mod_lua("local b=0 for _,u in ipairs(storage.bait) do if u.valid and u.health>=u.max_health then b=b+1 end end local w=storage.worm rcon.print(b..' '..(w.valid and (w.health<w.max_health and 'hurt' or 'whole') or 'dead'))").await?;
    println!(
        "outmatched filter: set on {} turret; biters untouched / worm: {}",
        set.trim(),
        state.trim()
    );
    check!(
        "defense/outmatched",
        state.trim().starts_with("3 ") && !state.contains("whole"),
        "filtered to the worm the turret leaves the biters alone and shoots the worm: {state}"
    );
    modl(
        server,
        "mod('core.turret_filter').clear({storage.sturret}) rcon.print(1)",
    )
    .await?;
    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
    let after = server.mod_lua("local b=0 for _,u in ipairs(storage.bait) do if u.valid then b=b+1 end end rcon.print(b)").await?;
    check!(
        "defense/outmatched",
        after.trim().parse::<f64>().unwrap_or(9.0) < 3.0,
        "with the filter cleared it shoots them: {after} left of 3"
    );
    Ok(())
}
