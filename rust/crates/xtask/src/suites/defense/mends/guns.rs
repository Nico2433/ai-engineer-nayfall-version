//! Another force's fixed guns: what is refused, what goes round, what is left out, and what goes on once they are gone.
use super::*;

/// Six loaded turrets of another force in a short row at `x`.
fn guns(x: i32) -> String {
    format!(
        "if not game.forces.rival then game.create_force('rival') end for i=1,6 do local t=s.create_entity{{name='gun-turret',position={{{x},-7+i*2}},force='rival'}} t.insert{{name='piercing-rounds-magazine',count=100}} end "
    )
}

const NO_GUNS: &str = "for _,t in pairs(game.surfaces[1].find_entities_filtered{force='rival'}) do t.destroy() end rcon.print(1)";
const UNHURT: &str =
    "local e=storage.engineers[0].entity rcon.print(tostring(e.health==e.max_health))";
const HOME_END: &str = "storage.keep_busy={} mod('jobs').cancel(storage.engineers[0]) for _,g in ipairs(mod('goals').list(0)) do g.status='CANCELLED' end game.speed=1 rcon.print(1)";

/// A walk goes round them, out from beyond them too; a furnace in their range is fed from outside it; only what lies under them
/// is refused.
pub(super) async fn gpast(server: &Server, feed: &mut Feed) -> R<()> {
    let gear = "{'submachine-gun',1},{'piercing-rounds-magazine',200},{'coal',20}";
    for (what, from, tool, args, want) in [
        (
            "home from beyond them",
            (120, 0),
            "walk_to",
            json!({"x": 0, "y": 0}),
            "job_done",
        ),
        (
            "past them, the way grazing",
            (0, 24),
            "walk_to",
            json!({"x": 100, "y": 24}),
            "job_done",
        ),
        (
            "to the far side",
            (0, 0),
            "walk_to",
            json!({"x": 120, "y": 0}),
            "job_done",
        ),
        (
            "a furnace in their range, fed from outside it",
            (0, 0),
            "insert",
            json!({"x": 44, "y": 0, "item": "coal", "count": 5}),
            "job_done",
        ),
        (
            "a chest under them",
            (0, 0),
            "take",
            json!({"x": 52, "y": 0, "item": "iron-ore", "count": 5}),
            "reaches that place",
        ),
    ] {
        modl(server, &format!("{} r.guns_left=nil {} s.create_entity{{name='stone-furnace',position={{44,0}},force='player'}} local c=s.create_entity{{name='wooden-chest',position={{52,0}},force='player'}} c.insert{{name='iron-ore',count=50}} e.teleport({{{},{}}}) rcon.print(1)", stage(gear), guns(60), from.0, from.1)).await?;
        feed.poll().await?;
        let before = jobs(feed);
        let r = feed.game.tool(tool, args).await?;
        let end = if r.ok {
            ended(server, feed, what, before, 90.0).await?
        } else {
            r.error.clone()
        };
        println!(
            "gpast [{what}]: {}",
            end.chars().take(200).collect::<String>()
        );
        check!("defense/gpast", end.contains(want), "{what}: {end}");
        check_eq!(
            "defense/gpast",
            say(server, UNHURT).await?,
            "true",
            "{what}: unhurt"
        );
    }
    Ok(())
}

/// Burner furnaces of its own at `places`, listed in `storage.f`, and keep-busy on.
fn furnaces(places: &str) -> String {
    format!(
        "r.built={{}} r.auto=nil r.guns_left=nil storage.f={{}} for i,p in ipairs({{{places}}}) do local f=s.create_entity{{name='stone-furnace',position=p,force='player'}} f.insert{{name='iron-ore',count=50}} r.built[f.unit_number]=f storage.f[i]=f end storage.keep_busy=storage.keep_busy or {{}} storage.keep_busy[0]=true game.speed=10 "
    )
}

