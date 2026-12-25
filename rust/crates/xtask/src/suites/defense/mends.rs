//! What the combat judgements must not get wrong: harm a prototype doesn't tell (stompers, demolishers), a blast asked again when it
//! fires, friends in it, another force's turrets, what judging a route costs, and the reasons given for a refusal.
//! `CASE=unread,holdgun,lateblast,friendly,lateflare,flownshell,fleetaside,rival,routecost,losthunt,fewrounds,farnests,gunloop,deadgun,gungoal`.
use super::*;

/// The flat world cleared, the engineer at 0,0 in heavy armor with `gear` ({{item, count}, ...}).
fn stage(gear: &str) -> String {
    format!(
        "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.job=nil r.held_order=nil r.starter=nil r.memory=nil r.defense={{kit_on=false}} storage.goals={{}} storage.sally=nil storage.deaths=nil \
         if e.vehicle then e.vehicle.set_driver(nil) end \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x.valid and (x.force.name=='enemy' or x.force.name=='friends' or x.force.name=='rival') then x.destroy() end end \
         for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x~=e then x.destroy() end end \
         while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health e.character_running_speed_modifier=0 game.speed=1 game.forces.enemy.set_evolution_factor(0.3,s) \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{gear}}}) do e.insert{{name=i[1],count=i[2]}} end "
    )
}

/// A nest 150 tiles off, and an engineer that can beat it only with the atomic rocket, with the legs for it.
const ATOMIC: &str = "e.get_inventory(defines.inventory.character_guns)[1].set_stack{name='rocket-launcher'} e.character_running_speed_modifier=2 \
    e.get_inventory(defines.inventory.character_armor)[1].set_stack{name='power-armor'} local g=e.get_inventory(defines.inventory.character_armor)[1].grid \
    for i=1,4 do g.put{name='exoskeleton-equipment'} end for i=1,3 do g.put{name='battery-equipment'} end for _,q in ipairs(g.equipment) do q.energy=q.max_energy end \
    storage.nest={} for _,n in ipairs({{'biter-spawner',150,0},{'biter-spawner',156,6},{'biter-spawner',146,-7},{'biter-spawner',158,-4},{'medium-worm-turret',152,3}}) do \
      storage.nest[#storage.nest+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end ";

const FRIENDS: &str = "if not game.forces.friends then game.create_force('friends') end local f=game.forces.friends local p=game.forces.player f.set_friend(p,true) p.set_friend(f,true) f.set_cease_fire(p,true) p.set_cease_fire(f,true) ";

fn jobs(feed: &Feed) -> usize {
    feed.count("job_done") + feed.count("job_failed")
}

/// How the next job ended: "kind data".
async fn ended(
    server: &Server,
    feed: &mut Feed,
    what: &str,
    before: usize,
    secs: f64,
) -> R<String> {
    feed.until(server, what, secs, |f| jobs(f) > before).await?;
    let ev = feed
        .events
        .iter()
        .rev()
        .find(|e| matches!(e["kind"].as_str(), Some("job_done" | "job_failed")))
        .cloned()
        .unwrap_or_default();
    Ok(format!("{} {}", ev["kind"], ev["data"]))
}

async fn say(server: &Server, lua: &str) -> R<String> {
    Ok(modl(server, lua).await?.trim().to_string())
}

