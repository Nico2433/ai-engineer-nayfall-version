//! Scenes of the siege's mends: burning ground before a leap, wide groups, room for the support turrets, a support that has
//! nothing left to reach, a round's own cooldown, a turret too short to come in for, and which way round. Part of
//! `CASE=siegeleap`.

use super::*;

const FLAT: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.job=nil r.defense={kit_on=false} e.teleport({0,0}) \
    s.request_to_generate_chunks({100,0},8) s.force_generate_chunk_requests() \
    for _,v in pairs(s.find_entities_filtered{area={{-60,-200},{340,200}}}) do if v~=e then v.destroy() end end \
    local tiles={} for x=-60,340 do for y=-200,200 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) ";

async fn answer(server: &Server, lua: &str) -> R<Value> {
    let got = modl(server, &format!("{FLAT}{lua}")).await?;
    serde_json::from_str(got.trim()).map_err(|e| format!("{e}: {got}"))
}

/// Acid lies over the ground a leap would cross, once the first stand is up: straight ahead only (`side`), every way ahead
/// (`none`), or every way and more spat on it all the time (`fed`). It goes by a side, or waits for the pools to die, and isn't
/// hurt (up to the turrets' recovery: that walk back isn't the leap's); with pools that never die it moves the old way after twice a pool's life, and doesn't stand there for good.
pub(super) async fn over_acid(server: &Server, mode: &str) -> R<()> {
    let case = "defense/siegeleap";
    let mut feed = kitnext::world(server).await?;
    siege_guns::gear(server, 200, 0).await?;
    answer(server, "e.get_inventory(defines.inventory.character_guns)[1].clear() \
        e.insert{name='gun-turret',count=13} e.insert{name='piercing-rounds-magazine',count=600} \
        for _,n in ipairs({{250,5},{250,-5},{258,0}}) do s.create_entity{name='biter-spawner',position=n,force='enemy'} end \
        s.create_entity{name='big-worm-turret',position={246,0},force='enemy'} rcon.print('{}')").await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "clear", json!({"x": 260, "y": 0})).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    modl(server, &format!("storage.acid={{low=1e9,max=0}} script.on_nth_tick(1,function() local r=storage.engineers[0] local e=r.entity local a=storage.acid \
        if not (e and e.valid) then return end a.max=math.max(a.max,e.health) local j=r.job a.over=a.over or (j and j.stage=='recover') if not a.over then a.low=math.min(a.low,e.health) end \
        if not (j and j.kind=='clear' and j.siege and j.siege.stands) then return end \
        local s=e.surface local function pools() local f=j.first local h=math.atan2(f.y-e.position.y,f.x-e.position.x) \
          local function pool(far,turn) s.create_entity{{name='acid-splash-fire-worm-big',position={{e.position.x+far*math.cos(h+turn),e.position.y+far*math.sin(h+turn)}},force='enemy'}} end \
          if '{mode}'=='side' then for d=8,18,2 do pool(d,0) end else for t=-80,80,8 do pool(9,math.rad(t)) pool(11,math.rad(t+4)) end end end \
        if not a.at then if j.stage~='siege_fire' then return end a.at=game.tick a.moves=j.siege.moves a.stand={{x=j.stand.x,y=j.stand.y}} pools() \
        elseif '{mode}'=='fed' and not a.went and (game.tick-a.at)%480==0 then pools() end \
        if not a.went and (j.siege.moves>a.moves or mod('util').distance(j.stand,a.stand)>4) then a.went=game.tick-a.at a.moved=j.siege.moves>a.moves end end) rcon.print(1)")).await?;
    let look = "local a=storage.acid rcon.print(helpers.table_to_json{low=a.low,max=a.max,went=a.went,moved=a.moved or false,up=a.at~=nil})";
    let mut got = json!(null);
    let begin = std::time::Instant::now();
    while begin.elapsed().as_secs() < 150 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, look).await?.trim()).map_err(|e| e.to_string())?;
        if feed.count("job_done") > done
            || feed.count("job_failed") > failed
            || (mode == "fed" && got["went"].as_u64().is_some())
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    modl(
        server,
        "script.on_nth_tick(1,nil) game.speed=1 rcon.print(1)",
    )
    .await?;
    println!("{case}: acid {mode} {got}");
    let went = got["went"].as_u64();
    let unhurt = got["low"] == got["max"];
    check!(
        case,
        got["up"] == true && went.is_some(),
        "it goes on ({mode}): {got}"
    );
    match mode {
        "side" => check!(
            case,
            unhurt && went < Some(1500) && feed.count("job_done") > done,
            "it goes by a side, unhurt: {got}"
        ),
        "none" => check!(
            case,
            unhurt && went > Some(1200) && feed.count("job_done") > done,
            "with no way by, it waits the pools out and leaps unhurt: {got}"
        ),
        _ => check!(
            case,
            went > Some(3000) && went < Some(6000) && got["moved"] == true,
            "fed for ever, it moves the old way after two lives of a pool: {got}"
        ),
    }
    Ok(())
}

