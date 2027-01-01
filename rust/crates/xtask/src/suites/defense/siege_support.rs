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
         for _,i in ipairs({{{{(storage.deep or {guard}>0) and 'sniper-rifle' or 'carbine-rifle',1}},{{'sniper-magazine-1',storage.long and 600 or 150}},{{'gun-turret',8}},{{'piercing-rounds-magazine',storage.long and 800 or 200}},{{'stone-wall',20}},{{'mortar-turret',1}},{{'mortar-bomb',20}}}}) do e.insert{{name=i[1],count=i[2]}} end \
         for _,p in ipairs(storage.deep and {{{{100,0}},{{101,8}}}} or {{{{100,0}},{{104,10}}}}) do s.create_entity{{name='{worm}',position=p,force='enemy'}} end \
         for _,p in ipairs({{{{112,-4}},{{116,6}},{{118,-14}}}}) do s.create_entity{{name='biter-spawner',position=p,force='enemy'}} end \
         if {wall} then storage.wall=s.create_entity{{name='stone-wall',position={{116,-4}},force='player'}} end \
         if storage.long then for _,p in ipairs({{{{130,0}},{{144,-6}},{{156,4}},{{160,-12}},{{160,14}},{{164,-2}},{{168,8}},{{170,-10}}}}) do s.create_entity{{name='biter-spawner',position=p,force='enemy'}} end end \
         storage.sup={{planned='none',dealt=0,nearest=1000,empty=0,named={{}}}} rcon.print(1)"
    );
    modl(server, &set).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(feed, "clear", json!({"x": 105, "y": 0})).await?;
    modl(server, &format!("CUT={cut} STUCK={stuck} storage.wall=storage.wall and storage.wall.valid and storage.wall or nil rcon.print(1)")).await?;
    server.lua("game.speed=2 rcon.print(1)").await?;
    let look = "local r=storage.engineers[0] local j=r.job local o=storage.sup \
        if j and j.plan and j.plan.support then o.planned=j.plan.support.item end \
        if j and j.siege and j.siege.stands then o.stands=math.max(o.stands or 0,#j.siege.stands) end \
        if j and j.stage=='siege_fire' and o.at_first==nil then o.at_first=#(j.siege.support or {}) end \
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

/// A siege with no turret of its own and a mortar in a storage chest beside it, with `bombs` rounds: what it fetched and did with
/// it, what it said, and what the chest holds once the gear is given back. `emptied`: the chest is emptied as it sets out.
/// The chest is emptied as it sets out for it.
const EMPTIED: &str = "if j and j.stage=='siege_fetch' then storage.chest.clear_items_inside() end";
/// The siege fails half way: once a support turret stands, neither the gun nor any turret has a round left.
/// Biters about at the order, asleep 60 tiles off: past a fetch's `chase`, within what counts as not quiet.
const PACK: &str = "for i=1,5 do s.create_entity{name='small-biter',position={-60,i*2},force='enemy'}.disabled_by_script=true end";
const DRY_ALL: &str = "if j and j.stage=='siege_fire' and #(j.siege.support or {})>0 then r.entity.get_inventory(defines.inventory.character_ammo).clear() r.entity.remove_item{name='sniper-magazine-1',count=999} r.entity.remove_item{name='piercing-rounds-magazine',count=999} for _,t in ipairs(j.turrets) do if t.valid then t.get_inventory(defines.inventory.turret_ammo).clear() end end end";