/// Stompers and demolishers: their harm can't be read from an attack, so they aren't met on foot, and a demolisher's reach is deadly.
async fn unread(server: &Server, feed: &mut Feed) -> R<()> {
    let harmless = say(server, "local T=mod('threat') local out={} for _,n in ipairs({'small-biter','medium-biter','medium-strafer-pentapod','small-stomper-pentapod','big-stomper-pentapod','small-demolisher','big-demolisher'}) do out[#out+1]=n..'='..(T.bite(prototypes.entity[n]).unread and 'unread' or 'read') end rcon.print(table.concat(out,' '))").await?;
    println!("unread: {harmless}");
    modl(server, &format!("{} s.create_entity{{name='medium-stomper-pentapod',position={{60,0}},force='enemy'}}.disabled_by_script=true rcon.print(1)", stage(""))).await?;
    let near = say(server, "local e=storage.engineers[0].entity rcon.print(mod('danger').assess(e.surface,{x=40,y=0},e.force).level)").await?;
    check_eq!(
        "defense/unread",
        near.as_str(),
        "deadly",
        "one stomper 20 tiles off"
    );
    check!(
        "defense/unread",
        harmless.contains("small-biter=read")
            && harmless.contains("medium-biter=read")
            && harmless.contains("small-stomper-pentapod=unread")
            && harmless.contains("big-stomper-pentapod=unread")
            && harmless.contains("small-demolisher=unread")
            && harmless.contains("big-demolisher=unread"),
        "biters are read, stompers and demolishers aren't: {harmless}"
    );
    for (name, x) in [("medium-stomper-pentapod", 70), ("small-demolisher", 80)] {
        modl(server, &format!("{} s.create_entity{{name='{name}',position={{{x},0}},force='enemy'}}.disabled_by_script=true rcon.print(1)", stage("{'submachine-gun',1},{'uranium-rounds-magazine',400}"))).await?;
        let r = feed
            .game
            .tool("clear", json!({"x": x, "y": 0, "radius": 60}))
            .await?;
        println!(
            "unread: clear at {name}: ok {} {} {}",
            r.ok, r.result["started"], r.error
        );
        check!(
            "defense/unread",
            !r.ok && r.error.contains("can't be read"),
            "it doesn't walk out to a {name}: ok {} {}",
            r.ok,
            r.error
        );
    }
    let near = say(server, "local e=storage.engineers[0].entity local u=e.surface.find_entities_filtered{type='segmented-unit'}[1] local D=mod('danger') rcon.print(D.assess(e.surface,{x=u.position.x-20,y=u.position.y},e.force).level..' '..D.assess_route(e.surface,{x=u.position.x-20,y=u.position.y-120},{x=u.position.x-20,y=u.position.y+120},e.force).level)").await?;
    check_eq!(
        "defense/unread",
        near.as_str(),
        "deadly deadly",
        "20 tiles from a demolisher, and on the way past it"
    );
    Ok(())
}

/// The atomic rocket waiting to leave the launcher: with enemies on the engineer it defends itself.
async fn holdgun(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} e.insert{{name='atomic-bomb',count=1}} {ATOMIC} e.get_inventory(defines.inventory.character_guns)[2].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[2].set_stack{{name='piercing-rounds-magazine',count=100}} rcon.print(1)", stage(""))).await?;
    let r = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    check!(
        "defense/holdgun",
        r.ok,
        "the atomic clear starts: {}",
        r.error
    );
    server
        .until("on the way", 60.0, async || {
            Ok((say(
                server,
                "rcon.print(tostring(storage.engineers[0].job.stage))",
            )
            .await?
                == "atomic_go")
                .then_some(()))
        })
        .await?;
    // (Walled off on the last tiles: it stands there with the trigger held, as long as the walk on doesn't get it nearer.)
    modl(server, "local r=storage.engineers[0] local p=r.job.plan p.range=5 local f=p.fire local i=p.impact local dx,dy=i.x-f.x,i.y-f.y local l=math.sqrt(dx*dx+dy*dy) dx,dy=dx/l,dy/l \
        for k=-24,24 do r.entity.surface.create_entity{name='stone-wall',position={f.x+dx*4-dy*k/2,f.y+dy*4+dx*k/2},force='neutral'} end rcon.print(1)").await?;
    server
        .until("at the firing place", 120.0, async || {
            Ok((say(
                server,
                "local j=storage.engineers[0].job rcon.print(tostring(j and j.stage))",
            )
            .await?
                == "atomic_fire")
                .then_some(()))
        })
        .await?;
    modl(server, "local e=storage.engineers[0].entity storage.on={} for i=1,3 do local u=e.surface.create_entity{name='small-biter',position={e.position.x+4,e.position.y-3+i*2},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e} storage.on[i]=u end rcon.print(1)").await?;
    wait_ticks(server, 480).await?;
    let st = say(server, "local n=0 for _,u in ipairs(storage.on) do if u.valid then n=n+1 end end local e=storage.engineers[0].entity rcon.print(n..' '..math.floor(e.health)..' '..e.get_item_count('atomic-bomb'))").await?;
    println!("holdgun: biters left, health, rockets: {st}");
    check!(
        "defense/holdgun",
        st.starts_with("0 ") && st.ends_with(" 1"),
        "the biters on it are shot while the rocket waits, and the rocket is kept: {st}"
    );
    feed.game.tool("stop", json!({})).await?;
    feed.poll().await?;
    Ok(())
}

