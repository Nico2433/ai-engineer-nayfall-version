use super::*;

/// The cases of this file that were asked for, on the default world's server.
pub(super) async fn cases(server: &Server) -> R<()> {
    if start(server, "crossfire").await? {
        crossfire(server).await?;
    }
    if start(server, "handrefused").await? {
        handrefused(server).await?;
    }
    Ok(())
}

/// Pellets and somebody of ours on their way: past a target they fly to the gun's full reach, and the trigger stays held between
/// two looks. A biter that stands, the engineer that never leaves (calm), a character of ours that walks nowhere by itself.
async fn crossfire(server: &Server) -> R<()> {
    let at = (-150.0, -150.0);
    const SEEN: &str = "local r=storage.engineers[0] local e=r.entity local o=storage.other local i=e.selected_gun_index local a=e.get_inventory(defines.inventory.character_ammo)[i] local b=storage.biter rcon.print(helpers.table_to_json{biter=b and b.valid and b.health or 0, gun=i, mags=e.get_item_count('firearm-magazine'), hurt=o and (o.max_health-o.health) or 0, shoot=e.shooting_state.state, ammo=a.valid_for_read and a.name or '', rounds=(e.get_item_count('shotgun-shell')-1)*10+(function() for k=1,3 do local m=e.get_inventory(defines.inventory.character_ammo)[k] if m.valid_for_read and m.name=='shotgun-shell' then return m.ammo end end return 0 end)(), tick=game.tick})";
    let set = async |items: &str, biter: f64, other: Option<(f64, f64)>| -> R<()> {
        stage(server, at, items).await?;
        let other = other.map_or(String::new(), |(x, y)| format!("storage.other=s.create_entity{{name='character',position={{e.position.x+{x},e.position.y+{y}}},force=e.force}} "));
        modl(server, &format!("local r=storage.engineers[0] local e=r.entity local s=e.surface r.defense.calm_until=game.tick+100000 if storage.other and storage.other.valid then storage.other.destroy() end storage.other=nil {other}local u=s.create_entity{{name='medium-biter',position={{e.position.x+{biter},e.position.y}},force='enemy'}} u.disabled_by_script=true storage.biter=u rcon.print(1)")).await?;
        Ok(())
    };
    // (The biter is hurt like any other, and healed: one that can't be takes every pellet.)
    let watch = async || -> R<()> {
        for _ in 0..15 {
            modl(
                server,
                "local b=storage.biter if b.valid then b.health=b.max_health end rcon.print(1)",
            )
            .await?;
            wait_ticks(server, 10).await?;
        }
        Ok(())
    };
    let shotgun = "{'shotgun',1},{'shotgun-shell',20}";
    // (i) Past the target: a biter at 1.5, one of ours at 7 behind it.
    set(shotgun, 2.0, Some((7.0, 1.1))).await?;
    watch().await?;
    let got = modj(server, SEEN).await?;
    println!("crossfire: {got}");
    check!(
        "defense/crossfire",
        got["hurt"].as_f64() == Some(0.0),
        "behind the biter: {got}"
    );
    // (iii) With a gun that hits its target only, it fires that one.
    set(
        "{'shotgun',1},{'shotgun-shell',20},{'submachine-gun',1},{'firearm-magazine',20}",
        2.0,
        Some((7.0, 1.1)),
    )
    .await?;
    watch().await?;
    let got = modj(server, SEEN).await?;
    println!("crossfire: {got}");
    check!(
        "defense/crossfire",
        got["hurt"].as_f64() == Some(0.0)
            && got["mags"].as_i64() < Some(20)
            && got["ammo"] == "firearm-magazine",
        "the other gun: {got}"
    );
    // (v) The nearest is clear and the one that matters is not: the gun is picked by the first, refused at the second. Asked of
    // the shot engine in one command, so nothing moves in between.
    stage(
        server,
        at,
        "{'shotgun',1},{'piercing-shotgun-shell',20},{'submachine-gun',1},{'firearm-magazine',20}",
    )
    .await?;
    let got = modl(server, "local r=storage.engineers[0] local e=r.entity local s,p=e.surface,e.position r.defense.calm_until=game.tick+100000 r.engage=nil if storage.other and storage.other.valid then storage.other.destroy() end \
      local function one(n,x,y,f) local u=s.create_entity{name=n,position={p.x+x,p.y+y},force=f} if f=='enemy' then u.disabled_by_script=true end return u end \
      storage.other=one('character',11,1.1,e.force) one('big-biter',8,0,'enemy') one('small-biter',-7,0,'enemy') local got=mod('engineer').choose(r,'defence') local a=e.get_inventory(defines.inventory.character_ammo)[e.selected_gun_index] \
      rcon.print(tostring(got.target and got.target.name)..' '..(a.valid_for_read and a.name or '-'))").await?;
    check_eq!(
        "defense/crossfire",
        got.trim(),
        "big-biter firearm-magazine",
        "not silent with a gun that may fire"
    );
    // (vi) A wall of ours far behind what bites it is no reason to hold fire: a building is counted only just past the target.
    set(shotgun, 1.5, None).await?;
    modl(server, "local e=storage.engineers[0].entity e.surface.create_entity{name='stone-wall',position={e.position.x+11.5,e.position.y},force=e.force} rcon.print(1)").await?;
    watch().await?;
    let got = modj(server, SEEN).await?;
    println!("crossfire: {got}");
    check!(
        "defense/crossfire",
        got["rounds"].as_i64() < Some(200),
        "a wall far behind: {got}"
    );
    // (vii) Helping, the launcher kept for the worm: the shotgun refused, the submachine gun takes it, not the kept one.
    stage(server, at, "{'shotgun',1},{'piercing-shotgun-shell',20},{'submachine-gun',1},{'firearm-magazine',20},{'rocket-launcher',1},{'rocket',20}").await?;
    let got = modl(server, "local r=storage.engineers[0] local e=r.entity local s,p=e.surface,e.position r.defense.calm_until=game.tick+100000 r.engage=nil if storage.other and storage.other.valid then storage.other.destroy() end \
      local function one(n,x,y,f) local u=s.create_entity{name=n,position={p.x+x,p.y+y},force=f} if f=='enemy' then u.disabled_by_script=true end return u end \
      storage.other=one('character',7.5,1.1,e.force) one('big-biter',4.4,0,'enemy') one('small-biter',-3.6,0,'enemy') local worm=one('medium-worm-turret',0,-30,'enemy') \
      local got=mod('engineer').choose(r,'helping',{group={worm},with=storage.other.position,from=p,hurt=false}) local a=e.get_inventory(defines.inventory.character_ammo)[e.selected_gun_index] \
      rcon.print(tostring(got.target and got.target.name)..' '..(a.valid_for_read and a.name or '-'))").await?;
    check_eq!(
        "defense/crossfire",
        got.trim(),
        "big-biter firearm-magazine",
        "the kept gun stays kept"
    );
    // (iv) Nobody on the line: the shotgun fires.
    set(shotgun, 10.0, Some((4.0, 9.0))).await?;
    watch().await?;
    let got = modj(server, SEEN).await?;
    println!("crossfire: {got}");
    check!(
        "defense/crossfire",
        got["rounds"].as_i64() < Some(200) && got["hurt"].as_f64() == Some(0.0),
        "clear: {got}"
    );
    // (A biter that stays: they step in front of it.)
    modl(server, "local e=storage.engineers[0].entity local u=e.surface.create_entity{name='big-biter',position={e.position.x+10,e.position.y},force='enemy'} u.disabled_by_script=true u.destructible=false rcon.print(1)").await?;
    wait_ticks(server, 45).await?;
    // (ii) They step onto the line just after a look: the trigger lets go before the next.
    let mut moved = None;
    for _ in 0..200 {
        let out = modl(server, "local e=storage.engineers[0].entity if (game.tick+0)%15~=1 or e.shooting_state.state==defines.shooting.not_shooting then rcon.print(0) else storage.other.teleport({e.position.x+5,e.position.y}) game.tick_paused=true game.ticks_to_run=3 rcon.print(game.tick) end").await?;
        if let Ok(t) = out.trim().parse::<i64>()
            && t > 0
        {
            moved = Some(t);
            break;
        }
    }
    check!(
        "defense/crossfire",
        moved.is_some(),
        "no tick just after a look found"
    );
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let got = modj(server, SEEN).await?;
    println!("crossfire: {got}");
    server.lua("game.tick_paused=false rcon.print(1)").await?;
    check!(
        "defense/crossfire",
        got["shoot"].as_i64() == Some(0)
            && got["tick"]
                .as_i64()
                .zip(moved)
                .is_some_and(|(now, then)| now - then <= 4),
        "stepped onto the line: {got}, moved at {moved:?}"
    );
    // (The cases after it on this server take the first character they find for the engineer.)
    modl(
        server,
        "if storage.other.valid then storage.other.destroy() end rcon.print(1)",
    )
    .await?;
    Ok(())
}

