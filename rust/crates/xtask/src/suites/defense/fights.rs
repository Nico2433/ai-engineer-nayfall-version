use super::*;

/// A clear area of its own, the engineer at `at` with these items (and heavy armor), no enemies, no kit, reaction forgotten.
pub(super) async fn stage(server: &Server, at: (f64, f64), items: &str) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local e={E} for _,x in pairs(s.find_entities_filtered{{position={{{x},{y}}},radius=45,force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end e.clear_items_inside() e.teleport({{{x},{y}}}) e.health=e.max_health e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)",
            x = at.0,
            y = at.1
        ))
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.deaths=nil r.defense.hit_told=nil r.defense.kit_on=false rcon.print(1)")
        .await?;
    Ok(())
}

/// What one run of an attack looked like, sampled every half second.
pub(super) struct Run {
    walked: f64,
    mean: f64,
    min: f64,
    moving_shots: f64,
    health: f64,
    left: f64,
}

/// `refill`: keeps that many of them alive (spawned 14 tiles off) for the first 3/4 of the time, so the fight lasts.
pub(super) async fn watch(server: &Server, enemy: &str, seconds: u32, refill: u32) -> R<Run> {
    let mut run = Run {
        walked: 0.0,
        mean: 0.0,
        min: 1e9,
        moving_shots: 0.0,
        health: 0.0,
        left: 0.0,
    };
    let (mut samples, mut last): (f64, Option<(f64, f64, f64)>) = (0.0, None);
    for n in 0..seconds * 2 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        if refill > 0 && n < seconds * 3 / 2 {
            server
                .lua(&format!(
                    "local s=game.surfaces[1] local e={E} local have=#s.find_entities_filtered{{name='{enemy}'}} for i=have+1,{refill} do local u=s.create_entity{{name='{enemy}',position={{e.position.x+15,e.position.y+i*2-5}},force='enemy'}} if u.commandable then u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end end rcon.print(1)"
                ))
                .await?;
        }
        let r = server
            .lua_json(&format!(
                "local e={E} local a=e.get_inventory(defines.inventory.character_ammo)[1] local n=-1 local left=0 \
                 for _,u in pairs(game.surfaces[1].find_entities_filtered{{name='{enemy}'}}) do left=left+1 local d=math.sqrt((u.position.x-e.position.x)^2+(u.position.y-e.position.y)^2) if n<0 or d<n then n=d end end \
                 rcon.print(helpers.table_to_json({{x=e.position.x,y=e.position.y,d=n,left=left,h=e.health,ammo=a.valid_for_read and ((a.count-1)*10+a.ammo) or 0}}))"
            ))
            .await?;
        let f = |k: &str| r[k].as_f64().unwrap_or(0.0);
        let now = (f("x"), f("y"), f("ammo"));
        if let Some(l) = last {
            let step = ((now.0 - l.0).powi(2) + (now.1 - l.1).powi(2)).sqrt();
            run.walked += step;
            if step > 0.2 && l.2 > now.2 {
                run.moving_shots += l.2 - now.2;
            }
        }
        last = Some(now);
        if f("d") >= 0.0 {
            run.mean += f("d");
            run.min = run.min.min(f("d"));
            samples += 1.0;
        }
        run.health = f("h");
        run.left = f("left");
        if run.left == 0.0 && (refill == 0 || n >= seconds * 3 / 2) {
            break;
        }
    }
    run.mean /= samples.max(1.0);
    println!(
        "against {enemy}: walked {:.1} tiles, nearest mean {:.1} min {:.1}, bullets fired while moving {:.0}, health {:.0}, left {:.0}",
        run.walked, run.mean, run.min, run.moving_shots, run.health, run.left
    );
    Ok(run)
}

pub(super) const SMG: &str = "{'submachine-gun',1},{'piercing-rounds-magazine',100}";

/// Against enemies that shoot from afar (spitters) or don't move (a worm): it keeps about its gun's reach (18) and shoots while it
/// walks.
/// A fight before may have killed the engineer: a new body for the same one.
pub(super) async fn revive(server: &Server) -> R<()> {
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
    Ok(())
}

