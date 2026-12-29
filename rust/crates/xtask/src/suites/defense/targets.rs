use super::*;

/// The way to a nest with a big roaming enemy on it (the live death: a big stomper nobody counted): refused on foot with the
/// reason; the same job without it goes; and one that comes while it walks ends the job and the engineer falls back.
pub(super) async fn roamers(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-roamers"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server.lua("local f=game.forces.player for _,n in ipairs({'gun-turret','military','military-2'}) do local t=f.technologies[n] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=true end rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let stage = |extra: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health r=nil \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{{'gun-turret',12}},{{'piercing-rounds-magazine',300}},{{'submachine-gun',1}},{{'firearm-magazine',100}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             for _,n in ipairs({{{{'biter-spawner',90,-6}},{{'biter-spawner',90,6}},{{'small-worm-turret',86,0}},{{'small-worm-turret',96,0}}}}) do s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end {extra} rcon.print(1)"
        )
    };
    // 0. "The nearest nest" with no point: found at any distance on charted ground (it was 451 tiles off and clear said none within 200).
    server
        .lua(&stage("for _,n in ipairs({{'biter-spawner',320,-6},{'biter-spawner',320,6}}) do s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end for _,x in pairs(s.find_entities_filtered{position={90,0},radius=20,force='enemy'}) do x.destroy() end"))
        .await?;
    server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.teleport({250,0}) rcon.print(1)").await?;
    let near = feed.game.tool("clear", json!({"radius": 100})).await?;
    println!("roamers nearest: {} {}", near.result, near.error);
    check!(
        "defense/roamers",
        !near.error.contains("No enemy nests")
            && near.result["nearest_nest_tiles"].as_f64().unwrap_or(0.0) > 50.0
            && near.result["first"]["at"]["x"].as_f64().unwrap_or(0.0) > 300.0,
        "clear with no point finds the nest 320 tiles from the base (the engineer 70 tiles off it): {} {}",
        near.result,
        near.error
    );
    tool(&feed, "stop", json!({})).await.ok();
    // "home" and "base" are places without being remembered.
    let base = feed.game.tool("clear", json!({"place": "base"})).await?;
    check!(
        "defense/roamers",
        !base.error.contains("No place called"),
        "base is a place: {} {}",
        base.result,
        base.error
    );
    tool(&feed, "stop", json!({})).await.ok();
    // The pings of one request: the chests at one, an enemy base at the other. What stands at each is said; a clear at the wrong one says where
    // the enemies are; a place given as coordinates is that point; find says enemies aren't found with it.
    server
        .lua(&stage("game.forces.player.chart(s,{{-64,-64},{128,64}}) s.create_entity{name='steel-chest',position={-3.5,4.5},force='player'} s.create_entity{name='steel-chest',position={-4.5,4.5},force='player'}"))
        .await?;
    let note = modl(server, "storage.pings=storage.pings or {} local s=game.surfaces[1] local f=game.forces.player storage.pings[0]={{by='Owner',index=0,force=f.name,x=-4.2,y=4.4,surface=s.name,tick=game.tick},{by='Owner',index=0,force=f.name,x=90,y=0,surface=s.name,tick=game.tick}} storage.msg_tick=storage.msg_tick or {} storage.msg_tick[0]=game.tick-600 rcon.print(mod('marks').annotate(0,0,'arm and clear'))").await?;
    println!("pings: {note}");
    check!(
        "defense/pings",
        note.contains("2 of your chests") && note.contains("enemy base, 2 nests, 2 worms"),
        "each ping says what is there: {note}"
    );
    let wrong = feed
        .game
        .tool("clear", json!({"x": -4.2, "y": 4.4}))
        .await?;
    println!("pings wrong: {}", wrong.error);
    check!(
        "defense/pings",
        !wrong.ok
            && wrong.error.contains("other ping")
            && wrong.error.contains("clear x 90 y 0")
            && !wrong.error.contains("00000"),
        "a clear where there are no enemies names the ping that has them, in rounded numbers: {}",
        wrong.error
    );
    let by_text = feed.game.tool("clear", json!({"place": "(90, 0)"})).await?;
    check!(
        "defense/pings",
        !by_text.error.contains("No place called"),
        "a place given as coordinates is that point: {} {}",
        by_text.result,
        by_text.error
    );
    tool(&feed, "stop", json!({})).await.ok();
    let found = feed
        .game
        .tool("find", json!({"name": "enemy-nest"}))
        .await?;
    check!(
        "defense/pings",
        found.error.contains("not found with find") && found.error.contains("clear"),
        "find says enemies aren't found with it: {}",
        found.error
    );
    // 1. A behemoth biter standing on the way: refused, naming it.
    server
        .lua(&stage("local b=s.create_entity{name='behemoth-biter',position={40,0},force='enemy'} b.commandable.set_command{type=defines.command.stop}"))
        .await?;
    let refused = feed.game.tool("clear", json!({"x": 90, "y": 0})).await?;
    println!("roamers refused: {} {}", refused.result, refused.error);
    check!(
        "defense/roamers",
        !refused.ok && refused.error.contains("behemoth-biter") && refused.error.contains("roam"),
        "a behemoth on the way is named and the job refused: {} {}",
        refused.result,
        refused.error
    );
    // 2. The same without it goes.
    server.lua(&stage("")).await?;
    let started = feed.game.tool("clear", json!({"x": 90, "y": 0})).await?;
    check!(
        "defense/roamers",
        started.ok,
        "without it the job starts: {}",
        started.error
    );
    // 3. One that comes while it walks: told at once, it falls back over the clear, and the clear ends once it is away.
    // (An earlier clear may have ended before it was stopped: its news is not this one's.)
    feed.poll().await?;
    let (notes, failed) = (feed.count("goal_note"), feed.count("job_failed"));
    server
        .lua("local s=game.surfaces[1] local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local b=s.create_entity{name='behemoth-biter',position={e.position.x+38,e.position.y},force='enemy'} b.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} rcon.print(1)")
        .await?;
    feed.until(server, "word of the roamer", 60.0, |f| {
        f.count("goal_note") > notes
    })
    .await?;
    let kind = server
        .mod_lua("local j=storage.engineers[0].job rcon.print(j and (j.kind..' '..(j.aside and j.aside.kind or 'none')) or 'none')")
        .await?;
    check!(
        "defense/roamers",
        kind.trim() == "evade clear",
        "it falls back (the evade job), the clear under it: {kind}"
    );
    // (It can't be outrun: taken away, so that there is an "away" to report from.)
    server.lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{name='behemoth-biter'}) do u.destroy() end rcon.print(1)").await?;
    feed.until(server, "the clear ending, once away", 90.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .get(failed)
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    println!("roamers: job_failed {why}");
    check!(
        "defense/roamers",
        why.contains("behemoth-biter") && why.contains("falling back"),
        "it ends the job and says why: {why}"
    );
    // 4. `clear` with a vehicle named: that is the way (it was not possible to say so), and a vehicle that isn't there is said.
    server
        .lua(&stage("local t=s.create_entity{name='tank',position={6,6},force='player'} t.insert{name='coal',count=20} t.insert{name='cannon-shell',count=40}"))
        .await?;
    let gone = feed
        .game
        .tool("clear", json!({"x": 90, "y": 0, "vehicle": "submarine"}))
        .await?;
    check!(
        "defense/roamers",
        !gone.ok && gone.error.contains("submarine"),
        "a vehicle that isn't there is named in the refusal: {} {}",
        gone.result,
        gone.error
    );
    let driven = feed
        .game
        .tool("clear", json!({"x": 90, "y": 0, "vehicle": "tank"}))
        .await?;
    println!("roamers vehicle: {} {}", driven.result, driven.error);
    check!(
        "defense/roamers",
        driven.ok
            && driven.result["first"]["method"] == json!("vehicle")
            && driven.result["first"]["vehicle"] == json!("tank"),
        "with the tank named, the tank is the way: {} {}",
        driven.result,
        driven.error
    );
    tool(&feed, "stop", json!({})).await.ok();
    Ok(())
}

