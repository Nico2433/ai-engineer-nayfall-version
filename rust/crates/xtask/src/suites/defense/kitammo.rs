use super::*;

/// Making better turret ammo waits while something destroyed is to be put back, and while a guard turret is missing.
pub(super) async fn upgrade_holds(server: &Server) -> R<()> {
    let case = "defense/upgradeholds";
    let _feed = kitnext::world(server).await?;
    // Weak turrets, plates and furnaces for better rounds, nothing else to do.
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor-mk2'}} \
             e.insert{{name='iron-plate',count=400}} e.insert{{name='copper-plate',count=200}} e.insert{{name='coal',count=20}} e.insert{{name='stone-furnace',count=2}} \
             storage.weak={{}} for i,p in ipairs({{{{-4,3}},{{-4,-3}}}}) do local t=s.create_entity{{name='gun-turret',position=p,force='player'}} t.insert{{name='firearm-magazine',count=11}} storage.weak[i]=t end \
             r.auto=r.auto or {{fails={{}},skip={{}},skipped={{}}}} r.defense=r.defense or {{}} rcon.print(1)"
        ),
    )
    .await?;
    // The reason as keep-busy reads it, and what two looks of the upkeep's start under it; what was started, undone again.
    let look = async || -> R<String> {
        modl(server, "storage.engineers[0].auto.ammo_at=0 rcon.print(1)").await?;
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e={E} local d=r.defense mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end \
                 local up=mod('combat.ammo_upgrade') d.choice=nil d.smelting_till=nil d.next_better=0 up.upgrade(r,e,storage.weak) for _=1,2 do if d.choice then d.next_better=0 up.upgrade(r,e,storage.weak) end end \
                 local out=r.job and tostring(r.job.describe) or (e.crafting_queue_size>0 and 'crafting') or 'nothing' \
                 mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil \
                 rcon.print(tostring(r.auto.ammo_waits)..' | '..out)"
            ),
        )
        .await
        .map(|out| out.trim().to_string())
    };
    let quiet = look().await?;
    check!(
        case,
        quiet.starts_with("nil | ") && !quiet.ends_with("| nothing"),
        "with all quiet it starts: {quiet}"
    );
    println!("upgradeholds, all quiet: {quiet}");
    // While a step of keep-busy's has something fetched, no parts are fetched for rounds that would then not be made of it.
    modl(server, "storage.engineers[0].crafts={trip={x={['iron-plate']={n=400,till=game.tick+36000}}}} rcon.print(1)").await?;
    let trip = look().await?;
    check!(
        case,
        trip.starts_with("nil | ") && trip.ends_with("| nothing"),
        "it waits for a trip's end: {trip}"
    );
    // A goal's belt is destroyed.
    modl(
        server,
        "local r=storage.engineers[0] local s=r.entity.surface storage.goal={id='g999',status='COMPLETE',surface=s.name,item='x',origin='PLAYER',tasks={},trace={},evaluated=game.tick+1000000} \
         storage.goals=storage.goals or {} storage.goals[0]=storage.goals[0] or {list={}} table.insert(storage.goals[0].list,storage.goal) \
         local belt=s.create_entity{name='transport-belt',position={0.5,40.5},force='player'} mod('parts').bind(0,storage.goal,belt) belt.die('enemy') rcon.print(1)",
    )
    .await?;
    let lost = look().await?;
    check_eq!(
        case,
        lost.trim(),
        "something destroyed is to be put back | nothing",
        "it waits for the rebuilding"
    );
    // What nobody will put back holds nothing: a paused goal's belt, and the works' belt with the autopilot off.
    modl(server, "storage.goal.status='PAUSED' rcon.print(1)").await?;
    let paused = look().await?;
    modl(
        server,
        "local r=storage.engineers[0] local s=r.entity.surface storage.goal.status='CANCELLED' storage.goal.lost=nil \
         r.auto.works={works=true,status='BUILT',owner=0,surface=s.name,parts={}} \
         local belt=s.create_entity{name='transport-belt',position={2.5,40.5},force='player'} mod('parts').bind(0,r.auto.works,belt) belt.die('enemy') rcon.print(1)",
    )
    .await?;
    let off = look().await?;
    println!("upgradeholds, paused goal: {paused}; works with the autopilot off: {off}");
    for (what, got) in [("a paused goal", &paused), ("the autopilot off", &off)] {
        check!(
            case,
            got.starts_with("nil | ") && !got.ends_with("| nothing"),
            "{what}: nothing is put back, so it doesn't wait: {got}"
        );
    }
    // With the autopilot on it will be put back.
    modl(
        server,
        "storage.keep_busy=storage.keep_busy or {} storage.keep_busy[0]=true rcon.print(1)",
    )
    .await?;
    let on = look().await?;
    check!(
        case,
        on.starts_with("something destroyed is to be put back | "),
        "the autopilot on: it waits for the rebuilding: {on}"
    );
    // Put back; a guard turret is missing where the pollution reaches a nest.
    modl(
        server,
        "local r=storage.engineers[0] storage.goal.status='CANCELLED' storage.goal.lost=nil r.auto.works=nil \
         r.auto.opened=true r.auto.home={x=0,y=0} r.pollution={surface=r.entity.surface_index,next=game.tick+1000000,threats={}} \
         mod('guard_places').cloud(r.entity.surface_index,r.entity.force.index,r.id,{{x=60,y=0,near=true}},{}) rcon.print(1)",
    )
    .await?;
    let bare = look().await?;
    check_eq!(
        case,
        bare.trim(),
        "a guard turret is missing | nothing",
        "it waits for the guard turret"
    );
    Ok(())
}