pub(super) async fn kiting(server: &Server) -> R<()> {
    revive(server).await?;
    let at = (-150.0, -150.0);
    stage(server, at, "{'submachine-gun',1},{'firearm-magazine',200}").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for i=1,4 do local u=s.create_entity{{name='medium-spitter',position={{e.position.x+14+(i%4),e.position.y+i*1.5-10}},force='enemy'}} \
             u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end e.damage(2,game.forces.enemy,'physical',s.find_entities_filtered{{name='medium-spitter'}}[1]) rcon.print(1)"
        ))
        .await?;
    let r = watch(server, "medium-spitter", 14, 3).await?;
    check!(
        "defense/kiting",
        r.left == 0.0,
        "it kills the spitters while moving ({} left)",
        r.left
    );
    check!(
        "defense/kiting",
        r.walked >= 8.0,
        "it moves: {:.1} tiles",
        r.walked
    );
    check!(
        "defense/kiting",
        r.mean >= 11.0 && r.mean <= 20.0,
        "it keeps about its weapon's range: {:.1}",
        r.mean
    );
    check!(
        "defense/kiting",
        r.moving_shots > 0.0,
        "it shoots while it walks"
    );

    stage(server, at, SMG).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local w=s.create_entity{{name='medium-worm-turret',position={{e.position.x+17,e.position.y}},force='enemy'}} e.damage(2,game.forces.enemy,'physical',w) rcon.print(1)"
        ))
        .await?;
    let r = watch(server, "medium-worm-turret", 14, 1).await?;
    check!(
        "defense/kiting-worm",
        r.walked >= 8.0,
        "it moves under a worm's fire: {:.1} tiles",
        r.walked
    );
    check!(
        "defense/kiting-worm",
        r.mean >= 11.0 && r.mean <= 20.0,
        "it keeps about its weapon's range: {:.1}",
        r.mean
    );
    check!(
        "defense/kiting-worm",
        r.moving_shots > 0.0,
        "it shoots while it walks"
    );
    check!("defense/kiting-worm", r.health > 0.0, "and lives");
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// A group coming at an armed engineer on open ground, measured every tick inside the mod (what a half-second sample can't see):
/// when it first moves against when it is first hit, how often it walks while an enemy is within its gun's reach, the distance
/// at the first hit, its longest stand still with an enemy in reach. `ENEMY` (default medium-spitter), `COUNT` (4), `SECONDS` (20).
/// Prints a row per 10 ticks (tick, nearest enemy, walking, health, job) with `TRACE=1`.
pub(super) async fn kite_trace(server: &Server) -> R<()> {
    // (Melee biters outrun the engineer, which then doesn't kite them: the gun's slow-down on the walk counts, so with the force's walking bonus at +600% it is the faster one.)
    if let Some(enemy) = crate::case::selector("ENEMY") {
        let count = crate::suites::util::env_num("COUNT", 4.0) as i32;
        let bonus = crate::suites::util::env_num("BONUS", 0.0);
        return kite_trace_run(server, &enemy, count, bonus).await;
    }
    kite_trace_run(server, "medium-spitter", 6, 0.0).await?;
    kite_trace_run(server, "big-spitter", 10, 0.0).await?;
    kite_trace_run(server, "medium-biter", 8, 6.0).await
}

