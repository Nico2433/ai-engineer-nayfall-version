//! A clear with turrets standing that ends any other way than by its own finish: they are fetched, or how many stay and where is
//! said. `CASE=clearlake,clearcut,clearbug,clearaway,cleartank,clearlate`.

use super::*;

/// The cases of this file that were asked for, on one world each.
pub(super) async fn cases(session: &Session, options: impl Fn() -> StartOptions) -> R<()> {
    if wanted("clearlake") {
        session.server(options(), lake).await?;
    }
    if wanted("clearcut") {
        session.server(options(), cut).await?;
    }
    if wanted("clearbug") {
        session.server(options(), bug).await?;
    }
    if wanted("clearaway") {
        session.server(options(), away).await?;
    }
    if wanted("cleartank") {
        session.server(options(), tank).await?;
    }
    if wanted("clearlate") {
        session.server(options(), late).await?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Way {
    /// Badly hurt at an assault's turrets, a lake where it would fall back to.
    Lake,
    /// The clear over, water between it and its turrets.
    Cut,
    /// A bug of ours in a stage.
    Bug,
}

/// An assault with its turrets down, silent and unhurt; how many.
async fn assault(server: &Server, feed: &Feed) -> R<String> {
    gear(server, 1, 100).await?;
    modl(server, "local e=storage.engineers[0].entity e.get_inventory(defines.inventory.character_guns)[2].clear() e.get_inventory(defines.inventory.character_ammo)[2].clear() \
        for _,p in ipairs({{80,0},{80,6},{80,-6},{86,3},{86,-3},{86,9}}) do e.surface.create_entity{name='biter-spawner',position=p,force='enemy'}.disabled_by_script=true end \
        e.insert{name='gun-turret',count=8} e.insert{name='piercing-rounds-magazine',count=200} rcon.print(1)").await?;
    tool(feed, "clear", json!({"x": 80, "y": 0})).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .until("the turrets stand and it waits", 90.0, async || {
            let n = say(server, "local r=storage.engineers[0] local j=r.job local up=0 \
                for _,t in pairs(r.entity.surface.find_entities_filtered{name='gun-turret'}) do t.disabled_by_script=true t.destructible=false up=up+1 end \
                rcon.print(j and j.kind=='clear' and j.stage=='wait' and j.walked_off and up or '')").await?;
            Ok((!n.is_empty() && n != "0").then_some(n))
        })
        .await
}

const STANDING: &str = "rcon.print(game.surfaces[1].count_entities_filtered{name='gun-turret'})";

async fn lake(server: &Server) -> R<()> {
    fail(server, Way::Lake).await
}

async fn cut(server: &Server) -> R<()> {
    fail(server, Way::Cut).await
}

async fn bug(server: &Server) -> R<()> {
    fail(server, Way::Bug).await
}

async fn fail(server: &Server, way: Way) -> R<()> {
    let case = match way {
        Way::Lake => "defense/clearlake",
        Way::Cut => "defense/clearcut",
        Way::Bug => "defense/clearbug",
    };
    let mut feed = kitnext::world(server).await?;
    let up = assault(server, &feed).await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let setup = match way {
        Way::Lake => {
            "local r=storage.engineers[0] local e=r.entity local j=r.job local f,s=j.first,j.safe local dx,dy=s.x-f.x,s.y-f.y local l=math.sqrt(dx*dx+dy*dy) \
            local c={x=f.x+dx/l*70,y=f.y+dy/l*70} local t={} for x=-20,20 do for y=-20,20 do t[#t+1]={name='water',position={c.x+x,c.y+y}} end end e.surface.set_tiles(t) \
            e.health=e.max_health*0.3 rcon.print(1)"
        }
        Way::Cut => {
            "settings.global['ai-engineer-teleport-when-stuck']={value=false} local r=storage.engineers[0] local e=r.entity local j=r.job local t=j.turrets[1].position local tiles={} \
            for x=-22,22 do for y=-22,22 do local d=math.sqrt(x*x+y*y) if d>=14 and d<=20 then tiles[#tiles+1]={name='water',position={math.floor(t.x)+x,math.floor(t.y)+y}} end end end \
            e.teleport({t.x-40,t.y}) e.surface.set_tiles(tiles) j.over,j.over_why,j.stage,j.current=true,'falling back: a test','recover',nil j.stand={x=t.x+2,y=t.y} j.after_recover='done' rcon.print(1)"
        }
        Way::Bug => "storage.engineers[0].job.plan.range=nil rcon.print(1)",
    };
    server.expect_fault("clear raised an unexpected error");
    modl(server, setup).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    feed.until(server, "the clear ends", 240.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let end = feed
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == json!("job_done") || e["kind"] == json!("job_failed"))
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    let left = say(server, STANDING).await?;
    println!("{case}: {up} stood, {left} stand at the end: {end}");
    let told = end.contains(&format!("{left} of my turrets"));
    match way {
        // (Nothing cuts it off from them: they are fetched.)
        Way::Lake | Way::Bug => check!(
            case,
            left == "0",
            "its turrets are fetched: {left} stand: {end}"
        ),
        Way::Cut => check!(
            case,
            left == up && told,
            "the report says the {up} that stay: {end}"
        ),
    }
    if matches!(way, Way::Bug) {
        check!(
            case,
            server.log().contains("clear raised an unexpected error"),
            "the bug is still logged"
        );
    }
    Ok(())
}

/// Taken to another surface with its turrets standing: the end says how many stay.
async fn away(server: &Server) -> R<()> {
    let case = "defense/clearaway";
    let mut feed = kitnext::world(server).await?;
    let up = assault(server, &feed).await?;
    feed.poll().await?;
    let failed = feed.count("job_failed");
    modl(server, "local s=game.create_surface('elsewhere') s.request_to_generate_chunks({0,0},1) s.force_generate_chunk_requests() \
        storage.engineers[0].entity.teleport({0,0},s) rcon.print(1)").await?;
    feed.until(server, "the end is told", 60.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let end = feed.of("job_failed")[failed]["data"]["reason"].to_string();
    println!("{case}: {end}");
    check!(
        case,
        end.contains("elsewhere") && end.contains(&format!("{up} of my turrets")),
        "it says the {up} turrets it leaves: {end}"
    );
    Ok(())
}

/// The tank it takes to a clear gets stuck on its way in: the end says where the tank is.
async fn tank(server: &Server) -> R<()> {
    let case = "defense/cleartank";
    let mut feed = kitnext::world(server).await?;
    gear(server, 1, 100).await?;
    modl(server, "local e=storage.engineers[0].entity local s=e.surface local t=s.create_entity{name='tank',position={6,0},force='player'} \
        t.insert{name='coal',count=40} t.insert{name='cannon-shell',count=60} storage.tank=t \
        s.create_entity{name='biter-spawner',position={120,0},force='enemy'}.disabled_by_script=true rcon.print(1)").await?;
    feed.poll().await?;
    let failed = feed.count("job_failed");
    let done = feed.count("job_done");
    tool(&feed, "clear", json!({"x": 120, "y": 0, "vehicle": "tank"})).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    until(server, "it drives in", 90.0, "local r=storage.engineers[0] local j=r.job rcon.print(tostring(j~=nil and j.stage=='drive' and r.entity.vehicle==storage.tank and storage.tank.position.x>20))").await?;
    modl(server, "local t=storage.tank local p=t.position for x=-9,9 do for y=-9,9 do if math.max(math.abs(x),math.abs(y))>=7 then \
        local w=t.surface.create_entity{name='stone-wall',position={p.x+x,p.y+y},force='player'} if w then w.destructible=false end end end end rcon.print(1)").await?;
    server.lua("game.speed=4 rcon.print(1)").await?;
    feed.until(server, "the clear ends", 240.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let at = say(
        server,
        "local p=mod('util').pos(storage.tank.position) rcon.print(mod('geometry').short_text(p))",
    )
    .await?;
    let end = feed
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == json!("job_done") || e["kind"] == json!("job_failed"))
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    println!("{case}: the tank at {at}: {end}");
    check!(
        case,
        end.contains("tank") && end.contains(&at),
        "it says where the tank is ({at}): {end}"
    );
    Ok(())
}

/// A nest met on the way back to the turrets of a clear that is over starts no fight; a walk for them left half-way by a new
/// group leaves no mark for that group's own.
async fn late(server: &Server) -> R<()> {
    let case = "defense/clearlate";
    let feed = kitnext::world(server).await?;
    let up = assault(server, &feed).await?;
    modl(server, "local e=storage.engineers[0].entity storage.lone=e.surface.create_entity{name='biter-spawner',position={-60,-60},force='enemy'} \
        storage.lone.disabled_by_script=true rcon.print(1)").await?;
    let took = say(
        server,
        "local r=storage.engineers[0] local j=r.job local A=mod('clear_job') \
        j.over,j.over_why,j.stage,j.current=true,'falling back: a test','recover',nil \
        local got=A.adopt(r,j,storage.lone) rcon.print(tostring(got)..' '..j.stage)",
    )
    .await?;
    check_eq!(
        case,
        took.as_str(),
        "false recover",
        "over, with {up} turrets standing: no new fight"
    );
    let mark = say(server, "local r=storage.engineers[0] local j=r.job j.over,j.over_why=nil,nil j.adopted=nil \
        j.stage,j.after_recover='recover','siege_prepare' local got=mod('clear_job').adopt(r,j,storage.lone) \
        mod('clear_walk').stages.pick(r,j) rcon.print(tostring(got)..' '..tostring(j.after_recover))").await?;
    check_eq!(
        case,
        mark.as_str(),
        "true nil",
        "the old walk's next stage goes with it"
    );
    Ok(())
}