const FUELLED: &str = "local o={} for i,f in ipairs(storage.f) do o[i]=(f.get_fuel_inventory().get_item_count('coal')>0 or f.burner.remaining_burning_fuel>0) and '1' or '0' end rcon.print(table.concat(o))";

async fn fuelled(server: &Server, what: &str, want: &str) -> R<()> {
    server
        .until(what, 60.0, async || {
            Ok((say(server, FUELLED).await? == want).then_some(()))
        })
        .await?;
    Ok(())
}

/// The nearest furnace to the guns: fed from outside their range when it can be; under them it is left out and the two others
/// are fed all the same.
pub(super) async fn gorder(server: &Server, _feed: &mut Feed) -> R<()> {
    let gear = "{'submachine-gun',1},{'piercing-rounds-magazine',200},{'coal',200}";
    for (x, places, want) in [
        (38, "{22,0},{-35,0},{-38,6}", "111"),
        (31, "{27,0},{-35,0},{-38,6}", "011"),
    ] {
        modl(
            server,
            &format!(
                "{} {} {} rcon.print(1)",
                stage(gear),
                guns(x),
                furnaces(places)
            ),
        )
        .await?;
        fuelled(server, &format!("guns at {x}: furnaces fed {want}"), want).await?;
        check_eq!(
            "defense/gorder",
            say(server, UNHURT).await?,
            "true",
            "unhurt"
        );
        modl(server, HOME_END).await?;
    }
    Ok(())
}

/// No goal: the furnace at home is fed again and again while the far one is under guns, and that one once they are gone.
pub(super) async fn gauto(server: &Server, _feed: &mut Feed) -> R<()> {
    let gear = "{'submachine-gun',1},{'piercing-rounds-magazine',200},{'coal',200}";
    modl(
        server,
        &format!(
            "{} {} {} rcon.print(1)",
            stage(gear),
            guns(60),
            furnaces("{-10,0},{50,0}")
        ),
    )
    .await?;
    fuelled(server, "the home furnace fed", "10").await?;
    for k in 1..=3 {
        modl(server, "local f=storage.f[1] f.get_fuel_inventory().clear() f.burner.remaining_burning_fuel=0 rcon.print(1)").await?;
        // (A minute of the game: well within the five a round set aside would wait.)
        wait_ticks(server, 3600).await?;
        check_eq!(
            "defense/gauto",
            say(server, FUELLED).await?,
            "10",
            "the home furnace fed again, {k}"
        );
    }
    check_eq!(
        "defense/gauto",
        say(server, UNHURT).await?,
        "true",
        "unhurt"
    );
    modl(server, NO_GUNS).await?;
    fuelled(server, "both fed", "11").await?;
    modl(server, HOME_END).await?;
    Ok(())
}

async fn walk_home(server: &Server, feed: &mut Feed, what: &str, x: i32) -> R<()> {
    let before = jobs(feed);
    let r = feed.game.tool("walk_to", json!({"x": x, "y": 0})).await?;
    let end = if r.ok {
        ended(server, feed, what, before, 120.0).await?
    } else {
        r.error.clone()
    };
    println!("{what}: {}", end.chars().take(200).collect::<String>());
    check!("defense/gguns", end.contains("job_done"), "{what}: {end}");
    Ok(())
}

/// Guns on ground never seen don't stop a walk that sets out: they are gone round once they have been charted.
pub(super) async fn gunseen(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} r.guns_left=nil {} e.teleport({{-100,0}}) game.forces.player.clear_chart(s) rcon.print(1)", stage(""), guns(60))).await?;
    wait_ticks(server, 300).await?;
    check_eq!(
        "defense/gunseen",
        say(
            server,
            "rcon.print(tostring(game.forces.player.is_chunk_charted(game.surfaces[1],{1,0})))"
        )
        .await?,
        "false",
        "the guns' ground is unseen"
    );
    feed.poll().await?;
    walk_home(server, feed, "gunseen", 120).await?;
    check_eq!(
        "defense/gunseen",
        say(server, UNHURT).await?,
        "true",
        "unhurt"
    );
    Ok(())
}

