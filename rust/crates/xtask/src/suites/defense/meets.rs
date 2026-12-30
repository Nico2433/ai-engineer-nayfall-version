//! What `meets` says of fights played on the game (`CASE=meets`): made crowds of real units, asked and not fought. And the hunts an
//! order takes, refuses, or takes because its owner insists (`CASE=meetshunt`). No research but where a row names it.

use super::clear_ends::say;
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("meets") {
        session.server(options(), played).await?;
    }
    if wanted("meetshunt") {
        session.server(options(), hunts).await?;
    }
    Ok(())
}

/// The engineer at the middle of an empty world, with nothing researched.
const STAGE: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface \
    local T={'physical-projectile-damage-1','physical-projectile-damage-2','physical-projectile-damage-3','weapon-shooting-speed-1','weapon-shooting-speed-2','weapon-shooting-speed-3'} \
    local function set(armor,gun,ammo,techs) mod('jobs').cancel(r) r.job=nil r.defense={kit_on=false} storage.sally=nil \
      for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
      e.clear_items_inside() e.teleport({0,0}) e.health=e.max_health \
      for _,t in ipairs(T) do e.force.technologies[t].researched=techs or false end \
      if armor then e.get_inventory(defines.inventory.character_armor)[1].set_stack{name=armor} end \
      e.get_inventory(defines.inventory.character_guns)[1].set_stack{name=gun} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{name=ammo,count=100} end \
    local function crowd(groups,still) local units={} for i,g in ipairs(groups) do for k=1,g[2] do \
      local u=s.create_entity{name=g[1],position={g[3]+((k-1)%4)*1.5-2,(g[4] or (i-1)*4)+math.floor((k-1)/4)*1.5-1},force='enemy'} u.disabled_by_script=still units[#units+1]=u end end return units end ";

const UNITS_LEFT: &str =
    "rcon.print(game.surfaces[1].count_entities_filtered{force='enemy',type='unit'})";

async fn world(server: &Server) -> R<Feed> {
    let mut feed = Feed::new(server.game("defense-test"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    Ok(feed)
}

async fn played(server: &Server) -> R<()> {
    let case = "defense/meets";
    world(server).await?;
    // Fights played out (6 times each): these three were lost, these two were won well.
    let rows = [
        (
            "14 small biters and 2 small spitters, pistol, heavy armor",
            "'heavy-armor','pistol','firearm-magazine'",
            "{'small-biter',14,26},{'small-spitter',2,26}",
            false,
        ),
        (
            "1 medium biter and 6 small spitters, submachine gun, heavy armor",
            "'heavy-armor','submachine-gun','firearm-magazine'",
            "{'medium-biter',1,26},{'small-spitter',6,26}",
            false,
        ),
        (
            "6 small and 1 big spitter, shotgun, piercing shells, modular armor, researched",
            "'modular-armor','shotgun','piercing-shotgun-shell',true",
            "{'small-spitter',6,18},{'big-spitter',1,18}",
            false,
        ),
        (
            "8 small spitters, shotgun, piercing shells, bare",
            "nil,'shotgun','piercing-shotgun-shell'",
            "{'small-spitter',8,30}",
            true,
        ),
        (
            "12 small biters, submachine gun, bare",
            "nil,'submachine-gun','firearm-magazine'",
            "{'small-biter',12,30}",
            true,
        ),
    ];
    let mut wrong = Vec::new();
    for (name, gear, groups, meets) in rows {
        let said = say(server, &format!("{STAGE} set({gear}) rcon.print(tostring((mod('match').meets(r,crowd({{{groups}}},true),'together'))))")).await?;
        if said != meets.to_string() {
            wrong.push(format!("{name}: said {said}"));
        }
    }
    check!(case, wrong.is_empty(), "{}", wrong.join("; "));
    same_after_a_shot(server, case).await
}

/// A standing worm that outranges the gun is walked up to: the walk is still to come, so a shot just fired (which slows the
/// legs for a moment) changes nothing in what is said of the fight.
async fn same_after_a_shot(server: &Server, case: &str) -> R<()> {
    let ask = "local r=storage.engineers[0] local _,why=mod('match').meets(r,storage.worm,'together') \
        rcon.print(helpers.table_to_json{speed=r.entity.character_running_speed,why=why or {}})";
    say(server, &format!("{STAGE} set('heavy-armor','submachine-gun','piercing-rounds-magazine') storage.worm=crowd({{{{'medium-worm-turret',1,45}}}},true) rcon.print(1)")).await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let rest: Value = serde_json::from_str(&say(server, ask).await?).map_err(|e| e.to_string())?;
    say(server, "local e=storage.engineers[0].entity local t=e.surface.create_entity{name='small-worm-turret',position={-14,0},force='enemy'} \
        storage.dummy=t e.shooting_state={state=defines.shooting.shooting_enemies,position=t.position} rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let shot: Value = serde_json::from_str(
        &say(server, &format!("storage.dummy.destroy() storage.engineers[0].entity.shooting_state={{state=defines.shooting.not_shooting}} {ask}")).await?,
    )
    .map_err(|e| e.to_string())?;
    println!("{case}: a worm, at rest {rest}, just after a shot {shot}");
    check!(
        case,
        shot["speed"].as_f64() < rest["speed"].as_f64(),
        "the scene's shot slows the legs: {rest} then {shot}"
    );
    check!(
        case,
        rest["why"] == shot["why"] && rest["why"]["code"].is_string(),
        "a walk still to come is the same after a shot: {rest} then {shot}"
    );
    Ok(())
}

async fn hunts(server: &Server) -> R<()> {
    let case = "defense/meetshunt";
    let mut feed = world(server).await?;
    // Two medium biters asleep 24 apart wake each other's way: one crowd, and a sure death.
    let hunt = json!({"x": 55, "y": 0, "radius": 30});
    say(server, &format!("{STAGE} set(nil,'submachine-gun','firearm-magazine') crowd({{{{'medium-biter',1,55,-12}},{{'medium-biter',1,55,12}}}},true) rcon.print(1)")).await?;
    for force in [false, true] {
        let mut args = hunt.clone();
        args["force"] = json!(force);
        let r = feed.game.tool("clear", args).await?;
        check!(
            case,
            !r.ok && r.error.contains("can't meet on foot") && !r.error.contains("force true"),
            "two medium biters 24 apart, force {force}: ok {} {}",
            r.ok,
            r.error
        );
    }

    // 14 small biters: a loss of more than 45% and not a death. Said with what it expects, and taken only on the owner's word.
    say(server, &format!("{STAGE} set(nil,'submachine-gun','firearm-magazine') crowd({{{{'small-biter',14,55}}}},false) rcon.print(1)")).await?;
    let r = feed.game.tool("clear", hunt.clone()).await?;
    check!(
        case,
        !r.ok && r.error.contains("damage against") && r.error.contains("force true"),
        "14 small biters: ok {} {}",
        r.ok,
        r.error
    );
    let mut args = hunt.clone();
    args["force"] = json!(true);
    hunted(
        server,
        &mut feed,
        case,
        "14 small biters, insisted on",
        args,
    )
    .await?;

    say(server, &format!("{STAGE} set(nil,'submachine-gun','firearm-magazine') crowd({{{{'small-biter',12,55}}}},false) rcon.print(1)")).await?;
    hunted(server, &mut feed, case, "12 small biters", hunt).await?;
    Ok(())
}

/// The hunt is taken and ends with them all dead and the engineer alive.
async fn hunted(server: &Server, feed: &mut Feed, case: &str, name: &str, args: Value) -> R<()> {
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let r = feed.game.tool("clear", args).await?;
    check!(case, r.ok, "{name}: {}", r.error);
    feed.until(server, "the hunt to end", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let left = say(server, UNITS_LEFT).await?;
    let health = say(
        server,
        "local e=storage.engineers[0].entity rcon.print(e and e.valid and math.floor(e.health) or 0)",
    )
    .await?;
    check!(
        case,
        feed.count("job_failed") == failed && left == "0" && health != "0",
        "{name}: {left} left, {health} health: {:?}",
        feed.of("job_failed").last()
    );
    println!("meets: {name}: {health} health left");
    Ok(())
}
