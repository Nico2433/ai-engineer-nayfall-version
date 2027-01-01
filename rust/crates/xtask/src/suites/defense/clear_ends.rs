//! How a `clear` ends or reacts: bitten outside its fight, a fall back under a job set aside, one measure for setting out and calling
//! off, turrets left by a cut, and spidertrons sent ahead. `CASE=clearfled,clearbitten,clearkeeps,clearfallback,clearmeasure,clearleft,clearresists,clearfleet,clearsettled,clearchain`.

use super::siege_guns::gear;
use super::*;

mod errors;
mod leaves;
mod settled;
mod stands;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("clearfled") {
        session.server(options(), fled).await?;
    }
    if wanted("clearbitten") {
        session.server(options(), bitten).await?;
    }
    if wanted("clearkeeps") {
        session.server(options(), keeps_turrets).await?;
    }
    if wanted("clearfallback") {
        session.server(options(), fall_back).await?;
    }
    if wanted("clearmeasure") {
        session.server(options(), one_measure).await?;
    }
    if wanted("clearleft") {
        session.server(options(), left_turrets).await?;
    }
    if wanted("clearresists") {
        session.server(options(), rounds_that_cannot).await?;
    }
    if wanted("clearchain") {
        session.server(options(), chain).await?;
    }
    if wanted("clearfleet") {
        session.server(options(), fleet_home).await?;
    }
    errors::cases(session, options).await?;
    stands::cases(session, options).await?;
    settled::cases(session, options).await?;
    leaves::cases(session, options).await
}

/// `gear` with the gun alone: no second gun, no rocket.
pub(super) async fn gun_only(server: &Server, rounds: i32) -> R<()> {
    gear(server, 1, rounds).await?;
    modl(server, "local e=storage.engineers[0].entity e.get_inventory(defines.inventory.character_guns)[2].clear() e.get_inventory(defines.inventory.character_ammo)[2].clear() rcon.print(1)").await?;
    Ok(())
}

pub(super) async fn say(server: &Server, code: &str) -> R<String> {
    Ok(modl(server, code).await?.trim().to_string())
}

/// Waits until `code` prints "true".
pub(super) async fn until(server: &Server, what: &str, seconds: f64, code: &str) -> R<()> {
    server
        .until(what, seconds, async || {
            Ok((say(server, code).await? == "true").then_some(()))
        })
        .await
}

const NEST: &str = "local e=storage.engineers[0].entity local s=e.surface \
    for _,n in ipairs({{'small-worm-turret',80,0},{'biter-spawner',84,6},{'biter-spawner',84,-6},{'biter-spawner',90,0},{'biter-spawner',83,0}}) do \
    s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end ";

const JOB: &str = "local j=storage.engineers[0].job rcon.print(j and (j.kind..' '..tostring(j.stage or '')) or 'none')";

