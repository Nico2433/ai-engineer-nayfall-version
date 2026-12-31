//! Way 4: the walker judges every walk, along its path (`CASE=waytake,wayinsert,waylake,wayagain`).
use super::*;
use serde_json::json;

const ME: &str = "local r for _,id in ipairs(mod('util').engineer_order()) do r=r or storage.engineers[id] end local e=r.entity local s=e.surface ";

/// The engineer at (0, 0), real time, and an enemy from the start far off: who is hostile is kept.
async fn set(server: &Server) -> R<Feed> {
    let feed = stage(server, "small-biter", 1, -60, 80).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(feed)
}

/// Where the body is, along the way east.
async fn at_x(server: &Server) -> R<f64> {
    let said = modl(server, "rcon.print(storage.engineers[0].entity.position.x)").await?;
    Ok(said.trim().parse().unwrap_or(f64::NAN))
}

/// Waits for a job to fail and says what was said (empty: none did).
async fn failed(server: &Server, feed: &mut Feed, ticks: u64) -> R<String> {
    for _ in 0..ticks / 30 {
        wait_ticks(server, 30).await?;
        feed.poll().await?;
        if let Some(e) = feed.of("job_failed").last() {
            return Ok(e["data"].to_string());
        }
        // (The mod's own work refused or turned for danger is quiet: the status says it.)
        let status = modl(
            server,
            "rcon.print(tostring((storage.engineers[0].auto or {}).status))",
        )
        .await?;
        if status.contains("left for now") {
            return Ok(status);
        }
    }
    Ok(String::new())
}

/// Biters at the chest after it set out: a take of the mod's own turns back. (An ordered one is judged already, by `set_out`.)
pub(super) async fn take(server: &Server) -> R<()> {
    let case = "defense/waytake";
    let mut feed = set(server).await?;
    chest(server, 80, "{'firearm-magazine',100}").await?;
    modl(server, &format!(
        "{ME}mod('jobs').start(r,'take',{{x=80,y=0,item='firearm-magazine',count=10}}) r.job.auto={{what='taking magazines'}} rcon.print(1)"
    ))
    .await?;
    wait_ticks(server, 45).await?;
    foes(server, "behemoth-biter", 20, 74, 0).await?;
    let said = failed(server, &mut feed, 900).await?;
    let x = at_x(server).await?;
    check!(
        case,
        said.contains("Turned back") && x < 40.0,
        "it turns back from them: {said} (at {x})"
    );
    Ok(())
}

/// An ordered insert with sure death at the machine isn't begun.
pub(super) async fn insert(server: &Server) -> R<()> {
    let case = "defense/wayinsert";
    let mut feed = set(server).await?;
    modl(server, &format!(
        "{ME}s.create_entity{{name='steel-furnace',position={{80,0}},force=e.force}} e.insert{{name='iron-ore',count=10}} rcon.print(1)"
    ))
    .await?;
    foes(server, "behemoth-biter", 20, 74, 4).await?;
    let order = feed
        .game
        .tool(
            "insert",
            json!({"x": 80, "y": 0, "item": "iron-ore", "count": 10}),
        )
        .await?;
    let said = if order.ok {
        failed(server, &mut feed, 600).await?
    } else {
        order.error
    };
    let x = at_x(server).await?;
    check!(
        case,
        said.contains("sure death") && x < 10.0,
        "it isn't begun: {said} (at {x})"
    );
    Ok(())
}

/// Water sends the path where a worm reaches it, far from the straight way: an ordered walk there isn't begun.
pub(super) async fn lake(server: &Server) -> R<()> {
    let case = "defense/waylake";
    let mut feed = set(server).await?;
    modl(server, &format!(
        "{ME}s.request_to_generate_chunks({{32,48}},6) s.force_generate_chunk_requests() local t={{}} \
         for x=-32,96 do for y=-48,112 do t[#t+1]={{name=(x>=28 and x<32 and y<30) and 'water' or 'grass-1',position={{x,y}}}} end end s.set_tiles(t) \
         for _,o in pairs(s.find_entities_filtered{{area={{{{-32,-48}},{{97,113}}}}}}) do if o~=e and o.valid and o.force.name~='enemy' then o.destroy() end end \
         e.force.chart(s,{{{{-32,-48}},{{96,112}}}}) for _,x in ipairs({{22,38}}) do s.create_entity{{name='behemoth-worm-turret',position={{x,64}},force='enemy'}} end \
         mod('core.enemies').settled(s,{{x=30,y=64}}) rcon.print(1)"
    ))
    .await?;
    let order = feed.game.tool("walk_to", json!({"x": 60, "y": 0})).await?;
    let said = if order.ok {
        failed(server, &mut feed, 900).await?
    } else {
        order.error
    };
    let x = at_x(server).await?;
    check!(
        case,
        said.contains("sure death") && x < 10.0,
        "the path is judged, not the straight way: {said} (at {x})"
    );
    Ok(())
}