async fn kite_trace_run(server: &Server, enemy: &str, count: i32, bonus: f64) -> R<()> {
    revive(server).await?;
    let seconds = crate::suites::util::env_num("SECONDS", 20.0) as u32;
    server
        .lua(&format!(
            "game.forces.player.character_running_speed_modifier={bonus} rcon.print(1)"
        ))
        .await?;
    // (No reaction left over from a fight before: the engineer starts idle, `calm_until` forgotten.)
    server
        .mod_lua("local r=storage.engineers[0] r.job=nil r.defense=r.defense or {} r.defense.calm_until=nil r.entity.walking_state={walking=false} rcon.print(1)")
        .await?;
    stage(
        server,
        (-150.0, -150.0),
        "{'submachine-gun',1},{'piercing-rounds-magazine',200}",
    )
    .await?;
    // (What the reaction costs: every call of the evade job's tick, timed.)
    modl(
        server,
            "local K=mod('jobs').kinds.evade \
             if not K.timed then K.timed=K.tick K.acc=helpers.create_profiler(true) K.calls=0 \
             K.tick=function(...) local p=helpers.create_profiler() local a,b=K.timed(...) p.stop() K.acc.add(p) K.calls=K.calls+1 return a,b end end \
             K.acc.reset() K.acc.stop() K.calls=0 rcon.print(1)",
    )
    .await?;
    server
        .mod_lua(
            "storage.kt={rows={},walk=0,near=0,nearwalk=0,still=0,longest=0,ticks=0} script.on_nth_tick(1,function() local k=storage.kt \
             local rec=storage.engineers[0] local e=rec and rec.entity if not (e and e.valid) then return end k.t0=k.t0 or game.tick local p=e.position \
             local n for _,u in pairs(e.surface.find_entities_filtered{position=p,radius=45,force='enemy',type={'unit','turret'}}) do \
             local d=math.sqrt((u.position.x-p.x)^2+(u.position.y-p.y)^2) if not n or d<n then n=d end end \
             local w=e.walking_state.walking k.ticks=k.ticks+1 if w then k.walk=k.walk+1 end \
             if not k.hit and e.health<e.max_health then k.hit=game.tick-k.t0 k.hit_d=n end if not k.move and w then k.move=game.tick-k.t0 end \
             if n and n<=18 then k.near=k.near+1 if w then k.nearwalk=k.nearwalk+1 k.still=0 else k.still=k.still+1 k.longest=math.max(k.longest,k.still) end end \
             if n and (not k.min or n<k.min) then k.min=n end \
             if game.tick%10==0 then k.rows[#k.rows+1]=string.format('%d %.1f %d %d %s %s %s',game.tick-k.t0,n or -1,w and 1 or 0,math.floor(e.health),rec.job and rec.job.kind or '-',rec.job and rec.job.stance or '-',rec.job and rec.job.move and 'move' or 'nomove') end end) rcon.print(1)",
        )
        .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for i=1,{count} do local u=s.create_entity{{name='{enemy}',position={{e.position.x+34+(i%3),e.position.y+i*2-{count}}},force='enemy'}} \
             if u.commandable then u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end end rcon.print(1)"
        ))
        .await?;
    for _ in 0..seconds * 2 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let left = num(
            server,
            &format!("rcon.print(#game.surfaces[1].find_entities_filtered{{name='{enemy}'}})"),
        )
        .await?;
        if left == 0.0 {
            break;
        }
    }
    server
        .lua("game.forces.player.character_running_speed_modifier=0 rcon.print(1)")
        .await?;
    let cost = modl(
        server,
        "local K=mod('jobs').kinds.evade rcon.print(K.calls) rcon.print(K.acc)",
    )
    .await?;
    println!(
        "kitetrace evade.tick: {} calls, total {}",
        cost.lines().next().unwrap_or("?"),
        cost.lines().nth(1).unwrap_or("?")
    );
    let k = server
        .mod_lua_json(
            "script.on_nth_tick(1,nil) local k=storage.kt local e=storage.engineers[0].entity \
             rcon.print(helpers.table_to_json({hit=k.hit or -1,hit_d=k.hit_d or -1,move=k.move or -1,walk=k.walk,ticks=k.ticks,near=k.near,nearwalk=k.nearwalk,\
             longest=k.longest,min=k.min or -1,health=e.valid and e.health or 0,rows=k.rows}))",
        )
        .await?;
    let f = |key: &str| k[key].as_f64().unwrap_or(0.0);
    if crate::case::selector("TRACE").is_some() {
        for row in k["rows"].as_array().into_iter().flatten() {
            println!("trace {}", row.as_str().unwrap_or(""));
        }
    }
    let share = f("nearwalk") / f("near").max(1.0);
    println!(
        "kitetrace {enemy} x{count} (walking bonus {bonus}): first move at tick {}, first hit at tick {} (nearest {:.1}), walking {:.0}% of the ticks with an enemy within 18 ({} of {}), longest stand {} ticks, closest {:.1}, health {:.0}",
        f("move"),
        f("hit"),
        f("hit_d"),
        share * 100.0,
        f("nearwalk"),
        f("near"),
        f("longest"),
        f("min"),
        f("health")
    );
    if crate::case::selector("KITE_REF").is_none() {
        check!(
            "defense/kitetrace",
            f("move") >= 0.0 && (f("hit") < 0.0 || f("move") < f("hit")),
            "it moves away before the first hit (move {}, hit {})",
            f("move"),
            f("hit")
        );
        check!(
            "defense/kitetrace",
            share >= 0.7,
            "it walks most of the time while enemies are in reach: {:.0}%",
            share * 100.0
        );
        check!(
            "defense/kitetrace",
            f("health") > 0.0,
            "and lives: {:.0}",
            f("health")
        );
        check!(
            "defense/kitetrace",
            f("longest") <= 45.0,
            "it never stands long with an enemy in reach: {} ticks",
            f("longest")
        );
    }
    Ok(())
}