async fn fetch(
    server: &Server,
    feed: &mut Feed,
    bombs: u32,
    meddle: &str,
    (cx, cy): (f64, f64),
    about: &str,
) -> R<Value> {
    // (Under the keep-out only the longer gun reaches the nest at all.)
    let gun = if about == NO_GROUND {
        "sniper-rifle"
    } else {
        "carbine-rifle"
    };
    let set = format!(
        "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.defense={{kit_on=false}} r.memory=nil \
         for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
         for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
         game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() e.teleport({{0,0}}) e.health=e.max_health \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         for _,i in ipairs({{{{'{gun}',1}},{{'sniper-magazine-1',150}},{{'gun-turret',8}},{{'piercing-rounds-magazine',200}},{{'stone-wall',20}}}}) do e.insert{{name=i[1],count=i[2]}} end \
         local c=s.create_entity{{name='steel-chest',position={{{cx},{cy}}},force='player'}} c.insert{{name='mortar-turret',count=1}} if {bombs}>0 then c.insert{{name='mortar-bomb',count={bombs}}} end \
         mod('memory').designate(r,c,'storage') storage.chest=c \
         for _,p in ipairs({{{{100,0}},{{104,10}}}}) do s.create_entity{{name='medium-worm-turret',position=p,force='enemy'}} end \
         for _,p in ipairs({{{{112,-4}},{{116,6}},{{118,-14}}}}) do s.create_entity{{name='biter-spawner',position=p,force='enemy'}} end \
         {about} storage.sup={{planned='none',dealt=0,fetched=false}} rcon.print(1)"
    );
    modl(server, &set).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let notes = feed.count("goal_note");
    tool(feed, "clear", json!({"x": 105, "y": 0})).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let look = format!(
        "local r=storage.engineers[0] local j=r.job local o=storage.sup \
         if j and j.stage=='siege_fetch' then o.fetched=true j.plan.marked=true end {meddle} \
         if j and (j.stage=='siege_muster' or j.stage=='siege_fire') and o.fetched and o.kept==nil then o.kept=j.plan.marked==true end \
         if j and j.stage=='siege_muster' and o.fetched and not o.turned then local f,t=j.first,j.siege.next.stand o.turned=math.abs((math.deg(math.atan2(t.y-f.y,t.x-f.x)-math.atan2(-f.y,-f.x))+180)%360-180) end \
         if j and j.plan and j.plan.support then o.planned=j.plan.support.item end if j and j.estimate then o.estimate=j.estimate.support end \
         for _,t in ipairs(j and j.siege and j.siege.support or {{}}) do if t.valid then o.dealt=math.max(o.dealt,t.damage_dealt) end end \
         local c=storage.chest o.turrets=c.get_item_count('mortar-turret') o.bombs=c.get_item_count('mortar-bomb') o.held=r.entity.get_item_count('mortar-turret') rcon.print(helpers.table_to_json(o))"
    );
    let mut got = json!(null);
    let begin = std::time::Instant::now();
    while begin.elapsed().as_secs() < 240 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, &look).await?.trim()).map_err(|e| e.to_string())?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        // (Slow, and asked often, until the mortar is out of the chest: the fetch is a few seconds of walking.)
        let taken = got["turrets"] == json!(0);
        if taken {
            server.lua("game.speed=2 rcon.print(1)").await?;
        }
        tokio::time::sleep(std::time::Duration::from_millis(if taken {
            500
        } else {
            100
        }))
        .await;
    }
    let said: Vec<String> = feed.of("goal_note")[notes..]
        .iter()
        .map(|e| e["data"]["result"].to_string())
        .collect();
    // (The kit stays off: what was borrowed goes back all the same.)
    // (What the clear left of the nest goes, so that it comes to the end of getting away.)
    modl(server, "for _,x in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do x.destroy() end rcon.print(1)").await?;
    let back = "local c=storage.chest local r=storage.engineers[0] rcon.print(helpers.table_to_json{turrets=c.get_item_count('mortar-turret'),bombs=c.get_item_count('mortar-bomb'),held=r.entity.get_item_count('mortar-turret'),lent=r.defense and r.defense.lent~=nil or false,standing=game.surfaces[1].count_entities_filtered{name='mortar-turret'},job=r.job and r.job.kind,stage=r.job and r.job.stage,order=r.held_order~=nil,starter=r.starter~=nil,still=r.still and r.still.by,crafting=r.crafting~=nil,may=tostring((mod('jobs').may_break(r,'loan'))),waits=tostring((select(2,mod('jobs').may_break(r,'loan')))),chased=tostring(mod('defense').kit.chased(r))})";
    let mut after = json!(null);
    for _ in 0..240 {
        feed.poll().await?;
        after =
            serde_json::from_str(modl(server, back).await?.trim()).map_err(|e| e.to_string())?;
        if after["lent"] == json!(false)
            && (bombs == 0 || meddle == EMPTIED || after["turrets"] == json!(1))
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    server.lua("game.speed=1 rcon.print(1)").await?;
    got["said"] = json!(said);
    got["after"] = after;
    got["end"] = json!(
        feed.of("job_done")[done..]
            .last()
            .map(|e| e["data"]["result"].to_string())
    );
    got["why"] = json!(
        feed.of("job_failed")[failed..]
            .last()
            .map(|e| e["data"]["reason"].to_string())
    );
    got["cleared"] = json!(feed.count("job_done") > done);
    Ok(got)
}

