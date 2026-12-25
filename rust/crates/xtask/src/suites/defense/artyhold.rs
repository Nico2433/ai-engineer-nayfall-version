use super::*;

/// 0.2.80: a gun that shells nests is held (from the owner's live report, `CASE=artyhold`): turrets go up round it
/// before the first shot (sized by the units the nests can send, with what the pack has), it doesn't stand beside the owner's chest when a
/// free spot on the enemies' side does as well, too little to hold it refuses (force overrides), fortify urgent against many attackers
/// uses what is at hand and not four, a clear isn't started into an attack on the base, and a destroyed role chest is told at once.
pub(super) async fn artyhold(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-artyhold"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(400, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // A clean stage: the engineer at the base with `items`, the owner's chest beside it, no enemy, no turret, no gun.
    let stage = |items: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.chest=s.create_entity{{name='steel-chest',position={{6.5,6.5}},force='player'}} rcon.print(1)"
        )
    };
    const NESTS: &str = "storage.nest={} for _,p in ipairs({{300,0},{306,8},{296,-8},{304,-14}}) do storage.nest[#storage.nest+1]=game.surfaces[1].create_entity{name='biter-spawner',position=p,force='enemy'} end rcon.print(#storage.nest)";
    let held = "{'artillery-turret',1},{'artillery-shell',60},{'gun-turret',14},{'firearm-magazine',400},{'submachine-gun',1}";

    // 1. Held: turrets round the gun before it fires, the gun not beside the owner's chest, the hold told in the result.
    server.lua(&stage(held)).await?;
    server.lua(NESTS).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0}),
        )
        .await?;
    println!("artyhold started: {} {}", started.result, started.error);
    check!(
        "defense/artyhold",
        started.ok && started.result["hold"].is_string(),
        "the plan says the gun will be held: {} {}",
        started.result,
        started.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the held volley", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let ended = feed
        .of("job_done")
        .last()
        .map(|e| e["data"].clone())
        .unwrap_or_default();
    println!("artyhold ended: {ended}");
    check!(
        "defense/artyhold",
        ended["result"]["held"]["turrets_loaded"]
            .as_i64()
            .unwrap_or(0)
            >= 3
            && ended["result"]["hold"].is_object(),
        "turrets stood loaded round the gun before it fired, and the hold is reported: {ended}"
    );
    let near = num(
        server,
        "local s=game.surfaces[1] local g=s.find_entities_filtered{type='artillery-turret'}[1] if not g then rcon.print(-1) return end \
         local n=0 for _,t in ipairs(s.find_entities_filtered{type='ammo-turret',position=g.position,radius=25}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/artyhold",
        near >= 3.0,
        "loaded turrets within 25 tiles of the gun: {near}"
    );
    let apart = num(
        server,
        "local s=game.surfaces[1] local g=s.find_entities_filtered{type='artillery-turret'}[1] local c=storage.chest if not (g and c and c.valid) then rcon.print(-1) return end \
         rcon.print(math.sqrt((g.position.x-c.position.x)^2+(g.position.y-c.position.y)^2))",
    )
    .await?;
    check!(
        "defense/artyhold",
        apart >= 25.0,
        "the gun doesn't stand beside the owner's chest when the enemies' side has a free spot: {apart:.0} tiles from it"
    );

    // 2. Too little to hold it (no turret in the pack): refused, nothing placed; force fires anyway.
    server
        .lua(&stage(
            "{'artillery-turret',1},{'artillery-shell',60},{'submachine-gun',1}",
        ))
        .await?;
    server.lua(NESTS).await?;
    let refused = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0}),
        )
        .await?;
    println!("artyhold refused: {}", refused.error);
    let placed = num(
        server,
        "rcon.print(#game.surfaces[1].find_entities_filtered{type='artillery-turret'})",
    )
    .await?;
    check!(
        "defense/artyhold",
        !refused.ok && refused.error.contains("couldn't hold") && placed == 0.0,
        "without turrets to hold it with the gun is not even placed: {} ({placed} placed)",
        refused.error
    );
    let forced = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0, "force": true}),
        )
        .await?;
    check!(
        "defense/artyhold",
        forced.ok,
        "force fires anyway: {}",
        forced.error
    );
    feed.game.tool("stop", json!({})).await?;

    // 3. fortify urgent against a known crowd: as many as are at hand and worth it, not the default four.
    server
        .lua(&stage(
            "{'gun-turret',12},{'firearm-magazine',500},{'submachine-gun',1}",
        ))
        .await?;
    server
        .lua("local s=game.surfaces[1] for i=1,150 do local u=s.create_entity{name='small-biter',position={40+(i%10)*2,-20+math.floor(i/10)*2},force='enemy'} u.disabled_by_script=true end rcon.print(1)")
        .await?;
    let urgent = feed
        .game
        .tool("fortify", json!({"x": 0, "y": 0, "urgent": true}))
        .await?;
    let spots = urgent.result["turrets"]["spots"]
        .as_array()
        .map_or(0, |a| a.len());
    println!(
        "artyhold urgent: {spots} spots, ammo each {}",
        urgent.result["turrets"]["ammo_each"]
    );
    check!(
        "defense/artyhold",
        urgent.ok && spots >= 8,
        "150 enemies near: {spots} turrets planned of the 12 held (not three): {} {}",
        urgent.result,
        urgent.error
    );
    feed.game.tool("stop", json!({})).await?;

    // 4. A clear is not started away from an attack on something of ours; at the attackers it is always allowed; force goes anyway.
    server
        .lua(&stage("{'submachine-gun',1},{'firearm-magazine',100}"))
        .await?;
    server.lua(NESTS).await?;
    modl(
        server,
        "local r=storage.engineers[0] r.defense=r.defense or {} r.defense.last={position={x=5,y=5},tick=game.tick,attackers=40,what='gun-turret'} rcon.print(1)",
    )
    .await?;
    let away = feed.game.tool("clear", json!({"x": 300, "y": 0})).await?;
    check!(
        "defense/artyhold",
        !away.ok && away.error.contains("under attack") && away.error.contains("force"),
        "a clear leading away from the attacked base is refused with what and where: {}",
        away.error
    );
    let at = feed
        .game
        .tool("clear", json!({"x": 10, "y": 0, "radius": 20}))
        .await?;
    check!(
        "defense/artyhold",
        !at.error.contains("under attack"),
        "a clear at the attack itself is not refused for it: {}",
        at.error
    );
    let forced = feed
        .game
        .tool("clear", json!({"x": 300, "y": 0, "force": true}))
        .await?;
    check!(
        "defense/artyhold",
        !forced.error.contains("under attack"),
        "force skips that refusal: {}",
        forced.error
    );
    feed.game.tool("stop", json!({})).await?;

    // 6. A square of size 8 with chests and land mines on its wall line: every gap bridged, the answer says so, and an independent flood
    // fill from outside finds nothing open (the gate is placed too).
    server
        .lua(&stage("{'gun-turret',12},{'firearm-magazine',400},{'stone-wall',300},{'gate',2},{'submachine-gun',1}"))
        .await?;
    server
        .lua("local s=game.surfaces[1] for _,p in ipairs({{11.5,0.5},{-0.5,11.5},{-11.5,-3.5}}) do s.create_entity{name='steel-chest',position=p,force='player'} end \
              for _,p in ipairs({{11.5,3.5},{11.5,4.5},{-6.5,-11.5},{4.5,11.5}}) do s.create_entity{name='land-mine',position=p,force='player'} end rcon.print(1)")
        .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let sq = feed
        .game
        .tool(
            "fortify",
            json!({"x": 0, "y": 0, "radius": 8, "layout": "square"}),
        )
        .await?;
    println!("artyhold square: {} {}", sq.result["walls"], sq.error);
    check!(
        "defense/artyhold",
        sq.ok
            && sq.result["walls"]["closes"] == json!("all the way round")
            && sq.result["walls"]["bridged"].as_i64().unwrap_or(0) >= 1,
        "chests and land mines in the line are bridged and the wall says it closes: {} {}",
        sq.result["walls"],
        sq.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the square", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let reached = num(
        server,
        "local s=game.surfaces[1] local B={} local function mark(en) local b=en.bounding_box for x=math.floor(b.left_top.x),math.ceil(b.right_bottom.x)-1 do for y=math.floor(b.left_top.y),math.ceil(b.right_bottom.y)-1 do B[x*1000+y]=true end end end \
         for _,en in ipairs(s.find_entities_filtered{area={{-30,-30},{30,30}},force='player',type={'wall','gate','container'}}) do mark(en) end \
         local seen={[-25*1000-25]=true} local q={{-25,-25}} local h=1 while q[h] do local c=q[h] h=h+1 for _,d in ipairs({{1,0},{-1,0},{0,1},{0,-1}}) do local x,y=c[1]+d[1],c[2]+d[2] local k=x*1000+y if x>=-25 and x<=25 and y>=-25 and y<=25 and not seen[k] and not B[k] then seen[k]=true q[#q+1]={x,y} end end end \
         rcon.print(seen[0*1000+0] and 1 or 0)",
    )
    .await?;
    check!(
        "defense/artyhold",
        reached == 0.0,
        "an independent flood fill from outside doesn't reach the middle of the square"
    );

    // 7. Too few walls for the size (explicit size 19, 40 walls): one stretch where the enemies come, not scattered, and it says it doesn't close.
    server
        .lua(&stage(
            "{'gun-turret',12},{'firearm-magazine',400},{'stone-wall',40},{'submachine-gun',1}",
        ))
        .await?;
    server
        .lua("local s=game.surfaces[1] for i=1,6 do local u=s.create_entity{name='medium-biter',position={60+i,3},force='enemy'} u.disabled_by_script=true end rcon.print(1)")
        .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let thin = feed
        .game
        .tool(
            "fortify",
            json!({"x": 0, "y": 0, "radius": 19, "layout": "square"}),
        )
        .await?;
    println!("artyhold thin: {} {}", thin.result["walls"], thin.error);
    check!(
        "defense/artyhold",
        thin.ok
            && thin.result["walls"]["closes"].is_null()
            && thin.result["walls"]["open"].is_array(),
        "a wall that can't close says so and names where: {} {}",
        thin.result["walls"],
        thin.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the thin wall", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let stood = server.lua(
        "local s=game.surfaces[1] local w=s.find_entities_filtered{name='stone-wall',force='player'} table.sort(w,function(a,b) return math.atan2(a.position.y,a.position.x)<math.atan2(b.position.y,b.position.x) end) \
         local n=0 for i=2,#w do local d=math.sqrt((w[i].position.x-w[i-1].position.x)^2+(w[i].position.y-w[i-1].position.y)^2) if d>2.9 then n=n+1 end end rcon.print(n..' '..#w)",
    )
    .await?;
    let stood: Vec<f64> = stood
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    check!(
        "defense/artyhold",
        feed.count("job_failed") == failed
            && stood.len() == 2
            && stood[0] <= 1.0
            && stood[1] >= 30.0,
        "the walls that could be had stand, in one stretch, nothing scattered (breaks, walls of 40: {stood:?})"
    );

    // 8. The owner's case: a base of size 19, 206 units expected (the attack remembered), 12 turrets and plenty of wall: many turrets by
    // coverage (not one per corner), more than one layer, the thickness said, and the turrets found by the reader.
    server
        .lua(&stage(
            "{'gun-turret',12},{'firearm-magazine',600},{'stone-wall',600},{'submachine-gun',1}",
        ))
        .await?;
    modl(
        server,
        "local r=storage.engineers[0] r.defense=r.defense or {} r.defense.worst={attackers=206,tick=game.tick,kinds={['medium-biter']=206}} rcon.print(1)",
    )
    .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let big = feed
        .game
        .tool(
            "fortify",
            json!({"x": 0, "y": 0, "radius": 19, "layout": "square"}),
        )
        .await?;
    println!(
        "artyhold owner's case: turrets {} thickness {} {}",
        big.result["turrets"]["spots"], big.result["thickness"], big.error
    );
    let spots = big.result["turrets"]["spots"]
        .as_array()
        .map_or(0, |a| a.len());
    check!(
        "defense/artyhold",
        big.ok && spots >= 8 && big.result["thickness"]["says"].is_string(),
        "206 expected on a square of 19: {spots} turrets by coverage (not four) and the thickness said: {} {}",
        big.result["thickness"],
        big.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the owner's case", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let ended = feed
        .of("job_done")
        .last()
        .map(|e| e["data"].clone())
        .unwrap_or_default();
    check!(
        "defense/artyhold",
        ended["result"]["turrets_standing"]
            .as_array()
            .map_or(0, |a| a.len())
            >= spots.min(8),
        "the result lists the turrets that stand (a square's corners are further out than its size): {}",
        ended["result"]["turrets_standing"]
    );

    // 9. Only 4 turrets to be had for a wave that calls for more: a smaller shape they can hold, said with the shortage.
    server
        .lua(&stage(
            "{'gun-turret',4},{'firearm-magazine',300},{'stone-wall',300},{'submachine-gun',1}",
        ))
        .await?;
    modl(
        server,
        "local r=storage.engineers[0] r.defense=r.defense or {} r.defense.worst={attackers=206,tick=game.tick,kinds={['medium-biter']=206}} \
         local ok,res=pcall(mod('defense').fortify, r, {x=0,y=0,default_radius=19,layout='square'}) \
         rcon.print(ok and (tostring(res.radius)..'|'..tostring(res.note)) or tostring(res))",
    )
    .await
    .map(|t| println!("artyhold few: {t}"))?;
    let small: f64 = modl(server, "local r=storage.engineers[0] rcon.print(r.defense.fortify and r.defense.fortify.radius or -1)").await?.trim().parse().unwrap_or(-1.0);
    check!(
        "defense/artyhold",
        small > 0.0 && small < 19.0,
        "with 4 turrets the shape shrinks (size {small}) instead of spreading them over 19"
    );
    feed.game.tool("stop", json!({})).await?;

    // 5. A role chest destroyed: told at once, one line with its position.
    server.lua(&stage("{'submachine-gun',1}")).await?;
    modl(
        server,
        "local r=storage.engineers[0] local c=game.surfaces[1].find_entities_filtered{name='steel-chest'}[1] mod('memory').designate(r, c, 'kit') c.die(game.forces.enemy) rcon.print(1)",
    )
    .await?;
    let told = modl(
        server,
        "local n=0 for _,l in ipairs(storage.chat_log and storage.chat_log[0] or {}) do if string.find(tostring(l.text), 'was destroyed at', 1, true) then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/artyhold",
        told.trim().parse::<i64>().unwrap_or(0) >= 1,
        "the owner is told at once that the kit chest was destroyed ({told})"
    );
    Ok(())
}

