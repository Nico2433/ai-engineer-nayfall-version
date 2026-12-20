use super::*;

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
    for w in geo["walls"].as_array().into_iter().flatten() {
        let d = w.as_f64().unwrap_or(0.0);
        check!(
            "defense/ring",
            d >= 10.0 && d <= 15.5,
            "a wall at {d:.1} tiles: outside the turrets, never past the radius plus the gap"
        );
    }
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
    // No ammo anywhere and no plates: the shortage is said once.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name=\"submachine-gun\",count=1}} \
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
    let st = tool(feed, "defense", json!({})).await?;
    check!(
        "defense/short",
        st["ammo_shortage"]["turrets_low"].as_i64().unwrap_or(0) >= 1,
        "status carries the shortage: {st}"
    );
    // Iron plates: it crafts magazines and loads.
    server
        .lua(&format!(
            "local e={E} e.insert{{name=\"iron-plate\",count=40}} rcon.print(1)"
        ))
        .await?;
    server
        .until("magazines made and loaded", 180.0, async || {
            Ok((num(server, ammo).await? >= 10.0).then_some(()))
        })
        .await?;
    Ok(())
}

/// Artillery: manual and automatic mode, and a manual flare past the automatic range that really makes the guns fire.
pub(super) async fn artillery(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.insert{{name=\"artillery-shell\",count=10}} \
             s.request_to_generate_chunks({{300,0}},6) s.force_generate_chunk_requests() \
                          local a=s.create_entity{{name=\"artillery-turret\",position={{-100,100}},force=\"player\"}} \
             a.insert{{name=\"artillery-shell\",count=5}} storage.test_arty=a rcon.print(a.valid)"
        ))
        .await?;
    let none = feed
        .game
        .tool("defense", json!({"action": "artillery", "mode": "fire"}))
        .await?;
    check!(
        "defense/artillery",
        !none.ok && none.error.contains("fire needs x and y"),
        "fire without a target is refused: {}",
        none.error
    );
    let m = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "manual"}),
    )
    .await?;
    println!("manual: {m}");
    check_eq!(
        "defense/artillery",
        m["mode"],
        json!("manual"),
        "mode manual"
    );
    let flag = num(
        server,
        "rcon.print(storage.test_arty.artillery_auto_targeting and 1 or 0)",
    )
    .await?;
    check_eq!(
        "defense/artillery",
        flag,
        0.0,
        "auto targeting is off in the game"
    );
    let (auto, manual) = (
        m["range"]["auto"].as_f64().unwrap_or(0.0),
        m["range"]["manual"].as_f64().unwrap_or(0.0),
    );
    check!(
        "defense/artillery",
        auto > 0.0 && manual > auto,
        "the manual range ({manual}) is longer than the automatic one ({auto})"
    );
    // A nest inside the automatic range: manual mode leaves it alone.
    let near = auto * 0.6;
    let far = (auto + manual) / 2.0;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local n=s.create_entity{{name=\"biter-spawner\",position={{-100+{near:.0},100}},force=\"enemy\"}} n.disabled_by_script=true storage.test_near=n rcon.print(1)"
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(12)).await;
    let shells = num(
        server,
        "rcon.print(storage.test_arty.get_item_count(\"artillery-shell\"))",
    )
    .await?;
    check_eq!(
        "defense/artillery",
        shells,
        5.0,
        "manual mode doesn't fire at a nest in range on its own"
    );
    // Auto: it does.
    let a = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "auto"}),
    )
    .await?;
    check_eq!("defense/artillery", a["mode"], json!("auto"), "mode auto");
    server
        .until("auto mode shelling the near nest", 120.0, async || {
            let n = num(
                server,
                "rcon.print(storage.test_arty.get_item_count(\"artillery-shell\"))",
            )
            .await?;
            Ok((n < 5.0).then_some(()))
        })
        .await?;
    // Manual fire beyond the automatic range.
    tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "manual"}),
    )
    .await?;
    let raw = server
        .lua(&format!(
            "local s=game.surfaces[1] if storage.test_near and storage.test_near.valid then storage.test_near.destroy() end storage.test_arty.insert{{name=\"artillery-shell\",count=10}} \
             local p={{-100+{far:.0},100}} for _,x in pairs(s.find_entities_filtered{{area={{{{p[1]-14,p[2]-14}},{{p[1]+14,p[2]+14}}}},type={{\"tree\",\"simple-entity\",\"cliff\"}}}}) do x.destroy() end \
             local q=s.find_non_colliding_position(\"biter-spawner\",p,20,1) local n=s.create_entity{{name=\"biter-spawner\",position=q,force=\"enemy\"}} n.disabled_by_script=true storage.test_far=n \
             storage.shells_before=storage.test_arty.get_item_count(\"artillery-shell\") rcon.print(helpers.table_to_json({{x=n.position.x,y=n.position.y}}))"
        ))
        .await?;
    let nest: Value = serde_json::from_str(&raw).map_err(|e| format!("far nest: {e}: {raw:?}"))?;
    println!("far nest: {nest}");
    let fired = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": nest["x"], "y": nest["y"], "hold": false, "spot": true}),
    )
    .await?;
    println!("fire: {fired}");
    check_eq!(
        "defense/artillery",
        fired["flares"],
        json!(1),
        "a flare is placed"
    );
    server
        .until("the manual shot landing", 180.0, async || {
            let v = num(server, "local n=storage.test_far if not n.valid then rcon.print(1) elseif n.health<n.max_health or storage.test_arty.get_item_count(\"artillery-shell\")<storage.shells_before then rcon.print(1) else rcon.print(0) end").await?;
            Ok((v == 1.0).then_some(()))
        })
        .await?;
    let too_far = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": -100.0 + manual + 50.0, "y": 100.0, "hold": false, "spot": true}),
        )
        .await?;
    check_match!(
        "defense/artillery",
        too_far.error,
        "No artillery reaches",
        "a target past the manual range with no gun to bring is refused honestly"
    );
    // One call to switch and shell: back to automatic first, then manual with a target does both.
    tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "auto"}),
    )
    .await?;
    let both = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "manual", "x": nest["x"], "y": nest["y"], "hold": false, "spot": true}),
    )
    .await?;
    println!("manual with a target: {both}");
    check!(
        "defense/artillery",
        both["mode"] == json!("manual")
            && both["flares"] == json!(1)
            && both["mode_now"] == json!("manual"),
        "manual with x, y switches and fires: {both}"
    );
    let flag = num(
        server,
        "rcon.print(storage.test_arty.artillery_auto_targeting and 1 or 0)",
    )
    .await?;
    check_eq!(
        "defense/artillery",
        flag,
        0.0,
        "and the guns are in manual mode in the game"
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
        .mod_lua(&format!("local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local t=s.create_entity{{name='gun-turret',position={{30,0}},force='player'}} t.insert{{name='piercing-rounds-magazine',count=40}} \
             local w=s.create_entity{{name='small-worm-turret',position={{44,0}},force='enemy'}} w.destructible=true storage.worm=w storage.sturret=t \
             storage.bait={{}} for i=1,3 do local u=s.create_entity{{name='small-biter',position={{38,-3+i*2}},force='enemy'}} u.disabled_by_script=true storage.bait[#storage.bait+1]=u end rcon.print(1)"))
        .await.map(|r| println!("outmatched filter setup: {r}"))?;
    let set = modl(server, "local D=mod('defense') rcon.print(D.set_target_filter({storage.sturret},{'small-worm-turret'}))").await?;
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
        "local D=mod('defense') D.clear_target_filter({storage.sturret}) rcon.print(1)",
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

/// Artillery planned by the tool: with no gun in reach it takes the turret and shells in one trip, places the gun within the manual
/// range (outside worms' reach), loads it and fires a volley; a gun holding fewer shells than the fire needs is topped up; nothing on
/// hand is a truthful failure.
pub(super) async fn artillery_plan(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/artillery-plan";
    server
        .lua(&format!(
            "local s=game.surfaces[1] s.request_to_generate_chunks({{410,0}},3) s.force_generate_chunk_requests() for _,a in ipairs(s.find_entities_filtered{{type={{'artillery-turret','unit-spawner','turret'}}}}) do a.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{0,0}}) \
             local n=s.create_entity{{name='biter-spawner',position={{400,0}},force='enemy'}} n.disabled_by_script=true storage.arty_nest=n rcon.print(1)"
        ))
        .await?;
    let nothing = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 400, "y": 0, "hold": false}),
        )
        .await?;
    check!(
        case,
        !nothing.ok && nothing.error.contains("no artillery turret"),
        "with no turret on hand it says so: {}",
        nothing.error
    );
    server
        .lua(&format!(
            "local e={E} e.insert{{name='artillery-turret',count=1}} rcon.print(1)"
        ))
        .await?;
    let noshells = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 400, "y": 0, "hold": false}),
        )
        .await?;
    check!(
        case,
        !noshells.ok && noshells.error.contains("no artillery shells"),
        "a turret and no shells says so: {}",
        noshells.error
    );
    // A worm where the farthest spot would be: the gun must stand out of its reach.
    server
        .lua(&format!(
            "local e={E} e.insert{{name='artillery-shell',count=30}} rcon.print(1)"
        ))
        .await?;
    let first = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 400, "y": 0, "hold": false}),
    )
    .await?;
    println!("artillery plan: {first}");
    let at = first["placed_at"].clone();
    check!(
        case,
        first["mode"] == json!("manual")
            && first["range"]["manual"].as_f64() > first["range"]["auto"].as_f64()
            && first["distance_to_target"].as_f64() > first["range"]["auto"].as_f64()
            && first["distance_to_target"].as_f64() <= first["range"]["manual"].as_f64()
            && first["started"]
                .as_str()
                .is_some_and(|t| t.contains("in one trip")),
        "a spot past the automatic range and inside the manual one, in one trip: {first}"
    );
    check!(
        case,
        first["at_base"] == json!(true)
            && at["x"].as_f64().unwrap_or(999.0).abs() < 30.0
            && at["y"].as_f64().unwrap_or(999.0).abs() < 30.0,
        "the target is within the manual range from the base: the gun stands by the base, no trip: {first}"
    );
    check!(
        case,
        first["shells_carried"].as_f64().unwrap_or(0.0) >= 2.0 && first["hold"].is_string(),
        "shells for the targets, and the hold said (hold false here: the plan says so): {first}"
    );
    // Start over with a worm at that spot: the new place is out of its reach.
    tool(feed, "stop", json!({})).await?;
    modl(
        server,
        &format!("for _,a in ipairs(game.surfaces[1].find_entities_filtered{{type='artillery-turret'}}) do a.destroy() end local e={E} e.clear_items_inside() e.insert{{name='artillery-turret',count=1}} e.insert{{name='artillery-shell',count=30}} rcon.print(1)"),
    )
    .await?;
    let made = modl(
        server,
        &format!(
            "local s=game.surfaces[1] local p=s.find_non_colliding_position('big-worm-turret',{{x={}+4,y={}}},10,1) local w=p and s.create_entity{{name='big-worm-turret',position=p,force='enemy'}} if w then w.disabled_by_script=true end storage.arty_worm=w rcon.print(w and 1 or 0)",
            at["x"], at["y"]
        ),
    )
    .await?;
    check_eq!(case, made.trim(), "1", "the worm stands: {made}");
    let second = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 400, "y": 0, "hold": false}),
    )
    .await?;
    println!("second plan: {second}");
    let spot = &second["placed_at"];
    let w = modj(
        server,
        &format!(
            "local w = storage.arty_worm rcon.print(helpers.table_to_json({{reach = w.prototype.attack_parameters.range, away = mod('util').distance({{x={},y={}}}, w.position)}}))",
            spot["x"], spot["y"]
        ),
    )
    .await?;
    let (reach, away) = (
        w["reach"].as_f64().unwrap_or(f64::NAN),
        w["away"].as_f64().unwrap_or(f64::NAN),
    );
    check!(
        case,
        away > reach,
        "the gun stands {away} tiles from the worm, outside its {reach} reach: {second}"
    );
    let done = feed.count("job_done");
    server
        .mod_lua("storage.arty_worm.destroy() rcon.print(1)")
        .await?;
    feed.until(server, "the volley to end", 600.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    check_eq!(
        case,
        feed.count("job_failed"),
        0,
        "no failure: {}",
        feed.kinds()
    );
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("artillery volley: {result}");
    let nest_gone = num(server, "rcon.print(storage.arty_nest.valid and 0 or 1)").await?;
    check!(
        case,
        nest_gone == 1.0 && result["flares"].as_f64().unwrap_or(0.0) >= 1.0,
        "the nest is destroyed by flares from the placed gun: {result}"
    );
    let manual = num(
        server,
        "local a=game.surfaces[1].find_entities_filtered{type='artillery-turret'}[1] rcon.print(a.artillery_auto_targeting and 0 or 1)",
    )
    .await?;
    check_eq!(
        case,
        manual,
        0.0,
        "the gun's mode is put back as it was (auto) when the volley ends"
    );
    Ok(())
}

