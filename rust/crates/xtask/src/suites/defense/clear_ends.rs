//! How a `clear` ends or reacts: bitten outside its fight, a fall back under a job set aside, one measure for setting out and calling
//! off, turrets left by a cut, and spidertrons sent ahead. `CASE=clearbitten`.

use super::siege_guns::gear;
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("clearbitten") {
        session.server(options(), bitten).await?;
    }
    Ok(())
}

/// `gear` with the gun alone: no second gun, no rocket.
async fn gun_only(server: &Server, rounds: i32) -> R<()> {
    gear(server, 1, rounds).await?;
    modl(server, "local e=storage.engineers[0].entity e.get_inventory(defines.inventory.character_guns)[2].clear() e.get_inventory(defines.inventory.character_ammo)[2].clear() rcon.print(1)").await?;
    Ok(())
}

async fn say(server: &Server, code: &str) -> R<String> {
    Ok(modl(server, code).await?.trim().to_string())
}

/// Waits until `code` prints "true".
async fn until(server: &Server, what: &str, seconds: f64, code: &str) -> R<()> {
    server
        .until(what, seconds, async || {
            Ok((say(server, code).await? == "true").then_some(()))
        })
        .await
}

const NEST: &str = "local e=storage.engineers[0].entity local s=e.surface \
    for _,n in ipairs({{'small-worm-turret',80,0},{'biter-spawner',84,6},{'biter-spawner',84,-6},{'biter-spawner',90,0},{'biter-spawner',83,0}}) do \
    s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end ";

const JOB: &str = "local j=storage.engineers[0].job rcon.print(j and (j.kind..' '..tostring(j.stage or '')) or 'none')";

async fn bitten(server: &Server) -> R<()> {
    let case = "defense/clearbitten";
    let feed = kitnext::world(server).await?;
    // Played: making its turrets for a siege, biters on it.
    gear(server, 60, 100).await?;
    modl(server, &format!("{NEST} e.insert{{name='iron-plate',count=600}} e.insert{{name='copper-plate',count=300}} e.insert{{name='piercing-rounds-magazine',count=400}} rcon.print(1)")).await?;
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    until(server, "it makes its turrets", 60.0, "local r=storage.engineers[0] local j=r.job rcon.print(tostring(j~=nil and j.stage=='siege_prepare' and r.entity.crafting_queue_size>0))").await?;
    modl(server, "local e=storage.engineers[0].entity for i=1,4 do local u=e.surface.create_entity{name='medium-biter',position={e.position.x-3,e.position.y+i-2},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} end rcon.print(1)").await?;
    let reacted = until(server, "it reacts to the bite", 8.0, "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='evade' and j.aside~=nil and j.aside.kind=='clear'))").await;
    check!(
        case,
        reacted.is_ok(),
        "bitten while it crafts: {} at {}% health",
        say(server, JOB).await?,
        say(
            server,
            "local e=storage.engineers[0].entity rcon.print(math.floor(100*e.health/e.max_health))"
        )
        .await?
    );
    until(
        server,
        "the clear goes on",
        90.0,
        "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='clear'))",
    )
    .await?;
    // Every stage of a clear, on foot: only its fight answers a bite itself; an enemy only in reach cuts none of them.
    gun_only(server, 100).await?;
    let asked = say(server, "local r=storage.engineers[0] local e=r.entity local J=mod('jobs') local out={} \
        for _,s in ipairs({'pick','prepare','muster','siege_prepare','siege_muster','artillery','board','drive','sally_arm','sally_fill','sally_go','recover', \
            'guard','approach','wait','reload','advance','fight','flee','hunt','siege_approach','siege_fire','atomic_go','atomic_fire','atomic_flee'}) do \
          r.job={kind='clear',stage=s,plan={},group={},stand={x=0,y=0}} local how,why=J.may_break(r,'hit') local near=J.may_break(r,'near') \
          if how=='keep' and near==nil then out[#out+1]=s end end \
        local w=e.surface.create_entity{name='small-worm-turret',position={10,0},force='enemy'} \
        r.job={kind='clear',stage='recover',plan={},group={w},stand={x=0,y=0}} local _,why=J.may_break(r,'hit') out[#out+1]='worm:'..tostring(why) \
        w.destroy() r.job=nil rcon.print(table.concat(out,' '))").await?;
    check_eq!(
        case,
        asked.as_str(),
        "pick prepare siege_prepare siege_muster artillery board drive sally_arm sally_fill sally_go recover worm:fighting",
        "the stages a bite (and no more) has it react in, and the walk back under a worm"
    );
    Ok(())
}
