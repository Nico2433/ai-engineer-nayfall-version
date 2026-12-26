use super::*;

/// The vanilla stand-ins: a submachine gun for the bulk and a rocket launcher as the long, heavy gun.
pub(super) async fn gear(server: &Server, rockets: i32, smg_rounds: i32) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface mod('jobs').cancel(r) r.job=nil r.engage=nil r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 game.forces.enemy.set_evolution_factor(0.3,s) \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
         g[1].set_stack{{name='submachine-gun'}} g[2].set_stack{{name='rocket-launcher'}} \
         if {smg_rounds}>0 then a[1].set_stack{{name='piercing-rounds-magazine',count={smg_rounds}}} end a[2].set_stack{{name='rocket',count={rockets}}} rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// A biter that stands and bites nothing.
async fn biter(server: &Server, kind: &str, x: f64) -> R<()> {
    modl(server, &format!(
        "local u=game.surfaces[1].create_entity{{name='{kind}',position={{{x},0}},force='enemy'}} u.disabled_by_script=true rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Rockets left, in the slot and the pack.
async fn rockets(server: &Server) -> R<f64> {
    num(
        server,
        &format!("local e={E} rcon.print(e.get_item_count('rocket'))"),
    )
    .await
}

pub(super) async fn siege_guns(server: &Server) -> R<()> {
    let case = "defense/gunsiege";
    let mut feed = kitnext::world(server).await?;

    // A small biter past the submachine gun's reach: not worth a rocket. The gun is in hand and waits.
    gear(server, 20, 50).await?;
    biter(server, "small-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    let hand = modl(server, &format!("local e={E} rcon.print(e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index].name)")).await?;
    check!(
        case,
        rockets(server).await? == 20.0 && hand.trim() == "submachine-gun",
        "a small biter out of the gun's reach is waited for: {} rockets, {hand} in hand",
        rockets(server).await?
    );
    // One the submachine gun hardly scratches: that is what the rockets are for.
    gear(server, 20, 50).await?;
    biter(server, "behemoth-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    check!(
        case,
        rockets(server).await? < 20.0,
        "a behemoth, which the gun hardly scratches, gets rockets"
    );
    // Nothing else with rounds: the rockets go.
    gear(server, 20, 0).await?;
    biter(server, "small-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    check!(
        case,
        rockets(server).await? < 20.0,
        "with no other gun loaded the rockets are used"
    );
    // While a siege is planned, its rockets are its own: a behemoth on the way gets one only past what the plan counts on, or
    // when the engineer is badly hurt.
    gear(server, 8, 50).await?;
    biter(server, "behemoth-biter", 28.0).await?;
    let asked = modl(server, "local r=storage.engineers[0] local e=r.entity local K=mod('defense').kit \
        r.job={kind='clear',stage='siege_muster',plan={method='siege',gun=2,ammo='rocket',mags=10}} \
        local function gun() r.engage=nil local x=K.engage(r) return x and x.gun or 'none' end \
        local out=gun() e.get_inventory(defines.inventory.character_ammo)[2].count=15 out=out..' '..gun() \
        e.get_inventory(defines.inventory.character_ammo)[2].count=8 e.health=e.max_health*0.3 out=out..' '..gun() \
        r.job=nil r.engage=nil e.health=e.max_health rcon.print(out)").await?;
    check_eq!(
        case,
        asked.trim(),
        "none rocket-launcher rocket-launcher",
        "reserved, spare, and to save its life"
    );

    // A siege: small biters stand behind it, beyond the submachine gun's reach, while it fires at the nest. No rocket goes to
    // them, and nothing takes the gun from the siege.
    gear(server, 60, 100).await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=100}} \
         storage.nest={{}} for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}},{{'biter-spawner',90,0}},{{'biter-spawner',83,0}}}}) do storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end storage.bait=nil rcon.print(1)"
    ))
    .await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        started["first"]["method"],
        json!("siege"),
        "a siege: {started}"
    );
    // (Looked at every few ticks: whether the bait is laid, ticks seen with another gun in hand while nothing is near, nests
    // standing, bait whole.)
    let look = "local r=storage.engineers[0] local e=r.entity local j=r.job local firing=j and j.stage=='siege_fire' \
        if firing and not storage.bait then storage.bait={} for i=1,4 do local u=e.surface.create_entity{name='small-biter',position={e.position.x-24,e.position.y-6+i*3},force='enemy'} u.disabled_by_script=true storage.bait[i]=u end end \
        local taken=0 \
        local n,w=0,0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end for _,u in ipairs(storage.bait or {}) do if u.valid and u.health>=u.max_health then w=w+1 end end \
        rcon.print(taken..' '..n..' '..w..' '..e.get_item_count('rocket'))";
    // (Once, in the middle of it: a biter close behind, with the siege's turrets switched off, so that only the engineer can hurt
    // it. Looked at two seconds later, still in the siege.)
    let close = "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
        for _,t in ipairs(j.turrets) do if t.valid then t.disabled_by_script=true end end storage.off=j.turrets \
        storage.foe=e.surface.create_entity{name='medium-biter',position={e.position.x-8,e.position.y},force='enemy'} storage.foe.disabled_by_script=true rcon.print('laid')";
    let hurt = "local r=storage.engineers[0] local j=r.job local f=storage.foe local out=tostring(j and j.stage)..' '..tostring(not f.valid or f.health<f.max_health) \
        if f.valid then f.destroy() end for _,t in ipairs(storage.off) do if t.valid then t.disabled_by_script=false end end rcon.print(out)";
    server.lua("game.speed=1 rcon.print(1)").await?;
    let mut seen = String::new();
    let mut down: Option<String> = None;
    let begin = std::time::Instant::now();
    let mut shot: Option<String> = None;
    while feed.count("job_done") == done && feed.count("job_failed") == failed {
        if begin.elapsed().as_secs() > 150 {
            break;
        }
        seen = modl(server, look).await?.trim().to_string();
        let now: Vec<&str> = seen.split_whitespace().collect();
        if now.len() == 4 && now[1] == "0" && down.is_none() {
            down = Some(now[3].to_string());
        }
        if shot.is_none() && modl(server, close).await?.trim() == "laid" {
            wait_ticks(server, 120).await?;
            shot = Some(modl(server, hurt).await?.trim().to_string());
        }
        feed.poll().await?;
    }
    check_eq!(
        case,
        shot.as_deref(),
        Some("siege_fire true"),
        "a biter close by during the siege is shot with the other gun"
    );
    let v: Vec<&str> = seen.split_whitespace().collect();
    // (The biters behind are past the other gun's reach until it walks back to them: nothing of the heavy gun goes to them.)
    check!(
        case,
        v.len() == 4 && v[1] == "0" && down.as_deref() == Some(v[3]),
        "the nest down and no rocket spent on the biters after it: rockets when it fell {down:?}, last (nests, whole biters, rockets) {seen} ({:?})",
        feed.of("job_failed").last().map(|e| e["data"].to_string())
    );
    Ok(())
}
