use super::*;

/// Making better turret ammo waits while something destroyed is to be put back, and while a guard turret is missing.
pub(super) async fn upgrade_holds(server: &Server) -> R<()> {
    let case = "defense/upgradeholds";
    let _feed = kitnext::world(server).await?;
    // Weak turrets, plates and furnaces for better rounds, nothing else to do.
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor-mk2'}} \
             e.insert{{name='iron-plate',count=400}} e.insert{{name='copper-plate',count=200}} e.insert{{name='coal',count=20}} e.insert{{name='stone-furnace',count=2}} \
             storage.weak={{}} for i,p in ipairs({{{{-4,3}},{{-4,-3}}}}) do local t=s.create_entity{{name='gun-turret',position=p,force='player'}} t.insert{{name='firearm-magazine',count=11}} storage.weak[i]=t end \
             r.auto=r.auto or {{}} r.defense=r.defense or {{}} rcon.print(1)"
        ),
    )
    .await?;
    // The reason as keep-busy reads it, and what two looks of the upkeep's start under it; what was started, undone again.
    let look = async || -> R<String> {
        modl(server, "storage.engineers[0].auto.ammo_at=0 rcon.print(1)").await?;
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e={E} local d=r.defense mod('jobs').cancel(r) \
                 local up=mod('combat.ammo_upgrade') d.choice=nil d.smelting_till=nil d.next_better=0 up.upgrade(r,e,storage.weak) for _=1,2 do if d.choice then d.next_better=0 up.upgrade(r,e,storage.weak) end end \
                 local out=r.job and tostring(r.job.describe) or (e.crafting_queue_size>0 and 'crafting') or 'nothing' \
                 mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil \
                 rcon.print(tostring(r.auto.ammo_waits)..' | '..out)"
            ),
        )
        .await
    };
    let quiet = look().await?;
    check!(
        case,
        quiet.starts_with("nil | ") && !quiet.ends_with("| nothing"),
        "with all quiet it starts: {quiet}"
    );
    // A goal's belt is destroyed.
    modl(
        server,
        "local r=storage.engineers[0] local s=r.entity.surface storage.goal={id='g999',status='COMPLETE',surface=s.name,item='x',origin='AUTONOMOUS'} \
         storage.goals=storage.goals or {} storage.goals[0]=storage.goals[0] or {list={}} table.insert(storage.goals[0].list,storage.goal) \
         local belt=s.create_entity{name='transport-belt',position={0.5,40.5},force='player'} mod('parts').bind(0,storage.goal,belt) belt.die('enemy') rcon.print(1)",
    )
    .await?;
    let lost = look().await?;
    check_eq!(
        case,
        lost.trim(),
        "something destroyed is to be put back | nothing",
        "it waits for the rebuilding"
    );
    // Put back; a guard turret is missing where the pollution reaches a nest.
    modl(
        server,
        "local r=storage.engineers[0] storage.goal.status='CANCELLED' storage.goal.lost=nil r.auto.works=nil \
         r.auto.opened=true r.auto.home={x=0,y=0} r.pollution={surface=r.entity.surface_index,next=game.tick+1000000,guards={{x=60,y=0,near=true}},threats={}} rcon.print(1)",
    )
    .await?;
    let bare = look().await?;
    check_eq!(
        case,
        bare.trim(),
        "a guard turret is missing | nothing",
        "it waits for the guard turret"
    );
    Ok(())
}

/// A clear whose turrets' magazines are enough only with the five of the engineer's own gun says it is short of them.
pub(super) async fn clear_sizing(server: &Server) -> R<()> {
    let case = "defense/clearsizing";
    let mut feed = kitnext::world(server).await?;
    modl(
        server,
        "local s=game.surfaces[1] for _,n in ipairs({{'biter-spawner',60,-6},{'biter-spawner',60,6},{'small-worm-turret',56,0},{'small-worm-turret',66,0}}) do s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end \
         local f=game.forces.player f.set_ammo_damage_modifier('bullet',0) f.set_turret_attack_modifier('gun-turret',0) rcon.print(1)",
    )
    .await?;
    // What `clear` answers with `mags` magazines in all, 5 of them in the gun.
    let mut ask = async |mags: u32| -> R<String> {
        modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e={E} mod('jobs').cancel(r) e.clear_items_inside() e.teleport({{0,0}}) e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
                 e.insert{{name='submachine-gun'}} e.insert{{name='gun-turret',count=20}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=5}} \
                 if {mags}>5 then e.get_main_inventory().insert{{name='firearm-magazine',count={mags}-5}} end rcon.print(1)"
            ),
        )
        .await?;
        let answer = tool(&feed, "clear", json!({"x": 60, "y": 0})).await;
        let out = match answer {
            Ok(v) => v.to_string(),
            Err(e) => e,
        };
        modl(
            server,
            "mod('jobs').cancel(storage.engineers[0]) rcon.print(1)",
        )
        .await?;
        feed.poll().await?;
        Ok(out)
    };
    let short = ask(6).await?;
    let wanted: u32 = short
        .split(" firearm-magazine (")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .ok_or(format!("{case}: no shortfall of magazines told: {short}"))?;
    let gun_counted = ask(wanted + 4).await?;
    check!(
        case,
        gun_counted.contains(" firearm-magazine ("),
        "{wanted} wanted by the turrets, {} held, 5 of them the gun's: short: {gun_counted}",
        wanted + 4
    );
    let enough = ask(wanted + 5).await?;
    check!(
        case,
        enough.contains("\"method\":\"turrets\""),
        "with the gun's part on top it goes: {enough}"
    );
    Ok(())
}
