//! Where it flees (combat/defense_reaction.lua, `flee_to`): one answer, kept while it is good. `CASE=flee,fleeways,runheld,fleeworm,fleewater,fleehome`.

use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || StartOptions::port(ports::DEFENSE_FLEE);
    if wanted("flee") {
        session.server(options(), near_home).await?;
    }
    if wanted("fleeways") {
        session.server(options(), ways).await?;
    }
    if wanted("runheld") {
        session.server(options(), firing).await?;
    }
    if wanted("fleeworm") {
        session.server(options(), past_worms).await?;
    }
    if wanted("fleewater") {
        session.server(options(), past_water).await?;
    }
    if wanted("fleehome") {
        session.server(options(), home_past_worm).await?;
    }
    Ok(())
}

/// Bare, home far behind, two biters after it, its turrets past three small worms: it goes round them and gets there. A worm
/// on the way barred the turrets, it turned away, the worm dropped out of sight and it turned back, until it died (10 of 10
/// plays; this is one of them).
async fn past_worms(server: &Server) -> R<()> {
    worm_flight(
        server,
        "defense/fleeworm",
        "r.auto.home={x=-400,y=0} \
         for i=0,2 do local t=s.create_entity{name='gun-turret',position={80+3*i,0},force=e.force} t.insert{name='firearm-magazine',count=20} end \
         for i=0,2 do s.create_entity{name='small-worm-turret',position=s.find_non_colliding_position('small-worm-turret',{45+1.5*i,6},8,0.25),force='enemy'} end ",
        2,
        83,
    )
    .await
}

/// The point by the worm's near side in a lake's lee, 11 tiles short of it: round its other side. (It came from the west, stopped
/// at the shore and was bitten dead there: a play of the evaluator's, `shore|s|11 short`, lost 8 of 8.)
async fn past_water(server: &Server) -> R<()> {
    worm_flight(
        server,
        "defense/fleewater",
        "r.auto.home={x=0,y=0} local wet={} for x=34,74 do for y=-53,-27 do wet[#wet+1]={name='water',position={x,y}} end end s.set_tiles(wet) \\
         for i=0,1 do local t=s.create_entity{name='gun-turret',position={110,5*i},force=e.force} t.insert{name='firearm-magazine',count=20} end \\
         s.create_entity{name='small-worm-turret',position={45,4},force='enemy'} ",
        3,
        110,
    )
    .await
}

/// No turrets, a worm on the way home: round it too (it ran straight through).
async fn home_past_worm(server: &Server) -> R<()> {
    worm_flight(
        server,
        "defense/fleehome",
        "r.auto.home={x=140,y=0} s.create_entity{name='medium-worm-turret',position={45,4},force='enemy'} ",
        1,
        140,
    )
    .await
}

/// Bare at (0, 0), `biters` small ones behind it, in the world `setup` makes: it gets within 12 tiles of (`goal`, 0) alive.
async fn worm_flight(server: &Server, case: &str, setup: &str, biters: u32, goal: i32) -> R<()> {
    let _feed = kitnext::world(server).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface r.defense={{kit_on=false}} e.clear_items_inside() e.teleport({{0,0}}) \
         r.auto=r.auto or {{}} e.force.chart(s,{{{{-100,-100}},{{200,100}}}}) {setup}\
         for i=0,{biters}-1 do local u=s.create_entity{{name='small-biter',position={{-12+1.5*i,0}},force='enemy'}} \
           u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.by_enemy}} end storage.ran={{near=999}} rcon.print(1)"
    ))
    .await?;
    let look = format!(
        "local e=storage.engineers[0].entity local p=storage.ran if e and e.valid then p.near=math.min(p.near,((e.position.x-{goal})^2+e.position.y^2)^0.5) end \
        rcon.print(math.floor(p.near)..' '..tostring(e and e.valid or false)..' '..tostring(p.near<=12 or not (e and e.valid)))"
    );
    let mut got = String::new();
    server
        .until("it gets there or dies", 60.0, async || {
            got = modl(server, &look).await?.trim().to_string();
            Ok(got.ends_with("true").then_some(()))
        })
        .await?;
    let near: f64 = got
        .split(' ')
        .next()
        .unwrap_or("999")
        .parse()
        .unwrap_or(999.0);
    check!(
        case,
        near <= 12.0 && got.split(' ').nth(1) == Some("true"),
        "nearest it got to where it ran, alive: {got}"
    );
    Ok(())
}

