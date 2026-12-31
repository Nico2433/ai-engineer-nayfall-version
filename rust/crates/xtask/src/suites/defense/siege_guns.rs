use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("gunsiege") {
        session.server(options(), siege_guns).await?;
    }
    if wanted("siegerounds") {
        session.server(options(), siege_rounds).await?;
    }
    if wanted("siegeout") {
        session.server(options(), siege_ran_out).await?;
    }
    if wanted("siegeover") {
        session.server(options(), siege_over).await?;
    }
    if wanted("siegeclose") {
        session.server(options(), siege_close).await?;
    }
    if wanted("siegewalk") {
        session.server(options(), siege_walk).await?;
    }
    if wanted("siegespot") {
        session.server(options(), siege_spot).await?;
    }
    if wanted("siegepocket") {
        session.server(options(), siege_pocket).await?;
    }
    if wanted("siegeshut") {
        session.server(options(), siege_shut).await?;
    }
    if wanted("siegeacid") {
        session.server(options(), siege_acid).await?;
    }
    if wanted("guardacid") {
        session.server(options(), guard_acid).await?;
    }
    if wanted("siegeunder") {
        session.server(options(), siege_under).await?;
    }
    if wanted("siegewithout") {
        session.server(options(), siege_without).await?;
    }
    if wanted("siegesecond") {
        session.server(options(), siege_second).await?;
    }
    Ok(())
}

/// The vanilla stand-ins: a submachine gun for the bulk and a rocket launcher as the long, heavy gun.
pub(super) async fn gear(server: &Server, rockets: i32, smg_rounds: i32) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface mod('jobs').cancel(r) r.job=nil r.engage=nil r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 game.forces.enemy.set_evolution_factor(0.3,s) \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
         g[1].set_stack{{name='submachine-gun'}} g[2].set_stack{{name='rocket-launcher'}} \
         if {smg_rounds}>0 then a[1].set_stack{{name='piercing-rounds-magazine',count={smg_rounds}}} end a[2].set_stack{{name='rocket',count={rockets}}} rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// A biter that stands and bites nothing.
