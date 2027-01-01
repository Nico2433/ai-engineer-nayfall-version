//! What a fight holds is left to it: the kit, the upkeep and the capsules ask before they change it.
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("holdammo") {
        session.server(options(), ammo).await?;
    }
    if wanted("holdturret") {
        session.server(options(), turret).await?;
    }
    if wanted("holdcloud") {
        session.server(options(), cloud).await?;
    }
    if wanted("holdrunout") {
        session.server(options(), runout).await?;
    }
    if wanted("holdblast") {
        session.server(options(), blast).await?;
    }
    if wanted("holdback") {
        session.server(options(), back).await?;
    }
    Ok(())
}

/// An empty field with the engineer at its middle, in heavy armor, with `items`.
pub(super) async fn field(server: &Server, items: &str) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface mod('jobs').cancel(r) r.job=nil r.engage=nil r.capsule_clouds=nil r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health e.destructible=false \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// The kit's pass during a fight on foot, with better rounds in the pack than the plan's: the planned ones stay in the gun.
async fn ammo(server: &Server) -> R<()> {
    let case = "defense/holdammo";
    let feed = kitnext::world(server).await?;
    field(server, "{'piercing-rounds-magazine',100}").await?;
    modl(server, &format!(
        "local e={E} e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} \
         local x=e.surface.create_entity{{name='biter-spawner',position={{40,0}},force='enemy'}} x.destructible=false rcon.print(1)"
    ))
    .await?;
    let started = feed.game.tool("clear", json!({"x": 40, "y": 0})).await?;
    check!(case, started.ok, "clear: {}", started.error);
    wait_ticks(server, 200).await?;
    const SLOT: &str = "local e=storage.engineers[0].entity local a=e.get_inventory(defines.inventory.character_ammo)[1] local j=storage.engineers[0].job rcon.print((a.valid_for_read and a.name or 'empty')..' '..tostring(j and j.kind))";
    let before = modl(server, SLOT).await?;
    modl(
        server,
        "storage.engineers[0].entity.insert{name='uranium-rounds-magazine',count=50} rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 400).await?;
    let after = modl(server, SLOT).await?;
    check!(
        case,
        before.trim() == "piercing-rounds-magazine clear" && after == before,
        "the planned rounds stay in the gun: {before} then {after}"
    );
    Ok(())
}

/// The upkeep's pass beside a siege's turret that ran low: filled to the number the siege planned, not to its own.
async fn turret(server: &Server) -> R<()> {
    let case = "defense/holdturret";
    let feed = kitnext::world(server).await?;
    siege_guns::gear(server, 60, 100).await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.destructible=false e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=200}} \
         for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}}}}) do local x=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} x.destructible=false end rcon.print(1)"
    ))
    .await?;
    let started = feed.game.tool("clear", json!({"x": 80, "y": 0})).await?;
    check!(case, started.ok, "clear: {}", started.error);
    for _ in 0..200 {
        if modl(
            server,
            "local j=storage.engineers[0].job rcon.print(j and j.stage or '')",
        )
        .await?
        .trim()
            == "siege_fire"
        {
            break;
        }
        wait_ticks(server, 30).await?;
    }
    let planned = modl(server, "local j=storage.engineers[0].job local t=j.turrets[1] local i=t.get_inventory(defines.inventory.turret_ammo) i.clear() i.insert{name=j.plan.ammo and j.plan.tammo,count=2} rcon.print(j.plan.each)").await?;
    wait_ticks(server, 320).await?;
    let got = modl(server, "local j=storage.engineers[0].job local t=j.turrets[1] rcon.print(t.get_inventory(defines.inventory.turret_ammo).get_item_count()..' '..tostring(j and j.stage))").await?;
    let (planned, count): (u32, u32) = (
        planned.trim().parse().unwrap_or(0),
        got.split_whitespace()
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0),
    );
    check!(
        case,
        planned < 25 && count > 2 && count <= planned,
        "filled to the siege's {planned} rounds, not past: {got}"
    );
    Ok(())
}