/// Just beyond their reach it comes home.
pub(super) async fn gring(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} r.guns_left=nil {} e.teleport({{83,0}}) game.forces.player.chart(s,{{{{-32,-96}},{{128,96}}}}) rcon.print(1)", stage(""), guns(60))).await?;
    wait_ticks(server, 120).await?;
    feed.poll().await?;
    walk_home(server, feed, "gring", 0).await?;
    check_eq!(
        "defense/gring",
        say(server, UNHURT).await?,
        "true",
        "unhurt"
    );
    Ok(())
}

/// A machine no way led to is tried again from somewhere else: water all along but for a gap the guns cover.
pub(super) async fn gleft(server: &Server, _feed: &mut Feed) -> R<()> {
    let gear = "{'submachine-gun',1},{'piercing-rounds-magazine',200},{'coal',200}";
    let lake = "local w={} for x=58,61 do for y=-160,160 do if y<-6 or y>6 then w[#w+1]={name='water',position={x,y}} end end end s.set_tiles(w) \
        if not game.forces.rival then game.create_force('rival') end for _,y in ipairs({-12,12}) do local t=s.create_entity{name='gun-turret',position={70,y},force='rival'} t.insert{name='piercing-rounds-magazine',count=100} end game.forces.player.chart(s,{{-32,-192},{160,192}}) ";
    modl(
        server,
        &format!(
            "{} {lake} {} rcon.print(1)",
            stage(gear),
            furnaces("{100,0}")
        ),
    )
    .await?;
    let left = "local r=storage.engineers[0] rcon.print(tostring(next(r.guns_left or {})~=nil))";
    server
        .until("refused", 60.0, async || {
            Ok((say(server, left).await? == "true").then_some(()))
        })
        .await?;
    check_eq!(
        "defense/gleft",
        say(server, FUELLED).await?,
        "0",
        "no way there"
    );
    modl(
        server,
        "storage.engineers[0].entity.teleport({90,0}) rcon.print(1)",
    )
    .await?;
    fuelled(server, "fed from the other side", "1").await?;
    modl(server, HOME_END).await?;
    modl(server, "local s=game.surfaces[1] local w={} for x=58,61 do for y=-160,160 do w[#w+1]={name='grass-1',position={x,y}} end end s.set_tiles(w) rcon.print(1)").await?;
    Ok(())
}

/// A finished goal's job into the guns: it stays finished and leaves that machine out.
pub(super) async fn gdone(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} r.guns_left=nil r.built={{}} r.auto=nil {} local c=s.create_entity{{name='wooden-chest',position={{56,0}},force='player'}} c.insert{{name='iron-ore',count=50}} r.built[c.unit_number]=c rcon.print(1)", stage(""), guns(60))).await?;
    let r = feed
        .game
        .tool("goal", json!({"item": "iron-plate", "per_minute": 6}))
        .await?;
    check!("defense/gdone", r.ok, "the goal is taken: {}", r.error);
    modl(server, "local r=storage.engineers[0] local J=mod('jobs') J.cancel(r) local g=mod('goals').list(0) g=g[#g] g.status='COMPLETE' g.reason=nil J.start(r,'take',{x=56,y=0,item='iron-ore',count=5},{goal_id=g.id,label='feeding'}) rcon.print(1)").await?;
    server.until("the job ended", 30.0, async || Ok((say(server, "local r=storage.engineers[0] rcon.print(tostring(r.job==nil or r.job.kind~='take'))").await? == "true").then_some(()))).await?;
    wait_ticks(server, 120).await?;
    let state = say(
        server,
        "local g=mod('goals').list(0) rcon.print(g[#g].status)",
    )
    .await?;
    check_eq!(
        "defense/gdone",
        state.as_str(),
        "COMPLETE",
        "it stays finished"
    );
    check_eq!(
        "defense/gdone",
        say(server, UNHURT).await?,
        "true",
        "unhurt"
    );
    let left = say(
        server,
        "local r=storage.engineers[0] rcon.print(tostring(mod('enemies').left_out(r,56.5,0.5)))",
    )
    .await?;
    check_eq!(
        "defense/gdone",
        left.as_str(),
        "true",
        "and that machine is left out"
    );
    modl(server, HOME_END).await?;
    Ok(())
}