/// What comes into the blast after the plan: nothing is fired, and the job says who is in the way.
async fn lateblast(server: &Server, feed: &mut Feed) -> R<()> {
    modl(
        server,
        &format!(
            "{} e.insert{{name='atomic-bomb',count=1}} {ATOMIC} rcon.print(1)",
            stage("")
        ),
    )
    .await?;
    let before = jobs(feed);
    let r = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    check!(
        "defense/lateblast",
        r.ok,
        "the atomic clear starts: {}",
        r.error
    );
    server
        .until("on the way", 60.0, async || {
            Ok((say(
                server,
                "rcon.print(tostring(storage.engineers[0].job.stage))",
            )
            .await?
                == "atomic_go")
                .then_some(()))
        })
        .await?;
    // (The nest is held still: it must not be what hurts the two, the blast is.)
    modl(server, "local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do if x.type=='unit' then x.destroy() else x.disabled_by_script=true end end storage.mine={s.create_entity{name='steel-chest',position={152.5,14.5},force='player'}} storage.mine[2]=s.create_entity{name='character',position={150,16},force='player'} storage.mine[2].disabled_by_script=true rcon.print(1)").await?;
    server.lua("game.speed=3 rcon.print(1)").await?;
    let end = ended(server, feed, "the atomic clear called off", before, 200.0).await?;
    println!("lateblast: {end}");
    let after = say(server, "rcon.print(tostring(storage.mine[1].valid)..' '..tostring(storage.mine[2].valid)..' '..storage.engineers[0].entity.get_item_count('atomic-bomb'))").await?;
    check_eq!(
        "defense/lateblast",
        after.as_str(),
        "true true 1",
        "the chest and the other character stand, the rocket is kept"
    );
    check!(
        "defense/lateblast",
        end.contains("job_failed") && end.contains("inside the blast"),
        "it says what is in the way: {end}"
    );
    Ok(())
}

/// A friend's things stop a blast as its own do; rocks don't.
async fn friendly(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} {FRIENDS} local g=s.create_entity{{name='artillery-turret',position={{-10,0}},force='player'}} g.insert{{name='artillery-shell',count=10}} g.artillery_auto_targeting=false \
        s.create_entity{{name='biter-spawner',position={{200,0}},force='enemy'}} \
        storage.mine={{s.create_entity{{name='steel-chest',position={{203.5,0.5}},force='friends'}},s.create_entity{{name='character',position={{200,3.2}},force='friends'}}}} \
        for i=1,4 do s.create_entity{{name='gun-turret',position={{-10,-8+i*4}},force='player'}}.insert{{name='firearm-magazine',count=20}} end \
        p.chart(s,{{{{150,-50}},{{250,50}}}}) rcon.print(1)", stage("{'submachine-gun',1},{'firearm-magazine',50}"))).await?;
    let rock = say(server, "local e=storage.engineers[0].entity local r=e.surface.create_entity{name='big-rock',position={0,30}} local o=mod('combat.arms').own_near(e,r.position,3) r.destroy() rcon.print(tostring(o and o.name))").await?;
    check_eq!(
        "defense/friendly",
        rock.as_str(),
        "nil",
        "a rock is nobody's"
    );
    let before = jobs(feed);
    let r = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 200, "y": 0, "force": true}),
        )
        .await?;
    let end = if r.ok {
        server.lua("game.speed=3 rcon.print(1)").await?;
        ended(server, feed, "the volley refused", before, 90.0).await?
    } else {
        r.error.clone()
    };
    println!("friendly: artillery: {end}");
    let after = say(server, "local a,b=storage.mine[1],storage.mine[2] rcon.print(tostring(a.valid and a.health==a.max_health)..' '..tostring(b.valid and b.health==b.max_health))").await?;
    check_eq!(
        "defense/friendly",
        after.as_str(),
        "true true",
        "the friend's chest and character aren't shelled"
    );
    check!(
        "defense/friendly",
        end.contains("force friends"),
        "it says whose: {end}"
    );
    feed.game.tool("stop", json!({})).await?;
    modl(server, &format!("{} {FRIENDS} e.insert{{name='atomic-bomb',count=1}} {ATOMIC} s.create_entity{{name='steel-chest',position={{152.5,14.5}},force='friends'}} rcon.print(1)", stage(""))).await?;
    let r = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    check!(
        "defense/friendly",
        !r.ok && r.error.contains("force friends") && r.error.contains("inside the blast"),
        "nor is it nuked: ok {} {}",
        r.ok,
        r.error
    );
    Ok(())
}

