//! Read in an outside audit of the defending side, played here: what a fortify says of turrets it can't load, what was borrowed
//! goes back, a reload walk whose fight ends, and nothing made while the base isn't read.
use super::*;
use crate::harness::Session;

/// The asked ones of these cases, each on a server of its own.
pub(super) async fn audit_cases(session: &Session) -> R<()> {
    let own = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("fortifyrounds") {
        session.server(own(), fortify_rounds).await?;
    }
    if wanted("lentback") {
        session.server(own(), lent_back).await?;
    }
    if wanted("reloadends") {
        session.server(own(), reload_ends).await?;
    }
    if wanted("kitguns") {
        session.server(own(), kit_guns).await?;
    }
    Ok(())
}

/// The engineer in an empty, charted world; `more`: the scene (Lua: `r`, `e`, `s`).
async fn lay(server: &Server, more: &str) -> R<()> {
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() r.rests=nil r.built=r.built or {{}} r.defense={{kit_on=false}} storage.job_log=nil \
             s.request_to_generate_chunks({{0,0}},6) s.force_generate_chunk_requests() game.forces.player.chart(s,{{{{-160,-160}},{{160,160}}}}) {more} rcon.print(1)"
        ),
    )
    .await?;
    Ok(())
}

/// Behemoths by a chest 60 tiles off, standing until somebody comes within their sight.
const GUARDED: &str = "local c=s.create_entity{name='steel-chest',position={60.5,0.5},force='player'} c.destructible=false mod('memory').designate(r,c,'kit') \
     for i=1,4 do local b=s.create_entity{name='behemoth-biter',position={60+i,6},force='enemy'} b.commandable.set_command{type=defines.command.stop,distraction=defines.distraction.by_enemy} end \
     r.defense.last={position={x=40,y=0},tick=game.tick,what='medium-biter',attackers=80}";

/// What a fortify says first, of rounds (and turrets) at a chest it can't go to.
async fn fortify_says(server: &Server, feed: &mut Feed, more: &str) -> R<String> {
    lay(server, &format!("{GUARDED} {more}")).await?;
    let said = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": false}),
    )
    .await?;
    Ok(said.to_string())
}

pub(super) async fn fortify_rounds(server: &Server) -> R<()> {
    let case = "defense/fortifyrounds";
    let mut feed = world(server).await?;
    // Four turrets that hold rounds stand there already.
    let held = fortify_says(
        server,
        &mut feed,
        "game.forces.player.recipes['rocket-turret'].enabled=false c.insert{name='firearm-magazine',count=400} for _,p in ipairs({{-5,-5},{5,-5},{-5,5},{5,5}}) do local t=s.create_entity{name='gun-turret',position=p,force='player'} t.insert{name='firearm-magazine',count=8} end",
    )
    .await?;
    println!("fortify rounds, held: {held}");
    modl(server, "local r=storage.engineers[0] mod('jobs').cancel(r) for _,x in pairs(game.surfaces[1].find_entities_filtered{name={'gun-turret','steel-chest','behemoth-biter'}}) do x.destroy() end rcon.print(1)").await?;
    // Two turrets in the pack, two more and the rounds in the chest.
    let both = fortify_says(
        server,
        &mut feed,
        "c.insert{name='gun-turret',count=2} c.insert{name='piercing-rounds-magazine',count=400} e.insert{name='gun-turret',count=2}",
    )
    .await?;
    println!("fortify rounds, both: {both}");
    check!(
        case,
        !held.contains("stand empty"),
        "turrets that hold rounds aren't called empty: {held}"
    );
    check!(
        case,
        both.contains("2 turret(s) will stand empty"),
        "the two it can lay will stand empty, and it says so: {both}"
    );
    Ok(())
}

/// Borrowed turrets whose way back is refused: given back once it is free.
pub(super) async fn lent_back(server: &Server) -> R<()> {
    let case = "defense/lentback";
    let _feed = world(server).await?;
    lay(
        server,
        "local c=s.create_entity{name='steel-chest',position={60.5,0.5},force='player'} c.destructible=false c.insert{name='gun-turret',count=3} storage.lender=c \
         for i=1,4 do local b=s.create_entity{name='behemoth-biter',position={60+i,6},force='enemy'} b.commandable.set_command{type=defines.command.stop,distraction=defines.distraction.by_enemy} end \
         mod('defense').kit.lend(r,'gun-turret',3,{c}) c.remove_item{name='gun-turret',count=3} e.insert{name='gun-turret',count=3}",
    )
    .await?;
    wait_ticks(server, 900).await?;
    const AT: &str = "rcon.print(storage.lender.get_item_count('gun-turret')..' '..storage.engineers[0].entity.get_item_count('gun-turret'))";
    let while_there = modl(server, AT).await?;
    modl(server, "for _,b in pairs(game.surfaces[1].find_entities_filtered{name='behemoth-biter'}) do b.destroy() end storage.engineers[0].rests=nil game.speed=5 rcon.print(1)").await?;
    let back = server
        .until(&format!("{case}: given back"), 60.0, async || {
            Ok((modl(server, AT).await?.trim() == "3 0").then_some(()))
        })
        .await;
    server.lua("game.speed=1 rcon.print(1)").await?;
    println!(
        "lent back: while they stood {}, then {}",
        while_there.trim(),
        modl(server, AT).await?.trim()
    );
    check_eq!(
        case,
        while_there.trim(),
        "0 3",
        "nobody walks in among them"
    );
    back?;
    Ok(())
}