async fn biter(server: &Server, kind: &str, x: f64) -> R<()> {
    modl(server, &format!(
        "local u=game.surfaces[1].create_entity{{name='{kind}',position={{{x},0}},force='enemy'}} u.disabled_by_script=true rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Rockets left, in the slot and the pack.
async fn rockets(server: &Server) -> R<f64> {
    num(
        server,
        &format!("local e={E} rcon.print(e.get_item_count('rocket'))"),
    )
    .await
}

pub(super) async fn siege_guns(server: &Server) -> R<()> {
    let case = "defense/gunsiege";
    let mut feed = kitnext::world(server).await?;

    // A small biter past the submachine gun's reach: not worth a rocket. The gun is in hand and waits.
    gear(server, 20, 50).await?;
    biter(server, "small-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    let hand = modl(server, &format!("local e={E} rcon.print(e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index].name)")).await?;
    check!(
        case,
        rockets(server).await? == 20.0 && hand.trim() == "submachine-gun",
        "a small biter out of the gun's reach is waited for: {} rockets, {hand} in hand",
        rockets(server).await?
    );
    // One the submachine gun hardly scratches: that is what the rockets are for.
    gear(server, 20, 50).await?;
    biter(server, "behemoth-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    check!(
        case,
        rockets(server).await? < 20.0,
        "a behemoth, which the gun hardly scratches, gets rockets"
    );
    // Nothing else with rounds: the rockets go.
    gear(server, 20, 0).await?;
    biter(server, "small-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    check!(
        case,
        rockets(server).await? < 20.0,
        "with no other gun loaded the rockets are used"
    );
    // While a siege is planned, its rockets are its own: a behemoth on the way gets one only past what the plan counts on, or
    // when the engineer is badly hurt.
    gear(server, 8, 50).await?;
    biter(server, "behemoth-biter", 28.0).await?;
    let asked = modl(server, "local r=storage.engineers[0] local e=r.entity local K=mod('defense').kit \
        r.job={kind='clear',stage='siege_muster',plan={method='siege',gun=2,ammo='rocket',mags=10}} mod('clear').keeps(r.job) \
        local function gun() r.engage=nil local x=mod('engineer').engage(r) return x and x.gun or 'none' end \
        local out=gun() e.get_inventory(defines.inventory.character_ammo)[2].count=15 out=out..' '..gun() \
        e.get_inventory(defines.inventory.character_ammo)[2].count=8 e.health=e.max_health*0.3 out=out..' '..gun() \
        r.job=nil r.engage=nil e.health=e.max_health rcon.print(out)").await?;
    check_eq!(
        case,
        asked.trim(),
        "none rocket-launcher rocket-launcher",
        "reserved, spare, and to save its life"
    );

    // A siege called off while it fires: the trigger is let go of, not held on the old spot until the rounds are gone.
    gear(server, 40, 50).await?;
    let trigger = "e.shooting_state.state==defines.shooting.not_shooting and 'free' or 'pulled'";
    let pulled = modl(server, &format!("local r=storage.engineers[0] local e={E} mod('engineer').aim(r,{{slot=2,at={{x=60,y=0}}}}) mod('jobs').cancel(r) rcon.print({trigger})")).await?;
    wait_ticks(server, 60).await?;
    let after = modl(server, &format!("local e={E} rcon.print({trigger})")).await?;
    check_eq!(
        case,
        format!("{} {}", pulled.trim(), after.trim()),
        "pulled free",
        "called off, a second later the trigger is free"
    );

    // A siege: small biters stand behind it, beyond the submachine gun's reach, while it fires at the nest. No rocket goes to
    // them, and nothing takes the gun from the siege.
    gear(server, 60, 100).await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=100}} \
         storage.nest={{}} for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}},{{'biter-spawner',90,0}},{{'biter-spawner',83,0}}}}) do storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end storage.bait=nil rcon.print(1)"
    ))
    .await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        started["first"]["method"],
        json!("siege"),
        "a siege: {started}"
    );
    // (Looked at every few ticks: whether the bait is laid, ticks seen with another gun in hand while nothing is near, nests
    // standing, bait whole.)
    let look = "local r=storage.engineers[0] local e=r.entity local j=r.job local firing=j and j.stage=='siege_fire' \
        if firing and not storage.bait then storage.bait={} for i=1,4 do local u=e.surface.create_entity{name='small-biter',position={e.position.x-24,e.position.y-6+i*3},force='enemy'} u.disabled_by_script=true storage.bait[i]=u end end \
        local taken=0 \
        local n,w=0,0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end for _,u in ipairs(storage.bait or {}) do if u.valid and u.health>=u.max_health then w=w+1 end end \
        rcon.print(taken..' '..n..' '..w..' '..e.get_item_count('rocket'))";
    // (Once, in the middle of it: a biter close behind, with the siege's turrets switched off, so that only the engineer can hurt
    // it. Looked at two seconds later, still in the siege.)
    let close = "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        for _,t in ipairs(j.turrets) do if t.valid then t.disabled_by_script=true end end storage.off=j.turrets \
        storage.foe=e.surface.create_entity{name='medium-biter',position={e.position.x-8,e.position.y},force='enemy'} storage.foe.disabled_by_script=true rcon.print('laid')";
    let hurt = "local r=storage.engineers[0] local j=r.job local f=storage.foe local out=tostring(j and j.stage)..' '..tostring(not f.valid or f.health<f.max_health) \
        if f.valid then f.destroy() end for _,t in ipairs(storage.off) do if t.valid then t.disabled_by_script=false end end rcon.print(out)";
    let far = close
        .replace("medium-biter", "medium-spitter")
        .replace("e.position.x-8", "e.position.x-14");
    let mut spat: Option<String> = None;
    server.lua("game.speed=1 rcon.print(1)").await?;
    // (The rockets held on the tick the last of the nest dies, noted by the game: a poll can come after the job has ended.)
    modl(server, &format!(
        "local e={E} storage.down=nil script.on_nth_tick(1, function() for _,t in ipairs(storage.nest) do if t.valid then return end end \
        storage.down=e.get_item_count('rocket') script.on_nth_tick(1, nil) end) rcon.print(1)"
    ))
    .await?;
    let begin = std::time::Instant::now();
    let mut shot: Option<String> = None;
    while feed.count("job_done") == done && feed.count("job_failed") == failed {
        if begin.elapsed().as_secs() > 150 {
            break;
        }
        modl(server, look).await?;
        if shot.is_none() && modl(server, close).await?.trim() == "laid" {
            wait_ticks(server, 120).await?;
            shot = Some(modl(server, hurt).await?.trim().to_string());
        } else if shot.is_some() && spat.is_none() && modl(server, &far).await?.trim() == "laid" {
            // (A spitter reaches from farther than a biter has to come: it is the other gun's too.)
            wait_ticks(server, 120).await?;
            spat = Some(modl(server, hurt).await?.trim().to_string());
        }
        feed.poll().await?;
    }
    let seen = modl(server, look).await?.trim().to_string();
    let down = modl(
        server,
        "script.on_nth_tick(1, nil) rcon.print(tostring(storage.down))",
    )
    .await?;
    let down = down.trim();
    check_eq!(
        case,
        shot.as_deref(),
        Some("siege_fire true"),
        "a biter close by during the siege is shot with the other gun"
    );
    check_eq!(
        case,
        spat.as_deref(),
        Some("siege_fire true"),
        "a spitter within its own reach during the siege is shot with the other gun"
    );
    let v: Vec<&str> = seen.split_whitespace().collect();
    // (The biters behind are past the other gun's reach until it walks back to them: nothing of the heavy gun goes to them.)
    check!(
        case,
        v.len() == 4 && v[1] == "0" && down == v[3],
        "the nest down and no rocket spent on the biters after it: rockets when it fell {down}, last (nests, whole biters, rockets) {seen} ({:?})",
        feed.of("job_failed").last().map(|e| e["data"].to_string())
    );
    Ok(())
}

