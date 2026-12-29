use super::*;

pub(super) async fn num_mod(server: &Server, code: &str) -> R<f64> {
    Ok(number(&server.mod_lua(code).await?))
}

/// Acid fights, measured every half second: how much it moves, how long it stands slowed or on a puddle, the damage it takes.
pub(super) struct Acid {
    alive_for: f64,
    walked: f64,
    still_ticks: f64,
    slowed: u32,
    puddle: u32,
    damage: f64,
    left: f64,
}

pub(super) async fn acid_fight(
    server: &Server,
    enemy: &str,
    start: u32,
    refill: u32,
    seconds: u32,
) -> R<Acid> {
    // (A fight before may have killed it: a new body for the same engineer.)
    if num(
        server,
        &format!("local e={E} rcon.print(e and e.valid and 1 or 0)"),
    )
    .await?
        == 0.0
    {
        server
            .game("defense-test")
            .test_spawn(Some((-150.0, -150.0)), None, None)
            .await?;
    }
    server.mod_lua("local r=storage.engineers[0] r.corpse=nil r.job=nil for _,c in pairs(game.surfaces[1].find_entities_filtered{type='character-corpse'}) do c.destroy() end for _,f in pairs(game.surfaces[1].find_entities_filtered{type='fire'}) do f.destroy() end rcon.print(1)").await?;
    stage(
        server,
        (-150.0, -150.0),
        "{'submachine-gun',1},{'firearm-magazine',200}",
    )
    .await?;
    // (Lua that tops the spitters round `e` up to `n`.)
    let fill = |n: u32| {
        format!(
            "local s=game.surfaces[1] local have=#s.find_entities_filtered{{name='{enemy}'}} for i=have+1,{n} do local u=s.create_entity{{name='{enemy}',position={{e.position.x+14+(i%3),e.position.y+i*2-7}},force='enemy'}} if u.commandable then u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end end"
        )
    };
    server
        .lua(&format!("local e={E} {} rcon.print(1)", fill(start)))
        .await?;
    server
        .lua(&format!("local e={E} e.damage(2,game.forces.enemy,'physical',game.surfaces[1].find_entities_filtered{{name='{enemy}'}}[1]) rcon.print(1)"))
        .await?;
    // Refilled every half second for the first three quarters of the fight, by the game's own ticks: from the test's side it came
    // whenever a poll got through, so round wherever the engineer had got to by then.
    // Every tick: how long it stays put with a spitter in range or acid under its feet. (Samples half a second apart can't tell:
    // kiting doubles back on itself when it changes side, and walks slowly while firing with acid on it.)
    server
        .lua(&format!(
            "storage.still={{now=0,longest=0,t=0}} script.on_nth_tick(1,function() local a=storage.still local e={E} if not (e and e.valid) then return end \
             a.t=a.t+1 if a.t%30==0 and a.t<={until} then {fill} end \
             local p,l=e.position,a.last a.last={{x=p.x,y=p.y}} \
             if l and math.abs(p.x-l.x)+math.abs(p.y-l.y)<0.01 and (e.surface.count_entities_filtered{{name='{enemy}',position=p,radius=28}}>0 \
             or e.surface.count_entities_filtered{{type='fire',position=p,radius=1.2}}>0) then a.now=a.now+1 a.longest=math.max(a.longest,a.now) else a.now=0 end end) rcon.print(1)",
            until = seconds * 45,
            fill = fill(refill),
        ))
        .await?;
    let mut a = Acid {
        alive_for: 0.0,
        walked: 0.0,
        still_ticks: 0.0,
        slowed: 0,
        puddle: 0,
        damage: 0.0,
        left: 0.0,
    };
    let (mut last, mut health): (Option<(f64, f64)>, f64) = (None, 250.0);
    // (Sampled by game time: a busy PC runs fewer ticks to the second.)
    let began = tick(server).await?;
    for n in 0..seconds * 2 {
        wait_ticks(server, 30).await?;
        let r = server
            .lua_json(&format!(
                "local e={E} if not (e and e.valid) then rcon.print('{{}}') return end local s=e.surface \
                 rcon.print(helpers.table_to_json({{t=game.tick,x=e.position.x,y=e.position.y,h=e.health,slow=(e.stickers~=nil and #e.stickers>0),\
                 fire=#s.find_entities_filtered{{type='fire',position=e.position,radius=1.2}},left=#s.find_entities_filtered{{name='{enemy}',position=e.position,radius=45}}}}))"
            ))
            .await?;
        if r.get("x").is_none() {
            a.damage += health;
            break;
        }
        let f = |k: &str| r[k].as_f64().unwrap_or(0.0);
        a.alive_for = (f("t") - began as f64) / 60.0;
        a.damage += (health - f("h")).max(0.0);
        health = f("h");
        a.left = f("left");
        let now = (f("x"), f("y"));
        if let Some(l) = last
            && a.left > 0.0
        {
            let step = ((now.0 - l.0).powi(2) + (now.1 - l.1).powi(2)).sqrt();
            a.walked += step;
        }
        last = Some(now);
        a.slowed += u32::from(r["slow"] == json!(true));
        a.puddle += u32::from(f("fire") > 0.0);
        if a.left == 0.0 && (refill == 0 || n >= seconds * 3 / 2) {
            break;
        }
    }
    a.still_ticks = num(
        server,
        "script.on_nth_tick(1,nil) rcon.print(storage.still.longest)",
    )
    .await?;
    println!(
        "acid {enemy} x{start}: alive {:.1} s, walked {:.1}, longest still {} ticks, samples with acid stuck on it {}, puddle samples {}, damage {:.0}, left {:.0}",
        a.alive_for, a.walked, a.still_ticks, a.slowed, a.puddle, a.damage, a.left
    );
    Ok(a)
}

