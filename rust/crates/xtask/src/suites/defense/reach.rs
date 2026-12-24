//! What a loaded weapon reaches, and what counts as a turret there: a tank holds off by what its shell carries; the engineer
//! falls back to every turret of ours that can fire (a laser one, one it didn't build), and no empty one. `CASE=reach`.

use super::*;

/// The ground: nothing but the engineer, at the middle, with nothing.
const BARE: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) \
     for _,x in pairs(s.find_entities_filtered{area={{-120,-120},{120,120}}}) do if x.valid and x~=e and x.type~='character' and (x.force.name=='enemy' or x.force==e.force) then x.destroy() end end \
     e.clear_items_inside() e.teleport({0,0}) e.health=e.max_health ";

pub(super) async fn reach(server: &Server, _feed: &mut Feed) -> R<()> {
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

    server
        .mod_lua(&format!("{BARE} storage.sally=nil rcon.print(1)"))
        .await?;
    Ok(())
}
