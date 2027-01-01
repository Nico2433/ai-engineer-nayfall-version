//! Where a siege of a `clear` stands and what it lays there. `CASE=clearwormfirst,clearearly,clearwalls,clearguns`.

use super::*;

/// The cases of this file that were asked for, on one world each.
pub(super) async fn cases(session: &Session, options: impl Fn() -> StartOptions) -> R<()> {
    if wanted("clearwormfirst") {
        session.server(options(), worm_first).await?;
    }
    if wanted("clearguns") {
        session.server(options(), their_guns).await?;
    }
    if wanted("clearearly") {
        session.server(options(), early).await?;
    }
    if wanted("clearwalls") {
        let mut o = options();
        o.fixture_mods = vec![strong_wall_mod()];
        session.server(o, walls).await?;
    }
    Ok(())
}

/// The order's end, whichever it is.
async fn ended(server: &Server, feed: &mut Feed, done: usize, failed: usize) -> R<String> {
    server.lua("game.speed=4 rcon.print(1)").await?;
    feed.until(server, "the clear ends", 240.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    Ok(feed
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == json!("job_done") || e["kind"] == json!("job_failed"))
        .map(|e| e["data"].to_string())
        .unwrap_or_default())
}

/// A nest whose only ground to stand on is in the reach of another group's worm, both in one order: the worm's group is taken
/// first, and both fall.
async fn worm_first(server: &Server) -> R<()> {
    let case = "defense/clearwormfirst";
    let mut feed = kitnext::world(server).await?;
    gear(server, 200, 100).await?;
    // Water all round the nest from 16 to 48 tiles out, but toward the worm the engineer on the dry ground inside the ring.
    modl(server, "local e=storage.engineers[0].entity local s=e.surface s.request_to_generate_chunks({80,0},4) s.force_generate_chunk_requests() \
        local t={} for x=30,130 do for y=-50,50 do local dx,dy=x-80,y local d=math.sqrt(dx*dx+dy*dy) \
        if d>=20 and d<=48 and not (dy>0 and math.abs(dx)<dy*0.8) then t[#t+1]={name='water',position={x,y}} end end end s.set_tiles(t) \
        s.create_entity{name='biter-spawner',position={80,0},force='enemy'}.disabled_by_script=true \
        s.create_entity{name='medium-worm-turret',position={80,45},force='enemy'} \
        game.forces.enemy.set_evolution_factor(0.7,s) \
        for _,p in ipairs({{72,0},{76,0},{84,0},{88,0}}) do s.create_entity{name='biter-spawner',position=p,force='enemy'}.disabled_by_script=true end \
        e.insert{name='gun-turret',count=30} e.insert{name='piercing-rounds-magazine',count=1200} rcon.print(1)").await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 22, "radius": 40})).await?;
    println!("{case}: {started}");
    let how = started["first"]["method"].clone();
    // (The water is there to leave the nest no way but past the worm: dried as the worm's group is taken up, at a crawl, so no
    // walk is judged in between.)
    server.lua("game.speed=0.1 rcon.print(1)").await?;
    let turned = until(server, "the worm's group is taken", 60.0, "local j=storage.engineers[0].job if not (j and j.group and j.group[1] and j.group[1].valid and j.group[1].type=='turret') then rcon.print(tostring(j==nil)) return end \
        local s=game.surfaces[1] local t={} for _,p in pairs(s.find_tiles_filtered{area={{30,-50},{131,51}},name='water'}) do t[#t+1]={name='grass-1',position=p.position} end s.set_tiles(t) rcon.print('true')").await;
    check!(
        case,
        turned.is_ok(),
        "the clear goes on or ends: {turned:?}"
    );
    let end = ended(server, &mut feed, done, failed).await?;
    println!("{case}: {end}");
    for l in server.log().lines().filter(|l| l.contains("PS ")) {
        println!("defense/clear {l}");
    }
    let left = say(server, "rcon.print(game.surfaces[1].count_entities_filtered{force='enemy',type={'unit-spawner','turret'}})").await?;
    check!(
        case,
        how == json!("siege") && left == "0",
        "a siege, and all fall: {how}, {left} left: {end}"
    );
    Ok(())
}

/// A cluster of nests, too much for an assault, at each of `at`; the engineer with rockets, turrets and `pack`.
async fn clusters(server: &Server, at: &str, pack: &str) -> R<()> {
    gear(server, 200, 100).await?;
    modl(server, &format!("local e=storage.engineers[0].entity local s=e.surface game.forces.enemy.set_evolution_factor(0.7,s) \
        s.request_to_generate_chunks({{80,60}},6) s.force_generate_chunk_requests() \
        for _,c in ipairs({at}) do for _,x in ipairs({{-8,-4,0,4,8}}) do s.create_entity{{name='biter-spawner',position={{c[1]+x,c[2]}},force='enemy'}}.disabled_by_script=true end end \
        for _,i in ipairs({{{{'gun-turret',30}},{{'piercing-rounds-magazine',1200}},{pack}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)")).await?;
    Ok(())
}