/// Where the siege's nest stands, the same for every part of `siegerounds`: a worm and four spawners.
const NEST: &str = "local e={E} local s=e.surface game.forces.enemy.set_evolution_factor(0.6,s) \
    e.force.set_ammo_damage_modifier('rocket',0) e.force.set_gun_speed_modifier('rocket',0) storage.nest={} \
    for _,n in ipairs({{'small-worm-turret',80,0},{'biter-spawner',84,6},{'biter-spawner',84,-6},{'biter-spawner',90,0},{'biter-spawner',83,0}}) do \
    storage.nest[#storage.nest+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end";

pub(super) async fn siege_rounds(server: &Server) -> R<()> {
    let case = "defense/siegerounds";
    let mut feed = kitnext::world(server).await?;
    // What the mod reads for a thing not there yet is what the game gives one that is: nests grow with evolution, worms and
    // units don't.
    let off = modl(server, "local s=game.surfaces[1] local M=mod('enemies') local out={} for _,ev in ipairs({0,0.4,0.9}) do game.forces.enemy.set_evolution_factor(ev,s) \
        for _,n in ipairs({'biter-spawner','small-worm-turret','small-biter'}) do local t=s.create_entity{name=n,position={200,200},force='enemy'} \
        local read=M.max_health(t.prototype,s) if math.abs(read-t.max_health)>1 then out[#out+1]=n..' at '..ev..': read '..read..' has '..t.max_health end t.destroy() end end rcon.print(table.concat(out,'; '))").await?;
    check_eq!(case, off.trim(), "", "health read as the game gives it");
    let nest = NEST.replace("{E}", E);
    let stock = "e.insert{name='gun-turret',count=14} e.insert{name='piercing-rounds-magazine',count=400} rcon.print(1)";

    // With enough rockets: the plan's shots cover what is really fired, and aren't twice it.
    gear(server, 80, 100).await?;
    modl(server, &format!("{nest} {stock}")).await?;
    // (The game raises a spawner's health with evolution: the premise of the case.)
    let raised = modl(
        server,
        "local t=storage.nest[2] rcon.print(tostring(t.max_health>t.prototype.get_max_health()))",
    )
    .await?;
    check_eq!(
        case,
        raised.trim(),
        "true",
        "spawners carry more than their prototype's health"
    );
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        started["first"]["method"],
        json!("siege"),
        "a siege: {started}"
    );
    server.lua("game.speed=4 rcon.print(1)").await?;
    let mut planned = 0.0;
    let begin = std::time::Instant::now();
    while feed.count("job_done") == done
        && feed.count("job_failed") == failed
        && begin.elapsed().as_secs() < 150
    {
        let now = modl(
            server,
            "local j=storage.engineers[0].job rcon.print(j and j.plan and j.plan.rounds or 0)",
        )
        .await?;
        planned = now.trim().parse::<f64>().unwrap_or(0.0).max(planned);
        feed.poll().await?;
    }
    let fired = 80.0 - rockets(server).await?;
    let standing = modl(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        case,
        standing.trim() == "0" && fired <= planned && fired * 2.0 >= planned,
        "the nest falls within the shots planned: {planned} planned, {fired} fired, {} standing",
        standing.trim()
    );

    // With too few: said before it starts, with the number; nothing is fired.
    // (No turrets carried, so no other way is open either.)
    gear(server, 22, 100).await?;
    modl(server, &format!("{nest} rcon.print(1)")).await?;
    let refused = tool(&feed, "clear", json!({"x": 80, "y": 0})).await;
    let said = match &refused {
        Ok(v) => v.to_string(),
        Err(e) => e.to_string(),
    };
    check!(
        case,
        said.contains("rocket") && said.contains("wanted, 22 held"),
        "too few rockets are said with their number before it starts: {said}"
    );
    Ok(())
}

