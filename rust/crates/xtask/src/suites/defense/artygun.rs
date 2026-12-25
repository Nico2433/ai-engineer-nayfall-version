use super::*;

/// A scene of `guns`.
pub(crate) struct Case {
    pub(crate) name: &'static str,
    pack: &'static str,
    chest: &'static str,
    world: String,
    calls: Vec<(&'static str, Value)>,
    nests: u32,
}
/// The scenes, in the order they run: what `SCENE` takes a part of a name of.
pub(crate) fn scenes() -> Vec<Case> {
    const TURRETS: &str = "for i=1,%N do local t=s.create_entity{name='gun-turret',position={20+(i-2)*6,-8},force='player'} t.insert{name='firearm-magazine',count=20} end";
    const GUN: &str = "storage.gun=s.create_entity{name='artillery-turret',position={20.5,0.5},force='player'} storage.gun.insert{name='artillery-shell',count=1}";
    let fire = json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0});
    vec![
        // (The whole group falls, not one flare's worth; the shells come from the chest.)
        Case {
            name: "defended and nearly empty",
            pack: "",
            chest: "{'artillery-shell',60}",
            world: format!("{GUN} {}", TURRETS.replace("%N", "3")),
            calls: vec![("defense", fire.clone())],
            nests: 4,
        },
        // (The walls end far from the gun, placed empty: it goes back to load it.)
        Case {
            name: "placed behind walls",
            pack: "{'artillery-turret',1},{'artillery-shell',60},{'gun-turret',14},{'firearm-magazine',400},{'stone-wall',400}",
            chest: "",
            world: String::new(),
            calls: vec![("defense", fire.clone())],
            nests: 4,
        },
        Case {
            name: "two turrets stand, none in the pack",
            pack: "{'artillery-shell',60}",
            chest: "",
            world: format!("{GUN} {}", TURRETS.replace("%N", "2")),
            calls: vec![("defense", fire.clone())],
            nests: 4,
        },
        // (A shell takes a whole slot of the chest: 20 leave room for the rest.)
        Case {
            name: "a fortified artillery at a place, then a clear",
            pack: "",
            chest: "{'artillery-turret',1},{'artillery-shell',20},{'gun-turret',14},{'firearm-magazine',400},{'stone-wall',200}",
            world: String::new(),
            calls: vec![
                ("fortify", json!({"x": 32, "y": 0, "artillery": true})),
                ("clear", json!({"x": 32, "y": 0, "radius": 400})),
            ],
            nests: 4,
        },
        // (More shells than slots, one to a slot: the turrets and walls still fit in the pack. The gun is fed from the pack until all fall.)
        Case {
            name: "a big base, shells for every slot",
            pack: "{'artillery-shell',75}",
            chest: "{'artillery-turret',1},{'artillery-shell',30},{'gun-turret',14},{'firearm-magazine',400},{'stone-wall',200}",
            world: String::new(),
            calls: vec![("defense", fire.clone())],
            nests: 40,
        },
        Case {
            name: "one nest of medium biters",
            pack: "{'artillery-shell',10}",
            chest: "{'artillery-turret',1},{'gun-turret',14},{'firearm-magazine',400},{'stone-wall',200}",
            world: "game.forces.enemy.set_evolution_factor(0.5,s)".into(),
            calls: vec![("defense", fire.clone())],
            nests: 1,
        },
        Case {
            name: "a big base cleared from a fortified artillery",
            pack: "{'artillery-shell',24}",
            chest: "{'artillery-turret',1},{'artillery-shell',36},{'gun-turret',14},{'firearm-magazine',400},{'stone-wall',200}",
            world: String::new(),
            calls: vec![
                ("fortify", json!({"x": 32, "y": 0, "artillery": true})),
                ("clear", json!({"x": 32, "y": 0, "radius": 400})),
            ],
            nests: 40,
        },
    ]
}