/// A chest that comes into the blast while a flare waits for its gun: the flare is taken away.
async fn lateflare(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} local g=s.create_entity{{name='artillery-turret',position={{-10,0}},force='player'}} g.insert{{name='artillery-shell',count=10}} g.artillery_auto_targeting=false \
        s.create_entity{{name='biter-spawner',position={{200,0}},force='enemy'}} for i=1,4 do s.create_entity{{name='gun-turret',position={{-10,-8+i*4}},force='player'}}.insert{{name='firearm-magazine',count=20}} end \
        game.forces.player.chart(s,{{{{150,-50}},{{250,50}}}}) rcon.print(1)", stage("{'submachine-gun',1},{'firearm-magazine',50}"))).await?;
    let before = jobs(feed);
    let r = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 200, "y": 0, "force": true}),
        )
        .await?;
    check!("defense/lateflare", r.ok, "the volley starts: {}", r.error);
    server.until("a flare down", 30.0, async || Ok((say(server, "local s=game.surfaces[1] local f=s.find_entities_filtered{type='artillery-flare'}[1] if f then storage.mine=s.create_entity{name='steel-chest',position={f.position.x+3.5,f.position.y+0.5},force='player'} end rcon.print(tostring(f~=nil))").await? == "true").then_some(()))).await?;
    let end = ended(server, feed, "the volley refused", before, 120.0).await?;
    println!("lateflare: {end}");
    let after = say(
        server,
        "rcon.print(tostring(storage.mine.valid and storage.mine.health==storage.mine.max_health))",
    )
    .await?;
    check_eq!(
        "defense/lateflare",
        after.as_str(),
        "true",
        "the chest isn't shelled"
    );
    Ok(())
}

/// The same, but the chest comes when the gun has fired: the shell is counted and the chest told of.
async fn flownshell(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} local g=s.create_entity{{name='artillery-turret',position={{-10,0}},force='player'}} g.insert{{name='artillery-shell',count=10}} g.artillery_auto_targeting=false \
        for _,x in pairs(s.find_entities_filtered{{type={{'artillery-flare','artillery-projectile'}}}}) do x.destroy() end s.create_entity{{name='biter-spawner',position={{200,0}},force='enemy'}} for i=1,4 do s.create_entity{{name='gun-turret',position={{-10,-8+i*4}},force='player'}}.insert{{name='firearm-magazine',count=20}} end \
        game.forces.player.chart(s,{{{{150,-50}},{{250,50}}}}) rcon.print(1)", stage("{'submachine-gun',1},{'firearm-magazine',50}"))).await?;
    let before = jobs(feed);
    let r = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 200, "y": 0, "force": true}),
        )
        .await?;
    check!("defense/flownshell", r.ok, "the volley starts: {}", r.error);
    server.until("a shell flying at a flare still down", 30.0, async || Ok((say(server, "local s=game.surfaces[1] local f=s.find_entities_filtered{type='artillery-flare'}[1] local go=f and s.count_entities_filtered{type='artillery-projectile'}>0 if go then s.create_entity{name='steel-chest',position={f.position.x+3.5,f.position.y+0.5},force='player'} end rcon.print(tostring(go==true))").await? == "true").then_some(()))).await?;
    let end = ended(server, feed, "the volley over", before, 120.0).await?;
    println!("flownshell: {end}");
    check!(
        "defense/flownshell",
        end.contains("\"shells_fired\":1") && end.contains("fired_with_yours_in_the_blast"),
        "a shell in flight is told as fired: {end}"
    );
    Ok(())
}

/// Bitten at home during a group clear: the clear waits, its spidertrons fight on; a hurt one still goes home, and the targeting
/// goes back when the job is over.
async fn fleetaside(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} storage.g={{}} for i=1,2 do local v=s.create_entity{{name='spidertron',position={{-20,i*8-12}},force='player'}} v.get_inventory(defines.inventory.spider_ammo).insert{{name='rocket',count=200}} \
        v.vehicle_automatic_targeting_parameters={{auto_target_without_gunner=false,auto_target_with_gunner=false}} mod('memory').set_vehicle(r,v,'S'..i) storage.g[i]=v end \
        for i=0,17 do s.create_entity{{name='biter-spawner',position={{126+(i%6)*6,-12+math.floor(i/6)*9}},force='enemy'}} end for i=1,4 do s.create_entity{{name='medium-worm-turret',position={{118+i*6,-20+(i%2)*4}},force='enemy'}} end rcon.print(1)", stage(""))).await?;
    feed.poll().await?;
    let r = feed
        .game
        .tool(
            "clear",
            json!({"all": true, "x": 138, "y": 0, "radius": 45}),
        )
        .await?;
    check!("defense/fleetaside", r.ok, "they are sent: {}", r.error);
    server
        .until("in the fight", 120.0, async || {
            Ok((say(
                server,
                "rcon.print(tostring(storage.g[1].get_item_count('rocket')<195))",
            )
            .await?
                == "true")
                .then_some(()))
        })
        .await?;
    modl(server, "local e=storage.engineers[0].entity for i=1,3 do local u=e.surface.create_entity{name='small-spitter',position={-24,i*3-6},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} end rcon.print(1)").await?;
    server
        .until("getting away", 60.0, async || {
            Ok((say(
                server,
                "local j=storage.engineers[0].job rcon.print(tostring(j and j.kind))",
            )
            .await?
                == "evade")
                .then_some(()))
        })
        .await?;
    let aim = "local function a(v) return tostring(v.vehicle_automatic_targeting_parameters.auto_target_without_gunner) end rcon.print(a(storage.g[1])..' '..a(storage.g[2]))";
    check_eq!(
        "defense/fleetaside",
        say(server, aim).await?.as_str(),
        "true true",
        "they still shoot while the clear waits"
    );
    modl(
        server,
        "local v=storage.g[1] v.health=v.max_health*0.3 rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 45).await?;
    let hurt = say(server, "local j=storage.engineers[0].job local v=storage.g[1] local d=v.autopilot_destination rcon.print(j.kind..' '..tostring(d~=nil and d.x<0)..' '..tostring(v.vehicle_automatic_targeting_parameters.auto_target_without_gunner))").await?;
    check_eq!(
        "defense/fleetaside",
        hurt.as_str(),
        "evade true false",
        "the hurt one is sent home meanwhile, its targeting the owner's"
    );
    feed.game.tool("stop", json!({})).await?;
    check_eq!(
        "defense/fleetaside",
        say(server, aim).await?.as_str(),
        "false false",
        "the owner's targeting is back once the job is over"
    );
    Ok(())
}