/// Rockets for the plan and no more than the biters may take: said before it starts. Run out, it takes its turrets back and says
/// what is left, where, and how many more it needs.
pub(super) async fn siege_ran_out(server: &Server) -> R<()> {
    let case = "defense/siegeout";
    let mut feed = kitnext::world(server).await?;
    let nest = NEST.replace("{E}", E);
    let stock = "e.insert{name='gun-turret',count=14} e.insert{name='piercing-rounds-magazine',count=400} rcon.print(1)";
    // (How many the plan wants, as the refusal for too few says it.)
    gear(server, 2, 100).await?;
    modl(server, &format!("{nest} rcon.print(1)")).await?;
    let refused = tool(&feed, "clear", json!({"x": 80, "y": 0})).await;
    let said = match &refused {
        Ok(v) => v.to_string(),
        Err(e) => e.to_string(),
    };
    let wanted: i32 = said
        .split(" wanted, 2 held")
        .next()
        .and_then(|t| t.rsplit([' ', '(']).next())
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("no count in the refusal: {said}"))?;

    gear(server, wanted, 100).await?;
    modl(server, &format!("{nest} {stock}")).await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    let warned = started["first"]["may_end_short"].as_str().unwrap_or("");
    check!(
        case,
        warned.contains(&format!("I have {wanted} rounds for about"))
            && warned.contains("may end short"),
        "said before it starts: {started}"
    );
    // (It runs out in the middle of its fire.)
    server.lua("game.speed=4 rcon.print(1)").await?;
    let cut = "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        local a=e.get_inventory(defines.inventory.character_ammo)[2] a.clear() e.remove_item{name='rocket',count=1000} rcon.print('cut')";
    let begin = std::time::Instant::now();
    while modl(server, cut).await?.trim() != "cut" {
        check!(case, begin.elapsed().as_secs() < 90, "it never fires");
    }
    feed.until(server, "the siege to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let end = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    let why = end["stopped"].as_str().unwrap_or("");
    check!(
        case,
        why.contains("more rocket") && why.contains("left at {x = ") && why.contains("taken back"),
        "what is left, where, how many more, and the turrets: {end} {:?}",
        feed.of("job_failed").last()
    );
    let turrets = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name='gun-turret'})",
    )
    .await?;
    check!(case, turrets == 0.0, "none is left standing: {turrets}");
    Ok(())
}

/// A siege that ends with its turrets up and biters coming: waiting to fetch them it is an engineer like any other. It shoots or
/// leaves, and goes back for them once it is calm.
pub(super) async fn siege_over(server: &Server) -> R<()> {
    let case = "defense/siegeover";
    let mut feed = kitnext::world(server).await?;
    let nest = NEST.replace("{E}", E);
    gear(server, 60, 100).await?;
    modl(server, &format!("{nest} e.insert{{name='gun-turret',count=14}} e.insert{{name='piercing-rounds-magazine',count=400}} rcon.print(1)")).await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    // In the middle of its fire: its time up (it ends with its turrets standing), its turrets silent, and biters on it. Laid by
    // the game on the first tick it fires, and judged every tick: laid when a poll saw it, the nest had sent more biters the later
    // that was (a second or two in: the engineer dead; at once: untouched).
    modl(server, "storage.over=nil script.on_nth_tick(1,function() local r=storage.engineers[0] local e,j,o=r.entity,r.job,storage.over \
        if not o then if not (j and j.stage=='siege_fire') then return end \
          j.fell={since=j.since,n=0,tick=-1000000} \
          o={up=0,low=100,t=0,from=e.position,sent={}} storage.over=o \
          for _,t in pairs(e.surface.find_entities_filtered{name='gun-turret'}) do t.disabled_by_script=true o.up=o.up+1 end \
          for i=1,6 do local u=e.surface.create_entity{name='medium-biter',position={e.position.x-14,e.position.y+i-3},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} o.sent[i]=u end \
          game.speed=1 return end \
        o.t=o.t+1 o.left=0 for _,u in pairs(o.sent) do if u.valid then o.left=o.left+1 end end \
        o.health,o.away=0,0 if e and e.valid then o.health=math.floor(100*e.health/e.max_health) o.away=math.floor(((e.position.x-o.from.x)^2+(e.position.y-o.from.y)^2)^0.5) end \
        o.low=math.min(o.low,o.health) \
        if o.low<50 or o.left==0 or o.away>=30 or o.t>=1800 then o.done=true script.on_nth_tick(1,nil) end end) rcon.print(1)").await?;
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    let begin = std::time::Instant::now();
    let said = loop {
        let said = modl(server, "local o=storage.over if o and o.done then rcon.print(o.up..' '..o.low..' '..o.left..' '..o.away..' '..o.t) else rcon.print('') end").await?;
        if !said.trim().is_empty() {
            break said;
        }
        check!(
            case,
            begin.elapsed().as_secs() < 150,
            "it never fires, or the fight never ends"
        );
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    };
    let n: Vec<u32> = said
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    check!(case, n.len() == 5, "the fight: {said}");
    let (up, low, left, away, ticks) = (n[0], n[1], n[2], n[3], n[4]);
    println!(
        "siegeover: {left} of the six left, {away} tiles away after {ticks} ticks, lowest health {low}%"
    );
    check!(case, up >= 2, "turrets up: {up}");
    check!(
        case,
        low >= 50,
        "bitten while it waits: {low}% health, {left} biters"
    );
    // (It fights them down or it gets away: not where it stood, silent, with all of them on it.)
    check!(
        case,
        left == 0 || away >= 30,
        "it neither shot them nor left: {left} of six on it, {away} tiles moved, lowest {low}%"
    );
    // Calm (the nest gone with its units, which keep coming while it stands): it goes and fetches them.
    modl(server, "for _,x in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do x.destroy() end game.speed=4 rcon.print(1)").await?;
    feed.until(server, "the siege to end", 150.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let turrets = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name='gun-turret'})",
    )
    .await?;
    check!(
        case,
        turrets == 0.0,
        "calm again, it fetched them: {turrets} standing {:?}",
        feed.of("job_done").last()
    );
    Ok(())
}

