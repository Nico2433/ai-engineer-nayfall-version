use super::siege_guns::laid_over;
use super::*;

/// The cases of this file that were asked for, each on a server of its own.
pub(super) async fn cases(session: &Session, options: impl Fn() -> StartOptions) -> R<()> {
    if wanted("siegeacid") {
        session.server(options(), siege_acid).await?;
    }
    if wanted("guardacid") {
        session.server(options(), guard_acid).await?;
    }
    if wanted("acidwide") {
        session.server(options(), acid_wide).await?;
    }
    Ok(())
}

/// A worm's splash laid under the body in the middle of a siege, the turrets loaded, no unit about and the nest held still (it
/// can't die meanwhile): watched every tick for seven seconds, then the nest is let die (still disabled, a worm at no health is never removed), with the rockets spent on it given back. `then`: what else is done as it is laid.
async fn laid(server: &Server, case: &str, then: &str) -> R<Value> {
    let set = format!(
        "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        local s=e.surface for _,u in pairs(s.find_entities_filtered{{type='unit',force='enemy'}}) do u.destroy() end \
        local held=s.find_entities_filtered{{type={{'unit-spawner','turret'}},force='enemy'}} for _,n in ipairs(held) do n.disabled_by_script=true n.destructible=false end \
        storage.last=j.group[1] e.health=e.max_health local p={{x=e.position.x,y=e.position.y}} {then} \
        for dx=-1,1 do for dy=-1,1 do s.create_entity{{name='acid-splash-fire-worm-big',position={{p.x+dx,p.y+dy}},force='enemy'}} end end \
        local function d(a,b) return math.sqrt((a.x-b.x)^2+(a.y-b.y)^2) end \
        local function worm() local n=1e9 for _,w in ipairs(held) do if w.valid and w.type=='turret' then n=math.min(n,d(e.position,w.position)) end end return n end \
        local a={{t=0,inside=0,out=-1,low=e.health,walked=0,turret=1e9,worm_then=worm(),worm=0,stage='',shot=0}} storage.acid=a \
        script.on_nth_tick(1,function() a.t=a.t+1 if e.valid then a.low=math.min(a.low,e.health) \
          if s.count_entities_filtered{{type='fire',position=e.position,radius=1.6}}>0 then a.inside=a.inside+1 \
          elseif a.out<0 then a.out=a.t a.walked=d(p,e.position) a.worm=worm() a.stage=r.job and r.job.stage or '' \
            for _,t in ipairs(s.find_entities_filtered{{name='gun-turret'}}) do a.turret=math.min(a.turret,d(e.position,t.position)) end \
          elseif e.shooting_state.state~=defines.shooting.not_shooting then a.shot=a.shot+1 end end \
          if a.t>=420 then for _,n in ipairs(held) do if n.valid then n.destructible=true n.disabled_by_script=false end end e.insert{{name='rocket',count=60}} script.on_nth_tick(1,nil) end end) rcon.print('laid')"
    );
    let (done, _, last, ended) = laid_over(server, case, &set).await?;
    let got = server
        .mod_lua("rcon.print(helpers.table_to_json(storage.acid))")
        .await?;
    let a: Value = serde_json::from_str(got.trim()).unwrap_or_default();
    println!("{case}: {}", got.trim());
    check!(
        case,
        done && last == "0",
        "the siege goes on to its end: nest left {last}, {ended}"
    );
    Ok(a)
}

/// In the fire of its siege it steps off the splash, by its turrets and no nearer the worm than the stand's rule, and fires on.
async fn siege_acid(server: &Server) -> R<()> {
    let case = "defense/siegeacid";
    let a = laid(server, case, "").await?;
    let n = |k: &str| a[k].as_f64().unwrap_or(-1.0);
    check!(
        case,
        n("inside") <= 90.0 && n("out") >= 0.0 && n("walked") <= 6.0 && a["stage"] == "siege_fire",
        "off the splash by a short way, the siege still on: {a}"
    );
    check!(
        case,
        n("turret") <= 10.0 && n("worm") >= n("worm_then").min(30.0) && n("shot") > 0.0,
        "by its turrets, out of the worm's reach, still firing: {a}"
    );
    Ok(())
}

/// The same where only biters are waited for after the shells, with no safe spot set and none near: it steps out and waits on.
async fn guard_acid(server: &Server) -> R<()> {
    let case = "defense/guardacid";
    let a = laid(
        server,
        case,
        "j.stage='guard' j.guard_since,j.quiet_since,j.safe=game.tick,game.tick,nil",
    )
    .await?;
    check!(
        case,
        a["inside"].as_f64().unwrap_or(1e9) <= 90.0 && a["stage"] == "guard",
        "out of the splash, still on guard: {a}"
    );
    Ok(())
}