/// Bare, just out from home with four biters faster than it behind: it runs through home and on. It keeps its mind, and runs
/// while bitten (it flipped between home and away every 10 ticks, and stood there).
async fn near_home(server: &Server) -> R<()> {
    let case = "defense/flee";
    let _feed = kitnext::world(server).await?;
    modl(server, &format!(
        "local e={E} e.clear_items_inside() e.teleport({{12,0}}) for i=1,4 do local u=e.surface.create_entity{{name='small-biter',position={{29+i%2,i-2}},force='enemy'}} \
         u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.by_enemy}} end rcon.print(1)"
    ))
    .await?;
    // (The level's own script watches: every 10 ticks where it stands and whether it was bitten, its health made whole again.)
    server
        .lua(&format!(
            "storage.track={{}} script.on_nth_tick(10,function() local e={E} if not e or #storage.track>=120 then return end \
             storage.track[#storage.track+1]={{e.position.x,e.position.y,e.health<e.max_health and 1 or 0}} e.health=e.max_health end) rcon.print(1)"
        ))
        .await?;
    wait_ticks(server, 1210).await?;
    let got = server
        .lua("local t=storage.track local back,slow,bitten,last=0,0,0,nil \
              for i=4,#t,3 do local dx,dy=t[i][1]-t[i-3][1],t[i][2]-t[i-3][2] if last and dx*last[1]+dy*last[2]<0 then back=back+1 end if dx*dx+dy*dy>1 then last={dx,dy} end end \
              for i=7,#t,6 do local hurt=0 for j=i-5,i do hurt=math.max(hurt,t[j][3]) end if hurt==1 then bitten=bitten+1 \
                if (t[i][1]-t[i-6][1])^2+(t[i][2]-t[i-6][2])^2<36 then slow=slow+1 end end end \
              rcon.print(back..' '..slow..' '..bitten..' '..#t..' '..string.format('%.0f %.0f',t[#t][1],t[#t][2]))")
        .await?;
    let n: Vec<i64> = got
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    check!(
        case,
        n.len() == 6 && n[3] >= 100 && n[2] >= 3,
        "scene (turns, slow seconds, bitten seconds, samples, x, y): {got}"
    );
    // (Home, then away: one turn, two with the biters caught up round it.)
    check!(
        case,
        n[0] <= 2,
        "it turned back {} times in 20 s: {got}",
        n[0]
    );
    check!(
        case,
        n[1] <= 1,
        "{} of {} seconds it was bitten it made under 6 tiles: {got}",
        n[1],
        n[2]
    );
    Ok(())
}

