//! What a siege's turret filter and a spidertron's aim leave behind: a parked one in a clear it has no part in, and a thing that dies
//! with a setting switched. `CASE=aimparked,aimgone,turretgone` (a player's mining is the `players` suite's).

use super::*;

/// The cases of this file that were asked for, on one world each.
pub(super) async fn cases(session: &Session, options: impl Fn() -> StartOptions) -> R<()> {
    if wanted("aimparked") {
        session.server(options(), parked).await?;
    }
    if wanted("aimgone") {
        session.server(options(), aim_gone).await?;
    }
    if wanted("turretgone") {
        session.server(options(), turret_gone).await?;
    }
    Ok(())
}

/// A spidertron `v` its owner lets fire by itself, the engineer in its seat and its aim switched off.
const SWITCHED: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface \
    local v=s.create_entity{name='spidertron',position={-12,10},force='player'} storage.v=v \
    v.vehicle_automatic_targeting_parameters={auto_target_with_gunner=true,auto_target_without_gunner=true} \
    v.set_driver(e) mod('spider_aim').switch(r,v,false) ";

/// `aim(v)`: its own targeting, with a gunner and without.
const AIM: &str = "local function aim(v) local p=v.vehicle_automatic_targeting_parameters \
    return tostring(p.auto_target_with_gunner)..' '..tostring(p.auto_target_without_gunner) end ";

async fn parked(server: &Server) -> R<()> {
    let case = "defense/aimparked";
    let mut feed = kitnext::world(server).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    gun_only(server, 100).await?;
    // (One nest far off: a fight it takes on foot with this gun, and a walk long enough to look in.)
    modl(server, "storage.engineers[0].entity.surface.create_entity{name='biter-spawner',position={90,0},force='enemy'} rcon.print(1)").await?;
    feed.poll().await?;
    tool(&feed, "clear", json!({"x": 84, "y": 0, "on_foot": true})).await?;
    let off = modl(
        server,
        &format!("{AIM}{SWITCHED}v.set_driver(nil) rcon.print(aim(v))"),
    )
    .await?;
    check_eq!(case, off.trim(), "false false", "switched off");
    wait_ticks(server, 180).await?;
    let got = modl(
        server,
        &format!(
            "{AIM}local j=storage.engineers[0].job rcon.print(tostring(j and j.kind)..' '..aim(storage.v))"
        ),
    )
    .await?;
    check_eq!(
        case,
        got.trim(),
        "clear true true",
        "the owner's setting is back, the clear on foot still under way"
    );
    Ok(())
}

async fn aim_gone(server: &Server) -> R<()> {
    let _feed = kitnext::world(server).await?;
    let got = modl(
        server,
        &format!(
            "{AIM}game.forces.player.create_ghost_on_entity_death=true {SWITCHED}v.die('enemy') \
             local g=s.find_entities_filtered{{type='entity-ghost',ghost_name='spidertron'}}[1] local _,n=g.revive() rcon.print(aim(n))"
        ),
    )
    .await?;
    check_eq!(
        "defense/aimgone",
        got.trim(),
        "true true",
        "destroyed with its aim off, what is built from its ghost has the owner's"
    );
    Ok(())
}

async fn turret_gone(server: &Server) -> R<()> {
    let case = "defense/turretgone";
    let _feed = kitnext::world(server).await?;
    modl(
        server,
        "game.forces.player.create_ghost_on_entity_death=true rcon.print(1)",
    )
    .await?;
    let got = modl(
        server,
        "local r=storage.engineers[0] local s=r.entity.surface local t=s.create_entity{name='gun-turret',position={20,20},force='player'} \
         mod('turret_filter').set({t},{'small-worm-turret'}) r.job={kind='clear',describe='a siege',stage='none',siege={filtered={t}}} \
         t.die('enemy') r.job=nil \
         local g=s.find_entities_filtered{type='entity-ghost',ghost_name='gun-turret'}[1] local _,n=g.revive() \
         rcon.print(tostring(n.ignore_unprioritised_targets)..' '..#n.priority_targets)",
    )
    .await?;
    check_eq!(
        case,
        got.trim(),
        "false 0",
        "a siege's turret is built again shooting everything"
    );
    // The other things with "turret" in their type: asked whether they ignore targets, and one dies (a raise there fails the run).
    let read = modl(
        server,
        "local s=storage.engineers[0].entity.surface local out={} \
         for _,n in ipairs({'artillery-turret','small-worm-turret'}) do \
           local x=s.create_entity{name=n,position={n=='artillery-turret' and 30 or -60,-20},force=n=='artillery-turret' and 'player' or 'enemy'} \
           local ok=pcall(function() return x.ignore_unprioritised_targets end) out[#out+1]=n..' '..(ok and 'read' or 'raises') x.die() end \
         rcon.print(table.concat(out,', '))",
    )
    .await?;
    println!("read\tturretgone\t{}", read.trim());
    Ok(())
}