/// Two nests 30 tiles apart and another of another group on the straight way: it still goes by leaps, its first stand as far
/// from every nest as the gun has it.
pub(super) async fn wide_group(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    let v = answer(server, "local S,D=mod('clear_siege_spot'),mod('util').distance \
        local function put(name,x,y) return s.create_entity{name=name,position={x,y},force='enemy'} end \
        local group={put('medium-worm-turret',100,-15),put('medium-worm-turret',100,15)} local all={group[1],group[2],put('biter-spawner',45,0)} \
        local c=mod('compat.loader') local kept=c.keep_out c.keep_out=function() return 50,{'turret','unit-spawner'} end \
        local off=S.positions(e,{group[1]},{proto='gun-turret',range=70,leap=true,hold=67}) c.keep_out=kept \
        local p=S.positions(e,group,{proto='gun-turret',range=70,leap=true,hold=67}) local near=1e9 for _,n in ipairs(all) do near=math.min(near,D(n.position,p.stand)) end \
        rcon.print(helpers.table_to_json{leaps=p.leaps==true,near=near,kept=off.leaps==true})").await?;
    println!("{case}: wide {v}");
    check!(
        case,
        v["leaps"] == true && v["near"].as_f64() >= Some(62.0),
        "a wide group is taken by leaps, from the gun's distance: {v}"
    );
    check!(
        case,
        v["kept"] == false,
        "no leaps where a mod takes away turrets within 50 of a nest: there is no nearer stand to leap to: {v}"
    );
    Ok(())
}

/// Twelve support turrets held and the nest the stand was measured by 15 tiles behind the nearest: they are laid all the
/// same, as the plan counted them.
pub(super) async fn room_for_support(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    let v = answer(server, "local S=mod('clear_siege_spot') \
        local function put(x,y) return s.create_entity{name='biter-spawner',position={x,y},force='enemy'} end \
        local group={put(100,0),put(118,0)} local n=0 \
        for i=1,12 do local p=S.support_spot(e,{proto='dart-turret',ammo='dart'},group,{x=118,y=0},{x=53,y=0},i,true) \
          if p and s.create_entity{name='dart-turret',position=p,force=e.force} then n=n+1 end end rcon.print(helpers.table_to_json{laid=n})").await?;
    println!("{case}: room {v}");
    check!(
        case,
        v["laid"].as_u64() >= Some(11),
        "they go up, measured from the nest the stand is: {v}"
    );
    Ok(())
}