const AT_STAND: &str = "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.stage=='siege_fire' and #j.siege.stands==1 ";

/// A stand laid short, whose nest falls from there: the next nest's stand has its walls.
async fn early(server: &Server) -> R<()> {
    let case = "defense/clearearly";
    let feed = kitnext::world(server).await?;
    clusters(server, "{{80,0},{80,120}}", "{'stone-wall',40}").await?;
    tool(&feed, "clear", json!({"x": 80, "y": 60, "radius": 80})).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    until(server, "the first stand", 120.0, &format!("{AT_STAND}))")).await?;
    // (As one laid short of its stand by biters on the way leaves it; the nest then falls from there.)
    let first = say(
        server,
        "local j=storage.engineers[0].job j.siege.early=true local n=j.siege.walls or 0 \
        for _,t in ipairs(j.group) do if t.valid then t.destroy() end end rcon.print(n)",
    )
    .await?;
    check!(
        case,
        first != "0",
        "scene: walls at the first stand: {first}"
    );
    until(
        server,
        "the second stand",
        120.0,
        &format!("{AT_STAND}and j.group[1].valid and j.group[1].position.y>60))"),
    )
    .await?;
    let both = say(
        server,
        "rcon.print(storage.engineers[0].job.siege.walls or 0)",
    )
    .await?;
    check!(
        case,
        both.parse::<i32>().unwrap_or(0) > first.parse::<i32>().unwrap_or(0),
        "the second stand has walls: {first} after the first, {both} after the second"
    );
    Ok(())
}

/// A mod with a stronger wall than the stone one.
fn strong_wall_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"strong-wall-fixture","version":"0.0.1","title":"strong wall fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local w = table.deepcopy(data.raw.wall["stone-wall"])
w.name, w.max_health, w.minable.result = "fixture-wall", 2000, "fixture-wall"
local i = table.deepcopy(data.raw.item["stone-wall"])
i.name, i.place_result = "fixture-wall", "fixture-wall"
data:extend{w, i}
"#;
    (
        "strong-wall-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// With stronger walls than stone ones in the pack, those go before the turrets, and the report names them.
async fn walls(server: &Server) -> R<()> {
    let case = "defense/clearwalls";
    let mut feed = kitnext::world(server).await?;
    clusters(server, "{{80,0}}", "{'stone-wall',20},{'fixture-wall',20}").await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    until(server, "the first stand", 120.0, &format!("{AT_STAND}))")).await?;
    let stand = say(server, "local s=game.surfaces[1] rcon.print(s.count_entities_filtered{name='fixture-wall'}..' '..s.count_entities_filtered{name='stone-wall'})").await?;
    let end = ended(server, &mut feed, done, failed).await?;
    println!("{case}: {stand} stand (strong, stone): {end}");
    check!(
        case,
        stand != "0 0" && stand.ends_with(" 0") && end.contains("fixture-wall"),
        "the strong walls stand, and are named: {stand}; {end}"
    );
    Ok(())
}

/// Another force's guns reach every side of a nest, where a siege would stand and where turrets would: it is left alone, and the
/// answer names the gun. With one side free of them it is taken.
async fn their_guns(server: &Server) -> R<()> {
    let case = "defense/clearguns";
    let feed = kitnext::world(server).await?;
    clusters(server, "{{80,0}}", "{'stone-wall',40}").await?;
    modl(server, "local s=game.surfaces[1] if not game.forces.rival then game.create_force('rival') end \
        for i=0,11 do local a=math.rad(i*30) local t=s.create_entity{name='gun-turret',position={80+28*math.cos(a),28*math.sin(a)},force='rival'} t.insert{name='firearm-magazine',count=20} end rcon.print(1)").await?;
    let order = json!({"x": 80, "y": 0, "radius": 20});
    let no = match tool(&feed, "clear", order.clone()).await {
        Ok(started) => format!("started: {started}"),
        Err(why) => why.to_string(),
    };
    println!("{case}: {no}");
    check!(
        case,
        no.contains("gun-turret of force rival") && no.contains("leave the nest alone"),
        "refused, and the gun named: {no}"
    );
    modl(server, "local r=storage.engineers[0] assert(not r.job,'a job all the same') \
        for _,t in pairs(r.entity.surface.find_entities_filtered{force='rival'}) do if t.position.x<80 then t.destroy() end end rcon.print(1)").await?;
    let yes = tool(&feed, "clear", order).await?;
    println!("{case}: {yes}");
    check!(
        case,
        yes["first"]["method"] == json!("siege"),
        "a side is free of them, so it is besieged: {yes}"
    );
    Ok(())
}