async fn bitten(server: &Server) -> R<()> {
    let case = "defense/clearbitten";
    let feed = kitnext::world(server).await?;
    // Played: making its turrets for a siege, biters on it.
    gear(server, 60, 100).await?;
    modl(server, &format!("{NEST} e.insert{{name='iron-plate',count=600}} e.insert{{name='copper-plate',count=300}} e.insert{{name='piercing-rounds-magazine',count=400}} rcon.print(1)")).await?;
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    until(server, "it makes its turrets", 60.0, "local r=storage.engineers[0] local j=r.job rcon.print(tostring(j~=nil and j.stage=='siege_prepare' and r.entity.crafting_queue_size>0))").await?;
    modl(server, "local e=storage.engineers[0].entity for i=1,4 do local u=e.surface.create_entity{name='medium-biter',position={e.position.x-3,e.position.y+i-2},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} end rcon.print(1)").await?;
    let reacted = until(server, "it reacts to the bite", 8.0, "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='evade' and j.aside~=nil and j.aside.kind=='clear'))").await;
    check!(
        case,
        reacted.is_ok(),
        "bitten while it crafts: {} at {}% health",
        say(server, JOB).await?,
        say(
            server,
            "local e=storage.engineers[0].entity rcon.print(math.floor(100*e.health/e.max_health))"
        )
        .await?
    );
    until(
        server,
        "the clear goes on",
        90.0,
        "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='clear'))",
    )
    .await?;
    // Every stage of a clear, on foot: only its fight answers a bite itself; an enemy only in reach cuts none of them.
    gun_only(server, 100).await?;
    let asked = say(server, "local r=storage.engineers[0] local e=r.entity local J=mod('jobs') local out={} \
        for _,s in ipairs({'pick','prepare','muster','siege_prepare','siege_muster','artillery','board','drive','sally_arm','sally_fill','sally_go','recover', \
            'guard','approach','wait','reload','advance','fight','flee','hunt','siege_approach','siege_fire','atomic_go','atomic_fire','atomic_flee'}) do \
          r.job={kind='clear',stage=s,plan={},group={},stand={x=0,y=0}} local how,why=J.may_break(r,'hit') local near=J.may_break(r,'near') \
          if how=='keep' and near==nil then out[#out+1]=s end end \
        local w=e.surface.create_entity{name='small-worm-turret',position={10,0},force='enemy'} \
        r.job={kind='clear',stage='recover',plan={},group={w},stand={x=0,y=0}} local _,why=J.may_break(r,'hit') out[#out+1]='worm:'..tostring(why) \
        w.destroy() r.job=nil rcon.print(table.concat(out,' '))").await?;
    check_eq!(
        case,
        asked.as_str(),
        "pick prepare siege_prepare artillery board drive sally_arm sally_fill sally_go recover worm:fighting",
        "the stages a bite (and no more) has it react in, and the walk back under a worm"
    );
    Ok(())
}

/// A nest whose biters its rounds can't hurt: the order is refused with their name, not with an error of the sum on foot.
async fn rounds_that_cannot(server: &Server) -> R<()> {
    let case = "defense/clearresists";
    let feed = kitnext::world(server).await?;
    gun_only(server, 100).await?;
    modl(server, "local e=storage.engineers[0].entity local s=e.surface s.create_entity{name='biter-spawner',position={84,0},force='enemy'} \
        game.forces.enemy.set_evolution_factor(0.7,s) \
        for _,t in pairs(e.force.technologies) do if t.name:find('physical%-projectile') or t.name:find('weapon%-shooting') then t.researched=false end end rcon.print(1)").await?;
    let answer = feed.game.tool("clear", json!({"x": 84, "y": 0})).await?;
    println!("clearresists: {answer:?}");
    check!(
        case,
        answer.error.contains("big-biter resists") && !answer.error.contains(".lua"),
        "it names what its rounds can't hurt: {}",
        answer.error
    );
    Ok(())
}

/// A chain of nests is longer than one nest's surroundings: the far one's guards are the nests' own, not roamers on the way.
async fn chain(server: &Server) -> R<()> {
    let case = "defense/clearchain";
    let feed = kitnext::world(server).await?;
    gear(server, 60, 400).await?;
    // (Nests 14 apart, the far one 42 from the nearest; its guards 43 to 45 from the nearest.)
    modl(server, "local e=storage.engineers[0].entity local s=e.surface for i=0,3 do s.create_entity{name='biter-spawner',position={100+14*i,0},force='enemy'} end \
        for i=0,19 do local u=s.create_entity{name='behemoth-biter',position={143+i%3,math.floor(i/3)*2-6},force='enemy'} u.disabled_by_script=true end rcon.print(1)").await?;
    let answer = feed.game.tool("clear", json!({"x": 100, "y": 0})).await?;
    let said = format!("{} {}", answer.error, answer.result);
    println!("clearchain: {said}");
    check!(
        case,
        !said.contains("roam near the way")
            && !said.contains("way to the assault's spot is not safe"),
        "the far nest's guards aren't roamers on the way: {said}"
    );
    Ok(())
}