/// Where artillery gets its turret and shells: both in a chest with the pack empty is ONE visit (every take at that chest, the full
/// estimated shell count in the pack before it leaves), then placed, loaded, fired; shells split over two chests are gathered in the same
/// trip; a gun in reach holding 1 shell is topped up first.
pub(super) async fn artillery_chests(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/artillery-chests";
    server.lua("game.speed=1 rcon.print(1)").await?;
    let setup = |chests: &str| {
        format!(
            "local s=game.surfaces[1] s.request_to_generate_chunks({{410,0}},3) s.force_generate_chunk_requests() for _,a in ipairs(s.find_entities_filtered{{type={{'artillery-turret','artillery-wagon','unit-spawner','turret','container','straight-rail'}}}}) do a.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{60,60}}) local r=storage.engineers[mod('util').first_engineer(0)] r.auto=r.auto or {{}} r.auto.home={{x=0,y=0}} \
             for i,p in ipairs({{{{400,0}},{{408,0}},{{400,8}},{{408,8}}}}) do local n=s.create_entity{{name='biter-spawner',position=s.find_non_colliding_position('biter-spawner',p,6,1) or p,force='enemy'}} n.disabled_by_script=true end \
             for _,p in ipairs({{{{404,4}},{{404,-6}}}}) do local w=s.create_entity{{name='big-worm-turret',position=s.find_non_colliding_position('big-worm-turret',p,6,1) or p,force='enemy'}} w.disabled_by_script=true end \
             {chests} rcon.print(1)"
        )
    };
    // One chest with both.
    modl(
        server,
        &setup("local c=s.create_entity{name='steel-chest',position={7.5,7.5},force='player'} c.insert{name='artillery-turret',count=1} c.insert{name='artillery-shell',count=80}"),
    )
    .await?;
    ping_at(server, 7.5, 7.5).await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 404, "y": 0, "hold": false}),
    )
    .await?;
    println!("artillery chest trip: {started}");
    let carried = started["shells_carried"].as_f64().unwrap_or(0.0);
    check!(
        case,
        carried >= 6.0,
        "the targets need more than a couple of shells (worms and spawners): {started}"
    );
    let plan = modj(
        server,
        "local r = storage.engineers[mod('util').first_engineer(0)] local o = {} for _, st in ipairs(r.job.steps) do o[#o + 1] = {action = st.action, item = st.item, count = st.count or 0, x = st.x, y = st.y} end rcon.print(helpers.table_to_json({steps = o}))",
    )
    .await?;
    let steps = plan["steps"].as_array().cloned().unwrap_or_default();
    let takes: Vec<&Value> = steps
        .iter()
        .filter(|s| s["action"] == json!("take"))
        .collect();
    check!(
        case,
        takes.len() == 2
            && takes
                .iter()
                .all(|t| t["x"] == json!(7.5) && t["y"] == json!(7.5))
            && steps.last().is_some_and(|s| s["action"] == json!("place"))
            && steps.len() == 3,
        "one visit: every take at the one chest, then the placing: {steps:?}"
    );
    let shells_taken: f64 = takes
        .iter()
        .filter(|t| t["item"] == json!("artillery-shell"))
        .map(|t| t["count"].as_f64().unwrap_or(0.0))
        .sum();
    check_eq!(
        case,
        shells_taken,
        carried,
        "the whole estimated count is taken at that visit"
    );
    // In the pack before it leaves for the gun's place.
    let before_place = feed_until_place(server).await?;
    check_eq!(
        case,
        before_place["shells"].as_f64().unwrap_or(-1.0),
        carried,
        "all the shells are in the pack when it starts to place: {before_place}"
    );
    check_eq!(
        case,
        before_place["turrets"].clone(),
        json!(1),
        "and the turret"
    );
    feed.until(server, "the volley to end", 600.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    check_eq!(
        case,
        feed.count("job_failed"),
        0,
        "no failure: {}",
        feed.kinds()
    );
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("artillery chest volley: {result}");
    check!(
        case,
        result["flares"].as_f64().unwrap_or(0.0) >= 1.0 && result["targets_left"] == json!(0),
        "placed, loaded and fired until the nests and worms are down: {result}"
    );

    // The shells split over two chests: gathered in the same trip.
    modl(
        server,
        &setup("local c=s.create_entity{name='steel-chest',position={7.5,7.5},force='player'} c.insert{name='artillery-turret',count=1} c.insert{name='artillery-shell',count=4} local d=s.create_entity{name='steel-chest',position={11.5,7.5},force='player'} d.insert{name='artillery-shell',count=80}"),
    )
    .await?;
    ping_at(server, 9.5, 7.5).await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let split = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 404, "y": 0, "hold": false}),
    )
    .await?;
    let carried = split["shells_carried"].as_f64().unwrap_or(0.0);
    check!(
        case,
        carried > 4.0,
        "more than the first chest holds is needed: {split}"
    );
    let before_place = feed_until_place(server).await?;
    check_eq!(
        case,
        before_place["shells"].as_f64().unwrap_or(-1.0),
        carried,
        "the shells of both chests are in the pack before it leaves them: {before_place}"
    );
    feed.until(server, "the second volley to end", 600.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    check_eq!(
        case,
        feed.count("job_failed"),
        0,
        "no failure: {}",
        feed.kinds()
    );

    // A gun in reach holding 1 shell with more needed: its shells before and after the loading.
    modl(
        server,
        &setup("local c=s.create_entity{name='steel-chest',position={7.5,7.5},force='player'} c.insert{name='artillery-shell',count=60} local a=s.create_entity{name='artillery-turret',position={-30.5,20.5},force='player'} a.insert{name='artillery-shell',count=1} a.artillery_auto_targeting=false storage.arty_gun=a"),
    )
    .await?;
    ping_at(server, 7.5, 7.5).await?;
    let before = modj(
        server,
        "rcon.print(helpers.table_to_json({n = storage.arty_gun.get_item_count('artillery-shell')}))",
    )
    .await?["n"]
        .as_f64()
        .unwrap_or(-1.0);
    check_eq!(case, before, 1.0, "the gun holds one shell");
    let done = feed.count("job_done") + feed.count("job_failed");
    let top = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 404, "y": 0, "hold": false}),
    )
    .await?;
    println!("artillery top-up: {top}");
    check!(
        case,
        top["started"]
            .as_str()
            .is_some_and(|t| t.contains("loading")),
        "a gun that reaches with too few shells is loaded first: {top}"
    );
    feed.until(server, "the top-up", 300.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    check_eq!(
        case,
        feed.count("job_failed"),
        0,
        "no failure: {}",
        feed.kinds()
    );
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("artillery top-up done: {result}");
    // (It fires at the whole group after the loading: what it held is what it fired and what is left.)
    let count = |k: &str| result[k].as_f64().unwrap_or(0.0);
    let after = count("shells_fired") + count("shells_in_the_guns");
    check!(
        case,
        after > before + 5.0,
        "the gun held {after} shells after the loading, from {before}: {result}"
    );

    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// Polls (the game at normal speed) until the pack holds the turret and shells both: what it holds then, which is all it takes in the visits.
async fn feed_until_place(server: &Server) -> R<Value> {
    server
        .until("the turret and shells in the pack", 120.0, async || {
            let v = modj(
                server,
                "local r = storage.engineers[mod('util').first_engineer(0)] local j = r.job local st = j and j.steps and j.steps[j.index] \
                 rcon.print(helpers.table_to_json({shells = r.entity.get_item_count('artillery-shell'), turrets = r.entity.get_item_count('artillery-turret'), step = st and st.action, took = j and j.index}))",
            )
            .await?;
            Ok((v["turrets"] == json!(1) && v["shells"].as_f64().unwrap_or(0.0) > 0.0).then_some(v))
        })
        .await
}