/// A siege that is firing, its scene laid over by `set` (which answers nothing until it has), played to the job's end: what is
/// left standing of its turrets and of the last nest (`storage.last`), and the scene as `set` told it.
pub(super) async fn laid_over(
    server: &Server,
    case: &str,
    set: &str,
) -> R<(bool, f64, String, String)> {
    let mut feed = kitnext::world(server).await?;
    let nest = NEST.replace("{E}", E);
    gear(server, 60, 100).await?;
    modl(server, &format!("{nest} e.insert{{name='gun-turret',count=14}} e.insert{{name='piercing-rounds-magazine',count=400}} rcon.print(1)")).await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    let begin = std::time::Instant::now();
    let scene = loop {
        let said = modl(server, set).await?;
        if !said.trim().is_empty() {
            break said.trim().to_string();
        }
        check!(case, begin.elapsed().as_secs() < 90, "it never fires");
    };
    println!("{case}: {scene}");
    feed.until(server, "the siege to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let turrets = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name='gun-turret'})",
    )
    .await?;
    let last = modl(server, "rcon.print(storage.last.valid and 1 or 0)").await?;
    Ok((
        feed.count("job_done") > done,
        turrets,
        last.trim().to_string(),
        format!(
            "{:?} {}",
            feed.of("job_failed").last(),
            feed.of("job_done")
                .last()
                .map(|e| e["data"]["result"].to_string())
                .unwrap_or_default()
        ),
    ))
}

/// The last nest a few tiles out of the gun's reach, with the siege's own turrets two by two right in front: it walks the rest
/// round them, not into the gap between them, where it gets in and no path leads out.
pub(super) async fn siege_close(server: &Server) -> R<()> {
    let case = "defense/siegeclose";
    let set = "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        local s=e.surface local x,y=math.floor(e.position.x),math.floor(e.position.y) e.teleport({x,y}) \
        for i=#j.turrets+1,4 do j.turrets[i]=s.create_entity{name='gun-turret',position={x-20,y+2*i},force=e.force} end \
        for i,t in ipairs(j.turrets) do if i<=4 then t.teleport({x+4+2*math.floor((i-1)/2),y-1+2*((i-1)%2)}) else t.teleport({x-10,y+3*i}) end end \
        for _,v in pairs(s.find_entities_filtered{force='enemy'}) do v.destroy() end local R=math.floor(j.plan.range) \
        local last=s.create_entity{name='biter-spawner',position={x+R+5,y},force='enemy'} last.disabled_by_script=true \
        j.group={last} j.siege.target=nil storage.last=last \
        rcon.print(#j.turrets..' turrets, the nest '..math.floor(last.position.x-x)..' off, reach '..R)";
    let (done, turrets, last, failed) = laid_over(server, case, set).await?;
    check!(
        case,
        done && turrets == 0.0 && last == "0",
        "the last nest falls and the turrets come back: {turrets} standing, nest left {last}, {failed}"
    );
    Ok(())
}

