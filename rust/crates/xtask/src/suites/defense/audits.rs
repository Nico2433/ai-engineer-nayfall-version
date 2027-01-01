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