/// How far from its middle a medium worm's pool hurts a body, when a second spit has come down `off` tiles from the first (0: at the
/// same place). Eight pools, bodies round each every 0.05 tiles, sixteen ways. No prototype says it.
async fn pool_reach(server: &Server, off: f64) -> R<f64> {
    modl(server, &format!("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{{type='fire'}}) do x.destroy() end \
        for j=1,8 do local c={{x=-100+j*14+0.13*j,y=-90.5+0.11*j}} for n=0,1 do local to={{c.x+n*{off},c.y}} s.create_entity{{name='acid-stream-worm-medium',position={{to[1]-8,to[2]}},source_position={{to[1]-8,to[2]}},target_position=to,force='enemy'}} end end rcon.print(1)")).await?;
    wait_ticks(server, 150).await?;
    modl(server, "local s=game.surfaces[1] local men={} for j=1,8 do local c={x=-100+j*14+0.13*j,y=-90.5+0.11*j} local f=s.find_entities_filtered{type='fire',position=c,radius=5} \
        for a=0,15 do for k=0,60 do local d=0.5+k*0.05 local m=s.create_entity{name='character',position={f[1].position.x+d*math.cos(a*math.pi/8),f[1].position.y+d*math.sin(a*math.pi/8)},force='player'} \
        local near=1e9 for _,p in ipairs(f) do near=math.min(near,math.sqrt((m.position.x-p.position.x)^2+(m.position.y-p.position.y)^2)) end men[#men+1]={m,near} end end end storage.men=men rcon.print(1)").await?;
    wait_ticks(server, 40).await?;
    let far = modl(server, "local far=0 for _,v in ipairs(storage.men) do local m,d=v[1],v[2] if m.health<m.max_health then far=math.max(far,d) end m.destroy() end \
            for _,x in pairs(game.surfaces[1].find_entities_filtered{type='fire'}) do x.destroy() end storage.men=nil rcon.print(far)").await?;
    Ok(far.trim().parse().unwrap_or(-1.0))
}