const RIVAL: &str = "if not game.forces.rival then game.create_force('rival') end for i=1,8 do local t=s.create_entity{name='gun-turret',position={60,-9+i*2},force='rival'} t.insert{name='piercing-rounds-magazine',count=50} end ";

/// Another player's loaded turrets: danger and the reaction see them; `clear` never takes them and says what stands there.
async fn rival(server: &Server, feed: &mut Feed) -> R<()> {
    modl(
        server,
        &format!(
            "{} {RIVAL} rcon.print(1)",
            stage("{'submachine-gun',1},{'piercing-rounds-magazine',200}")
        ),
    )
    .await?;
    let seen = say(server, "local e=storage.engineers[0].entity local D,T=mod('danger'),mod('threat') local n=0 for _,x in ipairs(T.enemies(e.surface,e.force,{x=60,y=0},40)) do n=n+x.weight end rcon.print(D.assess(e.surface,{x=50,y=0},e.force).level..' '..D.assess_route(e.surface,e.position,{x=120,y=0},e.force).level..' '..n)").await?;
    check_eq!(
        "defense/rival",
        seen.as_str(),
        "deadly deadly 8",
        "10 tiles from 8 loaded turrets, the way past them, and what threat reads there"
    );
    let peaceful = say(server, "local e=storage.engineers[0].entity local s=e.surface local was=s.peaceful_mode s.peaceful_mode=true local l=mod('danger').assess(s,{x=50,y=0},e.force).level s.peaceful_mode=was rcon.print(l)").await?;
    check_eq!(
        "defense/rival",
        peaceful.as_str(),
        "deadly",
        "they shoot on a peaceful map as well"
    );
    let r = feed
        .game
        .tool("clear", json!({"x": 60, "y": 0, "radius": 30}))
        .await?;
    println!("rival: clear: ok {} {}", r.ok, r.error);
    check!(
        "defense/rival",
        !r.ok && r.error.contains("gun-turret") && r.error.contains("force rival"),
        "clear takes none of them and says what stands there: ok {} {}",
        r.ok,
        r.error
    );
    // Put among them, it walks straight out of their range from the first hit, not once it is nearly dead. (In heavy armor it
    // lives from every tick this can start at, so nothing here hangs on luck.)
    modl(
        server,
        "local r=storage.engineers[0] r.entity.teleport({45,0}) rcon.print(1)",
    )
    .await?;
    let look = "local r=storage.engineers[0] local e=r.entity local near=999 for _,t in pairs(e.surface.find_entities_filtered{force='rival',type='ammo-turret'}) do near=math.min(near,((t.position.x-e.position.x)^2+(t.position.y-e.position.y)^2)^0.5) end ";
    wait_ticks(server, 60).await?;
    let going = say(
        server,
        &format!(
            "{look} rcon.print(tostring(r.job and r.job.kind)..' '..tostring(e.position.x<44))"
        ),
    )
    .await?;
    check_eq!(
        "defense/rival",
        going.as_str(),
        "evade true",
        "going, and away from them"
    );
    wait_ticks(server, 80).await?;
    let out = say(
        server,
        &format!("{look} rcon.print(tostring(near>18)..' '..tostring(e.health>150))"),
    )
    .await?;
    check_eq!(
        "defense/rival",
        out.as_str(),
        "true true",
        "out of their range and little hurt"
    );
    Ok(())
}