/// The artillery tool's own call, as a model makes it, in the states a base is really in (`CASE=artyhold VA=gun`, from the third audit of
/// 0.2.80): guns that turrets already defend and that are nearly empty beside a full chest, a gun just placed behind walls that end far from
/// it, two standing turrets and none in the pack, and a fortified artillery at the place the owner names, cleared from there.
pub(super) async fn guns(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-artygun"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(420, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.forces.player.chart(game.surfaces[1],{{-200,-200},{400,200}}) rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let cases = scenes();
    // (`SCENE=part of a name`: only those, to repeat a fight whose end varies.)
    let names: Vec<&str> = cases.iter().map(|c| c.name).collect();
    let only = crate::case::filter_part("SCENE", &names)?;
    // (`VARY=n`: the nests a little elsewhere; the same scene alone ends the same way every time.)
    let vary = crate::suites::util::env_num("VARY", 0.0) as u32;
    for case in cases.into_iter().filter(|c| only.picks(c.name)) {
        server
            .lua(&format!(
                "local s=game.surfaces[1] local e={E} game.speed=1 \
                 for _,x in pairs(s.find_entities_filtered{{force={{'enemy','player'}}}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health e.insert{{name='submachine-gun',count=1}} e.insert{{name='firearm-magazine',count=100}} \
                 for _,i in ipairs({{{}}}) do e.insert{{name=i[1],count=i[2]}} end \
                 storage.chest=s.create_entity{{name='steel-chest',position={{6.5,6.5}},force='player'}} \
                 for _,i in ipairs({{{}}}) do storage.chest.insert{{name=i[1],count=i[2]}} end {} \
                 storage.nest={{}} for i=0,{}-1 do storage.nest[#storage.nest+1]=s.create_entity{{name='biter-spawner',position={{300+{}+math.floor(i/8)*10,-8+{}+(i%8)*9}},force='enemy'}} end rcon.print(1)",
                case.pack, case.chest, case.world, case.nests, vary % 5 * 4, vary % 7 * 3
            ))
            .await?;
        modl(
            server,
            "local r=storage.engineers[0] r.defense=nil mod('memory').designate(r, game.surfaces[1].find_entities_filtered{name='steel-chest'}[1], 'kit') rcon.print(1)",
        )
        .await?;
        set_kit(server, false).await?;
        let mut ends = vec![];
        for (tool, args) in case.calls {
            let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
            let r = feed.game.tool(tool, args).await?;
            println!("guns| {} | {tool}: {} {}", case.name, r.result, r.error);
            check!(
                "defense/guns",
                r.ok,
                "{}: {tool} starts: {}",
                case.name,
                r.error
            );
            server.lua("game.speed=8 rcon.print(1)").await?;
            feed.until(server, case.name, 900.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await?;
            server.lua("game.speed=1 rcon.print(1)").await?;
            check!(
                "defense/guns",
                feed.count("job_failed") == failed,
                "{}: {tool} didn't fail: {:?}",
                case.name,
                feed.of("job_failed").last().map(|e| e["data"].to_string())
            );
            let end = feed
                .of("job_done")
                .last()
                .map(|e| e["data"]["result"].clone())
                .unwrap_or_default();
            println!("guns| {} | {tool} ended: {end}", case.name);
            ends.push(end);
        }
        let m = server
            .lua("local s=game.surfaces[1] local left=0 for _,n in ipairs(storage.nest) do if n.valid then left=left+1 end end local g=s.find_entities_filtered{type='artillery-turret'}[1] \
                  local held=0 for _,t in ipairs(g and s.find_entities_filtered{type='ammo-turret',position=g.position,radius=25} or {}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then held=held+1 end end \
                  rcon.print(helpers.table_to_json({left=left,flares=#s.find_entities_filtered{name='artillery-flare'},held=held,x=g and g.position.x or -999,y=g and g.position.y or -999}))")
            .await?;
        let m: Value = serde_json::from_str(&m).map_err(|e| format!("{e}: {m}"))?;
        println!("guns| {} | {m}", case.name);
        check!(
            "defense/guns",
            m["left"] == 0 && m["flares"] == 0 && m["held"].as_i64().unwrap_or(0) >= 2,
            "{}: every nest of the group is gone, with loaded turrets round the gun: {m} {}",
            case.name,
            ends.last().cloned().unwrap_or_default()
        );
        // (As many turrets as the nests can send units: all there are for forty nests, not for one.)
        // (A `fortify` asked for first places them itself, and the `clear` after it then has none to report.)
        let built = ends.iter().rev().find_map(|e| {
            e["held"]["turrets_loaded"]
                .as_i64()
                .or_else(|| e["turrets_loaded"].as_i64())
        });
        if built.is_none() && (case.nests == 1 || case.nests == 40) {
            let what = format!("guns: the turret count of {}", case.name);
            crate::case::skip(&what, "the job's end reports no loaded turrets");
        }
        if let Some(n) = built.filter(|_| case.nests == 1 || case.nests == 40) {
            check!(
                "defense/guns",
                if case.nests == 1 { n <= 5 } else { n >= 8 },
                "{}: {n} turrets for {} nests",
                case.name,
                case.nests
            );
        }
        if ends.len() == 2 {
            let (x, y) = (
                m["x"].as_f64().unwrap_or(0.0),
                m["y"].as_f64().unwrap_or(0.0),
            );
            check!(
                "defense/guns",
                (x - 32.0).hypot(y) <= 8.0
                    && ends[0]["artillery"]["shells"].as_i64().unwrap_or(0) > 0,
                "{}: the gun stands loaded at the place named: {m} {}",
                case.name,
                ends[0]
            );
        }
    }
    if !only.all() {
        return Ok(());
    }
    // The owner's own message names the chest the things are in and the place (a small model fortified the chest, two times of three): each
    // point says what stands there, and the chest as the place to hold is asked about once.
    let text = modl(
        server,
        "rcon.print(mod('marks').annotate(0, 0, 'place it there, the things are in [gps=6.5,6.5,nauvis] [gps=60,40,nauvis]'))",
    )
    .await?;
    println!("guns| message: {text}");
    check!(
        "defense/guns",
        text.contains("(6.5,6.5) [1 of your chests]") && text.trim_end().ends_with("(60,40)"),
        "the links of a message say what stands there: {text}"
    );
    let at_chest = json!({"x": 6.5, "y": 6.5, "walls": false});
    let told = feed.game.tool("fortify", at_chest.clone()).await?;
    let again = feed.game.tool("fortify", at_chest).await?;
    println!("guns| told: {} | again: {}", told.error, again.error);
    check!(
        "defense/guns",
        !told.ok
            && told.error.contains("fortify with x 60 y 40")
            && !again.error.contains("Not started"),
        "the other point is named once, and the second call is done as asked: {} / {}",
        told.error,
        again.error
    );
    feed.game.tool("stop", json!({})).await?;
    // The way back to the empty gun is closed for a while (a counterattack, here a ring of water, and worms to fire at, which send nobody): the walk is tried again, and the shells of the
    // pack go in (it gave the gun up after one failed walk and said the shells had run out, with 60 in its pack).
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force={{'enemy','player'}}}}) do if x.valid and x.type~='character' then x.destroy() end end \
             e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='artillery-shell',count=90}} storage.gun=s.create_entity{{name='artillery-turret',position={{3.5,0.5}},force='player'}} storage.gun.insert{{name='artillery-shell',count=10}} \
             storage.nest={{}} for i=0,39 do storage.nest[#storage.nest+1]=s.create_entity{{name='small-worm-turret',position={{300+math.floor(i/8)*20,-60+(i%8)*20}},force='enemy'}} end rcon.print(1)"
        ))
        .await?;
    let ended = feed.count("job_done") + feed.count("job_failed");
    let shut = feed
        .game
        .tool("defense", json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0, "hold": false, "force": true}))
        .await?;
    check!("defense/guns", shut.ok, "it fires: {}", shut.error);
    let mut kind = String::new();
    for _ in 0..60 {
        kind = modl(
            server,
            "local j=storage.engineers[0].job rcon.print(j and j.kind or 'none')",
        )
        .await?;
        if kind.trim() == "volley" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    check!(
        "defense/guns",
        kind.trim() == "volley",
        "the volley runs: {kind}"
    );
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.teleport({{-40,0}}) storage.gun.get_inventory(defines.inventory.turret_ammo).clear() local ring={{}} \
             for x=-46,-34 do for y=-6,6 do if math.max(math.abs(x+40),math.abs(y))>=4 then ring[#ring+1]={{name='water',position={{x,y}}}} end end end \
             storage.was=s.get_tile(-40,0).name storage.ring=ring s.set_tiles(ring) game.speed=4 rcon.print(#storage.ring)"
        ))
        .await?;
    let mut missed = String::new();
    for _ in 0..120 {
        missed = modl(server, "local j=storage.engineers[0].job local n=0 for _,m in pairs(j and j.missed or {}) do n=n+m.n end rcon.print(j and (j.kind..' '..n) or 'ended')").await?;
        if missed.trim() != "volley 0" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    server
        .lua("for _,t in ipairs(storage.ring) do t.name=storage.was end game.surfaces[1].set_tiles(storage.ring) rcon.print(1)")
        .await?;
    feed.poll().await?;
    check!(
        "defense/guns",
        missed.trim() == "volley 1",
        "one walk to the gun failed, and the volley goes on: {missed} {:?}",
        feed.of("job_done").last().map(|e| e["data"].to_string())
    );
    feed.until(server, "the way back opens", 300.0, |f| {
        f.count("job_done") + f.count("job_failed") > ended
    })
    .await?;
    let m = server
        .lua("game.speed=1 local n=0 for _,x in ipairs(storage.nest) do if x.valid then n=n+1 end end rcon.print(n)")
        .await?;
    println!("guns| the way back closed for a while: {missed} then {m} nests left");
    check!(
        "defense/guns",
        m.trim() == "0",
        "the gun is fed again and the group falls: {m} left, {:?}",
        feed.of("job_done").last().map(|e| e["data"].to_string())
    );
    server.lua("storage.gun.destroy() rcon.print(1)").await?;
    // The body vanishes while the guns are aimed (a script takes it, no death): they go back to firing by themselves.
    server
        .lua("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end storage.gun=s.create_entity{name='artillery-turret',position={-40.5,-40.5},force='player'} storage.gun.insert{name='artillery-shell',count=10} s.create_entity{name='biter-spawner',position={300,0},force='enemy'} rcon.print(1)")
        .await?;
    let fired = feed
        .game
        .tool("defense", json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0, "hold": false, "force": true}))
        .await?;
    check!("defense/guns", fired.ok, "it fires: {}", fired.error);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let aimed = server
        .lua("rcon.print(tostring(storage.gun.artillery_auto_targeting))")
        .await?;
    server.lua(&format!("{E}.destroy() rcon.print(1)")).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let back = server
        .lua("rcon.print(tostring(storage.gun.artillery_auto_targeting))")
        .await?;
    check!(
        "defense/guns",
        aimed.trim() == "false" && back.trim() == "true",
        "the gun's mode comes back with the new body: {aimed} then {back}"
    );
    Ok(())
}
