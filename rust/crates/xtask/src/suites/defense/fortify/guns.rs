//! Artillery: firing, planning and feeding it.
use super::*;

/// Artillery: manual and automatic mode, and a manual flare past the automatic range that really makes the guns fire.
pub(in super::super::super) async fn artillery(server: &Server, feed: &mut Feed) -> R<()> {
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

/// Artillery planned by the tool: with no gun in reach it takes the turret and shells in one trip, places the gun within the manual
/// range (outside worms' reach), loads it and fires a volley; a gun holding fewer shells than the fire needs is topped up; nothing on
/// hand is a truthful failure.
pub(in super::super::super) async fn artillery_plan(server: &Server, feed: &mut Feed) -> R<()> {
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
pub(in super::super::super) async fn artillery_chests(server: &Server, feed: &mut Feed) -> R<()> {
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
pub(super) async fn feed_until_place(server: &Server) -> R<Value> {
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