/// The guns come while it is on its way: it gets away, and the job it set aside ends with whose gun and where instead of
/// walking back; the same order again is refused in the same words; told of the attack once.
async fn gunloop(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} local c=s.create_entity{{name='wooden-chest',position={{56,0}},force='player'}} c.insert{{name='iron-ore',count=50}} rcon.print(1)", stage("{'submachine-gun',1},{'piercing-rounds-magazine',200}"))).await?;
    feed.poll().await?;
    let (before, told) = (jobs(feed), feed.count("engineer_attacked"));
    let take = json!({"x": 56, "y": 0, "item": "iron-ore", "count": 10});
    let steps = json!({"steps": [{"action": "walk_to", "x": 0, "y": 6}, {"action": "take", "x": 56, "y": 0, "item": "iron-ore", "count": 10}]});
    let r = feed.game.tool("steps", steps).await?;
    check!("defense/gunloop", r.ok, "it sets out: {}", r.error);
    server
        .until("on its way", 30.0, async || {
            Ok((say(
                server,
                "rcon.print(tostring(storage.engineers[0].entity.position.x>15))",
            )
            .await?
                == "true")
                .then_some(()))
        })
        .await?;
    modl(
        server,
        &format!("local s=storage.engineers[0].entity.surface {RIVAL} rcon.print(1)"),
    )
    .await?;
    let end = ended(server, feed, "gunloop", before, 60.0).await?;
    println!("gunloop: {end}");
    check!(
        "defense/gunloop",
        end.contains("job_failed")
            && end.contains("Enemy gun-turret at (")
            && end.contains("reaches that place")
            && end.contains("first step is done"),
        "the job ends at its step, naming the gun: {end}"
    );
    wait_ticks(server, 120).await?;
    let at = "local e=storage.engineers[0].entity rcon.print(math.floor(e.position.x)..' '..math.floor(e.health))";
    let stood = say(server, at).await?;
    let before = jobs(feed);
    let r = feed.game.tool("take", take).await?;
    let again = if r.ok {
        ended(server, feed, "gunloop again", before, 30.0).await?
    } else {
        r.error.clone()
    };
    println!("gunloop: again: {again}");
    check!(
        "defense/gunloop",
        again.contains("Enemy gun-turret at (") && again.contains("reaches that place"),
        "asked again, refused in the same words: {again}"
    );
    check_eq!(
        "defense/gunloop",
        say(server, at).await?,
        stood,
        "and not walked"
    );
    feed.poll().await?;
    check_eq!(
        "defense/gunloop",
        feed.count("engineer_attacked") - told,
        1,
        "told of the attack once"
    );
    Ok(())
}

/// A turret with no ammunition, or no power, is no danger.
async fn deadgun(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} if not game.forces.rival then game.create_force('rival') end s.create_entity{{name='gun-turret',position={{60,0}},force='rival'}} s.create_entity{{name='laser-turret',position={{60,5}},force='rival'}} rcon.print(1)", stage(""))).await?;
    let level = say(server, "local e=storage.engineers[0].entity rcon.print(mod('danger').assess(e.surface,{x=50,y=0},e.force).level)").await?;
    check_eq!(
        "defense/deadgun",
        level.as_str(),
        "safe",
        "10 tiles from an empty gun turret and an unpowered laser"
    );
    let before = jobs(feed);
    let r = feed.game.tool("walk_to", json!({"x": 52, "y": 0})).await?;
    let end = if r.ok {
        ended(server, feed, "deadgun", before, 30.0).await?
    } else {
        r.error.clone()
    };
    check!(
        "defense/deadgun",
        end.contains("job_done"),
        "and walks there: {end}"
    );
    Ok(())
}

