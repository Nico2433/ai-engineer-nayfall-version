use super::*;

pub(super) async fn lignumis(server: &Server) -> R<()> {
    let world = planets::start_planet(server, "lignumis", Some("defense-lignumis")).await?;
    let game = world.game;
    let mut feed = Feed::new(game);
    feed.poll().await?;
    let name = server
        .lua("local n={} for k,p in pairs(prototypes.get_entity_filtered{{filter=\"type\",type=\"unit\"}}) do if k:find(\"lignumis\",1,true) then n[#n+1]=k end end table.sort(n) rcon.print(n[1] or \"none\")")
        .await?;
    let name = name.trim().to_string();
    check!(
        "defense/lignumis",
        name != "none",
        "Lignumis has native units: {name}"
    );
    server.lua("game.speed=1 rcon.print(1)").await?;
    let first = feed.count("engineer_attacked");
    let jobs_before = feed.count("job_done");
    let pos = server
        .lua_json("local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] if not e then for _,s in pairs(game.surfaces) do e=s.find_entities_filtered{type=\"character\"}[1] if e then break end end end rcon.print(helpers.table_to_json({x=e.position.x,y=e.position.y,s=e.surface.name}))")
        .await?;
    let (x, y) = (
        pos["x"].as_f64().unwrap_or(0.0),
        pos["y"].as_f64().unwrap_or(0.0),
    );
    let r = feed
        .game
        .tool("walk_to", json!({"x": x + 30.0, "y": y}))
        .await?;
    check!("defense/lignumis", r.ok, "a walk starts: {}", r.error);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let made = server
        .lua(&format!(
            "local s=game.surfaces[{surface}] local e=s.find_entities_filtered{{type=\"character\"}}[1] local q=s.find_non_colliding_position({name},{{e.position.x+2,e.position.y+1}},12,0.5) \
             local u=s.create_entity{{name={name},position=q,force=\"enemy\"}} \
             if u then u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} e.damage(4,game.forces.enemy,\"physical\",u) end rcon.print(u and u.name or \"none\")",
            surface = json!(pos["s"]),
            name = json!(name)
        ))
        .await?;
    check_eq!(
        "defense/lignumis",
        made.trim(),
        name.as_str(),
        "the native stands near the engineer"
    );
    feed.until(server, "engineer_attacked by a native", 90.0, |f| {
        f.count("engineer_attacked") > first
    })
    .await?;
    let ev = feed
        .of("engineer_attacked")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("lignumis engineer_attacked: {}", ev["data"]);
    check_eq!(
        "defense/lignumis",
        ev["data"]["attacker"],
        json!(name),
        "it names the native"
    );
    feed.until(server, "the walk done", 180.0, |f| {
        f.count("job_done") > jobs_before
    })
    .await?;
    lignumis_base(server, &mut feed, &name).await?;
    lignumis_nest(server, &mut feed).await?;
    lignumis_burner(server, &mut feed).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// Fulgora at night: a strike in the open sends it under an attractor (or puts up a rod it carries); working in the open it puts one
/// up before being struck.
pub(super) async fn storm(server: &Server) -> R<()> {
    let world = planets::start_planet(server, "fulgora", Some("defense-storm")).await?;
    let mut feed = Feed::new(world.game);
    feed.poll().await?;
    // Night, held there, and a spot well away from every attractor.
    let spot = server
        .mod_lua(
            "local s=game.surfaces['fulgora'] s.daytime=0.5 s.freeze_daytime=true local e=storage.engineers[0].entity \
             local p for r=80,400,20 do for a=0,15 do local q={x=e.position.x+r*math.cos(a*math.pi/8),y=e.position.y+r*math.sin(a*math.pi/8)} \
             s.request_to_generate_chunks(q,3) s.force_generate_chunk_requests() \
             if #s.find_entities_filtered{position=q,radius=64,type='lightning-attractor'}==0 then local c=s.find_non_colliding_position('character',q,16,1) \
             if c and #s.find_entities_filtered{position=c,radius=40,type='lightning-attractor'}==0 and s.find_non_colliding_position('lightning-rod',{c.x+20,c.y},8,1) then p=c break end end end if p then break end end \
             e.teleport(p) rcon.print(p.x..' '..p.y..' dusk='..s.dusk..' dawn='..s.dawn..' daytime='..s.daytime)",
        )
        .await?;
    println!("storm spot: {}", spot.trim());
    let strike = "local s=game.surfaces['fulgora'] local e=storage.engineers[0].entity if e and e.valid then s.create_entity{name='lightning',position=e.position,target=e} rcon.print(e.health) else rcon.print(-1) end";

    // 1. No rod to be had, an attractor 20 tiles off: struck once, it goes under it and stays alive through more strikes.
    server
        .mod_lua("local s=game.surfaces['fulgora'] local e=storage.engineers[0].entity e.clear_items_inside() local q=s.find_non_colliding_position('lightning-rod',{e.position.x+20,e.position.y},8,1) storage.test_rod=s.create_entity{name='lightning-rod',position=q,force='player'} rcon.print(1)")
        .await?;
    // A strike aimed at the engineer (as the game's own strikes hit it): the same damage and event.
    server.mod_lua(strike).await?;
    feed.until(server, "told it is struck", 30.0, |f| {
        f.count("engineer_attacked") > 0
    })
    .await?;
    let ev = feed.of("engineer_attacked")[0]["data"].clone();
    println!("struck: {ev}");
    check_eq!(
        "defense/storm",
        ev["attacker"],
        json!("lightning"),
        "the app is told it was lightning"
    );
    server
        .until("under the rod", 90.0, async || {
            let d = num_mod(server, "local e=storage.engineers[0].entity local r=storage.test_rod rcon.print(math.sqrt((e.position.x-r.position.x)^2+(e.position.y-r.position.y)^2))").await?;
            Ok((d <= 15.0).then_some(()))
        })
        .await?;
    // Back to work once healed: the shelter job ends.
    server
        .until("the shelter over", 60.0, async || {
            Ok((server
                .mod_lua("local r=storage.engineers[0] rcon.print(tostring(r.job and r.job.kind))")
                .await?
                .trim()
                == "nil")
                .then_some(()))
        })
        .await?;

    // 2. A rod carried: struck in the open, it puts it up at once.
    server
        .mod_lua("local s=game.surfaces['fulgora'] storage.test_rod.destroy() local r=storage.engineers[0] r.job=nil local e=r.entity for _,a in pairs(s.find_entities_filtered{name='lightning-rod'}) do a.destroy() end e.clear_items_inside() e.health=e.max_health e.insert{name='lightning-rod',count=2} rcon.print(1)")
        .await?;
    let covered = "local s=game.surfaces['fulgora'] local e=storage.engineers[0].entity local n=0 for _,a in pairs(s.find_entities_filtered{name='lightning-rod'}) do if math.sqrt((a.position.x-e.position.x)^2+(a.position.y-e.position.y)^2)<=15 then n=n+1 end end rcon.print(n)";
    // 3. ...and even before any strike: standing in the open at night.
    server
        .until("a rod put up while idle in the open", 60.0, async || {
            Ok((num_mod(server, covered).await? >= 1.0).then_some(()))
        })
        .await?;
    let left = num_mod(
        server,
        "rcon.print(storage.engineers[0].entity.get_item_count('lightning-rod'))",
    )
    .await?;
    check_eq!(
        "defense/storm",
        left,
        1.0,
        "one rod used, no more while covered"
    );
    hurt_in_the_open(server).await?;
    // Real night lightning for a long while beside its own rod: the rod takes it.
    server
        .mod_lua("local r=storage.engineers[0] r.storm={} r.entity.health=r.entity.max_health game.speed=60 rcon.print(1)")
        .await?;
    let mut seen = 0.0;
    for _ in 0..80 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        seen += num_mod(server, "local e=storage.engineers[0].entity rcon.print(e and e.valid and e.surface.count_entities_filtered{type='lightning',position=e.position,radius=40} or 0)").await?;
    }
    let soak = server
        .mod_lua("game.speed=1 local e=storage.engineers[0].entity rcon.print((e and e.valid and e.health or -1)..' '..(storage.engineers[0].storm.strikes or 0)..' '..game.tick)")
        .await?;
    println!(
        "night soak beside its rod (health, strikes on it, tick): {}; strikes seen within 40 tiles: {seen}",
        soak.trim()
    );
    let f: Vec<f64> = soak.split_whitespace().map(number).collect();
    check!(
        "defense/storm",
        f[0] > 0.0 && f[1] == 0.0,
        "no strike reaches it beside the rod: {soak}"
    );
    // (Open ground all round: the spot it was struck on is mostly ruins and oil.)
    server
        .mod_lua("local e=storage.engineers[0].entity local s=e.surface local p=e.position for _,x in pairs(s.find_entities_filtered{position=p,radius=16}) do if x~=e and x.type~='character' then x.destroy() end end local tiles={} for dx=-14,14 do for dy=-14,14 do tiles[#tiles+1]={name='fulgoran-rock',position={math.floor(p.x)+dx,math.floor(p.y)+dy}} end end s.set_tiles(tiles) rcon.print(1)")
        .await?;
    // The rod stays: with the very spot it would take planned for a goal, it goes up elsewhere; with everything round planned it
    // still goes up, and says so.
    for (half, want_on, said) in [(1, "0", "false"), (9, "1", "true")] {
        let got = server
            .mod_lua(&format!(
                "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.job=nil \
                 local function rods() return s.find_entities_filtered{{position=e.position,radius=12,name='lightning-rod'}} end \
                 local function put() for _,a in pairs(rods()) do a.destroy() end r.defense={{}} e.clear_items_inside() e.insert{{name='lightning-rod',count=1}} mod('storm').put_rod(r) return rods()[1] end \
                 storage.goals={{}} local p=put().position local area={{left_top={{x=p.x-{half},y=p.y-{half}}},right_bottom={{x=p.x+{half},y=p.y+{half}}}}} \
                 storage.goals={{[0]={{next=101,list={{{{id='g100',item='iron-gear-wheel',status='ACTIVE',surface=s.name,origin='PLAYER',trace={{}},tasks={{}},hung={{boxes={{area}}}}}}}}}}}} \
                 mod('goals').touch(storage.goals[0].list[1],0) local rod=put() \
                 local on=rod and math.abs(rod.position.x-p.x)<{half} and math.abs(rod.position.y-p.y)<{half} \
                 rcon.print((on and 1 or 0)..' '..#rods()..' '..tostring(r.defense.on_planned~=nil)) storage.goals={{}}"
            ))
            .await?;
        // (9 tiles each way takes in every spot it tries.)
        check_eq!(
            "defense/storm",
            got.trim(),
            format!("{want_on} 1 {said}"),
            "a rod with its spot planned, {half} each way (on it, put up, said)"
        );
    }
    check!(
        "defense/storm",
        seen > 0.0,
        "and lightning did fall there ({seen} strikes seen)"
    );

    // An order waiting that counts on what the rod is made of doesn't hold the rod back: it died waiting.
    let waits = server
        .mod_lua(
            "local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil r.storm={} r.defense={} local e=r.entity local s=e.surface e.destructible=false e.health=e.max_health \
             for _,a in pairs(s.find_entities_filtered{name='lightning-rod'}) do a.destroy() end e.clear_items_inside() \
             for _,n in ipairs({'lightning-rod','steel-chest','stone-furnace'}) do e.force.recipes[n].enabled=true end \
             for _,i in ipairs(prototypes.recipe['lightning-rod'].ingredients) do e.insert{name=i.name,count=i.amount} end e.insert{name='stone',count=500} \
             local C=mod('crew/crafts') C.resume(r) C.order(r,{recipe='stone-furnace',count=100,by='request',quiet=true}) \
             C.order(r,{recipe='steel-chest',count=1,by='request',quiet=true}) rcon.print(e.get_item_count('steel-plate'))",
        )
        .await?;
    check!(
        "defense/storm",
        number(waits.trim()) >= 8.0,
        "set up: the steel the waiting order counts on is in the pack ({waits})"
    );
    server
        .until(
            "a rod put up though an order waits for its steel",
            30.0,
            async || Ok((num_mod(server, covered).await? >= 1.0).then_some(())),
        )
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil mod('crew/crafts').cancel(r,'all') r.entity.destructible=true rcon.print(1)")
        .await?;

    // 4. By day nothing is put up.
    server
        .mod_lua("local s=game.surfaces['fulgora'] s.daytime=0 for _,a in pairs(s.find_entities_filtered{name='lightning-rod'}) do a.destroy() end rcon.print(1)")
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    check_eq!(
        "defense/storm",
        num_mod(server, covered).await?,
        0.0,
        "no rod is wasted by day"
    );
    Ok(())
}

