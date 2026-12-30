//! Whether enemies are near enough to matter (knowledge/calm): each enemy counts by its own reach, a mod's too.
use super::*;

mod sum;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("calmworm") {
        session.server(options(), big).await?;
    }
    if wanted("calmsmall") {
        session.server(options(), small).await?;
    }
    if wanted("calmmodded") {
        let mut o = options();
        o.fixture_mods = vec![long_reach_mod()];
        session.server(o, modded).await?;
    }
    if wanted("calmown") {
        session.server(options(), own).await?;
    }
    if wanted("calmpeace") {
        session.server(options(), peace).await?;
    }
    if wanted("calmaway") {
        session.server(options(), away).await?;
    }
    if wanted("calmacross") {
        session.server(options(), across).await?;
    }
    if wanted("calmpast") {
        session.server(options(), past).await?;
    }
    if wanted("calmback") {
        session.server(options(), leads_away).await?;
    }
    if wanted("calmahead") {
        session.server(options(), ahead).await?;
    }
    if wanted("calmround") {
        session.server(options(), round).await?;
    }
    if wanted("calmfew") {
        session.server(options(), few).await?;
    }
    if wanted("calmkept") {
        session.server(options(), kept).await?;
    }
    if wanted("calmunread") {
        session.server(options(), unread).await?;
    }
    if wanted("calmghost") {
        session.server(options(), ghost).await?;
    }
    if wanted("wayedge") {
        session.server(options(), edge).await?;
    }
    if wanted("waybehind") {
        session.server(options(), behind_them).await?;
    }
    if wanted("calmcloser") {
        session.server(options(), closer).await?;
    }
    if wanted("calmarm") {
        session.server(options(), armed).await?;
    }
    if wanted("calmgrab") {
        session.server(options(), grabbed).await?;
    }
    if wanted("calmagain") {
        session.server(options(), again).await?;
    }
    if wanted("calmwarn") {
        session.server(options(), warned).await?;
    }
    if wanted("calmlast") {
        let mut o = options();
        o.fixture_mods = vec![short_lived_corpses()];
        session.server(o, last_call).await?;
    }
    if wanted("calmpack") {
        session.server(options(), pack_left).await?;
    }
    sum::cases(session, options).await?;
    Ok(())
}