/// The support brought the stand in, and once what it reaches has fallen the gun still has the rest in reach: it goes on to
/// where the support reaches them too, instead of firing alone. (The far ones are tough: the gun has a target all the while.)
pub(super) async fn support_idle(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let mut feed = kitnext::world(server).await?;
    answer(server, "e.clear_items_inside() e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() \
        for _,i in ipairs({{'rocket-launcher',1},{'rocket',600},{'gun-turret',12},{'piercing-rounds-magazine',400},{'dart-turret',5},{'dart',200}}) do e.insert{name=i[1],count=i[2]} end \
        for _,p in ipairs({{100,0},{100,-6},{100,6},{111,0},{111,6},{111,-6}}) do s.create_entity{name=p[1]<105 and 'biter-spawner' or 'tough-nest',position=p,force='enemy'}.disabled_by_script=true end rcon.print('{}')").await?;
    let done = feed.count("job_done");
    feed.poll().await?;
    tool(&feed, "clear", json!({"x": 110, "y": 0})).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    let look = "local j=storage.engineers[0].job storage.idle=storage.idle or {stands=0} local o=storage.idle \
        if j and j.siege and j.siege.stands and #j.siege.stands>o.stands then o.stands=#j.siege.stands o.left=0 for _,t in ipairs(j.group) do if t.valid then o.left=o.left+1 end end end \
        if j and j.plan then o.hold=j.plan.hold o.support=j.plan.support and j.plan.support.n o.note=j.plan.support_note o.first=o.first or (j.stand and j.stand.x) end rcon.print(helpers.table_to_json(o))";
    let mut got = json!(null);
    let begin = std::time::Instant::now();
    while begin.elapsed().as_secs() < 120 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, look).await?.trim()).map_err(|e| e.to_string())?;
        if feed.count("job_done") > done || got["stands"].as_u64() >= Some(2) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    println!("{case}: support idle {got}");
    server.lua("game.speed=1 rcon.print(1)").await?;
    check!(
        case,
        got["stands"].as_u64() >= Some(2) && got["left"].as_u64() > Some(0),
        "with its support reaching nothing more it goes on, the gun's targets or not: {got}"
    );
    Ok(())
}

/// A round with a cooldown of its own (a modpack's, a third of the turret's): the plan's rate has it.
pub(super) async fn round_cooldown(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    let v = answer(server, "local ap=mod('gun_proto').attack(prototypes.item['rocket-launcher']) \
        rcon.print(helpers.table_to_json{rate=mod('threat').shot_stats(e.force,ap,'rocket').rate,plain=60/ap.cooldown*(1+e.force.get_gun_speed_modifier('rocket'))})").await?;
    println!("{case}: cooldown {v}");
    let (rate, plain) = (
        v["rate"].as_f64().unwrap_or(0.0),
        v["plain"].as_f64().unwrap_or(0.0),
    );
    check!(
        case,
        (rate / plain - 2.0).abs() < 0.01,
        "a round at half the cooldown fires twice as fast: {v}"
    );
    Ok(())
}

pub(super) fn quick_round_fixture() -> (String, Vec<(String, String)>) {
    let info = r#"{"name": "quick-round-fixture", "version": "1.0.0", "title": "Quick round", "author": "test", "factorio_version": "2.1", "dependencies": ["base"]}"#;
    (
        "quick-round-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            (
                "data.lua".to_string(),
                "data.raw.ammo['rocket'].ammo_type.cooldown_modifier = 0.5".to_string(),
            ),
        ],
    )
}

/// The only other turret reaches 22 tiles: the stand isn't brought in to it, inside the nests' notice.
pub(super) async fn short_support(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    let v = answer(server, "e.clear_items_inside() e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() \
        for _,i in ipairs({{'rocket-launcher',1},{'rocket',600},{'gun-turret',12},{'piercing-rounds-magazine',400},{'dart-turret',5},{'dart',200}}) do e.insert{name=i[1],count=i[2]} end \
        local nest={} for _,p in ipairs({{100,0},{100,-6},{100,6},{103,0},{103,-6},{103,6}}) do nest[#nest+1]=s.create_entity{name='biter-spawner',position=p,force='enemy'} end \
        local plan=mod('clear_estimate').choose(r,{},nest) \
        rcon.print(helpers.table_to_json{hold=plan and plan.hold,support=plan and plan.support and plan.support.item or 'none',note=plan and plan.support_note,depth=plan and plan.depth})").await?;
    println!("{case}: short support {v}");
    check!(
        case,
        v["hold"] == 67 && v["support"] == "none",
        "the stand is the gun's: {v}"
    );
    Ok(())
}

/// One strong support turret held that can't hit what stands next to it, and twelve plain ones: the plain ones hold the front, and
/// having only one of the other doesn't refuse the siege.
pub(super) async fn front_holds(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    let v = answer(server, "e.clear_items_inside() e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() \
        for _,i in ipairs({{'rocket-launcher',1},{'rocket',600},{'gun-turret',12},{'piercing-rounds-magazine',400},{'dart-turret',1},{'dart',20}}) do e.insert{name=i[1],count=i[2]} end \
        local nest={} for _,p in ipairs({{100,0},{100,-6},{100,6}}) do nest[#nest+1]=s.create_entity{name='biter-spawner',position=p,force='enemy'} end \
        local plan,why=mod('clear_estimate').choose(r,{},nest) \
        rcon.print(helpers.table_to_json{method=plan and plan.method or 'none',front=plan and plan.turret,support=plan and plan.support and plan.support.item,why=why})").await?;
    println!("{case}: front {v}");
    check!(
        case,
        v["method"] == "siege" && v["front"] == "gun-turret" && v["support"] == "dart-turret",
        "the plain turrets hold the front, the other helps: {v}"
    );
    Ok(())
}