/// A clear whose turrets' magazines are enough only with the five of the engineer's own gun says it is short of them.
pub(super) async fn clear_sizing(server: &Server) -> R<()> {
    let case = "defense/clearsizing";
    let mut feed = kitnext::world(server).await?;
    modl(
        server,
        "local s=game.surfaces[1] for _,n in ipairs({{'biter-spawner',60,-6},{'biter-spawner',60,6},{'small-worm-turret',56,0},{'small-worm-turret',66,0}}) do s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end \
         local f=game.forces.player f.set_ammo_damage_modifier('bullet',0) f.set_turret_attack_modifier('gun-turret',0) rcon.print(1)",
    )
    .await?;
    // What `clear` answers with `mags` magazines in all, 5 of them in the gun.
    let mut ask = async |mags: u32| -> R<String> {
        modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e={E} mod('jobs').cancel(r) e.clear_items_inside() e.teleport({{0,0}}) e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
                 e.insert{{name='submachine-gun'}} e.insert{{name='gun-turret',count=20}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=5}} \
                 if {mags}>5 then e.get_main_inventory().insert{{name='firearm-magazine',count={mags}-5}} end rcon.print(1)"
            ),
        )
        .await?;
        let answer = tool(&feed, "clear", json!({"x": 60, "y": 0})).await;
        let out = match answer {
            Ok(v) => v.to_string(),
            Err(e) => e,
        };
        modl(
            server,
            "mod('jobs').cancel(storage.engineers[0]) rcon.print(1)",
        )
        .await?;
        feed.poll().await?;
        Ok(out)
    };
    let short = ask(6).await?;
    let wanted: u32 = short
        .split(" firearm-magazine (")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .ok_or(format!("{case}: no shortfall of magazines told: {short}"))?;
    let gun_counted = ask(wanted + 4).await?;
    check!(
        case,
        gun_counted.contains(" firearm-magazine ("),
        "{wanted} wanted by the turrets, {} held, 5 of them the gun's: short: {gun_counted}",
        wanted + 4
    );
    let enough = ask(wanted + 5).await?;
    check!(
        case,
        enough.contains("\"method\":\"turrets\""),
        "with the gun's part on top it goes: {enough}"
    );
    Ok(())
}