/// Stepping out of its own cloud with nothing else to do: it stops once it is out.
async fn cloud(server: &Server) -> R<()> {
    let case = "defense/holdcloud";
    let feed = kitnext::world(server).await?;
    field(server, "{'piercing-rounds-magazine',10}").await?;
    modl(server, "local r=storage.engineers[0] r.entity.teleport({1,0}) r.capsule_clouds={{x=0,y=0,r=4,untill=game.tick+1200}} rcon.print(1)").await?;
    wait_ticks(server, 600).await?;
    let at = modl(server, "local e=storage.engineers[0].entity rcon.print(string.format('%.0f %s', math.sqrt(e.position.x^2+e.position.y^2), tostring(e.walking_state.walking)))").await?;
    let far: f64 = at
        .split_whitespace()
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(999.0);
    check!(
        case,
        (4.0..12.0).contains(&far) && at.trim().ends_with("false"),
        "out of the cloud and standing: {at}"
    );
    // Walking a path through one (slowly, to be looked at often): the walk has the body, and the cloud never takes its step. (Where it goes can't show that: the walk
    // writes after the cloud in the same tick. What the cloud thinks it did does.)
    modl(server, "local r=storage.engineers[0] r.entity.teleport({-20,0}) r.entity.character_running_speed_modifier=-0.6 r.capsule_clouds={{x=0,y=0,r=8,untill=game.tick+3600}} rcon.print(1)").await?;
    let started = feed.game.tool("walk_to", json!({"x": 20, "y": 0})).await?;
    let (mut inside, mut taken, mut last) = (0, 0, String::new());
    for _ in 0..150 {
        wait_ticks(server, 10).await?;
        last = modl(server, "local r=storage.engineers[0] local p=r.entity.position rcon.print(string.format('%d %d %.0f %s', math.sqrt(p.x^2+p.y^2)<8 and 1 or 0, r.keeping_out and 1 or 0, p.x, r.job and r.job.kind or 'over'))").await?;
        inside += u32::from(last.starts_with('1'));
        taken += u32::from(last.split_whitespace().nth(1) == Some("1"));
        if last.trim().ends_with("over") {
            break;
        }
    }
    check!(
        case,
        started.ok && inside > 2 && taken == 0 && last.trim().ends_with("over"),
        "it walks through, the cloud leaving its step alone: looks inside {inside}, step taken {taken}, at the end {last} ({} {})",
        started.ok,
        started.error
    );
    Ok(())
}

/// What it held for the fight is gone (set aside under an evade): the usual pick loads the gun, at another quality too.
async fn runout(server: &Server) -> R<()> {
    let case = "defense/holdrunout";
    let _feed = kitnext::world(server).await?;
    field(server, "{'uranium-rounds-magazine',50}").await?;
    let run = |held: &str| {
        format!(
            "local r=storage.engineers[0] local e=r.entity local a=e.get_inventory(defines.inventory.character_ammo)[1] a.clear() \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} \
             local j={{kind='clear',holds={{slot=1,ammo='piercing-rounds-magazine',{held}}}}} r.job={{kind='evade',aside=j}} \
             local kit=mod('defense').kit kit.fill_ammo(r,e,{{ammo=20}}) \
             local out=(a.valid_for_read and a.name..'/'..a.quality.name or 'empty') \
             out=out..' '..tostring(kit.hold(r,j,1,'piercing-rounds-magazine',20,j.holds.quality)) r.job=nil rcon.print(out)"
        )
    };
    let none = modl(server, &run("")).await?;
    modl(server, "local e=storage.engineers[0].entity e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} e.insert{name='piercing-rounds-magazine',count=30} rcon.print(1)").await?;
    let quality = modl(server, &run("quality='uncommon'")).await?;
    check!(
        case,
        none.trim() == "uranium-rounds-magazine/normal false"
            && quality.trim() == "piercing-rounds-magazine/normal false",
        "the pick loads it and the fight hears no: {none}; another quality only: {quality}"
    );
    Ok(())
}