/// One tree in the way of every near stand, and a clear line only from the far side of the nest: the walk round costs far
/// more than the rounds the tree takes.
pub(super) async fn one_tree(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    siege_guns::gear(server, 200, 0).await?;
    let v = answer(server, "local n=s.create_entity{name='biter-spawner',position={100,0},force='enemy'} n.disabled_by_script=true \
        for i=0,719 do local a=math.rad(i/2) if math.abs(i/2-0)>20 and math.abs(i/2-360)>20 then s.create_entity{name='tree-01',position={100+50*math.cos(a),50*math.sin(a)}} end end \
        local p=mod('clear_siege_spot').positions(e,{n},{proto='gun-turret',range=70,leap=true,ammo='rocket',gun='rocket-launcher',rate=1,shots=4,rounds_spare=1000}) \
        rcon.print(helpers.table_to_json{walk=mod('util').distance(p.stand,e.position),blocked=p.blocked,stand=p.stand})").await?;
    println!("{case}: one tree {v}");
    check!(
        case,
        v["walk"].as_f64() < Some(100.0),
        "it shoots its way through from the near side: {v}"
    );
    Ok(())
}

pub(super) fn tough_nest_fixture() -> (String, Vec<(String, String)>) {
    let info = r#"{"name": "tough-nest-fixture", "version": "1.0.0", "title": "Tough nest", "author": "test", "factorio_version": "2.1", "dependencies": ["base"]}"#;
    let data = "local n = table.deepcopy(data.raw['unit-spawner']['biter-spawner']) n.name, n.max_health, n.autoplace = 'tough-nest', 4000, nil data:extend{n}";
    (
        "tough-nest-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// Two nests with big biters about and only rounds that don't hurt one: the first answer and its estimate say it may die, by
/// what and with which rounds. With small ones about, which they do hurt, nothing of the sort. It refuses nothing.
pub(super) async fn may_die(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let mut feed = kitnext::world(server).await?;
    for (biter, warned) in [("big-biter", true), ("small-biter", false)] {
        // (No damage research: with all of it a yellow magazine hurts a big biter too.)
        answer(server, &format!("e.force.set_ammo_damage_modifier('bullet',0) e.force.set_turret_attack_modifier('gun-turret',0) e.clear_items_inside() e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() \
            for _,i in ipairs({{{{'rocket-launcher',1}},{{'rocket',200}},{{'gun-turret',10}},{{'firearm-magazine',200}}}}) do e.insert{{name=i[1],count=i[2]}} end \
            for _,p in ipairs({{{{100,0}},{{108,6}}}}) do s.create_entity{{name='biter-spawner',position=p,force='enemy'}}.disabled_by_script=true end \
            for i=1,3 do s.create_entity{{name='{biter}',position={{96,i*3}},force='enemy'}}.disabled_by_script=true end rcon.print('{{}}')")).await?;
        feed.poll().await?;
        let started = tool(&feed, "clear", json!({"x": 104, "y": 3})).await?;
        let first = &started["first"];
        println!("{case}: may die {biter} {first}");
        let says = |v: &Value| {
            v.as_str()
                .is_some_and(|w| w.contains(biter) && w.contains("firearm-magazine"))
        };
        if warned {
            check!(
                case,
                says(&first["warning"]) && says(&first["estimate"]["warning"]),
                "it may die, said in the answer and the estimate: {started}"
            );
            check!(
                case,
                started["set_off"]
                    .as_str()
                    .is_some_and(|s| s.contains("may die")),
                "and to its owner as it sets off: {started}"
            );
        } else {
            check!(
                case,
                !first.is_null()
                    && first["warning"].is_null()
                    && first["estimate"]["warning"].is_null(),
                "rounds that hurt what is there: nothing said: {started}"
            );
        }
    }
    Ok(())
}