/// Twelve more nests behind the others: a siege that lasts.
const MORE_NESTS: &str = "for i=0,11 do s.create_entity{name='biter-spawner',position={124+6*(i%4),-12+9*math.floor(i/4)},force='enemy'} end";

/// A mod that takes away what is built within 55 of a nest: past the mortar's 50, so no ground for it is left.
const NO_GROUND: &str = "local c=mod('compat.loader') KEPT_KEEP_OUT=KEPT_KEEP_OUT or c.keep_out c.keep_out=function() return 55,{'turret','unit-spawner'} end";

/// Why the clear's estimate says the support stays away, with nothing of it told in the chat.
fn kept_back(got: &Value, why: &str) -> bool {
    got["said"] == json!([]) && got["estimate"].as_str().is_some_and(|t| t.contains(why))
}

/// The same nest asked for its plan at rest, and again just after a shot (which slows the legs for a moment): the speed read,
/// and what the plan says, each time. A mortar lies in a chest beside the way.
async fn rest_and_shot(server: &Server) -> R<(Value, Value, Value)> {
    modl(server, "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.defense={kit_on=false} r.memory=nil \
         for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
         for _,x in pairs(s.find_entities_filtered{force='player'}) do if x.valid and x.type~='character' then x.destroy() end end \
         game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({0,0}) e.health=e.max_health \
         e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} \
         for _,i in ipairs({{'carbine-rifle',1},{'sniper-magazine-1',150},{'gun-turret',8},{'piercing-rounds-magazine',200},{'stone-wall',20}}) do e.insert{name=i[1],count=i[2]} end \
         local c=s.create_entity{name='steel-chest',position={20.5,12.5},force='player'} c.insert{name='mortar-turret',count=1} c.insert{name='mortar-bomb',count=20} \
         mod('memory').designate(r,c,'storage') storage.nest={} \
         for _,p in ipairs({{100,0},{104,10}}) do table.insert(storage.nest,s.create_entity{name='medium-worm-turret',position=p,force='enemy'}) end \
         for _,p in ipairs({{112,-4},{116,6},{118,-14}}) do table.insert(storage.nest,s.create_entity{name='biter-spawner',position=p,force='enemy'}) end rcon.print(1)").await?;
    let ask = "local r=storage.engineers[0] local e=r.entity local speed=e.character_running_speed \
         local plan,why=mod('clear_estimate').choose(r,{},storage.nest) local s=plan and plan.support \
         rcon.print(helpers.table_to_json{speed=speed,seconds=plan and plan.seconds or -1,support=s and s.item or 'none',n=s and s.n or 0,fetch=s and s.fetch~=nil or false,why=why})";
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let rest: Value =
        serde_json::from_str(modl(server, ask).await?.trim()).map_err(|e| e.to_string())?;
    modl(server, "local r=storage.engineers[0] local e=r.entity local t=e.surface.create_entity{name='small-worm-turret',position={-14,0},force='enemy'} \
         storage.dummy=t e.shooting_state={state=defines.shooting.shooting_enemies,position=t.position} rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let shot = modl(server, &format!("if storage.dummy.valid then storage.dummy.destroy() end storage.engineers[0].entity.shooting_state={{state=defines.shooting.not_shooting}} {ask}")).await?;
    // A nest of nine nests and worms, with nothing about, and then with biters about.
    let mut grown = Vec::new();
    for more in [
        "local s=game.surfaces[1] for _,p in ipairs({{108,-10},{122,0},{110,16},{120,-8}}) do table.insert(storage.nest,s.create_entity{name='biter-spawner',position=p,force='enemy'}) end rcon.print(#storage.nest)",
        "local s=game.surfaces[1] for i=1,5 do s.create_entity{name='small-biter',position={-60,i*2},force='enemy'}.disabled_by_script=true end rcon.print(1)",
    ] {
        modl(server, more).await?;
        grown.push(
            serde_json::from_str::<Value>(modl(server, ask).await?.trim())
                .map_err(|e| e.to_string())?,
        );
    }
    // Twelve of them in the pack for the same nine: they go up in one tick, so the walk out is one, not one each.
    modl(server, "local e=storage.engineers[0].entity e.insert{name='mortar-turret',count=12} e.insert{name='mortar-bomb',count=240} rcon.print(1)").await?;
    grown.push(
        serde_json::from_str::<Value>(modl(server, ask).await?.trim())
            .map_err(|e| e.to_string())?,
    );
    Ok((
        rest,
        serde_json::from_str(shot.trim()).map_err(|e| e.to_string())?,
        json!(grown),
    ))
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
    // Taken from two chests: each gets back what came out of it.
    const SECOND: &str = "local d=s.create_entity{name='steel-chest',position={-4.5,10.5},force='player'} d.insert{name='mortar-turret',count=2} d.insert{name='mortar-bomb',count=40} mod('memory').designate(r,d,'storage') storage.chest2=d";
    let two = fetch(
        server,
        &mut feed,
        20,
        "",
        (-4.5, -10.5),
        &format!("{MORE_NESTS} {SECOND}"),
    )
    .await?;
    const BOTH: &str = "rcon.print(storage.chest.get_item_count('mortar-turret')..' '..storage.chest2.get_item_count('mortar-turret')..' '..storage.engineers[0].entity.get_item_count('mortar-turret'))";
    let begin = std::time::Instant::now();
    while begin.elapsed().as_secs() < 60 && modl(server, BOTH).await?.trim() != "1 2 0" {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    let held = modl(server, BOTH).await?;
    println!("{case}: two {two}\n{case}: two, back {held}");
    check_eq!(
        case,
        held.trim(),
        "1 2 0",
        "each chest gets back what came out of it: {two}"
    );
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
    // A gun that leaps (no worm to keep out of) and a nest too deep for one stand: it goes up by leaps, the plain mortar with
    // it, and fires from behind the front.
    modl(server, "storage.long=true game.forces.player.set_ammo_damage_modifier('rifle-bullet', -0.6) rcon.print(1)").await?;
    let leaps = play(server, &mut feed, "biter-spawner", 0, false, false, false).await?;
    // The same deep nest under a gun that reaches farther than the mortar: the stand comes in to the mortar's reach.
    modl(server, "storage.deep=true rcon.print(1)").await?;
    let before = feed.of("goal_note").len();
    let deep = play(
        server,
        &mut feed,
        "medium-worm-turret",
        0,
        false,
        false,
        false,
    )
    .await?;
    feed.poll().await?;
    let told: Vec<String> = feed.of("goal_note")[before..]
        .iter()
        .filter_map(|e| e["data"]["result"].as_str().map(str::to_owned))
        .filter(|w| w.contains("mortar-turret"))
        .collect();
    modl(server, "storage.deep=nil rcon.print(1)").await?;
    modl(
        server,
        "storage.long=nil game.forces.player.reset_technology_effects() rcon.print(1)",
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
    println!("{case}: walled {walled}\n{case}: stopped {stopped}\n{case}: leaps {leaps}");
    check!(
        case,
        leaps["planned"] == json!("mortar-turret")
            && leaps["stands"].as_u64() > Some(1)
            && leaps["dealt"].as_f64() > Some(0.0),
        "by leaps the mortar goes up behind the front and fires: {leaps}"
    );
    println!("{case}: deep {deep} {told:?}");
    check!(
        case,
        deep["planned"] == json!("mortar-turret")
            && deep["dealt"].as_f64() > Some(0.0)
            && deep["nearest"].as_f64() > Some(36.0)
            && told.is_empty(),
        "under a longer gun the stand comes in to the mortar's reach, and the mortar fires: {deep} {told:?}"
    );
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
    let (rest, shot, grown) = rest_and_shot(server).await?;
    println!("{case}: at rest {rest}\n{case}: just after a shot {shot}\n{case}: grown {grown}");
    check!(
        case,
        grown[0]["fetch"] == json!(true)
            && grown[1]["fetch"] == json!(false)
            && grown[1]["why"].is_null(),
        "the trip is made for a nest of any size, and only when all is quiet: {grown}"
    );
    println!("{case}: twelve held {}", grown[2]);
    check!(
        case,
        grown[2]["n"].as_u64() >= Some(4) && grown[2]["support"] == json!("mortar-turret"),
        "with twelve held and nine targets the walk is charged once, and many are laid: {grown}"
    );
    check!(
        case,
        shot["speed"].as_f64() < rest["speed"].as_f64(),
        "the scene's shot slows the legs: {rest} then {shot}"
    );
    check!(
        case,
        rest["support"] == json!("mortar-turret")
            && ["support", "n", "fetch"]
                .iter()
                .all(|k| rest[*k] == shot[*k])
            && (rest["seconds"].as_f64().unwrap_or(0.0) - shot["seconds"].as_f64().unwrap_or(9.0))
                .abs()
                < 0.1,
        "a shot just fired doesn't change the plan: {rest} then {shot}"
    );
    let lent = fetch(server, &mut feed, 20, "", (20.5, 12.5), "").await?;
    let dry = fetch(server, &mut feed, 0, "", (20.5, 12.5), "").await?;
    let gone = fetch(server, &mut feed, 20, EMPTIED, (20.5, 12.5), "").await?;
    let far = fetch(server, &mut feed, 20, "", (-270.5, 0.5), "").await?;
    println!("{case}: too far {far}");
    let failed = fetch(server, &mut feed, 20, DRY_ALL, (20.5, 12.5), "").await?;
    let beset = fetch(server, &mut feed, 20, "", (20.5, 12.5), PACK).await?;
    let nowhere = fetch(server, &mut feed, 20, "", (20.5, 12.5), NO_GROUND).await?;
    modl(
        server,
        "mod('compat.loader').keep_out=KEPT_KEEP_OUT rcon.print(1)",
    )
    .await?;
    println!("{case}: no ground {nowhere}");
    check!(
        case,
        nowhere["fetched"] == json!(false)
            && nowhere["turrets"] == json!(1)
            && nowhere["cleared"] == json!(true)
            && kept_back(&nowhere, "no ground"),
        "a mortar with no ground to shoot from stays in its chest, and the estimate says why: {nowhere}"
    );
    // (Past the walk supply weighs by the item, and a nest long enough to be worth it: the trip is the siege's to judge.)
    let walk = fetch(server, &mut feed, 20, "", (-115.5, 0.5), MORE_NESTS).await?;
    println!("{case}: far chest {walk}");
    check!(
        case,
        walk["fetched"] == json!(true) && walk["cleared"] == json!(true),
        "a mortar in a chest 115 tiles off is gone for when the trip is shorter than the siege: {walk}"
    );
    println!("{case}: failed half way {failed}");
    println!("{case}: fetched {lent}\n{case}: no rounds {dry}\n{case}: emptied {gone}");
    check!(
        case,
        lent["fetched"] == json!(true)
            && lent["after"]["bombs"].as_u64().is_some_and(|n| n < 20)
            && lent["cleared"] == json!(true),
        "a mortar the base holds is fetched, laid and fires: {lent}"
    );
    check!(
        case,
        lent["after"]["turrets"] == json!(1) && lent["after"]["held"] == json!(0),
        "once it is quiet the mortar is back in the chest it came from: {lent}"
    );
    check!(
        case,
        lent["kept"] == json!(true) && gone["kept"] == json!(true),
        "after the trip, made or cut short, the siege goes on as planned and isn't judged afresh: {lent} {gone}"
    );
    check!(
        case,
        lent["turned"].as_f64().is_some_and(|t| t < 3.0),
        "after the trip the nest is come at from the side it was judged from, not from the chest's: {lent}"
    );
    println!("{case}: biters about {beset}");
    check!(
        case,
        beset["fetched"] == json!(false)
            && beset["turrets"] == json!(1)
            && beset["cleared"] == json!(true)
            && kept_back(&beset, "enemies"),
        "with biters about it makes no trip and lays the siege at once with what it has: {beset}"
    );
    check!(
        case,
        failed["fetched"] == json!(true)
            && (failed["why"].is_string()
                || failed["end"]
                    .as_str()
                    .is_some_and(|t| t.contains("stopped")))
            && failed["after"]["turrets"] == json!(1)
            && failed["after"]["held"] == json!(0),
        "a clear that fails half way gives back what it borrowed: {failed}"
    );
    check!(
        case,
        dry["fetched"] == json!(false)
            && dry["turrets"] == json!(1)
            && dry["cleared"] == json!(true)
            && dry["said"]
                .as_array()
                .is_some_and(|all| all.len() == 1
                    && all[0].as_str().is_some_and(|t| t.contains("no rounds"))),
        "a mortar without rounds stays where it is, said once: {dry}"
    );
    check!(
        case,
        far["fetched"] == json!(false)
            && far["turrets"] == json!(1)
            && far["cleared"] == json!(true)
            && kept_back(&far, "longer than the siege"),
        "a mortar whose trip costs more than it saves stays in its chest, and the estimate says why: {far}"
    );
    check!(
        case,
        gone["fetched"] == json!(true)
            && gone["cleared"] == json!(true)
            && gone["after"]["held"] == json!(0)
            && gone["after"]["lent"] == json!(false),
        "the chest emptied on the way, the siege goes on with what it has: {gone}"
    );
    Ok(())
}