/// The siege's own turrets stand all over the spot the last tiles to a nest are aimed at, and the path finder finds no way onto
/// it: the engineer goes straight up to them, and the nest falls.
pub(super) async fn siege_spot(server: &Server) -> R<()> {
    let case = "defense/siegespot";
    let set = "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        local s=e.surface local x,y=math.floor(e.position.x),math.floor(e.position.y) e.teleport({x,y}) \
        for i=#j.turrets+1,4 do j.turrets[i]=s.create_entity{name='gun-turret',position={x-20,y+2*i},force=e.force} end \
        for i=#j.turrets+1,9 do j.turrets[i]=s.create_entity{name='gun-turret',position={x-30,y+2*i},force=e.force} end \
        for i,t in ipairs(j.turrets) do if i<=9 then t.teleport({x+8+2*((i-1)%3),y-2+2*math.floor((i-1)/3)}) else t.teleport({x-10,y+3*i}) end end \
        for _,v in pairs(s.find_entities_filtered{force='enemy'}) do v.destroy() end local R=math.floor(j.plan.range) \
        local last=s.create_entity{name='biter-spawner',position={x+R+6,y},force='enemy'} last.disabled_by_script=true \
        j.group={last} j.siege.target=nil storage.last=last \
        rcon.print(#j.turrets..' turrets, the nest '..math.floor(last.position.x-x)..' off, reach '..R)";
    let (done, turrets, last, failed) = laid_over(server, case, set).await?;
    check!(
        case,
        done && turrets == 0.0 && last == "0",
        "the last nest falls and the turrets come back: {turrets} standing, nest left {last}, {failed}"
    );
    Ok(())
}

/// Straight up between its own turrets, more of them behind, it is shut in: before it walks anywhere else (here: on, past the
/// turrets) it takes back those in its hands' reach.
pub(super) async fn siege_pocket(server: &Server) -> R<()> {
    let case = "defense/siegepocket";
    let set = "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        local s=e.surface local x,y=math.floor(e.position.x),math.floor(e.position.y) e.teleport({x,y}) \
        for i=#j.turrets+1,4 do j.turrets[i]=s.create_entity{name='gun-turret',position={x-20,y+2*i},force=e.force} end \
        for i,t in ipairs(j.turrets) do if i<=3 then t.teleport(({{x+4,y-1},{x+4,y+1},{x+6,y}})[i]) else t.teleport({x-10,y+3*i}) end end \
        for _,p in ipairs({{6,-2},{6,2},{4,-3},{4,3}}) do j.turrets[#j.turrets+1]=s.create_entity{name='gun-turret',position={x+p[1],y+p[2]},force=e.force} j.placed=j.placed+1 end \
        j.siege.straight,j.siege.closing=true,1 j.stand={x=x+14,y=y} settings.global['ai-engineer-teleport-when-stuck']={value=false} \
        for _,v in pairs(s.find_entities_filtered{force='enemy'}) do v.destroy() end local R=math.floor(j.plan.range) \
        local last=s.create_entity{name='biter-spawner',position={x+R+4,y},force='enemy'} last.disabled_by_script=true \
        j.group={last} j.siege.target=nil storage.last=last \
        rcon.print(#j.turrets..' turrets, the nest '..math.floor(last.position.x-x)..' off, reach '..R)";
    let (done, turrets, last, failed) = laid_over(server, case, set).await?;
    check!(
        case,
        done && turrets == 0.0 && last == "0",
        "out of the pocket, the last nest falls and the turrets come back: {turrets} standing, nest left {last}, {failed}"
    );
    Ok(())
}

/// A straight step on the last tiles leaves a doubt: maybe shut in between its own turrets. With a way out, the walk to the next
/// nest leaves them firing; with none it takes them back, and they go up again: no siege the waves took.
pub(super) async fn siege_shut(server: &Server) -> R<()> {
    let case = "defense/siegeshut";
    // (The turrets round the engineer: four in front of it with the way round them open, or a closed ring of eight.)
    let set = |spots: &str| {
        format!(
            "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        local s=e.surface local x,y=math.floor(e.position.x),math.floor(e.position.y) e.teleport({{x,y}}) local at={{{spots}}} \
        for i=#j.turrets+1,#at do j.turrets[i]=s.create_entity{{name='gun-turret',position={{x-20,y+2*i}},force=e.force}} j.placed=j.placed+1 end \
        for i,t in ipairs(j.turrets) do local p=at[i] t.teleport(p and {{x+p[1],y+p[2]}} or {{x-10,y+3*i}}) end \
        for _,v in pairs(s.find_entities_filtered{{force='enemy'}}) do v.destroy() end local R=math.floor(j.plan.range) \
        local last=s.create_entity{{name='biter-spawner',position={{x+R+5,y}},force='enemy'}} last.disabled_by_script=true \
        j.group={{last}} j.siege.target=nil j.shut=true storage.last=last settings.global['ai-engineer-teleport-when-stuck']={{value=false}} \
        rcon.print(#j.turrets..' turrets, the nest '..math.floor(last.position.x-x)..' off, reach '..R)"
        )
    };
    for (what, spots) in [
        ("with a way out", "{4,-1},{4,1},{6,-1},{6,1}"),
        (
            "with none",
            "{2,0},{-2,0},{0,2},{0,-2},{2,2},{-2,2},{2,-2},{-2,-2}",
        ),
    ] {
        let (done, turrets, last, ended) = laid_over(server, case, &set(spots)).await?;
        check!(
            case,
            done && turrets == 0.0 && last == "0" && ended.contains("\"turrets_lost\":0"),
            "shut in {what}: the last nest falls and no turret is lost: {turrets} standing, nest left {last}, {ended}"
        );
    }
    // Twice before it took them back and put them up again: the third time it gives up, with all of them in its pack.
    let third = set("{2,0},{-2,0},{0,2},{0,-2},{2,2},{-2,2},{2,-2},{-2,-2}")
        .replace("j.shut=true", "j.shut=true j.siege.relaid=2");
    let (done, turrets, last, ended) = laid_over(server, case, &third).await?;
    let held = num(
        server,
        &format!("rcon.print({E}.get_item_count('gun-turret'))"),
    )
    .await?;
    check!(
        case,
        done && ended.contains("I kept getting shut in")
            && ended.contains("\"turrets_lost\":0")
            && turrets == 0.0
            && last == "1"
            && held >= 14.0,
        "shut in a third time: it says so and leaves nothing of its own: {turrets} standing, {held} held, nest left {last}, {ended}"
    );
    Ok(())
}