/// Bitten while it still makes its things, it puts turrets down where it stands: they are in the pack again before it goes on.
async fn keeps_turrets(server: &Server) -> R<()> {
    let case = "defense/clearkeeps";
    let feed = kitnext::world(server).await?;
    gear(server, 60, 100).await?;
    modl(server, &format!("{NEST} e.insert{{name='iron-plate',count=600}} e.insert{{name='copper-plate',count=300}} e.insert{{name='piercing-rounds-magazine',count=400}} rcon.print(1)")).await?;
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    until(server, "it makes its turrets", 60.0, "local r=storage.engineers[0] local j=r.job rcon.print(tostring(j~=nil and j.stage=='siege_prepare' and r.entity.crafting_queue_size>0))").await?;
    // Just the turrets its plan counts on, nothing to make another of, one of the clear's own standing far off, and biters on it
    // that hit in the same tick (given all it needs, the next tick it would be on its way).
    let n = say(server, "local r=storage.engineers[0] local e=r.entity local j=r.job mod('crafts').cancel(r,'all') \
        for _,i in ipairs({'iron-plate','copper-plate','iron-gear-wheel','gun-turret'}) do local c=e.get_item_count(i) if c>0 then e.remove_item{name=i,count=c} end end \
        e.insert{name='gun-turret',count=j.plan.n} \
        local far=e.surface.create_entity{name='gun-turret',position={-90,0},force='player'} j.turrets={far} j.placed=1 \
        for i=1,4 do local u=e.surface.create_entity{name='medium-biter',position={e.position.x-3,e.position.y+i-2},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} \
          if i==1 then e.damage(1,game.forces.enemy,'physical',u) end end \
        rcon.print(j.plan.n)").await?;
    check!(
        case,
        n.parse::<i32>().unwrap_or(0) >= 2,
        "a front of two or more: {n}"
    );
    until(server, "it puts two turrets down where it is bitten", 8.0, "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='evade' and j.aside~=nil and j.put~=nil and #j.put==2))").await?;
    let after = server
        .until("the clear goes on", 90.0, async || {
            let now = say(server, "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.kind=='clear') then rcon.print('') return end \
                rcon.print(e.get_item_count('gun-turret')..' in the pack, '..j.placed..' placed, '..#j.turrets..' of its own, '..e.surface.count_entities_filtered{name='gun-turret'}..' standing')").await?;
            Ok((!now.is_empty()).then_some(now))
        })
        .await?;
    check_eq!(
        case,
        after,
        format!("{n} in the pack, 1 placed, 1 of its own, 1 standing"),
        "after the reaction the turrets it put down are back, and the clear's own count is as it was"
    );
    Ok(())
}

async fn fall_back(server: &Server) -> R<()> {
    let case = "defense/clearfallback";
    let feed = kitnext::world(server).await?;
    gun_only(server, 0).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity r.defense={kit_on=true} e.insert{name='firearm-magazine',count=100} \
        e.surface.create_entity{name='transport-belt',position={40.5,0.5},force='player'} rcon.print(1)").await?;
    tool(&feed, "walk_to", json!({"x": -100, "y": 0})).await?;
    modl(server, "local s=game.surfaces[1] local b=s.find_entities_filtered{name='transport-belt'}[1] local first \
        for i=1,3 do local u=s.create_entity{name='small-biter',position={42+i*0.6,0.5},force='enemy'} u.disabled_by_script=true first=first or u end \
        b.damage(1,game.forces.enemy,'physical',first) rcon.print(1)").await?;
    until(
        server,
        "it goes for them",
        60.0,
        "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.sally~=nil))",
    )
    .await?;
    // More than it can meet, beside its way: the sally is called off, and the walk under it must not be what goes on.
    modl(server, "local e=storage.engineers[0].entity for i=1,8 do local u=e.surface.create_entity{name='behemoth-biter',position={e.position.x+i*2-8,e.position.y-35},force='enemy'} u.disabled_by_script=true end rcon.print(1)").await?;
    until(
        server,
        "the sally is called off",
        30.0,
        "local j=storage.engineers[0].job rcon.print(tostring(j==nil or j.sally==nil))",
    )
    .await?;
    wait_ticks(server, 10).await?;
    let now = say(server, "local r=storage.engineers[0] local j=r.job local a=j and j.aside rcon.print((j and j.kind or 'none')..' '..(a and a.kind or 'none')..' '..(a and a.aside and a.aside.kind or 'none'))").await?;
    check_eq!(
        case,
        now.as_str(),
        "evade clear walk",
        "the retreat, over the hunt, over the walk"
    );
    // A save from before may carry the old mark: nothing acts on it.
    modl(server, "local r=storage.engineers[0] mod('jobs').cancel(r) r.fall_back={tick=game.tick,why='long gone'} rcon.print(1)").await?;
    wait_ticks(server, 10).await?;
    let after = say(server, JOB).await?;
    check_eq!(case, after.as_str(), "none", "an old mark in a save");
    Ok(())
}