/// Explosive rockets on foot at a nest with a chest of ours in the blast: nothing of ours is hit, and it doesn't stand there.
async fn blast(server: &Server) -> R<()> {
    let case = "defense/holdblast";
    let feed = kitnext::world(server).await?;
    field(server, "{'explosive-rocket',100}").await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='rocket-launcher'}} \
         e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='explosive-rocket',count=50}} \
         local x=s.create_entity{{name='biter-spawner',position={{60,0}},force='enemy'}} \
         storage.by=s.create_entity{{name='steel-chest',position={{63,0}},force=e.force}} rcon.print(1)"
    ))
    .await?;
    let started = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    let mut state = String::new();
    for _ in 0..20 {
        wait_ticks(server, 300).await?;
        state = modl(server, "local j=storage.engineers[0].job local c=storage.by local e=storage.engineers[0].entity rcon.print((c.valid and c.health==c.max_health and 'whole' or 'hit')..' '..(c.valid and c.health or 0)..'hp rockets='..e.get_item_count('explosive-rocket')..' nests='..e.surface.count_entities_filtered{type='unit-spawner'}..' '..(j and j.kind..'/'..tostring(j.stage) or 'over'))").await?;
        if state.contains("over") {
            break;
        }
    }
    check!(
        case,
        state.starts_with("whole") && state.contains("nests=1") && state.trim().ends_with("over"),
        "the chest whole and the job over within 100 s: {state} ({} {})",
        started.ok,
        started.error
    );
    Ok(())
}

async fn until(server: &Server, what: &str, code: &str) -> R<()> {
    server
        .until(what, 180.0, async || {
            Ok((modl(server, code).await?.trim() == "true").then_some(()))
        })
        .await
}

/// Two guns 80 tiles apart, one empty: the nest falls while it walks to that one, and it holds the gun it says it holds.
async fn back(server: &Server) -> R<()> {
    let case = "defense/holdback";
    let feed = kitnext::world(server).await?;
    field(
        server,
        "{'artillery-shell',60},{'gun-turret',14},{'firearm-magazine',400},{'submachine-gun',1}",
    )
    .await?;
    modl(server, &format!(
        "local e={E} local s=e.surface game.forces.player.chart(s,{{{{-64,-64}},{{320,64}}}}) \
         local a=s.create_entity{{name='artillery-turret',position={{4,4}},force='player'}} a.insert{{name='artillery-shell',count=1}} storage.held=a \
         local b=s.create_entity{{name='artillery-turret',position={{84,4}},force='player'}} a.artillery_auto_targeting=false b.artillery_auto_targeting=false \
         storage.nest=s.create_entity{{name='biter-spawner',position={{250,0}},force='enemy'}} rcon.print(1)"
    ))
    .await?;
    let started = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 250, "y": 0}),
        )
        .await?;
    println!("{case}: {} {}", started.result, started.error);
    check!(case, started.ok, "fires and holds: {}", started.error);
    server.lua("game.speed=1 rcon.print(1)").await?;
    until(server, "the volley", "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='volley' and j.shots~=nil))").await?;
    modl(server, "for _,g in pairs(game.surfaces[1].find_entities_filtered{name='artillery-turret'}) do if g.position.x>40 then g.get_inventory(defines.inventory.artillery_turret_ammo).clear() end end rcon.print(1)").await?;
    server
        .until("it walks to the empty gun", 120.0, async || {
            let n = modl(server, "local e=storage.engineers[0].entity local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='volley' and j.going~=nil and e.position.x>40))").await?;
            Ok((n.trim() == "true").then_some(()))
        })
        .await?;
    modl(server, "storage.nest.destroy() rcon.print(1)").await?;
    wait_ticks(server, 600).await?;
    let away: f64 = modl(server, "local e=storage.engineers[0].entity local p=storage.engineers[0].job.at rcon.print(math.sqrt((e.position.x-p.x)^2+(e.position.y-p.y)^2))").await?.trim().parse().map_err(|e| format!("no number: {e}"))?;
    println!("{case}: {away:.0} tiles from the gun it holds");
    check!(
        case,
        away <= 12.0,
        "it is back by the gun it holds: {away:.0} tiles off"
    );
    Ok(())
}
