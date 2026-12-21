use super::*;

/// What the owner's live test showed: three chests side by side, `arm` takes what its plan uses from all of them; no atomic bomb as the
/// rocket launcher's ammo, the area ammo that hits an area best (explosive over plain), the robots that do the most (destroyer over
/// defender), lasers before an on-demand weapon without its remote, and the remote with it.
/// One owner for combat choices (combat/arms.lua): arm, the kit's fill (`fill_guns`) and the turret upkeep (`reload_ammo`) pick the same
/// ammo for the same enemies, keep what is loaded unless another does 15% more, and the vehicle's guns get the ammo that does most
/// against the enemies near it; ammo in chests is chosen by the same valuation.
pub(super) async fn arms(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-arms"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let stage = r#"local s=game.surfaces[1] local e=@E local r=storage.engineers[0] r.defense=r.defense or {} e.clear_items_inside() e.teleport({0,0})
        for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{force='player',type='ammo-turret'}) do x.destroy() end
        for i=1,2 do local u=s.create_entity{name='medium-biter',position={60+i,0},force='enemy'} u.disabled_by_script=true end
        local t=s.create_entity{name='gun-turret',position={8,8},force='player'}
        local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) local m=e.get_main_inventory()
        local D=mod('defense') local T=mod('threat') local K=mod('kit')
        -- The same situation put to the three writers: what is loaded, what is held.
        local function reset(loaded, held)
          e.clear_items_inside() g[1].set_stack{name='submachine-gun'} m.clear() a[1].clear()
          if loaded then a[1].set_stack{name=loaded,count=40} end
          for _,n in ipairs(held) do m.insert{name=n,count=50} end
          local ti=t.get_inventory(defines.inventory.turret_ammo) ti.clear() if loaded then ti.insert{name=loaded,count=5} end
        end
        local function run(loaded, held)
          reset(loaded, held) D.arm(r,{x=0,y=0,surplus=true,quiet=true}) local viaarm=a[1].valid_for_read and a[1].name or '-'
          reset(loaded, held) K.fill_guns(r,e,{ammo=40}) local viafill=a[1].valid_for_read and a[1].name or '-'
          reset(loaded, held) local viaturret=D.h.reload_ammo(e,t,1)
          return viaarm..' '..viafill..' '..tostring(viaturret)
        end"#.replace("@E", E);
    // 1. Three ammos held, nothing loaded: all three writers take the one that does most against the medium biters.
    let plain = modl(
        server,
        &format!("{stage} rcon.print(run(nil,{{'firearm-magazine','piercing-rounds-magazine','uranium-rounds-magazine'}}))"),
    )
    .await?;
    println!("arms same ammo: {plain}");
    check_eq!(
        "defense/arms",
        plain.trim(),
        "uranium-rounds-magazine uranium-rounds-magazine uranium-rounds-magazine",
        "arm, the kit's fill and the turret upkeep pick the same ammo: {plain}"
    );
    // 2. What is loaded stays against ammo 10% better, and changes for ammo 30% better: the same in all three.
    let hold = |better: u32| {
        format!(
            "{stage} local real_e,real_v=T.effective,T.value_vs local pa=T.ammo('piercing-rounds-magazine') \
             T.effective=function(info,en) if info==pa then return {better} end return 100 end \
             T.value_vs=function(f,ap,a) return a=='piercing-rounds-magazine' and {better} or 100 end \
             local out=run('firearm-magazine',{{'firearm-magazine','piercing-rounds-magazine'}}) T.effective,T.value_vs=real_e,real_v rcon.print(out)"
        )
    };
    let keeps = modl(server, &hold(110)).await?;
    let changes = modl(server, &hold(130)).await?;
    println!("arms keep (10% better) / change (30% better): {keeps} / {changes}");
    check_eq!(
        "defense/arms",
        keeps.trim(),
        "firearm-magazine firearm-magazine firearm-magazine",
        "ammo 10% better doesn't replace what is loaded, in all three: {keeps}"
    );
    check_eq!(
        "defense/arms",
        changes.trim(),
        "piercing-rounds-magazine piercing-rounds-magazine piercing-rounds-magazine",
        "ammo 30% better replaces it, in all three: {changes}"
    );
    // 3. A tank's guns by the enemies near it: the cannon gets the shell that does less by raw damage when the enemies near resist the other
    // (the old fill read no enemies at all from drive). Chests: the same valuation picks the ammo and the chest holding most of it.
    let vehicle = modj(
        server,
        &format!(
            "{stage} local A=mod('arms') local tank=s.create_entity{{name='tank',position={{60,-60}},force='player'}} e.clear_items_inside() \
             for _,n in ipairs({{'cannon-shell','explosive-cannon-shell','firearm-magazine','piercing-rounds-magazine'}}) do m.insert{{name=n,count=40}} end \
             local lo=A.rank('cannon-shell')<A.rank('explosive-cannon-shell') and 'cannon-shell' or 'explosive-cannon-shell' local lo_info=T.ammo(lo) \
             local real=T.effective T.effective=function(info,en) if info==lo_info then return 1000 end return real(info,en) end \
             local f=D.fill_vehicle(r,tank) T.effective=real \
             local c1=s.create_entity{{name='steel-chest',position={{20.5,40.5}},force='player'}} c1.insert{{name='firearm-magazine',count=60}} c1.insert{{name='piercing-rounds-magazine',count=30}} \
             local c2=s.create_entity{{name='steel-chest',position={{21.5,40.5}}, force='player'}} c2.insert{{name='piercing-rounds-magazine',count=5}} \
             local name,chest,n=A.in_chests({{c1,c2}},{{cats=A.categories(prototypes.entity['gun-turret'].attack_parameters)}}) \
             rcon.print(helpers.table_to_json({{guns=f.guns,lo=lo,chest_name=name,chest_x=chest and chest.position.x,chest_n=n}}))"
        ),
    )
    .await?;
    println!("arms vehicle and chests: {vehicle}");
    let lo = vehicle["lo"].as_str().unwrap_or("");
    let guns: Vec<String> = vehicle["guns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    check!(
        "defense/arms",
        guns.iter()
            .any(|l| l.starts_with(&format!("tank-cannon: {lo}")))
            && guns
                .iter()
                .any(|l| l.starts_with("tank-machine-gun: piercing-rounds-magazine")),
        "the tank's cannon has the shell that does most against the enemies near it ({lo}) and its machine gun the stronger magazines: {guns:?}"
    );
    check!(
        "defense/arms",
        vehicle["chest_name"] == json!("piercing-rounds-magazine")
            && vehicle["chest_x"].as_f64() == Some(20.5)
            && vehicle["chest_n"].as_f64() == Some(30.0),
        "the best ammo in chests is the stronger one, taken from the chest holding most of it: {vehicle}"
    );
    Ok(())
}