/// The battery goes up round a body that stands off the middle of its tile: the game moves a turret two tiles wide half a tile off
/// the free spot found for it, and none may land on that body, which could then neither walk nor get a path. (Here hurt once the
/// battery is up: the walk back to safety is what ended a clear with "No path to".)
pub(super) async fn siege_under(server: &Server) -> R<()> {
    let case = "defense/siegeunder";
    let set = "local r=storage.engineers[0] local e=r.entity local j=r.job local s=e.surface \
        local function off(p) return math.sqrt((e.position.x-p.x)^2+(e.position.y-p.y)^2) end \
        if storage.safe then if j and j.stage~='over' then rcon.print('') return end storage.short=off(storage.safe) \
        rcon.print(storage.shot..', it stops '..math.floor(storage.short)..' short of safety') return end \
        if j and j.stage=='siege_approach' and not storage.moved then storage.moved=true local x,y=math.floor(j.siege.next.stand.x),math.floor(j.siege.next.stand.y) \
        e.teleport({x+0.6,y+0.7}) j.siege.next.stand={x=x+0.6,y=y+0.7} j.siege.next.at={x=x+0.6,y=y+0.7} end \
        if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        storage.over=s.count_entities_filtered{type='ammo-turret',area=e.bounding_box} storage.last=j.group[1] storage.safe=j.safe \
        storage.shot=#j.turrets..' turrets, '..storage.over..' of them on the body' \
        settings.global['ai-engineer-teleport-when-stuck']={value=false} e.health=e.max_health*0.2 rcon.print('')";
    let (_, _, _, ended) = laid_over(server, case, set).await?;
    let got = modl(server, "rcon.print(storage.over..' '..storage.short)").await?;
    let (over, short) = got.trim().split_once(' ').unwrap_or_default();
    check!(
        case,
        over == "0" && short.parse::<f64>().is_ok_and(|d| d <= 3.0) && !ended.contains("No path"),
        "no turret on the body, and it gets back to safety: {over} on it, {short} short of the spot, {ended}"
    );
    Ok(())
}

/// Two groups, the second on dry ground nobody can walk to: with the first fallen the siege ends at once and says why, instead
/// of standing until nothing has fallen for ten minutes.
pub(super) async fn siege_second(server: &Server) -> R<()> {
    let case = "defense/siegesecond";
    let mut feed = kitnext::world(server).await?;
    let nest = NEST.replace("{E}", E);
    gear(server, 100, 100).await?;
    modl(server, &format!("{nest} e.insert{{name='gun-turret',count=14}} e.insert{{name='piercing-rounds-magazine',count=600}} \
        for i,t in ipairs(storage.nest) do t.teleport({{t.position.x+140,t.position.y}}) end \
        for _,n in ipairs({{{{'small-worm-turret',60,0}},{{'biter-spawner',64,6}}}}) do table.insert(storage.nest,1,s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}}) end \
        s.request_to_generate_chunks({{220,0}},4) s.force_generate_chunk_requests() e.force.chart(s,{{{{0,-70}},{{300,70}}}}) local tiles={{}} \
        for x=154,286 do for y=-66,66 do if math.max(math.abs(x-220),math.abs(y))>=62 then tiles[#tiles+1]={{name='water',position={{x,y}}}} end end end s.set_tiles(tiles) rcon.print(1)")).await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "clear", json!({"x": 140, "y": 0, "radius": 100})).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    // (The first group is taken down under it once the siege is on: what is judged is what comes after.)
    let begin = std::time::Instant::now();
    loop {
        let said = modl(server, "local j=storage.engineers[0].job if not (j and tostring(j.stage):find('siege')) then rcon.print('') return end \
            for i=1,2 do if storage.nest[i].valid then storage.nest[i].destroy() end end rcon.print(j.stage)").await?;
        if !said.trim().is_empty() {
            break;
        }
        check!(case, begin.elapsed().as_secs() < 90, "no siege");
    }
    feed.until(server, "the clear to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let ended = format!(
        "{:?} {:?}",
        feed.of("job_done").last(),
        feed.of("job_failed").last()
    );
    check!(
        case,
        ended.contains("can be walked to"),
        "it says why at once: {ended}"
    );
    Ok(())
}