/// A big unit among small biters, a slow heavy gun and a fast one: the heavy one (a rocket launcher with plain rockets: a shot of 200,
/// a shot a second) is for the big one and the fast one (the SMG) for the small ones. Sampled each quarter second: which gun, which target.
pub(super) async fn priority(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-priority"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    revive(server).await?;
    stage(
        server,
        at,
        "{'submachine-gun',1},{'rocket-launcher',1},{'piercing-rounds-magazine',200},{'rocket',60}",
    )
    .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.engage=nil r.capsule_next=nil rcon.print(1)")
        .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local b=s.create_entity{{name='big-biter',position={{e.position.x+30,e.position.y}},force='enemy'}} b.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} \
             for i=1,10 do local u=s.create_entity{{name='small-biter',position={{e.position.x+22+i*0.7,e.position.y+(i%4)*1.5-3}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(1)"
        ))
        .await?;
    let (mut heavy_big, mut heavy_small, mut fast_small, mut fast_big, mut samples) =
        (0.0, 0.0, 0.0, 0.0, 0.0);
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let st = server
            .mod_lua("local r=storage.engineers[0] local g=r.engage if g and g.target and g.target.valid then rcon.print(g.gun..' '..g.target.name) else rcon.print('none') end")
            .await?;
        let mut p = st.split_whitespace();
        let (gun, name) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
        if gun == "none" || gun.is_empty() {
            continue;
        }
        samples += 1.0;
        match (gun == "rocket-launcher", name == "big-biter") {
            (true, true) => heavy_big += 1.0,
            (true, false) => heavy_small += 1.0,
            (false, false) => fast_small += 1.0,
            (false, true) => fast_big += 1.0,
        }
        let left = num(
            server,
            "rcon.print(#game.surfaces[1].find_entities_filtered{force='enemy',type='unit'})",
        )
        .await?;
        if left == 0.0 {
            break;
        }
    }
    println!(
        "priority: {samples} samples; heavy gun on the big one {heavy_big}, on small {heavy_small}; fast gun on small {fast_small}, on the big one {fast_big}"
    );
    check!(
        "defense/priority",
        samples >= 8.0,
        "it engaged: {samples} samples"
    );
    check!(
        "defense/priority",
        heavy_big > heavy_small,
        "the heavy gun is for the big unit, not for the small ones: {heavy_big} against {heavy_small}"
    );
    check!(
        "defense/priority",
        fast_small > fast_big,
        "the fast gun takes the small ones: {fast_small} on small, {fast_big} on the big one"
    );
    // The ammo in the gun stays unless another is clearly better (15%): a shotgun loaded with one kind, another 10% better at hand
    // (the damages are stood in for here, the real ones differ more), keeps its own; 20% better, it changes.
    revive(server).await?;
    stage(
        server,
        at,
        "{'combat-shotgun',1},{'shotgun-shell',50},{'piercing-shotgun-shell',50}",
    )
    .await?;
    let ammo_for = |better: f64| {
        format!(
            "local T=mod('threat') local real=T.ammo T.ammo=function(n) local a=real(n) local c={{}} for k,v in pairs(a) do c[k]=v end if n=='shotgun-shell' then c.damage={{physical=100}} elseif n=='piercing-shotgun-shell' then c.damage={{physical=100*{better}}} end return c end \
             local e=game.surfaces[1].find_entities_filtered{{type='character'}}[1] local ammo=e.get_inventory(defines.inventory.character_ammo) ammo[1].clear() ammo[1].set_stack{{name='shotgun-shell',count=50}} \
             local r=mod('gear').roles_by(e,function(n) return n=='combat-shotgun' or prototypes.item[n].type~='gun' end,function() return 50 end) T.ammo=real rcon.print(tostring(r.short and r.short.ammo))"
        )
    };
    let stays = modl(server, &ammo_for(1.1)).await?;
    let changes = modl(server, &ammo_for(1.2)).await?;
    println!(
        "priority ammo: 10% better -> {}; 20% better -> {}",
        stays.trim(),
        changes.trim()
    );
    check!(
        "defense/priority",
        stays.trim() == "shotgun-shell",
        "the loaded ammo stays against one 10% better: {stays}"
    );
    check!(
        "defense/priority",
        changes.trim() == "piercing-shotgun-shell",
        "and changes for one 20% better: {changes}"
    );
    // The area role's ammo is picked by what a blast does to a group, not what a hit does to one: with plain and explosive rockets at
    // hand the launcher's area ammo is the explosive one, though the plain rocket hits harder alone.
    revive(server).await?;
    stage(
        server,
        at,
        "{'rocket-launcher',1},{'rocket',50},{'explosive-rocket',50}",
    )
    .await?;
    let area = modl(server, "local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local r=mod('gear').roles_by(e,function(n) return e.get_item_count(n)>0 end,function(n) return e.get_item_count(n) end) rcon.print(tostring(r.area and r.area.ammo)..' '..tostring(r.long and r.long.ammo))").await?;
    println!("priority area ammo: {}", area.trim());
    check!(
        "defense/priority",
        area.trim().starts_with("explosive-rocket"),
        "the area ammo is the explosive rocket: {area}"
    );
    Ok(())
}