/// A goal whose job a gun is in the way of is blocked on that gun, and goes on when the gun is gone.
async fn gungoal(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} {RIVAL} local c=s.create_entity{{name='wooden-chest',position={{56,0}},force='player'}} c.insert{{name='iron-ore',count=50}} rcon.print(1)", stage(""))).await?;
    feed.poll().await?;
    let r = feed
        .game
        .tool("goal", json!({"item": "iron-plate", "per_minute": 6}))
        .await?;
    check!("defense/gungoal", r.ok, "the goal is taken: {}", r.error);
    // (A job of the goal's own that goes there: the planner's choice of a site isn't what is asked here.)
    modl(server, "local r=storage.engineers[0] local J=mod('jobs') J.cancel(r) local g=mod('goals').list(0) g=g[#g] J.start(r,'take',{x=56,y=0,item='iron-ore',count=5},{goal_id=g.id,label='probe'}) rcon.print(1)").await?;
    let state = "local g=mod('goals').list(0) g=g[#g] local b=(g.blockers or {})[1] rcon.print(g.status..' '..tostring(b and b.code)..' '..tostring(g.reason))";
    server
        .until("blocked on the gun", 30.0, async || {
            Ok((say(server, state).await?.starts_with("BLOCKED ENEMY_NEAR")).then_some(()))
        })
        .await?;
    let blocked = say(server, state).await?;
    println!("gungoal: {blocked}");
    check!(
        "defense/gungoal",
        blocked.contains("gun-turret at (")
            && say(
                server,
                "local e=storage.engineers[0].entity rcon.print(tostring(e.position.x<5))"
            )
            .await?
                == "true",
        "the gun is named, and nothing was walked: {blocked}"
    );
    // (Its look again, 5 minutes apart, is brought forward: with the guns there, and with them gone.)
    let look =
        "local r=storage.engineers[0] mod('goals').research_changed(r.entity.force) rcon.print(1)";
    modl(server, look).await?;
    wait_ticks(server, 120).await?;
    check!(
        "defense/gungoal",
        say(server, state).await?.starts_with("BLOCKED"),
        "it stays blocked while the guns stand"
    );
    modl(server, "for _,t in pairs(game.surfaces[1].find_entities_filtered{force='rival'}) do t.destroy() end rcon.print(1)").await?;
    modl(server, look).await?;
    server
        .until("no longer held for the gun", 30.0, async || {
            Ok((!say(server, state).await?.starts_with("BLOCKED ENEMY_NEAR")).then_some(()))
        })
        .await?;
    modl(server, "local r=storage.engineers[0] for _,g in ipairs(mod('goals').list(0)) do g.status='CANCELLED' end mod('jobs').cancel(r) rcon.print(1)").await?;
    Ok(())
}

/// Judging a route past many quiet nests searches round none of them, and costs little.
async fn routecost(server: &Server) -> R<()> {
    for n in [59, 299] {
        modl(server, &format!("{} for i=0,{n} do s.create_entity{{name='biter-spawner',position={{-300+(i%50)*12,100+math.floor(i/50)*9}},force='enemy'}} end rcon.print(1)", stage(""))).await?;
        let cost = server
            .mod_lua(&format!("local D=mod('danger') local e=storage.engineers[0].entity local s=e.surface local p=helpers.create_profiler() local a=D.assess_route(s,{{x=0,y=0}},{{x=300,y=0}},e.force) p.stop() \
                rcon.print({{'','route of 300 tiles past {n}+1 nests ('..a.level..'): ',p}})"))
            .await?;
        println!("routecost: {cost}");
    }
    let searched = say(server, "local E,D=mod('enemies'),mod('danger') local e=storage.engineers[0].entity local old,n=E.any_near,0 E.any_near=function(...) n=n+1 return old(...) end local ok,a=pcall(D.assess_route,e.surface,{x=0,y=0},{x=300,y=0},e.force) E.any_near=old rcon.print(tostring(ok and a.level)..' '..n)").await?;
    check_eq!(
        "defense/routecost",
        searched.as_str(),
        "safe 0",
        "no search round a nest whose reach the way doesn't touch"
    );
    Ok(())
}

/// A hunt the estimate already knows is lost isn't started.
async fn losthunt(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} for i=1,60 do s.create_entity{{name='behemoth-biter',position={{110+(i%8)*3,-10+math.floor(i/8)*3}},force='enemy'}}.disabled_by_script=true end rcon.print(1)", stage("{'submachine-gun',1},{'piercing-rounds-magazine',200}"))).await?;
    let r = feed
        .game
        .tool("clear", json!({"x": 115, "y": 0, "radius": 40}))
        .await?;
    println!("losthunt:: ok {} {} {}", r.ok, r.result["started"], r.error);
    check!(
        "defense/losthunt",
        !r.ok && r.error.contains("can't meet on foot"),
        "no hunt it knows it can't win: ok {} {}",
        r.ok,
        r.error
    );
    modl(server, &format!("{} for i=1,28 do local g=math.ceil(i/4) local a=g/7*6.283 s.create_entity{{name='medium-biter',position={{70+45*math.cos(a)+(i%2)*2,45*math.sin(a)+(i%4)}},force='enemy'}}.disabled_by_script=true end rcon.print(1)", stage("{'submachine-gun',1},{'piercing-rounds-magazine',200}"))).await?;
    let r = feed
        .game
        .tool("clear", json!({"x": 70, "y": 0, "radius": 60}))
        .await?;
    println!("losthunt: groups: ok {} {}", r.ok, r.error);
    check!(
        "defense/losthunt",
        r.ok,
        "28 in groups of 4 round about don't come at once: {}",
        r.error
    );
    Ok(())
}