/// Its own walk turns back from a raid and leaves the spot; the raid gone, it goes there again at once.
pub(super) async fn again(server: &Server) -> R<()> {
    let case = "defense/wayagain";
    let mut feed = set(server).await?;
    modl(server, &format!(
        "{ME}mod('jobs').start(r,'walk',{{x=80,y=0}}) r.job.auto={{what='walking there'}} rcon.print(1)"
    ))
    .await?;
    wait_ticks(server, 45).await?;
    foes(server, "behemoth-biter", 20, 74, 0).await?;
    let said = failed(server, &mut feed, 900).await?;
    const ASK: &str =
        "local ok=pcall(mod('job.jobs_walking').check_spot,r,{x=80,y=0}) rcon.print(tostring(ok))";
    let with = modl(server, &format!("{ME}{ASK}")).await?;
    modl(
        server,
        "for _,u in pairs(storage.foes) do u.destroy() end storage.foes={} rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 60).await?;
    let gone = modl(server, &format!("{ME}{ASK}")).await?;
    check!(
        case,
        said.contains("Turned back") && with.trim() == "false" && gone.trim() == "true",
        "turned, left, and gone to again once they're gone: {said}; with them {with}, gone {gone}"
    );
    Ok(())
}

/// Left for worms: barred while all of them stand, it can take no more and it stands where the no left it; and said in words.
pub(super) async fn armor(server: &Server) -> R<()> {
    let _feed = set(server).await?;
    let said = modl(server, &format!(
        "{ME}local a=s.create_entity{{name='big-worm-turret',position={{60,0}},force='enemy'}} local b=s.create_entity{{name='small-worm-turret',position={{60,30}},force='enemy'}} \
         e.get_inventory(defines.inventory.character_armor).clear() local c,p,out=mod('knowledge.calm'),{{x=60,y=0}},{{}} \
         local function rest() c.rest(r,p,{{a.position,b.position}}) end local function ask() out[#out+1]=tostring(c.rested(r,p,{{go=true}})) end \
         rest() ask() e.get_inventory(defines.inventory.character_armor).insert('power-armor') ask() rest() ask() b.destroy() ask() \
         c.rest(r,p,{{a.position}}) e.teleport({{45,45}}) ask() e.teleport({{0,0}}) \
         local q={{x=0,y=40}} s.create_entity{{name='iron-chest',position=q,force=e.force}}.insert{{name='iron-ore',count=9}} c.rest(r,q,{{a.position}}) \
         local ok,err=pcall(mod('jobs').start,r,'walk',{{x=0,y=40}},{{what='x'}}) \
         rcon.print(table.concat(out,' ')..' | '..tostring(ok)..' '..(type(err)=='table' and tostring(err.message) or tostring(err)))"
    ))
    .await?;
    check!(
        "defense/wayarmor",
        said.starts_with("false true false true true | false")
            && said.contains("left alone")
            && said.contains("still stands"),
        "barred; better armor, one gone, standing elsewhere: asked again; refused in words: {said}"
    );
    Ok(())
}

/// A goal's job refused for danger: the goal waits and says why, and nothing else is paused.
pub(super) async fn goal(server: &Server) -> R<()> {
    let case = "defense/waygoal";
    let feed = set(server).await?;
    chest(server, 80, "{'iron-ore',100}").await?;
    foes(server, "behemoth-worm-turret", 1, 80, 3).await?;
    let r = feed
        .game
        .tool("goal", json!({"item": "iron-plate", "per_minute": 6}))
        .await?;
    check!(case, r.ok, "the goal is taken: {}", r.error);
    modl(server, "local r=storage.engineers[0] local J=mod('jobs') J.cancel(r) local g=mod('goals').list(0) g=g[#g] J.start(r,'take',{x=80,y=0,item='iron-ore',count=5},{goal_id=g.id,what='feeding'}) rcon.print(1)").await?;
    wait_ticks(server, 120).await?;
    let said = modl(server, "local g=mod('goals').list(0) g=g[#g] rcon.print(tostring(g.waiting and g.waiting.text)..' | paused '..tostring(storage.engineers[0].auto.pause_until))").await?;
    check!(
        case,
        said.contains("sure death") && said.contains("paused nil"),
        "the goal says it, the rest goes on: {said}"
    );
    // (What stands: after a few such trips the goal is blocked and told, and it takes itself up once that is gone.)
    for _ in 0..6 {
        modl(server, "local r=storage.engineers[0] local J=mod('jobs') local g=mod('goals').list(0) g=g[#g] if g.status=='ACTIVE' then J.cancel(r) J.start(r,'take',{x=80,y=0,item='iron-ore',count=5},{goal_id=g.id,what='feeding'}) end rcon.print(1)").await?;
        wait_ticks(server, 60).await?;
    }
    let held = modl(server, "local g=mod('goals').list(0) g=g[#g] local b=g.blockers and g.blockers[1] rcon.print(g.status..' '..tostring(b and b.code)..' '..tostring(b and b.nest and b.nest.stands)..' | '..tostring(g.reason))").await?;
    check!(
        case,
        held.starts_with("BLOCKED ENEMY_NEAR true") && held.contains("goes on by itself"),
        "blocked for what stands: {held}"
    );
    let again = modl(server, "local r=storage.engineers[0] local g=mod('goals').list(0) g=g[#g] local G=mod('goals') local before=G.take_again(r,g) for _,w in ipairs(r.entity.surface.find_entities_filtered{force='enemy',type='turret'}) do w.destroy() end rcon.print(tostring(before)..' '..tostring(G.take_again(r,g))..' '..g.status)").await?;
    check_eq!(
        case,
        again.trim(),
        "false true ACTIVE",
        "taken up once it is gone, not before"
    );
    Ok(())
}

/// Worms an expansion puts down on the way are seen at the next look; others after a minute, by a second reading in parts.
pub(super) async fn built(server: &Server) -> R<()> {
    let case = "defense/waybuilt";
    let mut feed = set(server).await?;
    let said = modl(server, &format!(
        "{ME}local c,w=mod('knowledge.calm'),{{path={{}}}} local function p() return {{{{x=0,y=0}},{{x=300,y=0}}}} end \
         local had=#c.guns_along(e,w,p).list local worm=s.create_entity{{name='small-worm-turret',position={{200,5}},force='enemy'}} \
         local same=#c.guns_along(e,w,p).list w.guns.tick=game.tick-3600 local n=0 repeat c.guns_along(e,w,p) n=n+1 until #w.guns.list>had or n>50 \
         local read=#w.guns.list worm.destroy() rcon.print(had..' '..same..' '..read..' '..tostring(n>1 and n<=50))"
    ))
    .await?;
    check_eq!(
        case,
        said.trim(),
        "0 0 1 true",
        "kept, then read again a part a look"
    );
    modl(
        server,
        &format!("{ME}mod('jobs').start(r,'walk',{{x=150,y=0}}) rcon.print(1)"),
    )
    .await?;
    wait_ticks(server, 45).await?;
    modl(server, &format!(
        "{ME}for _,y in ipairs({{-6,6}}) do local w=s.create_entity{{name='behemoth-worm-turret',position={{95,y}},force='enemy'}} \
         mod('core.enemies').settled(s,w.position,w) end rcon.print(1)"
    ))
    .await?;
    let said = failed(server, &mut feed, 900).await?;
    let x = at_x(server).await?;
    check!(
        case,
        said.contains("sure death") && x < 60.0,
        "it turns back: {said} (at {x})"
    );
    Ok(())
}

/// A step of the build order's own refused for a worm: counted like any failure, its spot skipped, no source chosen by it.
pub(super) async fn step(server: &Server) -> R<()> {
    let _feed = set(server).await?;
    chest(server, 80, "{'iron-ore',100}").await?;
    foes(server, "behemoth-worm-turret", 1, 80, 3).await?;
    modl(server, &format!("{ME}mod('jobs').start(r,'take',{{x=80,y=0,item='iron-ore',count=5}},{{goal='iron',label='iron drill',spot={{x=80,y=0}}}}) rcon.print(1)")).await?;
    wait_ticks(server, 120).await?;
    let said = modl(server, &format!(
        "{ME}local a=r.auto rcon.print(tostring(a.fails.iron)..' '..tostring(a.skip['80,0'])..' '..#mod('knowledge.calm').kept_ground(r,{{}}))"
    ))
    .await?;
    check_eq!(
        "defense/waystep",
        said.trim(),
        "1 true 1",
        "counted, skipped, its ground left out"
    );
    Ok(())
}

/// Kept from one patch by a worm: the one beside it, 26 tiles off, is still taken; with none left, the reason says why.
pub(super) async fn beside(server: &Server) -> R<()> {
    let _feed = set(server).await?;
    let said = modl(server, &format!(
        "{ME}s.create_entity{{name='behemoth-worm-turret',position={{60,60}},force='enemy'}} \
         local ore={{}} for _,at in ipairs({{0,-26}}) do for x=56,64 do for y=at-4,at+4 do ore[at]=ore[at] or {{}} \
         table.insert(ore[at],s.create_entity{{name='iron-ore',position={{x+0.5,y+0.5}},amount=1000}}) end end end \
         local a=mod('auto.autopilot_core').state(r) a.home={{x=0,y=0}} mod('knowledge.calm').rest(r,{{x=60,y=0}},{{{{x=60.5,y=60.5}}}}) \
         local function look() local spot,why,more for i=1,200 do spot,why,more=mod('auto.autopilot_layout').find_spot(r,{{first={{}}}},{{kind='pair',ore='iron-ore',label='pair'}}) if not more then break end end \
         return spot and tostring(spot.y<-15) or why end \
         local first=look() for _,x in ipairs(ore[-26]) do x.destroy() end rcon.print(tostring(first)..' | '..tostring(look()))"
    ))
    .await?;
    check!(
        "defense/waybeside",
        said.starts_with("true | ") && said.contains("kept me from it"),
        "the patch beside is taken, then the true reason: {said}"
    );
    Ok(())
}

/// A stop of a round of its own left out for the way's danger stays that, a flight in between and all: nothing is counted against the machine.
pub(super) async fn cut(server: &Server) -> R<()> {
    let case = "defense/waycut";
    set(server).await?;
    modl(server, &format!(
        "{ME}for _,x in ipairs({{80,-30}}) do s.create_entity{{name='steel-furnace',position={{x,0}},force=e.force}} end e.insert{{name='iron-ore',count=10}} rcon.print(1)"
    ))
    .await?;
    foes(server, "behemoth-biter", 20, 74, 4).await?;
    // (As keep-busy starts a round: the far furnace is the dangerous one, the other is served after it.)
    modl(server, &format!(
        "{ME}mod('jobs').start(r,'steps',{{tolerant=true,steps={{{{action='insert',x=80,y=0,item='iron-ore',count=5}},{{action='insert',x=-30,y=0,item='iron-ore',count=5}}}}}},{{what='a round'}}) rcon.print(1)"
    ))
    .await?;
    let left = format!(
        "{ME}local k=r.job and r.job.skipped rcon.print(tostring(k and k[1] and k[1].walk and k[1].walk.code))"
    );
    let mut said = String::new();
    for _ in 0..40 {
        wait_ticks(server, 15).await?;
        said = modl(server, &left).await?.trim().to_string();
        if said != "nil" {
            break;
        }
    }
    check!(
        case,
        said == "danger",
        "the far stop is left out for danger: {said}"
    );
    // (What a flight does with the job it broke off, once it is over.)
    modl(
        server,
        &format!("{ME}local j=r.job r.job=nil mod('jobs').resume(r,j) rcon.print(1)"),
    )
    .await?;
    let now = format!(
        "{ME}rcon.print(helpers.table_to_json{{busy=r.job~=nil,counted=((r.auto or {{}}).tries or {{}})['fuel at 80,0']~=nil,served=s.find_entity('steel-furnace',{{-30,0}}).get_item_count('iron-ore')}})"
    );
    let mut end = serde_json::Value::Null;
    for _ in 0..60 {
        wait_ticks(server, 30).await?;
        end = modj(server, &now).await?;
        if end["busy"] == json!(false) {
            break;
        }
    }
    check!(
        case,
        end["busy"] == json!(false) && end["counted"] == json!(false),
        "the round went on to its end and the far furnace isn't counted as refusing: {end}"
    );
    Ok(())
}