async fn one_measure(server: &Server) -> R<()> {
    let case = "defense/clearmeasure";
    let mut feed = kitnext::world(server).await?;
    gun_only(server, 0).await?;
    // Three crowds 45 tiles apart (over the 35 that make one), each of a size it comes through and all of them one it doesn't.
    let n = say(server, "local r=storage.engineers[0] local e=r.entity e.get_inventory(defines.inventory.character_armor).clear() \
        e.get_inventory(defines.inventory.character_ammo)[1].set_stack{name='firearm-magazine',count=200} \
        local all,crowds,found={},{{},{},{}},0 \
        for n=1,30 do for g=1,3 do local u=e.surface.create_entity{name='medium-biter',position={28+(n%4),(g-2)*45+math.floor(n/4)*0.8},force='enemy'} u.disabled_by_script=true \
            all[#all+1]=u crowds[g][#crowds[g]+1]=u end \
          if not mod('match').meets(r,all,'together') then found=n for g=1,3 do if not mod('match').meets(r,crowds[g],'together') then found=-n end end break end end \
        rcon.print(found)").await?;
    check!(
        case,
        n.parse::<i32>().unwrap_or(0) > 0,
        "no size where each crowd passes and all don't: {n}"
    );
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    server.lua("game.speed=1 rcon.print(1)").await?;
    tool(&feed, "clear", json!({"x": 29, "y": 0, "radius": 60})).await?;
    feed.until(server, "the hunt to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let left = say(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{force='enemy',type='unit'})",
    )
    .await?;
    check!(
        case,
        feed.count("job_failed") == failed && left == "0",
        "set out, then not called off ({n} a crowd, {left} left): {:?}",
        feed.of("job_failed").last()
    );
    Ok(())
}