/// A refusal for want of rounds says rounds.
async fn fewrounds(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} for i=1,14 do s.create_entity{{name='small-biter',position={{30+(i%4)*2,-4+math.floor(i/4)*2}},force='enemy'}}.disabled_by_script=true end rcon.print(1)", stage("{'submachine-gun',1},{'firearm-magazine',2}"))).await?;
    let r = feed
        .game
        .tool("clear", json!({"x": 32, "y": 0, "radius": 30}))
        .await?;
    println!("fewrounds:: ok {} {}", r.ok, r.error);
    check!(
        "defense/fewrounds",
        !r.ok
            && r.error.contains("magazines of firearm-magazine")
            && !r.error.contains("damage against"),
        "short of rounds is said, not a damage figure: ok {} {}",
        r.ok,
        r.error
    );
    Ok(())
}

/// A group chained past the gun's reach: its far nests are out of reach, not too close to anything.
async fn farnests(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} s.request_to_generate_chunks({{600,0}},8) s.force_generate_chunk_requests() \
        for _,x in pairs(s.find_entities_filtered{{area={{{{400,-60}},{{780,60}}}}}}) do if x.type~='character' then x.destroy() end end local t={{}} for x=400,780 do for y=-30,30 do t[#t+1]={{name='grass-1',position={{x,y}}}} end end s.set_tiles(t) \
        local g=s.create_entity{{name='artillery-turret',position={{0,20}},force='player'}} g.insert{{name='artillery-shell',count=15}} \
        for i=0,8 do s.create_entity{{name='biter-spawner',position={{500+i*20,0}},force='enemy'}} end game.forces.player.chart(s,{{{{450,-60}},{{750,60}}}}) e.force.artillery_range_modifier=0 rcon.print(1)", stage("{'submachine-gun',1},{'firearm-magazine',50}"))).await?;
    let before = jobs(feed);
    let r = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 500, "y": 0, "force": true}),
        )
        .await?;
    check!("defense/farnests", r.ok, "the volley starts: {}", r.error);
    server.lua("game.speed=8 rcon.print(1)").await?;
    let end = ended(server, feed, "the volley", before, 400.0).await?;
    println!("farnests: {end}");
    check!(
        "defense/farnests",
        end.contains("\"out_of_reach\"") && !end.contains("too_close_to_yours"),
        "nests past the gun's range are out of reach, not too close: {end}"
    );
    Ok(())
}

pub(super) const NAMES: &[&str] = &[
    "unread",
    "holdgun",
    "lateblast",
    "friendly",
    "lateflare",
    "flownshell",
    "fleetaside",
    "rival",
    "routecost",
    "losthunt",
    "fewrounds",
    "farnests",
    "gunloop",
    "deadgun",
    "gungoal",
];

pub(super) async fn mends(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-mends"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(350, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // (Every case is run and every failure told: one red doesn't hide the next.)
    let mut red = Vec::new();
    for name in NAMES {
        if !wanted(name) {
            continue;
        }
        let r = match *name {
            "unread" => unread(server, &mut feed).await,
            "holdgun" => holdgun(server, &mut feed).await,
            "lateblast" => lateblast(server, &mut feed).await,
            "friendly" => friendly(server, &mut feed).await,
            "lateflare" => lateflare(server, &mut feed).await,
            "flownshell" => flownshell(server, &mut feed).await,
            "fleetaside" => fleetaside(server, &mut feed).await,
            "rival" => rival(server, &mut feed).await,
            "routecost" => routecost(server).await,
            "losthunt" => losthunt(server, &mut feed).await,
            "fewrounds" => fewrounds(server, &mut feed).await,
            "gunloop" => gunloop(server, &mut feed).await,
            "deadgun" => deadgun(server, &mut feed).await,
            "gungoal" => gungoal(server, &mut feed).await,
            _ => farnests(server, &mut feed).await,
        };
        if let Err(e) = r {
            println!("defense/{name} FAILED: {e}");
            red.push(format!("{name}: {e}"));
        }
        // (Nothing of this case's runs on into the next, and what it told is read now.)
        modl(server, "game.speed=1 local r=storage.engineers[0] if r.entity and r.entity.valid then mod('jobs').cancel(r) r.job=nil end rcon.print(1)").await?;
        wait_ticks(server, 30).await?;
        feed.poll().await?;
        if say(
            server,
            "local e=storage.engineers[0].entity rcon.print(tostring(e and e.valid))",
        )
        .await?
            != "true"
        {
            feed.poll().await?;
            feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
        }
    }
    if red.is_empty() {
        Ok(())
    } else {
        Err(red.join("\n"))
    }
}
