use super::*;

/// What an enemy does a second to a character that stands in it (its hit, the pool it leaves, what sticks), measured on the game,
/// against the mod's one reading of an attack (`threat.unit_dps`).
pub(super) async fn bites(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-bites"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(60, true)).await?;
    server
        .lua("game.surfaces[1].request_to_generate_chunks({0,0},3) game.surfaces[1].force_generate_chunk_requests() rcon.print(1)")
        .await?;
    feed.game
        .test_spawn(Some((-50.0, -50.0)), None, None)
        .await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(
            "game.speed=10 storage.hits={} script.on_event(defines.events.on_entity_damaged,function(ev) if ev.entity==storage.dummy then \
             storage.hits[#storage.hits+1]={t=ev.tick,a=ev.final_damage_amount,o=ev.original_damage_amount,k=ev.damage_type.name} ev.entity.health=ev.entity.max_health end end) rcon.print(1)",
        )
        .await?;
    let mut wrong = Vec::new();
    for (enemy, distance, armor) in [
        ("small-biter", 2, ""),
        ("medium-biter", 2, "heavy-armor"),
        ("small-spitter", 10, ""),
        ("medium-spitter", 10, ""),
        ("medium-spitter", 10, "heavy-armor"),
        ("medium-worm-turret", 18, ""),
        ("big-worm-turret", 20, "heavy-armor"),
    ] {
        server
            .lua(&format!(
                "local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{{area={{{{-60,-60}},{{60,60}}}}}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 if storage.dummy and storage.dummy.valid then storage.dummy.destroy() end local d=s.create_entity{{name='character',position={{0,0}},force='player'}} \
                 if '{armor}'~='' then d.get_inventory(defines.inventory.character_armor).insert{{name='{armor}'}} end storage.dummy=d storage.hits={{}} \
                 local u=s.create_entity{{name='{enemy}',position={{{distance},0}},force='enemy'}} if u.commandable then u.commandable.set_command{{type=defines.command.attack,target=d,distraction=defines.distraction.none}} end rcon.print(1)"
            ))
            .await?;
        // (Game time: the window measured starts 900 ticks after the first hit.)
        wait_ticks(server, 4800).await?;
        let got = server
            .lua("local h=storage.hits local sum,kinds=0,{} if #h==0 then rcon.print('0 0 none') return end local from=h[1].t+900 for _,x in ipairs(h) do if x.t>=from then sum=sum+x.a end local k=x.k..' '..string.format('%.2f of %.2f',x.a,x.o) kinds[k]=(kinds[k] or 0)+1 end \
                  local o={} for k,n in pairs(kinds) do o[#o+1]=k..' x'..n end table.sort(o) local secs=(game.tick-from)/60 rcon.print(string.format('%.2f %.0f ',sum/secs,secs)..table.concat(o,'; '))")
            .await?;
        let mut words = got.trim().splitn(3, ' ');
        let measured: f64 = words.next().unwrap_or("0").parse().unwrap_or(0.0);
        let computed = num_mod(
            server,
            &format!(
                "local T=mod('threat') local r='{armor}'~='' and T.resistances(prototypes.item['{armor}']) or {{}} rcon.print(T.unit_dps(prototypes.entity['{enemy}'],r,true))"
            ),
        )
        .await?;
        println!(
            "bites {enemy} {armor}: measured {measured:.2} a second, read {computed:.2}; {got}"
        );
        // (A worm's spits come at uneven times that no prototype field tells: a wider margin for it.)
        let margin = if enemy.contains("worm") { 0.4 } else { 0.2 };
        if measured <= 0.0 || (computed - measured).abs() > margin * measured {
            wrong.push(format!(
                "{enemy} {armor}: measured {measured:.1}, read {computed:.1}"
            ));
        }
    }
    check!("defense/bites", wrong.is_empty(), "{wrong:?}");
    // The modifier goes in before the resistances: a medium spit (1 x 24) on a flat 3 and 20% lands as (24 - 3) x 0.8.
    let flat_hit = num_mod(
        server,
        "local T=mod('threat') rcon.print(T.per_shot(T.bite(prototypes.entity['medium-spitter']),T.resistances(prototypes.entity['artillery-turret'])))",
    )
    .await?;
    check!(
        "defense/bites",
        (flat_hit - 16.8).abs() < 0.01,
        "a flat resistance bites the hit after the modifier: {flat_hit}"
    );
    // The one that matters most of a small biter and a medium spitter, as near each, is the spitter.
    let first = modl(
        server,
        "local T=mod('threat') local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
         local l={s.create_entity{name='small-biter',position={8,0},force='enemy'},s.create_entity{name='medium-spitter',position={-8,0},force='enemy'}} \
         local best=T.priority(l,{x=0,y=0},{}) rcon.print(best.name)",
    )
    .await?;
    check_eq!(
        "defense/bites",
        first.trim(),
        "medium-spitter",
        "the target picked"
    );
    // A tank's cannon with a shell that carries farther (the ammo's range modifier): the reach asked of it is the shell's, and it
    // fires at what stands between the cannon's own range and that.
    let reach = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local s=e.surface for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
         local tank=s.create_entity{name='tank',position={0,20},force='player'} tank.get_fuel_inventory().insert{name='coal',count=20} \
         tank.get_inventory(defines.inventory.car_ammo).insert{name='cannon-shell',count=50} tank.set_driver(e) storage.tank=tank \
         local ap=prototypes.item['tank-cannon'].attack_parameters local range=mod('engineer').vehicle_range(tank) \
         storage.far=s.create_entity{name='behemoth-biter',position={ap.range*1.15,20},force='enemy'} storage.far.disabled_by_script=true \
         rcon.print(range..' '..ap.range)",
    )
    .await?;
    let mut words = reach
        .split_whitespace()
        .filter_map(|w| w.parse::<f64>().ok());
    let (range, own) = (words.next().unwrap_or(0.0), words.next().unwrap_or(0.0));
    check!(
        "defense/bites",
        (range - own * 1.25).abs() < 0.01,
        "a cannon shell carries a quarter farther: {reach}"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let hurt = server
        .mod_lua("local f=storage.far rcon.print(f.valid and f.max_health-f.health or 100000)")
        .await?;
    check!(
        "defense/bites",
        hurt.trim().parse::<f64>().unwrap_or(0.0) > 0.0,
        "it fires at what only the shell reaches: {hurt}"
    );
    // A turret put up after the biters left gets what the wave asks: ten medium biters take 208 piercing rounds (75 health, 3.6 a
    // round through them), half again over, in magazines of 10: 32 for one turret.
    let loaded = modl(
        server,
        "local T=mod('threat') local e=storage.engineers[0].entity local wave={n=10,entries={T.entry(prototypes.entity['medium-biter'],10)}} \
         rcon.print((mod('defense_ammo').ammo_for(e,'piercing-rounds-magazine','gun-turret',{x=40,y=-40},1,wave)))",
    )
    .await?;
    check_eq!(
        "defense/bites",
        loaded.trim(),
        "32",
        "magazines for the wave"
    );
    // A powered laser turret and a loaded gun turret defend a spot, an empty gun turret doesn't.
    server
        .lua(
            "local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{position={30,40},radius=20,force='player'}) do x.destroy() end \
             s.create_entity{name='electric-energy-interface',position={30,46},force='player'} s.create_entity{name='substation',position={33,43},force='player'} \
             s.create_entity{name='laser-turret',position={30,40},force='player'} s.create_entity{name='gun-turret',position={26,40},force='player'}.insert{name='firearm-magazine',count=5} \
             s.create_entity{name='gun-turret',position={34,40},force='player'} rcon.print(1)",
        )
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let cover = modl(
        server,
        "local e=storage.engineers[0].entity rcon.print(mod('defense').loaded_turrets_near(e,{x=30,y=40}))",
    )
    .await?;
    check_eq!(
        "defense/bites",
        cover.trim(),
        "2",
        "turrets that can defend"
    );
    // Which gun is better is one figure: a submachine gun with piercing magazines does 36 a second to a medium biter (8 - 4, less 10%,
    // ten times a second), and a rocket does a small biter no more than it has.
    let guns = modl(
        server,
        "local T,A=mod('threat'),mod('arms') local f=storage.engineers[0].entity.force local m={T.entry(prototypes.entity['medium-biter'],1)} local s={T.entry(prototypes.entity['small-biter'],1)} \
         rcon.print(string.format('%.1f %.1f', A.gun_value(f,'submachine-gun',m,'piercing-rounds-magazine'), A.gun_value(f,'rocket-launcher',s,'rocket')))",
    )
    .await?;
    check_eq!("defense/bites", guns.trim(), "36.0 15.0", "gun values");
    // An attack a quarter of an hour old is still the one fortify faces (it counts its wave for half an hour).
    server
        .mod_lua(
            "local r=storage.engineers[0] for _,x in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do x.destroy() end \
             r.entity.teleport({-20,-20}) r.entity.insert{name='gun-turret',count=4} r.entity.insert{name='firearm-magazine',count=40} \
             r.defense=r.defense or {} r.defense.worst=nil r.defense.last={attackers=3,tick=game.tick-15*3600,position={x=60,y=-20}} rcon.print(1)",
        )
        .await?;
    let ring = tool(
        &feed,
        "fortify",
        json!({"x": -20, "y": -20, "radius": 8, "walls": false}),
    )
    .await?;
    check_eq!(
        "defense/bites",
        ring["layout"]["facing_threat"],
        json!(true),
        "it faces the attack: {ring}"
    );
    Ok(())
}
