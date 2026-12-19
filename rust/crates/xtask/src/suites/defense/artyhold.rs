use super::*;

/// 0.2.80: a gun that shells nests is held (written from the owner's live report, NOT RUN yet - `CASE=artyhold`): turrets go up round it
/// before the first shot (sized by the units the nests can send, with what the pack has), it doesn't stand beside the owner's chest when a
/// free spot on the enemies' side does as well, too little to hold it refuses (force overrides), fortify urgent against many attackers
/// uses what is at hand and not four, a clear isn't started into an attack on the base, and a destroyed role chest is told at once.
pub(super) async fn artyhold(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-artyhold"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(400, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // A clean stage: the engineer at the base with `items`, the owner's chest beside it, no enemy, no turret, no gun.
    let stage = |items: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.chest=s.create_entity{{name='steel-chest',position={{6.5,6.5}},force='player'}} rcon.print(1)"
        )
    };
    const NESTS: &str = "storage.nest={} for _,p in ipairs({{300,0},{306,8},{296,-8},{304,-14}}) do storage.nest[#storage.nest+1]=game.surfaces[1].create_entity{name='biter-spawner',position=p,force='enemy'} end rcon.print(#storage.nest)";
    let held = "{'artillery-turret',1},{'artillery-shell',60},{'gun-turret',14},{'firearm-magazine',400},{'submachine-gun',1}";

    // 1. Held: turrets round the gun before it fires, the gun not beside the owner's chest, the hold told in the result.
    server.lua(&stage(held)).await?;
    server.lua(NESTS).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0}),
        )
        .await?;
    println!("artyhold started: {} {}", started.result, started.error);
    check!(
        "defense/artyhold",
        started.ok && started.result["hold"].is_string(),
        "the plan says the gun will be held: {} {}",
        started.result,
        started.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the held volley", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let ended = feed
        .of("job_done")
        .last()
        .map(|e| e["data"].clone())
        .unwrap_or_default();
    println!("artyhold ended: {ended}");
    check!(
        "defense/artyhold",
        ended["result"]["held"]["turrets_loaded"]
            .as_i64()
            .unwrap_or(0)
            >= 3
            && ended["result"]["hold"].is_object(),
        "turrets stood loaded round the gun before it fired, and the hold is reported: {ended}"
    );
    let near = num(
        server,
        "local s=game.surfaces[1] local g=s.find_entities_filtered{type='artillery-turret'}[1] if not g then rcon.print(-1) return end \
         local n=0 for _,t in ipairs(s.find_entities_filtered{type='ammo-turret',position=g.position,radius=25}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/artyhold",
        near >= 3.0,
        "loaded turrets within 25 tiles of the gun: {near}"
    );
    let apart = num(
        server,
        "local s=game.surfaces[1] local g=s.find_entities_filtered{type='artillery-turret'}[1] local c=storage.chest if not (g and c and c.valid) then rcon.print(-1) return end \
         rcon.print(math.sqrt((g.position.x-c.position.x)^2+(g.position.y-c.position.y)^2))",
    )
    .await?;
    check!(
        "defense/artyhold",
        apart >= 25.0,
        "the gun doesn't stand beside the owner's chest when the enemies' side has a free spot: {apart:.0} tiles from it"
    );

    // 2. Too little to hold it (no turret in the pack): refused, nothing placed; force fires anyway.
    server
        .lua(&stage(
            "{'artillery-turret',1},{'artillery-shell',60},{'submachine-gun',1}",
        ))
        .await?;
    server.lua(NESTS).await?;
    let refused = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0}),
        )
        .await?;
    println!("artyhold refused: {}", refused.error);
    let placed = num(
        server,
        "rcon.print(#game.surfaces[1].find_entities_filtered{type='artillery-turret'})",
    )
    .await?;
    check!(
        "defense/artyhold",
        !refused.ok && refused.error.contains("couldn't hold") && placed == 0.0,
        "without turrets to hold it with the gun is not even placed: {} ({placed} placed)",
        refused.error
    );
    let forced = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 300, "y": 0, "force": true}),
        )
        .await?;
    check!(
        "defense/artyhold",
        forced.ok,
        "force fires anyway: {}",
        forced.error
    );
    feed.game.tool("stop", json!({})).await?;

    // 3. fortify urgent against a known crowd: as many as are at hand and worth it, not the default four.
    server
        .lua(&stage(
            "{'gun-turret',12},{'firearm-magazine',500},{'submachine-gun',1}",
        ))
        .await?;
    server
        .lua("local s=game.surfaces[1] for i=1,150 do local u=s.create_entity{name='small-biter',position={40+(i%10)*2,-20+math.floor(i/10)*2},force='enemy'} u.disabled_by_script=true end rcon.print(1)")
        .await?;
    let urgent = feed
        .game
        .tool("fortify", json!({"x": 0, "y": 0, "urgent": true}))
        .await?;
    let spots = urgent.result["turrets"]["spots"]
        .as_array()
        .map_or(0, |a| a.len());
    println!(
        "artyhold urgent: {spots} spots, ammo each {}",
        urgent.result["turrets"]["ammo_each"]
    );
    check!(
        "defense/artyhold",
        urgent.ok && spots >= 8,
        "150 enemies near: {spots} turrets planned of the 12 held (not three): {} {}",
        urgent.result,
        urgent.error
    );
    feed.game.tool("stop", json!({})).await?;

    // 4. A clear is not started into an attack: units near the engineer; force goes ahead.
    server
        .lua(&stage("{'submachine-gun',1},{'firearm-magazine',100}"))
        .await?;
    server.lua(NESTS).await?;
    server
        .lua("local s=game.surfaces[1] for i=1,4 do local u=s.create_entity{name='medium-biter',position={20+i,0},force='enemy'} u.disabled_by_script=true end rcon.print(1)")
        .await?;
    let into = feed.game.tool("clear", json!({"x": 300, "y": 0})).await?;
    check!(
        "defense/artyhold",
        !into.ok && into.error.contains("enemy units are within") && into.error.contains("force"),
        "a clear is refused with what is attacking and where: {}",
        into.error
    );
    let forced = feed
        .game
        .tool("clear", json!({"x": 300, "y": 0, "force": true}))
        .await?;
    check!(
        "defense/artyhold",
        !forced.error.contains("enemy units are within"),
        "force skips that refusal: {}",
        forced.error
    );
    feed.game.tool("stop", json!({})).await?;

    // 5. A role chest destroyed: told at once, one line with its position.
    server.lua(&stage("{'submachine-gun',1}")).await?;
    modl(
        server,
        "local r=storage.engineers[0] mod('memory').designate(r, storage.chest, 'kit') storage.chest.die(game.forces.enemy) rcon.print(1)",
    )
    .await?;
    let told = modl(
        server,
        "local n=0 for _,l in ipairs((storage.chat_log or {})[0] or {}) do if string.find(tostring(l.text), 'was destroyed at', 1, true) then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/artyhold",
        told.trim().parse::<i64>().unwrap_or(0) >= 1,
        "the owner is told at once that the kit chest was destroyed ({told})"
    );
    Ok(())
}