/// A blast refused for something of ours (a clear's guard) leaves no trace the hand trips over: an order that fetches from a chest
/// of its own afterwards is done.
async fn handrefused(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-handrefused"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(120, true)).await?;
    // (Its old body first: the cases after it on this server take the first character they find for the engineer.)
    modl(
        server,
        "storage.engineers[0].entity.destroy() rcon.print(1)",
    )
    .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity local s,p=e.surface,e.position r.defense={kit_on=false} e.clear_items_inside() \
      local c=s.create_entity{name='steel-chest',position={p.x+4,p.y},force=e.force} c.insert{name='iron-plate',count=20} r.built=r.built or {} r.built[c.unit_number]=c \
      s.create_entity{name='stone-wall',position={p.x,p.y+10},force=e.force} e.insert{name='rocket-launcher'} e.insert{name='explosive-rocket',count=5} \
      mod('engineer').aim(r,{guard='explosive-rocket',slot=1,at={x=p.x,y=p.y+10}}) rcon.print(1)").await?;
    feed.game
        .tool_ok("craft", json!({"recipe": "iron-gear-wheel", "count": 5}))
        .await?;
    wait_ticks(server, 600).await?;
    let got = modl(
        server,
        "rcon.print(storage.engineers[0].entity.get_item_count('iron-gear-wheel'))",
    )
    .await?;
    check_eq!(
        "defense/handrefused",
        got.trim(),
        "5",
        "gears, from the plates in its chest"
    );
    Ok(())
}