/// What `run_from` saw of the flight.
struct Ran {
    /// The nearest it came to `storage.refuge`.
    closest: f64,
    health: f64,
    ran: bool,
    /// The reaction said it was making for that turret.
    headed: bool,
    /// It got to where it was making for by that turret.
    there: bool,
    /// There, the turret was between it and where the biters chased from.
    behind: bool,
    /// The farthest from the turret that point was.
    off: f64,
}

/// Lets `biters` loose and watches until they are dead (30 s at most), `storage.refuge` being the turret that could be run to.
async fn run_from(server: &Server, biters: &str) -> R<Ran> {
    // (An earlier run's reaction may still hold its own answer: only what is chosen from here on counts.)
    let from = num(server, "rcon.print(game.tick)").await?;
    server.lua(biters).await?;
    let mut r = Ran {
        closest: 1e9,
        health: 0.0,
        ran: false,
        headed: false,
        there: false,
        behind: false,
        off: 0.0,
    };
    let mut chased = None;
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        // (The flight keeps the turret it chose, and `at` is where by it: kiting's lean keeps a point only. Answered from the
        // turret: the body, the spot and the biters' middle.)
        let said = modl(server, &format!("local r=storage.engineers[0] local e=r.entity local j=mod('core.job_chain').find(r,function(j) return j.kind=='evade' end) \
            local k,d=j and j.refuge,r.defense and r.defense.refuge local function by(p) return (p.x+150)^2+(p.y+168)^2<9 end \
            local lean=d and d.tick>{from} and by(d.at) and 1 or 0 \
            local t=k and k.tick>{from} and k.turret and k.turret.valid and by(k.turret.position) and k.turret.position \
            local x,y,n=0,0,0 for _,u in ipairs(e.surface.find_entities_filtered{{name='medium-biter'}}) do x,y,n=x+u.position.x,y+u.position.y,n+1 end \
            local p=e.position local o={{j and 1 or 0,lean,t and 1 or 0,n}} \
            if t then for _,v in ipairs({{p.x-t.x,p.y-t.y,k.at.x-t.x,k.at.y-t.y,n>0 and x/n-t.x or 0,n>0 and y/n-t.y or 0}}) do o[#o+1]=v end end \
            rcon.print(table.concat(o,' '))")).await?;
        let v = said
            .split_whitespace()
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("{e}: {said}"))?;
        r.ran |= v[0] == 1.0;
        r.headed |= v[1] == 1.0 || v[2] == 1.0;
        if let [_, _, _, n, px, py, ax, ay, mx, my] = v[..] {
            r.off = r.off.max(ax.hypot(ay));
            // (The side they chase from is where they were when the spot was first seen: faster than it, by the time it is
            // there they are all round.)
            if chased.is_none() && n > 0.0 {
                chased = Some((mx, my));
            }
            // (The first arrival: swarmed afterwards, their middle is by the turret and the spot moves.)
            if !r.there && (px - ax).hypot(py - ay) <= 1.5 {
                r.there = true;
                r.behind =
                    chased.is_some_and(|(x, y)| x * ax + y * ay < 0.0 && x * px + y * py < 0.0);
            }
        }
        let d = num(server, &format!("local e={E} local t=storage.refuge rcon.print(t.valid and math.sqrt((e.position.x-t.position.x)^2+(e.position.y-t.position.y)^2) or -1)")).await?;
        if d >= 0.0 {
            r.closest = r.closest.min(d);
        }
        if num(
            server,
            "rcon.print(#game.surfaces[1].find_entities_filtered{name='medium-biter'})",
        )
        .await?
            == 0.0
        {
            break;
        }
    }
    r.health = num(server, &format!("local e={E} rcon.print(e.health)")).await?;
    Ok(r)
}

