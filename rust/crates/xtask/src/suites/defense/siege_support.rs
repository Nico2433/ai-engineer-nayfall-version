//! A siege's support turrets are taken and laid by their own reach, from ground of their own, whatever the gun's reach, and keep
//! their rounds while it fires: each case is a clear as ordered, with what its support turret did. `CASE=siegesupport`, with the
//! owner's mods (vanilla has no gun that out-ranges a worm).

use super::*;

/// What a siege with a mortar did with it: the item planned, the damage it did, how near an enemy base it stood, how often it
/// was seen empty while the siege fired, and what it was told to shoot. `wall`: one of the player's 4 tiles from a spawner, and
/// the names are those told while that spawner stands. `cut`: the clear is cancelled once the mortar is down and loaded, and the mortar read in the same tick.
async fn play(
    server: &Server,
    feed: &mut Feed,
    worm: &str,
    guard: i32,
    wall: bool,
    cut: bool,
    stuck: bool,
) -> R<Value> {
    let set = format!(
        "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
         for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
         local c=mod('compat.loader') KEPT_KEEP_OUT=KEPT_KEEP_OUT or c.keep_out if {guard}>0 then c.keep_out=function() return {guard},{{'turret','unit-spawner'}} end else c.keep_out=KEPT_KEEP_OUT end \
         game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         for _,i in ipairs({{{{'sniper-rifle',1}},{{'sniper-magazine-1',150}},{{'gun-turret',8}},{{'piercing-rounds-magazine',200}},{{'stone-wall',20}},{{'mortar-turret',1}},{{'mortar-bomb',20}}}}) do e.insert{{name=i[1],count=i[2]}} end \
         for _,p in ipairs({{{{100,0}},{{104,10}}}}) do s.create_entity{{name='{worm}',position=p,force='enemy'}} end \
         for _,p in ipairs({{{{112,-4}},{{116,6}},{{118,-14}}}}) do s.create_entity{{name='biter-spawner',position=p,force='enemy'}} end \
         if {wall} then storage.wall=s.create_entity{{name='stone-wall',position={{116,-4}},force='player'}} end \
         storage.sup={{planned='none',dealt=0,nearest=1000,empty=0,named={{}}}} rcon.print(1)"
    );
    modl(server, &set).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(feed, "clear", json!({"x": 105, "y": 0})).await?;
    modl(server, &format!("CUT={cut} STUCK={stuck} storage.wall=storage.wall and storage.wall.valid and storage.wall or nil rcon.print(1)")).await?;
    server.lua("game.speed=2 rcon.print(1)").await?;
    let look = "local r=storage.engineers[0] local j=r.job local o=storage.sup \
        if j and j.plan and j.plan.support then o.planned=j.plan.support.item end \
        for _,t in ipairs(j and j.siege and j.siege.support or {}) do if t.valid then o.dealt=math.max(o.dealt,t.damage_dealt) \
          if j.stage=='siege_fire' and t.get_item_count('mortar-bomb')==0 then o.empty=o.empty+1 end \
          if not storage.wall or (storage.wall.valid and #t.surface.find_entities_filtered{name='biter-spawner',position=storage.wall.position,radius=8}>0) then \
            for _,p in pairs(t.priority_targets) do o.named[p.name]=true end end \
          if STUCK then t.minable_flag=false o.stuck=t.position end \
          if CUT and j.stage=='siege_fire' and t.get_item_count('mortar-bomb')>0 then CUT=false mod('jobs').cancel(r) \
            o.cut={loaded=t.get_item_count('mortar-bomb'),only=t.ignore_unprioritised_targets} end \
          for _,x in pairs(t.surface.find_entities_filtered{force='enemy',type={'turret','unit-spawner'}}) do o.nearest=math.min(o.nearest,mod('util').distance(t.position,x.position)) end end end \
        if storage.wall and storage.wall.valid then o.wall=storage.wall.health/storage.wall.max_health end \
        rcon.print(helpers.table_to_json(o))";
    let begin = std::time::Instant::now();
    let mut got = json!(null);
    while begin.elapsed().as_secs() < 240 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, look).await?.trim()).map_err(|e| e.to_string())?;
        if got.get("cut").is_some()
            || feed.count("job_done") > done
            || feed.count("job_failed") > failed
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    server.lua("game.speed=1 rcon.print(1)").await?;
    if let Some(end) = feed.of("job_done").get(done) {
        got["report"] = end["data"]["result"]["turrets_still_standing"].clone();
    }
    Ok(got)
}