/// A unit that shoots 43 tiles, as a mod may have one.
fn long_reach_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name": "long-reach-fixture", "version": "1.0.0", "title": "Long reach", "author": "test", "factorio_version": "2.1", "dependencies": ["base"]}"#;
    let data = "local u = table.deepcopy(data.raw.unit['small-biter']) u.name = 'long-reach-biter' u.attack_parameters.range = 43 data:extend{u}";
    (
        "long-reach-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

async fn big(server: &Server) -> R<()> {
    under_fire(server, "defense/calmworm", "big-worm-turret").await
}

async fn modded(server: &Server) -> R<()> {
    under_fire(server, "defense/calmmodded", "long-reach-biter").await
}

/// A turret nearly dry with `foe` 40 tiles from it, the engineer beside it at other work: it is under fire, and is handed rounds.
async fn under_fire(server: &Server, case: &str, foe: &str) -> R<()> {
    let _feed = kitnext::world(server).await?;
    holds::field(server, "{'firearm-magazine',100}").await?;
    let got = modl(server, &format!(
        "local r=storage.engineers[0] local e=r.entity local s=e.surface \
         local t=s.create_entity{{name='gun-turret',position={{3,0}},force=e.force}} mod('core.built').add(r,t) \
         local i=t.get_inventory(defines.inventory.turret_ammo) i.insert{{name='firearm-magazine',count=2}} \
         local x=s.create_entity{{name='{foe}',position={{43,0}},force='enemy'}} x.destructible=false \
         r.job={{kind='steps',steps={{}}}} mod('defense').tick() r.job=nil rcon.print(i.get_item_count())"
    ))
    .await?;
    let n: u32 = got.trim().parse().unwrap_or(0);
    check!(case, n > 2, "loaded at once, {foe} 40 tiles off: {got}");
    Ok(())
}

/// A small worm 40 tiles from the engineer doesn't reach it: better rounds are still put into its turret.
async fn small(server: &Server) -> R<()> {
    let case = "defense/calmsmall";
    let _feed = kitnext::world(server).await?;
    holds::field(server, "{'piercing-rounds-magazine',100}").await?;
    let got = modl(server,
        "local r=storage.engineers[0] local e=r.entity local s=e.surface \
         local t=s.create_entity{name='gun-turret',position={-4,0},force=e.force} mod('core.built').add(r,t) \
         t.get_inventory(defines.inventory.turret_ammo).insert{name='firearm-magazine',count=20} \
         local x=s.create_entity{name='small-worm-turret',position={40,0},force='enemy'} x.destructible=false \
         mod('defense').tick() local j=r.job rcon.print(j and j.describe or 'nothing') r.job=nil",
    )
    .await?;
    check!(
        case,
        got.trim() != "nothing",
        "it sets about the turret: {got}"
    );
    Ok(())
}

/// Empty ground, the engineer at the middle in heavy armor, and `count` of `kind` that stand and bite nothing.
async fn stage(server: &Server, kind: &str, count: u32, x: i32, y: i32) -> R<Feed> {
    let mut feed = kitnext::world(server).await?;
    holds::field(server, "").await?;
    foes(server, kind, count, x, y).await?;
    feed.poll().await?;
    Ok(feed)
}

async fn foes(server: &Server, kind: &str, count: u32, x: i32, y: i32) -> R<()> {
    modl(server, &format!(
        "local s=game.surfaces[1] storage.foes=storage.foes or {{}} for i=1,{count} do local u=s.create_entity{{name='{kind}',position={{{x}+i%5,{y}+math.floor(i/5)}},force='enemy'}} u.destructible=false u.disabled_by_script=true storage.foes[#storage.foes+1]=u end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

async fn chest(server: &Server, x: i32, holds: &str) -> R<()> {
    modl(server, &format!(
        "local e={E} local c=e.surface.create_entity{{name='steel-chest',position={{{x},0}},force=e.force}} for _,i in ipairs({{{holds}}}) do c.insert{{name=i[1],count=i[2]}} end mod('memory').designate(storage.engineers[0],c,'kit',{{}}) rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// What the mod's own job takes on its way isn't an order: a reload under attack goes on.
async fn own(server: &Server) -> R<()> {
    let case = "defense/calmown";
    let feed = stage(server, "behemoth-biter", 20, 34, 8).await?;
    chest(server, 80, "{'firearm-magazine',100}").await?;
    let order = feed
        .game
        .tool(
            "take",
            json!({"x": 80, "y": 0, "item": "firearm-magazine", "count": 10}),
        )
        .await?;
    check!(
        case,
        !order.ok && order.error.contains("sure death"),
        "an order into them is refused: {}",
        order.error
    );
    let got = modl(server, "local r=storage.engineers[0] local ok,why=pcall(mod('jobs').start,r,'take',{x=80,y=0,item='firearm-magazine',count=10,tag='kit'}) rcon.print(ok and 'started' or serpent.line(why))").await?;
    check_eq!(case, got.trim(), "started", "its own reload starts");
    Ok(())
}

/// An order to walk that is taken as it was given: neither refused nor stopped short.
async fn goes(feed: &Feed, x: i32) -> R<bool> {
    let went = feed.game.tool("walk_to", json!({"x": x, "y": 0})).await?;
    let said = format!("{:?} {}", went.result, went.error);
    println!("walk_to {x}: {said}");
    Ok(went.ok && !said.contains("sure death"))
}

/// Biters that don't attack on a peaceful map are nothing to keep from.
async fn peace(server: &Server) -> R<()> {
    let case = "defense/calmpeace";
    let feed = stage(server, "behemoth-biter", 20, 34, 8).await?;
    server
        .lua("game.surfaces[1].peaceful_mode=true rcon.print(1)")
        .await?;
    check!(case, goes(&feed, 80).await?, "it walks past them");
    Ok(())
}

/// A walk away from what is already on it is never refused.
async fn away(server: &Server) -> R<()> {
    let case = "defense/calmaway";
    let feed = stage(server, "behemoth-biter", 20, 18, 0).await?;
    check!(case, goes(&feed, -100).await?, "it leaves");
    Ok(())
}

/// A walk that ends farther from a worm than it starts, but goes over it, isn't a walk away from it.
async fn across(server: &Server) -> R<()> {
    let case = "defense/calmacross";
    let feed = stage(server, "behemoth-worm-turret", 1, 40, 0).await?;
    let went = feed.game.tool("walk_to", json!({"x": 85, "y": 0})).await?;
    check!(
        case,
        !went.ok && went.error.contains("sure death"),
        "it doesn't walk over the worm: {:?} {}",
        went.result,
        went.error
    );
    modl(server, "storage.foes[1].teleport({100,0}) rcon.print(1)").await?;
    let went = feed.game.tool("walk_to", json!({"x": 145, "y": 0})).await?;
    let said = format!("{:?}", went.result);
    let stop = said
        .split("I stop at ")
        .nth(1)
        .and_then(|t| t.split(',').next())
        .and_then(|x| x.trim().parse::<f64>().ok());
    check!(
        case,
        stop.is_some_and(|x| x < 52.0),
        "it stops before the worm reaches it: {said} {}",
        went.error
    );
    Ok(())
}

/// The same past one whose harm can't be read, with advice that would change something.
async fn past(server: &Server) -> R<()> {
    let case = "defense/calmpast";
    let feed = stage(server, "small-demolisher", 1, 25, 0).await?;
    let went = feed.game.tool("walk_to", json!({"x": 55, "y": 0})).await?;
    let said = format!("{:?} {}", went.result, went.error);
    check!(
        case,
        said.contains("sure death"),
        "it doesn't walk past it: {said}"
    );
    check!(
        case,
        said.contains("another way round") && !said.contains("armor"),
        "the advice fits: {said}"
    );
    Ok(())
}

/// A walk that goes no nearer is taken, and says that something is there.
async fn leads_away(server: &Server) -> R<()> {
    let case = "defense/calmback";
    let feed = stage(server, "behemoth-worm-turret", 1, -20, 0).await?;
    for kind in ["behemoth-worm-turret", "small-demolisher"] {
        let went = feed.game.tool("walk_to", json!({"x": 60, "y": 0})).await?;
        let said = format!("{:?} {}", went.result, went.error);
        check!(
            case,
            went.ok && !said.contains("sure death") && said.contains("risky way"),
            "it leaves a {kind}, warned: {said}"
        );
        modl(
            server,
            "for _,u in pairs(storage.foes) do u.destroy() end storage.foes={} storage.engineers[0].entity.teleport({0,0}) rcon.print(1)",
        )
        .await?;
        let _ = feed.game.tool("stop", json!({})).await?;
        foes(server, "small-demolisher", 1, -20, 0).await?;
    }
    Ok(())
}

/// Biters ahead run at it as it runs at them: a herd between it and its spot isn't outrun, seen from afar or already on it.
async fn ahead(server: &Server) -> R<()> {
    let case = "defense/calmahead";
    let feed = stage(server, "big-biter", 20, 40, -2).await?;
    check!(
        case,
        !goes(&feed, 60).await?,
        "it doesn't run into a herd it sees from afar"
    );
    modl(server, "for i,u in ipairs(storage.foes) do u.teleport({16+i%5,-2+math.floor(i/5)}) end rcon.print(1)").await?;
    check!(
        case,
        !goes(&feed, 42).await?,
        "nor into one already on it, though the spot is farther than they are"
    );
    Ok(())
}

/// Big biters on it from every side: running is never refused. The same herd only in front, 20 tiles off, is run into.
async fn round(server: &Server) -> R<()> {
    let case = "defense/calmround";
    let feed = stage(server, "big-biter", 12, 40, 0).await?;
    modl(server, "for i,u in ipairs(storage.foes) do local a,d=(i-1)*math.pi/6,3+(i-1)%4 u.teleport({d*math.cos(a),d*math.sin(a)}) end rcon.print(1)").await?;
    let went = feed.game.tool("walk_to", json!({"x": 60, "y": 0})).await?;
    let said = format!("{:?} {}", went.result, went.error);
    check!(
        case,
        went.ok && !said.contains("sure death") && said.contains("risky way"),
        "surrounded, it runs, warned: {said}"
    );
    let _ = feed.game.tool("stop", json!({})).await?;
    modl(server, "storage.engineers[0].entity.teleport({0,0}) for i,u in ipairs(storage.foes) do u.teleport({20+i%4,-2+math.floor(i/4)}) end rcon.print(1)").await?;
    let went = feed.game.tool("walk_to", json!({"x": 60, "y": 0})).await?;
    check!(
        case,
        !went.ok && went.error.contains("sure death"),
        "not into them when they are in front, nor up to them: {:?} {}",
        went.result,
        went.error
    );
    Ok(())
}

/// A few small ones ahead, with a loaded gun: it goes, warned.
async fn few(server: &Server) -> R<()> {
    let case = "defense/calmfew";
    let feed = stage(server, "small-biter", 3, 30, 0).await?;
    modl(server, &format!(
        "local e={E} e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=50}} rcon.print(1)"
    ))
    .await?;
    let went = feed.game.tool("walk_to", json!({"x": 60, "y": 0})).await?;
    let said = format!("{:?} {}", went.result, went.error);
    check!(
        case,
        went.ok && !said.contains("sure death") && said.contains("risky way"),
        "it goes, warned: {said}"
    );
    // The same rounds in the pack and none in the gun: as good a gun, and nobody unarmed. No rounds at all: unarmed.
    let told: Value = serde_json::from_str(&modl(server, &format!(
        "local e={E} local C=mod('knowledge.calm') local to={{x=e.position.x+60,y=e.position.y}} local slot=e.get_inventory(defines.inventory.character_ammo)[1] \
         local function look() local v=C.may(e,to,'work').v return {{v and v.damage or -1, C.outrun(e,to) or ''}} end local out={{}} \
         slot.set_stack{{name='firearm-magazine',count=10}} out[1]=look() slot.clear() e.get_main_inventory().insert{{name='firearm-magazine',count=10}} out[2]=look() \
         e.get_main_inventory().remove{{name='firearm-magazine',count=10}} out[3]=look() rcon.print(helpers.table_to_json(out))"
    ))
    .await?)
    .map_err(|e| e.to_string())?;
    check!(
        case,
        told[0] == told[1] && told[1][1] == json!("") && told[2][1] != json!(""),
        "in the gun, in the pack, none at all: {told}"
    );
    Ok(())
}

/// What is about is kept: what turns up after an ask found nobody is seen once that answer is old (units half a second, what
/// stands ten), and the next ask after it has gone says so.
async fn kept(server: &Server) -> R<()> {
    let case = "defense/calmkept";
    stage(server, "small-biter", 0, 30, 0).await?;
    let ask = format!(
        "local e={E} local m=mod('knowledge.calm').may(e,{{x=e.position.x+60,y=e.position.y}},'work') rcon.print(m.code or 'safe')"
    );
    let before = modl(server, &ask).await?;
    foes(server, "small-biter", 3, 30, 0).await?;
    wait_ticks(server, 40).await?;
    let units = modl(server, &ask).await?;
    modl(
        server,
        "for _,u in pairs(storage.foes) do u.destroy() end storage.foes={} rcon.print(1)",
    )
    .await?;
    let gone = modl(server, &ask).await?;
    // (One an expansion puts down is told of by the game: seen at once.)
    foes(server, "medium-worm-turret", 1, 30, 4).await?;
    modl(
        server,
        "script.get_event_handler(defines.events.on_biter_base_built){entity=storage.foes[1]} rcon.print(1)",
    )
    .await?;
    let settled = modl(server, &ask).await?;
    modl(
        server,
        "for _,u in pairs(storage.foes) do u.destroy() end storage.foes={} rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 620).await?;
    let quiet = modl(server, &ask).await?;
    foes(server, "medium-worm-turret", 1, 30, 4).await?;
    wait_ticks(server, 620).await?;
    let worm = modl(server, &ask).await?;
    let said = [before, units, gone, settled, quiet, worm].map(|s| s.trim().to_string());
    check!(
        case,
        said[0] == "safe"
            && said[1] != "safe"
            && said[2] == "safe"
            && said[3] != "safe"
            && said[4] == "safe"
            && said[5] != "safe",
        "nobody, biters, gone, an expansion's worm, gone, a script's worm: {said:?}"
    );
    Ok(())
}

/// One whose harm can't be read is deadly alone where the way comes within its sight, and no matter where it doesn't.
async fn unread(server: &Server) -> R<()> {
    let case = "defense/calmunread";
    let feed = stage(server, "small-demolisher", 1, 60, 0).await?;
    let went = feed.game.tool("walk_to", json!({"x": 56, "y": 0})).await?;
    check!(
        case,
        !went.ok,
        "it doesn't walk up to stompers: {}",
        went.error
    );
    modl(
        server,
        "for _,u in pairs(storage.foes) do u.destroy() end storage.foes={} rcon.print(1)",
    )
    .await?;
    foes(server, "small-demolisher", 1, 30, 90).await?;
    let far = tool(&feed, "walk_to", json!({"x": 56, "y": 0})).await?;
    check!(
        case,
        far["warning"].is_null(),
        "ones out of sight of the way are no matter: {far}"
    );
    Ok(())
}

/// A ghost under a worm's reach goes by who asks, like any way: the player's order unless it is sure death, the risk said; so
/// many there that the seconds make it death are refused, naming the worm; the mod's own work leaves one that takes three quarters.
async fn ghost(server: &Server) -> R<()> {
    let case = "defense/calmghost";
    let mut feed = stage(server, "small-biter", 0, 0, 0).await?;
    server.lua("script.on_event(defines.events.on_entity_damaged,function(ev) if ev.entity.type=='character' then storage.hurt=(storage.hurt or 0)+ev.final_damage_amount end end) rcon.print(1)").await?;
    const REC: &str = "local r for _,id in ipairs(mod('util').engineer_order()) do r=r or storage.engineers[id] end local e=r.entity local s=e.surface ";
    // (A live worm 24 tiles past the ghosts' spot, the engineer out of its reach; `n` ghosts in the one cell.)
    let scene = |n: u32| {
        format!(
            "{REC}mod('jobs').cancel(r) r.job=nil for _,o in pairs(s.find_entities_filtered{{type={{'turret','fire','entity-ghost','container','projectile','stream','sticker'}}}}) do if o.valid then o.destroy() end end \
             e.teleport({{0,0}}) e.health=e.max_health e.destructible=true e.clear_items_inside() e.insert{{name='wooden-chest',count={n}}} e.force.chart(s,{{{{-100,-100}},{{100,100}}}}) \
             s.create_entity{{name='big-worm-turret',position={{60,0}},force='enemy'}} for i=0,{n}-1 do s.create_entity{{name='entity-ghost',inner_name='wooden-chest',position={{33.5+i%6,0.5+math.floor(i/6)}},force=e.force}} end \
             local v=mod('knowledge.calm').may(e,{{x=36,y=4}},'work',{{stay={n},back=true}}).v "
        )
    };
    // (At 85 in 100 of what it can take: an order goes, the mod's own work doesn't.)
    const HURT: &str = "e.health=math.min(e.max_health,v.damage/0.85-(v.pool-e.health)) v=mod('knowledge.calm').may(e,{x=36,y=4},'work',{stay=1,back=true}).v ";
    const TOLD: &str = "rcon.print(math.ceil(v.damage)..' '..math.floor(v.pool))";
    const CHESTS: &str =
        "rcon.print(game.surfaces[1].count_entities_filtered{name='wooden-chest'})";
    let build = json!({"x": 36, "y": 2, "radius": 5, "by_hand": true});

    let told = modl(server, &format!("{}{HURT}{TOLD}", scene(1))).await?;
    let figures: Vec<f64> = told
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    check!(
        case,
        figures.len() == 2 && figures[0] >= 0.75 * figures[1] && figures[0] < figures[1],
        "scene: three quarters or more, and survivable: {told}"
    );
    server.lua("storage.hurt=0 rcon.print(1)").await?;
    let went = feed.game.tool("build_ghosts", build.clone()).await?;
    wait_ticks(server, 420).await?;
    let built = num(server, CHESTS).await?;
    feed.poll().await?;
    let done = feed
        .of("job_done")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    let back = feed.game.tool("walk_to", json!({"x": 0, "y": 0})).await?;
    wait_ticks(server, 420).await?;
    let lost = server.lua("local c=game.surfaces[1].find_entities_filtered{type='character'}[1] rcon.print(math.floor(storage.hurt or 0)..' '..(c and math.floor(c.position.x) or 999))").await?;
    let lost: Vec<f64> = lost
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    println!(
        "{case}: foretold {} against {}, lost {}",
        figures[0],
        figures[1],
        lost.first().copied().unwrap_or(-1.0)
    );
    check!(
        case,
        went.ok && built == 1.0 && done.contains("risky way"),
        "an order: built, and the risk is said: {} {built} {done}",
        went.error
    );
    check!(
        case,
        back.ok && lost.len() == 2 && lost[0] > 0.0 && lost[0] <= figures[0] && lost[1] < 10.0,
        "it came out, having lost no more than foretold: {lost:?} against {}",
        figures[0]
    );

    let told = modl(server, &format!("{}{TOLD}", scene(30))).await?;
    let went = feed.game.tool("build_ghosts", build.clone()).await?;
    wait_ticks(server, 420).await?;
    feed.poll().await?;
    let done = feed
        .of("job_done")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    let said = format!("{:?} {} {done}", went.result, went.error);
    let built = num(server, CHESTS).await?;
    check!(
        case,
        built == 0.0 && said.contains("too dangerous there (big-worm-turret)"),
        "30 ghosts are death, and the worm is named ({told}): {built} {said}"
    );

    const WORK: &str = "local ok,why=pcall(mod('jobs').start,r,'ghosts',{x=36,y=2,radius=5,by_hand=true}) rcon.print(ok and 'started' or tostring(why))";
    let told = modl(server, &format!("{}{HURT}{TOLD}", scene(1))).await?;
    let first = modl(server, &format!("{REC}{WORK}")).await?;
    wait_ticks(server, 420).await?;
    let built = num(server, CHESTS).await?;
    check!(
        case,
        built == 0.0,
        "the mod's own work leaves it ({told}): {built} {first}"
    );
    modl(server, "for _,w in pairs(game.surfaces[1].find_entities_filtered{type={'turret','fire'},force='enemy'}) do w.destroy() end rcon.print(1)").await?;
    let then = modl(
        server,
        &format!("{REC}mod('jobs').cancel(r) r.job=nil {WORK}"),
    )
    .await?;
    wait_ticks(server, 420).await?;
    let built = num(server, CHESTS).await?;
    check!(
        case,
        built == 1.0,
        "the worm gone, it is built: {built} {then}"
    );
    Ok(())
}

/// A ghost 5 tiles past a worm's range is built: the margin over a range is 2.
async fn edge(server: &Server) -> R<()> {
    let case = "defense/wayedge";
    let mut feed = stage(server, "big-worm-turret", 1, 47, 4).await?;
    modl(server, &format!(
        "local e={E} e.insert{{name='wooden-chest',count=1}} e.surface.create_entity{{name='entity-ghost',inner_name='wooden-chest',position={{1.5,1.5}},force=e.force}} rcon.print(1)"
    ))
    .await?;
    let _ = feed
        .game
        .tool(
            "build_ghosts",
            json!({"x": 1, "y": 1, "radius": 4, "by_hand": true}),
        )
        .await?;
    wait_ticks(server, 600).await?;
    feed.poll().await?;
    let built = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name='wooden-chest'})",
    )
    .await?;
    check!(case, built == 1.0, "it's out of the worm's reach: {built}");
    Ok(())
}

/// A walk of the mod's own to a quiet spot with biters between isn't begun.
async fn behind_them(server: &Server) -> R<()> {
    let case = "defense/waybehind";
    stage(server, "medium-biter", 12, 30, 0).await?;
    let said = modl(
        server,
        "local r for _,id in ipairs(mod('util').engineer_order()) do r=r or storage.engineers[id] end \
         local ok,why=pcall(mod('job.jobs_walking').check_spot,r,{x=80,y=0}) rcon.print(ok and 'goes' or tostring(why))",
    )
    .await?;
    check!(
        case,
        said.contains("too dangerous"),
        "the way counts, not only its end: {said}"
    );
    Ok(())
}

/// The same enemies coming nearer turn it back: how many there are changes nothing.
async fn closer(server: &Server) -> R<()> {
    let case = "defense/calmcloser";
    let mut feed = stage(server, "behemoth-biter", 20, 22, 43).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let went = feed.game.tool("walk_to", json!({"x": 50, "y": 0})).await?;
    check!(case, went.ok, "nothing is near the way yet: {}", went.error);
    // (The way has been looked at once with them where they were.)
    wait_ticks(server, 45).await?;
    modl(server, "for i,u in ipairs(storage.foes) do u.teleport({28+i%5,8+math.floor(i/5)}) end rcon.print(1)").await?;
    wait_ticks(server, 150).await?;
    feed.poll().await?;
    let why = feed
        .of("job_failed")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    check!(
        case,
        why.contains("Turned back"),
        "they came onto the way: {why}"
    );
    Ok(())
}

/// What the deaths cases start with: a corpse with plates on it at `x`, and the engineer back at the middle with nothing.
async fn corpse(server: &Server, feed: &mut Feed, x: i32) -> R<()> {
    modl(server, &format!(
        "local e={E} e.destructible=true e.teleport({{{x},0}}) e.insert{{name='copper-plate',count=30}} e.die() rcon.print(1)"
    ))
    .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    modl(
        server,
        "local r=storage.engineers[0] r.deaths=nil mod('jobs').cancel(r) r.job=nil rcon.print(1)",
    )
    .await?;
    Ok(())
}

/// Before a risky trip it arms from its chests: after a death the pack is empty.
async fn armed(server: &Server) -> R<()> {
    let case = "defense/calmarm";
    let mut feed = stage(server, "small-worm-turret", 1, 70, 0).await?;
    corpse(server, &mut feed, 48).await?;
    chest(
        server,
        -6,
        "{'heavy-armor',1},{'submachine-gun',1},{'firearm-magazine',50}",
    )
    .await?;
    let went = tool(&feed, "recover_corpse", json!({"force": true})).await?;
    check!(case, went["after"].is_string(), "it arms first: {went}");
    Ok(())
}

/// A bite beside its corpse grabs it at once: the trip that was walking to it ends with what that got.
async fn grabbed(server: &Server) -> R<()> {
    let case = "defense/calmgrab";
    let mut feed = stage(server, "small-worm-turret", 0, 70, 0).await?;
    corpse(server, &mut feed, 48).await?;
    tool(&feed, "recover_corpse", json!({"force": true})).await?;
    // (In one command: the bite comes before the trip's own look.)
    modl(server, &format!(
        "local e={E} e.teleport({{47,0}}) local u=e.surface.create_entity{{name='small-biter',position={{47,3}},force='enemy'}} u.disabled_by_script=true e.damage(1,'enemy','physical',u,u) u.destroy() rcon.print(1)"
    ))
    .await?;
    feed.until(server, case, 60.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    let done = feed
        .of("job_done")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    check!(
        case,
        done.contains("recovered"),
        "the trip ends with what it got: {done} {:?}",
        feed.of("job_failed").last()
    );
    Ok(())
}

/// A forced trip it died on isn't gone for again, one that waited for the arming too.
async fn again(server: &Server) -> R<()> {
    let case = "defense/calmagain";
    let mut feed = stage(server, "small-worm-turret", 1, 70, 0).await?;
    corpse(server, &mut feed, 48).await?;
    chest(
        server,
        -30,
        "{'heavy-armor',1},{'submachine-gun',1},{'firearm-magazine',50}",
    )
    .await?;
    tool(&feed, "recover_corpse", json!({"force": true})).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let look = "local j=storage.engineers[0].job rcon.print(j and j.kind or 'none')";
    let begin = std::time::Instant::now();
    while modl(server, look).await?.trim() != "recover" {
        check!(
            case,
            begin.elapsed().as_secs() < 90,
            "the trip is never under way"
        );
    }
    corpse(server, &mut feed, 1).await?;
    let second = feed
        .game
        .tool("recover_corpse", json!({"force": true, "x": 48, "y": 0}))
        .await?;
    check!(
        case,
        !second.ok && second.error.contains("died on that very trip"),
        "not the same trip again: {}",
        second.error
    );
    Ok(())
}

/// A risky way is said, for ghosts too.
async fn warned(server: &Server) -> R<()> {
    let case = "defense/calmwarn";
    let mut feed = stage(server, "small-biter", 2, 14, 6).await?;
    modl(server, &format!(
        "local e={E} e.insert{{name='wooden-chest',count=1}} e.surface.create_entity{{name='entity-ghost',inner_name='wooden-chest',position={{12.5,0.5}},force=e.force}} rcon.print(1)"
    ))
    .await?;
    let started = tool(
        &feed,
        "build_ghosts",
        json!({"x": 12, "y": 0, "radius": 4, "by_hand": true}),
    )
    .await?;
    feed.until(server, "the build", 60.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    let said = format!(
        "{started} {}",
        feed.of("job_done")
            .last()
            .map_or(String::new(), |e| e["data"].to_string())
    );
    check!(case, said.contains("A risky way"), "it says so: {said}");
    Ok(())
}

/// Its pack left in a chest 60 tiles east: what `fetch_left` answers, whether it is still `fresh` and how long it then waits.
const FETCH: &str = "local r=storage.engineers[0] local e=r.entity r.defense={kit_on=true} \
    local c=e.surface.create_entity{name='steel-chest',position={60,0},force=e.force} \
    c.insert{name='submachine-gun'} c.insert{name='firearm-magazine',count=30} local L=mod('left_pack') \
    L.add(r,c,'submachine-gun',1) L.add(r,c,'firearm-magazine',30) ";
const LOOK: &str = "local went=mod('kit_stock').fetch_left(r) local left=r.pack_left \
    rcon.print(tostring(went)..' '..tostring(left.fresh)..' '..tostring(left.next and left.next-game.tick))";

/// The pack it left in a chest is fetched by itself, so by the way a trip of its own is judged: with biters near the way it
/// waits and goes once they are gone; a quiet nest beside the way, its units in, keeps it from nothing.
async fn pack_left(server: &Server) -> R<()> {
    let case = "defense/calmpack";
    // (30 tiles off the way, and past what would be chasing it.)
    let _feed = stage(server, "small-biter", 3, 30, 30).await?;
    let near = modl(server, &format!("{FETCH}{LOOK}")).await?;
    check_eq!(
        case,
        near.trim(),
        "false true 3600",
        "biters near the way: it waits"
    );
    let gone = modl(server, &format!(
        "for _,u in ipairs(storage.foes) do u.destroy() end local r=storage.engineers[0] r.pack_left.next=game.tick {LOOK}"
    ))
    .await?;
    check!(
        case,
        gone.starts_with("true"),
        "they are gone: it goes: {gone}"
    );
    holds::field(server, "").await?;
    let nest = modl(server, &format!(
        "local n=game.surfaces[1].create_entity{{name='biter-spawner',position={{30,8}},force='enemy'}} n.disabled_by_script=true {FETCH}{LOOK}"
    ))
    .await?;
    check!(
        case,
        nest.starts_with("true"),
        "a quiet nest 8 tiles off the way: it goes: {nest}"
    );
    Ok(())
}

/// A mod whose corpses last 170 seconds.
fn short_lived_corpses() -> (String, Vec<(String, String)>) {
    let info = r#"{"name": "short-corpse-fixture", "version": "1.0.0", "title": "Short corpses", "author": "test", "factorio_version": "2.1", "dependencies": ["base"]}"#;
    let data = "data.raw['character-corpse']['character-corpse'].time_to_live = 170 * 60";
    (
        "short-corpse-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// How long the corpse lasts is told at the death, and once more when little is left.
async fn last_call(server: &Server) -> R<()> {
    let case = "defense/calmlast";
    let mut feed = stage(server, "small-worm-turret", 1, 50, 0).await?;
    corpse(server, &mut feed, 48).await?;
    let died = feed
        .of("engineer_died")
        .last()
        .map_or(Value::Null, |e| e["data"].clone());
    let left = died["corpse_seconds_left"].as_u64().unwrap_or(0);
    check!(
        case,
        (100..=170).contains(&left),
        "told at the death: {died}"
    );
    feed.until(server, "the last call", 60.0, |f| {
        f.of("corpse_unsafe")
            .iter()
            .any(|e| e["data"]["danger"] == "it disappears soon")
    })
    .await?;
    Ok(())
}