/// Against small biters, faster than the engineer on foot: it doesn't run circles. It puts down the turrets it carries, or goes to
/// the loaded one standing near, and lives.
pub(super) async fn chased(server: &Server) -> R<()> {
    let at = (-150.0, -150.0);
    let biters = format!(
        "local s=game.surfaces[1] local e={E} for i=1,8 do local u=s.create_entity{{name='medium-biter',position={{e.position.x+14+i*0.5,e.position.y+i-3}},force='enemy'}} \
         u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(#s.find_entities_filtered{{name='medium-biter'}}) e.damage(2,game.forces.enemy,'physical',s.find_entities_filtered{{name='medium-biter'}}[1])"
    );
    let speeds = server
        .lua(&format!("local e={E} rcon.print(e.character_running_speed..' '..prototypes.entity['medium-biter'].speed)"))
        .await?;
    println!(
        "speed, engineer and medium biter (tiles a tick): {}",
        speeds.trim()
    );
    stage(server, at, &format!("{SMG},{{'gun-turret',2}}")).await?;
    println!("biters spawned: {}", server.lua(&biters).await?.trim());
    let r = watch(server, "medium-biter", 30, 0).await?;
    let turrets = num(
        server,
        &format!("local n=0 for _,t in pairs(game.surfaces[1].find_entities_filtered{{type='ammo-turret',position={{{},{}}},radius=30}}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then n=n+1 end end rcon.print(n)", at.0, at.1),
    )
    .await?;
    check!(
        "defense/chased",
        turrets >= 1.0,
        "it put down loaded turrets it carried: {turrets}"
    );
    check!(
        "defense/chased",
        r.health > 0.0 && r.left == 0.0,
        "it survives and the biters die: health {}, left {}",
        r.health,
        r.left
    );

    stage(server, at, SMG).await?;
    // (The turret stands north: biters come from the east, so running straight away from them does not lead to it.)
    server
        .lua("local s=game.surfaces[1] local t=s.create_entity{name='gun-turret',position={-150,-168},force='player'} t.insert{name='firearm-magazine',count=40} storage.refuge=t rcon.print(1)")
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.built=r.built or {} local t=game.surfaces[1].find_entities_filtered{type='ammo-turret',position={-150,-168},radius=2}[1] r.built[t.unit_number]=t rcon.print(1)")
        .await?;
    // (A turret at its own strength has them dead before the body is round it: six tenths of it, for this run alone.)
    server
        .lua("game.forces.player.set_turret_attack_modifier('gun-turret',-0.4) rcon.print(1)")
        .await?;
    let f = run_from(server, &biters).await?;
    server
        .lua("game.forces.player.set_turret_attack_modifier('gun-turret',0) rcon.print(1)")
        .await?;
    println!(
        "to the standing turret: closest {:.1} tiles (started 18), health {:.0}, made for it: {}, got there: {}, behind it: {}, the spot {:.1} from it",
        f.closest, f.health, f.headed, f.there, f.behind, f.off
    );
    // (How near it comes can't tell heading there from kiting past it: what the reaction says it makes for does.)
    check!(
        "defense/chased",
        f.ran && f.headed,
        "it makes for its loaded turret (18 away): ran {}, closest {:.1}",
        f.ran,
        f.closest
    );
    // (Behind it, seen from what chases: they pass the turret to get at it. 4 tiles out, or 2 more to a free place.)
    check!(
        "defense/chased",
        f.there && f.behind && f.off <= 6.0,
        "it gets to the far side of the turret from the biters: there {}, behind {}, the spot {:.1} from it",
        f.there,
        f.behind,
        f.off
    );
    check!("defense/chased", f.health > 0.0, "and survives");

    // (The same turret with nothing to fire is no refuge.)
    stage(server, at, SMG).await?;
    server
        .lua("local s=game.surfaces[1] storage.refuge=s.create_entity{name='gun-turret',position={-150,-168},force='player'} rcon.print(1)")
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.built=r.built or {} local t=game.surfaces[1].find_entities_filtered{type='ammo-turret',position={-150,-168},radius=2}[1] r.built[t.unit_number]=t rcon.print(1)")
        .await?;
    let f = run_from(server, &biters).await?;
    check!(
        "defense/chased",
        f.ran && !f.headed,
        "an empty turret off to the side isn't run to (18 away): ran {}, made for it {}, closest {:.1}",
        f.ran,
        f.headed,
        f.closest
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// Real fights, nothing set up for the engineer's decisions: grenades thrown at a dense group that runs at it (no launcher), a slowdown
/// for a group faster than it (once, while the sticker lives, and it reaches its turret), and a creep turret that runs low inside a
/// `clear` reloaded from the pack.
pub(super) async fn fights(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-fights"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    // `n` medium biters in a tight bunch `from` tiles off, all running at the engineer; their health is remembered.
    let group = |n: i32, from: i32| {
        format!(
            "local s=game.surfaces[1] local e={E} storage.units={{}} storage.hp0=0 for i=1,{n} do local u=s.create_entity{{name='medium-biter',position={{e.position.x+{from}+(i%3)*1.2,e.position.y+math.floor(i/3)*1.2-2}},force='enemy'}} \
             u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} storage.units[#storage.units+1]=u storage.hp0=storage.hp0+u.health end \
             local r=storage.engineers[0] r.capsule_thrown=0 r.capsule_next=nil r.capsule_last=nil rcon.print(storage.hp0)"
        )
    };
    const LOST: &str = "local left=0 for _,u in ipairs(storage.units) do if u.valid then left=left+1 end end local hp=0 for _,u in ipairs(storage.units) do if u.valid then hp=hp+u.health end end \
         local e=game.surfaces[1].find_entities_filtered{type='character'}[1] rcon.print(helpers.table_to_json({hp=hp,left=left,health=e and e.health or -1,thrown=storage.engineers[0].capsule_thrown or 0}))";

    // 1. Grenades at a dense group running at it. With no gun every point of damage is the grenade's; with a gun it still throws.
    for (item, gun) in [
        ("grenade", false),
        ("cluster-grenade", false),
        ("grenade", true),
    ] {
        let items = if gun {
            format!("{SMG},{{'{item}',10}}")
        } else {
            format!("{{'{item}',10}}")
        };
        stage(server, at, &items).await?;
        let hp0 = num_mod(server, &group(8, 26)).await?;
        let mut last = json!({});
        for _ in 0..(if gun { 80 } else { 40 }) {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            last = modj(server, LOST).await?;
            if last["left"].as_f64() == Some(0.0)
                || last["health"].as_f64().is_some_and(|h| h <= 0.0)
            {
                break;
            }
        }
        let used = 10.0
            - num(
                server,
                &format!("local e={E} rcon.print(e.get_item_count('{item}'))"),
            )
            .await?;
        let dealt = hp0 - last["hp"].as_f64().unwrap_or(hp0);
        println!(
            "fight {item} gun {gun}: thrown {}, grenades used {used}, damage {dealt:.0} of {hp0:.0}, left {}, engineer health {}",
            last["thrown"], last["left"], last["health"]
        );
        check!(
            "defense/fights",
            used >= 1.0 && last["thrown"].as_f64().unwrap_or(0.0) >= 1.0,
            "{item} are thrown at a group running at it (gun {gun}): {last}"
        );
        if !gun {
            check!(
                "defense/fights",
                dealt >= 40.0,
                "{item} do damage to the group: {dealt:.0} of {hp0:.0}"
            );
        } else {
            check!(
                "defense/fights",
                last["health"].as_f64().unwrap_or(0.0) > 0.0,
                "it survives with the gun and the grenades: {last}"
            );
        }
    }

    // 2. Slowdown against a group that outruns it: thrown, not again while the sticker holds, and it gets to its loaded turret.
    let speeds = server
        .lua(&format!("local e={E} rcon.print(e.character_running_speed..' '..prototypes.entity['medium-biter'].speed)"))
        .await?;
    println!("fights speeds (engineer, medium biter): {}", speeds.trim());
    stage(server, at, &format!("{SMG},{{'slowdown-capsule',6}}")).await?;
    server
        .mod_lua("local s=game.surfaces[1] local t=s.create_entity{name='gun-turret',position={-150,-168},force='player'} t.insert{name='piercing-rounds-magazine',count=20} storage.refuge=t local r=storage.engineers[0] r.built=r.built or {} r.built[t.unit_number]=t rcon.print(1)")
        .await?;
    num_mod(server, &group(8, 20)).await?;
    let sticker_ticks = number(&modl(
        server,
        "local c=mod('threat').capsule('slowdown-capsule') rcon.print(c and c.sticker_ticks or 0)",
    )
    .await?);
    let (mut throws, mut seen, mut closest, mut stuck): (Vec<f64>, f64, f64, f64) =
        (vec![], 0.0, 1e9, 0.0);
    for _ in 0..120 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let s = modj(server, &format!(
            "local r=storage.engineers[0] local e={E} local t=storage.refuge local n=0 local left=0 for _,u in ipairs(storage.units) do if u.valid then left=left+1 if u.stickers and #u.stickers>0 then n=n+1 end end end \
             rcon.print(helpers.table_to_json({{thrown=r.capsule_thrown or 0,tick=game.tick,d=(t.valid and e) and math.sqrt((e.position.x-t.position.x)^2+(e.position.y-t.position.y)^2) or -1,stuck=n,left=left,health=e and e.health or -1}}))"
        )).await?;
        let thrown = s["thrown"].as_f64().unwrap_or(0.0);
        if thrown > seen {
            throws.push(s["tick"].as_f64().unwrap_or(0.0));
            seen = thrown;
        }
        if let Some(d) = s["d"].as_f64().filter(|d| *d >= 0.0) {
            closest = closest.min(d);
        }
        stuck = stuck.max(s["stuck"].as_f64().unwrap_or(0.0));
        if s["left"].as_f64() == Some(0.0) || s["health"].as_f64().is_some_and(|h| h <= 0.0) {
            break;
        }
    }
    let health = num(
        server,
        &format!("local e={E} rcon.print(e and e.health or -1)"),
    )
    .await?;
    println!(
        "fights slowdown: throws at {throws:?} (sticker {sticker_ticks} ticks), most units stuck {stuck}, closest to turret {closest:.1}, health {health:.0}"
    );
    check!(
        "defense/fights",
        !throws.is_empty(),
        "a slowdown is thrown at the group that outruns it (it sticks to {stuck} of 8: where it lands on a group running past is chance): throws {throws:?}"
    );
    check!(
        "defense/fights",
        health > 0.0 && closest <= 14.5,
        "it gets to its loaded turret and lives: closest {closest:.1}, health {health:.0}"
    );

    // 3. While the sticker holds no second one is thrown: a group that can't die and an engineer that can't move or be hurt, so that
    // nothing but the sticker stands between it and a second throw.
    stage(server, at, "{'slowdown-capsule',6}").await?;
    server
        .mod_lua("local r=storage.engineers[0] r.capsule_sent=nil r.capsule_next=nil r.capsule_thrown=0 r.capsule_last=nil r.history=nil rcon.print(1)")
        .await?;
    server
        .lua(&format!(
            "local e={E} e.disabled_by_script=true e.destructible=false rcon.print(1)"
        ))
        .await?;
    num_mod(server, &group(8, 20)).await?;
    server
        .mod_lua("for _,u in ipairs(storage.units) do u.destructible=false end rcon.print(1)")
        .await?;
    // (From when to when most of the group was stuck, and the throws by then.)
    let (mut since, mut held_for, mut thrown) = (None, 0.0, 0.0);
    for _ in 0..120 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let s = modj(server, "local n=0 for _,u in ipairs(storage.units) do if u.stickers and #u.stickers>0 then n=n+1 end end rcon.print(helpers.table_to_json({thrown=storage.engineers[0].capsule_thrown or 0,tick=game.tick,stuck=n}))").await?;
        thrown = s["thrown"].as_f64().unwrap_or(0.0);
        if s["stuck"].as_f64().unwrap_or(0.0) >= 4.0 {
            let tick = s["tick"].as_f64().unwrap_or(0.0);
            held_for = tick - *since.get_or_insert(tick);
        }
        if held_for >= 600.0 {
            break;
        }
    }
    server
        .lua(&format!(
            "local e={E} e.disabled_by_script=false e.destructible=true rcon.print(1)"
        ))
        .await?;
    server
        .mod_lua("for _,u in ipairs(storage.units) do u.destroy() end rcon.print(1)")
        .await?;
    check!(
        "defense/fights",
        held_for >= 600.0 && thrown == 1.0,
        "no second slowdown while the first holds: {thrown} thrown, most of the group stuck for {held_for} ticks"
    );

    // 4. A creep turret that runs low inside a clear is reloaded from the pack. Up to three fights: with all but one turret emptied, the nest
    // now and then destroys them before the engineer's next look (about 1 in 14 with the PC loaded, in 0.2.79 too), which says nothing
    // about the reload.
    server.lua("game.speed=5 rcon.print(1)").await?;
    let mut last = json!(null);
    for _ in 0..3 {
        let (drained, result) = reload_fight(server, &mut feed).await?;
        check!(
            "defense/fights",
            drained > 0.0,
            "the creep turrets were emptied mid-fight"
        );
        if result["reloaded"].as_f64().unwrap_or(0.0) > 0.0 && result["nests_left"] == json!(0) {
            return Ok(());
        }
        last = result;
    }
    Err(format!(
        "[defense/fights] turrets that ran low were reloaded and the nest is cleared: never in three fights, the last: {last}"
    ))
}