/// A few rounds and fifteen biters faster than it: it runs for its turrets and gets there. Firing as it ran, the gun's own
/// slow-down let them close round it, and with rounds it never arrived.
async fn firing(server: &Server) -> R<()> {
    let case = "defense/runheld";
    let _feed = kitnext::world(server).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} r.defense={{kit_on=false}} e.clear_items_inside() e.teleport({{0,0}}) \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} e.health=e.max_health \
         e.get_inventory(defines.inventory.character_guns).insert{{name='submachine-gun'}} e.insert{{name='firearm-magazine',count=5}} \
         for i=0,3 do local t=e.surface.create_entity{{name='gun-turret',position={{50+3*(i%2),-2+4*math.floor(i/2)}},force=e.force}} t.insert{{name='firearm-magazine',count=50}} end \
         for i=1,15 do local a,d=i*2*math.pi/15,14+(i*5)%9 local u=e.surface.create_entity{{name=i<=10 and 'small-biter' or 'medium-biter',position={{d*math.cos(a),d*math.sin(a)}},force='enemy'}} \
           u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.by_damage}} end storage.ran={{near=999}} rcon.print(1)"
    ))
    .await?;
    let look = "local e=storage.engineers[0].entity local p=storage.ran if e and e.valid then local d=((e.position.x-51.5)^2+e.position.y^2)^0.5 p.near=math.min(p.near,d) \
        local m=e.get_inventory(defines.inventory.character_ammo)[1] if p.near>15 then p.rounds=m.valid_for_read and (m.count-1)*10+m.ammo or 0 end end \
        rcon.print(math.floor(p.near)..' '..tostring(p.rounds)..' '..tostring(p.near<=12 or not (e and e.valid)))";
    let mut got = String::new();
    server
        .until("it gets to its turrets or dies", 60.0, async || {
            got = modl(server, look).await?.trim().to_string();
            Ok(got.ends_with("true").then_some(()))
        })
        .await?;
    let near: f64 = got
        .split(' ')
        .next()
        .unwrap_or("999")
        .parse()
        .unwrap_or(999.0);
    check!(case, near <= 12.0, "nearest it got to its turrets: {near}");
    let rounds = got.split(' ').nth(1).unwrap_or("");
    check!(
        case,
        rounds == "50",
        "it fired on the way: {rounds} of 50 rounds left when 15 tiles off"
    );
    Ok(())
}