/// The owner's case as a repeatable scene (`CASE=artyhold VA=scene`, `KITE_REF=<commit>` for the old code, `RUNS` runs): a base with chests,
/// land mines and three loaded turrets; the engineer has an artillery turret, shells, twelve turrets, magazines and walls; it is told to fire
/// at a group of 119 spawners 300 tiles off; 20 s later about 200 attackers come at the base and 5 s after that the model's own answer, a
/// `fortify urgent`, is called. After three game minutes: what was lost of ours, how many attackers died, whether the engineer lived and stayed.
pub(super) async fn scene(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-artyscene"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(400, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let runs = crate::suites::util::env_num("RUNS", 3.0) as u32;
    let wave = crate::suites::util::env_num("WAVE", 200.0) as u32;
    let turrets = crate::suites::util::env_num("TURRETS", 12.0) as u32;
    let label = if crate::case::selector("KITE_REF").is_some() {
        "old"
    } else {
        "new"
    };
    for run in 1..=runs {
        server
            .lua(&format!(
                "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
                 for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 \
                 e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
                 for _,i in ipairs({{{{'artillery-turret',1}},{{'artillery-shell',60}},{{'gun-turret',{turrets}}},{{'firearm-magazine',600}},{{'stone-wall',300}},{{'submachine-gun',1}}}}) do e.insert{{name=i[1],count=i[2]}} end \
                 storage.base={{}} for _,p in ipairs({{{{-4.5,4.5}},{{-8.5,4.5}}}}) do storage.base[#storage.base+1]=s.create_entity{{name='steel-chest',position=p,force='player'}} end \
                 for i=0,5 do s.create_entity{{name='land-mine',position={{12+i*2.5,-9}},force='player'}} end \
                 for _,p in ipairs({{{{14,8}},{{14,-8}},{{-14,0}}}}) do local t=s.create_entity{{name='gun-turret',position=p,force='player'}} t.insert{{name='firearm-magazine',count=10}} end \
                 storage.nest={{}} for i=0,118 do storage.nest[#storage.nest+1]=s.create_entity{{name='biter-spawner',position={{300+(i%12)*9,-50+math.floor(i/12)*9}},force='enemy'}} end \
                 storage.sc={{turret=0,wall=0,chest=0,enemy=0}} \
                 script.on_event(defines.events.on_entity_died,function(ev) local en=ev.entity if not en.valid then return end local a=storage.sc \
                   if en.force.name=='player' then if en.type=='ammo-turret' then a.turret=a.turret+1 elseif en.type=='wall' or en.type=='gate' then a.wall=a.wall+1 elseif en.type=='container' then a.chest=a.chest+1 end \
                   elseif en.force.name=='enemy' and en.type=='unit' then a.enemy=a.enemy+1 end end) rcon.print(1)"
            ))
            .await?;
        modl(
            server,
            "local r=storage.engineers[0] mod('memory').designate(r, storage.base[1], 'kit') rcon.print(1)",
        )
        .await?;
        for (knob, field) in [("TUNE_FRONT", "FRONT"), ("TUNE_LAYERS", "MAX_LAYERS")] {
            if let Some(v) = crate::case::selector(knob) {
                modl(
                    server,
                    &format!("mod('defense_expect').{field}={v} rcon.print(1)"),
                )
                .await?;
            }
        }
        let fired = feed
            .game
            .tool(
                "defense",
                json!({"action": "artillery", "mode": "fire", "x": 340, "y": -20}),
            )
            .await?;
        println!("scene {label} {run}: fire ok {} {}", fired.ok, fired.error);
        server.lua("game.speed=5 rcon.print(1)").await?;
        // 20 s of game time at speed 5: 4 s of wall clock.
        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        server
            .lua(&format!(
                "local s=game.surfaces[1] storage.wave={{}} for i=1,{wave} do local u=s.create_entity{{name=(i%3==0) and 'medium-biter' or 'small-biter',position={{140+(i%10)*2,-60+math.floor(i/10)*2}},force='enemy'}} \
                 storage.wave[#storage.wave+1]=u u.commandable.set_command{{type=defines.command.attack_area,destination={{0,0}},radius=40,distraction=defines.distraction.by_enemy}} end rcon.print(#storage.wave)"
            ))
            .await?;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let urgent = feed
            .game
            .tool("fortify", json!({"x": 0, "y": 0, "urgent": true}))
            .await;
        println!(
            "scene {label} {run}: urgent {} {}",
            urgent
                .as_ref()
                .map(|u| u.result["turrets"]["spots"]
                    .as_array()
                    .map_or(0, |a| a.len())
                    .to_string())
                .unwrap_or_else(|e| e.to_string()),
            urgent
                .as_ref()
                .map(|u| u.result["thickness"]["says"].to_string())
                .unwrap_or_default()
        );
        // Three game minutes: 36 s of wall clock.
        tokio::time::sleep(std::time::Duration::from_secs(36)).await;
        server.lua("game.speed=1 rcon.print(1)").await?;
        let m = server
            .lua(
                &"local s=game.surfaces[1] local a=storage.sc local e=s.find_entities_filtered{type='character'}[1] local g=s.find_entities_filtered{type='artillery-turret'}[1] \
                 local alive=0 for _,u in ipairs(storage.wave or {}) do if u.valid then alive=alive+1 end end \
                 local t=#s.find_entities_filtered{type='ammo-turret',force='player'} local w=#s.find_entities_filtered{type={'wall','gate'},force='player'} \
                 rcon.print(string.format('turrets lost %d (stand %d), walls lost %d (stand %d), chests lost %d, attackers killed %d of {wave} (%d alive), engineer %s, gun %s',a.turret,t,a.wall,w,a.chest,{wave}-alive,alive, \
                 e and (e.health>0 and 'alive' or 'dead') or 'dead', g and 'stands' or 'gone'))"
                .replace("{wave}", &wave.to_string()),
            )
            .await?;
        println!("scene| {label} | {run} | {m}");
        feed.game.tool("stop", json!({})).await?;
        server
            .lua("script.on_event(defines.events.on_entity_died,nil) rcon.print(1)")
            .await?;
    }
    Ok(())
}

/// What the engine does with several flares and several guns (`CASE=artyhold VA=probe`), measured and printed: the flare prototype's fields, which
/// guns fire when four flares go on four nests at once, when one flare goes on one nest, and what removing a flare does.
pub(super) async fn probe(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(500, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    let proto = server
        .lua("local p=prototypes.entity['artillery-flare'] local o={} for _,k in ipairs{'shots_per_flare','early_death_ticks','life_time','map_color'} do local ok,v=pcall(function() return p[k] end) o[#o+1]=k..'='..tostring(ok and v or 'n/a') end rcon.print(table.concat(o,' '))")
        .await?;
    println!("probe flare prototype: {proto}");
    let stage = "local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{force='player'}) do x.destroy() end \
        storage.guns={} for i=1,4 do local g=s.create_entity{name='artillery-turret',position={-20+i*8,0},force='player'} g.insert{name='artillery-shell',count=10} g.artillery_auto_targeting=false storage.guns[#storage.guns+1]=g end \
        storage.nests={} for i=1,4 do local n=s.create_entity{name='biter-spawner',position={300+i*30,(i-2)*30},force='enemy'} n.destructible=false storage.nests[#storage.nests+1]=n end rcon.print(1)";
    let used = "local o={} for i,g in ipairs(storage.guns) do o[#o+1]=(10-g.get_inventory(defines.inventory.turret_ammo).get_item_count()) end rcon.print(table.concat(o,','))";
    // Four flares at once, four guns.
    server.lua(stage).await?;
    server.lua("local s=game.surfaces[1] for _,n in ipairs(storage.nests) do s.create_entity{name='artillery-flare',position=n.position,force='player',movement={0,0},height=0,vertical_speed=0,frame_speed=1} end rcon.print(1)").await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    for secs in [10u64, 20, 30] {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        println!(
            "probe 4 flares / 4 guns, after about {secs} s of game time: shells used per gun {}",
            server.lua(used).await?
        );
    }
    // One flare, four guns.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server.lua(stage).await?;
    server.lua("local s=game.surfaces[1] s.create_entity{name='artillery-flare',position=storage.nests[1].position,force='player',movement={0,0},height=0,vertical_speed=0,frame_speed=1} rcon.print(1)").await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    for secs in [10u64, 20, 30] {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        println!(
            "probe 1 flare / 4 guns, after about {secs} s: shells used per gun {}",
            server.lua(used).await?
        );
    }
    // Four flares, one gun out of reach.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server.lua(stage).await?;
    server.lua("storage.guns[4].teleport({-2000,0}) local s=game.surfaces[1] for _,n in ipairs(storage.nests) do s.create_entity{name='artillery-flare',position=n.position,force='player',movement={0,0},height=0,vertical_speed=0,frame_speed=1} end rcon.print(1)").await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    for secs in [10u64, 20, 30] {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        println!(
            "probe 4 flares / 3 guns in reach + 1 out, after about {secs} s: shells used per gun {}",
            server.lua(used).await?
        );
    }
    println!(
        "probe flares left on the map after that: {}",
        server
            .lua("rcon.print(#game.surfaces[1].find_entities_filtered{name='artillery-flare'})")
            .await?
    );
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(())
}

/// The volley against a big group (`CASE=artyhold VA=volley`, `GUNS`, `SHELLS` each, `NESTS`, `KITE_REF` for the old code): guns at the base, half
/// of them in auto mode, a player's own flare out of their reach, nests 450 tiles off; asked for as artillery fire and as a `clear` of the nests. Every
/// gun fires at the group, nothing is left of it, the player's flare and each gun's mode are as they were. Then a fire at an empty spot.
pub(super) async fn volley(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-volley"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(500, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.forces.player.chart(game.surfaces[1],{{-200,-200},{600,250}}) rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let env = |name: &str, default: f64| crate::suites::util::env_num(name, default) as u32;
    let (guns, shells, nests) = (env("GUNS", 34.0), env("SHELLS", 10.0), env("NESTS", 119.0));
    let old = crate::case::selector("KITE_REF").is_some();
    for (way, name, args) in [
        (
            "fire",
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 425, "y": -40, "hold": false, "force": true}),
        ),
        (
            "clear",
            "clear",
            json!({"x": 425, "y": 0, "radius": 100, "force": true}),
        ),
    ] {
        server
            .lua(&format!(
                "local s=game.surfaces[1] local e={E} e.teleport({{0,0}}) e.clear_items_inside() e.insert{{name='submachine-gun',count=1}} \
                 for _,o in ipairs(s.find_entities_filtered{{name={{'artillery-turret','artillery-flare'}}}}) do o.destroy() end \
                 for _,o in ipairs(s.find_entities_filtered{{force='enemy'}}) do o.destroy() end \
                 storage.guns={{}} for i=0,{guns}-1 do local g=s.create_entity{{name='artillery-turret',position={{-30+(i%8)*4,-30+math.floor(i/8)*4}},force='player'}} \
                   g.insert{{name='artillery-shell',count={shells}}} g.artillery_auto_targeting=(i%2==0) storage.guns[#storage.guns+1]=g end \
                 storage.nests={{}} for i=0,{nests}-1 do storage.nests[#storage.nests+1]=s.create_entity{{name=(i%6==0) and 'medium-worm-turret' or 'biter-spawner',position={{380+(i%12)*8,-40+math.floor(i/12)*8}},force='enemy'}} end \
                 s.request_to_generate_chunks({{-800,0}},1) s.force_generate_chunk_requests() s.create_entity{{name='artillery-flare',position={{-800,0}},force='player',movement={{0,0}},height=0,vertical_speed=0,frame_speed=1}} rcon.print(1)"
            ))
            .await?;
        let t0 = num(server, "rcon.print(game.tick)").await?;
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let r = feed.game.tool(name, args).await?;
        println!("volley {way}: start ok {} {} {}", r.ok, r.error, r.result);
        server.lua("game.speed=10 rcon.print(1)").await?;
        let waited = feed
            .until(server, "the volley", 300.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await;
        server.lua("game.speed=1 rcon.print(1)").await?;
        let t1 = num(server, "rcon.print(game.tick)").await?;
        // (The guns are in the level's storage, not the mod's.)
        let m = server.lua(
            &"local s=game.surfaces[1] local used,auto,left=0,0,0 for _,n in ipairs(storage.nests) do if n.valid then left=left+1 end end \
              for i,g in ipairs(storage.guns) do used=used+(%S-g.get_inventory(defines.inventory.turret_ammo).get_item_count()) if g.artillery_auto_targeting==(i%2==1) then auto=auto+1 end end \
              rcon.print(helpers.table_to_json({left=left,flares=#s.find_entities_filtered{name='artillery-flare'},modes_kept=auto,shells=used}))"
                .replace("%S", &shells.to_string()),
        )
        .await?;
        let m: Value = serde_json::from_str(&m).map_err(|e| format!("{e}: {m}"))?;
        let result = feed
            .of("job_done")
            .last()
            .map(|e| e["data"]["result"].to_string());
        println!(
            "volley| {way} | guns {guns} | shells each {shells} | ticks {} | {m} | {result:?}",
            t1 - t0
        );
        if old {
            continue;
        }
        waited?;
        check!(
            "defense/volley",
            m["left"] == 0 && m["flares"] == 1 && m["modes_kept"] == guns,
            "{way}: the whole group is gone, the player's own flare stays and every gun's mode is as it was: {m} {result:?}"
        );
        check!(
            "defense/volley",
            t1 - t0 < 12000.0 && m["shells"].as_f64().unwrap_or(1e9) <= f64::from(nests) * 2.0,
            "{way}: all the guns at once and few shells wasted: {} ticks, {m}",
            t1 - t0
        );
    }
    if old {
        return Ok(());
    }
    // An empty, charted spot is refused from the tool.
    server
        .lua(&format!("local f={E}.force f.chart(game.surfaces[1],{{{{100,80}},{{140,120}}}}) rcon.print(f.name)"))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let empty = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 60, "y": 60, "hold": false}),
        )
        .await?;
    check!(
        "defense/volley",
        !empty.ok && empty.error.contains("no nest or worm stands"),
        "a charted empty spot is refused, saying where the nearest stands: {} {}",
        empty.error,
        empty.result
    );
    Ok(())
}