/// One clear of two nests and two worms by turret creep, all but one of its turrets emptied until it has reloaded: how often they were emptied and
/// the clear's result.
async fn reload_fight(server: &Server, feed: &mut Feed) -> R<(f64, Value)> {
    stage(server, (0.0, 0.0), "{'gun-turret',12},{'piercing-rounds-magazine',300},{'submachine-gun',1},{'firearm-magazine',100}").await?;
    server
        .lua("local s=game.surfaces[1] game.forces.enemy.set_evolution_factor(0,s) storage.nest={} for _,n in ipairs({{'biter-spawner',60,-6},{'biter-spawner',60,6},{'small-worm-turret',56,0},{'small-worm-turret',66,0}}) do storage.nest[#storage.nest+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end rcon.print(#storage.nest)")
        .await?;
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    let started = tool(feed, "clear", json!({"x": 60, "y": 0})).await?;
    println!("fights clear: {started}");
    let mut drained = 0.0;
    let mut stages: Vec<String> = vec![];
    for _ in 0..1600 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        feed.poll().await?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        if drained > 0.0 {
            let st = server
                .mod_lua("local j=storage.engineers[0].job local t=j and j.turrets and j.turrets[1] rcon.print((j and j.stage or 'none')..' '..tostring(t and t.valid and t.get_inventory(defines.inventory.turret_ammo).get_item_count())..' pack '..storage.engineers[0].entity.get_item_count('piercing-rounds-magazine')..' each '..tostring(j and j.plan and j.plan.each)..' at '..tostring(j and j.reload_at))")
                .await?;
            if stages.last().map(|l| l != st.trim()).unwrap_or(true) {
                stages.push(st.trim().to_string());
            }
        }
        if true {
            // (Each time it stands in front of the nest with its turrets out, until it has reloaded, all but the last of them are emptied (the last goes on shooting, so the nest isn't finished before the engineer looks, however many were placed): left alone, they clear the nest before running low.
            // From the first drain until the first reload the nest can't be destroyed (`destructible` off): the loaded turret and the engineer must not finish it before the drained ones are reloaded in place; else the engineer recovers and re-places them, which is right but proves nothing about the reload.)
            let raw = server.mod_lua("local j=storage.engineers[0].job local n=0 if storage.nest_held and j and (j.reloaded or 0)>0 then for _,x in ipairs(game.surfaces[1].find_entities_filtered{force='enemy',type={'unit-spawner','turret'}}) do if x.valid then x.destructible=true end end storage.nest_held=nil end if j and j.kind=='clear' and j.stage=='wait' and #(j.turrets or {})>=2 and not ((j.reloaded or 0)>0) then for i,t in ipairs(j.turrets or {}) do if i<#j.turrets and t.valid then t.get_inventory(defines.inventory.turret_ammo).clear() n=n+1 end end for _,x in ipairs(game.surfaces[1].find_entities_filtered{force='enemy',type={'unit-spawner','turret'}}) do if x.valid then x.destructible=false end end storage.nest_held=true end rcon.print(n)") .await?;
            if raw.trim().parse::<f64>().is_err() {
                return Err(format!("the drain script failed: {raw}"));
            }
            let n = number(&raw);
            if n > 0.0 {
                drained += 1.0;
            }
        }
    }
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the clear job failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!(
        "fights clear done (turrets drained: {drained}): {result}\nstages after the first drain: {stages:?}"
    );
    Ok((drained, result))
}