/// The guns come while it is on its way: it gets away, and the job it set aside ends with whose gun and where instead of
/// walking back; the same order again is refused in the same words; told of the attack once.
// (The guns come past its second look at the way, about 24 tiles out, so that it meets them by being hit.)
pub(super) async fn gunloop(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} local c=s.create_entity{{name='wooden-chest',position={{56,0}},force='player'}} c.insert{{name='iron-ore',count=50}} rcon.print(1)", stage("{'submachine-gun',1},{'piercing-rounds-magazine',200}"))).await?;
    feed.poll().await?;
    let (before, told) = (jobs(feed), feed.count("engineer_attacked"));
    let take = json!({"x": 56, "y": 0, "item": "iron-ore", "count": 10});
    let steps = json!({"steps": [{"action": "walk_to", "x": 0, "y": 6}, {"action": "take", "x": 56, "y": 0, "item": "iron-ore", "count": 10}]});
    let r = feed.game.tool("steps", steps).await?;
    check!("defense/gunloop", r.ok, "it sets out: {}", r.error);
    server
        .until("on its way", 30.0, async || {
            Ok((say(
                server,
                "rcon.print(tostring(storage.engineers[0].entity.position.x>28))",
            )
            .await?
                == "true")
                .then_some(()))
        })
        .await?;
    modl(
        server,
        &format!("local s=storage.engineers[0].entity.surface {RIVAL} rcon.print(1)"),
    )
    .await?;
    let end = ended(server, feed, "gunloop", before, 60.0).await?;
    println!("gunloop: {end}");
    check!(
        "defense/gunloop",
        end.contains("job_failed")
            && end.contains("Enemy gun-turret at (")
            && end.contains("reaches that place")
            && end.contains("first step is done"),
        "the job ends at its step, naming the gun: {end}"
    );
    wait_ticks(server, 120).await?;
    let at = "local e=storage.engineers[0].entity rcon.print(math.floor(e.position.x)..' '..math.floor(e.health))";
    let stood = say(server, at).await?;
    let before = jobs(feed);
    let r = feed.game.tool("take", take).await?;
    let again = if r.ok {
        ended(server, feed, "gunloop again", before, 30.0).await?
    } else {
        r.error.clone()
    };
    println!("gunloop: again: {again}");
    check!(
        "defense/gunloop",
        again.contains("Enemy gun-turret at (") && again.contains("reaches that place"),
        "asked again, refused in the same words: {again}"
    );
    check_eq!(
        "defense/gunloop",
        say(server, at).await?,
        stood,
        "and not walked"
    );
    feed.poll().await?;
    check_eq!(
        "defense/gunloop",
        feed.count("engineer_attacked") - told,
        1,
        "told of the attack once"
    );
    Ok(())
}

/// A turret with no ammunition, or no power, is no danger.
pub(super) async fn deadgun(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} if not game.forces.rival then game.create_force('rival') end s.create_entity{{name='gun-turret',position={{60,0}},force='rival'}} s.create_entity{{name='laser-turret',position={{60,5}},force='rival'}} rcon.print(1)", stage(""))).await?;
    let level = say(server, "local e=storage.engineers[0].entity rcon.print(mod('danger').assess(e.surface,{x=50,y=0},e.force).level)").await?;
    check_eq!(
        "defense/deadgun",
        level.as_str(),
        "safe",
        "10 tiles from an empty gun turret and an unpowered laser"
    );
    let before = jobs(feed);
    let r = feed.game.tool("walk_to", json!({"x": 52, "y": 0})).await?;
    let end = if r.ok {
        ended(server, feed, "deadgun", before, 30.0).await?
    } else {
        r.error.clone()
    };
    check!(
        "defense/deadgun",
        end.contains("job_done"),
        "and walks there: {end}"
    );
    Ok(())
}