/// At night, away from every attractor (`storm`'s spot): hurt, it takes cover until healed, whatever it was doing; healthy, it goes on.
/// Leaves the place as it was found: no rod but the one it had put up, health full.
async fn hurt_in_the_open(server: &Server) -> R<()> {
    const HEAD: &str = "local s=game.surfaces['fulgora'] local r=storage.engineers[0] local e=r.entity local S=mod('storm') \
        local function rods() return s.find_entities_filtered{name='lightning-rod'} end \
        local function fresh(health, items) mod('jobs').cancel(r) r.job,r.storm,r.defense=nil,nil,nil for _,a in pairs(rods()) do a.destroy() end e.clear_items_inside() \
          e.teleport(storage.open_spot) e.health=health for n,c in pairs(items or {}) do e.insert{name=n,count=c} end end ";
    // The state read while it runs: its health, the job's kind, how far it is from the spot, whether it is covered.
    const READ: &str = "rcon.print(helpers.table_to_json({health=e.health/e.max_health, job=r.job and r.job.kind or '', way=math.sqrt((e.position.x-storage.open_spot.x)^2+(e.position.y-storage.open_spot.y)^2), \
        covered=S.covered(s,e.position), making=e.crafting_queue_size, up=#rods(), held=e.get_item_count('lightning-rod'), tick=game.tick}))";
    let lua = async |code: &str| -> R<String> {
        Ok(server
            .mod_lua(&format!("{HEAD}{code}"))
            .await?
            .trim()
            .to_string())
    };
    // (Open ground, 90 tiles of it to walk over, no ruin to go under for far around. By day, so no bolt but the ones asked for falls, and the engineer told that they do.)
    lua("storage.test_spot={x=e.position.x,y=e.position.y} storage.open_spot={x=e.position.x,y=e.position.y} local p=storage.open_spot \
         for _,x in pairs(s.find_entities_filtered{area={{p.x-12,p.y-12},{p.x+100,p.y+12}}}) do if x.type~='character' then x.destroy() end end \
         for _,x in pairs(s.find_entities_filtered{position=p,radius=250,type='lightning-attractor'}) do x.destroy() end \
         local t={} for x=-12,100 do for y=-12,12 do t[#t+1]={name='fulgoran-rock',position={math.floor(p.x)+x,math.floor(p.y)+y}} end end s.set_tiles(t) game.speed=5 s.daytime=0 S.real=S.strikes S.strikes=function() return true end rcon.print(1)")
        .await?;
    let walk = "local o=storage.open_spot mod('jobs').start(r,'walk',{x=o.x+90,y=o.y}) ";
    let mut wrong: Vec<String> = vec![];
    // What it is doing, read until the walk is over or `ticks` have passed.
    let watch = async |ticks: f64| -> R<Vec<serde_json::Value>> {
        let mut seen: Vec<serde_json::Value> = vec![];
        loop {
            let now: serde_json::Value =
                serde_json::from_str(&lua(READ).await?).map_err(|e| e.to_string())?;
            let tick = now["tick"].as_f64().unwrap_or(0.0);
            let from = seen
                .first()
                .map_or(tick, |f| f["tick"].as_f64().unwrap_or(0.0));
            let over = now["job"] == json!("") || tick - from > ticks;
            seen.push(now);
            if over {
                return Ok(seen);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    };
    let far = |s: &serde_json::Value| s["way"].as_f64().unwrap_or(0.0);
    let health = |s: &serde_json::Value| s["health"].as_f64().unwrap_or(0.0);
    let last = |s: &[serde_json::Value]| s.last().cloned().unwrap_or_default();

    // Hurt by whatever, with a rod 25 tiles off its way: under it until healed, then on to where it was going.
    lua(&format!("fresh(e.max_health*0.5) s.create_entity{{name='lightning-rod',position={{storage.open_spot.x+25,storage.open_spot.y+8}},force='player'}} {walk} rcon.print(1)")).await?;
    let seen = watch(9000.0).await?;
    let open = seen
        .iter()
        .filter(|s| health(s) < 0.8 && s["covered"] == json!(false) && far(s) > 45.0)
        .count();
    if open > 0 || far(&last(&seen)) <= 85.0 {
        wrong.push(format!(
            "hurt, it walks on past a rod in the open (seen {open} times), or never gets there: {}",
            last(&seen)
        ));
    }
    // The same with the parts of a rod in hand: under the one that stands first, not made out in the storm.
    lua(&format!("fresh(e.max_health*0.5, {{['copper-cable']=12,['steel-plate']=8,['stone-brick']=4}}) e.force.recipes['lightning-rod'].enabled=true \
        s.create_entity{{name='lightning-rod',position={{storage.open_spot.x+25,storage.open_spot.y+8}},force='player'}} {walk} rcon.print(1)")).await?;
    let seen = watch(9000.0).await?;
    let open = seen
        .iter()
        .filter(|s| health(s) < 0.9 && s["covered"] == json!(false) && s["making"] != json!(0))
        .count();
    if open > 0 || far(&last(&seen)) <= 85.0 {
        wrong.push(format!(
            "with cover in reach it stands in the open making a rod (seen {open} times): {}",
            last(&seen)
        ));
    }
    // With nothing in reach it makes one where it stands, and stays by it.
    lua(&format!("fresh(e.max_health*0.5, {{['copper-cable']=12,['steel-plate']=8,['stone-brick']=4}}) {walk} rcon.print(1)")).await?;
    let seen = watch(9000.0).await?;
    let end = last(&seen);
    if end["up"] != json!(1) || far(&end) <= 85.0 {
        wrong.push(format!(
            "with nothing in reach and the parts in hand it makes no rod: {end}"
        ));
    }
    // Struck on its way with a rod in hand: it goes up, and it stays by it until healed.
    lua(&format!("fresh(e.max_health, {{['lightning-rod']=1}}) {walk} e.health=e.max_health*0.5 S.struck(e) rcon.print(1)")).await?;
    let seen = watch(9000.0).await?;
    let open = seen
        .iter()
        .filter(|s| health(s) < 0.8 && s["covered"] == json!(false))
        .count();
    let end = last(&seen);
    if open > 1 || end["up"] != json!(1) || far(&end) <= 85.0 {
        wrong.push(format!(
            "struck with a rod in hand, it puts it up and walks away from it hurt (seen {open} times): {end}"
        ));
    }
    // Hurt with nothing to go under in reach: it doesn't walk on, and goes on healed.
    lua(&format!("fresh(e.max_health*0.5) {walk} rcon.print(1)")).await?;
    let seen = watch(9000.0).await?;
    let open = seen
        .iter()
        .filter(|s| health(s) < 0.8 && far(s) > 45.0)
        .count();
    if open > 0 || far(&last(&seen)) <= 85.0 {
        wrong.push(format!(
            "hurt with no cover in reach it walks on (seen {open} times): {}",
            last(&seen)
        ));
    }
    // Healthy, it works on all night.
    lua(&format!("fresh(e.max_health) {walk} rcon.print(1)")).await?;
    let seen = watch(3000.0).await?;
    if seen.iter().any(|s| s["job"] == json!("shelter")) || far(&last(&seen)) <= 85.0 {
        wrong.push(format!("healthy, it stops for the night: {}", last(&seen)));
    }
    // The kit has its rods as soon as they can be made, also before any turret can and with the collector (a machine's work) researched.
    lua("S.strikes,S.real=S.real,nil fresh(e.max_health, {['copper-cable']=36,['steel-plate']=24,['stone-brick']=12}) for _,n in ipairs({'lightning-rod','lightning-collector'}) do e.force.recipes[n].enabled=true end rcon.print(1)").await?;
    let made = server
        .until("a rod for the kit", 40.0, async || {
            let now: serde_json::Value =
                serde_json::from_str(&lua(READ).await?).map_err(|e| e.to_string())?;
            Ok((now["held"].as_i64() >= Some(2)).then_some(()))
        })
        .await;
    if made.is_err() {
        wrong.push(format!(
            "no rods for the kit with the materials in hand: {}",
            lua(READ).await?
        ));
    }
    lua("s.daytime=0.5 fresh(e.max_health,{['lightning-rod']=2}) game.speed=1 S.put_rod(r) rcon.print(1)").await?;
    check!(
        "defense/storm",
        wrong.is_empty(),
        "{} wrong:\n  {}",
        wrong.len(),
        wrong.join("\n  ")
    );
    Ok(())
}

/// A storm at work. A fresh goal sends it mining scrap; at night, every 300 ticks (too often to heal between) for a game
/// minute, the game's lightning picks it, unless an attractor covers it and would take the strike. (A strike sent at the spot
/// goes to the ruins about it, so it names the engineer.) With `combat/storm.lua` it lives; the same storm with that module
/// silenced must kill it, or the case proves nothing. Then the attractors round it go before each strike too: it could wander under
/// one (a rod of the first round, a ruin), be passed over and heal there.
pub(super) async fn storm_work(server: &Server) -> R<()> {
    let case = "defense/stormwork";
    let w = planets::start_planet(server, "fulgora", Some("defense-stormwork")).await?;
    w.watch_deaths().await?;
    w.game
        .tool_ok(
            "goal",
            json!({"item": "automation-science-pack", "per_minute": 1}),
        )
        .await?;
    // (Noon until the storm of the case: a night of the world's own before it killed it once, and it was waited for to mine.)
    w.lua("game.speed = 10 game.surfaces.fulgora.daytime = 0 game.surfaces.fulgora.freeze_daytime = true rcon.print(1)").await?;
    let strikes = async |silenced: bool| -> R<(String, Vec<Value>)> {
        // (Mining, in the open: where the goal sends it.)
        server
            .until("mining in the open", 300.0, async || {
                let at = server
                    .mod_lua("local r = storage.engineers[0] local e = r.entity rcon.print(r.job and r.job.kind == 'mine' and e.mining_state.mining and not mod('storm').covered(e.surface, e.position) and math.floor(e.position.x) .. ' ' .. math.floor(e.position.y) or '')")
                    .await?;
                let at = at.trim().to_string();
                Ok((!at.is_empty()).then_some(at))
            })
            .await?;
        if silenced {
            server
                .mod_lua("local S = mod('storm') S.struck = function() end S.tick = function() end storage.engineers[0].storm = {} rcon.print(1)")
                .await?;
            w.lua("storage.bare = true rcon.print(1)").await?;
        }
        let at = w
            .lua("local s = game.surfaces.fulgora s.daytime = 0.5 s.freeze_daytime = true storage.hits, storage.strikes = {}, 0 \
                  script.on_nth_tick(300, function() local e = s.find_entities_filtered{type = 'character'}[1] \
                    if not e or storage.strikes >= 12 then return end storage.strikes = storage.strikes + 1 \
                    for _, a in pairs(s.find_entities_filtered{type = 'lightning-attractor', position = e.position, radius = 64}) do \
                      if storage.bare then a.destroy() else \
                      if math.sqrt((a.position.x - e.position.x) ^ 2 + (a.position.y - e.position.y) ^ 2) <= a.prototype.get_attraction_range_elongation(a.quality) then return end end end \
                    s.create_entity{name = 'lightning', position = e.position, target = e} end) \
                  local e = s.find_entities_filtered{type = 'character'}[1] rcon.print(game.tick .. ' at ' .. math.floor(e.position.x) .. ',' .. math.floor(e.position.y))")
            .await?;
        // (Until it is dead, or the last strike is well past.)
        server
            .until("the storm over", 120.0, async || {
                let n = num_mod(
                    server,
                    "local e = storage.engineers[0].entity rcon.print(e and e.valid and 0 or 1)",
                )
                .await?;
                let done = w.lua("rcon.print(storage.strikes)").await?;
                Ok((n == 1.0 || done == "12").then_some(()))
            })
            .await?;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let now = server
            .mod_lua("local r = storage.engineers[0] local e = r.entity if not (e and e.valid) then rcon.print('dead; storm ' .. helpers.table_to_json(r.storm or {})) return end rcon.print('health ' .. math.floor(e.health) .. ', at ' .. math.floor(e.position.x) .. ',' .. math.floor(e.position.y) .. ', ' .. (mod('storm').covered(e.surface, e.position) and 'covered' or 'in the open') .. ', job ' .. tostring(r.job and r.job.describe) .. '; storm ' .. helpers.table_to_json(r.storm or {}))")
            .await?;
        Ok((
            format!("storm from tick {at}; then {}", now.trim()),
            w.hits().await?,
        ))
    };
    let told = |hits: &[Value]| {
        let one = |h: &Value| {
            format!(
                "tick {} health {}{}{}",
                h["tick"],
                h["health"],
                if h["walking"] == true { " walking" } else { "" },
                if h["died"] == true { " DIED" } else { "" }
            )
        };
        hits.iter().map(one).collect::<Vec<_>>().join("; ")
    };
    let died = |hits: &[Value]| hits.iter().any(|h| h["died"] == true);
    let (end, hits) = strikes(false).await?;
    println!("  with storm: {end}\n  its hits: {}", told(&hits));
    check!(
        case,
        !died(&hits) && !hits.is_empty(),
        "struck while at work, it lives ({end}; hits: {})",
        told(&hits)
    );
    let (end, hits) = strikes(true).await?;
    println!("  storm silenced: {end}\n  its hits: {}", told(&hits));
    check!(
        case,
        died(&hits),
        "the same storm kills one that does nothing about it ({end}; hits: {})",
        told(&hits)
    );
    Ok(())
}

/// Lignumis with early research only (wood science, the basic turret): a small base, natives coming at it. `fortify` builds the
/// Lignumis turrets and wooden walls loaded with what can be made there; `arm` takes the stronger ammo against these natives; the kit
/// names Lignumis things.
pub(super) async fn lignumis_base(server: &Server, feed: &mut Feed, native: &str) -> R<()> {
    let base = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface local f=e.force \
             local function research(n) local t=f.technologies[n] if not t or t.researched then return end for _,p in pairs(t.prerequisites) do research(p.name) end t.researched=true end \
             research('basic-gun-turret') for n,t in pairs(f.technologies) do for _,eff in ipairs(t.prototype.effects or {}) do if eff.type=='unlock-recipe' and eff.recipe=='wooden-wall' then research(n) end end end \
             for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             local bx,by=math.floor(e.position.x)+30.5,math.floor(e.position.y)+0.5 s.request_to_generate_chunks({bx,by},3) s.force_generate_chunk_requests() \
             for _,x in pairs(s.find_entities_filtered{area={{bx-30,by-25},{bx+45,by+25}}}) do if x.valid and x.type~='character' then x.destroy() end end \
             local tiles={} for x=math.floor(bx)-30,math.floor(bx)+45 do for y=math.floor(by)-25,math.floor(by)+25 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
             local c=s.create_entity{name='wooden-chest',position={bx,by},force=f} storage.base_chest=c \
             e.clear_items_inside() e.health=e.max_health r.job=nil e.insert{name='pistol',count=1} \
             for _,i in ipairs({{'lumber',200},{'wooden-gear-wheel',60},{'gold-plate',100},{'wood',200},{'firearm-magazine',2}}) do if prototypes.item[i[1]] then e.insert{name=i[1],count=i[2]} end end \
             rcon.print(bx..' '..by..' wall='..tostring(f.recipes['wooden-wall'] and f.recipes['wooden-wall'].enabled)..' darts='..tostring(f.recipes['wood-darts-magazine'].enabled)..' turret='..tostring(f.recipes['basic-gun-turret'].enabled)..' magazine='..tostring(f.recipes['firearm-magazine'].enabled))",
        )
        .await?;
    println!("lignumis base: {}", base.trim());
    check!(
        "defense/lignumis",
        base.contains("darts=true turret=true magazine=false"),
        "early research: darts and the basic turret, no firearm magazines: {base}"
    );
    let mut parts = base.split_whitespace();
    let (bx, by) = (
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let done = feed.count("job_done");
    let started = tool(
        feed,
        "fortify",
        json!({"x": bx, "y": by, "radius": 7, "turrets": 3}),
    )
    .await?;
    println!("lignumis fortify: {started}");
    check_eq!(
        "defense/lignumis",
        started["turrets"]["item"],
        json!("basic-gun-turret"),
        "the Lignumis turret"
    );
    check_eq!(
        "defense/lignumis",
        started["turrets"]["ammo"],
        json!("wood-darts-magazine"),
        "loaded with what can be made there"
    );
    feed.until(server, "the fortify job", 240.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("lignumis fortify done: {result}");
    check_eq!(
        "defense/lignumis",
        result["placed"]["basic-gun-turret"],
        json!(3),
        "three turrets placed: {result}"
    );
    check_eq!(
        "defense/lignumis",
        result["turrets_loaded"],
        json!(3),
        "and loaded"
    );
    check!(
        "defense/lignumis",
        started["walls"]["item"] == json!("wooden-wall")
            && result["placed"]["wooden-wall"].as_i64().unwrap_or(0) > 0,
        "wooden walls: {started} {result}"
    );
    // Natives at the base.
    server
        .mod_lua(&format!(
            "local s=storage.engineers[0].entity.surface local g=s.create_unit_group{{position={{{x},{by}}},force='enemy'}} storage.natives={{}} \
             for i=1,8 do local u=s.create_entity{{name='{native}',position={{{x}+(i%3),{by}-4+i}},force='enemy'}} g.add_member(u) storage.natives[#storage.natives+1]=u end \
             g.set_command{{type=defines.command.attack_area,destination={{{bx},{by}}},radius=20,distraction=defines.distraction.by_enemy}} rcon.print(#storage.natives)",
            x = bx + 34.0
        ))
        .await?;
    server
        .until("the natives dead", 120.0, async || {
            let n = num_mod(server, "local n=0 for _,u in ipairs(storage.natives) do if u.valid then n=n+1 end end rcon.print(n)").await?;
            Ok((n == 0.0).then_some(()))
        })
        .await?;
    let stand = server
        .mod_lua("local s=storage.engineers[0].entity.surface rcon.print(tostring(storage.base_chest.valid)..' '..#s.find_entities_filtered{type='ammo-turret'})")
        .await?;
    check_eq!(
        "defense/lignumis",
        stand.trim(),
        "true 3",
        "the base and the turrets stand"
    );

    // arm against these natives, darts and (bought) magazines both held: the stronger one.
    server
        .mod_lua(&format!(
            "local r=storage.engineers[0] local e=r.entity r.job=nil e.clear_items_inside() e.insert{{name='pistol',count=1}} e.insert{{name='wood-darts-magazine',count=20}} e.insert{{name='firearm-magazine',count=20}} e.insert{{name='wood-armor',count=1}} \
             for i=1,2 do local u=e.surface.create_entity{{name='{native}',position={{e.position.x+40,e.position.y+i*3}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"
        ))
        .await?;
    let armed = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("lignumis arm: {armed}");
    let line = armed["reasoning"].as_str().unwrap_or("");
    check!(
        "defense/lignumis",
        line.contains(native),
        "the native is named: {line}"
    );
    check!(
        "defense/lignumis",
        line.contains("firearm-magazine best"),
        "the stronger ammo: {line}"
    );
    check_eq!(
        "defense/lignumis",
        armed["equipped"]["armor"],
        json!("wood-armor"),
        "and the armor"
    );

    // The kit speaks of what this world has.
    server
        .mod_lua("local r=storage.engineers[0] r.defense.kit_on=true r.defense.kit_next=0 for _,u in pairs(r.entity.surface.find_entities_filtered{force='enemy'}) do u.destroy() end rcon.print(1)")
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    let status = tool(feed, "defense", json!({})).await?;
    let kit = &status["kit"];
    println!("lignumis kit: {kit}");
    let text = kit.to_string();
    check!(
        "defense/lignumis",
        text.contains("basic-gun-turret") && !text.contains("lightning rod"),
        "the kit names the Lignumis turret and no lightning rods: {text}"
    );
    server
        .mod_lua("storage.engineers[0].defense.kit_on=false rcon.print(1)")
        .await?;
    Ok(())
}

/// Lignumis' own nests (`lignumis-spawner-small`, read by type) cleared with the Lignumis turret and darts.
pub(super) async fn lignumis_nest(server: &Server, feed: &mut Feed) -> R<()> {
    let at = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface r.job=nil for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             for _,t in pairs(s.find_entities_filtered{force=e.force,type={'ammo-turret','wall','gate','container'}}) do t.destroy() end \
             local x,y=math.floor(e.position.x)+60.5,math.floor(e.position.y)+0.5 s.request_to_generate_chunks({x-30,y},4) s.force_generate_chunk_requests() \
             for _,o in pairs(s.find_entities_filtered{area={{x-90,y-35},{x+25,y+35}}}) do if o.type~='character' then o.destroy() end end \
             local tiles={} for i=math.floor(x)-90,math.floor(x)+25 do for j=math.floor(y)-35,math.floor(y)+35 do tiles[#tiles+1]={name='grass-1',position={i,j}} end end s.set_tiles(tiles) \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.health=e.max_health \
             for _,i in ipairs({{'pistol',1},{'wood-darts-magazine',100},{'basic-gun-turret',12},{'wood-armor',1}}) do e.insert{name=i[1],count=i[2]} end \
             e.insert{name='wood-darts-magazine',count=200} storage.nest={} for _,dy in ipairs({-5,5}) do storage.nest[#storage.nest+1]=s.create_entity{name='lignumis-spawner-small',position={x,y+dy},force='enemy'} end \
             rcon.print(x..' '..y)",
        )
        .await?;
    let mut parts = at.split_whitespace();
    let (x, y) = (
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(feed, "clear", json!({"x": x, "y": y})).await?;
    println!("lignumis clear: {started}");
    feed.until(server, "the Lignumis clear job", 400.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let r = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("lignumis clear done: {r}");
    let left = num_mod(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/lignumis",
        left == 0.0 && r["methods"]["turrets"] == json!(true),
        "the native nests are cleared: {r}"
    );
    Ok(())
}

/// A Gleba nest (`gleba-spawner-small`: wrigglers, strafers and stompers) cleared by turret creep.
pub(super) async fn gleba_nest(server: &Server) -> R<()> {
    let world = planets::start_planet(server, "gleba", Some("defense-gleba")).await?;
    let mut feed = Feed::new(world.game);
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface local f=e.force f.research_all_technologies() r.job=nil \
             local x,y=math.floor(e.position.x)+60.5,math.floor(e.position.y)+0.5 s.request_to_generate_chunks({x-30,y},4) s.force_generate_chunk_requests() \
             for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             for _,o in pairs(s.find_entities_filtered{area={{x-90,y-35},{x+25,y+35}}}) do if o.type~='character' then o.destroy() end end \
             local tiles={} for i=math.floor(x)-90,math.floor(x)+25 do for j=math.floor(y)-35,math.floor(y)+35 do tiles[#tiles+1]={name='grass-1',position={i,j}} end end s.set_tiles(tiles) \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} \
             for _,i in ipairs({{'submachine-gun',1},{'gun-turret',12},{'uranium-rounds-magazine',200},{'piercing-rounds-magazine',100}}) do e.insert{name=i[1],count=i[2]} end \
             storage.nest={s.create_entity{name='gleba-spawner-small',position={x,y},force='enemy'}} rcon.print(x..' '..y)",
        )
        .await?;
    let mut parts = at.split_whitespace();
    let (x, y) = (
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(&feed, "clear", json!({"x": x, "y": y})).await?;
    println!("gleba clear: {started}");
    feed.until(server, "the Gleba clear job", 400.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let r = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("gleba clear done: {r}");
    let left = num_mod(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/gleba",
        left == 0.0 && r["methods"]["turrets"] == json!(true),
        "the Gleba nest is cleared: {r}"
    );
    Ok(())
}

/// A grid generator that burns something (Lignumis' portable generator): fitted only when fuel is at hand, and kept fuelled.
pub(super) async fn lignumis_burner(server: &Server, feed: &mut Feed) -> R<()> {
    const SET: &str = "local r=storage.engineers[0] local e=r.entity r.job=nil e.clear_items_inside() \
        local gen,gitem for n,p in pairs(prototypes.equipment) do if p.burner_prototype and p.type=='generator-equipment' and (not gen or n<gen) then gen=n end end \
        for n,it in pairs(prototypes.item) do if it.place_as_equipment_result and it.place_as_equipment_result.name==gen then gitem=n end end \
        local armor for n,it in pairs(prototypes.item) do if it.type=='armor' and it.equipment_grid and (not armor or n<armor) then armor=n end end \
        e.insert{name=armor} e.insert{name=gitem,count=2} e.insert{name='submachine-gun'} e.insert{name='firearm-magazine',count=10} ";
    let none = server
        .mod_lua(&format!(
            "{SET} rcon.print(tostring(gen)..' '..tostring(armor))"
        ))
        .await?;
    println!("lignumis burner: {none}");
    let arm = tool(feed, "defense", json!({"action": "arm"})).await?;
    let has = |r: &Value| {
        r[0]["grid"]["equipment"]
            .to_string()
            .contains("portable-generator")
    };
    check!(
        "defense/lignumis",
        !has(&arm["grids"]),
        "no fuel: the generator that burns it is not fitted: {arm}"
    );
    let fueled = server
        .mod_lua(&format!(
            "{SET} local fuel for n,it in pairs(prototypes.item) do local ok,cs=pcall(function() return it.fuel_categories end) local burns=false for k,v in pairs(ok and cs or {{}}) do burns=burns or prototypes.equipment[gen].burner_prototype.fuel_categories[type(k)=='string' and k or v] end if burns and it.fuel_value>0 and (not fuel or n<fuel) then fuel=n end end e.insert{{name=fuel,count=40}} rcon.print(fuel)"
        ))
        .await?;
    println!("lignumis fuel: {fueled}");
    let arm = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("lignumis burner arm: {}", arm["grids"]);
    let fuelled = num_mod(
        server,
        "local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_armor)[1].grid local n=0 if g then for _,q in ipairs(g.equipment) do if q.burner and not q.burner.inventory.is_empty() then n=n+1 end end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/lignumis",
        has(&arm["grids"]) && fuelled >= 1.0,
        "with fuel it is fitted and fuelled: {arm} ({fuelled})"
    );
    Ok(())
}