/// A stand on an island in the water, ground all right and no way there: that spot is left and another taken, and the nest falls.
pub(super) async fn siege_walk(server: &Server) -> R<()> {
    let case = "defense/siegewalk";
    let mut feed = kitnext::world(server).await?;
    let nest = NEST.replace("{E}", E);
    gear(server, 60, 100).await?;
    let moat = modl(server, &format!("{nest} e.insert{{name='gun-turret',count=14}} e.insert{{name='piercing-rounds-magazine',count=400}} \
        local p=mod('clear_siege_spot').positions(e,storage.nest,{{range=36}}) local tiles={{}} \
        for x=-10,10 do for y=-10,10 do local d=math.sqrt(x*x+y*y) if d>4 and d<=7 then tiles[#tiles+1]={{name='water',position={{math.floor(p.stand.x)+x,math.floor(p.stand.y)+y}}}} end end end \
        s.set_tiles(tiles) rcon.print(string.format('%.0f,%.0f, %.0f off the nest',p.stand.x,p.stand.y,p.depth))")).await?;
    println!("siegewalk: water round the first stand at {moat}");
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    feed.until(server, "the siege to end", 150.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let left = modl(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        case,
        feed.count("job_done") > done && left.trim() == "0",
        "the nest falls from another spot: {} left, {:?} {:?}",
        left.trim(),
        feed.of("job_failed").last(),
        feed.of("job_done").last()
    );
    Ok(())
}

/// Told not to use its gun turrets and better rounds, a siege is planned and fought without them; the same call, not told, counts
/// the turrets. `CASE=siegewithout`.
pub(super) async fn siege_without(server: &Server) -> R<()> {
    let case = "defense/siegewithout";
    let mut feed = kitnext::world(server).await?;
    let nest = NEST.replace("{E}", E);
    let stock = "e.insert{name='gun-turret',count=14} e.insert{name='piercing-rounds-magazine',count=400} e.insert{name='firearm-magazine',count=400} rcon.print(1)";
    let mut seen = Vec::new();
    for told in [false, true] {
        gear(server, 80, 0).await?;
        modl(server, &format!("{nest} {stock}")).await?;
        if told {
            modl(server, "storage.engineers[0].defense.without={['gun-turret']=true,['piercing-rounds-magazine']=true} rcon.print(1)").await?;
        }
        feed.poll().await?;
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let started = match tool(&feed, "clear", json!({"x": 80, "y": 0})).await {
            Ok(v) => v.to_string(),
            Err(e) => e.to_string(),
        };
        server.lua("game.speed=4 rcon.print(1)").await?;
        let (mut laid, mut least) = (0.0_f64, 400.0_f64);
        let begin = std::time::Instant::now();
        while feed.count("job_done") == done
            && feed.count("job_failed") == failed
            && begin.elapsed().as_secs() < 150
        {
            let now = modl(server, "local e=storage.engineers[0].entity rcon.print(e.surface.count_entities_filtered{name='gun-turret'}..' '..e.get_item_count('piercing-rounds-magazine'))").await?;
            let n: Vec<f64> = now
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            laid = laid.max(n.first().copied().unwrap_or(0.0));
            least = least.min(n.get(1).copied().unwrap_or(0.0));
            feed.poll().await?;
        }
        println!(
            "read\tsiegewithout\ttold {told}: turrets laid {laid}, piercing {least} | {started}"
        );
        seen.push((started, laid, least));
    }
    let (free, told) = (&seen[0], &seen[1]);
    check!(
        case,
        free.0.contains("gun-turret") && free.1 > 0.0,
        "not told, the siege counts on its turrets: {free:?}"
    );
    check!(
        case,
        !told.0.contains("gun-turret") && told.1 == 0.0 && told.2 == 400.0,
        "told, no turret of them is counted or laid and no round of them loaded: {told:?}"
    );
    Ok(())
}