/// A walk to a place behind a charted worm goes round its reach, not through it.
pub(super) async fn worm_walk(server: &Server) -> R<()> {
    let case = "defense/wormwalk";
    let mut feed = kitnext::world(server).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) game.forces.enemy.set_evolution_factor(0,s) \
             storage.worm=s.create_entity{{name='small-worm-turret',position={{45,2}},force='enemy'}} game.forces.player.chart(s,{{{{-64,-96}},{{160,96}}}}) \
             storage.near=1000 script.on_nth_tick(1,function() local w=storage.worm if w.valid and e.valid then local dx,dy=e.position.x-w.position.x,e.position.y-w.position.y \
             storage.near=math.min(storage.near,math.sqrt(dx*dx+dy*dy)) end end) rcon.print(1)"
        ))
        .await?;
    // (With no player connected the game takes a chart request and never draws it: asked for is as good as charted, as crew/marks has it.)
    let seen = server.lua("local s,f=game.surfaces[1],game.forces.player rcon.print(tostring(f.is_chunk_charted(s,{1,0}) or f.is_chunk_requested_for_charting(s,{1,0})))").await?;
    check_eq!(case, seen.trim(), "true", "the worm's ground is seen");
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "walk_to", json!({"x": 90, "y": 0})).await?;
    // (A walk into the worm never ends: what it did is judged, not waited for.)
    let ended = feed
        .until(server, "the walk", 60.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await;
    let seen = server
        .lua(&format!(
            "script.on_nth_tick(1,nil) local e={E} rcon.print(math.floor(storage.near)..' '..math.floor(e.max_health-e.health)..' '..math.floor(e.position.x))"
        ))
        .await?;
    let n: Vec<i64> = seen
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    check!(
        case,
        n.len() == 3 && n[0] > 25 && n[1] == 0 && n[2] >= 88,
        "round the worm's reach of 25, unhurt and there (closest, health lost, x): {seen} {ended:?}"
    );
    Ok(())
}

/// A trip that puts up two turrets loads both, though the upkeep loads what is near it meanwhile: it gives each no more than the trip
/// means to, and what it put in counts for the trip.
pub(super) async fn trip_loads(server: &Server) -> R<()> {
    let case = "defense/triploads";
    let mut feed = kitnext::world(server).await?;
    feed.events.clear();
    let near = modj(
        server,
        &format!(
            "local rec=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() e.teleport({{0,0}}) mod('jobs').cancel(rec) \
             e.insert{{name='submachine-gun'}} e.insert{{name='firearm-magazine',count=30}} \
             local b=s.create_entity{{name='small-biter',position={{14,3}},force='enemy'}} b.disabled_by_script=true \
             local steps={{}} storage.t_pair={{}} \
             for i,y in ipairs({{0,5}}) do local t=s.create_entity{{name='gun-turret',position={{6,y}},force=e.force}} t.disabled_by_script=true mod('core.built').add(rec,t) storage.t_pair[i]=t \
             steps[i]={{action='insert',item='firearm-magazine',count=10,upto=true,x=t.position.x,y=t.position.y,tag='ammo'}} end \
             mod('jobs').start(rec,'steps',{{steps=steps,describe='putting up turrets'}}) mod('defense').tick() \
             local n={{}} for i,t in ipairs(storage.t_pair) do n[i]=t.get_item_count('firearm-magazine') end rcon.print(helpers.table_to_json(n))"
        ),
    )
    .await?;
    println!("triploads, the upkeep in the middle of the trip: {near}");
    feed.until(server, "the trip's end", 60.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    let end = modj(server, "local n={} for i,t in ipairs(storage.t_pair) do n[i]=t.get_item_count('firearm-magazine') end rcon.print(helpers.table_to_json(n))").await?;
    let failed = feed.of("job_failed").last().cloned().cloned();
    println!("triploads, its end: {end} {failed:?}");
    check!(
        case,
        near == json!([10, 10]),
        "the upkeep loads both as the trip would: {near}"
    );
    check!(
        case,
        failed.is_none() && (0..2).all(|i| end[i].as_i64() >= Some(10)),
        // (Once it is over the upkeep goes on filling them with what is to spare.)
        "and the trip ends well with them loaded: {end} {failed:?}"
    );
    // Set out while its rounds are still being made: it waits for them at the turret.
    feed.events.clear();
    modl(
        server,
        &format!(
            "local rec=storage.engineers[0] local e={E} mod('jobs').cancel(rec) e.clear_items_inside() e.insert{{name='submachine-gun'}} \
             e.insert{{name='firearm-magazine',count=mod('inventory').GUN_PART}} e.insert{{name='iron-plate',count=16}} e.begin_crafting{{recipe='firearm-magazine',count=4}} \
             local steps={{}} for i,t in ipairs(storage.t_pair) do t.get_inventory(defines.inventory.turret_ammo).clear() \
             steps[i]={{action='insert',item='firearm-magazine',count=2,upto=true,x=t.position.x,y=t.position.y,tag='ammo'}} end \
             mod('jobs').start(rec,'steps',{{steps=steps,describe='putting up turrets'}}) rcon.print(1)"
        ),
    )
    .await?;
    feed.until(
        server,
        "the end of the trip whose rounds were being made",
        60.0,
        |f| f.count("job_done") + f.count("job_failed") > 0,
    )
    .await?;
    let late = feed.of("job_failed").last().cloned().cloned();
    println!("triploads, rounds still being made: {late:?}");
    check!(
        case,
        late.is_none(),
        "rounds still in the hands are waited for: {late:?}"
    );
    Ok(())
}

/// An atomic bomb in the launcher's slot and three biters in a clump past its blast: the trigger doesn't spend it on them, alone in its
/// hands or beside another gun.
pub(super) async fn bomb_held(server: &Server) -> R<()> {
    let case = "defense/bombheld";
    let _feed = kitnext::world(server).await?;
    for (beside, more) in [
        ("alone", ""),
        (
            "beside a submachine gun",
            "e.insert{name='submachine-gun'} e.insert{name='firearm-magazine',count=100}",
        ),
    ] {
        modl(
            server,
            &format!(
                "local e={E} local s=e.surface mod('jobs').cancel(storage.engineers[0]) for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
                 e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='rocket-launcher'}} e.insert{{name='atomic-bomb',count=5}} {more} \
                 for _,p in ipairs({{{{45,0}},{{45,1.5}},{{46.5,0}}}}) do local u=s.create_entity{{name='small-biter',position=p,force='enemy'}} \
                 u.commandable.set_command{{type=defines.command.stop,distraction=defines.distraction.none}} end rcon.print(1)"
            ),
        )
        .await?;
        wait_ticks(server, 600).await?;
        let got = modj(
            server,
            &format!("local e={E} rcon.print(helpers.table_to_json({{bombs=e.get_item_count('atomic-bomb'),biters=e.surface.count_entities_filtered{{force='enemy',type='unit'}}}}))"),
        )
        .await?;
        println!("bombheld, {beside}: {got}");
        check!(
            case,
            got["bombs"] == 5 && got["biters"] == 3,
            "{beside}: the bomb isn't fired at three biters: {got}"
        );
    }
    Ok(())
}

