use super::*;

/// The owner's combat mods: a nest of two families side by side (Cold and Explosive) is named whole in the plan and cleared, or refused
/// naming the family that can't be hurt; and a Toxic nest's death clouds are kept out of, by the engineer and by turret placement.
pub(super) async fn mixed(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-mixed"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // A spawner of the family whose name has `family` in it.
    let nest = |family: &str, y: i32| {
        format!(
            "local s=game.surfaces[1] local names={{}} for n in pairs(prototypes.get_entity_filtered{{{{filter='type',type='unit-spawner'}}}}) do if n:find('{family}') then names[#names+1]=n end end table.sort(names) \
             if names[1] then storage.nest[#storage.nest+1]=s.create_entity{{name=names[1],position={{60,{y}}},force='enemy'}} end rcon.print(tostring(names[1]))"
        )
    };
    let prep = |items: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end storage.nest={{}} rcon.print(1)"
        )
    };
    // Both families' spawners side by side, and a loadout with a vehicle for each (flamejet and laser) and turrets with piercing rounds.
    server
        .lua(&prep("{'laser-cannon-battery-piercing',200},{'flamejet-ammo',200},{'coal',50},{'gun-turret',12},{'piercing-rounds-magazine',300},{'submachine-gun',1}"))
        .await?;
    server
        .lua("local s=game.surfaces[1] s.create_entity{name='vehicle-laser-tank',position={6,6},force='player'} s.create_entity{name='vehicle-flame-tank',position={-6,6},force='player'} rcon.print(1)")
        .await?;
    let a = server.lua(&nest("cold", -5)).await?;
    let b = server.lua(&nest("explosive", 5)).await?;
    println!("mixed: spawners {} and {}", a.trim(), b.trim());
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    let r = feed
        .game
        .tool("clear", json!({"x": 60, "y": 0, "radius": 16}))
        .await?;
    println!("mixed clear: {} {}", r.result, r.error);
    check!(
        "defense/mixed",
        r.ok,
        "a loadout that hurts both families is found: {}",
        r.error
    );
    let against = r.result["first"]["against"].to_string();
    check!(
        "defense/mixed",
        against.contains("cold") && against.contains("explosive"),
        "the plan names both families it is to beat: {against}"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the mixed clear", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the mixed clear failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("mixed clear done: {result}");
    check!(
        "defense/mixed",
        result["nests_left"] == json!(0) && result["nests_destroyed"] == json!(2),
        "both families' nests are cleared: {result}"
    );
    tool(&feed, "stop", json!({})).await?;

    // Toxic biters leave a cloud where they die (a smoke the damage of which comes from its own action): the engineer keeps out of it and
    // doesn't put turrets in it.
    const H: &str = "local D=mod('defense') local H=D.h ";
    let cloud = server
        .mod_lua("local d=prototypes.mod_data['ai-engineer-clouds'].data local names={} for n,i in pairs(d) do if i.harm and n:find('die_cloud') then names[#names+1]=n end end table.sort(names) rcon.print(tostring(names[1]))")
        .await?;
    let cloud = cloud.trim();
    println!("toxic: death cloud {cloud}");
    check!(
        "defense/mixed",
        cloud != "nil",
        "a harmful death cloud is read from the prototypes"
    );
    let at = (-150.0, -150.0);
    stage(
        server,
        at,
        "{'submachine-gun',1},{'piercing-rounds-magazine',200}",
    )
    .await?;
    let seen = modl(server, &format!(
            "{H}local s=game.surfaces[1] local e=s.find_entities_filtered{{type='character'}}[1] local c=s.create_entity{{name='{cloud}',position={{e.position.x+1,e.position.y}}}} \
             rcon.print(#H.hazards(e)..' '..H.burning(H.hazards(e),e.position,1.6))"
        ))
        .await?;
    println!(
        "toxic: a cloud beside the engineer is seen as (hazards, how deep in): {}",
        seen.trim()
    );
    check!(
        "defense/mixed",
        seen.split_whitespace()
            .nth(1)
            .and_then(|x| x.parse::<f64>().ok())
            .unwrap_or(0.0)
            > 0.0,
        "the engineer sees a death cloud it stands in: {seen}"
    );
    // A real fight: the smallest toxic biters at it; how long in a row it stands in a death cloud.
    stage(
        server,
        at,
        "{'submachine-gun',1},{'piercing-rounds-magazine',300}",
    )
    .await?;
    let spawned_units = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local best,bh for n,p in pairs(prototypes.get_entity_filtered{{{{filter='type',type='unit'}}}}) do if n:find('toxic') and n:find('biter') and p.get_max_health()>=70 and (not bh or p.get_max_health()<bh) then best,bh=n,p.get_max_health() end end \
             for i=1,12 do local u=s.create_entity{{name=best,position={{e.position.x+16+i*0.6,e.position.y+i-6}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(best..' '..s.count_entities_filtered{{force='enemy',type='unit'}})"
        ))
        .await?;
    println!("toxic fight: units {}", spawned_units.trim());
    let (mut run, mut longest, mut inside, mut samples) = (0.0, 0.0f64, 0.0, 0.0);
    let mut stood = 0;
    for _ in 0..120 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let st = modl(server, &format!(
            "{H}local s=game.surfaces[1] local e=s.find_entities_filtered{{type='character'}}[1] if not e then rcon.print('-1 0') return end local left=s.count_entities_filtered{{force='enemy',type='unit'}} \
                 local r=storage.engineers[0] local near,nd=0,999 for _,u in ipairs(s.find_entities_filtered{{position=e.position,radius=30,force='enemy',type='unit'}}) do near=near+1 local d=math.sqrt((u.position.x-e.position.x)^2+(u.position.y-e.position.y)^2) if d<nd then nd=d end end \
                 local hz=H.hazards(e) local cl={{}} for i,h in ipairs(hz) do if i<=3 then cl[#cl+1]=string.format('%.0f,%.0f r%.1f',h.position and h.position.x or 0,h.position and h.position.y or 0,h.radius or 0) end end \
                 rcon.print(H.burning(hz,e.position,1.6)..' '..left..' | hp '..string.format('%.0f',e.health)..' near '..near..' nearest '..string.format('%.1f',nd)..' job '..tostring(r.job and (r.job.kind..'/'..tostring(r.job.stance)))..' walk '..tostring(e.walking_state.walking)..'/'..tostring(e.walking_state.direction)..' shoot '..tostring(e.shooting_state.state)..' esc '..tostring(r.job and r.job.escaping)..' slowf '..tostring(e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index or 1].prototype.attack_parameters.movement_slow_down_factor)..' clouds '..#hz..' ['..table.concat(cl,';')..']')"
            ))
            .await?;
        let mut p = st.split_whitespace();
        let (burn, left) = (
            p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0),
            p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0),
        );
        println!("toxic sample {samples}: {st}");
        stood += usize::from(st.contains("evade/standing"));
        samples += 1.0;
        if burn > 0.0 {
            run += 1.0;
            inside += 1.0;
            longest = longest.max(run);
        } else {
            run = 0.0;
        }
        if left == 0.0 {
            break;
        }
    }
    let health = num(
        server,
        &format!("local e={E} rcon.print(e and e.health or -1)"),
    )
    .await?;
    println!(
        "toxic fight: in a cloud {inside} of {samples} samples (longest {longest} in a row, 0.25 s each), health {health:.0}"
    );
    check!(
        "defense/mixed",
        longest <= 8.0 && health > 0.0,
        "the engineer doesn't stand in the death clouds ({longest} samples in a row) and lives (health {health:.0})"
    );
    // (One that dies on it leaves the cloud on it: kept moving, never stood among.)
    check!(
        "defense/mixed",
        stood == 0,
        "it doesn't stand and wait for units that leave a cloud ({stood} samples standing)"
    );
    // Turrets: put clouds where a nest's turrets would stand and none is put in them.
    server.lua("game.speed=5 rcon.print(1)").await?;
    server
        .lua(&prep(
            "{'gun-turret',12},{'piercing-rounds-magazine',300},{'submachine-gun',1}",
        ))
        .await?;
    server
        .lua("local s=game.surfaces[1] storage.nest={} for _,n in ipairs({{'biter-spawner',60,-6},{'biter-spawner',60,6},{'small-worm-turret',56,0},{'small-worm-turret',66,0}}) do storage.nest[#storage.nest+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end rcon.print(1)")
        .await?;
    let started = tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    let (mut turrets, mut in_cloud) = (0.0, 0.0);
    let mut last = String::new();
    for _ in 0..200 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let st = modl(server, &format!(
            "{H}local s=game.surfaces[1] local j=storage.engineers[0].job if not j then rcon.print('done') return end local at=j.at or j.siege and j.siege.next and j.siege.next.at or {{x=50,y=0}} \
                 local n,bad=0,0 for _,t in ipairs(j.turrets or {{}}) do if t.valid then n=n+1 if H.burning(H.hazards_at(s,t.position,6),t.position,0.5)>0 then bad=bad+1 end end end \
                 if n==0 then for _,dx in ipairs({{0}}) do for _,dy in ipairs({{0}}) do s.create_entity{{name='{cloud}',position={{at.x+dx,at.y+dy}}}} end end end rcon.print(n..' '..bad)"
            ))
            .await?;
        last = st.trim().to_string();
        if st.trim() == "done" {
            break;
        }
        let mut p = st.split_whitespace();
        let (n, bad) = (
            p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0),
            p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0),
        );
        if n > 0.0 {
            turrets = f64::max(turrets, n);
            in_cloud += bad;
            if turrets >= 2.0 {
                break;
            }
        }
    }
    feed.poll().await?;
    println!(
        "toxic turrets: {started}; placed {turrets}, inside a cloud {in_cloud}, last {last}; ended: {:?} {:?}",
        feed.of("job_failed").last().map(|e| e["data"].to_string()),
        feed.of("job_done").last().map(|e| e["data"].to_string())
    );
    check!(
        "defense/mixed",
        turrets >= 1.0 && in_cloud == 0.0,
        "turrets are put down, none in a death cloud ({turrets} placed, {in_cloud} in a cloud)"
    );
    tool(&feed, "stop", json!({})).await?;
    // The owner's question: Crucible's personal laser mk2 against the vanilla one. Damage a second against a medium biter and the power
    // each takes while firing, from the prototypes; and the plan, which weighs damage per cell with the power it needs.
    let lasers = modl(
        server,
        "local T=mod('threat') local out={} local resist=T.resistances(prototypes.entity['medium-biter']) \
         for _,n in ipairs({'personal-laser-defense-equipment','planet-crucible-personal-laser-mk2'}) do local eq=prototypes.equipment[n] if eq then local ap=eq.attack_parameters local info=T.attack(eq) \
           local per=T.per_shot(info,resist) local dps=per*60/math.max(ap.cooldown,1) local shot=ap.ammo_type.energy_consumption out[#out+1]=helpers.table_to_json({name=n,per_shot=per,cooldown=ap.cooldown,dps=dps,energy_per_shot_kj=shot/1000,kw_firing=shot*60/ap.cooldown/1000,range=ap.range}) end end \
         rcon.print('['..table.concat(out,',')..']')",
    )
    .await?;
    println!("lasers: {}", lasers.trim());
    let plan = modj(
        server,
        "local H=mod('defense').h local pool={} H.pool_add(pool,'personal-laser-defense-equipment','normal',6) H.pool_add(pool,'planet-crucible-personal-laser-mk2','normal',6) H.pool_add(pool,'energy-shield-mk2-equipment','normal',5) H.pool_add(pool,'fusion-reactor-equipment','normal',3) H.pool_add(pool,'battery-mk3-equipment','normal',1) \
         local plan=H.plan_grid(10,12,{'armor'},{},pool,0,function() return true end) local c={} for _,p in ipairs(plan) do c[p.c.item]=(c[p.c.item] or 0)+1 end rcon.print(helpers.table_to_json({fitted=c,why=H.grid_why(plan)}))",
    )
    .await?;
    println!("lasers plan: {plan}");
    let list: Value = serde_json::from_str(lasers.trim()).unwrap_or_default();
    let (vanilla, crucible) = (
        list[0]["dps"].as_f64().unwrap_or(0.0),
        list[1]["dps"].as_f64().unwrap_or(0.0),
    );
    check!(
        "defense/mixed",
        vanilla > 0.0 && crucible > 0.0,
        "both lasers' damage is read: {lasers}"
    );
    check!(
        "defense/mixed",
        !plan["why"].is_null(),
        "the grid says why per kind: {plan}"
    );
    Ok(())
}