/// The owner's live test, arming "to fight those enemies" with two new pings (the enemies far off, the chests at home): the loadout is
/// for what stands at the enemy ping - the toughest thing there is named, a gun and ammo that hurt it are in, turrets come along for the
/// nest - not for what is around the engineer (nothing). And a clear with a vehicle that is gone says so before fetching anything.
pub(super) async fn target(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-target"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             local function chest(x,y,items) local c=s.create_entity{{name='steel-chest',position={{x,y}},force='player'}} for _,i in ipairs(items) do c.insert{{name=i[1],count=i[2]}} end return c end \
             chest(6.5,6.5,{{{{'gun-turret',30}},{{'firearm-magazine',200}},{{'submachine-gun',1}},{{'piercing-rounds-magazine',100}},{{'heavy-armor',1}}}}) \
             chest(7.5,6.5,{{{{'rocket-launcher',1}},{{'rocket',100}},{{'explosive-rocket',100}},{{'shotgun',1}},{{'shotgun-shell',100}}}}) \
             s.create_entity{{name='behemoth-biter',position={{90,0}},force='enemy'}} s.create_entity{{name='biter-spawner',position={{96,6}},force='enemy'}} for i=1,6 do s.create_entity{{name='small-biter',position={{86+i,-4}},force='enemy'}} end rcon.print(1)"
        ))
        .await?;
    // Two new pings, as the owner made: the enemies, and the chests.
    server
        .mod_lua("storage.pings=storage.pings or {} storage.pings[0]={{x=90,y=0,surface=game.surfaces[1].name,tick=game.tick+2,by='owner',force='player',index=storage.engineers[0].owner},{x=7,y=7,surface=game.surfaces[1].name,tick=game.tick+1,by='owner',force='player',index=storage.engineers[0].owner}} rcon.print(1)")
        .await?;
    let started = tool(&feed, "defense", json!({"action": "arm"})).await?;
    let fetching = started["fetching"].to_string();
    println!("target arm: {fetching}");
    let done = feed.count("job_done");
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    let reasoning = result["reasoning"].as_str().unwrap_or("").to_string();
    println!(
        "target reasoning: {reasoning}; weapons {}",
        result["equipped"]["weapons"]
    );
    check!(
        "defense/target",
        reasoning.contains("priority enemy behemoth-biter"),
        "the reasoning names the priority enemy at the ping: {reasoning}"
    );
    check!(
        "defense/target",
        !reasoning.contains("no enemies seen"),
        "it armed for the enemies at the ping, not for the empty ground at home: {reasoning}"
    );
    check!(
        "defense/target",
        fetching.contains("gun-turret"),
        "turrets come along for the nest: {fetching}"
    );
    let weapons = result["equipped"]["weapons"].to_string();
    check!(
        "defense/target",
        weapons.contains("rocket-launcher with") && weapons.contains("explosive-rocket"),
        "a gun that hurts the big one is in the slots, with explosive rockets: {weapons}"
    );
    // A vehicle that is not there: refused at once, nothing fetched.
    let gone = feed
        .game
        .tool(
            "clear",
            json!({"x": 90, "y": 0, "vehicle": "vehicle-laser-tank"}),
        )
        .await?;
    check!(
        "defense/target",
        !gone.ok
            && gone.error.contains("nothing was fetched")
            && gone.error.contains("vehicle-laser-tank"),
        "clear with a vehicle that is gone says so before fetching: {} {}",
        gone.result,
        gone.error
    );
    // The chest the gear came from is remembered as the kit chest (told to the owner): after a respawn with no ping at all, arm still has it.
    check!(
        "defense/target",
        started["kit_chest"]
            .as_str()
            .is_some_and(|t| t.contains("kit chest")),
        "arm says it remembered the kit chest: {started}"
    );
    let kit = modl(server, "local m=mod('memory') local r=storage.engineers[0] local c=m.chest(r,'kit') rcon.print(tostring(c and c.valid))").await?;
    check!(
        "defense/target",
        kit.trim() == "true",
        "the kit chest is in memory: {kit}"
    );
    // "Store what you don't need": the spares go into a chest in one job, the equipped gear and the kit stay.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='submachine-gun',count=1}} e.insert{{name='piercing-rounds-magazine',count=50}} e.insert{{name='shotgun',count=2}} e.insert{{name='pistol',count=1}} \
             e.insert{{name='battery-equipment',count=3}} e.insert{{name='solar-panel-equipment',count=4}} e.insert{{name='cannon-shell',count=20}} e.insert{{name='light-armor',count=1}} e.insert{{name='gun-turret',count=3}} e.insert{{name='iron-plate',count=100}} rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let stow = tool(&feed, "defense", json!({"action": "stow"})).await?;
    println!("target stow: {stow}");
    feed.until(server, "the stowing", 120.0, |f| f.count("job_done") > done)
        .await?;
    let held = modj(server, &format!("local e={E} local o={{}} for _,n in ipairs({{'submachine-gun','shotgun','pistol','battery-equipment','solar-panel-equipment','cannon-shell','light-armor','gun-turret','iron-plate','piercing-rounds-magazine'}}) do o[n]=e.get_item_count(n) end rcon.print(helpers.table_to_json(o))")).await.unwrap_or_default();
    let held = if held.is_null() { json!({}) } else { held };
    println!("target held after stow: {held}");
    let gone = |n: &str| held[n].as_f64().unwrap_or(-1.0) == 0.0;
    check!(
        "defense/target",
        gone("battery-equipment")
            && gone("solar-panel-equipment")
            && gone("cannon-shell")
            && held["shotgun"].as_f64() == Some(1.0)
            && held["light-armor"].as_f64() == Some(1.0),
        "the spare gear is stowed, what is equipped stays (the shotgun in a slot, the worn armor): {held}"
    );
    check!(
        "defense/target",
        held["gun-turret"].as_f64().unwrap_or(0.0) == 3.0
            && held["iron-plate"].as_f64().unwrap_or(0.0) == 100.0
            && held["piercing-rounds-magazine"].as_f64().unwrap_or(0.0) > 0.0,
        "turrets, materials and the ammo its gun fires stay: {held}"
    );
    Ok(())
}