/// A siege under way, its turrets standing; how many.
async fn at_the_guns(server: &Server, feed: &Feed) -> R<String> {
    gear(server, 60, 100).await?;
    modl(server, &format!("{NEST} e.insert{{name='gun-turret',count=14}} e.insert{{name='piercing-rounds-magazine',count=400}} rcon.print(1)")).await?;
    tool(feed, "clear", json!({"x": 80, "y": 0})).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    let begin = std::time::Instant::now();
    loop {
        // (The turrets silent: the nest mustn't fall before it is cut.)
        let n = say(server, "local r=storage.engineers[0] local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
            local up=0 for _,t in pairs(r.entity.surface.find_entities_filtered{name='gun-turret'}) do t.disabled_by_script=true up=up+1 end \
            game.speed=1 rcon.print(up)").await?;
        if !n.is_empty() {
            return Ok(n);
        }
        check!(
            "defense/clearleft",
            begin.elapsed().as_secs() < 90,
            "it never fires: {}",
            say(server, JOB).await?
        );
    }
}

async fn left_turrets(server: &Server) -> R<()> {
    let case = "defense/clearleft";
    let mut feed = kitnext::world(server).await?;
    let n = at_the_guns(server, &feed).await?;
    let said = tool(&feed, "stop", json!({})).await?;
    let told = |v: &Value, n: &str| {
        v.as_str()
            .is_some_and(|t| t.starts_with(&format!("{n} of my turrets")) && t.contains('('))
    };
    check!(
        case,
        told(&said["left_behind"], &n),
        "Stop says the {n} turrets it leaves: {said}"
    );
    let n = at_the_guns(server, &feed).await?;
    let said = tool(&feed, "walk_to", json!({"x": -20, "y": 0})).await?;
    check!(
        case,
        told(&said["left_behind"], &n),
        "a new order's reply says the {n} turrets left: {said}"
    );
    let n = at_the_guns(server, &feed).await?;
    feed.poll().await?;
    let failed = feed.count("job_failed");
    modl(server, "storage.engineers[0].entity.die() rcon.print(1)").await?;
    feed.until(server, "the death is told", 60.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let reason = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"]["reason"].clone())
        .unwrap_or_default();
    check!(
        case,
        reason
            .as_str()
            .is_some_and(|t| t.contains(&format!("{n} of my turrets"))),
        "the death says the {n} turrets left: {reason}"
    );
    Ok(())
}

/// Fled to its turrets with a slow gun held, then going back for them: no longer running, it fires at what comes.
async fn fled(server: &Server) -> R<()> {
    let case = "defense/clearfled";
    let feed = kitnext::world(server).await?;
    at_the_guns(server, &feed).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity e.selected_gun_index=1 local j=r.job j.stage='flee' j.safe={x=-30,y=0} j.to_turrets=true j.flee_why={code='ran_out',ammo='rocket'} rcon.print(1)").await?;
    until(server, "it runs, the gun held", 10.0, "local j=storage.engineers[0].job rcon.print(tostring(j.fires==false or (j.held_till or 0)>game.tick))").await?;
    until(
        server,
        "there, and going back for its turrets",
        60.0,
        "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.over==true))",
    )
    .await?;
    modl(server, "local e=storage.engineers[0].entity for _,x in pairs(e.surface.find_entities_filtered{force='enemy'}) do x.destroy() end \
        storage.engineers[0].defense.calm_until=game.tick+3600 e.health=e.max_health*0.4 local u=e.surface.create_entity{name='medium-biter',position={e.position.x+14,e.position.y+3},force='enemy'} u.disabled_by_script=true storage.biter=u rcon.print(1)").await?;
    // (Calm, as just after an escape: an escape of its own would shoot it, and it is the clear's trigger that is asked. Too hurt
    // to go back yet, it stands: no walk says anything of its gun.)
    let fires = until(
        server,
        "it fires",
        4.0,
        "local u=storage.biter rcon.print(tostring(not u.valid or u.health<u.max_health))",
    )
    .await;
    check!(
        case,
        fires.is_ok(),
        "it doesn't fire: {}",
        say(server, JOB).await?
    );
    Ok(())
}

async fn fleet_home(server: &Server) -> R<()> {
    let case = "defense/clearfleet";
    let mut feed = kitnext::world(server).await?;
    gun_only(server, 100).await?;
    modl(server, &format!("local r=storage.engineers[0] local e={E} local s=e.surface r.defense={{kit_on=true}} storage.g={{}} \
        for i=1,2 do local v=s.create_entity{{name='spidertron',position={{20,i*8-12}},force='player'}} v.get_inventory(defines.inventory.spider_ammo).insert{{name='rocket',count=200}} \
          v.vehicle_automatic_targeting_parameters={{auto_target_without_gunner=false,auto_target_with_gunner=false}} mod('memory').set_vehicle(r,v,'S'..i) storage.g[i]=v end \
        for i=0,17 do s.create_entity{{name='biter-spawner',position={{126+(i%6)*6,-12+math.floor(i/6)*9}},force='enemy'}} end \
        for i=1,4 do s.create_entity{{name='medium-worm-turret',position={{118+i*6,-20+(i%2)*4}},force='enemy'}} end \
        s.create_entity{{name='transport-belt',position={{-39.5,0.5}},force='player'}} rcon.print(1)")).await?;
    feed.poll().await?;
    tool(
        &feed,
        "clear",
        json!({"all": true, "x": 138, "y": 0, "radius": 45}),
    )
    .await?;
    until(
        server,
        "in the fight",
        120.0,
        "rcon.print(tostring(storage.g[1].get_item_count('rocket')<195))",
    )
    .await?;
    let may = say(server, "local r=storage.engineers[0] local J=mod('jobs') rcon.print(tostring(J.may_break(r,'reload'))..' '..tostring(J.may_break(r,'sally')))").await?;
    check_eq!(
        case,
        may.as_str(),
        "keep keep",
        "a turret under attack and a bite at home have it while they fight"
    );
    modl(server, "local s=game.surfaces[1] local b=s.find_entities_filtered{name='transport-belt'}[1] local first \
        for i=1,3 do local u=s.create_entity{name='small-biter',position={-42-i*0.6,0.5},force='enemy'} u.disabled_by_script=true first=first or u end \
        b.damage(1,game.forces.enemy,'physical',first) rcon.print(1)").await?;
    until(server, "it leaves for the bite at home", 60.0, "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.sally~=nil and j.aside~=nil and j.aside.kind=='clear'))").await?;
    until(server, "and back to watching them", 90.0, "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='clear' and j.fleet~=nil))").await?;
    Ok(())
}