/// Rounds that fly in a direction, as a modpack's rifles: far in a tick with a hit, the same with a small area, and slow ones. With
/// FACTORIO_MODS, that modpack's own guns as well.
pub(super) fn fast_rounds() -> StartOptions {
    let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
    let info = r#"{"name":"fast-rounds","version":"1.0.0","title":"fast rounds","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"for _, spec in ipairs{{"fast-round", 4.5}, {"fast-area-round", 4.5, true}, {"slow-round", 1}, {"far-round", 4.5, false, 40}} do
  local p = table.deepcopy(data.raw.projectile["shotgun-pellet"])
  local hurt = {type = "damage", damage = {amount = spec[4] or 10, type = "physical"}}
  if spec[3] then hurt = {type = "nested-result", action = {type = "area", radius = 0.75, action_delivery = {type = "instant", target_effects = {hurt}}}} end
  p.name, p.collision_box, p.acceleration, p.hit_at_collision_position = spec[1] .. "-projectile", {{-0.5, -1}, {0.5, 1}}, -0.018, nil
  p.force_condition, p.action = "not-same", {type = "direct", action_delivery = {type = "instant", target_effects = {hurt}}}
  local m = table.deepcopy(data.raw.ammo["firearm-magazine"])
  m.name = spec[1]
  m.ammo_type = {target_type = "direction", action = {type = "direct", action_delivery = {type = "projectile", projectile = p.name, starting_speed = spec[2], max_range = 40}}}
  data:extend{p, m}
end
local near = table.deepcopy(data.raw.ammo["firearm-magazine"])
near.name, near.ammo_type = "near-round", {action = {type = "direct", action_delivery = {type = "instant", target_effects = {type = "damage", damage = {amount = 9.5, type = "physical"}}}}}
data:extend{near}
local long = table.deepcopy(data.raw.gun["submachine-gun"])
long.name, long.attack_parameters.range, long.attack_parameters.damage_modifier = "long-smg", 40, 0.5
data:extend{long}"#;
    o.fixture_mods = vec![(
        "fast-rounds".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )];
    if std::env::var_os("FACTORIO_MODS").is_some() {
        o.space_age = true;
        o.mods = [
            "Krastorio2",
            "Krastorio2Assets",
            "Krastorio2MenuSimulations",
            "Krastorio2-spaced-out",
            "flib",
        ]
        .map(String::from)
        .to_vec();
    }
    o
}