/// Acid already lying to both sides, where it strafes, and nothing that spits (the spitter is switched off): whether it walks into
/// it is its own doing. In the fights below the acid mostly lands where it stands, against spitters only there, so they can't tell
/// a dodge from none for sure.
async fn lying(server: &Server) -> R<()> {
    stage(
        server,
        (-150.0, -150.0),
        "{'submachine-gun',1},{'firearm-magazine',200}",
    )
    .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,f in pairs(s.find_entities_filtered{{type='fire'}}) do f.destroy() end \
             for _,dy in ipairs({{-5,5}}) do for dx=-2,2 do s.create_entity{{name='acid-splash-fire-spitter-medium',position={{e.position.x+dx,e.position.y+dy}},force='enemy'}} end end \
             local u=s.create_entity{{name='medium-spitter',position={{e.position.x+16,e.position.y}},force='enemy'}} u.disabled_by_script=true u.destructible=false \
             storage.lying={{inside=0,walked=0}} script.on_nth_tick(1,function() local a=storage.lying if not (e and e.valid) then return end \
             local p,l=e.position,a.last a.last={{x=p.x,y=p.y}} if l then a.walked=a.walked+((p.x-l.x)^2+(p.y-l.y)^2)^0.5 end \
             if e.surface.count_entities_filtered{{type='fire',position=p,radius=1.6}}>0 then a.inside=a.inside+1 end end) \
             e.damage(2,game.forces.enemy,'physical',u) rcon.print(1)"
        ))
        .await?;
    wait_ticks(server, 600).await?;
    let r = server
        .lua_json("script.on_nth_tick(1,nil) local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end rcon.print(helpers.table_to_json({inside=storage.lying.inside,walked=storage.lying.walked}))")
        .await?;
    let (inside, walked) = (
        r["inside"].as_f64().unwrap_or(-1.0),
        r["walked"].as_f64().unwrap_or(0.0),
    );
    println!("acid lying: {inside} ticks in it, walked {walked:.1}");
    // (0 and 90 tiles. Seeing no puddles: 261 ticks.)
    check!(
        "defense/acid",
        (0.0..=30.0).contains(&inside) && walked >= 40.0,
        "it strafes and keeps out of acid already lying there: {inside} ticks in it, walked {walked:.1}"
    );
    Ok(())
}

/// Spitters and a worm: it never stands still, keeps off the puddles, and lives through seven big spitters.
pub(super) async fn acid(server: &Server) -> R<()> {
    lying(server).await?;
    let spit = acid_fight(server, "medium-spitter", 4, 3, 16).await?;
    let worm = acid_fight(server, "medium-worm-turret", 1, 1, 16).await?;
    let many = acid_fight(server, "big-spitter", 7, 6, 24).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    for (name, a) in [
        ("spitters", &spit),
        ("worm", &worm),
        ("big spitters", &many),
    ] {
        check!(
            "defense/acid",
            a.still_ticks < 30.0,
            "{name}: it never stands for half a second (longest still {} ticks)",
            a.still_ticks
        );
    }
    // (Before the dodge: 26-131 damage and 2-9 puddle samples against spitters, 220-250 and 5-7 against the worm, dead in 3.5 s
    // against the big ones.)
    check!(
        "defense/acid",
        spit.puddle <= 3 && spit.damage <= 80.0,
        "spitters: puddle samples {}, damage {}",
        spit.puddle,
        spit.damage
    );
    check!(
        "defense/acid",
        worm.puddle <= 6 && worm.damage < 250.0,
        "worm: puddle samples {}, damage {} (under 250: it lives)",
        worm.puddle,
        worm.damage
    );
    check!(
        "defense/acid",
        many.alive_for >= 12.0 && many.damage < 250.0,
        "seven big spitters: alive {} s, damage {} (under 250: it lives)",
        many.alive_for,
        many.damage
    );
    Ok(())
}
