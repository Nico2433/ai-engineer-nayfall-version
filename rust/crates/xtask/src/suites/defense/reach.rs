//! What a loaded weapon reaches, and what counts as a turret there: a tank holds off by what its shell carries; the engineer falls
//! back to, and counts, every turret of ours that can fire (a laser one, one it didn't build), and no empty one. `CASE=reach`.

use super::*;

/// The ground: nothing but the engineer, at the middle, with nothing.
const BARE: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) \
     for _,x in pairs(s.find_entities_filtered{area={{-120,-120},{120,120}}}) do if x.valid and x~=e and x.type~='character' and (x.force.name=='enemy' or x.force==e.force) then x.destroy() end end \
     e.clear_items_inside() e.teleport({0,0}) e.health=e.max_health ";

pub(super) async fn reach(server: &Server, feed: &mut Feed) -> R<()> {
    pressed_on_the_middle(server).await?;
    let tank = server
        .mod_lua(&format!(
            "{BARE} local v=s.create_entity{{name='tank',position={{6,0}},force=e.force}} v.get_fuel_inventory().insert{{name='coal',count=50}} \
             v.get_inventory(defines.inventory.car_ammo).insert{{name='cannon-shell',count=100}} \
             local w=s.create_entity{{name='small-worm-turret',position={{60,0}},force='enemy'}} \
             local plan,why=mod('clear_vehicle').vehicle_plan(r,{{w}}) local gun \
             for _,g in pairs(v.prototype.guns) do local ap=g.attack_parameters if ap.ammo_categories and ap.ammo_categories[1]=='cannon-shell' then gun=ap.range end end \
             rcon.print((plan and plan.range or 0)..' '..tostring(gun)..' '..tostring(why)) v.destroy() w.destroy()"
        ))
        .await?;
    let mut n = tank
        .split_whitespace()
        .filter_map(|x| x.parse::<f64>().ok());
    let (planned, gun) = (n.next().unwrap_or(0.0), n.next().unwrap_or(0.0));
    check!(
        "defense/reach",
        gun > 0.0 && planned > gun * 1.2,
        "a tank with shells that carry farther than its cannon holds off by their reach ({tank})"
    );

    // A laser turret somebody else put up, powered: there is a turret to fall back to.
    let back = server
        .mod_lua(&format!(
            "{BARE} local t=s.create_entity{{name='laser-turret',position={{20,0}},force=e.force}} t.energy=1e9 \
             s.create_entity{{name='gun-turret',position={{-10,0}},force=e.force}} \
             local found=mod('defense_reaction').loaded_turret(r,60) rcon.print(found and found.name or 'none')"
        ))
        .await?;
    check_eq!(
        "defense/reach",
        back.trim(),
        "laser-turret",
        "the powered laser turret, not the empty gun turret nearer by"
    );

    // Its own: a powered laser turret and an empty gun turret. Status and the word of an attack count both, one of them ready.
    server
        .mod_lua(&format!(
            "{BARE} r.defense={{kit_on=false}} local b=mod('build_site') \
             for _,n in ipairs({{{{'laser-turret',8}},{{'gun-turret',-8}}}}) do e.insert{{name=n[1],count=1}} local t=b.place(r,{{name=n[1],position={{n[2],6}},force=e.force}},{{item=n[1]}}) \
              if n[1]=='laser-turret' then t.energy=1e9 end end rcon.print(1)"
        ))
        .await?;
    let status = tool(feed, "defense", json!({})).await?;
    check_eq!(
        "defense/reach",
        (
            status["turrets"]["mine"].as_u64(),
            status["turrets"]["loaded"].as_u64()
        ),
        (Some(2), Some(1)),
        "status: {}",
        status["turrets"]
    );
    let told = feed.of("base_attacked").len();
    server
        .mod_lua(
            "local r=storage.engineers[0] r.defense.told=nil local s=r.entity.surface local w=s.create_entity{name='stone-wall',position={0.5,12.5},force='player'} \
             local u=s.create_entity{name='small-biter',position={0.5,14},force='enemy'} u.disabled_by_script=true w.damage(1,game.forces.enemy,'physical',u) rcon.print(1)",
        )
        .await?;
    feed.until(server, "word of the attack", 20.0, |f| {
        f.of("base_attacked").len() > told
    })
    .await?;
    let data = feed
        .of("base_attacked")
        .last()
        .map(|e| e["data"].clone())
        .unwrap_or_default();
    check_eq!(
        "defense/reach",
        (data["turrets"].as_u64(), data["turrets_loaded"].as_u64()),
        (Some(2), Some(1)),
        "the word of the attack: {data}"
    );
    server
        .mod_lua(&format!("{BARE} storage.sally=nil rcon.print(1)"))
        .await?;
    Ok(())
}

/// Pressed while it stands on the middle of the group itself, it still goes the whole way back (a floor under the distance left it there).
async fn pressed_on_the_middle(server: &Server) -> R<()> {
    let out = server
        .mod_lua(
            "local at={x=5,y=5} local p=mod('clear_edge').post({{valid=true,position=at}},at,{position=at},{range=20},1,true) \
             rcon.print(string.format('%.1f',mod('geometry').distance(p,at)))",
        )
        .await?;
    check!(
        "defense/reach",
        out.trim() == "16.0",
        "tiles it backs away from a group it stands in the middle of: {out}"
    );
    Ok(())
}