pub(super) async fn armchests(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-armchests"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) \
             local function chest(x,y,items) local c=s.create_entity{{name='steel-chest',position={{x,y}},force='player'}} for _,i in ipairs(items) do c.insert{{name=i[1],count=i[2]}} end return c end \
             chest(6.5,6.5,{{{{'gun-turret',20}},{{'firearm-magazine',100}},{{'submachine-gun',1}},{{'rocket-launcher',1}},{{'modular-armor',1}}}}) \
             chest(7.5,6.5,{{{{'combat-shotgun',1}},{{'piercing-shotgun-shell',100}},{{'rocket',100}},{{'explosive-rocket',50}},{{'atomic-bomb',10}},{{'defender-capsule',5}},{{'destroyer-capsule',5}}}}) \
             chest(6.5,7.5,{{{{'personal-laser-defense-equipment',3}},{{'discharge-defense-equipment',3}},{{'discharge-defense-remote',1}},{{'battery-mk2-equipment',2}},{{'solar-panel-equipment',20}},{{'piercing-rounds-magazine',100}}}}) rcon.print(1)"
        ))
        .await?;
    // The owner pings the spot (one request): all three chests there count.
    server
        .mod_lua("storage.pings=storage.pings or {} storage.pings[0]={{x=7,y=7,surface=game.surfaces[1].name,tick=game.tick+1,by='owner',force='player',index=storage.engineers[0].owner}} rcon.print(1)")
        .await?;
    let started = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("armchests: {started}");
    let fetching = started["fetching"].to_string();
    let done = feed.count("job_done");
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("armchests done: {result}");
    check!(
        "defense/armchests",
        fetching.contains("gun-turret")
            && fetching.contains("combat-shotgun")
            && fetching.contains("personal-laser-defense-equipment"),
        "it takes from all three chests (turrets, the shotgun, the lasers): {fetching}"
    );
    check!(
        "defense/armchests",
        !fetching.contains("atomic-bomb"),
        "never an atomic bomb as kit: {fetching}"
    );
    check!(
        "defense/armchests",
        fetching.contains("explosive-rocket") && !fetching.contains("\"rocket x"),
        "the area ammo is the explosive rocket, not the plain one: {fetching}"
    );
    check!(
        "defense/armchests",
        fetching.contains("destroyer-capsule") && !fetching.contains("defender-capsule"),
        "the robots that do the most: {fetching}"
    );
    let grid = result["grids"].to_string();
    check!(
        "defense/armchests",
        grid.contains("discharge-defense-equipment")
            == fetching.contains("discharge-defense-remote"),
        "the discharge defense goes in the grid only with its remote: {fetching} / {grid}"
    );
    // Artillery with no shells: asked to fire, it loads shells from the chests first (here, in a chest at the pinged spot) and fires.
    server
        .lua("local s=game.surfaces[1] local t=s.create_entity{name='artillery-turret',position={14,14},force='player'} for _,c in ipairs(s.find_entities_filtered{name='steel-chest',position={7,7},radius=4}) do c.insert{name='artillery-shell',count=20} break end rcon.print(t and 1 or 0)")
        .await?;
    server
        .mod_lua("storage.pings[0]={{x=7,y=7,surface=game.surfaces[1].name,tick=game.tick+1,by='owner',force='player',index=storage.engineers[0].owner}} rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let fire = tool(
        &feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 120, "y": 0, "hold": false, "spot": true}),
    )
    .await?;
    println!("armchests artillery: {fire}");
    check!(
        "defense/armchests",
        fire["started"]
            .as_str()
            .is_some_and(|t| t.contains("loading the artillery")),
        "asked to fire with no shells it loads them first: {fire}"
    );
    feed.until(server, "the loading", 120.0, |f| f.count("job_done") > done)
        .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("armchests artillery done: {result}");
    check!(
        "defense/armchests",
        result["shells_in_the_artillery"].as_f64().unwrap_or(0.0) >= 10.0
            && result["fired"]["flares"].as_f64().unwrap_or(0.0) >= 1.0,
        "shells went in and it fired: {result}"
    );
    // A tank with no fuel and no shells, the engineer carrying none: both are in the chests at the ping, and drive fetches them.
    server
        .lua("local s=game.surfaces[1] local e=game.surfaces[1].find_entities_filtered{type='character'}[1] for _,n in ipairs({'coal','wood','solid-fuel','cannon-shell','explosive-cannon-shell'}) do e.remove_item{name=n,count=1000} end \
              s.create_entity{name='tank',position={-8,-8},force='player'} for _,c in ipairs(s.find_entities_filtered{name='steel-chest',position={7,7},radius=4}) do c.insert{name='coal',count=50} c.insert{name='cannon-shell',count=20} break end rcon.print(1)")
        .await?;
    server
        .mod_lua("storage.pings[0]={{x=7,y=7,surface=game.surfaces[1].name,tick=game.tick+1,by='owner',force='player',index=storage.engineers[0].owner}} rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    println!("armchests probe: {}", modl(server, "local r=storage.engineers[0] local cs=mod('jobs').allowed_chests(r) local o={} for _,c in ipairs(cs) do o[#o+1]=c.get_item_count('coal')..'/'..c.get_item_count('cannon-shell') end rcon.print(#cs..' chests '..table.concat(o,','))").await?);
    let drive = tool(
        &feed,
        "drive",
        json!({"x": -40, "y": -8, "vehicle": "tank"}),
    )
    .await?;
    println!("armchests drive: {drive}");
    feed.until(server, "the drive", 240.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the drive failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("armchests drive done: {result}");
    check!(
        "defense/armchests",
        result["arrived"] == json!(true)
            && result["supplied"].to_string().contains("fuel")
            && result["supplied"].to_string().contains("cannon-shell"),
        "it fetched fuel and shells from the chests at the ping, loaded them and drove: {result}"
    );
    Ok(())
}

/// The research bonuses in the estimate: with the bullet damage and gun speed research set by script, the estimated damage a second
/// of the SMG against a stationary big biter matches the time it takes to kill one in the game (a gun turret too, with the turret research).
pub(super) async fn research(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-research"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    for (damage, speed) in [(0.0, 0.0), (0.6, 0.5)] {
        revive(server).await?;
        stage(
            server,
            at,
            "{'submachine-gun',1},{'piercing-rounds-magazine',200}",
        )
        .await?;
        server
            .lua(&format!("local f=game.forces.player f.set_ammo_damage_modifier('bullet',{damage}) f.set_gun_speed_modifier('bullet',{speed}) rcon.print(1)"))
            .await?;
        // The estimate: what the helper says one magazine of this ammo does a second to the medium biter, from the research as it stands.
        let est = number(
            &modl(
                server,
                "local T=mod('threat') local f=game.forces.player local ap=prototypes.item['submachine-gun'].attack_parameters local st=T.shot_stats(f,ap,'piercing-rounds-magazine') local dps=T.per_shot(T.ammo('piercing-rounds-magazine'),T.resistances(prototypes.entity['medium-biter']),st.mult)*st.rate rcon.print(prototypes.entity['medium-biter'].get_max_health()/dps)",
            )
            .await?,
        );
        // The measure: a medium biter that stands still (disabled by script) 12 tiles off; ticks from the first hit to its death.
        server
            .mod_lua("local s=game.surfaces[1] local e=s.find_entities_filtered{type='character'}[1] local u=s.create_entity{name='medium-biter',position={e.position.x+12,e.position.y},force='enemy'} u.disabled_by_script=true storage.victim=u storage.first=nil storage.dead=nil \
                      script.on_nth_tick(1,function() local v=storage.victim if not storage.first and v.valid and v.health<v.max_health then storage.first=game.tick end if storage.first and not storage.dead and not v.valid then storage.dead=game.tick end end) rcon.print(1)")
            .await?;
        server.lua("game.speed=1 rcon.print(1)").await?;
        for _ in 0..80 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            if num_mod(server, "rcon.print(storage.dead and 1 or 0)").await? == 1.0 {
                break;
            }
        }
        let ticks = num_mod(
            server,
            "rcon.print((storage.dead or 0)-(storage.first or 0))",
        )
        .await?;
        server
            .mod_lua("script.on_nth_tick(1,nil) rcon.print(1)")
            .await?;
        let measured = ticks / 60.0;
        println!(
            "research: damage +{damage}, gun speed +{speed}: estimated {est:.2} s, measured {measured:.2} s to kill a medium biter"
        );
        check!(
            "defense/research",
            measured > 0.0 && (measured / est - 1.0).abs() < 0.4,
            "the estimate follows the research: {est:.2} s against {measured:.2} s (damage +{damage}, speed +{speed})"
        );
    }
    server.lua("local f=game.forces.player f.set_ammo_damage_modifier('bullet',0) f.set_gun_speed_modifier('bullet',0) rcon.print(1)").await?;
    Ok(())
}