/// A turret under attack is walked to for its reload; the fight there ends half-way, with a crowd beside the way ahead. The rest
/// is a walk under way: it goes on, or gets back, and doesn't stop where it is.
pub(super) async fn reload_ends(server: &Server) -> R<()> {
    let case = "defense/reloadends";
    let _feed = world(server).await?;
    lay(
        server,
        "e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'} \
         e.get_inventory(defines.inventory.character_ammo).insert{name='firearm-magazine',count=50} e.insert{name='firearm-magazine',count=100} \
         local t=s.create_entity{name='gun-turret',position={110,0},force='player'} t.destructible=false r.built[t.unit_number]=t storage.turret=t \
         local u=s.create_entity{name='small-biter',position={116,0},force='enemy'} u.disabled_by_script=true storage.foe=u \
         for i=1,10 do s.create_entity{name='small-biter',position={60+i,8},force='enemy'}.disabled_by_script=true end",
    )
    .await?;
    const AT: &str = "local e=storage.engineers[0].entity rcon.print(math.floor(e.position.x)..' '..storage.turret.get_inventory(defines.inventory.turret_ammo).get_item_count())";
    server
        .until(&format!("{case}: on its way"), 30.0, async || {
            let at = modl(server, AT).await?;
            let x: i64 = at
                .split_whitespace()
                .next()
                .and_then(|x| x.parse().ok())
                .unwrap_or(0);
            Ok((x >= 25).then_some(()))
        })
        .await?;
    let there = modl(server, AT).await?;
    modl(server, "storage.foe.destroy() rcon.print(1)").await?;
    wait_ticks(server, 1200).await?;
    let end = modl(server, AT).await?;
    let mut words = end.split_whitespace();
    let x: i64 = words.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let rounds: i64 = words.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    println!(
        "reload ends: the fight ended at x {}, 20 s later x {x}, rounds {rounds}",
        there.trim()
    );
    check!(
        case,
        rounds > 0 || x < 10,
        "it goes on to the turret or gets back, and doesn't stop half-way: x {x}, rounds {rounds}"
    );
    Ok(())
}

/// The base not read yet: no gun is made of spare plates, since the better one may lie there.
/// (`armor_again`: bare, its own care makes an armor at once whatever lies about, and some runs it got there before the check.)
pub(super) async fn kit_guns(server: &Server) -> R<()> {
    let case = "defense/kitguns";
    let _feed = world(server).await?;
    lay(
        server,
        "r.armor_again=game.tick+1e6 local c=s.create_entity{name='steel-chest',position={8.5,0.5},force=e.force} c.insert{name='submachine-gun',count=1} c.insert{name='modular-armor',count=1} \
         settings.global['ai-engineer-use-force-production']={value=true} mod('supply').ready(r) \
         for _,i in ipairs({{'iron-plate',200},{'copper-plate',200},{'iron-gear-wheel',100},{'steel-plate',100},{'electronic-circuit',100},{'advanced-circuit',50}}) do e.insert{name=i[1],count=i[2]} end",
    )
    .await?;
    server
        .until(&format!("{case}: the base read"), 30.0, async || {
            Ok((modl(
                server,
                "rcon.print(tostring(mod('supply').ready(storage.engineers[0])))",
            )
            .await?
            .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    let got = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local d=r.defense local S=mod('supply') \
         d.kit_on=true d.kit_run={stage=5,sig='',tick=game.tick-1,unit=e.unit_number,surface=e.surface.index} \
         local v=storage.base_supply.views[e.unit_number] v.cur,v.build,v.answered,v.began,v.asked=nil,nil,nil,game.tick,game.tick \
         local before=tostring(S.look_over(r)) for i=1,2 do if d.kit_run then d.kit_run.tick=game.tick-1 mod('defense').kit.step_all() end end \
         local q={} for _,x in pairs(e.crafting_queue or {}) do q[#q+1]=x.recipe end \
         local guns=e.get_inventory(defines.inventory.character_guns) local worn=0 for i=1,#guns do if guns[i].valid_for_read then worn=worn+1 end end \
         rcon.print(before..' '..worn..' '..e.get_inventory(defines.inventory.character_armor).get_item_count()..' ['..table.concat(q,',')..'] '..tostring(r.job and r.job.describe))",
    )
    .await?;
    println!("kit guns: {got}");
    check_eq!(
        case,
        got.trim(),
        "false 0 0 [] nil",
        "not read yet: nothing is made or put on"
    );
    Ok(())
}
