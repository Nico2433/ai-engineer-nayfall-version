use super::*;

/// A car and a spidertron take the engineer around a lake to a point 90 tiles away; it gets out when asked.
pub(super) async fn vehicle(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{-150,-60}}) \
             local t={{}} for x=-110,-100 do for y=-100,-20 do t[#t+1]={{name=\"water\",position={{x,y}}}} end end s.set_tiles(t) \
             local c=s.create_entity{{name=\"car\",position={{-140,-60}},force=\"player\"}} storage.test_car=c \
             e.insert{{name=\"coal\",count=40}} rcon.print(c.valid)"
        ))
        .await?;
    // Past the lake (water x -110..-100, y -100..-20): from x=-140 to x=-70 at y=-60, 70 tiles with a detour round its end.
    let started = tool(feed, "drive", json!({"x": -70, "y": -60, "leave": false})).await?;
    println!("drive: {started}");
    let before = feed.count("job_done") + feed.count("job_failed");
    feed.until(server, "the car arriving", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let ev = feed.events.last().cloned().unwrap_or_default();
    check_eq!(
        "defense/car",
        feed.of("job_failed").len(),
        0,
        "the drive didn't fail: {ev}"
    );
    println!("car arrived: {}", ev["data"]);
    let pos = server
        .lua_json("local c=storage.test_car local d=c.get_driver() rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y,in_car=(d~=nil),fuel=c.get_fuel_inventory().get_item_count()}))")
        .await?;
    println!("car at {pos}");
    let d = ((pos["x"].as_f64().unwrap_or(0.0) + 70.0).powi(2)
        + (pos["y"].as_f64().unwrap_or(0.0) + 60.0).powi(2))
    .sqrt();
    check!(
        "defense/car",
        d <= 5.0,
        "the car stopped {d:.1} tiles from the target"
    );
    check_eq!(
        "defense/car",
        pos["in_car"],
        json!(true),
        "leave false: the engineer is still in it"
    );
    check!(
        "defense/car",
        pos["fuel"].as_i64().unwrap_or(0) > 0,
        "it was fuelled from what the engineer carried: {pos}"
    );
    let o = tool(feed, "observe", json!({"radius": 8})).await?;
    check_eq!(
        "defense/car",
        o["engineer"]["driving"],
        json!("car"),
        "observe says it is driving"
    );
    let left = tool(feed, "drive", json!({"leave": true})).await?;
    check_eq!(
        "defense/car",
        left["left_vehicle"],
        json!(true),
        "got out on request: {left}"
    );
    let in_car = num(
        server,
        &format!("local e={E} rcon.print(e.vehicle and 1 or 0)"),
    )
    .await?;
    check_eq!("defense/car", in_car, 0.0, "it is on foot");

    vehicle_extras(server, feed).await?;

    // The spidertron: straight there over the lake, and it gets out by itself.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.teleport({{-150,-30}}) \
             local sp=s.create_entity{{name=\"spidertron\",position={{-145,-30}},force=\"player\"}} storage.test_spider=sp rcon.print(sp.valid)"
        ))
        .await?;
    let before = feed.count("job_done") + feed.count("job_failed");
    tool(
        feed,
        "drive",
        json!({"x": -60, "y": -30, "vehicle": "spidertron"}),
    )
    .await?;
    feed.until(server, "the spidertron arriving", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let ev = feed.events.last().cloned().unwrap_or_default();
    println!("spidertron: {}", ev["data"]);
    check_eq!(
        "defense/spider",
        ev["kind"],
        json!("job_done"),
        "the spidertron trip finished: {ev}"
    );
    let p = server
        .lua_json(&format!(
            "local e={E} local c=storage.test_spider rcon.print(helpers.table_to_json({{x=c.position.x,y=c.position.y,in_it=(e.vehicle~=nil)}}))"
        ))
        .await?;
    let d = ((p["x"].as_f64().unwrap_or(0.0) + 60.0).powi(2)
        + (p["y"].as_f64().unwrap_or(0.0) + 30.0).powi(2))
    .sqrt();
    check!(
        "defense/spider",
        d <= 5.0,
        "the spidertron stopped {d:.1} tiles from the target"
    );
    check_eq!(
        "defense/spider",
        p["in_it"],
        json!(false),
        "and the engineer got out (leave defaults to true)"
    );
    Ok(())
}

/// What a car drives over and what it hits: derived from collision masks; belts are crossed untouched, an underground belt's end is an
/// obstacle; a hit on own walls is remembered and repaired afterwards with repair packs.
pub(super) async fn vehicle_extras(server: &Server, feed: &mut Feed) -> R<()> {
    let derived = server
        .mod_lua(
            "local T = mod('threat') \
             local car=prototypes.entity['car'] rcon.print(tostring(T.collides(car,prototypes.entity['transport-belt']))..' '..tostring(T.collides(car,prototypes.entity['underground-belt']))..' '..tostring(T.collides(car,prototypes.entity['stone-wall'])))",
        )
        .await?;
    println!(
        "car collides with transport-belt, underground-belt, stone-wall (from the collision masks): {}",
        derived.trim()
    );
    let parts: Vec<&str> = derived.split_whitespace().collect();
    check!(
        "defense/passable",
        parts.first() == Some(&"false") && parts.get(2) == Some(&"true"),
        "a car drives over transport belts but not over a wall (collision masks): {derived}"
    );
    // A belt line across the route (an underground entrance in it): crossed, nothing damaged.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.insert{{name=\"coal\",count=20}} e.insert{{name=\"light-armor\"}} e.teleport({{-72,-60}}) \
             local c=storage.test_car c.teleport({{-70,-60}}) c.orientation=0.25 \
             for y=-72,-48 do if y==-60 then s.create_entity{{name=\"underground-belt\",position={{-40.5,y+0.5}},force=\"player\",direction=defines.direction.east,type=\"input\"}} else s.create_entity{{name=\"transport-belt\",position={{-40.5,y+0.5}},force=\"player\",direction=defines.direction.north}} end end rcon.print(1)"
        ))
        .await?;
    let before = feed.count("job_done") + feed.count("job_failed");
    tool(feed, "drive", json!({"x": -10, "y": -60})).await?;
    feed.until(server, "the car across the belts", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let ev = feed.events.last().cloned().unwrap_or_default();
    check_eq!(
        "defense/passable",
        ev["kind"],
        json!("job_done"),
        "the drive past the belt line finished: {ev}"
    );
    let hurt = num(
        server,
        "local n=0 for _,b in pairs(game.surfaces[1].find_entities_filtered{type={\"transport-belt\",\"underground-belt\"}}) do if b.health<b.max_health then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check_eq!("defense/passable", hurt, 0.0, "no belt was damaged");

    // A hit: the car (the engineer driving) runs into three of its own walls; they are remembered and mended from repair packs.
    // (The artillery case's `stop` with the autopilot off holds mending until a message: none comes in this world.)
    modl(
        server,
        "mod('stopped').let_go(storage.engineers[0]) rcon.print(1)",
    )
    .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.insert{{name=\"repair-pack\",count=3}} e.insert{{name=\"light-armor\"}} storage.pack_full=e.get_main_inventory().find_item_stack(\"repair-pack\").durability \
             local c=storage.test_car c.teleport({{0,-100}}) c.orientation=0.25 \
             for y=-101,-99 do local w=s.create_entity{{name=\"stone-wall\",position={{9.5,y+0.5}},force=\"player\"}} end \
             e.teleport({{0,-100}}) c.set_driver(e) c.riding_state={{acceleration=defines.riding.acceleration.accelerating,direction=defines.riding.direction.straight}} rcon.print(1)"
        ))
        .await?;
    server
        .until("a wall hit", 60.0, async || {
            let n = num(server, "local n=0 for _,w in pairs(game.surfaces[1].find_entities_filtered{type=\"wall\",position={9.5,-100},radius=4}) do if w.health<w.max_health then n=n+1 end end rcon.print(n)").await?;
            Ok((n > 0.0).then_some(()))
        })
        .await?;
    let note = modl(
        server,
        "rcon.print(#mod('guard_places').broken(storage.engineers[0], true))",
    )
    .await?;
    check!(
        "defense/hit",
        note.trim().parse::<f64>().unwrap_or(0.0) > 0.0,
        "the walls it hit are remembered for repair ({note})"
    );
    server
        .lua("local c=storage.test_car c.riding_state={acceleration=defines.riding.acceleration.braking,direction=defines.riding.direction.straight} rcon.print(1)")
        .await?;
    let left = tool(feed, "drive", json!({"leave": true})).await?;
    check_eq!(
        "defense/hit",
        left["left_vehicle"],
        json!(true),
        "it gets out of the car"
    );
    server
        .until("the walls mended", 300.0, async || {
            let n = num(server, "local n=0 for _,w in pairs(game.surfaces[1].find_entities_filtered{type=\"wall\",position={9.5,-100},radius=4}) do if w.health<w.max_health then n=n+1 end end rcon.print(n)").await?;
            Ok((n == 0.0).then_some(()))
        })
        .await?;
    let packs = server
        .lua(&format!("local e={E} local st=e.get_main_inventory().find_item_stack(\"repair-pack\") rcon.print((st and (st.count..\" packs, top durability \"..st.durability) or \"none left\")..\" of 3, full is \"..tostring(storage.pack_full))"))
        .await?;
    println!("repair packs after: {packs}");
    let used = server
        .lua(&format!("local e={E} local st=e.get_main_inventory().find_item_stack(\"repair-pack\") local full=storage.pack_full rcon.print((not st) and 1 or ((st.count<3 or st.durability<full) and 1 or 0))"))
        .await?;
    check_eq!(
        "defense/hit",
        used.trim(),
        "1",
        "repair packs were used: {packs}"
    );
    Ok(())
}

/// Vehicle weapons: each gun of a tank gets the best matching ammo and the driver's fire kills; a spidertron's rockets are loaded
/// and its own targeting turned on and it kills a biter.
pub(super) async fn vehicle_weapons(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "game.speed=3 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{position={{154,-148}},radius=25,force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             local e={E} e.clear_items_inside() e.teleport({KIT_AT}) e.insert{{name='light-armor'}} \
             for _,i in ipairs({{{{'cannon-shell',10}},{{'explosive-cannon-shell',10}},{{'firearm-magazine',30}},{{'piercing-rounds-magazine',30}},{{'flamethrower-ammo',10}},{{'rocket',20}},{{'explosive-rocket',20}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.tank=s.create_entity{{name='tank',position={{154,-150}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let r = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("arm with a tank near: {}", r["vehicles"]);
    let lines: Vec<String> = r["vehicles"][0]["guns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    check!(
        "defense/vweapons",
        lines.len() == 3 && lines.iter().all(|l| !l.ends_with("no ammo")),
        "every gun of the tank is loaded: {lines:?}"
    );
    check!(
        "defense/vweapons",
        lines
            .iter()
            .any(|l| l.starts_with("tank-machine-gun: piercing-rounds-magazine")),
        "the machine gun has the stronger magazines: {lines:?}"
    );
    // The cannon takes the cannon ammo that does the most damage: the same read from the prototypes here.
    let best = modl(
        server,
        "local T=mod('threat') local best,bv for _,n in ipairs({'cannon-shell','explosive-cannon-shell'}) do local v=0 for _,a in pairs(T.ammo(n).damage) do v=v+a end if not bv or v>bv then best,bv=n,v end end rcon.print(best)",
    )
    .await?;
    check!(
        "defense/vweapons",
        lines
            .iter()
            .any(|l| l.starts_with(&format!("tank-cannon: {}", best.trim()))),
        "the cannon has {best}: {lines:?}"
    );
    // The driver's fire.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} storage.tank.set_driver(e) for i=1,3 do local u=s.create_entity{{name='small-biter',position={{168+i,-146+i}},force='enemy'}} u.commandable.set_command{{type=defines.command.stop}} end \
             storage.shells_before=storage.tank.get_inventory(defines.inventory.car_ammo).get_item_count('cannon-shell')+storage.tank.get_inventory(defines.inventory.car_ammo).get_item_count('explosive-cannon-shell') rcon.print(1)"
        ))
        .await?;
    // (A hit starts the reaction's bookkeeping; engineer.defend itself fires the vehicle's guns at what is in reach.)
    server
        .until("the tank killing the biters", 60.0, async || {
            Ok((num(
                server,
                "rcon.print(#game.surfaces[1].find_entities_filtered{name='small-biter'})",
            )
            .await?
                == 0.0)
                .then_some(()))
        })
        .await?;
    let used = num(
        server,
        "local c=storage.tank.get_inventory(defines.inventory.car_ammo) rcon.print(storage.shells_before-(c.get_item_count('cannon-shell')+c.get_item_count('explosive-cannon-shell')))",
    )
    .await?;
    check!(
        "defense/vweapons",
        used > 0.0,
        "the cannon fired: shells used {used}"
    );
    // The spidertron.
    server
        .lua(&format!(
            "local s=game.surfaces[1] storage.tank.set_driver(nil) storage.tank.destroy() local e={E} e.teleport({{150,-140}}) storage.spider=s.create_entity{{name='spidertron',position={{154,-140}},force='player'}} storage.spider.vehicle_automatic_targeting_parameters={{auto_target_with_gunner=false,auto_target_without_gunner=true}} rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let mut r = tool(feed, "defense", json!({"action": "arm"})).await?;
    // (With chests of the kit about, arm also fetches what the spidertron's guns fire: a job; its result is the arm's.)
    if r["started"].is_string() {
        feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
            .await?;
        r = feed
            .of("job_done")
            .last()
            .map(|e| e["data"]["result"].clone())
            .unwrap_or_default();
    }
    let spider_note = r["vehicles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["note"].as_str())
        .collect::<Vec<_>>()
        .join(" ");
    println!("arm with a spidertron near: {spider_note}");
    let loaded = num(
        server,
        "rcon.print(storage.spider.get_inventory(defines.inventory.spider_ammo).get_item_count())",
    )
    .await?;
    check!(
        "defense/vweapons",
        loaded > 0.0,
        "the spidertron's rocket launchers are loaded ({loaded})"
    );
    let flag = server
        .lua("local p=storage.spider.vehicle_automatic_targeting_parameters rcon.print(tostring(p.auto_target_without_gunner)..' '..tostring(p.auto_target_with_gunner))")
        .await?;
    check_eq!(
        "defense/vweapons",
        flag.trim(),
        "true false",
        "arming leaves its own targeting as its owner set it"
    );
    server
        .lua("local s=game.surfaces[1] local sp=storage.spider local u=s.create_entity{name='small-biter',position={sp.position.x+22,sp.position.y},force='enemy'} u.commandable.set_command{type=defines.command.stop} storage.spider_biter=u rcon.print(1)")
        .await?;
    server
        .until("the spidertron killing a biter", 60.0, async || {
            Ok(
                (num(server, "rcon.print(storage.spider_biter.valid and 0 or 1)").await? == 1.0)
                    .then_some(()),
            )
        })
        .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// A tank driven out through a base: three rows of walls with the gaps on alternating sides, the route kept wide of them and the speed
/// kept down near them: it touches none, and the closest it comes to a wall is measured.
pub(super) async fn basedrive(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-basedrive"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{-6,0}}) local t=s.create_entity{{name='tank',position={{-4,2}},force='player'}} t.insert{{name='coal',count=20}} \
             for col=1,3 do local x=col*14 local gap_low=(col%2==1) for y=-16,16 do local in_gap = gap_low and (y>=-3 and y<=5) or ((not gap_low) and (y>=-5 and y<=3)) if not in_gap then s.create_entity{{name='stone-wall',position={{x+0.5,y+0.5}},force='player'}} end end end rcon.print(1)"
        ))
        .await?;
    server
        .mod_lua("script.on_nth_tick(1,function() local s=game.surfaces[1] local t=s.find_entities_filtered{name='tank'}[1] local a=storage.bd or {min=99,top=0,near_top=0} storage.bd=a if not (t and t.valid) then return end \
                  if game.tick%5==0 then local d=99 for _,w in ipairs(s.find_entities_filtered{name='stone-wall',position=t.position,radius=7}) do local dx,dy=math.abs(w.position.x-t.position.x),math.abs(w.position.y-t.position.y) local dd=math.sqrt(math.max(dx-1.5,0)^2+math.max(dy-2,0)^2) if dd<d then d=dd end end \
                  a.min=math.min(a.min,d) if d<7 then a.near_top=math.max(a.near_top,math.abs(t.speed)) end a.top=math.max(a.top,math.abs(t.speed)) end end) rcon.print(1)")
        .await?;
    let whole = "local n=0 for _,w in ipairs(game.surfaces[1].find_entities_filtered{name='stone-wall'}) do if w.health>=w.max_health then n=n+1 end end rcon.print(n)";
    let walls = num(server, whole).await?;
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    tool(&feed, "drive", json!({"x": 60, "y": 0, "vehicle": "tank"})).await?;
    server.lua("game.speed=3 rcon.print(1)").await?;
    feed.until(server, "the drive through the base", 300.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the drive failed: {}", e["data"]));
    }
    let hurt = walls - num(server, whole).await?;
    let m = modj(server, "local a=storage.bd rcon.print(helpers.table_to_json({min=a.min,top=a.top,near_top=a.near_top}))").await?;
    println!(
        "basedrive: walls hurt {hurt}, closest to a wall {} tiles, top speed {} (near walls {})",
        m["min"], m["top"], m["near_top"]
    );
    check!(
        "defense/basedrive",
        walls > 0.0 && hurt == 0.0,
        "the tank touched no wall: {hurt} of {walls} hurt"
    );
    check!(
        "defense/basedrive",
        m["min"].as_f64().unwrap_or(0.0) >= 0.8,
        "it kept clear of the walls: {}",
        m["min"]
    );
    check!(
        "defense/basedrive",
        m["near_top"].as_f64().unwrap_or(1.0) <= 0.2,
        "and slowed down near them: {}",
        m["near_top"]
    );
    // A tank parked 30 tiles from a quiet spawner where the engineer died twice: boarding it and sending it to the nest both go ahead (a
    // flat 40-tile ban from a spawner and the deaths used to refuse them).
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{{name={{'tank','stone-wall'}},force='player'}}) do x.destroy() end \
             e.clear_items_inside() e.teleport({{20,40}}) e.insert{{name='gun-turret',count=1}} local t=s.create_entity{{name='tank',position={{30,40}},force='player'}} t.insert{{name='coal',count=20}} t.insert{{name='cannon-shell',count=40}} \
             s.create_entity{{name='biter-spawner',position={{60,40}},force='enemy'}} for _,u in pairs(s.find_entities_filtered{{force='enemy',type='unit'}}) do u.destroy() end rcon.print(1)"))
        .await?;
    modl(server, "local D=mod('danger') local s=game.surfaces[1] D.record_death(s,{x=30,y=40},'x') D.record_death(s,{x=31,y=41},'x') rcon.print(1)").await?;
    let done = feed.count("job_done");
    let enter = feed.game.tool("drive", json!({"vehicle": "tank"})).await?;
    check!(
        "defense/basedrive",
        enter.ok,
        "boarding the tank near the death spot and the quiet spawner goes ahead: {} {}",
        enter.result,
        enter.error
    );
    let failed = feed.count("job_failed");
    feed.until(server, "boarding the tank", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("boarding the tank failed: {}", e["data"]));
    }
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let sent = feed
        .game
        .tool("clear", json!({"x": 60, "y": 40, "vehicle": "tank"}))
        .await?;
    println!(
        "basedrive clear with the tank: {} {}",
        sent.result, sent.error
    );
    check!(
        "defense/basedrive",
        sent.ok,
        "clear with the tank starts past the quiet spawner and the deaths: {}",
        sent.error
    );
    feed.until(server, "the tank clear", 200.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let nests = num(
        server,
        "rcon.print(#game.surfaces[1].find_entities_filtered{type='unit-spawner',force='enemy'})",
    )
    .await?;
    check!(
        "defense/basedrive",
        feed.count("job_failed") == failed && nests == 0.0,
        "and it goes ahead: the spawner falls ({nests} left): {:?}",
        feed.of("job_failed")
            .get(failed)
            .or(feed.of("job_done").last())
            .map(|e| e["data"].clone())
    );
    tool(&feed, "stop", json!({})).await.ok();
    Ok(())
}

/// The vehicle it rides is hit (a `ride` step): it breaks off to get away, and still arrives. `CASE=ridehit`.
pub(super) async fn ride_hit(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/ride-hit";
    server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.defense={kit_on=false} storage.sally=nil \
             for _,x in pairs(s.find_entities_filtered{area={{-120,-120},{120,120}}}) do if x.valid and x~=e and x.type~='character' and (x.force.name=='enemy' or x.force==e.force) then x.destroy() end end \
             local t={} for x=-90,90 do for y=-90,90 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) \
             for _,x in pairs(s.find_entities_filtered{area={{-90,-90},{90,90}},type={'tree','simple-entity','cliff'}}) do x.destroy() end \
             e.clear_items_inside() e.teleport({-40,-40}) e.health=e.max_health \
             local k=s.create_entity{name='tank',position={-44,-40},force=e.force} k.insert{name='coal',count=30} storage.rt=k \
             mod('jobs').start(r,'steps',{steps={{action='ride',x=50,y=50,vehicle='tank'}},tolerant=true}) rcon.print(1)",
        )
        .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    server
        .until("the ride under way", 60.0, async || {
            let moved = server
                .mod_lua("local k=storage.rt rcon.print((k.get_driver()~=nil and k.position.x>-20) and 1 or 0)")
                .await?;
            Ok((moved.trim() == "1").then_some(()))
        })
        .await?;
    let broke = server
        .mod_lua(
            "local k=storage.rt local u=game.surfaces[1].create_entity{name='small-biter',position={k.position.x+4,k.position.y-4},force='enemy'} \
             u.disabled_by_script=true k.damage(10,game.forces.enemy,'physical',u) local j=storage.engineers[0].job u.destroy() rcon.print(j and j.kind or 'none')",
        )
        .await?;
    check_eq!(case, broke.trim(), "evade", "the hit breaks the ride off");
    feed.until(server, "the ride ending after the hit", 240.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let at = server
        .mod_lua("local p=storage.engineers[0].entity.position rcon.print(math.floor(math.sqrt((p.x-50)^2+(p.y-50)^2)))")
        .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    check!(
        case,
        feed.count("job_failed") == failed && at.trim().parse::<f64>().unwrap_or(999.0) <= 12.0,
        "it arrives all the same ({at} tiles off): {result}"
    );
    Ok(())
}

/// What the vehicle it drives destroys of its force's is said when the drive ends, arrived or not, by name and place. `CASE=vehbreaks`.
pub(super) async fn vehicle_breaks(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/vehicle-breaks";
    server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.defense={kit_on=false} \
             for _,x in pairs(s.find_entities_filtered{area={{-120,-120},{120,120}}}) do if x.valid and x~=e and x.type~='character' and (x.force.name=='enemy' or x.force==e.force) then x.destroy() end end \
             local t={} for x=-90,90 do for y=-90,90 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) \
             for _,x in pairs(s.find_entities_filtered{area={{-90,-90},{90,90}},type={'tree','simple-entity','cliff'}}) do x.destroy() end \
             e.clear_items_inside() e.teleport({-40,-40}) e.health=e.max_health \
             local k=s.create_entity{name='tank',position={-44,-40},force=e.force} k.insert{name='coal',count=30} storage.vb=k rcon.print(1)",
        )
        .await?;
    // (A blow of the tank's, as a collision is one: damage of type impact with the vehicle as its cause.)
    let under_way = async |past: f64| {
        server
            .until("the tank under way", 60.0, async || {
                let moved = server
                    .mod_lua(&format!(
                        "local k=storage.vb rcon.print((k.get_driver()~=nil and k.position.x>{past}) and 1 or 0)"
                    ))
                    .await?;
                Ok((moved.trim() == "1").then_some(()))
            })
            .await
    };
    let broken = async |things: &str| {
        server
            .mod_lua(&format!(
                "local k=storage.vb local e=storage.engineers[0].entity for _,t in ipairs{{{things}}} do \
                 local x=k.surface.create_entity{{name=t[1],position={{t[2],t[3]}},force=e.force}} x.damage(100000,e.force,'impact',k,k) end rcon.print(1)"
            ))
            .await
    };

    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(feed, "drive", json!({"x": 30, "y": -40, "vehicle": "tank"})).await?;
    under_way(-30.0).await?;
    broken("{'pipe',-20.5,-60.5},{'stone-wall',-18.5,-60.5}").await?;
    feed.until(server, "the drive ending", 240.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let ev = feed.events.last().cloned().unwrap_or_default();
    let said = ev["data"]["result"]["destroyed"]
        .as_str()
        .unwrap_or_default();
    check!(
        case,
        said.contains("pipe at (-20.5,-60.5)") && said.contains("stone-wall at (-18.5,-60.5)"),
        "arrived, it says what it destroyed: {ev}"
    );

    // Failed on the way: the reason says it, and only what this drive destroyed.
    let failed = feed.count("job_failed");
    tool(
        feed,
        "drive",
        json!({"x": -40, "y": -40, "vehicle": "tank", "leave": false}),
    )
    .await?;
    server
        .until("the tank under way again", 60.0, async || {
            let moved = server
                .mod_lua("local k=storage.vb rcon.print((k.get_driver()~=nil and k.speed~=0) and 1 or 0)")
                .await?;
            Ok((moved.trim() == "1").then_some(()))
        })
        .await?;
    broken("{'pipe',-10.5,-60.5}").await?;
    server.mod_lua("storage.vb.destroy()").await?;
    feed.until(server, "the drive failing", 60.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed.events.last().cloned().unwrap_or_default();
    let said = why["data"]["reason"].as_str().unwrap_or_default();
    check!(
        case,
        said.contains("pipe at (-10.5,-60.5)") && !said.contains("stone-wall"),
        "failed, it says what it destroyed this time: {why}"
    );
    Ok(())
}