/// The choice itself, asked with things placed: where the body stands, the biters about it, turrets, home.
async fn ways(server: &Server) -> R<()> {
    let case = "defense/fleeways";
    let _feed = kitnext::world(server).await?;
    // ask(x, y, biters, job): the answer and the point (a biter is x, y and a kind, small if none), for the body at x, y; `job` carries what it has given up.
    const ASK: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface \
        local function ask(x,y,biters,job) e.teleport({x,y}) for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end local list={} \
          for _,p in ipairs(biters) do list[#list+1]=s.create_entity{name=p[3] or 'small-biter',position={p[1],p[2]},force='enemy'} end \
          local at,where=mod('defense').flee_to(r,job or {},list,game.tick) return where,at,job end \
        local function turret(x,y) local t=s.create_entity{name='gun-turret',position={x,y},force=e.force} t.insert{name='firearm-magazine',count=10} return t end \
        local function fresh() for _,t in pairs(s.find_entities_filtered{type='ammo-turret'}) do t.destroy() end r.auto=r.auto or {} r.auto.home=nil end \
        local out={} local function row(name,ok,said) if not ok then out[#out+1]=name..': '..tostring(said) end end e.clear_items_inside() fresh() ";
    let rows = [
        (
            "home behind it",
            "local w=ask(20,0,{{35,0},{35,2}}) row('home behind it',w=='home',w)",
        ),
        (
            "them between it and home",
            "local w,at=ask(40,0,{{25,0},{25,2}}) row('them between',w~='home' and at.x>40,w..' '..at.x)",
        ),
        (
            "home with them on it",
            "local w,at=ask(2,0,{{9,0},{9,2}}) row('arrived, on it',w~='home' and at.x<2,w..' '..at.x)",
        ),
        (
            "home, them still far",
            "local w=ask(2,0,{{30,0}}) row('arrived, far',w=='home',w)",
        ),
        (
            "what it gave up stays given up",
            "local j={} ask(40,0,{{25,0}},j) local w=ask(10,0,{{25,0}},j) row('no going back',w~='home',w)",
        ),
        (
            "turrets with rounds",
            "turret(20,30) local w=ask(20,0,{{35,0}}) row('turrets',w=='its loaded turrets',w) fresh()",
        ),
        (
            "a turret the far side of spitters",
            "turret(60,0) local w=ask(20,0,{{35,0,'small-spitter'},{35,2,'small-spitter'}}) row('turret past spitters',w=='home',w) fresh()",
        ),
        // (By them it stands beyond them: what chases it has to pass the turrets. It stood three tiles short, on the biters' side.)
        (
            "behind the turret",
            "turret(60,0) local w,at=ask(20,0,{{10,0},{10,2}}) row('behind the turret',w=='its loaded turrets' and at.x>62,w..' '..at.x) fresh()",
        ),
        // (They bite wherever it runs: only turrets end that chase. Turned away, bare and with no turret at home, it died.)
        (
            "a turret the far side of biters that catch it",
            "turret(60,0) local w=ask(20,0,{{35,0},{35,2}}) row('turret past biters',w=='its loaded turrets',w) fresh()",
        ),
        (
            "a turret it runs to, the biters ahead of it now",
            "turret(60,0) local j={} ask(20,0,{{5,0},{5,2}},j) local w=ask(30,0,{{33,0},{33,2}},j) row('overtaken',w=='its loaded turrets',w) fresh()",
        ),
        (
            "falling back, turrets past the biters and turrets behind",
            "turret(60,0) turret(-60,0) local w,at=ask(20,0,{{35,0},{35,2}},{keep='retreating'}) row('fell back, clear way first',w=='its loaded turrets' and at.x<20,w..' '..at.x) fresh()",
        ),
        (
            "falling back, only turrets past the biters",
            "turret(60,0) local w,at=ask(20,0,{{35,0},{35,2}},{keep='retreating'}) row('fell back past them',w=='its loaded turrets',w..' '..at.x) fresh()",
        ),
        (
            "a turret beside it, them between",
            "turret(30,0) local w=ask(20,0,{{25,3},{25,-3}}) row('turret beside',w=='its loaded turrets',w) fresh()",
        ),
        (
            "fallen back from turrets they are on",
            "turret(22,0) local w=ask(20,0,{{23,0},{23,1}},{keep='retreating'}) row('fell back',w~='its loaded turrets',w) fresh()",
        ),
        (
            "the turrets fell",
            "local t=turret(20,30) local j={} local a=ask(20,0,{{35,0}},j) t.get_inventory(defines.inventory.turret_ammo).clear() local b=ask(20,0,{{35,0}},j) row('turrets fell',a=='its loaded turrets' and b=='home',a..' then '..b) fresh()",
        ),
        // (Backing off leans where a flight would go: not to turrets the far side of spitters.)
        (
            "kiting, a turret the far side of spitters",
            "turret(60,0) e.teleport({20,0}) for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end local list={} \
             for _,x in ipairs({27,35}) do list[#list+1]=s.create_entity{name='small-spitter',position={x,0},force='enemy'} end \
             r.defense=r.defense or {} r.defense.refuge=nil mod('defense').kite(r,list) local at=r.defense.refuge.at \
             row('kiting leans',at.x<20,at.x..' '..at.y) fresh()",
        ),
        (
            "its own home",
            "r.auto.home={x=20,y=40} local w,at=ask(20,0,{{35,0}}) row('own home',w=='home' and at.y==40,w..' '..at.y) fresh()",
        ),
        (
            "water behind it",
            "local t={} for x=-20,14 do for y=-8,8 do t[#t+1]={name='water',position={x,y}} end end s.set_tiles(t) \
             local w,at=ask(20,0,{{35,0},{35,2}},{spent={home=true}}) local dx,dy=at.x-20,at.y local l=math.sqrt(dx*dx+dy*dy) \
             local wet=false for d=2,10,2 do if s.get_tile(20+dx/l*d,dy/l*d).name=='water' then wet=true end end \
             row('water behind',not wet and dx<=0.1,string.format('%s %.0f %.0f',w,at.x,at.y))",
        ),
    ];
    for (name, code) in rows {
        let got = modl(
            server,
            &format!("{ASK} {code} rcon.print('['..table.concat(out,'; ')..']')"),
        )
        .await?;
        check!(case, got.trim() == "[]", "{name}: {got}");
    }
    Ok(())
}