/// A pool hurts farther from its middle than the 1.6 tiles first taken for it: a later spit near it feeds it, not a pool of its
/// own, and it then hurts where that one came down too. A real medium worm spits at where the engineer stands in its siege, and again
/// once it has stepped a tile back (held at each until the spit is on its way): after the step out no more acid hits. The same
/// standing idle, where only the fed side reaches. (Health is read every tick: nothing else can hurt it there, the stickers don't.)
async fn acid_wide(server: &Server) -> R<()> {
    let case = "defense/acidwide";
    let set = "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        local s=e.surface for _,u in pairs(s.find_entities_filtered{type='unit',force='enemy'}) do u.destroy() end \
        local held=s.find_entities_filtered{type={'unit-spawner','turret'},force='enemy'} for _,n in ipairs(held) do n.disabled_by_script=true n.destructible=false end \
        storage.last=j.group[1] e.health=e.max_health local p={x=e.position.x,y=e.position.y} local q={x=p.x-1,y=p.y} \
        local worm=s.create_entity{name='medium-worm-turret',position={p.x,p.y+20},force='enemy'} worm.destructible=false \
        local function pool(at) local n=1e9 for _,f in pairs(s.find_entities_filtered{name='acid-splash-fire-worm-medium'}) do \
          n=math.min(n,math.sqrt((at.x-f.position.x)^2+(at.y-f.position.y)^2)) end return n end \
        local a={t=0,spits=0,pools=0,freed=-1,hits=0,late=0,far=0,at=-1} storage.wide=a local seen,was={},e.health \
        script.on_nth_tick(1,function() a.t=a.t+1 if not e.valid then return end \
          if a.freed<0 then local flying=s.find_entities_filtered{name='acid-stream-worm-medium'} \
            for _,x in ipairs(flying) do local new=true for _,o in ipairs(seen) do if o==x then new=false end end if new then seen[#seen+1]=x end end \
            a.spits=#seen if a.spits>=2 and worm.valid then worm.disabled_by_script=true end \
            e.teleport(a.spits==0 and p or q) e.health=e.max_health was=e.health if worm.valid and a.spits<2 then worm.shooting_target=e end \
            if a.spits>=2 and #flying==0 then a.freed=a.t a.pools=s.count_entities_filtered{name='acid-splash-fire-worm-medium'} worm.destroy() end return end \
          if e.health<was then local d=pool(e.position) a.hits=a.hits+1 a.far=math.max(a.far,d) if a.t-a.freed>90 then a.late=a.late+1 end end was=e.health \
          if a.t-a.freed>=600 then a.at=pool(e.position) for _,n in ipairs(held) do if n.valid then n.destructible=true n.disabled_by_script=false end end \
            e.insert{name='rocket',count=60} script.on_nth_tick(1,nil) end end) rcon.print('laid')";
    let (done, _, last, ended) = laid_over(server, case, set).await?;
    let got = modl(server, "rcon.print(helpers.table_to_json(storage.wide))").await?;
    let siege: Value = serde_json::from_str(got.trim()).unwrap_or_default();
    println!("{case}: in the siege {}", got.trim());

    let (lone, fed) = (
        pool_reach(server, 0.0).await?,
        pool_reach(server, 1.0).await?,
    );
    println!(
        "{case} MEASURE a lone medium worm pool hurts a body up to {lone:.2} tiles from its middle, so 1.6 is out of it; one fed by a second spit 1 tile off, up to {fed:.2}"
    );
    // (Idle, nobody of the enemy's on the map: the pool's hit is no attack. A spit, another 1.6 tiles to its side after it, and the
    // engineer put down 2 tiles from the pool's middle on that side. A plain pool of the same kind lies far to the north of them.)
    let spit = |x: f64, y: f64| {
        format!(
            "local s=game.surfaces[1] local to={{{x},{y}}} s.create_entity{{name='acid-stream-worm-medium',position={{to[1],to[2]+8}},source_position={{to[1],to[2]+8}},target_position=to,force='enemy'}} rcon.print(1)"
        )
    };
    modl(server,
        "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.job=nil r.defense={kit_on=false} \
         for _,x in pairs(s.find_entities_filtered{}) do if x~=e and x.valid then x.destroy() end end e.teleport({0,0}) rcon.print(1)"
    )
    .await?;
    for (x, y) in [(30.0, 40.0), (28.4, 40.0), (30.0, 60.0)] {
        modl(server, &spit(x, y)).await?;
        wait_ticks(server, 60).await?;
    }
    // (Asked of the one place that says whether a spot is in the fire, with what the step out holds: 2.2 tiles from the fed pool's
    // middle, and 2.2 from the plain one's.)
    modl(server,
        "local r=storage.engineers[0] local e=r.entity local s=e.surface local H=mod('combat.defense').h \
         local f=s.find_entities_filtered{name='acid-splash-fire-worm-medium',position={30,40},radius=5} local plain=s.find_entities_filtered{name='acid-splash-fire-worm-medium',position={30,60},radius=2}[1] \
         local fed=f[1] e.teleport({fed.position.x-2,fed.position.y}) e.health=e.max_health \
         local a={t=0,pools=#f,hits=0,late=0,unit=tostring(fed.unit_number)} storage.wide=a local was=e.health \
         local function in_it(pool,dx) local p={x=pool.position.x+dx,y=pool.position.y} return H.burning(H.hazards_at(s,p,4,r.job.pool_reach),p) end \
         script.on_nth_tick(1,function() a.t=a.t+1 \
           if not a.plain and r.job and r.job.pool_reach then a.fed=in_it(fed,-2.2) a.plain=in_it(plain,2.2) a.same=r.job.pool_reach[1] and r.job.pool_reach[1].pool==fed storage.seen=r.job.pool_reach end \
           if e.health<was then a.hits=a.hits+1 if a.t>90 then a.late=a.late+1 end end was=e.health end) rcon.print(1)"
    )
    .await?;
    wait_ticks(server, 600).await?;
    let got = modl(server, "script.on_nth_tick(1,nil) local s=game.surfaces[1] local H=mod('combat.defense').h \
        for _,f in pairs(s.find_entities_filtered{name='acid-splash-fire-worm-medium',position={30,40},radius=5}) do f.destroy() end \
        local plain=s.find_entities_filtered{name='acid-splash-fire-worm-medium',position={30,60},radius=2}[1] local p={x=plain.position.x+2.2,y=plain.position.y} \
        storage.wide.gone=H.burning(H.hazards_at(s,p,4,storage.seen),p) storage.seen=nil \
        for _,f in pairs(s.find_entities_filtered{type='fire'}) do f.destroy() end rcon.print(helpers.table_to_json(storage.wide))").await?;
    let idle: Value = serde_json::from_str(got.trim()).unwrap_or_default();
    println!("{case}: idle on the fed side {}", got.trim());

    let n = |v: &Value, k: &str| v[k].as_f64().unwrap_or(-1.0);
    // (A fire has no unit number: the pool is told by the entity the hit names, the same one a search finds.)
    check!(
        case,
        idle["same"] == true && idle["unit"] == "nil",
        "the pool is told by the entity itself: {idle}"
    );
    check!(
        case,
        n(&idle, "fed") > 0.0 && n(&idle, "plain") == 0.0 && n(&idle, "gone") == 0.0,
        "2.2 tiles off: in the fed pool, free of a plain one of its kind, also once the fed one is gone: {idle}"
    );
    check!(
        case,
        lone > 1.0 && lone <= 1.6 && fed >= lone + 0.4,
        "a lone pool is within 1.6, a fed one reaches farther: {lone} and {fed}"
    );
    check!(
        case,
        n(&siege, "spits") >= 2.0 && n(&siege, "hits") > 0.0 && n(&siege, "late") == 0.0,
        "two spits of a worm in its siege: hit, stepped out, and no hit after: {siege}"
    );
    check!(
        case,
        n(&idle, "hits") > 0.0 && n(&idle, "late") == 0.0,
        "idle where only the fed side reaches: out of it, and no hit after: {idle}"
    );
    check!(
        case,
        done && last == "0",
        "the siege goes on to its end: nest left {last}, {ended}"
    );
    Ok(())
}