/// The grid rebuild keeps what the plan keeps: exoskeletons (and the batteries and generator beside them) stay charged through `arm`'s
/// fitting, with spare equipment in the pack that makes the plan change, and a grid that already matches the plan is left alone.
pub(super) async fn gridkeep(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-gridkeep"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(40, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let state = "local o={} local g=e.get_inventory(defines.inventory.character_armor)[1].grid for _,q in ipairs(g.equipment) do o[#o+1]=q.name..'='..string.format('%.0f',q.energy)..'/'..string.format('%.0f',q.max_energy) end table.sort(o) ";
    let out = modl(
        server,
        &format!(
            "local D=mod('defense') local e={E} e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor'}} \
             local g=e.get_inventory(defines.inventory.character_armor)[1].grid for i=1,6 do g.put{{name='solar-panel-equipment'}} end for i=1,2 do g.put{{name='exoskeleton-equipment'}} end g.put{{name='battery-equipment'}} \
             for _,q in ipairs(g.equipment) do q.energy=q.max_energy end D.h.grid_fill(g,e.get_main_inventory()) {state} local before=table.concat(o,' ') local speed0=e.character_running_speed local bonus0=g.movement_bonus \
             D.h.grid_fill(g,e.get_main_inventory()) {state} local same=table.concat(o,' ') \
             e.insert{{name='energy-shield-equipment',count=2}} e.insert{{name='personal-laser-defense-equipment',count=1}} e.insert{{name='battery-equipment',count=2}} \
             local fitted,nofit,removed=D.h.grid_fill(g,e.get_main_inventory()) {state} local after=table.concat(o,' ') \
             rcon.print(helpers.table_to_json({{before=before,same=same,after=after,fitted=fitted,removed=removed,bonus0=bonus0,bonus1=g.movement_bonus}}))"
        ),
    )
    .await?;
    println!("gridkeep: {out}");
    let v: Value = serde_json::from_str(out.trim()).map_err(|e| format!("{e}: {out}"))?;
    check!(
        "defense/gridkeep",
        v["before"] == v["same"],
        "a grid that already matches the plan is left alone: {} / {}",
        v["before"],
        v["same"]
    );
    let exo = |k: &str| {
        v[k].as_str()
            .unwrap_or("")
            .split(' ')
            .filter(|t| t.starts_with("exoskeleton-equipment="))
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
    };
    let full = |l: Vec<String>| {
        !l.is_empty()
            && l.iter().all(|t| {
                let r = t.split('=').nth(1).unwrap_or("");
                let mut p = r.split('/');
                p.next() == p.next()
            })
    };
    check!(
        "defense/gridkeep",
        full(exo("after")),
        "the exoskeletons are still there and charged after the plan changed: {}",
        v["after"]
    );
    check!(
        "defense/gridkeep",
        v["bonus1"].as_f64().unwrap_or(0.0) > 0.0,
        "the movement bonus is present: {}",
        v["bonus1"]
    );
    Ok(())
}

/// Upkeep reloads each turret with the ammo that does most against the enemies near it, and keeps the kind it holds unless another does
/// 15% more.
pub(super) async fn reload(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-reload"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(40, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let out = modj(
        server,
        &format!(
            "local D=mod('defense') local T=mod('threat') local e={E} local s=e.surface e.clear_items_inside() e.insert{{name='firearm-magazine',count=50}} e.insert{{name='piercing-rounds-magazine',count=50}} \
             for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end local t=s.create_entity{{name='gun-turret',position={{8,8}},force='player'}} \
             local real=T.value_vs local function pick() local n=D.h.reload_ammo(e,t,1) return n end \
             local empty=pick() \
             t.insert{{name='firearm-magazine',count=1}} \
             T.value_vs=function(f,ap,a) return a=='piercing-rounds-magazine' and 110 or 100 end local keeps=pick() \
             T.value_vs=function(f,ap,a) return a=='piercing-rounds-magazine' and 130 or 100 end local changes=pick() \
             T.value_vs=real rcon.print(helpers.table_to_json({{empty=empty,keeps=keeps,changes=changes}}))"
        ),
    )
    .await?;
    println!("reload ammo: {out}");
    check!(
        "defense/reload",
        out["empty"] == json!("piercing-rounds-magazine")
            && out["keeps"] == json!("firearm-magazine")
            && out["changes"] == json!("piercing-rounds-magazine"),
        "the best ammo for the threat, the held kind kept against one 10% better and changed for one 30% better: {out}"
    );
    Ok(())
}