/// Siege: a medium worm and a nest out-range the turrets; the engineer has the sniper rifle (the combat mods' `sniper-rifle`, whose range
/// times its ammo's passes the worm's) and turrets for the waves. `clear` chooses the siege, reports the estimate of both ways, the
/// engineer shoots the worm first and then the nest from outside every reach, and ends unhurt.
pub(super) async fn siege(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-siege"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let set = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{{'sniper-rifle',1}},{{'sniper-magazine-1',80}},{{'gun-turret',8}},{{'piercing-rounds-magazine',200}},{{'stone-wall',20}},{{'heavy-mortar-turret',1}},{{'mortar-shrapnel-ammo',20}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.nest={{}} for _,n in ipairs({{{{'medium-worm-turret',86,0}},{{'biter-spawner',96,2}}}}) do storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(#storage.nest)"
        ))
        .await?;
    println!("siege setup: {set}");
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 90, "y": 0})).await?;
    println!("siege started: {started}");
    check!(
        "defense/siege",
        started["first"]["method"] == json!("siege")
            && started["first"]["estimate"]["siege"].is_string()
            && started["first"]["estimate"]["assault"].is_string(),
        "clear chooses the siege and reports both estimates: {}",
        started["first"]
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let mut low = 1.0f64;
    let begin = std::time::Instant::now();
    loop {
        feed.poll().await?;
        if feed.count("job_done") > done
            || feed.count("job_failed") > failed
            || begin.elapsed().as_secs() > 500
        {
            break;
        }
        let h = num(
            server,
            &format!("local e={E} rcon.print(e.health/e.max_health)"),
        )
        .await?;
        low = low.min(h);
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the siege failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("siege done: {result}");
    let left = num(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    println!("siege: lowest health {low:.2}, nest members left {left}");
    let order = result["siege"]["targets_in_order"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    check!(
        "defense/siege",
        left == 0.0
            && low > 0.9
            && order.first() == Some(&json!("medium-worm-turret"))
            && order.contains(&json!("biter-spawner")),
        "the worm first, then the nest, the engineer unhurt: left {left}, lowest {low:.2}, order {order:?}"
    );
    check!(
        "defense/siege",
        result["siege"]["support_turrets"] == json!(1),
        "the mortar in the pack stands in support: {}",
        result["siege"]
    );
    // The mortar's filter on its own: set to the worm it ignores the biters in front of it and fires at the worm.
    let setup = modl(
            server,
            "local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end for _,u in pairs(s.find_entities_filtered{force='player',type={'ammo-turret'}}) do u.destroy() end \
             local t=s.create_entity{name='heavy-mortar-turret',position={0,150},force='player',direction=defines.direction.south,raise_built=true} t=mod('util').settled(t,s,game.forces.player,'heavy-mortar-turret',{0,150}) t.insert{name='mortar-shrapnel-ammo',count=10} \
             local w=s.create_entity{name='medium-worm-turret',position={0,210},force='enemy'} storage.worm=w storage.sturret=t storage.bait={} \
             for i=1,3 do local u=s.create_entity{name='small-biter',position={-6+i*6,180},force='enemy'} u.disabled_by_script=true storage.bait[#storage.bait+1]=u end \
             rcon.print(1)",
        )
        .await?;
    let set = modl(
        server,
        "rcon.print(mod('core.turret_filter').set({storage.sturret},{'medium-worm-turret'}))",
    )
    .await?;
    println!("siege mortar filter set on {} turret ({setup})", set.trim());
    server.lua("game.speed=5 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(25)).await;
    let state = server
        .mod_lua("local b=0 for _,u in ipairs(storage.bait) do if u.valid and u.health>=u.max_health then b=b+1 end end local w=storage.worm rcon.print(b..' '..(w.valid and (w.health<w.max_health and 'hurt' or 'whole') or 'dead'))")
        .await?;
    let dbg = server.mod_lua("local t=storage.sturret rcon.print(t.get_item_count('mortar-shrapnel-ammo')..' ammo, status '..tostring(t.status)..', worm health '..(storage.worm.valid and storage.worm.health or 'dead'))").await?;
    println!("siege mortar filtered: biters untouched / worm: {state} ({dbg})");
    modl(
        server,
        "mod('core.turret_filter').clear({storage.sturret}) rcon.print(1)",
    )
    .await?;
    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
    let free = server.mod_lua("local t=storage.sturret local b=0 for _,u in ipairs(storage.bait) do if u.valid then b=b+1 end end rcon.print(t.get_item_count('mortar-shrapnel-ammo')..' ammo, biters left '..b..', worm '..(storage.worm.valid and storage.worm.health or 'dead'))").await?;
    println!("siege mortar unfiltered: {free}");
    check!(
        "defense/siege",
        state.trim().starts_with("3 ") && !state.contains("whole"),
        "the mortar set to the worm leaves the biters in front alone and fires at the worm: {state}"
    );
    // The filters go whenever the siege job ends: cancelled (stop), and the engineer dying in the middle of it.
    let state = "local t=storage.sturret local ok=t.valid and (#t.priority_targets) rcon.print(tostring(t.ignore_unprioritised_targets)..' '..tostring(ok))";
    let ended = modl(
        server,
        "local D=mod('defense') local J=mod('jobs') local r=storage.engineers[0] local t=storage.sturret \
         mod('core.turret_filter').set({t},{'medium-worm-turret'}) r.job={kind='clear',describe='a siege',siege={filtered={t}}} J.cancel(r) \
         local cancelled=tostring(t.ignore_unprioritised_targets)..' '..#t.priority_targets \
         mod('core.turret_filter').set({t},{'medium-worm-turret'}) r.job={kind='clear',describe='a siege',siege={filtered={t}}} r.entity.die() \
         rcon.print(cancelled)",
    )
    .await?;
    let dead = server.mod_lua(state).await?;
    println!("siege filters after stop: {ended}; after the engineer died: {dead}");
    check!(
        "defense/siege",
        ended.trim() == "false 0" && dead.trim() == "false 0",
        "the target filters are gone after a stop and after the engineer's death: {ended} / {dead}"
    );
    Ok(())
}

/// A rocket, a launcher and the nest 150 tiles east; `exo`: legs to run with; `wall`: one of its own near the impact.
fn rocket_scene(exo: bool, wall: bool) -> String {
    format!(
        "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
         for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
         game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
         e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='rocket-launcher'}} e.insert{{name='atomic-bomb',count=2}} e.character_running_speed_modifier={slow} \
         e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor'}} local g=e.get_inventory(defines.inventory.character_armor)[1].grid \
         if {exo} then for i=1,4 do g.put{{name='exoskeleton-equipment'}} end for i=1,3 do g.put{{name='battery-equipment'}} end for _,q in ipairs(g.equipment) do q.energy=q.max_energy end end \
         storage.nest={{}} for _,n in ipairs({{{{'biter-spawner',150,0}},{{'biter-spawner',156,6}},{{'biter-spawner',146,-7}},{{'biter-spawner',158,-4}},{{'medium-worm-turret',152,3}}}}) do \
           storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
         storage.pack={{}} for i=1,10 do local u=s.create_entity{{name='small-biter',position={{150+(i%4),26+(i%3)}},force='enemy'}} u.disabled_by_script=true storage.pack[#storage.pack+1]=u end \
         if {wall} then s.create_entity{{name='stone-wall',position={{152,10}},force='player'}} end rcon.print(#storage.nest)",
        exo = exo,
        wall = wall,
        slow = if exo { 2.0 } else { 0.0 }
    )
}

/// The atomic rocket: a cluster nothing else here beats, a launcher and the rocket in the pack. With exoskeletons the engineer fires from
/// the launcher's reach and runs the tick it fires (the blast landing behind it, unhurt); without, `clear` refuses and says how far short it
/// falls; with a wall of its own near the impact it refuses; and the impact is put where the spawners are, not on the unit pack to the side.
pub(super) async fn atomic(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-atomic"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // (The launcher outreaches the atomic bomb's blast in the real game, so the legs wouldn't matter; the blast is widened here to one that
    // the launcher's reach does not clear, so that running is what decides.)
    modl(
        server,
        "mod('threat').ammo('atomic-bomb').own=70 rcon.print(1)",
    )
    .await?;
    // Without legs for it.
    server.lua(&rocket_scene(false, false)).await?;
    let slow = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    let probe = modl(server, &format!("local T=mod('threat') local e={E} local g=e.get_inventory(defines.inventory.character_guns) local n={{}} for i=1,#g do n[#n+1]=g[i].valid_for_read and g[i].name or '-' end local b,sp=T.blast('atomic-bomb') local a=T.ammo('atomic-bomb') rcon.print(table.concat(n,',')..' blast '..tostring(b)..' '..tostring(sp)..' own '..tostring(a.own)..' held '..e.get_item_count('atomic-bomb')..' launcher range '..prototypes.item['rocket-launcher'].attack_parameters.range..' mod '..tostring(a.range_mod)..' flight '..serpent.line(T.flight('atomic-bomb'))..' speed '..e.character_running_speed)")).await?;
    println!("atomic probe: {probe}");
    println!(
        "atomic without exoskeletons: {} {}",
        slow.result, slow.error
    );
    check!(
        "defense/atomic",
        !slow.ok && slow.error.contains("atomic rocket") && slow.error.contains("short by"),
        "without the legs it refuses and says how far short it falls: {}",
        slow.error
    );
    // A wall of its own in the blast.
    server.lua(&rocket_scene(true, true)).await?;
    let walled = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    println!("atomic near own wall: {} {}", walled.result, walled.error);
    check!(
        "defense/atomic",
        !walled.ok && walled.error.contains("inside the blast"),
        "a wall of its own near the impact refuses it: {}",
        walled.error
    );
    // The way it goes: fired and fled.
    server.lua(&rocket_scene(true, false)).await?;

    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;

    println!("atomic started: {} {}", started.result, started.error);
    check!(
        "defense/atomic",
        started.ok,
        "with exoskeletons it starts: {}",
        started.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the atomic clear", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the atomic clear failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("atomic done: {result}");
    let left = num(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    let hp = num(
        server,
        &format!("local e={E} rcon.print(e.health/e.max_health)"),
    )
    .await?;
    check!(
        "defense/atomic",
        result["atomic"]["used"] == json!(true) && left == 0.0 && hp > 0.9,
        "fired, the nest gone and the engineer unhurt: left {left}, health {hp:.2}, {}",
        result["atomic"]
    );
    // The rocket in a chest of its own (not in the pack): fetched only because this plan was chosen.
    server.lua(&rocket_scene(true, false)).await?;
    modl(server, &format!("local e={E} e.remove_item{{name='atomic-bomb',count=10}} local k=e.surface.create_entity{{name='steel-chest',position={{6.5,6.5}},force='player'}} k.insert{{name='atomic-bomb',count=1}} mod('memory').designate(storage.engineers[0],k,'kit') storage.bombchest=k rcon.print(1)")).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    check!(
        "defense/atomic",
        started.ok,
        "with the rocket in a chest it starts: {}",
        started.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the atomic clear from a chest", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!(
            "the atomic clear from a chest failed: {}",
            e["data"]
        ));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("atomic from a chest: {}", result["atomic"]);
    check!(
        "defense/atomic",
        result["atomic"]["used"] == json!(true) && result["atomic"]["fetched"].is_object(),
        "the rocket was fetched from the chest and fired: {}",
        result["atomic"]
    );
    // Where the rocket is had is the supply engine's word: in a chest it built itself (not given) it is fetched; one an order had put
    // into a given chest stays there.
    let chest = |mine: &str| {
        format!(
            "local e={E} e.remove_item{{name='atomic-bomb',count=10}} local r=storage.engineers[0] local k=e.surface.create_entity{{name='steel-chest',position={{6.5,6.5}},force='player'}} k.insert{{name='atomic-bomb',count=1}} {mine} storage.bombchest=k rcon.print(1)"
        )
    };
    server.lua(&rocket_scene(true, false)).await?;
    modl(server, &chest("mod('built').add(r,k)")).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let own = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    println!("atomic from its own chest: {} {}", own.result, own.error);
    let mut fired = json!(null);
    if own.ok {
        feed.until(server, "the atomic clear from its own chest", 400.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        if feed.count("job_done") > done {
            fired = feed
                .of("job_done")
                .last()
                .map(|e| e["data"]["result"]["atomic"].clone())
                .unwrap_or_default();
        }
    }
    server.lua(&rocket_scene(true, false)).await?;
    modl(
        server,
        &chest("mod('memory').designate(r,k,'kit') mod('put_away').mark(r,k,'atomic-bomb')"),
    )
    .await?;
    let away = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    println!(
        "atomic with the rocket put away: {} {}",
        away.result, away.error
    );
    check!(
        "defense/atomic",
        fired["used"] == json!(true)
            && fired["fetched"].is_object()
            && !away.ok
            && away.error.contains("atomic rocket: none held"),
        "its own chest's rocket is fetched ({} {}, {fired}), a put away one stays ({} {})",
        own.result,
        own.error,
        away.result,
        away.error
    );
    Ok(())
}

// Walls all round it the tick it flees, stopped on the middle of its tile (two rings: the step is probed 1.6 tiles out, past one; off
// the middle it finds a way between them). Records whether it walks then.
const WALLED: &str = r#"local K = mod('jobs').kinds.clear local was = K.tick storage.walled = {looks = 0, walking = 0}
 K.tick = function(rec, job) local r = was(rec, job) local e = rec.entity
 if job.stage ~= 'atomic_flee' then for _, w in ipairs(storage.walls or {}) do if w.valid then w.destroy() end end storage.walls = nil
 elseif not job.walled then job.walled, storage.walls = true, {} e.teleport({math.floor(e.position.x) + 0.5, math.floor(e.position.y) + 0.5}) e.walking_state = {walking = false}
  for x = -2, 2 do for y = -2, 2 do if x ~= 0 or y ~= 0 then storage.walls[#storage.walls + 1] = e.surface.create_entity{name = 'stone-wall', position = {e.position.x + x, e.position.y + y}, force = e.force} end end end
 elseif game.tick % 3 == 0 and game.tick - job.fired_tick < job.plan.flight_ticks + 30 then local w = storage.walled w.looks = w.looks + 1
  if e.walking_state.walking then w.walking = w.walking + 1 end end
 return r end rcon.print(1)"#;

/// Walled in on the run from its own rocket, no step can be stood on: it stands, and the job goes on.
pub(super) async fn rocket_walled(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-atomic"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    modl(
        server,
        "mod('threat').ammo('atomic-bomb').own=70 rcon.print(1)",
    )
    .await?;
    server.lua(&rocket_scene(true, false)).await?;
    modl(server, WALLED).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    check!(
        "defense/rocketwalled",
        started.ok,
        "it starts: {}",
        started.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the walled flight", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let looks = modl(
        server,
        "rcon.print(storage.walled.looks..' '..storage.walled.walking)",
    )
    .await?;
    let why = feed
        .of("job_failed")
        .get(failed)
        .map(|e| e["data"].to_string());
    println!("rocket walled: looks and walking {looks}, failed {why:?}");
    check!(
        "defense/rocketwalled",
        why.is_none(),
        "the job goes on: {why:?}"
    );
    check!(
        "defense/rocketwalled",
        looks.trim().ends_with(" 0") && !looks.trim().starts_with("0 "),
        "it stands while nothing round it can be stood on (looks, walking): {looks}"
    );
    Ok(())
}

// The siege's stand as reached can be farther than the gun reaches (ground() moves it off an obstacle, the walk stops short): the stand
// planned is pushed out that far, every time it is planned. `blind`: walls all round it once it is there, so it can't go nearer.
const SHORT: &str = r#"local K = mod('jobs').kinds.clear SIEGE_TICK = SIEGE_TICK or K.tick K.tick = function(rec, job) local r = SIEGE_TICK(rec, job)
 local to = job.stage == 'siege_approach' and job.siege.next and job.siege.next.kind == 'first' and job.siege.next
 if to and job.pushed ~= to.stand then local f = job.siege.first local dx, dy = to.stand.x - f.x, to.stand.y - f.y
  local k = (job.plan.range + 1.5) / math.sqrt(dx * dx + dy * dy) to.stand = {x = f.x + dx * k, y = f.y + dy * k} job.pushed, job.current = to.stand, nil end
 if @BLIND@ and job.stage == 'siege_fire' and not job.walled then job.walled = true local e = rec.entity
  for x = -3, 3 do for y = -3, 3 do if math.max(math.abs(x), math.abs(y)) >= 1 then e.surface.create_entity{name = 'stone-wall', position = {math.floor(e.position.x) + x + 0.5, math.floor(e.position.y) + y + 0.5}, force = e.force} end end end end
 return r end rcon.print(1)"#;

/// A stand with nothing in the gun's reach: it goes the last tiles itself; when it can't, the siege ends saying why, its turrets put
/// down once.
pub(super) async fn siege_short(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-siege"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    for blind in [false, true] {
        server
            .lua(&format!(
                "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
                 for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
                 e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
                 for _,i in ipairs({{{{'sniper-rifle',1}},{{'sniper-magazine-1',80}},{{'gun-turret',8}},{{'piercing-rounds-magazine',200}},{{'stone-wall',20}}}}) do e.insert{{name=i[1],count=i[2]}} end \
                 for _,n in ipairs({{{{'medium-worm-turret',86,0}},{{'biter-spawner',96,2}}}}) do s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(1)"
            ))
            .await?;
        server
            .mod_lua(&SHORT.replace("@BLIND@", if blind { "true" } else { "false" }))
            .await?;
        feed.poll().await?;
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        server.lua("game.speed=1 rcon.print(1)").await?;
        let started = tool(&feed, "clear", json!({"x": 90, "y": 0})).await?;
        check!(
            "defense/siege-short",
            started["first"]["method"] == json!("siege"),
            "a siege: {}",
            started["first"]
        );
        server.lua("game.speed=10 rcon.print(1)").await?;
        feed.until(
            server,
            "the siege to end (not set up over and over)",
            120.0,
            |f| f.count("job_done") > done || f.count("job_failed") > failed,
        )
        .await?;
        let result = feed
            .of("job_done")
            .last()
            .map(|e| e["data"]["result"].clone())
            .unwrap_or_default();
        println!("siege short (blind {blind}): {result}");
        check!(
            "defense/siege-short",
            feed.count("job_failed") == failed
                && result["turrets_placed"].as_u64().unwrap_or(99) <= 6
                && result["siege"]["position_moves"].as_u64().unwrap_or(99) <= 1,
            "its turrets put down once: {result} {:?}",
            feed.of("job_failed").last()
        );
        if blind {
            check!(
                "defense/siege-short",
                result["stopped"]
                    .as_str()
                    .is_some_and(|w| w.contains("no shot") || w.contains("can be walked to")),
                "it ends saying why it gets no nearer: {result}"
            );
        } else {
            check!(
                "defense/siege-short",
                result["nests_left"] == json!(0) && result["worms_left"] == json!(0),
                "it went the last tiles and cleared the nest: {result}"
            );
        }
    }
    Ok(())
}

/// Turrets and magazines fetched as the job's sizer says are enough for the plan that judges the fight: a small nest behind a worm is
/// taken by siege, whose front wants more turrets than the nest itself does.
pub(super) async fn turrets_sized(server: &Server) -> R<()> {
    let feed = Feed::new(server.game("defense-siege"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    set_kit(server, false).await?;
    server
        .lua("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end game.forces.enemy.set_evolution_factor(0.3,s) \
             for _,n in ipairs({{'medium-worm-turret',86,0},{'biter-spawner',96,2}}) do s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end rcon.print(1)")
        .await?;
    let out = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity e.clear_items_inside() e.teleport({0,0}) \
             local function gear() e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} e.insert{name='sniper-rifle'} e.insert{name='sniper-magazine-1',count=80} end \
             gear() e.insert{name='gun-turret',count=1} e.insert{name='piercing-rounds-magazine',count=10} \
             local group=e.surface.find_entities_filtered{type={'unit-spawner','turret'},force='enemy'} \
             local st=mod('defense').job_sizer(r,{x=90,y=0}).turrets(prototypes.entity['gun-turret'],'piercing-rounds-magazine') \
             e.clear_items_inside() gear() e.insert{name='gun-turret',count=st.turrets} e.insert{name='piercing-rounds-magazine',count=st.turrets*st.each} \
             local plan,why=mod('clear_estimate').choose(r,{},group) \
             rcon.print((plan and plan.method=='siege') and ('ok '..plan.n..' of '..st.turrets) or ('no: fetched '..st.turrets..' turrets x '..st.each..', then '..tostring(plan and plan.method or why))) e.clear_items_inside()",
        )
        .await?;
    check!(
        "defense/turrets-sized",
        out.trim().starts_with("ok "),
        "what the sizer fetches is enough for the siege the plan picks: {out}"
    );
    Ok(())
}