/// A goal whose job a gun is in the way of is blocked on that gun, and goes on when the gun is gone.
pub(super) async fn gungoal(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} {RIVAL} local c=s.create_entity{{name='wooden-chest',position={{56,0}},force='player'}} c.insert{{name='iron-ore',count=50}} rcon.print(1)", stage(""))).await?;
    // (Guns on ground not seen don't count yet: a walk would set off and be refused on the way. Asked for counts as seen: with no
    // player connected the game never draws the chart.)
    let seen = say(server, "local f,s=game.forces.player,storage.engineers[0].entity.surface f.chart(s,{{-32,-96},{128,96}}) rcon.print(tostring(f.is_chunk_charted(s,{1,-1}) or f.is_chunk_requested_for_charting(s,{1,-1})))").await?;
    check!(
        "defense/gungoal",
        seen == "true",
        "the guns' ground counts as seen: {seen}"
    );
    feed.poll().await?;
    let r = feed
        .game
        .tool("goal", json!({"item": "iron-plate", "per_minute": 6}))
        .await?;
    check!("defense/gungoal", r.ok, "the goal is taken: {}", r.error);
    // (A job of the goal's own that goes there: the planner's choice of a site isn't what is asked here.)
    modl(server, "local r=storage.engineers[0] local J=mod('jobs') J.cancel(r) local g=mod('goals').list(0) g=g[#g] J.start(r,'take',{x=56,y=0,item='iron-ore',count=5},{goal_id=g.id,label='probe'}) rcon.print(1)").await?;
    let state = "local g=mod('goals').list(0) g=g[#g] local b=(g.blockers or {})[1] rcon.print(g.status..' '..tostring(b and b.code)..' '..tostring(g.reason))";
    server
        .until("blocked on the gun", 30.0, async || {
            Ok((say(server, state).await?.starts_with("BLOCKED ENEMY_NEAR")).then_some(()))
        })
        .await?;
    let blocked = say(server, state).await?;
    println!("gungoal: {blocked}");
    check!(
        "defense/gungoal",
        blocked.contains("gun-turret at (")
            && say(
                server,
                "local e=storage.engineers[0].entity rcon.print(tostring(e.position.x<5))"
            )
            .await?
                == "true",
        "the gun is named, and nothing was walked: {blocked}"
    );
    // (Its look again, 5 minutes apart, is brought forward: with the guns there, and with them gone.)
    let look =
        "local r=storage.engineers[0] mod('goals').research_changed(r.entity.force) rcon.print(1)";
    modl(server, look).await?;
    wait_ticks(server, 120).await?;
    check!(
        "defense/gungoal",
        say(server, state).await?.starts_with("BLOCKED"),
        "it stays blocked while the guns stand"
    );
    modl(server, "for _,t in pairs(game.surfaces[1].find_entities_filtered{force='rival'}) do t.destroy() end rcon.print(1)").await?;
    modl(server, look).await?;
    // (Taken up as it stands, not planned from the start.)
    server.until("taken up", 30.0, async || Ok(say(server, "local g=mod('goals').list(0) local all={} for _,x in ipairs(g) do all[#all+1]=table.concat(x.trace,';') end rcon.print(#g..' '..table.concat(all,';'))").await?.contains("taken up again").then_some(()))).await?;
    modl(server, "local r=storage.engineers[0] for _,g in ipairs(mod('goals').list(0)) do g.status='CANCELLED' end mod('jobs').cancel(r) rcon.print(1)").await?;
    Ok(())
}