/// Rounds fired in a direction, some of which fly past what is near (a modpack's rifles): what `shot_stats` says of each hand gun and its
/// ammo against what the game does, on a range of its own; then the gun in hand and the gun for the bulk, with one of each kind held.
pub(super) async fn fly_past(server: &Server) -> R<()> {
    let case = "defense/flypast";
    const NEAR: f64 = 1.5;
    const FAR: std::ops::RangeInclusive<u32> = 7..=18;
    let _feed = kitnext::world(server).await?;
    let pairs = modj(
        server,
        "local threat,arms,gp=mod('knowledge.threat'),mod('knowledge.arms'),mod('core.gun_proto') local out={} for _,g in ipairs(arms.hand_guns()) do local ap=gp.attack(prototypes.item[g]) \
         local cats=ap and arms.categories(ap) or {} for _,a in ipairs(arms.ammo_list()) do local ok,at=pcall(function() return prototypes.item[a.name].get_ammo_type('player') end) \
         if cats[a.category] and ok and at.target_type=='direction' and threat.blast(a.name)==0 and threat.ammo(a.name).flies then local st=threat.shot_stats(game.forces.player,ap,a.name) \
         out[#out+1]={gun=g,ammo=a.name,dead=st.dead or 0,share=(threat.ammo(a.name).skips or {share=1}).share,range=arms.range_with(ap,a.name)} end end end rcon.print(helpers.table_to_json(out))",
    )
    .await?;
    let pairs = pairs.as_array().cloned().unwrap_or_default();
    check!(
        case,
        pairs.iter().any(|p| p["dead"].as_f64() > Some(0.0)),
        "a gun here fires past what is near: {pairs:?}"
    );
    // One shooter and one enemy that stands still for each distance, a row each; the game's own damage events are the count.
    let far: Vec<f64> = FAR.map(f64::from).collect();
    let at: Vec<f64> = std::iter::once(NEAR).chain(far.iter().copied()).collect();
    let list = at.iter().map(f64::to_string).collect::<Vec<_>>().join(",");
    server
        .lua(&format!(
            "local s=game.create_surface('range',{{width=200,height=4000}}) s.generate_with_lab_tiles=true for y=0,{},32 do s.request_to_generate_chunks({{0,y}},2) end s.force_generate_chunk_requests() \
             _G.who,_G.hits,_G.guns={{}},{{}},{{}} script.on_event(defines.events.on_entity_damaged,function(ev) local w=_G.who[ev.entity.unit_number] if w then _G.hits[w]=_G.hits[w]+1 ev.entity.health=ev.entity.max_health end end) rcon.print(1)",
            pairs.len() * at.len() * 9 + 64
        ))
        .await?;
    for (i, p) in pairs.iter().enumerate() {
        server
            .lua(&format!(
                "local s=game.surfaces.range _G.guns[{i}]={{}} for k,d in ipairs({{{list}}}) do local y=({i}*{}+k)*9 local c=s.create_entity{{name='character',position={{0,y}},force='player'}} \
                 c.insert{{name={gun},count=1}} c.insert{{name={ammo},count=20}} local b=s.create_entity{{name='medium-biter',position={{d,y}},force='enemy'}} b.disabled_by_script=true b.teleport({{d,y}}) \
                 local id='{i}/'..k _G.who[b.unit_number]=id _G.hits[id]=0 _G.guns[{i}][k]={{c,c.get_item_count({ammo})*prototypes.item[{ammo}].magazine_size}} \
                 c.shooting_state={{state=defines.shooting.shooting_enemies,position=b.position}} end rcon.print(1)",
                at.len(),
                gun = p["gun"],
                ammo = p["ammo"],
            ))
            .await?;
    }
    wait_ticks(server, 600).await?;
    let mut wrong = Vec::new();
    for (i, p) in pairs.iter().enumerate() {
        let shots = server
            .lua(&format!(
                "local o={{}} for k,g in ipairs(_G.guns[{i}]) do local a=g[1].get_inventory(defines.inventory.character_ammo)[1] local size=prototypes.item[{ammo}].magazine_size \
                 local left=g[1].get_item_count({ammo})*size-(a.valid_for_read and size-a.ammo or 0) o[k]=_G.hits['{i}/'..k]/math.max(g[2]-left,1) g[1].destroy() end rcon.print(helpers.table_to_json(o))",
                ammo = p["ammo"],
            ))
            .await?;
        let hit: Vec<f64> =
            serde_json::from_str(shots.trim()).map_err(|e| format!("{e}: {shots}"))?;
        let reach = p["range"].as_f64().unwrap_or(0.0);
        let within: Vec<f64> = far
            .iter()
            .zip(&hit[1..])
            .filter(|(d, _)| **d < reach)
            .map(|(_, h)| h.min(1.0))
            .collect();
        let mean = within.iter().sum::<f64>() / within.len().max(1) as f64;
        let (dead, share) = (
            p["dead"].as_f64().unwrap_or(0.0),
            p["share"].as_f64().unwrap_or(1.0),
        );
        println!(
            "read\tflypast\t{}\t{}\tdead {dead:.1}\tshare {share:.2}\tat {NEAR}: {:.2}\tfrom 7 to 18: {mean:.2}",
            p["gun"], p["ammo"], hit[0]
        );
        if (dead > NEAR) != (hit[0] < 0.05)
            || (share < 1.0) != (mean < 0.9)
            || (share - mean).abs() > 0.2
        {
            wrong.push(format!(
                "{} {}: dead {dead:.1} share {share:.2}, hits {hit:?}",
                p["gun"], p["ammo"]
            ));
        }
    }
    check!(
        case,
        wrong.is_empty(),
        "what is said of a gun's rounds is what the game does: {wrong:?}"
    );
    // One of each held, a biter beside it: the gun that hits it is in hand, and is the gun for the bulk.
    let held = modj(
        server,
        &format!(
            "local threat,arms,gp=mod('knowledge.threat'),mod('knowledge.arms'),mod('core.gun_proto') local r=storage.engineers[0] local e={E} local s=e.surface mod('jobs').cancel(r) e.clear_items_inside() e.teleport({{0,0}}) \
             local past,near for look=1,2 do for _,g in ipairs(arms.hand_guns()) do local ap=gp.attack(prototypes.item[g]) for _,a in ipairs(arms.ammo_list()) do if arms.categories(ap)[a.category] and threat.blast(a.name)==0 and a.name~='near-round' and a.name~='far-round' and g~='long-smg' then \
             local st=threat.shot_stats(e.force,ap,a.name) local v=threat.per_shot(threat.ammo(a.name),{{}},st.mult)*st.rate if look==1 and st.dead and (not past or v>past[3]) then past={{g,a.name,v}} end \
             if look==2 and not st.dead and g~=past[1] and st.rate>=1 and st.range<=20 and v>0 and (not near or v<near[3]) then near={{g,a.name,v}} end end end end end \
             for i,x in ipairs({{past,near}}) do e.get_inventory(defines.inventory.character_guns)[i].set_stack{{name=x[1]}} e.get_inventory(defines.inventory.character_ammo)[i].set_stack{{name=x[2],count=prototypes.item[x[2]].stack_size}} e.insert{{name=x[2],count=200}} end \
             e.selected_gun_index=1 local b=s.create_entity{{name='medium-biter',position={{2,0}},force='enemy'}} storage.beside=b r.engage=nil \
             local general for _,x in ipairs(mod('combat.kit_roles').slot_roles(e)) do if x.role=='general' then general=x.gun end end rcon.print(helpers.table_to_json{{past=past,near=near,general=general}})"
        ),
    )
    .await?;
    wait_ticks(server, 120).await?;
    let after = modj(
        server,
        &format!("local e={E} local b=storage.beside rcon.print(helpers.table_to_json{{slot=e.selected_gun_index,hurt=not b.valid or b.health<b.max_health,health=e.health,dead=not b.valid}})"),
    )
    .await?;
    println!("flypast, one of each held: {held}, two seconds later {after}");
    // (Once the biter is dead the hand goes back to the long gun: only the near one can have hurt it.)
    check!(
        case,
        after["hurt"] == true && (after["slot"] == 2 || after["dead"] == true),
        "the gun that hits what is beside it is the one used: {held}, {after}"
    );
    // The gun that fires both may well be the one for the bulk: then it is armed with the rounds that hit what is near.
    let armed = modj(
        server,
        &format!(
            "local threat,gp=mod('knowledge.threat'),mod('core.gun_proto') local r=storage.engineers[0] local e={E} mod('defense').arm(r,{{quiet=true}}) \
             local out={{}} for _,x in ipairs(mod('combat.kit_roles').slot_roles(e)) do if x.role=='general' then out={{gun=x.gun,ammo=x.ammo,past=x.ammo and threat.shot_stats(e.force,gp.attack(prototypes.item[x.gun]),x.ammo).dead~=nil}} end end rcon.print(helpers.table_to_json(out))"
        ),
    )
    .await?;
    println!("flypast, armed: {armed}");
    check!(
        case,
        armed["ammo"].is_string() && armed["past"] == false,
        "the gun for the bulk is armed with rounds that hit what is near: {armed}"
    );
    // Rounds that hit what is near count for that only when they hurt what comes there: a submachine gun with them and with rounds
    // that fly past in the pack, against medium biters, then with behemoths among them; and as the gun beside one that reaches less
    // far, which fires from afar whoever comes.
    let near = modj(
        server,
        &format!(
            "local threat,arms,gp,gear=mod('knowledge.threat'),mod('knowledge.arms'),mod('core.gun_proto'),mod('combat.gear') local e={E} e.clear_items_inside() \
             e.force.set_ammo_damage_modifier('bullet',0) e.force.set_gun_speed_modifier('bullet',0) \
             for _,n in ipairs({{'near-round','far-round'}}) do e.insert{{name=n,count=100}} end \
             local function count(n) return e.get_item_count(n) end \
             local medium={{threat.entry(prototypes.entity['medium-biter'],10)}} \
             local mixed={{threat.entry(prototypes.entity['behemoth-biter'],10),threat.entry(prototypes.entity['medium-biter'],4)}} \
             local function ammo(foes,role) local plan=gear.roles(e,count,foes) local by_hand=gear.load(e,'submachine-gun',{{holder=e.get_main_inventory(),cats=arms.categories(gp.attack(prototypes.item['submachine-gun'])),hand=true,enemies=foes,plan=function() return plan end,e=e,at=e.position}}) return (plan[role] and plan[role].ammo or '-')..' '..tostring(by_hand) end \
             e.insert{{name='submachine-gun',count=1}} local out={{medium=ammo(medium,'general'),mixed=ammo(mixed,'general')}} \
             e.insert{{name='long-smg',count=1}} \
             local r=gear.roles(e,count,medium) local other='-' for _,k in ipairs(gear.ROLE_KEYS) do if r[k] and r[k].name=='long-smg' then other=k end end \
             out.role=other out.general=r.general.name local plan=r local by_hand=gear.load(e,'long-smg',{{holder=e.get_main_inventory(),cats=arms.categories(gp.attack(prototypes.item['long-smg'])),hand=true,enemies=medium,plan=function() return plan end,e=e,at=e.position}}) \
             out.beside=(r[other] and r[other].ammo or '-')..' '..tostring(by_hand) \
             e.remove_item{{name='long-smg',count=1}} e.insert{{name='combat-shotgun',count=1}} e.insert{{name='piercing-shotgun-shell',count=200}} \
             local s=gear.roles(e,count,medium) out.shot=s.general.name out.behind='-' for _,k in ipairs(gear.ROLE_KEYS) do if s[k] and s[k].name=='submachine-gun' then out.behind=k..' '..s[k].ammo end end \
             out.behind_hand=tostring(gear.load(e,'submachine-gun',{{holder=e.get_main_inventory(),cats=arms.categories(gp.attack(prototypes.item['submachine-gun'])),hand=true,enemies=medium,plan=function() return s end,e=e,at=e.position}})) rcon.print(helpers.table_to_json(out))"
        ),
    )
    .await?;
    println!("flypast, what hurts near: {near}");
    let (close, far) = ("near-round near-round", "far-round far-round");
    check!(
        case,
        near["medium"] == close && near["mixed"] == far,
        "the near rounds are taken for what comes near only while they hurt it: {near}"
    );
    check!(
        case,
        near["general"] == "submachine-gun" && near["beside"] == far,
        "the gun that fires from afar takes what does most: {near}"
    );
    check!(
        case,
        near["shot"] == "combat-shotgun"
            && near["behind"]
                .as_str()
                .is_some_and(|b| b.ends_with(" far-round"))
            && near["behind_hand"] == "far-round",
        "beside a shotgun the submachine gun is the gun that reaches farther, with what does most: {near}"
    );
    Ok(())
}