/// The cost of the one tick in which `fortify` plans a ring of radius 40 with 3 layers on cluttered ground (`CASE=artyhold VA=cost`): a
/// LuaProfiler round the call, written to the log ("COSTMS ...").
pub(super) async fn cost(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-cost"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .mod_lua(&format!(
            "local s=game.surfaces[1] local e={E} e.teleport({{0,0}}) e.clear_items_inside() \
             for _,i in ipairs({{{{'gun-turret',40}},{{'firearm-magazine',800}},{{'stone-wall',900}},{{'submachine-gun',1}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             for i=1,400 do local a=i*2.399 local r=8+(i%33) s.create_entity{{name=(i%3==0) and 'rock-big' or 'tree-01',position={{math.cos(a)*r*1.3,math.sin(a)*r*1.3}}}} end \
             for i=1,24 do s.create_entity{{name='steel-chest',position={{math.cos(i)*(30+i%9)+0.5,math.sin(i)*(30+i%9)+0.5}},force='player'}} end \
             for i=1,30 do s.create_entity{{name='land-mine',position={{math.cos(i*0.7)*(40+i%5)+0.5,math.sin(i*0.7)*(40+i%5)+0.5}},force='player'}} end \
             local r=storage.engineers[0] r.defense=r.defense or {{}} r.defense.worst={{attackers=300,tick=game.tick,kinds={{['medium-biter']=300}}}} rcon.print(1)"
        ))
        .await?;
    let base = std::time::Instant::now();
    for _ in 0..5 {
        server.lua("rcon.print(1)").await?;
    }
    let base_ms = base.elapsed().as_secs_f64() * 200.0;
    let started = std::time::Instant::now();
    println!(
        "cost: {}",
        modl(
            server,
            "local r=storage.engineers[0] local p=helpers.create_profiler() local ok,res=pcall(mod('defense').fortify, r, {x=0,y=0,radius=40,layers=3,layout='ring',walls=true}) p.stop() \
             rcon.print(tostring(ok)..' '..(ok and serpent.line(res.walls or {}):sub(1,200) or tostring(res)))"
        )
        .await?
    );
    println!(
        "COSTMS the call takes {:.1} ms, an empty rcon call {base_ms:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    let head = "local W=mod('defense_walls') local L=mod('defense_layout') local sh=L.shape('ring',{x=0,y=0},0,40) local ctx={surface=game.surfaces[1],force=game.forces.player,wall='stone-wall',unit=prototypes.entity['medium-biter']} ";
    for (name, code) in [
        ("walls.plan x1", "W.plan(ctx,sh,43,3,nil)"),
        ("walls.plan x3", "for i=1,3 do W.plan(ctx,sh,43,3,nil) end"),
        ("leaks x1", "W.leaks(ctx,sh,43,3,{},nil)"),
        ("empty", "local x=1"),
    ] {
        let at = std::time::Instant::now();
        let r = modl(server, &format!("{head}{code} rcon.print(1)")).await?;
        println!(
            "COSTMS {name}: {:.1} ms ({})",
            at.elapsed().as_secs_f64() * 1000.0,
            r.trim()
        );
    }
    Ok(())
}