/// Every way a walk's no for a gun reaches who reads it, the words built round it or not: the goal each job is for blocks on
/// that gun, and a corpse remembers it.
pub(super) async fn gcodes(server: &Server, feed: &mut Feed) -> R<()> {
    modl(server, &format!("{} {RIVAL} local c=s.create_entity{{name='wooden-chest',position={{56,0}},force='player'}} c.insert{{name='iron-ore',count=50}} local f=s.create_entity{{name='stone-furnace',position={{56,4}},force='player'}} for x=55,57 do for y=-6,-4 do s.create_entity{{name='coal',position={{x,y}},amount=100}} end end rcon.print(1)", stage("{'coal',20},{'stone-furnace',2}"))).await?;
    feed.poll().await?;
    let r = feed
        .game
        .tool("goal", json!({"item": "iron-plate", "per_minute": 6}))
        .await?;
    check!("defense/gcodes", r.ok, "the goal is taken: {}", r.error);
    let take = "{action='take',x=56,y=0,item='iron-ore',count=5}";
    let insert = "{action='insert',x=56,y=4,item='coal',count=5}";
    let walk = "{action='walk_to',x=0,y=6}";
    for (name, kind, args) in [
        (
            "take",
            "take",
            "{x=56,y=0,item='iron-ore',count=5}".to_string(),
        ),
        (
            "insert",
            "insert",
            "{x=56,y=4,item='coal',count=5}".to_string(),
        ),
        (
            "place",
            "place",
            "{item='stone-furnace',x=56,y=8}".to_string(),
        ),
        ("mine", "mine", "{name='coal',count=5}".to_string()),
        (
            "second step",
            "steps",
            format!("{{steps={{{walk},{take}}}}}"),
        ),
        ("round", "steps", format!("{{steps={{{insert},{take}}}}}")),
    ] {
        modl(server, &format!("local r=storage.engineers[0] local J=mod('jobs') J.cancel(r) r.guns_left=nil r.entity.teleport({{0,0}}) local g=mod('goals').list(0) g=g[#g] g.status='ACTIVE' g.reason=nil g.blockers=nil r.last_end=nil J.start(r,'{kind}',{args},{{goal_id=g.id,label='probe'}}) rcon.print(1)")).await?;
        server
            .until(name, 30.0, async || {
                Ok((say(
                    server,
                    "local r=storage.engineers[0] rcon.print(tostring(r.last_end~=nil))",
                )
                .await?
                    == "true")
                    .then_some(()))
            })
            .await?;
        let got = say(server, "local r=storage.engineers[0] local g=mod('goals').list(0) g=g[#g] rcon.print(g.status..' | '..tostring(g.reason)..' | '..tostring(r.last_end.why))").await?;
        println!("gcodes [{name}]: {got}");
        // (A round passes that machine over and goes on: it is no failure, and nothing waits for the gun.)
        let want = if name == "round" {
            got.ends_with("| nil") && !got.contains("gun-turret")
        } else {
            got.starts_with("BLOCKED") && got.contains("gun-turret at (")
        };
        check!("defense/gcodes", want, "{name}: {got}");
    }
    modl(server, "local r=storage.engineers[0] local J=mod('jobs') J.cancel(r) for _,g in ipairs(mod('goals').list(0)) do g.status='CANCELLED' end local e=r.entity e.teleport({0,0}) local c=e.surface.create_entity{name='character-corpse',position={56,-12},inventory_size=10} c.get_inventory(defines.inventory.character_corpse).insert{name='iron-plate',count=5} r.corpses={{entity=c,position={x=56,y=-12},surface=e.surface.name,tick=game.tick,items=5,gear={}}} storage.c=r.corpses[1] r.last_end=nil J.start(r,'recover',{quiet=true,corpse=c}) rcon.print(1)").await?;
    server
        .until("corpse", 40.0, async || {
            Ok((say(
                server,
                "local r=storage.engineers[0] rcon.print(tostring(r.last_end~=nil))",
            )
            .await?
                == "true")
                .then_some(()))
        })
        .await?;
    let got = say(server, "local r=storage.engineers[0] local c=r.corpses[1] rcon.print(tostring(c.gun and (c.gun.x..','..c.gun.y))..' | '..tostring(r.last_end.why))").await?;
    println!("gcodes [corpse]: {got}");
    check!("defense/gcodes", !got.starts_with("nil"), "corpse: {got}");
    Ok(())
}