pub(super) async fn siege_support(server: &Server) -> R<()> {
    let case = "defense/siegesupport";
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    let mut feed = Feed::new(server.game("defense-siegesupport"));
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // A rocket turret (36) with the first target 40 from the stand: behind the engineer it would reach nothing.
    let laid = modl(server, "local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.defense={kit_on=false} \
        e.clear_items_inside() e.teleport({0,0}) for _,n in ipairs({{'gun-turret',1},{'firearm-magazine',20},{'rocket-turret',1},{'rocket',20}}) do e.insert{name=n[1],count=n[2]} end \
        local job={plan={n=1,turret='gun-turret',proto='gun-turret',tammo='firearm-magazine',each=5,gap=2.2,support={item='rocket-turret',proto='rocket-turret',ammo='rocket',range=36,each=5,n=1}},at={x=2,y=0},stand={x=0,y=0},first={x=40,y=0},siege={first={x=40,y=0}},placed=0,group={},turrets={},methods={}} \
        mod('clear_walk').stages.siege_approach(r,job) local t=job.siege.support and job.siege.support[1] \
        rcon.print(t and string.format('%.1f',40-t.position.x) or 'none')").await?;
    // 50 of a 63 rifle: under the gun's share, well within its own reach of the stand.
    let far = play(
        server,
        &mut feed,
        "medium-worm-turret",
        0,
        false,
        false,
        false,
    )
    .await?;
    // A big worm: the stand is near the mortar's 50, so it has to go ahead of the engineer.
    let ahead = play(server, &mut feed, "big-worm-turret", 0, false, false, false).await?;
    // The same where a mod takes away what is built within 50.
    let guarded = play(
        server,
        &mut feed,
        "medium-worm-turret",
        50,
        false,
        false,
        false,
    )
    .await?;
    // A wall of the player's beside a spawner: no spawner is named for the mortar, and the wall is whole.
    let walled = play(
        server,
        &mut feed,
        "medium-worm-turret",
        0,
        true,
        false,
        false,
    )
    .await?;
    // Cancelled with the mortar down and loaded: it stands there, still told what alone to shoot.
    let stopped = play(
        server,
        &mut feed,
        "medium-worm-turret",
        0,
        false,
        true,
        false,
    )
    .await?;
    // One it can't pick up (nothing may mine it): the order's report says where it stands.
    let stuck = play(
        server,
        &mut feed,
        "medium-worm-turret",
        0,
        false,
        false,
        true,
    )
    .await?;
    check!(
        case,
        stuck["report"].as_array().is_some_and(|all| all
            .iter()
            .any(|p| p["x"] == stuck["stuck"]["x"] && p["y"] == stuck["stuck"]["y"])),
        "a mortar left standing is named where it stands: {stuck}"
    );
    println!("{case}: walled {walled}\n{case}: stopped {stopped}");
    println!(
        "{case}: laid {laid}\n{case}: far {far}\n{case}: ahead {ahead}\n{case}: guarded {guarded}"
    );
    check!(
        case,
        laid.trim().parse::<f64>().is_ok_and(|d| d <= 36.0),
        "the rocket turret is laid where it reaches the first target (tiles from it): {laid}"
    );
    for (name, got) in [("far", &far), ("ahead", &ahead), ("guarded", &guarded)] {
        check!(
            case,
            got["planned"] == json!("mortar-turret") && got["empty"] == json!(0),
            "{name}: the mortar is taken and keeps its bombs while the siege fires: {got}"
        );
    }
    check!(
        case,
        walled["named"]["medium-worm-turret"] == json!(true)
            && walled["named"].get("biter-spawner").is_none()
            && walled["wall"] == json!(1),
        "a nest with a wall of the player's in the blast isn't named, and the wall is whole: {walled}"
    );
    check!(
        case,
        stopped["cut"]["loaded"].as_i64().unwrap_or(0) > 0 && stopped["cut"]["only"] == json!(true),
        "cut short, the loaded mortar is still told what alone to shoot: {stopped}"
    );
    check!(
        case,
        ahead["dealt"].as_f64().unwrap_or(0.0) > 0.0,
        "a mortar laid ahead of the engineer does damage: {ahead}"
    );
    check!(
        case,
        guarded["nearest"].as_f64().unwrap_or(0.0) > 50.0,
        "no support turret is laid where it is taken away: {guarded}"
    );
    Ok(())
}
